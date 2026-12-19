//! One process-wide thread that waits for the children this crate started.
//!
//! It watches each child with kqueue (EVFILT_PROC/NOTE_EXIT) and reaps it with
//! `waitpid(pid)` for that pid only, so it neither installs a SIGCHLD handler
//! nor touches children the host app started itself. Because it outlives
//! every `Pty`, a child that is still running when its `Pty` is dropped is
//! reaped later all the same: no zombies, and no thread blocked per child.
//!
//! It also runs the escalation timer: a child still alive some time after its
//! `Pty` was dropped (it ignored SIGHUP) gets SIGKILL.

use std::collections::HashMap;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::sys::{Kqueue, kevent};

/// Told once when the child has exited and been reaped. `None` when its
/// status could not be collected (someone else reaped it).
pub(crate) type OnExit = Box<dyn FnOnce(Option<ExitStatus>) + Send>;

struct Reaper {
    kq: Kqueue,
    /// Children not yet reaped. Signals to a child are sent with this lock
    /// held, and a child is only reaped with it held, so a pid is never
    /// signalled after it could have been reused.
    children: Mutex<HashMap<libc::pid_t, OnExit>>,
}

fn reaper() -> io::Result<&'static Reaper> {
    static REAPER: OnceLock<io::Result<&'static Reaper>> = OnceLock::new();
    let r = REAPER.get_or_init(|| {
        let reaper: &'static Reaper = Box::leak(Box::new(Reaper {
            kq: Kqueue::new()?,
            children: Mutex::new(HashMap::new()),
        }));
        std::thread::Builder::new()
            .name("nyx-pty-reaper".into())
            .spawn(move || reaper.run())?;
        Ok(reaper)
    });
    match r {
        Ok(r) => Ok(r),
        Err(e) => Err(io::Error::new(e.kind(), e.to_string())),
    }
}

/// Timer identifiers: the pid for the SIGKILL escalation, the pid with this
/// bit for polling a child that is exiting but not yet waitable.
const POLL: usize = 1 << 40;
/// How often an exiting child is polled.
const POLL_MS: isize = 2;

/// Starts watching `pid`; `on_exit` runs on the reaper thread once it exits.
/// Never blocks.
pub(crate) fn watch(pid: libc::pid_t, on_exit: OnExit) -> io::Result<()> {
    let r = reaper()?;
    let mut children = r.children.lock().unwrap_or_else(|e| e.into_inner());
    // Timers left from an earlier child with the same pid must not fire on
    // this one.
    cancel_timers(r, pid);
    children.insert(pid, on_exit);
    let change = kevent(
        pid as usize,
        libc::EVFILT_PROC,
        libc::EV_ADD | libc::EV_ONESHOT | libc::EV_RECEIPT,
        libc::NOTE_EXIT,
        0,
    );
    match r.kq.apply(&[change]) {
        Ok(()) => Ok(()),
        // ESRCH: it is already exiting. It may not be waitable yet: a process
        // whose last write to the terminal is not drained stays in exit
        // until someone reads it, and the reader may not run yet. So never
        // wait here; poll from the reaper thread.
        Err(err) if err.raw_os_error() == Some(libc::ESRCH) => {
            arm_poll(r, pid);
            Ok(())
        }
        Err(err) => {
            children.remove(&pid);
            Err(err)
        }
    }
}

fn arm_poll(r: &Reaper, pid: libc::pid_t) {
    let _ = r.kq.apply(&[kevent(
        pid as usize | POLL,
        libc::EVFILT_TIMER,
        libc::EV_ADD,
        0,
        POLL_MS,
    )]);
}

/// Sends `signal` to `pid` (and its process group when `group`) if it has
/// not been reaped yet. Returns whether it was still ours to signal.
pub(crate) fn signal(pid: libc::pid_t, sig: i32, group: bool) -> bool {
    let Ok(r) = reaper() else { return false };
    let children = r.children.lock().unwrap_or_else(|e| e.into_inner());
    if !children.contains_key(&pid) {
        return false;
    }
    // SAFETY: kill/killpg only take integers. `pid` is an unreaped child of
    // ours (checked above under the lock that reaping takes), so the pid and
    // the process group it leads cannot have been reused.
    unsafe {
        if group {
            libc::killpg(pid, sig);
        }
        libc::kill(pid, sig);
    }
    true
}

/// Runs `f` if `pid` has not been reaped yet, with the lock that reaping
/// takes held, so whatever `f` looks up or signals by `pid` (or by the
/// group it leads or the terminal it controls) is still that child's and
/// not a reused pid's. `None` once it was reaped. `f` must not call back
/// into the reaper.
pub(crate) fn while_unreaped<R>(pid: libc::pid_t, f: impl FnOnce() -> R) -> Option<R> {
    let r = reaper().ok()?;
    let children = r.children.lock().unwrap_or_else(|e| e.into_inner());
    if !children.contains_key(&pid) {
        return None;
    }
    let out = f();
    drop(children);
    Some(out)
}

