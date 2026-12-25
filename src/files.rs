//! What several parts of NyX do with files, beyond what `std::fs` does.

use std::path::Path;

/// `rename`, failing when `to` exists.
pub fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let (a, b) = (std::ffi::CString::new(from.as_os_str().as_bytes())?, std::ffi::CString::new(to.as_os_str().as_bytes())?);
    // SAFETY: two NUL-terminated paths.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) } == 0 {
        return Ok(());
    }
    let err = std::io::Error::last_os_error();
    // A volume that cannot rename exclusively: look, then rename.
    if matches!(err.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) {
        if std::fs::symlink_metadata(to).is_ok() {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        return std::fs::rename(from, to);
    }
    Err(err)
}
