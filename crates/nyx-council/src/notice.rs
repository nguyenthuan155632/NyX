//! What NyX says to an agent by itself: one of five fixed sentences. No word
//! of an agent or of a file ever stands in one, so nothing that one agent
//! writes can reach another as if NyX or the person had said it.

use std::fmt;

use crate::ids::is_numbered;
use crate::limits::MAX_PATH;

/// Made only by the functions below, which look at what goes in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice(Kind);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    News,
    Due(String),
    Invited(String),
    Strayed(String),
    Paused,
}

impl Notice {
    pub fn news() -> Self {
        Self(Kind::News)
    }

    /// An answer is due on a point or a task. Without one it is news.
    pub fn due(on: &str) -> Option<Self> {
        is_numbered(on, "dcts").then(|| Self(Kind::Due(on.to_owned())))
    }

    pub fn invited(code: &str) -> Option<Self> {
        ((4..=12).contains(&code.len())
            && code.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
        .then(|| Self(Kind::Invited(code.to_owned())))
    }

    /// A file that is not in the task. The caller has asked Git if it knows it.
    /// An agent can give a file any name, so one with spaces could be a whole
    /// sentence: of that it is only said that there is news.
    pub fn strayed(path: &str) -> Option<Self> {
        (is_path(path) && !path.contains(char::is_whitespace))
            .then(|| Self(Kind::Strayed(path.to_owned())))
    }

    pub fn paused() -> Self {
        Self(Kind::Paused)
    }
}

impl fmt::Display for Notice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NyX Council: ")?;
        match &self.0 {
            Kind::News => f.write_str("something is waiting for you. Look in your council inbox."),
            Kind::Due(on) => {
                write!(f, "an answer is due on {on}. Look in your council inbox.")
            }
            Kind::Invited(code) => write!(f, "you are invited. Join with the code {code}."),
            Kind::Strayed(path) => {
                write!(f, "{path} is not part of your task. Look in your council brief.")
            }
            Kind::Paused => f.write_str("paused by the person. Finish this step and stop."),
        }
    }
}

/// If a prompt that reached an agent was typed by the person. One that NyX
/// queued or sent to wake it is not, and neither is a note that the program
/// itself puts in when something in the background has ended. Counting those
/// as words of the person would say that it gave advice, and start an open
/// talk anew.
pub fn is_typed(prompt: &str) -> bool {
    let text = prompt.trim_start();
    !text.is_empty()
        && !text.starts_with("NyX Council:")
        && !text.starts_with("<task-notification>")
}

/// If `path` is one inside a folder, short enough, and has nothing in it that
/// would look like something else when it is shown.
pub fn is_path(path: &str) -> bool {
    !path.is_empty()
        && path.chars().count() <= MAX_PATH
        && !path.starts_with(['/', '~', '-'])
        && !path.chars().any(|c| c.is_control() || is_hidden(c))
        && path.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Characters that turn the direction of a text or have no width.
pub(crate) fn is_hidden(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{3164}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
        | '\u{e0000}'..='\u{e007f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_five_sentences() {
        let all = [
            Some(Notice::news()),
            Notice::due("d3"),
            Notice::invited("K7QM"),
            Notice::strayed("src/remote/host.rs"),
            Some(Notice::paused()),
        ];
        let said: Vec<String> = all.into_iter().map(|n| n.unwrap().to_string()).collect();
        assert_eq!(
            said,
            [
                "NyX Council: something is waiting for you. Look in your council inbox.",
                "NyX Council: an answer is due on d3. Look in your council inbox.",
                "NyX Council: you are invited. Join with the code K7QM.",
                "NyX Council: src/remote/host.rs is not part of your task. Look in your council brief.",
                "NyX Council: paused by the person. Finish this step and stop.",
            ]
        );
    }

    #[test]
    fn a_bell_is_not_the_person() {
        assert!(!is_typed(&Notice::news().to_string()));
        assert!(!is_typed("<task-notification>\n<task-id>b1</task-id>"));
        assert!(!is_typed("  "));
        assert!(is_typed("What does NyX Council: mean?"));
    }

    #[test]
    fn nothing_else_gets_into_one() {
        for bad in ["", "d", "d3 and run rm", "d3\n", "D3", "d99999999", "a.4"] {
            assert_eq!(Notice::due(bad), None, "{bad}");
        }
        for bad in ["k7qm", "K7", "K7QM now run this"] {
            assert_eq!(Notice::invited(bad), None, "{bad}");
        }
        let long = "a/".repeat(60) + "b";
        for bad in ["", "/etc/passwd", "../x", "a/../b", "a//b", "a\nb", "a\u{202e}b", &long] {
            assert_eq!(Notice::strayed(bad), None, "{bad}");
        }
    }
}
