//! Talking to NyX from any app: its keys held to talk and tapped to send,
//! and what the floating panel says meanwhile. Plain state; `app/global.rs`
//! has the wiring.

use std::fmt::Display;
use std::time::{Duration, Instant};

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::hold::{FnKey, Hold, Talk, WAIT};
use super::{Voice, one_line};

/// How long after words were typed a tap of the keys sends them.
pub const SEND: Duration = Duration::from_secs(6);
/// How long the panel shows that something was done.
const DONE: Duration = Duration::from_millis(1500);
/// And a sentence, which is to be read.
const NOTE: Duration = Duration::from_secs(5);
/// The most it waits for the last words: a session is forgotten by then.
const WORDS: Duration = Duration::from_secs(21);
/// The width of the words shown, in columns: about two lines of the panel.
const ROOM: usize = 96;

/// Said when a hold finds no terminal.
pub const NO_TERMINAL: &str = "The window of NyX you used last has no terminal with the keys";
/// Said when voice is on when the keys are held.
pub const BUSY: &str = "Voice is on in NyX already: end that first";
/// Said when the terminal closed before the words came.
pub const GONE: &str = "That terminal is gone, so the words were dropped";

/// What letting the keys go means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LetGo {
    /// For the session, if one was begun.
    pub talk: Option<Talk>,
    /// They were down too short a time to talk; since when.
    pub tap: Option<Instant>,
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Hidden,
    /// The keys are down.
    Listening { ready: bool, words: String },
    /// They were let go; the last words still come.
    Waiting { words: String },
    Typed { words: String },
    /// There were no words, or a command that types none.
    Nothing,
    Sent,
    Cleared,
    Note(String),
}

/// Words that were typed and not sent yet.
#[derive(Clone, Debug)]
struct Unsent {
    /// The session they came from.
    id: u64,
    pane: u64,
    /// The name of its tab.
    place: String,
    /// When they were typed: a tap from before was not about them.
    typed: Instant,
}

/// What the panel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// NyX hears.
    pub live: bool,
    pub head: String,
    pub words: String,
    pub hint: String,
}

#[derive(Debug, Default)]
pub struct Global {
    hold: Hold,
    /// When the keys went down, while they are.
    pressed: Option<Instant>,
    /// Whether macOS has said since then that the key, and that one of its
    /// modifiers, is down.
    seen: [bool; 2],
    unsent: Option<Unsent>,
    /// A tap would send that: the panel says so.
    sendable: bool,
    stage: Stage,
    /// When the panel goes on or away by itself. Always set, but while it is
    /// hidden or listens.
    until: Option<Instant>,
    /// The name of the tab the panel is about.
    place: String,
    /// The names of the tabs that get the words of each session.
    places: Vec<(u64, String)>,
    /// What went wrong while the keys were down, to be said after.
    missed: Option<String>,
}

impl Global {
    /// The keys went down. macOS told nothing of it if they were let go
    /// before: then that ends what was being said.
    pub fn press(&mut self, at: Instant) -> Option<Talk> {
        self.pressed = Some(at);
        self.seen = [false; 2];
        let talk = self.hold.key(FnKey::Down, at);
        if talk == Some(Talk::Finish) {
            self.withdraw();
        }
        talk
    }

    /// More was said since the words a tap would send: it sends them no
    /// more, whatever comes of what was said.
    fn withdraw(&mut self) {
        self.unsent = None;
        self.sendable = false;
    }

    pub fn release(&mut self, at: Instant, voice: &Voice) -> LetGo {
        let talk = self.hold.key(FnKey::Up, at).filter(|talk| *talk != Talk::Nowhere);
        // Told a second time, after the keys were found to be up: nothing
        // new was said.
        let Some(from) = self.pressed.take() else { return LetGo { talk, tap: None } };
        let tap = Some(from).filter(|&from| at.saturating_duration_since(from) < WAIT);
        if tap.is_none() {
            self.withdraw();
            return LetGo { talk, tap };
        }
        // Told late, a tap may have begun a session, which is taken back.
        // Those before it go on.
        if talk.is_some() {
            self.places.pop();
            if voice.owes_global_before() {
                self.wait(String::new(), at);
            } else {
                self.show(Stage::Hidden, None);
            }
        }
        LetGo { talk: talk.map(|_| Talk::Discard), tap }
    }

    pub fn is_up(&self) -> bool {
        self.hold.is_up()
    }

