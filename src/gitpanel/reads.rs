//! Following the focused pane's repository: what the panel reads and
//! when, and the answers of its jobs.

use super::*;

impl Panel {
    /// Follow the focused pane's directory `dir`, in a repository whose
    /// branch the status bar shows as `branch`.
    pub fn follow(&mut self, dir: Option<&Path>, branch: Option<&str>) {
        if let Some(dir) = dir
            && self.env.repo.dir.as_deref() != Some(dir)
        {
            // Only a repository is remembered: a directory that is not
            // one is looked at again each time, as `git init` or `git
            // clone` in the shell can make it one.
            let root = match self.roots.get(dir) {
                Some(root) => Some(root.clone()),
                None => {
                    let root = root_of(dir);
                    if let Some(root) = &root {
                        if self.roots.len() > 256 {
                            self.roots.clear();
                        }
                        self.roots.insert(dir.to_path_buf(), root.clone());
                    }
                    root
                }
            };
            self.env.repo.dir = Some(dir.to_path_buf());
            self.env.repo.root = root;
            // Jobs work in the repository, or where one can be started.
            let place = self.env.repo.root.clone().or_else(|| self.env.repo.dir.clone());
            if self.hub.set_place(place) {
                self.env.git = Shared::default();
                self.status_kept = false;
                self.status_saved = None;
                self.stacks = Default::default();
                // A filter typed for one repository's lists is not another's.
                self.filters = Default::default();
                self.field = None;
                self.dialog = None;
                self.last_click = None;
                self.env.reviews = self.reviews_here();
                self.env.github.forget();
                for s in &mut self.screens {
                    s.forget();
                }
                self.sync_full();
                self.sync_running();
                if self.open {
                    self.reload();
                }
            }
        }
        self.env.repo.branch = branch.map(str::to_string);
    }

    /// Read the status again, if the panel shows: the window came back,
    /// the shell is back at its prompt, `r`, Retry. Outside a repository
    /// the directory is looked at again: it may have become one.
    pub fn refresh(&mut self) {
        if self.open
            && self.env.repo.root.is_none()
            && let Some(dir) = self.env.repo.dir.clone()
            && root_of(&dir).is_some()
        {
            // Seen again from the start, as after the panel's own init.
            self.hub.set_place(None);
            self.env.repo.dir = None;
            let branch = self.env.repo.branch.clone();
            self.follow(Some(&dir), branch.as_deref());
            return;
        }
        if self.open && self.env.repo.root.is_some() {
            self.hub.submit(shared::status_job(), To::Panel);
            // The status as it was last time shows while it is read: asked
            // after the read, never in its place.
            if self.env.git.first_load()
                && !std::mem::replace(&mut self.status_kept, true)
                && let Some(job) = shared::load_local::<Loaded>(self.env.repo.root.as_deref(), self.env.github.local(), "status-kept", "status".into())
            {
                self.hub.submit(job, To::Panel);
            }
            self.sync_running();
        }
    }

    /// Read the status and what each screen shows (the panel opened, the
    /// repository is another).
    pub(super) fn reload(&mut self) {
        self.refresh();
        if self.open {
            self.env.github.refresh();
            for s in Section::ALL {
                self.with_section(s, |sc, page, _, ctx| sc.reload(page, ctx));
            }
            self.with_section(self.section, |sc, page, _, ctx| sc.shown(page, ctx));
        }
    }

    /// Start a repository in the directory that is not in one.
    pub(super) fn init_repo(&mut self) {
        if self.env.repo.root.is_some() || self.env.repo.dir.is_none() {
            return;
        }
        self.hub.submit(Job::new(worker::INDEX, "init", |at| nyx_git::Repo::init(at.place()).map(drop)).changing(), To::Panel);
        self.sync_running();
    }

    /// What runs, copied for the screens.
    pub(super) fn sync_running(&mut self) {
        self.env.git.running = self.hub.busy().into_iter().collect();
    }

    /// Submit the jobs the screen of `section` asked for in its last call.
    pub(super) fn drain(&mut self, section: Section) {
        let jobs = std::mem::take(&mut *self.env.jobs.borrow_mut());
        for j in jobs {
            self.hub.submit(j, To::Screen(section));
        }
        self.github_jobs();
        self.sync_running();
    }

    /// Start what the GitHub store asks for, while the panel shows; how
    /// many jobs that was.
    pub(super) fn github_jobs(&mut self) -> usize {
        if !self.open || self.env.repo.root.is_none() {
            return 0;
        }
        let jobs = self.env.github.jobs();
        let n = jobs.len();
        for j in jobs {
            self.hub.submit(j, To::Panel);
        }
        n
    }

    /// The GitHub store's next read, every few minutes while the panel
    /// shows in a window that has the focus (`focused`): when it is due,
    /// as a deadline for the event loop. The app calls it through
    /// `Watched::github_due` (tests).
    #[cfg(test)]
    pub fn github_due(&mut self, now: Instant, focused: bool) -> Option<Instant> {
        self.github_due_started(now, focused).0
    }

