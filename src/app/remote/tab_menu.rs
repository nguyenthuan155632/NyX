//! The menu of a tab, for a phone: its name, and closing it.

use nyx_remote::{CloseAnswer, Closing, TabCloseAnswer};

use super::terminals::in_time;
use super::*;
use crate::remote::losses::{self, Lost};

const GONE: &str = "this tab is closed";
const LAST_PANE: &str = "this is the last pane: closing it would quit NyX on the Mac";
const LAST_TAB: &str = "this is the last tab: closing it would quit NyX on the Mac";

impl App {
    /// The window that a phone knows by this number.
    pub(super) fn window_numbered(&self, window: u64) -> Result<WindowId, String> {
        let is = |win: &&Win| listed_number(&win.window).is_some_and(|number| number as u64 == window);
        self.windows.values().find(is).map(|win| win.window.id()).ok_or_else(|| "this window is closed".into())
    }

    /// Where the tab with the id `tab` is.
    fn tab_at(&self, tab: u64) -> Result<(WindowId, usize), String> {
        let at = |win: &Win| Some((win.window.id(), win.tabs.iter().position(|known| known.id == tab)?));
        self.windows.values().find_map(at).ok_or_else(|| GONE.into())
    }

    /// Calls a tab `name`, as the person can in its field on the Mac, or has it make its
    /// title again when nothing is left of that.
    pub(super) fn rename_for_phone(&mut self, tab: u64, name: &str, asked: Instant) -> Result<(), String> {
        in_time(asked)?;
        let (wid, index) = self.tab_at(tab)?;
        // What was begun in that field would come over it.
        if self.windows.get(&wid).is_some_and(|win| win.tabs[index].rename.is_some()) {
            self.end_rename(wid, false);
        }
        let name = tabs::clean_name(name);
        let tab = self.windows.get_mut(&wid).and_then(|win| win.tabs.get_mut(index)).ok_or(GONE)?;
        if std::mem::replace(&mut tab.name, name.clone()) != name {
            self.mark_session();
            self.sync_title(wid);
            self.redraw(wid);
            self.remote_changed();
        }
        Ok(())
    }

    /// Whether NyX would have no pane left without `ids`. The pages of the runs that
    /// programs in them started go with them.
    fn would_quit(&self, ids: &[u64]) -> bool {
        let gone = self.swarm.pages_of(ids);
        let all = self.windows.values().flat_map(|win| &win.tabs).flat_map(|tab| tab.tree.ids());
        all.into_iter().all(|id| ids.contains(&id) || gone.contains(&id))
    }

    /// What would be lost with the panes `ids`, as it is told to a phone.
    fn lost_with(&self, ids: &[u64]) -> Vec<Lost> {
        ids.iter().filter_map(|&id| self.lost_in(id)).collect()
    }

    /// The same of one pane, if anything.
    fn lost_in(&self, id: u64) -> Option<Lost> {
        let lost = |what| Lost { pane: id, what, line: None };
        let pane = self.panes.get(&id)?;
        // That something runs, and not what.
        if self.agents.is_kept(id) {
            let runs = !pane.ended && (pane.modified || !self.running([id]).is_empty());
            return runs.then(|| lost(None));
        }
        if !pane.ended && pane.modified {
            let file = pane.edit_file.as_deref().and_then(|file| Path::new(file).file_name()).map(|name| name.to_string_lossy());
            return Some(lost(Some(file.map_or("the editor, with unsaved changes".into(), |name| format!("the editor, with unsaved changes in {name}")))));
        }
        let what = self.running([id]).into_iter().next()?;
        Some(Lost { line: pane.commands.running_since(), ..lost(what) })
    }

    /// Closes pane `id`. Nobody is asked on the Mac: what would be lost is told
    /// to the phone, which can say `force` then, for that alone with the word `listed`.
    pub(super) fn close_for_phone(&mut self, event_loop: &ActiveEventLoop, id: u64, force: bool, listed: Option<&str>, asked: Instant) -> Result<Closing<CloseAnswer>, String> {
        in_time(asked)?;
        self.panes.get(&id).ok_or("this pane is closed")?;
        // NyX quits with its last pane, and nobody is at the Mac to start it.
        if self.would_quit(&[id]) {
            return Err(LAST_PANE.into());
        }
        let running = |mut runs: Vec<Option<String>>| CloseAnswer::Running { command: runs.pop().flatten() };
        if let Some(told) = losses::told(self.lost_with(&[id]), force, listed, running) {
            return Ok(told);
        }
        self.close_pane(event_loop, id);
        self.drive_closing(event_loop);
        Ok(CloseAnswer::Closed.into())
    }

    /// The same for a tab with all its panes, of which the phone hears at once.
    pub(super) fn close_tab_for_phone(&mut self, event_loop: &ActiveEventLoop, tab: u64, force: bool, listed: Option<&str>, asked: Instant) -> Result<Closing<TabCloseAnswer>, String> {
        in_time(asked)?;
        let (wid, index) = self.tab_at(tab)?;
        let ids = self.windows.get(&wid).map(|win| win.tabs[index].tree.ids()).ok_or(GONE)?;
        if self.would_quit(&ids) {
            return Err(LAST_TAB.into());
        }
        if let Some(told) = losses::told(self.lost_with(&ids), force, listed, running) {
            return Ok(told);
        }
        self.close_tab(event_loop, wid, index);
        self.drive_closing(event_loop);
        Ok(TabCloseAnswer::Closed.into())
    }
}

/// What runs in the panes of a tab, with those of which the name is not told counted.
fn running(runs: Vec<Option<String>>) -> TabCloseAnswer {
    let all = runs.len();
    let commands: Vec<String> = runs.into_iter().flatten().collect();
    TabCloseAnswer::Running { others: (all - commands.len()) as u32, commands }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_hears_of_all_that_runs_and_of_some_only_that_it_does() {
        let some = |name: &str| Some(name.to_string());
        assert_eq!(running(vec![some("pnpm dev"), None, some("claude")]), TabCloseAnswer::Running { commands: vec!["pnpm dev".into(), "claude".into()], others: 1 });
        assert_eq!(running(vec![None]), TabCloseAnswer::Running { commands: vec![], others: 1 });
    }
}
