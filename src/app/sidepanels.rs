use super::*;

/// The sidebar (⌘B).
impl App {
    /// ⇧⌘G or the title bar's chip: show the Git panel with the keys, or
    /// hide it.
    pub(super) fn toggle_git(&mut self, wid: WindowId) {
        let focus = self.focused_pane(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.git.toggle();
        if win.git.open {
            win.sidebar.focused = false;
            self.drop_menus(wid);
            self.end_composition(wid, focus);
            self.sync_sidebar(wid);
        }
        self.relayout(wid);
        self.mark_session();
        self.update_ime_area(wid);
        self.redraw(wid);
    }

    /// ⇧⌘\: the panel over the whole width, or back; it opens first when
    /// it was hidden.
    pub(super) fn expand_git(&mut self, wid: WindowId) {
        let hidden = self.windows.get(&wid).is_some_and(|w| !w.git.open);
        if hidden {
            self.toggle_git(wid);
        }
        if let Some(win) = self.windows.get_mut(&wid) {
            win.git.expand(hidden);
        }
        // Over the whole window, it has the keys: the panes it hides do not.
        if self.windows.get(&wid).is_some_and(|w| w.git.expanded) {
            self.git_takes_keys(wid);
        }
        self.mark_session();
        self.update_ime_area(wid);
        self.redraw(wid);
    }

    /// The keys leave the Git panel for the panes, or for the sidebar
    /// (`overlay_too` false: a panel over the panes leaves it in sight):
    /// the panel stops hiding what gets them. Expanded, it narrows; over
    /// the panes of a narrow window, it closes; docked, it stays. Every way
    /// the keys go from the panel to the panes comes through here: Esc,
    /// a ⌘ key the editor or a search takes, another pane focused, a click
    /// elsewhere, a pane that must answer.
    pub(super) fn git_lets_go(&mut self, wid: WindowId, overlay_too: bool) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let (closed, narrowed) = win.git.let_go(overlay_too);
        if closed || narrowed {
            self.relayout(wid);
            self.mark_session();
            self.update_ime_area(wid);
            self.redraw(wid);
        }
    }

