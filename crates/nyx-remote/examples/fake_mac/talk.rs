//! An agent that plays the same piece over and over: it works, asks for a
//! permission, asks to choose, asks for something that cannot be undone, and
//! is done. What it is told while it works waits until the step is over.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use nyx_remote::{
    AgentAnswer, AgentAsk, AgentChange, AgentChoice, AgentInfo, AgentItem, AgentNoticeKind, AgentOption, AgentPage, AgentPermission, AgentFile, AgentPicture, AgentStatus, AgentStep, AgentView, AskedBy, EditKind,
    EditLine, StepDetail, StepKind,
};

use crate::helper::{Helper, REPORT};
use crate::{FakeMac, asides, now};

/// How long each step takes.
const STEP: Duration = Duration::from_secs(3);
/// How long the agent rests before it begins again by itself.
const REST: Duration = Duration::from_secs(45);
const OLD: usize = 120;

/// What a phone sent with a text.
#[derive(Default)]
pub struct Sent {
    pub pictures: Vec<AgentPicture>,
    pub files: Vec<AgentFile>,
}

/// What the person did.
pub enum Said {
    Answer(AgentAnswer),
    /// With what goes with it.
    Text(String, Sent),
    /// At the Mac: the last that waits is taken back into the prompt.
    TakeBack,
}

pub struct Talk {
    view: AgentView,
    /// The subagents, also those that are done.
    pub helpers: Vec<Helper>,
    /// The last id that was given.
    last: usize,
}

impl Talk {
    pub fn new() -> Self {
        let items = (1..=OLD).map(|n| {
            let id = format!("i{n}");
            if n % 2 == 1 { AgentItem::Prompt { id, text: format!("Earlier request {n}"), pictures: Vec::new(), files: Vec::new(), queued: false } } else { message(id, &format!("Earlier answer **{n}**, long done.")) }
        });
        Self { view: AgentView { status: AgentStatus::Ready, items: items.chain(asides::old()).collect(), ask: None, info: Some(info(14)), agents_running: 0 }, helpers: Vec::new(), last: OLD }
    }

    /// Only the newest: a phone asks for the rest.
    pub fn view(&self) -> AgentView {
        let from = self.view.items.len().saturating_sub(40);
        AgentView { items: self.view.items[from..].to_vec(), ..self.view.clone() }
    }

    pub fn older(&self, before: &str, count: u32) -> AgentPage {
        let end = self.view.items.iter().position(|item| item.id() == before).unwrap_or(0);
        let start = end.saturating_sub(count as usize);
        AgentPage { items: self.view.items[start..end].to_vec(), more: start > 0 }
    }

    pub fn detail(&self, item: &str) -> Result<StepDetail, String> {
        let step = self.view.items.iter().find_map(|i| match i {
            AgentItem::Step(step) if step.id == item => Some(step),
            _ => None,
        });
        let step = step.ok_or("there is no such step any more")?;
        if let Some(agent) = &step.agent {
            return if agent.report { Ok(StepDetail::Output { text: REPORT.into() }) } else { Err("nothing more is known of this step".into()) };
        }
        let line = |kind, text: &str, number| EditLine { kind, text: text.into(), number: Some(number) };
        Ok(match step.kind {
            StepKind::Edit => StepDetail::Diff {
                lines: vec![
                    line(EditKind::Same, "export function isExpired(session: Session) {", 40),
                    line(EditKind::Removed, "  return session.expires < Date.now() / 1000", 41),
                    line(EditKind::Added, "  return session.expires <= Date.now()", 41),
                    line(EditKind::Same, "}", 42),
                ],
            },
            _ => StepDetail::Output { text: "\u{1b}[32m✓\u{1b}[0m auth/session.test.ts (12)\n\u{1b}[32m✓\u{1b}[0m auth/timeout.test.ts (13)\n\nTests  25 passed".into() },
        })
    }

    pub fn ask(&self) -> Option<&AgentAsk> {
        self.view.ask.as_ref()
    }

    /// What stands with the pane of what the agent runs with.
    pub fn short_info(&self) -> Option<AgentInfo> {
        let info = self.view.info.clone()?;
        Some(AgentInfo { model: info.model, context_pct: info.context_pct, ..AgentInfo::default() })
    }