/// SIGKILL to `pid` after `delay` unless it has exited by then.
pub(crate) fn kill_after(pid: libc::pid_t, delay: Duration) {
    let Ok(r) = reaper() else { return };
    let ms = delay.as_millis().min(isize::MAX as u128) as isize;
    let _ = r.kq.apply(&[kevent(
        pid as usize,
        libc::EVFILT_TIMER,
        libc::EV_ADD | libc::EV_ONESHOT,
        0,
        ms,
    )]);
}

fn cancel_timers(r: &Reaper, pid: libc::pid_t) {
    for ident in [pid as usize, pid as usize | POLL] {
        let _ =
            r.kq.apply(&[kevent(ident, libc::EVFILT_TIMER, libc::EV_DELETE, 0, 0)]);
    }
}

/// `waitpid(pid, WNOHANG)`: `None` while the child is not waitable yet,
/// `Some(None)` if someone else reaped it (the host app called
/// `waitpid(-1)` or ignores SIGCHLD), `Some(Some(status))` once reaped.
fn try_reap(pid: libc::pid_t) -> Option<Option<ExitStatus>> {
    let mut status = 0;
    loop {
        // SAFETY: `status` is a valid out pointer.
        let ret = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
        if ret == pid {
            return Some(Some(ExitStatus::from_raw(status)));
        }
        if ret == 0 {
            return None;
        }
        if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
            continue;
        }
        return Some(None);
    }
}

impl Reaper {
    fn run(&self) {
        let mut events = vec![kevent(0, 0, 0, 0, 0); 32];
        loop {
            let n = match self.kq.wait(&mut events, None) {
                Ok(n) => n,
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
            };
            for ev in &events[..n] {
                let pid = (ev.ident & !POLL) as libc::pid_t;
                match ev.filter {
                    libc::EVFILT_PROC => self.exited(pid),
                    libc::EVFILT_TIMER if ev.ident & POLL != 0 => self.exited(pid),
                    libc::EVFILT_TIMER => {
                        signal(pid, libc::SIGKILL, true);
                    }
                    _ => {}
                }
            }
        }
    }

    /// The child exited (or may have): reap it if it is waitable, else poll.
    fn exited(&self, pid: libc::pid_t) {
        let mut children = self.children.lock().unwrap_or_else(|e| e.into_inner());
        if !children.contains_key(&pid) {
            cancel_timers(self, pid);
            return;
        }
        match try_reap(pid) {
            None => arm_poll(self, pid),
            Some(status) => {
                cancel_timers(self, pid);
                let cb = children.remove(&pid);
                drop(children);
                if let Some(cb) = cb {
                    cb(status);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::spawn;
    use std::os::fd::AsRawFd;
    use std::sync::mpsc;
    use std::time::Instant;

    /// A child stuck in exit because its last output is not read must not
    /// make `watch` wait for it.
    #[test]
    fn watch_does_not_wait_for_an_exiting_child() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "printf hello"]);
        let pair = spawn::open_pty(crate::WindowSize::new(80, 24)).unwrap();
        let pid = spawn::spawn(&cmd.prepare().unwrap(), &pair.slave_path).unwrap();
        drop(pair.slave);
        std::thread::sleep(Duration::from_millis(200));
        let (tx, rx) = mpsc::channel();
        let t = Instant::now();
        watch(pid, Box::new(move |status| tx.send(status).unwrap())).unwrap();
        assert!(
            t.elapsed() < Duration::from_millis(50),
            "watch blocked {:?}",
            t.elapsed()
        );
        // Drain the output; the child can then finish exiting.
        let fd = pair.master.as_raw_fd();
        let mut buf = [0u8; 4096];
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(status) = rx.try_recv() {
                assert_eq!(status.and_then(|s| s.code()), Some(0));
                break;
            }
            assert!(Instant::now() < deadline, "child never reaped");
            crate::sys::set_nonblocking(fd, true).unwrap();
            let _ = crate::sys::read(fd, buf.as_mut_ptr(), buf.len());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Lookups by a child's pid run only until it is reaped.
    #[test]
    fn while_unreaped_stops_at_reaping() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "read x"]);
        let pair = spawn::open_pty(crate::WindowSize::new(80, 24)).unwrap();
        let pid = spawn::spawn(&cmd.prepare().unwrap(), &pair.slave_path).unwrap();
        drop(pair.slave);
        let (tx, rx) = mpsc::channel();
        watch(pid, Box::new(move |status| tx.send(status).unwrap())).unwrap();
        assert_eq!(while_unreaped(pid, || 7), Some(7));
        // SAFETY: our own unreaped child.
        unsafe { libc::kill(pid, libc::SIGKILL) };
        rx.recv_timeout(Duration::from_secs(5)).expect("child never reaped");
        assert_eq!(while_unreaped(pid, || 7), None);
        // Never ours.
        assert_eq!(while_unreaped(std::process::id() as libc::pid_t, || 7), None);
    }
}
