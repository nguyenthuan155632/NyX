//! What several parts of NyX do with files, beyond what `std::fs` does.

use std::path::Path;

/// `text` as the file at `path`, whose folder is made if needed. The file is
/// replaced in one step, so a crash never leaves half of it. Only the person
/// may read it, and the temporary file before it: it says where they were.
///
/// The temporary file always has the same name, so that one left by a crash
/// goes with the next write. Two NyX never write the same file (see
/// `webstores`).
pub fn write(path: &Path, text: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let bad = || std::io::Error::other("not the path of a file");
    let dir = path.parent().ok_or_else(bad)?;
    let name = path.file_name().ok_or_else(bad)?.to_string_lossy();
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{name}.tmp"));
    // One left there may have other permissions, which opening it keeps, or
    // be a link, which opening it follows.
    let _ = std::fs::remove_file(&tmp);
    let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp);
    file.and_then(|mut f| f.write_all(text.as_ref())).and_then(|()| std::fs::rename(&tmp, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// `rename`, failing when `to` exists. A volume that cannot do that in one
/// step is `Unsupported`: to look first would replace a file that comes in
/// between.
pub fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let (a, b) = (std::ffi::CString::new(from.as_os_str().as_bytes())?, std::ffi::CString::new(to.as_os_str().as_bytes())?);
    // SAFETY: two NUL-terminated paths.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) } == 0 {
        return Ok(());
    }
    let err = std::io::Error::last_os_error();
    if matches!(err.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) {
        return Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "this volume cannot rename a file without risk to another"));
    }
    Err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_file_that_cannot_take_its_place_leaves_nothing_behind() {
        let dir = std::env::temp_dir().join(format!("nyx-files-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let names = || std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>();
        // The folder is made, too.
        let path = dir.join("a.json");
        write(&path, "one").unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        // A folder has the file's name, with something in it.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("theirs"), "kept").unwrap();
        assert!(write(&path, "two").is_err());
        assert_eq!(names(), ["a.json"]);
        assert_eq!(std::fs::read(path.join("theirs")).unwrap(), b"kept");
        for none in ["", "/", ".."] {
            assert!(write(Path::new(none), "x").is_err(), "{none:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_name_that_is_taken_is_not_replaced() {
        let dir = std::env::temp_dir().join(format!("nyx-files-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (a, b) = (dir.join("a"), dir.join("b"));
        write(&a, "a").unwrap();
        write(&b, "b").unwrap();
        assert_eq!(rename_new(&a, &b).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!((std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()), (b"a".to_vec(), b"b".to_vec()));
        std::fs::remove_file(&b).unwrap();
        rename_new(&a, &b).unwrap();
        assert!(!a.exists() && std::fs::read(&b).unwrap() == b"a");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
