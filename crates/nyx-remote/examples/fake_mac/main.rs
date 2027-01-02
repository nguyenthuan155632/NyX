//! A Mac that is not NyX, to try the app for the phone with: a small workspace
//! that changes by itself, with an agent that asks something now and then,
//! terminals that echo what is typed and show pictures (`pictures`), changed files, a review, a page to look at,
//! notes with a picture, and a folder for the pictures and files that a phone sends.
//! With `--bare` it has only the workspace, as a NyX of before would, and with
//! `--pictures-only` it takes no other files.
//!
//! ```text
//! cargo run -p nyx-remote --example fake_mac -- [--tailscale] [--bare] [--pictures-only] [port] [name]
//! ```
//!
//! Without the flag only a debug build of the app reaches it: from the emulator,
//! or from a phone behind `adb reverse tcp:47601 tcp:47601`. With it, phones of
//! the same tailnet do: Tailscale forwards the port to it until it ends.
//!
//! It says what happens on its output, and takes commands on its input:
//! `open` and `close` for pairing, `devices`, `note` for one more, `takeback` for the last
//! of what waits while the agent works, as if it was edited at the Mac, `usage` to sign Codex out or in again, for what is said
//! of its limits, `council` to have its two agents word anew what they do not agree on, and `quit`. The paired phones are kept in the folder for temporary files,
//! so they stay paired when it is started again.

mod album;
mod asides;
mod changes;
mod commands;
mod council;
mod gallery;
mod helper;
mod projects;
mod sessions;
mod shell;
mod sights;
mod talk;
mod usage;

use std::collections::BTreeMap;
use std::io::{self, BufRead};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use nyx_remote::{
    AgentAnswer, AgentAsk, AgentChange, AgentCommands, AgentGone, AgentPage, AgentStatus, AgentTarget, AgentView, CloseAnswer, Closing, CommitAnswer, CouncilAnswer, DeviceId, FileDiff, FindingLines,
    FindingMark, GitDiscarded, GitRefusal, GitStatus, Host, Kind, Layout, LookAct, LookOffer, LookTarget, NewSession, Note, Notice, Options, Pane, Picture, Repo, Review, Server, SessionOptions, Shot, State, StepDetail, Tab, TabCloseAnswer, TermColor, TermGone,
    TermHistory, TermInput, TermScreen, TermStatus, Upload, Usage, Window, Workspace, Workspaces, feature, pairing_link,
};

use album::Album;
use changes::{Changes, Reviews};
use sessions::word;
use shell::{Outcome, Shell, run};
use sights::{PAGE, Sights};
use talk::{Said, Sent, Talk};

/// Not the one of NyX, which may be running beside this.
const PORT: u16 = 47601;
const TAILSCALE: &str = "/Applications/Tailscale.app/Contents/MacOS/Tailscale";
const AGENT: u64 = 11;
/// Prints all the time.
const SERVER: u64 = 12;
/// How long the agent takes for what it is asked beside its work.
const REPAIR: Duration = Duration::from_secs(4);

/// What wakes the main thread.
// There are only ever a few of them.
#[allow(clippy::large_enum_variant)]
enum Wake {
    Changed,
    Term(u64),
    Gone(u64),
    Agent(AgentChange),
    /// The subagent of this step.
    Sub(String, AgentChange),
    Git(String),
    Findings,
    Look,
    Council,
    Notice(Notice),
    Command(String),
}

struct FakeMac {
    features: &'static [&'static str],
    workspace: Mutex<Workspace>,
    shells: Mutex<BTreeMap<u64, Shell>>,
    talk: Mutex<Talk>,
    started: sessions::Started,
    projects: projects::Projects,
    meter: usage::Meter,
    council: council::Council,
    /// To the agent.
    said: Mutex<Sender<Said>>,
    changes: Mutex<Changes>,
    reviews: Arc<Mutex<Reviews>>,
    sights: Mutex<Sights>,
    album: Mutex<Album>,
    wake: Mutex<Sender<Wake>>,
}

impl FakeMac {
    fn wake(&self, wake: Wake) {
        let _ = self.wake.lock().unwrap().send(wake);
    }

    fn with_pane<T>(&self, id: u64, change: impl FnOnce(&mut Pane) -> T) -> Option<T> {
        let mut workspace = self.workspace.lock().unwrap();
        let mut panes = workspace.windows.iter_mut().flat_map(|w| &mut w.tabs).flat_map(|t| &mut t.panes);
        panes.find(|pane| pane.id == id).map(change)
    }

