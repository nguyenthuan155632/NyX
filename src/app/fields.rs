use super::*;

/// Renaming a tab: its title becomes a text field.
impl App {
    /// Rename the active tab: its title, selected, in a field in its place.
    pub(super) fn start_rename(&mut self, wid: WindowId) {
        let focus = self.focused_pane(wid);
        self.drop_menus(wid);
        self.close_finder(wid);
        self.close_history(wid);
        self.close_workers(wid);
        self.end_composition(wid, focus);
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let Some(tab) = win.tabs.get(win.active) else {
            return;
        };
        if tab.rename.is_some() {
            return;
        }
        let rename = tabs::Rename::new(&self.tab_title(tab), tab.name.is_some());
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.glass_open = false;
        win.reveal_active = true;
        win.tabs[win.active].rename = Some(rename);
        win.window.request_redraw();
    }

    /// End renaming in window `wid`, giving the tab the name typed when
    /// `commit` (none when the field was emptied).
    pub(super) fn end_rename(&mut self, wid: WindowId, commit: bool) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        rename_composing_ended(win);
        let mut changed = false;
        for tab in &mut win.tabs {
            let Some(rename) = tab.rename.take() else {
                continue;
            };
            if commit {
                let name = rename.name();
                changed |= tab.name != name;
                tab.name = name;
            }
        }
        win.window.request_redraw();
        if changed {
            self.mark_session();
        }
        self.sync_title(wid);
        self.update_ime_area(wid);
    }

    fn rename_mut(&mut self, wid: WindowId) -> Option<&mut tabs::Rename> {
        let win = self.windows.get_mut(&wid)?;
        win.tabs.iter_mut().find_map(|t| t.rename.as_mut())
    }

    /// Keys while a tab is renamed: they edit its name. Enter keeps it, Esc
    /// drops it. Other shortcuts keep it and run, as from the other fields.
    pub(super) fn rename_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(mods) = self.windows.get(&wid).map(|w| w.mods) else {
            return;
        };
        let key = &event.logical_key;
        // ⌘S, ⌘W, ⌘F and ⌘G of an editor end the rename and go on to it.
        if let Some(bytes) = self.editor_takes(wid, event) {
            self.end_rename(wid, true);
            self.send_to_editor(wid, bytes);
            return;
        }
        if mods.super_key() {
            match key {
                Key::Named(NamedKey::ArrowLeft) => self.edit_rename(wid, tabs::Rename::home),
                Key::Named(NamedKey::ArrowRight) => self.edit_rename(wid, tabs::Rename::end),
                Key::Named(NamedKey::Backspace) => self.edit_rename(wid, tabs::Rename::delete_to_start),
                _ => match cmd_action(event, mods) {
                    Some(Action::Paste) => {
                        let text = self.clipboard_text();
                        // One line of it, as a name has one.
                        let line = tabs::first_line(&text).to_string();
                        self.edit_rename(wid, |r| r.insert(&line));
                    }
                    Some(Action::SelectAll) => self.edit_rename(wid, tabs::Rename::select_all),
                    // Editing keys stay with the field.
                    Some(Action::Copy | Action::RenameTab) => {}
                    Some(action) => {
                        self.end_rename(wid, true);
                        self.run(event_loop, wid, action);
                    }
                    None => {}
                },
            }
            return;
        }
        let ctrl = mods.control_key();
        match key {
            Key::Named(NamedKey::Escape) => self.end_rename(wid, false),
            Key::Named(NamedKey::Enter) => self.end_rename(wid, true),
            Key::Named(NamedKey::ArrowLeft) => self.edit_rename(wid, tabs::Rename::left),
            Key::Named(NamedKey::ArrowRight) => self.edit_rename(wid, tabs::Rename::right),
            Key::Named(NamedKey::Home) => self.edit_rename(wid, tabs::Rename::home),
            Key::Named(NamedKey::End) => self.edit_rename(wid, tabs::Rename::end),
            Key::Named(NamedKey::Backspace) => self.edit_rename(wid, tabs::Rename::backspace),
            Key::Named(NamedKey::Delete) => self.edit_rename(wid, tabs::Rename::delete),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("a") => self.edit_rename(wid, tabs::Rename::home),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("e") => self.edit_rename(wid, tabs::Rename::end),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("u") => self.edit_rename(wid, tabs::Rename::delete_to_start),
            _ => {
                if let Some(text) = event.text.as_ref().filter(|_| !ctrl) {
                    let text = text.to_string();
                    self.edit_rename(wid, |r| r.insert(&text));
                }
            }
        }
    }

    fn edit_rename(&mut self, wid: WindowId, edit: impl FnOnce(&mut tabs::Rename)) {
        if let Some(rename) = self.rename_mut(wid) {
            edit(rename);
            self.redraw(wid);
        }
    }
}

/// Drop what an input method composes in a tab being renamed of `win`;
/// true when there was something, and the input method was told.
fn rename_composing_ended(win: &mut Win) -> bool {
    let composing = win.tabs.iter_mut().filter_map(|t| t.rename.as_mut()).any(|r| !std::mem::take(&mut r.preedit).is_empty());
    if composing {
        win.window.set_ime_allowed(false);
        win.window.set_ime_allowed(true);
        win.window.request_redraw();
    }
    composing
}

/// The search field (⌘F), and scrolling and selecting in the focused pane.
impl App {
    pub(super) fn scroll_focused(&mut self, wid: WindowId, scroll: Scroll) {
        if let Some(pane) = self.focused(wid) {
            pane.term.lock().term.scroll_display(scroll);
            self.redraw(wid);
        }
    }

