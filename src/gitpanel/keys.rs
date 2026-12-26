//! The keys: the panel's own, those of its text fields and of the
//! shortcuts sheet, and an input method's text.

use super::*;

impl Panel {
    fn input(&mut self, field: Field) -> &mut Input {
        match field {
            Field::Filter if self.own_filter() => &mut self.page_filter,
            Field::Filter => &mut self.filters[self.section.index()],
        }
    }

    /// A key while the panel has them.
    pub fn key(&mut self, key: &Key, m: Mods) -> Outcome {
        // Esc over a notice only puts it away: the keys stay in the panel
        // (it does not also go back a page, or give them to the terminal).
        let noticed = *key == Key::Escape && self.dialog.is_none() && self.sheet.is_none() && !self.notice_mild && self.notice_shown();
        self.dismiss();
        if noticed && !self.notice_shown() {
            self.focused = true;
            return Outcome::Handled;
        }
        let out = self.key_inner(key, m);
        self.sync_full();
        out
    }

    /// An auto-repeat of a key held down while the panel has them. Only
    /// moving, typing and deleting in a field repeat: a key that opens,
    /// confirms, sends or switches does it once per press, so a held ⌘↩
    /// or ⌘⌫ never runs what its first press asked about. A ⌘ key the
    /// panel does not repeat goes to the app, whose shortcuts repeat
    /// where that makes sense.
    pub fn held(&mut self, key: &Key, m: Mods) -> Outcome {
        if !self.repeats(key, m) {
            return if m.cmd { Outcome::Unhandled } else { Outcome::Handled };
        }
        self.repeating = true;
        let out = self.key(key, m);
        self.repeating = false;
        out
    }

    /// Whether `key` with `m` held down repeats (see `held`).
    fn repeats(&self, key: &Key, m: Mods) -> bool {
        let typing = self.field.is_some() || self.screen_editing() || self.dialog.as_ref().is_some_and(Dialog::editing);
        match key {
            Key::Up | Key::Down | Key::Left | Key::Right | Key::PageUp | Key::PageDown | Key::Home | Key::End => true,
            Key::Backspace | Key::Delete => typing && !m.cmd && !m.ctrl,
            Key::Char(_) if typing => !m.cmd && !m.ctrl,
            Key::Char(c) => m == Mods::default() && (c == "j" || c == "k"),
            _ => false,
        }
    }

