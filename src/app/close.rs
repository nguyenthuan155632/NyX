use super::*;

/// What a close that waits for editors closes in the end.
#[derive(Debug, PartialEq)]
pub(crate) enum CloseTarget {
    Pane(u64),
    /// A tab, known by the panes it had (its index may change meanwhile).
    Tab(WindowId, Vec<u64>),
    Window(WindowId),
    App,
}

impl CloseTarget {
    /// Whether `other` asks for the same close: the same pane, window or
    /// app, or the same tab, known by any of its panes (the lists change as
    /// panes close and open while the close waits).
    pub(crate) fn same_close(&self, other: &CloseTarget) -> bool {
        match (self, other) {
            (CloseTarget::Tab(a, x), CloseTarget::Tab(b, y)) => a == b && x.iter().any(|id| y.contains(id)),
            _ => self == other,
        }
    }
}

/// Whether the editor of a pane is NyX's own, as far as that is known without
/// looking: it was opened on `editor`, or the same `trust` was found a moment
/// ago. It is looked up again when the foreground group `pgrp` changes, and
/// after a while: a shell without job control keeps one group throughout.
pub(super) fn known_own(editor: Option<startup::Editor>, trust: Option<Trust>, pgrp: Option<u32>, now: Instant) -> Option<bool> {
    if editor == Some(startup::Editor::Builtin) {
        return Some(true);
    }
    trust.filter(|t| t.pgrp == pgrp && now.duration_since(t.at) < TRUST_FOR).map(|t| t.own)
}

impl App {
    /// What runs in these panes, one entry per busy pane: the name of its
    /// program when known. Each terminal is asked now: the job the status
    /// bar last saw can be stale for a quiet one (`sleep 600`, an idle ssh).
    /// A pane whose program has ended runs nothing, and its pid may name
    /// another process by now.
    pub(super) fn running(&self, ids: impl IntoIterator<Item = u64>) -> Vec<Option<String>> {
        ids.into_iter()
            .filter_map(|id| self.panes.get(&id))
            // `nyx view` and a web pane's program hold nothing to lose.
            .filter(|p| !p.ended && p.web.is_none() && p.editor != Some(startup::Editor::View))
            .filter_map(|p| match p.pty.live_shell_pid().and_then(git::foreground_job) {
                Some(name) => Some(Some(name).filter(|n| !n.is_empty())),
                // A pane whose own program is an editor (from the finder)
                // rather than a shell: that program is the session leader,
                // so it looks like a shell at its prompt above.
                None if p.editor.is_some() => Some(p.pty.foreground_name().filter(|n| !n.is_empty())),
                None => p.commands.running().then_some(None),
            })
            .collect()
    }

    /// Whether closing `ids` (all of `scope`) may go ahead: asks in a sheet
    /// on `wid` when something still runs there.
    fn may_close(&mut self, scope: confirm::Scope, ids: Vec<u64>, wid: Option<WindowId>) -> bool {
        let Some(prompt) = confirm::prompt(scope, &self.running(ids)) else {
            return true;
        };
        self.end_voice();
        let window = wid.and_then(|w| self.windows.get(&w)).map(|w| &*w.window);
        confirm::ask(&prompt, window)
    }

    fn window_panes(&self, wid: WindowId) -> Vec<u64> {
        self.windows
            .get(&wid)
            .map(|w| w.tabs.iter().flat_map(|t| t.tree.ids()).collect())
            .unwrap_or_default()
    }

    /// ⌘W: close the pane, asking first if something runs in it.
    pub(super) fn ask_close_pane(&mut self, event_loop: &ActiveEventLoop, id: u64) {
        let wid = self.panes.get(&id).map(|p| p.window);
        self.begin_close(event_loop, confirm::Scope::Pane, CloseTarget::Pane(id), vec![id], wid);
    }

    /// The tab's close button: asks first if something runs in the tab.
    pub(super) fn ask_close_tab(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, index: usize) {
        let ids = self
            .windows
            .get(&wid)
            .and_then(|w| w.tabs.get(index))
            .map(|t| t.tree.ids())
            .unwrap_or_default();
        let target = CloseTarget::Tab(wid, ids.clone());
        self.begin_close(event_loop, confirm::Scope::Tab, target, ids, Some(wid));
    }

