//! The messages of version 1, each a JSON object whose `t` says what it is.
//!
//! A phone sends a [`Request`](crate::Request) with an `id` beside it and gets exactly one
//! [`Reply`] with that id. What the Mac sends on its own ([`FromMac`]) has no
//! id. A request that the Mac does not know gets a reply too, one with an
//! error, and a phone passes over what it does not know: neither ends the
//! connection, so a newer phone and an older Mac get along.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent_news::AgentNews;
use crate::clip;
use crate::delta::News;
use crate::findings::{AgentTarget, Review};
use crate::git::{GitStatus, Repo};
use crate::id::{DeviceId, Key};
use crate::limits::MAX_LINE;
use crate::loaded::Loaded;
use crate::look::{LookTarget, Shot};
use crate::model::Workspace;
use crate::note::PhoneNote;
use crate::request::Request;
use crate::term::TermStatus;
use crate::upload_limits::UploadLimits;

/// What came of a request: `result` when it is `ok`, if there is anything to
/// say, and else `error`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Reply {
    /// The result, `null` when there is none, or why it was not done.
    pub fn outcome(self) -> Result<Value, String> {
        if self.ok { Ok(self.result.unwrap_or_default()) } else { Err(self.error.unwrap_or_else(|| "NyX did not say why".into())) }
    }
}

impl From<Result<Value, String>> for Reply {
    fn from(outcome: Result<Value, String>) -> Self {
        match outcome {
            Ok(result) => Self { ok: true, result: Some(result).filter(|r| !r.is_null()), error: None },
            Err(error) => Self { ok: false, result: None, error: Some(error) },
        }
    }
}

/// The result of `hello`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    /// The name of the Mac.
    pub mac: String,
    /// The version of NyX there.
    pub nyx: String,
    /// The version of the protocol.
    pub proto: u8,
    /// What this NyX does beyond the first of its kind, such as
    /// [`feature::TERM`]. One that says nothing of it has none, and one that a
    /// phone does not know is passed over.
    #[serde(default)]
    pub features: Vec<String>,
    /// How much of what a phone uploads this NyX takes. One without says nothing
    /// of it, and takes pictures of at most 12 MiB if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<UploadLimits>,
    /// Another one each time that NyX starts, and the same until it quits, also
    /// when its remote was off in between. The numbers of windows, tabs and panes
    /// are those of one run: under another one they are not the same panes. A NyX
    /// from before there was one says none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}

impl Welcome {
    /// Whether this NyX has `feature`, one of those in [`feature`].
    pub fn has(&self, feature: &str) -> bool {
        self.features.iter().any(|has| has == feature)
    }
}

/// The names of what a NyX may have or not. A family of requests that comes
/// later gets one here, and the version of the protocol stays.
pub mod feature {
    /// The terminals: every request that begins with `term_` or `pane_`.
    pub const TERM: &str = "term";
    /// The pictures in them: `pictures` of a screen and of the history, and
    /// `term_picture`.
    pub const TERM_PICTURES: &str = "term_pictures";
    /// The conversations of the agents: every request that begins with
    /// `agent_`.
    pub const AGENT: &str = "agent";
    /// Starting another agent like one that is there: `agent_like`.
    pub const AGENT_LIKE: &str = "agent_like";
    /// Opening a tab with a program in it: `session_options` and `new_session`.
    pub const NEW_SESSION: &str = "new_session";
    /// The folders whose projects are offered there: `workspaces`, `workspace_add` and
    /// `workspace_remove`.
    pub const WORKSPACES: &str = "workspaces";
    /// How much of their limits the agents have used: `usage`.
    pub const USAGE: &str = "usage";
    /// What can be done with a tab: `rename_tab` and `close_tab`, and the `named` of a tab.
    pub const TAB_MENU: &str = "tab_menu";
    /// What the agent thinks and what its terminal says beside the conversation: the
    /// items `thought` and `notice`. Only a phone that has this in the `knows` of
    /// its `hello` is sent any.
    pub const AGENT_NOTES: &str = "agent_notes";
    /// The repositories: every request that begins with `git_`.
    pub const GIT: &str = "git";
    /// Discarding changes there: `git_discard` and `git_undo_discard`, and the
    /// `discard` of a file of a status.
    pub const GIT_DISCARD: &str = "git_discard";
    /// The reviews: every request that begins with `findings_`.
    pub const FINDINGS: &str = "findings";
    /// Pictures of the Mac: every request that begins with `look_` or `note`.
    pub const LOOK: &str = "look";
    /// Pictures from a phone, and what other files there are: every request that begins with `upload_`,
    /// `term_paste_file`, and the `files` of `agent_reply`.
    pub const UPLOAD: &str = "upload";
    /// The Councils, where agents decide something together: every request that
    /// begins with `council_`. Only a phone that has this in the `knows` of its
    /// `hello` is told anything of them.
    pub const COUNCIL: &str = "council";
    /// Any other file from a phone too: `upload_begin` with the kind `file`.
    pub const UPLOAD_FILES: &str = "upload_files";
}

