use super::*;

/// The tag `Browser::source` answers with: a page counts its own from 1.
pub(super) const SOURCE_TAG: u64 = u64::MAX;

/// How long the files that sources are shown from are kept.
const SOURCE_KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// What web panes have for the person beside the page: what is remembered of
/// it, the search in it, the lists, and the buttons of the toolbar. An agent
/// that drives the page goes on meanwhile; only going to another page takes
/// it over, as from the address row.
impl App {
    /// Another page is in pane `id`'s view.
    pub(super) fn page_came(&mut self, id: u64) {
        let Some(browser) = self.browsers.get(&id) else {
            return;
        };
        // A link led to another site than the one asked for.
        self.rule_page(id);
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        if let Some(host) = browser.host() {
            let zoom = web.zoom_of(&self.stores.sites, &host);
            if web.zoom != zoom {
                web.zoom = zoom;
                browser.set_zoom(zoom);
            }
        }
        if let Some(find) = &mut web.tools.find {
            find.new_page();
            web.rev += 1;
        }
        if !web.kept() {
            return;
        }
        let view = web.page.view();
        let (url, agent) = (view.url.to_string(), matches!(view.driver, browsing::Driver::Agent(_)));
        web.keeps.visited = Some((url.clone(), String::new()));
        // Coming back after a restart is no visit.
        if std::mem::take(&mut web.keeps.revisits) && self.stores.history.has(&url) {
            return;
        }
        // Its title comes later (see `page_looked_at`).
        self.stores.history.visit(&url, "", history::now(), agent);
        self.stores.visited(Instant::now());
    }

