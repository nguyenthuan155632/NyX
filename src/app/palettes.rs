use super::*;

/// The file finder (⌘P).
impl App {
    /// Open the finder in `mode` on the focused pane's directory (home
    /// when it has none), or close it.
    pub(super) fn toggle_finder(&mut self, wid: WindowId, mode: finder::Mode) {
        if self.windows.get(&wid).is_some_and(|w| w.finder.is_some()) {
            self.close_finder(wid);
            return;
        }
        // One field over the panes at a time.
        self.close_history(wid);
        self.close_lists(wid);
        self.drop_menus(wid);
        // Composing goes to the pane or the finder, not across.
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        let root = focus
            .and_then(|id| self.pane_cwd(id))
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("/"));
        let cached = self.finder_cache.as_ref().filter(|(r, ..)| *r == root).map(|(_, index, capped)| (index.clone(), *capped));
        let proxy = self.proxy.clone();
        let files = self.recent.get_or_insert_with(recent::load).files(&root);
        let mut finder = finder::Finder::with_recent(root, cached, &files, move || {
            let _ = proxy.send_event(UserEvent::Finder(wid));
        });
        finder.set_mode(mode);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.finder = Some(finder);
            win.glass_open = false;
            win.window.request_redraw();
        }
    }

    pub(super) fn close_finder(&mut self, wid: WindowId) {
        self.end_composition(wid, None);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.finder = None;
            win.window.request_redraw();
        }
    }

    /// The finder's scan found files, or finished.
    pub(super) fn finder_found(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let rows = ui::finder_rows(win.size.height as f32, win.scale());
        let Some(finder) = win.finder.as_mut() else {
            return;
        };
        let rev = finder.rev;
        let listed = finder.poll();
        // The list changed under the selection: keep it in view.
        finder.reveal(rows);
        if let Some((listing, capped)) = listed {
            self.finder_cache = Some((finder.root.clone(), listing, capped));
            // Recent files the listing no longer has are gone.
            let gone = finder.gone_recent();
            if let Some(recent) = self.recent.as_mut()
                && recent.forget(&finder.root, &gone)
            {
                recent::store(recent);
            }
        }
        if finder.rev != rev {
            self.redraw(wid);
        }
    }

    /// Open the path of the ⌘-click waiting in `link_wait`, once whether it
    /// exists is known; a click whose answer is slow to come opens nothing.
    pub(super) fn open_waiting_link(&mut self, wid: WindowId) {
        let Some(wait) = self.link_wait.take() else {
            return;
        };
        if wait.at.elapsed() > LINK_WAIT {
            return;
        }
        let Some(pane) = self.panes.get_mut(&wait.pane) else {
            return;
        };
        let found = {
            let term = &pane.term.lock().term;
            // The row clicked, wherever output since has moved it; gone
            // from the scrollback, nothing is opened.
            if wait.abs < term.abs_line(-(term.history_len() as i32)) {
                return;
            }
            let point = Point::new(term.line_of_abs(wait.abs), wait.col);
            path_dir(&mut pane.blocks, &pane.pty, &pane.git, term, point)
                .and_then(|cwd| Some((paths::link_at(&mut self.paths, term, point, cwd.as_deref())?.0, cwd)))
        };
        match found {
            Some((target, cwd)) => {
                pane.link_opened = Some((Instant::now(), (wait.abs, wait.col)));
                self.open_path(wid, cwd, target);
            }
            None => self.link_wait = Some(wait),
        }
    }

    /// Open a path ⌘-clicked in a pane (whose directory is `cwd`) in a new
    /// tab of window `wid`: a file in the editor, at its line and column,
    /// a directory in a shell there.
    fn open_path(&mut self, wid: WindowId, cwd: Option<PathBuf>, target: paths::Target) {
        // Open already: its tab is selected (the editor stays where it is).
        if !target.dir && target.path.is_absolute() && self.select_open_file(wid, &target.path) {
            return;
        }
        let opened = if target.dir {
            self.add_tab(wid, Some(target.path.clone()))
        } else {
            let Some(file) = target.path.to_str() else {
                return;
            };
            let root = cwd.or_else(|| target.path.parent().map(Path::to_path_buf));
            self.open_file(wid, root, file, target.line.map(|line| (line, target.col)), false)
        };
        if let Err(err) = opened {
            eprintln!("nyx: cannot open {}: {err}", target.path.display());
        }
    }

    /// Open result `row` of the finder in a new tab, in the editor: at the
    /// line of the match in text mode. It becomes the most recent file.
    pub(super) fn open_found(&mut self, wid: WindowId, row: usize) {
        let Some(finder) = self.windows.get(&wid).and_then(|w| w.finder.as_ref()) else {
            return;
        };
        let Some((path, at)) = finder.target(row) else {
            return;
        };
        let root = finder.root.clone();
        self.close_finder(wid);
        // Keys go to the file opened, as when the sidebar opens one.
        if let Some(win) = self.windows.get_mut(&wid) {
            win.sidebar.focused = false;
        }
        let recent = self.recent.get_or_insert_with(recent::load);
        recent.add(&root, &path);
        recent::store(recent);
        // Open already: its tab is selected (the editor stays where it is).
        if self.select_open_file(wid, &root.join(&path)) {
            return;
        }
        let at = at.map(|(line, col)| (line, Some(col)));
        if let Err(err) = self.open_file(wid, Some(root), &path, at, false) {
            eprintln!("nyx: cannot open {path}: {err}");
        }
    }
}

