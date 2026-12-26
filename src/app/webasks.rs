use super::*;

/// What a page asks of the person beside its content: files to keep, things of
/// this Mac to use, its dialogs, files to send. An agent that drives the page
/// answers none of it.
impl App {
    // Downloads

    /// Pane `pane`'s page sends the file `name`: download `id`. `foreign`: a
    /// frame of another site does. `began`: when.
    pub(super) fn download_asked(&mut self, pane: u64, id: u64, host: String, name: &str, (foreign, began): (bool, Instant)) {
        let name = webdownloads::file_name(name);
        let Some(web) = self.web_mut(pane) else {
            webview::browser::download_cancel(id);
            return;
        };
        let private = !web.kept();
        let asked = web.page.download(id, &name, &host, foreign, began, Instant::now());
        self.downloads.offer(webdownloads::Offer { id, pane, name, host, private });
        match asked {
            Some(effects) => self.web_effects(pane, effects),
            None => self.start_download(id),
        }
    }

    /// Lets download `id` go to the Downloads folder, under a name nothing
    /// there has.
    pub(super) fn start_download(&mut self, id: u64) {
        let Some(offer) = self.downloads.take_offer(id) else {
            return;
        };
        let (pane, now) = (offer.pane, Instant::now());
        let dir = dirs::download_dir().or_else(|| dirs::home_dir().map(|h| h.join("Downloads"))).unwrap_or_default();
        let made = std::fs::create_dir_all(&dir);
        let free = webdownloads::names(&offer.name)
            .map(|name| dir.join(name))
            // One on its way there may not have made its file yet.
            .find(|path| made.is_ok() && !self.downloads.writes(path) && webview::browser::download_to(id, path));
        let there = free.is_some();
        let path = free.unwrap_or_else(|| dir.join(&offer.name));
        self.downloads.start(offer, path, now);
        if there {
            self.redraw_webs();
        } else {
            webview::browser::download_cancel(id);
            self.download_over(pane, id, Err("NyX could not write to the Downloads folder"));
        }
    }

    /// Download `id` is not wanted.
    pub(super) fn drop_download(&mut self, id: u64) {
        self.downloads.take_offer(id);
        webview::browser::download_cancel(id);
    }

    /// Download `id` of pane `pane` is over; the pane may be gone.
    pub(super) fn download_over(&mut self, pane: u64, id: u64, result: Result<&Path, &str>) {
        let size = result.map(|path| path.metadata().map_or(0, |m| m.len())).map_err(str::to_string);
        self.downloads.take_offer(id);
        if let Some(Some(record)) = self.downloads.end(id, size, history::now()) {
            self.stores.downloads.add(record);
            self.stores.downloaded(Instant::now());
        }
        self.on_page(pane, |page, now| page.downloaded(id, result, now));
        self.forget_private_downloads();
        self.redraw_webs();
    }

    /// Once no private tab and no session is open, nothing says what they
    /// downloaded.
    pub(super) fn forget_private_downloads(&mut self) {
        if self.teardown().forget_private() {
            self.redraw_webs();
        }
    }

    /// NyX quits: what is under way ends, and the list says so.
    pub(super) fn end_downloads(&mut self) {
        for row in self.downloads.going() {
            let stopped = webview::browser::download_cancel(row.id);
            if let Some(Some(record)) = self.downloads.end(row.id, webdownloads::at_quit(&row.path, stopped), history::now()) {
                self.stores.downloads.add(record);
                self.stores.downloaded(Instant::now());
            }
        }
    }

    pub(super) fn lists_downloads(&self, id: u64) -> bool {
        self.web(id).and_then(|w| w.tools.list.as_ref()).is_some_and(|l| l.shown.kind == ui::webextras::ListKind::Downloads)
    }

