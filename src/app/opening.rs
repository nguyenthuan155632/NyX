use super::*;

/// Opening windows, tabs and panes, and closing them.
impl App {
    pub(super) fn open_window(&mut self, event_loop: &ActiveEventLoop, cwd: Option<PathBuf>) {
        if let Err(err) = self.try_open_window(event_loop, cwd) {
            eprintln!("nyx: cannot open window: {err}");
        }
        if self.windows.is_empty() {
            event_loop.exit();
        }
    }

    fn try_open_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        cwd: Option<PathBuf>,
    ) -> Result<(), Box<dyn Error>> {
        let Some(id) = self.create_window(event_loop, None)? else {
            return Ok(());
        };
        if let Err(err) = self.add_tab(id, cwd) {
            self.windows.remove(&id);
            return Err(err);
        }
        self.show_window(id);
        Ok(())
    }

    /// Open what `nyx DIR` asked for, and bring it to the front: a tab in
    /// the front window, or a new window when asked or when there is none.
    pub(super) fn open_request(&mut self, event_loop: &ActiveEventLoop, open: instance::Open) {
        if open.preview
            && let Some(file) = open.dir.clone()
        {
            return self.open_preview(event_loop, &file);
        }
        let front = self
            .windows
            .iter()
            .max_by_key(|(_, w)| w.recency())
            .map(|(&id, _)| id);
        let wid = match front {
            Some(wid) if open.tab => match self.add_tab(wid, open.dir) {
                Ok(()) => Some(wid),
                Err(err) => {
                    eprintln!("nyx: cannot open tab: {err}");
                    None
                }
            },
            _ => {
                let before: Vec<WindowId> = self.windows.keys().copied().collect();
                self.open_window(event_loop, open.dir);
                self.windows.keys().copied().find(|id| !before.contains(id))
            }
        };
        if let Some(win) = wid.and_then(|id| self.windows.get(&id)) {
            win.window.focus_window();
        }
        self.mark_session();
    }

    /// `nyx preview FILE`: the file in a new tab of the front window, as a
    /// preview. With no window open, one opens in the file's directory
    /// first.
    fn open_preview(&mut self, event_loop: &ActiveEventLoop, file: &Path) {
        let root = file.parent().map(Path::to_path_buf);
        if self.front_window().is_none() {
            self.open_window(event_loop, root.clone());
        }
        let Some(wid) = self.front_window() else {
            return;
        };
        if !self.select_open_file(wid, file) {
            let Some(text) = file.to_str() else {
                return;
            };
            if let Err(err) = self.open_file(wid, root, text, None, true) {
                eprintln!("nyx: cannot open {}: {err}", file.display());
            }
        }
        // Open in its source already: shown as a preview.
        if let Some(id) = self.focused_pane(wid)
            && self.panes.get(&id).and_then(Pane::editor_file).is_some_and(|f| same_file(f, file))
        {
            self.start_preview(id);
        }
        if let Some(win) = self.windows.get(&wid) {
            win.window.focus_window();
        }
        self.mark_session();
    }

    /// A hidden window without tabs. `place` is a restored position (if
    /// any) and size in points; otherwise the window fits the configured
    /// grid, as far as the screen has room. `None` before the GPU is ready.
    pub(super) fn create_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        place: Option<Placement>,
    ) -> Result<Option<WindowId>, Box<dyn Error>> {
        let Some(gpu) = self.gpu.as_mut() else {
            return Ok(None);
        };
        let cfg = &self.config;
        // Size the window in points for the configured grid: cell size at
        // scale 1, plus the chrome around the content area of a probe size.
        let points = CellMetrics::new(gpu, &cfg.font_family, self.font_size, 1.0);
        // The Git panel lays text out by columns of its mono font.
        let mono = {
            use scene::Measure as _;
            gpu.text_width("0000000000", scene::Font::Mono, 100.0) / 1000.0
        };
        // And its interface font by running text, so bodies wrap at their
        // real width.
        let ui_advance = {
            use scene::Measure as _;
            let sample = "The quick brown fox jumps over the lazy dog, then reads CHANGELOG.md (v2.4).";
            gpu.text_width(sample, scene::Font::Ui, 100.0) / (sample.chars().count() as f32 * 100.0)
        };
        // And each of its ASCII characters, so a line is measured as drawn.
        let ui_advances: Vec<f32> = {
            use scene::Measure as _;
            (0x20u8..=0x7E).map(|b| gpu.text_width(&char::from(b).to_string(), scene::Font::Ui, 100.0) / 100.0).collect()
        };
        let probe = ui::content_rect(1000.0, 1000.0, 1.0);
        let pad = 2.0 * cfg.padding;
        let width = cfg.cols as f32 * points.cell_w + pad + (1000.0 - probe.w);
        let height = cfg.rows as f32 * points.cell_h + pad + (1000.0 - probe.h);
        let room = room_for_window();
        let size: LogicalSize<f64> = match place {
            // It was fitted to the screens there are.
            Some(Placement { size, .. }) => size_within(size, None).into(),
            None => size_within((width.into(), height.into()), room).into(),
        };
        let mut attrs = Window::default_attributes()
            .with_title(TITLE)
            .with_theme(Some(winit::window::Theme::Dark))
            .with_transparent(true)
            .with_titlebar_transparent(true)
            .with_fullsize_content_view(true)
            .with_title_hidden(true)
            .with_inner_size(size)
            .with_min_inner_size(LogicalSize::new(MIN_WINDOW.0, MIN_WINDOW.1))
            // Shown once its first frame is drawn, so it never appears empty.
            .with_visible(false);
        if cfg.option_as_alt {
            attrs = attrs.with_option_as_alt(OptionAsAlt::Both);
        }
        if let Some(Placement {
            position: Some((x, y)),
            ..
        }) = place
        {
            attrs = attrs.with_position(LogicalPosition::new(x, y));
        }
        startup::mark_once("cell metrics (points) ready");
        let window = Arc::new(event_loop.create_window(attrs)?);
        startup::mark_once("window created");
        window.set_ime_allowed(true);
        set_blur_radius(&window, self.glass.blur);

        let metrics =
            CellMetrics::new(gpu, &cfg.font_family, self.font_size, window.scale_factor());
        startup::mark_once("cell metrics ready");
        // Cells at the real scale are not exactly the points-sized ones
        // scaled up (each is rounded to whole pixels), so the size chosen
        // above can be a few columns off the configured grid: fix it while
        // the window is still hidden.
        let scale = window.scale_factor() as f32;
        let (want_w, want_h) = window_px_for_grid(cfg, metrics, scale);
        let points = |px: u32| f64::from(px) / f64::from(scale);
        let (want_w, want_h) = size_within((points(want_w), points(want_h)), room);
        let [want_w, want_h] = [want_w, want_h].map(|side| (side * f64::from(scale)).round() as u32);
        let current = window.inner_size();
        if place.is_none() && (current.width, current.height) != (want_w, want_h) {
            let _ = window.request_inner_size(PhysicalSize::new(want_w, want_h));
        }
        let size = window.inner_size();
        let mut surface = Surface::new(gpu, window.clone());
        surface.resize(gpu, size.width, size.height);
        startup::mark_once("surface configured");
        let id = window.id();
        self.windows.insert(
            id,
            Win {
                surface,
                window,
                size,
                metrics,
                tabs: Vec::new(),
                active: 0,
                recent: groups::Recent::default(),
                tab_scroll: [0; groups::Kind::COUNT],
                reveal_active: true,
                tab_scroll_px: 0.0,
                rects: Vec::new(),
                chrome: None,
                title: TITLE.into(),
                mods: ModifiersState::empty(),
                cursor: PhysicalPosition::new(0.0, 0.0),
                cursor_in: false,
                focused: true,
                hover: Hit::None,
                icon: CursorIcon::Default,
                finder: None,
                history: None,
                glass_open: false,
                workers: Default::default(),
                phone: Default::default(),
                came_from: None,
                find: None,
                pilot: None,
                pilot_apart: None,
                popup: None,
                tips: Default::default(),
                git: {
                    let proxy = self.proxy.clone();
                    let mut git = gitpanel::Panel::new(move || {
                        let _ = proxy.send_event(UserEvent::GitPanel(id));
                    });
                    git.set_mono(mono);
                    git.set_ui_advance(ui_advance);
                    git.set_ui_advances(ui_advances.clone());
                    git.show_reviews(&self.reviews.reviews(), None);
                    gitpanel::Watched::new(git)
                },
                sidebar: sidebar::Sidebar::new({
                    let proxy = self.proxy.clone();
                    move || {
                        let _ = proxy.send_event(UserEvent::Sidebar(id));
                    }
                }),
                drag: None,
                captured: Capture::default(),
                windowed_frame: None,
                last_title_click: None,
                last_tab_click: None,
                frame_ms: 0.0,
                frame_shown: 0.0,
                frame_shown_at: Instant::now(),
                frames: (0, 0),
                sync_redraw: None,
                missed: 0,
                focused_at: Instant::now(),
                occluded: false,
            },
        );
        Ok(Some(id))
    }

    pub(super) fn show_window(&mut self, id: WindowId) {
        // Draw now rather than at the first redraw event, which would come a
        // display cycle after the window is shown.
        self.draw(id);
        if let Some(win) = self.windows.get(&id) {
            win.window.set_visible(true);
            startup::mark_once("window shown");
        }
    }

    pub(super) fn add_tab(&mut self, wid: WindowId, cwd: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
        self.add_tab_running(wid, cwd, None)
    }

    /// A tab in `cwd` that runs the editor on `edit` (a path relative to
    /// `cwd`) when given, else the shell. The editor is NyX's own unless
    /// `[finder] editor` names another (see `startup::edit_command`).
    fn add_tab_running(&mut self, wid: WindowId, cwd: Option<PathBuf>, edit: Option<&str>) -> Result<(), Box<dyn Error>> {
        let edit = edit.map(|file| (file, startup::editor(&self.config)));
        self.add_tab_at(wid, cwd, edit, None)
    }

    /// A tab in `root` for the file `file` (relative to `root`, or
    /// absolute), opened from the finder, the sidebar, a ⌘-click or `nyx
    /// preview`: an image shows as a preview (`nyx view` under it); another
    /// file goes to the editor, at its line when given, and shows as a
    /// preview when it can be and `preview` (or `[preview] open`) says so,
    /// unless a line was asked for.
    pub(super) fn open_file(
        &mut self,
        wid: WindowId,
        root: Option<PathBuf>,
        file: &str,
        at: Option<(usize, Option<usize>)>,
        preview: bool,
    ) -> Result<(), Box<dyn Error>> {
        let kind = preview::Kind::of(Path::new(file));
        let editor = if kind == Some(preview::Kind::Image) { startup::Editor::View } else { startup::editor(&self.config) };
        let show = kind == Some(preview::Kind::Image)
            || kind.is_some() && at.is_none() && (preview || self.config.preview.open == config::PreviewOpen::Preview);
        self.add_tab_at(wid, root, Some((file, editor)), at.map(startup::At::from))?;
        if show && let Some(id) = self.focused_pane(wid) {
            self.start_preview(id);
        }
        Ok(())
    }

    /// `add_tab_running`, the editor given and starting at a line (and
    /// column).
    pub(super) fn add_tab_at(
        &mut self,
        wid: WindowId,
        cwd: Option<PathBuf>,
        edit: Option<(&str, startup::Editor)>,
        at: Option<startup::At>,
    ) -> Result<(), Box<dyn Error>> {
        let before = self.focused_pane(wid);
        let Some(win) = self.windows.get(&wid) else {
            return Ok(());
        };
        let rect = win.content().inset(self.config.padding * win.scale());
        // The early shell only fits a tab for the directory it started in
        // (a `nyx DIR` that arrived during startup wants another one).
        let early = if edit.is_none() { self.prespawned.take() } else { None };
        let early = early.filter(|_| self.prespawned_cwd == cwd);
        let pane = match early {
            Some(mut pane) => {
                pane.window = wid;
                pane.rect = rect;
                pane.force_resize(grid_of(win.metrics, rect), win.metrics);
                pane
            }
            None => {
                let id = self.pane_ids.fresh();
                self.spawn_pane_at(wid, id, win.metrics, rect, cwd, edit, at)?
            }
        };
        self.put_tab(wid, pane, before);
        Ok(())
    }

    /// Puts `pane` into window `wid` as a tab, in front. `before` had the keys.
    pub(super) fn put_tab(&mut self, wid: WindowId, pane: Pane, before: Option<u64>) {
        let id = pane.id;
        self.panes.insert(id, pane);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.tabs.push(Tab::new(Tree::new(id), id));
        win.active = win.tabs.len() - 1;
        // A session goes after the other sessions, a file at the end.
        self.regroup(wid);
        self.after_focus(wid, before);
    }

    pub(super) fn split(&mut self, wid: WindowId, split: Split) {
        let Some(focus) = self.focused_pane(wid) else {
            return;
        };
        let cwd = self.pane_cwd(focus);
        let fresh = self.pane_ids.fresh();
        let id = fresh.get();
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let (content, pad) = (win.content(), self.config.padding * win.scale());
        let metrics = win.metrics;
        let tab = &mut win.tabs[win.active];
        tab.tree.split(focus, id, split);
        let Some(&(_, rect)) = tab
            .tree
            .layout_without(content, PANE_GAP, &tab.hidden())
            .iter()
            .find(|(p, _)| *p == id)
        else {
            return;
        };
        match self.spawn_pane(wid, fresh, metrics, rect.inset(pad), cwd, None) {
            Ok(pane) => {
                self.panes.insert(id, pane);
                if let Some(win) = self.windows.get_mut(&wid) {
                    win.tabs[win.active].focus = id;
                }
                self.after_focus(wid, Some(focus));
            }
            Err(err) => {
                eprintln!("nyx: cannot open pane: {err}");
                if let Some(win) = self.windows.get_mut(&wid) {
                    win.tabs[win.active].tree.remove(id);
                }
            }
        }
    }

    /// Pane `id`, running a shell in `cwd`, or, with `edit` (a path
    /// relative to `cwd`), the editor on that file: NyX's own `nyx edit`
    /// unless `[finder] editor` names another.
    pub(super) fn spawn_pane(
        &self,
        window: WindowId,
        id: PaneId,
        metrics: CellMetrics,
        rect: Rect,
        cwd: Option<PathBuf>,
        edit: Option<&str>,
    ) -> Result<Pane, Box<dyn Error>> {
        let edit = edit.map(|file| (file, startup::editor(&self.config)));
        self.spawn_pane_at(window, id, metrics, rect, cwd, edit, None)
    }

    /// `spawn_pane`, the editor given and starting at a line (and column).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn spawn_pane_at(
        &self,
        window: WindowId,
        id: PaneId,
        metrics: CellMetrics,
        rect: Rect,
        cwd: Option<PathBuf>,
        edit: Option<(&str, startup::Editor)>,
        at: Option<startup::At>,
    ) -> Result<Pane, Box<dyn Error>> {
        let grid = grid_of(metrics, rect);
        let editor = edit.filter(|_| cwd.is_some()).map(|(_, editor)| editor);
        let edit = edit.map(|(file, _)| file);
        let cwd_for_title = cwd.clone();
        let command = match (edit, &cwd, editor) {
            (Some(file), Some(root), Some(startup::Editor::View)) => {
                startup::view_command(&self.config, root.clone(), file, &self.reach, id.get())
            }
            (Some(file), Some(root), Some(editor)) => {
                startup::edit_command(&self.config, editor, root.clone(), file, at, &self.reach, id.get())
            }
            _ => startup::command(&self.config, cwd, &self.reach, id.get()),
        };
        let size = window_size(grid, metrics);
        let mut pane = match Pty::spawn(&command, size, nyx_pty::Options::default()) {
            Ok(pty) => self.start_pane(window, id, grid, rect, pty)?,
            Err(err) => {
                // Keep a pane to say so, held open by a program that waits.
                let what = match editor {
                    Some(startup::Editor::View) => "preview",
                    Some(_) => "editor",
                    None => "shell",
                };
                eprintln!("nyx: cannot start {what}: {err}");
                let mut hold = nyx_pty::Command::new("/bin/sleep");
                hold.arg("2147483647");
                let pty = Pty::spawn(&hold, size, nyx_pty::Options::default()).map_err(|_| err.to_string())?;
                let mut pane = self.start_pane(window, id, grid, rect, pty)?;
                let hint = match editor {
                    Some(startup::Editor::External) => "\nCheck `editor` under [finder] in ~/.config/nyx/config.toml.",
                    Some(startup::Editor::Builtin | startup::Editor::View) => {
                        "\nNyX's own program was not found where it was started from; restart NyX."
                    }
                    None if self.config.shell.is_some() => "\nCheck `shell` in ~/.config/nyx/config.toml.",
                    None => "",
                };
                end_pane(&mut pane, &format!("nyx: cannot start the {what}: {err}{hint}"));
                pane
            }
        };
        pane.started = Instant::now();
        pane.editor = editor;
        pane.file = edit.filter(|_| editor.is_some()).and_then(|f| {
            Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned())
        });
        pane.path = edit.filter(|_| editor.is_some()).zip(cwd_for_title.as_ref()).map(|(f, root)| root.join(f));
        pane.cwd = cwd_for_title;
        pane.term
            .lock()
            .set_cell_size(metrics.cell_w as u16, metrics.cell_h as u16);
        Ok(pane)
    }

    /// Terminal and PTY reader for a shell that is already running.
    pub(crate) fn start_pane(
        &self,
        window: WindowId,
        id: PaneId,
        grid: (usize, usize),
        rect: Rect,
        pty: Pty,
    ) -> Result<Pane, Box<dyn Error>> {
        let proxy = self.proxy.clone();
        Pane::start(id, pty, (window, grid, rect), (&self.config, &self.theme), move |event| {
            let _ = proxy.send_event(event);
        })
    }
}

