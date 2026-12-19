//! Opening a PTY pair and starting a process on it.
//!
//! The child is started with fork + execve. posix_spawn was the first
//! choice (no copy of a large parent, no async-signal-safety rules) and
//! macOS has nearly everything for it (`POSIX_SPAWN_SETSID`,
//! `POSIX_SPAWN_CLOEXEC_DEFAULT`, `SETSIGDEF`, `addchdir_np`), but it cannot
//! give the child a controlling terminal: the file actions run before the
//! setsid, so opening the slave there does not make it the controlling tty,
//! and there is no way to issue TIOCSCTTY. Shells then run without job
//! control (zsh, dash, ksh and csh all showed `TTY ??` under `ps`).
//!
//! So the child runs a short, allocation-free sequence of system calls
//! between fork and exec, everything prepared by the parent beforehand:
//! setsid, open the slave (and TIOCSCTTY), dup2 onto 0/1/2, close every
//! other descriptor, chdir, reset signal dispositions and the mask, execve.
//! A close-on-exec pipe tells the parent when the other descriptors are
//! closed and reports an exec failure.

use std::ffi::{CStr, CString, c_char, c_int};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::ptr;

use crate::WindowSize;
use crate::command::Prepared;
use crate::sys::{self, check};
use std::mem::size_of;
use std::sync::{Mutex, MutexGuard};

/// The master side of a new PTY and the path of its slave.
pub(crate) struct PtyPair {
    pub master: OwnedFd,
    pub slave_path: CString,
    /// Held open until the child has opened its own copy: until some process
    /// opens the slave, reads on the master fail, and the termios settings
    /// below need an open slave to stick.
    pub slave: OwnedFd,
}

/// Held from creating a descriptor until it is close-on-exec, where the two
/// are separate steps (macOS has no `pipe2`), and from the fork until the
/// child has closed the descriptors it inherited (or failed): until then
/// the child holds a copy of every descriptor of the process. Not while the
/// child enters its directory and execs, which can block for long. Code elsewhere in the process that starts a
/// program which keeps the descriptors it inherits (`std::process::Command`)
/// holds it around the spawn, so that program never inherits one of these
/// descriptors. Code that needs a descriptor it closes to be closed for
/// good (a lock file, a listening socket) can hold it too.
pub fn spawn_lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn open_pty(size: WindowSize) -> io::Result<PtyPair> {
    let guard = spawn_lock();
    // macOS's posix_openpt honours O_CLOEXEC; the fcntl and the lock cover
    // a system that would ignore it.
    // SAFETY: posix_openpt only takes flags.
    let fd = check(unsafe {
        libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC)
    })?;
    // SAFETY: `fd` is a fresh descriptor owned by no one else.
    let master = unsafe { OwnedFd::from_raw_fd(fd) };
    sys::set_cloexec(fd)?;
    drop(guard);
    // SAFETY: grantpt/unlockpt on the master descriptor we own.
    unsafe {
        check(libc::grantpt(fd))?;
        check(libc::unlockpt(fd))?;
    }
    let slave_path = sys::ptsname(fd)?;
    // SAFETY: `slave_path` is a NUL terminated path.
    let sfd = check(unsafe {
        libc::open(
            slave_path.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
        )
    })?;
    // SAFETY: `sfd` is a fresh descriptor owned by no one else.
    let slave = unsafe { OwnedFd::from_raw_fd(sfd) };

    // SAFETY: all-zero is a valid termios to pass to tcgetattr, which fills it.
    let mut t: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: `t` is a valid termios and `sfd` an open tty.
    unsafe {
        check(libc::tcgetattr(sfd, &mut t))?;
    }
    // The kernel defaults are already a cooked terminal (ICANON, ECHO, ISIG,
    // ICRNL, OPOST|ONLCR). IUTF8 makes the line editor erase whole UTF-8
    // characters rather than single bytes.
    t.c_iflag |= libc::IUTF8;
    // A low output speed shrinks the kernel's output queue (its high-water
    // mark follows the baud rate), which caps every read: at 300 baud reads
    // return about 200 bytes. 9600 (the default) already gives the largest
    // queue, 1 KiB; make sure nothing lower is ever in effect.
    // SAFETY: `t` is a valid termios.
    unsafe {
        if libc::cfgetospeed(&t) < libc::B9600 {
            libc::cfsetospeed(&mut t, libc::B9600);
            libc::cfsetispeed(&mut t, libc::B9600);
        }
        check(libc::tcsetattr(sfd, libc::TCSANOW, &t))?;
    }
    set_size(fd, size)?;
    Ok(PtyPair {
        master,
        slave_path,
        slave,
    })
}

