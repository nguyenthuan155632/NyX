//! Facts about processes the UI shows: working directory and name. Each is a
//! system call or two, cheap enough for the UI thread.

use std::ffi::{CStr, OsStr};
use std::mem::{MaybeUninit, size_of};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

/// Short name of process `pid` (`proc_name`, at most 32 bytes).
pub fn process_name(pid: libc::pid_t) -> Option<String> {
    let mut buf = [0u8; 2 * libc::MAXCOMLEN + 1];
    // SAFETY: `buf` is valid for `buf.len()` bytes; the call returns the
    // number of bytes written.
    let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

/// Path of the executable process `pid` runs (`proc_pidpath`).
pub fn process_path(pid: libc::pid_t) -> Option<PathBuf> {
    let mut buf = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `buf` is valid for `buf.len()` bytes; the call returns the
    // number of bytes written.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    let path = PathBuf::from(OsStr::from_bytes(buf.get(..usize::try_from(n).ok()?)?));
    (n > 0 && path.is_absolute()).then_some(path)
}

/// A buffer smaller than this is one tried first, which may be too small.
const SMALL_ARGS_LIMIT: usize = 64 << 10;

/// Most arguments read by [`process_args`].
const MAX_ARGS: usize = 64;

/// Arguments of process `pid`, its program name first (`KERN_PROCARGS2`),
/// at most 64. `None` if the process is gone or belongs to another user.
/// Cheap enough for the UI thread: a small buffer is tried first.
pub fn process_args(pid: libc::pid_t) -> Option<Vec<String>> {
    static ARG_MAX: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    if let Some(args) = procargs(pid, 16 << 10) {
        return Some(args);
    }
    let size = *ARG_MAX.get_or_init(|| {
        let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
        let mut max: libc::c_int = 0;
        let mut len = size_of::<libc::c_int>();
        // SAFETY: `max` is valid for `len` bytes, the size of the value.
        let ok = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                2,
                (&raw mut max).cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        } == 0;
        if ok && max > 0 { max as usize } else { 1 << 20 }
    });
    procargs(pid, size)
}

/// [`process_args`] with a buffer of `size` bytes; `None` too when that is
/// too small.
fn procargs(pid: libc::pid_t, size: usize) -> Option<Vec<String>> {
    let mut buf = vec![0u8; size];
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut len = buf.len();
    // SAFETY: `buf` is valid for `len` bytes; the kernel writes at most
    // that many and sets `len` to how many it wrote.
    let ok = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    } == 0;
    // A buffer filled to the end may hold only part of the arguments and
    // the environment (the kernel then gives their end, not their start).
    // (The largest buffer there is holds them all, however full.)
    if !ok || (len >= size && size < SMALL_ARGS_LIMIT) {
        return None;
    }
    parse_procargs(buf.get(..len)?)
}

/// The arguments in a `KERN_PROCARGS2` buffer: the count, the executable's
/// path, NUL padding, then the arguments, each ending in a NUL.
fn parse_procargs(buf: &[u8]) -> Option<Vec<String>> {
    let argc = i32::from_ne_bytes(buf.get(..4)?.try_into().ok()?);
    let argc = usize::try_from(argc).ok()?;
    let rest = &buf[4..];
    let exe_end = rest.iter().position(|&b| b == 0)?;
    let start = exe_end + rest[exe_end..].iter().position(|&b| b != 0)?;
    let args = rest[start..]
        .split(|&b| b == 0)
        .take(argc.min(MAX_ARGS))
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    Some(args)
}

/// Current working directory of process `pid`. `None` if the process is gone
/// or belongs to another user (root-owned `login`, for instance).
pub fn process_cwd(pid: libc::pid_t) -> Option<PathBuf> {
    let mut info = MaybeUninit::<libc::proc_vnodepathinfo>::zeroed();
    let size = size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
    // SAFETY: `info` is valid for `size` bytes, the size of the structure
    // this flavor fills in.
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if n != size {
        return None;
    }
    // SAFETY: proc_pidinfo filled in the whole structure.
    let info = unsafe { info.assume_init() };
    let raw = &info.pvi_cdir.vip_path;
    // SAFETY: `vip_path` is MAXPATHLEN contiguous `c_char`s laid out as
    // 32 x 32; viewing it as one byte slice of the same size is sound.
    let bytes = unsafe { std::slice::from_raw_parts(raw.as_ptr().cast::<u8>(), size_of_val(raw)) };
    let path = CStr::from_bytes_until_nul(bytes).ok()?;
    let path = PathBuf::from(OsStr::from_bytes(path.to_bytes()));
    path.is_absolute().then_some(path)
}

/// Children of `pid`, at most 64.
pub fn child_pids(pid: libc::pid_t) -> Vec<libc::pid_t> {
    let mut pids = [0 as libc::pid_t; 64];
    // SAFETY: the buffer is valid for its size in bytes; the call returns
    // how many pids it wrote.
    let n = unsafe {
        libc::proc_listchildpids(
            pid,
            pids.as_mut_ptr().cast(),
            size_of_val(&pids) as libc::c_int,
        )
    };
    pids[..n.clamp(0, 64) as usize]
        .iter()
        .copied()
        .filter(|&p| p > 0)
        .collect()
}

