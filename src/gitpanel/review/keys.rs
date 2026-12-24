use super::*;

/// The keys of the review, for the shortcuts sheet.
pub fn shortcuts() -> Vec<(Vec<String>, String)> {
    let k = |keys: &[&str], what: &str| (keys.iter().map(|s| s.to_string()).collect(), what.to_string());
    vec![
        k(&["n", "p"], "Next / previous file"),
        k(&["]", "["], "Next / previous change"),
        k(&["j", "k", "⌃N", "⌃P"], "Next / previous line"),
        k(&["Space", "⇧Space"], "Page down / up"),
        k(&["PageUp", "PageDown"], "Page up / down"),
        k(&["Home", "End", "⇧G"], "Top / bottom"),
        k(&["←", "→", "h", "l"], "Old or new side (split)"),
        k(&["v"], "Mark file viewed"),
        k(&["c"], "Comment on line, or on the range chosen"),
        k(&["⇧J", "⇧K"], "Choose a range of lines (⇧-click too)"),
        k(&["r"], "Reply to the line's thread  (read again after an error)"),
        k(&["x"], "Resolve the line's thread"),
        k(&["z"], "Show or hide the line's resolved thread (every one of the file elsewhere)"),
        k(&["d"], "Unified / split"),
        k(&["t"], "Filter files"),
        k(&["↩"], "Fold or unfold a directory"),
        k(&["o"], "Open the file on GitHub"),
        k(&["⌘↩"], "Approve"),
        k(&["⇧⌘↩"], "Request changes"),
        k(&["⌥↩"], "Comment"),
        k(&["⌘⌫"], "Discard the pending review"),
        k(&["⌃R"], "Read the review again from GitHub"),
        k(&["Esc"], "Close review"),
    ]
}

impl Review {
    pub fn editing(&self) -> bool {
        (self.composing.is_some() && self.typing) || self.filtering
    }

    // Keys ----------------------------------------------------------------------

    fn field_key(&mut self, key: &Key, m: Mods, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        if m.cmd && *key == Key::Enter && !m.shift && !m.alt && !m.ctrl {
            return self.send(d, ctx);
        }
        if *key == Key::Escape {
            // The draft stays for the next `c` on this line, or `r`.
            self.typing = false;
            self.composing = None;
            return Reply::Handled;
        }
        let Some(k) = self.composing.clone() else {
            return Reply::Handled;
        };
        let wrap = self.wrap.get();
        let d = self.drafts.entry(k).or_default();
        d.wrap = wrap;
        match d.key(key, m) {
            Edit::Paste => Reply::Paste,
            Edit::Ignored if m.cmd => Reply::Ignored,
            _ => Reply::Handled,
        }
    }

    pub fn key(&mut self, key: &Key, m: Mods, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let d = self.own(d);
        let before = self.field_shape();
        let reply = self.key_in(key, m, d, ctx);
        self.settle(d, ctx);
        self.follow_field(before, d, ctx);
        reply
    }