/// TIOCSWINSZ on the master. The kernel sends SIGWINCH to the foreground
/// process group when the size changes.
pub(crate) fn set_size(master: i32, size: WindowSize) -> io::Result<()> {
    let ws = libc::winsize {
        ws_row: size.rows,
        ws_col: size.cols,
        ws_xpixel: size.pixel_width,
        ws_ypixel: size.pixel_height,
    };
    // SAFETY: TIOCSWINSZ reads a `winsize`, which `ws` is.
    check(unsafe { libc::ioctl(master, libc::TIOCSWINSZ, &ws) })?;
    Ok(())
}

/// Signals are numbered 1..NSIG (`<sys/signal.h>`).
const NSIG: c_int = 32;

/// Most descriptors the child closes by exact list; beyond that it closes by
/// range up to the descriptor limit.
const FD_LIST_LEN: usize = 1024;

/// Starts `cmd` as a session leader with the slave at `slave_path` as its
/// controlling terminal and standard streams. Returns the child's pid.
pub(crate) fn spawn(cmd: &Prepared, slave_path: &CString) -> io::Result<libc::pid_t> {
    // Everything the child needs is made here: it must not allocate.
    let path = if cmd.search_path {
        resolve(&cmd.path, &cmd.search)?
    } else {
        cmd.path.clone()
    };
    let mut argv: Vec<*const c_char> = cmd.argv.iter().map(|a| a.as_ptr()).collect();
    argv.push(ptr::null());
    // A file without `#!` that the kernel refuses (ENOEXEC) runs under
    // /bin/sh, as execvp and shells do: `sh <path> <args...>`.
    let mut sh_argv: Vec<*const c_char> = vec![c"sh".as_ptr(), path.as_ptr()];
    sh_argv.extend(cmd.argv.iter().skip(1).map(|a| a.as_ptr()));
    sh_argv.push(ptr::null());
    let mut envp: Vec<*const c_char> = cmd.env.iter().map(|e| e.as_ptr()).collect();
    envp.push(ptr::null());
    let mut fds = vec![
        libc::proc_fdinfo {
            proc_fd: 0,
            proc_fdtype: 0
        };
        FD_LIST_LEN
    ];
    // SAFETY: getrlimit fills in a plain struct.
    let max_fd = unsafe {
        let mut rl: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut rl) == 0 {
            rl.rlim_cur.min(65536) as c_int
        } else {
            4096
        }
    };

    // Exec errors come back through this pipe; it closes on a good exec.
    // A program started elsewhere that inherited the write end would hold
    // off the EOF below until it exits.
    let guard = spawn_lock();
    let mut pipe_fds = [0 as c_int; 2];
    // SAFETY: `pipe_fds` has room for the two descriptors.
    check(unsafe { libc::pipe(pipe_fds.as_mut_ptr()) })?;
    // SAFETY: both descriptors were just created and are owned here.
    let (rx, tx) = unsafe {
        (
            OwnedFd::from_raw_fd(pipe_fds[0]),
            OwnedFd::from_raw_fd(pipe_fds[1]),
        )
    };
    sys::set_cloexec(rx.as_raw_fd())?;
    sys::set_cloexec(tx.as_raw_fd())?;

    let child = Child {
        path: path.as_ptr(),
        argv: argv.as_ptr(),
        sh_argv: sh_argv.as_ptr(),
        envp: envp.as_ptr(),
        cwd: cmd.cwd.as_ptr(),
        home: cmd.home.as_ptr(),
        slave: slave_path.as_ptr(),
        err_fd: tx.as_raw_fd(),
        fds: fds.as_mut_ptr(),
        fds_len: fds.len(),
        max_fd,
        #[cfg(test)]
        stop_before_chdir: STOP_BEFORE_CHDIR.with(|s| s.get()),
    };

    // Block every signal around fork so that no handler of the host app
    // runs in the child before the dispositions are reset there.
    // SAFETY: plain signal-mask calls on local sets.
    let mut old: libc::sigset_t = unsafe { std::mem::zeroed() };
    unsafe {
        let mut all: libc::sigset_t = std::mem::zeroed();
        libc::sigfillset(&mut all);
        libc::pthread_sigmask(libc::SIG_SETMASK, &all, &mut old);
    }
    // SAFETY: fork itself is safe to call; in the child only `child.exec`
    // runs, which makes nothing but async-signal-safe system calls on data
    // prepared above, and never returns.
    let pid = unsafe { libc::fork() };
    if pid == 0 {
        // SAFETY: see above.
        unsafe { child.exec() }
    }
    let fork_err = io::Error::last_os_error();
    // SAFETY: restores the mask saved above.
    unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &old, ptr::null_mut()) };
    if pid < 0 {
        return Err(fork_err);
    }
    drop(tx);

    // The child reports on the pipe (see `REPORT_READY`): first that it has
    // closed the descriptors it inherited, which takes no time, then an
    // errno if it fails; the pipe closes when it execs. The lock is held
    // until the first report, as the descriptors are no longer in the
    // child's hands after it.
    let first = read_report(&rx, None);
    drop(guard);
    let report = match first {
        // Waiting for exec can take long (a chdir or an exec on a hung
        // network mount): not forever. Past the wait the child counts as
        // started; a failure after that ends it with code 127, after a line
        // on its terminal (see `Child::exec`), and the pipe's read end is
        // closed here.
        Report::Ready => read_report(&rx, Some(EXEC_WAIT_MS)),
        other => other,
    };
    match report {
        Report::Failed(errno) => {
            // The child has _exit()ed; reap it here.
            let mut status = 0;
            // SAFETY: waits for our own child.
            unsafe { sys::retry(|| libc::waitpid(pid, &mut status, 0)) };
            Err(io::Error::from_raw_os_error(errno))
        }
        Report::Ready | Report::Closed | Report::TimedOut => Ok(pid),
    }
}

