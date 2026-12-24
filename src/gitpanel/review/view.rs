use super::*;

/// The kind of a diff line as drawn.
fn kind(k: LineKind) -> Kind {
    match k {
        LineKind::Context => Kind::Context,
        LineKind::Added => Kind::Added,
        LineKind::Removed => Kind::Removed,
    }
}

impl Review {
    // The view ------------------------------------------------------------------

    pub(super) fn has_bar(&self, d: Option<&PullRequestDetail>, _ctx: &Ctx) -> bool {
        d.is_some_and(|d| self.pending_review(Some(d)).is_some() || matches!(d.summary.state, PrState::Open | PrState::Draft))
    }

    pub(super) fn banner(&self, _d: Option<&PullRequestDetail>, ctx: &Ctx) -> Option<BannerView> {
        if let Some((strong, why)) = &self.failed {
            return Some(BannerView { strong: strong.clone(), text: why.clone(), action: None });
        }
        if let Access::Offline(_) = ctx.github.access {
            let age = self.read_at.map(|t| super::shared::ago(super::shared::age(t, ctx.now))).unwrap_or_else(|| "earlier".into());
            let age = if age == "just now" { "a moment ago".to_string() } else { age };
            return Some(BannerView {
                strong: "Offline.".into(),
                text: format!("Showing the review as read {age}. Comments, viewed marks and reviews wait until you're back online."),
                // `r` replies to a thread here: Retry is a click.
                action: Some(button("Retry", None, ButtonKind::Default)),
            });
        }
        match (&self.files_error, &self.diff_error) {
            (Some(e), _) if self.files.is_some() => Some(BannerView { strong: "Files not updated.".into(), text: e.to_string(), action: None }),
            (_, Some(e)) if self.diff.is_some() => Some(BannerView { strong: "Diff not updated.".into(), text: e.to_string(), action: None }),
            _ => None,
        }
    }

    pub(super) fn has_banner(&self, d: Option<&PullRequestDetail>, ctx: &Ctx) -> bool {
        self.banner(d, ctx).is_some()
    }

    pub(super) fn bar(&self, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Option<BarView> {
        let d = d.filter(|_| self.has_bar(d, ctx))?;
        let pending = self.pending_review(Some(d));
        let off = self.writer(ctx).is_err();
        let own = d.summary.viewer_is_author;
        let text = match pending {
            Some(p) => format!("{} · only you can see it until you submit", p.summary()),
            None if approval_stands(d) => "You approved this pull request · c comments on a line".into(),
            None => "No pending review · c comments on a line; a review can also go without line comments".into(),
        };
        // An approval that stands is not given twice (a pending review, or
        // being asked again, opens it).
        let approved = pending.is_none() && approval_stands(d);
        let busy = self.number.and_then(|n| self.busy.get(&n).copied());
        // "Submitting…" on the button that was used, not always Approve.
        let said = |action: u8, label: &'static str| busy.filter(|b| b.0 == action).map_or(label, |b| b.1);
        let b = |label: &'static str, keys: &str, kind: ButtonKind, action: u8, disabled: bool| ActionView {
            button: ButtonView { disabled: disabled || off || busy.is_some(), ..button(said(action, label), Some(keys), kind) },
            action,
        };
        let mut buttons = Vec::new();
        if pending.is_some() {
            buttons.push(ActionView { button: ButtonView { disabled: off || busy.is_some(), ..button(said(DISCARD, "Discard…"), None, ButtonKind::Ghost) }, action: DISCARD });
        }
        buttons.push(b("Comment", "⌥↩", ButtonKind::Default, SUBMIT_COMMENT, false));
        buttons.push(ActionView { button: ButtonView { icon: Some(Icon::Pencil), ..b("Request changes", "⇧⌘↩", ButtonKind::Default, SUBMIT_CHANGES, own).button }, action: SUBMIT_CHANGES });
        buttons.push(ActionView { button: ButtonView { icon: Some(Icon::Check), ..b(if approved { "Approved" } else { "Approve" }, "⌘↩", if approved { ButtonKind::Default } else { ButtonKind::Primary }, SUBMIT_APPROVE, own || approved).button }, action: SUBMIT_APPROVE });
        Some(BarView { pending: pending.is_some(), text, buttons })
    }

