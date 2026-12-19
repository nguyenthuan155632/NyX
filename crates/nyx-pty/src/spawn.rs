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
//! An exec failure is reported back through a close-on-exec pipe.

use std::ffi::{CStr, CString, c_char, c_int};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::ptr;

use crate::WindowSize;
use crate::command::Prepared;
use crate::sys::{self, check};
use std::mem::size_of;

/// The master side of a new PTY and the path of its slave.
pub(crate) struct PtyPair {
    pub master: OwnedFd,
    pub slave_path: CString,
    /// Held open until the child has opened its own copy: until some process
    /// opens the slave, reads on the master fail, and the termios settings
    /// below need an open slave to stick.
    pub slave: OwnedFd,
}

pub(crate) fn open_pty(size: WindowSize) -> io::Result<PtyPair> {
    // SAFETY: posix_openpt only takes flags.
    let fd = check(unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY) })?;
    // SAFETY: `fd` is a fresh descriptor owned by no one else.
    let master = unsafe { OwnedFd::from_raw_fd(fd) };
    sys::set_cloexec(fd)?;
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
        envp: envp.as_ptr(),
        cwd: cmd.cwd.as_ptr(),
        slave: slave_path.as_ptr(),
        err_fd: tx.as_raw_fd(),
        fds: fds.as_mut_ptr(),
        fds_len: fds.len(),
        max_fd,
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

    // Wait for exec (EOF) or an errno from the child.
    let mut buf = [0u8; 4];
    let mut got = 0;
    while got < 4 {
        let n = sys::read(rx.as_raw_fd(), buf[got..].as_mut_ptr(), 4 - got);
        if n <= 0 {
            break;
        }
        got += n as usize;
    }
    if got == 4 {
        // The child has _exit()ed; reap it here.
        let mut status = 0;
        // SAFETY: waits for our own child.
        unsafe { sys::retry(|| libc::waitpid(pid, &mut status, 0)) };
        return Err(io::Error::from_raw_os_error(i32::from_ne_bytes(buf)));
    }
    Ok(pid)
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
    envp: *const *const c_char,
    cwd: *const c_char,
    slave: *const c_char,
    err_fd: c_int,
    fds: *mut libc::proc_fdinfo,
    fds_len: usize,
    max_fd: c_int,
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
            self.close_other_fds();
            if libc::chdir(self.cwd) < 0 {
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
            self.fail()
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

    unsafe fn fail(&self) -> ! {
        // SAFETY: __error() returns this thread's errno location; write and
        // _exit are async-signal-safe.
        unsafe {
            let errno = *libc::__error();
            let bytes = errno.to_ne_bytes();
            libc::write(self.err_fd, bytes.as_ptr().cast(), 4);
            libc::_exit(127)
        }
    }
}
