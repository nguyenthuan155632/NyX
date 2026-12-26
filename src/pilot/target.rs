//! What is pointed at, whatever kind of pane it is in.

use unicode_segmentation::UnicodeSegmentation;

use super::terminal::Anchor;

/// The letter a target is called by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    A,
    B,
}

impl Slot {
    pub const ALL: [Slot; 2] = [Slot::A, Slot::B];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn letter(self) -> &'static str {
        match self {
            Slot::A => "A",
            Slot::B => "B",
        }
    }
}

/// Exactly what would be shared of a target.
#[derive(Clone, Debug, PartialEq)]
pub struct Excerpt {
    pub text: String,
    /// There was more than is taken of one target.
    pub cut: bool,
}

impl Excerpt {
    pub fn lines(&self) -> usize {
        self.text.lines().count()
    }
}

/// Where a target is, for finding it again. Each kind of pane has its own,
/// with an adapter that finds what is under the pointer, takes it and looks
/// where it is now (see `terminal`).
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Terminal(Anchor),
}

/// Something pinned. The excerpt is as it was when it was picked, whatever
/// becomes of the text in the pane.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    /// Its first words, for the chip.
    pub label: String,
    pub excerpt: Excerpt,
    pub source: Source,
    /// It is a line, which can be shared with the lines around it.
    pub(super) line: bool,
    /// While it is: what is shared of the line alone.
    pub(super) alone: Option<(Excerpt, Source)>,
}

impl Target {
    pub fn pane(&self) -> u64 {
        let Source::Terminal(anchor) = &self.source;
        anchor.pane
    }

    /// Whether the lines around it are shared too; `None` when that is no
    /// question.
    pub fn around(&self) -> Option<bool> {
        self.line.then_some(self.alone.is_some())
    }
}

/// Longest a label gets, and what it keeps of the start and the end of a
/// longer line, in characters as seen.
const LABEL: usize = 40;
const HEAD: usize = 24;
const TAIL: usize = 13;

/// What to call `text`: its first line, in the middle of which words are left
/// out when it is long. What failed is said at the start of a line, and how
/// at its end.
pub fn label(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<&str> = line.graphemes(true).collect();
    if chars.len() <= LABEL {
        return line;
    }
    let (head, tail) = (&chars[..HEAD], &chars[chars.len() - TAIL..]);
    // Whole words, unless one is too long for that.
    let head = head.iter().rposition(|c| *c == " ").filter(|&i| i >= HEAD / 2).map_or(head, |i| &head[..i]);
    let tail = tail.iter().position(|c| *c == " ").filter(|&i| i <= TAIL / 2).map_or(tail, |i| &tail[i + 1..]);
    format!("{} … {}", head.concat().trim_end(), tail.concat().trim_start())
}
