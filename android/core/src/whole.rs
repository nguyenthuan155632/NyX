//! A file of the phone as the library wants it, in one piece, without a copy in memory.

use std::fs::File;
use std::io;
use std::ops::Deref;

use memmap2::Mmap;

/// The system reads each part of it when it is looked at, and may let go of it again.
pub(crate) struct Whole(Mmap);

impl Whole {
    pub(crate) fn open(path: &str) -> io::Result<Self> {
        let file = File::open(path)?;
        // SAFETY: the app wrote the file into its own cache for this upload and never changes it. Taking
        // the file away, as the app or the system may, leaves what is open as it was.
        unsafe { Mmap::map(&file) }.map(Self)
    }
}

impl Deref for Whole {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}