/// A request as it is sent.
#[derive(Serialize)]
pub(crate) struct Call<'a> {
    pub id: u64,
    #[serde(flatten)]
    pub request: &'a Request,
}

/// Everything the Mac sends in a session.
// Each is made once and read once: none of them is kept in a list.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub(crate) enum FromMac {
    Reply(Numbered),
    Workspace { workspace: Workspace },
    /// The newest screen of a pane that is open, or what changed on it.
    Term {
        pane: u64,
        #[serde(flatten)]
        news: News,
    },
    /// A pane that was open is not any more.
    TermStatus { pane: u64, status: TermStatus },
    /// What changed in the conversation of a pane that is open.
    Agent {
        pane: u64,
        #[serde(flatten)]
        news: AgentNews,
    },
    /// The same for a subagent, which the step `item` started.
    AgentSub {
        pane: u64,
        item: String,
        #[serde(flatten)]
        news: AgentNews,
    },
    /// The repositories, for who watches them.
    GitRepos { repos: Vec<Repo> },
    /// The status of a repository that is watched.
    GitStatus { repo: String, status: Loaded<GitStatus> },
    /// The reviews, and who can take a request, for who watches them.
    Findings { reviews: Loaded<Vec<Review>>, agents: Vec<AgentTarget> },
    /// The Councils, for who watches the list of them.
    Councils { councils: Loaded<Vec<Value>> },
    /// One of them, for who watches it.
    Council {
        council: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        view: Loaded<Value>,
    },
    /// What a phone looks at, for who watches it.
    Look { target: LookTarget, shot: Shot },
    /// No picture of it can be taken now, and why.
    LookFailed { target: LookTarget, error: String },
    /// Something on the Mac has something to show, for who watches the notes.
    Note { note: PhoneNote },
    #[serde(other)]
    Unknown,
}

/// A reply, and the request it is to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Numbered {
    pub id: u64,
    #[serde(flatten)]
    pub reply: Reply,
}

/// What a phone says of itself as it is paired.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub(crate) enum Introduction {
    Pair { name: String },
}

/// What the Mac answers to that.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub(crate) enum Admission {
    Paired { device: DeviceId, key: Key, mac: String },
    Refused { error: String },
}

/// `message` as it is sent.
pub(crate) fn bytes(message: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(message).expect("a message is only strings, numbers and lists")
}

/// The id of a request and what it asks, or why that cannot be told. `None`
/// when it is no request at all: there is nobody to reply to.
pub(crate) fn read_call(bytes: &[u8]) -> Option<(u64, Result<Request, String>)> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let id = value.get("id")?.as_u64()?;
    // They come back in a reply, and may be as long as a message.
    let short = |mut text: String| {
        clip::text(&mut text, MAX_LINE);
        text
    };
    let name = short(value.get("t")?.as_str()?.to_owned());
    let request = match Request::deserialize(value) {
        Ok(Request::Unknown) => Err(format!("this NyX does not know the request {name:?}")),
        Ok(request) => Ok(request),
        Err(error) => Err(format!("the request {name:?} is not as it should be: {}", short(error.to_string()))),
    };
    Some((id, request))
}
