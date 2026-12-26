//! Whether a program still takes pasted text as such, going by what it prints.
//! The screen says so for what was drawn on it; this follows what comes while
//! a draft is on its way, on the thread that writes it.

use nyx_vt::parser::{Actor, Parser, Sequence, StringKind, StringMode};

/// Follows the output of a program that asked for pasted text to be marked.
#[derive(Default)]
pub struct Marking {
    parser: Parser,
    seen: Seen,
}

#[derive(Default)]
struct Seen {
    /// It took that back (?2004), or everything (a full reset).
    unmarked: bool,
    /// An editor of NyX's has the screen (?5522).
    editor: bool,
}

impl Marking {
    /// Whether it does so after it printed `bytes` too.
    pub fn stays(&mut self, bytes: &[u8]) -> bool {
        self.parser.advance(&mut self.seen, bytes);
        !self.seen.unmarked && !self.seen.editor
    }
}

/// Only modes are of interest.
impl Actor for Seen {
    fn csi_dispatch(&mut self, seq: &Sequence) {
        if seq.private != b'?' || !seq.intermediates().is_empty() || !matches!(seq.final_byte, b'h' | b'l') {
            return;
        }
        let on = seq.final_byte == b'h';
        for mode in seq.params.as_slice() {
            match mode {
                2004 => self.unmarked = !on,
                5522 => self.editor = on,
                _ => {}
            }
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], final_byte: u8) {
        if intermediates.is_empty() && final_byte == b'c' {
            (self.unmarked, self.editor) = (true, false);
        }
    }

    fn string_mode(&mut self, _: StringKind, _: &[u8], _: Option<&Sequence>) -> StringMode {
        StringMode::Discard
    }

    fn print_ascii(&mut self, _: &[u8]) {}
    fn print_chars(&mut self, _: &[char]) {}
    fn execute(&mut self, _: u8) {}
    fn osc_dispatch(&mut self, _: &[u8], _: bool) {}
    fn dcs_dispatch(&mut self, _: &Sequence, _: &[u8]) {}
    fn apc_dispatch(&mut self, _: &[u8]) {}
    fn stream_data(&mut self, _: StringKind, _: &[u8]) {}
    fn stream_end(&mut self, _: StringKind, _: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_followed_through_all_it_prints() {
        let stays = |pieces: &[&str]| {
            let mut marking = Marking::default();
            pieces.iter().map(|p| marking.stays(p.as_bytes())).last().unwrap()
        };
        for printed in [&["working \u{1b}[31m…\u{1b}[0m"][..], &["\u{1b}[?25l\u{1b}[?2026h x \u{1b}[?2026l"], &["\u{1b}[?2004l", "\u{1b}[?2004h"], &["\u{1b}]0;\u{1b}[2004l\u{7}"], &["[?2004l"], &["\u{1b}[2004l"]] {
            assert!(stays(printed), "{printed:?}");
        }
        // Also in pieces, and with other modes.
        for printed in [&["\u{1b}[?2004l"][..], &["bye \u{1b}[?20", "04l", "$ "], &["\u{1b}[?1049;2004l"], &["\u{1b}[?2004h\u{1b}[?2004l"], &["\u{1b}c"], &["\u{1b}[?1049h\u{1b}[?5522h"]] {
            assert!(!stays(printed), "{printed:?}");
        }
    }
}
