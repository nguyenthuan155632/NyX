use super::*;

impl Pull {
    /// A click on control `code` (`item_code`, `MENU_CODE`).
    pub fn item(&mut self, code: u32, ctx: &Ctx) -> Reply {
        if self.detail().is_none() {
            return Reply::Handled;
        }
        if code >= MENU_CODE {
            return self.menu_pick((code - MENU_CODE) as usize, ctx);
        }
        if code == ASK_CODE {
            return self.toggle_asking(ctx);
        }
        if (PICK_CODE..PICK_CODE + 10).contains(&code) {
            if let Some(a) = self.asking.as_mut() {
                a.selected = (code - PICK_CODE) as usize;
            }
            return self.request_selected(ctx);
        }
        let Some(k) = ((code >> 8) as usize).checked_sub(1) else {
            return Reply::Ignored;
        };
        let Some(stop) = self.laid(ctx).and_then(|l| l.stops.get(k).map(|s| s.0.clone())) else {
            return Reply::Handled;
        };
        self.stop = Some(k);
        let control = code & 0xFF;
        match (control, stop) {
            (C_REPLY, Stop::Thread { id, .. }) => match self.thread_target(&id) {
                Some(t) => self.compose(t),
                None => Reply::Handled,
            },
            (C_RESOLVE, Stop::Thread { .. }) => self.resolve(ctx),
            (C_FOLD, Stop::Thread { id, .. }) => self.toggle_thread(&id),
            (C_EDIT, Stop::Comment { id, kind, .. }) => self.compose(Target::Edit { id, kind }),
            (C_QUOTE, Stop::Comment { id, thread, .. }) => self.quote(&id, thread.as_deref()),
            (C_REREQUEST, Stop::Reviewer(h)) => self.request(&h, ctx),
            (C_UNREQUEST, Stop::Reviewer(h)) => self.ask_unrequest(&h),
            (C_DELETE, Stop::Comment { .. }) => self.ask_delete(ctx),
            (C_PICK, Stop::Comment { id, .. }) => {
                self.toggle_picker(Some(id));
                Reply::Handled
            }
            (C_UNPICK, _) => {
                self.toggle_picker(None);
                Reply::Handled
            }
            (C_LOG, Stop::Check { .. }) => self.show_log(ctx),
            (C_UNLOG, _) => {
                self.log = None;
                self.rev += 1;
                Reply::Handled
            }
            (C_RERUN_FAILED, Stop::Check { .. }) => self.ask_rerun(true, ctx),
            (C_RERUN, Stop::Check { .. }) => self.ask_rerun(false, ctx),
            (c, Stop::Comment { id, .. }) if (C_REACT..C_REACT + 8).contains(&c) => self.react(&id, ReactionContent::ALL[(c - C_REACT) as usize], ctx),
            _ => Reply::Handled,
        }
    }

