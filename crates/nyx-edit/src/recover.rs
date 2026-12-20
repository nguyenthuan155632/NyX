//! Recovery copies: when the editor is ended by a signal (its terminal
//! closed, the app quit) or crashes with unsaved changes, the text is
//! written next to the file as `.NAME.nyx-recover`, never over the file
//! itself. If that name is taken (an earlier copy not dealt with yet),
//! `.NAME.nyx-recover-2`, `-3` and so on, up to `MAX_COPIES`. A name too
//! long for the file system is cut, with a hash of the whole name in it.
//!
//! Where no copy can be made next to the file (a directory that takes no
//! new file or does not exist, or `MAX_COPIES` there already), it goes to
//! a directory of the user's own, `~/Library/Application Support/Nyx/recover`
//! (`NYX_RECOVER_DIR` names another), named after the file and a hash of
//! its full path.
//!
//! A copy is written under a temporary name and renamed into place, so a
//! write that fails midway (a full disk) leaves no partial copy. The next
//! open of the file says that a copy exists and where.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::doc::{Doc, fit_name, stable_hash, sync_dir};

/// Most recovery copies kept for one file, in each place.
pub const MAX_COPIES: usize = 9;

/// The variable that names the directory for copies that cannot go next
/// to their file.
pub const DIR_VAR: &str = "NYX_RECOVER_DIR";

/// The directory for copies that cannot go next to their file: `DIR_VAR`,
/// else `Library/Application Support/Nyx/recover` in the user's home.
pub fn default_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(DIR_VAR).filter(|d| !d.is_empty()) {
        return Some(dir.into());
    }
    home().map(|h| h.join("Library/Application Support/Nyx/recover"))
}

/// The home of the user the editor runs as (root's under sudo, which may
/// keep `HOME`), else `HOME`.
fn home() -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    let mut buf = vec![0 as libc::c_char; 4096];
    let r = unsafe { libc::getpwuid_r(libc::geteuid(), &mut pw, buf.as_mut_ptr(), buf.len(), &mut found) };
    if r == 0 && !found.is_null() && !pw.pw_dir.is_null() {
        let dir = unsafe { std::ffi::CStr::from_ptr(pw.pw_dir) };
        if !dir.to_bytes().is_empty() {
            return Some(PathBuf::from(std::ffi::OsStr::from_bytes(dir.to_bytes())));
        }
    }
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}

fn suffix(n: usize) -> String {
    if n <= 1 { ".nyx-recover".into() } else { format!(".nyx-recover-{n}") }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The `n`th recovery copy of `path` (from 1) next to it.
pub fn copy_path(path: &Path, n: usize) -> PathBuf {
    path.with_file_name(fit_name(".", &file_name(path), None, &suffix(n)))
}

/// The full path a copy in `dir` is named after: `path` with its links
/// followed where it exists (or its directory does), and as given made
/// absolute; the first is the one written, both are looked for.
fn keys(path: &Path) -> Vec<PathBuf> {
    let lexical = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| path.to_path_buf())
    };
    let real = fs::canonicalize(path).ok().or_else(|| {
        let dir = lexical.parent()?;
        Some(fs::canonicalize(dir).ok()?.join(lexical.file_name()?))
    });
    let mut keys: Vec<PathBuf> = real.into_iter().collect();
    if !keys.contains(&lexical) {
        keys.push(lexical);
    }
    keys
}

/// The `n`th copy in `dir` of the file whose full path is `key`.
fn dir_copy(dir: &Path, key: &Path, n: usize) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    let tag = stable_hash(key.as_os_str().as_bytes());
    dir.join(fit_name("", &file_name(key), Some(tag), &suffix(n)))
}

/// Writes `doc`'s text, encoded as a save would, to the first free
/// recovery name of its file, falling back to `default_dir()`; returns
/// that path. A copy is never overwritten.
pub fn write(doc: &Doc) -> io::Result<PathBuf> {
    write_in(doc, default_dir().as_deref())
}

/// `write`, with `fallback` the directory for copies that cannot go next
/// to the file.
pub fn write_in(doc: &Doc, fallback: Option<&Path>) -> io::Result<PathBuf> {
    keep_in(&doc.path, &doc.encode(), fallback)
}

/// Keeps `bytes`, text of `path`, as a recovery copy of it (see `write`).
pub fn keep(path: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    keep_in(path, bytes, default_dir().as_deref())
}

fn keep_in(path: &Path, bytes: &[u8], fallback: Option<&Path>) -> io::Result<PathBuf> {
    let next_to = write_new(&(1..=MAX_COPIES).map(|n| copy_path(path, n)).collect::<Vec<_>>(), bytes);
    let err = match next_to {
        Ok(at) => return Ok(at),
        Err(err) => err,
    };
    let Some(dir) = fallback else {
        return Err(err);
    };
    let made = fs::DirBuilder::new().recursive(true).mode(0o700).create(dir);
    let key = keys(path).swap_remove(0);
    let names: Vec<PathBuf> = (1..=MAX_COPIES).map(|n| dir_copy(dir, &key, n)).collect();
    made.and_then(|_| write_new(&names, bytes))
        .map_err(|e| io::Error::new(e.kind(), format!("{err}; in {}: {e}", dir.display())))
}

