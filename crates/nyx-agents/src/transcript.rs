//! The transcript an agent writes of its session, read as a conversation: what
//! the person asked, what the agent said, and the steps it took.
//!
//! A transcript is a file of JSON lines that grows, and can be tens of
//! megabytes of which a small part is conversation. A [`Tail`] follows it by
//! its place in the file and never reads it whole; a [`Conversation`] turns the
//! lines into [`Item`]s and keeps of each step where its result is, not the
//! result: the diff or the output is read again when it is asked for
//! ([`Conversation::detail`]).
//!
//! What the agent thinks, and what its terminal says beside the conversation, are
//! items of their own ([`Item::Thought`], [`Item::Notice`]), so that whoever does not
//! want them can pass over them ([`Item::is_note`]).
//!
//! What no person is shown is left out: the lines the agent writes for itself, what a
//! subagent does (it has a transcript of its own, which
//! [`Conversation::of_subagent`] reads), and the whole of a file that was changed. Of
//! a picture only its place is kept too, and its bytes are read when they are asked
//! for ([`Conversation::picture`]). Every text is cut to a length ([`limits`]) and
//! says so where it was.

use std::path::{Path, PathBuf};

use crate::Millis;
use crate::info::Info;
use subagent::{SubNews, SubOutcome};

mod attached;
mod base64;
mod claude;
mod codex;
mod conversation;
mod file_url;
pub mod limits;
mod local;
mod notice;
mod pasted;
mod picture;
mod queue;
mod refusal;
mod result;
mod subagent;
mod tail;

pub use conversation::{Conversation, Joined, Update};
pub use notice::{Notice, NoticeKind};
pub use picture::{Picture, PictureBytes, PicturePlace, PictureSource, read_picture};
pub use queue::Sent;
pub use subagent::{SubAgent, SubMeta, SubState, of_meta_name, steps_in, subagent_meta, subagent_transcript, subagents_folder};
pub use tail::{Backward, Batch, Line, Tail, read_at};

/// One piece of a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// What the person asked, with the pictures put into it. The text is empty
    /// when there are only those. `queued`: the agent works and has not read it yet.
    Prompt { id: String, text: String, pictures: Vec<Picture>, queued: bool },
    /// What the agent said, as Markdown.
    Message { id: String, markdown: String },
    /// What the agent thought, as Markdown, and for how long. Most often the
    /// transcript has only that it did.
    Thought { id: String, text: Option<String>, seconds: Option<u32> },
    /// What the terminal says that neither of them said.
    Notice(Notice),
    Step(Step),
}

impl Item {
    pub fn id(&self) -> &str {
        match self {
            Item::Prompt { id, .. } | Item::Message { id, .. } | Item::Thought { id, .. } => id,
            Item::Notice(notice) => &notice.id,
            Item::Step(step) => &step.id,
        }
    }

    /// Whether it stands beside the conversation: a thought or a notice. The other items
    /// are the same whether these are there or not.
    pub fn is_note(&self) -> bool {
        match self {
            Item::Thought { .. } => true,
            // It is in the place of an answer: nobody is to miss it.
            Item::Notice(notice) => notice.kind != NoticeKind::Error,
            _ => false,
        }
    }

    pub fn pictures(&self) -> &[Picture] {
        match self {
            Item::Prompt { pictures, .. } | Item::Step(Step { pictures, .. }) => pictures,
            Item::Message { .. } | Item::Thought { .. } | Item::Notice(_) => &[],
        }
    }
}