    /// `github_due`, and whether a read was started (the view changes).
    pub(super) fn github_due_started(&mut self, now: Instant, focused: bool) -> (Option<Instant>, bool) {
        let live = focused && self.open && self.env.repo.root.is_some();
        let mut at = soonest(now, [self.env.github.due(now, live)]);
        let mut started = false;
        if live {
            started = self.github_jobs() > 0;
            // The screens' own reads to ask again (a merge state GitHub is
            // still working out, a list just changed, the rechecks after a
            // write).
            for sec in Section::ALL {
                let (asked, next) = self.with_section(sec, |s, _, _, c| s.due(now, c));
                started |= asked;
                at = soonest(now, [at, next]);
            }
            self.sync_running();
        }
        (at, started)
    }

    /// Whether a link from the panel opens in the browser: an `https`
    /// page on the repository's GitHub host or one of its subdomains. The
    /// links come from GitHub, some from whoever posted a check; anything
    /// else (another scheme, a file, an option for `open`) could start
    /// another program.
    pub fn may_open(&self, url: &str) -> bool {
        link_opens(url, self.env.github.offline_handle().map(|gh| gh.host()))
    }

    /// Take the answers that came; true when any did (draw again).
    pub fn poll(&mut self) -> bool {
        let answers = self.hub.poll();
        let any = !answers.is_empty();
        for d in answers {
            self.deliver(d);
        }
        any
    }

    /// Run the jobs a test's panel has waiting, and take their answers.
    #[cfg(test)]
    pub(crate) fn run_jobs(&mut self) -> usize {
        let mut n = 0;
        loop {
            let answers = self.manual.run_all();
            if answers.is_empty() {
                return n;
            }
            for d in answers {
                n += 1;
                if let Some(d) = self.hub.receive(d) {
                    self.deliver(d);
                }
            }
        }
    }

    /// A fresh answer, to whom it is for.
    pub(super) fn deliver(&mut self, d: Done) {
        self.sync_running();
        let reread = d.changes || d.lane == worker::REMOTE;
        self.changed |= d.changes;
        match d.to {
            To::Panel if d.tag == "status" => {
                let kept = self.remember();
                let files = |g: &shared::Shared| g.status.as_ref().map(|st| (st.staged.len() + st.unstaged.len() + st.untracked.len(), st.head.clone()));
                let before = files(&self.env.git);
                let read = d.take::<Loaded>();
                self.keep_status(read.as_ref().ok());
                self.env.git.loaded(read);
                // The files changed outside the shell (an editor, another
                // app; seen by the panel's watch): the status bar's "±n" of
                // the panes in this repository is read again too.
                if before.is_some() && files(&self.env.git) != before {
                    self.changed = true;
                }
                self.restore(kept);
                for s in Section::ALL {
                    self.with_section(s, |sc, page, _, ctx| sc.changed(page, ctx));
                }
            }
            To::Panel if d.tag == "status-kept" => {
                // Shown as it is (faded) until the read answers; the
                // screens follow the status when that one comes.
                if let Ok(Some(c)) = d.take::<Option<nyx_git::github::Cached<Loaded>>>() {
                    self.env.git.show_kept(c.value);
                }
            }
            To::Panel if d.tag == "init" => match d.result {
                Ok(_) => {
                    // Seen again from the start: the directory is a
                    // repository now.
                    self.roots.clear();
                    self.hub.set_place(None);
                    let (dir, branch) = (self.env.repo.dir.take(), self.env.repo.branch.clone());
                    self.follow(dir.as_deref(), branch.as_deref());
                    return;
                }
                Err(e) => self.env.git.error = Some(e),
            },
            To::Panel if d.lane == github::LANE => {
                self.env.github.done(d, Instant::now());
                for s in Section::ALL {
                    self.with_section(s, |sc, page, _, ctx| sc.changed(page, ctx));
                }
                self.github_jobs();
            }
            To::Panel => {}
            To::Screen(s) => {
                // An answer can change the rows: the selections stay on
                // their items, as across a status read.
                let kept = self.remember();
                let touches = touch::of(d.tag);
                let reply = self.with_section(s, |sc, _, _, ctx| sc.done(d, ctx));
                if let Some(t) = touches {
                    self.touched(t);
                }
                self.restore(kept);
                self.apply_in(s, reply);
                self.sync_full();
                if touches.is_some_and(|t| t.status) && !reread {
                    self.refresh();
                }
            }
        }
        if reread {
            self.refresh();
        }
        self.ensure_selection();
    }

    /// Keep `read`, a status just read, on disk for the next time the
    /// repository shows, unless it is the one saved last.
    fn keep_status(&mut self, read: Option<&Loaded>) {
        let Some(l) = read else {
            return;
        };
        if self.status_saved.as_ref().is_some_and(|(st, remote)| **st == l.status && *remote == l.has_remote) {
            return;
        }
        if let Some(job) = shared::save_local(self.env.repo.root.as_deref(), self.env.github.local(), "status".into(), l.clone()) {
            self.status_saved = Some((Arc::new(l.status.clone()), l.has_remote));
            self.hub.submit(job, To::Panel);
        }
    }

