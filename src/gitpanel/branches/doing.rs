//! What the section does: its jobs, and the field that names a branch.

use super::*;

impl Branches {
    /// Run `job`, which changes the repository; a failure before shows no
    /// more.
    pub(super) fn run(&mut self, job: Job, ctx: &Ctx) -> Reply {
        // The list kept from last time shows while it is read: nothing is
        // done to a branch from it.
        if self.kept {
            self.note = Some("Wait for the branches to be read".into());
            return Reply::Handled;
        }
        self.problem = None;
        if matches!(job.tag, "checkout" | "create" | "rename") {
            self.inflight.insert(job.tag);
        }
        ctx.run(job.changing());
        Reply::Handled
    }

    /// A branch is being made or renamed: the field's answer is awaited.
    pub(super) fn naming(&self) -> bool {
        self.inflight.contains("create") || self.inflight.contains("rename")
    }

    pub(super) fn fetch(&mut self, ctx: &Ctx) -> Reply {
        match fetch_state(self.has_remote(ctx), ctx.git.running(REMOTE)) {
            Ok(()) => self.run(Job::on_repo(REMOTE, "fetch", |r| r.fetch()), ctx),
            Err(why) => self.off(why),
        }
    }

    /// Say why an action is off.
    pub(super) fn off(&mut self, why: String) -> Reply {
        self.note = Some(why);
        Reply::Handled
    }

    pub(super) fn checkout(&mut self, t: Option<Target>, ctx: &Ctx) -> Reply {
        let Some(t) = t else { return Reply::Handled };
        let Some(a) = self.actions(&t, ctx) else { return Reply::Handled };
        if let Err(why) = a.checkout {
            return self.off(why);
        }
        if self.inflight.contains("checkout") {
            // One at a time: a second, asked from the same list, could be
            // refused over the first.
            return Reply::Handled;
        }
        let tracked = |r: &RemoteBranch| self.data.as_ref().is_some_and(|d| d.local.iter().any(|l| l.name == r.branch));
        let job = match t {
            Target::Local(b) => Job::on_repo(INDEX, "checkout", move |r| r.checkout(&b.name)),
            // Its local namesake tracks it already: that one.
            Target::Remote(rb) if tracked(&rb) => Job::on_repo(INDEX, "checkout", move |r| r.checkout(&rb.branch)),
            Target::Remote(rb) => Job::on_repo(INDEX, "checkout", move |r| r.checkout_remote(&rb.remote, &rb.branch)),
        };
        self.run(job, ctx)
    }

    pub(super) fn pull(&mut self, t: Option<Target>, ctx: &Ctx) -> Reply {
        let Some(t) = t else { return Reply::Handled };
        let Some(a) = self.actions(&t, ctx) else { return Reply::Handled };
        match (a.pull, t) {
            (Err(why), _) => self.off(why),
            (Ok(()), Target::Local(b)) => {
                self.last = Some(b.name.clone());
                self.run(Job::on_repo(REMOTE, "pull", move |r| r.pull_branch(&b.name)), ctx)
            }
            _ => Reply::Handled,
        }
    }

    pub(super) fn push(&mut self, t: Option<Target>, ctx: &Ctx) -> Reply {
        let Some(t) = t else { return Reply::Handled };
        let Some(a) = self.actions(&t, ctx) else { return Reply::Handled };
        match (a.push, t) {
            (Err(why), _) => self.off(why),
            (Ok(()), Target::Local(b)) => {
                self.last = Some(b.name.clone());
                self.run(Job::on_repo(REMOTE, "push", move |r| r.push_branch(&b.name, PushMode::Normal)), ctx)
            }
            _ => Reply::Handled,
        }
    }

    /// ⌥⌘P, or a push refused: read what a force push removes, then ask.
    pub(super) fn ask_force(&mut self, branch: String, refused: bool, ctx: &Ctx) -> Reply {
        self.asked = Some(Asked::Reading { branch: branch.clone(), refused });
        ctx.run(Job::on_repo(READ, "remote_only", force_read(branch)));
        Reply::Handled
    }

    pub(super) fn delete(&mut self, t: Option<Target>, ctx: &Ctx) -> Reply {
        let Some(t) = t else { return Reply::Handled };
        let Some(a) = self.actions(&t, ctx) else { return Reply::Handled };
        if let Err(why) = a.delete {
            return self.off(why);
        }
        match t {
            Target::Local(b) => {
                let name = b.name.clone();
                self.asked = Some(Asked::Counting(b));
                // The answer names its branch: one for an earlier ⌫ is
                // told apart.
                ctx.run(Job::on_repo(READ, "unique", move |r| Ok((name.clone(), r.unique_commits(&name)))));
                Reply::Handled
            }
            Target::Remote(rb) => {
                let text = format!("Deletes {} on {} for everyone who fetches it. Local branches keep their commits.", rb.branch, rb.remote);
                self.asked = Some(Asked::DeleteRemote { remote: rb.remote.clone(), branch: rb.branch.clone() });
                Reply::Confirm(screen::confirm_delete("delete_remote", &rb.name(), &text, None))
            }
        }
    }