    /// Its subagent of the step `item` did something.
    fn sub(&self, item: &str, change: AgentChange) {
        self.wake(Wake::Sub(item.into(), change));
    }

    /// Change the agent, in its conversation and in the workspace.
    fn agent(&self, change: AgentChange) {
        let (ask, status, info) = {
            let mut talk = self.talk.lock().unwrap();
            talk.apply(&change);
            (talk.ask().cloned(), talk.status().clone(), talk.short_info())
        };
        let state = match status {
            AgentStatus::Waiting => State::Waiting,
            AgentStatus::Working { .. } => State::Working,
            AgentStatus::Finished => State::Finished,
            _ => State::Idle,
        };
        let question = ask.as_ref().map(|ask| match ask {
            AgentAsk::Permission(ask) => ask.question.clone(),
            AgentAsk::Choice(ask) => ask.question.clone(),
        });
        self.with_pane(AGENT, |pane| {
            if pane.state != state {
                pane.since = Some(now());
            }
            // A Mac without the conversation knows a question by its words alone.
            let ask = ask.filter(|_| self.features.contains(&feature::AGENT));
            (pane.state, pane.question, pane.ask, pane.info) = (state, question, ask, info);
        });
        self.wake(Wake::Agent(change));
        self.wake(Wake::Changed);
    }

    fn say(&self, said: Said) -> Result<(), String> {
        self.said.lock().unwrap().send(said).map_err(|_| "the agent is gone".into())
    }

    /// Take a pane out of its tab, and the tab with the last of them.
    fn remove(&self, id: u64) {
        let mut workspace = self.workspace.lock().unwrap();
        for window in &mut workspace.windows {
            for tab in &mut window.tabs {
                tab.panes.retain(|pane| pane.id != id);
                if let Some(layout) = without(&tab.layout, id) {
                    tab.layout = layout;
                }
            }
            window.tabs.retain(|tab| !tab.panes.is_empty());
        }
        drop(workspace);
        self.shells.lock().unwrap().remove(&id);
        self.wake(Wake::Gone(id));
        self.wake(Wake::Changed);
    }

    fn free_id(&self) -> u64 {
        let workspace = self.workspace.lock().unwrap();
        let panes = workspace.windows.iter().flat_map(|w| &w.tabs).flat_map(|t| &t.panes);
        panes.map(|pane| pane.id).max().unwrap_or(0).max(100) + 1
    }
}

fn without(layout: &Layout, id: u64) -> Option<Layout> {
    match layout {
        Layout::Pane { pane } => (*pane != id).then(|| layout.clone()),
        Layout::Split { vertical, ratio, first, second } => match (without(first, id), without(second, id)) {
            (Some(first), Some(second)) => Some(Layout::Split { vertical: *vertical, ratio: *ratio, first: Box::new(first), second: Box::new(second) }),
            (one, other) => one.or(other),
        },
    }
}

fn beside(layout: &Layout, id: u64, right: bool, new: u64) -> Layout {
    match layout {
        Layout::Pane { pane } if *pane == id => {
            Layout::Split { vertical: right, ratio: 0.5, first: Box::new(layout.clone()), second: Box::new(Layout::Pane { pane: new }) }
        }
        Layout::Pane { .. } => layout.clone(),
        Layout::Split { vertical, ratio, first, second } => Layout::Split {
            vertical: *vertical,
            ratio: *ratio,
            first: Box::new(beside(first, id, right, new)),
            second: Box::new(beside(second, id, right, new)),
        },
    }
}

const NO_PANE: &str = "there is no such pane";

impl Host for FakeMac {
    fn workspace(&self) -> Result<Workspace, String> {
        Ok(self.workspace.lock().unwrap().clone())
    }

    fn new_tab(&self, window: u64) -> Result<(), String> {
        println!("request: new tab in window {window}");
        let id = self.free_id();
        {
            let mut workspace = self.workspace.lock().unwrap();
            let window = workspace.windows.iter_mut().find(|w| w.id == window).ok_or_else(|| format!("there is no window {window}"))?;
            window.tabs.push(tab(id, "New tab", "~", None, Layout::Pane { pane: id }, vec![pane(id, "shell", Kind::Shell, State::Idle, None)]));
        }
        self.shells.lock().unwrap().insert(id, Shell::new("~"));
        self.wake(Wake::Changed);
        Ok(())
    }

    fn session_options(&self) -> Result<SessionOptions, String> {
        println!("request: what a session can be made of");
        Ok(sessions::options(&self.projects))
    }

