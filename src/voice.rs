//! Voice typing: where the sessions are, and in which order what they heard
//! is typed. Plain state and text, so it can be tested without a
//! microphone; `app/voice.rs` has the wiring.

pub mod global;
pub mod hold;
pub mod hotkey;
pub mod language;
mod words;

use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use nyx_voice::{Event, Reason};

use hold::Talk;
pub use words::{Spoken, joined};
use words::interpret;

/// Said when the words have nowhere to go.
pub const NOWHERE: &str = "Voice types into a terminal: click one, then speak";
/// Said when a spoken Return or clear came once another pane had the keys.
pub const MOVED: &str = "Voice: another pane has the keys now, so the command was dropped";
/// Said when it, or the words before it, came so late that it could act on
/// something else than was meant.
const LATE: &str = "Voice: the command was dropped, as words came too late";
/// How long the words of a session told to finish hold back those said after.
const WAIT: Duration = Duration::from_secs(5);
/// And how long after that they are still typed. A session needs up to 18
/// seconds in all: to find the key, to connect, and for the last words.
const FORGET: Duration = Duration::from_secs(15);

/// How a session is spoken to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// On until it is turned off: a pause ends each piece.
    #[default]
    Free,
    /// While Fn is held: letting go ends the one piece.
    Held,
    /// The same with the keys that work in any app.
    Global,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Off,
    /// The key is looked up, the microphone and the service start.
    Starting,
    Listening,
}

/// What the status bar shows while there is a session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// The service hears; else voice is still starting, or ending.
    pub listening: bool,
    /// What is being said, as far as it is known.
    pub partial: String,
}

/// What the app does with its session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Nothing,
    /// Its events carry the number.
    Start(u64, Mode),
    /// The last words still come.
    Finish,
    /// They do not.
    Stop,
}

/// What the app does about an event.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Redraw,
    /// With the pane it was said to.
    Spoken(Spoken, Option<u64>),
    /// Said from any app: it goes to this pane, whatever has the keys.
    Global { id: u64, spoken: Spoken, pane: u64 },
    /// The status bar says it for a moment.
    Say(String),
}

/// How things are as something happens.
#[derive(Clone, Copy, Debug)]
pub struct Here {
    pub now: Instant,
    /// The terminal pane that has the keys.
    pub pane: Option<u64>,
}

/// A session told to finish, whose last words are still to come.
#[derive(Clone, Copy, Debug)]
struct Ending {
    id: u64,
    /// Until then, what is said after it waits for it.
    by: Instant,
    /// The pane its last words were said to.
    pane: Option<u64>,
}

/// Where the app's voice session is. One listens at a time; those before it
/// may still owe their last words.
#[derive(Debug, Default)]
pub struct Voice {
    /// The number of the session begun last.
    id: u64,
    stage: Stage,
    mode: Mode,
    partial: String,
    /// The pane that had the keys when the piece being said began.
    aim: Option<Option<u64>>,
    ending: Vec<Ending>,
    /// Final pieces, with their session and pane, that wait for an older
    /// session: each has a connection of its own, and a "send" must not
    /// overtake the words it is to send.
    kept: Vec<(u64, Spoken, Option<u64>)>,
    /// Words were lost while these sessions were under way: the next command
    /// of one of them must not act without them.
    lost: Option<RangeInclusive<u64>>,
    /// The sessions begun from any app that may still owe words, and the
    /// pane that gets them.
    global: Vec<(u64, u64)>,
    /// The last session that was under way as words were lost. Unlike
    /// `lost`, no command that is dropped takes this back.
    short: u64,
}

impl Voice {
    pub fn on(&self) -> bool {
        self.stage != Stage::Off
    }

    /// It is on, and not only while Fn is held.
    pub fn hands_free(&self) -> bool {
        self.on() && self.mode == Mode::Free
    }

    /// Begins a session at once, also while others end: what is said now
    /// must not be lost.
    fn begin(&mut self, mode: Mode) -> Do {
        self.id += 1;
        self.stage = Stage::Starting;
        self.mode = mode;
        Do::Start(self.id, mode)
    }

