use super::*;

/// Where a comment on stop `stop` goes, on side `side` (the side chosen
/// in split mode; unified passes `Right`): added lines are on the right
/// with their new number, removed ones on the left with their old one,
/// context lines on the side chosen. Or why GitHub cannot take one.
pub fn target(file: &FileDiff, stop: &Stop, side: Side) -> Result<Target, &'static str> {
    if file.binary {
        return Err("GitHub takes no comments on a binary file.");
    }
    let index = match (stop.left, stop.right) {
        (Some(l), Some(r)) if l == r => l,
        (Some(l), Some(r)) => {
            if side == Side::Left {
                l
            } else {
                r
            }
        }
        (Some(l), None) => l,
        (None, Some(r)) => r,
        (None, None) => return Err("This row has no line to comment on."),
    };
    let line = file.hunks.get(stop.hunk).and_then(|h| h.lines.get(index)).ok_or("This line is not in the diff.")?;
    let (side, number) = match line.kind {
        LineKind::Added => (Side::Right, line.new_line),
        LineKind::Removed => (Side::Left, line.old_line),
        LineKind::Context if side == Side::Left => (Side::Left, line.old_line),
        LineKind::Context => (Side::Right, line.new_line),
    };
    let line = number.ok_or("This line has no number GitHub can take.")?;
    Ok(Target { side, line, hunk: stop.hunk, index })
}

/// Where each thread of `threads` (on this file) goes: under a stop and on
/// a side, or, when its line is not in the diff shown (outdated, or past
/// where the diff is cut), at the top of the file.
pub fn place_threads(file: &FileDiff, layout: &Layout, threads: &[&ReviewThread]) -> (Vec<(usize, usize, Side)>, Vec<usize>) {
    let (mut under, mut top) = (Vec::new(), Vec::new());
    for (k, t) in threads.iter().enumerate() {
        let found = t.line.and_then(|n| {
            file.hunks.iter().enumerate().find_map(|(hi, h)| {
                h.lines
                    .iter()
                    .position(|l| match t.side {
                        Side::Right => l.kind != LineKind::Removed && l.new_line == Some(n),
                        Side::Left => l.kind != LineKind::Added && l.old_line == Some(n),
                    })
                    .map(|li| (hi, li))
            })
        });
        match found.and_then(|(h, l)| layout.stop_of(h, l)) {
            Some(stop) => under.push((stop, k, t.side)),
            None => top.push(k),
        }
    }
    (under, top)
}

impl Review {
    // The diff ----------------------------------------------------------------

    pub(super) fn file_diff(&self) -> Option<&FileDiff> {
        let path = self.current.as_ref()?;
        let i = *self.index.get(path)?;
        self.diff.as_ref()?.files.get(i)
    }

    /// The width of the diff's rows, the mode shown and the geometry.
    pub(super) fn geo(&self, ctx: &Ctx, banner: bool, bar: bool) -> (Geometry, Mode) {
        let (w, h) = (ctx.width + 2.0 * BODY_PAD, ctx.room + 2.0 * BODY_PAD);
        let g = geometry(w, h, w + RAIL_W, banner, bar);
        (g, split::effective(self.mode, g.diff.w))
    }

    pub(super) fn layout(&self, file: &FileDiff, mode: Mode, width: f32, mono: f32) -> Rc<Layout> {
        let cols = split::columns(mode, width, mono);
        let key: LayoutKey = (self.current.clone().unwrap_or_default(), self.diff.as_ref().map_or(0, |d| Arc::as_ptr(d) as usize), mode, cols);
        let mut slot = self.layout.borrow_mut();
        if let Some((k, l)) = slot.as_ref()
            && *k == key
        {
            return Rc::clone(l);
        }
        let l = Rc::new(split::layout(file, mode, cols));
        *slot = Some((key, Rc::clone(&l)));
        l
    }

