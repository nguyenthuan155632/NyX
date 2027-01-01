//! What a phone is shown: the windows, their tabs and panes, from what the app
//! knows already. It asks the system for nothing but who has each terminal.

use nyx_remote::{Kind, Pane as Told, State, Tab as TabTold, Window as WindowTold, Workspace};

use super::*;
use crate::pilot::destination::Held;
use crate::remote::facts::{Facts, Last, Terminal, told};
use crate::remote::{Front, shape, unix};

/// `title` without the sign in front of it with which an agent shows that it works. That
/// turns, and every turn would be another title for every phone.
fn still(title: &str) -> &str {
    let sign = |c: char| matches!(c, '\u{2800}'..='\u{28FF}' | '·' | '✢' | '✳' | '✶' | '✻' | '✽');
    match title.split_once(' ') {
        Some((signs, rest)) if !signs.is_empty() && signs.chars().all(sign) && !rest.trim().is_empty() => rest.trim_start(),
        _ => title,
    }
}

impl App {
    /// The windows by their number, which stays: in which order they lie on
    /// each other changes with every click. One not on screen yet is left out.
    pub(in crate::app) fn remote_workspace(&self) -> Workspace {
        let mut windows: Vec<(i64, &Win)> = self.windows.values().filter_map(|win| Some((listed_number(&win.window)?, win))).collect();
        windows.sort_by_key(|(id, _)| *id);
        let told = |(at, (id, win)): (usize, (i64, &Win))| WindowTold {
            id: id as u64,
            number: at as u32 + 1,
            tabs: win.tabs.iter().filter_map(|tab| self.tab_told(tab)).collect(),
        };
        Workspace { windows: windows.into_iter().enumerate().map(told).collect() }
    }

    fn tab_told(&self, tab: &Tab) -> Option<TabTold> {
        // A page has no folder: its terminal waits somewhere, which means nothing.
        let focus = self.panes.get(&tab.focus).filter(|pane| pane.web.is_none());
        let folder = focus.and_then(|pane| pane.cwd.as_deref().or(pane.git.cwd.as_deref()));
        // What git said of another folder is not of this one.
        let git = focus.map(|pane| &pane.git).filter(|git| git.cwd.as_deref() == folder);
        let walk = tab.tree.walk();
        let panes = tab.tree.ids().into_iter().filter_map(|id| Some(self.pane_told(self.panes.get(&id)?))).collect::<Vec<_>>();
        Some(TabTold {
            id: tab.id,
            title: self.title_told(tab),
            named: tab.name.is_some(),
            folder: folder.map(tilde),
            branch: git.and_then(|git| git.branch.clone()),
            layout: shape::layout(&walk)?,
            panes,
        })
    }

    /// What a phone is told a tab is called. Of a pane that is kept on the Mac not
    /// what its program calls itself: with an agent that is what it works on.
    pub(super) fn title_told(&self, tab: &Tab) -> String {
        if tab.name.is_some() {
            return self.listed_title(tab);
        }
        if !self.agents.is_kept(tab.focus) {
            return still(&self.listed_title(tab)).to_string();
        }
        let cwd = self.panes.get(&tab.focus).and_then(|pane| pane.cwd.as_deref());
        tabs::title(&tabs::TitleParts { cwd, home: tabs::home(), ..Default::default() })
    }

    fn pane_told(&self, pane: &Pane) -> Told {
        let now = told(self.facts(pane));
        let kept = self.agents.is_kept(pane.id);
        let ask = (now.state == State::Waiting && !kept).then(|| self.agent_posted(pane.id)?.ask).flatten();
        let info = (now.kind == Kind::Agent && !kept).then(|| self.agent_info(pane.id)).flatten().and_then(crate::agents::told::info_short);
        Told { id: pane.id, name: now.name, kind: now.kind, state: now.state, detail: now.detail, since: now.since, question: now.question, ask, info }
    }

    fn facts(&self, pane: &Pane) -> Facts {
        if let Some(web) = &pane.web {
            let private = web.private();
            return Facts::Page { title: if private { String::new() } else { web.title() }, private };
        }
        let kept = self.agents.is_kept(pane.id);
        if !kept
            && let Some(file) = pane.editor_file().or(pane.path.as_deref().filter(|_| pane.editor.is_some()))
            && let Some(name) = file.file_name()
        {
            return Facts::File { name: status::clean(&name.to_string_lossy()), ended: pane.ended };
        }
        let seen = (!pane.ended).then(|| self.remote.watch.fronts.of(pane.id, Held::of(&pane.pty))).flatten();
        let front = seen.map(|seen| &seen.front);
        let (agent, program, was_agent) = match front {
            Some(Front::Agent(kind)) => (Some(kind.program()), None, false),
            Some(Front::Program(name)) => (None, Some(name.clone()), false),
            // It ended; or it is between two programs of one command, when the
            // shell has the terminal.
            Some(Front::Shell) | None => match self.remote.watch.fronts.ran(pane.id) {
                Some(Front::Agent(kind)) => (None, Some(kind.program().into()), true),
                Some(Front::Program(name)) => (None, Some(name.clone()), false),
                Some(Front::Shell) | None => (None, None, false),
            },
        };
        // Something else in front of it: it is suspended, or has an editor open.
        let known = self.agents.of(pane.id).filter(|_| matches!(front, None | Some(Front::Agent(_))));
        let runs = pane.commands.running();
        let seen_since = seen.filter(|seen| seen.front != Front::Shell).map(|seen| seen.since);
        Facts::Terminal(Terminal {
            agent,
            note: known.and_then(|known| crate::agents::told::note(known, kept)),
            kept,
            running: runs || seen_since.is_some(),
            program,
            was_agent,
            last: pane.commands.last.filter(|_| !pane.kept.looked).map(|last| Last { exit: last.exit, took: last.took }),
            since: match pane.commands.since {
                Some(since) if runs || seen_since.is_none() => Some(unix(since)),
                _ => seen_since,
            },
            ended: pane.ended,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::still;

    #[test]
    fn a_title_does_not_change_with_the_sign_that_turns() {
        for sign in ["⠂", "⠐", "✳", "⠋", "·"] {
            assert_eq!(still(&format!("{sign} Fix the timeout")), "Fix the timeout");
        }
        for as_it_is in ["Fix the timeout", "✳", "⠂ ", "✳Fix", "- a", "", "* todo.md"] {
            assert_eq!(still(as_it_is), as_it_is);
        }
    }
}
