use super::*;

/// The item whose shortcut `event` is (see `sidebar_menu::shortcut`).
pub(super) fn menu_shortcut(event: &KeyEvent, mods: ModifiersState) -> Option<sidebar_menu::Item> {
    use sidebar_menu::Press;
    let m = sidebar_menu::Mods { cmd: mods.super_key(), shift: mods.shift_key(), alt: mods.alt_key(), ctrl: mods.control_key() };
    let key;
    let press = match &event.logical_key {
        Key::Named(NamedKey::Enter) => Press::Enter,
        Key::Named(NamedKey::F2) => Press::F2,
        Key::Named(NamedKey::Backspace) => Press::Backspace,
        Key::Named(_) => return None,
        _ if m.cmd => {
            key = input::shortcut_key(event, mods)?;
            Press::Char(&key)
        }
        _ => return None,
    };
    sidebar_menu::shortcut(press, m)
}

/// The sidebar's right-click menu, and the field that names a new or
/// renamed entry.
impl App {
    /// Close the menus and drop the field of window `wid`'s sidebar, as
    /// another field over the panes opens or another pane gets the focus:
    /// the sidebar's menu, and those of the title bar and of a page's address
    /// row, which would act on that other pane.
    pub(super) fn drop_menus(&mut self, wid: WindowId) {
        if self.windows.get(&wid).is_some_and(|w| w.sidebar.edit.is_some()) {
            self.cancel_field(wid);
        }
        if let Some(win) = self.windows.get_mut(&wid)
            && popup::close_all(&mut win.popup, &mut win.sidebar.menu)
        {
            win.window.request_redraw();
        }
    }

