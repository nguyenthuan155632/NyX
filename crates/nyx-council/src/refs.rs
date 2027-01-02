//! What a text can point at.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::Value;

use crate::ids::{ClaimId, Commit, DecisionId, EvidenceId, SeatId, TurnId, is_numbered, none};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum Ref {
    Claim(ClaimId),
    Turn(TurnId),
    Evidence(EvidenceId),
    Decision(DecisionId),
    Lines {
        file: String,
        from: u32,
        to: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Commit>,
    },
    Diff {
        range: String,
        file: String,
        side: Side,
        line: u32,
    },
    /// A place in a transcript.
    Terminal {
        session: String,
        item: String,
    },
    Page {
        url: String,
        #[serde(default, skip_serializing_if = "none")]
        element: String,
    },
    Finding(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Old,
    New,
}

impl Ref {
    /// The short form that agents write: `e2`, `d3`, `a.4`, `d3.7`, `m12`,
    /// `src/app.rs:61` or `src/app.rs:61-70`, or an address of a page.
    pub fn parse(text: &str) -> Option<Self> {
        if is_numbered(text, "e") {
            return Some(Self::Evidence(text.into()));
        }
        if is_numbered(text, "dc") {
            return Some(Self::Decision(text.into()));
        }
        if is_numbered(text, "m") {
            return Some(Self::Turn(text.into()));
        }
        if text.starts_with("https://") || text.starts_with("http://") {
            return Some(Self::Page { url: text.into(), element: String::new() });
        }
        if let Some((seat, number)) = text.split_once('.')
            && !number.is_empty()
            && number.len() <= 6
            && number.bytes().all(|b| b.is_ascii_digit())
        {
            if SeatId::parse(seat).is_some() {
                return Some(Self::Claim(text.into()));
            }
            if is_numbered(seat, "dc") {
                return Some(Self::Turn(text.into()));
            }
        }
        let (file, lines) = text.rsplit_once(':')?;
        let (from, to) = lines.split_once('-').unwrap_or((lines, lines));
        let (from, to) = (from.parse().ok()?, to.parse().ok()?);
        (!file.is_empty() && from >= 1 && from <= to).then(|| Self::Lines {
            file: file.into(),
            from,
            to,
            at: None,
        })
    }

    /// The file it is in, if it is one of the repository.
    pub fn file(&self) -> Option<&str> {
        match self {
            Self::Lines { file, .. } | Self::Diff { file, .. } => Some(file),
            _ => None,
        }
    }
}

// Written in full, and read in the short form as well: that is what an agent
// writes.
impl Serialize for Ref {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        Self::serialize(self, to)
    }
}

impl<'de> Deserialize<'de> for Ref {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let wrong = || de::Error::custom("a reference is `d3`, `d3.7`, `a.4`, `e2` or `file:line`");
        match Value::deserialize(from)? {
            Value::String(text) => Self::parse(&text).ok_or_else(wrong),
            other => Self::deserialize(other).map_err(|_| wrong()),
        }
    }
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Claim(id) => id.fmt(f),
            Self::Turn(id) => id.fmt(f),
            Self::Evidence(id) => id.fmt(f),
            Self::Decision(id) => id.fmt(f),
            Self::Lines { file, from, to, .. } if from == to => write!(f, "{file}:{from}"),
            Self::Lines { file, from, to, .. } => write!(f, "{file}:{from}-{to}"),
            Self::Diff { file, line, .. } => write!(f, "{file}:{line}"),
            Self::Terminal { session, item } => write!(f, "{session}/{item}"),
            Self::Page { url, .. } => f.write_str(url),
            Self::Finding(id) => f.write_str(id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Ref;

    #[test]
    fn short_forms_are_read_and_written_the_same() {
        for text in ["e2", "d3", "c1", "a.4", "d3.7", "m12", "src/app.rs:61", "a b.rs:6-9"] {
            assert_eq!(Ref::parse(text).expect(text).to_string(), text);
        }
        for text in ["", "e", "z.4", "src/app.rs", "x.rs:9-6", "x.rs:0", "e1234567"] {
            assert_eq!(Ref::parse(text), None, "{text}");
        }
    }
}