    fn workspaces(&self) -> Result<Workspaces, String> {
        println!("request: the folders with projects");
        Ok(self.projects.all())
    }

    fn workspace_add(&self, path: &str) -> Result<Workspaces, String> {
        println!("request: add the projects in {path:?}");
        self.projects.add(path)
    }

    fn workspace_remove(&self, workspace: &str) -> Result<Workspaces, String> {
        println!("request: take out the projects of {workspace}");
        self.projects.remove(workspace)
    }

    fn usage(&self, fresh: bool, _gone: &(dyn Fn() -> bool + Sync)) -> Result<Usage, String> {
        println!("request: how much is used, anew: {fresh}");
        Ok(self.meter.told(fresh))
    }

    fn councils(&self) -> Result<Vec<Value>, String> {
        Ok(self.council.entries())
    }

    fn council(&self, council: &str, branch: Option<&str>) -> Result<Value, String> {
        self.council.whole(council, branch)
    }

    fn council_turns(&self, council: &str, branch: Option<&str>, decision: &str, before: Option<u64>, count: u32) -> Result<Value, String> {
        println!("request: {count} turns about {decision:?} before {before:?}");
        self.council.turns(council, branch, decision, before, count)
    }

    fn council_thing(&self, council: &str, branch: Option<&str>, id: &str, from: u64, max: u32) -> Result<Value, String> {
        println!("request: {id} of the Council from byte {from}");
        self.council.thing(council, branch, id, from, max)
    }

    fn council_act(&self, _device: DeviceId, council: &str, body: &Value) -> Result<CouncilAnswer, String> {
        let answer = self.council.act(council, body);
        println!("request: {body} in the Council: {answer:?}");
        self.wake(Wake::Council);
        answer
    }

    fn new_session(&self, new: &NewSession) -> Result<u64, String> {
        println!("request: {new:?}");
        self.start(new)
    }

    fn rename_tab(&self, tab: u64, name: &str) -> Result<(), String> {
        println!("request: call tab {tab} {name:?}");
        self.rename(tab, name)
    }

