//! The section's views: the list of changes, and a file's diff.

use super::*;

impl Overview {
    /// Characters a row of the message field holds: it wraps there (the
    /// mono font, 12.5 points, in the card's padding).
    pub(super) fn field_cols(ctx: &Ctx) -> usize {
        super::textarea::cols_for(ctx.width - 2.0 * crate::ui::git::cards::CARD_PAD, 12.5, ctx.mono)
    }

    /// Rows of the message field: its text's, wrapped, from 3 up to
    /// `FIELD_MAX`; past that it scrolls.
    fn field_rows(&self, ctx: &Ctx) -> usize {
        self.draft(ctx).map_or(1, |d| d.rows_wrapped(Self::field_cols(ctx))).clamp(FIELD_MIN, FIELD_MAX)
    }

    fn height(&self, item: Item, st: &Status, ctx: &Ctx) -> f32 {
        match item {
            Item::Branch => branch_card_in(st, ctx).height() + CARD_GAP,
            Item::Head => HEAD_H,
            Item::Field => FieldView::height(self.field_rows(ctx)),
            Item::Label(_) => 26.0,
            Item::File(..) => 28.0,
            Item::Clean => CLEAN_H,
            Item::End => END_H,
            Item::AttentionHead => HEAD_H,
            Item::Attention(_) => crate::ui::git::pr::ATTENTION_H,
            Item::AttentionEnd => END_H,
            Item::AttentionGap => CARD_GAP,
        }
    }

    fn row(&self, item: Item, st: &Status, ctx: &Ctx) -> RowView {
        let block = |kind: Block, height: f32, card: Option<CardPart>| RowView::Block(BlockView { height, card, kind });
        match item {
            Item::Branch => {
                let card = branch_card_in(st, ctx);
                let h = card.height() + CARD_GAP;
                block(Block::Branch(card), h, None)
            }
            Item::Head => {
                let anything = !st.unstaged.is_empty() || !st.untracked.is_empty();
                // Commit… opens the message field, which says why a commit
                // cannot be made yet: a message can be written meanwhile.
                // A clean tree has nothing to stage; the field open has its
                // own Commit button.
                let mut buttons = Vec::new();
                if anything {
                    buttons.push(button("Stage all", ButtonKind::Ghost, None, "⇧S", false, ACT_STAGE_ALL));
                }
                if !self.field {
                    buttons.push(button("Commit…", ButtonKind::Primary, Some(Icon::Commit), "c", false, ACT_COMMIT_FIELD));
                }
                let head = CardHead { title: "Working tree".into(), sub: summary(st), buttons };
                block(Block::Head(head), HEAD_H, Some(CardPart::Top))
            }
            Item::Field => {
                let rows = self.field_rows(ctx);
                let state = commit_state(st, self.committing);
                let blank = self.draft(ctx).is_none_or(TextArea::is_blank);
                let label = if self.committing { "Committing…" } else { "Commit" };
                let note = match &state {
                    Err(why) => Some(why.clone()),
                    Ok(()) if blank => Some("Write a message to commit".into()),
                    Ok(()) => None,
                };
                let hints = if self.editing {
                    vec![Hint::new(&["↩"], "new line"), Hint::new(&["Esc"], "leave")]
                } else {
                    vec![Hint::new(&["c"], "write")]
                };
                let f = FieldView {
                    area: self.draft(ctx).map(|d| d.view_wrapped(rows, Self::field_cols(ctx))).unwrap_or_else(|| TextArea::default().view_wrapped(rows, Self::field_cols(ctx))),
                    placeholder: "Commit message: a summary line, a blank line, then the details".into(),
                    mono: true,
                    focused: self.editing,
                    rows,
                    action: ACT_FIELD,
                    button: Some(button(label, ButtonKind::Primary, Some(Icon::Commit), "⌘↩", state.is_err() || blank, ACT_COMMIT)),
                    note,
                    hints,
                };
                block(Block::Field(f), FieldView::height(rows), Some(CardPart::Middle))
            }
            Item::Label(g) => {
                let text = match g {
                    Group::Staged => "Staged",
                    Group::Unstaged => "Unstaged",
                    Group::Untracked => "Untracked",
                };
                RowView::Label { text: text.into(), count: Some(files(st, g).len()), button: discarding::discard_all_button(st, g) }.in_card()
            }
            Item::File(g, i) => match files(st, g).get(i) {
                Some(f) => RowView::One(file_row(g, f)).in_card(),
                None => block(Block::Space, 28.0, Some(CardPart::Middle)),
            },
            Item::Clean => block(Block::Notice(self.clean(st, ctx)), CLEAN_H, Some(CardPart::Middle)),
            Item::End => block(Block::Space, END_H, Some(CardPart::Bottom)),
            Item::AttentionHead => {
                let n = attention(ctx).len();
                let head = CardHead { title: "Needs your attention".into(), sub: format!("{n} · ↩ open"), buttons: Vec::new() };
                block(Block::Head(head), HEAD_H, Some(CardPart::Top))
            }
            Item::Attention(i) => match attention(ctx).get(i) {
                Some(a) => RowView::Pr(crate::ui::git::pr::Line::Attention(attention_row(a, ctx))).in_card(),
                None => block(Block::Space, crate::ui::git::pr::ATTENTION_H, Some(CardPart::Middle)),
            },
            Item::AttentionEnd => block(Block::Space, END_H, Some(CardPart::Bottom)),
            Item::AttentionGap => block(Block::Space, CARD_GAP, None),
        }
    }

