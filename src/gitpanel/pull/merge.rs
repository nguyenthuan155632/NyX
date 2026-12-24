use super::*;

/// The merge as its dialog said: of the head it showed (GitHub refuses
/// it if the branch moved since), the branch deleted after or not, the
/// commit's title (the field's first line) and message (the rest); GitHub's
/// own when the field was emptied, and none for a rebase.
pub(crate) fn merge_options(method: MergeMethod, head: String, check: bool, text: &str, d: &PullRequestDetail) -> MergeOptions {
    let mut opts = MergeOptions::new(method);
    opts.expected_head = Some(head);
    opts.delete_branch = check && d.head_ref_id.is_some() && d.viewer_can_push;
    if method != MergeMethod::Rebase && !text.trim().is_empty() {
        let text = text.trim_start_matches(['\n', ' ']);
        let (subject, body) = text.split_once('\n').unwrap_or((text, ""));
        opts.subject = Some(subject.trim().to_string());
        opts.body = Some(body.trim().to_string());
    }
    opts
}

/// Auto-merge as the merge box offers it.
enum Auto {
    /// On, with this method.
    On(MergeMethod),
    /// Off; the viewer may turn it on.
    Off,
}

/// Auto-merge of `d`, `available` whether the method chosen is allowed: `None` when the repository does not
/// allow it, the viewer may not use it, or it could never merge (a draft,
/// conflicts, a method not allowed).
fn auto_state(d: &PullRequestDetail, available: bool) -> Option<Auto> {
    let a = &d.auto_merge;
    if let Some(m) = a.enabled {
        return Some(Auto::On(m));
    }
    let can = a.allowed && a.can_enable && available && d.summary.state == PrState::Open && d.mergeable != nyx_git::github::Mergeable::Conflicting && !d.head_sha.is_empty();
    can.then_some(Auto::Off)
}

fn method_tag(m: MergeMethod) -> &'static str {
    match m {
        MergeMethod::Squash => "squash",
        MergeMethod::Merge => "merge",
        MergeMethod::Rebase => "rebase",
    }
}

fn method_of(s: &str) -> Option<MergeMethod> {
    [MergeMethod::Squash, MergeMethod::Merge, MergeMethod::Rebase].into_iter().find(|m| method_tag(*m) == s)
}

impl Pull {
    pub(super) fn merging_this(&self) -> bool {
        self.number.is_some_and(|n| self.merging.contains(&n))
    }

