use super::*;

/// Previews: a pane's file shown as a page over it (see `preview`,
/// `previewing` and `webview`).
impl App {
    /// What generated pages look like: the theme's colours and font.
    pub(super) fn look(&self) -> preview::Look {
        let t = &self.theme;
        let mix = |a: u8, b: u8| ((a as u16 * 3 + b as u16 * 2) / 5) as u8;
        let mut palette = [[0; 3]; 16];
        palette.copy_from_slice(&t.table[..16]);
        preview::Look {
            fg: t.fg,
            bg: t.bg,
            dim: [mix(t.fg[0], t.bg[0]), mix(t.fg[1], t.bg[1]), mix(t.fg[2], t.bg[2])],
            accent: [0x6F, 0xE3, 0xB6],
            palette,
            mono: self.config.font_family.clone(),
            mono_size: self.config.font_size,
        }
    }

    /// Show pane `id`'s file as a preview. WebKit is loaded the first time.
    pub(super) fn start_preview(&mut self, id: u64) {
        let Some((kind, path)) = self.panes.get(&id).and_then(|p| p.previewable()).map(|(k, p)| (k, p.to_path_buf())) else {
            return;
        };
        if self.panes.get(&id).is_some_and(|p| p.preview.is_some()) {
            return;
        }
        let proxy = self.proxy.clone();
        webview::set_waker(move || {
            let _ = proxy.send_event(UserEvent::Preview);
        });
        webview::ready();
        if webview::failed() {
            eprintln!("nyx: previews need WebKit, which could not be loaded");
            return;
        }
        let wid = {
            let Some(pane) = self.panes.get_mut(&id) else {
                return;
            };
            pane.preview = Some(Shown { kind, path, render: 0, stamp: None, page: None, zoom: 1.0, renders: Default::default() });
            pane.preedit.clear();
            pane.window
        };
        // The scrollback search is not for a preview.
        if self.windows.get(&wid).and_then(|w| w.find.as_ref()).is_some_and(|f| f.pane == id) {
            self.close_find(wid);
        }
        self.render_preview(id);
        self.mark_session();
        self.redraw(wid);
    }