    fn close_tab(&self, tab: u64, force: bool, listed: Option<&str>) -> Result<Closing<TabCloseAnswer>, String> {
        println!("request: close tab {tab}, by force: {force}, as listed: {listed:?}");
        self.close(tab, force, listed)
    }

    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        println!("request: answer {text:?} into pane {pane}");
        if pane != AGENT || self.talk.lock().unwrap().ask().is_none() {
            return Err(format!("pane {pane} does not wait for an answer"));
        }
        self.say(Said::Text(text.into(), Sent::default()))
    }

    fn features(&self) -> &'static [&'static str] {
        self.features
    }

    fn term_screen(&self, pane: u64) -> Result<TermScreen, TermGone> {
        self.shells.lock().unwrap().get(&pane).map(Shell::screen).ok_or(TermGone::Closed)
    }

    fn term_history(&self, pane: u64, before: u64, count: u32) -> Result<TermHistory, String> {
        println!("request: {count} lines above {before} of pane {pane}");
        self.shells.lock().unwrap().get(&pane).map(|shell| shell.history(before, count)).ok_or_else(|| NO_PANE.into())
    }

    fn term_picture(&self, pane: u64, picture: &str, max: u32) -> Result<Picture, String> {
        println!("request: {picture} of pane {pane} at {max}");
        self.shells.lock().unwrap().get(&pane).ok_or(NO_PANE)?.picture(picture, max)
    }

    fn term_input(&self, pane: u64, input: TermInput) -> Result<(), String> {
        println!("request: {input:?} into pane {pane}");
        let outcome = {
            let mut shells = self.shells.lock().unwrap();
            shells.get_mut(&pane).ok_or(NO_PANE)?.input(input)
        };
        if outcome == Outcome::Exit { self.remove(pane) } else { self.wake(Wake::Term(pane)) }
        Ok(())
    }

    fn term_resize(&self, _: u64, _: u32, _: u32) -> Result<(), String> {
        Err("the window on the Mac decides the size".into())
    }

    fn pane_split(&self, at: u64, right: bool) -> Result<(), String> {
        println!("request: split pane {at}");
        let id = self.free_id();
        {
            let mut workspace = self.workspace.lock().unwrap();
            let mut tabs = workspace.windows.iter_mut().flat_map(|w| &mut w.tabs);
            let tab = tabs.find(|tab| tab.panes.iter().any(|pane| pane.id == at)).ok_or(NO_PANE)?;
            tab.layout = beside(&tab.layout, at, right, id);
            tab.panes.push(pane(id, "shell", Kind::Shell, State::Idle, None));
        }
        self.shells.lock().unwrap().insert(id, Shell::new("~"));
        self.wake(Wake::Changed);
        Ok(())
    }

    fn pane_close(&self, pane: u64, force: bool, listed: Option<&str>) -> Result<Closing<CloseAnswer>, String> {
        println!("request: close pane {pane}, by force: {force}, as listed: {listed:?}");
        let running = self.shells.lock().unwrap().get(&pane).ok_or(NO_PANE)?.running.clone();
        let running = if pane == AGENT { Some("agent".into()) } else { running };
        let now = running.clone().map(|command| word(&[command]));
        if now.is_some() && (!force || listed.is_some_and(|listed| now.as_deref() != Some(listed))) {
            return Ok(Closing { listed: now, answer: CloseAnswer::Running { command: running } });
        }
        self.remove(pane);
        Ok(CloseAnswer::Closed.into())
    }

    fn agent_view(&self, pane: u64) -> Result<AgentView, AgentGone> {
        if let Some(view) = self.started.view(pane) {
            return Ok(view);
        }
        // One that `agent_like` started, which says nothing.
        if pane != AGENT && self.with_pane(pane, |pane| pane.kind == Kind::Agent && pane.name == "claude") == Some(true) {
            return Ok(AgentView { status: AgentStatus::Ready, ..AgentView::default() });
        }
        if pane != AGENT || self.with_pane(AGENT, |_| ()).is_none() {
            return Err(AgentGone::Closed);
        }
        Ok(self.talk.lock().unwrap().view())
    }

    fn agent_older(&self, _: u64, before: &str, count: u32) -> Result<AgentPage, String> {
        println!("request: {count} items before {before}");
        Ok(self.talk.lock().unwrap().older(before, count))
    }

    fn agent_detail(&self, _: u64, item: &str) -> Result<StepDetail, String> {
        self.talk.lock().unwrap().detail(item)
    }

    fn agent_sub(&self, _: u64, item: &str) -> Result<AgentView, AgentGone> {
        println!("request: the subagent of {item}");
        self.talk.lock().unwrap().helper(item).map(|helper| helper.view.clone()).ok_or(AgentGone::Closed)
    }

    /// All there is of one is in its view.
    fn agent_sub_older(&self, _: u64, _: &str, _: &str, _: u32) -> Result<AgentPage, String> {
        Ok(AgentPage::default())
    }

    fn agent_sub_detail(&self, _: u64, sub: &str, item: &str) -> Result<StepDetail, String> {
        println!("request: {item} of the subagent of {sub}");
        Ok(StepDetail::Output { text: "src/auth/session.ts:41\nsrc/auth/timeout.test.ts:12".into() })
    }

    fn agent_reply(&self, _: u64, text: &str) -> Result<(), String> {
        println!("request: reply {text:?}");
        self.say(Said::Text(text.into(), Sent::default()))
    }

    fn agent_like(&self, pane: u64) -> Result<u64, String> {
        println!("request: another agent like the one in {pane}");
        if self.with_pane(pane, |pane| pane.kind == Kind::Agent) != Some(true) {
            return Err("there is no agent in this pane".into());
        }
        let id = self.free_id();
        {
            let mut workspace = self.workspace.lock().unwrap();
            let window = workspace.windows.iter_mut().find(|w| w.tabs.iter().any(|t| t.panes.iter().any(|p| p.id == pane))).ok_or(NO_PANE)?;
            let folder = window.tabs.iter().find(|t| t.panes.iter().any(|p| p.id == pane)).and_then(|t| t.folder.clone()).unwrap_or_else(|| "~".into());
            window.tabs.push(tab(id, "claude", &folder, None, Layout::Pane { pane: id }, vec![self::pane(id, "claude", Kind::Agent, State::Idle, None)]));
        }
        self.wake(Wake::Changed);
        Ok(id)
    }

    fn agent_commands(&self, pane: u64) -> Result<AgentCommands, String> {
        println!("request: the commands of {pane}");
        if pane == AGENT { Ok(commands::all()) } else { Err("there is no agent in this pane".into()) }
    }

    /// The path of a picture goes with the text, as it does to an agent in a
    /// terminal. That of another file is taken out of it again, as NyX does.
    fn agent_reply_with(&self, _: u64, text: &str, files: &[String]) -> Result<(), String> {
        println!("request: reply {text:?} with {files:?}");
        if self.talk.lock().unwrap().ask().is_some() {
            return Err("the agent asks something now: answer that first".into());
        }
        let (paths, sent) = self.album.lock().unwrap().sent(files)?;
        self.say(Said::Text([paths, vec![text.into()]].concat().join("\n").trim_end().into(), sent))
    }

    fn agent_picture(&self, _: u64, item: &str, picture: &str, max: u32) -> Result<Picture, String> {
        println!("request: {picture} of {item} at {max}");
        self.album.lock().unwrap().picture(picture)
    }

    fn upload_store(&self, upload: Upload) -> Result<String, String> {
        self.album.lock().unwrap().store(upload)
    }

    fn term_paste_file(&self, pane: u64, file: &str) -> Result<(), String> {
        let path = self.album.lock().unwrap().path(file)?;
        self.term_input(pane, TermInput::Paste(path))
    }

    fn agent_answer(&self, _: u64, ask: &str, answer: AgentAnswer) -> Result<(), String> {
        println!("request: {answer:?} to ask {ask}");
        let asked = self.talk.lock().unwrap().ask().is_some_and(|now| match now {
            AgentAsk::Permission(now) => now.id == ask,
            AgentAsk::Choice(now) => now.id == ask,
        });
        if asked { self.say(Said::Answer(answer)) } else { Err("the agent asks something else now".into()) }
    }

    fn git_repos(&self) -> Result<Vec<Repo>, String> {
        Ok(changes::repos())
    }

    fn git_status(&self, repo: &str) -> Result<GitStatus, String> {
        self.changes.lock().unwrap().status(repo)
    }

    fn git_refresh(&self, repo: &str) -> Result<(), String> {
        self.changes.lock().unwrap().status(repo).map(drop)
    }

    fn git_diff(&self, _: &str, path: &str, _: bool) -> Result<FileDiff, String> {
        Ok(changes::diff(path))
    }

    fn git_stage(&self, repo: &str, paths: &[String]) -> Result<(), String> {
        self.changes.lock().unwrap().stage(repo, paths, true)?;
        self.wake(Wake::Git(repo.into()));
        Ok(())
    }

    fn git_unstage(&self, repo: &str, paths: &[String]) -> Result<(), String> {
        self.changes.lock().unwrap().stage(repo, paths, false)?;
        self.wake(Wake::Git(repo.into()));
        Ok(())
    }

    fn git_discard(&self, repo: &str, paths: &[String]) -> Result<GitDiscarded, String> {
        println!("request: discard {paths:?}");
        let done = self.changes.lock().unwrap().discard(repo, paths);
        self.wake(Wake::Git(repo.into()));
        done
    }

    fn git_undo_discard(&self, repo: &str, undo: &str) -> Result<(), String> {
        println!("request: undo the discard {undo}");
        let done = self.changes.lock().unwrap().undo_discard(repo, undo);
        self.wake(Wake::Git(repo.into()));
        done
    }

    fn git_commit(&self, repo: &str, message: &str) -> Result<CommitAnswer, String> {
        println!("request: commit {message:?}");
        let answer = self.changes.lock().unwrap().commit(repo, message);
        self.wake(Wake::Git(repo.into()));
        answer
    }

    fn git_write_message(&self, _: &str, _: &dyn Fn() -> bool) -> Result<String, String> {
        thread::sleep(Duration::from_secs(2));
        Ok("Compare session times in milliseconds\n\nNo session ever ended, as seconds were compared.".into())
    }

    fn git_ask_to_mend(&self, _: &str, refusal: &GitRefusal) -> Result<(), String> {
        self.say(Said::Text(format!("Mend this: {}", refusal.what), Sent::default()))
    }

    fn findings_reviews(&self) -> Result<Vec<Review>, String> {
        Ok(self.reviews.lock().unwrap().list())
    }

    fn findings_refresh(&self) -> Result<(), String> {
        Ok(())
    }

    fn finding_lines(&self, finding: &str, now: bool) -> Result<FindingLines, String> {
        self.reviews.lock().unwrap().lines(finding, now)
    }

    fn finding_repair_diff(&self, _: &str) -> Result<FileDiff, String> {
        Ok(changes::diff("src/auth/session.ts"))
    }

    fn finding_mark(&self, finding: &str, mark: FindingMark) -> Result<(), String> {
        println!("request: {mark:?} {finding}");
        self.reviews.lock().unwrap().mark(finding, mark)?;
        self.wake(Wake::Findings);
        Ok(())
    }

    fn findings_agents(&self) -> Result<Vec<AgentTarget>, String> {
        Ok(changes::agents())
    }

    fn findings_repair_text(&self, findings: &[String]) -> Result<String, String> {
        Ok(format!("Repair these findings: {}", findings.join(", ")))
    }

    fn findings_ask_repair(&self, findings: &[String], pane: Option<u64>, note: Option<&str>) -> Result<(), String> {
        println!("request: repair {findings:?} in {pane:?}, {note:?}");
        self.reviews.lock().unwrap().assign(findings)?;
        self.wake(Wake::Findings);
        let (reviews, wake, findings) = (self.reviews.clone(), self.wake.lock().unwrap().clone(), findings.to_vec());
        thread::spawn(move || {
            thread::sleep(REPAIR);
            reviews.lock().unwrap().repair(&findings);
            let _ = wake.send(Wake::Findings);
        });
        Ok(())
    }

    fn findings_ask_review(&self, pane: Option<u64>, note: Option<&str>) -> Result<(), String> {
        println!("request: review in {pane:?}, {note:?}");
        Ok(())
    }

    fn look_targets(&self) -> Result<Vec<LookOffer>, String> {
        Ok(self.sights.lock().unwrap().targets())
    }

    fn look_shot(&self, target: LookTarget, max: u32) -> Result<Shot, String> {
        self.sights.lock().unwrap().shot(target, max)
    }

    fn look_act(&self, target: LookTarget, act: LookAct) -> Result<(), String> {
        println!("request: {act:?} at {target:?}");
        let title = {
            let mut sights = self.sights.lock().unwrap();
            sights.act(target, act)?;
            sights.title()
        };
        self.with_pane(PAGE, |pane| pane.name = title);
        self.wake(Wake::Changed);
        self.wake(Wake::Look);
        Ok(())
    }

    fn notice(&self, what: Notice) {
        self.wake(Wake::Notice(what));
    }
}

