use super::*;

fn kind_tag(kind: CommentKind) -> &'static str {
    match kind {
        CommentKind::Issue => "issue",
        CommentKind::Review => "review",
        CommentKind::ReviewComment => "thread",
    }
}

fn kind_of(tag: &str) -> Option<CommentKind> {
    [CommentKind::Issue, CommentKind::Review, CommentKind::ReviewComment].into_iter().find(|k| kind_tag(*k) == tag)
}

/// The login of the author of comment `id` of `d`.
fn find_login(d: &PullRequestDetail, id: &str) -> Option<String> {
    if d.summary.id == id {
        return Some(d.summary.author.login.clone());
    }
    let timeline = d.timeline.iter().find_map(|i| match i {
        TimelineItem::Comment(c) if c.id == id => Some(c.author.login.clone()),
        TimelineItem::Review(r) if r.id == id => Some(r.author.login.clone()),
        _ => None,
    });
    timeline.or_else(|| d.threads.iter().flat_map(|t| t.comments.iter()).find(|c| c.id == id).map(|c| c.author.login.clone()))
}

/// A comment of `d` by its node id: its author's name, its text and what
/// the viewer may do with it. The pull request's own id is the
/// description.
/// The comment of `body` in a few words for a dialog: its own first text,
/// not a quote of another comment it starts with (a quote reply), unless
/// it is nothing but quotes; cut at 80 characters.
pub fn excerpt(body: &str) -> String {
    let paras = markdown::reduce(body);
    let text = |p: &markdown::Para| p.spans.iter().map(|s| s.text.as_str()).collect::<String>().trim().to_string();
    let own = paras.iter().filter(|p| p.kind != markdown::ParaKind::Quote).map(text).find(|t| !t.is_empty());
    let first = own.or_else(|| paras.iter().map(text).find(|t| !t.is_empty())).unwrap_or_default();
    if first.chars().count() > 80 { format!("{}…", first.chars().take(80).collect::<String>()) } else { first }
}

/// When comment `id` (the description, a comment, a review, a thread's
/// comment) was written.
fn comment_time(d: &PullRequestDetail, id: &str) -> Option<i64> {
    if d.summary.id == id {
        return Some(d.summary.created_at);
    }
    for item in &d.timeline {
        match item {
            TimelineItem::Comment(c) if c.id == id => return Some(c.created_at),
            TimelineItem::Review(r) if r.id == id => return Some(r.submitted_at),
            _ => {}
        }
    }
    d.threads.iter().flat_map(|t| t.comments.iter()).find(|c| c.id == id).map(|c| c.created_at)
}

pub(super) fn find_comment<'a>(d: &'a PullRequestDetail, id: &str) -> Option<(String, &'a str, &'a CommentMeta)> {
    if d.summary.id == id {
        return Some((d.summary.author.display_name().to_string(), d.body.as_str(), &d.body_meta));
    }
    for item in &d.timeline {
        match item {
            TimelineItem::Comment(c) if c.id == id => return Some((c.author.display_name().to_string(), c.body.as_str(), &c.meta)),
            TimelineItem::Review(r) if r.id == id => return Some((r.author.display_name().to_string(), r.body.as_str(), &r.meta)),
            _ => {}
        }
    }
    d.threads.iter().flat_map(|t| t.comments.iter()).find(|c| c.id == id).map(|c| (c.author.display_name().to_string(), c.body.as_str(), &c.meta))
}

impl Pull {
    /// The selected comment's subject: its id, kind and thread.
    pub(super) fn selected_comment(&self, ctx: &Ctx) -> Option<(String, Option<CommentKind>, Option<String>)> {
        match self.stop_at(ctx)? {
            // One still on its way has no id: nothing to quote, edit or
            // delete yet.
            Stop::Comment { id, .. } if id.is_empty() => None,
            Stop::Comment { id, kind, thread } => Some((id, kind, thread)),
            _ => None,
        }
    }

    /// `q`, or Quote reply: comment `id` quoted (`> ` on each line, a
    /// blank line after) in the composer of its thread, else of the pull
    /// request; after what a kept draft already holds.
    pub(super) fn quote(&mut self, id: &str, thread: Option<&str>) -> Reply {
        let Some(body) = self.detail().and_then(|d| find_comment(d, id)).map(|c| c.1.to_string()) else {
            return Reply::Handled;
        };
        let quoted: String = body.trim_end().lines().map(|l| if l.trim().is_empty() { ">\n".to_string() } else { format!("> {l}\n") }).collect::<String>() + "\n";
        let target = thread.and_then(|t| self.thread_target(t)).unwrap_or(Target::Comment);
        let r = self.compose(target);
        if let Some(key) = self.draft_key() {
            let d = self.drafts.entry(key).or_default();
            d.text = if d.text.trim().is_empty() { quoted } else { format!("{}\n\n{quoted}", d.text.trim_end()) };
            d.cursor = d.text.len();
            d.all = false;
        }
        r
    }

    /// `e`, or Edit: the selected comment (or description) in the field.
    pub(super) fn edit(&mut self, ctx: &Ctx) -> Reply {
        match self.selected_comment(ctx) {
            Some((id, kind, _)) => self.compose(Target::Edit { id, kind }),
            None => Reply::Handled,
        }
    }