/// The command history palette (⌘⇧H).
impl App {
    /// Open the shell's command history over the panes, or close it. The
    /// finder closes: one field over the panes at a time.
    pub(super) fn toggle_history(&mut self, wid: WindowId) {
        if self.windows.get(&wid).is_some_and(|w| w.history.is_some()) {
            self.close_history(wid);
            return;
        }
        if self.windows.get(&wid).is_some_and(|w| w.finder.is_some()) {
            self.close_finder(wid);
        }
        self.close_lists(wid);
        self.drop_menus(wid);
        // Composing goes to the pane or the palette, not across.
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        let configured = self
            .config
            .shell
            .as_ref()
            .and_then(config::Shell::command)
            .and_then(|c| c.get_program().map(std::ffi::OsStr::to_os_string));
        let env = history::Env::current(configured.as_deref());
        let proxy = self.proxy.clone();
        let history = history::History::open(&env, tilde, move || {
            let _ = proxy.send_event(UserEvent::History(wid));
        });
        if let Some(win) = self.windows.get_mut(&wid) {
            win.history = Some(history);
            win.glass_open = false;
            win.window.request_redraw();
        }
    }

    pub(super) fn close_history(&mut self, wid: WindowId) {
        if !self.windows.get(&wid).is_some_and(|w| w.history.is_some()) {
            return;
        }
        self.end_composition(wid, None);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.history = None;
            win.window.request_redraw();
        }
    }

    /// The history file was read.
    pub(super) fn history_read(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let rows = ui::finder_rows(win.size.height as f32, win.scale());
        let Some(history) = win.history.as_mut() else {
            return;
        };
        if history.poll() {
            history.reveal(rows);
            self.redraw(wid);
        }
    }

    /// Put command `row` of the history at the focused pane's prompt the
    /// way ⌘V pastes it, without running it: it can be edited first. A
    /// preview takes no paste, so nothing goes under one.
    pub(super) fn pick_history(&mut self, wid: WindowId, row: usize) {
        let Some(command) = self.windows.get(&wid).and_then(|w| w.history.as_ref()).and_then(|h| h.entry(row)).map(|e| e.command.clone()) else {
            return;
        };
        self.close_history(wid);
        // Keys go to the pane the command went to.
        if let Some(win) = self.windows.get_mut(&wid) {
            win.sidebar.focused = false;
        }
        if self.focused(wid).is_some_and(|p| p.preview.is_some()) {
            return;
        }
        self.paste(wid, &command);
    }

    /// Keys while the history is open: they edit the query and move
    /// through the commands; Return puts the selected one at the prompt.
    /// ⌘⇧H closes it; other ⌘ shortcuts but paste close it and run as
    /// usual.
    pub(super) fn history_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(mods) = self.windows.get(&wid).map(|w| w.mods) else {
            return;
        };
        if let Some(bytes) = self.editor_takes(wid, event) {
            self.close_history(wid);
            self.send_to_editor(wid, bytes);
            return;
        }
        let key = &event.logical_key;
        if mods.super_key() {
            // ⌘⌫ clears the query, as in the search field; the other
            // line-editing keys have nothing to edit here.
            if input::editing_key(key, mods).is_some() {
                if *key == Key::Named(NamedKey::Backspace)
                    && let Some(win) = self.windows.get_mut(&wid)
                    && let Some(history) = win.history.as_mut()
                {
                    history.clear();
                    win.window.request_redraw();
                }
                return;
            }
            match cmd_action(event, mods) {
                Some(Action::Paste) => {
                    let text = self.clipboard_text();
                    if let Some(win) = self.windows.get_mut(&wid)
                        && let Some(history) = win.history.as_mut()
                    {
                        // One line of it, as the finder takes.
                        history.push(tabs::first_line(&text));
                        win.window.request_redraw();
                    }
                }
                // Editing keys stay with the field, which has no selection.
                Some(Action::SelectAll | Action::Copy) => {}
                Some(Action::ToggleHistory) => self.close_history(wid),
                Some(action) => {
                    self.close_history(wid);
                    self.run(event_loop, wid, action);
                }
                None => {}
            }
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let rows = ui::finder_rows(win.size.height as f32, win.scale());
        let Some(history) = win.history.as_mut() else {
            return;
        };
        let ctrl = mods.control_key();
        match key {
            Key::Named(NamedKey::Escape) => {
                self.close_history(wid);
                return;
            }
            Key::Named(NamedKey::Enter) => {
                let row = history.selected;
                self.pick_history(wid, row);
                return;
            }
            Key::Named(NamedKey::PageUp) => history.page(-1, rows),
            Key::Named(NamedKey::PageDown) => history.page(1, rows),
            Key::Named(NamedKey::ArrowUp) => history.step(-1, rows),
            Key::Named(NamedKey::ArrowDown) => history.step(1, rows),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("p") => history.step(-1, rows),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("n") => history.step(1, rows),
            Key::Named(NamedKey::Backspace) if mods.alt_key() => history.pop_word(),
            Key::Named(NamedKey::Backspace) => history.pop(),
            _ => match &event.text {
                Some(text) if !ctrl => history.push(text),
                _ => return,
            },
        }
        win.window.request_redraw();
    }
}

