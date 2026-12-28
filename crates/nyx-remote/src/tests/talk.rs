//! A Mac with agents whose conversations a test writes.

use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::mac::{Fake, Folder, Hand, LONG, Mac, times};
use crate::limits::MAX_AGENT_ITEMS;
use crate::{
    AgentAnswer, AgentAsk, AgentChange, AgentCommands, AgentGone, AgentInfo, AgentItem, AgentPage, AgentPermission, AgentStatus, AgentView, EditKind, EditLine, Event, Host, Mime, Notice, Picture, Session,
    StepDetail, Workspace, feature,
};

/// All that was ever said in a pane.
#[derive(Clone, Default)]
pub(super) struct Said {
    pub status: AgentStatus,
    pub items: Vec<AgentItem>,
    pub ask: Option<AgentAsk>,
    pub info: Option<AgentInfo>,
    pub agents_running: u32,
}

impl Said {
    /// What a phone that has it open has of it.
    pub(super) fn view(&self) -> AgentView {
        let first = self.items.len().saturating_sub(MAX_AGENT_ITEMS);
        AgentView { status: self.status.clone(), items: self.items[first..].to_vec(), ask: self.ask.clone(), info: self.info.clone(), agents_running: self.agents_running }
    }

    /// Do to this what `change` says.
    pub(super) fn apply(&mut self, change: AgentChange) {
        if change.reset {
            self.items.clear();
        }
        self.status = change.status.unwrap_or(std::mem::take(&mut self.status));
        self.ask = change.ask.unwrap_or(self.ask.take());
        self.info = change.info.unwrap_or(self.info.take());
        self.agents_running = change.agents_running.unwrap_or(self.agents_running);
        for item in change.upserts {
            match self.items.iter_mut().find(|old| old.id() == item.id()) {
                Some(old) => *old = item,
                None => self.items.push(item),
            }
        }
    }
}

pub(super) fn message(id: impl ToString, markdown: &str) -> AgentItem {
    AgentItem::Message { id: id.to_string(), markdown: markdown.into() }
}

pub(super) fn permission(id: &str) -> AgentAsk {
    AgentAsk::Permission(AgentPermission { id: id.into(), question: "Run it?".into(), tool: "Bash".into(), ..AgentPermission::default() })
}

pub(super) struct Talk {
    usual: Arc<Fake>,
    pub panes: Mutex<BTreeMap<u64, Said>>,
    /// Of subagents, by their pane and the step that started them.
    pub subs: Mutex<BTreeMap<(u64, String), Said>>,
    /// How often a conversation was read.
    pub read: AtomicUsize,
    /// What happens while one is read, after the host looked and before the
    /// server has it.
    pub meanwhile: Mutex<Option<Box<dyn FnMut() + Send>>>,
    pub detail: Mutex<StepDetail>,
    pub picture: Mutex<Picture>,
    pub commands: Mutex<AgentCommands>,
}

impl Host for Talk {
    fn workspace(&self) -> Result<Workspace, String> {
        self.usual.workspace()
    }

