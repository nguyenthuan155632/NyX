use super::*;

/// Diffs held in memory, besides those on disk.
const DIFFS_HELD: usize = 6;

/// The name a pull request's diff at a head is kept under.
fn diff_id(n: u32, head: &str) -> String {
    format!("{n}-{head}")
}

impl Review {
    pub fn number(&self) -> Option<u32> {
        self.number
    }

    /// Open the review of pull request `n` at `at` (else at the first file
    /// not viewed). `files` are those its page read, shown until the
    /// review's own read comes.
    pub fn open(&mut self, n: u32, at: Option<String>, detail: Option<&PullRequestDetail>, files: Option<&PrFiles>, ctx: &Ctx) {
        let head = detail.map(|d| d.head_sha.clone());
        if self.number != Some(n) {
            // What is on its way stays known: back on that pull request a
            // send, a resolve or a submit cannot go twice.
            let (drafts, sending, resolving, busy) = (std::mem::take(&mut self.drafts), std::mem::take(&mut self.sending), std::mem::take(&mut self.resolving), std::mem::take(&mut self.busy));
            let (mode, diffs) = (self.mode, std::mem::take(&mut self.diffs));
            *self = Review { drafts, mode, sending, resolving, busy, diffs, ..Review::default() };
            self.number = Some(n);
        }
        self.failed = None;
        self.filtering = false;
        if self.files.is_none() {
            self.files = files.cloned();
        }
        // The files as last read, shown while GitHub is read.
        if self.files.is_none()
            && let Some((gh, dir)) = ctx.github.kept()
        {
            ctx.run(Job::new(CACHE_LANE, "rv-files-kept", move |_| Ok::<_, Error>((n, gh.load_in_group::<PrFiles>(&dir, FILES_GROUP, &n.to_string())))));
        }
        let stale = head.is_some() && self.head.is_some() && head != self.head;
        if self.head.is_none() || stale {
            self.head = head;
        }
        if self.files_for_head_missing() || stale {
            self.load_files(ctx);
        }
        if self.diff.is_none() || stale {
            self.load_diff(false, ctx);
        }
        match at {
            Some(p) => self.show(&p),
            None if self.current.is_none() => self.show_first(),
            None => {}
        }
    }

    fn files_for_head_missing(&self) -> bool {
        self.read_at.is_none()
    }

    fn load_files(&mut self, ctx: &Ctx) {
        let (Some(n), Some(gh)) = (self.number, ctx.github.handle().cloned()) else {
            return;
        };
        let head = self.head.clone();
        ctx.run(Job::new(FILES_LANE, "rv-files", move |_| gh.pull_request_files(n).map(|f| (n, head, f))).coalesced());
    }

    /// Read the diff at the head known: from memory or disk when it was
    /// read before at that head (it never changes), else from GitHub, and
    /// kept. `fresh` (⌃R): from GitHub whatever was kept.
    fn load_diff(&mut self, fresh: bool, ctx: &Ctx) {
        let Some(n) = self.number else {
            return;
        };
        let head = self.head.clone();
        if !fresh
            && let Some(h) = &head
            && let Some(i) = self.diffs.iter().position(|(k, _)| *k == (n, h.clone()))
        {
            let held = self.diffs.remove(i);
            self.set_diff(Arc::clone(&held.1));
            self.diffs.push(held);
            return;
        }
        let kept = ctx.github.kept().filter(|_| head.is_some());
        let Some(gh) = ctx.github.handle().cloned() else {
            // Offline: the copy on disk, if there is one.
            if let (Some((gh, dir)), Some(h)) = (kept, head) {
                ctx.run(Job::new(CACHE_LANE, "rv-diff-kept", move |_| Ok::<_, Error>((n, Some(h.clone()), gh.load_in_group::<Diff>(&dir, DIFF_GROUP, &diff_id(n, &h)).map(|c| Arc::new(c.value))))));
            }
            return;
        };
        ctx.run(
            Job::new(DIFF_LANE, "rv-diff", move |_| {
                let id = head.as_deref().map(|h| diff_id(n, h));
                if !fresh
                    && let (Some((kgh, dir)), Some(id)) = (&kept, &id)
                    && let Some(c) = kgh.load_in_group::<Diff>(dir, DIFF_GROUP, id)
                {
                    return Ok((n, head, Arc::new(c.value)));
                }
                let d = gh.pull_request_diff(n, DiffLimits::default())?;
                if let (Some((kgh, dir)), Some(id)) = (&kept, &id) {
                    // Too big, or a folder that cannot be written: read
                    // from GitHub again next time.
                    let _ = kgh.save_in_group(dir, DIFF_GROUP, id, &Cached { value: &d, fetched_at: epoch(SystemTime::now()) }, DIFF_BOUND);
                }
                Ok((n, head, Arc::new(d)))
            })
            .coalesced(),
        );
    }

