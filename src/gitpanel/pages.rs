//! The page shown: its screen and what it replied, going to a section or
//! a page, and the view drawn from it all.

use super::*;

impl Panel {
    /// The panel is at its narrow width.
    pub(super) fn narrow(&self) -> bool {
        self.window.0 < NARROW_BELOW && !self.expanded
    }

    /// The body's room inside its padding, in points.
    pub(super) fn body_size(&self) -> (f32, f32) {
        let w = match self.mode() {
            Mode::Full => self.window.0,
            _ => width(self.window.0),
        };
        ((w - RAIL_W - 2.0 * PAD).max(0.0), (body_height(self.window.1) - 2.0 * PAD).max(0.0))
    }

    pub(super) fn screen_view(&self) -> ScreenView {
        let i = self.section.index();
        let frame = self.stacks[i].top();
        let c = ctx(&self.env, self.filter_of(i, &frame.page), self.narrow(), &frame.list, self.body_size());
        let mut view = self.screens[i].view(&frame.page, &c);
        // The app's word goes over the screen's own notice while it shows.
        if let Some((strong, text)) = &self.notice {
            view.notice = Some(crate::ui::git::BannerView { strong: strong.clone(), text: text.clone(), action: None });
        }
        view
    }

    /// Run `f` on the current list with its rows' heights and the room
    /// it has; the selection then moves on, in direction `dir`, past rows
    /// that cannot be selected.
    /// A list with a row of its own to open on (`Screen::first_row`: the
    /// current branch, HEAD) opens with it selected, so the action bar is
    /// for what shows selected.
    pub(super) fn ensure_selection(&mut self) {
        if !self.open || self.dialog.is_some() {
            return;
        }
        let i = self.section.index();
        if self.stacks[i].top().list.selected.is_some() {
            return;
        }
        let view = self.screen_view();
        if !has_list(&view) {
            return;
        }
        let st = stops(&view);
        let want = self.with_screen(|s, page, _, ctx| s.first_row(page, ctx));
        if let Some(row) = want.filter(|&r| st.get(r).copied().unwrap_or(false)) {
            self.on_list(1, |l, h, v| l.select(row, h, v));
        }
    }

    /// The page under the one shown, if there is one: a list reads what it
    /// missed meanwhile, as when it moves.
    pub(super) fn go_back(&mut self, section: Section) -> bool {
        let any = self.stacks[section.index()].pop();
        if any {
            self.with_section(section, |s, page, row, ctx| s.moved(page, row, ctx));
        }
        any
    }

    pub(super) fn on_list(&mut self, dir: isize, f: impl FnOnce(&mut ListState, &[f32], f32)) {
        let view = self.screen_view();
        let (h, room, stops) = (heights(&view), list_height(self.window.1, &view), stops(&view));
        let list = &mut self.stacks[self.section.index()].top_mut().list;
        f(list, &h, room);
        list.settle(dir, &stops, &h, room);
        self.with_screen(|s, page, row, ctx| s.moved(page, row, ctx));
    }

    /// The current screen with its page, selected row and context.
    pub(super) fn with_screen<R>(&mut self, f: impl FnOnce(&mut dyn Screen, &Page, Option<usize>, &Ctx) -> R) -> R {
        self.with_section(self.section, f)
    }

    /// The screen of `section` with its page, selected row and context;
    /// the jobs it asks for are submitted after.
    pub(super) fn with_section<R>(&mut self, section: Section, f: impl FnOnce(&mut dyn Screen, &Page, Option<usize>, &Ctx) -> R) -> R {
        let (narrow, size) = (self.narrow(), self.body_size());
        self.env.here = self.open && section == self.section;
        let i = section.index();
        let frame = self.stacks[i].top();
        let r = {
            let filter = if self.screens[i].own_filter(&frame.page) { &self.page_filter.text } else { &self.filters[i].text };
            let c = ctx(&self.env, filter, narrow, &frame.list, size);
            f(self.screens[i].as_mut(), &frame.page, frame.list.selected, &c)
        };
        self.drain(section);
        r
    }

    pub(super) fn apply(&mut self, reply: Reply) -> Outcome {
        self.apply_in(self.section, reply)
    }