    fn key_inner(&mut self, key: &Key, m: Mods) -> Outcome {
        // The bar's "⋯" popover: Esc closes it, nothing more; another key
        // closes it and goes on.
        if std::mem::take(&mut self.bar_more) && *key == Key::Escape {
            return Outcome::Handled;
        }
        // A dialog takes every key but the app's ⌘ shortcuts.
        if let Some(d) = self.dialog.as_mut() {
            return match d.key(key, m) {
                DialogReply::Open if m.cmd && !d.editing() => Outcome::Unhandled,
                DialogReply::Open => Outcome::Handled,
                DialogReply::Paste => Outcome::Paste,
                DialogReply::Cancelled => {
                    self.dialog = None;
                    Outcome::Handled
                }
                DialogReply::Confirmed { tag, check, radio, text } => self.confirm(tag, check, radio, text),
            };
        }
        if self.sheet.is_some() {
            return self.sheet_key(key, m);
        }
        if let Some(field) = self.field {
            return self.field_key(field, key, m);
        }
        if self.screen_editing() {
            let reply = self.with_screen(|s, page, row, ctx| s.key(page, row, key, m, ctx));
            return if reply == Reply::Ignored { Outcome::Unhandled } else { self.apply(reply) };
        }
        #[cfg(test)]
        {
            self.key_ignored = false;
        }
        if m.cmd {
            let reply = self.with_screen(|s, page, row, ctx| s.key(page, row, key, m, ctx));
            #[cfg(test)]
            {
                self.key_ignored = reply == Reply::Ignored;
            }
            return if reply == Reply::Ignored { Outcome::Unhandled } else { self.apply(reply) };
        }
        let plain = !m.ctrl && !m.alt;
        let list = has_list(&self.screen_view());
        if std::mem::take(&mut self.pending) {
            if plain && key.is("g") {
                if !list {
                    let reply = self.with_screen(|s, page, row, ctx| s.key(page, row, &Key::Home, Mods::default(), ctx));
                    return self.apply(reply);
                }
                self.on_list(1, ListState::first);
                return Outcome::Handled;
            }
            if let Key::Char(c) = key
                && let Some(s) = Section::of_key(c).filter(|_| plain)
            {
                self.go(s);
                return Outcome::Handled;
            }
            // Esc only drops the `g`; another key goes on as itself.
            if *key == Key::Escape {
                return Outcome::Handled;
            }
        }
        // Without a list (a diff) the moving keys are the screen's.
        let moving = matches!(key, Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End)
            || matches!(key, Key::Char(c) if plain && ["j", "k", "G", " "].contains(&c.as_str()))
            || matches!(key, Key::Char(c) if m.ctrl && (c.eq_ignore_ascii_case("n") || c.eq_ignore_ascii_case("p")));
        // A menu open over a list has them too.
        let i = self.section.index();
        if moving && (!list || self.screens[i].menu_open(&self.stacks[i].top().page)) {
            let reply = self.with_screen(|s, page, row, ctx| s.key(page, row, key, m, ctx));
            return self.apply(reply);
        }
        // What the panel does on a letter leaves no menu open under it.
        if plain && ["/", "?", "f", "g"].iter().any(|c| key.is(c)) && self.screens[i].menu_open(&self.stacks[i].top().page) {
            self.screens[i].close_menu();
        }
        match key {
            // A menu or a picker of the page closes before the page.
            Key::Escape if self.with_screen(|s, page, _, _| s.escape(page)) => {}
            Key::Escape => {
                if !self.go_back(self.section) {
                    return Outcome::ToPanes;
                }
            }
            Key::Char(c) if plain && c == "g" => self.pending = true,
            Key::Char(c) if plain && c == "G" => self.on_list(-1, ListState::last),
            Key::Char(c) if plain && c == "j" => self.on_list(1, |l, h, v| l.step(1, h, v)),
            Key::Char(c) if plain && c == "k" => self.on_list(-1, |l, h, v| l.step(-1, h, v)),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("n") => self.on_list(1, |l, h, v| l.step(1, h, v)),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("p") => self.on_list(-1, |l, h, v| l.step(-1, h, v)),
            Key::Down => self.on_list(1, |l, h, v| l.step(1, h, v)),
            Key::Up => self.on_list(-1, |l, h, v| l.step(-1, h, v)),
            Key::PageDown => self.on_list(1, |l, h, v| l.page(1, h, v)),
            Key::PageUp => self.on_list(-1, |l, h, v| l.page(-1, h, v)),
            Key::Home => self.on_list(1, ListState::first),
            Key::End => self.on_list(-1, ListState::last),
            Key::Enter if plain => return self.open_selected(),
            Key::Char(c) if plain && c == "/" => {
                if self.screen_view().filter.is_some() {
                    self.field = Some(Field::Filter);
                }
            }
            Key::Char(c) if plain && c == "?" => self.sheet = Some(0.0),
            Key::Char(c) if plain && c == "f" => return self.fetch(),
            _ => {
                // The screen's own keys; what it does not take goes
                // nowhere, the panes included.
                let reply = self.with_screen(|s, page, row, ctx| s.key(page, row, key, m, ctx));
                #[cfg(test)]
                {
                    self.key_ignored = reply == Reply::Ignored;
                }
                return self.apply(reply);
            }
        }
        Outcome::Handled
    }

    /// The page shown fetches on `f` itself, with what it shows of it
    /// (the Overview's list, the Branches' Fetch button).
    fn fetches_itself(&self) -> bool {
        let page = &self.stacks[self.section.index()].top().page;
        self.section == Section::Branches || (self.section == Section::Overview && *page == Page::List)
    }

    /// Fetch (`f` or a click on the header's sync line), from any section:
    /// the Overview runs it, so its card shows a fetch that cannot run and
    /// one that failed; the header says "fetching…" meanwhile.
    pub(super) fn fetch(&mut self) -> Outcome {
        if self.fetches_itself() {
            // Branches not read yet leaves it to the Overview.
            let reply = self.with_screen(|s, page, row, ctx| s.key(page, row, &Key::Char("f".into()), Mods::default(), ctx));
            if reply != Reply::Ignored {
                return self.apply(reply);
            }
        }
        let i = Section::Overview.index();
        let reply = {
            let f = &self.stacks[i].frames()[0];
            let c = ctx(&self.env, &self.filters[i].text, self.narrow(), &f.list, self.body_size());
            self.screens[i].key(&f.page, None, &Key::Char("f".into()), Mods::default(), &c)
        };
        self.drain(Section::Overview);
        self.apply_in(Section::Overview, reply)
    }