fn main() -> io::Result<()> {
    let (flags, args): (Vec<_>, Vec<_>) = std::env::args().skip(1).partition(|arg| arg.starts_with("--"));
    if let Some(flag) = flags.iter().find(|flag| !["--tailscale", "--bare", "--pictures-only"].contains(&flag.as_str())) {
        return Err(io::Error::other(format!("no flag {flag}: there are --tailscale, --bare and --pictures-only")));
    }
    let has = |name: &str| flags.iter().any(|flag| flag == name);
    let mut args = args.into_iter();
    let port = args.next().map_or(Ok(PORT), |port| port.parse()).map_err(io::Error::other)?;
    let name = args.next().unwrap_or_else(|| "Fake Mac".into());

    let (sender, wakes) = mpsc::channel();
    let (said, hears) = mpsc::channel();
    let host = Arc::new(FakeMac {
        features: match () {
            () if has("--bare") => &[],
            () if has("--pictures-only") => &[feature::TERM, feature::TERM_PICTURES, feature::AGENT, feature::AGENT_LIKE, feature::AGENT_NOTES, feature::NEW_SESSION, feature::WORKSPACES, feature::USAGE, feature::COUNCIL, feature::TAB_MENU, feature::GIT, feature::GIT_DISCARD, feature::FINDINGS, feature::LOOK, feature::UPLOAD],
            () => &[feature::TERM, feature::TERM_PICTURES, feature::AGENT, feature::AGENT_LIKE, feature::AGENT_NOTES, feature::NEW_SESSION, feature::WORKSPACES, feature::USAGE, feature::COUNCIL, feature::TAB_MENU, feature::GIT, feature::GIT_DISCARD, feature::FINDINGS, feature::LOOK, feature::UPLOAD, feature::UPLOAD_FILES],
        },
        workspace: Mutex::new(workspace()),
        shells: Mutex::new(shells()),
        talk: Mutex::new(Talk::new()),
        started: sessions::Started::default(),
        projects: projects::Projects::default(),
        meter: usage::Meter::default(),
        council: council::Council::default(),
        said: Mutex::new(said),
        changes: Mutex::new(Changes::new()),
        reviews: Arc::new(Mutex::new(Reviews::new())),
        sights: Mutex::new(Sights::default()),
        album: Mutex::default(),
        wake: Mutex::new(sender.clone()),
    });
    let store = std::env::temp_dir().join("nyx-fake-mac").join("devices.json");
    println!("paired phones: {}", store.display());
    let options = Options { port, store, mac_name: name.clone(), nyx_version: env!("CARGO_PKG_VERSION").into() };
    let server = Server::start_on_loopback(options, host.clone())?;
    let route = if has("--tailscale") { Some(Route::open(server.port())?) } else { None };
    let hosts = route.as_ref().map_or_else(|| vec!["127.0.0.1".into(), "10.0.2.2".into()], |route| route.hosts.clone());
    println!("{name:?} listens on port {} of 127.0.0.1", server.port());

    let (playing, serving, moving, mac) = (host.clone(), host.clone(), host.clone(), host.clone());
    thread::spawn(move || talk::play(&playing, &hears));
    thread::spawn(move || serve(&serving));
    thread::spawn(move || {
        loop {
            thread::sleep(sights::TICK);
            moving.sights.lock().unwrap().tick();
            moving.wake(Wake::Look);
        }
    });
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            let _ = sender.send(Wake::Command(line));
        }
    });

    server.open_pairing();
    show_code(&server, &hosts, &name);
    show_devices(&server);
    let mut notes = 0;
    send_note(&server, &mut notes);
    for wake in wakes {
        match wake {
            Wake::Changed => server.changed(),
            Wake::Term(pane) => server.term_changed(pane),
            Wake::Gone(pane) => server.term_gone(pane, TermStatus::Closed),
            Wake::Agent(change) => server.agent_changed(AGENT, change),
            Wake::Sub(item, change) => server.agent_sub_changed(AGENT, &item, change),
            Wake::Git(repo) => server.git_changed(&repo),
            Wake::Findings => server.findings_changed(),
            Wake::Council => {
                server.council_changed(council::ID);
                server.councils_changed();
            }
            Wake::Look => {
                server.look_changed(LookTarget::pane(PAGE));
                server.look_changed(LookTarget::window(1));
            }
            Wake::Notice(Notice::Paired { device }) => println!("paired: {:?} as {}", device.name, device.id),
            Wake::Notice(Notice::CodeChanged) => show_code(&server, &hosts, &name),
            Wake::Notice(Notice::DevicesChanged | Notice::PeersChanged) => show_devices(&server),
            Wake::Command(command) => match command.trim() {
                "open" => {
                    server.open_pairing();
                    show_code(&server, &hosts, &name);
                }
                "close" => {
                    server.close_pairing();
                    println!("pairing is closed");
                }
                "devices" => show_devices(&server),
                "note" => send_note(&server, &mut notes),
                "takeback" => drop(mac.say(Said::TakeBack)),
                "usage" => println!("Codex is signed {}", if mac.meter.turn() { "out" } else { "in" }),
                "council" => {
                    println!("the point is {} now", mac.council.go_on());
                    mac.wake(Wake::Council);
                }
                "quit" => break,
                "" => {}
                other => println!("no command {other:?}: open, close, devices, note, takeback, usage, council or quit"),
            },
        }
    }
    server.stop();
    route.map_or(Ok(()), Route::close)
}

