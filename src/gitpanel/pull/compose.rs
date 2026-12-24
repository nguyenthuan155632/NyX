use super::*;

impl Pull {
    pub fn editing(&self) -> bool {
        (self.reply.is_some() && self.typing) || self.asking.as_ref().is_some_and(|a| a.typing)
    }

    /// The draft's key: this pull request and the reply's target.
    pub(super) fn draft_key(&self) -> Option<(u32, String)> {
        Some((self.number?, self.reply.as_ref()?.key()))
    }

    pub(super) fn draft(&self) -> Option<&TextArea> {
        self.draft_key().and_then(|k| self.drafts.get(&k))
    }

    fn draft_mut(&mut self) -> Option<&mut TextArea> {
        let key = self.draft_key()?;
        Some(self.drafts.entry(key).or_default())
    }

    /// The reply being written is on its way.
    pub(super) fn sending_this(&self) -> bool {
        self.draft_key().is_some_and(|k| self.sending.contains(&k))
    }

    /// Characters a row of the reply field holds: it wraps there (the
    /// interface font, 12.5 points, in the dock's padding).
    pub(super) fn field_cols(ctx: &Ctx) -> super::textarea::Wrap {
        super::textarea::ui_wrap(ctx.width - 2.0 * 12.0, 12.5)
    }

    /// Rows of the reply field: its text's, wrapped, from 3 up to
    /// `FIELD_MAX`; past that it scrolls.
    pub(super) fn field_rows(&self, ctx: &Ctx) -> usize {
        self.draft().map_or(1, |d| d.rows_wrapped(Self::field_cols(ctx))).clamp(FIELD_MIN, FIELD_MAX)
    }

    /// The rows' room: the body less the banner and the dock.
    pub(super) fn room(&self, ctx: &Ctx, banner: bool) -> f32 {
        let dock = self.dock(ctx).map_or(0.0, |d| d.height() + GAP);
        (ctx.room - dock - if banner { BANNER_H + GAP } else { 0.0 }).max(0.0)
    }

    /// Why the last key, click or write on this pull request did nothing,
    /// over the page for a moment (`ScreenView::notice`).
    pub(super) fn notice(&self) -> Option<BannerView> {
        self.failed.as_ref().filter(|f| Some(f.0) == self.number).map(|(_, strong, why)| BannerView { strong: strong.clone(), text: why.clone(), action: None })
    }

    /// A key or a click came: the notice goes.
    pub fn dismiss(&mut self) {
        self.clear_failed();
    }

    pub(super) fn banner(&self, ctx: &Ctx) -> Option<BannerView> {
        let loaded = self.number.and_then(|n| self.details.get(&n))?;
        match &self.error {
            Some(Error::Offline(_) | Error::TimedOut) => {
                let age = super::shared::ago(super::shared::age(loaded.at, ctx.now));
                Some(screen::offline("this pull request", if age == "just now" { "a moment ago" } else { &age }))
            }
            Some(Error::RateLimited(m)) => Some(BannerView { strong: "Rate limited.".into(), text: m.clone(), action: Some(button("Retry", Some("r"), ButtonKind::Default)) }),
            Some(e) => Some(BannerView { strong: "Not updated.".into(), text: e.to_string(), action: None }),
            None => None,
        }
    }

    /// Write a reply to `target`: its draft comes back if there is one.
    /// An edit starts from the text as GitHub has it.
    pub(super) fn compose(&mut self, target: Target) -> Reply {
        let Some(d) = self.detail().cloned() else {
            return Reply::Handled;
        };
        let start = match &target {
            Target::Edit { id, .. } => match find_comment(&d, id) {
                Some((_, _, meta)) if !meta.can_update => {
                    self.fail(d.summary.number, "Not editable.", "GitHub does not let this account edit it.".into());
                    return Reply::Handled;
                }
                Some((_, body, _)) => Some(body.to_string()),
                None => return Reply::Handled,
            },
            Target::Title if !d.body_meta.can_update => {
                self.fail(d.summary.number, "Not editable.", "Only its author and the repository's writers can edit the title.".into());
                return Reply::Handled;
            }
            Target::Title => Some(d.summary.title.clone()),
            _ => None,
        };
        self.merge_focus = false;
        self.picker = None;
        self.reply = Some(target);
        // Laid out again: "Write a comment" goes while its composer is open.
        self.rev += 1;
        self.typing = true;
        self.clear_failed();
        if let (Some(text), Some(key)) = (start, self.draft_key())
            && !self.drafts.contains_key(&key)
        {
            let cursor = text.len();
            self.drafts.insert(key, TextArea { text, cursor, ..TextArea::default() });
        }
        Reply::Handled
    }

