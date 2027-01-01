//! What the terminal of Claude Code says beside the conversation: that the person
//! stopped it, that the conversation was summed up, how long it worked, what came of a
//! task in the background, and what another agent says to it.
//!
//! Some of these are lines of type `system`, each with a `subtype`. The others are `user`
//! lines that no person wrote. One that came while the agent worked is an `attachment`
//! instead, as [what the person says then](super::queue) is, and never both.

use serde_json::{Map, Value};

use super::subagent::{NOTICE, report, tag};
use super::{Row, attached, limits};
use crate::text::{capped, one_line};

/// Something that neither the person nor the agent said in the conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub id: String,
    pub kind: NoticeKind,
    /// On one line.
    pub title: Option<String>,
    /// More of it, as Markdown. It can be long.
    pub text: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    /// The person stopped the agent.
    Interrupted,
    /// The conversation was summed up, and the agent goes on from the summary.
    Compacted,
    /// That summary.
    Summary,
    /// What was done so far, for a person who was away.
    Recap,
    /// Something else that Claude Code says.
    Info,
    /// What came of something in the background.
    Task,
    /// What another agent says to this one.
    Agent,
    /// A turn is over, and how long it took.
    Worked,
    /// A prompt is given again at its time.
    Scheduled,
    /// The turn could not go on, such as at a limit, in the words that stand in the place of
    /// an answer.
    Error,
}

impl Notice {
    /// `None` when it says nothing.
    pub(super) fn new(id: &str, kind: NoticeKind, title: Option<&str>, text: Option<&str>) -> Option<Self> {
        let title = title.map(|title| one_line(title, limits::NOTICE_TITLE)).filter(|title| !title.is_empty());
        let text = text.map(str::trim).filter(|text| !text.is_empty()).map(|text| capped(text, limits::TEXT));
        (title.is_some() || text.is_some()).then(|| Self { id: id.into(), kind, title, text })
    }

    /// One that says `text`: as its title, and as a whole when that has no room for it.
    pub(super) fn saying(id: &str, kind: NoticeKind, text: &str) -> Option<Self> {
        let text = text.trim();
        let first = text.lines().next().unwrap_or_default();
        let whole = first.len() < text.len() || first.chars().count() > limits::NOTICE_TITLE;
        Self::new(id, kind, Some(first), whole.then_some(text))
    }

    /// How long a turn took. Nothing for one of less than a second.
    pub(super) fn worked(id: &str, millis: u64) -> Option<Self> {
        let seconds = millis / 1000;
        let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        let time = match (h, m) {
            (0, 0) => format!("{s}s"),
            (0, _) => format!("{m}m {s}s"),
            _ => format!("{h}h {m}m {s}s"),
        };
        Self::new(id, NoticeKind::Worked, Some(&*format!("Worked for {time}")), None).filter(|_| seconds > 0)
    }

    pub(super) fn compacted(id: &str) -> Option<Self> {
        Self::new(id, NoticeKind::Compacted, Some("Conversation compacted"), None)
    }

    pub(super) fn interrupted(id: &str) -> Option<Self> {
        Self::new(id, NoticeKind::Interrupted, Some("Request interrupted by user"), None)
    }
}

/// A title of these three, of which `middle` is the one that gives way when it is too long:
/// what came of something stands at the end.
pub(super) fn around(start: &str, middle: &str, end: &str) -> String {
    let room = limits::NOTICE_TITLE.saturating_sub(start.chars().count() + end.chars().count());
    format!("{start}{}{end}", one_line(middle, room))
}

fn rows(notices: impl IntoIterator<Item = Notice>) -> Vec<Row> {
    notices.into_iter().map(Row::Notice).collect()
}

/// Whether `line` can be one of type `system` or an attachment that anything is read of.
/// Most of the first tell of hooks, and are long.
pub(super) fn may_be(line: &str) -> bool {
    attached::may_be(line) || line.contains("\"type\":\"system\"") && !line.contains("\"stop_hook_summary\"")
}

/// What a line of type `system` says, but for [commands](super::local).
pub(super) fn of_system(id: &str, top: &Map<String, Value>) -> Vec<Row> {
    let text = |key: &str| top.get(key).and_then(Value::as_str);
    let said = text("content").unwrap_or_default();
    rows(match text("subtype").unwrap_or_default() {
        "compact_boundary" => Notice::compacted(id),
        "away_summary" => Notice::new(id, NoticeKind::Recap, None, Some(said)),
        // The terminal keeps these to itself: a plugin writes down what it knows.
        "informational" if text("level") == Some("info") => None,
        // The second says that another model goes on, and why.
        "informational" | "model_refusal_fallback" => Notice::saying(id, NoticeKind::Info, said),
        "agents_killed" => Notice::new(id, NoticeKind::Info, Some("Background agents stopped"), None),
        "scheduled_task_fire" => Notice::saying(id, NoticeKind::Scheduled, said),
        "turn_duration" => top.get("durationMs").and_then(Value::as_u64).and_then(|millis| Notice::worked(id, millis)),
        _ => None,
    })
}

/// The summary that the agent goes on from. What Claude Code reminds the agent of in it
/// is not for the person: the terminal does not show it either.
pub(super) fn of_summary(id: &str, text: &str) -> Vec<Row> {
    rows(Notice::new(id, NoticeKind::Summary, None, Some(&without_reminders(text))))
}

