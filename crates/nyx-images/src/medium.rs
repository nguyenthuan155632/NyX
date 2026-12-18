//! Reading image data named by a kitty transmission: a file (`t=f`), a
//! temporary file (`t=t`) or a POSIX shared memory object (`t=s`).

use std::path::{Path, PathBuf};

use crate::kitty::Command;

/// Reads the data named by `name` (the decoded payload) for `cmd`, at most
/// `limit` bytes.
pub fn read(cmd: &Command, name: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let name = std::str::from_utf8(name).map_err(|_| "EINVAL:bad file name")?;
    if name.is_empty() || name.contains('\0') {
        return Err("EINVAL:bad file name".into());
    }
    let want = if cmd.size == 0 {
        limit
    } else {
        (cmd.size as usize).min(limit)
    };
    let offset = cmd.offset as u64;
    match cmd.medium {
        b'f' => read_file(Path::new(name), offset, want, limit),
        b't' => {
            let path = Path::new(name);
            // Only files that are plainly meant to be handed over (and then
            // deleted) may be read and deleted.
            if !name.contains("tty-graphics-protocol") || !in_temp_dir(path) {
                return Err("EPERM:not a temporary file".into());
            }
            let result = read_file(path, offset, want, limit);
            let _ = std::fs::remove_file(path);
            result
        }
        b's' => shm::read(name, offset, want, limit),
        m => Err(format!("EINVAL:unknown transmission medium {}", m as char)),
    }
}

fn read_file(path: &Path, offset: u64, want: usize, limit: usize) -> Result<Vec<u8>, String> {
    use std::io::{Read, Seek, SeekFrom};
    let denied = ["/proc", "/sys", "/dev"];
    let canonical = path.canonicalize().map_err(|e| format!("EBADF:{e}"))?;
    if denied.iter().any(|d| canonical.starts_with(d)) {
        return Err("EPERM:not a regular file".into());
    }
    // Checked before opening so that FIFOs and devices never block the parser.
    let meta = std::fs::metadata(&canonical).map_err(|e| format!("EBADF:{e}"))?;
    if !meta.is_file() {
        return Err("EPERM:not a regular file".into());
    }
    if meta.len() > offset.saturating_add(limit as u64) && want == limit {
        return Err("EFBIG:file too large".into());
    }
    let mut file = std::fs::File::open(&canonical).map_err(|e| format!("EBADF:{e}"))?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| format!("EBADF:{e}"))?;
    let mut data = Vec::new();
    file.take(want as u64)
        .read_to_end(&mut data)
        .map_err(|e| format!("EBADF:{e}"))?;
    Ok(data)
}

/// Directories temporary files may be in, resolved (so `/tmp` and
/// `/private/tmp` on macOS are the same place).
fn temp_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        std::env::temp_dir(),
        PathBuf::from("/tmp"),
        PathBuf::from("/var/tmp"),
        PathBuf::from("/dev/shm"),
    ];
    if let Some(dir) = std::env::var_os("TMPDIR") {
        dirs.push(PathBuf::from(dir));
    }
    dirs.into_iter()
        .filter_map(|d| d.canonicalize().ok())
        .collect()
}

fn in_temp_dir(path: &Path) -> bool {
    let Ok(canonical) = path.canonicalize() else {
        return false;
    };
    let Some(parent) = canonical.parent() else {
        return false;
    };
    temp_dirs().iter().any(|d| parent.starts_with(d))
}

#[cfg(unix)]
mod shm {
    use std::ffi::CString;

    /// Reads and unlinks a POSIX shared memory object.
    pub fn read(name: &str, offset: u64, want: usize, limit: usize) -> Result<Vec<u8>, String> {
        let cname = CString::new(name).map_err(|_| "EINVAL:bad name")?;
        // SAFETY: `cname` is a valid NUL-terminated string; the call has no
        // other preconditions.
        let fd = unsafe { libc::shm_open(cname.as_ptr(), libc::O_RDONLY) };
        if fd < 0 {
            return Err(format!("EBADF:{}", std::io::Error::last_os_error()));
        }
        let result = read_fd(fd, offset, want, limit);
        // SAFETY: `fd` was opened above and is not used after this; unlinking
        // a name has no memory safety preconditions.
        unsafe {
            libc::close(fd);
            libc::shm_unlink(cname.as_ptr());
        }
        result
    }

    fn read_fd(fd: libc::c_int, offset: u64, want: usize, limit: usize) -> Result<Vec<u8>, String> {
        // SAFETY: `stat` is plain data, so all zeroes is a valid value.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: `fd` is open and `st` is a valid, writable stat buffer.
        if unsafe { libc::fstat(fd, &mut st) } != 0 {
            return Err(format!("EBADF:{}", std::io::Error::last_os_error()));
        }
        let size = st.st_size.max(0) as u64;
        if offset >= size {
            return Err("ENODATA:offset past end".into());
        }
        let len = ((size - offset) as usize).min(want);
        if len > limit {
            return Err("EFBIG:shared memory too large".into());
        }
        let total = offset as usize + len;
        // SAFETY: mapping `total` bytes (at most the object's size) of an open
        // descriptor read-only; the result is checked against MAP_FAILED
        // before use.
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                total,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(format!("EBADF:{}", std::io::Error::last_os_error()));
        }
        // SAFETY: the mapping is `total` bytes long and readable, and
        // `offset + len == total`; the slice is copied out before the mapping
        // is removed.
        let data =
            unsafe { std::slice::from_raw_parts((ptr as *const u8).add(offset as usize), len) }
                .to_vec();
        // SAFETY: `ptr` and `total` are exactly what mmap returned and was
        // given.
        unsafe { libc::munmap(ptr, total) };
        Ok(data)
    }
}

#[cfg(not(unix))]
mod shm {
    pub fn read(_: &str, _: u64, _: usize, _: usize) -> Result<Vec<u8>, String> {
        Err("EINVAL:shared memory is not supported here".into())
    }
}