    fn new_tab(&self, window: u64) -> Result<(), String> {
        self.usual.new_tab(window)
    }

    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        self.usual.answer(pane, text)
    }

    fn features(&self) -> &'static [&'static str] {
        &[feature::AGENT]
    }

    fn agent_view(&self, pane: u64) -> Result<AgentView, AgentGone> {
        self.read.fetch_add(1, Ordering::SeqCst);
        let said = self.panes.lock().unwrap().get(&pane).cloned().ok_or(AgentGone::Closed)?;
        if let Some(meanwhile) = &mut *self.meanwhile.lock().unwrap() {
            meanwhile();
        }
        Ok(AgentView { status: said.status, items: said.items, ask: said.ask, info: said.info, agents_running: said.agents_running })
    }

    fn agent_older(&self, pane: u64, before: &str, count: u32) -> Result<AgentPage, String> {
        self.usual.act(format!("{count} before {before} of {pane}"))?;
        let panes = self.panes.lock().unwrap();
        let items = &panes.get(&pane).ok_or("there is no such pane")?.items;
        let end = items.iter().position(|item| item.id() == before).ok_or("there is no such item")?;
        let start = end.saturating_sub(count as usize);
        Ok(AgentPage { items: items[start..end].to_vec(), more: start > 0 })
    }

    fn agent_detail(&self, pane: u64, item: &str) -> Result<StepDetail, String> {
        self.usual.act(format!("detail of {item} in {pane}"))?;
        Ok(self.detail.lock().unwrap().clone())
    }

    fn agent_picture(&self, pane: u64, item: &str, picture: &str, max: u32) -> Result<Picture, String> {
        self.usual.act(format!("{picture} of {item} in {pane} at {max}"))?;
        Ok(self.picture.lock().unwrap().clone())
    }

    fn agent_sub(&self, pane: u64, item: &str) -> Result<AgentView, AgentGone> {
        self.subs.lock().unwrap().get(&(pane, item.into())).map(Said::view).ok_or(AgentGone::Closed)
    }

    fn agent_sub_older(&self, pane: u64, sub: &str, before: &str, count: u32) -> Result<AgentPage, String> {
        self.agent_older(pane, before, count).map_err(|error| format!("{error} in {sub}"))
    }

    fn agent_sub_detail(&self, pane: u64, sub: &str, item: &str) -> Result<StepDetail, String> {
        self.agent_detail(pane, &format!("{item} of {sub}"))
    }

    fn agent_sub_picture(&self, pane: u64, sub: &str, item: &str, picture: &str, max: u32) -> Result<Picture, String> {
        self.agent_picture(pane, &format!("{item} of {sub}"), picture, max)
    }

    fn agent_reply(&self, pane: u64, text: &str) -> Result<(), String> {
        self.usual.act(format!("reply of {} bytes to {pane}", text.len()))
    }

    fn agent_commands(&self, pane: u64) -> Result<AgentCommands, String> {
        self.usual.act(format!("commands of {pane}"))?;
        Ok(self.commands.lock().unwrap().clone())
    }

    fn agent_answer(&self, pane: u64, ask: &str, answer: AgentAnswer) -> Result<(), String> {
        let mut panes = self.panes.lock().unwrap();
        let said = panes.get_mut(&pane).ok_or("there is no such pane")?;
        if said.ask.as_ref().map(AgentAsk::id) != Some(ask) {
            return Err("the agent does not ask this any more".into());
        }
        self.usual.act(format!("{answer:?} {ask} in {pane}"))?;
        said.ask = None;
        Ok(())
    }

    fn agent_restart(&self, pane: u64) -> Result<(), String> {
        self.usual.act(format!("restart {pane}"))
    }

    fn agent_like(&self, pane: u64) -> Result<u64, String> {
        self.usual.act(format!("another like {pane}"))?;
        Ok(pane + 100)
    }

    fn notice(&self, what: Notice) {
        self.usual.notice(what);
    }
}

/// A [`Mac`] whose host is a [`Talk`] with agents that said nothing yet in the
/// panes from 1 to 40.
pub(super) struct Office {
    mac: Mac,
    pub talk: Arc<Talk>,
}

impl Deref for Office {
    type Target = Mac;

    fn deref(&self) -> &Mac {
        &self.mac
    }
}

impl Office {
    pub(super) fn new() -> Self {
        let mut made = None;
        let clock = Arc::new(Hand::new());
        let timing = crate::timing::Timing { clock: clock.clone(), ..times() };
        let mac = Mac::hosted(Folder::new(), timing, clock, |usual| {
            let line = EditLine { kind: EditKind::Added, text: "let x = 1;".into(), number: Some(3) };
            let panes = (1..=40).map(|pane| (pane, Said::default())).collect();
            let detail = Mutex::new(StepDetail::Diff { lines: vec![line] });
            let picture = Picture { mime: Mime::Png, data: super::pictures::PNG.into(), width: 3, height: 2 };
            let talk = Arc::new(Talk { usual, panes: Mutex::new(panes), subs: Mutex::default(), read: AtomicUsize::new(0), meanwhile: Mutex::default(), detail, picture: Mutex::new(picture), commands: Mutex::default() });
            made = Some(talk.clone());
            talk
        });
        Self { mac, talk: made.unwrap() }
    }

    /// Have the agent in `pane` do what `change` says, and say so.
    pub(super) fn happen(&self, pane: u64, change: AgentChange) {
        self.talk.panes.lock().unwrap().get_mut(&pane).unwrap().apply(change.clone());
        self.server.agent_changed(pane, change);
    }

    pub(super) fn say(&self, pane: u64, item: AgentItem) {
        self.happen(pane, AgentChange { upserts: vec![item], ..AgentChange::default() });
    }

    pub(super) fn view(&self, pane: u64) -> AgentView {
        self.talk.panes.lock().unwrap()[&pane].view()
    }

    /// Wait until `session` is shown what `pane` has now. Whether anything on
    /// the way there was another conversation.
    pub(super) fn follow(&self, session: &Session, pane: u64) -> bool {
        let end = Instant::now() + LONG;
        let mut other = false;
        loop {
            match session.next_event(end.saturating_duration_since(Instant::now())) {
                Some(Event::Agent { pane: of, view, reset }) => {
                    assert_eq!(of, pane);
                    other |= reset;
                    if view == self.view(pane) {
                        return other;
                    }
                }
                got => panic!("no conversation of {pane} but {got:?}"),
            }
        }
    }
}
