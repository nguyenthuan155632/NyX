//! A file's text and how it is written back: line endings, byte order
//! mark, indentation and the atomic save.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use ropey::Rope;

use crate::text;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn name(self) -> &'static str {
        match self {
            LineEnding::Lf => "LF",
            LineEnding::Crlf => "CRLF",
        }
    }
}

/// What Tab inserts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indent {
    Tabs,
    Spaces(usize),
}

impl Indent {
    pub fn label(self) -> String {
        match self {
            Indent::Tabs => "Tabs".into(),
            Indent::Spaces(n) => format!("Spaces: {n}"),
        }
    }
}

pub struct Doc {
    pub rope: Rope,
    pub path: PathBuf,
    pub ending: LineEnding,
    pub bom: bool,
    pub indent: Indent,
    /// No file at `path` yet: the first save creates it.
    pub new_file: bool,
    /// Size of the file as read, for the highlighter's limit.
    pub bytes: usize,
}

/// Why a file cannot be opened.
#[derive(Debug)]
pub enum OpenError {
    NotText,
    Directory,
    Io(io::Error),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::NotText => f.write_str("not a text file (binary, or not UTF-8)"),
            OpenError::Directory => f.write_str("is a directory"),
            OpenError::Io(err) => write!(f, "{err}"),
        }
    }
}

impl Doc {
    /// An empty document for `path`.
    pub fn empty(path: PathBuf) -> Self {
        Doc {
            rope: Rope::new(),
            path,
            ending: LineEnding::Lf,
            bom: false,
            indent: Indent::Spaces(4),
            new_file: true,
            bytes: 0,
        }
    }

