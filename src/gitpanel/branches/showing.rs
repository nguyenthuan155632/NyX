//! The section's view: its rows, tools, bar and banner.

use super::*;

impl Branches {
    pub(super) fn status<'a>(ctx: &'a Ctx) -> Option<&'a Status> {
        ctx.git.status.as_deref()
    }

    pub(super) fn detached(ctx: &Ctx) -> Option<String> {
        match Self::status(ctx).map(|s| &s.head) {
            Some(Head::Detached { sha }) => Some(short_sha(sha).to_string()),
            _ => None,
        }
    }

    pub(super) fn has_remote(&self, ctx: &Ctx) -> bool {
        self.data.as_ref().map_or(ctx.git.has_remote, |d| !d.remotes.is_empty() || ctx.git.has_remote)
    }

    pub(super) fn items(&self, ctx: &Ctx) -> Vec<Item> {
        self.data.as_ref().map_or_else(Vec::new, |d| items(d, ctx.filter, Self::detached(ctx).is_some()))
    }

    fn row(&self, item: Item, d: &Data, ctx: &Ctx) -> RowView {
        let now = epoch(ctx.now);
        let line = match item {
            Item::Detached => Line::Note(vec![Span::plain("detached at ").tone(Tone::Amber), Span::mono(&Self::detached(ctx).unwrap_or_default()).tone(Tone::Amber)]),
            Item::LocalLabel => {
                let n = self.items(ctx).iter().filter(|i| matches!(i, Item::Local(_))).count();
                Line::Label { text: "Local".into(), count: n, note: String::new() }
            }
            Item::Gap => Line::Gap(GAP_H),
            Item::RemoteLabel(ri) => {
                let r = &d.remotes[ri];
                let n = self.items(ctx).iter().filter(|i| matches!(i, Item::Remote(x, _) if *x == ri)).count();
                let at = r.location.as_ref().map(|l| l.display()).or_else(|| r.url.clone()).unwrap_or_default();
                let note = if at.is_empty() { r.name.clone() } else { format!("{} · {at}", r.name) };
                Line::Label { text: "Remote".into(), count: n, note }
            }
            Item::Local(i) => {
                let b = &d.local[i];
                Line::Branch(local_row(b, now, ctx.narrow, self.pr(&b.name, ctx)))
            }
            Item::Remote(ri, i) => {
                let r = &d.remotes[ri].branches[i];
                Line::Branch(remote_row(r, now, ctx.narrow, self.pr(&r.branch, ctx)))
            }
        };
        RowView::Branch(line)
    }

    fn height(item: Item) -> f32 {
        match item {
            Item::Gap => GAP_H,
            Item::Local(_) | Item::Remote(..) => crate::ui::git::branchrow::ROW_H,
            _ => crate::ui::git::branchrow::LABEL_H,
        }
    }

    fn window(&self, d: &Data, all: &[Item], ctx: &Ctx, v: &ScreenView) -> RowWindow {
        let heights: Vec<f32> = all.iter().map(|&i| Self::height(i)).collect();
        let stops: Vec<bool> = all.iter().map(|i| matches!(i, Item::Local(_) | Item::Remote(..))).collect();
        let room = (ctx.room - super::above_list(v)).max(0.0);
        let tops = super::tops(&heights);
        let (lo, hi) = (ctx.top - room, ctx.top + 2.0 * room);
        let first = tops.partition_point(|&t| t < lo).saturating_sub(1);
        let end = tops.partition_point(|&t| t <= hi).max(first).min(all.len());
        let rows = all[first..end].iter().map(|&i| self.row(i, d, ctx)).collect();
        RowWindow { heights, stops, first, rows }
    }

    fn tools(&self, ctx: &Ctx) -> Vec<ActionView> {
        let running = ctx.git.running(REMOTE);
        let fetch = fetch_state(self.has_remote(ctx), running);
        let unborn = Self::status(ctx).is_some_and(|s| s.head.sha().is_none());
        vec![
            button(if running == Some("fetch") { "Fetching…" } else { "Fetch" }, ButtonKind::Ghost, Some(Icon::Fetch), "f", fetch.is_err(), ACT_FETCH),
            button("New branch", ButtonKind::Primary, Some(Icon::Plus), "n", unborn || self.naming(), ACT_NEW),
        ]
    }

    /// The line over the bar: an error or what a field does, why an action
    /// is off, what runs, else the legend.
    fn line(&self, ctx: &Ctx) -> Vec<LineItem> {
        let d = self.data.as_ref();
        if let Some(f) = &self.field {
            let taken = |n: &str| d.is_some_and(|d| d.local.iter().any(|b| b.name == n));
            let typed = f.input.text.trim();
            let check = match &f.kind {
                FieldKind::Rename { old } if typed == old => Ok(()),
                _ => check_name(typed, taken),
            };
            let error = f.error.clone().or_else(|| check.err().filter(|_| !typed.is_empty()));
            if let Some(e) = error {
                return vec![LineItem::Icon(Icon::Warning, Tone::Danger), LineItem::Text(Span::plain(&e).tone(Tone::Danger))];
            }
            return match &f.kind {
                FieldKind::New { from, .. } => vec![
                    LineItem::Text(Span::plain("New branch from").tone(Tone::Dim)),
                    LineItem::Text(Span::mono(from).tone(Tone::Text2)),
                    LineItem::Text(Span::plain("· checked out once made").tone(Tone::Dim)),
                ],
                FieldKind::Rename { old } => vec![LineItem::Text(Span::plain("Rename").tone(Tone::Dim)), LineItem::Text(Span::mono(old).tone(Tone::Text2))],
            };
        }
        if let Some(n) = &self.note {
            return vec![LineItem::Icon(Icon::Lock, Tone::Dim), LineItem::Text(Span::plain(n).tone(Tone::Text2))];
        }
        let running = match ctx.git.running(REMOTE) {
            Some("fetch") => Some((Icon::Fetch, "Fetching…")),
            Some("push" | "force_push") => Some((Icon::Push, "Pushing…")),
            Some("pull") => Some((Icon::Pull, "Pulling…")),
            Some("delete_remote") => Some((Icon::Branch, "Deleting the remote branch…")),
            _ => None,
        };
        if let Some((icon, t)) = running {
            return vec![LineItem::Icon(icon, Tone::Dim), LineItem::Text(Span::plain(t).tone(Tone::Text2))];
        }
        legend(d.and_then(|d| d.base.as_deref()))
    }

    fn bar(&self, ctx: &Ctx) -> Option<BarView> {
        let line = self.line(ctx);
        if let Some(f) = &self.field {
            let (label, busy) = match f.kind {
                FieldKind::New { .. } => ("Create", self.inflight.contains("create")),
                FieldKind::Rename { .. } => ("Rename", self.inflight.contains("rename")),
            };
            let typed = f.input.text.trim();
            let taken = |n: &str| self.data.as_ref().is_some_and(|d| d.local.iter().any(|b| b.name == n));
            let ok = match &f.kind {
                FieldKind::Rename { old } => typed != old && check_name(typed, taken).is_ok(),
                FieldKind::New { .. } => check_name(typed, taken).is_ok(),
            };
            let label = if busy { format!("{}…", if label == "Create" { "Creating" } else { "Renaming" }) } else { label.to_string() };
            let buttons = vec![button(&label, ButtonKind::Primary, None, "↩", !ok || busy, ACT_SUBMIT), button("Cancel", ButtonKind::Ghost, None, "Esc", false, ACT_CANCEL)];
            let placeholder = match f.kind {
                FieldKind::New { .. } => "new-branch-name",
                FieldKind::Rename { .. } => "new name",
            };
            return Some(BarView { line, kind: BarKind::Field { icon: Icon::Branch, input: f.input.view(f.editing, placeholder), action: ACT_FIELD, buttons } });
        }
        let t = self.target(None, ctx)?;
        let a = self.actions(&t, ctx)?;
        let running = ctx.git.running(REMOTE);
        let checkout = if self.inflight.contains("checkout") { "Checking out…" } else { "Checkout" };
        let pull = if running == Some("pull") { "Pulling…" } else { "Pull" };
        let push = if matches!(running, Some("push" | "force_push")) { "Pushing…" } else { "Push" };
        let buttons = vec![
            button(checkout, ButtonKind::Default, None, "↩", a.checkout.is_err() || self.inflight.contains("checkout"), ACT_CHECKOUT),
            button("Rename", ButtonKind::Ghost, None, "r", a.rename.is_err(), ACT_RENAME),
            button(pull, ButtonKind::Ghost, None, "⇧P", a.pull.is_err(), ACT_PULL),
            button(push, ButtonKind::Ghost, None, "p", a.push.is_err(), ACT_PUSH),
            button("Delete", ButtonKind::Danger, None, "⌫", a.delete.is_err(), ACT_DELETE),
        ];
        let mut buttons = buttons;
        if let Target::Local(b) = &t
            && self.pr(&b.name, ctx).is_none()
            && self.can_new_pr(&b.name, ctx)
        {
            buttons.insert(1, button("New pull request", ButtonKind::Ghost, None, "v", false, ACT_NEW_PR));
        }
        Some(BarView { line, kind: BarKind::Item { icon: Icon::Branch, name: t.name(), buttons } })
    }

    fn banner(&self) -> Option<BannerView> {
        if let Some(p) = &self.problem {
            let retry = p.retry.as_ref().map(|_| ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: None, disabled: false });
            return Some(BannerView { strong: p.strong.clone(), text: p.text.clone(), action: retry });
        }
        self.error.as_ref().map(|e| BannerView {
            strong: "Could not read the branches.".into(),
            text: format!("{e} Showing what was read before."),
            action: Some(ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: None, disabled: false }),
        })
    }

    fn footer(&self) -> Vec<Hint> {
        if self.field.as_ref().is_some_and(|f| f.editing) {
            let word = match self.field.as_ref().map(|f| &f.kind) {
                Some(FieldKind::Rename { .. }) => "rename",
                _ => "create",
            };
            return vec![Hint::new(&["↩"], word), Hint::new(&["Esc"], "cancel")];
        }
        vec![
            Hint::new(&["j", "k"], "move"),
            Hint::new(&["↩"], "checkout"),
            Hint::new(&["n"], "new"),
            Hint::new(&["⌫"], "delete"),
            Hint::new(&["f"], "fetch"),
            Hint::new(&["/"], "filter"),
            Hint::new(&["?"], "shortcuts"),
        ]
    }

    pub(super) fn list_view(&self, ctx: &Ctx) -> ScreenView {
        let repo = ctx.repo;
        let waiting = || screen::loading("Reading branches…", Icon::Branch);
        let body = match (&self.data, &self.error) {
            _ if repo.dir.is_none() => waiting(),
            _ if repo.root.is_none() => screen::not_a_repo(&repo.shown_dir()),
            (None, Some(Error::GitMissing)) => screen::git_missing(),
            (None, Some(Error::NotARepository)) => screen::not_a_repo(&repo.shown_dir()),
            (None, Some(e)) => screen::read_failed(&e.to_string()),
            (None, None) => waiting(),
            (Some(d), _) => return self.data_view(d, ctx),
        };
        ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() }
    }

    fn data_view(&self, d: &Data, ctx: &Ctx) -> ScreenView {
        let none = d.local.is_empty() && d.remotes.iter().all(|r| r.branches.is_empty());
        if none && Self::detached(ctx).is_none() {
            let name = match Self::status(ctx).map(|s| &s.head) {
                Some(Head::Branch { name, .. }) => name.clone(),
                _ => "main".into(),
            };
            let text = vec![Span::mono(&name), Span::plain(" has no commits yet. Commit once in the Overview and it shows here; then branch from it.")];
            let body = screen::empty(Icon::Branch, Tone::Text2, "No branches yet", text, Vec::new());
            return ScreenView { banner: self.banner(), body, footer: screen::section_hints(), ..ScreenView::default() };
        }
        let mut v = ScreenView { filter: Some("Filter branches".into()), tools: self.tools(ctx), banner: self.banner(), footer: self.footer(), ..ScreenView::default() };
        let all = items(d, ctx.filter, Self::detached(ctx).is_some());
        if branch_rows(&all) == 0 && !ctx.filter.trim().is_empty() {
            let text = vec![Span::plain("No branch name holds "), Span::mono(ctx.filter.trim()), Span::plain(". Change the filter, or Esc in it and ⌘⌫ to clear it.")];
            v.body = screen::empty(Icon::Search, Tone::Text2, "No branches match", text, Vec::new());
            v.bar = self.field.as_ref().and_then(|_| self.bar(ctx));
            return v;
        }
        v.bar = self.bar(ctx);
        v.body = Body::Window(self.window(d, &all, ctx, &v));
        v.stale = self.kept;
        v
    }
}
