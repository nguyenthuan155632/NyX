use super::*;

impl Pull {
    /// Esc: the ⋯ menu or the reaction picker closes first, then the open
    /// merge box folds.
    pub fn escape(&mut self) -> bool {
        if self.merge_focus && self.menu.is_none() && self.picker.is_none() && self.asking.is_none() {
            self.merge_focus = false;
            return true;
        }
        if self.asking.is_some() {
            self.asking = None;
            self.rev += 1;
            return true;
        }
        if self.menu.is_some() || self.picker.is_some() {
            self.menu = None;
            self.picker = None;
            self.rev += 1;
            return true;
        }
        false
    }

    /// ↩: what the selected stop opens.
    pub fn enter(&mut self, ctx: &Ctx) -> Reply {
        if self.detail().is_none() {
            return Reply::Handled;
        }
        // ↩ in the ⋯ menu picks its entry: the title's field, or a
        // question; nothing that acts at once.
        if let Some(sel) = self.menu {
            return self.menu_pick(sel, ctx);
        }
        // A link or fold selected in the entry: it, not the entry.
        if let Some(i) = self.inner {
            return self.act(i, ctx);
        }
        match self.stop_at(ctx) {
            Some(Stop::Check { url: Some(url), .. }) => Reply::Command(Command::OpenUrl(url)),
            Some(Stop::File(path)) => self.open_file(path),
            // A resolved or outdated thread opens or folds; another is
            // replied to.
            Some(Stop::Thread { id, .. }) if self.foldable_at(ctx).is_some() => self.toggle_thread(&id),
            Some(Stop::Thread { id, who, path, .. }) => self.compose(Target::Thread { id, who, path }),
            // A commit: its page in Commits.
            Some(Stop::Commit(sha)) => Reply::Command(Command::Show(super::Section::Commits, Page::Detail(sha))),
            Some(Stop::AllChecks) => self.toggle_all_checks(ctx),
            Some(Stop::CheckGroup(name)) => self.toggle_group(&name, ctx),
            _ => Reply::Handled,
        }
    }

    /// Tab (`dir` 1) or ⇧Tab (-1): the next link or fold of the bodies,
    /// from the one selected, else from the entry selected, else from
    /// what is in view; its entry is selected with it.
    pub(super) fn next_inner(&mut self, dir: i32, ctx: &Ctx) {
        let Some(laid) = self.laid(ctx) else {
            return;
        };
        let n = laid.inner.len();
        let room = self.room(ctx, self.banner(ctx).is_some());
        let entry = self.stop.and_then(|k| laid.stops.get(k).map(|s| (k, s.1)));
        let next = match (self.inner, dir > 0) {
            (Some(i), true) => (i + 1 < n).then_some(i + 1),
            (Some(i), false) => i.checked_sub(1),
            (None, true) => match entry {
                Some((k, r)) => laid.inner.iter().position(|s| s.owner == Some(k)).or_else(|| laid.inner.iter().position(|s| s.row >= r)),
                None => laid.inner.iter().position(|s| laid.rows[s.row].0 >= self.scroll - 0.5),
            },
            (None, false) => match entry {
                Some((k, r)) => laid.inner.iter().rposition(|s| s.owner == Some(k)).or_else(|| laid.inner.iter().rposition(|s| s.row <= r)),
                None => laid.inner.iter().rposition(|s| laid.rows[s.row].0 + laid.rows[s.row].1.height <= self.scroll + room + 0.5),
            },
        };
        if let Some(i) = next {
            self.inner = Some(i);
            if let Some(o) = laid.inner[i].owner {
                self.stop = Some(o);
            }
            self.reveal(&laid, laid.inner[i].row, room);
        }
    }

    /// A click on link or fold `index` of a body (`Hit::GitLink`).
    pub fn link(&mut self, index: u32, ctx: &Ctx) -> Reply {
        if self.detail().is_none() {
            return Reply::Handled;
        }
        self.act(index as usize, ctx)
    }

    /// `#123` was followed to another pull request or issue (taken once).
    pub fn take_jump(&mut self) -> Option<u32> {
        self.jump.take()
    }

    /// Link or fold `i` of the bodies, selected and acted on: a fold folds
    /// or unfolds, a hidden comment shows or hides, a link opens (`follow`).
    pub(super) fn act(&mut self, i: usize, ctx: &Ctx) -> Reply {
        let (Some(laid), Some(n)) = (self.laid(ctx), self.number) else {
            return Reply::Handled;
        };
        let Some(s) = laid.inner.get(i).cloned() else {
            return Reply::Handled;
        };
        self.inner = Some(i);
        if let Some(o) = s.owner {
            self.stop = Some(o);
        }
        let toggled = match &s.act {
            Inner::Link(target) => return self.follow(target, &laid, ctx),
            Inner::Fold(key, f, open) => {
                self.folds.insert((n, key.clone(), *f), !open);
                Inner::Fold(key.clone(), *f, !open)
            }
            Inner::Unhide(key, open) => {
                if *open {
                    self.unhidden.remove(&(n, key.clone()));
                } else {
                    self.unhidden.insert((n, key.clone()));
                }
                Inner::Unhide(key.clone(), !open)
            }
        };
        // Laid out again: the selection stays on the fold, in view.
        self.rev += 1;
        if let Some(laid) = self.laid(ctx) {
            self.inner = laid.inner.iter().position(|x| x.act.same(&toggled));
            if let Some(k) = self.inner {
                let room = self.room(ctx, self.banner(ctx).is_some());
                self.reveal(&laid, laid.inner[k].row, room);
            }
        }
        Reply::Handled
    }