    /// The diff in view, with what its slots of clicks stand for: the
    /// lines, the threads, and the links and folds of their cards.
    fn diff_part(&self, d: Option<&PullRequestDetail>, g: &Geometry, mode: Mode, ctx: &Ctx) -> (DiffPart, Vec<usize>, Vec<String>, Vec<CardAct>) {
        let none = (Vec::new(), Vec::new(), Vec::new());
        let Some(path) = self.current.clone() else {
            let part = match (&self.files, &self.files_error) {
                (None, Some(e)) => DiffPart::Notice(error_notice("Could not read the files", e)),
                (Some(f), _) if f.files.is_empty() => DiffPart::Notice(NoticeView { icon: Icon::Commit, tone: Tone::Text2, title: "No files changed".into(), ..NoticeView::default() }),
                (Some(_), _) => DiffPart::Notice(NoticeView {
                    icon: Icon::Commit,
                    tone: Tone::Text2,
                    title: "Pick a file".into(),
                    text: vec![Span::plain("n and p go from file to file; ↩ unfolds a folded directory.")],
                    ..NoticeView::default()
                }),
                _ => DiffPart::Loading("Reading the changed files…".into()),
            };
            return (part, none.0, none.1, none.2);
        };
        let Some(diff) = &self.diff else {
            let part = match &self.diff_error {
                Some(e) => DiffPart::Notice(error_notice("Could not read the diff", e)),
                // Nothing read and nothing on its way: GitHub is out of reach.
                None if ctx.github.handle().is_none() => DiffPart::Notice(NoticeView {
                    icon: Icon::Offline,
                    tone: Tone::Amber,
                    title: "The diff was not read".into(),
                    text: vec![Span::plain("GitHub can't be reached. It is read when you're back online.")],
                    ..NoticeView::default()
                }),
                None => DiffPart::Loading(format!("Reading the changes to {}…", split_path(&path).1)),
            };
            return (part, none.0, none.1, none.2);
        };
        let mut area = DiffArea { file: self.file_head(), split: mode == Mode::Split, rows: Vec::new() };
        let open = Some(ActionView { button: button("Open on GitHub", Some("o"), ButtonKind::Default), action: OPEN_FILE });
        let Some(file) = self.file_diff() else {
            let text = if diff.truncated {
                "This file is past where NyX stopped reading the diff (20,000 lines or 8 MB)."
            } else {
                "GitHub sent no diff for this file (it may be too large to show)."
            };
            area.rows.push((0.0, Row::Note { text: text.into(), button: open }));
            area.rows.push((split::NOTE_H, self.next_row()));
            return (DiffPart::Diff(area), none.0, none.1, none.2);
        };
        let layout = self.layout(file, mode, g.diff_rows.w, ctx.mono);
        let c = self.content(file, layout, d, mode == Mode::Split, g.diff_rows.w, ctx);
        let room = g.diff_rows.h;
        let top = self.top.clamp(0.0, (c.total - room).max(0.0));
        // Anything of a row in view is drawn: the part of a tall card, or
        // of the field under the line, that is out of view is cut off.
        let in_view = |y: f32, h: f32| y + h > top + 0.5 && y < top + room - 0.5;
        let cursor = self.cursor_stop(&c.layout);
        // The lines of a range being chosen, both ends included.
        let range = self.anchor.and_then(|(h, l, _)| c.layout.stop_of(h, l)).zip(cursor).map(|(a, b)| (a.min(b), a.max(b)));
        let mut lines = Vec::new();
        let mut threads = Vec::new();
        let links: RefCell<Vec<CardAct>> = RefCell::new(Vec::new());
        let mut rows: Vec<(f32, Row)> = Vec::new();
        // What goes above the first row.
        let mut y = 0.0;
        let put_insert = |rows: &mut Vec<(f32, Row)>, threads: &mut Vec<String>, ins: &Insert, y: f32| {
            if !in_view(y, ins.height) {
                return;
            }
            let row = match &ins.item {
                Item::Label(t) => Row::Label(t.clone()),
                Item::Thread { index, column, stop } => {
                    let Some(d) = d else {
                        return;
                    };
                    let t = &d.threads[*index];
                    let width = if *column == Column::Full { g.diff_rows.w - 24.0 - 2.0 * CARD_PAD } else { g.diff_rows.w / 2.0 - 18.0 - 2.0 * CARD_PAD };
                    let mut card = self.card(t, d, width, stop.is_none(), Some(&mut *links.borrow_mut()), ctx);
                    card.column = *column;
                    card.selected = stop.is_some() && *stop == cursor;
                    let slot = threads.len();
                    threads.push(t.id.clone());
                    for (_, part) in &mut card.parts {
                        if let CardLine::Actions { reply, resolve, fold } = part {
                            let ok = slot < THREADS;
                            *reply = reply.and(ok.then_some(THREAD + 2 * slot as u8));
                            // A resolved thread has no Reply…: its slot is Show / Hide.
                            if let Some(f) = fold.as_mut() {
                                f.action = if ok { THREAD + 2 * slot as u8 } else { u8::MAX - 1 };
                            }
                            if let Some(r) = resolve.as_mut() {
                                r.action = if ok { THREAD + 2 * slot as u8 + 1 } else { u8::MAX - 1 };
                            }
                        }
                    }
                    Row::Thread(card)
                }
                Item::Composer(column) => {
                    let Some(key) = self.composing.clone() else {
                        return;
                    };
                    let rows_n = self.rows_of(&key);
                    let title = match &key {
                        Draft::Line { side, line, start: None, .. } => format!("Comment on line {line} · {}", if *side == Side::Left { "old side" } else { "new side" }),
                        Draft::Line { side, line, start: Some((from_side, from)), .. } => {
                            let where_ = |s: &Side| if *s == Side::Left { "old" } else { "new" };
                            if from_side == side {
                                format!("Comment on lines {from}–{line} · {} side", where_(side))
                            } else {
                                format!("Comment on lines {} {from} – {} {line}", where_(from_side), where_(side))
                            }
                        }
                        Draft::Reply { .. } => "Reply".into(),
                    };
                    Row::Composer(Composer {
                        column: *column,
                        height: ins.height,
                        title,
                        field: self.field(&key, rows_n, "Leave a comment", "Add review comment"),
                    })
                }
            };
            rows.push((y - top, row));
        };
        for ins in c.inserts.iter().filter(|i| i.after.is_none()) {
            put_insert(&mut rows, &mut threads, ins, y);
            y += ins.height;
        }
        // The rows in view, and what goes under them.
        let n = c.layout.rows.len();
        let first = (0..n).collect::<Vec<_>>().partition_point(|&i| c.y_row(i) + c.layout.rows[i].height() <= top + 0.5);
        let first = first.saturating_sub(1);
        let mut i = first;
        let after: Vec<&Insert> = c.inserts.iter().filter(|i| i.after.is_some()).collect();
        let mut next = after.partition_point(|ins| ins.after.unwrap_or(0) < first);
        while i < n {
            let ry = c.y_row(i);
            if ry > top + room {
                break;
            }
            let part = &c.layout.rows[i];
            let h = part.height();
            if in_view(ry, h) {
                let stop = match part {
                    Part::Line { .. } | Part::Pair { .. } => c.layout.stop_at_or_after(i).filter(|&k| c.layout.stops[k].row <= i),
                    _ => None,
                };
                let hit = stop.and_then(|k| {
                    if lines.last() == Some(&k) {
                        return Some(LINE + (lines.len() - 1) as u8);
                    }
                    (lines.len() < LINE_SLOTS).then(|| {
                        lines.push(k);
                        LINE + (lines.len() - 1) as u8
                    })
                });
                let on = stop.is_some() && (stop == cursor || stop.zip(range).is_some_and(|(k, (a, b))| (a..=b).contains(&k)));
                if let Some(row) = self.row(file, part, mode, on, hit) {
                    rows.push((ry - top, row));
                }
            }
            // Inserts after this row.
            let mut iy = ry + h;
            while next < after.len() && after[next].after == Some(i) {
                put_insert(&mut rows, &mut threads, after[next], iy);
                iy += after[next].height;
                next += 1;
            }
            i += 1;
        }
        let ny = c.next_y();
        if in_view(ny, NEXT_H) {
            rows.push((ny - top, self.next_row()));
        }
        area.rows = rows;
        (DiffPart::Diff(area), lines, threads, links.into_inner())
    }