/// How long `spawn` waits for the child to exec once it has closed the
/// inherited descriptors.
const EXEC_WAIT_MS: c_int = 1000;

/// The child's first report: it has closed every descriptor it inherited
/// except the pipe and its terminal. One byte on its own.
const REPORT_READY: u8 = b'R';
/// The child's failure report: this byte and the errno (4 bytes, native
/// order), in a single write of 5 bytes (atomic on a pipe).
const REPORT_FAILED: u8 = b'E';

enum Report {
    Ready,
    Failed(i32),
    /// The pipe closed: the child exec'd (or died some other way, which the
    /// reaper reports).
    Closed,
    TimedOut,
}

/// Reads the next report from the child, waiting `timeout_ms` at most if
/// given.
fn read_report(rx: &OwnedFd, timeout_ms: Option<c_int>) -> Report {
    if let Some(timeout) = timeout_ms {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout as u64);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let mut pfd = libc::pollfd {
                fd: rx.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: polls one descriptor we own.
            let n = unsafe { libc::poll(&mut pfd, 1, left.as_millis() as c_int) };
            if n > 0 {
                break;
            }
            if n == 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return Report::TimedOut;
            }
        }
    }
    let mut tag = 0u8;
    if sys::read(rx.as_raw_fd(), &mut tag, 1) != 1 {
        return Report::Closed;
    }
    match tag {
        REPORT_READY => Report::Ready,
        REPORT_FAILED => {
            let mut buf = [0u8; 4];
            let mut got = 0;
            while got < 4 {
                let n = sys::read(rx.as_raw_fd(), buf[got..].as_mut_ptr(), 4 - got);
                if n <= 0 {
                    return Report::Closed;
                }
                got += n as usize;
            }
            Report::Failed(i32::from_ne_bytes(buf))
        }
        _ => Report::Closed,
    }
}