    /// "Working tree clean", with Push when commits wait to be pushed.
    fn clean(&self, st: &Status, ctx: &Ctx) -> NoticeView {
        let mut text = Vec::new();
        let waiting = match (&st.head, &st.upstream) {
            (Head::Branch { name, sha: Some(_) }, up) => {
                text.extend([Span::plain("Nothing to commit on "), Span::mono(name), Span::plain(".")]);
                match up {
                    Some(u) if !u.gone && u.ahead > 0 => {
                        let n = u.ahead;
                        text.push(Span::plain(&format!(" {n} commit{} waiting to be pushed.", if n == 1 { " is" } else { "s are" })));
                        true
                    }
                    None if ctx.git.has_remote => {
                        text.push(Span::plain(" The branch is not on the remote yet."));
                        true
                    }
                    _ => false,
                }
            }
            (Head::Branch { name, sha: None }, _) => {
                text.extend([Span::plain("Nothing to commit on "), Span::mono(name), Span::plain(" yet: add files to start.")]);
                false
            }
            (Head::Detached { sha }, _) => {
                text.extend([Span::plain("Nothing to commit at "), Span::mono(super::shared::short_sha(sha)), Span::plain(".")]);
                false
            }
        };
        let sync = sync_state(st, ctx.git.has_remote, ctx.git.running(REMOTE));
        let actions = if waiting {
            let label = if matches!(ctx.git.running(REMOTE), Some("push" | "force_push")) { "Pushing…" } else { "Push" };
            vec![ButtonView { label: label.into(), kind: ButtonKind::Primary, icon: Some(Icon::Push), keys: Some("p".into()), disabled: sync.push.is_err() }]
        } else {
            Vec::new()
        };
        NoticeView { icon: Icon::Check, tone: Tone::Mint, title: "Working tree clean".into(), text, actions, note: Vec::new() }
    }

