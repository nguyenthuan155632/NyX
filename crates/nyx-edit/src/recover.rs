//! Recovery copies: when the editor is ended by a signal (its terminal
//! closed, the app quit or crashed) with unsaved changes, the text is
//! written next to the file as `.NAME.nyx-recover`, never over the file
//! itself. If that name is taken (an earlier copy not dealt with yet),
//! `.NAME.nyx-recover-2`, `-3` and so on, up to `MAX_COPIES`. The next
//! open of the file says that a copy exists and where.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::doc::Doc;

/// Most recovery copies kept for one file.
pub const MAX_COPIES: usize = 9;

/// The `n`th recovery copy of `path` (from 1).
pub fn copy_path(path: &Path, n: usize) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = if n <= 1 { format!(".{name}.nyx-recover") } else { format!(".{name}.nyx-recover-{n}") };
    path.with_file_name(name)
}

/// Writes `doc`'s text, encoded as a save would, to the first free
/// recovery name of its file; returns that path. A copy is never
/// overwritten.
pub fn write(doc: &Doc) -> io::Result<PathBuf> {
    let bytes = doc.encode();
    let mut last = io::Error::new(io::ErrorKind::AlreadyExists, "too many recovery copies");
    for n in 1..=MAX_COPIES {
        let path = copy_path(&doc.path, n);
        let mut file = match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                last = err;
                continue;
            }
            Err(err) => return Err(err),
        };
        // Readable by the owner only: unsaved text may be private.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
        }
        file.write_all(&bytes)?;
        file.sync_all()?;
        return Ok(path);
    }
    Err(last)
}

/// The recovery copies of `path` there are now, oldest name first.
pub fn existing(path: &Path) -> Vec<PathBuf> {
    (1..=MAX_COPIES).map(|n| copy_path(path, n)).filter(|p| p.exists()).collect()
}

/// What the status line says when `path` has recovery copies.
pub fn notice(path: &Path) -> Option<String> {
    let copies = existing(path);
    let first = copies.first()?;
    let shown = first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Some(match copies.len() {
        1 => format!("Unsaved changes are in {shown}"),
        n => format!("Unsaved changes are in {shown} (+{})", n - 1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_go_next_to_the_file_and_never_over_another() {
        let dir = std::env::temp_dir().join(format!("nyx-recover-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.rs");
        fs::write(&path, "saved\n").unwrap();
        assert_eq!(notice(&path), None);

        let mut doc = Doc::open(&path).unwrap();
        doc.rope = ropey::Rope::from_str("first\n");
        assert_eq!(write(&doc).unwrap(), dir.join(".a.rs.nyx-recover"));
        doc.rope = ropey::Rope::from_str("second\n");
        assert_eq!(write(&doc).unwrap(), dir.join(".a.rs.nyx-recover-2"));
        assert_eq!(fs::read_to_string(dir.join(".a.rs.nyx-recover")).unwrap(), "first\n");
        assert_eq!(fs::read_to_string(dir.join(".a.rs.nyx-recover-2")).unwrap(), "second\n");
        assert_eq!(fs::read_to_string(&path).unwrap(), "saved\n");
        assert_eq!(
            notice(&path).as_deref(),
            Some("Unsaved changes are in .a.rs.nyx-recover (+1)")
        );
        fs::remove_file(dir.join(".a.rs.nyx-recover-2")).unwrap();
        assert_eq!(
            notice(&path).as_deref(),
            Some("Unsaved changes are in .a.rs.nyx-recover")
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
