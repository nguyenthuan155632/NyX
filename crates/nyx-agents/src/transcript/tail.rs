//! A file of lines that grows, read by its place and never whole.
//!
//! Each call reads at most as many bytes as it is told, so a file of any size
//! costs the same per call. Only whole lines are given: one that is still being
//! written waits for its new line. A line longer than one call may read is
//! skipped and counted. When the file is another one than before, or shorter
//! than what was read of it, reading starts again from its beginning and the
//! caller is told.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::{DetailRef, limits};

/// The least a call reads, whatever it is told.
const LEAST: usize = 4 * 1024;
/// How far back from the end the start of the last line is looked for.
const LOOK_BACK: u64 = 256 * 1024;

/// A whole line, without its new line, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub offset: u64,
    pub text: String,
}

impl Line {
    pub fn place(&self) -> DetailRef {
        DetailRef { offset: self.offset, len: self.text.len() as u64 }
    }
}

/// What one call read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    pub lines: Vec<Line>,
    /// The file is another one, or was cut: these lines are from its start, and
    /// what was read before is not in it any more.
    pub restarted: bool,
    /// There is more to read right now.
    pub more: bool,
    /// Lines that were too long to read.
    pub skipped: usize,
}

/// Opens the transcript at `path`. A hook names it, so it may be anything, and a
/// pipe would hold up whoever opens it until somebody writes to it.
pub(super) fn open(path: &Path) -> io::Result<File> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "the transcript is no file"));
    }
    File::open(path)
}

