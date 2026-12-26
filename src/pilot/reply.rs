//! How an agent points back at what it was asked about, with `nyx pilot`.
//!
//! Each target that goes to an agent has a reference in the text. It is made
//! for the review, so that the person reads what really goes, and counts from
//! the moment the text is in the agent's prompt: before that nothing holds it
//! but the review, and what is copied has none. It lets the agent put a mark
//! with a few words on that target, or take it away, and nothing else.
//!
//! No reference counts any more once the person closes Pilot or begins
//! another request, once the agent has ended, or `COUNTS` after it was given.
//! One whose text is gone from its pane does not either. The marks go with
//! them, but not after those 30 minutes: what the agent said by then stays to be
//! read.

use std::time::{Duration, Instant};

use unicode_segmentation::UnicodeSegmentation;

use super::{Slot, unseen};

/// How long a reference counts after it was given.
pub const COUNTS: Duration = Duration::from_secs(30 * 60);
/// Most characters of what an agent says at a target.
pub const MOST_WORDS: usize = crate::status::MAX_TEXT;
/// How long the pointer takes from one target to another, and how often it is
/// drawn meanwhile.
const GLIDE: Duration = Duration::from_millis(220);
const FRAME: Duration = Duration::from_millis(8);
/// An agent can ask so many times in a row, and once more after each `AGAIN`,
/// whatever it asks: a mark that never rests is none, and each question costs
/// a look at the agent and at what it points at.
const IN_A_ROW: u32 = 8;
const AGAIN: Duration = Duration::from_secs(1);
/// How long after its terminal printed something an agent is looked for:
/// a shell that is back says so with its prompt.
const LOOK: Duration = Duration::from_millis(300);

/// Names one target to the agent that was given it. It says nothing of the
/// target, and cannot be guessed: 80 random bits.
#[derive(Clone, PartialEq, Eq)]
pub struct Ref(String);

/// Without those that are read for another one.
const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
const LETTERS_LONG: usize = 16;

impl Ref {
    pub fn fresh() -> Self {
        let mut bytes = [0u8; LETTERS_LONG];
        // SAFETY: fills the buffer, which is as long as told, and never fails.
        unsafe { libc::arc4random_buf(bytes.as_mut_ptr().cast(), bytes.len()) };
        Self("p_".chars().chain(bytes.iter().map(|b| LETTERS[usize::from(b % 32)] as char)).collect())
    }

    /// `word` as a reference, when it has the form of one.
    pub fn parse(word: &str) -> Option<Self> {
        let letters = word.strip_prefix("p_")?.as_bytes();
        (letters.len() == LETTERS_LONG && letters.iter().all(|b| LETTERS.contains(b))).then(|| Self(word.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Not which one: it is in no log.
impl std::fmt::Debug for Ref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ref(p_…)")
    }
}

/// What an agent says at a target: one line of text that shows as it is.
#[derive(Clone, PartialEq, Eq)]
pub struct Words(String);

/// Not what it says: that is about what was shared, and in no log.
impl std::fmt::Debug for Words {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Words({} bytes)", self.0.len())
    }
}

impl Words {
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.chars().any(char::is_control) {
            return Err("the label has a line break or another control character in it: it is one line of plain text".into());
        }
        let long = text.chars().count();
        if long > MOST_WORDS {
            return Err(format!("this label has {long} characters, and at most {MOST_WORDS} are shown"));
        }
        let text: String = super::payload::line(text).graphemes(true).map(low).collect();
        if text.trim().is_empty() {
            return Err("the label is empty: say in a few words what is to be seen there".into());
        }
        Ok(Self(text))
    }

    pub fn text(&self) -> &str {
        &self.0
    }
}

/// A letter with no more on it than any script puts there: with dozens of
/// accents it would reach over what is above and below it. The parts of an
/// emoji are not on top of each other.
fn low(letter: &str) -> &str {
    const MOST: usize = 6;
    letter.char_indices().filter(|(_, c)| !unseen::builds(*c)).nth(MOST).map_or(letter, |(end, _)| &letter[..end])
}

/// The pointer on its way to a target.
#[derive(Debug)]
struct Glide {
    from: Slot,
    since: Instant,
    /// When it is drawn again.
    next: Instant,
}

/// What came of a request that is with an agent.
#[derive(Debug)]
pub struct Reply {
    refs: [Option<Ref>; 2],
    until: Instant,
    /// What the agent says at each target it points at.
    marks: [Option<Words>; 2],
    /// The one it pointed at last has the pointer.
    at: Option<Slot>,
    glide: Option<Glide>,
    /// How many times it can ask now, and since when that is counted.
    spare: (u32, Instant),
    /// When the agent is to be looked for.
    look: Option<Instant>,
    /// The agent ended.
    left: bool,
}

/// The agent asks more often than anyone could read.
#[derive(Debug, PartialEq, Eq)]
pub struct TooOften;

