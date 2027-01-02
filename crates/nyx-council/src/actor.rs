//! Who acts.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de, ser::SerializeMap};

use crate::ids::SeatId;
use crate::seat::Sure;
use crate::stance::Person;

/// Who did something, or wants to. The binding of a session to its seat is the
/// work of the caller: here it is already known, with how sure it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Actor {
    Seat(Speaker),
    Person(Person),
    /// What NyX saw or does by rule.
    Nyx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Speaker {
    pub seat: SeatId,
    pub sure: Sure,
    /// A subagent of it. It has not read what it would sign. Of Claude Code it
    /// is the same process, and only `agent_id` in its hook events tells.
    pub helper: bool,
}

impl Actor {
    pub fn seat(seat: SeatId) -> Self {
        Self::known(seat, Sure::Client)
    }

    pub fn known(seat: SeatId, sure: Sure) -> Self {
        Self::Seat(Speaker { seat, sure, helper: false })
    }

    pub fn window() -> Self {
        Self::Person(Person::Window)
    }

    pub fn is_person(&self) -> bool {
        matches!(self, Self::Person(_))
    }

    pub fn as_seat(&self) -> Option<SeatId> {
        match self {
            Self::Seat(s) => Some(s.seat),
            _ => None,
        }
    }

    pub fn as_person(&self) -> Option<&Person> {
        match self {
            Self::Person(p) => Some(p),
            _ => None,
        }
    }

    /// As it is in the log, so that the state is the same when it is read again.
    pub(crate) fn as_written(&self) -> Self {
        match self {
            Self::Seat(s) if s.sure.is_sure() => Self::seat(s.seat),
            Self::Seat(s) => Self::known(s.seat, s.sure),
            other => other.clone(),
        }
    }

    /// If it was said by someone known by its own word only.
    pub fn is_own_word(&self) -> bool {
        matches!(self, Self::Seat(s) if !s.sure.is_sure())
    }
}

// `{"seat":"b"}`, `{"person":"window"}`, `{"nyx":true}`. How sure it was is
// written only where it matters for ever: `{"seat":"b","sure":"typed"}`.
impl Serialize for Actor {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let mut map = to.serialize_map(None)?;
        match self {
            Self::Seat(s) => {
                map.serialize_entry("seat", &s.seat)?;
                if !s.sure.is_sure() {
                    map.serialize_entry("sure", &s.sure)?;
                }
            }
            Self::Person(p) => map.serialize_entry("person", p)?,
            Self::Nyx => map.serialize_entry("nyx", &true)?,
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Actor {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Flat {
            seat: Option<SeatId>,
            sure: Option<Sure>,
            person: Option<Person>,
            nyx: Option<bool>,
        }
        let flat = Flat::deserialize(from)?;
        match flat {
            Flat { seat: Some(seat), sure, .. } => Ok(Self::known(seat, sure.unwrap_or_default())),
            Flat { person: Some(person), .. } => Ok(Self::Person(person)),
            Flat { nyx: Some(true), .. } => Ok(Self::Nyx),
            _ => Err(de::Error::custom("nobody did it")),
        }
    }
}
