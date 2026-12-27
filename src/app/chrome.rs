use super::*;

/// Focus, layout and chrome.
impl App {
    pub(super) fn focused_pane(&self, wid: WindowId) -> Option<u64> {
        let win = self.windows.get(&wid)?;
        win.tabs.get(win.active).map(|t| t.focus)
    }

    pub(super) fn focused(&self, wid: WindowId) -> Option<&Pane> {
        self.panes.get(&self.focused_pane(wid)?)
    }

    pub(super) fn redraw(&self, wid: WindowId) {
        if let Some(win) = self.windows.get(&wid) {
            win.window.request_redraw();
        }
    }

    /// Lay out the active tab's panes and resize those whose grid changed.
    pub(super) fn relayout(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // A sidebar hidden for want of room lets go of the keys, and its
        // menu and field go.
        if win.sidebar_px() == 0.0 {
            win.sidebar.focused = false;
            win.sidebar.menu = None;
            drop_field(win);
        }
        let s = win.scale();
        win.git.set_window(win.size.width as f32 / s, win.size.height as f32 / s);
        let content = win.content();
        let Some(tab) = win.tabs.get_mut(win.active) else {
            win.rects.clear();
            return;
        };
        // Once another pane has the focus all of them show again, also when
        // the focus comes back.
        if tab.filled().is_none() {
            tab.bigger = None;
        }
        // So do the hidden pages once one of them has it.
        tab.hidden = tab.hidden();
        let pad = self.config.padding * s;
        win.rects = tab.layout(content);
        for &(id, rect) in &win.rects {
            if let Some(pane) = self.panes.get_mut(&id) {
                pane.rect = rect.inset(pad);
                pane.resize(grid_of(win.metrics, pane.rect), win.metrics);
            }
        }
    }

    /// Call after anything that may change the active tab or focused pane;
    /// `before` is the focused pane from before the change.
    pub(super) fn after_focus(&mut self, wid: WindowId, before: Option<u64>) {
        // Another tab was chosen: a rename in progress is kept.
        if self
            .windows
            .get(&wid)
            .is_some_and(|w| w.tabs.iter().enumerate().any(|(i, t)| t.rename.is_some() && i != w.active))
        {
            self.end_rename(wid, true);
        }
        let active = self.windows.get(&wid).and_then(|w| w.tabs.get(w.active)).map(|t| (t.id, self.tab_kind(t)));
        if let Some(win) = self.windows.get_mut(&wid) {
            // A divider drag is left alone: `drag_to` ends it once its tab
            // or that tab's panes are no longer the ones it was grabbed in.
            if let Some((id, kind)) = active {
                win.recent.note(kind, id);
            }
            win.reveal_active = true;
        }
        self.mark_session();
        self.relayout(wid);
        let now = self.focused_pane(wid);
        if now != before {
            self.drop_menus(wid);
            // An address left half edited stays as it was.
            if let Some(id) = before {
                self.leave_web_fields(id);
            }
            self.end_composition(wid, before);
            // Another pane has the focus: the keys are the pane's again.
            if let Some(win) = self.windows.get_mut(&wid) {
                win.sidebar.focused = false;
            }
            self.git_lets_go(wid, true);
        }
        // The search belongs to the pane it searches.
        if let Some(win) = self.windows.get_mut(&wid)
            && win.find.as_ref().is_some_and(|f| Some(f.pane) != now)
        {
            win.find = None;
        }
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        if now != before {
            if win.focused {
                if let Some(pane) = before.and_then(|id| self.panes.get(&id)) {
                    pane.focus_report(false);
                }
                if let Some(pane) = now.and_then(|id| self.panes.get(&id)) {
                    pane.focus_report(true);
                }
            }
            if let Some(id) = now {
                self.request_git(id, git::Ask::Now);
                self.looked_at(wid, id);
            }
        }
        self.update_ime_area(wid);
        self.sync_title(wid);
        self.redraw(wid);
    }

    /// The title `nyx tabs` tells for a tab: any program can ask, so of a
    /// private page only that it is one.
    pub(super) fn listed_title(&self, tab: &Tab) -> String {
        if self.title_page(tab).is_some_and(Web::private) { "Private".into() } else { self.tab_title(tab) }
    }