    fn sheet_key(&mut self, key: &Key, m: Mods) -> Outcome {
        if m.cmd {
            return Outcome::Unhandled;
        }
        let step = match key {
            Key::Escape => {
                self.sheet = None;
                return Outcome::Handled;
            }
            Key::Char(c) if c == "?" => {
                self.sheet = None;
                return Outcome::Handled;
            }
            Key::Char(c) if c == "j" => SHEET_ROW,
            Key::Down => SHEET_ROW,
            Key::Char(c) if c == "k" => -SHEET_ROW,
            Key::Up => -SHEET_ROW,
            Key::PageDown => self.sheet_room(),
            Key::Char(c) if c == " " => self.sheet_room(),
            Key::PageUp => -self.sheet_room(),
            Key::Home => f32::NEG_INFINITY,
            Key::End => f32::INFINITY,
            _ => return Outcome::Handled,
        };
        self.scroll_sheet(step);
        Outcome::Handled
    }

    /// The shortcuts sheet's room on screen.
    pub(super) fn sheet_room(&self) -> f32 {
        (body_height(self.window.1) - 2.0 * PAD).max(0.0)
    }

    pub(super) fn scroll_sheet(&mut self, by: f32) {
        let most = (sheet_height(&self.sheet_groups()) - self.sheet_room()).max(0.0);
        if let Some(top) = self.sheet.as_mut() {
            *top = (*top + by).clamp(0.0, most);
        }
    }

    fn field_key(&mut self, field: Field, key: &Key, m: Mods) -> Outcome {
        let plain_cmd = m.cmd && !m.shift && !m.alt && !m.ctrl;
        let own = self.own_filter();
        let input = self.input(field);
        if m.cmd {
            match key {
                Key::Left => input.home(),
                Key::Right => input.end(),
                Key::Backspace => input.delete_to_start(),
                Key::Char(c) if plain_cmd && c.eq_ignore_ascii_case("a") => input.select_all(),
                Key::Char(c) if plain_cmd && c.eq_ignore_ascii_case("v") => return Outcome::Paste,
                // Editing keys stay with the field: they never reach a pane.
                Key::Char(c) if plain_cmd && ["c", "x", "z"].iter().any(|k| c.eq_ignore_ascii_case(k)) => {}
                _ => return Outcome::Unhandled,
            }
            self.edited(field);
            return Outcome::Handled;
        }
        let ctrl = m.ctrl;
        match key {
            // A picker's own filter is the picker: Esc closes both.
            Key::Escape if own => {
                self.leave_field();
                return self.key(&Key::Escape, m);
            }
            Key::Escape => {
                self.leave_field();
                return Outcome::Handled;
            }
            Key::Enter if own => {
                // A page's own filter (a picker): ↩ picks the row it
                // selects, the first one if none.
                self.leave_field();
                self.on_list(1, |l, h, v| {
                    if l.selected.is_none() {
                        l.first(h, v);
                    }
                });
                return self.open_selected();
            }
            Key::Enter => {
                // The filter's ↩ gives the keys to its list, on its first
                // row.
                self.leave_field();
                self.back_to_list();
                self.on_list(1, |l, h, v| {
                    if l.selected.is_none() {
                        l.first(h, v);
                    }
                });
                return Outcome::Handled;
            }
            Key::Down => {
                self.on_list(1, |l, h, v| l.step(1, h, v));
                return Outcome::Handled;
            }
            Key::Up => {
                self.on_list(-1, |l, h, v| l.step(-1, h, v));
                return Outcome::Handled;
            }
            Key::Left => input.left(),
            Key::Right => input.right(),
            Key::Home => input.home(),
            Key::End => input.end(),
            Key::Backspace if m.alt => input.delete_word(),
            Key::Backspace => input.backspace(),
            Key::Delete => input.delete(),
            Key::Char(c) if ctrl && c.eq_ignore_ascii_case("a") => input.home(),
            Key::Char(c) if ctrl && c.eq_ignore_ascii_case("e") => input.end(),
            Key::Char(c) if ctrl && c.eq_ignore_ascii_case("u") => input.delete_to_start(),
            Key::Char(c) if !ctrl => input.insert(c),
            _ => return Outcome::Handled,
        }
        self.edited(field);
        Outcome::Handled
    }

