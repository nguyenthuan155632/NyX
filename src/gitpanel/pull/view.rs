use super::*;

impl Pull {
    /// The page as laid out: made again only when the detail, the tab,
    /// the files, the width or the minute changed, not on every view, key
    /// and scroll.
    pub(super) fn laid(&self, ctx: &Ctx) -> Option<Rc<Laid>> {
        let d = self.detail()?;
        let key: LaidKey = (Arc::as_ptr(d) as usize, self.tab, self.rev, ctx.width.to_bits(), ctx.mono.to_bits(), epoch(ctx.now).div_euclid(60));
        let mut slot = self.laid.borrow_mut();
        if let Some((k, l)) = slot.as_ref()
            && *k == key
        {
            return Some(Rc::clone(l));
        }
        let l = Rc::new(self.lay_out(d, ctx));
        *slot = Some((key, Rc::clone(&l)));
        Some(l)
    }

    pub fn view(&self, ctx: &Ctx, extra: Option<BannerView>) -> ScreenView {
        let footer = if self.editing() {
            // The word of the dock's button: an edit is saved, a reply sent.
            let save = matches!(self.reply, Some(Target::Edit { .. } | Target::Title)) && !self.asking.as_ref().is_some_and(|a| a.typing);
            vec![Hint::new(&["⌘↩"], if save { "save" } else { "send" }), Hint::new(&["Esc"], "keep draft")]
        } else {
            // A merged or closed pull request has no merge box for `m`; a
            // comment on it is still taken (`r`), as GitHub takes it.
            let open = self.detail().is_none_or(|d| d.summary.state.is_open());
            let comment = self.selected_comment(ctx).and_then(|(id, kind, _)| self.detail().and_then(|d| find_comment(d, &id)).map(|c| (c.2.clone(), kind)));
            if self.menu.is_some() {
                vec![Hint::new(&["j", "k"], "move"), Hint::new(&["↩"], "choose"), Hint::new(&["Esc"], "close")]
            } else if self.picker.is_some() {
                vec![Hint::new(&["1–8"], "react"), Hint::new(&["Esc"], "close")]
            } else if self.merge_focus && open {
                // The merge box's own keys, while `m` has it: ⌘↩ only where
                // its button takes it (never on a draft or a blocked one).
                let live = match self.dock(ctx) {
                    Some(Dock::Merge(m)) if !m.button.button.disabled && m.button.button.keys.is_some() => Some(if m.button.action == MERGE { "merge".to_string() } else { m.button.button.label.to_lowercase() }),
                    _ => None,
                };
                let methods = matches!(self.dock(ctx), Some(Dock::Merge(m)) if m.methods.len() > 1);
                [methods.then(|| Hint::new(&["←", "→"], "method")), live.map(|w| Hint::new(&["⌘↩"], &w)), Some(Hint::new(&["m", "Esc"], "fold merge box"))].into_iter().flatten().collect()
            } else {
                [
                    Some(Hint::new(&["j", "k"], "scroll")),
                    Some(Hint::new(&["[", "]"], "tabs")),
                    open.then(|| Hint::new(&["m"], "merge box")),
                    Some(Hint::new(&["r"], "reply")),
                    self.any_folded().map(|f| Hint::new(&["z"], if f { "show resolved" } else { "hide resolved" })),
                    comment.as_ref().map(|_| Hint::new(&["q"], "quote")),
                    comment.as_ref().filter(|c| c.0.can_update).map(|_| Hint::new(&["e"], "edit")),
                    comment.as_ref().filter(|c| c.0.can_react).map(|_| Hint::new(&["+"], "react")),
                    comment.as_ref().filter(|c| c.0.can_delete && c.1.is_some()).map(|_| Hint::new(&["⌫"], "delete")),
                    Some(Hint::new(&["."], "more")),
                    Some(Hint::new(&["c"], "checkout")),
                    Some(Hint::new(&["Esc"], "back to list")),
                ]
                .into_iter()
                .flatten()
                .collect()
            }
        };
        let mut footer = footer;
        if let Some(c) = &self.copied {
            footer.insert(0, Hint::new(&["y"], c));
        }
        if let Some(body) = access_notice(&ctx.github.access) {
            return ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() };
        }
        let Some(laid) = self.laid(ctx) else {
            let n = self.number.unwrap_or_default();
            let body = match &self.error {
                Some(Error::NotFound(_)) => screen::empty(
                    Icon::PullRequest,
                    Tone::Text2,
                    &format!("#{n} was not found"),
                    vec![Span::plain("It may have been deleted, or this account cannot see it.")],
                    vec![button("Back to the list", Some("Esc"), ButtonKind::Default)],
                ),
                Some(Error::Offline(why)) => screen::empty(Icon::Offline, Tone::Amber, "GitHub can't be reached", vec![Span::plain(why)], vec![button("Retry", Some("r"), ButtonKind::Default)]),
                Some(e) => screen::empty(Icon::Warning, Tone::Danger, &format!("Could not read #{n}"), vec![Span::plain(&e.to_string())], vec![button("Retry", Some("r"), ButtonKind::Default)]),
                None => screen::loading(&format!("Fetching #{n} from GitHub…"), Icon::PullRequest),
            };
            return ScreenView { banner: extra, notice: self.notice(), body, footer, ..ScreenView::default() };
        };
        let banner = extra.or_else(|| self.banner(ctx));
        let room = self.room(ctx, banner.is_some());
        let top = self.scroll.clamp(0.0, (laid.height - room).max(0.0));
        // The stop's row shows it is selected.
        let selected = self.stop.and_then(|k| laid.stops.get(k)).map(|s| s.1);
        let rows = laid
            .rows
            .iter()
            .enumerate()
            // Rows partly in view too: the drawing cuts them to it.
            .filter(|(_, (y, r))| y + r.height > top + 0.5 && *y < top + room - 0.5)
            .map(|(i, (y, r))| {
                // A box's rows show its selection all together.
                let mut row = PullRow { selected: Some(i) == selected || (r.group.is_some() && r.group == self.stop), ..r.clone() };
                // The link or fold selected shows so on its line.
                if let PullKind::Rich { line, focus } = &mut row.kind
                    && let Some(f) = self.inner.filter(|f| line.runs().any(|run| run.stop == Some(*f as u32)))
                {
                    *focus = Some(f as u32);
                }
                (y - top, row)
            })
            .collect();
        let popover = self.popover(&laid, ctx);
        let pinned = self.pinned(&laid, top);
        let body = Body::Pull(PullView { rows, dock: self.dock(ctx), room, pinned });
        // Offline, or a copy kept from before that GitHub could not confirm.
        let kept = self.number.and_then(|n| self.details.get(&n)).is_some_and(|l| l.kept);
        let stale = matches!(self.error, Some(Error::Offline(_) | Error::TimedOut)) || (kept && self.error.is_some());
        ScreenView { banner, notice: self.notice(), body, footer, stale, popover, ..ScreenView::default() }
    }

    /// The compact header pinned over the page scrolled `top` points,
    /// once its own header (title, state, tabs) is out of view: built from
    /// that header's rows, so it says and does what they do.
    fn pinned(&self, laid: &Laid, top: f32) -> Option<PinnedView> {
        if laid.head <= 0.0 || top < laid.head - 0.5 {
            return None;
        }
        let d = self.detail()?;
        let (mut back, mut chip, mut tabs) = (None, None, None);
        for (_, r) in &laid.rows {
            match &r.kind {
                PullKind::Top { back: b, .. } => back = Some(b.clone()),
                PullKind::State { chip: c, .. } => chip = Some(c.clone()),
                PullKind::Tabs(t) => tabs = Some(t.clone()),
                _ => {}
            }
            if tabs.is_some() {
                break;
            }
        }
        Some(PinnedView { back: back?, number: format!("#{}", d.summary.number), title: d.summary.title.clone(), chip: chip?, tabs: tabs? })
    }

    /// Points at the top of the rows' room the pinned strip covers, the
    /// page scrolled `top`.
    fn pin_at(laid: &Laid, top: f32) -> f32 {
        if laid.head > 0.0 && top >= laid.head - 0.5 { PIN_H } else { 0.0 }
    }

    /// Scroll so that row `r` of `laid` shows whole.
    pub(super) fn reveal(&mut self, laid: &Laid, r: usize, room: f32) {
        let (y, row) = &laid.rows[r];
        self.reveal_span(laid, (*y, y + row.height), room);
    }

    /// Scroll so that the rows from `a` to `b` (points from the page's
    /// top) show whole between the pinned strip and the dock; the top of
    /// them when they are taller than that.
    fn reveal_span(&mut self, laid: &Laid, (a, b): (f32, f32), room: f32) {
        if b > self.scroll + room {
            self.scroll = b - room;
        }
        if a < self.scroll + Self::pin_at(laid, self.scroll) {
            // Under the strip, or with no strip where its header shows.
            self.scroll = (a - PIN_H).max(0.0);
            if self.scroll < laid.head - 0.5 && a < laid.head {
                self.scroll = a;
            }
        }
        self.clamp(laid, room);
    }

    /// Scroll so that stop `k` of `laid` shows whole: a comment its whole
    /// box (every row of its group), clear of the strip and the dock.
    pub(super) fn reveal_stop(&mut self, laid: &Laid, k: usize, room: f32) {
        let Some(&(_, r)) = laid.stops.get(k) else {
            return;
        };
        let (y, row) = &laid.rows[r];
        let (mut a, mut b) = (*y, y + row.height);
        for (y, row) in laid.rows.iter().filter(|(_, row)| row.group == Some(k)) {
            a = a.min(*y);
            b = b.max(y + row.height);
        }
        // Taller than the room: its top.
        if b - a > room - PIN_H {
            b = a + row.height;
        }
        self.reveal_span(laid, (a, b), room);
    }

    fn clamp(&mut self, laid: &Laid, room: f32) {
        self.scroll = self.scroll.clamp(0.0, (laid.height - room).max(0.0));
    }

    pub fn scroll(&mut self, points: f32, ctx: &Ctx) -> bool {
        let Some(laid) = self.laid(ctx) else {
            return false;
        };
        let room = self.room(ctx, self.banner(ctx).is_some());
        self.scroll += points;
        self.clamp(&laid, room);
        true
    }

    /// `j` (`dir` 1) or `k` (-1): to the next stop when it is in view or
    /// right under it, else a step of scrolling.
    pub(super) fn step(&mut self, dir: i32, ctx: &Ctx) {
        let Some(laid) = self.laid(ctx) else {
            return;
        };
        self.inner = None;
        let room = self.room(ctx, self.banner(ctx).is_some());
        let next = match (self.stop, dir > 0) {
            (None, true) => laid.stops.iter().position(|(_, r)| laid.rows[*r].0 + laid.rows[*r].1.height > self.scroll + Self::pin_at(&laid, self.scroll)),
            (None, false) => laid.stops.iter().rposition(|(_, r)| laid.rows[*r].0 < self.scroll + room),
            (Some(k), true) => (k + 1 < laid.stops.len()).then_some(k + 1),
            (Some(k), false) => k.checked_sub(1),
        };
        let near = |k: usize, top: f32| {
            let (y, row) = &laid.rows[laid.stops[k].1];
            *y < top + room + STEP && y + row.height > top - STEP
        };
        match next {
            Some(k) if near(k, self.scroll) => {
                self.stop = Some(k);
                self.reveal_stop(&laid, k, room);
            }
            _ => {
                self.scroll += STEP * dir as f32;
                self.clamp(&laid, room);
                // A stop scrolled out of view lets go.
                if let Some(k) = self.stop
                    && !near(k, self.scroll)
                {
                    self.stop = None;
                }
            }
        }
    }

    pub(super) fn set_tab(&mut self, tab: Tab, ctx: &Ctx) {
        if self.tab != tab {
            self.tab = tab;
            self.scroll = 0.0;
            self.stop = None;
            self.inner = None;
        }
        if tab == Tab::Files && self.number.is_some_and(|n| !self.files.contains_key(&n) || self.files_stale.remove(&n)) {
            self.load_files(ctx);
        }
    }

    pub(super) fn stop_at(&self, ctx: &Ctx) -> Option<Stop> {
        let laid = self.laid(ctx)?;
        self.stop.and_then(|k| laid.stops.get(k)).map(|(s, _)| s.clone())
    }

    /// A reply in thread `id`, as `r` writes it.
    pub(super) fn thread_target(&self, id: &str) -> Option<Target> {
        let t = self.detail()?.threads.iter().find(|t| t.id == id)?;
        let who = t.comments.first().map(|c| c.author.display_name().to_string()).unwrap_or_default();
        Some(Target::Thread { id: t.id.clone(), who, path: t.path.clone() })
    }
}
