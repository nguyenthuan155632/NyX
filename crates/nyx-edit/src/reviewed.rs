//! Lines of the file that a review is about, shown because the app asked.
//!
//! NyX writes a [`Show`] to the terminal of this editor as a private CSI
//! sequence, which any other program (and an older editor) drops. With the
//! lines comes the digest of what they said when they were reviewed: they are
//! marked only while the text in the editor, saved or not, says the same at
//! the same numbers. The mark is something seen, not something in the file:
//! it changes no text, no selection and no undo step. It follows its lines
//! when others come or go above them, and goes when one of them is edited.
//! What came of it is told back in a user variable ([`Said`]).

use std::fmt;
use std::ops::Range;

/// The lines a review is about, and what they said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reviewed {
    /// The first line and the last, from 1.
    pub start: u32,
    pub end: u32,
    /// See [`digest`].
    pub digest: u64,
}

/// What the app asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// Go to these lines, and mark them if they are what was reviewed.
    Lines(Reviewed),
    /// Go to this line and column, from 1, with nothing marked.
    At(u32, u32),
    /// Take the mark away, and leave the cursor where it is.
    Nothing,
}

/// The number of the editor's own mode (`?5522`), which no terminal has.
const NUMBER: u32 = 5522;
/// `CSI > 5522 ; … z`: `>` and a final byte for private use.
pub(crate) const PREFIX: u8 = b'>';
pub(crate) const FINAL: u8 = b'z';

impl Show {
    /// What to write to the editor's terminal. At most 54 bytes, as the
    /// editor drops a sequence of more than 64 as a runaway one.
    pub fn sequence(&self) -> String {
        match self {
            Show::Nothing => format!("\x1b[>{NUMBER};0z"),
            Show::Lines(Reviewed { start, end, digest }) => format!("\x1b[>{NUMBER};1;{start};{end};{};{}z", digest >> 32, digest & 0xFFFF_FFFF),
            Show::At(line, col) => format!("\x1b[>{NUMBER};2;{line};{col}z"),
        }
    }

    /// What a sequence with the numbers `params` asks for.
    pub(crate) fn of(params: &[u32]) -> Option<Show> {
        match *params {
            [NUMBER, 0] => Some(Show::Nothing),
            [NUMBER, 1, start, end, high, low] if (1..=end).contains(&start) => {
                Some(Show::Lines(Reviewed { start, end, digest: u64::from(high) << 32 | u64::from(low) }))
            }
            [NUMBER, 2, line, col] if line > 0 && col > 0 => Some(Show::At(line, col)),
            _ => None,
        }
    }
}

impl Reviewed {
    /// `41-45:00ab12cd34ef5678`, as `nyx edit --reviewed` takes it.
    pub fn parse(text: &str) -> Option<Reviewed> {
        let (range, digest) = text.split_once(':')?;
        let (start, end) = range.split_once('-')?;
        let number = |s: &str| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<u32>().ok()).flatten();
        let (start, end) = (number(start)?, number(end)?);
        let hex = digest.len() == 16 && digest.bytes().all(|b| b.is_ascii_hexdigit());
        let digest = u64::from_str_radix(digest, 16).ok().filter(|_| hex)?;
        (1..=end).contains(&start).then_some(Reviewed { start, end, digest })
    }
}

impl fmt::Display for Reviewed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}:{:016x}", self.start, self.end, self.digest)
    }
}

/// What the editor says of the lines it was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Said {
    pub asked: Reviewed,
    /// They are what was reviewed, and marked. Else they are not, or were
    /// edited since.
    pub same: bool,
}

/// The user variable (OSC 1337 SetUserVar) [`Said`] is reported in; empty
/// when nothing is shown any more.
pub const VAR: &str = "nyx_edit_reviewed";

impl Said {
    pub fn parse(text: &str) -> Option<Said> {
        let (asked, same) = text.rsplit_once(':')?;
        let same = match same {
            "same" => true,
            "changed" => false,
            _ => return None,
        };
        Some(Said { asked: Reviewed::parse(asked)?, same })
    }
}

impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.asked, if self.same { "same" } else { "changed" })
    }
}

