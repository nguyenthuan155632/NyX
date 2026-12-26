use super::*;

impl App {
    /// Edit the address of pane `id`, all of it selected.
    pub(super) fn edit_address(&mut self, id: u64) {
        // What is composed belongs to the field that has the keys until now.
        if let Some(wid) = self.panes.get(&id).map(|p| p.window) {
            self.end_composition(wid, Some(id));
        }
        let Some(web) = self.web_mut(id) else {
            return;
        };
        if let Some(find) = &mut web.tools.find {
            find.keys = false;
        }
        web.page.edit();
        let url = web.page.edit_field().map(|f| f.text.clone()).unwrap_or_default();
        web.tools.suggest.start(&url);
        self.web_redraw(id);
    }

    /// The fields of web pane `id` let go of the keys: the address stays as
    /// it was, the search stays open.
    pub(super) fn leave_web_fields(&mut self, id: u64) {
        self.cancel_address(id);
        let wid = self.panes.get(&id).map(|p| p.window);
        if let Some(wid) = wid.filter(|_| self.web(id).is_some_and(|w| w.tools.find.as_ref().is_some_and(|f| f.keys))) {
            self.end_composition(wid, Some(id));
            if let Some(find) = self.web_mut(id).and_then(|w| w.tools.find.as_mut()) {
                find.keys = false;
            }
            self.web_redraw(id);
        }
    }

    /// Stop editing the address of pane `id`: it stays as it was.
    pub(super) fn cancel_address(&mut self, id: u64) {
        let Some(wid) = self.panes.get(&id).filter(|p| p.web.as_ref().is_some_and(Web::editing)).map(|p| p.window) else {
            return;
        };
        self.end_composition(wid, Some(id));
        if let Some(web) = self.web_mut(id) {
            web.page.edit_cancel();
            web.tools.suggest = Default::default();
        }
        self.web_redraw(id);
    }

    /// ⌘. ⇧⌘. and ⌥⌘. act on a page of window `wid` whichever pane has the
    /// focus. False when the key is none of them, or no page is there for
    /// it.
    pub(super) fn any_page_key(&mut self, wid: WindowId, event: &KeyEvent, mods: ModifiersState) -> bool {
        if !mods.super_key() {
            return false;
        }
        let Some(key) = webpanes::page_key(input::shortcut_key(event, mods).as_deref(), mods) else {
            return false;
        };
        let shifted = input::shifted_period(&event.key_without_modifiers(), event.physical_key);
        let Some((key, id)) = self.windows.get(&wid).and_then(|win| self.page_for(win, key, shifted)) else {
            return false;
        };
        if !event.repeat {
            self.act_on_page(key, id);
        }
        true
    }

    /// What `key` does in window `win`, and to which page (see
    /// `webpanes::page_key_on`).
    pub(super) fn page_for(&self, win: &Win, key: webpanes::PageKey, shifted: bool) -> Option<(webpanes::PageKey, u64)> {
        // The nearest first: the focused pane, its tab, the other tabs.
        let tab = win.tabs.get(win.active);
        let focus = tab.map(|t| t.focus);
        let here = tab.map(|t| t.tree.ids()).unwrap_or_default();
        // Of several sessions out of sight nobody could say which one it was:
        // they can only be gone to.
        let blind = |id: &u64| key != webpanes::PageKey::GoTo && !here.contains(id) && self.web(*id).is_some_and(|w| w.session.is_some());
        let blind: Vec<u64> = win.tabs.iter().flat_map(|t| t.tree.ids()).filter(blind).collect();
        let all = win.tabs.iter().flat_map(|t| t.tree.ids());
        let mut ids: Vec<u64> = Vec::new();
        for id in focus.into_iter().chain(here).chain(all) {
            if !ids.contains(&id) && !blind.contains(&id) {
                ids.push(id);
            }
        }
        let pages: Vec<webpanes::Candidate> = ids
            .iter()
            .filter_map(|&pane| {
                let view = self.web(pane)?.page.view();
                Some(webpanes::Candidate { pane, driver: view.driver, asking: view.prompt.is_some() || view.dialog, focused: focus == Some(pane) })
            })
            .collect();
        webpanes::page_key_on(key, shifted, &pages)
    }

