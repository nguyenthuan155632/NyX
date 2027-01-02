use super::*;

impl App {
    /// What `run` does, but for the keys Pilot has.
    pub(super) fn act(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, action: Action) {
        if let Some(id) = self.focused(wid).filter(|p| p.web.is_some()).map(|p| p.id) {
            // From the sidebar or the Git panel; the pane's own keys come to
            // `web_key`.
            if action.searches() {
                self.give_keys_to_pane(wid);
                self.web_find(id);
                return;
            }
            if webpanes::acts_on_text(action) {
                return;
            }
        }
        // The search field gets the keys: the Git panel lets go of them,
        // or what is typed there would go to the panel; nor does the panel
        // hide the field (expanded, or over the panes).
        let searched = action.searches() && self.focused_pane(wid).is_some();
        if searched {
            self.git_lets_go(wid, true);
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let (count, active) = (win.tabs.len(), win.active);
        match action {
            Action::NewTab => {
                let cwd = self.focused_pane(wid).and_then(|id| self.pane_cwd(id));
                if let Err(err) = self.add_tab(wid, cwd) {
                    eprintln!("nyx: cannot open tab: {err}");
                }
            }
            Action::NewWindow => self.open_window(event_loop, None),
            Action::SplitRight => self.split(wid, Split::Right),
            Action::SplitDown => self.split(wid, Split::Down),
            Action::ClosePane => {
                if let Some(id) = self.focused_pane(wid) {
                    self.ask_close_pane(event_loop, id);
                }
            }
            Action::Quit => self.quit(event_loop),
            Action::NextTab => self.select_tab(wid, (active + 1) % count.max(1)),
            Action::PrevTab => self.select_tab(wid, (active + count.max(1) - 1) % count.max(1)),
            Action::SelectTab(index) => self.select_tab(wid, index),
            // Cmd+9 is the last tab, as in browsers.
            Action::LastTab => self.select_tab(wid, count.saturating_sub(1)),
            Action::Focus(dir) => self.move_focus(wid, dir),
            Action::ClearScrollback => {
                if let Some(pane) = self.focused(wid) {
                    pane.term.lock().clear_scrollback();
                    pane.write(&b"\x0c"[..]);
                    self.screen_changed(pane.id);
                    self.redraw(wid);
                }
            }
            Action::Copy => {
                let text = self
                    .focused(wid)
                    .and_then(|p| p.term.lock().term.selection_to_string());
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    self.set_clipboard(text);
                }
            }
            Action::Paste => {
                let text = self.clipboard_text();
                self.paste(wid, &text);
            }
            Action::FontBigger => {
                self.font_size = (self.font_size + 1.0).min(72.0);
                self.refresh_metrics(None);
            }
            Action::FontSmaller => {
                self.font_size = (self.font_size - 1.0).max(6.0);
                self.refresh_metrics(None);
            }
            Action::FontReset => {
                self.font_size = self.config.font_size;
                self.refresh_metrics(None);
            }
            Action::ToggleWatermark => {
                self.glass.watermark = !self.glass.watermark;
                self.save_glass();
                for win in self.windows.values() {
                    win.window.request_redraw();
                }
            }
            Action::ToggleGlass => {
                self.drop_menus(wid);
                let focus = self.focused_pane(wid);
                self.end_composition(wid, focus);
                let Some(win) = self.windows.get_mut(&wid) else {
                    return;
                };
                win.glass_open = !win.glass_open;
                win.finder = None;
                win.history = None;
                win.window.request_redraw();
                self.close_lists(wid);
            }
            Action::ToggleFinder => self.toggle_finder(wid, finder::Mode::Files),
            Action::SearchFiles => self.toggle_finder(wid, finder::Mode::Text),
            Action::ToggleHistory => self.toggle_history(wid),
            Action::ToggleSwarm => self.toggle_workers(wid),
            Action::TogglePhone => self.toggle_phone(wid),
            Action::RenameTab => self.start_rename(wid),
            Action::ToggleSidebar => self.toggle_sidebar(wid),
            Action::FocusSidebar => self.focus_sidebar(wid),
            Action::ToggleGit => self.toggle_git(wid),
            Action::ExpandGit => self.expand_git(wid),
            Action::SelectAll => {
                if let Some(pane) = self.focused(wid) {
                    let mut guard = pane.term.lock();
                    let term = &mut guard.term;
                    match find::select_all_range(term) {
                        Some((first, last)) => {
                            term.start_selection(SelectionKind::Lines, first, Side::Left);
                            term.update_selection(last, Side::Right);
                        }
                        None => term.clear_selection(),
                    }
                    drop(guard);
                    self.redraw(wid);
                }
            }
            Action::ScrollTop => self.scroll_focused(wid, Scroll::Top),
            Action::ScrollBottom => self.scroll_focused(wid, Scroll::Bottom),
            Action::ScrollPageUp => self.scroll_focused(wid, Scroll::PageUp),
            Action::ScrollPageDown => self.scroll_focused(wid, Scroll::PageDown),
            Action::PromptPrev | Action::PromptNext => {
                if let Some(pane) = self.focused(wid) {
                    let mut guard = pane.term.lock();
                    let term = &mut guard.term;
                    if let Some(offset) = find::prompt_offset(term, action == Action::PromptPrev) {
                        let delta = offset as i32 - term.display_offset() as i32;
                        term.scroll_display(Scroll::Delta(delta));
                    }
                    drop(guard);
                    self.redraw(wid);
                }
            }
            Action::ToggleFullscreen => {
                let full = win.window.fullscreen().is_some();
                if !full {
                    win.note_windowed_frame();
                }
                win.window
                    .set_fullscreen(if full { None } else { Some(Fullscreen::Borderless(None)) });
            }
            Action::Find => self.open_find(wid),
            Action::FindNext | Action::FindPrev => {
                if win.find.is_none() {
                    self.open_find(wid);
                } else {
                    self.find_step(wid, action == Action::FindNext);
                }
            }
            Action::TogglePreview => {
                if let Some(id) = self.focused_pane(wid) {
                    self.toggle_preview(id);
                }
            }
            // Only a preview and a web page reload (see `preview_key` and
            // `web_key`).
            Action::Reload => {}
            Action::WebPage => match self.focused(wid).filter(|p| p.web.is_some()).map(|p| p.id) {
                Some(id) => {
                    // From the sidebar or the Git panel: what is typed goes
                    // to the address now.
                    self.give_keys_to_pane(wid);
                    self.edit_address(id);
                }
                None => {
                    self.open_web_tab(wid, PERSONS, None, true);
                }
            },
            Action::ChromePage => {
                self.give_keys_to_pane(wid);
                self.open_web_tab(wid, (browsing::Profile::Person, browsing::Engine::Chrome), None, true);
            }
            Action::ToggleVoice => self.toggle_voice(),
            Action::TogglePilot => self.toggle_pilot(wid),
            // For the window that has one: `CouncilAct::Cycle`.
            Action::ToggleCouncil => {}
            Action::SwitchEngine => self.switch_engine(),
            Action::ToggleWebPanes => self.toggle_web_panes(wid),
            Action::PrivateTab => {
                self.give_keys_to_pane(wid);
                self.open_web_tab(wid, (browsing::Profile::Private, browsing::Engine::WebKit), None, true);
            }
            Action::WebHistory => self.web_list(wid, ui::webextras::ListKind::History),
            Action::Bookmarks => self.web_list(wid, ui::webextras::ListKind::Bookmarks),
            Action::Downloads => self.web_list(wid, ui::webextras::ListKind::Downloads),
            Action::TakeOver | Action::HandBack | Action::WaitingPage => {
                let key = match action {
                    Action::TakeOver => webpanes::PageKey::TakeOver,
                    Action::HandBack => webpanes::PageKey::HandBack,
                    _ => webpanes::PageKey::GoTo,
                };
                if let Some((key, id)) = self.windows.get(&wid).and_then(|win| self.page_for(win, key, false)) {
                    self.act_on_page(key, id);
                }
            }
            Action::WebBack if self.back_from_finding(wid) => {}
            Action::Bookmark
            | Action::PageSource
            | Action::Inspect
            | Action::Print
            | Action::Bigger
            | Action::WebBack
            | Action::WebForward
            | Action::SystemBrowser => {
                let Some(id) = self.focused(wid).filter(|p| p.web.is_some()).map(|p| p.id) else {
                    return;
                };
                match action {
                    Action::Bookmark => self.bookmark_page(id),
                    Action::PageSource => self.ask_source(id),
                    Action::Inspect => self.inspect_page(id),
                    Action::Print => self.print_page(id),
                    Action::WebBack => self.web_back(event_loop, id),
                    Action::WebForward => self.web_forward(id),
                    Action::SystemBrowser => self.on_page(id, |page, _| page.open_system()),
                    _ => self.toggle_bigger(wid, id),
                }
            }
        }
    }

