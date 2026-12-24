use super::*;

/// The viewer's latest review approves and no review has been asked of
/// them since.
pub(super) fn approval_stands(d: &PullRequestDetail) -> bool {
    d.reviewers.iter().any(|r| !r.team && !r.requested && r.who.login == d.viewer && r.state == nyx_git::github::ReviewState::Approved)
}

impl Review {
    // Writes ------------------------------------------------------------------

    /// GitHub to write with, or why there is none.
    pub(super) fn writer(&self, ctx: &Ctx) -> Result<GitHub, String> {
        if let Some(gh) = ctx.github.handle() {
            return Ok(gh.clone());
        }
        Err(match &ctx.github.access {
            Access::Offline(why) => format!("GitHub can't be reached ({why}). This waits until you're back online."),
            Access::NotSignedIn(_) => "Sign in to GitHub first (gh auth login).".into(),
            Access::GhMissing => "The GitHub CLI (gh) is not installed.".into(),
            _ => "GitHub is not reachable from this repository.".into(),
        })
    }

    pub(super) fn refuse(&mut self, strong: &str, why: impl Into<String>) -> Reply {
        self.failed = Some((strong.into(), why.into()));
        Reply::Handled
    }

    /// `c`: a comment on the cursor's line, in a field under it.
    pub(super) fn comment(&mut self, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        if let Err(why) = self.writer(ctx) {
            return self.refuse("Can't comment.", why);
        }
        let (Some(n), Some(path)) = (self.number, self.current.clone()) else {
            return Reply::Handled;
        };
        let Some(file) = self.file_diff() else {
            return self.refuse("Can't comment here.", "This file has no diff NyX can show, so no line to comment on. Open it on GitHub (o).");
        };
        let Some((c, _, mode)) = self.laid(d, ctx) else {
            return Reply::Handled;
        };
        if c.layout.stops.is_empty() {
            let why = if file.binary { "GitHub takes no comments on a binary file." } else { "This file has no lines in the diff to comment on." };
            return self.refuse("Can't comment here.", why);
        }
        let Some(k) = self.cursor_stop(&c.layout) else {
            return self.refuse("Pick a line.", "Move to the line with j / k, then c.");
        };
        let s = c.layout.stops[k];
        // A range: from its first line to its last, in one hunk.
        let from = self.anchor.and_then(|(h, l, left)| c.layout.stop_of(h, l).map(|a| (a, left))).filter(|(a, _)| *a != k);
        let start = match from {
            Some((a, left)) => {
                let sa = c.layout.stops[a];
                let side_a = match (mode, sa.left, sa.right) {
                    (Mode::Unified, _, _) => Side::Right,
                    (_, Some(_), None) => Side::Left,
                    (_, None, Some(_)) => Side::Right,
                    _ if left => Side::Left,
                    _ => Side::Right,
                };
                if sa.hunk != s.hunk {
                    return self.refuse("Can't comment on these lines.", "GitHub takes a comment on lines of one hunk: choose lines between two @@ headers.");
                }
                match target(file, &sa, side_a) {
                    Ok(t) => Some((t, a)),
                    Err(why) => return self.refuse("Can't comment here.", why),
                }
            }
            None => None,
        };
        match target(file, &s, self.cursor_side(&s, mode)) {
            Ok(t) => {
                // The last line of the range is where the comment goes.
                let (first, t) = match start {
                    Some((a, ka)) if ka > k => (Some(t), a),
                    Some((a, _)) => (Some(a), t),
                    None => (None, t),
                };
                // The cursor on the very line the comment is for.
                self.cursor = Some((t.hunk, t.index));
                self.left = t.side == Side::Left;
                self.anchor = first.as_ref().map(|f| (f.hunk, f.index, f.side == Side::Left));
                let start = first.map(|f| (f.side, f.line));
                self.composing = Some(Draft::Line { number: n, path, side: t.side, line: t.line, start });
                self.typing = true;
                self.failed = None;
                Reply::Handled
            }
            Err(why) => self.refuse("Can't comment here.", why),
        }
    }

