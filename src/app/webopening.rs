use super::*;

/// Web panes: pages over panes, driven by the person or by a program in a
/// terminal pane (see `browsing`, `webpanes` and `webview::browser`).
impl App {
    pub(super) fn web(&self, id: u64) -> Option<&Web> {
        self.panes.get(&id)?.web.as_ref()
    }

    pub(super) fn web_mut(&mut self, id: u64) -> Option<&mut Web> {
        self.panes.get_mut(&id)?.web.as_mut()
    }

    /// A pane for `web`, its program (which only waits) in `cwd`: what is
    /// opened from it, a tab or the finder, goes there.
    fn spawn_web_pane(
        &self,
        window: WindowId,
        id: PaneId,
        metrics: CellMetrics,
        rect: Rect,
        cwd: Option<PathBuf>,
        web: Web,
    ) -> Result<Pane, Box<dyn Error>> {
        let grid = grid_of(metrics, rect);
        let size = window_size(grid, metrics);
        let command = startup::web_command(&self.config, cwd.clone(), &self.reach, id.get());
        let pty = Pty::spawn(&command, size, nyx_pty::Options::default()).or_else(|err| {
            // The page does not need NyX's own program: any that waits does.
            eprintln!("nyx: cannot start the program of a web pane: {err}");
            let mut hold = nyx_pty::Command::new("/bin/sleep");
            hold.arg("2147483647");
            Pty::spawn(&hold, size, nyx_pty::Options::default())
        })?;
        let mut pane = self.start_pane(window, id, grid, rect, pty)?;
        pane.cwd = cwd;
        pane.web = Some(web);
        Ok(pane)
    }

    /// A new tab holding one web pane, in front: loading `url`, or empty
    /// with its address being edited. Not `front`: the tab in front stays,
    /// and the page loads behind it.
    pub(super) fn open_web_tab(&mut self, wid: WindowId, kind: (browsing::Profile, browsing::Engine), url: Option<&str>, front: bool) -> Option<u64> {
        let id = self.add_web_tab(wid, kind, front)?;
        match url {
            Some(url) => self.on_page(id, |page, _| page.go(url)),
            None => self.edit_address(id),
        }
        Some(id)
    }

    /// A new tab holding one web pane with nothing in it yet.
    pub(super) fn add_web_tab(&mut self, wid: WindowId, kind: (browsing::Profile, browsing::Engine), front: bool) -> Option<u64> {
        let web = Web::new(kind, None, &self.browsing);
        self.add_tab_for(wid, web, None, front)
    }

    /// The same for `web`, the tab called `name` if it is to have one of its own.
    pub(super) fn add_tab_for(&mut self, wid: WindowId, web: Web, name: Option<String>, front: bool) -> Option<u64> {
        let before = self.focused_pane(wid);
        let cwd = before.and_then(|id| self.pane_cwd(id));
        let win = self.windows.get(&wid)?;
        let (metrics, rect) = (win.metrics, win.content().inset(self.config.padding * win.scale()));
        let fresh = self.pane_ids.fresh();
        let id = fresh.get();
        match self.spawn_web_pane(wid, fresh, metrics, rect, cwd, web) {
            Ok(pane) => self.panes.insert(id, pane),
            Err(err) => {
                eprintln!("nyx: cannot open a web tab: {err}");
                return None;
            }
        };
        let win = self.windows.get_mut(&wid)?;
        win.tabs.push(Tab { name, ..Tab::new(Tree::new(id), id) });
        if front {
            win.active = win.tabs.len() - 1;
        }
        self.regroup(wid);
        if front {
            self.after_focus(wid, before);
        } else {
            self.mark_session();
            self.redraw(wid);
        }
        Some(id)
    }

