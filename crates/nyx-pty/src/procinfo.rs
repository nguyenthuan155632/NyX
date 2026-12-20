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
    let info = unsafe { info.assume_init() };
    let pgrp = info.e_tpgid as libc::pid_t;
    (pgrp > 0).then_some(pgrp)
}