    /// The page a tab is called after, if it is.
    fn title_page(&self, tab: &Tab) -> Option<&Web> {
        let id = match self.tab_kind(tab) {
            groups::Kind::Web => tab.tree.ids().first().copied()?,
            _ => tab.focus,
        };
        self.web(id)
    }

    /// The title the tab strip and the window show for a tab (see
    /// `tabs::title`), and `nyx tabs` unless it is private.
    pub(super) fn tab_title(&self, tab: &Tab) -> String {
        // A file's tab: its name, or the file's.
        if self.tab_kind(tab) == groups::Kind::File
            && let Some(file) = tab.tree.ids().first().and_then(|id| self.panes.get(id)).and_then(|p| p.file.as_deref())
        {
            return tabs::title(&tabs::TitleParts { name: tab.name.as_deref(), editing: true, file: Some(file), ..Default::default() });
        }
        // A page's tab: its name, or the page's title.
        if let Some(web) = self.title_page(tab) {
            return tab.name.clone().unwrap_or_else(|| web.title());
        }
        let pane = self.panes.get(&tab.focus);
        tabs::title(&tabs::TitleParts {
            name: tab.name.as_deref(),
            editing: pane.is_some_and(|p| p.editing || p.editor.is_some()),
            file: pane.and_then(|p| p.file.as_deref()),
            program: pane.and_then(|p| p.title.as_deref()),
            job_title: pane.is_some_and(|p| p.title_by_job && p.git.process.is_some()),
            cwd: pane.and_then(|p| p.cwd.as_deref()),
            home: tabs::home(),
        })
    }

    /// A tab's group: its first pane's kind (see `groups::kind`).
    pub(super) fn tab_kind(&self, tab: &Tab) -> groups::Kind {
        groups::kind(tab.tree.ids().iter().map(|id| self.panes.get(id).map_or(groups::Kind::Session, Pane::kind)))
    }

    /// Put the window's groups of tabs in order again, after a tab was
    /// added or one changed group; the active tab stays active.
    pub(super) fn regroup(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let kinds: HashMap<u64, groups::Kind> = win.tabs.iter().map(|t| (t.id, self.tab_kind(t))).collect();
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let mut active = win.active;
        if groups::regroup(&mut win.tabs, &mut active, |t| kinds[&t.id]) {
            win.active = active;
            // Indices of the tabs before the move mean nothing now.
            win.last_tab_click = None;
            win.hover = Hit::None;
            if matches!(win.drag, Some(Drag::Divider { .. })) {
                win.drag = None;
            }
        }
    }

    /// The tab of group `kind` that was active last, by index.
    pub(super) fn recent_tab(&self, win: &Win, kind: groups::Kind) -> Option<usize> {
        let tabs: Vec<(u64, groups::Kind)> = win.tabs.iter().map(|t| (t.id, self.tab_kind(t))).collect();
        win.recent.pick(kind, &tabs)
    }

    /// Native window title (Mission Control, Window menu) follows the active tab.
    pub(super) fn sync_title(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let Some(tab) = win.tabs.get(win.active) else {
            return;
        };
        let title = self.tab_title(tab);
        if let Some(win) = self.windows.get_mut(&wid)
            && win.title != title
        {
            win.window.set_title(&title);
            win.title = title;
        }
    }