    fn key_in(&mut self, key: &Key, m: Mods, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        if self.filtering {
            return self.filter_key(key, m);
        }
        if self.composing.is_some() && self.typing {
            return self.field_key(key, m, d, ctx);
        }
        let only = |cmd: bool, shift: bool, alt: bool| m == Mods { cmd, shift, alt, ctrl: false };
        if *key == Key::Enter {
            return if only(true, false, false) {
                self.ask(SUBMIT_APPROVE, d, ctx)
            } else if only(true, true, false) {
                self.ask(SUBMIT_CHANGES, d, ctx)
            } else if only(false, false, true) {
                self.ask(SUBMIT_COMMENT, d, ctx)
            } else {
                Reply::Ignored
            };
        }
        if m.cmd {
            return if *key == Key::Backspace && only(true, false, false) { self.ask(DISCARD, d, ctx) } else { Reply::Ignored };
        }
        if m.alt {
            return Reply::Ignored;
        }
        let room = || self.laid(d, ctx).map_or(400.0, |c| c.1);
        match key {
            Key::Down if m.shift => self.extend(1, d, ctx),
            Key::Up if m.shift => self.extend(-1, d, ctx),
            Key::Down => {
                self.anchor = None;
                self.step_line(1, d, ctx);
            }
            Key::Up => {
                self.anchor = None;
                self.step_line(-1, d, ctx);
            }
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("n") => self.step_line(1, d, ctx),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("p") => self.step_line(-1, d, ctx),
            Key::Char(_) if m.ctrl => return Reply::Ignored,
            Key::PageDown => {
                let r = room();
                self.scroll_by(r - 2.0 * STEP, d, ctx);
            }
            Key::PageUp => {
                let r = room();
                self.scroll_by(2.0 * STEP - r, d, ctx);
            }
            Key::Home => self.scroll_by(-1e9, d, ctx),
            Key::End => self.scroll_by(1e9, d, ctx),
            Key::Left | Key::Right => {
                self.left = *key == Key::Left;
                if let Some((c, _, Mode::Split)) = self.laid(d, ctx)
                    && let Some(k) = self.cursor_stop(&c.layout)
                {
                    let layout = Rc::clone(&c.layout);
                    self.set_cursor(&layout, k);
                }
            }
            Key::Char(c) => match c.as_str() {
                "j" => {
                    self.anchor = None;
                    self.step_line(1, d, ctx);
                }
                "k" => {
                    self.anchor = None;
                    self.step_line(-1, d, ctx);
                }
                "J" => self.extend(1, d, ctx),
                "K" => self.extend(-1, d, ctx),
                " " => {
                    let r = room() - 2.0 * STEP;
                    self.scroll_by(if m.shift { -r } else { r }, d, ctx);
                }
                "G" => self.scroll_by(1e9, d, ctx),
                "h" | "l" => return self.key_in(&if c == "h" { Key::Left } else { Key::Right }, Mods::default(), d, ctx),
                "n" => self.step_file(1),
                "p" => self.step_file(-1),
                "]" => self.step_change(1, d, ctx),
                "[" => self.step_change(-1, d, ctx),
                "d" => {
                    self.mode = if self.mode == Mode::Split { Mode::Unified } else { Mode::Split };
                }
                "t" => {
                    self.filtering = true;
                    self.failed = None;
                }
                "v" => {
                    if let Some(p) = self.current.clone() {
                        return self.toggle_viewed(&p, true, d, ctx);
                    }
                }
                "c" => return self.comment(d, ctx),
                "r" => {
                    if self.files.is_none() && self.files_error.is_some() || self.diff.is_none() && self.diff_error.is_some() {
                        self.retry(ctx);
                        return Reply::Handled;
                    }
                    return match self.thread_at_cursor(d, ctx).filter(|t| !t.resolved) {
                        Some(t) => {
                            let id = t.id.clone();
                            self.reply_to(id, ctx)
                        }
                        None => self.refuse("No thread here.", "Move to a line with a thread (j / k), or start one with c."),
                    };
                }
                // A resolved thread on the cursor's line opens or folds;
                // elsewhere every resolved thread of the file does.
                "z" => {
                    match self.thread_at_cursor(d, ctx).filter(|t| t.resolved) {
                        Some(t) => self.toggle_thread(t.id.clone()),
                        None => self.toggle_file_threads(d),
                    }
                    return Reply::Handled;
                }
                "x" => {
                    return match self.thread_at_cursor(d, ctx) {
                        Some(t) => self.resolve(t, ctx),
                        None => self.refuse("No thread here.", "Move to a line with a thread (j / k)."),
                    };
                }
                "o" => {
                    return match (d.map(|d| d.summary.url.clone()), self.current.clone()) {
                        (Some(url), Some(p)) => Reply::Command(Command::OpenUrl(file_url(&url, &p))),
                        _ => Reply::Handled,
                    };
                }
                _ => return Reply::Ignored,
            },
            _ => return Reply::Ignored,
        }
        Reply::Handled
    }

    /// ↩: fold or unfold the directory selected; elsewhere nothing (a
    /// plain Return never submits).
    pub fn enter(&mut self) -> Reply {
        if let Some(Sel::Dir(dir)) = self.sel.clone() {
            self.toggle_dir(&dir);
        }
        Reply::Handled
    }

    /// A click on link or fold `index` of a thread's card in view: a fold
    /// folds or unfolds, a hidden comment shows or hides, a link opens as
    /// the panel opens links.
    pub fn link(&mut self, index: u32, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let d = self.own(d);
        let Some(act) = self.build(d, ctx).links.get(index as usize).cloned() else {
            return Reply::Handled;
        };
        let reply = match act {
            CardAct::Fold(id, n, open) => {
                self.folds.insert((id, n), !open);
                Reply::Handled
            }
            CardAct::Unhide(id, open) => {
                if open {
                    self.unhidden.remove(&id);
                } else {
                    self.unhidden.insert(id);
                }
                Reply::Handled
            }
            CardAct::Link(t) => match d.and_then(|d| super::pull::resolve_link(&t, &d.summary.url, &d.summary.base)) {
                Some(url) => Reply::Command(Command::OpenUrl(url)),
                None => Reply::Handled,
            },
        };
        self.settle(d, ctx);
        reply
    }

    pub fn action(&mut self, index: u8, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let d = self.own(d);
        let before = self.field_shape();
        let reply = self.action_in(index, d, ctx);
        self.settle(d, ctx);
        self.follow_field(before, d, ctx);
        reply
    }

