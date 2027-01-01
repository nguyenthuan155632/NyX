//! The subagents that an agent starts.
//!
//! In the transcript of the agent each is the step of the call that started it,
//! and keeps that step whatever becomes of it: also one that works in the
//! background, ends, is told more and works again. What it says and does is in a
//! file of its own, `<session>/subagents/agent-<id>.jsonl` beside
//! `<session>.jsonl`, and beside that `agent-<id>.meta.json` says which call it is
//! of. Those are for whoever wants to see one: this reads none of them by itself.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::{Outcome, limits};
use crate::Millis;
use crate::info;
use crate::text::one_line;

/// A subagent, as the transcript of the agent that started it tells of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubAgent {
    /// Its own id, which names its files. One that works in the background says it
    /// at once, any other when it is done.
    pub id: Option<String>,
    /// What it was started for, in a few words.
    pub name: String,
    /// As "Explore".
    pub agent_type: Option<String>,
    pub model: Option<String>,
    pub state: SubState,
    /// How many tools it used. `None` when nobody said: while it works, and for one
    /// that was stopped or that worked again.
    pub steps: Option<u32>,
    pub started: Option<Millis>,
    pub ended: Option<Millis>,
    /// When its state was said last.
    pub said: Millis,
    /// It was told more after it had ended. What is said of its steps then is
    /// sometimes of all of them and sometimes not.
    pub resumed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubState {
    Running,
    Done,
    Failed,
}

/// What the result of the call says of the subagent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SubOutcome {
    id: Option<String>,
    agent_type: Option<String>,
    model: Option<String>,
    steps: Option<u32>,
    /// It was only started: it works in the background.
    pub running: bool,
}

/// What was said later of a subagent that works in the background.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SubNews {
    pub agent: String,
    pub at: Millis,
    pub what: SubWhat,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SubWhat {
    /// It was told more, and works again.
    Resumed,
    Ended { failed: bool, result: Option<String>, steps: Option<u32>, report: bool },
}

impl SubAgent {
    pub(crate) fn new(name: &str, agent_type: Option<&str>, model: Option<&str>, at: Option<Millis>) -> Self {
        let model = model.map(|model| match model {
            "opus" => "Opus".into(),
            "sonnet" => "Sonnet".into(),
            "haiku" => "Haiku".into(),
            "fable" => "Fable".into(),
            other => other.to_string(),
        });
        Self {
            id: None,
            name: one_line(name, limits::TITLE),
            agent_type: agent_type.and_then(info::word),
            model: model.as_deref().and_then(info::model),
            state: SubState::Running,
            steps: None,
            started: at,
            ended: None,
            said: at.unwrap_or(0),
            resumed: false,
        }
    }

    /// The result of its call came.
    pub(crate) fn came_out(&mut self, outcome: &Outcome) {
        let known = outcome.agent.clone().unwrap_or_default();
        self.id = known.id.or(self.id.take());
        self.agent_type = known.agent_type.or(self.agent_type.take());
        self.model = known.model.or(self.model.take());
        self.said = outcome.at.unwrap_or(self.said);
        if known.running && !outcome.failed {
            return;
        }
        self.state = if outcome.failed { SubState::Failed } else { SubState::Done };
        (self.steps, self.ended) = (known.steps, outcome.at);
    }

    /// Takes in what was said of it. Whether that is news: the same is said more
    /// than once, and of how it ended also after it works again.
    pub(crate) fn hear(&mut self, news: &SubNews) -> bool {
        if news.at < self.said {
            return false;
        }
        match &news.what {
            SubWhat::Resumed => {
                (self.state, self.steps, self.ended, self.resumed) = (SubState::Running, None, None, true);
            }
            SubWhat::Ended { .. } if self.state != SubState::Running => return false,
            SubWhat::Ended { failed, steps, .. } => {
                self.state = if *failed { SubState::Failed } else { SubState::Done };
                (self.steps, self.ended) = (steps.filter(|_| !self.resumed), Some(news.at));
            }
        }
        self.said = news.at;
        true
    }
}

/// What `beside`, the result of a call as Claude Code keeps it, says of the
/// subagent it is of.
pub(super) fn of_result(beside: &Value) -> Option<SubOutcome> {
    let text = |key: &str| beside.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
    let id = text("agentId").filter(|id| is_id(id))?;
    let status = text("status")?;
    Some(SubOutcome {
        id: Some(id.into()),
        agent_type: text("agentType").and_then(info::word),
        model: text("resolvedModel").and_then(info::model),
        steps: beside.get("totalToolUseCount").and_then(Value::as_u64).map(|steps| steps.min(u32::MAX.into()) as u32),
        running: status == "async_launched",
    })
}

/// The one that a message to it had work again.
pub(super) fn resumed(beside: Option<&Value>, at: Option<Millis>) -> Option<SubNews> {
    let agent = beside?.get("resumedAgentId")?.as_str().filter(|id| is_id(id))?;
    Some(SubNews { agent: agent.into(), at: at?, what: SubWhat::Resumed })
}

/// What stands between `<name>` and the last `</name>` of `text`.
pub(super) fn tag<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let rest = &text[text.find(&format!("<{name}>"))? + name.len() + 2..];
    Some(rest[..rest.rfind(&format!("</{name}>"))?].trim())
}

pub(super) const NOTICE: &str = "<task-notification>";

