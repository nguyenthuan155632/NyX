//! The repositories of the open tabs, for the phones (see
//! `crate::remote::repos`): which folders there are, and when a phone that
//! watches one is to be sent it again. Nothing is watched for that: what the
//! panes, the agents and the Git panel see anyway says when.

use std::path::Path;

use super::*;

impl App {
    /// The folders of the panes, tab for tab.
    pub(super) fn open_folders(&self) -> Vec<PathBuf> {
        self.folders_of(|_| true)
    }

    /// Those of the panes of which `is` says so.
    pub(super) fn folders_of(&self, is: impl Fn(u64) -> bool) -> Vec<PathBuf> {
        let mut windows: Vec<(i64, &Win)> = self.windows.values().map(|win| (listed_number(&win.window).unwrap_or(i64::MAX), win)).collect();
        windows.sort_by_key(|(number, _)| *number);
        let panes = windows.into_iter().flat_map(|(_, win)| &win.tabs).flat_map(|tab| tab.tree.ids()).filter(|id| is(*id)).filter_map(|id| self.panes.get(&id));
        let mut folders = Vec::new();
        for folder in panes.filter(|pane| pane.web.is_none()).filter_map(|pane| pane.cwd.as_ref().or(pane.git.cwd.as_ref())) {
            if !folders.contains(folder) {
                folders.push(folder.clone());
            }
        }
        folders
    }

    /// Something was done in pane `id`, maybe to files of its repository.
    pub(in crate::app) fn pane_worked(&mut self, id: u64) {
        if self.is_watched()
            && let Some(folder) = self.panes.get(&id).filter(|pane| pane.web.is_none()).and_then(|pane| pane.cwd.clone().or_else(|| pane.git.cwd.clone()))
        {
            self.folder_worked(&folder);
        }
    }

    /// Something was done to files of the repository that `folder` is in.
    pub(in crate::app) fn folder_worked(&mut self, folder: &Path) {
        if !self.is_watched() {
            return;
        }
        if let Some(running) = &self.remote.running
            && let Some(id) = running.link.repos.id_of(folder)
        {
            running.server.git_changed(&id);
        }
        self.lines_may_move();
    }

    /// Another folder is open, or one less.
    pub(in crate::app) fn repos_changed(&self) {
        if let Some(running) = &self.remote.running {
            running.server.git_repos_changed();
        }
    }

    /// A phone changed the repository at `root`: the windows see it at once.
    pub(super) fn repo_worked_on(&mut self, root: &Path) {
        self.folder_worked(root);
        for win in self.windows.values_mut() {
            win.git.refresh();
            win.sidebar.refresh_at = Some(Instant::now());
            win.window.request_redraw();
        }
        self.ask_git_of(root);
    }

    /// Has git asked again about the panes in the repository at `root`.
    pub(in crate::app) fn ask_git_of(&mut self, root: &Path) {
        let ids: Vec<u64> = self.panes.values().filter(|pane| pane.git.cwd.as_ref().is_some_and(|cwd| cwd.starts_with(root))).map(|pane| pane.id).collect();
        for id in ids {
            self.request_git(id, git::Ask::Now);
        }
    }
}