    /// What it runs with once it did one thing more.
    fn fuller(&self) -> AgentInfo {
        info(self.view.info.as_ref().and_then(|info| info.context_pct).filter(|used| *used < 96).map_or(9, |used| used + 1))
    }

    pub fn status(&self) -> &AgentStatus {
        &self.view.status
    }

    /// The same for the conversation here and for those who read it.
    pub fn apply(&mut self, change: &AgentChange) {
        if let Some(status) = &change.status {
            self.view.status = status.clone();
        }
        if let Some(ask) = &change.ask {
            self.view.ask = ask.clone();
        }
        if let Some(info) = &change.info {
            self.view.info = info.clone();
        }
        self.view.agents_running = change.agents_running.unwrap_or(self.view.agents_running);
        if change.reset {
            self.view.items.clear();
        }
        for item in &change.upserts {
            match self.view.items.iter_mut().find(|old| old.id() == item.id()) {
                Some(old) => *old = item.clone(),
                None => self.view.items.push(item.clone()),
            }
        }
    }

    /// What the subagent of the step `item` says and does.
    pub fn helper(&self, item: &str) -> Option<&Helper> {
        self.helpers.iter().find(|helper| helper.item == item)
    }

    fn fresh(&mut self) -> String {
        self.last += 1;
        format!("i{}", self.last)
    }
}

/// What the agent runs with, when so much of its context is used.
fn info(used: u8) -> AgentInfo {
    let word = |word: &str| Some(word.to_owned());
    AgentInfo {
        model: word("Opus 5.6"),
        effort: word("high"),
        context_pct: Some(used),
        cost: Some(format!("${}.{:02}", used / 40, used % 40 * 5 / 2)),
        mode: word("accept edits"),
        cwd: word("~/code/api-server"),
        branch: word("fix/login-timeout"),
    }
}

fn prompt(id: &str, text: &str, sent: &Sent, queued: bool) -> AgentItem {
    AgentItem::Prompt { id: id.into(), text: text.into(), pictures: sent.pictures.clone(), files: sent.files.clone(), queued }
}

fn message(id: String, markdown: &str) -> AgentItem {
    AgentItem::Message { id, markdown: markdown.into() }
}

/// The agent, for as long as the program runs.
pub fn play(mac: &FakeMac, said: &Receiver<Said>) {
    let player = Player { mac, said };
    let mut request = Some(("Fix the login timeout and test it.".to_owned(), Sent::default()));
    loop {
        if let Some((text, Sent { pictures, files })) = request.take() {
            player.add(|id| AgentItem::Prompt { id, text, pictures, files, queued: false });
        }
        player.piece();
        player.tell(AgentStatus::Finished, None);
        request = player.rest();
    }
}

struct Player<'a> {
    mac: &'a FakeMac,
    said: &'a Receiver<Said>,
}