    /// The thread under the cursor's line (the first, when several).
    pub(super) fn thread_at_cursor<'a>(&self, d: Option<&'a PullRequestDetail>, ctx: &Ctx) -> Option<&'a ReviewThread> {
        let (c, _, _) = self.laid(d, ctx)?;
        let k = self.cursor_stop(&c.layout)?;
        let d = d?;
        c.inserts.iter().find_map(|i| match i.item {
            Item::Thread { index, stop: Some(s), .. } if s == k => d.threads.get(index),
            _ => None,
        })
    }

    /// Open resolved thread `id`, or fold it again.
    pub(super) fn toggle_thread(&mut self, id: String) {
        if !self.open_threads.remove(&id) {
            self.open_threads.insert(id);
        }
    }

    /// Every resolved thread of the file shown opened, or, when all are
    /// open, folded again.
    pub(super) fn toggle_file_threads(&mut self, d: Option<&PullRequestDetail>) {
        let Some(path) = self.current.clone() else {
            return;
        };
        let ids: Vec<String> = d.map(|d| d.threads.iter().filter(|t| t.resolved && t.path == path).map(|t| t.id.clone()).collect()).unwrap_or_default();
        let open = ids.iter().any(|id| !self.open_threads.contains(id));
        for id in ids {
            if open {
                self.open_threads.insert(id);
            } else {
                self.open_threads.remove(&id);
            }
        }
    }

    pub(super) fn reply_to(&mut self, id: String, ctx: &Ctx) -> Reply {
        if let Err(why) = self.writer(ctx) {
            return self.refuse("Can't reply.", why);
        }
        self.composing = Some(Draft::Reply { thread: id });
        self.typing = true;
        self.failed = None;
        Reply::Handled
    }

    /// Resolve thread `t`, or reopen it; once while that is on its way.
    pub(super) fn resolve(&mut self, t: &ReviewThread, ctx: &Ctx) -> Reply {
        let gh = match self.writer(ctx) {
            Ok(gh) => gh,
            Err(why) => return self.refuse("Not changed.", why),
        };
        let (id, to, n) = (t.id.clone(), !t.resolved, self.number.unwrap_or_default());
        if !self.resolving.insert(id.clone()) {
            return Reply::Handled;
        }
        self.failed = None;
        ctx.run(Job::new(WRITE_LANE, "rv-resolve", move |_| Ok::<_, Error>((n, id.clone(), gh.resolve_thread(&id, to)))));
        Reply::Handled
    }

    /// ⌘↩ in a field: the comment to the pending review, or the reply.
    pub(super) fn send(&mut self, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let Some(key) = self.composing.clone() else {
            return Reply::Handled;
        };
        let Some(body) = self.drafts.get(&key).map(|a| a.text.trim().to_string()).filter(|t| !t.is_empty()) else {
            return Reply::Handled;
        };
        if self.sending.contains(&key) {
            return Reply::Handled;
        }
        let gh = match self.writer(ctx) {
            Ok(gh) => gh,
            Err(why) => return self.refuse("Not sent.", format!("{why} The draft is kept.")),
        };
        let n = self.number.unwrap_or_default();
        let job = match &key {
            Draft::Line { path, side, line, start, .. } => {
                let Some(pr_id) = d.map(|d| d.summary.id.clone()) else {
                    return self.refuse("Not sent.", "The pull request is still loading. The draft is kept.");
                };
                let comment = LineComment { path: path.clone(), line: *line, side: *side, start: start.map(|(s, l)| (l, s)), body };
                let k = key.clone();
                Job::new(WRITE_LANE, "rv-comment", move |_| Ok::<_, Error>((n, k, gh.add_review_comment(&pr_id, &comment))))
            }
            Draft::Reply { thread } => {
                let (id, k) = (thread.clone(), key.clone());
                Job::new(WRITE_LANE, "rv-reply", move |_| Ok::<_, Error>((n, k, gh.reply(&id, &body))))
            }
        };
        self.sending.insert(key);
        self.failed = None;
        ctx.run(job);
        Reply::Handled
    }

    /// The bar's submit and discard: refused with why, or asked first.
    pub(super) fn ask(&mut self, what: u8, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let Some(d) = d.filter(|d| Some(d.summary.number) == self.number) else {
            return Reply::Handled;
        };
        if self.busy.contains_key(&d.summary.number) {
            return Reply::Handled;
        }
        if let Err(why) = self.writer(ctx) {
            return self.refuse("Not submitted.", why);
        }
        let pr = &d.summary;
        let number = format!("#{}", pr.number);
        let pending = self.pending_review(Some(d)).cloned();
        let pin = |tag| Asked { tag, number: pr.number, head: d.head_sha.clone(), pending: pending.as_ref().map(|p| p.id.clone()) };
        if what == DISCARD {
            let Some(p) = &pending else {
                return self.refuse("Nothing to discard.", "There is no pending review on this pull request.");
            };
            let title = vec![Span::plain("Discard your pending review on "), Span::mono(&number), Span::plain("?")];
            let text = vec![Span::plain(&format!("{}. They are deleted from GitHub; this cannot be undone.", p.summary().replace("No comments yet", "It has no comments")))];
            self.asked = Some(pin("rv-discard"));
            return Reply::Confirm(Dialog::new("rv-discard", title, text, "Discard", Confirm::CmdBackspace));
        }
        if pr.viewer_is_author && what != SUBMIT_COMMENT {
            return self.refuse("Not on your own pull request.", own_reason(what));
        }
        if what == SUBMIT_APPROVE && pending.is_none() && approval_stands(d) {
            return self.refuse("Already approved.", "Your approval stands on this pull request.");
        }
        let (tag, label, shortcut, verb) = match what {
            SUBMIT_APPROVE => ("rv-approve", "Approve", Confirm::CmdEnter, "Approve "),
            SUBMIT_CHANGES => ("rv-changes", "Request changes", Confirm::ShiftCmdEnter, "Request changes on "),
            _ => ("rv-comment-review", "Comment", Confirm::AltEnter, "Submit your comments on "),
        };
        let title = vec![Span::plain(verb), Span::mono(&number), Span::plain("?")];
        let with = match &pending {
            Some(p) if p.comments > 0 => format!("Your pending review ({}) goes with it", p.summary()),
            _ => "No line comments go with it".into(),
        };
        let text = vec![Span::plain(&format!("“{}”. {with}; everyone on the pull request sees it.", pr.title))];
        self.asked = Some(pin(tag));
        Reply::Confirm(Dialog::new(tag, title, text, label, shortcut).with_field("Summary (optional)").primary())
    }

    /// A submit or discard dialog was confirmed: done for the pull
    /// request, head and pending review it was opened on, or refused with
    /// why when any of them changed under it (a push, a review read again).
    pub fn confirmed(&mut self, tag: &str, text: &str, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let Some(asked) = self.asked.take().filter(|a| a.tag == tag) else {
            return Reply::Handled;
        };
        let Some(d) = d.filter(|d| Some(d.summary.number) == self.number && d.summary.number == asked.number) else {
            return Reply::Handled;
        };
        let gh = match self.writer(ctx) {
            Ok(gh) => gh,
            Err(why) => return self.refuse("Not submitted.", why),
        };
        let n = d.summary.number;
        if self.busy.contains_key(&n) {
            return Reply::Handled;
        }
        let pending = self.pending_review(Some(d)).map(|p| p.id.clone());
        if tag == "rv-discard" {
            let Some(id) = pending.filter(|id| asked.pending.as_ref() == Some(id)) else {
                return self.refuse("Not discarded.", "Your pending review changed since you asked. Look at it again, then discard.");
            };
            self.busy.insert(n, (DISCARD, "Discarding…"));
            self.failed = None;
            ctx.run(Job::new(WRITE_LANE, "rv-discard", move |_| Ok::<_, Error>((n, gh.discard_review(&id)))));
            return Reply::Handled;
        }
        if d.head_sha != asked.head || pending != asked.pending {
            self.reload = true;
            let why = if d.head_sha != asked.head { format!("#{n} has new commits since you asked. Look them over, then submit again.") } else { "Your pending review changed since you asked. Look at it again, then submit.".to_string() };
            return self.refuse("Review not submitted.", why);
        }
        let event = match tag {
            "rv-approve" => ReviewEvent::Approve,
            "rv-changes" => ReviewEvent::RequestChanges,
            "rv-comment-review" => ReviewEvent::Comment,
            _ => return Reply::Ignored,
        };
        if d.summary.viewer_is_author && event != ReviewEvent::Comment {
            return Reply::Handled;
        }
        // On the head and the pending review the dialog was opened on, so
        // GitHub cannot put it on a commit pushed since or on another
        // pending review.
        let (pr_id, body, head, pending) = (d.summary.id.clone(), text.trim().to_string(), asked.head, asked.pending);
        let from = match event {
            ReviewEvent::Approve => SUBMIT_APPROVE,
            ReviewEvent::RequestChanges => SUBMIT_CHANGES,
            _ => SUBMIT_COMMENT,
        };
        self.busy.insert(n, (from, "Submitting…"));
        self.submitting.insert(n, Submitted { event, body: body.clone(), pending: pending.clone() });
        self.failed = None;
        ctx.run(Job::new(WRITE_LANE, "rv-submit", move |_| {
            let shown = ReviewTarget { head: Some(head.as_str()).filter(|h| !h.is_empty()), pending: pending.as_deref() };
            Ok::<_, Error>((n, gh.submit_review_as_shown(&pr_id, &shown, event, Some(&body))))
        }));
        Reply::Handled
    }
}

/// Why GitHub refuses `what` on the viewer's own pull request.
fn own_reason(what: u8) -> &'static str {
    if what == SUBMIT_APPROVE {
        "GitHub does not let the author of a pull request approve it. Comment instead (⌥↩)."
    } else {
        "GitHub does not let the author of a pull request request changes on it. Comment instead (⌥↩)."
    }
}