    /// Forget why something failed, if it was on this pull request.
    pub(super) fn clear_failed(&mut self) {
        if self.failed.as_ref().is_some_and(|f| Some(f.0) == self.number) {
            self.failed = None;
            self.failed_until = None;
        }
    }

    /// A key or click refused: said for a moment (`NOTICE_FOR`), or until
    /// the next key or click.
    pub(super) fn fail(&mut self, n: u32, strong: &str, why: String) {
        self.failed = Some((n, strong.into(), why));
        self.failed_until = Some(Instant::now() + crate::gitpanel::NOTICE_FOR);
    }

    /// A write GitHub refused: said until the next key or click.
    pub(super) fn failed_write(&mut self, n: u32, strong: &str, why: String) {
        self.failed = Some((n, strong.into(), why));
        self.failed_until = None;
    }

    /// ⌘↩ or Send: the reply to this pull request's target, once; its
    /// answer says which pull request and target it was for.
    pub(super) fn send(&mut self, ctx: &Ctx) -> Reply {
        let (Some(target), Some(gh), Some(d), Some(key)) = (self.reply.clone(), ctx.github.handle().cloned(), self.detail().cloned(), self.draft_key()) else {
            return Reply::Handled;
        };
        let emptied = matches!(target, Target::Edit { kind: None, .. });
        let Some(body) = self.draft().map(|a| a.text.trim().to_string()).filter(|t| emptied || !t.is_empty()) else {
            return Reply::Handled;
        };
        if !self.sending.insert(key.clone()) {
            return Reply::Handled;
        }
        if let Some(a) = self.draft() {
            let was = a.text.clone();
            self.sent.insert(key.clone(), (was, target.clone()));
        }
        self.clear_failed();
        // Shown at once, as it will be (a new comment's box at its place,
        // marked as on its way), before GitHub answers; the composer closes.
        let n = key.0;
        let who = self.viewer(n, ctx);
        let at = epoch(SystemTime::now());
        let patch = match &target {
            Target::Title => Some(Patch::Title(body.split_whitespace().collect::<Vec<_>>().join(" "))),
            Target::Edit { kind: None, .. } => Some(Patch::Body(body.clone())),
            Target::Edit { id, .. } => Some(Patch::Edited { id: id.clone(), body: body.clone() }),
            Target::Comment => who.map(|who| Patch::Commented { who, body: body.clone(), at }),
            Target::Thread { id, .. } => who.map(|who| Patch::Replied { thread: id.clone(), who, body: body.clone(), at }),
        };
        if let Some(p) = patch {
            self.optimistic(n, key.1.clone(), p, ctx);
        }
        self.drafts.remove(&key);
        self.reply = None;
        self.typing = false;
        self.rev += 1;
        // A new comment shows whole, above the bar at the bottom.
        if matches!(target, Target::Comment | Target::Thread { .. })
            && let Some(laid) = self.laid(ctx)
        {
            let thread = match &target {
                Target::Thread { id, .. } => Some(id.clone()),
                _ => None,
            };
            let new = laid.stops.iter().rposition(|(s, _)| matches!(s, Stop::Comment { id, thread: t, .. } if id.is_empty() && *t == thread));
            if let Some(k) = new {
                let room = self.room(ctx, self.banner(ctx).is_some());
                self.reveal_stop(&laid, k, room);
            }
        }
        let job = match target {
            Target::Comment => Job::new(WRITE_LANE, "pr-comment", move |_| Ok::<_, Error>((key.0, key.1.clone(), gh.comment(&d.summary.id, &body)))),
            Target::Thread { id, .. } => Job::new(WRITE_LANE, "pr-reply", move |_| Ok::<_, Error>((key.0, key.1.clone(), gh.reply(&id, &body)))),
            Target::Edit { id, kind: Some(kind) } => Job::new(WRITE_LANE, "pr-edit", move |_| Ok::<_, Error>((key.0, key.1.clone(), gh.edit_comment(kind, &id, &body)))),
            Target::Edit { kind: None, .. } => Job::new(WRITE_LANE, "pr-edit", move |_| Ok::<_, Error>((key.0, key.1.clone(), gh.update_pull_request(&d.summary.id, None, Some(&body))))),
            Target::Title => {
                let title = body.split_whitespace().collect::<Vec<_>>().join(" ");
                Job::new(WRITE_LANE, "pr-edit", move |_| Ok::<_, Error>((key.0, key.1.clone(), gh.update_pull_request(&d.summary.id, Some(&title), None))))
            }
        };
        ctx.run(job);
        Reply::Handled
    }