    fn off(&mut self) {
        self.stage = Stage::Off;
        self.partial.clear();
        self.aim = None;
    }

    /// Voice is toggled (⇧⌘M).
    pub fn toggle(&mut self, here: Here) -> Do {
        if self.on() { self.finish(here) } else { self.begin(Mode::Free) }
    }

    /// Fn is held to talk: nothing special while voice is on.
    pub fn hold(&mut self) -> Do {
        if self.on() { Do::Nothing } else { self.begin(Mode::Held) }
    }

    /// The keys that work in any app are held, to talk to `pane`.
    pub fn hold_global(&mut self, pane: u64) -> Do {
        if self.on() {
            return Do::Nothing;
        }
        let mut global = std::mem::take(&mut self.global);
        global.retain(|&(id, _)| self.owes(id));
        self.global = global;
        let what = self.begin(Mode::Global);
        self.global.push((self.id, pane));
        what
    }

    /// Fn, held to talk, is that no more.
    pub fn let_go(&mut self, talk: Talk, here: Here) -> Do {
        self.end_hold(Mode::Held, talk, here)
    }

    /// Nor are the keys that work in any app.
    pub fn let_go_global(&mut self, talk: Talk, here: Here) -> Do {
        self.end_hold(Mode::Global, talk, here)
    }

    /// Each ends only what it began.
    fn end_hold(&mut self, mode: Mode, talk: Talk, here: Here) -> Do {
        if !self.on() || self.mode != mode {
            return Do::Nothing;
        }
        match talk {
            Talk::Nowhere => Do::Nothing,
            Talk::Finish => self.finish(here),
            Talk::Discard => {
                self.off();
                self.kept.retain(|(id, ..)| *id != self.id);
                Do::Stop
            }
        }
    }

    /// The person is done speaking: the last words still come.
    pub fn finish(&mut self, here: Here) -> Do {
        if !self.on() {
            return Do::Nothing;
        }
        self.ending.push(Ending { id: self.id, by: here.now + WAIT, pane: self.aim.unwrap_or(here.pane) });
        self.off();
        Do::Finish
    }

    /// It is on while the keys that work in any app are held.
    pub fn global(&self) -> bool {
        self.on() && self.mode == Mode::Global
    }

    /// Session `id` still listens.
    pub fn is_current(&self, id: u64) -> bool {
        self.on() && self.id == id
    }

    /// Words may still come, whoever they are for: one listens, one ends, or
    /// a piece waits for its turn.
    pub fn owes_any(&self) -> bool {
        self.on() || !self.ending.is_empty() || !self.kept.is_empty()
    }

    /// Session `id` was let go and may still owe words.
    fn owes(&self, id: u64) -> bool {
        self.ending.iter().any(|e| e.id == id) || self.kept.iter().any(|k| k.0 == id)
    }

    /// Words said from any app, after those of session `after` (0: any), may
    /// still come.
    pub fn owes_global(&self, after: u64) -> bool {
        self.global.iter().any(|&(id, _)| id > after && (self.is_current(id) || self.owes(id)))
    }

    /// The same of the sessions before the one that listens.
    pub fn owes_global_before(&self) -> bool {
        self.global.iter().any(|&(id, _)| self.owes(id))
    }

    /// Words were lost before session `id` was over: what it typed may be
    /// only part of the line.
    pub fn lacks_words(&self, id: u64) -> bool {
        id <= self.short
    }

    pub fn shown(&self) -> Option<Shown> {
        (self.on() || !self.ending.is_empty()).then(|| Shown { listening: self.stage == Stage::Listening, partial: self.partial.clone() })
    }

