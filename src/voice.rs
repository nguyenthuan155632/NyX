//! Voice typing: where the sessions are, and in which order what they heard
//! is typed. Plain state and text, so it can be tested without a
//! microphone; `app/voice.rs` has the wiring.

pub mod hold;
pub mod language;
pub mod live;
mod words;

use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use nyx_voice::{Event, Reason};

use hold::Talk;
pub use words::{Spoken, interpret, joined};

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
    /// The bar shows that: it goes into a field of NyX. A terminal shows it
    /// itself, as it is typed there while it is said.
    pub bar: bool,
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
    /// The status bar says it for a moment.
    Say(String),
}

/// Where words go that are there now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// To what has the keys.
    Keys,
    /// The draft of Pilot has them since, and it was not said to that: to this
    /// pane, or to the field of NyX that has the keys without Pilot.
    Before(Option<u64>),
    /// Nowhere: it would act on another pane than was meant.
    Moved,
}

/// Where `spoken` goes, which was said to `pane` (`None` for what is no
/// terminal), while the terminal `here` has the keys, or the `draft` of Pilot.
pub fn goes(spoken: &Spoken, pane: Option<u64>, here: Option<u64>, draft: bool) -> To {
    if draft {
        To::Before(pane)
    } else if spoken.is_command() && here.is_some() && here != pane {
        // Text in the wrong pane can be taken back, Return not.
        To::Moved
    } else {
        To::Keys
    }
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
    /// The terminal pane that had the keys when it was last looked at, before
    /// something else took what is said.
    before: Option<u64>,
    /// The session that ended as that did, while Fn may still be down: it can
    /// turn out to be no hold.
    left: Option<u64>,
    ending: Vec<Ending>,
    /// Final pieces, with their session and pane, that wait for an older
    /// session: each has a connection of its own, and a "send" must not
    /// overtake the words it is to send.
    kept: Vec<(u64, Spoken, Option<u64>)>,
    /// Words were lost while these sessions were under way: the next command
    /// of one of them must not act without them.
    lost: Option<RangeInclusive<u64>>,
}

impl Voice {
    pub fn on(&self) -> bool {
        self.stage != Stage::Off
    }

    /// Session `id` is the one that listens.
    pub fn listens_to(&self, id: u64) -> bool {
        self.on() && id == self.id
    }

    /// The last words of session `id` are still to come.
    pub fn owes(&self, id: u64) -> bool {
        self.ending.iter().any(|e| e.id == id)
    }

    /// Those of some session are.
    pub fn owes_any(&self) -> bool {
        !self.ending.is_empty()
    }

    /// It is on, and not only while Fn is held.
    pub fn hands_free(&self) -> bool {
        self.on() && self.mode == Mode::Free
    }

    /// The terminal pane that has the keys, while nothing else takes what is
    /// said.
    pub fn stands(&mut self, pane: Option<u64>) {
        self.before = pane;
    }

    /// Something else takes what is said from now on, as the draft of Pilot
    /// does. What was said before was not for that: the last words still come,
    /// to where they were said. How voice was on, if it was; the microphone is
    /// still to go off then (`Do::Finish`).
    pub fn leave(&mut self, now: Instant) -> Option<Mode> {
        let was = self.on().then_some(self.mode)?;
        self.left = (was == Mode::Held).then_some(self.id);
        self.finish(Here { now, pane: self.before });
        Some(was)
    }

    /// Whether what is being said is for `pane`, while `here` has the keys.
    pub fn talks_to(&self, pane: u64, here: Option<u64>) -> bool {
        self.on() && self.aim.unwrap_or(here) == Some(pane)
    }

    /// A draft went in the prompt of `pane`: what was said to that before, and
    /// comes only now, would be added to it, or send it. It goes nowhere.
    pub fn forget(&mut self, pane: u64) {
        self.ending.retain(|e| e.pane != Some(pane));
        self.kept.retain(|(.., to)| *to != Some(pane));
    }

    /// The number of a session that is for something else, while voice is off:
    /// what it hears does not come here.
    pub fn number(&mut self) -> u64 {
        self.id += 1;
        self.left = None;
        self.id
    }

    /// Begins a session at once, also while others end: what is said now
    /// must not be lost.
    fn begin(&mut self, mode: Mode) -> Do {
        self.id += 1;
        self.left = None;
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

    /// Fn, held to talk, is that no more.
    pub fn let_go(&mut self, talk: Talk, here: Here) -> Do {
        let left = if talk == Talk::Nowhere { None } else { self.left.take() };
        if !self.on() || self.mode != Mode::Held {
            let Some(left) = left.filter(|_| talk == Talk::Discard) else {
                return Do::Nothing;
            };
            self.ending.retain(|e| e.id != left);
            self.kept.retain(|(id, ..)| *id != left);
            // Its microphone is off, but what is typed of it is to go.
            return Do::Stop;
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

    pub fn shown(&self) -> Option<Shown> {
        (self.on() || !self.ending.is_empty()).then(|| Shown { listening: self.stage == Stage::Listening, partial: self.partial.clone(), bar: false })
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
            .map(|(id, spoken, pane)| if spoken.is_command() && late(id) { Outcome::Say(LATE.into()) } else { Outcome::Spoken(spoken, pane) })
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
            out.push(Outcome::Redraw);
        }
        let next = self.ending.iter().map(|e| if e.by > now { e.by } else { e.by + FORGET }).min();
        (out, next)
    }
}

/// `text` from the service, fit for one line.
pub fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests;