    /// Follow link `target`: a review thread, comment or review of this
    /// pull request is selected on the page when it is on it; `#123` of
    /// this repository goes to `Pulls`; anything else opens as the panel
    /// opens links (`Panel::may_open`).
    fn follow(&mut self, target: &str, laid: &Laid, ctx: &Ctx) -> Reply {
        let Some(pr) = self.pr().cloned() else {
            return Reply::Handled;
        };
        if let Some(n) = target.strip_prefix('#').and_then(|t| t.parse::<u32>().ok()) {
            if Some(n) != self.number {
                self.jump = Some(n);
            }
            return Reply::Handled;
        }
        let Some(url) = resolve_link(target, &pr.url, &pr.base) else {
            return Reply::Handled;
        };
        if let Some(a) = page_anchor(&url, &pr.url)
            && let Some(&(_, k)) = laid.anchors.iter().find(|(x, _)| *x == a)
        {
            // A comment of a folded thread: the thread opens, and the
            // comment itself is selected.
            if let Some((Stop::Thread { id, .. }, _)) = laid.stops.get(k)
                && self.detail().and_then(|d| d.threads.iter().find(|t| t.id == *id)).is_some_and(|t| self.folded(t))
            {
                self.threads_open.insert(id.clone(), true);
                self.rev += 1;
                if let Some(again) = self.laid(ctx)
                    && let Some(&(_, k)) = again.anchors.iter().find(|(x, _)| *x == a)
                {
                    self.stop = Some(k);
                    self.inner = None;
                    let room = self.room(ctx, self.banner(ctx).is_some());
                    self.reveal_stop(&again, k, room);
                }
                return Reply::Handled;
            }
            self.stop = Some(k);
            self.inner = None;
            let room = self.room(ctx, self.banner(ctx).is_some());
            self.reveal_stop(laid, k, room);
            return Reply::Handled;
        }
        Reply::Command(Command::OpenUrl(url))
    }

    /// ↩ on a changed file: the review, at that file.
    fn open_file(&mut self, path: String) -> Reply {
        self.open_review(Some(path))
    }

    /// The review of this pull request, over the whole window.
    pub(super) fn open_review(&mut self, at: Option<String>) -> Reply {
        let Some(n) = self.number else {
            return Reply::Handled;
        };
        self.review = Some(at);
        self.typing = false;
        Reply::Push(Page::Detail(format!("{n}:review")))
    }

    /// The review asked for, once.
    pub fn take_review(&mut self) -> Option<Option<String>> {
        self.review.take()
    }

    /// The ⋯ menu's Check out branch was chosen (taken once).
    pub fn take_checkout(&mut self) -> bool {
        std::mem::take(&mut self.checkout_asked)
    }

    /// The detail read, its row while it loads, the files read.
    pub fn detail_ref(&self) -> Option<&PullRequestDetail> {
        self.detail().map(|d| &**d)
    }

    pub fn summary(&self) -> Option<&PullRequest> {
        self.pr()
    }

    pub fn files_of(&self) -> Option<&PrFiles> {
        self.number.and_then(|n| self.files.get(&n))
    }
}

/// The address link `target` of a body of pull request `pr_url` (into
/// `base`) goes to: a reference to the repository's issue (GitHub sends a
/// pull request's on), a mention to the person or team, a path to the
/// host or the base branch. `None` for what goes nowhere (an anchor of
/// the body, `mailto:`).
pub fn resolve_link(target: &str, pr_url: &str, base: &str) -> Option<String> {
    let repo = pr_url.split("/pull/").next().unwrap_or(pr_url).trim_end_matches('/');
    let host = match pr_url.find("://") {
        Some(i) => &pr_url[..pr_url[i + 3..].find('/').map_or(pr_url.len(), |j| i + 3 + j)],
        None => "https://github.com",
    };
    let t = target.trim();
    if let Some(n) = t.strip_prefix('#') {
        return n.parse::<u32>().ok().map(|n| format!("{repo}/issues/{n}"));
    }
    if let Some(who) = t.strip_prefix('@') {
        return Some(match who.split_once('/') {
            Some((org, team)) => format!("{host}/orgs/{org}/teams/{team}"),
            None => format!("{host}/{who}"),
        });
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(t.to_string());
    }
    if t.starts_with("//") || lower.contains(':') {
        return None;
    }
    if t.starts_with('/') {
        return Some(format!("{host}{t}"));
    }
    Some(format!("{repo}/blob/{base}/{}", t.trim_start_matches("./")))
}

/// The anchor of `url` when it is of the page of pull request `pr_url`
/// (its conversation or its files).
fn page_anchor(url: &str, pr_url: &str) -> Option<String> {
    let (page, a) = url.split_once('#')?;
    let page = page.trim_end_matches('/');
    let pr = pr_url.trim_end_matches('/');
    let rest = page.strip_prefix(pr)?;
    matches!(rest, "" | "/files" | "/changes").then(|| a.to_string())
}
