use super::*;

impl App {
    /// Key presses only. Text from an input method, including the key that
    /// ended a word, arrives as `Ime::Commit` (see `vendor/winit`).
    pub(super) fn keyboard(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: KeyEvent) {
        if event.state == ElementState::Pressed
            && let Some(win) = self.windows.get_mut(&wid)
        {
            win.drop_tip();
            let modifier = matches!(
                event.logical_key,
                Key::Named(NamedKey::Shift | NamedKey::Control | NamedKey::Alt | NamedKey::Super | NamedKey::Meta | NamedKey::CapsLock | NamedKey::Fn)
            );
            let stroke = held::Stroke { enter: event.logical_key == Key::Named(NamedKey::Enter), repeat: event.repeat, command: win.mods.super_key() };
            if !modifier && !self.held.key(stroke, win.taker(event.logical_key == Key::Named(NamedKey::Escape))) {
                return;
            }
        }
        // A pane whose program ended early closes on any key but Cmd
        // shortcuts and modifiers alone. While the finder, the history or
        // the search field is open, keys drive that instead; the glass popover takes
        // only Escape, so other keys still close the pane.
        if event.state == ElementState::Pressed
            && !self.windows.get(&wid).is_some_and(|w| {
                w.mods.super_key()
                    || w.finder.is_some()
                    || w.history.is_some()
                    || w.list_open()
                    || w.tabs.iter().any(|t| t.rename.is_some())
                    || (w.glass_open && event.logical_key == Key::Named(NamedKey::Escape))
                    || w.find.is_some()
                    || w.sidebar_keys()
                    || w.git_keys()
                    || w.menu_open()
                    || w.sidebar.edit.is_some()
                    || w.pilot_keys()
            })
            && !matches!(
                event.logical_key,
                Key::Named(NamedKey::Shift | NamedKey::Control | NamedKey::Alt | NamedKey::Super | NamedKey::Meta | NamedKey::CapsLock | NamedKey::Fn)
            )
            && let Some(id) = self.focused(wid).filter(|p| p.ended).map(|p| p.id)
        {
            self.close_pane(event_loop, id);
            return;
        }
        if event.state == ElementState::Pressed {
            self.key(event_loop, wid, event);
        }
    }

