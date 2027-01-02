//! What is done for each request.

use std::sync::Arc;

use serde_json::Value;

use super::agent::{self, AgentAnswer};
use super::connection::Visit;
use super::findings::{self, FindingMark};
use super::shared::Shared;
use super::terminal::{self, Outcome, TermInput};
use super::watches::Mark;
use super::{council, git, look, looks, notes, tabs, uploads, usage, workspaces};
use crate::agent_news::Moment;
use crate::clip::check;
use crate::id::DeviceId;
use crate::limits::MAX_REPLY;
use crate::look::{LookAct, LookTarget};
use crate::outbox::Outbox;
use crate::term::TermScreen;
use crate::topic::{Shot, Topic};
use crate::request::Request;
use crate::whose::Whose;
use crate::upload_limits::UploadLimits;
use crate::wire::Welcome;

/// What happens as the reply goes on its way, or once it is.
pub(crate) enum Then {
    Nothing,
    /// Send the workspace now and whenever it changes.
    Watch,
    /// The reply has this screen of `pane`. Send what comes after it.
    View { pane: u64, screen: Arc<TermScreen> },
    /// The reply has this moment of the conversation of `whose`. Send what
    /// changes after it.
    Follow { whose: Whose, moment: Arc<Moment> },
    /// Send `shot`, which is what there was of `topic` at `mark`, and what comes
    /// after it.
    Show { topic: Topic, shot: Arc<Shot>, mark: Mark },
    /// Have `target` looked at from now on, and send what is newer than
    /// `revision`.
    Look { target: LookTarget, revision: u64 },
    /// Send all notes there are, and those that come.
    Notes,
    Close,
}

/// Do what `device` asks. The reply is the result, `null` when there is
/// nothing to say, or why it was not done.
pub(crate) fn answer(visit: &Visit, outbox: &Arc<Outbox>, device: DeviceId, request: Request) -> (Outcome, Then) {
    let shared = &visit.shared;
    let outcome = match request {
        Request::Hello { .. } => welcome(visit),
        Request::Watch => return (Ok(Value::Null), Then::Watch),
        Request::Forget => {
            let removed = shared.remove(&device, Some(visit.id));
            let outcome = removed.map(|_| Value::Null).map_err(|error| format!("the Mac could not save that this phone is unpaired: {error}"));
            return (outcome, Then::Close);
        }
        Request::TermOpen { pane } => return terminal::open(visit, outbox, pane),
        Request::TermClose { pane } => terminal::close(visit, outbox, pane),
        Request::AgentOpen { pane } => return agent::open(visit, outbox, pane.into()),
        Request::AgentClose { pane } => agent::close(visit, outbox, &pane.into()),
        Request::AgentOlder { pane, before, count, sub } => agent::older(shared, outbox.knows_notes(), pane, sub.as_deref(), &before, count),
        Request::AgentSub { pane, item } => return agent::open_sub(visit, outbox, pane, item),
        Request::AgentSubClose { pane, item } => agent::close(visit, outbox, &Whose::sub(pane, item)),
        Request::GitWatch { repo } => match repo.as_deref().map_or(Ok(()), git::known) {
            Ok(()) => return looks::watch(visit, outbox, Topic::git(repo)),
            Err(error) => Err(error),
        },
        Request::GitUnwatch { repo } => looks::unwatch(visit, outbox, &Topic::git(repo)),
        Request::FindingsWatch => return looks::watch(visit, outbox, Topic::Findings),
        Request::FindingsUnwatch => looks::unwatch(visit, outbox, &Topic::Findings),
        request if request.is_of_council() => return council::answer(visit, outbox, device, request),
        Request::LookWatch { target, max, every } => return look::watch(visit, outbox, target, max, every),
        Request::LookUnwatch { target } => look::unwatch(visit, outbox, &target),
        Request::NotesWatch => return notes::watch(visit, outbox),
        Request::UploadBegin { kind, name, mime, size, sha256 } => uploads::begin(visit, &device, uploads::Plan { kind, name, mime, size, sha256 }),
        Request::UploadChunk { upload, seq, data } => shared.uploads.chunk(visit.id, &upload, seq, &data),
        Request::UploadEnd { upload } => uploads::end(visit, &upload),
        Request::UploadCancel { upload } => shared.uploads.cancel(visit.id, &upload),
        other => host(shared, other, &|| false),
    };
    (outcome, Then::Nothing)
}

