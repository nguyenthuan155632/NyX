//! What the server needs of the app.

use serde_json::Value;

use super::agent::{AgentAnswer, AgentGone, NO_AGENTS, NO_LIKE};
use super::council::NO_COUNCIL;
use super::findings::{FindingMark, NO_FINDINGS};
use super::git::NO_GIT;
use super::look::NO_LOOK;
use super::tabs::{NO_SESSIONS, NO_TAB_MENU};
use super::workspaces::NO_WORKSPACES;
use super::terminal::{NO_PICTURES, TermGone, TermInput, UNSUPPORTED};
use super::uploads::{NO_UPLOAD, Upload};
use super::usage::NO_USAGE;
use super::Notice;
use crate::measure;
#[cfg(doc)]
use super::Server;
use crate::agent::{AgentPage, AgentView, StepDetail};
use crate::agent_command::AgentCommands;
use crate::council::CouncilAnswer;
use crate::findings::{AgentTarget, FindingLines, Review};
use crate::git::{CommitAnswer, FileDiff, GitDiscarded, GitRefusal, GitStatus, Repo};
use crate::id::DeviceId;
use crate::look::{LookAct, LookOffer, LookTarget, Shot};
use crate::model::Workspace;
use crate::picture::{self, Mime, Picture};
use crate::closing::Closing;
use crate::tabs::{NewSession, SessionOptions, TabCloseAnswer};
use crate::term::{CloseAnswer, TermHistory, TermScreen};
use crate::usage::Usage;
use crate::workspaces::Workspaces;