/// The first executable `name` in `dirs`, as posix_spawnp would search PATH.
fn resolve(name: &CStr, dirs: &[std::path::PathBuf]) -> io::Result<CString> {
    for dir in dirs {
        let full = dir.join(std::ffi::OsStr::from_bytes(name.to_bytes()));
        let Ok(c) = CString::new(full.as_os_str().as_bytes()) else {
            continue;
        };
        // SAFETY: `c` is a NUL terminated path.
        if unsafe { libc::access(c.as_ptr(), libc::X_OK) } == 0 {
            return Ok(c);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("{} not found on PATH or in the usual places", name.to_string_lossy()),
    ))
}

/// Raw pointers into data the parent keeps alive across fork.
struct Child {
    path: *const c_char,
    argv: *const *const c_char,
    /// `argv` for running `path` with /bin/sh when it has no `#!` line.
    sh_argv: *const *const c_char,
    envp: *const *const c_char,
    cwd: *const c_char,
    /// Where to go when `cwd` cannot be entered.
    home: *const c_char,
    slave: *const c_char,
    err_fd: c_int,
    fds: *mut libc::proc_fdinfo,
    fds_len: usize,
    max_fd: c_int,
    /// Tests stop the child just before its chdir, where a hung mount
    /// would block it.
    #[cfg(test)]
    stop_before_chdir: bool,
}

