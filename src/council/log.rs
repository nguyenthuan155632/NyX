//! The file of events of a Council, `log.jsonl`. It is only ever added to.
//!
//! A line is `crc32 SPACE json`, as `nyx_council::log` has it. Behind the events of one act
//! stands an empty line, which is written together with them: an act of which the last part
//! did not get to the disk was never answered with `ok`, and is cut off whole. Without it
//! half of an act would stay, and the name of its operation would say that it was done.

use nyx_council::{Event, Unread, log};

/// How a log ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    Whole,
    /// The last act is not all there.
    Cut,
    /// A line in the middle cannot be read.
    Damaged(String),
    Newer(String),
}

pub struct Read {
    pub events: Vec<Event>,
    /// The checksum of each, as it stands before it.
    pub sums: Vec<u32>,
    /// How many bytes the whole acts take.
    pub length: u64,
    pub end: End,
}

/// The lines of one act.
pub fn lines(events: &[Event]) -> String {
    let mut text: String = events.iter().map(|event| log::line(event) + "\n").collect();
    text.push('\n');
    text
}

/// The checksum in the line of `event`.
pub fn sum(event: &Event) -> u32 {
    sum_of(&log::line(event))
}

fn sum_of(line: &str) -> u32 {
    line.split(' ').next().and_then(|sum| u32::from_str_radix(sum, 16).ok()).unwrap_or(0)
}

/// All the acts in `bytes`, up to the first that is not whole.
pub fn read(bytes: &[u8]) -> Read {
    let (mut events, mut sums) = (Vec::new(), Vec::new());
    // Of the acts that are whole.
    let (mut whole, mut length, mut at) = (0, 0, 0);
    let mut end = End::Whole;
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        at += line.len();
        let Some(line) = line.strip_suffix(b"\n") else {
            end = End::Cut;
            break;
        };
        if line.is_empty() {
            (whole, length) = (events.len(), at);
            continue;
        }
        let read = std::str::from_utf8(line).map_err(|_| Unread::Broken("it is no text".into())).and_then(|line| Ok((log::read(line)?, sum_of(line))));
        match read {
            Ok((event, sum)) => {
                events.push(event);
                sums.push(sum);
            }
            Err(Unread::Newer(what)) => {
                end = End::Newer(what);
                break;
            }
            Err(Unread::Broken(why)) => {
                // Nothing of a later act is behind it, so it is the end of the last one.
                let last = !bytes[at..].windows(2).any(|two| two == b"\n\n");
                end = if last { End::Cut } else { End::Damaged(why) };
                break;
            }
        }
    }
    if end == End::Whole && whole < events.len() {
        end = End::Cut;
    }
    events.truncate(whole);
    sums.truncate(whole);
    Read { events, sums, length: length as u64, end }
}

#[cfg(test)]
pub mod tests {
    use nyx_council::{AgentKind, Act, Actor, Council, Do, Mode, Start};

    use super::*;

    /// The acts of a small Council.
    pub fn acts(n: usize) -> Vec<Vec<Event>> {
        let mut council = Council::new();
        let mut next = 7u64;
        let mut ids = move || {
            next = next.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            next >> 7
        };
        let start = Start::new("Keep what was said", Mode::Debate, &[AgentKind::Claude, AgentKind::Codex]);
        let what = |i: usize| match i {
            0 => Do::Create(start.clone()),
            i => Do::Objective { text: format!("Objective {i}") },
        };
        (0..n)
            .map(|i| {
                let events = council.decide(Actor::window(), Act::new(what(i)), 1000 + i as u64, &mut ids).unwrap();
                events.iter().for_each(|event| council.apply(event));
                events
            })
            .collect()
    }

    fn text(acts: &[Vec<Event>]) -> Vec<u8> {
        acts.iter().map(|act| lines(act)).collect::<String>().into_bytes()
    }

    #[test]
    fn what_was_written_is_read() {
        let acts = acts(4);
        let bytes = text(&acts);
        let read = read(&bytes);
        assert_eq!((read.end, read.length), (End::Whole, bytes.len() as u64));
        assert_eq!(read.events, acts.concat());
        assert_eq!(read.sums, acts.concat().iter().map(sum).collect::<Vec<_>>());
        assert_eq!(super::read(b"").end, End::Whole);
    }

    #[test]
    fn wherever_it_is_cut_only_whole_acts_are_left() {
        let acts = acts(3);
        assert!(acts[0].len() > 2, "an act of several events");
        let bytes = text(&acts);
        let ends: Vec<usize> = (1..=3).map(|n| text(&acts[..n]).len()).collect();
        for cut in 0..bytes.len() {
            let read = read(&bytes[..cut]);
            let whole = ends.iter().filter(|end| **end <= cut).count();
            assert_eq!(read.events.len(), acts[..whole].concat().len(), "{cut}");
            let clean = cut == 0 || ends.contains(&cut);
            assert_eq!(read.end, if clean { End::Whole } else { End::Cut }, "{cut}");
        }
    }

    #[test]
    fn a_damaged_line_in_the_middle_is_not_the_end() {
        let acts = acts(4);
        let mut bytes = text(&acts);
        let second = text(&acts[..1]).len() + 20;
        bytes[second] ^= 1;
        let broken = read(&bytes);
        assert!(matches!(broken.end, End::Damaged(_)), "{:?}", broken.end);
        assert_eq!(broken.events, acts[0]);
        // The same in the last act: that was never answered, or the disk lost it.
        let mut bytes = text(&acts);
        let last = text(&acts[..3]).len() + 20;
        bytes[last] ^= 1;
        let broken = read(&bytes);
        assert_eq!((broken.end, broken.events.len()), (End::Cut, acts[..3].concat().len()));
        bytes[last] = 0xff;
        assert_eq!(read(&bytes).end, End::Cut, "no text at all");
    }

    #[test]
    fn a_line_of_a_newer_nyx_is_never_cut_off() {
        let mut bytes = text(&acts(2));
        let json = r#"{"v":1,"seq":5,"at":1,"by":{"nyx":true},"op":"op_x","teleported":{}}"#;
        bytes.extend(format!("{:08x} {json}\n\n", log::crc32(json.as_bytes())).bytes());
        let read = read(&bytes);
        assert!(matches!(read.end, End::Newer(_)), "{:?}", read.end);
        assert_eq!(read.events.len(), super::read(&text(&acts(2))).events.len());
    }
}
