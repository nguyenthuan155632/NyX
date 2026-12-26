//! The pages of sessions: where they go, how large they are, and when they
//! close.

use super::*;

impl App {
    /// The page of `member`, for the agent `name` in terminal pane `terminal`: in
    /// the tab of its run, which opens behind the one in front. What the person
    /// looks at and types into stays as it is.
    pub(super) fn open_session_page(&mut self, member: &Member, terminal: u64, name: &str) -> Option<u64> {
        let setup = self.swarm.setup(member.session)?;
        let (apart, shared) = (self.run_shares.place(member.run, setup.storage), self.run_shares.pages(member.run, &self.browsing));
        let web = Web::of_session(member.clone(), setup.engine, name.into(), apart, &shared);
        let page = match self.place_in_run(member.run) {
            Some((beside, split)) => self.split_for(beside, split, web),
            None => {
                let title = self.tab_of_run(member.run);
                self.add_tab_for(self.panes.get(&terminal)?.window, web, Some(title), false)
            }
        }?;
        self.swarm.page_opened(member.session, page);
        Some(page)
    }

    /// What the tab with the pages of `run` is called.
    fn tab_of_run(&self, run: RunId) -> String {
        format!("Swarm · {}", self.swarm.name(run).unwrap_or_default())
    }

    /// The page of pane `page` was of a run and is the person's now. A tab with
    /// no other page of a run in it is not called after one any more, unless the
    /// person named it.
    pub(super) fn name_left_tab(&mut self, page: u64) {
        let Some(tab) = self.tab_of(page) else { return };
        let of_run = |id: u64| self.web(id).is_some_and(|w| w.session.is_some());
        let of_a_run = tab.name.as_ref().is_some_and(|name| self.swarm.runs().any(|run| *name == self.tab_of_run(run)));
        if tab.tree.ids().into_iter().any(of_run) || !of_a_run {
            return;
        }
        let (wid, id) = (self.panes[&page].window, tab.id);
        if let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.iter_mut().find(|t| t.id == id)) {
            tab.name = None;
        }
        self.sync_title(wid);
        self.redraw(wid);
    }

    /// Beside which page of `run`, and on which side, its next one goes. `None`
    /// when it has none, and so no tab.
    fn place_in_run(&self, run: RunId) -> Option<(u64, Split)> {
        let of_run = |id: &u64| self.web(*id).and_then(|w| w.session.as_ref()).is_some_and(|s| s.run == run);
        let first = self.panes.keys().copied().find(of_run)?;
        let win = self.windows.get(&self.panes.get(&first)?.window)?;
        // Not beside what the person put there.
        let pages: Vec<(u64, Rect)> = self.tab_of(first)?.tree.layout(win.content(), PANE_GAP).into_iter().filter(|(id, _)| of_run(id)).collect();
        roomiest(&pages)
    }

    /// Whether web pane `id` is in a tab that is behind another one.
    pub(in crate::app) fn is_behind(&self, id: u64) -> bool {
        let win = self.panes.get(&id).and_then(|p| self.windows.get(&p.window));
        win.is_some_and(|win| !win.tabs.get(win.active).is_some_and(|t| t.tree.contains(id)))
    }

    /// The size that the session of web pane `id` was made with, if it was.
    pub(in crate::app) fn fixed_size(&self, id: u64) -> Option<swarm::Size> {
        self.swarm.setup(self.web(id)?.session.as_ref()?.session)?.viewport
    }

    /// The page of a session is out of sight again, behind another tab: it gets
    /// the size it works in (see `web_bands_with`). For one that is still shown;
    /// it is hidden next.
    pub(in crate::app) fn back_to_work(&mut self, id: u64, content: &objc2::runtime::AnyObject) {
        let shown = self.browsers.get(&id).is_some_and(webview::view::View::visible);
        if !shown || self.web(id).is_none_or(|w| w.session.is_none()) || !self.is_behind(id) {
            return;
        }
        if let Some(frame) = self.web_frame(id)
            && let Some(browser) = self.browsers.get(&id)
        {
            browser.place(content, Some(frame));
        }
    }

    /// Nobody drives these pages any more: they go, or stay to be looked at, and
    /// do not go on out of sight.
    pub(super) fn sessions_left(&mut self, left: impl IntoIterator<Item = teardown::Stays>) {
        for (id, effects) in left {
            self.web_effects(id, effects);
            if let Some(browser) = self.browsers.get(&id) {
                browser.rests_unseen();
            }
        }
    }

    /// Closes the web panes `pages`, and the tab of a run with the last of them.
    /// The terminal that made the run is in the same window, so that stays. A page
    /// that the person took over stays too, and its tab.
    pub(super) fn close_pages(&mut self, pages: &[u64]) {
        for &page in pages {
            let Some(wid) = self.panes.get(&page).map(|p| p.window) else {
                continue;
            };
            let before = self.focused_pane(wid);
            if self.remove_pane(page) == Some(false) {
                self.after_focus(wid, before);
            }
        }
        let left: Vec<u64> = self.panes.iter().filter(|(_, p)| p.web.as_ref().is_some_and(|w| w.apart.is_some() && w.session.is_none())).map(|(&id, _)| id).collect();
        left.into_iter().for_each(|page| self.name_left_tab(page));
        self.run_shares.forget_closed(&self.swarm);
    }
}

/// Of the pages at these places, the one with the most room, and the side of it
/// where another one leaves both the most: so they tile the tab.
pub(in crate::app) fn roomiest(pages: &[(u64, Rect)]) -> Option<(u64, Split)> {
    // The first of those that are alike.
    let most = pages.iter().rev().max_by(|a, b| (a.1.w * a.1.h).total_cmp(&(b.1.w * b.1.h)))?;
    Some((most.0, if most.1.w >= most.1.h { Split::Right } else { Split::Down }))
}