    /// Where the selection goes when the branch of `id` is deleted: the
    /// next local branch shown, else the one before.
    pub(super) fn neighbour(&self, id: &str, ctx: &Ctx) -> Option<String> {
        let d = self.data.as_ref()?;
        let all = self.items(ctx);
        let ids: Vec<String> = all.iter().filter(|i| matches!(i, Item::Local(_))).filter_map(|&i| target_of(d, i)).map(|t| t.id()).collect();
        let at = ids.iter().position(|x| x == id)?;
        ids.get(at + 1).or_else(|| at.checked_sub(1).and_then(|k| ids.get(k))).cloned()
    }

    fn open_field(&mut self, kind: FieldKind) -> Reply {
        if self.naming() {
            // The field's answer is still to come, and is for that field.
            return Reply::Handled;
        }
        let mut input = Input::default();
        if let FieldKind::Rename { old } = &kind {
            input.insert(old);
            input.select_all();
        }
        self.field = Some(NameField { kind, input, editing: true, error: None });
        Reply::Handled
    }

    pub(super) fn new_branch(&mut self, ctx: &Ctx) -> Reply {
        if Self::status(ctx).is_some_and(|s| s.head.sha().is_none()) {
            return self.off("No commits to branch from yet".into());
        }
        let kind = match self.target(None, ctx) {
            Some(Target::Local(b)) => FieldKind::New { start: Some(b.name.clone()), from: b.name },
            Some(Target::Remote(r)) => FieldKind::New { start: Some(r.name()), from: r.name() },
            None => {
                let from = Self::detached(ctx).unwrap_or_else(|| "HEAD".into());
                FieldKind::New { start: None, from }
            }
        };
        self.open_field(kind)
    }

    pub(super) fn rename(&mut self, t: Option<Target>, ctx: &Ctx) -> Reply {
        let Some(t) = t else { return Reply::Handled };
        let Some(a) = self.actions(&t, ctx) else { return Reply::Handled };
        match (a.rename, t) {
            (Err(why), _) => self.off(why),
            (Ok(()), Target::Local(b)) => self.open_field(FieldKind::Rename { old: b.name }),
            _ => Reply::Handled,
        }
    }

    /// Make or rename the branch the field names.
    pub(super) fn submit(&mut self, ctx: &Ctx) -> Reply {
        if self.naming() {
            return Reply::Handled;
        }
        let Some(f) = self.field.as_mut() else { return Reply::Handled };
        let name = f.input.text.trim().to_string();
        let taken = |n: &str| self.data.as_ref().is_some_and(|d| d.local.iter().any(|b| b.name == n));
        if let FieldKind::Rename { old } = &f.kind
            && *old == name
        {
            // The same name: nothing to do.
            self.field = None;
            return Reply::Handled;
        }
        if let Err(e) = check_name(&name, taken) {
            if !name.is_empty() {
                f.error = Some(e);
            }
            return Reply::Handled;
        }
        let job = match f.kind.clone() {
            FieldKind::New { start, .. } => Job::on_repo(INDEX, "create", move |r| r.create_branch(&name, start.as_deref(), true)),
            FieldKind::Rename { old } => {
                self.moved.insert(local_id(&old), local_id(&name));
                Job::on_repo(INDEX, "rename", move |r| r.rename_branch(&old, &name))
            }
        };
        f.editing = true;
        self.run(job, ctx)
    }

    /// A key while the name field has the keys.
    pub(super) fn field_key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        let Some(f) = self.field.as_mut() else { return Reply::Ignored };
        let input = &mut f.input;
        if m.cmd {
            let only = !m.shift && !m.alt && !m.ctrl;
            match key {
                Key::Enter => return self.submit(ctx),
                Key::Left => input.home(),
                Key::Right => input.end(),
                Key::Backspace => input.delete_to_start(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("a") => input.select_all(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("v") => return Reply::Paste,
                // Editing keys stay with the field.
                Key::Char(c) if only && ["c", "x", "z"].iter().any(|k| c.eq_ignore_ascii_case(k)) => {}
                _ => return Reply::Ignored,
            }
            f.error = None;
            return Reply::Handled;
        }
        match key {
            Key::Escape => {
                if !self.naming() {
                    self.field = None;
                }
                return Reply::Handled;
            }
            Key::Enter => return self.submit(ctx),
            Key::Left => input.left(),
            Key::Right => input.right(),
            Key::Home | Key::Up => input.home(),
            Key::End | Key::Down => input.end(),
            Key::Backspace if m.alt => input.delete_word(),
            Key::Backspace => input.backspace(),
            Key::Delete => input.delete(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("a") => input.home(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("e") => input.end(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("u") => input.delete_to_start(),
            Key::Char(_) if m.ctrl => {}
            Key::Char(c) => input.insert(c),
            _ => {}
        }
        f.error = None;
        Reply::Handled
    }

    pub(super) fn retry(&mut self, ctx: &Ctx) -> Reply {
        let retry = self.problem.take().and_then(|p| p.retry);
        let find = |name: &str| self.data.as_ref().and_then(|d| d.local.iter().find(|b| b.name == name).cloned()).map(Target::Local);
        match retry {
            Some(Retry::Fetch) => self.fetch(ctx),
            Some(Retry::Pull(b)) => self.pull(find(&b), ctx),
            Some(Retry::Push(b)) => self.push(find(&b), ctx),
            None => {
                self.error = None;
                self.load(ctx);
                Reply::Command(Command::Retry)
            }
        }
    }
}