    pub(super) fn field_key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        if m.cmd {
            let only = !m.shift && !m.alt && !m.ctrl;
            if *key == Key::Enter {
                return self.send(ctx);
            }
            let Some(d) = self.draft_mut() else {
                return Reply::Ignored;
            };
            match key {
                Key::Left => d.home(),
                Key::Right => d.end(),
                Key::Up => {
                    d.cursor = 0;
                    d.all = false;
                }
                Key::Down => {
                    d.cursor = d.text.len();
                    d.all = false;
                }
                Key::Backspace => d.delete_to_line_start(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("a") => d.select_all(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("v") => return Reply::Paste,
                Key::Char(c) if only && ["c", "x", "z"].iter().any(|k| c.eq_ignore_ascii_case(k)) => {}
                _ => return Reply::Ignored,
            }
            return Reply::Handled;
        }
        if *key == Key::Escape {
            // The draft stays for the next `r`.
            self.typing = false;
            if self.draft().is_none_or(TextArea::is_blank) {
                self.reply = None;
                self.rev += 1;
            }
            return Reply::Handled;
        }
        let title = self.reply == Some(Target::Title);
        let cols = Self::field_cols(ctx);
        let Some(d) = self.draft_mut() else {
            return Reply::Handled;
        };
        match key {
            // Return is a new line: only ⌘↩ sends. A title has one line.
            Key::Enter if title => {}
            Key::Enter => d.newline(),
            Key::Left => d.left(),
            Key::Right => d.right(),
            // By the rows shown: the field wraps.
            Key::Up => d.step_wrapped(cols, -1),
            Key::Down => d.step_wrapped(cols, 1),
            Key::Home => d.home(),
            Key::End => d.end(),
            Key::Backspace if m.alt => d.delete_word(),
            Key::Backspace => d.backspace(),
            Key::Delete => d.delete(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("a") => d.home(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("e") => d.end(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("u") => d.delete_to_line_start(),
            Key::Char(_) if m.ctrl => {}
            Key::Char(c) => d.insert(c),
            _ => {}
        }
        Reply::Handled
    }

    pub fn insert(&mut self, text: &str, ctx: &Ctx) {
        if let Some(a) = self.asking.as_mut().filter(|a| a.typing) {
            a.query.push_str(&text.replace(['\n', '\r'], " "));
            a.selected = 0;
            self.rev += 1;
            self.search(ctx);
            return;
        }
        if self.editing()
            && let Some(d) = self.draft_mut()
        {
            d.preedit.clear();
            d.insert(text);
        }
    }

    pub fn preedit(&mut self, text: String, _ctx: &Ctx) {
        if self.editing()
            && let Some(d) = self.draft_mut()
        {
            d.preedit = text;
        }
    }

    pub fn end_composition(&mut self) -> bool {
        match self.draft_mut() {
            Some(d) if !d.preedit.is_empty() => {
                d.preedit.clear();
                true
            }
            _ => false,
        }
    }

    pub fn leave_field(&mut self) {
        self.typing = false;
        if let Some(a) = self.asking.as_mut() {
            a.typing = false;
        }
        if let Some(d) = self.draft_mut() {
            d.preedit.clear();
        }
    }
}