    /// The box at the bottom: the reply being written, else the merge box
    /// of an open pull request.
    pub(super) fn dock(&self, ctx: &Ctx) -> Option<Dock> {
        if let Some(t) = &self.reply {
            let rows = self.field_rows(ctx);
            let cols = Self::field_cols(ctx);
            let blank = self.draft().is_none_or(TextArea::is_blank);
            let n = self.number.unwrap_or_default();
            let title = match t {
                Target::Comment => format!("Comment on #{n}"),
                Target::Thread { who, path, .. } => format!("Reply to {who} on {}", path.rsplit('/').next().unwrap_or(path)),
                Target::Edit { kind: None, .. } => format!("Edit the description of #{n}"),
                Target::Edit { kind: Some(CommentKind::Review), .. } => "Edit your review's text".into(),
                Target::Edit { .. } => "Edit comment".into(),
                Target::Title => format!("Edit the title of #{n}"),
            };
            let editing = matches!(t, Target::Edit { .. } | Target::Title);
            let sending = self.sending_this();
            let label = match (sending, editing) {
                (true, true) => "Saving…",
                (true, false) => "Sending…",
                (false, true) => "Save",
                (false, false) => "Send",
            };
            // A title is never empty; a description may be.
            let blank = blank && !matches!(t, Target::Edit { kind: None, .. });
            let placeholder = match t {
                Target::Title => "The title",
                Target::Edit { .. } => "Edit the text",
                Target::Comment => "Leave a comment",
                Target::Thread { .. } => "Write a reply",
            };
            let field = FieldView {
                area: self.draft().map(|d| d.view_wrapped(rows, cols)).unwrap_or_else(|| TextArea::default().view_wrapped(rows, cols)),
                placeholder: placeholder.into(),
                focused: self.typing,
                rows,
                action: FIELD,
                button: Some(ActionView { button: ButtonView { disabled: blank || sending, ..button(label, Some("⌘↩"), ButtonKind::Primary) }, action: SEND }),
                note: None,
                hints: Vec::new(),
                mono: false,
            };
            let cancel = Some(ActionView { button: button("Cancel", None, ButtonKind::Ghost), action: CANCEL });
            return Some(Dock::Reply(ReplyView { title, field, cancel }));
        }
        let d = self.detail()?;
        // Merged or closed: one bar in its tone, nothing to open.
        let state = match d.summary.state {
            PrState::Merged => Some((Icon::Merge, Tone::Purple, "Merged.", format!("Merged into {}.", d.summary.base))),
            PrState::Closed => Some((Icon::Cross, Tone::Danger, "Closed.", "Closed without merging; reopen it from ⋯.".to_string())),
            _ => None,
        };
        if let Some((icon, tone, word, why)) = state {
            return Some(Dock::Merge(MergeView {
                state: Some((icon, tone, word.into())),
                message: vec![why],
                height: BAR_H,
                ..MergeView::default()
            }));
        }
        let mb = merge_box(d);
        let chosen = self.method.or(mb.default).unwrap_or(MergeMethod::Squash);
        let draft = d.summary.state == PrState::Draft;
        // Only the methods the repository allows; their actions keep their
        // place among the three. A draft has none to choose: it cannot be
        // merged.
        let methods: Vec<MethodView> = mb
            .methods
            .iter()
            .enumerate()
            .filter(|(_, m)| d.merge_methods.allows(m.method) && !draft)
            .map(|(k, m)| MethodView {
                label: m.method.label().into(),
                selected: m.method == chosen,
                available: m.available,
                reason: m.reason.as_ref().map(|r| format!("Off: {r}")),
                action: METHOD + k as u8,
            })
            .collect();
        let available = mb.methods.iter().any(|m| m.method == chosen && m.available);
        let merging = self.merging_this();
        let label = if merging { "Merging…".to_string() } else { chosen.label().to_string() };
        // Blocked: the button is there, dim and without its keys, the
        // reason beside it; ⌘↩ does nothing (`ask_merge`).
        let off = mb.blocked || !available || merging;
        let mut b = ButtonView { disabled: off, ..button(&label, (!off).then_some("⌘↩"), ButtonKind::Primary) };
        let mut message = if mb.message.is_empty() { "This branch can be merged.".to_string() } else { mb.message.clone() };
        let mut action = MERGE;
        let auto = auto_state(d, available);
        // The methods can be chosen when it can be merged, or GitHub can
        // merge it later (auto-merge offered or on).
        let live = !mb.blocked || auto.is_some();
        // Blocked by what is still to come (checks, reviews): GitHub can
        // merge it then, when auto-merge is on.
        match auto {
            Some(Auto::On(m)) => {
                message = format!("Auto-merge is on: GitHub merges it ({}) once it can. {message}", m.label().to_lowercase());
                let label = if self.autoing.is_some() { "Working…" } else { "Disable auto-merge" };
                b = ButtonView { disabled: !d.auto_merge.can_disable || self.autoing.is_some(), ..button(label, Some("⌘↩"), ButtonKind::Default) };
                action = AUTO;
            }
            Some(Auto::Off) if mb.blocked => {
                let label = if self.autoing.is_some() { "Working…" } else { "Enable auto-merge" };
                b = ButtonView { disabled: self.autoing.is_some(), ..button(label, Some("⌘↩"), ButtonKind::Primary) };
                action = AUTO;
            }
            _ => {}
        }
        if draft && !d.body_meta.can_update {
            message.push_str(" You can't change this pull request.");
        }
        // The sentence over the box's width (its button is under it),
        // after the word that leads its first line (as `ui::git::pr`
        // draws it).
        let word = if draft {
            "Draft."
        } else if mb.blocked {
            "Blocked."
        } else if mb.ready {
            "Ready."
        } else {
            "Can merge."
        };
        let room = (ctx.width - 2.0 * 12.0 - 25.0).max(120.0);
        let mut lines: Vec<String> = wrap_plain(&format!("{word} {message}"), 12.5, room);
        if let Some(first) = lines.first_mut() {
            *first = first.trim_start_matches(word).trim_start().to_string();
        }
        // A draft cannot be merged: its bar says so, in its own tone, with
        // Ready for review (it asks first) as its one button, the primary
        // one; no merge button and no ⌘↩ merge.
        let state = draft.then(|| (Icon::PullRequest, Tone::Dim, "Draft.".to_string()));
        if draft {
            let off = !d.body_meta.can_update || self.changing.is_some();
            b = ButtonView { disabled: off, ..button("Ready for review", None, ButtonKind::Primary) };
            action = READY;
        }
        // The method is named on its segment above the open box's button:
        // the button says only what it does.
        let open_label = (action == MERGE && !merging).then(|| "Merge".to_string());
        // A draft's message says it cannot be merged: no line above it.
        let note = (!draft && methods.is_empty()).then(|| "No merge method is allowed in this repository.".to_string());
        let open = self.merge_focus;
        Some(Dock::Merge(MergeView {
            height: if open { MergeView::height_for(lines.len(), !methods.is_empty(), note.is_some()) } else { BAR_H },
            methods,
            blocked: mb.blocked,
            ready: mb.ready,
            state,
            live: live && !draft,
            message: lines,
            button: ActionView { button: b, action },
            open_label,
            note,
            open,
            expand: EXPAND,
            focused: self.merge_focus,
        }))
    }