/// `text` without the reminders that stand on lines of their own, and the empty lines after
/// them. One that the text only speaks of is a part of it.
fn without_reminders(text: &str) -> String {
    const START: &str = "<system-reminder>";
    const END: &str = "</system-reminder>";
    let starts: Vec<usize> = begin_lines(text, START).collect();
    let (mut kept, mut from) = (String::new(), 0);
    for (i, &start) in starts.iter().enumerate() {
        // The end after the next start is the end of that one.
        let next = starts.get(i + 1).copied().unwrap_or(text.len());
        let Some(end) = text[start..next].find(END).map(|at| start + at + END.len()) else { continue };
        let rest = &text[end..];
        if rest.lines().next().is_some_and(|line| !line.trim().is_empty()) {
            continue;
        }
        kept += &text[from..start];
        from = end + rest.split_inclusive('\n').take_while(|line| line.trim().is_empty()).map(str::len).sum::<usize>();
    }
    kept + &text[from..]
}

/// Where `tag` begins a line of `text`.
fn begin_lines<'a>(text: &'a str, tag: &'a str) -> impl Iterator<Item = usize> + 'a {
    text.match_indices(tag).map(|(at, _)| at).filter(move |&at| at == 0 || text[..at].ends_with('\n'))
}

/// Whether the words of a `user` line are that the person stopped the agent.
pub(super) fn interrupted(id: &str, text: &str) -> Option<Row> {
    let inside = text.trim().strip_prefix('[')?.strip_suffix(']')?;
    let is = inside == "Request interrupted by user" || inside == "Request interrupted by user for tool use";
    Notice::new(id, NoticeKind::Interrupted, Some(inside), None).filter(|_| is).map(Row::Notice)
}

/// Who wrote a `user` line or an attachment, as its `origin` says it.
fn from(origin: Option<&Value>) -> Option<&str> {
    origin?.get("kind")?.as_str()
}

/// What a `user` line with the words `text` says that no person wrote.
pub(super) fn of_user(id: &str, top: &Map<String, Value>, text: &str) -> Vec<Row> {
    let origin = top.get("origin");
    match from(origin) {
        Some("peer") => of_peer(id, origin, text),
        Some("task-notification") => of_tasks(id, text),
        _ if text.trim_start().starts_with(NOTICE) => of_tasks(id, text),
        _ => interrupted(id, text).into_iter().collect(),
    }
}

/// The same for what came while the agent worked, in an `attachment`, and what the
/// terminal says of [the other ones](attached).
pub(super) fn of_attachment(id: &str, top: &Map<String, Value>) -> Vec<Row> {
    let Some(attachment) = top.get("attachment").and_then(Value::as_object) else { return Vec::new() };
    if attachment.get("type").and_then(Value::as_str) != Some("queued_command") {
        return rows(attached::notice(id, attachment));
    }
    let Some(text) = attachment.get("prompt").and_then(Value::as_str) else { return Vec::new() };
    let origin = attachment.get("origin");
    match from(origin) {
        Some("peer") => of_peer(id, origin, text),
        _ if attachment.get("commandMode").and_then(Value::as_str) == Some("task-notification") => of_tasks(id, text),
        _ => Vec::new(),
    }
}

/// What another agent said. `origin` has its words as it said them, and those of a report
/// without what Claude Code puts before them; `text` has all of that around them.
fn of_peer(id: &str, origin: Option<&Value>, text: &str) -> Vec<Row> {
    let field = |key: &str| origin?.get(key)?.as_str().map(str::trim).filter(|text| !text.is_empty());
    let inside = || text.split_once("<agent-message")?.1.split_once('>')?.1.rsplit_once("</agent-message>").map(|(said, _)| said);
    let said = field("handbackReportText").or(field("body")).or_else(inside).unwrap_or(text);
    let name = field("name").or(field("from")).unwrap_or("Another agent");
    rows(Notice::new(id, NoticeKind::Agent, Some(name), Some(said)))
}

/// What came of each of the tasks that `text` tells of. To a subagent several are told at
/// once, with words around them.
fn of_tasks(id: &str, text: &str) -> Vec<Row> {
    let text = text.trim();
    if text.starts_with(NOTICE) {
        return rows(of_task(id, text));
    }
    let tasks = tasks_in(text).into_iter().filter_map(|task| of_task(id, task)).enumerate();
    rows(tasks.map(|(i, task)| if i == 0 { task } else { Notice { id: format!("{id}#{i}"), ..task } }))
}

/// Each of them: the first one after the words before it, and every other one after the end
/// of another. What one reports may have such a tag in it too.
fn tasks_in(text: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = Vec::new();
    for at in begin_lines(text, NOTICE) {
        let follows = |last: &usize| {
            let before = &text[*last..at];
            before.trim_end().ends_with("</task-notification>") && before.rfind("<result>") <= before.rfind("</result>")
        };
        if starts.last().is_none_or(follows) {
            starts.push(at);
        }
    }
    let ends = starts.iter().skip(1).copied().chain([text.len()]);
    starts.iter().zip(ends).map(|(&start, end)| &text[start..end]).collect()
}

fn of_task(id: &str, task: &str) -> Option<Notice> {
    // What it reports may have such words in it too.
    let head = &task[..task.find("<result>").unwrap_or(task.len())];
    let summary = tag(head, "summary").filter(|summary| !summary.is_empty())?;
    let said = report(task).or_else(|| tag(head, "event"));
    let line = one_line(summary, usize::MAX);
    if line.chars().count() <= limits::NOTICE_TITLE {
        return Notice::new(id, NoticeKind::Task, Some(&line), said);
    }
    // What was done is in quotes, most often a command, and how it went is after that.
    let quoted = line.find('"').zip(line.rfind('"')).filter(|(start, end)| start < end);
    let title = quoted.map(|(start, end)| around(&line[..=start], &line[start + 1..end], &line[end..]));
    let whole = [Some(summary), said].into_iter().flatten().collect::<Vec<_>>().join("\n\n");
    Notice::new(id, NoticeKind::Task, Some(title.as_deref().unwrap_or(&line)), Some(&whole))
}