/// Do what needs only the host, whichever phone asks. `gone` says whether it
/// does not wait for the reply any more.
pub(crate) fn host(shared: &Shared, request: Request, gone: &(dyn Fn() -> bool + Sync)) -> Outcome {
    let host = &shared.host;
    match request {
        Request::Ping => Ok("pong".into()),
        Request::NewTab { window } => host.new_tab(window).map(Value::from),
        Request::SessionOptions => tabs::options(shared),
        Request::NewSession(new) => tabs::start(shared, &new),
        Request::Workspaces => workspaces::list(shared),
        Request::WorkspaceAdd { path } => workspaces::add(shared, &path),
        Request::WorkspaceRemove { workspace } => workspaces::remove(shared, &workspace),
        Request::Usage { fresh } => usage::told(shared, fresh, gone),
        Request::RenameTab { tab, name } => tabs::rename(shared, tab, &name),
        Request::CloseTab { tab, force, listed } => tabs::close(shared, tab, force, listed.as_deref()),
        Request::Answer { pane, text } => check("text", &text, MAX_REPLY).and_then(|()| host.answer(pane, &text)).map(Value::from),
        Request::TermHistory { pane, before, count } => terminal::history(shared, pane, before, count),
        Request::TermPicture { pane, picture, max } => terminal::picture(shared, pane, &picture, max),
        Request::TermType { pane, text } => terminal::typed(shared, pane, text),
        Request::TermKey { pane, key, ctrl, alt, shift } => host.term_input(pane, TermInput::Key { key, ctrl, alt, shift }).map(Value::from),
        Request::TermPaste { pane, text } => terminal::pasted(shared, pane, text),
        Request::TermPasteFile { pane, file } => uploads::paste(shared, pane, &file),
        Request::TermResize { pane, cols, rows } => terminal::resize(shared, pane, cols, rows),
        Request::PaneSplit { pane, right } => host.pane_split(pane, right).map(Value::from),
        Request::PaneClose { pane, force, listed } => terminal::close_pane(shared, pane, force, listed.as_deref()),
        Request::AgentDetail { pane, item, sub } => agent::detail(shared, pane, sub.as_deref(), &item),
        Request::AgentPicture { pane, item, picture, max, sub } => agent::picture(shared, pane, sub.as_deref(), &item, &picture, max),
        Request::AgentReply { pane, text, files } => agent::reply(shared, pane, &text, &files),
        Request::AgentCommands { pane } => agent::commands(shared, pane),
        Request::AgentApprove { pane, ask } => agent::answer(shared, pane, &ask, AgentAnswer::Approve),
        Request::AgentDeny { pane, ask } => agent::answer(shared, pane, &ask, AgentAnswer::Deny),
        Request::AgentChoose { pane, ask, index } => agent::answer(shared, pane, &ask, AgentAnswer::Choose(index)),
        Request::AgentRestart { pane } => host.agent_restart(pane).map(Value::from),
        Request::AgentLike { pane } => agent::like(shared, pane),
        Request::GitRepos => git::repos(shared),
        Request::GitStatus { repo } => git::status(shared, &repo),
        Request::GitRefresh { repo } => git::refresh(shared, &repo),
        Request::GitDiff { repo, path, staged } => git::diff(shared, &repo, &path, staged),
        Request::GitStage { repo, paths } => git::stage(shared, &repo, &paths, true),
        Request::GitUnstage { repo, paths } => git::stage(shared, &repo, &paths, false),
        Request::GitDiscard { repo, paths } => git::discard(shared, &repo, &paths),
        Request::GitUndoDiscard { repo, undo } => git::undo_discard(shared, &repo, &undo),
        Request::GitCommit { repo, message } => git::commit(shared, &repo, &message),
        Request::GitWriteMessage { repo } => git::write_message(shared, &repo, gone),
        Request::GitAskToMend { repo, refusal } => git::ask_to_mend(shared, &repo, &refusal),
        Request::FindingsReviews => findings::reviews(shared),
        Request::FindingsRefresh => findings::refresh(shared),
        Request::FindingsLines { finding } => findings::lines(shared, &finding, false),
        Request::FindingsLinesNow { finding } => findings::lines(shared, &finding, true),
        Request::FindingsRepairDiff { finding } => findings::repair_diff(shared, &finding),
        Request::FindingsAcknowledge { finding } => findings::mark(shared, &finding, FindingMark::Acknowledge),
        Request::FindingsDismiss { finding } => findings::mark(shared, &finding, FindingMark::Dismiss),
        Request::FindingsReopen { finding } => findings::mark(shared, &finding, FindingMark::Reopen),
        Request::FindingsAgents => findings::agents(shared),
        Request::FindingsRepairText { findings } => findings::repair_text(shared, &findings),
        Request::FindingsAskRepair { findings, pane, note } => findings::ask_repair(shared, &findings, pane, note.as_deref()),
        Request::FindingsAskReview { pane, note } => findings::ask_review(shared, pane, note.as_deref()),
        Request::FindingsReviewAgain { finding } => findings::review_again(shared, &finding),
        Request::FindingsContinueReview { review } => findings::continue_review(shared, &review),
        Request::LookTargets => look::targets(shared),
        Request::LookShot { target, max } => look::shot(shared, target, max),
        Request::LookTap { target, x, y } => look::act(shared, target, LookAct::Tap { x, y }),
        Request::LookScroll { target, dx, dy } => look::act(shared, target, LookAct::Scroll { dx, dy }),
        Request::LookText { target, text } => look::act(shared, target, LookAct::Text(text)),
        Request::LookKey { target, key } => look::act(shared, target, LookAct::Key(key)),
        Request::LookNav { target, nav } => look::act(shared, target, LookAct::Nav(nav)),
        Request::NotePicture { note, max } => notes::picture(shared, note, max),
        Request::NotesClear => notes::clear(shared),
        // These are done above, for the phone that asks.
        Request::Hello { .. }
        | Request::Watch
        | Request::Forget
        | Request::TermOpen { .. }
        | Request::TermClose { .. }
        | Request::AgentOpen { .. }
        | Request::AgentClose { .. }
        | Request::AgentOlder { .. }
        | Request::AgentSub { .. }
        | Request::AgentSubClose { .. }
        | Request::GitWatch { .. }
        | Request::GitUnwatch { .. }
        | Request::FindingsWatch
        | Request::FindingsUnwatch
        | Request::CouncilWatch { .. }
        | Request::CouncilUnwatch { .. }
        | Request::CouncilTurns { .. }
        | Request::CouncilThing { .. }
        | Request::CouncilAct { .. }
        | Request::LookWatch { .. }
        | Request::LookUnwatch { .. }
        | Request::NotesWatch
        | Request::UploadBegin { .. }
        | Request::UploadChunk { .. }
        | Request::UploadEnd { .. }
        | Request::UploadCancel { .. }
        | Request::Unknown => Err("this NyX does not know the request".into()),
    }
}

/// Where the phone is, and what the host does there.
pub(crate) fn welcome(visit: &Visit) -> Result<Value, String> {
    let has = visit.shared.host.features();
    let limits = UploadLimits::of(has);
    let features = has.iter().map(|feature| feature.to_string()).collect();
    serde_json::to_value(Welcome { features, limits, ..visit.shared.welcome.clone() }).map_err(|error| error.to_string())
}
