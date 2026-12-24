//! What a session does next: which messages go out, what the app hears, and
//! when it ends. Knows no clock, thread or network; the session has those.

use std::time::{Duration, Instant};

use crate::audio;
use crate::buffer::Buffer;
use crate::protocol::{self, ServerMessage};
use crate::{Event, Reason, Segments};

/// How long the service may take to open a session.
const OPEN_LIMIT: Duration = Duration::from_secs(10);
/// How long the final text may take after a commit message.
const COMMIT_LIMIT: Duration = Duration::from_secs(3);
/// The same after a pause that was long enough.
const PAUSE_LIMIT: Duration = Duration::from_secs(2);
/// How long after a text another may follow while finishing with pauses. The
/// one that came may be of a segment before the last: nothing in it tells.
const SETTLE_LIMIT: Duration = Duration::from_millis(500);
/// Silence is sent in parts this long, each when it would have been heard.
const PART: Duration = Duration::from_millis(100);

/// What the session has to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Send(String),
    Tell(Event),
    /// Turn the microphone off.
    MicOff,
    End(Reason),
}

#[derive(Clone, Copy)]
enum Stage {
    /// Until this moment for the service to open.
    Opening(Instant),
    /// The last time there was text, or the start.
    Open(Instant),
    Finishing(Finish),
}

/// The wait for the last text.
#[derive(Clone, Copy)]
struct Finish {
    until: Instant,
    /// With pauses, the last segment cannot end before this moment, when the
    /// pause sent after it is long enough.
    last_from: Instant,
    /// The last time there was a text, or `last_from` when that is later.
    text_at: Option<Instant>,
}

/// Silence sent in place of sound, so that the service finds a pause.
#[derive(Clone, Copy)]
struct Quiet {
    next: Instant,
    until: Instant,
}

pub struct Flow {
    rate: u32,
    segments: Segments,
    idle: Duration,
    stage: Stage,
    buffer: Buffer,
    /// While this lasts, new sound stays in the buffer.
    quiet: Option<Quiet>,
    /// Commit, or finish, as soon as the session is open.
    commit_on_open: bool,
    finish_on_open: bool,
    /// Why it is finishing, when the app did not ask for it.
    cause: Option<Reason>,
    /// When the service would have heard all of the sound that was kept until
    /// it opened, had that been spoken to it. It gets that in one go, and
    /// takes a while to go through it.
    backlog: Option<Instant>,
    /// There was sound at all.
    any_sound: bool,
    /// Commit messages sent whose final text has not come.
    unanswered: u32,
    /// The app shows text that may still change.
    partial_shown: bool,
    /// Sound whose loudness is not told yet.
    unmeasured: Vec<i16>,
}

