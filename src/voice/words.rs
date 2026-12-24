//! What a finished piece of speech does: words to type, or a command.

use crate::find;

/// What a finished piece of speech does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spoken {
    Nothing,
    /// To be typed; it ends with a space, so that the next piece joins on.
    Text(String),
    /// Press Return.
    Send,
    /// Clear the line.
    Clear,
    /// Turn voice off.
    Off,
}

impl Spoken {
    /// It acts on what is typed already.
    pub fn is_command(&self) -> bool {
        matches!(self, Spoken::Send | Spoken::Clear)
    }
}

const SEND: &[&str] = &["gửi", "gửi đi", "gởi", "gởi đi", "send", "enter"];
const CLEAR: &[&str] = &["xoá", "xoá hết", "clear"];
const OFF: &[&str] = &["tắt mic", "tắt micro", "stop listening"];

/// What `text`, all that was said between two pauses, does. Only a command
/// said alone is one: in a sentence its words are words.
pub fn interpret(text: &str) -> Spoken {
    let said = normal(text);
    let blank = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '.' | ',' | '!' | '?' | '…' | '。' | '、');
    if text.chars().all(blank) {
        return Spoken::Nothing;
    }
    let is = |commands: &[&str]| commands.iter().any(|c| normal(c) == said);
    if is(SEND) {
        return Spoken::Send;
    }
    if is(CLEAR) {
        return Spoken::Clear;
    }
    if is(OFF) {
        return Spoken::Off;
    }
    // Pasted into a program that does not bracket it, a line break would be
    // Return.
    let line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    Spoken::Text(format!("{} ", line.trim()))
}

/// `text` as commands are compared: lowercase, without what is around its
/// first and last letters, its letters taken apart from their accents. The tone mark goes
/// to the end of its word, as "xoá" and "xóa" are one word.
fn normal(text: &str) -> String {
    // An accent can be a character of its own, after its letter.
    let text = text.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '\u{300}'..='\u{36f}'));
    let words = text.split_whitespace().map(|word| {
        let mut letters = Vec::new();
        for c in word.chars() {
            find::push_norm(c, &mut letters);
        }
        // Grave, acute, tilde, hook above, dot below.
        let tone = |c: &char| matches!(c, '\u{300}' | '\u{301}' | '\u{303}' | '\u{309}' | '\u{323}');
        let (tones, mut letters): (Vec<char>, Vec<char>) = letters.into_iter().partition(tone);
        letters.extend(tones);
        letters.into_iter().collect::<String>()
    });
    words.collect::<Vec<_>>().join(" ")
}

/// `text` as it goes into a one-line field after `before`: the space between
/// two pieces comes first there, as one at the end would be searched for.
pub fn joined(before: &str, text: &str) -> String {
    let space = if before.is_empty() || before.ends_with(char::is_whitespace) { "" } else { " " };
    format!("{space}{}", text.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Spoken {
        Spoken::Text(t.into())
    }

    #[test]
    fn a_command_said_alone_is_one() {
        for said in ["gửi", "Gửi.", " GỬI ĐI! ", "gửi  đi", "send", "Send…", "Enter?", "enter ,", "send。", "“Gửi.”", "gửi;", "(send)", "gởi", "Gởi đi."] {
            assert_eq!(interpret(said), Spoken::Send, "{said}");
        }
        for said in ["xoá", "xóa", "Xoá hết.", "Xóa hết", "clear", "Clear."] {
            assert_eq!(interpret(said), Spoken::Clear, "{said}");
        }
        for said in ["tắt mic", "Tắt micro.", "Stop listening."] {
            assert_eq!(interpret(said), Spoken::Off, "{said}");
        }
    }

    #[test]
    fn both_unicode_forms_are_the_same_word() {
        // Composed, and decomposed with either placement of the tone.
        for said in ["xo\u{e1}", "x\u{f3}a", "xoa\u{301}", "xo\u{301}a", "XO\u{301}A."] {
            assert_eq!(interpret(said), Spoken::Clear, "{said:?}");
        }
        for said in ["g\u{1eed}i", "gu\u{31b}\u{309}i", "g\u{1b0}\u{309}i \u{111}i"] {
            assert_eq!(interpret(said), Spoken::Send, "{said:?}");
        }
        for said in ["t\u{1eaf}t mic", "ta\u{306}\u{301}t mic"] {
            assert_eq!(interpret(said), Spoken::Off, "{said:?}");
        }
        // Another tone, or none, is another word.
        for said in ["xoa", "xoà", "gưi", "tất mic"] {
            assert_eq!(interpret(said), Spoken::Text(format!("{said} ")));
        }
    }

    #[test]
    fn anything_else_is_typed_as_given_and_a_space() {
        assert_eq!(interpret("Gửi email cho Lan."), text("Gửi email cho Lan. "));
        assert_eq!(interpret("clear the cache"), text("clear the cache "));
        assert_eq!(interpret(" git status "), text("git status "));
        for said in ["", "  ", "\n", ".", " … "] {
            assert_eq!(interpret(said), Spoken::Nothing, "{said:?}");
        }
        // Signs alone are no command, and are typed.
        assert_eq!(interpret("👍"), text("👍 "));
        // Neither Return nor an escape gets in with the words.
        assert_eq!(interpret("ls\r\nrm x\n"), text("ls  rm x "));
        assert_eq!(interpret("a\u{1b}[201~b"), text("a [201~b "));
    }

    #[test]
    fn pieces_join_in_a_field() {
        assert_eq!(joined("", "one "), "one");
        assert_eq!(joined("one", "two "), " two");
        assert_eq!(joined("one ", "two "), "two");
    }
}