/// What a line says of a subagent that ended in the background. The same words
/// tell of a command there, whose id is no subagent's: nobody asks for that.
pub(super) fn notice(top: &Map<String, Value>) -> Option<SubNews> {
    let text = said(top)?;
    let time = |key: &str| top.get(key).and_then(|at| at.as_u64().or_else(|| millis(at.as_str()?)));
    // A line that is taken out of the queue again says nothing new.
    let at = match top.get("type")?.as_str()? {
        "queue-operation" => time("timestamp").filter(|_| top.get("operation").and_then(Value::as_str) == Some("enqueue")),
        // It is written once the agent has time for it.
        _ => time("sentAtMs"),
    }?;
    // What it reports may have such words in it too.
    let head = &text[..text.find("<result>").unwrap_or(text.len())];
    let agent = tag(head, "task-id").filter(|id| is_id(id))?.to_string();
    let (failed, result) = match tag(head, "status")? {
        "completed" => (false, None),
        "killed" | "stopped" => (true, Some("stopped".to_string())),
        "failed" => (true, Some("failed".to_string())),
        _ => return None,
    };
    let steps = text.rfind("<usage>").and_then(|usage| tag(&text[usage..], "tool_uses")).and_then(|steps| steps.parse().ok());
    Some(SubNews { agent, at, what: SubWhat::Ended { failed, result, steps, report: report(text).is_some() } })
}

/// The words of such a line.
fn said(top: &Map<String, Value>) -> Option<&str> {
    let text = match top.get("content") {
        Some(content) => content.as_str(),
        None => top.get("message")?.get("content")?.as_str(),
    };
    text.map(str::trim_start).filter(|text| text.starts_with(NOTICE))
}

pub(super) fn report(notice: &str) -> Option<&str> {
    tag(notice, "result").filter(|report| !report.is_empty())
}

/// What the subagent said in the end, from the line that tells of its end.
pub(super) fn report_in(top: &Map<String, Value>) -> Option<&str> {
    report(said(top)?)
}

/// Whether `id` can name the files of a subagent.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Where the subagents of the session with this transcript have their files.
pub fn subagents_folder(transcript: &Path) -> PathBuf {
    transcript.with_extension("").join("subagents")
}

/// The transcript of the subagent `id`. `None` when that is no such id.
pub fn subagent_transcript(folder: &Path, id: &str) -> Option<PathBuf> {
    is_id(id).then(|| folder.join(format!("agent-{id}.jsonl")))
}

/// The file that says what the subagent `id` is of.
pub fn subagent_meta(folder: &Path, id: &str) -> Option<PathBuf> {
    is_id(id).then(|| folder.join(format!("agent-{id}.meta.json")))
}

/// The subagent that a file is named after which says what one is of.
pub fn of_meta_name(name: &str) -> Option<&str> {
    name.strip_prefix("agent-")?.strip_suffix(".meta.json").filter(|id| is_id(id))
}

/// What stands beside the transcript of a subagent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubMeta {
    /// The call that started it, which is the id of its step.
    pub item: Option<String>,
    pub name: Option<String>,
    pub agent_type: Option<String>,
    pub model: Option<String>,
    /// It ended, and was not told more since.
    pub finished: bool,
}

impl SubMeta {
    pub fn parse(json: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(json).ok()?;
        let top = value.as_object()?;
        let text = |key: &str| top.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
        Some(Self {
            item: text("toolUseId").map(String::from),
            name: text("description").or(text("name")).map(|name| one_line(name, limits::TITLE)),
            agent_type: text("agentType").and_then(info::word),
            model: text("model").and_then(info::model),
            finished: top.get("finished").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// How many tools are used in a line of the transcript of a subagent.
pub fn steps_in(line: &str) -> u32 {
    // Most lines are long and none of these.
    if !line.contains("\"tool_use\"") || !line.contains("\"assistant\"") {
        return 0;
    }
    let Ok(top) = serde_json::from_str::<Value>(line) else { return 0 };
    if top.get("type").and_then(Value::as_str) != Some("assistant") {
        return 0;
    }
    let blocks = top.get("message").and_then(|message| message.get("content")).and_then(Value::as_array);
    blocks.into_iter().flatten().filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_use")).count() as u32
}

/// The milliseconds since 1970 of a time as `2026-12-27T19:11:03.520Z`.
pub(crate) fn millis(time: &str) -> Option<Millis> {
    let (date, clock) = time.strip_suffix('Z')?.split_once('T')?;
    let mut date = date.splitn(3, '-').map(|part| part.parse::<u64>().ok());
    let (year, month, day) = (date.next()??, date.next()??, date.next()??);
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, "0"));
    let mut clock = clock.splitn(3, ':').map(|part| part.parse::<u64>().ok());
    let (hour, minute, second) = (clock.next()??, clock.next()??, clock.next()??);
    if !(1970..10_000).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    // Counted from a March, so that the day of a leap year is the last.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day - 1;
    let part = |digit: usize| fraction.as_bytes().get(digit).filter(|b| b.is_ascii_digit()).map_or(0, |b| u64::from(b - b'0'));
    let since = (days - 719_468) * 86_400 + hour * 3600 + minute * 60 + second;
    Some(since * 1000 + part(0) * 100 + part(1) * 10 + part(2))
}

/// What the agent or the person said to a subagent after its first prompt: `text`
/// without the words that Claude Code puts around it.
pub(super) fn told_more<'a>(top: &Map<String, Value>, text: &'a str) -> Option<&'a str> {
    const AFTER: [&str; 2] = ["\n\nAddress this before", "\n\nThis is how Claude Code"];
    let from = top.get("origin").and_then(|origin| origin.get("kind")).and_then(Value::as_str);
    from.filter(|from| ["coordinator", "human"].contains(from))?;
    let (_, said) = text.split_once("while you were working:\n")?;
    let end = AFTER.iter().filter_map(|after| said.rfind(after)).min().unwrap_or(said.len());
    Some(said[..end].trim())
}

#[cfg(test)]
mod tests;
