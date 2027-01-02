//! The names of things, and the form each must have.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// Milliseconds since 1970, as the caller's clock says.
pub type Millis = u64;
/// The place of an event in the log, from 1.
pub type Seq = u64;

/// Where new names and the order of a blind round come from. The only thing in
/// here that is not worked out, so a test can say what it gives.
pub trait Ids {
    /// Any number, each as likely as the other.
    fn random(&mut self) -> u64;
}

impl<F: FnMut() -> u64> Ids for F {
    fn random(&mut self) -> u64 {
        self()
    }
}

/// `n` characters of `of`, drawn by chance.
pub(crate) fn draw(ids: &mut dyn Ids, of: &[u8], n: usize) -> String {
    (0..n).map(|_| of[(ids.random() % of.len() as u64) as usize] as char).collect()
}

/// Without letters that look alike.
const SMALL: &[u8] = b"23456789abcdefghjkmnpqrstvwxyz";
const LARGE: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

macro_rules! names {
    ($($(#[$about:meta])* $name:ident)*) => {$(
        $(#[$about])*
        #[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<&str> for $name {
            fn from(text: &str) -> Self {
                Self(text.to_owned())
            }
        }
    )*};
}

names! {
    /// `cn_` and 8 letters.
    CouncilId
    /// `op_` and 26 characters: one intent of whoever acts.
    OpId
    /// `main`, or `f1`.
    BranchId
    /// `d3`, or `c1` of a contract.
    DecisionId
    /// `t2`.
    TaskId
    /// `e5`.
    EvidenceId
    /// `x1`.
    ExperimentId
    /// `s1`. Not the letter of evidence, so that `read` knows which is meant.
    EnvelopeId
    /// `a.4`: seat and number.
    ClaimId
    /// `d3.7` in a topic, `m12` in the open talk.
    TurnId
    /// `w2`: a private note.
    NoteId
    /// `u1`: an act that waits until the person says who it was.
    WaitId
    /// `i58`: what the event 58 brought to a seat.
    ItemId
    /// `pg_58a`.
    PageId
    /// `m1`, for the project.
    MemId
    /// A part of a plan: `objective`, `d3`, `t2`, `checks`, `scope`, `target`.
    PartId
    /// The SHA-256 of a content, in 64 hex digits.
    Hash
    /// A commit of Git, as Git writes it.
    Commit
}

impl Hash {
    /// 64 hex digits in small letters, and nothing else.
    pub fn is_form(&self) -> bool {
        self.0.len() == 64 && self.0.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }

    /// The first characters, as people see them.
    pub fn short(&self, n: usize) -> &str {
        self.0.get(..n).unwrap_or(&self.0)
    }

    /// If `given` is this hash, or a beginning of it that is long enough to
    /// mean it.
    pub fn begins(&self, given: &str) -> bool {
        given.len() >= 6 && self.0.starts_with(given)
    }
}

impl BranchId {
    pub fn main() -> Self {
        Self("main".into())
    }

    pub fn is_main(&self) -> bool {
        self.0 == "main"
    }
}

impl CouncilId {
    pub fn new(ids: &mut dyn Ids) -> Self {
        Self(format!("cn_{}", draw(ids, SMALL, 8)))
    }
}

impl OpId {
    pub fn new(ids: &mut dyn Ids) -> Self {
        Self(format!("op_{}", draw(ids, LARGE, 26)))
    }

    /// An agent may give its own, in any of the usual forms.
    pub fn is_form(&self) -> bool {
        (4..=80).contains(&self.0.len())
            && self.0.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
    }
}

/// The code of an invitation: short, as a person may have to type it.
pub(crate) fn code(ids: &mut dyn Ids) -> String {
    draw(ids, b"23456789ABCDEFGHJKMNPQRSTVWXYZ", 4)
}

/// If `text` is one of `letters` and a number, such as `d3`.
pub fn is_numbered(text: &str, letters: &str) -> bool {
    let mut all = text.chars();
    all.next().is_some_and(|c| letters.contains(c))
        && (1..=6).contains(&all.as_str().len())
        && all.as_str().bytes().all(|b| b.is_ascii_digit())
}

/// A place in a Council: `a` to `e`. It stays when its agent changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SeatId(u8);

impl SeatId {
    pub const A: Self = Self(0);
    pub const B: Self = Self(1);

    /// The place number `n`, from 0.
    pub fn nth(n: usize) -> Option<Self> {
        (n < crate::limits::MAX_SEATS).then_some(Self(n as u8))
    }

    pub fn letter(self) -> char {
        (b'a' + self.0) as char
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.as_bytes() {
            [b] if b.is_ascii_lowercase() => Self::nth((b - b'a') as usize),
            _ => None,
        }
    }
}

impl fmt::Display for SeatId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.letter())
    }
}

impl Serialize for SeatId {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for SeatId {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        Self::parse(&text).ok_or_else(|| de::Error::custom("a seat is a letter from a to e"))
    }
}

/// For fields that are left out of JSON when they say nothing.
pub(crate) fn none<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}
