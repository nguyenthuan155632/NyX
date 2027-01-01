//! Tabs as a phone asks for them: a new one with a program in it, its name, and its end.

use std::collections::BTreeMap;
use std::sync::Mutex;

use nyx_remote::{AgentItem, AgentStatus, AgentView, Closing, Kind, Layout, NewSession, SessionFolder, SessionModel, SessionOptions, SessionProgram, State, TabCloseAnswer};

use super::projects::Projects;
use super::{AGENT, FakeMac, Shell, Wake, pane, tab, now};

/// What each folder that is open is called on the wire, and how it is shown.
const FOLDERS: [(&str, &str); 4] = [("5a1e0c", "~/code/api-server"), ("77d2f4", "~/code/web"), ("c09b31", "~/code/web/packages/ui"), ("e4f8a0", "~")];
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
const MODES: [&str; 6] = ["default", "accept edits", "plan", "auto", "don't ask", "bypass permissions"];
const CODEX_MODES: [&str; 4] = ["on-request, read-only", "on-request, workspace-write", "never, read-only", "bypass permissions"];

/// What was said to the agents that were started, by their pane.
#[derive(Default)]
pub struct Started(Mutex<BTreeMap<u64, Option<String>>>);

impl Started {
    /// The conversation of the agent in `pane`, if it is one of them.
    pub fn view(&self, pane: u64) -> Option<AgentView> {
        let first = self.0.lock().unwrap().get(&pane)?.clone();
        let says = |text: String| vec![AgentItem::Prompt { id: "first".into(), text, pictures: Vec::new(), files: Vec::new(), queued: false }, AgentItem::Message { id: "reply".into(), markdown: "This is only a stand-in: nobody works on that.".into() }];
        let status = if first.is_some() { AgentStatus::Finished } else { AgentStatus::Ready };
        Some(AgentView { status, items: first.map(says).unwrap_or_default(), ..AgentView::default() })
    }
}

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(|word| word.to_string()).collect()
}

/// What is open, and then `projects` without those.
pub fn options(projects: &Projects) -> SessionOptions {
    let model = |id: &str, name: &str| SessionModel { id: id.into(), name: name.into() };
    let mut folders: Vec<SessionFolder> = FOLDERS.iter().map(|(id, label)| SessionFolder { id: id.to_string(), label: label.to_string(), open: true, used: None }).collect();
    // A phone began one there yesterday.
    folders[1].used = Some(now().saturating_sub(24 * 60 * 60));
    folders.extend(projects.folders().into_iter().filter(|folder| FOLDERS.iter().all(|(_, label)| *label != folder.label)));
    let claude = [("opus", "Opus (latest)"), ("sonnet", "Sonnet (latest)"), ("haiku", "Haiku (latest)"), ("fable", "Fable (latest)"), ("opusplan", "Opus to plan, Sonnet to work"), ("claude-opus-5-6[1m]", "Opus 5.6 (1M context)"), ("claude-sonnet-5-6", "Sonnet 5.6")];
    let codex = [("gpt-6.3-astra", "GPT-6.3-Astra"), ("gpt-6.2-sol", "GPT-6.2-Sol"), ("gpt-6-luna", "GPT-6-Luna")];
    SessionOptions {
        folders,
        programs: vec![
            SessionProgram { program: "shell".into(), ..SessionProgram::default() },
            SessionProgram { program: "claude".into(), models: claude.map(|(id, name)| model(id, name)).to_vec(), efforts: words(&EFFORTS), modes: words(&MODES) },
            SessionProgram { program: "codex".into(), models: codex.map(|(id, name)| model(id, name)).to_vec(), efforts: words(&EFFORTS), modes: words(&CODEX_MODES) },
        ],
    }
}

impl FakeMac {
    pub fn start(&self, new: &NewSession) -> Result<u64, String> {
        let options = options(&self.projects);
        let folder = &options.folders.iter().find(|folder| folder.id == new.folder).ok_or("this folder is not offered any more: choose another one")?.label;
        let program = options.programs.iter().find(|program| program.program == new.program).ok_or("NyX does not start this program: choose one that it offers")?;
        let is_shell = program.program == "shell";
        if is_shell && new.prompt.is_some() {
            return Err("a shell takes no prompt: it would run it".into());
        }
        let offered = [
            ("model", &new.model, program.models.iter().map(|model| model.id.clone()).collect()),
            ("effort", &new.effort, program.efforts.clone()),
            ("mode", &new.mode, program.modes.clone()),
        ];
        if let Some((what, ..)) = offered.iter().find(|(_, word, all): &&(&str, &Option<String>, Vec<String>)| word.as_ref().is_some_and(|word| !all.contains(word))) {
            return Err(if is_shell { "a shell takes no model, no effort and no mode".into() } else { format!("NyX does not offer this {what} for a new session") });
        }
        let id = self.free_id();
        {
            let mut workspace = self.workspace.lock().unwrap();
            let window = workspace.windows.iter_mut().find(|window| window.id == new.window).ok_or("this window is closed")?;
            let (name, kind) = if is_shell { ("shell", Kind::Shell) } else { (new.program.as_str(), Kind::Agent) };
            window.tabs.push(tab(id, name, folder, None, Layout::Pane { pane: id }, vec![pane(id, name, kind, State::Idle, None)]));
        }
        self.shells.lock().unwrap().insert(id, Shell::new(folder));
        if !is_shell {
            self.started.0.lock().unwrap().insert(id, new.prompt.clone());
        }
        self.wake(Wake::Changed);
        Ok(id)
    }

    /// Without a name it is called after its first pane.
    pub fn rename(&self, id: u64, name: &str) -> Result<(), String> {
        let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
        {
            let mut workspace = self.workspace.lock().unwrap();
            let tab = workspace.windows.iter_mut().flat_map(|window| &mut window.tabs).find(|tab| tab.id == id).ok_or("this tab is closed")?;
            tab.named = !name.trim().is_empty();
            tab.title = if tab.named { name.trim().into() } else { tab.panes.first().map(|pane| pane.name.clone()).unwrap_or_default() };
        }
        self.wake(Wake::Changed);
        Ok(())
    }

    pub fn close(&self, id: u64, force: bool, listed: Option<&str>) -> Result<Closing<TabCloseAnswer>, String> {
        let (panes, tabs) = {
            let workspace = self.workspace.lock().unwrap();
            let all = || workspace.windows.iter().flat_map(|window| &window.tabs);
            let panes: Vec<u64> = all().find(|tab| tab.id == id).ok_or("this tab is closed")?.panes.iter().map(|pane| pane.id).collect();
            (panes, all().count())
        };
        if tabs == 1 {
            return Err("this is the last tab: closing it would quit NyX on the Mac".into());
        }
        let commands: Vec<String> = panes.iter().filter_map(|pane| if *pane == AGENT { Some("agent".into()) } else { self.shells.lock().unwrap().get(pane)?.running.clone() }).collect();
        if !commands.is_empty() && (!force || listed.is_some_and(|listed| listed != word(&commands))) {
            return Ok(Closing { listed: Some(word(&commands)), answer: TabCloseAnswer::Running { commands, others: 0 } });
        }
        panes.into_iter().for_each(|pane| self.remove(pane));
        Ok(TabCloseAnswer::Closed.into())
    }
}

/// Stands for `commands`.
pub fn word(commands: &[String]) -> String {
    format!("{} of {}", commands.len(), commands.join(", "))
}