    fn threads<'a>(&self, d: Option<&'a PullRequestDetail>) -> Vec<&'a ReviewThread> {
        let (Some(d), Some(path)) = (d, self.current.as_ref()) else {
            return Vec::new();
        };
        d.threads.iter().filter(|t| t.path == *path).collect()
    }

    /// The pending review: the one the last comment left, else GitHub's.
    pub(super) fn pending_review<'a>(&'a self, d: Option<&'a PullRequestDetail>) -> Option<&'a PendingReview> {
        match &self.pending {
            Some(p) => p.as_ref(),
            None => d.and_then(|d| d.pending_review.as_ref()),
        }
    }

    /// The card of thread `t` at `width` points of card: its parts, and
    /// its row's height.
    /// With `links`, the card's links and folds are numbered after those
    /// in it, and added to it.
    pub(super) fn card(&self, t: &ReviewThread, d: &PullRequestDetail, width: f32, top: bool, links: Option<&mut Vec<CardAct>>, ctx: &Ctx) -> Card {
        use crate::ui::git::rich::{Cell, RichLine, Run};
        let mut acts: Vec<CardAct> = Vec::new();
        let mut parts = Vec::new();
        let mut y = 0.0;
        let push = |parts: &mut Vec<(f32, CardLine)>, y: &mut f32, l: CardLine| {
            let h = l.height();
            parts.push((*y, l));
            *y += h;
        };
        // A resolved thread is folded, as GitHub folds it, until opened.
        let folded = t.resolved && !self.open_threads.contains(&t.id);
        if top || t.resolved {
            let line = t.line.or(t.original_line).map(|n| format!("line {n}")).unwrap_or_default();
            let mut chips = Vec::new();
            if t.outdated {
                chips.push(ChipView { text: "Outdated".into(), style: ChipStyle::Plain, tone: Tone::Dim, ..ChipView::default() });
            }
            if t.resolved {
                chips.push(ChipView { text: "Resolved".into(), style: ChipStyle::Plain, icon: Some(Icon::Check), tone: Tone::Mint, ..ChipView::default() });
            }
            let n = t.comments.len();
            let text = if t.resolved && !top { format!("{n} comment{}", if n == 1 { "" } else { "s" }) } else { line };
            push(&mut parts, &mut y, CardLine::Place { text, chips });
            y += CARD_BETWEEN;
        }
        if !folded {
            for c in &t.comments {
                let mut name = if c.author.login == d.viewer { "you".to_string() } else { c.author.display_name().to_string() };
                if c.bot {
                    name.push_str(" (bot)");
                }
                push(&mut parts, &mut y, CardLine::Head { avatar: c.author.display_name().into(), name, pending: c.pending, age: short_age(c.created_at, ctx.now) });
                y += CARD_GAP;
                // Folded when GitHub hides it, with Show; "No text" when
                // nothing of it shows (only markup), so it is still seen.
                let text_w = (width - CARD_TEXT_X).max(60.0);
                if let Some(why) = c.minimized.as_deref() {
                    let open = self.unhidden.contains(&c.id);
                    let note = if why == "hidden" { "Hidden on GitHub. ".to_string() } else { format!("Hidden on GitHub as {why}. ") };
                    let stop = acts.len() as u32;
                    acts.push(CardAct::Unhide(c.id.clone(), open));
                    let runs = vec![
                        Run { text: note, size: 13.0, tone: Tone::Dim, ..Run::default() },
                        Run { text: if open { "Hide".into() } else { "Show".into() }, size: 13.0, tone: Tone::Blue, stop: Some(stop), ..Run::default() },
                    ];
                    let line = RichLine { height: 20.0, frames: Vec::new(), cells: vec![Cell { x: 0.0, w: text_w, runs, ..Cell::default() }] };
                    push(&mut parts, &mut y, CardLine::Rich(line));
                    if !open {
                        y += CARD_BETWEEN;
                        continue;
                    }
                    y += 6.0;
                }
                let blocks = rich::parse(&c.body);
                let open = |n: usize, start: bool| self.folds.get(&(c.id.clone(), n)).copied().unwrap_or(start);
                let f = flow::lay_out(&blocks, &flow::Opts { width: text_w, mono: ctx.mono, open: &open });
                if f.lines.is_empty() {
                    push(&mut parts, &mut y, CardLine::Text(vec![Span::plain("No text").tone(Tone::Dim)]));
                }
                let base = acts.len();
                let mut shown = vec![false; f.stops.len()];
                for mut line in f.lines {
                    for r in line.runs() {
                        if let Some(k) = r.stop
                            && r.text == "▼"
                        {
                            shown[k as usize] = true;
                        }
                    }
                    line.offset(base as u32);
                    push(&mut parts, &mut y, CardLine::Rich(line));
                }
                for (k, a) in f.stops.into_iter().enumerate() {
                    acts.push(match a {
                        Act::Link(l) => CardAct::Link(l),
                        Act::Fold(n) => CardAct::Fold(c.id.clone(), n, shown[k]),
                    });
                }
                y += CARD_BETWEEN;
            }
        }
        let key = Draft::Reply { thread: t.id.clone() };
        if self.composing.as_ref() == Some(&key) {
            self.wrap.set(super::textarea::ui_wrap(width, 12.5));
            let rows = self.rows_of(&key);
            push(&mut parts, &mut y, CardLine::Field(self.field(&key, rows, "Write a reply", "Reply")));
        } else {
            let label = if t.resolved { "Unresolve" } else { "Resolve" };
            let resolve = ActionView { button: ButtonView { icon: Some(Icon::Check), ..button(label, None, ButtonKind::Ghost) }, action: 0 };
            let fold = t.resolved.then(|| {
                let n = t.comments.len();
                let label = if folded { format!("Show {n} comment{}", if n == 1 { "" } else { "s" }) } else { "Hide".to_string() };
                ActionView { button: button(&label, Some("z"), ButtonKind::Ghost), action: 0 }
            });
            push(&mut parts, &mut y, CardLine::Actions { reply: (!t.resolved).then_some(0), resolve: Some(resolve), fold });
        }
        if let Some(links) = links {
            let base = links.len() as u32;
            for (_, part) in &mut parts {
                if let CardLine::Rich(line) = part {
                    line.offset(base);
                }
            }
            links.extend(acts);
        }
        Card { column: Column::Full, height: CARD_TOP + 2.0 * CARD_PAD + y + CARD_BOTTOM, parts, selected: false, resolved: t.resolved }
    }

    /// Rows the field of `key` takes: its text's, wrapped at the field's
    /// width, between `FIELD_MIN` and `FIELD_MAX` (then it scrolls).
    pub(super) fn rows_of(&self, key: &Draft) -> usize {
        self.drafts.get(key).map_or(1, |d| self.wrapped_rows(d)).clamp(FIELD_MIN, FIELD_MAX)
    }

    pub(super) fn wrapped_rows(&self, d: &TextArea) -> usize {
        match self.wrap.get() {
            super::textarea::Wrap::Off => d.line_count(),
            w => d.rows_wrapped(w),
        }
    }

    pub(super) fn field(&self, key: &Draft, rows: usize, placeholder: &str, label: &str) -> FieldView {
        let blank = self.drafts.get(key).is_none_or(TextArea::is_blank);
        let sending = self.sending.contains(key);
        let label = if sending { "Sending…" } else { label };
        let view = |d: &TextArea| match self.wrap.get() {
            super::textarea::Wrap::Off => d.view(rows),
            w => d.view_wrapped(rows, w),
        };
        FieldView {
            area: self.drafts.get(key).map(view).unwrap_or_else(|| view(&TextArea::default())),
            placeholder: placeholder.into(),
            focused: self.typing,
            rows,
            action: FIELD,
            button: Some(ActionView { button: ButtonView { disabled: blank || sending, ..button(label, Some("⌘↩"), ButtonKind::Primary) }, action: SEND }),
            note: None,
            hints: vec![Hint::new(&["Esc"], "keep draft")],
            mono: false,
        }
    }

    /// Everything between the rows of the file shown, and where it goes.
    pub(super) fn content(&self, file: &FileDiff, layout: Rc<Layout>, d: Option<&PullRequestDetail>, split: bool, width: f32, ctx: &Ctx) -> Content {
        let threads = self.threads(d);
        let (under, top) = place_threads(file, &layout, &threads);
        let mut inserts = Vec::new();
        let card_w = |c: Column| if c == Column::Full { width - 24.0 - 2.0 * CARD_PAD } else { width / 2.0 - 18.0 - 2.0 * CARD_PAD };
        if let Some(d) = d {
            if !top.is_empty() {
                let label = if top.iter().all(|&k| threads[k].outdated) { "Outdated" } else { "Not in the diff shown" };
                inserts.push(Insert { after: None, height: 28.0, item: Item::Label(label.into()) });
                for &k in &top {
                    let h = self.card(threads[k], d, card_w(Column::Full), true, None, ctx).height;
                    let index = d.threads.iter().position(|t| t.id == threads[k].id).unwrap_or(0);
                    inserts.push(Insert { after: None, height: h, item: Item::Thread { index, column: Column::Full, stop: None } });
                }
            }
            for &(stop, k, side) in &under {
                let column = match (split, side) {
                    (false, _) => Column::Full,
                    (true, Side::Left) => Column::Left,
                    (true, Side::Right) => Column::Right,
                };
                let h = self.card(threads[k], d, card_w(column), false, None, ctx).height;
                let index = d.threads.iter().position(|t| t.id == threads[k].id).unwrap_or(0);
                inserts.push(Insert { after: Some(layout.stops[stop].end), height: h, item: Item::Thread { index, column, stop: Some(stop) } });
            }
        }
        // Under the line the draft is for, wherever the cursor went.
        if let Some(Draft::Line { side, .. }) = self.composing.as_ref().filter(|c| matches!(c, Draft::Line { .. }))
            && let Some(k) = self.draft_stop(file, &layout)
        {
            let column = match (split, side) {
                (false, _) => Column::Full,
                (true, Side::Left) => Column::Left,
                (true, Side::Right) => Column::Right,
            };
            // The field wraps at its column's width.
            self.wrap.set(super::textarea::ui_wrap(card_w(column) - 2.0 * CARD_PAD, 12.5));
            let rows = self.composing.as_ref().map_or(FIELD_MIN, |c| self.rows_of(c));
            inserts.push(Insert { after: Some(layout.stops[k].end), height: Composer::height_for(rows), item: Item::Composer(column) });
        }
        // In row order; under one line the old side's threads, the new
        // side's, then the comment being written.
        let rank = |i: &Insert| match i.item {
            Item::Label(_) => 0,
            Item::Thread { column: Column::Left, .. } => 1,
            Item::Thread { .. } => 2,
            Item::Composer(_) => 3,
        };
        inserts.sort_by_key(|i| (i.after.map_or(0, |a| a + 1), if i.after.is_none() { 0 } else { rank(i) }));
        let above: f32 = inserts.iter().filter(|i| i.after.is_none()).map(|i| i.height).sum();
        let mut sum = 0.0;
        let after = inserts
            .iter()
            .filter_map(|i| {
                i.after.map(|a| {
                    sum += i.height;
                    (a, sum)
                })
            })
            .collect();
        let mut c = Content { layout, inserts, above, after, total: 0.0 };
        c.total = c.next_y() + NEXT_H;
        c
    }

    /// The stop of the line the comment being written is for, when that
    /// line is in the file shown.
    pub(super) fn draft_stop(&self, file: &FileDiff, layout: &Layout) -> Option<usize> {
        let Some(Draft::Line { path, side, line, .. }) = &self.composing else {
            return None;
        };
        if self.current.as_ref() != Some(path) {
            return None;
        }
        file.hunks.iter().enumerate().find_map(|(hi, h)| {
            let li = h.lines.iter().position(|l| match side {
                Side::Right => l.kind != LineKind::Removed && l.new_line == Some(*line),
                Side::Left => l.kind != LineKind::Added && l.old_line == Some(*line),
            })?;
            layout.stop_of(hi, li)
        })
    }

    /// The shown file's layout and content in this context, if a file
    /// with a diff shows.
    pub(super) fn laid(&self, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Option<(Content, f32, Mode)> {
        let file = self.file_diff()?;
        let (g, mode) = self.geo(ctx, self.has_banner(d, ctx), self.has_bar(d, ctx));
        let layout = self.layout(file, mode, g.diff_rows.w, ctx.mono);
        Some((self.content(file, layout, d, mode == Mode::Split, g.diff_rows.w, ctx), g.diff_rows.h, mode))
    }
}
