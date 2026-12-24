use super::*;

/// Check out pull request `number` with gh (in the list and on the page).
pub fn checkout_job(gh: GitHub, number: u32) -> Job {
    Job::new(WRITE_LANE, "pr-checkout", move |_| gh.checkout(number)).changing()
}

/// The first wait, and the longest, before reading again a pull request
/// GitHub is still checking.
const UNKNOWN_FIRST: std::time::Duration = std::time::Duration::from_secs(2);
const UNKNOWN_MOST: std::time::Duration = std::time::Duration::from_secs(30);

impl Pull {
    pub fn number(&self) -> Option<u32> {
        self.number
    }

    pub(super) fn detail(&self) -> Option<&Arc<PullRequestDetail>> {
        self.number.and_then(|n| self.details.get(&n)).map(|l| &l.detail)
    }

    pub(super) fn pr(&self) -> Option<&PullRequest> {
        self.detail().map(|d| &d.summary).or(self.summary.as_ref())
    }

    /// Show pull request `number` (`summary` is its row, while it loads).
    pub fn open(&mut self, number: u32, summary: Option<PullRequest>, ctx: &Ctx) {
        if self.number != Some(number) {
            self.tab = Tab::Conversation;
            self.scroll = 0.0;
            self.stop = None;
            self.method = None;
            self.merge_focus = false;
            // The reply, the selection and the method were for the other
            // one; its drafts, sends and merges stay its own (keyed by
            // number), and so does why one of them failed.
            self.reply = None;
            self.typing = false;
            self.review = None;
            self.error = None;
            self.inner = None;
            self.menu = None;
            self.picker = None;
            self.log = None;
            self.asking = None;
        }
        self.number = Some(number);
        self.summary = summary;
        self.load_kept(ctx);
        self.load(ctx);
    }

    /// Show the detail kept on disk at once, while GitHub is read: asked
    /// once per pull request, and only when none was read this session.
    fn load_kept(&mut self, ctx: &Ctx) {
        let Some(n) = self.number else {
            return;
        };
        if self.details.contains_key(&n) || !self.kept_asked.insert(n) {
            return;
        }
        let Some((gh, dir)) = ctx.github.kept() else {
            return;
        };
        ctx.run(Job::new(CACHE_LANE, "pr-kept", move |_| Ok::<_, Error>((n, gh.load_in_group::<PullRequestDetail>(&dir, DETAIL_GROUP, &n.to_string())))));
    }

    /// Save the details changed since the last call, as they show (what
    /// writes laid over them included), so a copy read from disk is never
    /// older than what was shown.
    pub fn flush(&mut self, ctx: &Ctx) {
        if self.unsaved.is_empty() {
            return;
        }
        let Some((gh, dir)) = ctx.github.kept() else {
            self.unsaved.clear();
            return;
        };
        for n in std::mem::take(&mut self.unsaved) {
            let Some(l) = self.details.get(&n) else {
                continue;
            };
            if self.saved.get(&n).is_some_and(|s| Arc::ptr_eq(s, &l.detail) || **s == *l.detail) {
                continue;
            }
            self.saved.insert(n, Arc::clone(&l.detail));
            let (detail, at, gh, dir) = (Arc::clone(&l.detail), epoch(l.at), gh.clone(), dir.clone());
            ctx.run(Job::new(CACHE_LANE, "pr-save", move |_| {
                // A cache that cannot be written only loses the next quick open.
                let _ = gh.save_in_group(&dir, DETAIL_GROUP, &n.to_string(), &Cached { value: &*detail, fetched_at: at }, DETAIL_BOUND);
                Ok::<_, Error>(())
            }));
        }
    }

    pub(super) fn load(&mut self, ctx: &Ctx) {
        let (Some(n), Some(gh)) = (self.number, ctx.github.handle().cloned()) else {
            return;
        };
        self.loading = true;
        // The ↻ button says it reads.
        self.rev += 1;
        self.asked = Some(Instant::now());
        ctx.run(Job::new(PULL_LANE, "pr-detail", move |_| gh.pull_request(n).map(|d| (n, d))).coalesced());
        if self.tab == Tab::Files {
            self.load_files(ctx);
        }
    }

    /// GitHub is still checking whether the pull request shown can be
    /// merged (it works that out after a push, and says UNKNOWN until it
    /// has): read it again after 2 s, then a wait twice as long each time,
    /// up to 30 s, until it knows. Whether a read was asked, and when the
    /// next is due.
    pub fn due(&mut self, now: Instant, ctx: &Ctx) -> (bool, Option<Instant>) {
        let mut asked = false;
        // Read again a moment after a write, as `touched` asked.
        if self.again.first().is_some_and(|&t| t <= now) {
            self.again.retain(|&t| t > now);
            if self.number.is_some() && !self.loading {
                self.load(ctx);
                asked = true;
            }
        }
        let again = self.again.first().copied();
        let (pulled, next) = self.due_unknown(now, ctx);
        let next = [next, again].into_iter().flatten().min();
        (asked || pulled, next)
    }