    /// The window's close button: asks first if something runs in it.
    pub(super) fn ask_close_window(&mut self, event_loop: &ActiveEventLoop, wid: WindowId) {
        let ids = self.window_panes(wid);
        self.begin_close(event_loop, confirm::Scope::Window, CloseTarget::Window(wid), ids, Some(wid));
    }

    /// ⌘Q, and Quit from the menu, the Dock or the system: quits, asking
    /// first if something runs in any pane. Panes that only hold a shell at
    /// its prompt close without asking; the session brings them back.
    pub(super) fn quit(&mut self, event_loop: &ActiveEventLoop) {
        let front = self.front_window();
        // Front window first, each window's tabs in order.
        let mut wins: Vec<(&WindowId, &Win)> = self.windows.iter().collect();
        wins.sort_by_key(|(_, w)| std::cmp::Reverse(w.recency()));
        let ids = wins.iter().flat_map(|(wid, _)| self.window_panes(**wid)).collect();
        // The session to come back to is the one before the editors close.
        if self.config.restore_session && !self.quit_session.pending() {
            let now = self.snapshot();
            self.quit_session.begin(|| now);
        }
        self.begin_close(event_loop, confirm::Scope::App, CloseTarget::App, ids, front);
    }

    pub(super) fn front_window(&self) -> Option<WindowId> {
        self.windows.iter().max_by_key(|(_, w)| w.recency()).map(|(&id, _)| id)
    }

    /// Whether the editor in pane `id` is NyX's own: the pane was opened
    /// on it, or the program in front is this executable (`nyx edit` typed
    /// at a prompt). A program on the other side of ssh is not.
    pub(super) fn own_editor(&mut self, id: u64) -> bool {
        let Some(pane) = self.panes.get_mut(&id) else {
            return false;
        };
        let pgrp = pane.pty.foreground_pgrp();
        let now = Instant::now();
        if let Some(own) = known_own(pane.editor, pane.own_editor, pgrp, now) {
            return own;
        }
        let own = own_exe().is_some_and(|own| runs_own_exe(&pane.pty.foreground_members(), own));
        pane.own_editor = Some(Trust { own, pgrp, at: now });
        own
    }

    /// Whether pane `id` runs an editor that can be sent its close key.
    fn in_editor(&self, id: u64) -> bool {
        self.panes.get(&id).is_some_and(|p| !p.ended && input::editor_mode(p.mode()))
    }

    /// Close `target` (the panes `ids`, all of `scope`). Programs other than
    /// editors are asked about first, in one confirmation; then each editor
    /// gets its close key and asks about its unsaved changes itself, and
    /// the close goes on once all have exited (see `closing`).
    fn begin_close(
        &mut self,
        event_loop: &ActiveEventLoop,
        scope: confirm::Scope,
        target: CloseTarget,
        ids: Vec<u64>,
        wid: Option<WindowId>,
    ) {
        self.begin_close_after(event_loop, scope, target, ids, wid, Vec::new());
    }

    /// `begin_close`, after an earlier round of the same close asked about
    /// the panes `asked` (see `close_waited`).
    fn begin_close_after(
        &mut self,
        event_loop: &ActiveEventLoop,
        scope: confirm::Scope,
        target: CloseTarget,
        ids: Vec<u64>,
        wid: Option<WindowId>,
        asked: Vec<u64>,
    ) {
        // Asked again while an editor's question is up: NyX asks itself, so
        // a question nobody can answer does not hold the close. Asked again
        // before that, the close goes on as it was.
        if let Some(pending) = self.closing.as_mut()
            && pending.target.same_close(&target)
        {
            pending.insist();
            return self.drive_closing(event_loop);
        }
        // A new close replaces one still waiting.
        self.closing = None;
        self.closing_due = None;
        if !matches!(target, CloseTarget::App) {
            self.abandon_quit();
        }
        let (mut editors, others): (Vec<u64>, Vec<u64>) = ids.into_iter().partition(|&id| self.in_editor(id));
        let busy: Vec<u64> = others.iter().copied().filter(|&id| !self.running([id]).is_empty()).collect();
        if !self.may_close(scope, others, wid) {
            self.abandon_quit();
            return;
        }
        if editors.is_empty() {
            self.finish_close(event_loop, target);
            return;
        }
        // The editor in view goes first.
        let shown = wid.and_then(|w| self.focused_pane(w));
        editors.sort_by_key(|&id| Some(id) != shown);
        let panes = self.target_panes(&target);
        let asked = asked.into_iter().chain(busy);
        self.closing = Some(closing::Closing::new(target, editors).with_panes(panes).with_asked(asked));
        self.drive_closing(event_loop);
    }