    /// Does what `key` does to pane `id`'s page.
    pub(super) fn act_on_page(&mut self, key: webpanes::PageKey, id: u64) {
        match key {
            webpanes::PageKey::TakeOver => self.on_page(id, browsing::Page::take_over),
            webpanes::PageKey::HandBack => self.hand_back(id),
            webpanes::PageKey::GoTo => {
                // The prompt's keys are its own, not the address's.
                self.cancel_address(id);
                // The page's own message has them once no field or list does.
                if self.web(id).is_some_and(|w| w.page.view().dialog) {
                    self.leave_web_fields(id);
                    self.close_web_list(id);
                }
                self.reveal_pane(id);
            }
        }
    }

    /// The person gives pane `id`'s page back to its agent, from any tab: a
    /// page out of sight is not looked at, so its inspector goes now.
    fn hand_back(&mut self, id: u64) {
        self.on_page(id, browsing::Page::hand_back);
        self.close_driven_inspector(id);
    }

    /// A frame of window `wid` is on screen: the person can read, and
    /// answer, what its web panes ask in it, unless something lies over it.
    pub(super) fn prompts_shown(&mut self, wid: WindowId) {
        let now = Instant::now();
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let (covered, panel) = (win.all_covered(), win.git_over());
        for (id, rect) in &win.rects {
            if let Some(web) = self.panes.get_mut(id).and_then(|p| p.web.as_mut()) {
                web.drawn = web.page.view().prompt.map(|p| p.id);
                if !webpanes::readable(*rect, covered, panel) {
                    continue;
                }
                if let Some(prompt) = web.drawn {
                    web.page.seen(prompt, now);
                }
                web.dialogs.seen(now);
            }
        }
    }

    /// The answers pane `id`'s prompt has buttons for now.
    pub(super) fn web_offers(&self, wid: WindowId, id: u64) -> webpanes::Offers {
        let Some(win) = self.windows.get(&wid) else {
            return Default::default();
        };
        let Some(i) = win.rects.iter().position(|(p, _)| *p == id) else {
            return Default::default();
        };
        let has = |hit: Hit| win.chrome.as_ref().is_some_and(|(_, l)| l.hits.iter().any(|(_, h)| *h == hit));
        let open = self.web(id).is_some_and(|w| w.page.view().prompt.is_some());
        webpanes::Offers { open, deny: has(Hit::WebDeny(i)), once: has(Hit::WebOnce(i)), always: has(Hit::WebAlways(i)) }
    }

