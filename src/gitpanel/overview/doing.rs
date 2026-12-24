//! What the section does: its jobs, and the commit message's field.

use super::*;

impl Overview {
    /// Read the diff of the file shown again.
    pub(super) fn load_diff(&mut self, ctx: &Ctx) {
        let (Some(group), Some(change)) = (self.detail.group, self.detail.change.clone()) else {
            return;
        };
        ctx.run(Job::on_repo(DIFF, "file_diff", move |repo| repo.file_diff(&change, group, DiffLimits::default()).map(Arc::new)).coalesced());
    }

    /// Run `op` on the files `paths` (stage, unstage) or the whole tree.
    pub(super) fn run(&mut self, op: Op, change: Option<FileChange>, ctx: &Ctx) -> Reply {
        // The status kept from last time shows while it is read: nothing
        // is staged, committed or synced from it.
        if ctx.git.kept {
            return Reply::Handled;
        }
        self.problem = None;
        let tag = op.tag();
        // Pull and push act on the branch the card names, even if HEAD
        // moves before the job runs.
        let card = Self::status(ctx).and_then(|s| s.head.branch().map(str::to_string));
        let job = match op {
            Op::Fetch => Job::on_repo(REMOTE, tag, |r| r.fetch()),
            Op::Pull => {
                let Some(b) = card else { return Reply::Handled };
                Job::on_repo(REMOTE, tag, move |r| r.pull_branch(&b))
            }
            Op::Push => {
                let Some(b) = card else { return Reply::Handled };
                self.pushed = Some(b.clone());
                Job::on_repo(REMOTE, tag, move |r| r.push_branch(&b, PushMode::Normal))
            }
            Op::StageAll => Job::on_repo(INDEX, tag, |r| r.stage_all()),
            Op::Stage | Op::Unstage => {
                let Some(f) = change else {
                    return Reply::Handled;
                };
                Job::on_repo(INDEX, tag, move |r| {
                    let paths = f.paths();
                    if op == Op::Stage { r.stage(&paths) } else { r.unstage(&paths) }
                })
            }
            Op::Commit => {
                let message = self.draft(ctx).map(|d| d.text.clone()).unwrap_or_default();
                self.committing = true;
                Job::on_repo(INDEX, tag, move |r| r.commit(&message).map(drop))
            }
        };
        ctx.run(job.changing());
        Reply::Handled
    }

    /// `op` if it can run now; else nothing (the card says why).
    pub(super) fn try_sync(&mut self, op: Op, ctx: &Ctx) -> Reply {
        let Some(st) = Self::status(ctx) else {
            return Reply::Handled;
        };
        let s = sync_state(st, ctx.git.has_remote, ctx.git.running(REMOTE));
        let ok = match op {
            Op::Push => s.push.is_ok(),
            Op::Pull => s.pull.is_ok(),
            _ => s.fetch.is_ok(),
        };
        if ok { self.run(op, None, ctx) } else { Reply::Handled }
    }

    /// The page of the current branch's pull request (`v`, a click on its
    /// chip on the branch card).
    /// Without one, the form of a new one (`v`, New pull request).
    pub(super) fn open_pr(&self, ctx: &Ctx) -> Reply {
        let Some(st) = Self::status(ctx) else {
            return Reply::Handled;
        };
        let Some(branch) = st.head.branch() else {
            return Reply::Handled;
        };
        match ctx.github.branch_pull_request(branch) {
            Some(bp) => Reply::Command(Command::Show(super::Section::PullRequests, Page::Detail(bp.number.to_string()))),
            None if ctx.github.access == super::github::Access::Ready && st.base.as_deref() != Some(branch) => Reply::Command(Command::Show(super::Section::PullRequests, super::create::page(branch))),
            None => Reply::Handled,
        }
    }

    pub(super) fn commit(&mut self, ctx: &Ctx) -> Reply {
        let Some(st) = Self::status(ctx) else {
            return Reply::Handled;
        };
        if commit_state(st, self.committing).is_err() || self.draft(ctx).is_none_or(TextArea::is_blank) {
            return Reply::Handled;
        }
        self.run(Op::Commit, None, ctx)
    }