    /// Whether the keys were let go without a word of it, as macOS says that
    /// the key itself and one of its modifiers are down or not. Each counts
    /// only once it was said to be down.
    pub fn lost(&mut self, key: bool, modifiers: bool) -> bool {
        let mut lost = false;
        for (seen, down) in self.seen.iter_mut().zip([key, modifiers]) {
            *seen |= down;
            lost |= *seen && !down;
        }
        lost
    }

    /// Whether talking starts now, and when to ask again.
    pub fn hold_due(&mut self, now: Instant) -> (bool, Option<Instant>) {
        self.hold.due(now, true)
    }

    /// Session `id`, for the tab called `place`, begins.
    pub fn begin(&mut self, id: u64, place: &str) {
        self.place = one_line(place);
        self.places.push((id, self.place.clone()));
        self.missed = None;
        self.show(Stage::Listening { ready: false, words: String::new() }, None);
    }

    /// The keys are held, but nothing begins: the panel says why.
    pub fn refuse(&mut self, why: &str, now: Instant) {
        self.hold.nowhere();
        self.place.clear();
        self.show(Stage::Note(why.into()), Some(now + NOTE));
    }

    /// Something went wrong: what was typed may lack words, so a tap does
    /// not send it.
    pub fn note(&mut self, what: &str, now: Instant) {
        self.unsent = None;
        if self.stage != Stage::Hidden {
            // What is being said shows in its place while the keys are down.
            if matches!(self.stage, Stage::Listening { .. }) {
                self.missed = Some(what.into());
            }
            self.show(Stage::Note(what.strip_prefix("Voice: ").unwrap_or(what).into()), Some(now + NOTE));
        }
    }

    /// `words` of session `id` were typed in `pane`.
    pub fn typed(&mut self, (id, pane): (u64, u64), words: &str, voice: &Voice, now: Instant) {
        // Whatever was typed before, the line is another one now.
        self.unsent = None;
        // Hidden before its time, it stays so. And while the keys are down
        // more is to come.
        if self.stage == Stage::Hidden || voice.is_current(id) {
            return;
        }
        if !voice.lacks_words(id) {
            // While more was said after these, they are not the whole line:
            // what comes of that says whether a tap sends, whatever the
            // panel shows by then.
            if !voice.owes_global(id) {
                let place = self.place_of(id).unwrap_or_default();
                self.unsent = Some(Unsent { id, pane, place, typed: now });
            }
        } else if matches!(self.stage, Stage::Note(_)) {
            // It says why these are not all.
            return;
        }
        if !voice.owes_global(id) {
            self.name(id);
            self.show(Stage::Typed { words: words.trim().into() }, Some(now + SEND));
        }
    }

    /// The person did something else in `pane`: what a tap would send there
    /// is not what was typed any more, or was sent already.
    pub fn touched(&mut self, pane: u64) {
        self.unsent.take_if(|u| u.pane == pane);
        self.sendable &= self.unsent.is_some();
    }

    /// The pane of the words a tap could send.
    pub fn unsent(&self) -> Option<u64> {
        self.unsent.as_ref().map(|u| u.pane)
    }

    /// Return was pressed, because "send" was said in session `id` or, with
    /// 0, by a tap.
    pub fn sent(&mut self, id: u64, now: Instant) {
        self.done(id, Stage::Sent, now);
    }

    /// "Clear" was said in session `id`.
    pub fn cleared(&mut self, id: u64, now: Instant) {
        self.done(id, Stage::Cleared, now);
    }

    fn place_of(&self, id: u64) -> Option<String> {
        self.places.iter().find(|(of, _)| *of == id).map(|(_, place)| place.clone())
    }

    /// The panel is about session `id` now.
    fn name(&mut self, id: u64) {
        if let Some(place) = self.place_of(id) {
            self.place = place;
        }
    }

    fn done(&mut self, id: u64, stage: Stage, now: Instant) {
        self.unsent = None;
        if !matches!(self.stage, Stage::Hidden | Stage::Listening { .. }) {
            self.name(id);
            self.show(stage, Some(now + DONE));
        }
    }

    /// The keys were tapped, and went down `at` that time: the pane to press
    /// Return in. None while any words are still to come, or when some were
    /// lost: they may belong to the line.
    pub fn tap(&mut self, at: Instant, voice: &Voice) -> Option<u64> {
        let fits = |u: &mut Unsent| (u.typed..u.typed + SEND).contains(&at) && complete(u, voice);
        let unsent = self.unsent.take_if(fits)?;
        // The panel may have gone already; what comes of it is to show.
        self.place = unsent.place;
        self.show(Stage::Nothing, Some(at + DONE));
        Some(unsent.pane)
    }