    /// Does `act` with the file of row `row` of pane `id`'s list, or lets the
    /// list say that it is gone.
    pub(super) fn on_file(&mut self, id: u64, row: usize, act: fn(&Path) -> Result<(), String>) {
        let number = self.web(id).and_then(|w| w.tools.list.as_ref()?.url(row)?.parse().ok());
        let Some(record) = number.and_then(|n| self.stores.downloads.get(n)) else {
            return;
        };
        if record.failed.is_some() {
            // Nothing of it was kept: a file there now is another.
            return;
        }
        if record.path.symlink_metadata().is_err() {
            self.stores.look_again();
            self.update_web_list(id);
            return self.redraw_webs();
        }
        if let Err(why) = act(&record.path) {
            eprintln!("nyx: cannot open {}: {why}", record.path.display());
        }
    }

    // Permissions

    /// The page of `host` in pane `pane` asks to use `kind`. The person is
    /// asked unless they always allow it there; a private tab always asks, and a
    /// session unless it was always allowed in its run.
    pub(super) fn permission_asked(&mut self, pane: u64, id: u64, host: String, kind: webview::browser::Permission) {
        let Some(web) = self.web(pane) else {
            webview::browser::permission_answer(id, false);
            return;
        };
        let kinds = webpanes::permitted(kind);
        if web.kept() && !kinds.is_empty() && kinds.iter().all(|k| self.stores.sites.allowed(&host, *k)) {
            webview::browser::permission_answer(id, true);
            return;
        }
        if web.session.as_ref().is_some_and(|s| self.run_shares.permitted(s.run, &host, kinds)) {
            webview::browser::permission_answer(id, true);
            return;
        }
        self.on_page(pane, |page, now| page.permission(id, host, kind, now));
    }

    // Dialogs

    /// Gives WebKit the answers to dialogs of pane `id`'s page, and shows the
    /// next one.
    pub(super) fn tell_dialogs(&mut self, id: u64, told: Vec<webdialogs::Told>) {
        for (dialog, answer) in told {
            webview::browser::dialog_answer(dialog, answer);
        }
        self.dialogs_changed(id);
    }

    /// Another dialog of pane `id`'s page is shown, or none: the page's side
    /// hears of it, and the keys follow.
    pub(super) fn dialogs_changed(&mut self, id: u64) {
        let Some(web) = self.web(id) else {
            return;
        };
        let says = web.dialogs.shown().map(|d| d.message.clone());
        self.on_page(id, |page, now| page.dialog(says.as_deref(), now));
        self.web_redraw(id);
        if let Some(wid) = self.panes.get(&id).map(|p| p.window) {
            self.sync_ime(wid);
        }
    }

    /// The person answers the dialog of web pane `id`.
    pub(super) fn answer_dialog(&mut self, wid: WindowId, id: u64, ok: bool) {
        if self.web(id).is_some_and(Web::dialog_keys) {
            self.end_composition(wid, Some(id));
        }
        let stays = !ok && self.web(id).is_some_and(|w| w.dialogs.asks_to_leave());
        let told = self.web_mut(id).map(|w| w.dialogs.answer(ok, Instant::now())).unwrap_or_default();
        if !told.is_empty() {
            self.tell_dialogs(id, told);
            if stays {
                self.page_is_kept(id);
            }
        }
    }

    /// Pane `id`'s page, or a frame in it, was not left: when it was the
    /// page, nothing comes of the load. Whether it was.
    pub(super) fn page_is_kept(&mut self, id: u64) -> bool {
        if !self.browsers.get(&id).is_some_and(webview::view::View::rests) {
            return false;
        }
        self.page_stays(id);
        self.on_page(id, browsing::Page::stayed);
        self.look_at_page(id);
        self.rule_page(id);
        // It may have been saved on its way.
        self.mark_session();
        true
    }

    /// Holds the page that is in pane `id` to what is set for ads on its site.
    pub(super) fn rule_page(&self, id: u64) {
        if let (Some(web), Some(browser)) = (self.web(id), self.browsers.get(&id))
            && let Some(host) = browser.host()
        {
            browser.rules(self.config.browser.block_ads && !web.ads_off(&self.stores.sites, &host));
        }
    }

    /// Pane `id`'s page stays after all: its dialogs are shown again, unless
    /// the person stopped them.
    pub(super) fn page_stays(&mut self, id: u64) {
        if let Some(web) = self.web_mut(id) {
            web.dialogs.stays();
        }
    }