    pub fn key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        self.copied = None;
        if self.asking.as_ref().is_some_and(|a| a.typing) {
            return self.asking_key(key, m, ctx);
        }
        if self.editing() {
            return self.field_key(key, m, ctx);
        }
        if *key == Key::Char("A".into()) && !m.cmd && !m.alt && !m.ctrl {
            return self.toggle_asking(ctx);
        }
        if m.cmd {
            if *key != Key::Enter || m.shift || m.alt || m.ctrl {
                return Reply::Ignored;
            }
            // While the reply box shows (its draft kept by Esc), ⌘↩ is its
            // Send, as its button says: the merge box is not even on
            // screen. Else ⌘↩ asks to merge; never plain Return. A send
            // closes the box at once: ⌘↩ pressed again while it is on its
            // way (twice by habit) is not taken as a merge.
            if self.reply.is_some() {
                return self.send(ctx);
            }
            if self.number.is_some_and(|n| self.sending.iter().any(|k| k.0 == n)) {
                return Reply::Handled;
            }
            return self.ask_merge();
        }
        if m.alt || m.ctrl {
            return Reply::Ignored;
        }
        if *key == Key::Char("R".into()) {
            return self.open_review(None);
        }
        // The ⋯ menu has the moving keys while it is open.
        if let (Some(sel), Some(d)) = (self.menu, self.detail()) {
            let entries = self.menu_now(d, ctx);
            let n = entries.len().max(1) as isize;
            let step = match key {
                Key::Down | Key::Tab => Some(1),
                Key::Up => Some(-1),
                Key::Char(c) if c == "j" => Some(1),
                Key::Char(c) if c == "k" => Some(-1),
                _ => None,
            };
            if let Some(by) = step {
                // To the next entry that is on, past those that are off.
                let mut at = sel as isize;
                for _ in 0..n {
                    at = (at + by).rem_euclid(n);
                    if entries.get(at as usize).is_some_and(|e| e.3.is_none()) {
                        break;
                    }
                }
                self.menu = Some(at as usize);
                self.rev += 1;
                return Reply::Handled;
            }
            if *key == Key::Char(".".into()) {
                self.toggle_menu(ctx);
                return Reply::Handled;
            }
            // Another key closes it and goes on.
            self.menu = None;
            self.rev += 1;
        }
        // The picker takes its digits: one reaction each, once per press.
        if let Some(id) = self.picker.clone()
            && let Key::Char(c) = key
            && let Some(i) = c.parse::<usize>().ok().filter(|i| (1..=8).contains(i))
        {
            return self.react(&id, ReactionContent::ALL[i - 1], ctx);
        }
        // The links and folds of the bodies: Tab and ⇧Tab move between
        // them in reading order; Space folds the selected fold, `y` copies
        // the selected link.
        if *key == Key::Tab && !self.merge_focus {
            self.next_inner(if m.shift { -1 } else { 1 }, ctx);
            return Reply::Handled;
        }
        if let Some(i) = self.inner
            && let Some(s) = self.laid(ctx).and_then(|l| l.inner.get(i).cloned())
        {
            match (key, &s.act) {
                (Key::Char(c), Inner::Fold(..) | Inner::Unhide(..)) if c == " " => return self.act(i, ctx),
                (Key::Char(c), Inner::Link(l)) if c == "y" => {
                    return match self.pr().and_then(|p| resolve_link(l, &p.url, &p.base)) {
                        Some(url) => Reply::Command(Command::Copy(url)),
                        None => Reply::Handled,
                    };
                }
                _ => {}
            }
        }
        let room = || self.room(ctx, self.banner(ctx).is_some());
        match key {
            Key::Left | Key::Right | Key::Tab if self.merge_focus => {
                self.method_step(if *key == Key::Left || (*key == Key::Tab && m.shift) { -1 } else { 1 });
                Reply::Handled
            }
            Key::Down => {
                self.step(1, ctx);
                Reply::Handled
            }
            Key::Up => {
                self.step(-1, ctx);
                Reply::Handled
            }
            Key::PageDown | Key::PageUp => {
                let r = room();
                self.scroll(if *key == Key::PageDown { r - STEP } else { STEP - r }, ctx);
                Reply::Handled
            }
            Key::Backspace if !m.shift => match self.stop_at(ctx) {
                Some(Stop::Reviewer(h)) => self.ask_unrequest(&h),
                _ => self.ask_delete(ctx),
            },
            Key::Home => {
                self.scroll = 0.0;
                self.stop = None;
                self.inner = None;
                Reply::Handled
            }
            Key::End => {
                self.scroll = f32::MAX;
                self.scroll(0.0, ctx);
                self.stop = None;
                self.inner = None;
                Reply::Handled
            }
            Key::Char(c) => match c.as_str() {
                "j" => {
                    self.step(1, ctx);
                    Reply::Handled
                }
                "k" => {
                    self.step(-1, ctx);
                    Reply::Handled
                }
                " " => {
                    // On a resolved or outdated thread, Space opens or
                    // folds it; elsewhere it goes down a page.
                    if let Some(id) = self.foldable_at(ctx) {
                        return self.toggle_thread(&id);
                    }
                    let r = room();
                    self.scroll(r - STEP, ctx);
                    Reply::Handled
                }
                "z" => self.toggle_all_threads(),
                "G" => self.key(&Key::End, Mods::default(), ctx),
                "]" | "[" => {
                    let at = self.tab.index() as isize + if c == "]" { 1 } else { -1 };
                    self.set_tab(Tab::ALL[at.rem_euclid(4) as usize], ctx);
                    Reply::Handled
                }
                "m" => {
                    self.merge_focus = !self.merge_focus && self.detail().is_some_and(|d| d.summary.state.is_open());
                    Reply::Handled
                }
                "r" => {
                    if self.detail().is_none() {
                        self.clear_failed();
                        self.load(ctx);
                        return Reply::Handled;
                    }
                    let target = match self.stop_at(ctx) {
                        Some(Stop::Thread { id, who, path, resolved: false }) => Target::Thread { id, who, path },
                        Some(Stop::Comment { thread: Some(t), .. }) => self.thread_target(&t).unwrap_or(Target::Comment),
                        _ => Target::Comment,
                    };
                    self.compose(target)
                }
                "x" => self.resolve(ctx),
                "e" => self.edit(ctx),
                "a" => match self.stop_at(ctx) {
                    Some(Stop::Reviewer(h)) => self.request(&h, ctx),
                    _ => Reply::Handled,
                },
                "q" => match self.selected_comment(ctx) {
                    Some((id, _, thread)) => self.quote(&id, thread.as_deref()),
                    None => Reply::Handled,
                },
                "l" if matches!(self.stop_at(ctx), Some(Stop::Check { .. })) => self.show_log(ctx),
                "u" if matches!(self.stop_at(ctx), Some(Stop::Check { .. })) => self.ask_rerun(true, ctx),
                "U" if matches!(self.stop_at(ctx), Some(Stop::Check { .. })) => self.ask_rerun(false, ctx),
                "t" => self.compose(Target::Title),
                "+" => {
                    let id = self.selected_comment(ctx).map(|c| c.0);
                    match id {
                        Some(id) if self.detail().and_then(|d| find_comment(d, &id)).is_some_and(|c| c.2.can_react) => self.toggle_picker(Some(id)),
                        Some(_) => {
                            if let Some(n) = self.number {
                                self.fail(n, "No reaction.", "GitHub does not take reactions here from this account.".into());
                            }
                        }
                        None => {}
                    }
                    Reply::Handled
                }
                "." => {
                    self.toggle_menu(ctx);
                    Reply::Handled
                }
                "o" | "y" => {
                    // `y` on a check copies the check's link, and says so.
                    if c == "y"
                        && let Some(Stop::Check { url: Some(url), .. }) = self.stop_at(ctx)
                    {
                        self.copied = Some("copied the check's link".into());
                        return Reply::Command(Command::Copy(url));
                    }
                    // `y` on a commit copies its SHA.
                    if c == "y"
                        && let Some(Stop::Commit(sha)) = self.stop_at(ctx)
                    {
                        self.copied = Some(format!("copied {}", &sha[..sha.len().min(7)]));
                        return Reply::Command(Command::Copy(sha));
                    }
                    let Some(url) = self.pr().map(|p| p.url.clone()) else {
                        return Reply::Handled;
                    };
                    if c == "y" {
                        self.copied = Some("copied the link".into());
                    }
                    Reply::Command(if c == "o" { Command::OpenUrl(url) } else { Command::Copy(url) })
                }
                _ => Reply::Ignored,
            },
            _ => Reply::Ignored,
        }
    }

    pub fn action(&mut self, index: u8, ctx: &Ctx) -> Reply {
        if self.detail().is_none() {
            // The notice's one button: back when not found, else Retry.
            return match &self.error {
                Some(Error::NotFound(_)) => Reply::Command(Command::Back),
                _ => {
                    self.load(ctx);
                    Reply::Handled
                }
            };
        }
        match index {
            BACK => Reply::Command(Command::Back),
            REVIEW => self.open_review(None),
            GITHUB => match self.pr() {
                Some(p) => Reply::Command(Command::OpenUrl(p.url.clone())),
                None => Reply::Handled,
            },
            i if (TAB..TAB + 4).contains(&i) => {
                self.set_tab(Tab::ALL[(i - TAB) as usize], ctx);
                Reply::Handled
            }
            i if (METHOD..METHOD + 3).contains(&i) => {
                if let Some(m) = self.detail().map(|d| merge_box(d)).and_then(|mb| mb.methods.get((i - METHOD) as usize).cloned())
                    && m.available
                {
                    self.method = Some(m.method);
                }
                self.merge_focus = true;
                Reply::Handled
            }
            MERGE | AUTO => self.ask_merge(),
            EXPAND => {
                self.merge_focus = self.detail().is_some_and(|d| d.summary.state.is_open());
                Reply::Handled
            }
            READY => match self.detail().cloned() {
                Some(d) if d.summary.state == PrState::Draft && d.body_meta.can_update => self.ask_change(&d, PrChange::Ready),
                Some(d) if d.summary.state == PrState::Draft => {
                    self.fail(d.summary.number, "Not available.", "Only its author and the repository's writers can.".into());
                    Reply::Handled
                }
                _ => Reply::Handled,
            },
            ALL_CHECKS => self.toggle_all_checks(ctx),
            SEND => self.send(ctx),
            COMPOSE => self.compose(Target::Comment),
            MORE => {
                self.toggle_menu(ctx);
                Reply::Handled
            }
            CANCEL => {
                // The field goes; its draft stays for the next time.
                self.typing = false;
                self.reply = None;
                self.rev += 1;
                Reply::Handled
            }
            FIELD => {
                self.typing = true;
                Reply::Handled
            }
            RETRY => {
                if self.files_error.as_ref().is_some_and(|e| Some(e.0) == self.number) {
                    self.files_error = None;
                    self.rev += 1;
                }
                self.load_files(ctx);
                Reply::Handled
            }
            screen::BANNER => {
                self.load(ctx);
                Reply::Handled
            }
            i if i >= ITEM => {
                self.stop = Some((i - ITEM) as usize);
                if let Some(laid) = self.laid(ctx) {
                    let room = self.room(ctx, self.banner(ctx).is_some());
                    if let Some(&(_, r)) = laid.stops.get((i - ITEM) as usize) {
                        self.reveal(&laid, r, room);
                    }
                }
                match self.stop_at(ctx) {
                    Some(Stop::Check { url: Some(_), .. } | Stop::File(_) | Stop::AllChecks | Stop::CheckGroup(_)) => self.enter(ctx),
                    // A click on a resolved or outdated thread's place opens
                    // or folds it.
                    Some(Stop::Thread { id, .. }) if self.foldable_at(ctx).is_some() => self.toggle_thread(&id),
                    _ => Reply::Handled,
                }
            }
            _ => Reply::Ignored,
        }
    }
}