/// Writes `bytes` to the first of `names` (all in one directory) that does
/// not exist: whole under a temporary name, then renamed to it.
fn write_new(names: &[PathBuf], bytes: &[u8]) -> io::Result<PathBuf> {
    let dir = match names[0].parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let pid = std::process::id();
    let mut n = 0;
    let (tmp, mut file) = loop {
        let tmp = dir.join(format!(".nyx-recover-{pid}-{n}.tmp"));
        // Readable by the owner only: unsaved text may be private.
        match fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp) {
            Ok(file) => break (tmp, file),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists && n < 100 => n += 1,
            Err(err) => return Err(err),
        }
    };
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        let mut last = io::Error::new(io::ErrorKind::AlreadyExists, "too many recovery copies");
        for name in names {
            match rename_new(&tmp, name) {
                Ok(()) => {
                    sync_dir(&dir);
                    return Ok(name.clone());
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => last = err,
                Err(err) => return Err(err),
            }
        }
        Err(last)
    })();
    // Gone once renamed; else not left behind.
    let _ = fs::remove_file(&tmp);
    result
}

/// Renames `from` to `to` unless `to` exists (AlreadyExists then).
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other);
        let (f, t) = (c(from)?, c(to)?);
        if unsafe { libc::renamex_np(f.as_ptr(), t.as_ptr(), libc::RENAME_EXCL) } == 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        if !matches!(err.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) {
            return Err(err);
        }
    }
    // A link fails on a name that exists; the temporary name then goes.
    fs::hard_link(from, to)
}

/// The recovery copies of `path` there are now, oldest name first: those
/// next to it, then those in `default_dir()`.
pub fn existing(path: &Path) -> Vec<PathBuf> {
    existing_in(path, default_dir().as_deref())
}

/// `existing`, with `fallback` the directory for copies that cannot go
/// next to the file.
pub fn existing_in(path: &Path, fallback: Option<&Path>) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = (1..=MAX_COPIES).map(|n| copy_path(path, n)).filter(|p| p.exists()).collect();
    if let Some(dir) = fallback {
        for key in keys(path) {
            found.extend((1..=MAX_COPIES).map(|n| dir_copy(dir, &key, n)).filter(|p| p.exists()));
        }
    }
    found
}

/// What the status line says when `path` has recovery copies.
pub fn notice(path: &Path) -> Option<String> {
    notice_in(path, default_dir().as_deref())
}

/// `notice`, with `fallback` the directory for copies that cannot go next
/// to the file.
pub fn notice_in(path: &Path, fallback: Option<&Path>) -> Option<String> {
    let copies = existing_in(path, fallback);
    let first = copies.first()?;
    // A copy next to the file by its name; one elsewhere by its path.
    let shown = if first.parent() == path.parent() {
        file_name(first)
    } else {
        first.display().to_string()
    };
    Some(match copies.len() {
        1 => format!("Unsaved changes are in {shown}"),
        n => format!("Unsaved changes are in {shown} (+{})", n - 1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-recover-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn copies_go_next_to_the_file_and_never_over_another() {
        let dir = scratch("next");
        let elsewhere = dir.join("elsewhere");
        let path = dir.join("a.rs");
        fs::write(&path, "saved\n").unwrap();
        assert_eq!(notice_in(&path, Some(&elsewhere)), None);

        let mut doc = Doc::open(&path).unwrap();
        doc.rope = ropey::Rope::from_str("first\n");
        assert_eq!(write_in(&doc, Some(&elsewhere)).unwrap(), dir.join(".a.rs.nyx-recover"));
        doc.rope = ropey::Rope::from_str("second\n");
        assert_eq!(write_in(&doc, Some(&elsewhere)).unwrap(), dir.join(".a.rs.nyx-recover-2"));
        assert_eq!(fs::read_to_string(dir.join(".a.rs.nyx-recover")).unwrap(), "first\n");
        assert_eq!(fs::read_to_string(dir.join(".a.rs.nyx-recover-2")).unwrap(), "second\n");
        assert_eq!(fs::read_to_string(&path).unwrap(), "saved\n");
        assert_eq!(
            notice_in(&path, Some(&elsewhere)).as_deref(),
            Some("Unsaved changes are in .a.rs.nyx-recover (+1)")
        );
        fs::remove_file(dir.join(".a.rs.nyx-recover-2")).unwrap();
        assert_eq!(
            notice_in(&path, Some(&elsewhere)).as_deref(),
            Some("Unsaved changes are in .a.rs.nyx-recover")
        );
        // Owner only, and no temporary file left.
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(dir.join(".a.rs.nyx-recover")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        assert!(!elsewhere.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn past_the_most_copies_next_to_the_file_they_go_to_the_fallback() {
        let dir = scratch("many");
        let elsewhere = dir.join("elsewhere");
        let path = dir.join("b.txt");
        let mut doc = Doc::open(&path).unwrap();
        doc.rope = ropey::Rope::from_str("x\n");
        for _ in 0..MAX_COPIES {
            assert_eq!(write_in(&doc, Some(&elsewhere)).unwrap().parent(), Some(dir.as_path()));
        }
        let last = write_in(&doc, Some(&elsewhere)).unwrap();
        assert_eq!(last.parent(), Some(elsewhere.as_path()));
        assert_eq!(existing_in(&path, Some(&elsewhere)).len(), MAX_COPIES + 1);
        assert_eq!(
            notice_in(&path, Some(&elsewhere)).unwrap(),
            format!("Unsaved changes are in .b.txt.nyx-recover (+{MAX_COPIES})")
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_fit_the_file_system_and_stay_apart() {
        let long = |c: &str| format!("{}.txt", c.repeat(250));
        let a = copy_path(Path::new("/x").join(long("é")).as_path(), 1);
        let b = copy_path(Path::new("/x").join(long("é") + "2").as_path(), 1);
        let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name(&a).len() <= 255 && name(&b).len() <= 255);
        assert_ne!(a, b);
        assert!(name(&a).starts_with(".éé") && name(&a).ends_with(".nyx-recover"));
        assert_eq!(copy_path(Path::new("/x/a.rs"), 3), Path::new("/x/.a.rs.nyx-recover-3"));
    }
}