    /// Another page is in pane `id`: its dialogs are shown again.
    pub(super) fn may_ask_again(&mut self, id: u64) {
        if let Some(web) = self.web_mut(id) {
            web.dialogs.new_page();
        }
    }

    /// A key while the dialog of web pane `id` has them.
    pub(super) fn web_dialog_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, event: &KeyEvent, mods: ModifiersState, action: Option<Action>) {
        use webpanes::FieldKey;
        let asks = self.web_offers(wid, id).open;
        match webpanes::field_key(&event.logical_key, input::shortcut_key(event, mods).as_deref(), mods, action, asks) {
            key if event.repeat && !webpanes::field_repeats(key) => {}
            FieldKey::Commit => self.answer_dialog(wid, id, true),
            FieldKey::Cancel => self.answer_dialog(wid, id, false),
            FieldKey::Pane(used) => self.use_key(event_loop, wid, id, used, event.repeat),
            key => self.web_field_key(id, key, event),
        }
    }

    // Files and paper

    /// Pane `pane`'s page asks for files of the person's: they choose, or
    /// allowed the agent's step to give some.
    pub(super) fn files_asked(&mut self, pane: u64, id: u64, host: &str, many: bool, folders: bool) {
        let driven = self.web(pane).is_some_and(|w| matches!(w.page.view().driver, browsing::Driver::Agent(_)));
        if driven {
            return self.on_page(pane, |page, now| page.files_asked(id, host, many, folders, browsing::sendable, now));
        }
        let shown = self.browsers.get(&pane).is_some_and(webview::view::View::visible);
        let content = self.panes.get(&pane).and_then(|p| self.windows.get(&p.window)).and_then(|w| content_view(&w.window));
        let opens = shown
            && content.is_some_and(|c| webview::filepanel::choose(&c, (pane, id), &webpanes::choose_files(host, many), many, folders));
        if !opens {
            webview::browser::files_answer(id, None);
        }
    }

    /// Pane `pane`'s page wants to print, and waits: question `id`. It may once
    /// for each click of the person, where it could show a message too.
    pub(super) fn print_asked(&mut self, pane: u64, id: u64) {
        let room = self.web_bands_with(pane, Some(&Default::default())).is_some_and(|(b, _)| b.dialog.is_some());
        let shown = self.browsers.get(&pane).is_some_and(webview::view::View::visible);
        let may = room && shown && self.web_mut(pane).is_some_and(|w| w.page.prints(Instant::now()));
        if may && self.browsers.get(&pane).is_some_and(|b| b.print_asked(id)) {
            return;
        }
        webview::browser::print_over(id);
        let driven = self.web(pane).is_some_and(|w| matches!(w.page.view().driver, browsing::Driver::Agent(_)));
        let why = if driven {
            "the page wanted to print, which only the person can, once they take over"
        } else {
            "The page wanted to print; \u{2325}\u{2318}P prints it"
        };
        self.on_page(pane, |page, now| page.refused("", why, now));
    }

    /// The view of pane `id`'s page is back from the whole screen: it goes
    /// where the pane has it now, and gets the keys back.
    pub(super) fn page_returned(&mut self, wid: WindowId, id: u64) {
        // It is in no window for a moment on its way there too.
        if self.browsers.get(&id).is_none_or(webview::view::View::is_full) {
            // Not under Pilot any more, while NyX's window may not be drawn.
            self.sync_pilot(wid);
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // In sight again, whatever the last occlusion event said.
        win.occluded = false;
        self.sync_browsers(wid);
        self.sync_ime(wid);
        self.web_redraw(id);
    }

    /// Opens the system's print panel for pane `id`'s page. Not while an
    /// agent drives it: the page could change under the panel.
    pub(super) fn print_page(&mut self, id: u64) {
        let driven = self.web(id).is_none_or(|w| matches!(w.page.view().driver, browsing::Driver::Agent(_)));
        let Some(browser) = self.browsers.get(&id).filter(|_| !driven) else {
            return;
        };
        if browser.engine() == browsing::Engine::Chrome {
            return self.on_page(id, |page, now| page.refused("", "NyX does not print a page in Chrome", now));
        }
        browser.print();
    }
}