/// Which file it is, where the system says.
#[cfg(unix)]
fn identity(meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn identity(_: &std::fs::Metadata) -> Option<(u64, u64)> {
    None
}

/// Follows a file as it grows.
#[derive(Clone, Debug)]
pub struct Tail {
    path: PathBuf,
    offset: u64,
    /// Where it started: what lies before is read with [`Tail::backward`].
    origin: u64,
    file: Option<(u64, u64)>,
    /// In a line that is too long: up to its new line nothing is given.
    skipping: bool,
    /// It starts again, and nobody was told: reading failed since.
    again: bool,
}

impl Tail {
    /// From the beginning of the file, which need not be there yet.
    pub fn from_start(path: impl Into<PathBuf>) -> Tail {
        Tail { path: path.into(), offset: 0, origin: 0, file: None, skipping: false, again: false }
    }

    /// From the end of the file as it is now: only what is written from here
    /// on, starting with the line that is being written.
    pub fn from_end(path: impl Into<PathBuf>) -> io::Result<Tail> {
        let path = path.into();
        let mut file = open(&path)?;
        let meta = file.metadata()?;
        let len = meta.len();
        let from = len.saturating_sub(LOOK_BACK);
        let mut end = vec![0; (len - from) as usize];
        file.seek(SeekFrom::Start(from))?;
        file.read_exact(&mut end)?;
        let (offset, skipping) = match end.iter().rposition(|&b| b == b'\n') {
            Some(at) => (from + at as u64 + 1, false),
            None if from == 0 => (0, false),
            // The last line starts further back than is looked: it is skipped.
            None => (len, true),
        };
        Ok(Tail { path, offset, origin: offset, file: identity(&meta), skipping, again: false })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// How far the file is read.
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// What lies before where this started, to read page by page.
    pub fn backward(&self) -> Backward {
        Backward::new(&self.path, self.origin)
    }

    /// Reads on: at most `budget` bytes, and the whole lines in them. An error
    /// when the file cannot be read, as while it is not there; the place is
    /// kept, and a file that comes back as another one starts again.
    pub fn poll(&mut self, budget: usize) -> io::Result<Batch> {
        let file = open(&self.path)?;
        let meta = file.metadata()?;
        self.read(file, meta.len(), identity(&meta), budget)
    }

    /// Reads on in `file`, which is `len` long.
    fn read(&mut self, mut file: impl Read + Seek, len: u64, id: Option<(u64, u64)>, budget: usize) -> io::Result<Batch> {
        let mut batch = Batch::default();
        if (self.file.is_some() && id.is_some() && self.file != id) || len < self.offset {
            (self.offset, self.origin, self.skipping, self.again) = (0, 0, false, true);
        }
        self.file = id;
        let want = (budget.max(LEAST) as u64).min(len - self.offset) as usize;
        let mut bytes = vec![0; want];
        file.seek(SeekFrom::Start(self.offset))?;
        file.read_exact(&mut bytes)?;
        batch.restarted = std::mem::take(&mut self.again);
        let full = want == budget.max(LEAST);
        let mut from = 0;
        if self.skipping {
            match bytes.iter().position(|&b| b == b'\n') {
                Some(at) => (from, self.skipping) = (at + 1, false),
                None => from = bytes.len(),
            }
        }
        match bytes[from..].iter().rposition(|&b| b == b'\n') {
            Some(last) => {
                lines_of(&bytes[from..from + last], self.offset + from as u64, &mut batch.lines);
                from += last + 1;
            }
            // All that a call reads, and not one new line: too long.
            None if full && from == 0 => {
                (self.skipping, from) = (true, bytes.len());
                batch.skipped += 1;
            }
            None => {}
        }
        self.offset += from as u64;
        batch.more = full && self.offset < len;
        Ok(batch)
    }
}

/// The lines in `bytes`, which start at `offset` of the file and end before a
/// new line. Empty ones are left out; what is no UTF-8 is replaced.
fn lines_of(bytes: &[u8], offset: u64, lines: &mut Vec<Line>) {
    let mut at = 0;
    for line in bytes.split(|&b| b == b'\n') {
        let text = line.strip_suffix(b"\r").unwrap_or(line);
        if !text.is_empty() {
            lines.push(Line { offset: offset + at as u64, text: String::from_utf8_lossy(text).into_owned() });
        }
        at += line.len() + 1;
    }
}

/// Reads a file towards its beginning, a page at a time: what was written
/// before a [`Tail`] started. Each page is whole lines, in the order of the
/// file; a line longer than a page is left out.
#[derive(Clone, Debug)]
pub struct Backward {
    path: PathBuf,
    /// Everything before this is still to read.
    end: u64,
    /// `end` is inside a line that is too long: what lies right before it, back
    /// to a new line, is the rest of that line.
    inside: bool,
}

impl Backward {
    /// What lies before `end`, which is where a line starts.
    pub fn new(path: impl Into<PathBuf>, end: u64) -> Backward {
        Backward { path: path.into(), end, inside: false }
    }

    /// Nothing is left to read.
    pub fn done(&self) -> bool {
        self.end == 0
    }

    /// The lines in the `budget` bytes before what was read. A page can be
    /// empty while there is more: ask again until [`Backward::done`].
    pub fn page(&mut self, budget: usize) -> io::Result<Vec<Line>> {
        let mut lines = Vec::new();
        if self.end == 0 {
            return Ok(lines);
        }
        let mut file = open(&self.path)?;
        self.end = self.end.min(file.metadata()?.len());
        let start = self.end.saturating_sub(budget.max(LEAST) as u64);
        let mut bytes = vec![0; (self.end - start) as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut bytes)?;
        if self.inside {
            // Back to where that line ends what is before it; the next page
            // starts there.
            match bytes.iter().rposition(|&b| b == b'\n') {
                Some(at) => (self.end, self.inside) = (start + at as u64 + 1, false),
                None => (self.end, self.inside) = (start, start > 0),
            }
            return Ok(lines);
        }
        // The new line that ends the last line is not where a line starts.
        let body = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
        let first = if start == 0 { Some(0) } else { body.iter().position(|&b| b == b'\n').map(|at| at + 1) };
        match first {
            Some(first) => {
                lines_of(&body[first..], start + first as u64, &mut lines);
                self.end = start + first as u64;
            }
            // All of it is one line, which starts further back.
            None => (self.end, self.inside) = (start, true),
        }
        Ok(lines)
    }
}

/// The line at `place` of the file at `path`, read again. An error when it is
/// longer than [`limits::DETAIL_LINE`], or not there any more.
pub fn read_at(path: &Path, place: DetailRef) -> io::Result<String> {
    if place.len > limits::DETAIL_LINE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "the line is too long to read again"));
    }
    let mut file = open(path)?;
    let mut bytes = vec![0; place.len as usize];
    file.seek(SeekFrom::Start(place.offset))?;
    file.read_exact(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests;