    /// Session `id` tells `event`. One that ends changes nothing about the
    /// one that is on.
    pub fn heard(&mut self, id: u64, event: Event, here: Here) -> Vec<Outcome> {
        let current = self.on() && id == self.id;
        let ending = self.ending.iter().find(|e| e.id == id).copied();
        // Of one that was stopped no words are wanted.
        if !current && ending.is_none() {
            return Vec::new();
        }
        match event {
            Event::Listening if current => {
                self.stage = Stage::Listening;
                vec![Outcome::Redraw]
            }
            Event::Partial(text) if current => {
                self.partial = one_line(&text);
                if self.partial.is_empty() {
                    self.aim = None;
                } else if self.mode == Mode::Free {
                    self.aim.get_or_insert(here.pane);
                }
                vec![Outcome::Redraw]
            }
            Event::Committed(text) => {
                let mut pane = ending.map_or(here.pane, |e| e.pane);
                if current {
                    self.partial.clear();
                    pane = self.aim.take().unwrap_or(pane);
                }
                let mut late = ending.is_some_and(|e| e.by <= here.now);
                let spoken = interpret(&text);
                if spoken.is_command() && self.lost.as_ref().is_some_and(|ids| ids.contains(&id)) {
                    self.lost = None;
                    late = true;
                }
                match spoken {
                    Spoken::Nothing => vec![Outcome::Redraw],
                    // It is about the microphone, so nothing to wait for;
                    // that of a session that ends is off already.
                    Spoken::Off if current => vec![Outcome::Spoken(Spoken::Off, pane)],
                    Spoken::Off => vec![Outcome::Redraw],
                    spoken if late && spoken.is_command() => vec![Outcome::Say(LATE.into())],
                    spoken => {
                        self.kept.push((id, spoken, pane));
                        let mut out = vec![Outcome::Redraw];
                        out.extend(self.release(here.now));
                        out
                    }
                }
            }
            Event::Warning(text) => vec![Outcome::Say(format!("Voice: {}", one_line(&text)))],
            Event::Stopped(reason) => {
                if current {
                    self.off();
                }
                self.ending.retain(|e| e.id != id);
                if reason == Reason::Asked {
                    let mut out = self.release(here.now);
                    out.push(Outcome::Redraw);
                    return out;
                }
                self.short = self.id;
                // Also after it was turned off: the last words are lost, and
                // commands said after them would act without them.
                let mut why = format!("Voice: {}", one_line(&reason.to_string()));
                let before = self.kept.len();
                self.kept.retain(|(of, spoken, _)| *of <= id || !spoken.is_command());
                if self.kept.len() < before {
                    why.push_str("; the command after it was dropped");
                } else if self.id > id {
                    self.lost = Some(id + 1..=self.id);
                }
                let mut out = self.release(here.now);
                out.push(Outcome::Say(why));
                out
            }
            Event::Listening | Event::Partial(_) | Event::Level(_) => Vec::new(),
        }
    }

    /// What was kept and waits for no older session any more, in the order
    /// it was said.
    fn release(&mut self, now: Instant) -> Vec<Outcome> {
        let oldest = self.ending.iter().filter(|e| e.by > now).map(|e| e.id).min().unwrap_or(u64::MAX);
        let (mut free, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.kept).into_iter().partition(|(id, ..)| *id <= oldest);
        self.kept = kept;
        free.sort_by_key(|(id, ..)| *id);
        // Of one that is past its time the words can still come.
        let late = |id: u64| self.ending.iter().any(|e| e.id < id && e.by <= now);
        free.into_iter()
            .map(|(id, spoken, pane)| {
                if spoken.is_command() && late(id) {
                    return Outcome::Say(LATE.into());
                }
                match self.global.iter().find(|(of, _)| *of == id) {
                    Some(&(_, pane)) => Outcome::Global { id, spoken, pane },
                    None => Outcome::Spoken(spoken, pane),
                }
            })
            .collect()
    }

    /// Sessions that take too long hold nothing back any more, and are
    /// forgotten in the end. When to ask again: never while none ends.
    pub fn due(&mut self, now: Instant) -> (Vec<Outcome>, Option<Instant>) {
        if self.ending.is_empty() {
            return (Vec::new(), None);
        }
        let before = self.ending.len();
        self.ending.retain(|e| e.by + FORGET > now);
        let mut out = self.release(now);
        if self.ending.len() < before {
            self.short = self.id;
            out.push(Outcome::Redraw);
        }
        let next = self.ending.iter().map(|e| if e.by > now { e.by } else { e.by + FORGET }).min();
        (out, next)
    }
}

/// `text` from the service, fit for the status bar.
fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests;