    /// Show `diff`: the files' places in it, and the cursor and the layout
    /// made again.
    fn set_diff(&mut self, diff: Arc<Diff>) {
        self.index = diff.files.iter().enumerate().filter_map(|(i, f)| f.path().map(|p| (p.to_string_lossy().into_owned(), i))).collect();
        self.diff = Some(diff);
        self.diff_error = None;
        self.layout.replace(None);
        self.cursor = None;
    }

    /// Hold `diff` of pull request `n` at `head` for the session.
    fn hold(&mut self, n: u32, head: &str, diff: &Arc<Diff>) {
        self.diffs.retain(|(k, _)| *k != (n, head.to_string()));
        self.diffs.push(((n, head.to_string()), Arc::clone(diff)));
        if self.diffs.len() > DIFFS_HELD {
            self.diffs.remove(0);
        }
    }

    /// Save the files as they show (the viewed marks GitHub took with
    /// them), if they changed since.
    pub fn flush(&mut self, ctx: &Ctx) {
        if !std::mem::take(&mut self.files_unsaved) {
            return;
        }
        let (Some(n), Some(files), Some((gh, dir))) = (self.number, self.files.clone(), ctx.github.kept()) else {
            return;
        };
        ctx.run(Job::new(CACHE_LANE, "rv-save", move |_| {
            let _ = gh.save_in_group(&dir, FILES_GROUP, &n.to_string(), &Cached { value: files, fetched_at: epoch(SystemTime::now()) }, FILES_BOUND);
            Ok::<_, Error>(())
        }));
    }

    /// The pull request's detail was read: a new head reads the files and
    /// the diff again; the pending review is GitHub's again.
    pub fn on_detail(&mut self, d: Option<&PullRequestDetail>, ctx: &Ctx) {
        let Some(d) = d.filter(|d| Some(d.summary.number) == self.number) else {
            return;
        };
        self.pending = None;
        // A thread replied to may be resolved away now.
        self.settle(Some(d), ctx);
        match &self.head {
            None => self.head = Some(d.head_sha.clone()),
            Some(h) if *h != d.head_sha => {
                self.head = Some(d.head_sha.clone());
                self.load_files(ctx);
                self.load_diff(false, ctx);
            }
            Some(_) => {}
        }
    }

    /// The reviews submitted since the last call.
    pub fn take_submitted(&mut self) -> Vec<(u32, Submitted)> {
        std::mem::take(&mut self.submitted)
    }

    /// Read the files and the diff again (⌃R): the files' viewed marks
    /// and a head pushed since are GitHub's again.
    pub fn read_again(&mut self, ctx: &Ctx) {
        self.files_error = None;
        self.diff_error = None;
        self.load_files(ctx);
        self.load_diff(true, ctx);
    }

    pub fn take_reload(&mut self) -> bool {
        std::mem::take(&mut self.reload)
    }