    /// Stage (`s`) or unstage (`u`) the file of `group` at `path`, if that
    /// makes sense for it: `s` on a staged file stages what of it is not
    /// yet, `u` on an unstaged one unstages what of it is.
    pub(super) fn stage_file(&mut self, stage: bool, group: Group, path: &std::path::Path, ctx: &Ctx) -> Reply {
        let Some(st) = Self::status(ctx) else {
            return Reply::Handled;
        };
        let find = |g: Group| files(st, g).iter().find(|f| f.path == path).cloned();
        let target = if stage {
            match group {
                Group::Staged => find(Group::Unstaged),
                g => find(g),
            }
        } else {
            match group {
                Group::Staged => find(Group::Staged),
                Group::Unstaged => find(Group::Staged),
                Group::Untracked => None,
            }
        };
        match target {
            Some(f) => self.run(if stage { Op::Stage } else { Op::Unstage }, Some(f), ctx),
            None => Reply::Handled,
        }
    }

    /// A key while the message field has the keys.
    pub(super) fn field_key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        if m.cmd {
            let only = !m.shift && !m.alt && !m.ctrl;
            let d = self.draft_mut(ctx);
            match key {
                Key::Enter => return self.commit(ctx),
                Key::Left => d.home(),
                Key::Right => d.end(),
                Key::Up => {
                    d.cursor = 0;
                    d.all = false;
                }
                Key::Down => {
                    d.cursor = d.text.len();
                    d.all = false;
                }
                Key::Backspace => d.delete_to_line_start(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("a") => d.select_all(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("v") => return Reply::Paste,
                // Editing keys stay with the field.
                Key::Char(c) if only && ["c", "x", "z"].iter().any(|k| c.eq_ignore_ascii_case(k)) => {}
                _ => return Reply::Ignored,
            }
            return Reply::Handled;
        }
        let cols = Self::field_cols(ctx);
        let d = self.draft_mut(ctx);
        match key {
            Key::Escape => {
                self.end_field();
                if self.draft(ctx).is_none_or(TextArea::is_blank) {
                    self.field = false;
                }
            }
            Key::Enter => d.newline(),
            Key::Left => d.left(),
            Key::Right => d.right(),
            Key::Up => d.step_wrapped(cols, -1),
            Key::Down => d.step_wrapped(cols, 1),
            Key::Home => d.home(),
            Key::End => d.end(),
            Key::Backspace if m.alt => d.delete_word(),
            Key::Backspace => d.backspace(),
            Key::Delete => d.delete(),
            Key::Tab => {}
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("a") => d.home(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("e") => d.end(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("u") => d.delete_to_line_start(),
            Key::Char(_) if m.ctrl => {}
            Key::Char(c) => d.insert(c),
            _ => {}
        }
        Reply::Handled
    }

    pub(super) fn open_field(&mut self) -> Reply {
        self.field = true;
        self.editing = true;
        Reply::Handled
    }

    pub(super) fn end_field(&mut self) {
        self.editing = false;
        for d in self.drafts.values_mut() {
            d.preedit.clear();
        }
    }

    /// Follow the detail's file after a status read: in the same group,
    /// or the group it moved to, or gone.
    pub(super) fn follow_detail(&mut self, ctx: &Ctx) {
        let Some(st) = Self::status(ctx) else {
            return;
        };
        let Some(group) = self.detail.group else {
            return;
        };
        let path = self.detail.path.clone();
        let find = |g: Group| files(st, g).iter().find(|f| f.path == path).cloned();
        let order = match group {
            Group::Staged => [Group::Staged, Group::Unstaged, Group::Untracked],
            Group::Unstaged => [Group::Unstaged, Group::Staged, Group::Untracked],
            Group::Untracked => [Group::Untracked, Group::Staged, Group::Unstaged],
        };
        match order.into_iter().find_map(|g| find(g).map(|f| (g, f))) {
            Some((g, f)) => {
                self.detail.gone = false;
                self.detail.group = Some(g);
                self.detail.change = Some(f);
                self.load_diff(ctx);
            }
            None => self.detail.gone = true,
        }
    }
}
