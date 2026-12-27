//! How many lines a file has that git does not know yet: git counts none for
//! it, and a phone would show that nothing is in it.

use std::io::Read;
use std::path::Path;

/// A file with more bytes than this is not read,
const LARGE: u64 = 2 << 20;
/// nor are more than so many of all files of one status.
const ALL: u64 = 32 << 20;
/// Git takes a file for binary that has a zero in as many bytes at its start.
const START: usize = 8000;

/// Counts the lines of the new files of one status.
pub struct Lines {
    left: u64,
}

impl Default for Lines {
    fn default() -> Self {
        Self { left: ALL }
    }
}

impl Lines {
    /// The lines of the file at `path`, as git will count them once it is
    /// staged; `None` when it is binary, too large or no file.
    pub fn of(&mut self, path: &Path) -> Option<u32> {
        let kind = path.symlink_metadata().ok()?;
        // Git keeps where a link leads, which is one line.
        if kind.is_symlink() {
            return Some(1);
        }
        if !kind.is_file() || kind.len() > LARGE.min(self.left) {
            return None;
        }
        let mut bytes = Vec::with_capacity(kind.len() as usize);
        // It may grow meanwhile.
        std::fs::File::open(path).ok()?.take(LARGE).read_to_end(&mut bytes).ok()?;
        self.left = self.left.saturating_sub(bytes.len() as u64);
        count(&bytes)
    }
}

fn count(bytes: &[u8]) -> Option<u32> {
    if bytes[..bytes.len().min(START)].contains(&0) {
        return None;
    }
    let ended = bytes.iter().filter(|&&byte| byte == b'\n').count();
    // The last one may have no end.
    Some((ended + usize::from(bytes.last().is_some_and(|&last| last != b'\n'))) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_counted_as_git_does() {
        assert_eq!((count(b""), count(b"one"), count(b"one\n"), count(b"one\n\ntwo")), (Some(0), Some(1), Some(1), Some(3)));
        assert_eq!(count(b"\x89PNG\0\n"), None);
    }
}