impl Player<'_> {
    fn piece(&self) {
        let began = Instant::now();
        self.work("Thinking");
        self.add(|id| asides::thought(id, Some("`isExpired` compares **seconds** with milliseconds, so every session is over at once."), STEP.as_secs() as u32));
        self.work("Reading session.ts");
        self.start_helper();
        self.step(StepKind::Read, "Read 3 files", |step| step.note = Some("src/auth".into()));
        self.work("Editing timeout.test.ts");
        self.step(StepKind::Edit, "Edited timeout.test.ts", |step| (step.added, step.removed) = (Some(3), Some(3)));
        let command = "pnpm db:migrate --env staging";
        let ask = AgentPermission { question: "Run the database migration on staging?".into(), tool: "Bash".into(), command: Some(command.into()), agent: self.helper_asks(), ..place() };
        let said = self.wait(AgentAsk::Permission(ask));
        self.helper(|helper| helper.ask(None));
        match said {
            Said::Answer(AgentAnswer::Approve) => {
                self.work(&format!("Running {command}"));
                self.step(StepKind::Run, &format!("Ran {command}"), |step| step.result = Some("done".into()));
            }
            Said::Answer(_) => self.say("All right, I won’t run it."),
            Said::Text(text, sent) => self.heard(text, sent),
            Said::TakeBack => {}
        }
        self.work("Thinking");
        let options = ["Log out at once", "Warn first", "Extend the session"];
        let options: Vec<_> = options.map(|label| AgentOption { label: label.into(), note: None }).into();
        let ask = AgentChoice { question: "What should happen to an expired session?".into(), options: options.clone(), since: Some(now()), ..AgentChoice::default() };
        match self.wait(AgentAsk::Choice(ask)) {
            Said::Answer(AgentAnswer::Choose(index)) => {
                let label = options.get(index as usize).map_or("nothing", |option| &option.label);
                self.say(&format!("Expired sessions now follow **{}**.", label.to_lowercase()));
            }
            Said::Answer(_) | Said::TakeBack => {}
            Said::Text(text, sent) => self.heard(text, sent),
        }
        self.work("Cleaning up");
        let ask = AgentPermission { question: "Delete the 3 old branches?".into(), tool: "Bash".into(), command: Some("git push origin --delete old-1 old-2 old-3".into()), risky: true, ..place() };
        match self.wait(AgentAsk::Permission(ask)) {
            Said::Answer(AgentAnswer::Approve) => self.step(StepKind::Run, "Deleted 3 branches", |step| step.result = Some("done".into())),
            Said::Answer(_) | Said::TakeBack => self.say("The branches stay."),
            Said::Text(text, sent) => self.heard(text, sent),
        }
        self.run_tests();
        self.say("The login no longer times out:\n\n- `isExpired` compares **milliseconds**\n- 25 tests pass 🎉");
        let worked = began.elapsed().as_secs();
        self.add(|id| asides::notice(id, AgentNoticeKind::Worked, Some(&format!("Worked for {}m {}s", worked / 60, worked % 60)), None));
    }

    fn start_helper(&self) {
        let step = {
            let mut talk = self.mac.talk.lock().unwrap();
            let helper = Helper::new(talk.fresh());
            let step = helper.step();
            talk.helpers.push(helper);
            step
        };
        self.mac.agent(AgentChange { upserts: vec![step], agents_running: Some(1), ..AgentChange::default() });
    }

    /// Who asks, when that is the subagent.
    fn helper_asks(&self) -> Option<AskedBy> {
        self.mac.talk.lock().unwrap().helpers.last().map(Helper::asked_by)
    }

    /// Something of the subagent changes.
    fn helper(&self, does: impl FnOnce(&mut Helper) -> AgentChange) {
        let news = self.mac.talk.lock().unwrap().helpers.last_mut().map(|helper| (helper.item.clone(), does(helper)));
        if let Some((item, change)) = news {
            self.mac.sub(&item, change);
        }
    }

    /// The subagent does one thing more, when there is one at work.
    fn help(&self) {
        let news = {
            let mut talk = self.mac.talk.lock().unwrap();
            let helper = talk.helpers.last_mut().filter(|helper| helper.runs());
            helper.map(|helper| (helper.item.clone(), helper.go_on(), helper.step(), u32::from(helper.runs())))
        };
        if let Some((item, change, step, running)) = news {
            self.mac.sub(&item, change);
            self.mac.agent(AgentChange { upserts: vec![step], agents_running: Some(running), ..AgentChange::default() });
        }
    }

    fn work(&self, activity: &str) {
        self.help();
        self.tell(AgentStatus::Working { activity: Some(activity.into()) }, None);
        // What the person says meanwhile waits until it is done with this.
        let (end, mut waiting) = (Instant::now() + STEP, Vec::new());
        while let Ok(said) = self.said.recv_timeout(end.saturating_duration_since(Instant::now())) {
            match said {
                Said::Text(text, sent) => {
                    let id = self.mac.talk.lock().unwrap().fresh();
                    self.shows(prompt(&id, &text, &sent, true));
                    waiting.push((id, text, sent));
                }
                Said::TakeBack => match waiting.pop() {
                    Some((id, ..)) => self.takes_back(&id),
                    None => println!("nothing waits"),
                },
                Said::Answer(_) => {}
            }
        }
        for (id, text, sent) in &waiting {
            self.shows(prompt(id, text, sent, false));
        }
        if let Some((.., sent)) = waiting.last() {
            self.answers(sent);
        }
    }

    fn shows(&self, item: AgentItem) {
        self.mac.agent(AgentChange { upserts: vec![item], ..AgentChange::default() });
    }

    /// The item goes. No phone knows of one that goes alone, so it gets the others anew.
    fn takes_back(&self, id: &str) {
        let items = self.mac.talk.lock().unwrap().view.items.iter().filter(|item| item.id() != id).cloned().collect();
        self.mac.agent(AgentChange { upserts: items, reset: true, ..AgentChange::default() });
    }

    fn heard(&self, text: String, sent: Sent) {
        self.add(|id| prompt(&id, &text, &sent, false));
        self.answers(&sent);
    }

    fn answers(&self, Sent { pictures, files }: &Sent) {
        let (seen, read) = (pictures.len(), files.first().map(|file| format!("I read **{}**. I’ll keep it in mind.", file.name)));
        self.say(if let Some(read) = &read { read } else if seen > 0 { "I see the picture. I’ll keep it in mind." } else { "Understood. I’ll keep that in mind." });
    }

    fn say(&self, text: &str) {
        self.add(|id| message(id, text));
    }

    fn step(&self, kind: StepKind, title: &str, with: impl FnOnce(&mut AgentStep)) {
        let mut step = AgentStep { kind, title: title.into(), ..AgentStep::default() };
        with(&mut step);
        self.add(|id| AgentItem::Step(AgentStep { id, ..step }));
    }

    /// A step that is told as it begins, and again as it ends.
    fn run_tests(&self) {
        let id = self.mac.talk.lock().unwrap().fresh();
        let step = AgentStep { id, kind: StepKind::Run, title: "Run pnpm test auth".into(), pending: true, ..AgentStep::default() };
        let done = AgentStep { title: "Ran pnpm test auth".into(), result: Some("25 passed".into()), pending: false, ..step.clone() };
        self.mac.agent(AgentChange { upserts: vec![AgentItem::Step(step)], ..AgentChange::default() });
        self.work("Running pnpm test auth");
        self.mac.agent(AgentChange { upserts: vec![AgentItem::Step(done)], ..AgentChange::default() });
    }

    fn add(&self, item: impl FnOnce(String) -> AgentItem) {
        let (id, info) = {
            let mut talk = self.mac.talk.lock().unwrap();
            (talk.fresh(), talk.fuller())
        };
        self.mac.agent(AgentChange { upserts: vec![item(id)], info: Some(Some(info)), ..AgentChange::default() });
    }

    fn tell(&self, status: AgentStatus, ask: Option<AgentAsk>) {
        self.mac.agent(AgentChange { status: Some(status), ask: Some(ask), ..AgentChange::default() });
    }

    /// Ask, and wait for as long as it takes.
    fn wait(&self, mut ask: AgentAsk) -> Said {
        let name = self.mac.talk.lock().unwrap().fresh();
        let question = match &mut ask {
            AgentAsk::Permission(ask) => (&mut ask.id, &ask.question),
            AgentAsk::Choice(ask) => (&mut ask.id, &ask.question),
        };
        *question.0 = name;
        println!("the agent asks: {}", question.1);
        if matches!(&ask, AgentAsk::Permission(ask) if ask.agent.is_some()) {
            self.helper(|helper| helper.ask(Some(ask.clone())));
        }
        self.tell(AgentStatus::Waiting, Some(ask));
        // Nothing waits while it asks.
        self.said.iter().find(|said| !matches!(said, Said::TakeBack)).unwrap_or(Said::Answer(AgentAnswer::Deny))
    }

    /// What the person asks for next, if that comes first.
    fn rest(&self) -> Option<(String, Sent)> {
        match self.said.recv_timeout(REST) {
            Ok(Said::Text(text, sent)) => Some((text, sent)),
            Ok(Said::Answer(_) | Said::TakeBack) => None,
            Err(RecvTimeoutError::Timeout) => Some(("Do it once more.".into(), Sent::default())),
            Err(RecvTimeoutError::Disconnected) => std::process::exit(0),
        }
    }
}

fn place() -> AgentPermission {
    AgentPermission { folder: Some("~/code/api-server".into()), branch: Some("fix/login-timeout".into()), since: Some(now()), ..AgentPermission::default() }
}