impl Reply {
    /// The targets with these references were given to an agent at `now`.
    pub(super) fn new(refs: [Option<Ref>; 2], now: Instant) -> Self {
        Self { refs, until: now + COUNTS, marks: [None, None], at: None, glide: None, spare: (IN_A_ROW, now), look: None, left: false }
    }

    /// The target `reference` is of, while it counts.
    pub fn slot(&self, reference: &Ref, now: Instant) -> Option<Slot> {
        Slot::ALL.into_iter().filter(|_| now < self.until).find(|slot| self.refs[slot.index()].as_ref() == Some(reference))
    }

    /// Whether the target in `slot` has a reference that may still count.
    pub fn has(&self, slot: Slot) -> bool {
        self.refs[slot.index()].is_some()
    }

    /// The agent points at the target in `slot`. With `still` the pointer is
    /// there at once. Whether anything looks different now.
    pub fn mark(&mut self, slot: Slot, words: Words, now: Instant, still: bool) -> bool {
        if self.at == Some(slot) && self.marks[slot.index()].as_ref() == Some(&words) {
            return false;
        }
        self.marks[slot.index()] = Some(words);
        let from = self.at.replace(slot).filter(|from| *from != slot && !still);
        self.glide = from.map(|from| Glide { from, since: now, next: now });
        true
    }

    /// The same for a question of the agent, which counts.
    #[cfg(test)]
    pub fn point(&mut self, slot: Slot, words: Words, now: Instant, still: bool) -> Result<bool, TooOften> {
        self.spend(now)?;
        Ok(self.mark(slot, words, now, still))
    }

    /// The agent asks something, whatever it is.
    pub fn spend(&mut self, now: Instant) -> Result<(), TooOften> {
        let (spare, since) = &mut self.spare;
        let more = (now.saturating_duration_since(*since).as_secs() / AGAIN.as_secs()).min(IN_A_ROW.into()) as u32;
        if more > 0 {
            (*spare, *since) = ((*spare + more).min(IN_A_ROW), now);
        }
        *spare = spare.checked_sub(1).ok_or(TooOften)?;
        Ok(())
    }

    /// The mark on the target in `slot` goes, and no other one. Whether there
    /// was one.
    pub fn clear(&mut self, slot: Slot) -> bool {
        if self.at == Some(slot) {
            self.at = None;
        }
        if self.at.is_none() || self.glide.as_ref().is_some_and(|glide| glide.from == slot) {
            self.glide = None;
        }
        self.marks[slot.index()].take().is_some()
    }

    /// The text of the target in `slot` is gone: whatever comes in its place
    /// is not it.
    pub fn lose(&mut self, slot: Slot) {
        self.refs[slot.index()] = None;
        self.clear(slot);
    }

    /// The agent ended. Whether that is news.
    pub fn leave(&mut self) -> bool {
        (self.refs, self.marks, self.at, self.glide, self.look) = ([None, None], [None, None], None, None, None);
        !std::mem::replace(&mut self.left, true)
    }

    pub fn left(&self) -> bool {
        self.left
    }

    /// The targets the agent points at, and what it says there.
    pub fn marks(&self) -> impl Iterator<Item = (Slot, &str)> {
        Slot::ALL.into_iter().filter_map(|slot| Some((slot, self.marks[slot.index()].as_ref()?.text())))
    }

    /// The target the pointer is at. While it is on its way there: the one it
    /// comes from, and how much of the way it has made, from 0 to 1.
    pub fn pointer(&self, now: Instant) -> Option<(Slot, Option<(Slot, f32)>)> {
        let glide = self.glide.as_ref().and_then(|glide| {
            let part = now.saturating_duration_since(glide.since).as_secs_f32() / GLIDE.as_secs_f32();
            // Fast at first, and slow as it arrives.
            (part < 1.0).then(|| (glide.from, 1.0 - (1.0 - part).powi(3)))
        });
        Some((self.at?, glide))
    }

    /// The agent's terminal printed something at `now`.
    pub fn spoke(&mut self, now: Instant) {
        if !self.left {
            self.look.get_or_insert(now + LOOK);
        }
    }

    /// Whether the agent is to be looked for now. Once for each time.
    pub fn looks(&mut self, now: Instant) -> bool {
        self.look.take_if(|at| *at <= now).is_some()
    }

    /// Whether to draw now, and when something is due next: nothing is while
    /// the pointer rests and the agent prints nothing.
    pub fn due(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let draw = match &mut self.glide {
            // Once more, where it stays.
            Some(glide) if now >= glide.since + GLIDE => {
                self.glide = None;
                true
            }
            Some(glide) if now >= glide.next => {
                glide.next = now + FRAME;
                true
            }
            _ => false,
        };
        (draw, self.glide.as_ref().map(|glide| glide.next).into_iter().chain(self.look).min())
    }
}

#[cfg(test)]
mod tests;
