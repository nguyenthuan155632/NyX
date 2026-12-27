//! How a draft gets to an agent: it is written, all of it is shown as it
//! would arrive, and then it is inserted, once. What is inserted is what was
//! shown: whatever changes the draft ends the review.
//!
//! It is with the agent once that has read all of it. Until then it goes, and
//! nothing about it changes: it may still come back whole.

use std::time::{Duration, Instant};

use super::destination::{self, Agent, Dest, Refused, To};
use super::payload::Payload;
use super::reply::{Ref, Reply};
use super::{Edit, Part, Pilot, Slot, Target};
use crate::gitpanel::textarea::{self, TextArea};
use crate::gitpanel::{Key, Mods};
use crate::popup::Popup;
use crate::tabs::Rename;

/// How far a draft is.
#[derive(Default)]
pub(super) enum Step {
    #[default]
    Write,
    /// The text of a target or of the request is changed. Each change counts at
    /// once: closing the field brings nothing back that was taken out.
    Change(Part, TextArea),
    Review(Review),
    /// It is in an agent's prompt. The targets stay, with their marks, for as
    /// long as the person leaves them there.
    Given(Given),
}

/// A request that is with an agent, and what comes back of it.
pub(super) struct Given {
    to: Dest,
    at: Instant,
    reply: Reply,
}

/// All that is shared, as it is shown before it goes.
pub struct Review {
    text: Payload,
    /// The references in it. They count for nothing until it is inserted.
    refs: [Option<Ref>; 2],
    to: Dest,
    since: Instant,
    refused: Option<Refused>,
    /// The agent has read some of it all the same, this time or another.
    part: bool,
    /// It is being inserted.
    way: Option<Way>,
    /// What it points at moved meanwhile: it is to be shown again before it
    /// goes another time.
    moved: bool,
    /// The first row shown, when they do not all fit.
    top: usize,
    /// Scrolling not yet worth a row, in pixels.
    px: f64,
}

impl Review {
    pub fn text(&self) -> &Payload {
        &self.text
    }

    pub fn to(&self) -> &Dest {
        &self.to
    }

    pub fn refused(&self) -> Option<Refused> {
        self.refused
    }

    /// Whether some of what was refused is in the agent's prompt already: another
    /// try comes after that. The prompt of one that has ended is gone.
    pub fn is_there_in_part(&self) -> bool {
        self.part && self.refused.is_some_and(Refused::may_pass)
    }

    /// Who has that part, and why not all of it.
    fn left(&self) -> Option<(Agent, Refused)> {
        self.refused.filter(|_| self.is_there_in_part()).map(|why| (self.to.agent, why))
    }

    pub fn goes(&self) -> bool {
        self.way.is_some()
    }

    pub fn top(&self) -> usize {
        self.top
    }
}

/// A draft on its way into a prompt: tells what became of it, `None` while
/// that is not known.
pub struct Way {
    came: Box<dyn Fn() -> Option<Result<(), Refused>>>,
    /// Whether the agent has some of one that came back.
    part: Box<dyn Fn() -> bool>,
}

impl Way {
    pub fn new(came: impl Fn() -> Option<Result<(), Refused>> + 'static) -> Self {
        Self { came: Box::new(came), part: Box::new(|| false) }
    }

    /// What became of it, `None` while that is not known.
    pub fn came(&self) -> Option<Result<(), Refused>> {
        (self.came)()
    }

    /// `part` is asked once it came back.
    pub fn leaving(self, part: impl Fn() -> bool + 'static) -> Self {
        Self { part: Box::new(part), ..self }
    }
}

/// It is there already.
impl From<()> for Way {
    fn from((): ()) -> Self {
        Self::new(|| Some(Ok(())))
    }
}

/// For so long after the text shows nobody has read it: the second click of
/// a double-click, or a Return that bounced, does not insert it. Nor does
/// one send it that comes so soon after it was inserted.
const UNREAD: Duration = Duration::from_millis(500);
/// How long what was seen of the agents is taken for what is there, for the
/// strip only.
const SEEN: Duration = Duration::from_millis(500);
/// How long a look for them is waited for before there is another one.
const SLOW: Duration = Duration::from_secs(5);