    /// Row `part` of the file as drawn.
    fn row(&self, file: &FileDiff, part: &Part, mode: Mode, cursor: bool, hit: Option<u8>) -> Option<Row> {
        let line = |h: usize, l: usize| file.hunks.get(h).and_then(|hk| hk.lines.get(l));
        Some(match part {
            Part::Note(n) => {
                let button = (*n == crate::ui::git::diff::Note::Cut)
                    .then(|| ActionView { button: button("Open on GitHub", Some("o"), ButtonKind::Default), action: OPEN_FILE });
                let text = if *n == crate::ui::git::diff::Note::Cut { "The diff of this file is cut here: it is longer than NyX reads.".to_string() } else { n.text() };
                Row::Note { text, button }
            }
            Part::Hunk(h) => Row::Hunk(file.hunks.get(*h)?.header.clone()),
            Part::Line { hunk, piece: p } => {
                let l = line(*hunk, p.line)?;
                let (text, marks) = piece(&l.text, p.range.clone(), p.col, &l.changes);
                let (old, new) = if p.first { (l.old_line, l.new_line) } else { (None, None) };
                Row::Line { kind: kind(l.kind), old, new, first: p.first, text, marks, cursor, hit }
            }
            Part::Pair { hunk, left, right } => {
                let half = |p: &Option<split::Piece>, left: bool| {
                    p.as_ref().and_then(|p| {
                        let l = line(*hunk, p.line)?;
                        let (text, marks) = piece(&l.text, p.range.clone(), p.col, &l.changes);
                        let number = if !p.first {
                            None
                        } else if left {
                            l.old_line
                        } else {
                            l.new_line
                        };
                        Some(Half { kind: kind(l.kind), number, first: p.first, text, marks })
                    })
                };
                let cur = cursor.then(|| {
                    let s = Stop { hunk: *hunk, left: left.as_ref().map(|p| p.line), right: right.as_ref().map(|p| p.line), row: 0, end: 0 };
                    match self.cursor_side(&s, mode) {
                        Side::Left => Column::Left,
                        Side::Right => Column::Right,
                    }
                });
                // A context line's cursor shows on the side a comment goes.
                Row::Pair { left: half(left, true), right: half(right, false), cursor: cur, hit }
            }
            Part::NoNewline { left, right } => Row::NoNewline { left: *left, right: *right, split: mode == Mode::Split },
        })
    }