    /// Back to the file's source: the preview of pane `id` goes, its view
    /// with it.
    pub(super) fn stop_preview(&mut self, id: u64) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        if pane.preview.take().is_none() {
            return;
        }
        let wid = pane.window;
        self.views.remove(&id);
        self.mark_session();
        self.redraw(wid);
    }

    /// ⌘⇧V and the chip: the preview of pane `id` on or off. An image
    /// has no source to go back to.
    pub(super) fn toggle_preview(&mut self, id: u64) {
        let Some(pane) = self.panes.get(&id) else {
            return;
        };
        match pane.previewable() {
            Some((kind, _)) if pane.preview.is_some() => {
                if kind.has_source() {
                    self.stop_preview(id);
                }
            }
            Some(_) => self.start_preview(id),
            None => {}
        }
    }

    /// Make pane `id`'s page again from its file as it is now (on a
    /// worker thread), or load the HTML file again. One page is made at a
    /// time: asked for while one is being made, that one is stopped and
    /// this one follows it (see `previewing::Renders`).
    pub(super) fn render_preview(&mut self, id: u64) {
        let look = self.look();
        let Some(shown) = self.panes.get_mut(&id).and_then(|p| p.preview.as_mut()) else {
            return;
        };
        shown.stamp = previewing::Stamp::of(&shown.path);
        let (kind, path) = (shown.kind, shown.path.clone());
        if !kind.generated() {
            if let Some(view) = self.views.get(&id).filter(|v| v.loaded) {
                view.web.reload();
            }
            return;
        }
        let Some(stop) = shown.renders.ask() else {
            return;
        };
        self.renders += 1;
        let render = self.renders;
        shown.render = render;
        let proxy = self.proxy.clone();
        let spawned = std::thread::Builder::new().name("nyx-preview".into()).spawn(move || {
            let pixels = (kind == preview::Kind::Image).then(|| webview::image_size(&path)).flatten();
            let page = preview::page(&path, kind, &look, pixels, &stop);
            let _ = proxy.send_event(UserEvent::PreviewPage(id, render, page));
        });
        if let Err(err) = spawned {
            shown.renders.done();
            eprintln!("nyx: cannot make the preview: {err}");
        }
    }

    /// A page made for pane `id`: shown, if it is the latest one asked for;
    /// one asked for while it was made starts now instead.
    pub(super) fn preview_page(&mut self, id: u64, render: u64, page: String) {
        let Some(shown) = self.panes.get_mut(&id).and_then(|p| p.preview.as_mut()).filter(|s| s.render == render) else {
            return;
        };
        if !shown.renders.done() {
            self.render_preview(id);
            return;
        }
        let dir = shown.path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/"));
        if let Some(view) = self.views.get_mut(&id) {
            view.web.load_html(&page, &dir, view.loaded);
            view.loaded = true;
        }
        shown.page = Some(page);
    }

    /// Put the views of window `wid`'s previews where their panes are, or
    /// hide them: their tab is not the active one, or the finder, the
    /// history, the sidebar's menu or the glass controls are open over the
    /// panes. A view is made when its
    /// preview is first shown, and let go when the preview goes.
    pub(super) fn sync_previews(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let previews: Vec<u64> = win
            .tabs
            .iter()
            .flat_map(|t| t.tree.ids())
            .filter(|id| self.panes.get(id).is_some_and(|p| p.preview.is_some()))
            .collect();
        if previews.is_empty() && !self.views.values().any(|v| v.window == wid) {
            return;
        }
        // A pane whose program ended has nothing to preview.
        let ended: Vec<u64> =
            previews.iter().copied().filter(|id| self.panes.get(id).is_some_and(|p| p.previewable().is_none())).collect();
        for id in ended {
            self.stop_preview(id);
        }
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let Some(content) = content_view(&win.window) else {
            return;
        };
        let over = win.finder.is_some() || win.history.is_some() || win.workers.open || win.menu_open();
        let open = previewing::shown(true, over, win.glass_open, win.occluded);
        let scale = win.scale();
        let now = Instant::now();
        let frames: Vec<(u64, Option<webview::Frame>)> = previews
            .iter()
            .filter_map(|&id| {
                let pane = self.panes.get(&id).filter(|p| p.preview.is_some())?;
                let outer = win.rects.iter().find(|(p, _)| *p == id).map(|(_, r)| *r);
                Some((id, outer.filter(|_| open).and_then(|outer| previewing::view_frame(outer, pane.rect, scale))))
            })
            .collect();
        for (id, frame) in frames {
            if frame.is_some() && !self.views.contains_key(&id) && !self.make_view(wid, id, &content) {
                continue;
            }
            if let Some(view) = self.views.get_mut(&id) {
                view.web.place(&content, frame);
                if frame.is_some() {
                    view.shown_at = now;
                }
            }
        }
        // Views of panes no longer previewing.
        let panes = &self.panes;
        self.views.retain(|id, _| panes.get(id).is_some_and(|p| p.preview.is_some()));
    }

    /// A view for pane `id`'s preview, over window `wid`'s `content`,
    /// with its page loaded. False when it cannot be made yet.
    fn make_view(&mut self, wid: WindowId, id: u64, content: &objc2_app_kit::NSView) -> bool {
        if !webview::ready() {
            return false;
        }
        let kept: Vec<(u64, Instant, bool)> = self.views.iter().map(|(&id, v)| (id, v.shown_at, v.web.visible())).collect();
        if let Some(old) = previewing::evict(&kept) {
            self.views.remove(&old);
        }
        let Some(shown) = self.panes.get(&id).and_then(|p| p.preview.as_ref()) else {
            return false;
        };
        let root = shown.path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/"));
        let generated = shown.kind.generated();
        let Some(web) = webview::WebView::new(content, id, &root, generated, self.config.preview.network) else {
            return false;
        };
        if shown.zoom != 1.0 {
            web.set_zoom(shown.zoom);
        }
        let loaded = match &shown.page {
            Some(page) if generated => {
                web.load_html(page, &root, false);
                true
            }
            None if generated => false,
            _ => {
                web.load_file(&shown.path, &root);
                true
            }
        };
        self.views.insert(id, View { web, window: wid, shown_at: Instant::now(), loaded });
        true
    }

    /// A key while pane `id`, focused, shows its preview.
    pub(super) fn preview_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, event: &KeyEvent, mods: ModifiersState) {
        let action = if mods.super_key() { cmd_action(event, mods) } else { None };
        fn view(app: &App, id: u64) -> Option<&webview::WebView> {
            app.views.get(&id).map(|v| &v.web)
        }
        match previewing::key_use(&event.logical_key, mods, action) {
            previewing::KeyUse::Scroll(how) => {
                if let Some(web) = view(self, id) {
                    web.scroll(how);
                }
            }
            previewing::KeyUse::Copy => {
                if let Some(web) = view(self, id) {
                    web.copy();
                }
            }
            previewing::KeyUse::SelectAll => {
                if let Some(web) = view(self, id) {
                    web.select_all();
                }
            }
            previewing::KeyUse::Zoom(dir) => {
                let Some(shown) = self.panes.get_mut(&id).and_then(|p| p.preview.as_mut()) else {
                    return;
                };
                shown.zoom = previewing::zoom_step(shown.zoom, dir);
                let zoom = shown.zoom;
                if let Some(web) = view(self, id) {
                    web.set_zoom(zoom);
                }
            }
            previewing::KeyUse::Reload => self.render_preview(id),
            // An image has no source to go back to.
            previewing::KeyUse::Leave => self.toggle_preview(id),
            previewing::KeyUse::Run(action) => self.run(event_loop, wid, action),
            previewing::KeyUse::Swallow => {}
        }
    }

    /// What happened in the web views.
    pub(super) fn preview_events(&mut self) {
        for event in webview::take_events() {
            match event {
                webview::Event::Clicked(id) => {
                    if let Some(wid) = self.panes.get(&id).map(|p| p.window) {
                        self.give_keys_to_pane(wid);
                        self.focus_pane(wid, id);
                        self.sync_ime(wid);
                        self.redraw(wid);
                    }
                }
                webview::Event::OpenLink(url) => open_link(&url),
                webview::Event::OpenFile(path) => {
                    let Some(wid) = self.front_window() else {
                        continue;
                    };
                    if self.select_open_file(wid, &path) {
                        continue;
                    }
                    let (root, file) = (path.parent().map(Path::to_path_buf), path.to_str());
                    if let Some(file) = file
                        && let Err(err) = self.open_file(wid, root, file, None, false)
                    {
                        eprintln!("nyx: cannot open {}: {err}", path.display());
                    }
                }
                webview::Event::Settled => {
                    if webview::failed() {
                        let ids: Vec<u64> = self.panes.iter().filter(|(_, p)| p.preview.is_some()).map(|(&id, _)| id).collect();
                        for id in ids {
                            self.stop_preview(id);
                        }
                    }
                    for win in self.windows.values() {
                        win.window.request_redraw();
                    }
                }
            }
        }
    }

    /// Looks at the files of the previews on screen in a focused window,
    /// once a second, and shows them again when they changed. When the
    /// next look is due; `None` while no preview is on screen, so nothing
    /// wakes NyX then.
    pub(super) fn preview_look(&mut self, now: Instant) -> Option<Instant> {
        let shown: Vec<u64> = self
            .views
            .iter()
            .filter(|(_, v)| v.web.visible() && self.windows.get(&v.window).is_some_and(|w| w.focused))
            .map(|(&id, _)| id)
            .collect();
        let Some(at) = previewing::next_look(!shown.is_empty(), self.preview_looked, now) else {
            self.preview_looked = None;
            return None;
        };
        if at > now {
            self.preview_looked.get_or_insert(now);
            return Some(at);
        }
        self.preview_looked = Some(now);
        for id in shown {
            let changed = self
                .panes
                .get(&id)
                .and_then(|p| p.preview.as_ref())
                .is_some_and(|s| previewing::Stamp::of(&s.path) != s.stamp);
            if changed {
                self.render_preview(id);
            }
        }
        Some(now + previewing::LOOK)
    }
}