#[cfg(test)]
thread_local! {
    static STOP_BEFORE_CHDIR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Child {
    /// Runs in the forked child. Only async-signal-safe system calls: no
    /// allocation, no locks, no Rust std I/O.
    unsafe fn exec(&self) -> ! {
        // SAFETY: every pointer was prepared by the parent and stays valid in
        // the child's copy of its memory; the calls below are plain system
        // calls.
        unsafe {
            if libc::setsid() < 0 {
                self.fail();
            }
            // A session leader opening a tty without O_NOCTTY acquires it as
            // its controlling terminal; TIOCSCTTY makes that explicit.
            let fd = libc::open(self.slave, libc::O_RDWR);
            if fd < 0 {
                self.fail();
            }
            libc::ioctl(fd, libc::TIOCSCTTY as _, 0);
            for target in 0..3 {
                if fd != target && libc::dup2(fd, target) < 0 {
                    self.fail();
                }
            }
            if fd > 2 {
                libc::close(fd);
            }
            // Everything above takes no time; what follows can block (a chdir
            // or exec on a hung network mount). From here the child holds no
            // descriptor of the parent's but the pipe, so the parent stops
            // holding the spawn lock.
            self.close_other_fds();
            libc::write(self.err_fd, (&REPORT_READY as *const u8).cast(), 1);
            #[cfg(test)]
            if self.stop_before_chdir {
                libc::kill(libc::getpid(), libc::SIGSTOP);
            }
            if libc::chdir(self.cwd) < 0 && libc::chdir(self.home) < 0 {
                libc::chdir(c"/".as_ptr());
            }
            let mut dfl: libc::sigaction = std::mem::zeroed();
            dfl.sa_sigaction = libc::SIG_DFL;
            for sig in 1..NSIG {
                if sig != libc::SIGKILL && sig != libc::SIGSTOP {
                    libc::sigaction(sig, &dfl, ptr::null_mut());
                }
            }
            let mut none: libc::sigset_t = 0;
            libc::sigemptyset(&mut none);
            libc::sigprocmask(libc::SIG_SETMASK, &none, ptr::null_mut());
            libc::execve(self.path, self.argv, self.envp);
            let errno = *libc::__error();
            if errno == libc::ENOEXEC {
                // Reported as ENOEXEC if the shell cannot run either.
                libc::execve(c"/bin/sh".as_ptr(), self.sh_argv, self.envp);
            }
            if !self.report(errno) {
                // The parent stopped waiting and sees only the exit: say on
                // the terminal what failed. Only then: the exit waits for
                // the terminal's output to be read, which no one does while
                // the parent is still waiting here.
                self.say_exec_failed(errno);
            }
            libc::_exit(127)
        }
    }

    /// Writes `nyx: cannot run <path> (errno N)` to the terminal (standard
    /// error, which is the terminal by now). No allocation.
    unsafe fn say_exec_failed(&self, errno: c_int) {
        let mut digits = [0u8; 12];
        let mut at = digits.len();
        let mut n = errno.unsigned_abs();
        loop {
            at -= 1;
            digits[at] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        // SAFETY: `path` is NUL terminated; write is async-signal-safe.
        unsafe {
            let mut len = 0;
            while *self.path.add(len) != 0 {
                len += 1;
            }
            let put = |b: &[u8]| libc::write(2, b.as_ptr().cast(), b.len());
            put(b"nyx: cannot run ");
            libc::write(2, self.path.cast(), len);
            put(b" (errno ");
            put(&digits[at..]);
            put(b")\n");
        }
    }

    /// Closes every descriptor above 2 except the error pipe (which closes on
    /// exec), whatever the host app left open without FD_CLOEXEC.
    unsafe fn close_other_fds(&self) {
        let size = (self.fds_len * size_of::<libc::proc_fdinfo>()) as c_int;
        // SAFETY: `fds` is valid for `size` bytes; proc_pidinfo is a direct
        // system call.
        unsafe {
            let n = libc::proc_pidinfo(
                libc::getpid(),
                libc::PROC_PIDLISTFDS,
                0,
                self.fds.cast(),
                size,
            );
            if n > 0 && n < size {
                let count = n as usize / size_of::<libc::proc_fdinfo>();
                for i in 0..count {
                    let fd = (*self.fds.add(i)).proc_fd;
                    if fd > 2 && fd != self.err_fd {
                        libc::close(fd);
                    }
                }
            } else {
                // Too many to list (or the call failed): close by range.
                for fd in 3..self.max_fd {
                    if fd != self.err_fd {
                        libc::close(fd);
                    }
                }
            }
        }
    }

    /// Reports errno on the pipe and exits with code 127.
    unsafe fn fail(&self) -> ! {
        // SAFETY: __error() returns this thread's errno location; _exit is
        // async-signal-safe.
        unsafe {
            self.report(*libc::__error());
            libc::_exit(127)
        }
    }

    /// Reports `errno` on the pipe. False when the parent has closed its end
    /// (it stopped waiting); SIGPIPE is ignored so that the write fails
    /// rather than ending the child by the signal.
    unsafe fn report(&self, errno: c_int) -> bool {
        // SAFETY: sigaction and write are async-signal-safe.
        unsafe {
            let mut ign: libc::sigaction = std::mem::zeroed();
            ign.sa_sigaction = libc::SIG_IGN;
            libc::sigaction(libc::SIGPIPE, &ign, ptr::null_mut());
            let mut report = [REPORT_FAILED, 0, 0, 0, 0];
            report[1..].copy_from_slice(&errno.to_ne_bytes());
            libc::write(self.err_fd, report.as_ptr().cast(), report.len()) == report.len() as isize
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The master is close-on-exec from the start, so a program started by
    /// other code never inherits it.
    #[test]
    fn master_is_close_on_exec() {
        let pair = open_pty(WindowSize::new(80, 24)).unwrap();
        for fd in [pair.master.as_raw_fd(), pair.slave.as_raw_fd()] {
            // SAFETY: F_GETFD on a descriptor we own.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            assert_eq!(flags & libc::FD_CLOEXEC, libc::FD_CLOEXEC);
        }
    }

    /// Runs `spawn` with the child stopping itself just before its chdir,
    /// as a child stuck on a hung network mount would block there. Returns
    /// the result and how long `spawn` took, or None if it has not returned
    /// in five seconds (the stopped child is then resumed, and so is any
    /// other child, until `spawn` returns). One at a time: a second one
    /// waiting for the lock behind the first would stop a child after its
    /// caller gave up.
    fn spawn_stalled(
        program: &str,
    ) -> Option<(io::Result<libc::pid_t>, std::time::Duration, PtyPair)> {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let program = program.to_owned();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let pair = open_pty(WindowSize::new(80, 24)).unwrap();
            let prepared = crate::Command::new(&program).prepare().unwrap();
            STOP_BEFORE_CHDIR.with(|s| s.set(true));
            let t = Instant::now();
            let r = spawn(&prepared, &pair.slave_path);
            tx.send((r, t.elapsed(), pair)).ok();
        });
        if let Ok(r) = rx.recv_timeout(Duration::from_secs(5)) {
            return Some(r);
        }
        loop {
            for c in crate::child_pids(std::process::id() as i32) {
                // SAFETY: resumes our own children.
                unsafe { libc::kill(c, libc::SIGCONT) };
            }
            if rx.recv_timeout(Duration::from_millis(100)).is_ok() {
                return None;
            }
        }
    }

    /// Waits for `pid` and returns its raw wait status.
    fn reap(pid: libc::pid_t) -> c_int {
        let mut status = 0;
        // SAFETY: waits for our own child.
        unsafe { sys::retry(|| libc::waitpid(pid, &mut status, 0)) };
        status
    }

    /// A child that stalls after closing its inherited descriptors but
    /// before exec neither keeps the spawn lock nor holds the caller for
    /// more than the exec wait; it carries on when resumed.
    #[test]
    fn stalled_child_releases_the_lock_and_the_caller() {
        use std::time::Duration;
        let (r, took, _pair) =
            spawn_stalled("/usr/bin/true").expect("spawn blocked on a stalled child");
        let pid = r.unwrap();
        assert!(took < Duration::from_secs(3), "spawn took {took:?}");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _guard = spawn_lock();
            tx.send(()).ok();
        });
        let locked = rx.recv_timeout(Duration::from_secs(2));
        // SAFETY: resumes our own child.
        unsafe { libc::kill(pid, libc::SIGCONT) };
        assert!(locked.is_ok(), "the spawn lock is still held");
        let status = reap(pid);
        assert!(libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0, "{status:#x}");
    }

    /// An exec failure after `spawn` has stopped waiting shows as the
    /// child's exit with code 127 (not a death by SIGPIPE on the closed
    /// error pipe), after a line on the terminal saying what failed.
    #[test]
    fn exec_failure_after_the_wait_exits_with_127() {
        use std::time::Duration;
        let (r, _took, pair) =
            spawn_stalled("/nonexistent/program").expect("spawn blocked on a stalled child");
        let pid = r.expect("the failure is not known yet");
        // SAFETY: resumes our own child.
        unsafe { libc::kill(pid, libc::SIGCONT) };
        // Read before reaping: the child's exit waits for its terminal's
        // output to drain.
        let mut out = Vec::new();
        let mut buf = [0u8; 256];
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        sys::set_nonblocking(pair.master.as_raw_fd(), true).unwrap();
        while !String::from_utf8_lossy(&out).contains('\n') && std::time::Instant::now() < deadline {
            let n = sys::read(pair.master.as_raw_fd(), buf.as_mut_ptr(), buf.len());
            if n > 0 {
                out.extend_from_slice(&buf[..n as usize]);
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let status = reap(pid);
        assert!(libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 127, "{status:#x}");
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("nyx: cannot run /nonexistent/program"), "{text:?}");
    }
}
