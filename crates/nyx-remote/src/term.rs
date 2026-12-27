//! What a pane shows, as a phone draws it: rows of runs of characters that
//! look the same.
//!
//! The Mac has the terminal and the phone only draws, so this is all there is
//! to a screen. As in [`model`](crate::Workspace), the names of the fields are
//! the protocol. What is as usual is left out: a run in the default colours is
//! only its text.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::term_picture::{self, TermLeftOut, TermPicture};

/// The screen of a pane, at one moment.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TermScreen {
    pub cols: u32,
    pub rows: u32,
    /// The number of the first line of the screen, counting every line the
    /// pane ever printed. A line keeps its number as it leaves the screen, and
    /// the history is asked for by these numbers.
    pub top: u64,
    /// From the top, at most `rows` of them. Below the last one it is blank.
    pub lines: Vec<TermLine>,
    pub cursor: TermCursor,
    /// How many lines above the screen are still there.
    pub history_size: u32,
    /// Higher for a later screen. The server counts, whatever the host puts
    /// here.
    pub revision: u64,
    /// The pictures in these lines, in the order in which they are drawn. Also
    /// below the last line, where it is blank.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<TermPicture>,
    /// Those that were too many for that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pictures_left_out: Option<TermLeftOut>,
}

/// One line. `wrapped` means that it goes on in the next one, without a line
/// break between them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TermLine {
    pub runs: Vec<TermRun>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub wrapped: bool,
}

/// Neighbouring cells that look the same. Each character of a `wide` run takes
/// two cells.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TermRun {
    pub text: String,
    #[serde(skip_serializing_if = "is_default")]
    pub fg: TermColor,
    #[serde(skip_serializing_if = "is_default")]
    pub bg: TermColor,
    #[serde(skip_serializing_if = "is_default")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub underline: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub dim: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub inverse: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub strike: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub wide: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum TermColor {
    /// The one of the theme for text, or for what is behind it.
    #[default]
    Default,
    /// One of the sixteen of the theme: 0 to 7 normal, 8 to 15 bright.
    Ansi { index: u8 },
    /// `0xRRGGBB`. The other 240 of the 256 colours are sent like this too.
    Rgb { value: u32 },
}

/// Where the cursor is, counted from 0. All of it is written each time: what a
/// phone takes for usual is a cursor that is seen and blinks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermCursor {
    pub row: u32,
    pub col: u32,
    pub shape: TermShape,
    pub blinking: bool,
    pub visible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TermShape {
    Block,
    Bar,
    Underline,
}

/// Lines of the history, the oldest first. `first` is the number of the first
/// one, or where it would be when there are none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TermHistory {
    pub first: u64,
    pub lines: Vec<TermLine>,
    /// The pictures in these lines, in the order in which they are drawn. Their
    /// rows are counted from `first`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<TermPicture>,
    /// Those that were too many for that.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "picturesLeftOut")]
    pub pictures_left_out: Option<TermLeftOut>,
}

/// Why a pane that was open is not any more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TermStatus {
    /// The pane does not exist any more.
    Closed,
    /// It has nothing more to show, and why, such as a shell that ended right
    /// after it began.
    Failed { message: String },
}

/// What came of closing a pane.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CloseAnswer {
    Closed,
    /// It was not closed: something still runs, `command` if its name is known.
    Running { command: Option<String> },
}

impl Default for TermCursor {
    fn default() -> Self {
        Self { row: 0, col: 0, shape: TermShape::Block, blinking: true, visible: true }
    }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl TermLine {
    pub(crate) fn is_blank(&self) -> bool {
        self.runs.is_empty() && !self.wrapped
    }
}

impl TermScreen {
    /// The same screen as it is sent: without blank lines at the end, and no
    /// more lines than it has rows.
    pub(crate) fn tidy(mut self) -> Self {
        self.lines.truncate(self.rows as usize);
        term_picture::tidy(&mut self.pictures, &mut self.pictures_left_out, self.rows);
        while self.lines.last().is_some_and(TermLine::is_blank) {
            self.lines.pop();
        }
        self
    }

    /// Whether `other` looks the same, whichever is newer.
    pub(crate) fn looks_like(&self, other: &Self) -> bool {
        let rest = |screen: &Self| (screen.cols, screen.rows, screen.top, screen.history_size, screen.cursor, screen.pictures_left_out);
        rest(self) == rest(other) && self.pictures == other.pictures && self.lines == other.lines
    }
}

impl TermHistory {
    /// The same without its first `drop` lines.
    pub(crate) fn without(mut self, drop: usize) -> Self {
        let drop = drop.min(self.lines.len());
        self.lines.drain(..drop);
        self.first += drop as u64;
        let rows = self.lines.len() as u32;
        term_picture::scrolled(&mut self.pictures, &mut self.pictures_left_out, drop as u32, rows);
        self
    }

    /// The numbers of the up to `count` lines that end just above line
    /// `before`, out of those in `kept`. For a host, which only has to look
    /// these up.
    pub fn range(before: u64, count: u32, kept: Range<u64>) -> Range<u64> {
        let end = before.clamp(kept.start, kept.end.max(kept.start));
        end.saturating_sub(count.into()).max(kept.start)..end
    }
}