    /// A refusal said a moment ago goes by itself (`NOTICE_FOR`): whether
    /// it went now, and when it goes. It reads nothing, so it is asked in
    /// unfocused windows too (`Screen::expire`).
    pub fn expire(&mut self, now: Instant) -> (bool, Option<Instant>) {
        if self.failed_until.is_some_and(|t| t <= now) {
            self.failed = None;
            self.failed_until = None;
            return (true, None);
        }
        (false, self.failed_until)
    }

    /// `due` for a merge state GitHub is still working out.
    fn due_unknown(&mut self, now: Instant, ctx: &Ctx) -> (bool, Option<Instant>) {
        let checking = self.detail().is_some_and(|d| d.summary.state.is_open() && d.merge_state == nyx_git::github::MergeState::Unknown);
        if !checking {
            self.unknown = None;
            return (false, None);
        }
        let (at, wait) = *self.unknown.get_or_insert((now + UNKNOWN_FIRST, UNKNOWN_FIRST));
        if at > now {
            return (false, Some(at));
        }
        if self.loading {
            // The answer comes first; the next read is after it.
            self.unknown = Some((now + wait, wait));
            return (false, Some(now + wait));
        }
        let next = (wait * 2).min(UNKNOWN_MOST);
        self.unknown = Some((now + next, next));
        self.load(ctx);
        (true, Some(now + next))
    }

    /// Read again now (the review wrote to GitHub).
    pub fn reload(&mut self, ctx: &Ctx) {
        if self.number.is_some() {
            self.load(ctx);
        }
    }

    /// Read again when not read lately (the store read GitHub again).
    pub fn load_if_old(&mut self, ctx: &Ctx) {
        if self.number.is_some() && !self.loading && self.asked.is_none_or(|t| t.elapsed().as_secs() > 60) {
            self.load(ctx);
        }
    }

    pub(super) fn load_files(&mut self, ctx: &Ctx) {
        let (Some(n), Some(gh)) = (self.number, ctx.github.handle().cloned()) else {
            return;
        };
        // Being read for this one. A read for another is replaced: its
        // answer, older than this ask, is dropped by the worker.
        if self.files_loading == Some(n) {
            return;
        }
        self.files_loading = Some(n);
        ctx.run(Job::new(FILES_LANE, "pr-files", move |_| gh.pull_request_files(n).map(|f| (n, f))).coalesced());
    }

    /// The viewer, as pull request `n`'s page knows them (else the
    /// account's login).
    pub(super) fn viewer(&self, n: u32, ctx: &Ctx) -> Option<Person> {
        let d = self.details.get(&n).map(|l| &l.detail);
        let login = d.map(|d| d.viewer.clone()).filter(|v| !v.is_empty()).or_else(|| ctx.github.login.clone())?;
        // Their name, where the page has it.
        let name = d.and_then(|d| {
            let people = d.reviewers.iter().map(|r| &r.who).chain(std::iter::once(&d.summary.author));
            people.into_iter().find(|p| p.login == login).and_then(|p| p.name.clone())
        });
        Some(Person { login, name })
    }

    /// What actions here changed since the last call.
    pub fn take_patches(&mut self) -> Vec<(u32, Patch)> {
        std::mem::take(&mut self.patches)
    }

    /// What failed writes had laid over the page (`withdraw`).
    pub fn take_withdrawn(&mut self) -> Vec<(u32, Patch)> {
        std::mem::take(&mut self.withdrawn)
    }

    /// A write (`key`) shows at once: `p` laid over pull request `n` now,
    /// before GitHub answers, kept to be put back if it fails; and handed
    /// to `Pulls` (`take_patches`), which lays it over the reads that come
    /// before GitHub has it. The selection stays on what it was on.
    pub(super) fn optimistic(&mut self, n: u32, key: String, p: Patch, ctx: &Ctx) {
        let Some(before) = self.details.get(&n).map(|l| Arc::clone(&l.detail)) else {
            return;
        };
        let stop = if Some(n) == self.number { self.stop_at(ctx) } else { None };
        self.patch(n, &p);
        let after = self.details.get(&n).map_or(0, |l| Arc::as_ptr(&l.detail) as usize);
        self.pending.push(Pending { n, key, patch: p.clone(), before, after });
        self.patches.push((n, p));
        self.keep_stop(stop, ctx);
    }

    /// The selection back on `stop` (found by what it is), the rows having
    /// changed; none when it is gone.
    fn keep_stop(&mut self, stop: Option<Stop>, ctx: &Ctx) {
        if let Some(s) = stop {
            self.stop = self.laid(ctx).and_then(|laid| laid.stops.iter().position(|(t, _)| t.same(&s)));
            self.inner = None;
        }
    }

