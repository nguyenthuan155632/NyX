//! Showing the lines of a review: where the mark is, and what puts it there
//! and takes it away.

use super::*;
use crate::reviewed::{Mark, Reviewed, Said, Show, digest};

/// What git has at the start of a file with a byte order mark, which the
/// editor keeps apart from the text.
const BOM: char = '\u{feff}';

impl Editor {
    /// Do what the app asks. A search or a line number being typed is given
    /// up for it; a question about unsaved changes stays.
    pub fn show(&mut self, show: Show) {
        if matches!(self.mode, Mode::Find | Mode::GoTo(_)) && show != Show::Nothing {
            self.mode = Mode::Edit;
        }
        match show {
            Show::Nothing => self.mark = None,
            Show::At(line, col) => {
                self.mark = None;
                self.go_to(line as usize, Some(col as usize));
            }
            Show::Lines(asked) => {
                // The end first, so all of it shows when there is room.
                self.go_to(asked.end as usize, None);
                self.go_to(asked.start as usize, None);
                self.mark = Some(Mark::new(asked, self.reviewed_at(asked)));
                match self.said() {
                    Some(Said { same: true, .. }) => self.set_message("As reviewed · Esc takes the mark away · ⌘[ goes back", Tone::Info),
                    _ => self.set_message("Not what was reviewed: these lines have changed", Tone::Error),
                }
            }
        }
    }

    /// The chars of the lines marked, without the last line break.
    pub(crate) fn marked_chars(&self) -> Option<Range<usize>> {
        self.mark.as_ref()?.at().cloned()
    }

    /// The lines marked, from 0.
    pub fn marked(&self) -> Option<Range<usize>> {
        let at = self.mark.as_ref()?.at()?;
        let rope = &self.doc.rope;
        Some(rope.char_to_line(at.start)..rope.char_to_line(at.end) + 1)
    }

    /// What became of the lines asked for; `None` when none are, any more.
    pub fn said(&self) -> Option<Said> {
        self.mark.as_ref().map(Mark::said)
    }

    /// The chars of the lines `asked` for, when they are what was reviewed.
    fn reviewed_at(&self, asked: Reviewed) -> Option<Range<usize>> {
        let rope = &self.doc.rope;
        let (first, last) = (asked.start as usize - 1, asked.end as usize - 1);
        if last >= rope.len_lines() {
            return None;
        }
        let lines = (first..=last).map(|line| {
            let text = text::line_text(rope, line);
            if line == 0 && self.doc.bom { format!("{BOM}{text}").into() } else { text }
        });
        (digest(lines) == asked.digest).then(|| rope.line_to_char(first)..text::line_end(rope, last))
    }

    /// The file was read again: many edits at once, which no longer tell
    /// whether the lines are the same. Looked for at their own numbers, as at
    /// first.
    pub(super) fn look_again(&mut self) {
        if let Some(asked) = self.mark.as_ref().map(Mark::asked) {
            self.mark = Some(Mark::new(asked, self.reviewed_at(asked)));
        }
    }
}