    /// Goes on as the sessions do. When to ask again: never while the panel
    /// is hidden.
    pub fn follow(&mut self, voice: &Voice, now: Instant) -> Option<Instant> {
        let owed = voice.owes_global(0);
        if !owed {
            self.places.clear();
        }
        self.sendable = self.unsent.as_ref().is_some_and(|u| complete(u, voice));
        if self.stage == Stage::Hidden {
            return None;
        }
        if let Some(shown) = voice.shown().filter(|_| voice.global()) {
            self.show(Stage::Listening { ready: shown.listening, words: shown.partial }, None);
        } else if let Stage::Listening { words, .. } = &mut self.stage {
            let words = std::mem::take(words);
            match self.missed.take() {
                Some(why) => self.note(&why, now),
                None => self.wait(words, now),
            }
        } else {
            // It shows already.
            self.missed = None;
        }
        if matches!(self.stage, Stage::Waiting { .. }) && !owed {
            // What was said last gave no words: those typed before it, also
            // since the keys were let go, are not the whole of it.
            self.withdraw();
            self.show(Stage::Nothing, Some(now + DONE));
        }
        if self.until.is_some_and(|until| until <= now) {
            // Not without a word of those that still come.
            if owed && !matches!(self.stage, Stage::Waiting { .. }) {
                self.wait(String::new(), now);
            } else {
                self.show(Stage::Hidden, None);
            }
        }
        self.until
    }

    /// The last words are still to come: those of the session begun last, as
    /// far as they are known, are `words`.
    fn wait(&mut self, words: String, now: Instant) {
        if let Some((_, place)) = self.places.last() {
            self.place = place.clone();
        }
        self.show(Stage::Waiting { words }, Some(now + WORDS));
    }

    /// The hold ends and the panel goes, whatever it shows.
    pub fn end(&mut self) {
        *self = Global::default();
    }

    fn show(&mut self, stage: Stage, until: Option<Instant>) {
        self.stage = stage;
        self.until = until;
    }

    /// What the panel shows; `keys` are those held to talk.
    pub fn view(&self, keys: impl Display) -> Option<View> {
        let to = |what: &str| if self.place.is_empty() { what.to_string() } else { format!("{what}  →  {}", self.place) };
        let (head, words, hint) = match &self.stage {
            Stage::Hidden => return None,
            Stage::Listening { ready: true, words } => (to("● Listening"), words.as_str(), format!("Let go of {keys} to type it")),
            Stage::Listening { words, .. } => (to("Voice…"), words.as_str(), String::new()),
            Stage::Waiting { words } => (to("Voice…"), words.as_str(), String::new()),
            Stage::Typed { words } if self.sendable => (to("Typed"), words.as_str(), format!("Tap {keys} to send it")),
            Stage::Typed { words } => (to("Typed"), words.as_str(), String::new()),
            Stage::Nothing => (to("Voice"), "Nothing was typed", String::new()),
            Stage::Sent => (to("Sent"), "↩", String::new()),
            Stage::Cleared => (to("Voice"), "The line is cleared", String::new()),
            Stage::Note(why) => ("Voice".into(), why.as_str(), String::new()),
        };
        let live = matches!(self.stage, Stage::Listening { ready: true, .. });
        Some(View { live, head, words: end_of(words, ROOM), hint })
    }
}

/// Nothing that was said is missing from what was typed, or may still come.
fn complete(unsent: &Unsent, voice: &Voice) -> bool {
    !voice.owes_any() && !voice.lacks_words(unsent.id)
}

/// The end of `text`, begun with "…" when it is wider than `room` columns:
/// what was said last matters most.
fn end_of(text: &str, room: usize) -> String {
    if text.width() <= room {
        return text.to_string();
    }
    let mut left = room.saturating_sub(1);
    let mut from = text.len();
    for (at, piece) in text.grapheme_indices(true).rev() {
        let Some(rest) = left.checked_sub(piece.width()) else {
            break;
        };
        (left, from) = (rest, at);
    }
    format!("…{}", text[from..].trim_start())
}

#[cfg(test)]
#[path = "global_tests.rs"]
mod tests;