    /// Ask before merging; nothing while blocked. The dialog is for the
    /// head and the method it shows (`MergeAsk`), whatever is read after.
    pub(super) fn ask_merge(&mut self) -> Reply {
        let Some(d) = self.detail() else {
            return Reply::Handled;
        };
        // A draft is never merged: its box offers Ready for review only.
        if d.summary.state == PrState::Draft {
            return Reply::Handled;
        }
        let mb = merge_box(d);
        let chosen = self.method.or(mb.default).unwrap_or(MergeMethod::Squash);
        let available = mb.methods.iter().any(|m| m.method == chosen && m.available);
        if d.summary.state.is_open() && self.reply.is_none() {
            match auto_state(d, available) {
                Some(Auto::On(_)) => return self.ask_auto(false),
                Some(Auto::Off) if mb.blocked => return self.ask_auto(true),
                _ => {}
            }
        }
        // The reply box hides the merge box: nothing to confirm from.
        if !d.summary.state.is_open() || mb.blocked || !available || self.merging_this() || d.head_sha.is_empty() || self.reply.is_some() {
            return Reply::Handled;
        }
        let ask = MergeAsk { number: d.summary.number, head: d.head_sha.clone(), method: chosen };
        let pr = &d.summary;
        let title = vec![Span::plain("Merge "), Span::mono(&format!("#{}", pr.number)), Span::plain("?")];
        let how = match chosen {
            MergeMethod::Squash => "Its commits are squashed into one on ",
            MergeMethod::Merge => "A merge commit joins its commits to ",
            MergeMethod::Rebase => "Its commits are rebased onto ",
        };
        let text = vec![
            Span::plain(&format!("“{}”. {how}", pr.title)),
            Span::mono(&pr.base),
            Span::plain(" on GitHub. This cannot be undone from NyX."),
        ];
        let mut dialog = Dialog::new(&ask.tag(), title, text, chosen.label(), Confirm::CmdEnter);
        // Delete the branch after, as the repository prefers; only a
        // branch of this repository the viewer may push to.
        if d.head_ref_id.is_some() && d.viewer_can_push {
            dialog.check = Some((format!("Delete {} after the merge", pr.head), d.delete_branch_on_merge));
        }
        // The commit's message, as GitHub would write it, to edit.
        if let Some(m) = d.merge_message(chosen) {
            let text = if m.body.trim().is_empty() { m.title.clone() } else { format!("{}\n\n{}", m.title, m.body.trim_end()) };
            dialog = dialog.with_field("The commit's title on the first line, then its message");
            if let Some(f) = dialog.field.as_mut() {
                f.0 = TextArea { cursor: text.len(), text, ..TextArea::default() };
            }
        }
        Reply::Confirm(dialog)
    }