/// What the history palette shows: the commands in view on one line each,
/// with the bytes matched and how long ago they ran.
pub(super) fn history_view(h: &history::History, rows: usize) -> ui::HistoryView {
    let text = h.text();
    let terms = history::terms(&text);
    let now = history::now();
    let offset = history::local_offset(now);
    let items = (h.scroll..h.len().min(h.scroll + rows))
        .filter_map(|row| h.entry(row))
        .map(|e| {
            let ranges = history::matched(&e.command, &terms).unwrap_or_default();
            let (command, hits) = history::one_line(&e.command, &ranges);
            let age = e.time.map(|t| history::age(now, t, offset)).unwrap_or_default();
            ui::HistoryItem { command, hits, age }
        })
        .collect();
    ui::HistoryView {
        query: text,
        source: h.source.clone(),
        items,
        first: h.scroll,
        selected: h.selected,
        matched: h.len(),
        total: h.total(),
        loading: h.loading(),
        note: h.note.clone(),
    }
}

/// What the finder shows: the rows in view, with the bytes matched.
pub(super) fn finder_view(f: &finder::Finder, rows: usize) -> ui::FinderView {
    let text = f.text();
    let query = finder::Query::new(&text);
    let index = f.index();
    let mut items: Vec<ui::FinderItem> = Vec::new();
    let mut lines = Vec::new();
    match f.mode {
        finder::Mode::Files => {
            items = f
                .top
                .iter()
                .skip(f.scroll)
                .take(rows)
                .map(|hit| {
                    let i = hit.index as usize;
                    let path = index.path(i);
                    let at = index.name_start(i);
                    let hits = finder::positions(&query, path, at);
                    let name = &path[at..];
                    let dir = path[..at].trim_end_matches('/');
                    ui::FinderItem {
                        name: name.into(),
                        name_hits: hits.iter().filter(|&&p| p >= at).map(|p| p - at).collect(),
                        dir: dir.into(),
                        dir_hits: hits.iter().copied().filter(|&p| p < dir.len()).collect(),
                        badge: file_badge(name),
                        recent: f.is_recent(path),
                    }
                })
                .collect();
        }
        finder::Mode::Text => {
            lines = f
                .lines()
                .iter()
                .skip(f.scroll)
                .take(rows)
                .map(|l| ui::FinderLine {
                    path: l.file.to_string(),
                    line: l.line,
                    hits: l.hits.iter().flat_map(|r| l.text[r.clone()].char_indices().map(move |(i, _)| r.start + i)).collect(),
                    text: l.text.clone(),
                })
                .collect();
        }
    }
    let o = f.options;
    ui::FinderView {
        query: text,
        root: tilde(&f.root),
        items,
        first: f.scroll,
        selected: f.selected,
        matched: f.matched(),
        total: f.total(),
        scanning: f.scanning(),
        capped: f.capped(),
        text: f.mode == finder::Mode::Text,
        options: [o.case, o.word, o.regex],
        lines,
        found: f.lines().len(),
        files: f.text_files(),
        searching: f.searching(),
        found_capped: f.text_capped(),
        error: f.text_error().map(str::to_string),
    }
}

/// Flips toggle `k` of the search in files: 0 match case, 1 whole word,
/// 2 regular expression.
pub(super) fn finder_option(o: &mut search::Options, k: u8) {
    match k {
        0 => o.case = !o.case,
        1 => o.word = !o.word,
        _ => o.regex = !o.regex,
    }
}

/// A file's extension for its badge, uppercase, at most four letters as
/// written (uppercasing can lengthen it: "ß" is "SS").
pub(crate) fn file_badge(name: &str) -> String {
    let ext = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext.to_uppercase(),
        _ => String::new(),
    };
    if (1..=4).contains(&ext.chars().count()) { ext } else { "·".into() }
}

/// `path` with the home directory written `~`.
pub(crate) fn tilde(path: &Path) -> String {
    match dirs::home_dir().and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}
