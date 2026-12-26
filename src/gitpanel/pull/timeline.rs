use super::*;

/// What review `id` said on the code: "3 comments · all resolved (z shows
/// them)", "3 comments · 1 resolved", or nothing when it said nothing there.
pub fn review_threads_line(d: &PullRequestDetail, id: &str) -> Option<String> {
    let mine: Vec<&ReviewThread> = d.threads.iter().filter(|t| t.review_id.as_deref() == Some(id)).collect();
    let n: usize = mine.iter().map(|t| t.comments.len()).sum();
    if n == 0 {
        return None;
    }
    let resolved = mine.iter().filter(|t| t.resolved).count();
    let what = format!("{n} comment{} on the code", if n == 1 { "" } else { "s" });
    Some(match resolved {
        0 => what,
        r if r == mine.len() => format!("{what} · all resolved (z shows them)"),
        r => format!("{what} · {r} of {} threads resolved", mine.len()),
    })
}

/// The anchor of a comment's URL (after "#").
fn anchor(url: &str) -> Option<String> {
    url.split_once('#').map(|(_, a)| a.to_string()).filter(|a| !a.is_empty())
}

impl Pull {
    /// The conversation, a rail down its left: each comment and review
    /// with a text a box (a head strip: avatar, author, its tag, what it
    /// did in its tone, its age; the body padded under it; its reactions),
    /// each review thread a box (its place, the code, its comments, Reply
    /// and Resolve); pushes, reviews with no text and the like single dim
    /// lines on the rail.
    pub(super) fn timeline(&self, d: &PullRequestDetail, ctx: &Ctx, st: &mut Stack, stops: &mut Vec<(Stop, usize)>) {
        let w = ctx.width - RAIL_W;
        let name = |p: &nyx_git::github::Person| if p.login == d.viewer { "you".to_string() } else { p.display_name().to_string() };
        let line = |avatar: Option<String>, text: Vec<Span>, age: String, rail: Rail| PullRow {
            height: 28.0,
            rail,
            kind: PullKind::Event { avatar, text, age, controls: Vec::new() },
            ..PullRow::default()
        };
        let n = d.timeline.len();
        for (k, item) in d.timeline.iter().enumerate() {
            let age = short_age(item.time(), ctx.now);
            match item {
                TimelineItem::Commits { author, commits } => {
                    let what = if commits.len() == 1 { "1 commit".to_string() } else { format!("{} commits", commits.len()) };
                    st.push(line(None, vec![Span::plain(&format!("{} pushed {what}", name(author))).tone(Tone::Dim)], age, Rail::Dot(Icon::Commit, Tone::Dim)));
                    for c in commits {
                        let kind = PullKind::Commit { sha: short_sha(&c.sha).to_string(), subject: c.subject.clone(), age: None, avatar: None, ci: None };
                        st.push(PullRow { height: 22.0, rail: Rail::Line, kind, ..PullRow::default() });
                    }
                }
                TimelineItem::Review(r) => {
                    let (icon, tone) = review_icon(r.state);
                    let verb = match r.state {
                        ReviewState::Approved => "approved",
                        ReviewState::ChangesRequested => "requested changes",
                        ReviewState::Dismissed => "reviewed (dismissed)",
                        ReviewState::Pending => "started a review",
                        ReviewState::Commented => "reviewed",
                    };
                    let has_body = !r.body.trim().is_empty() || r.minimized.is_some();
                    let text = said(d, &r.author, r.bot, verb, tone);
                    if has_body {
                        let k = stops.len();
                        if let Some(a) = anchor(&r.url) {
                            st.anchors.push((a, k));
                        }
                        stops.push((Stop::Comment { id: r.id.clone(), kind: Some(CommentKind::Review), thread: None }, st.rows.len()));
                        let head = (r.author.display_name().to_string(), text, edited_age(&r.meta, age));
                        self.comment_box(st, k, head, (&r.body, r.minimized.as_deref(), &r.id), &r.meta, (w, ctx.mono), Rail::Dot(icon, tone));
                    } else {
                        st.push(line(Some(r.author.display_name().into()), text, age, Rail::Dot(icon, tone)));
                    }
                    // Its comments on the code, even when every one is
                    // resolved (and so folded below), so they are seen.
                    if let Some(said) = review_threads_line(d, &r.id) {
                        st.space(4.0, None, Rail::Line);
                        st.push(PullRow { height: 20.0, rail: Rail::Line, kind: PullKind::Text { spans: vec![Span::plain(&said).tone(Tone::Dim)], size: 12.5, bold: false }, ..PullRow::default() });
                    }
                }
                TimelineItem::Comment(c) => {
                    let k = stops.len();
                    if let Some(a) = anchor(&c.url) {
                        st.anchors.push((a, k));
                    }
                    stops.push((Stop::Comment { id: c.id.clone(), kind: Some(CommentKind::Issue), thread: None }, st.rows.len()));
                    let head = (c.author.display_name().to_string(), said(d, &c.author, c.bot, "commented", Tone::Dim), edited_age(&c.meta, age));
                    self.comment_box(st, k, head, (&c.body, c.minimized.as_deref(), &c.id), &c.meta, (w, ctx.mono), Rail::Dot(Icon::Comment, Tone::Text2));
                }
                TimelineItem::Thread(t) => self.thread(t, d, ctx, st, stops),
                // Entries between the first hundred and the last hundred.
                TimelineItem::Gap(gap) => {
                    let text = if *gap == 1 { "1 more entry is on GitHub (o).".to_string() } else { format!("{gap} more entries are on GitHub (o).") };
                    st.push(line(None, vec![Span::plain(&text).tone(Tone::Dim)], String::new(), Rail::Dot(Icon::Clock, Tone::Dim)));
                }
            }
            // Room under the item; the rail goes on to the next.
            st.space(16.0, None, if k + 1 < n { Rail::Line } else { Rail::Blank });
        }
    }

