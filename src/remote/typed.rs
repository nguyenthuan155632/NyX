//! What a person put into a pane, as far as it matters for a first prompt that waits for
//! the agent there (see `first`): whether text of theirs stands in the prompt of the agent.
//! A key that puts nothing there is not counted, and a letter that answers a question is
//! told from text. What was typed is not kept.

/// What came in, the more the later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Put {
    /// Keys such as Esc, an arrow or Return alone.
    Nothing,
    /// What answers a question: `y`, `no`, the number of an option.
    Answer,
    /// What no question takes for an answer.
    Text,
}

/// The longest line that can be an answer.
const ANSWER: usize = 3;
/// Stands in the line for what is in no answer.
const OTHER: char = '?';
/// Ctrl-V, with which an agent takes a picture from the clipboard.
const TAKES_PICTURE: char = '\x16';

/// See the module.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Typed {
    /// What came since the last Return, only as long as it can be an answer.
    line: String,
    /// The most that a line before it was.
    sent: Option<Put>,
}

fn is(line: &str) -> Put {
    match line {
        "" => Put::Nothing,
        "yes" | "no" => Put::Answer,
        _ if line.len() <= ANSWER && line.chars().all(|c| c.is_ascii_digit() || matches!(c, 'y' | 'n')) => Put::Answer,
        _ => Put::Text,
    }
}

impl Typed {
    /// The `bytes` of a key, or of what was pasted, go to the terminal.
    pub fn put(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        // In marked text a Return is a line break.
        let marked = text.starts_with("\x1b[200~");
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            match c {
                '\x1b' => skip_key(&mut chars),
                '\r' if !marked => {
                    self.sent = self.sent.max(Some(self.open()));
                    self.line.clear();
                }
                TAKES_PICTURE => self.push(OTHER),
                c if c.is_control() || c.is_whitespace() => {}
                c => self.push(c.to_ascii_lowercase()),
            }
        }
    }

    /// A text that is no answer was put into the prompt.
    pub fn put_text(&mut self) {
        self.push(OTHER);
    }

    fn push(&mut self, c: char) {
        if self.line.len() <= ANSWER {
            self.line.push(if c.is_ascii_digit() || "yesno".contains(c) { c } else { OTHER });
        }
    }

    /// What no Return came after.
    pub fn open(&self) -> Put {
        is(&self.line)
    }

    /// The most of all that came.
    pub fn most(&self) -> Put {
        self.open().max(self.sent.unwrap_or(Put::Nothing))
    }

    pub fn forget(&mut self) {
        *self = Self::default();
    }
}

/// Passes over the rest of the key that an Esc begins, or over the mark of pasted text.
fn skip_key(chars: &mut std::str::Chars) {
    match chars.next() {
        Some('[') => drop(chars.find(|c| matches!(c, '\x40'..='\x7e'))),
        Some('O') => drop(chars.next()),
        // Esc alone, or a letter with Option.
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(all: &[&str]) -> Typed {
        let mut typed = Typed::default();
        all.iter().for_each(|bytes| typed.put(bytes.as_bytes()));
        typed
    }

    #[test]
    fn a_key_that_puts_nothing_into_a_prompt_is_not_counted() {
        for key in ["\x1b", "\x1b[A", "\x1bOB", "\x1b[Z", "\x1b[1;5C", "\x1b[13;2u", "\x1bb", "\r", "\t", "\x03", "\x7f", " ", "\x1b[200~\r\x1b[201~"] {
            assert_eq!(typed(&[key]).most(), Put::Nothing, "{key:?}");
        }
        assert_eq!(typed(&["\x1b[B", "\x1b[B", "\r", "\x1b"]).most(), Put::Nothing);
    }

    #[test]
    fn an_answer_is_told_from_text() {
        for answer in [&["y"][..], &["N"], &["2"], &["y", "e", "s"], &["No", "\r"], &["1", "\r", "y", "\r"], &["1", "\x1b[B", "\r"]] {
            assert_eq!(typed(answer).most(), Put::Answer, "{answer:?}");
        }
        for text in [&["Look"][..], &["h"], &["y", " ", "do it"], &["yes, all"], &["12345"], &["ý"], &["hi", "\r", "y"], &["\x1b[200~Look\r1\x1b[201~"], &["\x16"]] {
            assert_eq!(typed(text).most(), Put::Text, "{text:?}");
        }
        assert_eq!((typed(&["Look", "\r"]).open(), typed(&["1", "\r", "Look"]).open()), (Put::Nothing, Put::Text));
    }

    #[test]
    fn what_was_typed_is_not_kept() {
        let mut all = typed(&["A secret, 12345 and more"]);
        assert!(all.line.len() <= ANSWER + 1 && !all.line.contains('a'));
        all.forget();
        assert_eq!(all, Typed::default());
        all.put_text();
        assert_eq!(all.most(), Put::Text);
    }
}