/// The agent shows how far it is. `sent` is how often it did.
fn send_note(server: &Server, sent: &mut u32) {
    *sent += 1;
    let text = Some("Two tests still fail in src/auth/session.ts.".into());
    let note = Note { title: format!("Test run {sent}"), text, pane: Some(AGENT), picture: Some(sights::chart(*sent)) };
    match server.show(note) {
        Ok(id) => println!("note: {id}"),
        Err(why) => println!("no note: {why}"),
    }
}

/// The dev server writes its log, until it is stopped.
fn serve(host: &FakeMac) {
    let mut n = 0;
    loop {
        n += 1;
        thread::sleep(Duration::from_millis(1500));
        let mut shells = host.shells.lock().unwrap();
        let Some(shell) = shells.get_mut(&SERVER).filter(|shell| shell.running.is_some()) else { continue };
        let status = if n % 7 == 0 { run("500", TermColor::Ansi { index: 1 }) } else { run("200", TermColor::Ansi { index: 2 }) };
        shell.print(vec![run(&format!("{:>4} ", n), TermColor::Ansi { index: 8 }), run("GET /api/session ", TermColor::Default), status]);
        drop(shells);
        host.wake(Wake::Term(SERVER));
    }
}

fn shells() -> BTreeMap<u64, Shell> {
    BTreeMap::from([(AGENT, Shell::with_pictures("api-server")), (SERVER, Shell::running("api-server", "pnpm dev")), (21, Shell::new("web")), (31, Shell::new("~"))])
}

