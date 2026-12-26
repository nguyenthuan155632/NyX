//! What is said into the draft. A session of voice belongs to the draft it
//! was begun for, which knows it by its number. No number is given twice, so
//! what still comes of a session that was cancelled, or of a draft that went
//! or was given to an agent, finds nobody.
//!
//! Each session has a place of its own in the text, where the caret was as it
//! began, and that moves with what is typed around it. So words that come late
//! go where they were said: before what was said or typed after them. Until
//! they are final they are only shown there, and what the service hears
//! otherwise takes their place.

use std::time::{Duration, Instant};

use nyx_voice::{Event, Reason};

use super::steps::Step;
use super::{Pilot, payload};
use crate::tabs::Rename;
use crate::ui::TabEdit;
use crate::voice::hold::Talk;
use crate::voice::{Do, Mode, Spoken, interpret, joined, one_line};

/// How long the last words of a session are waited for. It needs up to 18
/// seconds in all: to find the key, to connect, and for those words.
const LATEST: Duration = Duration::from_secs(20);
/// Fn with another key comes as two things, in either order: that it was no
/// hold, and the key. An Esc that comes this soon after the first is the one
/// that cancelled what was being said, and does nothing more.
const SAME: Duration = Duration::from_millis(500);

/// The sessions that are for a draft.
#[derive(Default)]
pub(super) struct Dictation {
    /// In the order they were begun. Only the last can be listening.
    said: Vec<Said>,
    /// Return was pressed while words, or what was picked, were still to come:
    /// it counts once all of it is there (see `Pilot::counts`).
    waits: bool,
    /// When a hold of Fn that listened turned out to be no hold.
    cut: Option<Instant>,
    /// The panes that were there while it listened.
    about: Vec<u64>,
}

/// A session, and what it is saying.
#[derive(Clone)]
struct Said {
    id: u64,
    mode: Mode,
    stage: Stage,
    /// Where its words go, as a byte of the draft's text.
    at: usize,
    /// All of the draft was selected as they began: they replace it.
    over: bool,
    /// What is heard so far of the piece being said.
    partial: String,
    /// The last of it has come.
    last: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Starting,
    Listening,
    /// The microphone is off, and its last words come until then.
    Ending(Instant),
}

/// How voice stands, for the strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mic {
    #[default]
    Off,
    Starting,
    Listening,
    /// It is off, and the last words are still to come.
    Ending,
}

/// What an event did to the draft, and what the app is to do about it.
#[derive(Debug, PartialEq)]
pub struct Heard {
    /// About the microphone.
    pub does: Do,
    /// The strip says it for a moment.
    pub says: Option<String>,
    /// What Return waited for is there: it counts now.
    pub next: bool,
}

impl Said {
    fn talks(&self) -> bool {
        !matches!(self.stage, Stage::Ending(_))
    }

    /// Words of it are still to come. One that is on until it is turned off
    /// ends a few seconds after that, also when nothing more was said.
    fn owes(&self) -> bool {
        !self.talks() && !self.last && (self.mode == Mode::Held || !self.partial.is_empty())
    }
}

impl Dictation {
    fn owes(&self) -> bool {
        self.said.iter().any(Said::owes)
    }

    /// The draft, which `was` that, is `now` this: every place stays with the
    /// text it was at. What is typed at a place goes after what is said there.
    /// `ahead` tells that what was deleted was after the caret.
    pub(super) fn follow(&mut self, was: &Rename, now: &Rename, ahead: bool) {
        if was.text == now.text {
            return;
        }
        let (added, gone) = (now.text.len().saturating_sub(was.text.len()), was.text.len().saturating_sub(now.text.len()));
        let from = if ahead { was.cursor } else { was.cursor.saturating_sub(gone) };
        for said in &mut self.said {
            if was.all {
                (said.at, said.over) = (0, false);
            } else if said.at > from {
                said.at = said.at.max(from + gone) - gone + added;
            }
        }
    }

    /// Return does not wait any more: the draft changed since.
    pub(super) fn wait_no_more(&mut self) {
        self.waits = false;
    }
}

/// The microphone.
impl Pilot {
    /// The session `id` begins, for this draft. What lies over the panes
    /// closes: what is said goes to the instruction. Not while that is on its
    /// way to an agent.
    pub fn listen(&mut self, id: u64, mode: Mode) -> Do {
        if self.goes() {
            return Do::Nothing;
        }
        self.written();
        let (at, over) = (self.draft.cursor, self.draft.all);
        self.voice.said.push(Said { id, mode, stage: Stage::Starting, at, over, partial: String::new(), last: false });
        Do::Start(id, mode)
    }

    /// The microphone is on for this draft.
    pub fn talks(&self) -> bool {
        self.voice.said.last().is_some_and(Said::talks)
    }

    pub fn mic(&self) -> Mic {
        match self.voice.said.last().map(|s| s.stage) {
            Some(Stage::Starting) => Mic::Starting,
            Some(Stage::Listening) => Mic::Listening,
            _ if self.voice.owes() => Mic::Ending,
            _ => Mic::Off,
        }
    }

