//! A one-line text field of the Git panel (the ⌘K command field, a
//! screen's `/` filter): caret and selection by whole characters, an input
//! method's composition shown at the caret.

use unicode_segmentation::UnicodeSegmentation;

use crate::tabs::{next_boundary, prev_boundary};
use crate::ui::git::InputView;

/// Longest text kept, in bytes: a query, never a document.
const MAX: usize = 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    pub text: String,
    /// Byte offset of the caret in `text`.
    pub cursor: usize,
    /// The other end of the selection; `cursor` when nothing is selected.
    pub anchor: usize,
    /// What an input method is composing, shown at the caret.
    pub preedit: String,
}

impl Input {
    fn selection(&self) -> (usize, usize) {
        (self.anchor.min(self.cursor), self.anchor.max(self.cursor))
    }

    /// Delete the selection; true if there was one.
    fn take_selection(&mut self) -> bool {
        let (a, b) = self.selection();
        if a == b {
            return false;
        }
        self.text.replace_range(a..b, "");
        self.cursor = a;
        self.anchor = a;
        true
    }

    fn changed(&mut self) {
        // What was typed can join the text after it into one character.
        if self.cursor < self.text.len() && !self.text.grapheme_indices(true).any(|(i, _)| i == self.cursor) {
            self.cursor = next_boundary(&self.text, self.cursor).unwrap_or(self.text.len());
        }
        self.anchor = self.cursor;
    }

    /// Type `s` at the caret, or in place of the selection. Control
    /// characters and line breaks are left out.
    pub fn insert(&mut self, s: &str) {
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        if s.is_empty() {
            return;
        }
        self.take_selection();
        let mut end = s.len().min(MAX.saturating_sub(self.text.len()));
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        self.text.insert_str(self.cursor, &s[..end]);
        self.cursor += end;
        self.changed();
    }

    pub fn backspace(&mut self) {
        if !self.take_selection()
            && let Some(prev) = prev_boundary(&self.text, self.cursor)
        {
            self.text.replace_range(prev..self.cursor, "");
            self.cursor = prev;
        }
        self.changed();
    }

    pub fn delete(&mut self) {
        if !self.take_selection()
            && let Some(next) = next_boundary(&self.text, self.cursor)
        {
            self.text.replace_range(self.cursor..next, "");
        }
        self.changed();
    }

    /// ⌥⌫: the word before the caret, with what separates it from the caret.
    pub fn delete_word(&mut self) {
        if !self.take_selection() {
            let before = &self.text[..self.cursor];
            let word = |c: char| c.is_alphanumeric();
            let start = before.trim_end_matches(|c: char| !word(c)).trim_end_matches(word).len();
            self.text.replace_range(start..self.cursor, "");
            self.cursor = start;
        }
        self.changed();
    }

    /// ⌘⌫: from the start to the caret.
    pub fn delete_to_start(&mut self) {
        if !self.take_selection() {
            self.text.replace_range(..self.cursor, "");
            self.cursor = 0;
        }
        self.changed();
    }

    pub fn left(&mut self) {
        let (a, b) = self.selection();
        self.cursor = if a != b { a } else { prev_boundary(&self.text, self.cursor).unwrap_or(0) };
        self.anchor = self.cursor;
    }

    pub fn right(&mut self) {
        let (a, b) = self.selection();
        self.cursor = if a != b { b } else { next_boundary(&self.text, self.cursor).unwrap_or(self.text.len()) };
        self.anchor = self.cursor;
    }

    pub fn home(&mut self) {
        self.cursor = 0;
        self.anchor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.text.len();
        self.anchor = self.cursor;
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    /// What the panel draws: the text with the composition in it, and the
    /// caret, selection and composition as byte ranges of that.
    pub fn view(&self, focused: bool, placeholder: &str) -> InputView {
        let mut text = self.text.clone();
        text.insert_str(self.cursor, &self.preedit);
        let p = self.preedit.len();
        let (a, b) = self.selection();
        let shift = |i: usize| if i >= self.cursor && p > 0 { i + p } else { i };
        InputView {
            text,
            caret: self.cursor + p,
            selection: (a != b && p == 0).then(|| (shift(a), shift(b))),
            preedit: (p > 0).then(|| (self.cursor, self.cursor + p)),
            focused,
            placeholder: placeholder.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_by_whole_characters() {
        let mut f = Input::default();
        f.insert("ae\u{301}b");
        f.left();
        f.left();
        assert_eq!(f.cursor, 1, "over the accented e whole");
        f.backspace();
        assert_eq!((f.text.as_str(), f.cursor), ("e\u{301}b", 0));
        f.end();
        f.insert("\n\tc");
        assert_eq!(f.text, "e\u{301}bc", "control characters are left out");
        f.select_all();
        f.insert("x");
        assert_eq!((f.text.as_str(), f.cursor, f.anchor), ("x", 1, 1));
    }

    #[test]
    fn words_and_the_line() {
        let mut f = Input::default();
        f.insert("feat/history-palette ");
        f.delete_word();
        assert_eq!(f.text, "feat/history-");
        f.delete_to_start();
        assert_eq!((f.text.as_str(), f.cursor), ("", 0));
        f.insert("abc");
        f.home();
        f.delete();
        assert_eq!(f.text, "bc");
    }

    /// The composition shows at the caret and shifts what comes after.
    #[test]
    fn the_view_holds_the_composition() {
        let mut f = Input::default();
        f.insert("ab");
        f.left();
        f.preedit = "xy".into();
        let v = f.view(true, "Search");
        assert_eq!((v.text.as_str(), v.caret, v.preedit, v.selection), ("axyb", 3, Some((1, 3)), None));
        f.preedit.clear();
        f.select_all();
        let v = f.view(false, "Search");
        assert_eq!((v.selection, v.focused, v.placeholder.as_str()), (Some((0, 2)), false, "Search"));
    }
}