    /// The menu open says how things are now, not when it opened.
    pub(super) fn refresh_popup(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid).filter(|w| w.popup.is_some()) else {
            return;
        };
        let now = self.now(win, self.focused_pane(wid));
        if let Some(popup) = self.windows.get_mut(&wid).and_then(|w| w.popup.as_mut()) {
            popup.refresh(now);
        }
    }

    /// Open the menu `hit` is the button of: the commands, which engine
    /// shows a page, the language of voice, or the agents Pilot can tell. One
    /// thing over the panes at a time.
    pub(super) fn open_popup(&mut self, wid: WindowId, hit: Hit) {
        self.close_finder(wid);
        self.close_history(wid);
        self.close_workers(wid);
        self.drop_menus(wid);
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        // A strip too narrow for the button of Pilot has its menu itself.
        let place = |hit: Hit| win.chrome.as_ref().and_then(|(_, l)| l.hits.iter().rev().find(|(_, h)| *h == hit)).map(|(r, _)| *r);
        let Some(button) = place(hit).or_else(|| place(Hit::Pilot).filter(|_| matches!(hit, Hit::PilotButton(_)))) else {
            return;
        };
        let mut popup = match hit {
            Hit::MenuButton => popup::Popup::commands(self.now(win, focus), (0.0, 0.0)),
            Hit::VoiceLanguage => popup::Popup::languages(self.config.voice.language.as_deref(), (0.0, 0.0)),
            Hit::PilotButton(_) => match &win.pilot {
                Some(pilot) => pilot.menu(),
                None => return,
            },
            _ => {
                let Some((id, web)) = self.pane_of(win, hit).and_then(|id| Some((id, self.web(id)?))) else {
                    return;
                };
                let stays = match () {
                    _ if web.private() => Some(popup::ONLY),
                    _ if web.apart.is_some() => Some(popup::SESSIONS),
                    _ => None,
                };
                popup::Popup::engines(id, web.engine, stays, (0.0, 0.0))
            }
        };
        popup.at = ui::popup_at(button, win.size.width as f32, ui::popup_width(&popup.target), win.scale());
        if let Some(win) = self.windows.get_mut(&wid) {
            win.glass_open = false;
            win.popup = Some(popup);
            win.window.request_redraw();
        }
    }

    fn close_popup(&mut self, wid: WindowId) {
        if let Some(win) = self.windows.get_mut(&wid)
            && win.popup.take().is_some()
        {
            win.window.request_redraw();
        }
    }

    /// Do what item `i` of the open popup says, which closes; nothing for
    /// one that cannot act.
    fn run_popup(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, i: usize) {
        let Some(does) = self.windows.get(&wid).and_then(|w| w.popup.as_ref()?.does(i)) else {
            return;
        };
        self.close_popup(wid);
        match does {
            popup::Does::Run(action) => self.choose(event_loop, wid, action),
            popup::Does::ShowIn(id, engine) => self.show_page_in(id, engine),
            popup::Does::Speak(code) => self.speak(code),
            popup::Does::Tell(agent) => self.choose_agent(wid, agent),
            popup::Does::KeepLanguage => {
                let code = self.config.voice.language.clone().unwrap_or_default();
                self.speak(&code);
            }
        }
    }

    /// Keys while a popup is open: ↑ ↓ (⌃P ⌃N) move the highlight, ↩ runs
    /// it, Esc closes, letters filter the commands. ⌘ shortcuts close it and
    /// do what they do without it.
    pub(super) fn popup_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: KeyEvent) {
        self.refresh_popup(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let mods = win.mods;
        let s = win.scale();
        let height = ui::menu_area(win.size.width as f32, win.size.height as f32, s).h / s;
        let Some(popup) = win.popup.as_mut() else {
            return;
        };
        let ctrl = mods.control_key() && !mods.super_key();
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => win.popup = None,
            Key::Named(NamedKey::ArrowUp) => popup.step(-1, height),
            Key::Named(NamedKey::ArrowDown) => popup.step(1, height),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("p") => popup.step(-1, height),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("n") => popup.step(1, height),
            Key::Named(NamedKey::Backspace) => popup.untyped(mods.super_key() || mods.alt_key()),
            Key::Named(NamedKey::Enter) => {
                let i = popup.highlight;
                if !event.repeat && mods.is_empty() {
                    self.run_popup(event_loop, wid, i);
                }
                return;
            }
            // ⌘ alone, on its way to a shortcut.
            Key::Named(NamedKey::Super | NamedKey::Meta | NamedKey::Shift | NamedKey::Alt | NamedKey::Control) => return,
            _ if mods.super_key() => {
                self.close_popup(wid);
                self.key(event_loop, wid, event);
                return;
            }
            _ if ctrl => return,
            _ => match &event.text {
                Some(text) => popup.typed(text),
                None => return,
            },
        }
        win.window.request_redraw();
    }

    /// A mouse press while the menu is open, or one that opens it: true
    /// when it is taken. A click on an item runs it; anywhere else it only
    /// closes the menu, but a right-click on the sidebar opens it there.
    pub(super) fn menu_press(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, button: MouseButton) -> bool {
        let Some(win) = self.windows.get_mut(&wid) else {
            return true;
        };
        let (x, y) = win.pos();
        let hit = win.hit(x, y);
        if win.popup.is_some() {
            match hit {
                Hit::MenuItem(i) if button == MouseButton::Left => self.run_popup(event_loop, wid, i),
                Hit::Menu | Hit::MenuItem(_) => {}
                _ => self.close_popup(wid),
            }
            return true;
        }
        let opens = (button == MouseButton::Right || (button == MouseButton::Left && win.mods.control_key()))
            && matches!(hit, Hit::Sidebar | Hit::SidebarRow(_));
        if let Some(menu) = &win.sidebar.menu {
            match hit {
                Hit::MenuItem(i) if button == MouseButton::Left => {
                    let (target, item) = (menu.target.clone(), menu.entries.get(i).copied().flatten());
                    win.sidebar.menu = None;
                    if let Some(item) = item {
                        self.run_menu_item(wid, target, item);
                    }
                    return true;
                }
                Hit::Menu | Hit::MenuItem(_) => return true,
                _ => {
                    win.sidebar.menu = None;
                    win.window.request_redraw();
                    if !opens {
                        return true;
                    }
                }
            }
        }
        if !opens {
            return false;
        }
        // A palette or popover over the panes closes first, as for any
        // click outside it.
        if win.finder.is_some() || win.history.is_some() || win.workers.open || win.glass_open {
            win.glass_open = false;
            win.window.request_redraw();
            self.close_finder(wid);
            self.close_history(wid);
            self.close_workers(wid);
            return true;
        }
        self.open_menu(wid, hit, (x, y));
        true
    }

    /// Open the menu for the row `hit` is on, or for the root when it is
    /// the sidebar's empty part, at (`x`, `y`). The row is selected and the
    /// sidebar gets the keys.
    fn open_menu(&mut self, wid: WindowId, hit: Hit, at: (f32, f32)) {
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(tree) = win.sidebar.tree_mut() else {
            return;
        };
        let target = match hit {
            Hit::SidebarRow(i) => {
                let Some(row) = tree.rows().get(i) else {
                    return;
                };
                let kind = if row.dir { sidebar_menu::Kind::Folder } else { sidebar_menu::Kind::File };
                let (rel, lossy) = (row.path.clone(), row.lossy);
                tree.select(i);
                sidebar_menu::Target { root: tree.root.clone(), rel, kind, lossy }
            }
            _ => sidebar_menu::Target { root: tree.root.clone(), rel: PathBuf::new(), kind: sidebar_menu::Kind::Root, lossy: false },
        };
        win.sidebar.focused = true;
        win.sidebar.note = None;
        win.sidebar.menu = Some(sidebar_menu::Menu::new(target, at));
        win.window.request_redraw();
    }

    /// Keys while the menu is open: ↑ ↓ (⌃P ⌃N) move the highlight, ↩ runs
    /// it, Esc closes; the keys an item shows run it. Other ⌘ shortcuts
    /// close the menu and run as usual.
    pub(super) fn menu_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let mods = win.mods;
        let s = win.scale();
        let height = ui::menu_area(win.size.width as f32, win.size.height as f32, s).h / s;
        let Some(menu) = win.sidebar.menu.as_mut() else {
            return;
        };
        let ctrl = mods.control_key() && !mods.super_key();
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => win.sidebar.menu = None,
            Key::Named(NamedKey::ArrowUp) => menu.step(-1, height),
            Key::Named(NamedKey::ArrowDown) => menu.step(1, height),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("p") => menu.step(-1, height),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("n") => menu.step(1, height),
            Key::Named(NamedKey::Enter) if !event.repeat && mods.is_empty() => {
                let (target, item) = (menu.target.clone(), menu.entries.get(menu.highlight).copied().flatten());
                win.sidebar.menu = None;
                if let Some(item) = item {
                    self.run_menu_item(wid, target, item);
                }
                return;
            }
            _ => {
                if let Some(item) = menu_shortcut(event, mods).filter(|&i| menu.has(i)) {
                    if !event.repeat {
                        let target = menu.target.clone();
                        win.sidebar.menu = None;
                        self.run_menu_item(wid, target, item);
                    }
                    return;
                }
                if !mods.super_key() {
                    return;
                }
                win.sidebar.menu = None;
                win.window.request_redraw();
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
        }
        win.window.request_redraw();
    }

    /// Do `item` to `target`. The menu is closed already.
    pub(super) fn run_menu_item(&mut self, wid: WindowId, target: sidebar_menu::Target, item: sidebar_menu::Item) {
        use sidebar_menu::{Field, Item, Job, Kind};
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.sidebar.note = None;
        win.window.request_redraw();
        // Refused before any question or field opens.
        if let Some(why) = sidebar_menu::refusal(&target, item) {
            win.sidebar.note = Some((why, Instant::now() + sidebar::NOTE));
            return;
        }
        let path = target.path();
        match item {
            Item::Open if target.kind == Kind::File => self.open_tree_file(wid, target.root, &target.rel),
            Item::Open => {}
            Item::OpenWith => self.file_job(wid, Job::Open(path)),
            Item::Reveal => self.file_job(wid, Job::Reveal(path)),
            Item::NewTerminal => {
                win.sidebar.focused = false;
                if let Err(err) = self.add_tab(wid, Some(path)) {
                    eprintln!("nyx: cannot open tab: {err}");
                }
            }
            Item::NewFile | Item::NewFolder => {
                let folder = target.folder();
                self.start_field(wid, Field::new_entry(target.root, folder, item == Item::NewFolder));
            }
            Item::CopyPath => self.set_clipboard(path.to_string_lossy().into_owned()),
            Item::CopyRelative => self.set_clipboard(sidebar_menu::relative(&target.rel)),
            Item::CopyName => self.set_clipboard(target.bare_name()),
            // Never the root.
            Item::Rename | Item::Trash if target.kind == Kind::Root => {}
            Item::Rename => {
                let dir = target.kind == Kind::Folder;
                self.start_field(wid, Field::rename(target.root, target.rel, dir));
            }
            Item::Trash => {
                let window = win.window.clone();
                // The menu goes before the question shows.
                self.end_voice();
                self.draw(wid);
                if confirm::ask_safe(&confirm::trash(&target.bare_name()), Some(&window)) {
                    self.file_job(wid, Job::Trash { root: target.root, rel: target.rel });
                }
            }
        }
    }

    /// Show `field` in the tree, with the keys. A new entry's folder opens.
    fn start_field(&mut self, wid: WindowId, field: sidebar_menu::Field) {
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if let sidebar_menu::FieldKind::New { parent, .. } = &field.kind
            && let Some(tree) = win.sidebar.tree_mut()
        {
            tree.expand(parent);
        }
        win.sidebar.load();
        win.sidebar.menu = None;
        win.sidebar.note = None;
        win.sidebar.focused = true;
        win.sidebar.edit = Some(field);
        win.window.request_redraw();
    }

    /// Drop the field without making or renaming anything.
    pub(super) fn cancel_field(&mut self, wid: WindowId) {
        if let Some(win) = self.windows.get_mut(&wid)
            && drop_field(win)
        {
            win.window.request_redraw();
            self.update_ime_area(wid);
        }
    }

    /// ↩ in the field: make or rename the entry. A refusal keeps the field
    /// open with the reason under it; otherwise the folder shows the entry
    /// at once and is read again, the entry is selected, and a new file
    /// opens in the editor.
    fn commit_field(&mut self, wid: WindowId) {
        use sidebar_menu::FieldKind;
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let rows = ui::sidebar_rows(win.size.height as f32, win.scale());
        let Some(field) = win.sidebar.edit.as_mut() else {
            return;
        };
        let folder = field.folder();
        let dir = if folder.as_os_str().is_empty() { field.root.clone() } else { field.root.join(&folder) };
        let name = field.text.clone();
        let old = match &field.kind {
            FieldKind::Rename { rel, .. } => rel.file_name().map(|n| n.to_string_lossy().into_owned()),
            FieldKind::New { .. } => None,
        };
        let done = match (&field.kind, &old) {
            (FieldKind::Rename { rel, .. }, Some(old)) => {
                sidebar_menu::not_the_root(&field.root, rel).and_then(|()| sidebar_menu::rename(&dir, old, &name))
            }
            (FieldKind::Rename { .. }, None) => Err("It has no name to change".into()),
            (FieldKind::New { dir: true, .. }, _) => sidebar_menu::create_dir(&dir, &name),
            (FieldKind::New { dir: false, .. }, _) => sidebar_menu::create_file(&dir, &name),
        };
        if let Err(why) = done {
            field.error = Some(why);
            win.window.request_redraw();
            return;
        }
        // Through `drop_field`, as every way the field goes.
        let Some(field) = win.sidebar.edit.clone() else {
            return;
        };
        drop_field(win);
        let rel = folder.join(&name);
        let is_dir = field.dir();
        // The ignore rules leave the name out of the tree: it is not added
        // nor selected (it would be gone at the next read), and the note
        // says why.
        let hidden = !sidebar::shows(&field.root, &folder, &name);
        if hidden {
            win.sidebar.note = Some((format!("“{name}” is hidden by .gitignore"), Instant::now() + sidebar::NOTE));
        }
        if let Some(tree) = win.sidebar.tree_mut().filter(|t| t.root == field.root)
            && hidden
        {
            if let Some(old) = &old {
                tree.change_listing(&folder, |entries| entries.retain(|e| e.name != *old));
            } else if !folder.as_os_str().is_empty() {
                tree.select_path(&folder, rows);
            }
            win.sidebar.reread(&folder);
        } else if let Some(tree) = win.sidebar.tree_mut().filter(|t| t.root == field.root) {
            match &old {
                Some(old) => {
                    if let FieldKind::Rename { rel: from, dir: true } = &field.kind {
                        tree.moved(from, &rel);
                    }
                    tree.change_listing(&folder, |entries| {
                        for e in entries.iter_mut().filter(|e| e.name == *old) {
                            e.name = name.clone();
                        }
                    });
                }
                None => tree.change_listing(&folder, |entries| entries.push(sidebar::Entry { name: name.clone(), dir: is_dir, lossy: false })),
            }
            tree.select_path(&rel, rows);
            win.sidebar.reread(&folder);
            win.sidebar.load();
        }
        win.window.request_redraw();
        self.update_ime_area(wid);
        if old.is_none() && !is_dir {
            self.open_tree_file(wid, field.root, &rel);
        }
    }

    /// Keys while the field has them: they edit the name. ↩ makes it, Esc
    /// drops it; another shortcut drops it too and runs.
    pub(super) fn field_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        use sidebar_menu::Field;
        let Some(mods) = self.windows.get(&wid).map(|w| w.mods) else {
            return;
        };
        let key = &event.logical_key;
        if let Some(bytes) = self.editor_takes(wid, event) {
            self.cancel_field(wid);
            if let Some(win) = self.windows.get_mut(&wid) {
                win.sidebar.focused = false;
            }
            self.send_to_editor(wid, bytes);
            return;
        }
        if mods.super_key() {
            match key {
                Key::Named(NamedKey::ArrowLeft) => self.edit_field(wid, Field::home),
                Key::Named(NamedKey::ArrowRight) => self.edit_field(wid, Field::end),
                Key::Named(NamedKey::Backspace) => self.edit_field(wid, Field::delete_to_start),
                Key::Named(_) => {}
                _ => match cmd_action(event, mods) {
                    Some(Action::Paste) => {
                        let text = self.clipboard_text();
                        // One line of it, as a name has one.
                        let line = tabs::first_line(&text).to_string();
                        self.edit_field(wid, |f| f.insert(&line));
                    }
                    Some(Action::SelectAll) => self.edit_field(wid, Field::select_all),
                    // Editing keys stay with the field.
                    Some(Action::Copy) => {}
                    Some(action) => {
                        self.cancel_field(wid);
                        self.run(event_loop, wid, action);
                    }
                    None => {}
                },
            }
            return;
        }
        let ctrl = mods.control_key();
        match key {
            Key::Named(NamedKey::Escape) => self.cancel_field(wid),
            Key::Named(NamedKey::Enter) if !event.repeat => self.commit_field(wid),
            Key::Named(NamedKey::Enter) => {}
            Key::Named(NamedKey::ArrowLeft) => self.edit_field(wid, Field::left),
            Key::Named(NamedKey::ArrowRight) => self.edit_field(wid, Field::right),
            Key::Named(NamedKey::Home) | Key::Named(NamedKey::ArrowUp) => self.edit_field(wid, Field::home),
            Key::Named(NamedKey::End) | Key::Named(NamedKey::ArrowDown) => self.edit_field(wid, Field::end),
            Key::Named(NamedKey::Backspace) if mods.alt_key() => self.edit_field(wid, Field::delete_word),
            Key::Named(NamedKey::Backspace) => self.edit_field(wid, Field::backspace),
            Key::Named(NamedKey::Delete) => self.edit_field(wid, Field::delete),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("a") => self.edit_field(wid, Field::home),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("e") => self.edit_field(wid, Field::end),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("u") => self.edit_field(wid, Field::delete_to_start),
            _ => {
                if let Some(text) = event.text.as_ref().filter(|_| !ctrl) {
                    let text = text.to_string();
                    self.edit_field(wid, |f| f.insert(&text));
                }
            }
        }
    }

    pub(super) fn edit_field(&mut self, wid: WindowId, edit: impl FnOnce(&mut sidebar_menu::Field)) {
        if let Some(win) = self.windows.get_mut(&wid)
            && let Some(field) = win.sidebar.edit.as_mut()
        {
            edit(field);
            win.window.request_redraw();
        }
    }

    /// Run `job` on a thread of its own: AppKit can wait on a slow volume,
    /// the window does not.
    fn file_job(&mut self, wid: WindowId, job: sidebar_menu::Job) {
        let proxy = self.proxy.clone();
        let work = job.clone();
        let spawned = std::thread::Builder::new().name("nyx-files".into()).spawn(move || {
            let result = work.run();
            let _ = proxy.send_event(UserEvent::Files(wid, work, result));
        });
        if let Err(err) = spawned {
            self.files_done(wid, job, Err(sidebar_menu::reason(&err)));
        }
    }

    /// A job is done: after a move to the Trash its folder shows it gone
    /// and is read again; a failure is said at the bottom of the sidebar.
    pub(super) fn files_done(&mut self, wid: WindowId, job: sidebar_menu::Job, result: Result<(), String>) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        match (&job, result) {
            (sidebar_menu::Job::Trash { root, rel }, Ok(())) => {
                let folder = rel.parent().map(Path::to_path_buf).unwrap_or_default();
                let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if let Some(tree) = win.sidebar.tree_mut().filter(|t| t.root == *root) {
                    tree.change_listing(&folder, |entries| entries.retain(|e| e.name != name));
                    win.sidebar.reread(&folder);
                }
            }
            (_, Ok(())) => {}
            (_, Err(why)) => win.sidebar.note = Some((job.failed(&why), Instant::now() + sidebar::NOTE)),
        }
        win.window.request_redraw();
    }
}

/// Drop window `win`'s sidebar field, if open: whatever an input method
/// was composing in it is ended too. Every way the field goes passes
/// here. True when there was one.
pub(super) fn drop_field(win: &mut Win) -> bool {
    let Some(field) = win.sidebar.edit.take() else {
        return false;
    };
    if !field.preedit.is_empty() {
        // winit asks the input method to discard its composition when
        // input is turned off.
        win.window.set_ime_allowed(false);
        win.window.set_ime_allowed(true);
    }
    win.window.request_redraw();
    true
}
