//! What the person says while Claude Code works.
//!
//! That is no line of type `user` at first. It waits in a queue, which the
//! transcript tells of in lines of type `queue-operation`, and what comes then
//! says what became of it:
//!
//! - `enqueue` has its words, a moment after it was sent. It has none when the hooks
//!   of the prompt before it still run: then the line of that prompt comes later too.
//! - The agent takes it up within its turn: an `attachment` of type `queued_command`.
//! - Its turn ends first, or is stopped: `dequeue`, which does not say of what, and
//!   then a line as of any other prompt, or of any other command.
//! - A schedule gave it, and not the person: `dequeue`, and then a `user` line for the agent
//!   alone.
//! - The person takes it back into the prompt, to change it: `popAll`, once for each.
//! - The process ends: nothing.
//!
//! No line has an id that another one of the same message has, so they are told by
//! their words. A [`Queue`] knows which item is of what still waits.

use serde_json::{Map, Value};

use super::{Row, limits, pasted};
use crate::Millis;
use crate::text::capped;

/// How long before the line of its `enqueue` a text can have been sent.
const SENDS: Millis = 3_000;
/// The two clocks are read one after the other.
const SLACK: Millis = 100;
/// How far apart two notes of one moment are.
const EXACT: Millis = 5;
/// How far apart what was sent and the line that has its words can be.
const SAME: Millis = 5_000;
/// Of each of these only so many are kept.
const MOST: usize = 64;

/// What was typed for an agent from a phone, and when Return was pressed after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub text: String,
    pub at: Millis,
}

/// Where a prompt in the transcript comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum From {
    /// It began a turn, so nothing waited then.
    Typed,
    /// With when it was sent, where the line says that.
    Queue(Option<Millis>),
    /// The line does not say it.
    Unsaid,
}

/// What a line says of the queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum QueueNews {
    /// `text` is not known of every one.
    Waits { text: Option<String>, at: Option<Millis> },
    /// Something was taken out, and the next lines say what.
    Taken,
    /// It waits no more, and no line of its own comes.
    Settled { text: String },
    /// The person took it back.
    Gone { text: Option<String> },
    /// A schedule gave it: it waited as what the person says does, and was never of the
    /// person.
    Fired { text: String },
}

/// A message that waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Waiting {
    /// The item that shows it.
    pub item: Option<String>,
    at: Millis,
    /// The place of its line, for an id.
    offset: u64,
    text: Option<String>,
    /// The text is what was sent from a phone at that time.
    guessed: bool,
    /// The prompt before it is there.
    ready: bool,
    /// Something was taken out of the queue since.
    taken: bool,
}