/// What `Pilot::next` did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// The person is to say which agent.
    Choose,
    Review,
    /// It is on its way: `Pilot::went` tells what becomes of it.
    Goes,
    Refused(Refused),
    Given,
}

/// What a key did in the field of a target's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextUse {
    Changed,
    /// The clipboard goes in with `insert_text`.
    Paste,
    /// Not for the field.
    Pass,
}

/// The agents.
impl Pilot {
    /// Whether the agents are to be looked for again, which takes a while: then
    /// the number of that look, for `agents_came`. There is one at a time.
    pub fn look_due(&mut self, now: Instant) -> Option<u64> {
        let fresh = self.looked.is_some_and(|at| now.duration_since(at) < SEEN);
        if fresh || self.look.is_some_and(|(_, since)| now.duration_since(since) < SLOW) {
            return None;
        }
        self.looks += 1;
        self.look = Some((self.looks, now));
        Some(self.looks)
    }

    /// Look number `look` found these. Whether they are others than were known.
    /// Nothing is taken of one that something newer is known since.
    pub fn agents_came(&mut self, look: u64, live: Vec<Dest>, now: Instant) -> bool {
        if self.look.is_none_or(|(n, _)| n != look) {
            return false;
        }
        let news = self.live != live;
        self.agents_are(live, now);
        news
    }

    /// The agents that run now.
    pub fn agents_are(&mut self, live: Vec<Dest>, now: Instant) {
        (self.live, self.looked, self.look) = (live, Some(now), None);
    }

    /// Where the draft goes.
    pub fn to(&self) -> To<'_> {
        destination::to(&self.live, self.chosen.as_ref(), self.targets().filter_map(|(_, t)| t.origin()))
    }

    /// The menu to choose one from.
    pub fn menu(&self) -> Popup {
        let current = match self.to() {
            To::One(dest) => Some(dest.agent),
            _ => None,
        };
        Popup::agents(&self.live, current, (0.0, 0.0))
    }

    /// The person chose `agent`.
    pub fn choose(&mut self, agent: Agent) {
        if let Some(dest) = self.live.iter().find(|d| d.agent == agent).filter(|_| !self.goes()).cloned() {
            self.written();
            self.chosen = Some(dest);
        }
    }
}

/// From the draft to the agent.
impl Pilot {
    /// The draft changed, or is about to: what was shown is not it any more.
    pub(super) fn written(&mut self) {
        if self.picks() && !self.goes() {
            self.step = Step::Write;
        }
        self.left = None;
        self.voice.wait_no_more();
    }

    /// What was picked a while ago came: that is not what was shown either, but it
    /// ends nothing the person is at since, and a Return may wait for just that. A
    /// part that is in a prompt already is there still, and the next review says so.
    pub(super) fn joined(&mut self) {
        if let Step::Review(review) = &self.step
            && !review.goes()
        {
            self.left = review.left();
            self.step = Step::Write;
        }
    }

    /// The person asked for the draft to go: first it is shown, and the next
    /// time `send` inserts it, if it is on screen (`shown`). It can go only
    /// once, and what does not go is kept.
    pub fn next<W: Into<Way>>(&mut self, now: Instant, shown: bool, send: impl FnOnce(&Dest, &Payload) -> Result<W, Refused>) -> Next {
        match &mut self.step {
            Step::Given(..) | Step::Change(..) => Next::Nothing,
            Step::Write => self.review(now),
            Step::Review(review) if review.moved && !review.goes() => self.review(now),
            Step::Review(review) => {
                if review.goes() || !shown || now.duration_since(review.since) < UNREAD {
                    return Next::Nothing;
                }
                match send(&review.to, &review.text) {
                    Ok(way) => (review.way, review.refused) = (Some(way.into()), None),
                    Err(why) => {
                        review.refused = Some(why);
                        return Next::Refused(why);
                    }
                }
                // What still comes of what was said is not for the next one.
                self.voice = Default::default();
                self.went(now, |_, why| why).unwrap_or(Next::Goes)
            }
        }
    }