    /// ⌫, or Delete: asks before deleting the selected comment.
    pub(super) fn ask_delete(&mut self, ctx: &Ctx) -> Reply {
        let (Some((id, Some(kind), _)), Some(d)) = (self.selected_comment(ctx), self.detail().cloned()) else {
            return Reply::Handled;
        };
        let Some((who, body, meta)) = find_comment(&d, &id) else {
            return Reply::Handled;
        };
        if !meta.can_delete || kind == CommentKind::Review {
            self.fail(d.summary.number, "Not deleted.", "GitHub does not let this account delete it.".into());
            return Reply::Handled;
        }
        if self.deleting.contains(&id) {
            return Reply::Handled;
        }
        let first = excerpt(body);
        let mine = find_login(&d, &id).as_deref() == Some(d.viewer.as_str());
        let by = if mine { "you".to_string() } else { who.clone() };
        let age = comment_time(&d, &id).map(|t| super::shared::ago(super::shared::epoch(ctx.now).saturating_sub(t).max(0) as u64));
        let who = if mine { "your".to_string() } else { format!("{who}’s") };
        let title = vec![Span::plain(&format!("Delete {who} comment?"))];
        let said = match age {
            Some(age) => format!("by {by}, {age}"),
            None => format!("by {by}"),
        };
        let text = vec![Span::plain(&format!("“{first}” ({said}) goes from #{} on GitHub. This cannot be undone.", d.summary.number))];
        let tag = format!("delete:{}:{}:{id}", d.summary.number, kind_tag(kind));
        Reply::Confirm(Dialog::new(&tag, title, text, "Delete", Confirm::CmdBackspace))
    }

    /// Toggle the viewer's `content` reaction on comment `id`; once while
    /// it is on its way.
    pub(super) fn react(&mut self, id: &str, content: ReactionContent, ctx: &Ctx) -> Reply {
        let (Some(d), Some(gh)) = (self.detail().cloned(), ctx.github.handle().cloned()) else {
            return Reply::Handled;
        };
        let Some((_, _, meta)) = find_comment(&d, id) else {
            return Reply::Handled;
        };
        let n = d.summary.number;
        if !meta.can_react {
            self.fail(n, "No reaction.", "GitHub does not take reactions here from this account (a locked conversation, an archived repository).".into());
            return Reply::Handled;
        }
        let key = (id.to_string(), content);
        if self.reacting.contains_key(&key) {
            return Reply::Handled;
        }
        let had = meta.reactions.iter().any(|r| r.content == content && r.viewer);
        self.reacting.insert(key, !had);
        self.picker = None;
        self.clear_failed();
        self.rev += 1;
        let subject = id.to_string();
        ctx.run(Job::new(WRITE_LANE, "pr-react", move |_| Ok::<_, Error>((n, subject.clone(), content, gh.react(&subject, content, !had)))));
        Reply::Handled
    }

    /// `+`, or ☺: the reaction picker of the selected comment, or closes it.
    pub(super) fn toggle_picker(&mut self, id: Option<String>) {
        self.picker = match (id, &self.picker) {
            (Some(id), Some(open)) if *open == id => None,
            (id, _) => id,
        };
        self.rev += 1;
    }

    /// `x`: resolve the selected thread, or unresolve it; once while it is
    /// on its way.
    pub(super) fn resolve(&mut self, ctx: &Ctx) -> Reply {
        let thread = match self.stop_at(ctx) {
            Some(Stop::Thread { id, resolved, .. }) => Some((id, resolved)),
            Some(Stop::Comment { thread: Some(t), .. }) => self.detail().and_then(|d| d.threads.iter().find(|x| x.id == t)).map(|x| (x.id.clone(), x.resolved)),
            _ => None,
        };
        let (Some((id, resolved)), Some(gh), Some(n)) = (thread, ctx.github.handle().cloned(), self.number) else {
            return Reply::Handled;
        };
        if !self.resolving.insert(id.clone()) {
            return Reply::Handled;
        }
        self.resolve_to.insert(id.clone(), !resolved);
        // Its button says it is on its way.
        self.rev += 1;
        self.clear_failed();
        ctx.run(Job::new(WRITE_LANE, "pr-resolve", move |_| Ok::<_, Error>((n, id.clone(), gh.resolve_thread(&id, !resolved)))));
        Reply::Handled
    }

    /// "N:kind:id" was confirmed: that comment of pull request N is
    /// deleted, once, while it is still on the page.
    pub(super) fn confirmed_delete(&mut self, rest: &str, ctx: &Ctx) -> Reply {
        let mut it = rest.splitn(3, ':');
        let (Some(n), Some(kind), Some(id)) = (it.next().and_then(|n| n.parse::<u32>().ok()), it.next().and_then(kind_of), it.next()) else {
            return Reply::Handled;
        };
        if self.number != Some(n) || self.deleting.contains(id) {
            return Reply::Handled;
        }
        let Some(gh) = ctx.github.handle().cloned() else {
            self.fail(n, "Not deleted.", "GitHub can't be reached from here now.".into());
            return Reply::Handled;
        };
        if self.detail().and_then(|d| find_comment(d, id)).is_none() {
            self.fail(n, "Not deleted.", "That comment is no longer on the pull request.".into());
            return Reply::Handled;
        }
        self.deleting.insert(id.to_string());
        self.clear_failed();
        self.rev += 1;
        // Gone from the page at once; back if GitHub refuses.
        self.optimistic(n, format!("delete:{id}"), Patch::Deleted(id.to_string()), ctx);
        let id = id.to_string();
        ctx.run(Job::new(WRITE_LANE, "pr-delete", move |_| Ok::<_, Error>((n, id.clone(), gh.delete_comment(kind, &id)))));
        Reply::Handled
    }
}