/// Something the agent did with a tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The id of the tool call; of several files read in a row, that of the
    /// first. It stays the same when the result comes.
    pub id: String,
    pub kind: StepKind,
    /// As "Read 3 files", "Edited timeout.ts", "Ran pnpm test auth". While it is
    /// pending "Run pnpm test auth", and "Denied pnpm test auth" when it was not
    /// let run.
    pub title: String,
    /// What the agent said of it, or the files that were read.
    pub note: Option<String>,
    /// Lines added and removed by an edit.
    pub added: Option<u32>,
    pub removed: Option<u32>,
    /// How it came out, where that can be read off: `exit 1`, `25 passed`.
    pub result: Option<String>,
    pub failed: bool,
    /// Its result is not there yet: it runs, or waits for the person.
    pub pending: bool,
    /// The last lines of what it printed.
    pub excerpt: Option<String>,
    /// Where its diff or output is in the transcript, when it has one.
    pub detail_ref: Option<DetailRef>,
    /// The pictures it read, or that its tool gave back.
    pub pictures: Vec<Picture>,
    /// The subagent it started, for one of kind [`StepKind::Agent`].
    pub agent: Option<Box<SubAgent>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    Read,
    Edit,
    Run,
    Search,
    /// It started a subagent.
    Agent,
    Other,
}

/// A line of the transcript, by its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DetailRef {
    pub offset: u64,
    /// Its bytes, without the new line.
    pub len: u64,
}

/// What a step did, in full as far as it is kept ([`limits`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepDetail {
    /// The lines of a diff, each with ` `, `+` or `-` in front, and `@@` lines
    /// between its parts.
    Diff(Vec<String>),
    Output(String),
}

/// Where Claude Code writes the transcript of session `session_id` that works
/// in `cwd`: in `projects` of its directory `config` (`~/.claude`), in a folder
/// named after `cwd` with every character that is no letter or digit turned
/// into `-`. `None` for a name over 200 characters, which Claude Code cuts and
/// ends with a hash. A hook says the path itself, and that is the one to use;
/// this is for when no hook spoke.
#[cfg(unix)]
pub fn claude_transcript(config: &Path, cwd: &Path, session_id: &str) -> Option<PathBuf> {
    let name: String = cwd.to_str()?.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let plain = !session_id.is_empty() && session_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    (name.len() <= 200 && plain).then(|| config.join("projects").join(name).join(format!("{session_id}.jsonl")))
}

/// What a line of a transcript says, before it is put in its place. The places
/// of its pictures count from the start of the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    /// What it runs with from here on.
    Runs(Info),
    Prompt { id: String, text: String, pictures: Vec<Picture>, from: queue::From, at: Option<Millis> },
    /// What the person said meanwhile waits, or does not any more.
    Queue(queue::QueueNews),
    Message { id: String, markdown: String },
    Thought { id: String, text: Option<String>, seconds: Option<u32> },
    Notice(Notice),
    /// A tool is called: a step that is pending. `file` is what it reads.
    /// `screen` when the pictures it gives back are of a screen or a page.
    Call { step: Step, file: Option<String>, screen: bool },
    /// How the call with this id came out.
    Outcome { id: String, outcome: Outcome },
    /// What became of a subagent that was started before.
    Subagent(SubNews),
    /// A step that is whole in one line.
    Done { step: Step, file: Option<String>, detail: bool },
}

/// How a tool call came out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub failed: bool,
    /// It was not let run.
    pub refused: bool,
    pub result: Option<String>,
    pub excerpt: Option<String>,
    pub added: Option<u32>,
    pub removed: Option<u32>,
    /// A title that says more than the one of the call, as "Created notes.md".
    pub title: Option<String>,
    /// Its line has a diff or an output to show.
    pub detail: bool,
    pub pictures: Vec<Picture>,
    /// When it came.
    pub at: Option<Millis>,
    /// What it says of the subagent that the call started.
    pub agent: Option<SubOutcome>,
}

/// A step of `kind` that is pending.
pub(crate) fn step(id: &str, kind: StepKind, title: String) -> Step {
    Step { id: id.to_string(), kind, title: crate::text::one_line(&title, limits::TITLE), note: None, added: None, removed: None, result: None, failed: false, pending: true, excerpt: None, detail_ref: None, pictures: Vec::new(), agent: None }
}

#[cfg(test)]
mod attached_tests;
#[cfg(test)]
mod notice_tests;
#[cfg(test)]
mod picture_tests;
#[cfg(test)]
mod queue_tests;
#[cfg(test)]
mod tests;