    /// The panes `target` closes, as it is now.
    fn target_panes(&self, target: &CloseTarget) -> Vec<u64> {
        match target {
            CloseTarget::Pane(id) => self.panes.contains_key(id).then_some(*id).into_iter().collect(),
            CloseTarget::Tab(wid, ids) => self
                .windows
                .get(wid)
                .and_then(|w| w.tabs.iter().find(|t| ids.iter().any(|&id| t.tree.contains(id))))
                .map(|t| t.tree.ids())
                .unwrap_or_default(),
            CloseTarget::Window(wid) => self.window_panes(*wid),
            CloseTarget::App => self.windows.keys().flat_map(|&wid| self.window_panes(wid)).collect(),
        }
    }

    /// What a close of `target` asks about, and the window it asks on.
    fn close_scope(&self, target: &CloseTarget) -> (confirm::Scope, Option<WindowId>) {
        match target {
            CloseTarget::Pane(id) => (confirm::Scope::Pane, self.panes.get(id).map(|p| p.window)),
            CloseTarget::Tab(wid, _) => (confirm::Scope::Tab, Some(*wid)),
            CloseTarget::Window(wid) => (confirm::Scope::Window, Some(*wid)),
            CloseTarget::App => (confirm::Scope::App, self.front_window()),
        }
    }

    /// A close waiting for editors may go ahead. Panes opened in its target
    /// meanwhile, and those that were idle when it began, have not been
    /// asked about: they are, the same way, before it closes (those still
    /// idle close without a question).
    fn close_waited(&mut self, event_loop: &ActiveEventLoop, pending: closing::Closing<CloseTarget>) {
        let now = self.target_panes(&pending.target);
        let mut fresh = pending.opened_since(now.iter().copied());
        let busy = |id: &u64| self.in_editor(*id) || !self.running([*id]).is_empty();
        let again: Vec<u64> = pending.not_asked(now).into_iter().filter(|id| !fresh.contains(id) && busy(id)).collect();
        fresh.extend(again);
        let asked = pending.asked().to_vec();
        let mut target = pending.target;
        if fresh.is_empty() {
            return self.finish_close(event_loop, target);
        }
        // Know the tab by its new panes too: the old ones may all be gone.
        if let CloseTarget::Tab(_, ids) = &mut target {
            ids.extend(&fresh);
        }
        let (scope, wid) = self.close_scope(&target);
        self.begin_close_after(event_loop, scope, target, fresh, wid, asked);
    }