    pub(super) fn key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: KeyEvent) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let mods = win.mods;
        // From anywhere in the window: taking a page over cannot wait for a
        // field to be closed, voice types into the field, and Pilot points at
        // what is behind one.
        if self.any_page_key(wid, &event, mods) || self.voice_key(&event, mods) || self.pilot_shortcut(wid, &event, mods) || self.pilot_bounce(wid, &event) {
            return;
        }
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        if win.tabs.iter().any(|t| t.rename.is_some()) {
            self.rename_key(event_loop, wid, &event);
            return;
        }
        if win.popup.is_some() {
            self.popup_key(event_loop, wid, event);
            return;
        }
        if win.sidebar.menu.is_some() {
            self.menu_key(event_loop, wid, &event);
            return;
        }
        if win.sidebar.edit.is_some() {
            self.field_key(event_loop, wid, &event);
            return;
        }
        if win.finder.is_some() {
            self.finder_key(event_loop, wid, &event);
            return;
        }
        if win.history.is_some() {
            self.history_key(event_loop, wid, &event);
            return;
        }
        if win.workers.open {
            self.workers_key(event_loop, wid, &event);
            return;
        }
        if win.phone.open {
            self.phone_keys(event_loop, wid, &event);
            return;
        }
        if win.glass_open && event.logical_key == Key::Named(NamedKey::Escape) {
            let win = self.windows.get_mut(&wid).unwrap();
            win.glass_open = false;
            win.window.request_redraw();
            return;
        }
        if win.pilot_keys() {
            self.pilot_key(event_loop, wid, &event);
            return;
        }
        if win.git_keys() {
            self.git_key(event_loop, wid, &event);
            return;
        }
        if win.sidebar_keys() {
            self.sidebar_key(event_loop, wid, &event);
            return;
        }
        if let Some(find) = &win.find {
            if Some(find.pane) == self.focused_pane(wid) {
                self.find_key(event_loop, wid, &event);
                return;
            }
            // Its pane went away: the keys go where they would without it.
            self.close_find(wid);
        }
        // A preview takes the keys; none reaches the program under it.
        if let Some(id) = self.focused(wid).filter(|p| p.preview.is_some()).map(|p| p.id) {
            self.preview_key(event_loop, wid, id, &event, mods);
            return;
        }
        // So does a web pane, for what its page does not have.
        if let Some(id) = self.focused(wid).filter(|p| p.web.is_some()).map(|p| p.id) {
            self.web_key(event_loop, wid, id, &event, mods);
            return;
        }
        // An editor that asked for them (?5522) gets ⌘S, ⌘Z, ⌘/⌥ arrows
        // and the like as keys instead of NyX's actions. Not once its
        // program has ended: ⌘W then closes the pane.
        let shortcut = input::shortcut_key(&event, mods);
        if let Some(pane) = self.focused(wid).filter(|p| !p.ended)
            && let Some(bytes) = input::editor_key(pane.mode(), &event.logical_key, shortcut.as_deref(), mods)
        {
            // Held down, ⌘W would close editor after editor and ⌘/ toggle
            // back and forth: only moves, deletes and undo repeat.
            if !event.repeat || input::editor_key_repeats(&event.logical_key, shortcut.as_deref()) {
                self.send_key(wid, bytes);
            }
            return;
        }
        // Cmd+Left, Cmd+Backspace and the like edit the line: they go to
        // the shell through `encode_key` below, not to a command.
        if mods.super_key() && input::editing_key(&event.logical_key, mods).is_none() {
            if let Some(action) = cmd_action(&event, mods) {
                self.run(event_loop, wid, action);
            }
            return;
        }

        let Some(pane) = self.focused(wid) else {
            return;
        };
        let mode = pane.mode();
        // Shift+PageUp/Home/End scroll back, but not in a full-screen program
        // or an editor (?5522), which take them as keys.
        if mods.shift_key() && !mode.intersects(TermMode::ALT_SCREEN | TermMode::EDITOR) {
            let scroll = match event.logical_key {
                Key::Named(NamedKey::PageUp) => Some(Scroll::PageUp),
                Key::Named(NamedKey::PageDown) => Some(Scroll::PageDown),
                Key::Named(NamedKey::Home) => Some(Scroll::Top),
                Key::Named(NamedKey::End) => Some(Scroll::Bottom),
                _ => None,
            };
            if let Some(scroll) = scroll {
                pane.term.lock().term.scroll_display(scroll);
                self.redraw(wid);
                return;
            }
        }

        if let Some(bytes) = input::encode_key(&event, mods, mode, self.config.option_as_alt) {
            self.send_key(wid, bytes);
        }
    }

    /// Send the `bytes` of a key to the focused pane of `wid`. What the
    /// program makes of them is drawn when it answers: a frame before that
    /// is for what the key changed by itself, and most change nothing.
    fn send_key(&self, wid: WindowId, bytes: Vec<u8>) {
        if let Some(pane) = self.focused(wid) {
            let shows = to_typing(&mut pane.term.lock().term);
            pane.type_in(bytes);
            if shows {
                self.redraw(wid);
            }
        }
    }

    /// Send `bytes` from `editor_key` to the focused pane of `wid`, from a
    /// field or a panel that lets go of the keys, which shows too.
    pub(super) fn send_to_editor(&mut self, wid: WindowId, bytes: Vec<u8>) {
        self.send_key(wid, bytes);
        self.redraw(wid);
    }

    /// What a ⌘ key typed while a field over the panes (the finder, the
    /// search field, a tab's name) or the sidebar has the keys sends the
    /// editor in the focused pane of `wid`, when it goes to the editor:
    /// only ⌘S, ⌘W, ⌘F and ⌘G (`input::FIELD_PASSES`), which close the
    /// field and go on to the editor. The editing keys (⌘A, ⌘C, ⌘X, ⌘Z
    /// and the like) stay with the field, or do nothing there; ⌘ with a
    /// named key (arrows, Backspace) is left to the field, and so is a
    /// repeat.
    pub(super) fn editor_takes(&self, wid: WindowId, event: &KeyEvent) -> Option<Vec<u8>> {
        let mods = self.windows.get(&wid)?.mods;
        if event.repeat || !mods.super_key() || matches!(event.logical_key, Key::Named(_)) {
            return None;
        }
        let shortcut = input::shortcut_key(event, mods)?;
        if !input::field_passes(&shortcut) {
            return None;
        }
        let pane = self.focused(wid).filter(|p| !p.ended)?;
        input::editor_key(pane.mode(), &event.logical_key, Some(&shortcut), mods)
    }

    /// Whether the focused pane of `wid` runs an editor (?5522).
    pub(super) fn focused_in_editor(&self, wid: WindowId) -> bool {
        self.focused(wid).is_some_and(|p| !p.ended && input::editor_mode(p.mode()))
    }

    /// Keys while the finder is open: they edit the query and move
    /// through the results. Tab switches between files and text, as do ⌘P
    /// and ⌘⇧F in the other mode; ⌥C ⌥W ⌥R flip the toggles of text
    /// mode. Cmd shortcuts other than paste close it and run as usual.
    fn finder_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(mods) = self.windows.get(&wid).map(|w| w.mods) else {
            return;
        };
        if let Some(bytes) = self.editor_takes(wid, event) {
            self.close_finder(wid);
            self.send_to_editor(wid, bytes);
            return;
        }
        if mods.super_key() {
            match cmd_action(event, mods) {
                Some(Action::Paste) => {
                    let text = self.clipboard_text();
                    if let Some(win) = self.windows.get_mut(&wid)
                        && let Some(finder) = win.finder.as_mut()
                    {
                        // One line of it, as the search field takes.
                        finder.push(tabs::first_line(&text));
                        win.window.request_redraw();
                    }
                }
                // Cmd+P and Cmd+Shift+F switch to their mode, or close the
                // finder in it; the others close it and run.
                // Editing keys stay with the field, which has no selection.
                Some(Action::SelectAll | Action::Copy) => {}
                Some(action @ (Action::ToggleFinder | Action::SearchFiles)) => {
                    let mode = if action == Action::SearchFiles { finder::Mode::Text } else { finder::Mode::Files };
                    if let Some(win) = self.windows.get_mut(&wid)
                        && let Some(finder) = win.finder.as_mut()
                        && finder.mode != mode
                    {
                        finder.set_mode(mode);
                        win.window.request_redraw();
                    } else {
                        self.close_finder(wid);
                    }
                }
                Some(action) => {
                    self.close_finder(wid);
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
        let Some(finder) = win.finder.as_mut() else {
            return;
        };
        let ctrl = mods.control_key();
        // Option with C, W or R flips a toggle, in either mode; other
        // Option characters are typed.
        if mods.alt_key() && !ctrl {
            let k = input::shortcut_key(event, mods).map(|k| k.to_ascii_lowercase());
            let k = k.filter(|k| !input::types_symbol(event.text.as_deref(), k));
            if let Some(k) = k.and_then(|k| ["c", "w", "r"].iter().position(|o| *o == k)) {
                finder.toggle(|o| finder_option(o, k as u8));
                win.window.request_redraw();
                return;
            }
        }
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.close_finder(wid);
                return;
            }
            Key::Named(NamedKey::Tab) => {
                let mode = match finder.mode {
                    finder::Mode::Files => finder::Mode::Text,
                    finder::Mode::Text => finder::Mode::Files,
                };
                finder.set_mode(mode);
            }
            Key::Named(NamedKey::PageUp) => finder.page(-1, rows),
            Key::Named(NamedKey::PageDown) => finder.page(1, rows),
            Key::Named(NamedKey::Enter) => {
                let row = finder.selected;
                self.open_found(wid, row);
                return;
            }
            Key::Named(NamedKey::ArrowUp) => finder.step(-1, rows),
            Key::Named(NamedKey::ArrowDown) => finder.step(1, rows),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("p") => finder.step(-1, rows),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("n") => finder.step(1, rows),
            Key::Named(NamedKey::Backspace) => finder.pop(),
            _ => match &event.text {
                Some(text) if !ctrl => finder.push(text),
                _ => return,
            },
        }
        win.window.request_redraw();
    }

    pub(super) fn ime(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, ime: Ime) {
        let focus = self.focused_pane(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if let Ime::Preedit(text, _) | Ime::Commit(text) = &ime {
            self.held.composed(text, win.taker(false));
        }
        if self.pilot_ime(wid, &ime) {
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // Nothing typed reaches an editor under its preview.
        let pane = focus.and_then(|id| self.panes.get_mut(&id)).filter(|p| p.preview.is_none());
        // Nor the program under a web page: only its fields take text.
        let mut typed = None;
        let (pane, mut web) = match pane {
            Some(pane) if pane.web.is_some() => (None, pane.web.as_mut().filter(|w| w.takes_text())),
            pane => (pane, None),
        };
        let side = win.sidebar_keys();
        let rows = ui::sidebar_rows(win.size.height as f32, win.scale());
        let rename = win.tabs.iter_mut().find_map(|t| t.rename.as_mut());
        match ime {
            Ime::Preedit(text, _) => {
                if let Some(rename) = rename {
                    rename.preedit = text;
                } else if let Some(field) = win.sidebar.edit.as_mut() {
                    field.preedit = text;
                } else if win.menu_open() {
                    return;
                } else if let Some(finder) = win.finder.as_mut() {
                    finder.preedit = text;
                    finder.refilter();
                } else if let Some(history) = win.history.as_mut() {
                    history.preedit = text;
                    history.refilter();
                } else if win.git.keys() {
                    // Only a field of the panel composes.
                    if !win.git.preedit(text) {
                        return;
                    }
                } else if side {
                    // The tree takes only committed text.
                    return;
                } else if let Some(find) = win.find.as_mut() {
                    find.preedit = text;
                } else if let Some(web) = web {
                    if let Some(field) = web.field_mut() {
                        field.preedit = text;
                    }
                    web.refresh();
                    web.rev += 1;
                } else if let Some(pane) = pane {
                    pane.preedit = text;
                } else {
                    return;
                }
                self.update_ime_area(wid);
            }
            Ime::Commit(text) => {
                if let Some(rename) = rename {
                    rename.preedit.clear();
                    rename.insert(&text);
                } else if let Some(field) = win.sidebar.edit.as_mut() {
                    field.preedit.clear();
                    field.insert(&text);
                } else if let Some(popup) = win.popup.as_mut() {
                    popup.typed(&text);
                } else if win.sidebar.menu.is_some() {
                    // The menu takes no text.
                    return;
                } else if let Some(finder) = win.finder.as_mut() {
                    finder.preedit.clear();
                    finder.push(&text);
                } else if let Some(history) = win.history.as_mut() {
                    history.preedit.clear();
                    history.push(&text);
                } else if win.git.keys() {
                    // Typed into its field, or taken as its letters, which
                    // can ask for what a key can (a copy, a link opened).
                    let out = win.git.commit(&text);
                    self.git_outcome(event_loop, wid, out, None);
                    return;
                } else if side {
                    if let Some(tree) = win.sidebar.tree_mut() {
                        tree.type_ahead(&text, Instant::now(), rows);
                    }
                } else if let Some(find) = win.find.as_mut() {
                    find.preedit.clear();
                    find.push(&text);
                } else if let Some(web) = web {
                    if let Some(field) = web.field_mut() {
                        field.preedit.clear();
                        field.insert(&text);
                    }
                    typed = focus;
                } else if let Some(pane) = pane {
                    pane.preedit.clear();
                    // Committed text is typing: like a key press, it shows
                    // the bottom of the screen and drops the selection.
                    {
                        let mut guard = pane.term.lock();
                        guard.term.scroll_display(Scroll::Bottom);
                        guard.term.clear_selection();
                    }
                    pane.type_in(text.into_bytes());
                } else {
                    return;
                }
            }
            // The input method went away (switched, or input turned off):
            // nothing is composing any more.
            Ime::Disabled => {
                if let Some(rename) = rename {
                    rename.preedit.clear();
                }
                if let Some(field) = win.sidebar.edit.as_mut() {
                    field.preedit.clear();
                }
                if let Some(finder) = win.finder.as_mut() {
                    finder.preedit.clear();
                    finder.refilter();
                }
                if let Some(history) = win.history.as_mut()
                    && !history.preedit.is_empty()
                {
                    history.preedit.clear();
                    history.refilter();
                }
                if let Some(find) = win.find.as_mut() {
                    find.preedit.clear();
                }
                win.git.end_composition();
                if let Some(web) = web.as_mut() {
                    if let Some(field) = web.field_mut() {
                        field.preedit.clear();
                    }
                    web.refresh();
                    web.rev += 1;
                }
                if let Some(pane) = pane {
                    pane.preedit.clear();
                }
            }
            Ime::Enabled => return,
        }
        self.redraw(wid);
        if let Some(id) = typed {
            self.web_typed(id);
        }
    }
}

/// Put the view of `term` where typing goes: at the bottom of its screen, with
/// nothing selected. Whether that shows.
pub(super) fn to_typing(term: &mut nyx_vt::Terminal) -> bool {
    let shows = term.display_offset() != 0 || term.has_selection();
    term.scroll_display(Scroll::Bottom);
    term.clear_selection();
    shows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_shows_by_itself_only_when_the_view_moves_or_a_selection_goes() {
        let mut term = nyx_vt::Terminal::new(20, 4, nyx_vt::Config::default());
        term.advance(b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n$ ");
        assert!(!to_typing(&mut term), "at the prompt");
        term.scroll_display(Scroll::PageUp);
        assert!(to_typing(&mut term), "scrolled back");
        assert_eq!(term.display_offset(), 0);
        term.start_selection(SelectionKind::Lines, Point::new(0, 0), Side::Left);
        assert!(to_typing(&mut term), "with text selected");
        assert!(!term.has_selection());
        assert!(!to_typing(&mut term), "the next key");
    }
}