    pub(super) fn build(&self, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Built {
        let banner = self.banner(d, ctx);
        let bar = self.bar(d, ctx);
        let (g, mode) = self.geo(ctx, banner.is_some(), bar.is_some());
        let (tree, tree_slots) = self.tree_view(&g, ctx.github.handle().is_some());
        let (diff, lines, threads, links) = self.diff_part(d, &g, mode, ctx);
        let pr = d.map(|d| &d.summary);
        let head = HeadView {
            close: ActionView { button: button("← Close review", Some("Esc"), ButtonKind::Ghost), action: CLOSE },
            number: self.number.map(|n| format!("#{n}")).unwrap_or_default(),
            title: pr.map(|p| p.title.clone()).unwrap_or_default(),
            split: mode == Mode::Split,
            split_off: self.mode == Mode::Split && mode == Mode::Unified,
            modes: (UNIFIED, SPLIT),
            totals: self.totals(),
        };
        let stale = matches!(ctx.github.access, Access::Offline(_));
        Built { view: ReviewView { head, banner, tree, diff, bar, stale }, tree: tree_slots, lines, threads, links }
    }

    pub fn view(&self, d: Option<&PullRequestDetail>, summary: Option<&PullRequest>, ctx: &Ctx) -> ScreenView {
        let d = self.own(d);
        if let Some(body) = super::pulls::access_notice(&ctx.github.access) {
            return ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() };
        }
        let mut built = self.build(d, ctx);
        if built.view.head.title.is_empty()
            && let Some(s) = summary
        {
            built.view.head.title = s.title.clone();
        }
        ScreenView { body: Body::Review(Box::new(built.view)), footer: self.footer(), ..ScreenView::default() }
    }

    fn footer(&self) -> Vec<Hint> {
        if self.filtering {
            return vec![Hint::new(&["↑", "↓"], "move"), Hint::new(&["↩"], "to the file"), Hint::new(&["Esc"], "leave the field")];
        }
        if self.composing.is_some() && self.typing {
            return vec![Hint::new(&["⌘↩"], "add to review"), Hint::new(&["Esc"], "keep draft")];
        }
        vec![
            Hint::new(&["n", "p"], "next/prev file"),
            Hint::new(&["]", "["], "next/prev change"),
            Hint::new(&["v"], "viewed"),
            Hint::new(&["c"], "comment on line"),
            Hint::new(&["d"], "unified/split"),
            Hint::new(&["t"], "filter files"),
            Hint::new(&["Esc"], "close review"),
        ]
    }
}

fn error_notice(title: &str, e: &Error) -> NoticeView {
    NoticeView {
        icon: Icon::Warning,
        tone: Tone::Danger,
        title: title.into(),
        text: vec![Span::plain(&e.to_string())],
        actions: vec![button("Retry", Some("r"), ButtonKind::Default)],
        note: Vec::new(),
    }
}