    /// Do what the screen of `section` replied.
    pub(super) fn apply_in(&mut self, section: Section, reply: Reply) -> Outcome {
        match reply {
            Reply::Ignored | Reply::Handled => {}
            Reply::Push(page) => {
                self.screens[section.index()].close_menu();
                // A picker (a page with its own filter) opens typing into
                // its filter: letters filter, ↑ ↓ move, ↩ picks.
                let picker = self.screens[section.index()].own_filter(&page);
                self.stacks[section.index()].push(page);
                if picker && section == self.section {
                    self.page_filter = Input::default();
                    self.field = Some(Field::Filter);
                }
            }
            Reply::Turn(page) => {
                self.stacks[section.index()].top_mut().page = page;
                self.list_follows_page(section);
            }
            Reply::Confirm(d) => {
                self.leave_field();
                self.dialog = Some(d);
                self.dialog_section = section;
            }
            Reply::Command(Command::InitRepo) => self.init_repo(),
            Reply::Command(Command::Retry) => {
                // `r`: GitHub too (the attention rows, the branch chips),
                // not only the status.
                self.env.github.refresh();
                self.refresh();
                self.github_jobs();
                self.sync_running();
            }
            Reply::Command(Command::OpenUrl(url)) => return Outcome::OpenUrl(url),
            // A SHA or a link, some read from GitHub: one line.
            Reply::Command(Command::Copy(text)) => return Outcome::Copy(one_line(&text)),
            Reply::Command(Command::CopyLines(text, what)) => {
                self.notify("Copied:", &what);
                return Outcome::Copy(text.chars().filter(|&c| !c.is_control() || c == '\n' || c == '\t').collect());
            }
            Reply::Command(Command::TypeAtPrompt(text)) => {
                self.blur();
                return Outcome::TypeAtPrompt(one_line(&text));
            }
            Reply::Command(Command::Back) => {
                self.screens[section.index()].close_menu();
                self.go_back(section);
            }
            Reply::Command(Command::Review(ask)) => {
                // The page of a review that goes has nothing to show.
                if matches!(ask, findings::Ask::Dismiss(_)) {
                    while self.stacks[section.index()].pop() {}
                }
                return Outcome::Review(ask);
            }
            Reply::Command(Command::Show(to, page)) => {
                self.go(to);
                if self.stacks[to.index()].top().page != page {
                    self.stacks[to.index()] = Stack::default();
                    self.stacks[to.index()].push(page);
                    self.with_section(to, |sc, page, _, ctx| sc.shown(page, ctx));
                }
            }
            Reply::Paste => return Outcome::Paste,
            Reply::Select(row) => {
                let i = section.index();
                self.stacks[i].frames_mut()[0].list.selected = Some(row);
                if section == self.section && self.stacks[i].depth() == 1 {
                    self.on_list(1, |l, h, v| l.reveal(h, v));
                }
            }
        }
        Outcome::Handled
    }

    /// The dialog was confirmed: its screen is told. Not by a key held
    /// down: its first press may have opened the dialog (or a job's
    /// answer did while it was held), so only a fresh press or a click
    /// confirms; the dialog stays open.
    pub(super) fn confirm(&mut self, tag: String, check: bool, radio: usize, text: String) -> Outcome {
        if self.repeating {
            return Outcome::Handled;
        }
        self.dialog = None;
        let s = self.dialog_section;
        let reply = self.with_section(s, |sc, _, _, ctx| sc.confirmed(&tag, check, radio, &text, ctx));
        self.apply_in(s, reply)
    }

    /// The page shown wants the whole window (a pull request's review):
    /// the panel spreads over it while that page shows, and goes back to
    /// the width it had when it is left (Esc, another section, another
    /// repository).
    pub(super) fn sync_full(&mut self) {
        self.page_changed();
        let i = self.section.index();
        let want = self.open && self.screens[i].full(&self.stacks[i].top().page);
        match (want, self.full_restore) {
            (true, None) => {
                self.full_restore = Some(self.expanded);
                self.expanded = true;
            }
            (false, Some(before)) => {
                self.full_restore = None;
                self.expanded = before;
            }
            _ => {}
        }
    }

    /// The section shown.
    pub fn section(&self) -> Section {
        self.section
    }

