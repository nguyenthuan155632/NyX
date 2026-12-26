//! Thin wrappers over the system calls this crate uses: descriptors, kqueue,
//! thread QoS and the few libSystem functions the `libc` crate does not bind.

use std::ffi::{CStr, CString, c_char, c_int};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::ptr;
use std::time::Duration;

// Functions from libSystem that the `libc` crate does not declare.
unsafe extern "C" {
    fn ptsname_r(fd: c_int, buf: *mut c_char, len: libc::size_t) -> c_int;
    fn pthread_set_qos_class_self_np(class: libc::c_uint, relative_priority: c_int) -> c_int;
}

/// `QOS_CLASS_USER_INTERACTIVE` from `<sys/qos.h>`.
const QOS_CLASS_USER_INTERACTIVE: libc::c_uint = 0x21;

/// Current `errno` as an `io::Error`.
pub fn last_error() -> io::Error {
    io::Error::last_os_error()
}

/// Turns a `-1` return value into the current `errno`.
pub fn check(ret: c_int) -> io::Result<c_int> {
    if ret == -1 {
        Err(last_error())
    } else {
        Ok(ret)
    }
}

/// Runs `f` again while it fails with EINTR.
pub fn retry<T: PartialEq + From<i8> + Copy>(mut f: impl FnMut() -> T) -> T {
    loop {
        let ret = f();
        if ret != T::from(-1) || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return ret;
        }
    }
}

/// Raises the calling thread to user-interactive QoS. Terminal output is what
/// the user is looking at, and on Apple silicon a lower class may land the
/// thread on an efficiency core that cannot keep up with the PTY.
pub fn set_interactive_qos() {
    // SAFETY: only changes the scheduling class of the calling thread.
    unsafe {
        pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
    }
}

/// Path of the slave side of the PTY whose master is `fd`.
pub fn ptsname(fd: RawFd) -> io::Result<CString> {
    let mut buf = [0 as c_char; 128];
    // SAFETY: `buf` is valid for `buf.len()` bytes and ptsname_r writes a NUL
    // terminated string of at most that many bytes.
    let ret = unsafe { ptsname_r(fd, buf.as_mut_ptr(), buf.len()) };
    if ret != 0 {
        return Err(io::Error::from_raw_os_error(ret));
    }
    // SAFETY: ptsname_r succeeded, so `buf` holds a NUL terminated string.
    Ok(unsafe { CStr::from_ptr(buf.as_ptr()) }.to_owned())
}

/// Sets or clears O_NONBLOCK on `fd`.
pub fn set_nonblocking(fd: RawFd, on: bool) -> io::Result<()> {
    // SAFETY: fcntl on a descriptor the caller owns; no pointers involved.
    unsafe {
        let flags = check(libc::fcntl(fd, libc::F_GETFL))?;
        let flags = if on {
            flags | libc::O_NONBLOCK
        } else {
            flags & !libc::O_NONBLOCK
        };
        check(libc::fcntl(fd, libc::F_SETFL, flags))?;
    }
    Ok(())
}

/// Sets FD_CLOEXEC on `fd`.
pub fn set_cloexec(fd: RawFd) -> io::Result<()> {
    // SAFETY: fcntl on a descriptor the caller owns; no pointers involved.
    unsafe {
        let flags = check(libc::fcntl(fd, libc::F_GETFD))?;
        check(libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC))?;
    }
    Ok(())
}

/// A kqueue. The descriptor is close-on-exec (kqueues are never inherited
/// across fork on macOS anyway).
pub struct Kqueue {
    fd: OwnedFd,
}

/// One kernel event, as returned by [`Kqueue::wait`].
pub type Kevent = libc::kevent;

pub fn kevent(ident: usize, filter: i16, flags: u16, fflags: u32, data: isize) -> Kevent {
    Kevent {
        ident,
        filter,
        flags,
        fflags,
        data,
        udata: ptr::null_mut(),
    }
}

impl Kqueue {
    pub fn new() -> io::Result<Self> {
        // SAFETY: kqueue() takes no arguments and returns a new descriptor.
        let fd = check(unsafe { libc::kqueue() })?;
        // SAFETY: `fd` was just returned by kqueue() and is owned by no one else.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        set_cloexec(fd.as_raw_fd())?;
        Ok(Self { fd })
    }

