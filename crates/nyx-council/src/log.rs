//! The list of events, and the line in which each stands on the disk:
//! `crc32 SPACE json`. So a line that was half written is seen.

use std::fmt;
use std::sync::Arc;

use serde::Deserialize;

use crate::event::{Event, VERSION};
use crate::ids::Seq;

/// Why a line is not read. The log is then open for reading up to there, and
/// nothing is guessed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// Made by a newer NyX: of this version, or with a kind of event that this
    /// one does not know.
    Newer(String),
    /// Cut off or damaged.
    Broken(String),
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Newer(what) => write!(f, "made by a newer NyX ({what})"),
            Self::Broken(why) => write!(f, "damaged: {why}"),
        }
    }
}

/// The CRC-32 of zip and PNG, without a table: a line is short.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// One event as its line, without the end of it.
pub fn line(event: &Event) -> String {
    let json = serde_json::to_string(event).unwrap_or_default();
    format!("{:08x} {json}", crc32(json.as_bytes()))
}

/// Reads a line.
pub fn read(line: &str) -> Result<Event, Unread> {
    let (crc, json) =
        line.split_once(' ').ok_or_else(|| Unread::Broken("no checksum".to_owned()))?;
    if u32::from_str_radix(crc, 16).ok() != Some(crc32(json.as_bytes())) {
        return Err(Unread::Broken("the checksum does not fit".to_owned()));
    }
    read_json(json)
}

/// Reads the JSON of an event. Fields that are not known are left out, as a
/// later NyX may only add some; a higher version or another kind of event is
/// not guessed at.
pub fn read_json(json: &str) -> Result<Event, Unread> {
    #[derive(Deserialize)]
    struct Version {
        v: u32,
    }
    let broken = |e: serde_json::Error| Unread::Broken(e.to_string());
    let Version { v } = serde_json::from_str(json).map_err(broken)?;
    if v > VERSION {
        return Err(Unread::Newer(format!("version {v}")));
    }
    // It is whole JSON of this version, so what does not fit is a kind or a
    // value that came later.
    serde_json::from_str(json).map_err(|why| {
        let map: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(json).unwrap_or_default();
        let known = ["v", "seq", "at", "by", "op", "branch"];
        match map.keys().find(|k| !known.contains(&k.as_str())) {
            Some(kind) => Unread::Newer(format!("event {kind}: {why}")),
            None => Unread::Broken(why.to_string()),
        }
    })
}

/// Events one after another, without gaps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Log {
    /// What comes before the first one that is here.
    before: Seq,
    events: Vec<Arc<Event>>,
}

impl Log {
    /// One that begins behind event `seq`: what was before is in a snapshot.
    pub fn after(seq: Seq) -> Self {
        Self { before: seq, events: Vec::new() }
    }

    /// Reads lines up to the first that cannot be read, and says why it ended
    /// there. Whoever opens the file looks if it was the last line.
    pub fn read<'a>(lines: impl IntoIterator<Item = &'a str>) -> (Self, Option<Unread>) {
        let mut log = Self::default();
        for (i, text) in lines.into_iter().enumerate() {
            match read(text) {
                Ok(event) if i == 0 => {
                    log.before = event.seq.saturating_sub(1);
                    log.push(event);
                }
                Ok(event) if Some(event.seq) == log.last().checked_add(1) => log.push(event),
                Ok(event) => {
                    let why = format!("event {} does not follow {}", event.seq, log.last());
                    return (log, Some(Unread::Broken(why)));
                }
                Err(why) => return (log, Some(why)),
            }
        }
        (log, None)
    }

    pub(crate) fn push(&mut self, event: Event) {
        self.events.push(Arc::new(event));
    }

    pub(crate) fn put_before(&mut self, earlier: Log) {
        let wanted = self.before;
        let mut events: Vec<_> = earlier.events.into_iter().filter(|e| e.seq <= wanted).collect();
        if events.last().is_some_and(|e| e.seq == wanted) {
            self.before = earlier.before;
            events.append(&mut self.events);
            self.events = events;
        }
    }

    pub fn events(&self) -> impl DoubleEndedIterator<Item = &Event> {
        self.events.iter().map(AsRef::as_ref)
    }

    pub fn get(&self, seq: Seq) -> Option<&Event> {
        let i = seq.checked_sub(self.before)?.checked_sub(1)?;
        self.events.get(usize::try_from(i).ok()?).map(AsRef::as_ref)
    }

    /// The number of the last event, 0 if there is none.
    pub fn last(&self) -> Seq {
        self.before.saturating_add(self.events.len() as Seq)
    }

    /// If it begins with the first event there was.
    pub fn is_whole(&self) -> bool {
        self.before == 0
    }
}

impl FromIterator<Event> for Log {
    fn from_iter<I: IntoIterator<Item = Event>>(events: I) -> Self {
        let events: Vec<_> = events.into_iter().map(Arc::new).collect();
        Self { before: events.first().map_or(0, |e| e.seq.saturating_sub(1)), events }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksum_is_the_usual_one() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn a_damaged_or_newer_line_is_not_guessed_at() {
        let good = r#"{"v":1,"seq":1,"at":5,"by":{"nyx":true},"op":"op_1","paused":{},"more":7}"#;
        let line = format!("{:08x} {good}", crc32(good.as_bytes()));
        assert_eq!(read(&line).unwrap().body.kind(), "paused");
        for cut in 0..line.len() {
            assert!(matches!(read(&line[..cut]), Err(Unread::Broken(_))), "{cut}");
        }
        assert!(matches!(read_json(&good.replace("\"v\":1", "\"v\":2")), Err(Unread::Newer(_))));
        let other = good.replace("paused", "danced").replace(",\"more\":7", "");
        assert!(
            matches!(read_json(&other), Err(Unread::Newer(w)) if w.starts_with("event danced"))
        );
    }
}