    /// Move a close waiting for editors on, after something changed in one
    /// of them or its time ran out.
    pub(super) fn drive_closing(&mut self, event_loop: &ActiveEventLoop) {
        let Some(mut pending) = self.closing.take() else {
            return;
        };
        self.closing_due = None;
        let now = Instant::now();
        loop {
            let step = pending.step(now, |id| match self.panes.get(&id) {
                Some(p) => closing::EditorState {
                    // A pane NyX opened on an editor has no shell to come
                    // back to.
                    gone: closing::editor_gone(
                        p.ended,
                        input::editor_mode(p.mode()),
                        p.editor.is_none() && p.pty.shell_in_foreground(),
                    ),
                    asking: p.asking,
                },
                None => closing::EditorState { gone: true, asking: false },
            });
            match step {
                closing::Step::Send(id) => {
                    // The editor's question about unsaved changes shows in
                    // its pane, not under a preview.
                    self.stop_preview(id);
                    if let Some(wid) = self.panes.get(&id).map(|p| p.window)
                        && self.focused_pane(wid) == Some(id)
                    {
                        self.give_keys_to_pane(wid);
                    }
                    if let Some(pane) = self.panes.get(&id) {
                        pane.term.lock().term.scroll_display(Scroll::Bottom);
                        pane.write(closing::CLOSE_KEY);
                    }
                }
                closing::Step::Reveal(id) => {
                    self.stop_preview(id);
                    self.reveal_pane(id);
                }
                closing::Step::Wait(due) => {
                    self.closing_due = due;
                    self.closing = Some(pending);
                    return;
                }
                closing::Step::Done => return self.close_waited(event_loop, pending),
                closing::Step::Cancelled => return self.abandon_quit(),
                closing::Step::TimedOut => {
                    // Ask the usual way about it and the editors after it.
                    let (scope, wid) = self.close_scope(&pending.target);
                    if self.may_close(scope, pending.remaining(), wid) {
                        self.close_waited(event_loop, pending);
                    } else {
                        self.abandon_quit();
                    }
                    return;
                }
                closing::Step::Insisted(id) => {
                    // Declined: go on waiting for the editor.
                    let (scope, _) = self.close_scope(&pending.target);
                    self.end_voice();
                    let window = self.panes.get(&id).and_then(|p| self.windows.get(&p.window)).map(|w| &*w.window);
                    if confirm::ask(&confirm::still_asking(scope), window) {
                        return self.close_waited(event_loop, pending);
                    }
                }
            }
        }
    }

    /// A quit was called off: the session saves what is open again.
    fn abandon_quit(&mut self) {
        if self.quit_session.abandon() {
            self.mark_session();
        }
    }

