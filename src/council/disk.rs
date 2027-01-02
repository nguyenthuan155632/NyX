//! The few things that are done to the disk for a Council, each in one call, so that a
//! test can have any of them fail or be the last one.

use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

pub trait Disk: Send {
    /// A folder that only the user can read, and those above it.
    fn folder(&self, path: &Path) -> io::Result<()>;
    /// A file that was not there, which only the user can read.
    fn write_new(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;
    /// What was done to a file or a folder is on the disk, and not only on its way.
    fn sync(&self, path: &Path) -> io::Result<()>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Adds to the end of a file, in one go.
    fn append(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;
    /// Cuts a file off after `length` bytes.
    fn cut(&self, path: &Path, length: u64) -> io::Result<()>;
}

pub struct Real;

impl Disk for Real {
    fn folder(&self, path: &Path) -> io::Result<()> {
        DirBuilder::new().recursive(true).mode(0o700).create(path)?;
        // It may have been there with other rights.
        if fs::metadata(path)?.permissions().mode() & 0o777 != 0o700 {
            fs::set_permissions(path, Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    fn write_new(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        // One that a crash left behind.
        match fs::remove_file(path) {
            Err(err) if err.kind() != ErrorKind::NotFound => return Err(err),
            _ => {}
        }
        OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?.write_all(bytes)
    }

    fn sync(&self, path: &Path) -> io::Result<()> {
        // `F_FULLFSYNC` on macOS, as for all files of NyX.
        File::open(path)?.sync_all()
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    fn append(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        OpenOptions::new().append(true).create(true).mode(0o600).open(path)?.write_all(bytes)
    }

    fn cut(&self, path: &Path, length: u64) -> io::Result<()> {
        match OpenOptions::new().write(true).open(path) {
            Ok(file) => file.set_len(length),
            // Nothing was written to it yet.
            Err(err) if err.kind() == ErrorKind::NotFound && length == 0 => Ok(()),
            Err(err) => Err(err),
        }
    }
}

/// A disk on which something goes wrong.
#[cfg(test)]
pub mod broken {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum How {
        /// The step fails, and those after it work again: a full disk with a little room.
        Fails,
        /// The step is done by half, and nothing is done after it: NyX was killed.
        Killed,
    }

    /// Counts the steps, and breaks at number `at`.
    #[derive(Clone)]
    pub struct Broken {
        pub how: How,
        pub at: usize,
        pub steps: Arc<AtomicUsize>,
    }

    impl Broken {
        pub fn new(how: How, at: usize) -> Self {
            Self { how, at, steps: Arc::default() }
        }

        pub fn is_dead(&self) -> bool {
            self.how == How::Killed && self.steps.load(Ordering::SeqCst) > self.at
        }

        fn step(&self, half: impl FnOnce(), whole: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
            let now = self.steps.fetch_add(1, Ordering::SeqCst);
            match self.how {
                How::Fails if now == self.at => {
                    half();
                    Err(ErrorKind::StorageFull.into())
                }
                How::Killed if now == self.at => {
                    half();
                    Err(ErrorKind::Interrupted.into())
                }
                How::Killed if now > self.at => Err(ErrorKind::Interrupted.into()),
                _ => whole(),
            }
        }
    }

    impl Disk for Broken {
        fn folder(&self, path: &Path) -> io::Result<()> {
            self.step(|| {}, || Real.folder(path))
        }
        fn write_new(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
            self.step(|| drop(Real.write_new(path, &bytes[..bytes.len() / 2])), || Real.write_new(path, bytes))
        }
        fn sync(&self, path: &Path) -> io::Result<()> {
            self.step(|| {}, || Real.sync(path))
        }
        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            self.step(|| {}, || Real.rename(from, to))
        }
        fn append(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
            self.step(|| drop(Real.append(path, &bytes[..bytes.len() * 2 / 3])), || Real.append(path, bytes))
        }
        fn cut(&self, path: &Path, length: u64) -> io::Result<()> {
            self.step(|| {}, || Real.cut(path, length))
        }
    }
}