    pub(super) fn list_view(&self, ctx: &Ctx) -> ScreenView {
        let footer = if self.editing {
            vec![Hint::new(&["⌘↩"], "commit"), Hint::new(&["↩"], "new line"), Hint::new(&["Esc"], "leave the field")]
        } else {
            let clean = Self::status(ctx).is_some_and(|st| st.staged.is_empty() && st.unstaged.is_empty() && st.untracked.is_empty());
            let mut v = vec![Hint::new(&["j", "k"], "move")];
            if !clean {
                v.extend([Hint::new(&["↩"], "diff"), Hint::new(&["s"], "stage"), Hint::new(&["u"], "unstage"), Hint::new(&["⌫"], "discard")]);
            }
            v.extend([Hint::new(&["c"], "commit"), Hint::new(&["?"], "shortcuts")]);
            v
        };
        let repo = ctx.repo;
        let body = match (Self::status(ctx), &ctx.git.error) {
            _ if repo.dir.is_none() => screen::loading("Reading the working tree…", Icon::Grid),
            _ if repo.root.is_none() => {
                let mut b = screen::not_a_repo(&repo.shown_dir());
                if let (Body::Notice(n), Some(e)) = (&mut b, &ctx.git.error) {
                    n.note = vec![Span::plain(&e.to_string())];
                }
                b
            }
            _ if ctx.git.first_load() => screen::loading("Reading the working tree…", Icon::Grid),
            (None, Some(Error::GitMissing)) => screen::git_missing(),
            (None, Some(Error::NotARepository)) => screen::not_a_repo(&repo.shown_dir()),
            (None, Some(e)) => screen::read_failed(&e.to_string()),
            (None, None) => screen::loading("Reading the working tree…", Icon::Grid),
            (Some(st), _) => {
                // Kept from last time, read again now: faded until then.
                let mut v = ScreenView { banner: self.banner(ctx), banner_done: self.tells_of_discard(ctx), footer, stale: ctx.git.kept, ..ScreenView::default() };
                v.body = Body::Window(self.window(st, ctx, &v));
                return v;
            }
        };
        ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() }
    }

    fn banner(&self, ctx: &Ctx) -> Option<BannerView> {
        let retry = |keys: bool| ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: keys.then(|| "r".into()), disabled: false };
        if let Some(p) = &self.problem {
            return Some(BannerView { strong: p.strong.clone(), text: p.text.clone(), action: p.retry.map(|_| retry(true)) });
        }
        let unread = ctx.git.error.as_ref().map(|e| BannerView { strong: "Could not read the status.".into(), text: format!("{e} Showing what was read before."), action: Some(retry(true)) });
        unread.or_else(|| self.discarded_banner())
    }

    /// The banner is the one with Undo, and not of something that went wrong.
    pub(super) fn tells_of_discard(&self, ctx: &Ctx) -> bool {
        self.problem.is_none() && ctx.git.error.is_none() && self.detail.error.is_none() && self.discarded_banner().is_some()
    }

    /// The rows near the view, with every row's height.
    fn window(&self, st: &Status, ctx: &Ctx, v: &ScreenView) -> RowWindow {
        let all = items_with(st, self.field, attention(ctx).len());
        let heights: Vec<f32> = all.iter().map(|&i| self.height(i, st, ctx)).collect();
        let stops: Vec<bool> = all.iter().map(|i| matches!(i, Item::File(..) | Item::Attention(_))).collect();
        let room = (ctx.room - super::above_list(v)).max(0.0);
        let tops = super::tops(&heights);
        // A view's worth either side, so a step or a page has its rows.
        let (lo, hi) = (ctx.top - room, ctx.top + 2.0 * room);
        let first = tops.partition_point(|&t| t < lo).saturating_sub(1);
        let end = tops.partition_point(|&t| t <= hi).max(first).min(all.len());
        let rows = all[first..end].iter().map(|&i| self.row(i, st, ctx)).collect();
        RowWindow { heights, stops, first, rows }
    }

    pub(super) fn detail_view(&self, ctx: &Ctx) -> ScreenView {
        let d = &self.detail;
        let footer = vec![Hint::new(&["j", "k"], "scroll"), Hint::new(&["s"], "stage"), Hint::new(&["u"], "unstage"), Hint::new(&["⌫"], "discard"), Hint::new(&["Esc"], "back")];
        let mut v = ScreenView { footer, back: Some(screen::back_button("← Overview", ACT_BACK)), ..ScreenView::default() };
        if let Some(e) = &d.error {
            v.banner = Some(BannerView { strong: "Could not read the diff.".into(), text: e.to_string(), action: Some(ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: Some("r".into()), disabled: false }) });
        } else if let Some(p) = &self.problem {
            v.banner = Some(BannerView { strong: p.strong.clone(), text: p.text.clone(), action: None });
        } else if self.tells_of_discard(ctx) {
            (v.banner, v.banner_done) = (self.discarded_banner(), true);
        }
        let name = d.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        v.body = if d.gone {
            screen::empty(
                Icon::Check,
                Tone::Mint,
                "No changes left",
                vec![Span::mono(&name), Span::plain(" was staged, committed or put back, or is gone. Esc goes back.")],
                Vec::new(),
            )
        } else if let Some(p) = &d.pane {
            let room = (ctx.room - if v.banner.is_some() { BANNER_H + GAP } else { 0.0 }).max(0.0);
            let mut diff = p.view(ctx.width, room, ctx.mono);
            // Its header stages, unstages or discards the file, as the keys do.
            diff.buttons = d.group.zip(d.change.as_ref()).map(|(g, f)| file_buttons(g, f)).unwrap_or_default();
            Body::Diff(diff)
        } else if d.error.is_some() {
            screen::read_failed("The diff could not be read.")
        } else {
            screen::loading("Reading the diff…", Icon::Commit)
        };
        v
    }

    pub(super) fn detail_room(&self, ctx: &Ctx) -> f32 {
        let banner = self.detail.error.is_some() || self.problem.is_some() || self.tells_of_discard(ctx);
        (ctx.room - if banner { BANNER_H + GAP } else { 0.0 }).max(0.0)
    }
}