/// A number for what `lines` say: 64-bit FNV-1a over each with a new line
/// after it, a carriage return at its end left out. It has to be what
/// `nyx_review::anchor::digest` makes of them, in which the app sends it.
pub fn digest<S: AsRef<str>>(lines: impl IntoIterator<Item = S>) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut add = |bytes: &[u8]| {
        for b in bytes {
            hash = (hash ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for line in lines {
        add(line.as_ref().trim_end_matches('\r').as_bytes());
        add(b"\n");
    }
    hash
}

/// The lines asked for, and where their text is while it is what was
/// reviewed.
#[derive(Clone, Debug)]
pub(crate) struct Mark {
    asked: Reviewed,
    /// Chars, from the start of the first line to the end of the last one
    /// before its line break.
    at: Option<Range<usize>>,
}

impl Mark {
    pub fn new(asked: Reviewed, at: Option<Range<usize>>) -> Mark {
        Mark { asked, at }
    }

    pub fn asked(&self) -> Reviewed {
        self.asked
    }

    pub fn at(&self) -> Option<&Range<usize>> {
        self.at.as_ref()
    }

    pub fn said(&self) -> Said {
        Said { asked: self.asked, same: self.at.is_some() }
    }

    /// The chars `range` became `text`; `line_start`: the range started at
    /// the start of a line. The mark stays only where its own text and the
    /// line breaks around it are what they were.
    pub fn edited(&mut self, range: &Range<usize>, text: &str, line_start: bool) {
        let Some(at) = &mut self.at else { return };
        let whole_lines = text.ends_with('\n') || (text.is_empty() && line_start);
        if range.end < at.start || (range.end == at.start && whole_lines) {
            let start = at.start - range.len() + text.chars().count();
            *at = start..start + at.len();
        } else if !(range.start > at.end || (range.start == at.end && text.starts_with('\n'))) {
            self.at = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASKED: Reviewed = Reviewed { start: 41, end: 45, digest: 0x00ab_12cd_ffff_ffff };

    #[test]
    fn what_is_asked_and_said_is_read_as_it_was_written() {
        assert_eq!(Show::Lines(ASKED).sequence(), "\x1b[>5522;1;41;45;11211469;4294967295z");
        assert_eq!((Show::At(7, 2).sequence().as_str(), Show::Nothing.sequence().as_str()), ("\x1b[>5522;2;7;2z", "\x1b[>5522;0z"));
        let longest = Show::Lines(Reviewed { start: u32::MAX, end: u32::MAX, digest: u64::MAX });
        assert!(longest.sequence().len() <= 54);
        assert_eq!(ASKED.to_string(), "41-45:00ab12cdffffffff");
        assert_eq!(Reviewed::parse(&ASKED.to_string()), Some(ASKED));
        for same in [true, false] {
            let said = Said { asked: ASKED, same };
            assert_eq!(Said::parse(&said.to_string()), Some(said));
        }
        for bad in ["", "41-45", "41:00ab12cdffffffff", "45-41:00ab12cdffffffff", "0-1:00ab12cdffffffff", "1-2:ab", "1-2:+0ab12cdffffffff", "+1-2:00ab12cdffffffff"] {
            assert_eq!(Reviewed::parse(bad), None, "{bad}");
        }
        assert_eq!((Said::parse(""), Said::parse("41-45:00ab12cdffffffff"), Said::parse("41-45:00ab12cdffffffff:maybe")), (None, None, None));
    }

    #[test]
    fn a_mark_follows_its_lines_and_goes_when_they_change() {
        // Lines of ten chars and a line break; the mark is lines 3 and 4.
        let mark = || Mark::new(ASKED, Some(22..43));
        let after = |range: Range<usize>, text: &str, line_start: bool| {
            let mut m = mark();
            m.edited(&range, text, line_start);
            m.at().cloned()
        };
        assert_eq!(after(5..5, "ab\nc", false), Some(26..47), "above it");
        assert_eq!(after(0..11, "", true), Some(11..32), "a line above it goes");
        assert_eq!(after(22..22, "new\n", true), Some(26..47), "a line put in right above it");
        assert_eq!(after(11..22, "", true), Some(11..32), "the line right above it goes");
        assert_eq!(after(43..43, "\nnew", false), Some(22..43), "a line put in right below it");
        assert_eq!(after(44..50, "x", true), Some(22..43), "below it");
        for (range, text, line_start, what) in [
            (22..22, "x", true, "typed at its start"),
            (21..22, "", false, "joined to the line above"),
            (30..31, "", false, "in it"),
            (30..31, "y", false, "in it, as long as before"),
            (43..43, "x", false, "typed at its end"),
            (43..44, "", false, "joined to the line below"),
            (0..99, "all", true, "around it"),
        ] {
            assert_eq!(after(range, text, line_start), None, "{what}");
        }
    }
}