    /// A key while web pane `id` is focused: one the page gave back, or any
    /// while it does not have them.
    pub(super) fn web_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, event: &KeyEvent, mods: ModifiersState) {
        let mut action = if mods.super_key() { cmd_action(event, mods) } else { None };
        let Some(web) = self.web(id) else {
            return;
        };
        // ⇧⌘G is the match before while a search is open here, as in a
        // terminal's; else it stays the Git panel.
        if web.tools.find.is_some() {
            action = action.map(actions::in_search);
        }
        if web.editing() {
            self.address_key(event_loop, wid, id, event, mods, action);
            return;
        }
        let (listed, finding, dialog) = (web.tools.list.is_some(), web.tools.has_keys(), web.dialog_keys());
        self.update_chrome(wid);
        let used = webpanes::key_use(&event.logical_key, input::shortcut_key(event, mods).as_deref(), mods, action, self.web_offers(wid, id));
        // A prompt is answered whatever is open beside it.
        if matches!(used, webpanes::KeyUse::Answer(_)) {
            self.use_key(event_loop, wid, id, used, event.repeat);
        } else if listed {
            self.web_list_key(event_loop, wid, id, event, mods, action);
        } else if finding {
            self.web_find_key(event_loop, wid, id, event, mods, action);
        } else if dialog {
            self.web_dialog_key(event_loop, wid, id, event, mods, action);
        } else if event.logical_key == Key::Named(NamedKey::Escape) && mods.is_empty() {
            // Held down it does one of these, not the next too.
            if event.repeat {
                return;
            }
            if self.web(id).is_some_and(|w| w.tools.find.is_some()) {
                self.close_web_find(id);
            } else if self.fills_tab(wid, id) {
                self.toggle_bigger(wid, id);
            }
        } else {
            self.use_key(event_loop, wid, id, used, event.repeat);
        }
    }

    /// Do what a key does in web pane `id`.
    pub(super) fn use_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, used: webpanes::KeyUse, repeat: bool) {
        use webpanes::KeyUse;
        if repeat && !webpanes::repeats(used) {
            return;
        }
        // Another page takes the list's place.
        if matches!(used, KeyUse::Reload | KeyUse::Back | KeyUse::Forward) {
            self.close_web_list(id);
        }
        match used {
            KeyUse::Answer(answer) => self.web_answer(id, answer),
            KeyUse::Reload => self.on_page(id, |page, _| page.reload()),
            KeyUse::Stop => self.on_page(id, |page, _| page.stop()),
            KeyUse::Back => self.web_back(event_loop, id),
            KeyUse::Forward => self.web_forward(id),
            KeyUse::Address => self.edit_address(id),
            KeyUse::System => self.on_page(id, |page, _| page.open_system()),
            KeyUse::Zoom(dir) => {
                let Some(web) = self.web_mut(id) else {
                    return;
                };
                web.zoom = previewing::zoom_step(web.zoom, dir);
                let (zoom, private) = (web.zoom, !web.kept());
                let Some(browser) = self.browsers.get(&id) else {
                    return;
                };
                browser.set_zoom(zoom);
                if dir == 0 {
                    browser.unpinch();
                }
                let Some(host) = browser.host() else {
                    return;
                };
                if private {
                    if let Some(web) = self.web_mut(id) {
                        web.keeps.zooms.insert(host, zoom);
                    }
                } else if self.stores.sites.set_zoom(&host, zoom) {
                    self.stores.settled(Instant::now());
                }
            }
            KeyUse::Find => self.web_find(id),
            KeyUse::FindStep(forward) => {
                if self.web(id).is_some_and(|w| w.tools.find.is_some()) {
                    self.search_page(id, forward);
                } else {
                    self.web_find(id);
                }
            }
            KeyUse::Run(action) => self.run(event_loop, wid, action),
            KeyUse::Nothing => {}
        }
    }

    /// A key while the address of web pane `id` is edited.
    fn address_key(
        &mut self,
        event_loop: &ActiveEventLoop,
        wid: WindowId,
        id: u64,
        event: &KeyEvent,
        mods: ModifiersState,
        action: Option<Action>,
    ) {
        use webpanes::FieldKey;
        let asks = self.web(id).is_some_and(|w| w.page.view().prompt.is_some());
        let key = webpanes::field_key(&event.logical_key, input::shortcut_key(event, mods).as_deref(), mods, action, asks);
        match key {
            key if event.repeat && !webpanes::field_repeats(key) => {}
            FieldKey::Commit => {
                self.close_web_list(id);
                let chosen = self.web_mut(id).and_then(|w| {
                    let chosen = w.tools.suggest.chosen().map(str::to_string);
                    w.tools.suggest = Default::default();
                    chosen
                });
                match chosen {
                    Some(url) => self.on_page(id, |page, _| page.go(&url)),
                    None => self.on_page(id, |page, _| page.edit_commit()),
                }
            }
            FieldKey::Cancel => self.cancel_address(id),
            // ⌘L again.
            FieldKey::Pane(webpanes::KeyUse::Address) => self.web_field_key(id, FieldKey::Edit(tabs::Rename::select_all), event),
            FieldKey::Step(by) if self.web_mut(id).is_some_and(|w| w.tools.suggest.step(by)) => self.web_redraw(id),
            FieldKey::Pane(used) => {
                if !webpanes::keeps_address(used) {
                    self.cancel_address(id);
                }
                self.use_key(event_loop, wid, id, used, event.repeat);
            }
            key => self.web_field_key(id, key, event),
        }
    }

    /// A key that edits the field of web pane `id` that has the keys.
    pub(super) fn web_field_key(&mut self, id: u64, key: webpanes::FieldKey, event: &KeyEvent) {
        use webpanes::FieldKey;
        let pasted = matches!(key, FieldKey::Paste).then(|| self.clipboard_text());
        let Some(field) = self.web_mut(id).and_then(Web::field_mut) else {
            return;
        };
        match key {
            FieldKey::Edit(edit) => edit(field),
            FieldKey::Step(by) | FieldKey::Page(by) => webpanes::ends(by)(field),
            FieldKey::Type => match &event.text {
                Some(text) => field.insert(text),
                None => return,
            },
            // One line of it, as the field is.
            FieldKey::Paste => field.insert(tabs::first_line(&pasted.unwrap_or_default())),
            FieldKey::Copy | FieldKey::Cut => {
                let Some(text) = field.selection().map(str::to_string) else {
                    return;
                };
                if matches!(key, FieldKey::Cut) {
                    field.backspace();
                }
                self.set_clipboard(text);
            }
            FieldKey::Commit | FieldKey::Cancel | FieldKey::Pane(_) | FieldKey::Nothing => return,
        }
        self.web_typed(id);
    }

    /// The field of web pane `id` that has the keys may hold another text:
    /// what goes with it follows.
    pub(super) fn web_typed(&mut self, id: u64) {
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        if let Some(field) = web.page.edit_field() {
            web.tools.suggest.typed(&field.text, &self.stores.history, &self.stores.bookmarks);
        } else if web.tools.list.is_none()
            && web.tools.has_keys()
            && let Some(find) = &mut web.tools.find
        {
            find.typed(Instant::now());
        }
        web.refresh();
        self.update_web_list(id);
        self.web_redraw(id);
    }

    /// The person answers the prompt of web pane `id` that is on screen. One
    /// that came since is not answered: nobody has read it.
    fn web_answer(&mut self, id: u64, answer: browsing::Answer) {
        if let Some(prompt) = self.web(id).and_then(|w| w.drawn) {
            self.on_page(id, |page, now| page.answer(answer, prompt, now));
        }
    }

    /// Back a page. "Go back" of a bad certificate's error page leaves it
    /// also when there is no page before: the pane closes.
    pub(super) fn web_back(&mut self, event_loop: &ActiveEventLoop, id: u64) {
        let Some(web) = self.web(id) else {
            return;
        };
        let view = web.page.view();
        if view.can_back {
            self.on_page(id, |page, _| page.back());
        } else if matches!(view.shown, browsing::Shown::Failed { failure: browsing::Failure::Certificate(_), .. }) {
            self.ask_close_pane(event_loop, id);
        }
    }

    pub(super) fn web_forward(&mut self, id: u64) {
        if self.web(id).is_some_and(|w| w.page.view().can_forward) {
            self.on_page(id, |page, _| page.forward());
        }
    }

    /// A click on `hit` in the chrome of web pane `id`, which gets the
    /// focus, but for the ✕: closing a page beside a terminal leaves the keys
    /// where they are.
    pub(super) fn web_click(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, hit: Hit) {
        if let Hit::WebClose(_) = hit {
            return self.ask_close_pane(event_loop, id);
        }
        self.focus_pane(wid, id);
        if let Hit::WebAddress(_) = hit {
            if self.web(id).is_some_and(Web::editing) {
                // Clicked again: nothing selected, to type on.
                self.end_composition(wid, Some(id));
                if let Some(field) = self.web_mut(id).and_then(|w| w.page.edit_field()) {
                    field.end();
                }
                self.web_redraw(id);
            } else {
                self.edit_address(id);
            }
            return;
        }
        if let Hit::WebExtra(_, hit) = hit {
            return self.web_extra_click(wid, id, hit);
        }
        self.cancel_address(id);
        if matches!(hit, Hit::WebBack(_) | Hit::WebForward(_) | Hit::WebReload(_) | Hit::WebRetry(_)) {
            self.close_web_list(id);
        }
        match hit {
            Hit::WebBack(_) => self.web_back(event_loop, id),
            Hit::WebForward(_) => self.web_forward(id),
            Hit::WebReload(_) | Hit::WebRetry(_) => self.on_page(id, |page, _| page.reload()),
            Hit::WebSystem(_) => self.on_page(id, |page, _| page.open_system()),
            Hit::WebTakeOver(_) => self.on_page(id, browsing::Page::take_over),
            Hit::WebHandBack(_) => self.hand_back(id),
            Hit::WebDeny(_) => self.web_answer(id, browsing::Answer::Deny),
            Hit::WebOnce(_) => self.web_answer(id, browsing::Answer::Once),
            Hit::WebAlways(_) => self.web_answer(id, browsing::Answer::Always),
            _ => {}
        }
    }
}
