//! Words typed in a terminal while they are said: the service hears them
//! anew as more is said, so what was typed is changed to what it hears now.

use unicode_segmentation::UnicodeSegmentation;

/// Delete, as Backspace sends it.
const DELETE: u8 = 0x7f;

/// What is typed of the piece being said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Live {
    /// The session that hears it.
    pub id: u64,
    /// The pane it is typed in: where the keys were when it began.
    pub pane: u64,
    pub typed: String,
}

impl Live {
    /// What was typed in `pane` a moment ago was dropped, as a draft before it was
    /// taken back: none of this is there to delete, and all of it is to be typed.
    pub fn dropped_in(&mut self, pane: u64) {
        if self.pane == pane {
            self.typed.clear();
        }
    }
}

/// What to send a line that ends with `from`, typed before, for it to end
/// with `to`: a Delete for each character that is no longer so, then the new
/// end. Nothing when they are the same.
pub fn retyped(from: &str, to: &str) -> Vec<u8> {
    let same: usize = from.graphemes(true).zip(to.graphemes(true)).take_while(|(a, b)| a == b).map(|(a, _)| a.len()).sum();
    let mut bytes = vec![DELETE; from[same..].graphemes(true).count()];
    bytes.extend_from_slice(&to.as_bytes()[same..]);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deletes(n: usize, then: &str) -> Vec<u8> {
        let mut bytes = vec![DELETE; n];
        bytes.extend_from_slice(then.as_bytes());
        bytes
    }

    #[test]
    fn more_words_are_added_to_those_typed() {
        assert_eq!(retyped("", "xin"), deletes(0, "xin"));
        assert_eq!(retyped("xin", "xin chào"), deletes(0, " chào"));
        assert_eq!(retyped("xin chào", "xin chào"), Vec::<u8>::new());
    }

    #[test]
    fn what_is_heard_otherwise_now_is_typed_again_from_where_it_differs() {
        assert_eq!(retyped("xin chao ban", "xin chào bạn"), deletes(6, "ào bạn"));
        assert_eq!(retyped("hello world", "Hello world. "), deletes(11, "Hello world. "));
        assert_eq!(retyped("gửi", ""), deletes(3, ""));
    }

    #[test]
    fn a_letter_with_its_accents_is_one_delete() {
        // The tone as a character of its own, after its letter.
        assert_eq!(retyped("xoa\u{301}", "xo"), deletes(1, ""));
        assert_eq!(retyped("a\u{301}", "a"), deletes(1, "a"));
        assert_eq!(retyped("ok 👍🏽", "ok"), deletes(2, ""));
    }
}