/// The keys of a pull request's page, for the shortcuts sheet.
pub fn shortcuts() -> Vec<(Vec<String>, String)> {
    let k = |keys: &[&str], what: &str| (keys.iter().map(|s| s.to_string()).collect(), what.to_string());
    vec![
        k(&["j", "k"], "Scroll, stopping on checks, threads, commits and files"),
        k(&["Space"], "Page down  (on a fold or a link: open it)"),
        k(&["PageUp", "PageDown"], "Page up / down"),
        k(&["Home", "End", "⇧G"], "Top / bottom of the page"),
        k(&["[", "]"], "Previous / next tab"),
        k(&["↩"], "Open the check's page or the commit, review the file, or reply in the thread"),
        k(&["Tab", "⇧Tab"], "Next / previous link or fold in the bodies"),
        k(&["↩"], "Follow the link, or open or shut the fold"),
        k(&["⇧R"], "Review the changes"),
        k(&["m"], "Open or fold the merge box  (← → or Tab choose how)"),
        k(&["⌘↩"], "Merge, or auto-merge on / off (asks first; not on a draft or a blocked one)"),
        k(&["r"], "Comment, or reply in the thread  (⌘↩ sends, Esc keeps the draft)"),
        k(&["x"], "Resolve or unresolve the thread"),
        k(&["z"], "Show or hide every resolved and outdated thread  (↩ or Space one)"),
        k(&["q"], "Quote the selected comment in a reply"),
        k(&["⇧A"], "Request a review (type a name, ⌘↩ asks)"),
        k(&["a"], "Re-request the selected reviewer's review"),
        k(&["e"], "Edit the selected comment or description"),
        k(&["⌫"], "Delete the selected comment, or a reviewer's request (asks first)"),
        k(&["+"], "React to the selected comment  (1–8 pick)"),
        k(&["t"], "Edit the title"),
        k(&["."], "More: title, draft, ready, close, reopen"),
        k(&["l"], "The selected failed check's log"),
        k(&["u", "⇧U"], "Re-run its failed jobs / all jobs (asks first)"),
        k(&["c"], "Check out branch"),
        k(&["o"], "Open on GitHub"),
        k(&["y"], "Copy link  (of the check or the link selected; a commit's SHA)"),
        k(&["⌃R"], "Read the page again from GitHub  (or ↻ in the header)"),
    ]
}
