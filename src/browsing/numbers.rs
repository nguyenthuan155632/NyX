//! The numbers of what an agent was given of a page: `text 3`, `picture 2`. NyX
//! only knows that a reply was taken, not whether the agent still has it: its
//! output may have been cut, or its context shortened since. So each reply says
//! the number of what the agent holds then, and `--changes=N` names it.

use super::*;

/// Those of the texts, or of the pictures, of one pane.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Numbers {
    /// The last one that was given. It never goes back, not for another page and
    /// not for a reply nobody took: a number an agent still has from somewhere
    /// must not fit something else.
    last: u32,
    /// That of what the agent holds.
    pub(super) held: u32,
}

impl Numbers {
    /// The agent holds something else from now on.
    pub(super) fn go_on(&mut self) {
        self.last += 1;
        self.held = self.last;
    }

    /// Why what changed since `what` `n` cannot be told, if it cannot: that is
    /// not what the agent holds as far as NyX knows.
    pub(super) fn other(&self, n: Option<u32>, what: &str) -> Option<String> {
        n.filter(|n| *n != self.held).map(|n| format!("{what} {n} is not what you were given last, which was {what} {}", self.held))
    }
}

/// How a text that is given goes with what the agent holds of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Gives {
    /// It is some of the page, beside what it holds of the rest.
    Part,
    /// The page is read from its start.
    Start,
    /// The same, to one that does not have what it was given before.
    Anew,
}

/// The number after `--changes=`, of a `what`.
pub(super) fn number_of(what: &str, text: &str) -> Result<u32, String> {
    let number = if text.bytes().all(|b| b.is_ascii_digit()) { text.parse().ok() } else { None };
    number.filter(|n| *n > 0).ok_or_else(|| format!("--changes= takes the number of a {what} you were given, like 3"))
}

impl Page {
    /// `, text 3`, for the end of the line that says what is given of the page's
    /// text; nothing when the agent holds none.
    pub(super) fn text_number(&self) -> String {
        if self.known.is_some() { format!(", text {}", self.texts.held) } else { String::new() }
    }

    /// The same of the pictures of what is in view.
    pub(super) fn picture_number(&self) -> String {
        if self.pictured.view.is_some() { format!(", picture {}", self.shots.held) } else { String::new() }
    }

    /// Why a picture of what changed since the one `of` names cannot be made. With
    /// no picture given of the page, the picture itself says so.
    pub(super) fn other_picture(&self, of: Of) -> Option<String> {
        let Of::Changes(n) = of else { return None };
        self.pictured.view.as_ref().and_then(|_| self.shots.other(n, "picture"))
    }
}