    /// What became of the draft that was on its way, once that is known: it is
    /// with the agent, or it is kept, and `why` has the last word on the
    /// reason.
    pub fn went(&mut self, now: Instant, why: impl FnOnce(&Dest, Refused) -> Refused) -> Option<Next> {
        let Step::Review(review) = &mut self.step else {
            return None;
        };
        let came = review.way.as_ref().and_then(|way| (way.came)())?;
        review.part |= review.way.take().is_some_and(|way| (way.part)());
        if let Err(first) = came {
            let why = why(&review.to, first);
            review.refused = Some(why);
            return Some(Next::Refused(why));
        }
        let reply = Reply::new(std::mem::take(&mut review.refs), now);
        self.step = Step::Given(Given { to: review.to.clone(), at: now, reply });
        self.draft = Rename::new("", true).holding(super::MAX_DRAFT);
        Some(Next::Given)
    }

    /// Whether the draft is on its way: nothing about it changes then.
    pub fn goes(&self) -> bool {
        self.reviewed().is_some_and(Review::goes)
    }

    /// What it points at says something else of itself now than what was shown.
    pub(super) fn moved(&mut self) {
        match &mut self.step {
            Step::Review(review) if review.goes() => review.moved = true,
            Step::Review(_) => {
                self.joined();
                self.voice.wait_no_more();
            }
            _ => {}
        }
    }

    fn review(&mut self, now: Instant) -> Next {
        if self.payload().is_empty() || self.third.is_some() || self.waits() {
            return Next::Nothing;
        }
        let to = match self.to() {
            To::One(dest) => dest.clone(),
            To::Ask => return Next::Choose,
            To::Gone(_) if !self.live.is_empty() => return Next::Choose,
            To::Nobody | To::Gone(_) => return Next::Nothing,
        };
        // From here on it is meant for this one, whoever comes or goes.
        self.chosen = Some(to.clone());
        // New ones each time it is shown: what was shown before is not sent.
        let refs = Slot::ALL.map(|slot| self.target(slot).map(|_| Ref::fresh()));
        let text = self.composed(&refs);
        // What came back and is made again has left no less in the prompt.
        self.joined();
        let refused = self.left.take().filter(|(agent, _)| *agent == to.agent).map(|(_, why)| why);
        let part = refused.is_some();
        self.step = Step::Review(Review { text, refs, to, since: now, refused, part, way: None, moved: false, top: 0, px: 0.0 });
        Next::Review
    }

    pub fn reviewed(&self) -> Option<&Review> {
        match &self.step {
            Step::Review(review) => Some(review),
            _ => None,
        }
    }

    /// The rows of the review move by `by`; `room` is how many there are and
    /// how many of them fit. Whether they moved.
    pub fn scroll(&mut self, by: isize, room: (usize, usize)) -> bool {
        let Step::Review(review) = &mut self.step else {
            return false;
        };
        let to = review.top.saturating_add_signed(by).min(room.0.saturating_sub(room.1));
        std::mem::replace(&mut review.top, to) != to
    }

    /// What `Review::px` holds; `None` without a review.
    pub fn wheel(&mut self) -> Option<&mut f64> {
        match &mut self.step {
            Step::Review(review) => Some(&mut review.px),
            _ => None,
        }
    }

    /// The agent that has the draft in its prompt.
    pub fn given(&self) -> Option<&Dest> {
        match &self.step {
            Step::Given(given) => Some(&given.to),
            _ => None,
        }
    }

    /// What came back from that agent.
    pub fn reply(&self) -> Option<&Reply> {
        match &self.step {
            Step::Given(given) => Some(&given.reply),
            _ => None,
        }
    }

    pub fn reply_mut(&mut self) -> Option<&mut Reply> {
        match &mut self.step {
            Step::Given(given) => Some(&mut given.reply),
            _ => None,
        }
    }

    /// Whether a Return pressed now is one too many for inserting the draft:
    /// the pane that has the keys again is not to get it.
    pub fn bounced(&self, now: Instant) -> bool {
        matches!(&self.step, Step::Given(given) if now.duration_since(given.at) < UNREAD)
    }

