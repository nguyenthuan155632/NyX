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
    let (mut file, meta) = open_regular(&canonical)?;
    if meta.len() > offset.saturating_add(limit as u64) && want == limit {
        return Err("EFBIG:file too large".into());
    }
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| format!("EBADF:{e}"))?;
    let mut data = Vec::new();
    file.take(want as u64)
        .read_to_end(&mut data)
        .map_err(|e| format!("EBADF:{e}"))?;
    Ok(data)
}

/// Opens `path` without blocking and checks what was opened, through the
/// descriptor: a FIFO or device swapped in after the path was checked can
/// neither block the parser nor be read, and a symlink swapped in is refused.
fn open_regular(path: &Path) -> Result<(std::fs::File, std::fs::Metadata), String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = options.open(path).map_err(|e| format!("EBADF:{e}"))?;
    let meta = file.metadata().map_err(|e| format!("EBADF:{e}"))?;
    if !meta.is_file() {
        return Err("EPERM:not a regular file".into());
    }
    Ok((file, meta))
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-medium-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_fifo_is_refused_without_blocking() {
        let dir = scratch("fifo");
        let fifo = dir.join("pipe");
        let c = CString::new(fifo.as_os_str().as_bytes()).unwrap();
        // SAFETY: `c` is a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        // Opening a FIFO with no writer for reading would wait for one; the
        // descriptor is checked instead, as when a FIFO replaces a file after
        // its path was checked.
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(open_regular(&fifo).map(|_| ()));
        });
        let result = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("opening a FIFO blocked");
        assert_eq!(result, Err("EPERM:not a regular file".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_symlink_swapped_in_is_refused() {
        let dir = scratch("link");
        let target = dir.join("target");
        std::fs::write(&target, b"data").unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(open_regular(&link).is_err());
        let (_, meta) = open_regular(&target).unwrap();
        assert_eq!(meta.len(), 4);
        let cmd = Command {
            medium: b'f',
            ..Command::default()
        };
        assert_eq!(
            read(&cmd, target.as_os_str().as_bytes(), 100),
            Ok(b"data".to_vec())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
