//! Everything a phone can ask.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::git::GitRefusal;
use crate::key::TermKey;
use crate::base64;
use crate::look::{LookKey, LookNav, LookTarget};
use crate::tabs::NewSession;
use crate::upload::UploadKind;

/// What a phone asks. A new one is a variant here and an arm in `answer` of
/// `server/dispatch.rs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Request {
    /// Who calls. The first request of every connection, which
    /// [`Session::connect`](crate::Session::connect) sends by itself. The
    /// reply has a [`Welcome`](crate::Welcome).
    Hello {
        app: String,
        proto: u8,
        /// The [features](crate::feature) of which the phone understands what the Mac
        /// sends unasked. What it does not name here it is not sent.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        knows: Vec<String>,
    },
    /// Keeps the connection open. The session sends it by itself.
    Ping,
    /// Send the workspace now and whenever it changes.
    Watch,
    /// Open a tab in the window with this id.
    NewTab { window: u64 },
    /// What a [`NewSession`](crate::NewSession) can be made of. The reply has
    /// [`SessionOptions`](crate::SessionOptions).
    SessionOptions,
    /// Open a tab with this in it. The reply has an
    /// [`AgentStarted`](crate::AgentStarted), once the tab is open.
    NewSession(NewSession),
    /// The folders whose projects are among those options. This and the next two have
    /// [`Workspaces`](crate::Workspaces) in the reply.
    Workspaces,
    /// Add one. The only request with a path that a person typed; what the host asks of
    /// it is in `docs/remote.md`.
    WorkspaceAdd { path: String },
    /// Take out the one with this id, which a phone added.
    WorkspaceRemove { workspace: String },
    /// How much of their limits the agents of the person have used. With `fresh` the person
    /// asked to see it anew. The reply has a [`Usage`](crate::Usage).
    Usage {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        fresh: bool,
    },
    /// Give the tab with this id a name; an empty one takes it away again.
    RenameTab { tab: u64, name: String },
    /// Close this tab with all its panes. Without `force`, not when something runs in
    /// one. The reply has a [`TabCloseAnswer`](crate::TabCloseAnswer), as a
    /// [`Closing`](crate::Closing). `listed` is what such a reply had: with it `force` is
    /// only for what was listed there.
    CloseTab {
        tab: u64,
        force: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        listed: Option<String>,
    },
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
    /// The picture with the id `picture` in this terminal, with a longest side of
    /// `max` pixels. The reply has a [`Picture`](crate::Picture).
    TermPicture { pane: u64, picture: String, max: u32 },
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
    /// Paste the path of a file that this phone uploaded, without Return.
    TermPasteFile { pane: u64, file: String },
    /// Give the terminal of this pane another size.
    TermResize { pane: u64, cols: u32, rows: u32 },
    /// Open a pane to the right of this one, or below it.
    PaneSplit { pane: u64, right: bool },
    /// Close this pane. Without `force`, not when something runs in it. The
    /// reply has a [`CloseAnswer`](crate::CloseAnswer), and `listed` is as for a tab.
    PaneClose {
        pane: u64,
        force: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        listed: Option<String>,
    },
    /// Send the conversation of the agent in this pane now and whenever it
    /// changes. The reply has an [`AgentView`](crate::AgentView).
    AgentOpen { pane: u64 },
    /// Send it no more.
    AgentClose { pane: u64 },
    /// The up to `count` items just before the one with the id `before`. The
    /// reply has an [`AgentPage`](crate::AgentPage). This and the two after it are
    /// of the conversation of a subagent with `sub`, the step that started it.
    AgentOlder {
        pane: u64,
        before: String,
        count: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sub: Option<String>,
    },
    /// What a step did. The reply has a [`StepDetail`](crate::StepDetail).
    AgentDetail {
        pane: u64,
        item: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sub: Option<String>,
    },
    /// A picture of an item, with a longest side of `max` pixels. The reply has
    /// a [`Picture`](crate::Picture).
    AgentPicture {
        pane: u64,
        item: String,
        picture: String,
        max: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sub: Option<String>,
    },
    /// Send the conversation of the subagent that the step `item` started, now and
    /// whenever it changes. The reply has an [`AgentView`](crate::AgentView).
    AgentSub { pane: u64, item: String },
    /// Send it no more.
    AgentSubClose { pane: u64, item: String },
    /// Text for the agent, sent with Return, with the `files` that this phone
    /// uploaded before it. With one of those the text may be empty.
    AgentReply {
        pane: u64,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
    },
    /// What can be typed after a `/` or a `$` to the agent. The reply has
    /// [`AgentCommands`](crate::AgentCommands).
    AgentCommands { pane: u64 },
    /// Let it do what it asks for in `ask`. This and the two after it do
    /// nothing when that is not what it asks any more.
    AgentApprove { pane: u64, ask: String },
    AgentDeny { pane: u64, ask: String },
    /// Take the option at `index`, from 0.
    AgentChoose { pane: u64, ask: String, index: u32 },
    /// Start an agent that has stopped again, in the same pane.
    AgentRestart { pane: u64 },
    /// Start another agent like the one in this pane, in a new tab. The reply has an
    /// [`AgentStarted`](crate::AgentStarted).
    AgentLike { pane: u64 },
    /// The repositories of the open tabs. The reply has a list of
    /// [`Repo`](crate::Repo).
    GitRepos,
    /// What changed in `repo`, which is the id of one, as in all of these. The
    /// reply has a [`GitStatus`](crate::GitStatus).
    GitStatus { repo: String },
    /// Read it again. The reply comes once that is done.
    GitRefresh { repo: String },
    /// What changed in a file. The reply has a [`FileDiff`](crate::FileDiff).
    GitDiff { repo: String, path: String, staged: bool },
    GitStage { repo: String, paths: Vec<String> },
    GitUnstage { repo: String, paths: Vec<String> },
    /// Discard what is not staged of these files, and remove those that are new.
    /// All of them or none. The reply has a [`GitDiscarded`](crate::GitDiscarded).
    GitDiscard { repo: String, paths: Vec<String> },
    /// Take back a discard, with what its reply had as `undo`.
    GitUndoDiscard { repo: String, undo: String },
    /// Commit what is staged. The reply has a
    /// [`CommitAnswer`](crate::CommitAnswer), also when git refuses.
    GitCommit { repo: String, message: String },
    /// Have the agent there write a message for what is staged. The reply has
    /// it.
    GitWriteMessage { repo: String },
    /// Hand what git said to the agent there, to mend it.
    GitAskToMend { repo: String, refusal: GitRefusal },
    /// Send the status of `repo` now and whenever it changes, or without one
    /// the list of repositories.
    GitWatch {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repo: Option<String>,
    },
    /// Send it no more.
    GitUnwatch {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repo: Option<String>,
    },
    /// The reviews there are. The reply has a list of
    /// [`Review`](crate::Review).
    FindingsReviews,
    /// Read them again. The reply comes once that is done.
    FindingsRefresh,
    /// The lines that a finding is about; as they were reviewed when it is
    /// stale. The reply has [`FindingLines`](crate::FindingLines).
    FindingsLines { finding: String },
    /// The same for what is in the place of a stale one now.
    FindingsLinesNow { finding: String },
    /// What a repair changed. The reply has a [`FileDiff`](crate::FileDiff).
    FindingsRepairDiff { finding: String },
    FindingsAcknowledge { finding: String },
    FindingsDismiss { finding: String },
    FindingsReopen { finding: String },
    /// Who can take a request. The reply has a list of
    /// [`AgentTarget`](crate::AgentTarget).
    FindingsAgents,
    /// The request to repair these, as an agent would get it. The reply has it.
    FindingsRepairText { findings: Vec<String> },
    /// Send that request to the agent in `pane`, or to a new one without.
    FindingsAskRepair { findings: Vec<String>, pane: Option<u64>, note: Option<String> },
    /// Ask one for a review of the changes.
    FindingsAskReview { pane: Option<u64>, note: Option<String> },
    /// Have the reviewer look at a stale finding again.
    FindingsReviewAgain { finding: String },
    /// Go on with a review that stopped early.
    FindingsContinueReview { review: String },
    /// Send the reviews now and whenever they change.
    FindingsWatch,
    /// Send them no more.
    FindingsUnwatch,
    /// Send the list of Councils now and whenever it changes, or with `council`
    /// that one, as its `branch` has it: without one as the first, `main`.
    CouncilWatch {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        council: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
    },
    /// Send it no more.
    CouncilUnwatch {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        council: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
    },
    /// The up to `count` turns about the point `decision` just before the one
    /// with the `seq` `before`, or the newest. An empty `decision` is the open
    /// talk. The reply has `{"decision":…,"turns":[…],"more":…}`.
    CouncilTurns {
        council: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        decision: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<u64>,
        count: u32,
    },
    /// A piece of one thing in full, such as `d3`, `e1` or `plan`: the reply has
    /// `{"id":…,"from":…,"bytes":…,"part":"…"}`, and all parts together are JSON.
    CouncilThing {
        council: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        /// Its name. Not `id`, which is that of the request.
        thing: String,
        from: u64,
        max: u32,
    },
    /// Do something for the person. `op` names this one intent: what comes again
    /// under the same is done once. `made` is when it was tapped, in
    /// milliseconds since 1970. The reply has a
    /// [`CouncilAnswer`](crate::CouncilAnswer), also when it was refused.
    CouncilAct {
        council: String,
        op: String,
        made: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(rename = "do")]
        act: Value,
    },
    /// What can be looked at now. The reply has a list of
    /// [`LookOffer`](crate::LookOffer).
    LookTargets,
    /// A picture of `target`, with a longest side of `max` pixels. The reply
    /// has a [`Shot`](crate::Shot).
    LookShot { target: LookTarget, max: u32 },
    /// Send one now and whenever it looks different, at most one in `every`
    /// milliseconds.
    LookWatch {
        target: LookTarget,
        max: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        every: Option<u32>,
    },
    /// Send them no more.
    LookUnwatch { target: LookTarget },
    /// Click on a page, at a place from 0 to 1 of the picture. This and those
    /// after it are the acts of [`LookAct`](crate::LookAct).
    LookTap { target: LookTarget, x: f64, y: f64 },
    LookScroll { target: LookTarget, dx: f64, dy: f64 },
    LookText { target: LookTarget, text: String },
    LookKey { target: LookTarget, key: LookKey },
    LookNav {
        target: LookTarget,
        #[serde(rename = "do")]
        nav: LookNav,
    },
    /// Send all notes there are, and those that come.
    NotesWatch,
    /// The picture of a note. The reply has a [`Shot`](crate::Shot).
    NotePicture { note: u64, max: u32 },
    /// Forget all notes.
    NotesClear,
    /// A file of `size` bytes comes, whose SHA-256 is `sha256`, in 64
    /// hexadecimal digits. `name` is only to be shown, and a file that is no
    /// picture has to have one. `mime` is that of a [`Mime`](crate::Mime) for a
    /// picture; of a file it is not looked at. The reply has an
    /// [`UploadBegun`](crate::UploadBegun).
    UploadBegin {
        kind: UploadKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        mime: String,
        size: u64,
        sha256: String,
    },
    /// The next bytes of it. `seq` is 0 for the first, and one more for each
    /// after it.
    UploadChunk {
        upload: String,
        seq: u32,
        #[serde(with = "base64")]
        data: Vec<u8>,
    },
    /// That was all of it. The reply has an [`Uploaded`](crate::Uploaded).
    UploadEnd { upload: String },
    /// Forget what came of it.
    UploadCancel { upload: String },
    /// Any request that this version does not have.
    #[serde(other)]
    Unknown,
}
