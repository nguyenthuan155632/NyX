//! Facts about processes the UI shows: working directory and name. Each is a
//! system call or two, cheap enough for the UI thread.

use std::ffi::{CStr, OsStr, OsString};
use std::mem::{MaybeUninit, size_of};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

/// The buffer tried first.
const SMALL_ARGS: usize = 16 << 10;

/// Most arguments read by [`process_args`].
const MAX_ARGS: usize = 64;

/// Arguments of process `pid`, its program name first (`KERN_PROCARGS2`),
/// at most 64. `None` if the process is gone or belongs to another user.
/// Cheap enough for the UI thread: a small buffer is tried first.
pub fn process_args(pid: libc::pid_t) -> Option<Vec<String>> {
    procargs(pid, SMALL_ARGS).or_else(|| procargs(pid, arg_max()))
}

/// The most bytes that the arguments and variables of a process take.
fn arg_max() -> usize {
    static ARG_MAX: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *ARG_MAX.get_or_init(|| {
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
    })
}

/// [`process_args`] with a buffer of `size` bytes; `None` too when that is
/// too small.
fn procargs(pid: libc::pid_t, size: usize) -> Option<Vec<String>> {
    parse_procargs(&procargs_raw(pid, size)?)
}

/// What `KERN_PROCARGS2` says of process `pid`, as for [`procargs`].
fn procargs_raw(pid: libc::pid_t, size: usize) -> Option<Vec<u8>> {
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
    buf.truncate(len);
    Some(buf)
}

/// The variables called `names` that process `pid` was started with, in their
/// order. `None` if the process is gone or belongs to another user; the system
/// says of none of its own programs, as `/bin/zsh`, what theirs are.
pub fn process_env<const N: usize>(pid: libc::pid_t, names: [&str; N]) -> Option<[Option<OsString>; N]> {
    let buf = procargs_raw(pid, SMALL_ARGS).or_else(|| procargs_raw(pid, arg_max()))?;
    parse_procenv(&buf, names)
}

/// The variables called `names` in a `KERN_PROCARGS2` buffer, where they come
/// after the arguments as `NAME=value`, each ending in a NUL.
fn parse_procenv<const N: usize>(buf: &[u8], names: [&str; N]) -> Option<[Option<OsString>; N]> {
    let (argc, args) = procargs_start(buf)?;
    let vars: Vec<&[u8]> = args.split(|&b| b == 0).skip(argc).take_while(|var| !var.is_empty()).collect();
    Some(names.map(|name| {
        let value = vars.iter().find_map(|var| var.strip_prefix(name.as_bytes())?.strip_prefix(b"="))?;
        Some(OsStr::from_bytes(value).to_os_string())
    }))
}

/// The arguments in a `KERN_PROCARGS2` buffer: the count, the executable's
/// path, NUL padding, then the arguments, each ending in a NUL.
fn parse_procargs(buf: &[u8]) -> Option<Vec<String>> {
    let (argc, args) = procargs_start(buf)?;
    let args = args
        .split(|&b| b == 0)
        .take(argc.min(MAX_ARGS))
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    Some(args)
}