    /// `d` if it is this review's pull request's: a comment, a viewed mark
    /// or a resolve never goes to another one's.
    pub(super) fn own<'a>(&self, d: Option<&'a PullRequestDetail>) -> Option<&'a PullRequestDetail> {
        d.filter(|d| Some(d.summary.number) == self.number)
    }

    /// An answer for the review; `d` is the detail shown.
    pub fn done(&mut self, done: Done, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let d = self.own(d);
        let reply = self.answer(done, ctx);
        self.settle(d, ctx);
        reply
    }

    fn answer(&mut self, done: Done, _ctx: &Ctx) -> Reply {
        match done.tag {
            "rv-files" => {
                match done.take::<(u32, Option<String>, PrFiles)>() {
                    Ok((n, head, files)) if Some(n) == self.number && (head.is_none() || self.head.is_none() || head == self.head) => {
                        // Marks on their way stay as asked.
                        let mut files = files;
                        for f in &mut files.files {
                            if self.inflight.contains_key(&f.path)
                                && let Some(old) = self.files.as_ref().and_then(|o| o.files.iter().find(|o| o.path == f.path))
                            {
                                f.viewed = old.viewed;
                            }
                        }
                        self.files = Some(files);
                        self.files_error = None;
                        self.files_unsaved = true;
                        self.read_at = Some(SystemTime::now());
                        if self.current.as_ref().is_none_or(|p| self.file_index(p).is_none()) {
                            self.current = None;
                            self.show_first();
                        }
                    }
                    Ok(_) => {}
                    Err(e) => self.files_error = Some(e),
                }
            }
            "rv-diff" => {
                match done.take::<(u32, Option<String>, Arc<Diff>)>() {
                    Ok((n, head, diff)) if Some(n) == self.number && (head.is_none() || self.head.is_none() || head == self.head) => {
                        if let Some(h) = &head {
                            self.hold(n, h, &diff);
                        }
                        self.set_diff(diff);
                    }
                    Ok(_) => {}
                    Err(e) => self.diff_error = Some(e),
                }
            }
            // Offline, from disk: only while nothing else shows.
            "rv-diff-kept" => {
                if let Ok((n, Some(head), Some(diff))) = done.take::<(u32, Option<String>, Option<Arc<Diff>>)>()
                    && Some(n) == self.number
                    && self.head.as_ref() == Some(&head)
                    && self.diff.is_none()
                {
                    self.hold(n, &head, &diff);
                    self.set_diff(diff);
                }
            }
            "rv-files-kept" => {
                if let Ok((n, Some(c))) = done.take::<(u32, Option<Cached<PrFiles>>)>()
                    && Some(n) == self.number
                    && self.files.is_none()
                {
                    self.files = Some(c.value);
                    if self.current.is_none() {
                        self.show_first();
                    }
                }
            }
            "rv-save" => {}
            "rv-viewed" => {
                let Ok((n, path, seq, r)) = done.take::<(u32, String, u64, Result<(), Error>)>() else {
                    return Reply::Handled;
                };
                // Only the last mark of a file counts.
                let last = self.inflight.get(&path).is_some_and(|&(s, _)| s == seq);
                if Some(n) != self.number || !last {
                    return Reply::Handled;
                }
                let (_, before) = self.inflight.remove(&path).unwrap_or((seq, FileViewed::Unviewed));
                // GitHub took it: kept on disk as it shows.
                self.files_unsaved |= r.is_ok();
                if let Err(e) = r {
                    if let Some(f) = self.files.as_mut().and_then(|fs| fs.files.iter_mut().find(|f| f.path == path)) {
                        f.viewed = before;
                    }
                    let name = split_path(&path).1.to_string();
                    self.failed = Some(("Viewed mark not saved.".into(), format!("{name}: {e}")));
                }
            }
            "rv-comment" => {
                let Ok((n, key, r)) = done.take::<(u32, Draft, Result<PendingReview, Error>)>() else {
                    // Not run: which one is not said; none is on its way now.
                    self.sending.clear();
                    return Reply::Handled;
                };
                self.sending.remove(&key);
                match r {
                    Ok(p) => {
                        self.sent(&key);
                        if Some(n) == self.number {
                            self.pending = Some(Some(p));
                            self.reload = true;
                        }
                    }
                    Err(e) if Some(n) == self.number => self.failed = Some(("Comment not added.".into(), format!("{e}. The draft is kept."))),
                    Err(_) => {}
                }
            }
            "rv-reply" => {
                let Ok((n, key, r)) = done.take::<(u32, Draft, Result<(), Error>)>() else {
                    self.sending.clear();
                    return Reply::Handled;
                };
                self.sending.remove(&key);
                match r {
                    Ok(()) => {
                        self.sent(&key);
                        self.reload = Some(n) == self.number;
                    }
                    Err(e) if Some(n) == self.number => self.failed = Some(("Reply not sent.".into(), format!("{e}. The draft is kept."))),
                    Err(_) => {}
                }
            }
            "rv-resolve" => {
                let Ok((n, id, r)) = done.take::<(u32, String, Result<(), Error>)>() else {
                    self.resolving.clear();
                    return Reply::Handled;
                };
                self.resolving.remove(&id);
                match r {
                    _ if Some(n) != self.number => {}
                    Ok(()) => self.reload = true,
                    Err(e) => self.failed = Some(("Not changed.".into(), e.to_string())),
                }
            }
            "rv-submit" | "rv-discard" => {
                let tag = done.tag;
                let Ok((n, r)) = done.take::<(u32, Result<(), Error>)>() else {
                    self.busy.clear();
                    self.submitting.clear();
                    return Reply::Handled;
                };
                self.busy.remove(&n);
                let asked = if tag == "rv-submit" { self.submitting.remove(&n) } else { None };
                match r {
                    Ok(()) => {
                        if Some(n) == self.number {
                            self.pending = Some(None);
                            self.reload = true;
                        }
                        if let Some(s) = asked {
                            self.submitted.push((n, s));
                        }
                    }
                    Err(e) if Some(n) == self.number => {
                        let what = if tag == "rv-discard" { "Not discarded." } else { "Review not submitted." };
                        self.failed = Some((what.into(), e.to_string()));
                    }
                    Err(_) => {}
                }
            }
            _ => return Reply::Ignored,
        }
        Reply::Handled
    }

    /// The draft `key` was sent: it goes, and its field closes if open.
    fn sent(&mut self, key: &Draft) {
        self.drafts.remove(key);
        if self.composing.as_ref() == Some(key) {
            self.composing = None;
            self.typing = false;
        }
    }

    pub(super) fn retry(&mut self, ctx: &Ctx) {
        self.files_error = None;
        self.diff_error = None;
        self.failed = None;
        if self.files.is_none() || self.read_at.is_none() {
            self.load_files(ctx);
        }
        if self.diff.is_none() {
            self.load_diff(false, ctx);
        }
    }
}