    /// The write `key` on pull request `n` failed: what it showed goes. The
    /// detail from before it comes back while nothing has changed it
    /// since; else the comment it added is taken out, and the page is read
    /// again (a delete or an edit put back as GitHub has it).
    pub(super) fn withdraw(&mut self, n: u32, key: &str, ctx: &Ctx) {
        let Some(i) = self.pending.iter().position(|p| p.n == n && p.key == key) else {
            return;
        };
        let p = self.pending.remove(i);
        // Not handed to `Pulls` yet: it never will be; else taken back.
        let queued = self.patches.len();
        self.patches.retain(|q| !(q.0 == n && q.1 == p.patch));
        if self.patches.len() == queued {
            self.withdrawn.push((n, p.patch.clone()));
        }
        let stop = if Some(n) == self.number { self.stop_at(ctx) } else { None };
        let mut read = false;
        if let Some(l) = self.details.get_mut(&n) {
            if Arc::as_ptr(&l.detail) as usize == p.after {
                l.detail = p.before;
            } else {
                let d = Arc::make_mut(&mut l.detail);
                match &p.patch {
                    Patch::Commented { who, body, .. } => {
                        let before = d.timeline.len();
                        d.timeline.retain(|i| !matches!(i, TimelineItem::Comment(c) if c.id.is_empty() && c.author.login == who.login && c.body == *body));
                        if d.timeline.len() < before {
                            d.summary.comments = d.summary.comments.saturating_sub(1);
                        }
                    }
                    Patch::Replied { thread, who, body, .. } => {
                        let threads = d.timeline.iter_mut().filter_map(|i| if let TimelineItem::Thread(t) = i { Some(t) } else { None }).chain(d.threads.iter_mut());
                        for t in threads.filter(|t| t.id == *thread) {
                            t.comments.retain(|c| !(c.id.is_empty() && c.author.login == who.login && c.body == *body));
                        }
                    }
                    _ => read = true,
                }
            }
            self.unsaved.insert(n);
            self.rev += 1;
        }
        // The writes made after it, laid again over what came back.
        let later: Vec<Patch> = self.pending.iter().filter(|q| q.n == n).map(|q| q.patch.clone()).collect();
        for q in &later {
            self.patch(n, q);
        }
        if read && Some(n) == self.number && !self.loading {
            self.load(ctx);
        }
        // A comment that comes back from a failed delete is selected again,
        // as it was when it was deleted.
        let stop = match (&p.patch, stop) {
            (Patch::Deleted(id), None) if Some(n) == self.number => self.detail().and_then(|d| find_comment(d, id)).map(|_| Stop::Comment { id: id.clone(), kind: None, thread: None }),
            (_, s) => s,
        };
        self.keep_stop(stop, ctx);
    }

    /// The text of a write that failed back in its composer, open again
    /// when its pull request shows and no other composer is open; else
    /// kept as the draft of what it was written to.
    pub(super) fn reopen(&mut self, key: (u32, String), text: String, target: Target) {
        let cursor = text.len();
        self.drafts.insert(key.clone(), TextArea { text, cursor, ..TextArea::default() });
        if Some(key.0) == self.number && self.reply.is_none() {
            self.reply = Some(target);
            self.typing = true;
            self.merge_focus = false;
            self.rev += 1;
        }
    }

    /// The tag in the head of comment `id` (saying `body`) while a write
    /// of it is on its way: a new one "Sending…", an edit "Saving…".
    pub(super) fn pending_tag(&self, id: &str, body: &str) -> Option<&'static str> {
        let n = self.number?;
        self.pending.iter().filter(|p| p.n == n).find_map(|p| match &p.patch {
            Patch::Commented { body: b, .. } | Patch::Replied { body: b, .. } if id.is_empty() && b == body => Some("Sending…"),
            Patch::Edited { id: e, .. } if e == id => Some("Saving…"),
            Patch::Body(_) if self.detail().is_some_and(|d| d.summary.id == id) => Some("Saving…"),
            _ => None,
        })
    }

    /// Lay `p` over the detail of `n` held, if it does not say so yet.
    pub fn patch(&mut self, n: u32, p: &Patch) {
        if let Some(l) = self.details.get_mut(&n)
            && !p.reflected(&l.detail)
        {
            p.detail(Arc::make_mut(&mut l.detail));
            self.unsaved.insert(n);
            self.rev += 1;
        }
    }

    /// A write answered (`touch`): the pull request shown is read again
    /// now and twice more shortly (GitHub may answer from before the
    /// write at first); files a viewed mark changed are read again when
    /// they show.
    pub fn touched(&mut self, t: &Touches, now: Instant, ctx: &Ctx) {
        let Some(n) = self.number else {
            return;
        };
        if t.pr {
            if !self.loading {
                self.load(ctx);
            }
            self.again = touch::RECHECKS.iter().map(|d| now + *d).collect();
        }
        if t.files {
            if self.tab == Tab::Files {
                // A read out from before the write: this one replaces it.
                self.files_loading = None;
                self.load_files(ctx);
            } else {
                self.files_stale.insert(n);
            }
        }
    }

    /// The window came back to the front: read again if read a while ago.
    pub fn back(&mut self, ctx: &Ctx) {
        if self.number.is_some() && !self.loading && self.asked.is_none_or(|t| t.elapsed().as_secs() > crate::gitpanel::BACK_AFTER) {
            self.load(ctx);
        }
    }
}