    /// Comment `k`'s box, `width` wide beside the rail (or the page's
    /// width with no rail): its head strip (`head`: avatar's name, what it
    /// says, age) with Quote reply, Edit and Delete at its right while it
    /// is selected or under the pointer; its body padded 12 pt; then its
    /// reactions, with the add-reaction button, from the body's left.
    #[allow(clippy::type_complexity)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn comment_box(&self, st: &mut Stack, k: usize, head: (String, Vec<Span>, String), body: (&str, Option<&str>, &str), meta: &CommentMeta, (width, mono): (f32, f32), rail: Rail) {
        let (avatar, text, age) = head;
        let (md, minimized, id) = body;
        let line = if rail == Rail::None { Rail::None } else { Rail::Line };
        let inner = width - 2.0 * CARD_PAD;
        st.in_box(k, item_hit(k), |st| {
            // On its way to GitHub: said in place of its age, no controls.
            let (age, controls) = match self.pending_tag(id, md) {
                Some(tag) => (tag.to_string(), Vec::new()),
                None => (age, self.head_controls(k, id, meta)),
            };
            st.push(PullRow { height: BOX_HEAD, card: Some(CardPart::Top), fill: Fill::Strip, rail, kind: PullKind::Event { avatar: Some(avatar), text, age, controls }, ..PullRow::default() });
            st.space(CARD_PAD, Some(CardPart::Middle), line);
            st.body(md, minimized, id, Some(k), inner, mono, 0.0, Some(CardPart::Middle), line);
            self.reaction_rows(st, k, id, meta, (0.0, Some(CardPart::Middle), line));
            st.space(CARD_PAD, Some(CardPart::Bottom), line);
        });
    }

    fn thread(&self, t: &ReviewThread, d: &PullRequestDetail, ctx: &Ctx, st: &mut Stack, stops: &mut Vec<(Stop, usize)>) {
        let w = ctx.width - RAIL_W;
        let who = t.comments.first().map(|c| c.author.display_name().to_string()).unwrap_or_default();
        let tk = stops.len();
        let folded = self.folded(t);
        // A link to a comment of a folded thread goes to the thread.
        if folded {
            st.anchors.extend(t.comments.iter().filter_map(|c| anchor(&c.url)).map(|a| (a, tk)));
        }
        stops.push((Stop::Thread { id: t.id.clone(), resolved: t.resolved, who, path: t.path.clone() }, st.rows.len()));
        let hit = item_hit(stops.len() - 1);
        // The code shown is the hunk of the thread's own time, ending at its
        // original line: a thread the code moved under says that line, so
        // the label and the numbers of the code shown agree.
        let moved = t.original_line.is_some() && t.line != t.original_line;
        let line = match (t.start_line, t.line.or(t.original_line)) {
            _ if moved => format!(" · originally line {}", t.original_line.unwrap_or_default()),
            (Some(a), Some(b)) if a != b => format!(":{a}–{b}"),
            (_, Some(l)) => format!(":{l}"),
            _ => String::new(),
        };
        let mut chips = Vec::new();
        if t.resolved {
            chips.push(ChipView { text: "Resolved".into(), tone: Tone::Mint, ..ChipView::default() });
        }
        if t.outdated {
            chips.push(ChipView { text: "Outdated".into(), tone: Tone::Dim, ..ChipView::default() });
        }
        let tone = if t.resolved { Tone::Dim } else { Tone::Text2 };
        let resolving = self.resolving.contains(&t.id);
        let can_resolve = d.viewer_can_push || d.summary.viewer_is_author;
        // The thread's buttons, all of one style.
        let resolve_button = |label: &str| {
            let label = if resolving { "Working…" } else { label };
            let b = ButtonView { disabled: resolving || !can_resolve, ..button(label, Some("x"), ButtonKind::Default) };
            ItemControl::Button { button: b, hit: item_code(tk, C_RESOLVE) }
        };
        // Show / Hide of a resolved or outdated thread (also ↩, Space or a
        // click on its place).
        let fold = Self::foldable(t).then(|| {
            let label = if folded { "Show".to_string() } else { "Hide".to_string() };
            ItemControl::Button { button: button(&label, Some("↩"), ButtonKind::Default), hit: item_code(tk, C_FOLD) }
        });
        // Folded, like GitHub folds it: one line, with how many comments it
        // holds and who began it, so it is seen there is something to open;
        // Show and Unresolve at its right while selected or pointed at.
        if folded {
            let n = t.comments.len();
            let first = t.comments.first().map(|c| if c.author.login == d.viewer { "you".to_string() } else { c.author.display_name().to_string() }).unwrap_or_default();
            let note = format!("{n} comment{} · {first}", if n == 1 { "" } else { "s" });
            let mut controls: Vec<ItemControl> = fold.into_iter().collect();
            if t.resolved {
                controls.push(resolve_button("Unresolve"));
            }
            let kind = PullKind::Place { path: t.path.clone(), line, chips, folded: true, note, controls };
            st.push(PullRow { height: 28.0, rail: Rail::Dot(Icon::Comment, tone), hit, kind, ..PullRow::default() });
            return;
        }
        let inner = w - 2.0 * CARD_PAD;
        st.in_box(tk, hit, |st| {
            let kind = PullKind::Place { path: t.path.clone(), line, chips, folded: false, note: String::new(), controls: Vec::new() };
            st.push(PullRow { height: BOX_HEAD, card: Some(CardPart::Top), fill: Fill::Strip, rail: Rail::Dot(Icon::Comment, tone), kind, ..PullRow::default() });
            if !t.context.is_empty() {
                st.space(CARD_PAD, Some(CardPart::Middle), Rail::Line);
                let n = t.context.len();
                // The lines a multi-line thread is on, lit: all of its range.
                let range = match (t.start_line, t.line.or(t.original_line)) {
                    _ if moved => None,
                    (Some(a), Some(b)) if a != b => Some((a.min(b), a.max(b))),
                    _ => None,
                };
                for (k, l) in t.context.iter().enumerate() {
                    let at = l.new_line.or(l.old_line).unwrap_or(0);
                    let kind = match l.kind {
                        LineKind::Added => Kind::Added,
                        LineKind::Removed => Kind::Removed,
                        LineKind::Context => Kind::Context,
                    };
                    let lit = range.is_some_and(|(a, b)| (a..=b).contains(&at));
                    let number = l.new_line.or(l.old_line).map(|n| n.to_string()).unwrap_or_default();
                    let code = PullKind::Code { number, numbered: true, text: l.text.replace('\t', "    "), kind, lit, first: k == 0, last: k + 1 == n };
                    st.push(PullRow { height: 20.0, card: Some(CardPart::Middle), rail: Rail::Line, kind: code, ..PullRow::default() });
                }
            }
            for (i, c) in t.comments.iter().enumerate() {
                st.space(if i == 0 { CARD_PAD } else { 8.0 }, Some(CardPart::Middle), Rail::Line);
                let k = stops.len();
                if let Some(a) = anchor(&c.url) {
                    st.anchors.push((a, k));
                }
                stops.push((Stop::Comment { id: c.id.clone(), kind: Some(CommentKind::ReviewComment), thread: Some(t.id.clone()) }, st.rows.len()));
                // Each comment selects as its own, in the thread's box.
                st.in_box(k, item_hit(k), |st| {
                    let text = said(d, &c.author, c.bot, "", Tone::Dim);
                    let (age, controls) = match self.pending_tag(&c.id, &c.body) {
                        Some(tag) => (tag.to_string(), Vec::new()),
                        None => (edited_age(&c.meta, short_age(c.created_at, ctx.now)), self.head_controls(k, &c.id, &c.meta)),
                    };
                    let kind = PullKind::Event { avatar: Some(c.author.display_name().into()), text, age, controls };
                    st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), rail: Rail::Line, kind, ..PullRow::default() });
                    st.body(&c.body, c.minimized.as_deref(), &c.id, Some(k), inner - 24.0, ctx.mono, 24.0, Some(CardPart::Middle), Rail::Line);
                    self.reaction_rows(st, k, &c.id, &c.meta, (24.0, Some(CardPart::Middle), Rail::Line));
                });
            }
            // Reply and resolve, as GitHub ends a thread.
            st.space(8.0, Some(CardPart::Middle), Rail::Line);
            let reply = ItemControl::Button { button: button("Reply…", Some("r"), ButtonKind::Default), hit: item_code(tk, C_REPLY) };
            let mut right: Vec<ItemControl> = fold.into_iter().collect();
            right.push(reply);
            right.push(resolve_button(if t.resolved { "Unresolve" } else { "Resolve conversation" }));
            st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), rail: Rail::Line, kind: PullKind::Controls { left: Vec::new(), right }, ..PullRow::default() });
            st.space(CARD_PAD, Some(CardPart::Bottom), Rail::Line);
        });
    }

    /// Request a review; its picker opens over the page, under it.
    pub(super) fn ask_rows(&self, st: &mut Stack) {
        let label = if self.asking.is_some() { "Close" } else { "Request a review" };
        let b = ItemControl::Button { button: button(label, Some("⇧A"), ButtonKind::Default), hit: ASK_CODE };
        st.push(PullRow { height: 30.0, card: Some(CardPart::Middle), kind: PullKind::Controls { left: vec![b], right: Vec::new() }, ..PullRow::default() });
    }

    /// Quote reply, Edit and Delete of comment `id` (stop `k`), where the
    /// viewer may: the head strip shows them while it is selected or under
    /// the pointer.
    pub(super) fn head_controls(&self, k: usize, id: &str, meta: &CommentMeta) -> Vec<ItemControl> {
        // Anyone's comment can be quoted in a reply.
        let mut right = vec![ItemControl::Button { button: button("Quote reply", None, ButtonKind::Ghost), hit: item_code(k, C_QUOTE) }];
        if meta.can_update {
            right.push(ItemControl::Button { button: button("Edit", None, ButtonKind::Ghost), hit: item_code(k, C_EDIT) });
        }
        if meta.can_delete {
            let deleting = self.deleting.contains(id);
            let b = ButtonView { disabled: deleting, ..button(if deleting { "Deleting…" } else { "Delete" }, None, ButtonKind::Ghost) };
            right.push(ItemControl::Button { button: b, hit: item_code(k, C_DELETE) });
        }
        // With no reaction yet the comment has no row for them: its ☺ is
        // here, last (kept first where the strip is narrow), so selecting
        // the comment changes no height.
        if meta.can_react && !self.has_reactions(id, meta) {
            right.push(ItemControl::React { hit: item_code(k, C_PICK) });
        }
        right
    }

    /// The row under comment `id` (stop `k`): its reactions (with those on
    /// their way) and the add-reaction button when the viewer may react,
    /// from the body's left; then the reaction picker when it is open on
    /// it. `at` is the rows' indent, card part and rail.
    pub(super) fn reaction_rows(&self, st: &mut Stack, k: usize, id: &str, meta: &CommentMeta, at: (f32, Option<CardPart>, Rail)) {
        let (indent, card, rail) = at;
        let mut left = Vec::new();
        for (i, c) in ReactionContent::ALL.into_iter().enumerate() {
            let (count, viewer) = self.reaction_of(id, meta, c);
            if count > 0 {
                left.push(ItemControl::Reaction { emoji: c.emoji().into(), count, mine: viewer, hit: item_code(k, C_REACT + i as u32), key: None });
            }
        }
        // No reaction yet: no row (its ☺ is in the head strip,
        // `head_controls`), so the box has no empty band under the text.
        if left.is_empty() {
            return;
        }
        if meta.can_react {
            left.push(ItemControl::React { hit: item_code(k, C_PICK) });
        }
        st.space(8.0, card, rail);
        st.push(PullRow { height: 26.0, indent, card, rail, kind: PullKind::Controls { left, right: Vec::new() }, ..PullRow::default() });
    }

    /// Comment `id` has a reaction, counting those on their way.
    fn has_reactions(&self, id: &str, meta: &CommentMeta) -> bool {
        ReactionContent::ALL.into_iter().any(|c| self.reaction_of(id, meta, c).0 > 0)
    }

    /// How many of reaction `c` comment `id` has and whether the viewer
    /// gave it, with those on their way counted.
    pub(super) fn reaction_of(&self, id: &str, meta: &CommentMeta, c: ReactionContent) -> (u32, bool) {
        let (count, viewer) = meta.reactions.iter().find(|r| r.content == c).map_or((0, false), |r| (r.count, r.viewer));
        match self.reacting.get(&(id.to_string(), c)) {
            Some(true) if !viewer => (count + 1, true),
            Some(false) if viewer => (count.saturating_sub(1), false),
            _ => (count, viewer),
        }
    }

    /// A resolved or outdated thread: GitHub folds it.
    fn foldable(t: &ReviewThread) -> bool {
        t.resolved || t.outdated
    }

    /// Thread `t` shows its place only, until opened.
    pub(super) fn folded(&self, t: &ReviewThread) -> bool {
        Self::foldable(t) && !self.threads_open.get(&t.id).copied().unwrap_or(false)
    }

    /// Whether any resolved or outdated thread of the page is folded;
    /// None when there is none.
    pub(super) fn any_folded(&self) -> Option<bool> {
        let d = self.detail()?;
        let mut foldable = d.threads.iter().filter(|t| Self::foldable(t)).peekable();
        foldable.peek()?;
        Some(foldable.any(|t| self.folded(t)))
    }

    /// Open thread `id` if it is folded, else fold it.
    pub(super) fn toggle_thread(&mut self, id: &str) -> Reply {
        let Some(t) = self.detail().and_then(|d| d.threads.iter().find(|t| t.id == id)).cloned() else {
            return Reply::Handled;
        };
        if Self::foldable(&t) {
            let open = self.folded(&t);
            self.threads_open.insert(t.id.clone(), open);
            self.rev += 1;
        }
        Reply::Handled
    }

    /// `z`: every resolved and outdated thread opened, or, when all are
    /// open, folded again.
    pub(super) fn toggle_all_threads(&mut self) -> Reply {
        let Some(open) = self.any_folded() else {
            return Reply::Handled;
        };
        let ids: Vec<String> = self.detail().map(|d| d.threads.iter().filter(|t| Self::foldable(t)).map(|t| t.id.clone()).collect()).unwrap_or_default();
        for id in ids {
            self.threads_open.insert(id, open);
        }
        self.rev += 1;
        Reply::Handled
    }

    /// The selected stop is a resolved or outdated thread: its id.
    pub(super) fn foldable_at(&self, ctx: &Ctx) -> Option<String> {
        match self.stop_at(ctx) {
            Some(Stop::Thread { id, .. }) => self.detail().and_then(|d| d.threads.iter().find(|t| t.id == id)).filter(|t| Self::foldable(t)).map(|t| t.id.clone()),
            _ => None,
        }
    }
}