    /// Open the search field on the focused pane; when it is open already,
    /// it stays as it is.
    pub(super) fn open_find(&mut self, wid: WindowId) {
        let focus = self.focused_pane(wid);
        let Some(id) = focus else {
            return;
        };
        if let Some(win) = self.windows.get_mut(&wid)
            && win.find.is_some()
        {
            win.sidebar.focused = false;
            self.redraw(wid);
            return;
        }
        // Composing goes to the pane or the field, not across.
        self.drop_menus(wid);
        self.end_composition(wid, focus);
        if let Some(win) = self.windows.get_mut(&wid) {
            // The field takes the keys from the sidebar.
            win.sidebar.focused = false;
            win.find = Some(find::FindState::new(id));
            win.window.request_redraw();
        }
    }

    pub(super) fn close_find(&mut self, wid: WindowId) {
        self.end_composition(wid, None);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.find = None;
            win.window.request_redraw();
        }
    }

    /// Run the search again if its text or the pane's text changed, and
    /// bring a new current match into view. Called before each frame.
    pub(super) fn refresh_find(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(pane) = win.find.as_ref().and_then(|f| self.panes.get(&f.pane)) else {
            return;
        };
        let cover = find_cover(win, pane);
        let Some(find) = win.find.as_mut() else {
            return;
        };
        let mut guard = pane.term.lock();
        if let Some(m) = find.refresh(&guard.term) {
            reveal(&mut guard.term, m, cover);
        }
    }

    /// Go to the next match up (`older`) or down, and show it.
    pub(super) fn find_step(&mut self, wid: WindowId, older: bool) {
        self.refresh_find(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(pane) = win.find.as_ref().and_then(|f| self.panes.get(&f.pane)) else {
            return;
        };
        let cover = find_cover(win, pane);
        let Some(find) = win.find.as_mut() else {
            return;
        };
        if let Some(m) = find.step(older) {
            reveal(&mut pane.term.lock().term, m, cover);
        }
        self.redraw(wid);
    }

    /// Keys while the search field is open: they edit the query and move
    /// between matches, and never reach the shell. Cmd shortcuts run as
    /// usual, but paste goes into the field.
    pub(super) fn find_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(mods) = self.windows.get(&wid).map(|w| w.mods) else {
            return;
        };
        let key = &event.logical_key;
        if let Some(bytes) = self.editor_takes(wid, event) {
            self.close_find(wid);
            self.send_to_editor(wid, bytes);
            return;
        }
        if mods.super_key() {
            // Cmd+Backspace clears the query; the other line-editing keys
            // have nothing to edit here.
            if input::editing_key(key, mods).is_some() {
                if *key == Key::Named(NamedKey::Backspace)
                    && let Some(find) = self.windows.get_mut(&wid).and_then(|w| w.find.as_mut())
                {
                    find.query.clear();
                    self.redraw(wid);
                }
                return;
            }
            match find_action(event, mods) {
                Some(Action::Paste) => {
                    let text = self.clipboard_text();
                    if let Some(find) = self.windows.get_mut(&wid).and_then(|w| w.find.as_mut()) {
                        // One line of it: a search does not span lines.
                        find.push(tabs::first_line(&text));
                        self.redraw(wid);
                    }
                }
                // Over an editor, editing keys stay with the field.
                Some(Action::SelectAll | Action::Copy) if self.focused_in_editor(wid) => {}
                Some(action) => self.run(event_loop, wid, action),
                None => {}
            }
            return;
        }
        let scroll = match key {
            Key::Named(NamedKey::PageUp) if mods.shift_key() => Some(Scroll::PageUp),
            Key::Named(NamedKey::PageDown) if mods.shift_key() => Some(Scroll::PageDown),
            Key::Named(NamedKey::Home) if mods.shift_key() => Some(Scroll::Top),
            Key::Named(NamedKey::End) if mods.shift_key() => Some(Scroll::Bottom),
            _ => None,
        };
        if let Some(scroll) = scroll {
            self.scroll_focused(wid, scroll);
            return;
        }
        match key {
            Key::Named(NamedKey::Escape) => return self.close_find(wid),
            Key::Named(NamedKey::Enter) => return self.find_step(wid, !mods.shift_key()),
            Key::Named(NamedKey::ArrowUp) => return self.find_step(wid, true),
            Key::Named(NamedKey::ArrowDown) => return self.find_step(wid, false),
            _ => {}
        }
        let Some(find) = self.windows.get_mut(&wid).and_then(|w| w.find.as_mut()) else {
            return;
        };
        match (key, &event.text) {
            (Key::Named(NamedKey::Backspace), _) if mods.alt_key() => find.pop_word(),
            (Key::Named(NamedKey::Backspace), _) => find.pop(),
            (_, Some(text)) if !mods.control_key() => find.push(text),
            _ => return,
        }
        self.redraw(wid);
    }
}

/// The cells of `pane` under the search field of `win`.
fn find_cover(win: &Win, pane: &Pane) -> find::Cover {
    let Some(&(_, outer)) = win.rects.iter().find(|(id, _)| *id == pane.id) else {
        return find::Cover::default();
    };
    let field = ui::find_field_rect(outer, win.scale());
    find::Cover::under(field, pane.rect, win.metrics.cell_w, win.metrics.cell_h)
}

/// Scroll so that match `m` is in view and not under the search field.
pub(super) fn reveal(term: &mut nyx_vt::Terminal, m: find::Match, cover: find::Cover) {
    if let Some(offset) = find::reveal_offset(term, m, cover) {
        let delta = offset as i32 - term.display_offset() as i32;
        term.scroll_display(Scroll::Delta(delta));
    }
}