    /// Ask before turning auto-merge on (with the method chosen, for the
    /// head shown) or off.
    fn ask_auto(&mut self, on: bool) -> Reply {
        let Some(d) = self.detail() else {
            return Reply::Handled;
        };
        if self.autoing.is_some() || (on && !d.auto_merge.can_enable) || (!on && !d.auto_merge.can_disable) {
            return Reply::Handled;
        }
        let mb = merge_box(d);
        let chosen = self.method.or(mb.default).unwrap_or(MergeMethod::Squash);
        let pr = &d.summary;
        let n = pr.number;
        let mut title = vec![Span::plain(if on { "Merge " } else { "Stop auto-merge of " }), Span::mono(&format!("#{n}"))];
        title.push(Span::plain(if on { " when it can be?" } else { "?" }));
        let text = if on {
            vec![Span::plain(&format!("“{}”: GitHub merges it ({}) into ", pr.title, chosen.label().to_lowercase())), Span::mono(&pr.base), Span::plain(" once its checks and reviews allow, unless new commits come first.")]
        } else {
            vec![Span::plain(&format!("“{}” is no longer merged by itself; it stays open.", pr.title))]
        };
        let tag = if on { format!("auto:{n}:on:{}:{}", method_tag(chosen), d.head_sha) } else { format!("auto:{n}:off") };
        Reply::Confirm(Dialog::new(&tag, title, text, if on { "Enable auto-merge" } else { "Disable auto-merge" }, Confirm::CmdEnter).primary())
    }

    /// "N:on:method:head" or "N:off" was confirmed: only for the head and
    /// state the dialog showed.
    pub(super) fn confirmed_auto(&mut self, rest: &str, ctx: &Ctx) -> Reply {
        let mut it = rest.splitn(4, ':');
        let (Some(n), Some(on)) = (it.next().and_then(|n| n.parse::<u32>().ok()), it.next().map(|w| w == "on")) else {
            return Reply::Handled;
        };
        let method = it.next().and_then(method_of);
        let head = it.next().unwrap_or_default().to_string();
        if self.number != Some(n) || self.autoing.is_some() {
            return Reply::Handled;
        }
        let Some(d) = self.details.get(&n).map(|l| Arc::clone(&l.detail)) else {
            return Reply::Handled;
        };
        if on && d.head_sha != head {
            self.fail(n, "Auto-merge not on.", format!("#{n} has new commits since you asked. Look them over, then ask again."));
            self.load(ctx);
            return Reply::Handled;
        }
        let Some(gh) = ctx.github.handle().cloned() else {
            self.fail(n, "Not changed.", "GitHub can't be reached from here now.".into());
            return Reply::Handled;
        };
        self.autoing = Some(n);
        self.clear_failed();
        let id = d.summary.id.clone();
        let job = match (on, method) {
            (true, Some(m)) => Job::new(WRITE_LANE, "pr-auto", move |_| Ok::<_, Error>((n, gh.enable_auto_merge(&id, m, &head)))),
            (true, None) => return Reply::Handled,
            (false, _) => Job::new(WRITE_LANE, "pr-auto", move |_| Ok::<_, Error>((n, gh.disable_auto_merge(&id)))),
        };
        ctx.run(job.changing());
        Reply::Handled
    }

    pub(super) fn method_step(&mut self, by: isize) {
        let Some(d) = self.detail() else {
            return;
        };
        let mb = merge_box(d);
        let n = mb.methods.len() as isize;
        if n == 0 {
            return;
        }
        let chosen = self.method.or(mb.default).unwrap_or(MergeMethod::Squash);
        let at = mb.methods.iter().position(|m| m.method == chosen).unwrap_or(0) as isize;
        self.method = Some(mb.methods[(at + by).rem_euclid(n) as usize].method);
    }
}