    /// Bring pane `id` into view: its window in front, its tab selected,
    /// the pane focused, so its editor's question is seen and answered.
    pub(super) fn reveal_pane(&mut self, id: u64) {
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        let before = self.focused_pane(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(index) = win.tabs.iter().position(|t| t.tree.contains(id)) else {
            return;
        };
        win.tabs[index].focus = id;
        win.active = index;
        win.window.focus_window();
        self.after_focus(wid, before);
        self.give_keys_to_pane(wid);
        self.redraw(wid);
    }

    /// The focused pane of `wid` gets the keys: the sidebar lets go of them
    /// and the fields over the panes (search, finder, history, a tab's
    /// name) close, so an editor's question there can be answered; nor
    /// does the Git panel hide the pane (`git_lets_go`).
    pub(super) fn give_keys_to_pane(&mut self, wid: WindowId) {
        self.drop_menus(wid);
        self.close_lists(wid);
        self.git_lets_go(wid, true);
        if let Some(win) = self.windows.get_mut(&wid) {
            if let Some(pilot) = win.pilot.as_mut() {
                pilot.set_keys(crate::pilot::Keys::Pane);
            }
            win.sidebar.focused = false;
            let rename = win.tabs.iter().any(|t| t.rename.is_some());
            let (find, finder, history) = (win.find.is_some(), win.finder.is_some(), win.history.is_some());
            // The name typed is kept, as when clicking elsewhere.
            if rename {
                self.end_rename(wid, true);
            }
            if finder {
                self.close_finder(wid);
            }
            if history {
                self.close_history(wid);
            }
            if find {
                self.close_find(wid);
            }
        }
    }

    /// Close what a close was for, without asking again; what has gone
    /// meanwhile is skipped.
    fn finish_close(&mut self, event_loop: &ActiveEventLoop, target: CloseTarget) {
        match target {
            CloseTarget::Pane(id) => self.close_pane(event_loop, id),
            CloseTarget::Tab(wid, ids) => {
                let index = self
                    .windows
                    .get(&wid)
                    .and_then(|w| w.tabs.iter().position(|t| ids.iter().any(|&id| t.tree.contains(id))));
                if let Some(index) = index {
                    self.close_tab(event_loop, wid, index);
                }
            }
            CloseTarget::Window(wid) => {
                if self.windows.contains_key(&wid) {
                    self.close_window(event_loop, wid);
                }
            }
            CloseTarget::App => event_loop.exit(),
        }
    }

    /// Close one pane; its tab goes with its last pane, and so on upwards.
    pub(super) fn close_pane(&mut self, event_loop: &ActiveEventLoop, id: u64) {
        self.close_runs_of(&[id]);
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        let before = self.focused_pane(wid);
        match self.remove_pane(id) {
            None => {}
            Some(true) => self.close_window(event_loop, wid),
            Some(false) => self.after_focus(wid, before),
        }
    }

    /// Closes pane `id`, and its tab with its last pane. Whether its window has
    /// no tab left; `None` when the pane is in none. The caller sees to the
    /// focus, or to the window.
    pub(super) fn remove_pane(&mut self, id: u64) -> Option<bool> {
        let wid = self.panes.get(&id)?.window;
        let win = self.windows.get_mut(&wid)?;
        let index = win.tabs.iter().position(|t| t.tree.contains(id))?;
        let tab = &mut win.tabs[index];
        if tab.tree.len() == 1 {
            return self.remove_tab(wid, index);
        }
        if let Some(next) = tab.tree.remove(id)
            && tab.focus == id
        {
            // Not to a page that is hidden, while another pane shows.
            tab.focus = webpanes::in_sight([next].into_iter().chain(tab.tree.ids()), &tab.hidden).unwrap_or(next);
        }
        self.drop_panes(wid, &[id]);
        // The editor's pane of a file's tab gone: a session now.
        self.regroup(wid);
        Some(false)
    }

    pub(super) fn close_tab(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, index: usize) {
        let Some((tab, ids)) = self.windows.get(&wid).and_then(|w| w.tabs.get(index)).map(|t| (t.id, t.tree.ids())) else {
            return;
        };
        // That can take a tab before this one away.
        self.close_runs_of(&ids);
        let Some(index) = self.windows.get(&wid).and_then(|w| w.tabs.iter().position(|t| t.id == tab)) else {
            return;
        };
        let before = self.focused_pane(wid);
        match self.remove_tab(wid, index) {
            None => {}
            Some(true) => self.close_window(event_loop, wid),
            Some(false) => self.after_focus(wid, before),
        }
    }

    /// Closes tab `index` of window `wid` and its panes, as `remove_pane` does.
    fn remove_tab(&mut self, wid: WindowId, index: usize) -> Option<bool> {
        let win = self.windows.get(&wid).filter(|w| index < w.tabs.len())?;
        let kinds: Vec<groups::Kind> = win.tabs.iter().map(|t| self.tab_kind(t)).collect();
        let win = self.windows.get_mut(&wid)?;
        let tab = win.tabs.remove(index);
        // Closing the active tab stays in its group when it can.
        win.active = groups::after_close(&kinds, win.active, index).unwrap_or(0);
        // Indices of the tabs after it mean nothing now.
        win.last_tab_click = None;
        let empty = win.tabs.is_empty();
        self.drop_panes(wid, &tab.tree.ids());
        Some(empty)
    }

    fn close_window(&mut self, event_loop: &ActiveEventLoop, wid: WindowId) {
        self.close_runs_of(&self.window_panes(wid));
        let ids = self.window_panes(wid);
        // Before the window: the views of its pages are in it.
        self.let_go(&ids);
        self.windows.remove(&wid);
        if self.windows.is_empty() {
            // The editors of a quit closed every window: keep the session.
            if self.quit_session.pending() {
                self.save_session();
            } else {
                self.clear_session();
            }
            event_loop.exit();
        } else {
            self.mark_session();
        }
    }

    /// The panes `ids` of window `wid` close, and it stays.
    pub(super) fn drop_panes(&mut self, wid: WindowId, ids: &[u64]) {
        self.let_go(ids);
        self.remote_changed();
        if let Some(win) = self.windows.get_mut(&wid) {
            for &id in ids {
                win.surface.forget_pane(id);
                win.captured.forget(id);
            }
        }
    }
}