    /// Drop the text an input method is composing in pane `id` and the
    /// finder, history and search field of window `wid`, and end the composition in the input method,
    /// so it does not go on in whatever gets the keys next.
    pub(super) fn end_composition(&mut self, wid: WindowId, id: Option<u64>) {
        let mut composing = false;
        if let Some(pane) = id.and_then(|id| self.panes.get_mut(&id)) {
            composing |= !std::mem::take(&mut pane.preedit).is_empty();
            if let Some(web) = pane.web.as_mut()
                && let Some(field) = web.field_mut()
                && !std::mem::take(&mut field.preedit).is_empty()
            {
                web.refresh();
                web.rev += 1;
                composing = true;
            }
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if let Some(finder) = win.finder.as_mut()
            && !finder.preedit.is_empty()
        {
            finder.preedit.clear();
            finder.refilter();
            composing = true;
        }
        if let Some(history) = win.history.as_mut()
            && !history.preedit.is_empty()
        {
            history.preedit.clear();
            history.refilter();
            composing = true;
        }
        if let Some(find) = win.find.as_mut() {
            composing |= !std::mem::take(&mut find.preedit).is_empty();
        }
        for rename in win.tabs.iter_mut().filter_map(|t| t.rename.as_mut()) {
            composing |= !std::mem::take(&mut rename.preedit).is_empty();
        }
        if let Some(field) = win.sidebar.edit.as_mut() {
            composing |= !std::mem::take(&mut field.preedit).is_empty();
        }
        composing |= win.git.end_composition();
        composing |= win.pilot.as_mut().is_some_and(crate::pilot::Pilot::end_composition);
        if composing {
            // winit asks the input method to discard its composition when
            // input is turned off.
            win.window.set_ime_allowed(false);
            win.window.set_ime_allowed(true);
            win.window.request_redraw();
        }
    }

    /// Turn the input method of window `wid` on or off for what has its
    /// keys now (see `Win::ime_wanted`). Turned off, winit discards what
    /// it was composing, so nothing held back is typed later. Called after
    /// every event of the window, so the next key press finds it right;
    /// winit does nothing when it does not change.
    pub(super) fn sync_ime(&mut self, wid: WindowId) {
        self.sync_keys(wid);
        let preview = self.focused(wid).is_some_and(|p| p.preview.is_some() || p.web.as_ref().is_some_and(|w| !w.takes_text()));
        if let Some(win) = self.windows.get(&wid) {
            win.window.set_ime_allowed(win.ime_wanted(preview));
        }
    }

    pub(super) fn update_ime_area(&self, wid: WindowId) {
        // A tab being renamed, the sidebar's field, a web page's address or
        // what is asked of Pilot: at its caret, once the chrome shows it.
        let address = self.focused(wid).and_then(|p| p.web.as_ref()).is_some_and(Web::takes_text);
        if let Some(win) = self.windows.get(&wid)
            && (win.tabs.iter().any(|t| t.rename.is_some()) || win.sidebar.edit.is_some() || win.git.editing() || address || win.taker(false) == held::Taker::Pilot)
        {
            if let Some(caret) = win.chrome.as_ref().and_then(|(_, l)| l.caret) {
                win.window.set_ime_cursor_area(
                    PhysicalPosition::new(caret.x, caret.y),
                    PhysicalSize::new(caret.w, caret.h),
                );
            }
            return;
        }
        let (Some(win), Some(pane)) = (self.windows.get(&wid), self.focused(wid)) else {
            return;
        };
        let (col, line) = {
            let guard = pane.term.lock();
            let c = guard.term.cursor();
            (c.col, c.line as i32 + guard.term.display_offset() as i32)
        };
        let m = win.metrics;
        win.window.set_ime_cursor_area(
            PhysicalPosition::new(
                pane.rect.x + col as f32 * m.cell_w,
                pane.rect.y + line as f32 * m.cell_h,
            ),
            PhysicalSize::new(m.cell_w, m.cell_h),
        );
    }

    fn chrome_key(&self, win: &Win) -> ChromeKey {
        let focus = win.tabs.get(win.active).map(|t| t.focus);
        let pane = focus.and_then(|id| self.panes.get(&id));
        // A web pane has no shell for the status bar to tell of.
        let shell = pane.filter(|p| p.web.is_none());
        let dim = self.config.glass.dim_inactive;
        let active_kind = win.tabs.get(win.active).map_or(groups::Kind::Session, |t| self.tab_kind(t));
        ChromeKey {
            width: win.size.width as f32,
            height: win.size.height as f32,
            scale: win.scale(),
            focused: win.focused,
            tabs: win
                .tabs
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let kind = self.tab_kind(t);
                    let first = t.tree.ids().first().and_then(|id| self.panes.get(id));
                    let file = kind == groups::Kind::File;
                    ui::TabInfo {
                        title: self.tab_title(t),
                        active: i == win.active,
                        edit: t.rename.as_ref().map(tabs::Rename::view),
                        kind,
                        failed: !file && self.panes.get(&t.focus).is_some_and(|p| p.commands.failed()),
                        modified: file && first.is_some_and(|p| p.modified && !p.ended),
                        tag: first.and_then(|p| p.file.as_deref()).filter(|_| file).map(file_badge).unwrap_or_default(),
                        previewing: file && first.is_some_and(|p| p.preview.is_some()),
                        badge: {
                            let ids = t.tree.ids();
                            let webs = || ids.iter().filter_map(|id| self.panes.get(id)?.web.as_ref());
                            let failed = webs().filter_map(|w| w.session.as_ref()).any(|of| self.showing.failed(of.run));
                            webpanes::badge(webs().map(|w| w.page.view()), failed)
                        },
                    }
                })
                .collect(),
            status: StatusKey {
                branch: shell.and_then(|p| p.git.branch.clone()),
                changed: shell.map_or(0, |p| p.git.changed),
                process: shell
                    .and_then(|p| p.git.process.as_deref())
                    .map(status::clean)
                    .filter(|p| !p.is_empty()),
                command: shell
                    .and_then(|p| p.commands.last)
                    .map(|c| (c.label(), c.failed())),
                says: self.says.1.visible(Instant::now()).then(|| self.says.0.clone()),
                voice: self.voice.shown().map(|v| crate::voice::Shown { bar: self.words_in_bar(win.window.id()), ..v }),
                language: crate::voice::language::short(self.config.voice.language.as_deref()),
                segments: shell.map_or_else(Vec::new, |p| p.segments.texts()),
                cols: shell.map_or(0, |p| p.grid.0),
                lines: shell.map_or(0, |p| p.grid.1),
                pane_count: win.rects.len(),
                glass: self
                    .glass_flash
                    .visible(Instant::now())
                    .then_some((self.glass.fill, self.glass.blur)),
                frame_ms: win.frame_shown,
            },
            // Without dimming every pane is drawn like the focused one.
            panes: win
                .rects
                .iter()
                .map(|&(id, r)| {
                    let pane = self.panes.get(&id);
                    // Only a file with a source to go back to has the chip.
                    let chip = pane
                        .and_then(|p| p.previewable().filter(|(k, _)| k.has_source()).map(|_| p.preview.is_some()));
                    let web = pane.and_then(|p| p.web.as_ref()).map(|w| (id, w.rev, Some(id) == focus, Some(id) == focus && !win.keys_elsewhere()));
                    (r, !dim || Some(id) == focus, chip, web)
                })
                .collect(),
            finder: win.finder.as_ref().map(|f| (f.rev, f.selected, f.scroll)),
            history: win.history.as_ref().map(|h| (h.rev, h.selected, h.scroll)),
            glass: win.glass_open.then_some((self.glass.fill, self.glass.blur)),
            workers: self.swarm_key(win),
            phone: self.phone_key(win),
            controlled: self.controlled_by(),
            watermark: self.glass.watermark,
            find: win.find.as_ref().and_then(|f| {
                let (_, rect) = win.rects.iter().find(|(id, _)| *id == f.pane)?;
                Some((*rect, f.text(), f.counter()))
            }),
            sidebar: Some(win.sidebar_px()).filter(|&w| w > 0.0).map(|w| {
                let rows = ui::sidebar_rows(win.size.height as f32, win.scale());
                let current = pane.and_then(Pane::editor_file);
                win.sidebar.view(rows, current, w)
            }),
            git: git_key(&win.git, SystemTime::now()),
            review: win.git.findings(),
            hover: win.hover,
            tab_scroll: win.tab_scroll[active_kind.index()],
            reveal_active: win.reveal_active,
            recent: groups::Kind::ALL.map(|k| self.recent_tab(win, k)),
            web: win.tabs.get(win.active).map_or(Some(false), |t| self.webs_of(t).web_chip()),
            popup: win.popup.clone().map(|p| popup::Popup { scroll_px: 0.0, ..p }),
            tip: win.tips.shown().and_then(|hit| {
                let (name, keys) = commands::tip(hit, &self.now(win, self.pane_of(win, hit)))?;
                Some((hit, name.into_owned(), keys))
            }),
            tip_clear: Vec::new(),
            pilot: self.pilot_view(win),
            found: self.found_view(win),
        }
    }

    /// The pane a button is about: the one it is in, else the focused one.
    pub(super) fn pane_of(&self, win: &Win, hit: Hit) -> Option<u64> {
        match hit {
            Hit::WebBack(i) | Hit::WebForward(i) | Hit::WebReload(i) | Hit::WebSystem(i) | Hit::WebClose(i) | Hit::WebEngine(i) | Hit::WebExtra(i, _) => {
                win.rects.get(i).map(|(id, _)| *id)
            }
            _ => win.tabs.get(win.active).map(|t| t.focus),
        }
    }

    /// What names and dims the commands in window `win`, those on a pane
    /// for pane `id`.
    pub(super) fn now(&self, win: &Win, id: Option<u64>) -> commands::Now {
        let pane = id.and_then(|id| self.panes.get(&id));
        let tab = win.tabs.get(win.active);
        let page = pane.and_then(|p| Some((p.id, p.web.as_ref()?))).map(|(id, web)| commands::PageNow {
            loaded: !web.url().is_empty() && self.browsers.contains_key(&id),
            bookmarked: self.stores.bookmarks.has(web.url()),
            private: !web.kept(),
            engine: web.engine,
            driven: matches!(web.page.view().driver, browsing::Driver::Agent(_)),
            bigger: tab.and_then(|t| t.bigger(id)),
            list: web.tools.list.as_ref().map(|l| l.shown.kind),
        });
        let on = |key| self.page_for(win, key, false).is_some();
        commands::Now {
            page,
            preview: pane.and_then(|p| p.previewable().filter(|(k, _)| k.has_source()).map(|_| p.preview.is_some())),
            previewing: pane.is_some_and(|p| p.preview.is_some()),
            text: pane.is_some_and(|p| p.web.is_none() && p.preview.is_none()),
            take_over: on(webpanes::PageKey::TakeOver),
            hand_back: on(webpanes::PageKey::HandBack),
            waiting: on(webpanes::PageKey::GoTo),
            engine: self.config.browser.agent_engine,
            tabs: win.tabs.len(),
            sidebar: win.sidebar_px() > 0.0,
            sidebar_keys: win.sidebar_keys(),
            git: win.git.open,
            git_expanded: win.git.expanded,
            watermark: self.glass.watermark,
            fullscreen: win.window.fullscreen().is_some(),
            voice: self.voice.on() || self.dictating(),
            workers: self.swarm_key(win).map(|key| key.counts),
            pilot: win.pilot.is_some(),
            ..tab.map(|t| self.webs_of(t)).unwrap_or_default()
        }
    }

    /// Of `now`, whether the web pages of `tab` show and can be hidden.
    fn webs_of(&self, tab: &Tab) -> commands::Now {
        let panes = tab.tree.ids();
        let webs = panes.iter().filter(|&&id| self.web(id).is_some()).count();
        let hidden = !tab.hidden().is_empty();
        let web_toggles = webpanes::toggled(hidden, webs, panes.len()) != webpanes::Toggle::Nothing;
        commands::Now { web_shown: webs > 0 && !hidden, web_toggles, ..commands::Now::default() }
    }

    /// Where the native views of the pages and previews of window `wid` lie,
    /// in pixels: they hide what NyX draws there.
    fn native_views(&mut self, wid: WindowId) -> Vec<Rect> {
        let Some(win) = self.windows.get(&wid) else {
            return Vec::new();
        };
        let ids: Vec<u64> = win.rects.iter().map(|(id, _)| *id).collect();
        let mut views = Vec::new();
        for id in ids {
            if self.browsers.get(&id).is_some_and(|b| b.visible()) {
                views.extend(self.web_bands(id).map(|(bands, _)| bands.page));
            } else {
                views.extend(self.preview_area(wid, id));
            }
        }
        views
    }

    /// Where the preview of pane `id` lies in window `wid`, if it shows.
    pub(super) fn preview_area(&self, wid: WindowId, id: u64) -> Option<Rect> {
        let win = self.windows.get(&wid)?;
        let (_, outer) = win.rects.iter().find(|(of, _)| *of == id)?;
        let (s, pane) = (win.scale(), self.panes.get(&id)?);
        self.views.get(&id).filter(|view| view.web.visible())?;
        let f = previewing::view_frame(*outer, pane.rect, s)?;
        let px = |v: f64| v as f32 * s;
        Some(Rect::new(px(f.x), px(f.y), px(f.w), px(f.h)))
    }

    /// Rebuild the window's chrome layout if any of its inputs changed.
    pub(super) fn update_chrome(&mut self, wid: WindowId) {
        self.refresh_popup(wid);
        self.see_agents(wid);
        self.see_marks(wid);
        self.name_review_terminals(wid);
        let tip = self.windows.get(&wid).is_some_and(|w| w.tips.shown().is_some() || w.shares());
        let views = if tip { self.native_views(wid) } else { Vec::new() };
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let mut key = ChromeKey { tip_clear: views, ..self.chrome_key(win) };
        if let Some(share) = key.pilot.as_mut().and_then(|p| p.share.as_mut()) {
            share.views.clone_from(&key.tip_clear);
        }
        if win.chrome.as_ref().is_some_and(|(old, _)| *old == key) {
            return;
        }
        let tip = key.tip.clone().map(|(hit, name, keys)| ui::TipView { hit, name, keys, views: key.tip_clear.clone() });
        let (Some(gpu), Some(win)) = (self.gpu.as_mut(), self.windows.get(&wid)) else {
            return;
        };
        let s = &key.status;
        let status = ui::StatusInfo {
            branch: s.branch.clone(),
            changed: s.changed,
            process: s.process.clone(),
            command: s.command.clone(),
            says: s.says.clone(),
            voice: s.voice.clone(),
            language: Some(s.language.clone()),
            segments: s.segments.clone(),
            cols: s.cols,
            lines: s.lines,
            pane_count: s.pane_count,
            glass: s.glass,
            frame_ms: s.frame_ms,
        };
        let panes: Vec<ui::PaneChrome> = key
            .panes
            .iter()
            .map(|&(rect, focused, chip, web)| {
                let web = web.and_then(|(id, _, focused, keys)| {
                    let web = self.panes.get(&id)?.web.as_ref()?;
                    let tab = win.tabs.get(win.active)?;
                    let downloads = downloads_band(&self.downloads, &self.panes, tab, id);
                    let extras = web.extras(&self.stores, self.config.browser.block_ads, tab.bigger(id), downloads);
                    Some(ui::WebChrome { view: web.page.view(), extras, focused, keys })
                });
                ui::PaneChrome { rect, focused, chip, web }
            })
            .collect();
        let rows = ui::finder_rows(key.height, key.scale);
        let finder = key.finder.and(win.finder.as_ref()).map(|f| finder_view(f, rows));
        let history = key.history.and(win.history.as_ref()).map(|h| history_view(h, rows));
        let glass = key.glass.map(|(fill, blur)| ui::GlassView { fill, blur });
        let find = key.find.as_ref().map(|(pane, query, count)| ui::FindView {
            pane: *pane,
            query: query.clone(),
            count: count.clone(),
        });
        let git = key.git.map(|_| win.git.view(key.scale));
        let runs = self.showing.of(&self.panes, win, &win.workers);
        let workers = key.workers.as_ref().map(|k| ui::WorkersView {
            counts: k.counts,
            paused: k.paused,
            list: k.list.as_ref().map(|(_, list, back)| ui::WorkersList { runs: &runs, list, back: back.as_deref() }),
        });
        let state = ui::UiState {
            width: key.width,
            height: key.height,
            scale: key.scale,
            window_focused: key.focused,
            tabs: &key.tabs,
            status: &status,
            panes: &panes,
            finder: finder.as_ref(),
            history: history.as_ref(),
            glass: glass.as_ref(),
            find: find.as_ref(),
            workers: workers.as_ref(),
            phone: key.phone.as_ref(),
            controlled: key.controlled.as_deref(),
            watermark: key.watermark,
            sidebar: key.sidebar.as_ref(),
            git: git.as_ref(),
            review: key.review,
            hover: key.hover,
            tab_scroll: key.tab_scroll,
            reveal_active: key.reveal_active,
            recent: key.recent,
            web: key.web,
            popup: key.popup.as_ref(),
            tip: tip.as_ref(),
            pilot: key.pilot.as_ref(),
            found: key.found.as_ref(),
        };
        let layout = ui::build(&state, gpu);
        if let Some(win) = self.windows.get_mut(&wid) {
            // Keep where the strip ended up; the key is updated to match so
            // this does not count as a change at the next frame.
            let mut key = key;
            let kind = key.tabs.iter().find(|t| t.active).map_or(groups::Kind::Session, |t| t.kind);
            win.tab_scroll[kind.index()] = layout.tab_scroll;
            win.reveal_active = false;
            key.tab_scroll = layout.tab_scroll;
            key.reveal_active = false;
            let caret = layout.caret.is_some();
            win.chrome = Some((key, layout));
            win.frames.1 += 1;
            if caret {
                self.update_ime_area(wid);
            }
        }
    }

    /// Gives `draw` what window `wid` shows. `None` when nothing is laid out yet.
    pub(super) fn with_scene<T>(&mut self, wid: WindowId, draw: impl FnOnce(&mut Surface, &mut Gpu, &mut Scene) -> T) -> Option<T> {
        let focus = self.focused_pane(wid);
        let (Some(gpu), Some(win)) = (self.gpu.as_mut(), self.windows.get_mut(&wid)) else {
            return None;
        };
        // The chrome can move under a still mouse (a tab closed, the finder
        // scrolled, the Git panel's list read again); keep the hover
        // highlight on what is under it now, and on nothing once the
        // pointer is outside the window.
        win.refresh_hover();
        let Some((_, layout)) = &win.chrome else {
            return None;
        };
        // The page of a preview is drawn over its pane by WebKit, and the
        // generated ones are see-through: the text under it is not drawn.
        let covered = !webview::failed();
        let panes = win
            .rects
            .iter()
            .filter_map(|(id, area)| self.panes.get(id).map(|p| (p, *area)))
            .filter(|(p, _)| !(covered && p.preview.is_some()) && p.web.is_none())
            .map(|(p, area)| PaneView {
                id: p.id,
                term: &p.term,
                rect: p.rect,
                area,
                focused: win.focused && Some(p.id) == focus,
                preedit: &p.preedit,
                link: p.hover_link,
                find: win.find.as_ref().filter(|f| f.pane == p.id).map(|f| &f.found),
            })
            .collect();
        let [r, g, b] = self.theme.bg.map(|v| v as f32 / 255.0);
        let mut scene = Scene {
            clear: [r, g, b, self.glass.fill],
            watermark: layout.watermark,
            under: &layout.under,
            panes,
            over: &layout.over,
            theme: &self.theme,
            font_family: &self.config.font_family,
            ligatures: self.config.ligatures,
            metrics: win.metrics,
        };
        Some(draw(&mut win.surface, gpu, &mut scene))
    }

    pub(super) fn draw(&mut self, wid: WindowId) {
        let start = Instant::now();
        self.refresh_find(wid);
        self.sync_sidebar(wid);
        self.update_chrome(wid);
        let chrome = start.elapsed();
        let Some(stats) = self.with_scene(wid, |surface, gpu, scene| surface.draw(gpu, scene)) else {
            return;
        };
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.sync_redraw = stats.sync_deadline;
        win.frames.0 += 1;
        // A frame not shown is tried again soon (sooner the first times),
        // unless the window is out of sight: it is drawn when it shows.
        win.missed = if stats.presented { 0 } else { win.missed.saturating_add(1) };
        if let Some(at) = retry_at(win.missed, win.occluded, Instant::now()) {
            win.sync_redraw = Some(win.sync_redraw.map_or(at, |d| d.min(at)));
        }
        if stats.presented {
            self.prompts_shown(wid);
        }
        self.sync_previews(wid);
        self.sync_browsers(wid);
        self.sync_pilot(wid);
        // A view came or went just now: the tip that shows keeps off it.
        let tip = self.windows.get(&wid).and_then(|w| w.chrome.as_ref()).filter(|(key, _)| key.tip.is_some() || key.pilot.as_ref().is_some_and(|p| p.share.is_some())).map(|(key, _)| key.tip_clear.clone());
        let moved = tip.is_some_and(|clear| clear != self.native_views(wid));
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if moved {
            win.window.request_redraw();
        }
        // CPU time to build and encode the frame, smoothed a little. Shown at
        // the next redraw that happens anyway; never a reason to redraw.
        if stats.presented {
            let ms = (chrome + stats.cpu).as_secs_f32() * 1000.0;
            win.frame_ms = if win.frame_ms > 0.0 {
                win.frame_ms + (ms - win.frame_ms) * 0.25
            } else {
                ms
            };
            if win.frame_shown == 0.0 || win.frame_shown_at.elapsed() >= Duration::from_millis(500) {
                win.frame_shown = (win.frame_ms * 100.0).round() / 100.0;
                win.frame_shown_at = Instant::now();
            }
        }
    }

    /// Recompute cell metrics (font size or scale change). `None` means every window.
    pub(super) fn refresh_metrics(&mut self, only: Option<WindowId>) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        let mut ids = Vec::new();
        for (id, win) in &mut self.windows {
            if only.is_some_and(|only| only != *id) {
                continue;
            }
            win.metrics = CellMetrics::new(
                gpu,
                &self.config.font_family,
                self.font_size,
                win.window.scale_factor(),
            );
            ids.push(*id);
        }
        for id in ids {
            self.relayout(id);
            self.update_ime_area(id);
            self.redraw(id);
        }
    }

    pub(super) fn set_glass(&mut self, fill: f32, blur: f32) {
        let glass = Glass {
            fill,
            blur,
            ..self.glass
        }
        .clamped();
        if glass == self.glass {
            return;
        }
        let blur_changed = glass.blur.round() != self.glass.blur.round();
        self.glass = glass;
        self.glass_flash.show(Instant::now(), status::FLASH);
        for win in self.windows.values() {
            if blur_changed {
                set_blur_radius(&win.window, glass.blur);
            }
            win.window.request_redraw();
        }
    }

    /// Current directory of a pane's shell, read now: the last git query can
    /// be up to a second old, from before a `cd`.
    pub(super) fn pane_cwd(&self, id: u64) -> Option<PathBuf> {
        let pane = self.panes.get(&id)?;
        pane.pty.shell_cwd().or_else(|| pane.git.cwd.clone())
    }

    /// Writes changed glass settings to the config file so they survive a restart.
    pub(super) fn save_glass(&mut self) {
        if self.saved_glass == self.glass {
            return;
        }
        match config::save_glass(self.glass) {
            Ok(()) => self.saved_glass = self.glass,
            Err(err) => eprintln!("nyx: cannot save glass settings: {err}"),
        }
    }

    /// The status bars say `what` for a moment.
    pub(super) fn say(&mut self, what: String) {
        self.says.0 = what;
        self.says.1.show(Instant::now(), status::SAID);
        for win in self.windows.values() {
            win.window.request_redraw();
        }
    }

    /// Agents open their next new page in the other engine, from now on and
    /// after a restart. A page that is there stays as it is.
    pub(super) fn switch_engine(&mut self) {
        use browsing::Engine;
        let to = if self.config.browser.agent_engine == Engine::WebKit { Engine::Chrome } else { Engine::WebKit };
        self.config.browser.agent_engine = to;
        let how = if to == Engine::Chrome { ", where they act without asking you" } else { ", where they ask you first" };
        let mut says = format!("Agents open new pages in {}{how}", to.name());
        if let Err(err) = config::save_agent_engine(to) {
            eprintln!("nyx: cannot save the engine of agents: {err}");
            says.push_str(" (until NyX quits: the config file was not changed)");
        }
        self.say(says);
    }

    pub(super) fn request_git(&mut self, id: u64, ask: git::Ask) {
        // Once the program has ended its pid may name another process,
        // whose job, cwd and branch must not show as the pane's.
        if let Some(pane) = self.panes.get_mut(&id)
            && !pane.ended
            && pane.git_requests.want(ask)
        {
            self.send_git(id, ask);
        }
    }

    /// Send the request `GitRequests` has just marked in flight.
    pub(super) fn send_git(&mut self, id: u64, ask: git::Ask) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        match pane.pty.live_shell_pid().filter(|_| !pane.ended) {
            Some(pid) => {
                let _ = self.git.send(GitRequest { pane: id, pid, ask });
            }
            None => pane.git_requests = GitRequests::default(),
        }
    }
}