/// Live members of process group `pgrp`, at most 64, its leader first when
/// it is one of them.
pub fn group_pids(pgrp: libc::pid_t) -> Vec<libc::pid_t> {
    let mut pids = [0 as libc::pid_t; 64];
    // SAFETY: the buffer is valid for its size in bytes; the call returns
    // how many pids it wrote.
    let n = unsafe {
        libc::proc_listpgrppids(
            pgrp,
            pids.as_mut_ptr().cast(),
            size_of_val(&pids) as libc::c_int,
        )
    };
    let mut pids: Vec<_> = pids[..n.clamp(0, 64) as usize]
        .iter()
        .copied()
        .filter(|&p| p > 0)
        .collect();
    pids.sort_by_key(|&p| p != pgrp);
    pids
}

/// Name of process group `pgrp`: its leader's, or while the leader is gone
/// (`cat big | less` once `cat` is done) that of another live member.
pub fn group_name(pgrp: libc::pid_t) -> Option<String> {
    process_name(pgrp).or_else(|| group_pids(pgrp).into_iter().find_map(process_name))
}

/// Foreground process group of the controlling terminal of `pid`'s session.
pub fn terminal_pgrp(pid: libc::pid_t) -> Option<libc::pid_t> {
    let pgrp = bsd_info(pid)?.e_tpgid as libc::pid_t;
    (pgrp > 0).then_some(pgrp)
}

/// Whether `pid` has exited and waits to be reaped (or is gone).
pub fn is_zombie(pid: libc::pid_t) -> bool {
    bsd_info(pid).is_none_or(|info| info.pbi_status == libc::SZOMB)
}

/// When process `pid` started, in seconds and microseconds. With its number
/// this tells it from a later one that was given the same number.
pub fn process_started(pid: libc::pid_t) -> Option<(u64, u64)> {
    bsd_info(pid).map(|info| (info.pbi_start_tvsec, info.pbi_start_tvusec))
}

/// Whether process `pid` is the one that `started` then, and has not exited.
pub(crate) fn runs(pid: libc::pid_t, started: (u64, u64)) -> bool {
    bsd_info(pid).is_some_and(|info| {
        info.pbi_status != libc::SZOMB && (info.pbi_start_tvsec, info.pbi_start_tvusec) == started
    })
}

/// The process that `pid` is a child of; 1 (launchd) once that has ended.
pub fn process_parent(pid: libc::pid_t) -> Option<libc::pid_t> {
    bsd_info(pid).map(|info| info.pbi_ppid as libc::pid_t)
}

fn bsd_info(pid: libc::pid_t) -> Option<libc::proc_bsdinfo> {
    let mut info = MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: `info` is valid for `size` bytes, the size of the structure
    // this flavor fills in.
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if n != size {
        return None;
    }
    // SAFETY: proc_pidinfo filled in the whole structure.
    Some(unsafe { info.assume_init() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_arguments() {
        let args = process_args(std::process::id() as libc::pid_t).expect("own arguments");
        let mine: Vec<String> = std::env::args().take(MAX_ARGS).collect();
        assert_eq!(args, mine);
        // Past the small buffer, the whole of them.
        let long = "x".repeat(40 << 10);
        let mut child = std::process::Command::new("/bin/sleep").arg("30").arg(&long).spawn().unwrap();
        let mut got = None;
        for _ in 0..200 {
            got = process_args(child.id() as libc::pid_t).filter(|a| a.len() == 3);
            if got.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(got, Some(vec!["/bin/sleep".to_string(), "30".into(), long]));
        assert!(process_args(-1).is_none());
    }

    #[test]
    fn processes_differ_in_when_they_started() {
        let own = std::process::id() as libc::pid_t;
        let started = process_started(own).expect("own start");
        assert_eq!(process_started(own), Some(started));
        let mut child = std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let later = process_started(child.id() as libc::pid_t);
        let _ = child.kill();
        let _ = child.wait();
        assert!(later.is_some_and(|later| later > started), "{later:?} {started:?}");
        assert_eq!(process_started(-1), None);
    }

    #[test]
    fn a_child_has_its_parent() {
        let mut child = std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let parent = process_parent(child.id() as libc::pid_t);
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(parent, Some(std::process::id() as libc::pid_t));
        assert_eq!(process_parent(-1), None);
    }

    #[test]
    fn odd_buffers() {
        let mut buf = 2i32.to_ne_bytes().to_vec();
        buf.extend_from_slice(b"/bin/x\0\0\0x\0-y\0HOME=/h\0");
        assert_eq!(parse_procargs(&buf), Some(vec!["x".into(), "-y".into()]));
        for cut in 0..buf.len() {
            let _ = parse_procargs(&buf[..cut]);
        }
        assert_eq!(parse_procargs(&(-1i32).to_ne_bytes()), None);
    }
}