    /// Applies `changes` without waiting for events. With EV_RECEIPT set on a
    /// change, its error (if any) is returned instead of being dropped.
    pub fn apply(&self, changes: &[Kevent]) -> io::Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut receipts = vec![kevent(0, 0, 0, 0, 0); changes.len()];
        let receipt = changes.iter().all(|c| c.flags & libc::EV_RECEIPT != 0);
        // SAFETY: both arrays are valid for the lengths passed; a zero timeout
        // makes the call return at once.
        let n = retry(|| unsafe {
            let zero = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            libc::kevent(
                self.fd.as_raw_fd(),
                changes.as_ptr(),
                changes.len() as c_int,
                if receipt {
                    receipts.as_mut_ptr()
                } else {
                    ptr::null_mut()
                },
                if receipt { receipts.len() as c_int } else { 0 },
                &zero,
            )
        });
        check(n)?;
        if receipt {
            for ev in &receipts[..n as usize] {
                if ev.flags & libc::EV_ERROR != 0 && ev.data != 0 {
                    return Err(io::Error::from_raw_os_error(ev.data as i32));
                }
            }
        }
        Ok(())
    }

    /// Waits for events, at most `timeout` (forever when `None`). Returns the
    /// number of events written to `out`; 0 on timeout or interruption.
    pub fn wait(&self, out: &mut [Kevent], timeout: Option<Duration>) -> io::Result<usize> {
        let ts = timeout.map(|t| libc::timespec {
            tv_sec: t.as_secs().min(i64::MAX as u64) as libc::time_t,
            tv_nsec: t.subsec_nanos() as libc::c_long,
        });
        let ts_ptr = ts
            .as_ref()
            .map_or(ptr::null(), |t| t as *const libc::timespec);
        // SAFETY: `out` is valid for `out.len()` events; `ts_ptr` is null or
        // points to `ts`, which lives until the call returns.
        let n = unsafe {
            libc::kevent(
                self.fd.as_raw_fd(),
                ptr::null(),
                0,
                out.as_mut_ptr(),
                out.len() as c_int,
                ts_ptr,
            )
        };
        if n == -1 {
            let err = last_error();
            if err.kind() == io::ErrorKind::Interrupted {
                return Ok(0);
            }
            return Err(err);
        }
        Ok(n as usize)
    }

    /// Adds an EVFILT_USER event with identifier `ident`, cleared on delivery.
    pub fn add_user(&self, ident: usize) -> io::Result<()> {
        self.apply(&[kevent(
            ident,
            libc::EVFILT_USER,
            libc::EV_ADD | libc::EV_CLEAR | libc::EV_RECEIPT,
            0,
            0,
        )])
    }

    /// Fires the EVFILT_USER event `ident`, waking a thread in [`wait`].
    pub fn trigger(&self, ident: usize) {
        let _ = self.apply(&[kevent(ident, libc::EVFILT_USER, 0, libc::NOTE_TRIGGER, 0)]);
    }
}

/// `read(2)` into `buf`.
pub fn read(fd: RawFd, buf: *mut u8, len: usize) -> isize {
    // SAFETY: the caller guarantees `buf` is valid for writes of `len` bytes.
    retry(|| unsafe { libc::read(fd, buf.cast(), len) })
}

/// `write(2)` from `buf`.
pub fn write(fd: RawFd, buf: &[u8]) -> isize {
    // SAFETY: `buf` is valid for reads of `buf.len()` bytes.
    retry(|| unsafe { libc::write(fd, buf.as_ptr().cast(), buf.len()) })
}

/// Foreground process group of the terminal whose master is `fd`.
pub fn foreground(fd: RawFd) -> Option<libc::pid_t> {
    // SAFETY: tcgetpgrp on a descriptor the caller owns.
    let pgrp = unsafe { libc::tcgetpgrp(fd) };
    (pgrp > 0).then_some(pgrp)
}

/// Bytes written to the master `fd` that no program has read. In a terminal
/// that hands over whole lines (see [`hands_over_lines`]), of those only.
pub fn unread(fd: RawFd) -> usize {
    let mut n: c_int = 0;
    // SAFETY: FIONREAD writes one int to `n`.
    let ok = unsafe { libc::ioctl(fd, libc::FIONREAD, &raw mut n) } == 0;
    if ok {
        usize::try_from(n).unwrap_or(0)
    } else {
        0
    }
}

/// Discards what [`unread`] counts, and the start of a line. What programs
/// printed stays.
pub fn discard_unread(fd: RawFd) {
    // SAFETY: tcflush on a descriptor the caller owns.
    unsafe { libc::tcflush(fd, libc::TCIFLUSH) };
}

/// Whether the terminal whose master is `fd` edits lines itself and hands
/// over whole ones, as it does for a program that asked for nothing else.
pub fn hands_over_lines(fd: RawFd) -> bool {
    let mut modes = std::mem::MaybeUninit::<libc::termios>::zeroed();
    // SAFETY: tcgetattr fills in the whole structure when it succeeds, and it
    // is all zeros, which is valid for it, before.
    let modes = unsafe {
        libc::tcgetattr(fd, modes.as_mut_ptr());
        modes.assume_init()
    };
    modes.c_lflag & libc::ICANON != 0
}

/// Number of descriptors open in this process (for tests and diagnostics).
pub fn open_fd_count() -> usize {
    std::fs::read_dir("/dev/fd").map_or(0, |d| d.count().saturating_sub(1))
}