impl Flow {
    /// `rate` is the sample rate of what is sent.
    pub fn new(rate: u32, segments: Segments, idle: Duration, now: Instant) -> Flow {
        Flow {
            rate,
            segments,
            idle,
            stage: Stage::Opening(now + OPEN_LIMIT),
            buffer: Buffer::new(rate),
            quiet: None,
            commit_on_open: false,
            finish_on_open: false,
            cause: None,
            backlog: None,
            any_sound: false,
            unanswered: 0,
            partial_shown: false,
            unmeasured: Vec::new(),
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// No more sound is wanted.
    pub fn finishing(&self) -> bool {
        self.finish_on_open || matches!(self.stage, Stage::Finishing(_))
    }

    /// The socket starts to open now; what came before (finding the key) does
    /// not count.
    pub fn opening(&mut self, now: Instant) {
        self.stage = Stage::Opening(now + OPEN_LIMIT);
    }

    pub fn sound(&mut self, samples: &[i16]) -> Vec<Act> {
        if self.finishing() {
            return Vec::new();
        }
        let mut acts = Vec::new();
        self.any_sound |= !samples.is_empty();
        self.unmeasured.extend(samples);
        if self.unmeasured.len() >= self.rate as usize / 10 {
            acts.push(Act::Tell(Event::Level(audio::level(&self.unmeasured))));
            self.unmeasured.clear();
        }
        self.buffer.push(samples);
        if matches!(self.stage, Stage::Open(_)) && self.quiet.is_none() {
            self.send_full(&mut acts);
        }
        acts
    }

    /// Ends the segment now.
    pub fn commit(&mut self, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        match self.stage {
            Stage::Opening(_) => self.commit_on_open = true,
            // A second one while the first is under way asks for nothing new.
            Stage::Open(_) if self.quiet.is_none() => {
                self.end_segment(now, &mut acts);
            }
            Stage::Open(_) => {}
            Stage::Finishing(_) => {}
        }
        acts
    }

    /// No more sound comes; ends once the text of what was said is here.
    pub fn finish(&mut self, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        match self.stage {
            Stage::Opening(_) => self.finish_on_open = true,
            Stage::Open(_) => {
                // What was kept until the service opened is heard by it
                // only now: the last text cannot come before that is through.
                let heard = self.backlog.map_or(now, |backlog| backlog.max(now));
                let until = self.end_segment(now, &mut acts);
                let last_from = heard + self.segments.pause().unwrap_or_default();
                self.stage =
                    Stage::Finishing(Finish { until, last_from, text_at: None });
            }
            Stage::Finishing(_) => {}
        }
        acts
    }

    pub fn heard(&mut self, message: ServerMessage, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        match message {
            ServerMessage::Started { .. } => {
                if let Stage::Opening(_) = self.stage {
                    self.stage = Stage::Open(now);
                    self.backlog = Some(now + self.buffer.length());
                    acts.push(Act::Tell(Event::Listening));
                    self.send_full(&mut acts);
                    if self.finish_on_open {
                        acts.extend(self.finish(now));
                    } else if self.commit_on_open {
                        acts.extend(self.commit(now));
                    }
                }
            }
            ServerMessage::Partial(text) => {
                self.note_text(&text, now);
                // An empty one only matters when it takes shown text away.
                if !text.is_empty() || self.partial_shown {
                    self.partial_shown = !text.is_empty();
                    acts.push(Act::Tell(Event::Partial(text)));
                }
            }
            ServerMessage::Committed(text) => {
                self.note_text(&text, now);
                self.partial_shown = false;
                self.unanswered = self.unanswered.saturating_sub(1);
                let empty = text.trim().is_empty();
                acts.push(Act::Tell(Event::Committed(text)));
                let last = match (&mut self.stage, self.segments) {
                    (Stage::Finishing(_), Segments::Commit) => {
                        // The answer to the last commit, also when nothing
                        // was said.
                        self.unanswered == 0
                    }
                    (Stage::Finishing(finish), Segments::Pause(_)) => {
                        // It ends soon after, see `SETTLE_LIMIT`. An empty
                        // one says nothing about when.
                        if !empty {
                            finish.text_at = Some(now.max(finish.last_from));
                        }
                        false
                    }
                    _ => {
                        self.end_quiet(&mut acts);
                        false
                    }
                };
                if last {
                    acts.push(Act::End(self.outcome()));
                }
            }
            ServerMessage::Warning(text) => acts.push(Act::Tell(Event::Warning(text))),
            // Too little new sound to commit: it is the answer to that
            // commit, and the session goes on.
            ServerMessage::Error { kind, text } if kind == "commit_throttled" => {
                self.unanswered = self.unanswered.saturating_sub(1);
                let finishing = matches!(self.stage, Stage::Finishing(_));
                let answered = self.segments == Segments::Commit && self.unanswered == 0;
                acts.push(if finishing && answered {
                    Act::End(self.outcome())
                } else {
                    Act::Tell(Event::Warning(text))
                });
            }
            ServerMessage::Error { kind, text } => {
                acts.push(Act::End(Reason::Server { kind, text }));
            }
            ServerMessage::Ignored => {}
        }
        acts
    }

    /// The socket is gone. Says why the session is over.
    pub fn closed(&self, why: String) -> Reason {
        match self.stage {
            // Only the wait for a text that may not exist was cut short.
            Stage::Finishing(Finish { text_at: Some(_), .. }) if !self.partial_shown => {
                self.outcome()
            }
            _ => Reason::Network(why),
        }
    }

    /// Ends for this reason. Words that were shown are not final yet (not
    /// before a commit, nor before the service hears a pause, which a
    /// microphone that is gone never sends), so they are saved first.
    pub fn end(&mut self, reason: Reason, now: Instant) -> Vec<Act> {
        let unsaved = self.partial_shown;
        if !unsaved || !matches!(self.stage, Stage::Open(_)) {
            return vec![Act::End(reason)];
        }
        self.cause = Some(reason);
        let mut acts = vec![Act::MicOff];
        acts.extend(self.finish(now));
        acts
    }

    /// What is due by now: silence to send, or the end. To be asked about ten
    /// times a second.
    pub fn tick(&mut self, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        if let Some(reason) = self.time_is_up(now) {
            return self.end(reason, now);
        }
        let Some(mut quiet) = self.quiet else {
            return acts;
        };
        while quiet.next <= now.min(quiet.until) {
            let silence = vec![0; self.rate as usize / 10];
            acts.push(Act::Send(protocol::audio(&silence, self.rate)));
            quiet.next += PART;
        }
        self.quiet = Some(quiet);
        if now >= quiet.until {
            self.end_quiet(&mut acts);
        }
        acts
    }

    fn time_is_up(&self, now: Instant) -> Option<Reason> {
        match self.stage {
            Stage::Opening(until) if now >= until => Some(Reason::Network(format!(
                "the service did not answer in {} seconds",
                OPEN_LIMIT.as_secs()
            ))),
            Stage::Open(last) if now.saturating_duration_since(last) >= self.idle => {
                Some(Reason::Idle)
            }
            Stage::Finishing(finish) => {
                // Shown text that is not final yet is worth the full wait.
                let until = match finish.text_at {
                    Some(at) if !self.partial_shown => finish.until.min(at + SETTLE_LIMIT),
                    _ => finish.until,
                };
                // A commit is always answered, if only with an empty text.
                let unanswered = self.any_sound && self.unanswered > 0;
                (now >= until).then(|| if unanswered { lost_words() } else { self.outcome() })
            }
            _ => None,
        }
    }

    /// Why the session is over once it has finished.
    fn outcome(&self) -> Reason {
        if self.partial_shown {
            lost_words()
        } else {
            self.cause.clone().unwrap_or(Reason::Asked)
        }
    }

    /// Text counts as speech when it has a letter or a digit: noise can make
    /// lone punctuation.
    fn note_text(&mut self, text: &str, now: Instant) {
        if let Stage::Open(last) = &mut self.stage
            && text.chars().any(char::is_alphanumeric)
        {
            *last = now;
        }
    }

    fn send_full(&mut self, acts: &mut Vec<Act>) {
        while let Some(part) = self.buffer.next() {
            acts.push(Act::Send(protocol::audio(&part, self.rate)));
        }
    }

    /// Makes the service end the segment, and says until when its text may
    /// take.
    fn end_segment(&mut self, now: Instant, acts: &mut Vec<Act>) -> Instant {
        let heard = self.backlog.map_or(now, |backlog| backlog.max(now));
        let Some(pause) = self.segments.pause() else {
            while let Some(part) = self.buffer.rest() {
                acts.push(Act::Send(protocol::audio(&part, self.rate)));
            }
            acts.push(Act::Send(protocol::commit(self.rate)));
            self.unanswered += 1;
            return heard + COMMIT_LIMIT;
        };
        // A commit message would lose the text here, see `protocol::commit`.
        self.buffer.pad();
        self.send_full(acts);
        let until = heard + pause + PAUSE_LIMIT;
        self.quiet = Some(Quiet { next: now + PART, until });
        until
    }

    /// Goes back to real sound, first to what was kept.
    fn end_quiet(&mut self, acts: &mut Vec<Act>) {
        if self.quiet.take().is_some() {
            self.send_full(acts);
        }
    }
}

fn lost_words() -> Reason {
    Reason::Network("the last words did not come".into())
}
