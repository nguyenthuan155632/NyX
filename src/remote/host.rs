//! What the server of the remote asks of the app, carried to the thread of the
//! windows. The server calls this on threads of its own; the app never waits
//! for one of them here.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant, SystemTime};

use nyx_remote::{
    AgentAnswer, AgentCommands, AgentGone, AgentPage, AgentTarget, AgentView, CloseAnswer, Closing, CommitAnswer, FileDiff, FindingLines, FindingMark, GitDiscarded, GitRefusal, GitStatus, Host, LookAct, LookKind, LookOffer, LookTarget, Mime, Notice,
    NewSession, Picture, Repo, Review, SessionOptions, Shot, Size, StepDetail, TabCloseAnswer, TermGone,
    TermHistory, TermInput, TermScreen, Upload, Usage as Used, Workspace, Workspaces, feature,
};

use super::asking::{self, Taker, Wait};
use super::front::Look;
use super::look::{self, Sight};
use super::prompts;
use super::repos::{self, Repos};
use super::reviews::{Checks, Known};
use super::route::Way;
use crate::agents::NOBODY;
use crate::agents::commands::{At, Cache};
use crate::agents::talks::Talks;
use super::screen::Screens;
use super::sessions::{Open, Session};
use super::uploads::{PICTURES_OFF, Sent, Uploads};
use super::usage::Usage;
use super::workspaces::looking::Looking;
use crate::instance::{self, BUSY, QUITTING};

/// For the thread of the windows.
pub enum Event {
    /// A phone is to be shown what there is.
    Workspace(SyncSender<Workspace>),
    /// A phone asks for something. With when that was: see `too_late`.
    NewTab { window: u64, asked: Instant, reply: Reply },
    /// What a new session can be made of.
    Open(SyncSender<Open>),
    /// What the transcripts of agents say they run with, for those that do not say it
    /// themselves: a phone was offered it.
    Models(Vec<(nyx_agents::Agent, String)>),
    /// A folder with projects that a person named on a phone. It was looked at.
    WorkspaceAdd { path: PathBuf, asked: Instant, reply: Reply },
    /// The one with this id is to go again.
    WorkspaceRemove { workspace: String, asked: Instant, reply: Reply },
    /// A tab with this in it, whose pane is the answer.
    NewSession { window: u64, session: Session, asked: Instant, reply: SyncSender<Result<u64, String>> },
    RenameTab { tab: u64, name: String, asked: Instant, reply: Reply },
    /// `listed` stands for what the phone was told that runs there: see `super::losses`.
    CloseTab { tab: u64, force: bool, listed: Option<String>, asked: Instant, reply: SyncSender<Result<Closing<TabCloseAnswer>, String>> },
    Answer { pane: u64, text: String, asked: Instant, reply: Reply },
    AgentAnswer { pane: u64, ask: String, answer: AgentAnswer, asked: Instant, reply: Reply },
    /// Which agent is in a pane, and where it works.
    AgentAt { pane: u64, reply: SyncSender<Result<At, String>> },
    AgentReply { pane: u64, text: String, asked: Instant, reply: Reply },
    /// Another one like it in a new tab, whose pane is the answer. `read`: what its
    /// transcript says it runs with.
    AgentLike { pane: u64, read: Option<nyx_agents::Info>, asked: Instant, reply: SyncSender<Result<u64, String>> },
    /// Whether phones may send pictures and files.
    Pictures(SyncSender<bool>),
    /// Pictures and files for the agent in a pane, with what the person says of them.
    AgentPictures { pane: u64, pictures: Vec<Sent>, text: String, asked: Instant, reply: Reply },
    /// The path of one, for the terminal of a pane.
    PastePicture { pane: u64, picture: Sent, asked: Instant, reply: Reply },
    Input { pane: u64, input: TermInput, asked: Instant, reply: Reply },
    Split { pane: u64, right: bool, asked: Instant, reply: Reply },
    Close { pane: u64, force: bool, listed: Option<String>, asked: Instant, reply: SyncSender<Result<Closing<CloseAnswer>, String>> },
    /// The folders of the open tabs.
    Folders(SyncSender<Vec<PathBuf>>),
    /// A phone changed something in the repository with this top folder.
    Repo(PathBuf),
    Reviews(SyncSender<Known>),
    Mark { finding: String, mark: FindingMark, asked: Instant, reply: Reply },
    /// Which agents can take a request.
    Targets(SyncSender<Vec<AgentTarget>>),
    /// A request for the agent in a pane.
    /// With `rests` only for one that has nothing to do.
    Request { pane: u64, text: String, rests: bool, asked: Instant, reply: Reply },
    /// The agents there are, those that have nothing to do first.
    Takers(SyncSender<Vec<Taker>>),
    /// What there is to look at.
    Offers(SyncSender<Vec<LookOffer>>),
    /// What a picture is made of.
    Look { target: LookTarget, asked: Instant, reply: SyncSender<Result<Sight, String>> },
    /// Whether it may still be seen, once the picture was taken.
    Seen { target: LookTarget, reply: Reply },
    /// The person does this in a page that they look at.
    Act { target: LookTarget, act: LookAct, asked: Instant, reply: Reply },
    Notice(Notice),
    /// Who has the terminals of the panes.
    Looked(Vec<Look>),
    /// How it is with the way through Tailscale.
    Way(Way),
    /// It is known what became of an answer on its way to an agent.
    Went,
    /// `nyx remote` was run.
    Command(instance::remote::Order, SyncSender<instance::Answer>, Instant),
}

