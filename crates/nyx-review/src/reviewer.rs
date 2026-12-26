//! Who finds things in a review: the one who started it, and the contributors
//! that one let in. A reviewer goes by a name, which no other of the review
//! has, and by its place in `Review::reviewers`, which never changes.
//!
//! A contributor often works in the pane of the one who started the review,
//! so its pane does not tell who it is. What does is a [`Token`]: whoever has
//! it publishes as that contributor. The store keeps it and nothing else
//! does: no answer but the first has it, and no file.

use std::fmt;
use std::io::Read;

use serde::{Deserialize, Serialize};

use crate::limits::{self, MAX_AGENT, MAX_ROLE};
use crate::review::Pane;

/// The word for the person at the screen, where a reviewer's name would be.
pub const PERSON: &str = "person";
/// The word for who started a review without `--agent`.
pub const UNNAMED: &str = "agent";

/// Somebody who finds things.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reviewer {
    /// `--agent` of `nyx review start`, or `--name` of a contributor, who
    /// always has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What it looks for, in its own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

impl Reviewer {
    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(UNNAMED)
    }

    /// Whether every part is within its bounds.
    pub fn check(&self) -> Result<(), String> {
        check_name(self.name.as_deref())?;
        self.role.iter().try_for_each(|r| limits::line("role", r, MAX_ROLE))
    }

    /// Whether nobody could tell the two apart.
    pub(crate) fn is_like(&self, other: &Reviewer) -> bool {
        self.name().to_lowercase() == other.name().to_lowercase()
    }
}

/// The name of a reviewer, as `--agent` or `--name` gives it.
pub(crate) fn check_name(name: Option<&str>) -> Result<(), String> {
    let Some(name) = name else { return Ok(()) };
    limits::line("agent", name, MAX_AGENT)?;
    if name.starts_with('-') {
        return Err(format!("agent {name:?} starts with a dash, as an option does"));
    }
    if name.trim() != name {
        return Err("agent starts or ends with a space".into());
    }
    if name.eq_ignore_ascii_case(PERSON) {
        return Err(format!("agent is {name:?}, which stands for the person at the screen"));
    }
    Ok(())
}

/// One finding of a review. Two reviewers may give two findings the same id,
/// so whose it is belongs to it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FindingId {
    /// An index in `Review::reviewers`.
    pub by: usize,
    /// `Finding::id`.
    pub id: String,
}

impl FindingId {
    pub fn new(by: usize, id: &str) -> FindingId {
        FindingId { by, id: id.into() }
    }

    /// What `Display` wrote.
    pub fn parse(text: &str) -> Option<FindingId> {
        let (by, id) = text.split_once('/')?;
        Some(FindingId { by: by.parse().ok()?, id: id.into() })
    }
}

impl fmt::Display for FindingId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.by, self.id)
    }
}

/// Who said something about a finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    /// The one at the screen, whose word goes over every other.
    Person,
    /// An index in `Review::reviewers`.
    Reviewer(usize),
}

/// What a contributor publishes with: `c_` and 32 digits that nobody guesses.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Token(String);

impl Token {
    /// The token written as `text`. Whether it is one is only known to the
    /// store.
    pub fn given(text: &str) -> Token {
        Token(text.into())
    }

    /// One that was never given to anybody.
    pub(crate) fn fresh() -> Result<Token, String> {
        let mut bytes = [0; 16];
        let random = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes));
        random.map_err(|e| format!("there are no random numbers to make a token of: {e}"))?;
        Ok(Token(format!("c_{:032x}", u128::from_ne_bytes(bytes))))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Never the token itself: what prints a message for a person to read, such
/// as an error, is no place for it.
impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(…)")
    }
}

/// Whom a message is from: the pane it was sent in, and the token it came
/// with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub pane: Pane,
    pub token: Option<Token>,
}

impl From<Pane> for Sender {
    fn from(pane: Pane) -> Sender {
        Sender { pane, token: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_new_each_time_and_is_not_printed() {
        let (a, b) = (Token::fresh().unwrap(), Token::fresh().unwrap());
        assert_ne!(a, b);
        assert!(a.as_str().len() == 34 && a.as_str().starts_with("c_"), "{}", a.as_str());
        assert_eq!(format!("{:?}", Sender { pane: Pane { pid: 1, pane: 2 }, token: Some(a) }), "Sender { pane: Pane { pid: 1, pane: 2 }, token: Some(Token(…)) }");
    }

    #[test]
    fn a_finding_is_named_with_its_reviewer() {
        let id = FindingId::new(3, "a.b:c");
        assert_eq!((id.to_string().as_str(), FindingId::parse("3/a.b:c")), ("3/a.b:c", Some(id)));
        assert_eq!((FindingId::parse("a"), FindingId::parse("x/a")), (None, None));
    }

    #[test]
    fn a_name_is_one_line_and_not_the_persons() {
        for (name, why) in [("", "empty"), ("a\nb", "one line"), ("Person", "stands for the person"), (" a", "a space"), ("-x", "starts with a dash")] {
            assert!(check_name(Some(name)).unwrap_err().contains(why), "{name:?}");
        }
        let (a, b) = (Reviewer { name: Some("Perf".into()), role: None }, Reviewer { name: Some("perf".into()), role: Some("speed".into()) });
        assert!(a.is_like(&b) && !a.is_like(&Reviewer::default()));
    }
}