    /// The microphone goes off. The last words still come, to this draft.
    pub fn hang_up(&mut self, now: Instant) -> Do {
        match self.voice.said.last_mut().filter(|s| s.talks()) {
            Some(said) => {
                said.stage = Stage::Ending(now + LATEST);
                Do::Finish
            }
            None => Do::Nothing,
        }
    }

    /// Fn, held to talk to this draft, is that no more.
    pub fn let_go(&mut self, talk: Talk, now: Instant) -> Do {
        if !self.voice.said.last().is_some_and(|s| s.talks() && s.mode == Mode::Held) {
            return Do::Nothing;
        }
        match talk {
            Talk::Nowhere => Do::Nothing,
            Talk::Finish => self.hang_up(now),
            Talk::Discard => {
                self.voice.said.pop();
                self.voice.cut = Some(now);
                Do::Stop
            }
        }
    }

    /// Esc, or the control: the microphone goes off, and what is being said is
    /// dropped, also what of it comes later. What was final before stays.
    /// `None` when nothing was being said: then it is for something else.
    pub fn hush(&mut self, now: Instant) -> Option<Do> {
        if self.voice.cut.take().is_some_and(|at| now.duration_since(at) < SAME) {
            return Some(Do::Nothing);
        }
        let talks = self.talks();
        if !talks && !self.voice.owes() {
            return None;
        }
        self.voice = Dictation::default();
        Some(if talks { Do::Stop } else { Do::Nothing })
    }

    /// Return: the microphone goes off, and whether the words that are being
    /// said, or what was picked, are to come first.
    pub fn words_first(&mut self, now: Instant) -> (Do, bool) {
        let paused = |s: &Said| s.talks() && s.mode == Mode::Free && s.partial.is_empty();
        let does = if self.voice.said.last().is_some_and(paused) {
            self.voice.said.pop();
            Do::Stop
        } else {
            self.hang_up(now)
        };
        self.voice.waits = self.voice.owes() || self.waits();
        (does, self.voice.waits)
    }

    /// Whether Return was pressed too early for what was still to come, and all
    /// of that is there now. It counts once.
    pub fn counts(&mut self) -> bool {
        let counts = self.voice.waits && !self.voice.owes() && !self.waits();
        self.voice.waits &= !counts;
        counts
    }

    /// Something that Return waited for does not come, and the person was told:
    /// it does not count any more.
    pub fn lost(&mut self) {
        self.voice.wait_no_more();
    }

    /// A pane it is about closed while it listened: the one with the focus or
    /// one that is pointed at.
    pub fn lost_pane(&mut self, focus: Option<u64>, lives: impl Fn(u64) -> bool) -> bool {
        let gone = self.voice.about.iter().any(|id| !lives(*id));
        self.voice.about.clear();
        if self.talks() {
            let about = self.targets().filter_map(|(_, t)| t.place().pane()).chain(focus).filter(|id| lives(*id));
            self.voice.about = about.collect();
        }
        gone
    }

    /// Sessions that do not say that they are over are waited for no longer:
    /// what was heard of them stays, and Return can count. Whether one was, and
    /// when to ask again.
    pub fn forget_late(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let by = |s: &Said| if let Stage::Ending(by) = s.stage { Some(by) } else { None };
        let before = self.voice.said.len();
        while let Some(i) = self.voice.said.iter().position(|s| by(s).is_some_and(|by| by <= now)) {
            self.write(i);
            self.voice.said.remove(i);
        }
        (self.voice.said.len() < before, self.voice.said.iter().filter_map(by).min())
    }
}

/// The words.
impl Pilot {
    /// Session `id` tells `event`. `None` when it is not for this draft.
    pub fn hear(&mut self, id: u64, event: Event, now: Instant) -> Option<Heard> {
        let i = self.voice.said.iter().position(|s| s.id == id)?;
        let mut heard = Heard { does: Do::Nothing, says: None, next: false };
        match event {
            Event::Level(_) => {}
            Event::Listening => {
                if self.voice.said[i].talks() {
                    self.voice.said[i].stage = Stage::Listening;
                }
            }
            Event::Partial(text) => self.show(i, &text),
            Event::Committed(text) => {
                let ends = !self.voice.said[i].talks();
                match interpret(&text) {
                    Spoken::Nothing => self.voice.said[i].partial.clear(),
                    // It is about the microphone, not about any text.
                    Spoken::Off => {
                        self.voice.said[i].partial.clear();
                        if !ends {
                            heard.does = self.hang_up(now);
                            self.voice.said[i].last = true;
                        }
                    }
                    // What sends or clears in a terminal is a word like any
                    // other here: only a key or a click does something with
                    // the draft.
                    Spoken::Text(_) | Spoken::Send | Spoken::Clear => {
                        self.show(i, &text);
                        self.write(i);
                    }
                }
                self.voice.said[i].last |= ends;
            }
            Event::Warning(text) => heard.says = Some(format!("Voice: {}", one_line(&text))),
            Event::Stopped(reason) => {
                // No final text comes: what was heard stays, as in a terminal.
                let owed = self.voice.said[i].owes();
                self.write(i);
                self.voice.said.remove(i);
                if reason != Reason::Asked {
                    heard.says = Some(why(&reason));
                    // One that had no more to say took nothing away.
                    self.voice.waits &= !owed;
                }
            }
        }
        heard.next = self.counts();
        Some(heard)
    }