    fn action_in(&mut self, index: u8, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        match index {
            CLOSE => Reply::Command(Command::Back),
            UNIFIED | SPLIT => {
                self.mode = if index == SPLIT { Mode::Split } else { Mode::Unified };
                Reply::Handled
            }
            FILTER => {
                self.filtering = true;
                Reply::Handled
            }
            COMMENT => self.comment(d, ctx),
            VIEWED => match self.current.clone() {
                Some(p) => self.toggle_viewed(&p, true, d, ctx),
                None => Reply::Handled,
            },
            NEXT => {
                self.step_file(1);
                Reply::Handled
            }
            SUBMIT_COMMENT | SUBMIT_CHANGES | SUBMIT_APPROVE | DISCARD => self.ask(index, d, ctx),
            OPEN_FILE => match (d.map(|d| d.summary.url.clone()), self.current.clone()) {
                (Some(url), Some(p)) => Reply::Command(Command::OpenUrl(file_url(&url, &p))),
                _ => Reply::Handled,
            },
            SEND => self.send(d, ctx),
            FIELD => {
                self.typing = self.composing.is_some();
                Reply::Handled
            }
            RETRY | screen::BANNER => {
                self.retry(ctx);
                ctx.github.refresh();
                Reply::Handled
            }
            i if (THREAD..THREAD + 2 * THREADS as u8).contains(&i) => {
                let slot = ((i - THREAD) / 2) as usize;
                let built = self.build(d, ctx);
                let Some(id) = built.threads.get(slot).cloned() else {
                    return Reply::Handled;
                };
                let resolved = d.and_then(|d| d.threads.iter().find(|t| t.id == id)).is_some_and(|t| t.resolved);
                if (i - THREAD).is_multiple_of(2) && resolved {
                    self.toggle_thread(id);
                    Reply::Handled
                } else if (i - THREAD).is_multiple_of(2) {
                    self.reply_to(id, ctx)
                } else {
                    match d.and_then(|d| d.threads.iter().find(|t| t.id == id)) {
                        Some(t) => self.resolve(t, ctx),
                        None => Reply::Handled,
                    }
                }
            }
            i if (TREE..TREE + TREE_SLOTS as u8).contains(&i) || (TREE_BOX..TREE_BOX + TREE_SLOTS as u8).contains(&i) => {
                let boxed = i >= TREE_BOX;
                let slot = (i - if boxed { TREE_BOX } else { TREE }) as usize;
                let built = self.build(d, ctx);
                let entries = self.entries();
                let Some(e) = built.tree.get(slot).and_then(|&k| entries.get(k)).cloned() else {
                    return Reply::Handled;
                };
                match e {
                    Entry::Dir { dir, .. } => {
                        self.sel = Some(Sel::Dir(dir.clone()));
                        self.toggle_dir(&dir);
                        Reply::Handled
                    }
                    Entry::File { index, .. } => {
                        let p = self.files.as_ref().map(|f| f.files[index].path.clone()).unwrap_or_default();
                        if boxed {
                            // A click on the box marks the file, and stays.
                            self.toggle_viewed(&p, false, d, ctx)
                        } else {
                            self.show(&p);
                            Reply::Handled
                        }
                    }
                }
            }
            i if (LINE..LINE + LINE_SLOTS as u8).contains(&i) => {
                let built = self.build(d, ctx);
                // The line clicked gets the cursor; in split mode on the side
                // it had (a click does not say which half; ← → change it).
                if let (Some(&k), Some((c, _, _))) = (built.lines.get((i - LINE) as usize), self.laid(d, ctx)) {
                    let layout = Rc::clone(&c.layout);
                    // ⇧-click: a range from where the cursor was.
                    if !ctx.shift {
                        self.anchor = None;
                    } else if self.anchor.is_none() {
                        self.anchor = self.cursor.map(|(h, l)| (h, l, self.left));
                    }
                    self.set_cursor(&layout, k);
                }
                Reply::Handled
            }
            _ => Reply::Ignored,
        }
    }

    pub fn insert(&mut self, text: &str) {
        if self.filtering {
            self.filter.preedit.clear();
            self.filter.insert(crate::tabs::first_line(text));
        } else if self.typing
            && let Some(k) = self.composing.clone()
        {
            let a = self.drafts.entry(k).or_default();
            a.preedit.clear();
            a.insert(text);
        }
    }

    pub fn preedit(&mut self, text: String) {
        if self.filtering {
            self.filter.preedit = text;
        } else if self.typing
            && let Some(k) = self.composing.clone()
        {
            self.drafts.entry(k).or_default().preedit = text;
        }
    }

    pub fn end_composition(&mut self) -> bool {
        let mut had = !self.filter.preedit.is_empty();
        self.filter.preedit.clear();
        if let Some(a) = self.composing.as_ref().and_then(|k| self.drafts.get_mut(k)) {
            had |= !a.preedit.is_empty();
            a.preedit.clear();
        }
        had
    }

    pub fn leave_field(&mut self) {
        self.typing = false;
        self.filtering = false;
        self.end_composition();
    }
}