    /// A write answered (`touch`): the GitHub store reads again now and
    /// after a moment, and every screen, shown or not, follows what it
    /// holds of what the write changed. The status is read again by the
    /// caller.
    pub(super) fn touched(&mut self, t: touch::Touches) {
        if t.hub {
            self.env.github.refresh();
            self.env.github.recheck(Instant::now());
        }
        for s in Section::ALL {
            self.with_section(s, |sc, page, _, ctx| sc.touched(&t, page, ctx));
        }
        self.env.github.settle(Instant::now());
    }

    /// The window got (`true`) or lost the focus. Back in front, what
    /// shows is read again (`came_back`). Neither way closes a popover,
    /// changes the selection or moves the keys: a click on a window at
    /// the back can come with the focus going to it and away again
    /// (macOS may not let the app come forward), and a sort, ⋯ or ☺
    /// menu that click opened closed behind the user's back, so the next
    /// Esc found nothing to close and gave the keys to the terminal.
    pub fn window_focus(&mut self, focused: bool) {
        if focused {
            self.came_back();
        }
    }

    /// The window came back to the front: the status, and what the
    /// section shown reads from GitHub when it was read a while ago
    /// (changed on github.com meanwhile).
    pub fn came_back(&mut self) {
        self.refresh();
        if self.open && self.env.repo.root.is_some() {
            self.env.github.refresh_if_older(Duration::from_secs(BACK_AFTER));
            self.with_section(self.section, |sc, page, _, ctx| sc.back(page, ctx));
        }
    }

    /// Whether a job of the panel changed the repository since the last
    /// call, so HEAD may have moved under the window's branch chip; the
    /// repository's root with it.
    pub fn take_changed(&mut self) -> Option<PathBuf> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        self.env.repo.root.clone()
    }

    /// The id of each selected row of every page, before the rows change;
    /// and whether the current list's selection is in view.
    pub(super) fn remember(&self) -> (Vec<(usize, usize, String)>, bool) {
        let size = self.body_size();
        let mut kept = Vec::new();
        for s in Section::ALL {
            let i = s.index();
            for (k, f) in self.stacks[i].frames().iter().enumerate() {
                let Some(row) = f.list.selected else {
                    continue;
                };
                let c = ctx(&self.env, self.filter_of(i, &f.page), self.narrow(), &f.list, size);
                if let Some(id) = self.screens[i].row_id(&f.page, row, &c) {
                    kept.push((i, k, id));
                }
            }
        }
        (kept, self.selection_in_view())
    }

    /// The current list's selected row shows (some of it), or nothing is
    /// selected.
    fn selection_in_view(&self) -> bool {
        let view = self.screen_view();
        let (h, room) = (heights(&view), list_height(self.window.1, &view));
        let list = &self.stacks[self.section.index()].top().list;
        list.selected.filter(|&i| i < h.len()).is_none_or(|i| {
            let t = tops(&h)[i];
            t + h[i] > list.top && t < list.top + room
        })
    }

    /// The selections back on the rows of `remember`, where they are now;
    /// a row gone leaves the selection where it was (the next row). The
    /// scroll stays where it was (inside the rows), and follows the
    /// selection only when the selection was in view: a list scrolled away
    /// from it (to the branch card, above an open commit message) does not
    /// jump back to it at every read.
    pub(super) fn restore(&mut self, (kept, shown): (Vec<(usize, usize, String)>, bool)) {
        let size = self.body_size();
        let narrow = self.narrow();
        for (i, k, id) in kept {
            let Some(f) = self.stacks[i].frames().get(k) else {
                continue;
            };
            let c = ctx(&self.env, self.filter_of(i, &f.page), narrow, &f.list, size);
            let at = self.screens[i].row_of(&f.page, &id, &c);
            if let Some(row) = at {
                self.stacks[i].frames_mut()[k].list.selected = Some(row);
            }
        }
        self.on_list(1, |l, h, v| if shown { l.reveal(h, v) } else { l.clamp(h, v) });
    }

    /// Whether the header's "fetched … ago" changes: when it next does,
    /// as a deadline for the event loop, and whether that time has come
    /// (draw again).
    pub fn due(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let fire = self.tick_at.is_some_and(|at| at <= now);
        if fire || self.tick_at.is_none() {
            let fetched = self.env.git.status.as_ref().filter(|_| self.open).and_then(|st| st.last_fetch);
            // A little after the change, so the text has changed by then.
            self.tick_at = fetched.map(|t| now + shared::ago_changes_in(shared::age(t, SystemTime::now())) + Duration::from_millis(250));
        }
        // The app's notice goes by itself after a while.
        let mut gone = self.notice_until.is_some_and(|at| at <= now);
        if gone {
            self.notice = None;
            self.notice_until = None;
        }
        // So do the screens' (a refusal of a key): whether the window has
        // the focus or not, as nothing is read for them.
        let mut next = soonest(now, [self.tick_at, self.notice_until]);
        for s in self.screens.iter_mut() {
            let (went, at) = s.expire(now);
            gone |= went;
            next = soonest(now, [next, at]);
        }
        (fire || gone, next)
    }
}