    /// Reads `path`; a path that does not exist is a new, empty file.
    pub fn open(path: &Path) -> Result<Doc, OpenError> {
        match fs::metadata(path) {
            Ok(meta) if meta.is_dir() => return Err(OpenError::Directory),
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Doc::empty(path.to_path_buf())),
            _ => {}
        }
        let bytes = fs::read(path).map_err(OpenError::Io)?;
        let mut doc = Doc::from_bytes(path.to_path_buf(), bytes)?;
        doc.new_file = false;
        Ok(doc)
    }

    pub fn from_bytes(path: PathBuf, bytes: Vec<u8>) -> Result<Doc, OpenError> {
        let size = bytes.len();
        // A NUL early on means binary, as git and grep decide.
        if bytes[..bytes.len().min(8192)].contains(&0) {
            return Err(OpenError::NotText);
        }
        let mut text = String::from_utf8(bytes).map_err(|_| OpenError::NotText)?;
        let bom = text.starts_with('\u{FEFF}');
        if bom {
            text.drain(..3);
        }
        // CRLF when most line breaks are; the rope then holds LF only and
        // saving puts the CRs back.
        let lf = memchr_count(text.as_bytes(), b'\n');
        let crlf = text.matches("\r\n").count();
        let ending = if crlf > 0 && crlf * 2 >= lf { LineEnding::Crlf } else { LineEnding::Lf };
        if ending == LineEnding::Crlf {
            text = text.replace("\r\n", "\n");
        }
        let rope = Rope::from_str(&text);
        let indent = detect_indent(&rope);
        Ok(Doc {
            rope,
            path,
            ending,
            bom,
            indent,
            new_file: true,
            bytes: size,
        })
    }

    /// The bytes a save writes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.rope.len_bytes() + 16);
        if self.bom {
            out.extend_from_slice("\u{FEFF}".as_bytes());
        }
        for chunk in self.rope.chunks() {
            match self.ending {
                LineEnding::Lf => out.extend_from_slice(chunk.as_bytes()),
                LineEnding::Crlf => {
                    for b in chunk.bytes() {
                        if b == b'\n' {
                            out.push(b'\r');
                        }
                        out.push(b);
                    }
                }
            }
        }
        out
    }

    /// Writes the file atomically: a temporary file next to it, renamed
    /// over it, with the old file's permissions. A symlink is followed, so
    /// the file it points to is replaced, not the link.
    pub fn save(&mut self) -> io::Result<()> {
        let target = match fs::canonicalize(&self.path) {
            Ok(real) => real,
            Err(_) => self.path.clone(),
        };
        let dir = match target.parent() {
            Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mode = fs::metadata(&target).ok().map(|m| m.permissions().mode());
        let tmp = dir.join(format!(".{name}.nyx-{}.tmp", std::process::id()));
        let result = (|| {
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            file.write_all(&self.encode())?;
            if let Some(mode) = mode {
                file.set_permissions(fs::Permissions::from_mode(mode))?;
            }
            file.sync_all()?;
            fs::rename(&tmp, &target)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result?;
        self.new_file = false;
        Ok(())
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.to_string_lossy().into_owned())
    }
}

fn memchr_count(bytes: &[u8], b: u8) -> usize {
    bytes.iter().filter(|&&x| x == b).count()
}

/// Tabs when more indented lines start with a tab than with spaces; else
/// spaces, as many as the most common step between indentation levels.
pub fn detect_indent(rope: &Rope) -> Indent {
    let (mut tabs, mut spaces) = (0usize, 0usize);
    let mut steps = [0usize; 9];
    let mut prev = 0usize;
    for line in 0..rope.len_lines().min(2000) {
        let text = text::line_text(rope, line);
        if text.trim().is_empty() {
            continue;
        }
        let indent = text::indent_of(&text);
        if indent.starts_with('\t') {
            tabs += 1;
            continue;
        }
        let n = indent.len();
        if n > 0 && !indent.contains('\t') {
            spaces += 1;
        }
        let step = n.abs_diff(prev);
        if (2..=8).contains(&step) {
            steps[step] += 1;
        }
        prev = n;
    }
    if tabs > spaces {
        return Indent::Tabs;
    }
    if spaces == 0 {
        return Indent::Spaces(4);
    }
    // Ties go to the larger step: 4-space files have 8-space steps too
    // but not more often.
    let best = (2..=8).rev().max_by_key(|&n| steps[n]).filter(|&n| steps[n] > 0);
    Indent::Spaces(best.unwrap_or(4))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-edit-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn round_trips_crlf_bom_and_final_newline() {
        let dir = scratch("roundtrip");
        for content in [
            &b"a\r\nb\r\n"[..],
            b"a\r\nb",
            b"a\nb\n",
            b"a\nb",
            b"",
            b"\xEF\xBB\xBFbom\r\nx",
            b"mixed\r\nmostly\r\ncrlf\n",
        ] {
            let path = dir.join("f.txt");
            fs::write(&path, content).unwrap();
            let mut doc = Doc::open(&path).unwrap();
            doc.save().unwrap();
            let back = fs::read(&path).unwrap();
            if content == b"mixed\r\nmostly\r\ncrlf\n" {
                // Most breaks are CRLF: the file is CRLF from then on.
                assert_eq!(back, b"mixed\r\nmostly\r\ncrlf\r\n");
            } else {
                assert_eq!(back, content);
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn crlf_is_lf_inside() {
        let doc = Doc::from_bytes("x".into(), b"a\r\nb\r\n".to_vec()).unwrap();
        assert_eq!(doc.rope.to_string(), "a\nb\n");
        assert_eq!(doc.ending, LineEnding::Crlf);
        assert_eq!(doc.encode(), b"a\r\nb\r\n");
    }

    #[test]
    fn save_keeps_permissions_and_is_atomic() {
        let dir = scratch("perms");
        let path = dir.join("run.sh");
        fs::write(&path, "echo hi\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o751)).unwrap();
        let mut doc = Doc::open(&path).unwrap();
        doc.rope.insert(0, "#!/bin/sh\n");
        doc.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "#!/bin/sh\necho hi\n");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o751);
        // No temporary file left behind.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_follows_symlinks_and_creates_new_files() {
        let dir = scratch("links");
        let real = dir.join("real.txt");
        fs::write(&real, "old").unwrap();
        let link = dir.join("link.txt");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let mut doc = Doc::open(&link).unwrap();
        doc.rope = Rope::from_str("new");
        doc.save().unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "new");

        let fresh = dir.join("fresh.txt");
        let mut doc = Doc::open(&fresh).unwrap();
        assert!(doc.new_file);
        doc.rope.insert(0, "hello\n");
        doc.save().unwrap();
        assert_eq!(fs::read_to_string(&fresh).unwrap(), "hello\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_failure_is_reported() {
        let mut doc = Doc::empty("/nonexistent-dir-nyx/x.txt".into());
        assert!(doc.save().is_err());
    }

    #[test]
    fn refuses_binary_and_bad_utf8() {
        assert!(matches!(Doc::from_bytes("x".into(), b"a\0b".to_vec()), Err(OpenError::NotText)));
        assert!(matches!(Doc::from_bytes("x".into(), b"a\xffb".to_vec()), Err(OpenError::NotText)));
    }

    #[test]
    fn indentation() {
        let r = |s: &str| detect_indent(&Rope::from_str(s));
        assert_eq!(r("fn a() {\n    x;\n    if y {\n        z;\n    }\n}\n"), Indent::Spaces(4));
        assert_eq!(r("a:\n  b:\n    c: 1\n  d: 2\n"), Indent::Spaces(2));
        assert_eq!(r("a {\n\tb;\n\tc {\n\t\td;\n\t}\n}\n"), Indent::Tabs);
        assert_eq!(r("plain\ntext\n"), Indent::Spaces(4));
    }
}