/// Items of older lines, by what the newer ones say became of them.
#[derive(Debug, Default)]
pub(crate) struct Followed {
    /// Each is shown where it was taken up.
    pub moved: Vec<String>,
    /// They are not to be shown.
    pub gone: Vec<String>,
    /// They wait no more.
    pub settled: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Queue {
    waiting: Vec<Waiting>,
    /// Prompts that did not wait as far as is known: what they waited as may lie before
    /// what was read. The same for what became of others.
    loose: Vec<String>,
    /// With how often it was said, which is counted of what a schedule gave alone.
    ended: Vec<(QueueNews, usize)>,
    /// When a turn began last.
    began: Option<Millis>,
    /// The words of the last prompts, and those of a phone that were shown.
    known: Vec<(String, Millis)>,
    used: Vec<Millis>,
}

fn keep<T>(all: &mut Vec<T>, new: T) {
    if all.len() == MOST {
        all.remove(0);
    }
    all.push(new);
}

/// `text` without the labels that stand for pictures, whose numbers nobody else knows.
fn words(text: &str) -> String {
    let mut parts = text.split("[Image #");
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let after = part.trim_start_matches(|c: char| c.is_ascii_digit());
        match after.strip_prefix(']').filter(|_| after.len() < part.len()) {
            Some(after) => out += after,
            None => out = out + "[Image #" + part,
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Queue {
    /// A message waits. Gives the item to add for it, with its text.
    pub fn waits(&mut self, text: Option<String>, at: Millis, offset: u64) -> Option<(String, String)> {
        let id = format!("queued:{offset}");
        let item = text.is_some().then(|| id.clone());
        if let Some(text) = &text {
            self.knows(text, at);
            // It was taken for one that has no words.
            let twin = self.waiting.iter_mut().find(|waits| waits.guessed && waits.text.as_deref().map(words) == Some(words(text)));
            if let Some(twin) = twin {
                (twin.guessed, twin.text) = (false, Some(text.clone()));
                return None;
            }
        }
        keep(&mut self.waiting, Waiting { item: item.clone(), at, offset, text: text.clone(), guessed: false, ready: false, taken: false });
        item.zip(text)
    }

    /// The words of a prompt, by which what was sent is known.
    fn knows(&mut self, text: &str, at: Millis) {
        keep(&mut self.known, (words(text), at));
    }

    /// A prompt is there, with the item `id` when it is a new one. Gives the item it
    /// waited as.
    pub fn takes(&mut self, text: &str, from: From, at: Millis) -> Option<String> {
        self.knows(text, at);
        if from == From::Typed {
            return None;
        }
        self.find(text, from).and_then(|at| self.waiting.remove(at).item)
    }

    /// Nothing is known of what a prompt waited as, if it did.
    pub fn is_loose(&mut self, text: &str) {
        keep(&mut self.loose, text.into());
    }

    fn find(&self, text: &str, from: From) -> Option<usize> {
        let place = |is: &dyn Fn(&Waiting) -> bool| self.waiting.iter().position(is);
        // A command of the shell waits without its mark.
        let same = |waits: &Waiting| waits.text.as_deref().is_some_and(|waits| waits == text || text.strip_prefix("! ") == Some(waits));
        let From::Queue(sent) = from else { return place(&same) };
        // The time is that of the line that has no words.
        let then = |waits: &Waiting| (waits.guessed || waits.text.is_none()) && sent.is_some_and(|sent| sent.abs_diff(waits.at) <= EXACT);
        let near = |waits: &Waiting| waits.guessed && waits.text.as_deref().map(words) == Some(words(text));
        place(&then).or_else(|| place(&same)).or_else(|| place(&near))
    }

    pub fn taken(&mut self) {
        self.waiting.iter_mut().for_each(|waits| waits.taken = true);
    }

    /// What became of one that no prompt comes of. Gives its item.
    pub fn ends(&mut self, news: QueueNews) -> Option<String> {
        match self.end_of(&news) {
            Some(at) => self.waiting.remove(at).item,
            None => {
                self.ended_before(news, 1);
                None
            }
        }
    }

    /// Which one `news` is of.
    fn end_of(&self, news: &QueueNews) -> Option<usize> {
        match news {
            QueueNews::Settled { text } | QueueNews::Gone { text: Some(text) } | QueueNews::Fired { text } => self.find(text, From::Unsaid),
            _ => self.waiting.iter().position(|waits| waits.text.is_none() || waits.guessed),
        }
    }

    /// `news` came so many `times` of what may lie before what was read. While the agent
    /// rests a schedule fires without a word of the queue before, and most often with the
    /// same words: those are counted, and do not push out the others.
    fn ended_before(&mut self, news: QueueNews, times: usize) {
        let fired = matches!(news, QueueNews::Fired { .. });
        match self.ended.iter_mut().find(|(known, _)| fired && *known == news) {
            Some((_, known)) => *known += times,
            None => keep(&mut self.ended, (news, times)),
        }
    }

    /// A turn began at `at` with a prompt that did not wait. So what waited before that
    /// does not any more: the items of those that the agent never got, and of those that
    /// it may have got.
    pub fn begins(&mut self, at: Millis) -> (Vec<String>, Vec<String>) {
        self.began = self.began.max(Some(at));
        let old: Vec<Waiting> = self.waiting.extract_if(.., |waits| waits.at < at).collect();
        self.waiting.iter_mut().for_each(|waits| waits.ready = true);
        let (got, never): (Vec<Waiting>, Vec<Waiting>) = old.into_iter().partition(|waits| waits.taken);
        let items = |all: Vec<Waiting>| all.into_iter().filter_map(|waits| waits.item).collect();
        (items(never), items(got))
    }

    /// Finds the words of those that have none among what was `sent`. Gives the items
    /// to add.
    pub fn guess(&mut self, sent: &[Sent]) -> Vec<(String, String)> {
        let mut new = Vec::new();
        if !self.waiting.iter().any(|waits| waits.ready && waits.text.is_none()) {
            return new;
        }
        let mut left: Vec<&Sent> = sent.iter().filter(|sent| !self.used.contains(&sent.at) && !sent.text.trim().is_empty()).collect();
        for (text, at) in &self.known {
            if let Some(is) = left.iter().position(|sent| words(&sent.text) == *text && sent.at.abs_diff(*at) < SAME) {
                left.remove(is);
            }
        }
        for waits in self.waiting.iter_mut().filter(|waits| waits.ready && waits.text.is_none()) {
            let fits = |sent: &&Sent| sent.at <= waits.at + SLACK && sent.at + SENDS >= waits.at;
            let Some(is) = left.iter().rposition(fits) else { continue };
            let sent = left.remove(is);
            keep(&mut self.used, sent.at);
            let (id, text) = (format!("queued:{}", waits.offset), capped(&pasted::unmarked(sent.text.trim()), limits::TEXT));
            (waits.item, waits.text, waits.guessed) = (Some(id.clone()), Some(text.clone()), true);
            new.push((id, text));
        }
        new
    }

    /// Joins this one to that of the lines right `before`. What becomes of the items of
    /// those lines.
    pub fn follows(&mut self, mut before: Queue) -> Followed {
        let Followed { mut moved, mut gone, mut settled } = Followed::default();
        // It is shown where it was taken up: the phone has that already.
        self.loose.retain(|text| match before.find(text, From::Queue(None)) {
            Some(at) => {
                moved.extend(before.waiting.remove(at).item);
                false
            }
            None => true,
        });
        for (news, mut times) in std::mem::take(&mut self.ended) {
            let of = if matches!(news, QueueNews::Settled { .. }) { &mut settled } else { &mut gone };
            while times > 0
                && let Some(at) = before.end_of(&news)
            {
                of.extend(before.waiting.remove(at).item);
                times -= 1;
            }
            if times > 0 {
                before.ended_before(news, times);
            }
        }
        if let Some(began) = self.began {
            let (never, got) = before.begins(began);
            gone.extend(never);
            settled.extend(got);
        }
        before.waiting.append(&mut self.waiting);
        before.loose.append(&mut self.loose);
        before.began = self.began.max(before.began);
        before.known.append(&mut self.known);
        before.used.append(&mut self.used);
        before.known.drain(..before.known.len().saturating_sub(MOST));
        *self = before;
        Followed { moved, gone, settled }
    }
}

/// What a line of type `queue-operation` says. What waits there is not always of the person.
pub(super) fn operation(top: &Map<String, Value>, at: Option<Millis>, prompt: impl Fn(&str) -> Option<String>) -> Option<Row> {
    let content = top.get("content").and_then(Value::as_str);
    let text = content.and_then(prompt);
    if content.is_some() && text.is_none() {
        return None;
    }
    Some(Row::Queue(match top.get("operation")?.as_str()? {
        "enqueue" => QueueNews::Waits { text, at },
        "dequeue" => QueueNews::Taken,
        "popAll" => QueueNews::Gone { text },
        // The line of what was taken up stands beside it.
        "remove" => match top.get("reason").and_then(Value::as_str) {
            Some("absorbed_mid_turn") => return None,
            Some(_) => QueueNews::Settled { text: text? },
            None => QueueNews::Gone { text: Some(text?) },
        },
        _ => return None,
    }))
}

/// Whether `origin` says that a plugin sent what the person had it send.
pub(super) fn through_plugin(origin: Option<&Value>) -> bool {
    let is = |origin: &Value| origin.get("kind").and_then(Value::as_str) == Some("plugin") && origin.get("asUser").and_then(Value::as_bool) == Some(true);
    origin.is_some_and(is)
}

/// The message in an `attachment` that the agent took up within its turn: what it
/// says, as text or as blocks. `side`: the transcript is of a subagent, to which the agent
/// speaks as well.
pub(super) fn taken_up(top: &Map<String, Value>, side: bool) -> Option<&Value> {
    let attachment = top.get("attachment").filter(|is| is.get("type").and_then(Value::as_str) == Some("queued_command"))?;
    let text = |key: &str| attachment.get(key).and_then(Value::as_str);
    let from = attachment.get("origin").and_then(|origin| origin.get("kind")).and_then(Value::as_str);
    let is = match from {
        Some("human") | None => attachment.get("isMeta").and_then(Value::as_bool) != Some(true),
        Some("coordinator") => side,
        Some(_) => through_plugin(attachment.get("origin")),
    };
    attachment.get("prompt").filter(|_| is && text("commandMode").is_none_or(|mode| mode == "prompt"))
}