impl Pane {
    /// Pane `id` on the running `pty`, at the place given; `send` takes to the
    /// app what happens in it. The one place that makes a pane.
    pub(crate) fn start(
        id: PaneId,
        pty: Pty,
        (window, grid, rect): (WindowId, (usize, usize), Rect),
        (config, theme): (&Config, &Theme),
        send: impl Fn(UserEvent) + Clone + Send + Sync + 'static,
    ) -> Result<Pane, Box<dyn Error>> {
        let first = id.is_first();
        let id = id.get();
        let vt = nyx_vt::Config {
            scrollback: config.scrollback,
            version_string: config.version_report(),
            ..Default::default()
        };
        let images = send.clone();
        let wake: nyx_images::Waker = Arc::new(move || images(UserEvent::Images(id)));
        let term = PaneTerm::new(
            grid.0,
            grid.1,
            vt,
            theme,
            (config.image_memory as usize) << 20,
            wake,
            pty.writer(),
        );
        let mut term = term;
        if first && !config.warnings.is_empty() {
            // Before the shell's first output, which waits until attached.
            term.term.advance(config_notice(&config.warnings).as_bytes());
        }
        let term = Arc::new(TermLock::new(term));
        pty.attach(term.clone(), move |event| send(UserEvent::Pty(id, event)))?;
        startup::mark_once("pty spawned");
        Ok(Pane {
            id,
            window,
            term,
            pty,
            title: None,
            title_by_job: false,
            cwd: None,
            editing: false,
            asking: false,
            grid,
            cell_px: (0, 0),
            rect,
            preedit: String::new(),
            last_click: None,
            selecting: false,
            mouse_buttons: Buttons::default(),
            last_report_cell: None,
            link_click: false,
            link_opened: None,
            blocks: paths::Blocks::default(),
            hover_link: None,
            scroll_px: 0.0,
            git: GitInfo::default(),
            git_requests: GitRequests::default(),
            commands: status::Commands::default(),
            segments: status::Segments::default(),
            started: Instant::now(),
            ended: false,
            editor: None,
            file: None,
            path: None,
            edit_file: None,
            edit_pos: None,
            edit_door: None,
            modified: false,
            own_editor: None,
            preview: None,
            web: None,
            kept: Default::default(),
        })
    }
}
