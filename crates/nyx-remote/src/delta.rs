//! What changed from one screen to the next, so that a phone is not sent all
//! of it for one letter.
//!
//! A delta says which screen it follows. Put on any other it would make a
//! picture that never was, so a phone that has another asks for the whole one.
//! The end that makes one and the end that applies it are both in here, and
//! take the same steps: the rows move up by `scroll`, blank ones come in below,
//! and then `lines` are put in place. So whatever `scroll` is, the outcome is
//! right; a good one only leaves fewer lines to send. The pictures move up with
//! the rows, and are sent when that is not where they are.

use serde::{Deserialize, Serialize};

use crate::term::{TermCursor, TermLine, TermScreen};
use crate::term_picture::{self, TermLeftOut, TermPicture};

/// How the newest screen of a pane is sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum News {
    Screen(TermScreen),
    Delta(Delta),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Delta {
    /// The revision of the screen that this follows.
    pub base: u64,
    pub revision: u64,
    pub cols: u32,
    pub rows: u32,
    pub top: u64,
    pub history_size: u32,
    pub cursor: TermCursor,
    /// By how many rows everything moves up first.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub scroll: u32,
    pub lines: Vec<Row>,
    /// All pictures there are now, when they are not those that were there, moved
    /// up with the rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pictures: Option<Vec<TermPicture>>,
    /// Goes with `pictures`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pictures_left_out: Option<TermLeftOut>,
}

/// What is in `row` now, counted from 0.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Row {
    pub row: u32,
    pub line: TermLine,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

static BLANK: TermLine = TermLine { runs: Vec::new(), wrapped: false };

/// What to send to a phone that has `old`, for it to have `new`. The whole
/// screen when the size is another, when nothing that was on it still is, and
/// when a delta would have every row anyway.
pub(crate) fn news(old: &TermScreen, new: &TermScreen) -> News {
    let whole = || News::Screen(new.clone());
    let moved = match new.top.checked_sub(old.top) {
        Some(moved) if moved < u64::from(new.rows) => moved as usize,
        _ => return whole(),
    };
    if (old.cols, old.rows) != (new.cols, new.rows) {
        return whole();
    }
    let rows = old.lines.len().max(new.lines.len());
    let changed = |scroll: usize| -> Vec<usize> {
        (0..rows).filter(|row| old.lines.get(row + scroll).unwrap_or(&BLANK) != new.lines.get(*row).unwrap_or(&BLANK)).collect()
    };
    let (mut scroll, mut rows) = (0, changed(0));
    if moved > 0 {
        let after = changed(moved);
        if after.len() < rows.len() {
            (scroll, rows) = (moved, after);
        }
    }
    if rows.len() >= new.rows as usize {
        return whole();
    }
    let lines = rows.into_iter().map(|row| Row { row: row as u32, line: new.lines.get(row).cloned().unwrap_or_default() }).collect();
    let (mut had, mut had_not) = (old.pictures.clone(), old.pictures_left_out);
    term_picture::scrolled(&mut had, &mut had_not, scroll as u32, new.rows);
    let other = had != new.pictures || had_not != new.pictures_left_out;
    News::Delta(Delta {
        base: old.revision,
        revision: new.revision,
        cols: new.cols,
        rows: new.rows,
        top: new.top,
        history_size: new.history_size,
        cursor: new.cursor,
        scroll: scroll as u32,
        lines,
        pictures: other.then(|| new.pictures.clone()),
        pictures_left_out: new.pictures_left_out.filter(|_| other),
    })
}

impl Delta {
    /// Make `screen` the one after it. `false`, and it is as it was, when this
    /// does not follow it.
    pub(crate) fn apply(self, screen: &mut TermScreen) -> bool {
        let follows = self.base == screen.revision && (self.cols, self.rows) == (screen.cols, screen.rows);
        if !follows || self.scroll > self.rows || self.lines.iter().any(|changed| changed.row >= self.rows) {
            return false;
        }
        let mut lines = std::mem::take(&mut screen.lines);
        lines.drain(..lines.len().min(self.scroll as usize));
        for Row { row, line } in self.lines {
            let row = row as usize;
            if lines.len() <= row {
                lines.resize_with(row + 1, TermLine::default);
            }
            lines[row] = line;
        }
        let (mut pictures, mut pictures_left_out) = (std::mem::take(&mut screen.pictures), screen.pictures_left_out);
        term_picture::scrolled(&mut pictures, &mut pictures_left_out, self.scroll, self.rows);
        if let Some(now) = self.pictures {
            (pictures, pictures_left_out) = (now, self.pictures_left_out);
        }
        *screen = TermScreen {
            cols: self.cols,
            rows: self.rows,
            top: self.top,
            lines,
            cursor: self.cursor,
            history_size: self.history_size,
            revision: self.revision,
            pictures,
            pictures_left_out,
        }
        .tidy();
        true
    }
}