    /// The page of pane `id` in the other `engine`: a new pane, in the place of
    /// this one, loads its address. The terminal an agent drove it from can
    /// go on with it. A session keeps the engine it was made with.
    pub(super) fn show_page_in(&mut self, id: u64, engine: browsing::Engine) {
        let Some((wid, web)) = self.panes.get(&id).and_then(|p| Some((p.window, p.web.as_ref()?))) else {
            return;
        };
        if web.engine == engine || !web.kept() {
            return;
        }
        if engine == browsing::Engine::Chrome
            && let Err(why) = webview::chrome::ready()
        {
            return self.say(why);
        }
        let url = web.url().to_string();
        let mut other = Web::new((web.profile, engine), None, &self.browsing);
        (other.zoom, other.owner) = (web.zoom, web.owner);
        let cwd = self.pane_cwd(id);
        let before = self.focused_pane(wid);
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let (metrics, rect) = (win.metrics, win.content().inset(self.config.padding * win.scale()));
        let fresh = self.pane_ids.fresh();
        let new = fresh.get();
        let pane = match self.spawn_web_pane(wid, fresh, metrics, rect, cwd, other) {
            Ok(pane) => pane,
            Err(err) => return self.say(format!("NyX could not open the page in {}: {err}", engine.name())),
        };
        let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.iter_mut().find(|t| t.tree.contains(id))) else {
            return;
        };
        tab.tree.replace(id, new);
        let instead = |pane: &mut u64| {
            if *pane == id {
                *pane = new;
            }
        };
        instead(&mut tab.focus);
        tab.bigger.iter_mut().chain(&mut tab.hidden).for_each(instead);
        self.panes.insert(new, pane);
        self.drop_panes(wid, &[id]);
        self.regroup(wid);
        self.after_focus(wid, before);
        if browsing::host(&url).is_some() {
            self.on_page(new, |page, _| page.go(&url));
        } else {
            self.focus_pane(wid, new);
            self.edit_address(new);
        }
    }

    /// The page for the program `name` in terminal pane `owner`: a web pane
    /// on its right, in its tab. The focus stays where it is.
    pub(super) fn open_agent_page(&mut self, owner: u64, name: &str, engine: browsing::Engine) -> Option<u64> {
        let web = Web::new((browsing::Profile::Agent, engine), Some((owner, name.to_string())), &self.browsing);
        self.add_page_beside(owner, web)
    }

    /// A web pane for `web` to the right of pane `beside`, in its tab, where
    /// all panes show then. The focus stays where it is.
    pub(super) fn add_page_beside(&mut self, beside: u64, web: Web) -> Option<u64> {
        let wid = self.panes.get(&beside)?.window;
        let tab = self.windows.get_mut(&wid)?.tabs.iter_mut().find(|t| t.tree.contains(beside))?;
        // Not behind a page of the person's that fills the tab, nor the only
        // one to show of several.
        tab.bigger = None;
        tab.hidden.clear();
        self.split_for(beside, Split::Right, web)
    }

    /// A web pane for `web` that gets half of the room of pane `beside`. The
    /// focus stays where it is.
    pub(super) fn split_for(&mut self, beside: u64, split: Split, web: Web) -> Option<u64> {
        let wid = self.panes.get(&beside)?.window;
        let cwd = self.pane_cwd(beside);
        let fresh = self.pane_ids.fresh();
        let id = fresh.get();
        let win = self.windows.get_mut(&wid)?;
        let (content, metrics, pad) = (win.content(), win.metrics, self.config.padding * win.scale());
        let tab = win.tabs.iter_mut().find(|t| t.tree.contains(beside))?;
        let tab_id = tab.id;
        tab.tree.split(beside, id, split);
        let rect = tab.tree.layout(content, PANE_GAP).iter().find(|(p, _)| *p == id).map_or(Rect::default(), |(_, r)| r.inset(pad));
        match self.spawn_web_pane(wid, fresh, metrics, rect, cwd, web) {
            Ok(pane) => self.panes.insert(id, pane),
            Err(err) => {
                eprintln!("nyx: cannot open a web pane: {err}");
                if let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.iter_mut().find(|t| t.id == tab_id)) {
                    tab.tree.remove(id);
                }
                return None;
            }
        };
        self.relayout(wid);
        self.update_ime_area(wid);
        self.mark_session();
        self.redraw(wid);
        Some(id)
    }

    /// A page an agent opened that no terminal drives any more (NyX was
    /// started again, or its terminal ended), in the tab of terminal pane
    /// `owner`: that terminal's from now on. Only one drawn by `engine`.
    pub(super) fn adopt_page(&mut self, owner: u64, engine: browsing::Engine) -> Option<u64> {
        let win = self.windows.get(&self.panes.get(&owner)?.window)?;
        let ids = win.tabs.iter().find(|t| t.tree.contains(owner))?.tree.ids();
        let id = page_to_adopt(&self.panes, &ids, engine)?;
        let web = self.web_mut(id)?;
        web.owner = Some(owner);
        // The page of the session that was never shown: another opens now.
        if std::mem::take(&mut web.later) {
            web.waiting.clear();
            web.keeps.restores = false;
            web.keeps.revisits = false;
        }
        Some(id)
    }

    /// The web pane saved as `page`, the person driving it. Its page loads
    /// when it is first shown.
    pub(super) fn restore_web_pane(
        &self,
        window: WindowId,
        id: PaneId,
        metrics: CellMetrics,
        rect: Rect,
        cwd: Option<PathBuf>,
        page: &session::WebPage,
    ) -> Result<Pane, Box<dyn Error>> {
        let profile = if page.agent { browsing::Profile::Agent } else { browsing::Profile::Person };
        let engine = if page.chrome { browsing::Engine::Chrome } else { browsing::Engine::WebKit };
        let mut web = Web::new((profile, engine), None, &self.browsing);
        if browsing::host(&page.url).is_some() || browsing::maker(&page.url).is_some() {
            web.later = true;
            web.asked = page.url.clone();
            web.keeps.revisits = true;
            if let Some(key) = webstores::state_key(&page.state) {
                web.keeps.state = key.to_string();
                web.keeps.restores = true;
            }
            web.waiting = web.page.resume(&page.url).into_iter().filter(|e| *e != browsing::Effect::Redraw).collect();
        }
        self.spawn_web_pane(window, id, metrics, rect, cwd, web)
    }

    /// A ⌘-clicked link of a terminal: in a web tab when the config says
    /// so, else where the system opens it.
    pub(super) fn follow_link(&mut self, wid: WindowId, url: &str) {
        if self.config.browser.links == config::Links::Nyx && browsing::host(url).is_some() {
            self.open_web_tab(wid, PERSONS, Some(url), true);
        } else {
            open_link(url);
        }
    }

    /// Call into pane `id`'s page and carry out what it asks for.
    pub(super) fn on_page(&mut self, id: u64, act: impl FnOnce(&mut browsing::Page, Instant) -> Vec<browsing::Effect>) {
        if let Some(web) = self.web_mut(id) {
            let asked = web.asks();
            let effects = act(&mut web.page, Instant::now());
            let asks = !asked && web.asks();
            self.web_effects(id, effects);
            // A question nobody sees would hold the page up. One that was
            // open when the person hid the page stays hidden with it.
            if asks && self.tab_of(id).is_some_and(|t| t.hidden().contains(&id)) {
                self.show_page(id);
            }
        }
    }

    /// Carry out `effects` of pane `id`'s page, in order. What needs its
    /// view waits for there to be one.
    pub(super) fn web_effects(&mut self, id: u64, effects: Vec<browsing::Effect>) {
        use browsing::Effect;
        let now = Instant::now();
        let (mut redraw, mut loads) = (false, false);
        for effect in effects {
            match effect {
                Effect::Reply { ticket, text } => {
                    let text = if let Some(shot) = self.shots.remove(&ticket) { self.shot_over(shot, text) } else { text };
                    self.tickets.reply(ticket, text, now);
                }
                Effect::OpenSystem(url) => open_link(&url),
                Effect::Redraw => redraw = true,
                Effect::Download { id, go: true } => self.start_download(id),
                Effect::Download { id, go: false } => self.drop_download(id),
                Effect::Files { id, files } => {
                    webview::browser::files_answer(id, files);
                }
                Effect::Permit { id: asked, host, kind, allow, keep } => {
                    webview::browser::permission_answer(asked, allow);
                    if let Some(run) = self.web(id).and_then(|w| w.session.as_ref()).filter(|_| keep).map(|s| s.run) {
                        self.run_shares.permit(run, &host, webpanes::permitted(kind));
                    }
                    if keep && self.web(id).is_some_and(Web::kept) {
                        for kind in webpanes::permitted(kind) {
                            self.stores.sites.allow(&host, *kind);
                        }
                        self.stores.settled(now);
                    }
                }
                effect => {
                    if let Some(web) = self.web_mut(id) {
                        if let Effect::Load(url) = &effect {
                            web.asked = url.clone();
                            loads = true;
                        }
                        web.waiting.push(effect);
                    }
                }
            }
        }
        self.send_waiting(id);
        if loads {
            // Its address is worth keeping before it has loaded, or cannot.
            self.mark_session();
        }
        if redraw {
            self.web_redraw(id);
        }
    }

    /// Give pane `id`'s view what waits for it, making the view first.
    pub(super) fn send_waiting(&mut self, id: u64) {
        use browsing::Effect;
        if self.web(id).is_none_or(|w| w.waiting.is_empty() || w.later) {
            return;
        }
        if !self.browsers.contains_key(&id) && !self.make_browser(id) {
            return;
        }
        let block_ads = self.config.browser.block_ads;
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        let waiting = std::mem::take(&mut web.waiting);
        let Some(browser) = self.browsers.get(&id) else {
            return;
        };
        let mut left = false;
        for effect in waiting {
            if matches!(effect, Effect::Load(_) | Effect::Back | Effect::Forward | Effect::Reload) {
                // A page that waits in a dialog would not go.
                for (dialog, answer) in web.dialogs.leave(Instant::now()) {
                    webview::browser::dialog_answer(dialog, answer);
                    left = true;
                }
                browser.end_prints();
            }
            match effect {
                Effect::Made(url) => browser.load_made(&url),
                Effect::Load(url) => {
                    // What a page made is gone with it; its site is not.
                    let url = browsing::maker(&url).unwrap_or(url);
                    // Before the page asks for anything of others.
                    if let Some(host) = browsing::host(&url) {
                        browser.rules(block_ads && !web.ads_off(&self.stores.sites, &host));
                    }
                    let state = if std::mem::take(&mut web.keeps.restores) { self.stores.state(&web.keeps.state) } else { None };
                    if !state.is_some_and(|bytes| browser.restore_state(&bytes)) {
                        browser.load(&url);
                    }
                }
                Effect::Back => browser.back(),
                Effect::Forward => browser.forward(),
                Effect::Reload => browser.reload(),
                Effect::Stop => browser.stop(),
                Effect::Acts => browser.acts(),
                Effect::Eval { tag, script, gesture } => browser.eval(tag, &script, gesture),
                Effect::ActsInside => browser.acts_inside(),
                Effect::Halt => browser.halt(),
                Effect::Shot { tag } => browser.shot(tag),
                Effect::Make { tag, work } => webview::browser::make(id, tag, work),
                Effect::Watch { tag, wait } => browser.watch(tag, wait),
                Effect::Unwatch => browser.unwatch(),
                Effect::Guard(hosts) => browser.guard(hosts.as_deref()),
                Effect::Form(to) => browser.allow_form(to.as_deref()),
                // Done at once (see `web_effects`).
                Effect::Reply { .. } | Effect::OpenSystem(_) | Effect::Download { .. } | Effect::Files { .. } | Effect::Permit { .. } | Effect::Redraw => {}
            }
        }
        if left {
            self.dialogs_changed(id);
        }
    }

    /// What pane `id` shows around its page changed.
    pub(super) fn web_redraw(&mut self, id: u64) {
        self.remote_changed();
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        let wid = pane.window;
        let mut of_run = false;
        if let Some(web) = pane.web.as_mut() {
            web.rev += 1;
            of_run = web.session.is_some();
            if let Some(browser) = self.browsers.get(&id) {
                browser.driven(matches!(web.page.view().driver, browsing::Driver::Agent(_)));
            }
        }
        if of_run {
            let behind = self.is_behind(id);
            self.showing.page_changed(behind.then_some(wid));
            // Of a page behind another tab only what is made of all of them
            // shows: the window is drawn once for what eight of them do.
            if behind {
                return;
            }
        }
        self.sync_title(wid);
        self.redraw(wid);
    }

    /// Where pane `id`'s page goes in its tab, whether or not that is the
    /// active one. `None` when there is no room for it.
    pub(super) fn web_frame(&mut self, id: u64) -> Option<webview::Frame> {
        let (bands, scale) = self.web_bands(id)?;
        let frame = webpanes::frame(bands.page, scale)?;
        let Some(size) = self.fixed_size(id) else { return Some(frame) };
        Some(webpanes::sized(frame, size, self.web(id)?.zoom, !self.is_behind(id)))
    }

    /// The same in pixels of the window, and the scale: the band of the page, or
    /// what of it a page takes that is of a size of its own.
    pub(super) fn web_area(&mut self, id: u64) -> Option<(Rect, f32)> {
        let (bands, scale) = self.web_bands(id)?;
        if self.fixed_size(id).is_none() {
            return Some((bands.page, scale));
        }
        Some((webpanes::area(self.web_frame(id)?, scale), scale))
    }

    /// The bands of web pane `id` in its tab, and the scale.
    pub(super) fn web_bands(&mut self, id: u64) -> Option<(ui::webpane::Bands, f32)> {
        self.web_bands_with(id, None)
    }

    /// The same as if the page showed `dialog` too.
    pub(super) fn web_bands_with(&mut self, id: u64, dialog: Option<&ui::webextras::Dialog>) -> Option<(ui::webpane::Bands, f32)> {
        let pane = self.panes.get(&id)?;
        let win = self.windows.get(&pane.window)?;
        let tab = win.tabs.iter().find(|t| t.tree.contains(id))?;
        let web = pane.web.as_ref()?;
        let shown = tab.layout(win.content()).into_iter().find(|(p, _)| *p == id);
        // The pages of sessions work behind the other tabs, each as large as
        // the tab: what a test sees of one does not hang on how many there are.
        let alone = web.session.is_some() && win.tabs.get(win.active).is_none_or(|t| t.id != tab.id);
        let shown = if alone { Some((id, win.content())) } else { shown };
        // One behind a pane that fills the tab, or hidden, is laid out in its
        // own place.
        let (_, rect) = shown.or_else(|| tab.tree.layout(win.content(), PANE_GAP).into_iter().find(|(p, _)| *p == id))?;
        let downloads = downloads_band(&self.downloads, &self.panes, tab, id);
        let mut extras = web.extras(&self.stores, self.config.browser.block_ads, tab.bigger(id), downloads);
        extras.dialog = extras.dialog.or(dialog);
        Some((ui::webpane::bands(rect, &web.page.view(), &extras, win.scale(), self.gpu.as_mut()?), win.scale()))
    }

    /// A view for pane `id`'s page, hidden. False when it cannot be made
    /// yet.
    fn make_browser(&mut self, id: u64) -> bool {
        let Some((wid, web)) = self.panes.get(&id).and_then(|p| Some((p.window, p.web.as_ref()?))) else {
            return false;
        };
        let shared = self.config.browser.agent_profile == config::AgentProfile::Shared;
        let (store, zoom, engine) = (web.store(shared), web.zoom, web.engine);
        let driven = matches!(web.page.view().driver, browsing::Driver::Agent(_));
        let of_session = web.session.is_some();
        let Some(content) = self.windows.get(&wid).and_then(|w| content_view(&w.window)) else {
            return false;
        };
        let browser = match engine {
            browsing::Engine::WebKit => webview::browser::Browser::new(&content, id, store).map(|browser| {
                browser.downloads(true);
                browser.permissions(true);
                browser.dialogs(false);
                webview::view::View::WebKit(browser)
            }),
            // It has one profile, which is none of the stores of WebKit's: also for
            // a session that did not ask for a place apart.
            browsing::Engine::Chrome => webview::chrome::Chrome::new(&content, id, web.apart.as_ref().map(webview::Apart::chrome)).map(webview::view::View::Chrome),
        };
        let Some(browser) = browser else {
            return false;
        };
        browser.driven(driven);
        if of_session {
            browser.works_unseen();
        }
        if zoom != 1.0 {
            browser.set_zoom(zoom);
        }
        // Not when NyX starts: that would load WebKit for one who only wants
        // a terminal. Pages do not wait for the rules.
        if engine == browsing::Engine::WebKit && self.config.browser.block_ads && !std::mem::replace(&mut self.ads_asked, true) {
            let hosts = adblock::hosts(adblock::HOSTS);
            webview::browser::rules_compile(&format!("nyx-ads-{}", adblock::version(adblock::HOSTS)), &adblock::rules(&hosts));
        }
        // A page loading out of sight is laid out as it will show: in a
        // view with no size its elements would have none either.
        if let Some(frame) = self.web_frame(id) {
            browser.place(&content, Some(frame));
            browser.place(&content, None);
        }
        self.browsers.insert(id, browser);
        true
    }

    /// Put the views of window `wid`'s web panes where their pages go, or
    /// hide them (see `Win::panes_covered`), and give those that were
    /// waiting to be shown their work.
    pub(super) fn sync_browsers(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        // A page on the whole screen hides the window, and stays: it gives the
        // screen back when its pane goes out of sight behind it.
        for (id, browser) in &self.browsers {
            let here = self.panes.get(id).is_some_and(|p| p.window == wid);
            if here && !win.rects.iter().any(|(p, _)| p == id) {
                browser.leave_full();
            }
        }
        let pages: Vec<(u64, bool)> = win
            .tabs
            .iter()
            .flat_map(|t| t.tree.ids())
            .filter_map(|id| {
                let web = self.web(id)?;
                let shows = *web.page.view().shown == browsing::Shown::Page && web.tools.list.is_none();
                Some((id, shows && !win.panes_covered() && win.rects.iter().any(|(p, _)| *p == id)))
            })
            .collect();
        if pages.is_empty() {
            return;
        }
        let Some(content) = content_view(&win.window) else {
            return;
        };
        // A dialog there is no room for would hold its page up unseen.
        let asks: Vec<u64> = win.rects.iter().map(|(id, _)| *id).filter(|&id| self.web(id).is_some_and(|w| !w.dialogs.is_empty())).collect();
        for id in asks {
            if self.web_bands(id).is_some_and(|(b, _)| b.dialog.is_none()) {
                let told = self.web_mut(id).map(|w| w.dialogs.cancel()).unwrap_or_default();
                self.tell_dialogs(id, told);
            }
        }
        for (id, shows) in pages {
            let frame = if shows { self.web_frame(id) } else { None };
            if frame.is_some() {
                if !self.browsers.contains_key(&id) && !self.make_browser(id) {
                    continue;
                }
                if let Some(web) = self.web_mut(id) {
                    web.later = false;
                }
            }
            if frame.is_none() {
                self.back_to_work(id, &content);
            }
            if let Some(browser) = self.browsers.get(&id) {
                browser.place(&content, frame);
            }
            self.send_waiting(id);
        }
    }

    /// Give the keys of window `wid` to the focused pane's page, or back to
    /// NyX (see `webpanes::page_has_keys`). The one place that decides it.
    pub(super) fn sync_keys(&mut self, wid: WindowId) {
        if self.browsers.is_empty() {
            return;
        }
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let focused = self.focused(wid).and_then(|p| Some((p.id, p.web.as_ref()?)));
        // Whether or not the window is in front: keys can be sent to one
        // behind, and its page has them all the same.
        if let Some((id, web)) = focused {
            let filled = win.tabs.get(win.active).and_then(Tab::filled).is_some();
            let takes = webpanes::Takes { asking: web.page.view().prompt.is_some(), closing: filled || web.tools.find.is_some() };
            webpanes::set_takes(id, takes);
        }
        let here = |id: &u64| self.panes.get(id).filter(|p| p.window == wid);
        // An inspector that cannot be moved out keeps the keys it has.
        if self.browsers.iter().any(|(id, b)| here(id).and_then(|p| p.web.as_ref()).is_some_and(|w| w.inspectable) && b.undock()) {
            return;
        }
        let page = focused.and_then(|(id, web)| {
            let browser = self.browsers.get(&id)?;
            webpanes::page_has_keys(browser.visible(), web.has_keys(), win.busy()).then_some(browser)
        });
        if let Some(browser) = page {
            if !browser.has_keys() {
                browser.take_keys();
            }
            return;
        }
        if let Some((_, browser)) = self.browsers.iter().find(|(id, b)| here(id).is_some() && b.has_keys())
            && let Some(content) = content_view(&win.window)
        {
            browser.give_keys(&content);
        }
    }
}