    /// `text` is what session `i` heard so far of the piece being said, in
    /// place of what it heard before.
    fn show(&mut self, i: usize, text: &str) {
        let words = one_line(&payload::clean(text));
        let said = &mut self.voice.said[i];
        // Hands-free, each piece begins where the caret is then.
        if said.mode == Mode::Free && said.partial.is_empty() {
            (said.at, said.over) = (self.draft.cursor, self.draft.all);
        }
        said.partial = words;
        self.unshown();
    }

    /// What session `i` heard goes in the draft.
    fn write(&mut self, i: usize) {
        let words = std::mem::take(&mut self.voice.said[i].partial);
        if !words.is_empty() {
            put(&mut self.draft, &mut self.voice.said, i, &words);
            self.unshown();
        }
    }

    /// More words: what the review shows is not all of it any more.
    fn unshown(&mut self) {
        if matches!(self.step, Step::Review(_)) {
            self.step = Step::Write;
        }
    }

    /// The draft with what is heard so far in it, and where in its text that
    /// is.
    fn with_words(&self) -> (Rename, Vec<(usize, usize)>) {
        let (mut draft, mut said) = (self.draft.clone(), self.voice.said.clone());
        let mut heard: Vec<(usize, usize)> = Vec::new();
        for i in 0..said.len() {
            let words = std::mem::take(&mut said[i].partial);
            if words.is_empty() {
                continue;
            }
            let (from, to) = put(&mut draft, &mut said, i, &words);
            for (a, b) in heard.iter_mut().filter(|(a, _)| *a >= from) {
                (*a, *b) = (*a + to - from, *b + to - from);
            }
            heard.push((from, to));
        }
        (draft, heard)
    }

    /// The instruction as it stands, also what is only heard so far.
    pub fn asks(&self) -> String {
        self.with_words().0.text
    }

    /// The instruction as a field. What is heard so far has a line under it,
    /// as what an input method composes has.
    pub fn view(&self) -> TabEdit {
        let (draft, heard) = self.with_words();
        let mut view = draft.view();
        let composed = view.preedit.map_or(0, |(a, b)| b - a);
        for (a, b) in heard {
            let by = if a >= draft.cursor { composed } else { 0 };
            let (a, b) = (a + by, b + by);
            view.preedit = match view.preedit {
                None => Some((a, b)),
                Some((c, d)) if a <= d && c <= b => Some((a.min(c), b.max(d))),
                // Not side by side: what is composed has it, or what was said
                // first.
                other => other,
            };
        }
        // Not under the space that joins it to what is before.
        view.preedit = view.preedit.map(|(a, b)| (b - view.text[a..b].trim_start().len(), b));
        view
    }

    /// What is before the caret on screen is still being said: it is not
    /// there to be deleted yet, and what is before that is not meant.
    pub(super) fn said_at_caret(&self) -> bool {
        !self.draft.all && self.voice.said.iter().any(|s| s.at == self.draft.cursor && !s.partial.is_empty())
    }
}

/// Puts `words` where session `i` has its place, with a space where they meet
/// other words; gives where they are. The caret and the other places stay
/// with the text they are at: the sessions before `i` before the words, those
/// after it, and the caret, after them.
fn put(draft: &mut Rename, said: &mut [Said], i: usize, words: &str) -> (usize, usize) {
    if std::mem::take(&mut said[i].over) && draft.all {
        draft.text.clear();
        (draft.cursor, draft.all) = (0, false);
        said.iter_mut().for_each(|s| s.at = 0);
    }
    let at = said[i].at;
    let mut words = joined(&draft.text[..at], words);
    let next = if at == draft.cursor && !draft.preedit.is_empty() { &draft.preedit } else { &draft.text[at..] };
    if next.chars().next().is_some_and(|c| !c.is_whitespace() && !".,;:!?…)]}".contains(c)) {
        words.push(' ');
    }
    let (caret, all, before) = (draft.cursor, std::mem::take(&mut draft.all), draft.text.len());
    draft.cursor = at;
    draft.insert(&words);
    let len = draft.text.len() - before;
    draft.cursor = if caret >= at { caret + len } else { caret };
    draft.all = all;
    for (j, s) in said.iter_mut().enumerate() {
        if s.at > at || (s.at == at && j >= i) {
            s.at += len;
        }
    }
    (at, at + len)
}

/// What the strip says of a session that ended by itself. Typing needs none
/// of it, which is said where the person is the one to do something.
fn why(reason: &Reason) -> String {
    match reason {
        Reason::MicDenied => "No microphone access: System Settings > Privacy. You can type".into(),
        Reason::NoKey => "No voice key: ELEVENLABS_API_KEY is not set. You can type".into(),
        reason => format!("Voice: {}", one_line(&reason.to_string())),
    }
}

#[cfg(test)]
mod tests;