fn show_code(server: &Server, hosts: &[String], name: &str) {
    let Some(pairing) = server.pairing() else { return };
    println!("code: {}", pairing.code);
    println!("link: {}", pairing_link(hosts, server.port(), &pairing.code, name));
}

fn show_devices(server: &Server) {
    let devices = server.devices();
    let list: Vec<_> = devices.iter().map(|d| format!("{:?} {}{}", d.name, d.id, if d.connected { " (connected)" } else { "" })).collect();
    println!("devices: {}", if list.is_empty() { "none".into() } else { list.join(", ") });
}

/// The way from the tailnet to this program.
struct Route {
    /// Where this machine is in the tailnet: its name, then its address.
    hosts: Vec<String>,
    keeper: Child,
}

impl Route {
    /// Have Tailscale forward `port`. No other route is touched, and one that
    /// has the port already is left alone.
    fn open(port: u16) -> io::Result<Self> {
        let status = tailscale(&["status", "--json"])?;
        let me = &status["Self"];
        let name = me["DNSName"].as_str().unwrap_or_default().trim_end_matches('.');
        let ip = me["TailscaleIPs"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|ip| ip.contains('.'));
        let hosts: Vec<String> = [Some(name), ip].into_iter().flatten().filter(|host| !host.is_empty()).map(Into::into).collect();
        if hosts.is_empty() {
            return Err(io::Error::other("Tailscale is not connected on this Mac"));
        }
        if tailscale(&["serve", "status", "--json"])?["TCP"].get(port.to_string()).is_some() {
            return Err(io::Error::other(format!("Tailscale forwards port {port} already: choose another one")));
        }
        // The shell outlives this program, however that ends, and closes the
        // route once nothing holds its input any more.
        const KEEPER: &str = r#"trap '' INT TERM HUP
"$0" serve --bg "--tcp=$1" "tcp://127.0.0.1:$1" >/dev/null || exit 1
echo open
read -r _
"$0" serve "--tcp=$1" off >/dev/null"#;
        let mut shell = Command::new("/bin/sh");
        shell.args(["-c", KEEPER, TAILSCALE, &port.to_string()]).env("TERM", "dumb").stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut keeper = shell.spawn()?;
        let mut line = String::new();
        if let Some(output) = keeper.stdout.take() {
            io::BufReader::new(output).read_line(&mut line)?;
        }
        if line.trim() != "open" {
            keeper.wait()?;
            return Err(io::Error::other("Tailscale did not forward the port"));
        }
        Ok(Self { hosts, keeper })
    }