pub type Reply = SyncSender<Result<(), String>>;

/// How long an answer may take to be read by the agent it is for. The other
/// requests have `instance::ANSWER_WAIT`.
pub const TYPING: Duration = Duration::from_secs(6);
/// The same with pictures, each of which the agent reads by itself.
pub const HANDING: Duration = Duration::from_secs(15);
/// The same for a tab with an agent in it, for which a transcript may have to be read
/// first. A phone waits for ten seconds, and would ask for a second one after that.
pub const OPENING: Duration = Duration::from_secs(6);
/// How long a picture may wait for its turn. It changes nothing, and whoever
/// watches would see an error in its place each time NyX has much to do.
pub const SEEING: Duration = Duration::from_secs(6);

/// Whether whoever asked at `asked`, and waits for `limit`, gave up by `now` or
/// is about to: what is done then would be done although it is said to have
/// failed.
pub fn too_late(asked: Instant, limit: Duration, now: Instant) -> bool {
    now.saturating_duration_since(asked) + Duration::from_millis(100) >= limit
}

/// The app, for the server.
pub struct Link {
    send: Box<dyn Fn(Event) -> bool + Send + Sync>,
    over: AtomicBool,
    /// What the panes show, which needs no answer of the app.
    pub screens: Screens,
    /// What the agents and the person say to each other.
    pub talks: Talks,
    /// What can be typed after a `/` to them.
    pub(super) commands: Cache,
    pub repos: Repos,
    /// Where the findings of the reviews are by now.
    pub checks: Checks,
    /// The pictures and files that phones sent.
    uploads: Uploads,
    /// The folders with projects, as they are looked at.
    pub(super) looking: Looking,
    /// How much of their limits the agents have used. The app has it too, also while no phone
    /// is let in.
    usage: Arc<Usage>,
}

/// How often it is seen whether the app is still there to answer.
const LOOKS: Duration = Duration::from_millis(20);

impl Link {
    /// `send` gives an event to the thread of the windows, and says whether it
    /// is still there.
    pub fn new(send: impl Fn(Event) -> bool + Send + Sync + 'static) -> Self {
        Self { send: Box::new(send), over: AtomicBool::new(false), screens: Screens::default(), talks: Talks::default(), commands: Cache::default(), repos: Repos::default(), checks: Checks::default(), uploads: Uploads::default(), looking: Looking::default(), usage: Arc::default() }
    }

    /// The same with what the app knows of the limits of the agents.
    pub fn with_usage(self, usage: Arc<Usage>) -> Self {
        Self { usage, ..self }
    }

