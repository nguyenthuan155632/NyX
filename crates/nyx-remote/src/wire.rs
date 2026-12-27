//! The messages of version 1, each a JSON object whose `t` says what it is.
//!
//! A phone sends a [`Request`] with an `id` beside it and gets exactly one
//! [`Reply`] with that id. What the Mac sends on its own ([`FromMac`]) has no
//! id. A request that the Mac does not know gets a reply too, one with an
//! error, and a phone passes over what it does not know: neither ends the
//! connection, so a newer phone and an older Mac get along.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::delta::News;
use crate::id::{DeviceId, Key};
use crate::key::TermKey;
use crate::model::Workspace;
use crate::term::TermStatus;

/// What a phone asks. A new one is a variant here and an arm in `answer` of
/// `server/dispatch.rs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Request {
    /// Who calls. The first request of every connection, which
    /// [`Session::connect`](crate::Session::connect) sends by itself. The
    /// reply has a [`Welcome`].
    Hello { app: String, proto: u8 },
    /// Keeps the connection open. The session sends it by itself.
    Ping,
    /// Send the workspace now and whenever it changes.
    Watch,
    /// Open a tab in the window with this id.
    NewTab { window: u64 },
    /// Type `text` into the pane of an agent that waits, and press Return.
    Answer { pane: u64, text: String },
    /// Unpair this phone. The Mac replies and closes the connection.
    Forget,
    /// Send the screen of this pane now and whenever it changes. The reply has
    /// a [`TermScreen`](crate::TermScreen).
    TermOpen { pane: u64 },
    /// Send it no more.
    TermClose { pane: u64 },
    /// The up to `count` lines just above line number `before`. The reply has
    /// a [`TermHistory`](crate::TermHistory).
    TermHistory { pane: u64, before: u64, count: u32 },
    /// Text as it was typed.
    TermType { pane: u64, text: String },
    /// Press a key.
    TermKey {
        pane: u64,
        key: TermKey,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        alt: bool,
        #[serde(default)]
        shift: bool,
    },
    /// Text from elsewhere, which the program in the pane may take as one
    /// piece.
    TermPaste { pane: u64, text: String },
    /// Give the terminal of this pane another size.
    TermResize { pane: u64, cols: u32, rows: u32 },
    /// Open a pane to the right of this one, or below it.
    PaneSplit { pane: u64, right: bool },
    /// Close this pane. Without `force`, not when something runs in it. The
    /// reply has a [`CloseAnswer`](crate::CloseAnswer).
    PaneClose { pane: u64, force: bool },
    /// Any request that this version does not have.
    #[serde(other)]
    Unknown,
}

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
}

/// A request as it is sent.
#[derive(Serialize)]
pub(crate) struct Call<'a> {
    pub id: u64,
    #[serde(flatten)]
    pub request: &'a Request,
}

/// Everything the Mac sends in a session.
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
    let name = value.get("t")?.as_str()?.to_owned();
    let request = match Request::deserialize(value) {
        Ok(Request::Unknown) => Err(format!("this NyX does not know the request {name:?}")),
        Ok(request) => Ok(request),
        Err(error) => Err(format!("the request {name:?} is not as it should be: {error}")),
    };
    Some((id, request))
}
