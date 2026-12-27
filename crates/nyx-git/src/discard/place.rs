//! One place in a working tree: what is there, a copy of it, and putting that
//! copy back. No link is followed, neither at the place nor on the way to it.

use std::fs::{self, File, Metadata, Permissions};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use crate::error::Result;

use super::{Name, fnv, no};

/// What is at a place, as `lstat` says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum There {
    Nothing,
    File(Stamp),
    Link(PathBuf),
    Folder,
    /// A pipe, a socket.
    Other,
}

/// Tells whether a file was written to since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    pub len: u64,
    pub mode: u32,
    inode: (u64, u64),
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Stamp {
    fn of(is: &Metadata) -> Stamp {
        Stamp {
            len: is.len(),
            mode: is.mode() & 0o7777,
            inode: (is.dev(), is.ino()),
            modified: (is.mtime(), is.mtime_nsec()),
            changed: (is.ctime(), is.ctime_nsec()),
        }
    }
}

pub(super) fn look(path: &Path) -> io::Result<There> {
    let is = match fs::symlink_metadata(path) {
        Ok(is) => is,
        // Without the folder there is no file either.
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => return Ok(There::Nothing),
        Err(e) => return Err(e),
    };
    Ok(match is.file_type() {
        kind if kind.is_symlink() => There::Link(fs::read_link(path)?),
        kind if kind.is_file() => There::File(Stamp::of(&is)),
        kind if kind.is_dir() => There::Folder,
        _ => There::Other,
    })
}

/// What was at a place, in words that can be written down and compared later.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Was {
    Nothing,
    File { len: u64, mode: u32, hash: u64 },
    Link(Name),
}

impl Was {
    /// Whether this is what is there now. Of the mode only whether it can be
    /// run counts, as for git.
    pub fn is_at(&self, path: &Path) -> io::Result<bool> {
        Ok(match (self, Was::at(path)?) {
            (Was::File { len, mode, hash }, Some(Was::File { len: l, mode: m, hash: h })) => (len, mode & 0o100, hash) == (&l, m & 0o100, &h),
            (was, now) => now.as_ref() == Some(was),
        })
    }

    /// `None` for what is neither a file nor a link.
    pub fn at(path: &Path) -> io::Result<Option<Was>> {
        Ok(match look(path)? {
            There::Nothing => Some(Was::Nothing),
            There::Link(to) => Some(Was::Link(Name::of(&to))),
            There::File(stamp) => Some(Was::File { len: stamp.len, mode: stamp.mode, hash: hash(path)? }),
            There::Folder | There::Other => None,
        })
    }
}

fn hash(path: &Path) -> io::Result<u64> {
    let (mut file, mut hash) = (File::open(path)?, fnv(&[], None));
    let mut bytes = vec![0; 256 * 1024];
    loop {
        match file.read(&mut bytes)? {
            0 => return Ok(hash),
            n => hash = fnv(&bytes[..n], Some(hash)),
        }
    }
}

/// Whether `path` is one that stays inside of the folder it is joined to, and
/// out of `.git`.
pub(super) fn is_inside(path: &Path) -> bool {
    let plain = |part: Component| matches!(part, Component::Normal(name) if !name.eq_ignore_ascii_case(".git"));
    path.components().next().is_some() && path.components().all(plain)
}

/// The folders on the way from `root` to `path`, the outermost first, without
/// `root`.
fn way(path: &Path) -> Vec<&Path> {
    let mut way: Vec<&Path> = path.ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty()).collect();
    way.reverse();
    way
}

/// An error when the way from `root` to `path` leads through a link, a file or
/// another repository. Folders may be missing.
pub(super) fn check_way(root: &Path, path: &Path) -> Result<()> {
    let shown = path.display();
    for folder in way(path) {
        let at = root.join(folder);
        match look(&at).map_err(|e| no(format!("{} could not be read: {e}", folder.display())))? {
            There::Nothing => return Ok(()),
            There::Folder if fs::symlink_metadata(at.join(".git")).is_ok() => {
                return Err(no(format!("{shown} is in {}, a repository of its own: discard it there", folder.display())));
            }
            There::Folder => {}
            There::Link(_) => return Err(no(format!("{shown} is behind {}, a link that NyX does not follow", folder.display()))),
            There::File(_) | There::Other => return Err(no(format!("{} is not a folder any more, so {shown} has no place: move it away first", folder.display()))),
        }
    }
    Ok(())
}

/// Copies what is at `from` to `to`, where nothing is yet. A file is a clone on
/// the same disk, so it takes neither time nor room.
pub(super) fn copy(from: &Path, to: &Path, mode: u32) -> io::Result<()> {
    if look(to)? != There::Nothing {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} is there already", to.display())));
    }
    if let There::Link(target) = look(from)? {
        return symlink(target, to);
    }
    fs::copy(from, to)?;
    fs::set_permissions(to, Permissions::from_mode(mode))
}

/// Puts `new` at `path`, which has nothing or, with `over`, what may go.
pub(super) fn place(new: &Path, path: &Path, over: bool) -> io::Result<()> {
    if !over {
        // A rename would replace what came there meanwhile, and this does not.
        match fs::hard_link(new, path) {
            Ok(()) => return fs::remove_file(new),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(e),
            // Not every disk has them.
            Err(_) if look(path)? == There::Nothing => {}
            Err(e) => return Err(e),
        }
    }
    fs::rename(new, path)
}

/// Gives a file that goes back its time and `mode`. A build looks at when a file
/// changed, and it did just now.
pub(super) fn finish(new: &Path, mode: u32) -> io::Result<()> {
    if let There::File(_) = look(new)? {
        File::options().write(true).open(new)?.set_modified(SystemTime::now())?;
        fs::set_permissions(new, Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// Removes the folders on the way to `path` that have nothing in them, up to
/// `root`. Git knows of none.
pub(super) fn remove_empty(root: &Path, path: &Path) {
    for folder in way(path).into_iter().rev() {
        if fs::remove_dir(root.join(folder)).is_err() {
            return;
        }
    }
}