    /// The text of `field` changed: a filter's list may have other rows.
    fn edited(&mut self, field: Field) {
        if field == Field::Filter {
            if self.own_filter() {
                // The page's rows are others now: the first of them.
                self.on_list(1, |l, h, v| l.first(h, v));
                return;
            }
            self.back_to_list();
            let row = self.with_screen(|s, _, _, ctx| s.refiltered(ctx));
            self.on_list(1, |l, h, v| {
                l.selected = row.or(l.selected);
                l.reveal(h, v);
            });
        }
    }

    /// The page shown has a filter of its own (`Screen::own_filter`).
    pub(super) fn own_filter(&self) -> bool {
        let i = self.section.index();
        self.screens[i].own_filter(&self.stacks[i].top().page)
    }

    /// The filter text `page` of section `i` is read with.
    pub(super) fn filter_of(&self, i: usize, page: &Page) -> &str {
        if self.screens[i].own_filter(page) { &self.page_filter.text } else { &self.filters[i].text }
    }

    /// A page shows that was not shown: a page's own filter starts empty.
    pub(super) fn page_changed(&mut self) {
        if !self.own_filter() {
            self.page_filter = Input::default();
        }
    }

    /// The filter is the list's: changed, or left with ↩, over a page on
    /// the list (a commit's diff with the keys), the list comes back first,
    /// as with Esc, so it is the list that is read with the filter (a
    /// screen reads its list again only when the list moves).
    fn back_to_list(&mut self) {
        let stack = &mut self.stacks[self.section.index()];
        while stack.pop() {}
    }

    /// The clipboard's text for the field that asked (`Outcome::Paste`):
    /// its first line in a one-line field, all of it in a screen's.
    pub fn paste(&mut self, text: &str) {
        if let Some(d) = self.dialog.as_mut().filter(|d| d.editing()) {
            d.insert(text);
        } else if let Some(field) = self.field {
            self.input(field).insert(crate::tabs::first_line(text));
            self.edited(field);
        } else if self.screen_editing() {
            self.with_screen(|s, _, _, ctx| s.insert(text, ctx));
        }
    }

    /// Words of voice typing for the field that has the keys: a filter gets
    /// no space at its end, which would be searched for.
    pub fn speak(&mut self, text: &str) {
        let filter = self.field.filter(|_| !self.dialog.as_ref().is_some_and(|d| d.editing()));
        match filter.map(|field| self.input(field)) {
            Some(input) => {
                let text = crate::voice::joined(&input.text[..input.cursor.min(input.anchor)], text);
                self.paste(&text);
            }
            None => self.paste(text),
        }
    }

    /// What an input method is composing; false when no field takes it.
    pub fn preedit(&mut self, text: String) -> bool {
        if self.keys()
            && let Some(d) = self.dialog.as_mut().filter(|d| d.editing())
        {
            d.preedit(text);
            return true;
        }
        match self.field.filter(|_| self.keys()) {
            Some(field) => {
                self.input(field).preedit = text;
                true
            }
            None if self.keys() && self.screen_editing() => {
                self.with_screen(|s, _, _, ctx| s.preedit(text, ctx));
                true
            }
            None => false,
        }
    }

    /// Text an input method committed: typed into the field, or taken key
    /// by key as the letters of the panel.
    pub fn commit(&mut self, text: &str) -> Outcome {
        if self.keys()
            && let Some(d) = self.dialog.as_mut().filter(|d| d.editing())
        {
            d.insert(text);
            return Outcome::Handled;
        }
        if let Some(field) = self.field.filter(|_| self.keys()) {
            let input = self.input(field);
            input.preedit.clear();
            input.insert(text);
            self.edited(field);
            return Outcome::Handled;
        }
        if self.keys() && self.screen_editing() {
            self.with_screen(|s, _, _, ctx| s.insert(text, ctx));
            return Outcome::Handled;
        }
        let mut out = Outcome::Handled;
        for c in text.chars() {
            match self.key(&Key::Char(c.to_string()), Mods::default()) {
                Outcome::Handled | Outcome::Unhandled => {}
                other => out = other,
            }
        }
        out
    }
}