    /// Whether a click picks what is under the pointer.
    pub fn picks(&self) -> bool {
        self.given().is_none()
    }

    /// Something of it lies over the panes: the review, or the field of a
    /// target's text.
    pub fn covers(&self) -> bool {
        matches!(self.step, Step::Review(_) | Step::Change(..))
    }

    /// The draft is being written, with nothing over the panes.
    pub fn writes(&self) -> bool {
        matches!(self.step, Step::Write)
    }

    /// Back to the draft from what lies over the panes; whether something
    /// did.
    pub fn uncover(&mut self) -> bool {
        let covers = self.covers();
        self.written();
        covers
    }
}

/// The text of a target or of the request, changed before it is shared.
impl Pilot {
    /// Opens the field with the text of `part`, or with the name of a target that
    /// has none.
    pub fn change(&mut self, part: impl Into<Part>) {
        let part = part.into();
        let text = match part {
            Part::Target(slot) => self.target(slot).and_then(Target::said),
            Part::Request => self.request.as_ref().map(|r| r.text.as_str()),
        };
        if let Some(text) = text.filter(|_| self.picks() && !self.goes()).map(String::from) {
            self.step = Step::Change(part, TextArea { text, ..TextArea::default() });
        }
    }

    pub fn changing(&self) -> Option<(Part, &TextArea)> {
        match &self.step {
            Step::Change(part, field) => Some((*part, field)),
            _ => None,
        }
    }

    /// Does something to the field, and to what is shared with it.
    pub(super) fn with_text(&mut self, change: impl FnOnce(&mut TextArea)) {
        let Step::Change(part, field) = &mut self.step else {
            return;
        };
        change(field);
        match part {
            Part::Target(slot) => self.pins[slot.index()].iter_mut().for_each(|target| target.say(&field.text)),
            Part::Request => self.request.iter_mut().for_each(|request| request.rewrite(&field.text)),
        }
    }

    /// What was picked, or the request as it was made, is shared again.
    pub fn restore(&mut self) {
        let Step::Change(part, field) = &mut self.step else {
            return;
        };
        let text = match part {
            Part::Target(slot) => self.pins[slot.index()].as_mut().map(|target| {
                target.restore();
                target.said().unwrap_or_default()
            }),
            Part::Request => self.request.as_mut().map(|request| {
                request.restore();
                request.text.as_str()
            }),
        };
        if let Some(text) = text.map(String::from) {
            *field = TextArea { text, ..TextArea::default() };
        }
    }

    /// The caret goes to byte `at` of the text.
    pub fn put_caret(&mut self, at: usize) {
        self.with_text(|field| {
            if field.text.is_char_boundary(at) {
                (field.cursor, field.all) = (at, false);
            }
        });
    }

    pub fn insert_text(&mut self, text: &str) {
        self.with_text(|field| field.insert(&super::payload::clean(text)));
    }

    /// A key while the field has them.
    pub fn text_key(&mut self, key: &Key, mods: Mods) -> TextUse {
        let mut does = textarea::Edit::Ignored;
        self.with_text(|field| does = field.key(key, mods));
        match does {
            textarea::Edit::Handled => TextUse::Changed,
            textarea::Edit::Paste => TextUse::Paste,
            textarea::Edit::Ignored => TextUse::Pass,
        }
    }
}

/// What is composed.
impl Pilot {
    /// What an input method composes is in a field of Pilot.
    pub fn composing(&self) -> bool {
        let field = self.changing().is_some_and(|(_, field)| !field.preedit.is_empty());
        field || !self.draft.preedit.is_empty()
    }

    /// What is composed counts as written: a click on a button does not wait
    /// for the word to be finished. Whether something was.
    pub fn settle(&mut self) -> bool {
        let composing = self.composing();
        self.with_text(|field| {
            let text = std::mem::take(&mut field.preedit);
            field.insert(&text);
        });
        let text = std::mem::take(&mut self.draft.preedit);
        if !text.is_empty() {
            self.edit(Edit::Insert(text));
        }
        composing
    }
}

#[cfg(test)]
mod tests;