    /// The panel gets the keys: the sidebar lets go of them, and what was
    /// being composed in the pane goes.
    pub(super) fn git_takes_keys(&mut self, wid: WindowId) {
        if self.windows.get(&wid).is_some_and(|w| w.git.keys()) {
            return;
        }
        let focus = self.focused_pane(wid);
        self.drop_menus(wid);
        self.end_composition(wid, focus);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.sidebar.focused = false;
            win.git.focused = true;
        }
    }

    /// A key while the Git panel has them: the panel's, else a ⌘ shortcut
    /// of the app. Nothing reaches the panes.
    pub(super) fn git_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let mods = win.mods;
        let key = git_key_of(event, mods);
        let m = sidebar_menu::Mods { cmd: mods.super_key(), shift: mods.shift_key(), alt: mods.alt_key(), ctrl: mods.control_key() };
        // Held down, only moving and typing repeat (see `Panel::held`).
        let out = if event.repeat { win.git.held(&key, m) } else { win.git.key(&key, m) };
        self.git_outcome(event_loop, wid, out, Some(event));
    }

    /// Do what the panel asked after a key or a click.
    pub(super) fn git_outcome(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, out: gitpanel::Outcome, event: Option<&KeyEvent>) {
        use gitpanel::Outcome;
        match out {
            Outcome::Handled => {}
            Outcome::Unhandled => {
                let mods = self.windows.get(&wid).map_or_else(ModifiersState::empty, |w| w.mods);
                // ⌘S, ⌘W, ⌘F and ⌘G the panel does not take are the
                // editor's, in the focused pane, as from the sidebar: the
                // keys go back to it. Not ⇧⌘G, which hides the panel that
                // has the keys rather than being the editor's previous
                // match. Other editing keys have no pane to act on while
                // the panel has the keys.
                if let Some(event) = event.filter(|e| mods.super_key() && cmd_action(e, mods) != Some(Action::ToggleGit))
                    && let Some(bytes) = self.editor_takes(wid, event)
                {
                    self.git_lets_go(wid, true);
                    self.send_to_editor(wid, bytes);
                } else if let Some(event) = event.filter(|_| mods.super_key())
                    // ⌥⌘P is the panel's, also where it does nothing.
                    && let Some(action) = cmd_action(event, mods).filter(|&a| !sidebar_ignores(a) && a != Action::Print)
                {
                    self.run(event_loop, wid, action);
                }
            }
            Outcome::ToPanes => self.git_lets_go(wid, true),
            Outcome::Paste => {
                let text = self.clipboard_text();
                if let Some(win) = self.windows.get_mut(&wid) {
                    win.git.paste(&text);
                }
            }
            // Only an https page on the repository's GitHub host; anything
            // else is not opened (see `Panel::may_open`).
            Outcome::OpenUrl(url) => {
                if self.windows.get(&wid).is_some_and(|w| w.git.may_open(&url)) {
                    open_link(&url);
                } else {
                    eprintln!("nyx: git panel: not opening {url:?}: not an https page on the repository's GitHub host");
                }
            }
            Outcome::Copy(text) => self.set_clipboard(text),
            Outcome::Review(ask) => self.review_ask(wid, ask),
            // As the history palette puts a command at the prompt: pasted,
            // not run, in the pane that gets the keys back, when that is a
            // shell at its prompt. Anywhere else (an editor, a preview, a
            // program running: vim would take the letters as commands, a
            // REPL as input) it is put on the clipboard, and the panel,
            // which keeps the keys, says so.
            Outcome::TypeAtPrompt(text) => {
                let at_prompt = self.focused(wid).is_some_and(|p| {
                    let shell = !p.ended && p.editor.is_none() && p.preview.is_none() && p.web.is_none() && !input::editor_mode(p.mode());
                    shell && self.running([p.id]).is_empty()
                });
                if at_prompt {
                    self.give_keys_to_pane(wid);
                    self.paste(wid, &text);
                } else {
                    self.set_clipboard(text.clone());
                    if let Some(win) = self.windows.get_mut(&wid) {
                        win.git.focused = true;
                        win.git.notify(&format!("Copied: {text}"), "Paste it at a shell prompt: the focused pane is not at one.");
                    }
                }
            }
        }
        self.update_ime_area(wid);
        self.redraw(wid);
    }

    /// A left press on the Git panel: it gets the keys, and the control
    /// under the pointer does its part.
    pub(super) fn git_click(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, hit: Hit) {
        self.git_takes_keys(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.git.set_shift(win.mods.shift_key());
        let out = win.git.press(hit, Instant::now());
        self.git_outcome(event_loop, wid, out, None);
    }

    pub(super) fn sync_sidebar(&mut self, wid: WindowId) {
        let pane = self.focused(wid);
        let cwd = pane.and_then(|p| p.cwd.clone().or_else(|| p.git.cwd.clone()));
        let files = pane.and_then(|p| p.git.files.clone());
        let git_cwd = pane.and_then(|p| p.git.cwd.clone());
        // The branch read for the directory the pane is in now: just after
        // a `cd` it is still the last directory's, which the Git panel
        // would show for the new repository until the next read.
        let branch = pane.and_then(|p| p.git.branch.clone().filter(|_| p.git.cwd.is_none() || p.git.cwd == cwd));
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if win.sidebar_px() > 0.0 {
            win.sidebar.follow(cwd.as_deref());
            win.sidebar.set_git(files.as_ref(), git_cwd.as_deref());
        }
        // The Git panel follows the same pane, to its repository. A hidden one
        // stays as it is, and only learns which reviews the title bar tells of.
        if win.git.open {
            win.git.follow(cwd.as_deref(), branch.as_deref());
        } else if !self.reviews.is_empty() {
            win.git.come_near(cwd.as_deref());
        }
        // Another root is shown: the field named an entry of the last one.
        if win.sidebar.field_lost() && drop_field(win) {
            win.window.request_redraw();
        }
    }

    pub(super) fn toggle_sidebar(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // Open but hidden in a narrow window counts as closed.
        win.sidebar.open = win.sidebar_px() == 0.0;
        if !win.sidebar.open {
            win.sidebar.focused = false;
            win.sidebar.menu = None;
            drop_field(win);
        }
        if win.sidebar.open && win.sidebar_px() == 0.0 {
            // Too narrow for it: make the window room.
            let s = win.scale();
            let need = (sidebar::MIN_WIDTH + sidebar::MIN_PANES) * s + win.git_px();
            let size = win.window.inner_size();
            let _ = win.window.request_inner_size(PhysicalSize::new((need.ceil() as u32).max(size.width), size.height));
        }
        self.relayout(wid);
        self.mark_session();
        self.redraw(wid);
    }

    /// ⌘⇧E: the keys go to the sidebar (shown if it was not), or back to
    /// the pane.
    pub(super) fn focus_sidebar(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        if win.sidebar_keys() {
            let win = self.windows.get_mut(&wid).unwrap();
            win.sidebar.focused = false;
            win.window.request_redraw();
            return;
        }
        if win.sidebar_px() == 0.0 {
            self.toggle_sidebar(wid);
        }
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        self.sync_sidebar(wid);
        // An expanded panel would hide the sidebar; one over the panes
        // leaves it in sight.
        self.git_lets_go(wid, false);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let rows = ui::sidebar_rows(win.size.height as f32, win.scale());
        win.sidebar.focused = true;
        if let Some(tree) = win.sidebar.tree_mut()
            && tree.selected().is_none()
        {
            tree.step(1, rows);
        }
        win.window.request_redraw();
    }

    /// Keys while the sidebar has them: arrows move, → and ← open and
    /// close directories, Enter opens, letters jump to a name, Esc gives
    /// the keys back. ⌘ shortcuts run as usual, but for the editing ones
    /// (⌘V, ⌘A, ⌘C, ⌘X, ⌘Z), which do nothing here rather than reach the
    /// pane behind.
    pub(super) fn sidebar_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let mods = win.mods;
        if win.sidebar.note.take().is_some() {
            win.window.request_redraw();
        }
        // The menu's shortcuts, on the selected row (see `sidebar_menu::without_menu`).
        if let Some(item) = menu_shortcut(event, mods)
            && let Some(tree) = win.sidebar.tree()
            && let Some(row) = tree.selected().and_then(|i| tree.rows().get(i))
            && sidebar_menu::without_menu(item, row.dir)
        {
            let kind = if row.dir { sidebar_menu::Kind::Folder } else { sidebar_menu::Kind::File };
            let target = sidebar_menu::Target { root: tree.root.clone(), rel: row.path.clone(), kind, lossy: row.lossy };
            if !event.repeat {
                self.run_menu_item(wid, target, item);
            }
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if mods.super_key() {
            if let Some(bytes) = self.editor_takes(wid, event) {
                if let Some(win) = self.windows.get_mut(&wid) {
                    win.sidebar.focused = false;
                }
                self.send_to_editor(wid, bytes);
            } else if let Some(action) = cmd_action(event, mods)
                && !sidebar_ignores(action)
            {
                self.run(event_loop, wid, action);
            }
            return;
        }
        let rows = ui::sidebar_rows(win.size.height as f32, win.scale());
        let Some(tree) = win.sidebar.tree_mut() else {
            if event.logical_key == Key::Named(NamedKey::Escape) {
                win.sidebar.focused = false;
                win.window.request_redraw();
            }
            return;
        };
        let page = rows.max(1) as isize;
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => win.sidebar.focused = false,
            Key::Named(NamedKey::ArrowUp) => tree.step(-1, rows),
            Key::Named(NamedKey::ArrowDown) => tree.step(1, rows),
            Key::Named(NamedKey::PageUp) => tree.step(-page, rows),
            Key::Named(NamedKey::PageDown) => tree.step(page, rows),
            Key::Named(NamedKey::Home) => tree.step(isize::MIN / 2, rows),
            Key::Named(NamedKey::End) => tree.step(isize::MAX / 2, rows),
            Key::Named(NamedKey::ArrowRight) => {
                tree.right(rows);
                win.sidebar.load();
            }
            Key::Named(NamedKey::ArrowLeft) => tree.left(rows),
            Key::Named(NamedKey::Enter) => {
                if let Some(row) = tree.selected() {
                    self.sidebar_open(wid, row);
                }
                return;
            }
            _ => match event.text.as_deref() {
                Some(text) if !mods.control_key() && !text.chars().any(char::is_control) => {
                    tree.type_ahead(text, Instant::now(), rows);
                }
                _ => return,
            },
        }
        win.window.request_redraw();
    }

    /// A click on row `row`: selects it, and opens or closes a directory
    /// (⌘-click: a shell in it) or opens a file.
    pub(super) fn sidebar_click(&mut self, wid: WindowId, row: usize) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let shell = win.mods.super_key();
        let Some(tree) = win.sidebar.tree_mut() else {
            return;
        };
        tree.select(row);
        if shell && tree.rows().get(row).is_some_and(|r| r.dir) {
            self.sidebar_shell(wid, row);
            return;
        }
        if tree.rows().get(row).is_some_and(|r| r.dir) {
            win.sidebar.focused = true;
        }
        self.sidebar_open(wid, row);
    }

    /// Open row `row`: a directory opens or closes; a file opens in the
    /// editor in a new tab, or its tab is selected when an editor of NyX's
    /// has it open already.
    fn sidebar_open(&mut self, wid: WindowId, row: usize) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(tree) = win.sidebar.tree_mut() else {
            return;
        };
        let Some(r) = tree.rows().get(row) else {
            return;
        };
        if r.dir {
            tree.toggle(row);
            win.sidebar.load();
            win.window.request_redraw();
            return;
        }
        let (root, rel) = (tree.root.clone(), r.path.clone());
        if r.lossy {
            let name = r.name.clone();
            win.sidebar.note = Some((sidebar_menu::not_utf8(&name), Instant::now() + sidebar::NOTE));
            win.window.request_redraw();
            return;
        }
        self.open_tree_file(wid, root, &rel);
    }

    /// Open file `rel` of the tree at `root` in the editor in a new tab,
    /// or select the tab whose editor has it open already.
    pub(super) fn open_tree_file(&mut self, wid: WindowId, root: PathBuf, rel: &Path) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let path = root.join(rel);
        win.sidebar.focused = false;
        win.window.request_redraw();
        if self.select_open_file(wid, &path) {
            return;
        }
        let Some(rel) = rel.to_str() else {
            return;
        };
        if let Err(err) = self.open_file(wid, Some(root), rel, None, false) {
            eprintln!("nyx: cannot open {rel}: {err}");
        }
    }

    /// When an editor in a tab of window `wid` has `path` open, select that
    /// tab and focus its pane; true if one does.
    pub(super) fn select_open_file(&mut self, wid: WindowId, path: &Path) -> bool {
        let Some(win) = self.windows.get(&wid) else {
            return false;
        };
        let open = win.tabs.iter().enumerate().find_map(|(index, tab)| {
            let has = |id: &u64| self.panes.get(id).and_then(Pane::editor_file).is_some_and(|f| same_file(f, path));
            tab.tree.ids().into_iter().find(has).map(|id| (index, id))
        });
        let Some((index, id)) = open else {
            return false;
        };
        self.select_tab(wid, index);
        self.focus_pane(wid, id);
        true
    }

    /// A new tab with a shell in the directory of row `row`.
    pub(super) fn sidebar_shell(&mut self, wid: WindowId, row: usize) {
        let dir = self
            .windows
            .get(&wid)
            .and_then(|w| w.sidebar.tree())
            .and_then(|t| t.rows().get(row).filter(|r| r.dir).map(|r| t.root.join(&r.path)));
        if let Some(dir) = dir {
            if let Some(win) = self.windows.get_mut(&wid) {
                win.sidebar.focused = false;
            }
            if let Err(err) = self.add_tab(wid, Some(dir)) {
                eprintln!("nyx: cannot open tab: {err}");
            }
        }
    }
}