    /// The inspector goes from pane `id`'s page if an agent drives it.
    pub(super) fn close_driven_inspector(&mut self, id: u64) {
        if let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut())
            && web.inspectable
            && matches!(web.page.view().driver, browsing::Driver::Agent(_))
            && let Some(browser) = self.browsers.get(&id)
        {
            browser.set_inspectable(false);
            web.inspectable = false;
        }
    }

    /// Pane `id`'s view was read: the history learns the page's title, and
    /// the inspector goes from a page an agent drives.
    pub(super) fn page_looked_at(&mut self, id: u64) {
        self.close_driven_inspector(id);
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        let view = web.page.view();
        let title = view.title.to_string();
        if let Some((url, known)) = &mut web.keeps.visited
            && url == view.url
            && !title.is_empty()
            && *known != title
        {
            let told = self.stores.history.retitle(url, &title);
            *known = title;
            if told {
                self.stores.visited(Instant::now());
            }
        }
    }

    /// The chrome of every web pane may show something else (a star, a
    /// shield).
    pub(super) fn redraw_webs(&mut self) {
        let ids: Vec<u64> = self.panes.iter().filter(|(_, p)| p.web.is_some()).map(|(&id, _)| id).collect();
        for id in ids {
            self.web_redraw(id);
        }
    }

    // The toolbar

    /// Adds pane `id`'s page to the bookmarks, or takes it out.
    pub(super) fn bookmark_page(&mut self, id: u64) {
        let Some(web) = self.web(id) else {
            return;
        };
        let (url, title) = (web.url().to_string(), web.title());
        let had = self.stores.bookmarks.has(&url);
        if self.stores.bookmarks.toggle(&url, &title, history::now()) || had {
            self.stores.bookmarked(Instant::now());
            self.redraw_webs();
        }
    }

    /// Lets the ads of pane `id`'s site through, or blocks them again, and
    /// loads its page anew.
    fn toggle_ads(&mut self, id: u64) {
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        let Some(host) = browsing::host(web.url()).filter(|_| self.config.browser.block_ads) else {
            return;
        };
        let (off, private) = (!web.ads_off(&self.stores.sites, &host), !web.kept());
        if private {
            // Which sites were open in a private tab is not written down.
            web.keeps.ads.insert(host.clone(), off);
        } else {
            self.stores.sites.set_ads_off(&host, off);
            self.stores.settled(Instant::now());
        }
        // The site's other pages follow with what they load next.
        for (at, browser) in &self.browsers {
            let own = self.panes.get(at).and_then(|p| p.web.as_ref()).is_some_and(Web::kept);
            if *at == id || (!private && own && browser.host().as_ref() == Some(&host)) {
                browser.rules(!off);
            }
        }
        self.close_web_list(id);
        self.on_page(id, |page, _| page.reload());
        self.redraw_webs();
    }

    pub(super) fn fills_tab(&self, wid: WindowId, id: u64) -> bool {
        self.windows.get(&wid).and_then(|w| w.tabs.get(w.active)).is_some_and(|t| t.filled() == Some(id))
    }

    /// Web pane `id`, which has the focus, over its whole tab, or back in
    /// its place. The other panes go on behind it.
    pub(super) fn toggle_bigger(&mut self, wid: WindowId, id: u64) {
        let fills = self.fills_tab(wid, id);
        let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.get_mut(w.active)) else {
            return;
        };
        tab.bigger = (!fills).then_some(id);
        self.relayout(wid);
        self.web_redraw(id);
        self.update_ime_area(wid);
    }

    /// Hide the web panes of the active tab, whose pages go on running, or
    /// show them again where they were; with none there, open an empty one
    /// beside the focused pane.
    pub(super) fn toggle_web_panes(&mut self, wid: WindowId) {
        let Some(tab) = self.windows.get(&wid).and_then(|w| w.tabs.get(w.active)) else {
            return;
        };
        let (focus, panes) = (tab.focus, tab.tree.ids());
        let webs: Vec<u64> = panes.iter().copied().filter(|&id| self.web(id).is_some()).collect();
        let hide = match webpanes::toggled(!tab.hidden().is_empty(), webs.len(), panes.len()) {
            webpanes::Toggle::Hide => true,
            webpanes::Toggle::Show => false,
            webpanes::Toggle::Open => {
                let web = Web::new(PERSONS, None, &self.browsing);
                if let Some(id) = self.add_page_beside(focus, web) {
                    self.focus_pane(wid, id);
                    self.edit_address(id);
                }
                return;
            }
            webpanes::Toggle::Nothing => return,
        };
        // From a page the focus goes to the terminal that drives it, else to
        // the pane next to it.
        let owner = self.web(focus).and_then(|w| w.owner).filter(|id| panes.contains(id));
        let beside = tab.tree.clone().remove(focus);
        let next = webpanes::in_sight([focus].into_iter().chain(owner).chain(beside).chain(panes), &webs);
        let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.get_mut(w.active)) else {
            return;
        };
        tab.bigger = None;
        tab.hidden = if hide { webs } else { Vec::new() };
        if let Some(next) = next.filter(|&id| id != focus) {
            // Lays the tab out too.
            self.focus_pane(wid, next);
            return;
        }
        self.relayout(wid);
        self.update_ime_area(wid);
        self.redraw(wid);
    }

    /// An entry of NyX's was chosen in the menu of pane `id`'s page.
    pub(super) fn page_menu(&mut self, id: u64, item: webview::browser::MenuItem, link: Option<String>) {
        use webview::browser::MenuItem;
        let Some((wid, web)) = self.panes.get(&id).and_then(|p| Some((p.window, p.web.as_ref()?))) else {
            return;
        };
        let kind = (web.profile, web.engine);
        match item {
            // It would be a page of no session, with what this one is logged in
            // to.
            MenuItem::OpenLinkInNewTab if web.apart.is_some() => self.say("The page of a session has its logins to itself, so the link was not opened".into()),
            MenuItem::OpenLinkInNewTab => {
                if let Some(url) = link.filter(|url| browsing::host(url).is_some()) {
                    self.open_web_tab(wid, kind, Some(&url), false);
                }
            }
            MenuItem::CopyAddress => {
                let url = web.url().to_string();
                self.set_clipboard(url);
            }
            MenuItem::ViewSource => self.ask_source(id),
            MenuItem::InspectElement => self.inspect_page(id),
            MenuItem::Print => self.print_page(id),
        }
    }

    // Source and inspector

    /// Asks pane `id`'s page for its source, which `show_source` gets. Not a
    /// private page, nor one of a session: it is shown from a file, and nothing
    /// of those is written.
    pub(super) fn ask_source(&mut self, id: u64) {
        if self.web(id).is_some_and(Web::kept)
            && let Some(browser) = self.browsers.get(&id)
        {
            browser.source(SOURCE_TAG);
        }
    }

    /// Shows the source of pane `id`'s page in a new tab. NyX shows text
    /// only from a file, so it goes in one of its own in the cache folder.
    pub(super) fn show_source(&mut self, id: u64, html: Result<String, String>) {
        static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let Some((wid, web)) = self.panes.get(&id).and_then(|p| Some((p.window, p.web.as_ref()?))) else {
            return;
        };
        let html = match html {
            Ok(html) => html,
            Err(why) => return eprintln!("nyx: cannot read the source of a page: {why}"),
        };
        let Some(dir) = dirs::cache_dir().map(|d| d.join("Nyx/page-source")) else {
            return;
        };
        let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = webtools::source_name(browsing::host(web.url()).as_deref(), count, history::now());
        if let Err(err) = files::write(&dir.join(&name), html) {
            return eprintln!("nyx: cannot write the source of a page: {err}");
        }
        forget_sources(&dir);
        // As text whatever the config says: a preview would show the page.
        if let Err(err) = self.add_tab_at(wid, Some(dir), Some((&name, startup::Editor::Builtin)), None) {
            eprintln!("nyx: cannot show the source of a page: {err}");
        }
    }

    /// Opens WebKit's inspector on pane `id`'s page. Not while an agent
    /// drives it: what is changed there would be under its hands.
    pub(super) fn inspect_page(&mut self, id: u64) {
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        if matches!(web.page.view().driver, browsing::Driver::Agent(_)) {
            return;
        }
        if web.engine == browsing::Engine::Chrome {
            return self.on_page(id, |page, now| page.refused("", "NyX has no inspector for a page in Chrome", now));
        }
        if let Some(browser) = self.browsers.get(&id) {
            web.inspectable = browser.set_inspectable(true) && browser.inspect();
            if !web.inspectable {
                browser.set_inspectable(false);
            }
            web.page.inspected(web.inspectable);
            self.web_redraw(id);
        }
    }

    // Find in page

    /// Opens the search in pane `id`'s page, or gives its field the keys,
    /// what is there selected.
    pub(super) fn web_find(&mut self, id: u64) {
        // An empty pane has nothing to search.
        if !self.browsers.contains_key(&id) {
            return;
        }
        self.cancel_address(id);
        self.close_web_list(id);
        // Of the page's dialog, which has the keys until now.
        if let Some(wid) = self.panes.get(&id).map(|p| p.window) {
            self.end_composition(wid, Some(id));
        }
        let Some(web) = self.web_mut(id) else {
            return;
        };
        let find = web.tools.find.get_or_insert_default();
        find.keys = true;
        find.field.select_all();
        web.tools.refresh();
        self.web_redraw(id);
    }

    /// Closes the search and takes its marks off the page.
    pub(super) fn close_web_find(&mut self, id: u64) {
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        self.end_composition(wid, Some(id));
        if self.web_mut(id).and_then(|w| w.tools.find.take()).is_some() {
            if let Some(browser) = self.browsers.get(&id) {
                browser.find_clear();
            }
            self.web_redraw(id);
        }
    }

    /// Goes to the next match of what is in the search field, or the one
    /// before.
    pub(super) fn search_page(&mut self, id: u64, forward: bool) {
        let Some(browser) = self.browsers.get(&id) else {
            return;
        };
        let Some(find) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()?.tools.find.as_mut()) else {
            return;
        };
        let (text, new) = find.ask();
        if new {
            browser.find_clear();
        }
        browser.find(&text, forward);
        self.web_redraw(id);
    }

    /// A key while the search field of web pane `id` has them.
    pub(super) fn web_find_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, event: &KeyEvent, mods: ModifiersState, action: Option<Action>) {
        use webpanes::FieldKey;
        let asks = self.web_offers(wid, id).open;
        match webpanes::field_key(&event.logical_key, input::shortcut_key(event, mods).as_deref(), mods, action, asks) {
            FieldKey::Commit => self.search_page(id, !mods.shift_key()),
            FieldKey::Step(by) => self.search_page(id, by > 0),
            // Held down, it closed something else before.
            key if event.repeat && !webpanes::find_repeats(key) => {}
            FieldKey::Cancel => self.close_web_find(id),
            FieldKey::Pane(used) => self.use_key(event_loop, wid, id, used, event.repeat),
            key => self.web_field_key(id, key, event),
        }
    }

    // Lists

    /// Shows the list `kind` in the focused web pane, else in one of the
    /// tab, else in a new web tab; or closes it where it is open already.
    pub(super) fn web_list(&mut self, wid: WindowId, kind: ui::webextras::ListKind) {
        let focus = self.focused_pane(wid);
        let here = self.windows.get(&wid).and_then(|w| w.tabs.get(w.active)).map(|t| t.tree.ids()).unwrap_or_default();
        let web = focus.into_iter().chain(here).find(|&id| self.web(id).is_some());
        self.give_keys_to_pane(wid);
        let Some(id) = web.or_else(|| self.open_web_tab(wid, PERSONS, None, true)) else {
            return;
        };
        let open = self.web(id).and_then(|w| w.tools.list.as_ref()).is_some_and(|l| l.shown.kind == kind);
        if open && focus == Some(id) {
            return self.close_web_list(id);
        }
        self.focus_pane(wid, id);
        self.cancel_address(id);
        self.close_web_find(id);
        if !open {
            self.close_web_list(id);
            if let Some(web) = self.web_mut(id) {
                web.tools.list = Some(webtools::Listing::new(kind));
                web.tools.refresh();
            }
            self.update_web_list(id);
        }
        self.web_redraw(id);
    }

    pub(super) fn close_web_list(&mut self, id: u64) {
        let Some(wid) = self.panes.get(&id).filter(|p| p.web.as_ref().is_some_and(|w| w.tools.list.is_some())).map(|p| p.window) else {
            return;
        };
        self.end_composition(wid, Some(id));
        if let Some(web) = self.web_mut(id) {
            web.tools.list = None;
        }
        self.web_redraw(id);
    }

    /// Makes the rows of pane `id`'s list again if what they are made from
    /// changed; whether it did.
    pub(super) fn update_web_list(&mut self, id: u64) -> bool {
        let Some(pane) = self.panes.get_mut(&id) else {
            return false;
        };
        let scale = self.windows.get(&pane.window).map_or(1.0, Win::scale);
        let Some(list) = pane.web.as_mut().and_then(|w| w.tools.list.as_mut()) else {
            return false;
        };
        let s = &self.stores;
        list.update_in_place(&s.history, &s.bookmarks, &s.downloads, s.rev(), (webtools::Clock::read(), scale))
    }

    /// The height of the rows' part of pane `id`'s list and the scale, in
    /// pixels.
    fn web_list_room(&mut self, id: u64) -> Option<(f32, f32)> {
        let pane = self.panes.get(&id)?;
        let win = self.windows.get(&pane.window)?;
        let (_, rect) = *win.rects.iter().find(|(p, _)| *p == id)?;
        let web = pane.web.as_ref()?;
        let list = web.tools.list.as_ref()?;
        let tab = win.tabs.get(win.active)?;
        let downloads = downloads_band(&self.downloads, &self.panes, tab, id);
        let extras = web.extras(&self.stores, self.config.browser.block_ads, tab.bigger(id), downloads);
        let (scale, gpu) = (win.scale(), self.gpu.as_mut()?);
        let page = ui::webpane::bands(rect, &web.page.view(), &extras, scale, gpu).page;
        Some((ui::webextras::list_bands(page, &list.shown, scale, gpu).rows.h, scale))
    }

    /// Moves the choice in pane `id`'s list by `by` rows, or pages, and
    /// scrolls to it.
    fn step_web_list(&mut self, id: u64, by: isize, pages: bool) {
        let Some((room, scale)) = self.web_list_room(id) else {
            return;
        };
        let Some(list) = self.web_mut(id).and_then(|w| w.tools.list.as_mut()) else {
            return;
        };
        let row = ui::webextras::list_row_place(&list.shown, 0, scale).map_or(1.0, |(_, h)| h.max(1.0));
        let rows = if pages { ((room / row) as isize - 1).max(1) } else { 1 };
        list.step(by * rows);
        if let Some(place) = list.shown.chosen.and_then(|c| ui::webextras::list_row_place(&list.shown, c, scale)) {
            // From where it is drawn: the list may have got shorter.
            let from = webtools::scroll_within(list.shown.scroll, ui::webextras::list_content_height(&list.shown, scale), room);
            list.shown.scroll = webtools::scroll_to(from, place, room);
        }
        self.web_redraw(id);
    }

    /// The wheel moved over pane `id`'s list, by `points`.
    pub(super) fn scroll_web_list(&mut self, id: u64, points: f32) {
        let Some((room, scale)) = self.web_list_room(id) else {
            return;
        };
        let Some(list) = self.web_mut(id).and_then(|w| w.tools.list.as_mut()) else {
            return;
        };
        let content = ui::webextras::list_content_height(&list.shown, scale);
        let from = webtools::scroll_within(list.shown.scroll, content, room);
        let to = webtools::scroll_within(from + points * scale, content, room);
        if to != list.shown.scroll {
            list.shown.scroll = to;
            self.web_redraw(id);
        }
    }

    /// Opens row `row` of pane `id`'s list there; a file, in its app.
    fn open_listed(&mut self, id: u64, row: usize) {
        if self.lists_downloads(id) {
            return self.on_file(id, row, sidebar_menu::appkit::open);
        }
        let Some(url) = self.web(id).and_then(|w| w.tools.list.as_ref()?.url(row)).map(str::to_string) else {
            return;
        };
        self.close_web_list(id);
        self.on_page(id, |page, _| page.go(&url));
    }

    /// Takes the chosen row out of what pane `id` lists.
    fn remove_listed(&mut self, id: u64) {
        use ui::webextras::ListKind;
        let Some((kind, url)) = self.web(id).and_then(|w| w.tools.list.as_ref()).and_then(|l| Some((l.shown.kind, l.chosen()?.to_string()))) else {
            return;
        };
        let now = Instant::now();
        match kind {
            ListKind::History if self.stores.history.remove(&url) => self.stores.visited(now),
            ListKind::Bookmarks if self.stores.bookmarks.remove(&url) => self.stores.bookmarked(now),
            ListKind::Downloads if url.parse().is_ok_and(|n| self.stores.downloads.remove(n)) => self.stores.downloaded(now),
            _ => return,
        }
        self.update_web_list(id);
        self.redraw_webs();
    }

    /// A key while web pane `id` shows a list: its filter has the keys, or
    /// the sheet that asks what to clear.
    pub(super) fn web_list_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, event: &KeyEvent, mods: ModifiersState, action: Option<Action>) {
        use webpanes::{FieldKey, KeyUse};
        let shortcut = input::shortcut_key(event, mods);
        if self.web(id).and_then(|w| w.tools.list.as_ref()).is_some_and(|l| l.shown.clear.is_some()) {
            match event.logical_key {
                Key::Named(NamedKey::Escape) => self.set_clear_sheet(id, None),
                Key::Named(NamedKey::Enter) if mods.is_empty() && !event.repeat => {
                    // Only what is on screen to be read is agreed to.
                    let go = ui::webextras::Hit::ClearGo;
                    let shown = |w: &Win| w.chrome.as_ref().is_some_and(|(_, l)| l.hits.iter().any(|(_, h)| matches!(h, Hit::WebExtra(_, h) if *h == go)));
                    if self.windows.get(&wid).is_some_and(shown) {
                        self.clear_browsing_data(id);
                    }
                }
                _ => {
                    let used = webpanes::key_use(&event.logical_key, shortcut.as_deref(), mods, action, self.web_offers(wid, id));
                    if matches!(used, KeyUse::Run(_)) {
                        self.use_key(event_loop, wid, id, used, event.repeat);
                    }
                }
            }
            return;
        }
        if event.logical_key == Key::Named(NamedKey::Backspace) && mods == ModifiersState::SUPER {
            if !event.repeat {
                self.remove_listed(id);
            }
            return;
        }
        let asks = self.web_offers(wid, id).open;
        match webpanes::field_key(&event.logical_key, shortcut.as_deref(), mods, action, asks) {
            FieldKey::Step(by) => self.step_web_list(id, by, false),
            FieldKey::Page(by) => self.step_web_list(id, by, true),
            // Held down, Esc closed the sheet, or left the address.
            FieldKey::Commit | FieldKey::Cancel if event.repeat => {}
            FieldKey::Commit => {
                if let Some(row) = self.web(id).and_then(|w| w.tools.list.as_ref()?.shown.chosen) {
                    self.open_listed(id, row);
                }
            }
            FieldKey::Cancel => self.close_web_list(id),
            // The page is not to be seen: it is not zoomed either.
            FieldKey::Pane(KeyUse::Zoom(_)) => {}
            FieldKey::Pane(used) => self.use_key(event_loop, wid, id, used, event.repeat),
            key => self.web_field_key(id, key, event),
        }
    }

    fn set_clear_sheet(&mut self, id: u64, sheet: Option<ui::webextras::Clear>) {
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        self.end_composition(wid, Some(id));
        if let Some(list) = self.web_mut(id).and_then(|w| w.tools.list.as_mut()) {
            list.shown.clear = sheet;
            self.web_redraw(id);
        }
    }

    /// Whether pane `id` can show `sheet`: one not seen would only take the
    /// keys.
    fn sheet_has_room(&mut self, id: u64, sheet: ui::webextras::Clear) -> bool {
        let Some((bands, scale)) = self.web_bands(id) else {
            return false;
        };
        let asks = ui::webextras::List { clear: Some(sheet), ..Default::default() };
        self.gpu.as_mut().is_some_and(|gpu| ui::webextras::list_bands(bands.page, &asks, scale, gpu).sheet.is_some())
    }

    /// Clears what is ticked in the sheet of pane `id`'s list.
    fn clear_browsing_data(&mut self, id: u64) {
        use browsing::Profile;
        let Some(what) = self.web(id).and_then(|w| w.tools.list.as_ref()?.shown.clear).filter(ui::webextras::Clear::any) else {
            return;
        };
        self.set_clear_sheet(id, None);
        if what.history {
            self.stores.clear_history(Instant::now(), webstores::WAITS);
        }
        if what.cookies || what.cache {
            webview::browser::clear_data(Profile::Person, what.cookies, what.cache);
            if what.agents == Some(true) {
                webview::browser::clear_data(Profile::Agent, what.cookies, what.cache);
            }
        }
        if what.chrome == Some(true) {
            let proxy = self.proxy.clone();
            webview::chrome::delete_profile(move |result| {
                let _ = proxy.send_event(UserEvent::ChromeCleared(result));
            });
        }
        self.update_web_list(id);
        self.web_redraw(id);
    }

    /// A click on something `ui::webextras` drew in web pane `id`.
    pub(super) fn web_extra_click(&mut self, wid: WindowId, id: u64, hit: ui::webextras::Hit) {
        use ui::webextras::Hit as Extra;
        if let Extra::Suggestion(row) = hit {
            let url = self.web(id).and_then(|w| w.tools.suggest.url(row)).map(str::to_string);
            self.cancel_address(id);
            self.close_web_list(id);
            if let Some(url) = url {
                self.on_page(id, |page, _| page.go(&url));
            }
            return;
        }
        self.cancel_address(id);
        match hit {
            Extra::Star => self.bookmark_page(id),
            Extra::Shield => self.toggle_ads(id),
            Extra::Bigger => self.toggle_bigger(wid, id),
            Extra::FindField | Extra::ListFilter => {
                self.end_composition(wid, Some(id));
                if let Some(web) = self.web_mut(id) {
                    if let Some(find) = &mut web.tools.find {
                        find.keys = true;
                    }
                    // Clicked: nothing selected, to type on.
                    if let Some(field) = web.tools.field_mut() {
                        field.end();
                    }
                    web.tools.refresh();
                }
                self.web_redraw(id);
            }
            Extra::FindNext => self.search_page(id, true),
            Extra::FindPrevious => self.search_page(id, false),
            Extra::FindClose => self.close_web_find(id),
            Extra::ListRow(row) => self.open_listed(id, row),
            Extra::ListClear if self.lists_downloads(id) => {
                self.stores.downloads.clear();
                self.stores.downloaded(Instant::now());
                // Not in a while: it is to be gone now.
                self.stores.save();
                self.update_web_list(id);
                self.redraw_webs();
            }
            Extra::ListClear => {
                let separate = self.config.browser.agent_profile == config::AgentProfile::Separate;
                let sheet = webtools::clear_sheet(separate, webview::chrome::has_profile());
                let room = self.sheet_has_room(id, sheet);
                if let Some(list) = self.web_mut(id).and_then(|w| w.tools.list.as_mut()) {
                    list.shown.cramped = (!room).then_some(sheet);
                }
                if room {
                    self.set_clear_sheet(id, Some(sheet));
                } else {
                    // The status line says to make the pane bigger.
                    self.web_redraw(id);
                }
            }
            Extra::ClearHistory | Extra::ClearCookies | Extra::ClearCache | Extra::ClearAgents | Extra::ClearChrome => {
                if let Some(clear) = self.web_mut(id).and_then(|w| w.tools.list.as_mut()?.shown.clear.as_mut()) {
                    match hit {
                        Extra::ClearHistory => clear.history ^= true,
                        Extra::ClearCookies => clear.cookies ^= true,
                        Extra::ClearCache => clear.cache ^= true,
                        Extra::ClearChrome => clear.chrome = clear.chrome.map(|on| !on),
                        _ => clear.agents = clear.agents.map(|on| !on),
                    }
                    self.web_redraw(id);
                }
            }
            Extra::ClearCancel => self.set_clear_sheet(id, None),
            Extra::ClearGo => self.clear_browsing_data(id),
            Extra::ListShow(row) => self.on_file(id, row, sidebar_menu::appkit::reveal),
            Extra::DownloadCancel(row) => {
                if let Some(row) = self.downloads.row(row) {
                    webview::browser::download_cancel(row.id);
                    self.downloads.drop(row.id);
                    self.on_page(row.pane, |page, now| page.downloaded(row.id, Err("the person cancelled it"), now));
                    self.redraw_webs();
                }
            }
            Extra::DownloadShow(row) => {
                if let Some(row) = self.downloads.row(row)
                    && let Err(why) = sidebar_menu::appkit::reveal(&row.path)
                {
                    eprintln!("nyx: cannot show {}: {why}", row.path.display());
                }
            }
            Extra::DownloadsClear => {
                self.downloads.clear();
                self.redraw_webs();
            }
            Extra::DialogField => {
                self.leave_web_fields(id);
                self.close_web_list(id);
                self.end_composition(wid, Some(id));
                if let Some(web) = self.web_mut(id) {
                    if let Some(field) = web.dialogs.field_mut() {
                        field.end();
                    }
                    web.refresh();
                }
                self.web_redraw(id);
            }
            Extra::DialogOk => self.answer_dialog(wid, id, true),
            Extra::DialogCancel => self.answer_dialog(wid, id, false),
            Extra::DialogStop => {
                if let Some(web) = self.web_mut(id) {
                    web.dialogs.tick();
                }
                self.web_redraw(id);
            }
            Extra::None | Extra::Suggestion(_) => {}
        }
    }
}

/// Removes the files in `dir` that sources were shown from a while ago.
fn forget_sources(dir: &Path) {
    let Ok(files) = std::fs::read_dir(dir) else {
        return;
    };
    for file in files.flatten() {
        let old = file.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > SOURCE_KEPT));
        if old {
            let _ = std::fs::remove_file(file.path());
        }
    }
}
