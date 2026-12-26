//! What a request of `nyx pilot` is made of: the reference an agent was given
//! and the words it says there. It needs nothing else of Pilot or the app, so
//! whoever reads the requests of the socket can do without them.

use unicode_segmentation::UnicodeSegmentation;

use super::clean::line;
use super::unseen;

/// Most characters of what an agent says at a target.
pub const MOST_WORDS: usize = crate::status::MAX_TEXT;

/// Names one target to the agent that was given it. It says nothing of the
/// target, and cannot be guessed: 80 random bits.
#[derive(Clone, PartialEq, Eq)]
pub struct Ref(String);

/// Without those that are read for another one.
pub(super) const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
const LETTERS_LONG: usize = 16;

impl Ref {
    pub fn fresh() -> Self {
        let mut bytes = [0u8; LETTERS_LONG];
        // SAFETY: fills the buffer, which is as long as told, and never fails.
        unsafe { libc::arc4random_buf(bytes.as_mut_ptr().cast(), bytes.len()) };
        Self("p_".chars().chain(bytes.iter().map(|b| LETTERS[usize::from(b % 32)] as char)).collect())
    }

    /// `word` as a reference, when it has the form of one.
    pub fn parse(word: &str) -> Option<Self> {
        let letters = word.strip_prefix("p_")?.as_bytes();
        (letters.len() == LETTERS_LONG && letters.iter().all(|b| LETTERS.contains(b))).then(|| Self(word.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Not which one: it is in no log.
impl std::fmt::Debug for Ref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ref(p_…)")
    }
}

/// What an agent says at a target: one line of text that shows as it is.
#[derive(Clone, PartialEq, Eq)]
pub struct Words(String);

/// Not what it says: that is about what was shared, and in no log.
impl std::fmt::Debug for Words {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Words({} bytes)", self.0.len())
    }
}

impl Words {
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.chars().any(char::is_control) {
            return Err("the label has a line break or another control character in it: it is one line of plain text".into());
        }
        let long = text.chars().count();
        if long > MOST_WORDS {
            return Err(format!("this label has {long} characters, and at most {MOST_WORDS} are shown"));
        }
        let text: String = line(text).graphemes(true).map(low).collect();
        if text.trim().is_empty() {
            return Err("the label is empty: say in a few words what is to be seen there".into());
        }
        Ok(Self(text))
    }

    pub fn text(&self) -> &str {
        &self.0
    }
}

/// A letter with no more on it than any script puts there: with dozens of
/// accents it would reach over what is above and below it. The parts of an
/// emoji are not on top of each other.
fn low(letter: &str) -> &str {
    const MOST: usize = 6;
    letter.char_indices().filter(|(_, c)| !unseen::builds(*c)).nth(MOST).map_or(letter, |(end, _)| &letter[..end])
}
