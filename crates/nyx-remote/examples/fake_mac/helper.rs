//! A subagent of the agent: it reads and counts while the agent goes on, one
//! step each time that does something, and is done before the agent is.

use nyx_remote::{AgentAsk, AgentChange, AgentInfo, AgentItem, AgentStatus, AgentStep, AgentView, AskedBy, StepKind, SubAgent, SubState};

use crate::now;

/// What it does after its first prompt, one after the other.
const WORK: [(StepKind, &str, &str); 3] = [
    (StepKind::Search, "Search for expires", "14 matches"),
    (StepKind::Read, "Read 6 files", ""),
    (StepKind::Run, "Ran pnpm test --list auth", "25 tests"),
];
pub const REPORT: &str = "The session is compared in **two units**:\n\n- `isExpired` takes seconds\n- `Session.expires` has milliseconds\n\nNo other place does that.";

pub struct Helper {
    /// The step that started it.
    pub item: String,
    pub view: AgentView,
    agent: SubAgent,
}

impl Helper {
    pub fn new(item: String) -> Self {
        let agent = SubAgent {
            id: Some(format!("a{item}")),
            name: "Check the sessions table".into(),
            agent_type: Some("Explore".into()),
            model: Some("Haiku 5.5".into()),
            state: SubState::Running,
            steps: Some(0),
            started: Some(now()),
            ..SubAgent::default()
        };
        let prompt = AgentItem::Prompt { id: format!("{item}-0"), text: "Find every place where the end of a session is compared with the time, and say in which unit.".into(), pictures: Vec::new(), files: Vec::new(), queued: false };
        let info = AgentInfo { model: agent.model.clone(), effort: Some("low".into()), ..AgentInfo::default() };
        let view = AgentView { status: AgentStatus::Working { activity: None }, items: vec![prompt], info: Some(info), ..AgentView::default() };
        Self { item, view, agent }
    }

    /// The step of it in the conversation of the agent.
    pub fn step(&self) -> AgentItem {
        AgentItem::Step(AgentStep { id: self.item.clone(), title: format!("Agent: {}", self.agent.name), agent: Some(self.agent.clone()), ..AgentStep::default() })
    }

    pub fn asked_by(&self) -> AskedBy {
        AskedBy { name: self.agent.name.clone(), agent_type: self.agent.agent_type.clone(), item: Some(self.item.clone()) }
    }

    /// It waits with this question, or goes on.
    pub fn ask(&mut self, ask: Option<AgentAsk>) -> AgentChange {
        self.view.status = if ask.is_some() { AgentStatus::Waiting } else { AgentStatus::Working { activity: None } };
        self.view.ask.clone_from(&ask);
        AgentChange { status: Some(self.view.status.clone()), ask: Some(ask), ..AgentChange::default() }
    }

    pub fn runs(&self) -> bool {
        self.agent.state == SubState::Running
    }

    /// It does the next thing, or says what it found and is done.
    pub fn go_on(&mut self) -> AgentChange {
        let done = self.view.items.len() - 1;
        let id = format!("{}-{}", self.item, done + 1);
        let change = match WORK.get(done) {
            Some((kind, title, result)) => {
                self.agent.steps = Some(done as u32 + 1);
                let step = AgentStep { id, kind: *kind, title: (*title).into(), result: Some((*result).into()).filter(|result: &String| !result.is_empty()), ..AgentStep::default() };
                AgentChange { upserts: vec![AgentItem::Step(step)], ..AgentChange::default() }
            }
            None => {
                (self.agent.state, self.agent.ended, self.agent.report) = (SubState::Done, Some(now()), true);
                AgentChange { status: Some(AgentStatus::Finished), upserts: vec![AgentItem::Message { id, markdown: REPORT.into() }], ..AgentChange::default() }
            }
        };
        self.view.items.extend(change.upserts.iter().cloned());
        self.view.status = change.status.clone().unwrap_or(self.view.status.clone());
        change
    }
}