    /// Nothing is answered any more: whoever waits hears so at once. Before the
    /// server is stopped, which waits for them.
    pub fn end(&self) {
        self.over.store(true, Ordering::Relaxed);
        self.talks.end();
    }

    pub(super) fn ask<T>(&self, limit: Duration, event: impl FnOnce(SyncSender<T>) -> Event) -> Result<T, String> {
        let (reply, answer) = mpsc::sync_channel(1);
        let until = Instant::now() + limit;
        if self.over.load(Ordering::Relaxed) || !(self.send)(event(reply)) {
            return Err(QUITTING.into());
        }
        loop {
            match answer.recv_timeout(LOOKS) {
                Ok(answer) => return Ok(answer),
                Err(RecvTimeoutError::Disconnected) => return Err(QUITTING.into()),
                Err(RecvTimeoutError::Timeout) if self.over.load(Ordering::Relaxed) => return Err(QUITTING.into()),
                Err(RecvTimeoutError::Timeout) if Instant::now() >= until => return Err(BUSY.into()),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    pub(super) fn tell(&self, event: Event) {
        (self.send)(event);
    }

    fn folders(&self) -> Result<Vec<PathBuf>, String> {
        self.ask(instance::ANSWER_WAIT, Event::Folders)
    }

    fn repo(&self, id: &str) -> Result<nyx_git::Repo, String> {
        self.repos.find(&self.folders()?, id)
    }

    /// Does `work` in the repository called `id`, and has the windows see it.
    fn in_repo<T>(&self, id: &str, work: impl FnOnce(&nyx_git::Repo) -> Result<T, String>) -> Result<T, String> {
        let repo = self.repo(id)?;
        let done = work(&repo);
        (self.send)(Event::Repo(repo.root().into()));
        done
    }

    fn sight(&self, target: LookTarget) -> Result<Sight, String> {
        let asked = Instant::now();
        self.ask(SEEING, |reply| Event::Look { target, asked, reply })?
    }

    fn takes_pictures(&self) -> Result<(), String> {
        if self.ask(instance::ANSWER_WAIT, Event::Pictures)? { Ok(()) } else { Err(PICTURES_OFF.into()) }
    }

    fn takers(&self) -> Result<Vec<Taker>, String> {
        self.ask(instance::ANSWER_WAIT, Event::Takers)
    }

    /// Hands `text` to the agent in `pane`, which begins with it at once.
    fn request(&self, pane: u64, text: String, rests: bool) -> Result<(), String> {
        let asked = Instant::now();
        self.ask(TYPING, |reply| Event::Request { pane, text, rests, asked, reply })?
    }

    /// Hands what `text` makes of `review` to the agent that started it, or else
    /// to one in its repository; `text` is told which of the two.
    fn to_reviewer(&self, known: &Known, review: &nyx_review::Review, text: impl FnOnce(bool) -> String) -> Result<(), String> {
        let takers = self.takers()?;
        let own = known.panes.get(&review.id);
        let (taker, own) = match takers.iter().find(|taker| own == Some(&taker.pane)) {
            Some(own) => (asking::choose([own])?, true),
            None => {
                let id = repos::id(Path::new(&review.root));
                // It is known by its id once it was looked for.
                self.repos.ids(&known.dirs);
                (asking::choose(self.repos.takers(&id, &takers))?, false)
            }
        };
        self.request(taker.pane, text(own), true)
    }

    fn reviews(&self) -> Result<Known, String> {
        self.ask(instance::ANSWER_WAIT, Event::Reviews)
    }
}

const NOT_KEPT: &str = "NyX does not keep what a repair changed: the changes of the repository have it";
const NO_NEW_AGENT: &str = "NyX cannot start an agent: choose one that runs";
const UNSTAGED: &str = "nothing is staged: stage the files for the commit first";
/// How long an agent may take for a commit message. The phone waits for ten
/// minutes.
const WRITES: Duration = Duration::from_secs(585);

impl Host for Link {
    fn workspace(&self) -> Result<Workspace, String> {
        self.ask(instance::ANSWER_WAIT, Event::Workspace)
    }

    fn new_tab(&self, window: u64) -> Result<(), String> {
        let asked = Instant::now();
        self.ask(instance::ANSWER_WAIT, |reply| Event::NewTab { window, asked, reply })?
    }

    fn session_options(&self) -> Result<SessionOptions, String> {
        self.session_options_now()
    }

    fn new_session(&self, new: &NewSession) -> Result<u64, String> {
        self.start_session(new)
    }

    fn workspaces(&self) -> Result<Workspaces, String> {
        self.workspaces_now()
    }

    fn workspace_add(&self, path: &str) -> Result<Workspaces, String> {
        self.add_workspace(path)
    }

    fn workspace_remove(&self, workspace: &str) -> Result<Workspaces, String> {
        self.remove_workspace(workspace)
    }

    /// Waits for the vendors of the agents, so never for the thread of the windows.
    fn usage(&self, fresh: bool, gone: &(dyn Fn() -> bool + Sync)) -> Result<Used, String> {
        let used = self.usage.told(fresh, &|| gone() || self.over.load(Ordering::Relaxed));
        if self.over.load(Ordering::Relaxed) { Err(QUITTING.into()) } else { Ok(used) }
    }

    fn rename_tab(&self, tab: u64, name: &str) -> Result<(), String> {
        let (asked, name) = (Instant::now(), name.to_string());
        self.ask(instance::ANSWER_WAIT, |reply| Event::RenameTab { tab, name, asked, reply })?
    }

    fn close_tab(&self, tab: u64, force: bool, listed: Option<&str>) -> Result<Closing<TabCloseAnswer>, String> {
        let (asked, listed) = (Instant::now(), listed.map(Into::into));
        self.ask(instance::ANSWER_WAIT, |reply| Event::CloseTab { tab, force, listed, asked, reply })?
    }

    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        let (asked, text) = (Instant::now(), self.said(pane, text)?);
        self.ask(TYPING, |reply| Event::Answer { pane, text, asked, reply })?
    }

    fn features(&self) -> &'static [&'static str] {
        &[feature::TERM, feature::TERM_PICTURES, feature::AGENT, feature::AGENT_LIKE, feature::AGENT_NOTES, feature::NEW_SESSION, feature::WORKSPACES, feature::USAGE, feature::TAB_MENU, feature::GIT, feature::GIT_DISCARD, feature::FINDINGS, feature::LOOK, feature::UPLOAD, feature::UPLOAD_FILES]
    }

    fn term_screen(&self, pane: u64) -> Result<TermScreen, TermGone> {
        self.screens.screen(pane)
    }

    fn term_history(&self, pane: u64, before: u64, count: u32) -> Result<TermHistory, String> {
        self.screens.history(pane, before, count)
    }

    fn term_picture(&self, pane: u64, picture: &str, max: u32) -> Result<Picture, String> {
        self.screens.picture(pane, picture, max)
    }

    fn term_input(&self, pane: u64, input: TermInput) -> Result<(), String> {
        let asked = Instant::now();
        self.ask(instance::ANSWER_WAIT, |reply| Event::Input { pane, input, asked, reply })?
    }

    /// The pane has one size, and a window on the Mac that it fills.
    fn term_resize(&self, _pane: u64, _cols: u32, _rows: u32) -> Result<(), String> {
        Err("The pane keeps the size it has on the Mac".into())
    }

    fn pane_split(&self, pane: u64, right: bool) -> Result<(), String> {
        let asked = Instant::now();
        self.ask(instance::ANSWER_WAIT, |reply| Event::Split { pane, right, asked, reply })?
    }

    fn pane_close(&self, pane: u64, force: bool, listed: Option<&str>) -> Result<Closing<CloseAnswer>, String> {
        let (asked, listed) = (Instant::now(), listed.map(Into::into));
        self.ask(instance::ANSWER_WAIT, |reply| Event::Close { pane, force, listed, asked, reply })?
    }

    fn agent_view(&self, pane: u64) -> Result<AgentView, AgentGone> {
        self.talks.view(pane)
    }

    fn agent_older(&self, pane: u64, before: &str, count: u32) -> Result<AgentPage, String> {
        self.talks.older(pane, None, before, count)
    }

    fn agent_detail(&self, pane: u64, item: &str) -> Result<StepDetail, String> {
        self.talks.detail(pane, None, item)
    }

    fn agent_picture(&self, pane: u64, item: &str, picture: &str, max: u32) -> Result<Picture, String> {
        self.talks.picture(pane, None, item, picture, max)
    }

    fn agent_sub(&self, pane: u64, item: &str) -> Result<AgentView, AgentGone> {
        self.talks.sub(pane, item)
    }

    fn agent_sub_older(&self, pane: u64, sub: &str, before: &str, count: u32) -> Result<AgentPage, String> {
        self.talks.older(pane, Some(sub), before, count)
    }

    fn agent_sub_detail(&self, pane: u64, sub: &str, item: &str) -> Result<StepDetail, String> {
        self.talks.detail(pane, Some(sub), item)
    }

    fn agent_sub_picture(&self, pane: u64, sub: &str, item: &str, picture: &str, max: u32) -> Result<Picture, String> {
        self.talks.picture(pane, Some(sub), item, picture, max)
    }

    fn agent_reply(&self, pane: u64, text: &str) -> Result<(), String> {
        let (asked, text) = (Instant::now(), self.said(pane, text)?);
        self.ask(TYPING, |reply| Event::AgentReply { pane, text, asked, reply })?
    }

    fn agent_commands(&self, pane: u64) -> Result<AgentCommands, String> {
        let at = self.ask(instance::ANSWER_WAIT, |reply| Event::AgentAt { pane, reply })??;
        Ok(self.commands.of(at.place().ok_or(NOBODY)?).told())
    }

    fn upload_begins(&self) -> Result<(), String> {
        self.takes_pictures()
    }

    /// It may have been turned off while it came.
    fn upload_store(&self, upload: Upload) -> Result<String, String> {
        self.takes_pictures()?;
        self.uploads.store(&upload, SystemTime::now())
    }

    fn agent_reply_with(&self, pane: u64, text: &str, files: &[String]) -> Result<(), String> {
        let (asked, text) = (Instant::now(), self.said(pane, text)?);
        let pictures = files.iter().map(|file| self.uploads.find(file)).collect::<Result<_, _>>()?;
        self.ask(HANDING, |reply| Event::AgentPictures { pane, pictures, text, asked, reply })?
    }

    fn term_paste_file(&self, pane: u64, file: &str) -> Result<(), String> {
        let (asked, picture) = (Instant::now(), self.uploads.find(file)?);
        self.ask(instance::ANSWER_WAIT, |reply| Event::PastePicture { pane, picture, asked, reply })?
    }

    fn agent_answer(&self, pane: u64, ask: &str, answer: AgentAnswer) -> Result<(), String> {
        let (asked, ask) = (Instant::now(), ask.to_string());
        self.ask(TYPING, |reply| Event::AgentAnswer { pane, ask, answer, asked, reply })?
    }

    /// How it was started is not known here.
    fn agent_restart(&self, _pane: u64) -> Result<(), String> {
        Err("NyX cannot start an agent again: start it in the terminal".into())
    }

    fn agent_like(&self, pane: u64) -> Result<u64, String> {
        // Reading can take a moment, and whoever asked waits for that as well.
        let asked = Instant::now();
        let read = self.talks.runs_with(pane);
        self.ask(OPENING.saturating_sub(asked.elapsed()), |reply| Event::AgentLike { pane, read, asked, reply })?
    }

    fn git_repos(&self) -> Result<Vec<Repo>, String> {
        Ok(self.repos.list(&self.folders()?, &self.takers()?))
    }

    fn git_status(&self, repo: &str) -> Result<GitStatus, String> {
        repos::status(&self.repo(repo)?)
    }

    /// Nothing is kept: a status is always read.
    fn git_refresh(&self, repo: &str) -> Result<(), String> {
        self.repo(repo).map(drop)
    }

    fn git_diff(&self, repo: &str, path: &str, staged: bool) -> Result<FileDiff, String> {
        repos::diff(&self.repo(repo)?, path, staged)
    }

    fn git_stage(&self, repo: &str, paths: &[String]) -> Result<(), String> {
        self.in_repo(repo, |repo| repos::stage(repo, paths, true))
    }

    fn git_unstage(&self, repo: &str, paths: &[String]) -> Result<(), String> {
        self.in_repo(repo, |repo| repos::stage(repo, paths, false))
    }

    fn git_discard(&self, repo: &str, paths: &[String]) -> Result<GitDiscarded, String> {
        self.in_repo(repo, |repo| repos::discard(repo, paths))
    }

    fn git_undo_discard(&self, repo: &str, undo: &str) -> Result<(), String> {
        self.in_repo(repo, |repo| repos::undo_discard(repo, undo))
    }

    fn git_commit(&self, repo: &str, message: &str) -> Result<CommitAnswer, String> {
        self.in_repo(repo, |repo| repos::commit(repo, message))
    }

    /// Takes as long as the agent does: what it answers is the message.
    fn git_write_message(&self, id: &str, gone: &dyn Fn() -> bool) -> Result<String, String> {
        let repo = self.repo(id)?;
        if repo.status().map_err(|why| why.to_string())?.staged.is_empty() {
            return Err(UNSTAGED.into());
        }
        let takers = self.takers()?;
        let here = self.repos.takers(id, &takers);
        // One whose answer NyX can read, before one where the person has to.
        let (read, not): (Vec<_>, Vec<_>) = here.into_iter().partition(|taker| taker.read);
        let pane = asking::choose(read.into_iter().chain(not))?.pane;
        let wait = Wait::new(&self.talks.view(pane), Instant::now());
        self.request(pane, prompts::message(&repo.root().display().to_string()), true)?;
        wait.answer(WRITES, || gone() || self.over.load(Ordering::Relaxed), || self.talks.view(pane))
    }

    fn git_ask_to_mend(&self, id: &str, refusal: &GitRefusal) -> Result<(), String> {
        let repo = self.repo(id)?;
        let takers = self.takers()?;
        let pane = asking::choose(self.repos.takers(id, &takers))?.pane;
        self.request(pane, prompts::mend(&repo.root().display().to_string(), refusal), true)
    }

    fn findings_reviews(&self) -> Result<Vec<Review>, String> {
        let known = self.reviews()?;
        let repos = if known.reviews.is_empty() { Vec::new() } else { self.repos.ids(&known.dirs) };
        Ok(self.checks.list(&known, &repos))
    }

    fn findings_refresh(&self) -> Result<(), String> {
        self.checks.again();
        self.findings_reviews().map(drop)
    }

    fn finding_lines(&self, finding: &str, now: bool) -> Result<FindingLines, String> {
        self.checks.lines(&self.reviews()?, finding, now)
    }

    fn finding_repair_diff(&self, _finding: &str) -> Result<FileDiff, String> {
        Err(NOT_KEPT.into())
    }

    fn finding_mark(&self, finding: &str, mark: FindingMark) -> Result<(), String> {
        let (asked, finding) = (Instant::now(), finding.to_string());
        self.ask(instance::ANSWER_WAIT, |reply| Event::Mark { finding, mark, asked, reply })?
    }

    fn finding_review_again(&self, finding: &str) -> Result<(), String> {
        let known = self.reviews()?;
        let (review, item) = known.finding(finding)?;
        self.to_reviewer(&known, review, |own| prompts::again(review, item, own))
    }

    fn findings_agents(&self) -> Result<Vec<AgentTarget>, String> {
        self.ask(instance::ANSWER_WAIT, Event::Targets)
    }

    fn findings_repair_text(&self, findings: &[String]) -> Result<String, String> {
        self.checks.repair_text(&self.reviews()?, findings)
    }

    fn findings_ask_repair(&self, findings: &[String], pane: Option<u64>, note: Option<&str>) -> Result<(), String> {
        let pane = pane.ok_or(NO_NEW_AGENT)?;
        let request = self.findings_repair_text(findings)?;
        let text = match note.map(str::trim).filter(|note| !note.is_empty()) {
            Some(note) => format!("{note}\n\n{request}"),
            None => request,
        };
        self.request(pane, text, false)
    }

    fn findings_ask_review(&self, pane: Option<u64>, note: Option<&str>) -> Result<(), String> {
        self.request(pane.ok_or(NO_NEW_AGENT)?, prompts::review(note), true)
    }

    fn findings_continue_review(&self, review: &str) -> Result<(), String> {
        let known = self.reviews()?;
        let review = known.review(review)?;
        if review.state != nyx_review::State::Open {
            return Err("this review is finished".into());
        }
        self.to_reviewer(&known, review, |own| prompts::go_on(review, own))
    }

    fn look_targets(&self) -> Result<Vec<LookOffer>, String> {
        self.ask(instance::ANSWER_WAIT, Event::Offers)
    }

    fn look_shot(&self, target: LookTarget, max: u32) -> Result<Shot, String> {
        let sight = self.sight(target)?;
        if target.kind == LookKind::Screen {
            look::screen::allowed(instance::state_dir().map(|dir| dir.join(super::ASKED)).as_deref())?;
        }
        let shot = look::shot(sight, max)?;
        // Something private may have come into it meanwhile.
        self.ask(SEEING, |reply| Event::Seen { target, reply })?.map(|()| shot)
    }

    fn look_act(&self, target: LookTarget, act: LookAct) -> Result<(), String> {
        let asked = Instant::now();
        self.ask(TYPING, |reply| Event::Act { target, act, asked, reply })?
    }

    fn scale(&self, picture: &[u8], _mime: Mime, max: u32) -> Result<Shot, String> {
        let Picture { mime, data, width, height } = crate::picture::scaled(picture, max)?;
        // The server knows these two.
        Ok(Shot { mime, data, width, height, taken: 0, of: Size { width, height } })
    }

    fn notice(&self, what: Notice) {
        (self.send)(Event::Notice(what));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_app_answers_is_what_the_server_gets() {
        let link = Link::new(|event| {
            match event {
                Event::Workspace(reply) => drop(reply.try_send(Workspace::default())),
                Event::NewTab { window, reply, .. } => drop(reply.try_send(Err(format!("no window {window}")))),
                Event::Answer { pane, text, reply, .. } => drop(reply.try_send(if (pane, &*text) == (3, "yes") { Ok(()) } else { Err("no".into()) })),
                Event::Input { pane, input, reply, .. } => drop(reply.try_send(if (pane, input) == (3, TermInput::Type("ls".into())) { Ok(()) } else { Err("no".into()) })),
                Event::AgentLike { pane, reply, .. } => drop(reply.try_send(if pane == 3 { Ok(12) } else { Err(NOBODY.into()) })),
                Event::RenameTab { tab, name, reply, .. } => drop(reply.try_send(if (tab, &*name) == (5, "Shop") { Ok(()) } else { Err("no".into()) })),
                Event::CloseTab { force, reply, .. } => drop(reply.try_send(if force { Ok(TabCloseAnswer::Closed.into()) } else { Err("no".into()) })),
                Event::Split { pane, right, reply, .. } => drop(reply.try_send(if (pane, right) == (3, true) { Ok(()) } else { Err("no".into()) })),
                Event::Close { force, listed, reply, .. } => drop(reply.try_send(Ok(if force { CloseAnswer::Closed.into() } else { Closing { answer: CloseAnswer::Running { command: None }, listed } }))),
                _ => {}
            }
            true
        });
        assert_eq!(link.term_input(3, TermInput::Type("ls".into())), Ok(()));
        assert_eq!((link.pane_split(3, true), link.pane_split(3, false)), (Ok(()), Err("no".into())));
        assert_eq!((link.pane_close(3, true, None), link.pane_close(3, false, Some("as before"))), (Ok(CloseAnswer::Closed.into()), Ok(Closing { answer: CloseAnswer::Running { command: None }, listed: Some("as before".into()) })));
        assert_eq!((link.rename_tab(5, "Shop"), link.rename_tab(5, "")), (Ok(()), Err("no".into())));
        assert_eq!((link.close_tab(5, true, None), link.close_tab(5, false, None)), (Ok(TabCloseAnswer::Closed.into()), Err("no".into())));
        assert_eq!((link.agent_like(3), link.agent_like(4)), (Ok(12), Err(NOBODY.into())));
        assert_eq!(link.term_screen(3), Err(TermGone::Closed), "no pane was named");
        assert!(link.term_history(3, 9, 9).is_err() && link.term_resize(3, 80, 24).is_err());
        assert_eq!(link.workspace(), Ok(Workspace::default()));
        assert_eq!(link.new_tab(9), Err("no window 9".into()));
        assert_eq!(link.answer(3, "yes"), Ok(()));
    }

    #[test]
    fn an_app_that_is_gone_or_quits_is_said_to() {
        assert_eq!(Link::new(|_| false).workspace(), Err(QUITTING.into()));
        assert_eq!(Link::new(|_| true).new_tab(1), Err(QUITTING.into()), "the question was dropped");
        // It holds the question and never answers, and then it quits.
        let held = Arc::new(std::sync::Mutex::new(Vec::new()));
        let keep = held.clone();
        let link = Arc::new(Link::new(move |event| {
            keep.lock().unwrap().push(event);
            true
        }));
        let (waits, began) = (link.clone(), Instant::now());
        let waiting = std::thread::spawn(move || waits.answer(1, "x"));
        while held.lock().unwrap().is_empty() {
            std::thread::yield_now();
        }
        link.end();
        assert_eq!(waiting.join().unwrap(), Err(QUITTING.into()));
        assert!(began.elapsed() < TYPING, "without waiting for the time that is left");
        assert_eq!(link.workspace(), Err(QUITTING.into()));
    }

    #[test]
    fn a_picture_waits_while_the_app_has_much_to_do() {
        let link = Link::new(|event| {
            if let Event::Look { reply, .. } = event {
                std::thread::spawn(move || {
                    std::thread::sleep(instance::ANSWER_WAIT + Duration::from_millis(200));
                    let _ = reply.try_send(Err("its turn".into()));
                });
            }
            true
        });
        assert_eq!(link.look_shot(LookTarget::window(1), 100).err().as_deref(), Some("its turn"));
    }

    /// A page may take seconds for its picture.
    #[test]
    fn a_picture_that_may_not_be_seen_by_the_time_it_is_there_is_not_sent() {
        for still in [Ok(()), Err(look::KEPT_IN.to_string())] {
            let says = still.clone();
            let link = Link::new(move |event| {
                match event {
                    Event::Look { reply, .. } => {
                        let (send, picture) = mpsc::sync_channel(1);
                        let png = nyx_sight::Image { width: 2, height: 2, rgb: vec![9; 12] }.to_png().unwrap();
                        send.send(Some(crate::webview::browser::Taken::Png(png.into()))).unwrap();
                        let _ = reply.try_send(Ok(Sight::Page { size: (2.0, 2.0), picture }));
                    }
                    Event::Seen { reply, .. } => drop(reply.try_send(says.clone())),
                    _ => {}
                }
                true
            });
            for target in [LookTarget::pane(1), LookTarget::window(1)] {
                assert_eq!(link.look_shot(target, 100).map(drop), still);
            }
        }
    }

    #[test]
    fn what_was_asked_too_long_ago_is_not_done() {
        let asked = Instant::now();
        let late = |ms| too_late(asked, instance::ANSWER_WAIT, asked + Duration::from_millis(ms));
        assert_eq!((late(0), late(1800), late(1900), late(5000)), (false, false, true, true));
    }
}