    /// Go to `section`, as `g` and its letter or a click on the rail do.
    pub fn go(&mut self, section: Section) {
        let other = self.section != section;
        if other {
            self.close_menus();
        }
        self.section = section;
        self.pending = false;
        self.leave_field();
        if other && self.open {
            self.with_section(section, |sc, page, _, ctx| sc.shown(page, ctx));
        }
        self.sync_full();
        self.ensure_selection();
    }

    /// Open the selected row (↩).
    pub(super) fn open_selected(&mut self) -> Outcome {
        // A page that is not a list of pages to open takes ↩ itself.
        let reply = self.with_screen(|s, page, row, ctx| s.enter(page, row, ctx));
        if reply != Reply::Ignored {
            return self.apply(reply);
        }
        let Some(row) = self.stacks[self.section.index()].top().list.selected else {
            return Outcome::Handled;
        };
        self.open_row(row)
    }

    pub(super) fn open_row(&mut self, row: usize) -> Outcome {
        if let Some(page) = self.with_screen(|s, page, _, ctx| s.open(page, row, ctx)) {
            self.screens[self.section.index()].close_menu();
            self.stacks[self.section.index()].push(page);
        }
        Outcome::Handled
    }

    /// The sheet's groups: the keys every section has, then each screen's.
    pub(super) fn sheet_groups(&self) -> Vec<SheetGroup> {
        let k = |keys: &[&str], what: &str| (keys.iter().map(|s| s.to_string()).collect::<Vec<_>>(), what.to_string());
        let mut groups = vec![
            SheetGroup {
                title: "Everywhere".into(),
                rows: vec![
                    k(&["⇧⌘G"], "Show or hide the Git panel"),
                    k(&["⇧⌘\\"], "Expand or collapse the panel"),
                    k(&["g", "o"], "Overview"),
                    k(&["g", "p"], "Pull requests"),
                    k(&["g", "c"], "Commits"),
                    k(&["g", "b"], "Branches"),
                    k(&["g", "r"], "Review: what agents found"),
                    k(&["?"], "This sheet"),
                    k(&["Esc"], "Back, then keys to the terminal"),
                ],
            },
            SheetGroup {
                title: "Lists".into(),
                rows: vec![
                    k(&["j"], "Next row  (or ↓)"),
                    k(&["k"], "Previous row  (or ↑)"),
                    k(&["g", "g"], "First row"),
                    k(&["⇧G"], "Last row"),
                    k(&["PageUp", "PageDown"], "A page up / down"),
                    k(&["Home", "End"], "First / last row"),
                    k(&["↩"], "Open  (or a double click)"),
                    k(&["Esc"], "Back"),
                    k(&["/"], "Filter the list"),
                    k(&["f"], "Fetch  (or a click on the sync line)"),
                    k(&["⌘↩"], "Start a repository, where there is none"),
                ],
            },
            SheetGroup {
                title: "In a field".into(),
                rows: vec![
                    k(&["↑", "↓"], "Move in the list"),
                    k(&["↩"], "To the list"),
                    k(&["⌃A", "⌃E"], "Start / end of the text"),
                    k(&["⌃U", "⌘⌫"], "Delete to the start"),
                    k(&["⌥⌫"], "Delete a word"),
                    k(&["Esc"], "Leave the field"),
                ],
            },
            SheetGroup {
                title: "Dialogs".into(),
                rows: vec![
                    k(&["Esc"], "Cancel (focused first)"),
                    k(&["Tab"], "Next control"),
                    k(&["↑", "↓"], "Choose an option"),
                    k(&["Space"], "Tick the box, or press the focused button"),
                    k(&["⌘↩"], "Confirm a merge or an approval"),
                    k(&["⇧⌘↩"], "Confirm requesting changes"),
                    k(&["⌥↩"], "Confirm a review that only comments"),
                    k(&["⌘⌫"], "Confirm a delete"),
                    k(&["⌥⌘P"], "Confirm a force push"),
                ],
            },
        ];
        // The screen shown first, before what works everywhere; the other
        // screens after.
        let mut first = Vec::new();
        for s in Section::ALL {
            let mut own = Vec::new();
            let rows = self.screens[s.index()].shortcuts();
            if !rows.is_empty() {
                own.push(SheetGroup { title: s.title().into(), rows });
            }
            for (title, rows) in self.screens[s.index()].more_shortcuts() {
                own.push(SheetGroup { title, rows });
            }
            // The page on top before the list under it.
            let top = self.screens[s.index()].sheet_first(&self.stacks[s.index()].top().page);
            if let Some(at) = top.and_then(|t| own.iter().position(|g| g.title == t)) {
                let g = own.remove(at);
                own.insert(0, g);
            }
            if s == self.section {
                first = own;
            } else {
                groups.extend(own);
            }
        }
        first.extend(groups);
        sheet_wrap(&mut first, self.body_size().0, self.env.mono);
        first
    }