    /// Runs `action` as the menu names it, whatever has the focus: some keys
    /// do something else in a web pane.
    pub(super) fn choose(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, action: Action) {
        let focused = self.focused(wid).map(|p| (p.id, p.web.is_some(), p.preview.is_some()));
        match (action, focused) {
            // ⌘L edits the address there.
            (Action::WebPage, _) => {
                self.give_keys_to_pane(wid);
                self.open_web_tab(wid, PERSONS, None, true);
            }
            (Action::Reload, Some((id, true, _))) => {
                // As its button does.
                self.cancel_address(id);
                self.close_web_list(id);
                self.on_page(id, |page, _| page.reload());
            }
            (Action::Reload, Some((id, _, true))) => self.render_preview(id),
            // Its keys only take the keys while something else has them.
            (Action::TogglePilot, _) if self.windows.get(&wid).is_some_and(|w| w.pilot.is_some()) => self.close_pilot(wid),
            _ => self.run(event_loop, wid, action),
        }
    }

    /// Scroll an overflowing tab strip by `delta` tabs of the active
    /// group, which may take the active tab out of view. The layout clamps
    /// the result.
    pub(super) fn scroll_tabs(&mut self, wid: WindowId, delta: i32) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let Some(kind) = win.tabs.get(win.active).map(|t| self.tab_kind(t)) else {
            return;
        };
        let count = win.tabs.iter().filter(|t| self.tab_kind(t) == kind).count();
        if let Some(win) = self.windows.get_mut(&wid) {
            let max = count.saturating_sub(1) as i64;
            let scroll = &mut win.tab_scroll[kind.index()];
            let to = (*scroll as i64 + delta as i64).clamp(0, max) as usize;
            if to != *scroll {
                *scroll = to;
                win.reveal_active = false;
                win.window.request_redraw();
            }
        }
    }

    pub(super) fn select_tab(&mut self, wid: WindowId, index: usize) {
        let before = self.focused_pane(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if index == win.active {
            // Already active, maybe scrolled out of the tab strip.
            win.reveal_active = true;
            win.window.request_redraw();
            return;
        }
        if index >= win.tabs.len() {
            return;
        }
        win.active = index;
        self.after_focus(wid, before);
    }

    /// Every window's tabs for a `tabs` request: windows from front to
    /// back, titles as the tab bar shows them. Windows not on screen yet
    /// have no number and are left out.
    pub(super) fn tab_list(&self) -> Vec<instance::TabEntry> {
        let mut wins: Vec<&Win> = self.windows.values().collect();
        wins.sort_by_key(|w| std::cmp::Reverse(w.recency()));
        let mut list = Vec::new();
        for win in wins {
            let Some(number) = listed_number(&win.window) else {
                continue;
            };
            for (index, tab) in win.tabs.iter().enumerate() {
                list.push(instance::TabEntry {
                    window: number,
                    index,
                    selected: index == win.active,
                    title: self.listed_title(tab),
                    kind: self.tab_kind(tab).name(),
                    id: tab.id,
                });
            }
        }
        list
    }

    /// A `tab` request: select the tab as a click on it does, without
    /// bringing its window forward.
    pub(super) fn select_numbered_tab(&mut self, select: instance::SelectTab) -> Result<(), String> {
        let (wid, index) = match select {
            instance::SelectTab::At { window, index } => {
                let (&wid, win) = self
                    .windows
                    .iter()
                    .find(|(_, w)| listed_number(&w.window) == Some(window))
                    .ok_or_else(|| format!("no window {window}"))?;
                if index >= win.tabs.len() {
                    return Err(format!("no tab {index} in window {window}"));
                }
                (wid, index)
            }
            // Only listed windows, as `tabs` lists them.
            instance::SelectTab::Id(id) => self
                .windows
                .iter()
                .filter(|(_, w)| listed_number(&w.window).is_some())
                .find_map(|(&wid, w)| w.tabs.iter().position(|t| t.id == id).map(|i| (wid, i)))
                .ok_or_else(|| format!("no tab with id {id}"))?,
        };
        self.select_tab(wid, index);
        Ok(())
    }

    pub(super) fn focus_pane(&mut self, wid: WindowId, id: u64) {
        let before = self.focused_pane(wid);
        if before == Some(id) {
            return;
        }
        if let Some(win) = self.windows.get_mut(&wid)
            && let Some(tab) = win.tabs.get_mut(win.active)
            && tab.tree.contains(id)
        {
            tab.focus = id;
            self.after_focus(wid, before);
        }
    }

    fn move_focus(&mut self, wid: WindowId, dir: Dir) {
        // The panes behind one that fills the tab are there to go to.
        if let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.get_mut(w.active))
            && tab.bigger.take().is_some()
        {
            self.relayout(wid);
        }
        let (Some(win), Some(from)) = (self.windows.get(&wid), self.focused_pane(wid)) else {
            return;
        };
        if let Some(to) = panes::neighbor(&win.rects, from, dir) {
            self.focus_pane(wid, to);
        }
    }
}