/// How many arguments there are in a `KERN_PROCARGS2` buffer, and the buffer
/// from the first of them on.
fn procargs_start(buf: &[u8]) -> Option<(usize, &[u8])> {
    let argc = i32::from_ne_bytes(buf.get(..4)?.try_into().ok()?);
    let argc = usize::try_from(argc).ok()?;
    let rest = &buf[4..];
    let exe_end = rest.iter().position(|&b| b == 0)?;
    let start = exe_end + rest[exe_end..].iter().position(|&b| b != 0)?;
    Some((argc, &rest[start..]))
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

/// The process has run a program since it was forked (`PROC_FLAG_EXEC`).
const RAN: u32 = 0x4000;

/// Whether what process `pid` is called says nothing yet of what it will be:
/// it was forked less than `soon` ago and is still a copy of the one that did
/// it, or the system is loading a program for it. Then its name and its path
/// are those of before, and its arguments cannot be read, for some 0.2 ms.
/// False for one that has ended, and for another user's, whose arguments can
/// never be read.
pub fn is_starting(pid: libc::pid_t, soon: Duration) -> bool {
    let Some(info) = bsd_info(pid).filter(|info| info.pbi_status != libc::SZOMB) else {
        return false;
    };
    let began = Duration::new(info.pbi_start_tvsec, info.pbi_start_tvusec as u32 * 1000);
    // A clock that was set back makes it start later than now: soon, too.
    let is_new = || SystemTime::now().duration_since(UNIX_EPOCH).is_ok_and(|now| now.saturating_sub(began) < soon);
    // It may have ended before its arguments were asked for.
    info.pbi_flags & RAN == 0 && is_new() || process_args(pid).is_none() && !is_zombie(pid)
}

/// The process that `pid` is a child of; 1 (launchd) once that has ended.
pub fn process_parent(pid: libc::pid_t) -> Option<libc::pid_t> {
    bsd_info(pid).map(|info| info.pbi_ppid as libc::pid_t)
}

/// The device number of the terminal of process `pid`, if it has one.
pub fn process_terminal(pid: libc::pid_t) -> Option<u64> {
    bsd_info(pid).map(|info| info.e_tdev).filter(|&dev| dev != u32::MAX).map(u64::from)
}

/// All processes there are.
pub fn all_pids() -> Vec<libc::pid_t> {
    // SAFETY: with no buffer it only says how many there are.
    let most = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    // Some more, for those that start meanwhile.
    let mut pids = vec![0 as libc::pid_t; most.max(0) as usize + 64];
    // SAFETY: the buffer is valid for its size in bytes; the call returns how
    // many pids it wrote.
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size_of_val(pids.as_slice()) as libc::c_int) };
    pids.truncate(n.max(0) as usize);
    pids.retain(|&pid| pid > 0);
    pids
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
    fn variables_and_terminal_of_a_process() {
        let pid = std::process::id() as libc::pid_t;
        let set = std::env::vars_os().find(|(name, _)| name == "PATH").unwrap().1;
        assert_eq!(process_env(pid, ["PATH", "NYX_NOT_SET"]), Some([Some(set), None]));
        assert!(all_pids().contains(&pid));
        assert_eq!(process_env(99_999_999, ["PATH"]), None);
        assert_eq!(process_terminal(99_999_999), None);
        // An argument that looks like one is none, and the strings that the
        // kernel has after the variables are not read.
        let mut buf = 2i32.to_ne_bytes().to_vec();
        buf.extend(b"/bin/x\0\0\0x\0A=argument\0A=b c=d\0AB=2\0\0B=kernel\0");
        assert_eq!(parse_procenv(&buf, ["A", "AB", "B"]), Some([Some("b c=d".into()), Some("2".into()), None]));
    }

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
    fn a_process_is_starting_until_it_is_what_it_was_started_as() {
        use std::io::{Read, Write};
        use std::os::unix::process::CommandExt;
        const HOUR: Duration = Duration::from_secs(3600);
        let own = std::process::id() as libc::pid_t;
        assert!(!is_starting(own, HOUR) && !is_starting(-1, HOUR) && !is_starting(1, HOUR));
        for round in 0..20 {
            let (mut says, told) = std::io::pipe().unwrap();
            let (go, mut lets) = std::io::pipe().unwrap();
            let mut command = std::process::Command::new("/bin/sh");
            command.arg0("editor").args(["-c", "sleep 30; :"]);
            // It says its number and stays a copy of this process until it is
            // told to go on, or is ended: nobody does once the test failed.
            // SAFETY: alarm, getpid, write and read may be called after a fork.
            unsafe {
                command.pre_exec(move || {
                    libc::alarm(30);
                    (&told).write_all(&libc::getpid().to_ne_bytes())?;
                    (&go).read_exact(&mut [0])
                });
            }
            let started = std::thread::spawn(move || command.spawn().unwrap());
            let mut pid = [0; 4];
            says.read_exact(&mut pid).unwrap();
            let pid = i32::from_ne_bytes(pid);
            assert!(is_starting(pid, HOUR), "round {round}: it is a copy");
            assert!(!is_starting(pid, Duration::ZERO), "round {round}: for so long that it is to stay one");
            lets.write_all(&[0]).unwrap();
            // Whenever it is looked at, it is known or seen to be starting. And
            // `/bin/sh` loads the shell that it stands for.
            let known = || process_args(pid).is_some_and(|args| args[0] == "editor");
            let stands = || process_path(pid) == Some("/bin/sh".into());
            let by = std::time::Instant::now() + Duration::from_secs(20);
            loop {
                assert!(std::time::Instant::now() < by, "round {round}: it never was");
                let (before, starting) = (known(), is_starting(pid, HOUR));
                assert!(before || starting || known(), "round {round}");
                if before && !starting && !stands() {
                    break;
                }
            }
            let mut child = started.join().unwrap();
            let _ = child.kill();
            let _ = child.wait();
            assert!(!is_starting(pid, HOUR), "round {round}: it is gone");
        }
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