    /// The footer's hints: the dialog's, the sheet's or the field's keys
    /// while one is open, else the screen's.
    fn footer(&self, screen: &ScreenView) -> Vec<Hint> {
        if let Some(d) = &self.dialog {
            return vec![Hint::new(&["Tab"], "next"), Hint::new(&["Esc"], "cancel"), Hint::new(&[d.shortcut.keys()], &d.confirm.to_lowercase())];
        }
        if self.sheet.is_some() {
            return vec![Hint::new(&["j", "k"], "scroll"), Hint::new(&["?"], "close"), Hint::new(&["Esc"], "close")];
        }
        match self.field.filter(|_| self.focused) {
            Some(Field::Filter) => vec![Hint::new(&["↑", "↓"], "move"), Hint::new(&["↩"], "to the list"), Hint::new(&["Esc"], "leave the field")],
            None => screen.footer.clone(),
        }
    }

    /// What `ui` draws, at `scale` pixels per point.
    pub fn view(&self, scale: f32) -> GitView {
        #[cfg(test)]
        VIEWS.with(|n| n.set(n.get() + 1));
        let (w, _) = self.window;
        let mode = self.mode();
        let width = match mode {
            Mode::Full => w,
            _ => width(w),
        };
        let screen = self.screen_view();
        let i = self.section.index();
        let frame = self.stacks[i].top();
        let mut list = frame.list.clone();
        let (h, room) = (heights(&screen), list_height(self.window.1, &screen));
        list.clamp(&h, room);
        list.settle(1, &stops(&screen), &h, room);
        let now = SystemTime::now();
        let status = self.env.git.status.as_ref().filter(|_| self.env.repo.root.is_some());
        // The branch as read, else as the status bar has it.
        let branch = match status.map(|st| &st.head) {
            Some(nyx_git::Head::Branch { name, .. }) => Some(name.clone()),
            Some(nyx_git::Head::Detached { sha }) => Some(sha[..sha.len().min(7)].to_string()),
            None => self.env.repo.branch.clone().filter(|_| self.env.repo.root.is_some()),
        };
        let field = self.field.filter(|_| self.focused);
        let groups = self.sheet.map(|_| self.sheet_groups());
        GitView {
            width: (width * scale).round(),
            docked: (self.docked() * scale).round(),
            mode,
            focused: self.focused,
            repo: self.env.repo.name(),
            branch,
            sync: status.map(|st| crate::ui::git::SyncView { fetching: self.env.git.running(worker::REMOTE) == Some("fetch"), ..shared::sync_view(st, now) }),
            expanded: self.expanded,
            filter: screen.filter.as_ref().map(|hint| if self.own_filter() { &self.page_filter } else { &self.filters[i] }.view(field == Some(Field::Filter), hint)),
            section: self.section,
            pending: self.pending,
            depth: self.stacks[i].depth(),
            footer: self.footer(&screen),
            selected: list.selected,
            top: list.top,
            screen,
            sheet: groups.map(|groups| SheetView { top: self.sheet.unwrap_or(0.0), groups }),
            dialog: self.dialog.as_ref().map(Dialog::view),
            off: self.off_sections(),
            bar_more: self.bar_more,
        }
    }

    /// Sections with nothing to show: all of them outside a repository,
    /// the pull requests off GitHub.
    fn off_sections(&self) -> Vec<Section> {
        // Outside a repository every section is off alike, the Overview
        // too: each says "Not a Git repository".
        if self.env.repo.dir.is_some() && self.env.repo.root.is_none() {
            return Section::ALL.to_vec();
        }
        match self.env.github.access {
            github::Access::NotGitHub | github::Access::GhMissing => vec![Section::PullRequests],
            _ => Vec::new(),
        }
    }
}