    fn close(mut self) -> io::Result<()> {
        drop(self.keeper.stdin.take());
        self.keeper.wait().map(drop)
    }
}

/// What the command line of Tailscale answers, as JSON.
fn tailscale(args: &[&str]) -> io::Result<Value> {
    let output = Command::new(TAILSCALE).args(args).env("TERM", "dumb").stdin(Stdio::null()).output()?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
    }
    serde_json::from_slice(&output.stdout).map_err(io::Error::other)
}

fn workspace() -> Workspace {
    let split = |first, second| Layout::Split { vertical: true, ratio: 0.5, first: Box::new(first), second: Box::new(second) };
    let api = tab(
        1,
        "api-server",
        "~/code/api-server",
        Some("fix/login-timeout"),
        split(Layout::Pane { pane: AGENT }, Layout::Pane { pane: SERVER }),
        vec![pane(AGENT, "agent", Kind::Agent, State::Working, None), pane(SERVER, "dev server", Kind::Command, State::Running, Some("pnpm dev"))],
    );
    let web = tab(
        2,
        "web",
        "~/code/web",
        Some("main"),
        split(Layout::Pane { pane: 21 }, Layout::Pane { pane: PAGE }),
        vec![pane(21, "tests", Kind::Command, State::Finished, Some("all passed")), pane(PAGE, &Sights::default().title(), Kind::Web, State::Idle, None)],
    );
    let home = tab(3, "home", "~", None, Layout::Pane { pane: 31 }, vec![pane(31, "shell", Kind::Shell, State::Idle, None)]);
    Workspace { windows: vec![Window { id: 1, number: 1, tabs: vec![api, web, home] }] }
}

fn tab(id: u64, title: &str, folder: &str, branch: Option<&str>, layout: Layout, panes: Vec<Pane>) -> Tab {
    Tab { id, title: title.into(), named: false, folder: Some(folder.into()), branch: branch.map(Into::into), layout, panes }
}

fn pane(id: u64, name: &str, kind: Kind, state: State, detail: Option<&str>) -> Pane {
    Pane { id, name: name.into(), kind, state, detail: detail.map(Into::into), since: Some(now()), question: None, ask: None, info: None }
}

/// In seconds since 1970.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