/// NyX, as the server needs it. Everything here is called on a thread of the
/// server, never on the one that calls a method of [`Server`], so a host may
/// hold a lock while it calls one. It may block for a moment: that holds up
/// the phone that asked, and for [`workspace`](Host::workspace) and
/// [`notice`](Host::notice) what the phones are shown of it, and for
/// [`term_screen`](Host::term_screen) what they are shown of the terminals, but
/// nothing else. A few may take as long as they need, which they say.
pub trait Host: Send + Sync + 'static {
    /// What there is now. After an error it is asked for again a second later.
    fn workspace(&self) -> Result<Workspace, String>;
    /// Open a tab in the window with this id.
    fn new_tab(&self, window: u64) -> Result<(), String>;
    /// Type `text` into the pane of an agent that waits, and press Return.
    /// `text` is as the phone sent it.
    fn answer(&self, pane: u64, text: &str) -> Result<(), String>;
    /// What this host does of what not every one does: names out of
    /// [`feature`](crate::feature). A phone is told as it connects, and shows
    /// nothing of a family that is not named, so name only one whose methods
    /// are all here. Those of a family that is left out refuse by themselves.
    fn features(&self) -> &'static [&'static str] {
        &[]
    }

    /// The folders and programs that a phone can have a new tab with, and what can be set
    /// of each. **A folder is told by an id that is no path**, and never one that only what
    /// the person keeps off the phones is in.
    /// A host that does it has [`feature::NEW_SESSION`](crate::feature::NEW_SESSION).
    fn session_options(&self) -> Result<SessionOptions, String> {
        Err(NO_SESSIONS.into())
    }
    /// Open a tab with this in it, and give its pane, which need not run the program yet.
    /// All of it is from the phone: what is not among the options of this moment has to be
    /// refused. The prompt is for the agent alone: **where that does not come up, nothing
    /// else may get it**.
    fn new_session(&self, new: &NewSession) -> Result<u64, String> {
        let _ = new;
        Err(NO_SESSIONS.into())
    }

    /// The folders whose projects are among those options. This and the next two are on a
    /// thread of their own, as those are.
    ///
    /// A host that does them has [`feature::WORKSPACES`](crate::feature::WORKSPACES).
    fn workspaces(&self) -> Result<Workspaces, String> {
        Err(NO_WORKSPACES.into())
    }

    /// Add the one at `path`, which a person typed on a phone: nothing of it is checked
    /// but its length. All of them then.
    fn workspace_add(&self, path: &str) -> Result<Workspaces, String> {
        let _ = path;
        Err(NO_WORKSPACES.into())
    }

    /// Take out the one with this id, if a phone added it. Those that are left.
    fn workspace_remove(&self, workspace: &str) -> Result<Workspaces, String> {
        let _ = workspace;
        Err(NO_WORKSPACES.into())
    }

    /// How much of their limits the agents of the person have used. With `fresh` the person
    /// wants to see it anew: how often that asks somebody else is for the host to bound. It
    /// may take its time, and is on a thread of its own. Once `gone` says so, nobody waits for
    /// it any more: look now and then, and return. **Nothing in it says whose the
    /// subscription is**, in an error neither.
    /// A host that does it has [`feature::USAGE`](crate::feature::USAGE).
    fn usage(&self, fresh: bool, gone: &(dyn Fn() -> bool + Sync)) -> Result<Usage, String> {
        let _ = (fresh, gone);
        Err(NO_USAGE.into())
    }

    /// Call the tab with the id `tab` so, or as it calls itself when nothing is left of
    /// `name`, which is as the phone sent it.
    /// A host that does this and the next has [`feature::TAB_MENU`](crate::feature::TAB_MENU).
    fn rename_tab(&self, tab: u64, name: &str) -> Result<(), String> {
        let _ = (tab, name);
        Err(NO_TAB_MENU.into())
    }
    /// Close this tab with all its panes. Without `force`, not when something runs in one.
    /// With `listed` too only what the [`Closing`] with that word listed may be lost: where
    /// something else runs by now, that is the answer.
    fn close_tab(&self, tab: u64, force: bool, listed: Option<&str>) -> Result<Closing<TabCloseAnswer>, String> {
        let _ = (tab, force, listed);
        Err(NO_TAB_MENU.into())
    }

    /// The screen of `pane`, all of it. Asked for when a phone opens the pane,
    /// and then after [`Server::term_changed`]; what of it is new to a phone
    /// is for the server to find out. After an error the pane is not open any
    /// more.
    fn term_screen(&self, pane: u64) -> Result<TermScreen, TermGone> {
        let _ = pane;
        Err(TermGone::Unsupported)
    }
    /// The up to `count` lines just above line number `before`, as far as they
    /// are kept: [`TermHistory::range`] has their numbers.
    fn term_history(&self, pane: u64, before: u64, count: u32) -> Result<TermHistory, String> {
        let _ = (pane, before, count);
        Err(UNSUPPORTED.into())
    }
    /// The picture that a screen or the history of `pane` calls `picture`, scaled down
    /// as in [`agent_picture`](Self::agent_picture). The id comes from the phone: there
    /// may be none with it any more. It may take its time.
    /// A host that does it has [`feature::TERM_PICTURES`](crate::feature::TERM_PICTURES).
    fn term_picture(&self, pane: u64, picture: &str, max: u32) -> Result<Picture, String> {
        let _ = (pane, picture, max);
        Err(NO_PICTURES.into())
    }
    /// Type, press a key or paste. What one phone puts in comes in its order.
    fn term_input(&self, pane: u64, input: TermInput) -> Result<(), String> {
        let _ = (pane, input);
        Err(UNSUPPORTED.into())
    }
    /// Give the terminal another size, each from 1 to
    /// [`MAX_SIDE`](crate::limits::MAX_SIDE).
    fn term_resize(&self, pane: u64, cols: u32, rows: u32) -> Result<(), String> {
        let _ = (pane, cols, rows);
        Err(UNSUPPORTED.into())
    }
    /// Open a pane to the right of `pane`, or below it.
    fn pane_split(&self, pane: u64, right: bool) -> Result<(), String> {
        let _ = (pane, right);
        Err(UNSUPPORTED.into())
    }
    /// Close `pane`. Without `force`, not when something runs in it. `listed` is as for
    /// [`close_tab`](Self::close_tab).
    fn pane_close(&self, pane: u64, force: bool, listed: Option<&str>) -> Result<Closing<CloseAnswer>, String> {
        let _ = (pane, force, listed);
        Err(UNSUPPORTED.into())
    }

    /// The conversation of the agent in `pane`: at least its newest
    /// [`MAX_AGENT_ITEMS`](crate::limits::MAX_AGENT_ITEMS) items, or all there
    /// are. Asked for when a phone opens it; from then on
    /// [`Server::agent_changed`] says what is different. One that changes
    /// while this is read may be in it or not, but has to be told all the same.
    fn agent_view(&self, pane: u64) -> Result<AgentView, AgentGone> {
        let _ = pane;
        Err(AgentGone::Unsupported)
    }
    /// The up to `count` items just before the one with the id `before`.
    fn agent_older(&self, pane: u64, before: &str, count: u32) -> Result<AgentPage, String> {
        let _ = (pane, before, count);
        Err(NO_AGENTS.into())
    }
    /// What the step with the id `item` did.
    fn agent_detail(&self, pane: u64, item: &str) -> Result<StepDetail, String> {
        let _ = (pane, item);
        Err(NO_AGENTS.into())
    }
    /// The picture with the id `picture` of the item with the id `item`, scaled
    /// down so that its longest side has at most `max` pixels, and as a file of
    /// at most [`MAX_PICTURE`](crate::limits::MAX_PICTURE) bytes: a larger one is
    /// refused. It may take its time.
    fn agent_picture(&self, pane: u64, item: &str, picture: &str, max: u32) -> Result<Picture, String> {
        let _ = (pane, item, picture, max);
        Err(NO_AGENTS.into())
    }
    /// The conversation of the subagent that the step `item` started, as
    /// [`agent_view`](Self::agent_view). From then on
    /// [`Server::agent_sub_changed`] says what is different.
    fn agent_sub(&self, pane: u64, item: &str) -> Result<AgentView, AgentGone> {
        let _ = (pane, item);
        Err(AgentGone::Unsupported)
    }
    /// The same as [`agent_older`](Self::agent_older), and the two after it, in the
    /// conversation of the subagent that the step `sub` started.
    fn agent_sub_older(&self, pane: u64, sub: &str, before: &str, count: u32) -> Result<AgentPage, String> {
        let _ = (pane, sub, before, count);
        Err(NO_AGENTS.into())
    }
    fn agent_sub_detail(&self, pane: u64, sub: &str, item: &str) -> Result<StepDetail, String> {
        let _ = (pane, sub, item);
        Err(NO_AGENTS.into())
    }
    fn agent_sub_picture(&self, pane: u64, sub: &str, item: &str, picture: &str, max: u32) -> Result<Picture, String> {
        let _ = (pane, sub, item, picture, max);
        Err(NO_AGENTS.into())
    }
    /// Give the agent `text`, and press Return.
    fn agent_reply(&self, pane: u64, text: &str) -> Result<(), String> {
        let _ = (pane, text);
        Err(NO_AGENTS.into())
    }
    /// What can be typed after a `/` or a `$` to the agent. What the file of a command says of
    /// itself, never what it tells the agent.
    fn agent_commands(&self, pane: u64) -> Result<AgentCommands, String> {
        let _ = pane;
        Err(NO_AGENTS.into())
    }
    /// Answer the ask with the id `ask`. Only the host knows what the agent asks
    /// at this moment: when that is another ask, or none, it has to do nothing
    /// and say so with an error. The same goes for an answer that does not fit,
    /// such as an option that is not there.
    fn agent_answer(&self, pane: u64, ask: &str, answer: AgentAnswer) -> Result<(), String> {
        let _ = (pane, ask, answer);
        Err(NO_AGENTS.into())
    }
    /// Start an agent that has stopped again, in the same pane.
    fn agent_restart(&self, pane: u64) -> Result<(), String> {
        let _ = pane;
        Err(NO_AGENTS.into())
    }
    /// Start another agent in a new tab of the same window: the same program with the
    /// same settings in the same folder, and a conversation of its own. The pane it
    /// starts in, which need not have it yet.
    fn agent_like(&self, pane: u64) -> Result<u64, String> {
        let _ = pane;
        Err(NO_LIKE.into())
    }

    /// The repositories of the open tabs.
    fn git_repos(&self) -> Result<Vec<Repo>, String> {
        Err(NO_GIT.into())
    }
    /// What changed in the repository with the id `repo`, which comes from the
    /// phone: it may be none of those. The same goes for each of these.
    ///
    /// On the server's own account this is asked for on a thread that is only
    /// there for git, so it holds up nothing else.
    fn git_status(&self, repo: &str) -> Result<GitStatus, String> {
        let _ = repo;
        Err(NO_GIT.into())
    }
    /// Have [`git_status`](Self::git_status) say what there is now, and return
    /// once it does. It may take its time.
    fn git_refresh(&self, repo: &str) -> Result<(), String> {
        let _ = repo;
        Err(NO_GIT.into())
    }
    /// What changed in the file at `path`: what is staged of it, or what is not.
    fn git_diff(&self, repo: &str, path: &str, staged: bool) -> Result<FileDiff, String> {
        let _ = (repo, path, staged);
        Err(NO_GIT.into())
    }
    /// Stage these files. There is at least one.
    fn git_stage(&self, repo: &str, paths: &[String]) -> Result<(), String> {
        let _ = (repo, paths);
        Err(NO_GIT.into())
    }
    fn git_unstage(&self, repo: &str, paths: &[String]) -> Result<(), String> {
        let _ = (repo, paths);
        Err(NO_GIT.into())
    }
    /// Discard what is not staged of these files, and remove those that are new:
    /// all of them, or none with a sentence that says why. There is at least one.
    /// What is lost is kept, so that it can be taken back. It may take its time,
    /// as a commit does.
    /// A host that does it has [`feature::GIT_DISCARD`](crate::feature::GIT_DISCARD).
    fn git_discard(&self, repo: &str, paths: &[String]) -> Result<GitDiscarded, String> {
        let _ = (repo, paths);
        Err(NO_GIT.into())
    }
    /// Take back the discard that was given `undo`, when the files are as it left
    /// them.
    fn git_undo_discard(&self, repo: &str, undo: &str) -> Result<(), String> {
        let _ = (repo, undo);
        Err(NO_GIT.into())
    }
    /// Commit what is staged. That git or a hook does not do it is no error, but
    /// a [`CommitAnswer::Refused`]. It may take its time, and other requests of
    /// the same phone come meanwhile.
    fn git_commit(&self, repo: &str, message: &str) -> Result<CommitAnswer, String> {
        let _ = (repo, message);
        Err(NO_GIT.into())
    }
    /// Have the agent in `repo` write a message for what is staged. It may take
    /// its time, as a commit does. Once `gone` says so, nobody waits for the
    /// message any more: look now and then, and return.
    fn git_write_message(&self, repo: &str, gone: &dyn Fn() -> bool) -> Result<String, String> {
        let _ = (repo, gone);
        Err(NO_GIT.into())
    }
    /// Hand `refusal` to the agent in `repo`, to mend it.
    fn git_ask_to_mend(&self, repo: &str, refusal: &GitRefusal) -> Result<(), String> {
        let _ = (repo, refusal);
        Err(NO_GIT.into())
    }

    /// The reviews there are, the newest first. On the server's own account they
    /// are asked for on a thread of their own, as a status is.
    fn findings_reviews(&self) -> Result<Vec<Review>, String> {
        Err(NO_FINDINGS.into())
    }
    /// Have [`findings_reviews`](Self::findings_reviews) say what there is now,
    /// and return once it does. It may take its time.
    fn findings_refresh(&self) -> Result<(), String> {
        Err(NO_FINDINGS.into())
    }
    /// The lines that a finding is about, as they were reviewed when it is
    /// stale; with `now`, what is in their place now. The id comes from the
    /// phone, here and below: there may be none with it any more.
    fn finding_lines(&self, finding: &str, now: bool) -> Result<FindingLines, String> {
        let _ = (finding, now);
        Err(NO_FINDINGS.into())
    }
    /// What the repair of a finding changed.
    fn finding_repair_diff(&self, finding: &str) -> Result<FileDiff, String> {
        let _ = finding;
        Err(NO_FINDINGS.into())
    }
    /// The person says this of a finding.
    fn finding_mark(&self, finding: &str, mark: FindingMark) -> Result<(), String> {
        let _ = (finding, mark);
        Err(NO_FINDINGS.into())
    }
    /// Have the reviewer look at the lines of a stale finding again.
    fn finding_review_again(&self, finding: &str) -> Result<(), String> {
        let _ = finding;
        Err(NO_FINDINGS.into())
    }
    /// Who can take a request, the best choice first.
    fn findings_agents(&self) -> Result<Vec<AgentTarget>, String> {
        Err(NO_FINDINGS.into())
    }
    /// The request to repair these findings, as an agent would get it. There is
    /// at least one.
    fn findings_repair_text(&self, findings: &[String]) -> Result<String, String> {
        let _ = findings;
        Err(NO_FINDINGS.into())
    }
    /// Send that request with the `note` of the person to the agent in `pane`,
    /// or to a new one without.
    fn findings_ask_repair(&self, findings: &[String], pane: Option<u64>, note: Option<&str>) -> Result<(), String> {
        let _ = (findings, pane, note);
        Err(NO_FINDINGS.into())
    }
    /// Ask the agent in `pane`, or a new one, for a review of the changes.
    fn findings_ask_review(&self, pane: Option<u64>, note: Option<&str>) -> Result<(), String> {
        let _ = (pane, note);
        Err(NO_FINDINGS.into())
    }
    /// Go on with a review that stopped early.
    fn findings_continue_review(&self, review: &str) -> Result<(), String> {
        let _ = review;
        Err(NO_FINDINGS.into())
    }

    /// What a phone may look at now. **A private page is never among them**, nor
    /// is anything else that the person keeps off the phones.
    fn look_targets(&self) -> Result<Vec<LookOffer>, String> {
        Err(NO_LOOK.into())
    }
    /// A picture of `target` as it is now, scaled down so that its longest side
    /// has at most `max` pixels, and as a file of at most
    /// [`MAX_PICTURE`](crate::limits::MAX_PICTURE) bytes: a larger one is refused.
    ///
    /// The target comes from the phone. **It may be a private page, or one that
    /// became private since**, and it is for the host to refuse that; a picture
    /// of a window or a screen must not show one either. The error is read by
    /// the person, so it says what to do: "NyX needs Screen Recording permission
    /// on this Mac".
    ///
    /// For what is watched this is asked for on a thread that is only there for
    /// that, again and again while a phone watches.
    fn look_shot(&self, target: LookTarget, max: u32) -> Result<Shot, String> {
        let _ = (target, max);
        Err(NO_LOOK.into())
    }
    /// Do this to the page in the pane `target`. Windows and screens are only
    /// to look at, as is a private page: refuse those. When the page looks
    /// different then, [`Server::look_changed`] has it shown at once.
    fn look_act(&self, target: LookTarget, act: LookAct) -> Result<(), String> {
        let _ = (target, act);
        Err(NO_LOOK.into())
    }

    /// The Councils that a phone may see, each as `nyx_council::wire::entry` writes it.
    /// **One with a pane that is kept on the Mac is not among them**, and is not there
    /// for any of the next four either: half a discussion tells more than it hides.
    /// For what is watched this and the next are on a thread that is only there for
    /// Councils.
    ///
    /// A host that does all five has [`feature::COUNCIL`](crate::feature::COUNCIL).
    fn councils(&self) -> Result<Vec<Value>, String> {
        Err(NO_COUNCIL.into())
    }
    /// One of them, as `nyx_council::wire::whole` writes it. Without a `branch` it is the
    /// first one. The ids here and below are from the phone: there may be none with them.
    fn council(&self, council: &str, branch: Option<&str>) -> Result<Value, String> {
        let _ = (council, branch);
        Err(NO_COUNCIL.into())
    }
    /// What `nyx_council::wire::phone_turns` gives. An empty `decision` is the open talk.
    fn council_turns(&self, council: &str, branch: Option<&str>, decision: &str, before: Option<u64>, count: u32) -> Result<Value, String> {
        let _ = (council, branch, decision, before, count);
        Err(NO_COUNCIL.into())
    }
    /// What `nyx_council::wire::phone_thing` gives.
    fn council_thing(&self, council: &str, branch: Option<&str>, id: &str, from: u64, max: u32) -> Result<Value, String> {
        let _ = (council, branch, id, from, max);
        Err(NO_COUNCIL.into())
    }
    /// Do what the person tapped on the phone `device`. `body` is for
    /// `nyx_council::wire::phone_act`. What the rules refuse is an answer too, one of
    /// [`CouncilAnswer::refused`]; an error is only for what never came to them, as the
    /// phone may then not ask about it again. It may return before what follows from the
    /// act is done, and has [`Server::council_changed`] called then.
    fn council_act(&self, device: DeviceId, council: &str, body: &Value) -> Result<CouncilAnswer, String> {
        let _ = (device, council, body);
        Err(NO_COUNCIL.into())
    }

    /// The picture of a note, which is the file `bytes`, scaled down as in
    /// [`look_shot`](Self::look_shot). Without this it is sent as it is,
    /// whatever `max` says, and refused when it is too large for that. `taken`
    /// and `of` are filled in by the server.
    fn scale(&self, bytes: &[u8], mime: Mime, max: u32) -> Result<Shot, String> {
        let _ = max;
        picture::fits(bytes.len())?;
        let (_, of) = measure::read(bytes).ok_or("this picture cannot be read")?;
        Ok(Shot { mime, data: bytes.into(), width: of.width, height: of.height, taken: 0, of })
    }

    /// A phone is about to upload a picture or another file: whether it may, and
    /// else why not. It is asked before anything of it comes, and only when
    /// [`features`](Self::features) has [`feature::UPLOAD`](crate::feature::UPLOAD).
    fn upload_begins(&self) -> Result<(), String> {
        Ok(())
    }
    /// Keep the picture or the file that a phone uploaded, and give the word by
    /// which it asks for it from then on. Nobody can be able to guess that, and it says
    /// nothing of where the file is.
    fn upload_store(&self, upload: Upload) -> Result<String, String> {
        let _ = upload;
        Err(NO_UPLOAD.into())
    }
    /// [`agent_reply`](Self::agent_reply) with these files, each a word of
    /// [`upload_store`](Self::upload_store) or something that a phone made up.
    /// There is at least one, and at most
    /// [`MAX_REPLY_FILES`](crate::limits::MAX_REPLY_FILES); `text` may be empty.
    fn agent_reply_with(&self, pane: u64, text: &str, files: &[String]) -> Result<(), String> {
        let _ = (pane, text, files);
        Err(NO_UPLOAD.into())
    }
    /// Paste the path of `file`, as a shell takes it, into the terminal of
    /// `pane`, without Return.
    fn term_paste_file(&self, pane: u64, file: &str) -> Result<(), String> {
        let _ = (pane, file);
        Err(NO_UPLOAD.into())
    }

    /// Something changed that the app shows. Notices come one at a time, in
    /// their order.
    fn notice(&self, what: Notice);
}
