//! Starts an agent for a seat: as the program of a new tab, with its invitation as an
//! argument. Nothing is typed, and the tab that the person is in stays in front.

use std::path::PathBuf;

use nyx_council::AgentKind;
use nyx_pty::Pty;
use serde_json::json;

use super::super::*;

/// The command that starts `agent`. Its name is for people.
fn program(agent: AgentKind) -> &'static str {
    match agent {
        AgentKind::Claude => "claude",
        AgentKind::Codex => "codex",
    }
}

/// What `agent` is started with. `twin`: another seat has the same program, and the two
/// could write to each other past the Council.
fn args(agent: AgentKind, sentence: &str, twin: bool) -> Vec<String> {
    let mut args = Vec::new();
    if agent == AgentKind::Claude {
        let mut settings = json!({ "crossSessionInbound": "refuse" });
        if twin {
            settings["permissions"] = json!({ "deny": ["SendMessage", "ListAgents"] });
        }
        args.extend(["--settings".to_string(), settings.to_string()]);
    }
    args.push(sentence.into());
    args
}

impl App {
    /// The pane in which it runs.
    pub(super) fn start_seat(&mut self, agent: AgentKind, folder: PathBuf, sentence: &str, twin: bool) -> Result<u64, String> {
        let wid = self.front_window().ok_or("no window is open")?;
        let before = self.focused_pane(wid);
        let Some(win) = self.windows.get(&wid) else { return Err("no window is open".into()) };
        let active = win.tabs.get(win.active).map(|tab| tab.id);
        let (metrics, rect) = (win.metrics, win.content().inset(self.config.padding * win.scale()));
        let (id, grid) = (self.pane_ids.fresh(), grid_of(metrics, rect));
        let command = startup::program_command(&self.config, folder.clone(), program(agent), &args(agent, sentence, twin), &self.reach, id.get());
        let pty = Pty::spawn(&command, window_size(grid, metrics), nyx_pty::Options::default()).map_err(|err| err.to_string())?;
        let mut pane = self.start_pane(wid, id, grid, rect, pty).map_err(|err| err.to_string())?;
        (pane.started, pane.cwd) = (Instant::now(), Some(folder));
        pane.term.lock().set_cell_size(metrics.cell_w as u16, metrics.cell_h as u16);
        let new = pane.id;
        self.put_tab(wid, pane, before);
        let back = self.windows.get(&wid).and_then(|win| win.tabs.iter().position(|tab| Some(tab.id) == active));
        if let Some(back) = back {
            self.select_tab(wid, back);
        }
        self.redraw(wid);
        self.remote_changed();
        Ok(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_started_with_its_invitation_and_closed_to_others() {
        let claude = args(AgentKind::Claude, "NyX Council: join. It's $(here)", false);
        assert_eq!(claude, ["--settings", r#"{"crossSessionInbound":"refuse"}"#, "NyX Council: join. It's $(here)"]);
        assert!(args(AgentKind::Claude, "x", true)[1].contains(r#""deny":["SendMessage","ListAgents"]"#));
        assert_eq!(args(AgentKind::Codex, "x", true), ["x"]);
        assert_eq!([AgentKind::Claude, AgentKind::Codex].map(program), ["claude", "codex"]);
    }
}
