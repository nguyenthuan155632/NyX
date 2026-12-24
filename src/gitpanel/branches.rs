//! The Branches section: the local branches (the current one first, then
//! by recency, merged and stale ones last, as nyx-git sorts them) and each
//! remote's, with what they are (current, merged, stale: a word chip and
//! an icon each, never a colour alone), how far from their upstream, their
//! last commit and its age, and a slot for their pull request. Under the
//! list, a legend and a bar with the selected branch's actions; beside the
//! filter, Fetch and New branch.
//!
//! What it does runs as jobs: checkout, new, rename and delete on the
//! "index" lane, fetch, pull, push and deleting a remote branch on the
//! "remote" one; the list is read on a lane of its own. After each the
//! panel reads the status again, and a new status reads the list again.
//! The selection stays on its branch by name; after a rename it follows
//! the new name, after a delete it goes to the branch beside it.

mod asks;
mod doing;
mod showing;
mod targets;

use std::collections::{HashMap, HashSet};

use nyx_git::{Branch, Branches as Data, Commit, Error, Head, PushMode, PushTarget, RemoteBranch, Repo, Status, UniqueCommits};

use super::dialog::Dialog;
use super::input::Input;
use super::list::Page;
use super::screen::{self, Command, Ctx, Reply, Screen};
use super::shared::{epoch, plural, short_secs, short_sha};
use super::worker::{Done, INDEX, Job, READ, REMOTE};
use super::{BANNER, Key, Mods, above_list, tops};
use crate::ui::git::bar::{BarKind, BarView, LineItem};
use crate::ui::git::branchrow::{BranchRow, Line, PrMark, SyncCell};
use crate::ui::git::{ActionView, BannerView, Body, ButtonKind, ButtonView, ChipStyle, ChipView, Hint, Icon, RowView, RowWindow, ScreenView, Span, Tone};

pub use asks::*;
pub use targets::*;

/// What a click on the screen's buttons is (`Screen::action`): the
/// notice's button is always 0.
pub const ACT_NOTICE: u8 = 0;
pub const ACT_FETCH: u8 = 1;
pub const ACT_NEW: u8 = 2;
pub const ACT_CHECKOUT: u8 = 3;
pub const ACT_RENAME: u8 = 4;
pub const ACT_PULL: u8 = 5;
pub const ACT_PUSH: u8 = 6;
pub const ACT_DELETE: u8 = 7;
pub const ACT_FIELD: u8 = 8;
pub const ACT_SUBMIT: u8 = 9;
pub const ACT_CANCEL: u8 = 10;
/// A row's pull request number: its page (`v`).
pub const ACT_OPEN_PR: u8 = 11;
/// New pull request of the selected local branch, when it has none (`v`).
pub const ACT_NEW_PR: u8 = 12;

/// The lane the list is read on: never behind a push or a checkout.
const LIST: &str = "branches";
/// Room between the local and remote sections.
const GAP_H: f32 = 8.0;

/// The name field's purpose.
#[derive(Clone, Debug, PartialEq)]
enum FieldKind {
    /// A branch from `start` (a branch; HEAD when `None`), checked out
    /// once made. `from` is what the line says it starts from.
    New { start: Option<String>, from: String },
    Rename { old: String },
}

#[derive(Clone, Debug)]
struct NameField {
    kind: FieldKind,
    input: Input,
    /// It has the keys.
    editing: bool,
    /// What git said of the name last time.
    error: Option<String>,
}

/// A dialog asked, with what its answer needs.
#[derive(Clone, Debug, PartialEq)]
enum Asked {
    /// The commits deleting this branch loses are being counted.
    Counting(Branch),
    /// `upstream`: the remote and branch the box deletes too.
    Delete { name: String, warned: bool, upstream: Option<(String, String)> },
    DeleteRemote { remote: String, branch: String },
    /// What a force push of this branch removes is being read; `refused`
    /// when a push of it was just refused.
    Reading { branch: String, refused: bool },
    /// A force push of `branch` to `target` is asked.
    Force { branch: String, target: PushTarget },
}

#[derive(Default)]
pub struct Branches {
    data: Option<Data>,
    /// The list could not be read: why. Cleared by the next good read.
    error: Option<Error>,
    problem: Option<Problem>,
    /// Why the action just asked for is off, until the next key.
    note: Option<String>,
    field: Option<NameField>,
    asked: Option<Asked>,
    /// The remote branch to delete once a local one is, by the local
    /// one's name.
    then_remote: HashMap<String, (String, String)>,
    /// Checkout, create and rename asked and not answered yet: they may
    /// wait behind a status read, so the lane's running job does not say.
    inflight: HashSet<&'static str>,
    /// The branch of the last pull or push: for Retry, and the force push
    /// a refused push offers.
    last: Option<String>,
    /// Where the selection goes from a branch renamed or deleted: its id
    /// to the id of the new name, or of the branch beside it.
    moved: HashMap<String, String>,
    /// `data` is the list kept on disk from last time, shown (faded)
    /// while it is read.
    kept: bool,
    /// The list kept on disk was asked for, in this repository.
    kept_asked: bool,
    /// The list last saved to disk: an unchanged one is not written again.
    saved: Option<Data>,
}

/// The name the branch list is kept on disk under.
const KEPT_KEY: &str = "branches";

impl Branches {
    /// The pull request of a branch (its name without the remote):
    /// GitHub's open or latest one. An open one's checks show when the
    /// store has read them (the pull requests that need you carry them;
    /// the branch list does not), else its state.
    /// The page of `t`'s pull request, in Pull requests (`v`, a click on
    /// its number).
    fn open_pr(&self, t: Option<Target>, ctx: &Ctx) -> Reply {
        let branch = match &t {
            Some(Target::Local(b)) => b.name.clone(),
            Some(Target::Remote(r)) => r.branch.clone(),
            None => return Reply::Handled,
        };
        match self.pr(&branch, ctx) {
            Some((n, _)) => Reply::Command(Command::Show(super::Section::PullRequests, Page::Detail(n.to_string()))),
            // A local branch without one: the form of a new one.
            None if matches!(t, Some(Target::Local(_))) && self.can_new_pr(&branch, ctx) => Reply::Command(Command::Show(super::Section::PullRequests, super::create::page(&branch))),
            None => Reply::Handled,
        }
    }

    /// A pull request can be opened of local branch `branch`: GitHub is
    /// signed in to and it is not the base branch.
    fn can_new_pr(&self, branch: &str, ctx: &Ctx) -> bool {
        ctx.github.access == super::github::Access::Ready && self.data.as_ref().and_then(|d| d.base.as_deref()) != Some(branch)
    }

    fn pr(&self, branch: &str, ctx: &Ctx) -> Option<(u32, PrMark)> {
        let (n, st) = ctx.github.branch_pr(branch)?;
        let checks = ctx.github.attention.iter().flatten().find(|a| a.pr.number == n).and_then(|a| a.pr.checks.state);
        Some((n, PrMark::with_checks(st, checks)))
    }

    /// The branch of row `row`.
    fn at(&self, row: usize, ctx: &Ctx) -> Option<Target> {
        let d = self.data.as_ref()?;
        target_of(d, *self.items(ctx).get(row)?)
    }

    /// The branch the actions are for: the selected one, else the current.
    fn target(&self, row: Option<usize>, ctx: &Ctx) -> Option<Target> {
        match row.or(ctx.selected) {
            Some(r) => self.at(r, ctx),
            None => self.data.as_ref()?.local.iter().find(|b| b.current).cloned().map(Target::Local),
        }
    }

    fn actions(&self, t: &Target, ctx: &Ctx) -> Option<Actions> {
        let d = self.data.as_ref()?;
        Some(actions(t, d, Self::status(ctx), self.has_remote(ctx), ctx.git.running(REMOTE)))
    }

    /// Read the list; the first time in a repository, the list kept on
    /// disk from last time shows while it is read.
    fn load(&mut self, ctx: &Ctx) {
        if ctx.repo.root.is_none() {
            return;
        }
        let now = epoch(ctx.now);
        ctx.run(Job::on_repo(LIST, "branches", move |r| r.branches(now)).coalesced());
        if self.data.is_none()
            && !std::mem::replace(&mut self.kept_asked, true)
            && let Some(job) = super::shared::load_local::<Data>(ctx.repo.root.as_deref(), ctx.github.local(), "branches-kept", KEPT_KEY.into())
        {
            ctx.run(job);
        }
    }
}

fn button(label: &str, kind: ButtonKind, icon: Option<Icon>, keys: &str, disabled: bool, action: u8) -> ActionView {
    ActionView { button: ButtonView { label: label.into(), kind, icon, keys: Some(keys.into()), disabled }, action }
}

impl Screen for Branches {
    /// The list opens on the current branch.
    fn first_row(&self, page: &Page, ctx: &Ctx) -> Option<usize> {
        let d = self.data.as_ref().filter(|_| *page == Page::List)?;
        self.items(ctx).iter().position(|i| matches!(i, Item::Local(k) if d.local.get(*k).is_some_and(|b| b.current)))
    }

    fn view(&self, page: &Page, ctx: &Ctx) -> ScreenView {
        match page {
            Page::List => self.list_view(ctx),
            Page::Detail(_) => ScreenView::default(),
        }
    }

    /// ↩ or a double-click: check the branch out (a remote one as a new
    /// branch tracking it). No page opens.
    fn open(&mut self, page: &Page, row: usize, ctx: &Ctx) -> Option<Page> {
        if *page == Page::List && self.field.is_none() {
            self.note = None;
            let t = self.at(row, ctx);
            self.checkout(t, ctx);
        }
        None
    }

    fn key(&mut self, page: &Page, row: Option<usize>, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        if self.field.as_ref().is_some_and(|f| f.editing) && *page == Page::List {
            return self.field_key(key, m, ctx);
        }
        let repo = ctx.repo;
        if repo.root.is_none() || self.data.is_none() {
            // Not a repository (or not read): ⌘↩ starts one, `r` reads again.
            return match key {
                Key::Enter if m.cmd && !m.shift && !m.alt && !m.ctrl && repo.dir.is_some() && repo.root.is_none() => Reply::Command(Command::InitRepo),
                Key::Char(c) if c == "r" && !m.cmd && !m.ctrl && !m.alt && repo.root.is_some() => self.retry(ctx),
                _ => Reply::Ignored,
            };
        }
        self.note = None;
        let t = self.target(row, ctx);
        if m.cmd {
            // ⌥⌘P: force push the branch, after saying what it removes.
            return match (key, t) {
                (Key::Char(c), Some(Target::Local(b))) if m.alt && !m.shift && !m.ctrl && c.eq_ignore_ascii_case("p") => match self.actions(&Target::Local(b.clone()), ctx).map(|a| a.push) {
                    Some(Ok(())) => self.ask_force(b.name, false, ctx),
                    Some(Err(why)) => self.off(why),
                    None => Reply::Handled,
                },
                (Key::Char(c), _) if m.alt && !m.shift && !m.ctrl && c.eq_ignore_ascii_case("p") => Reply::Handled,
                _ => Reply::Ignored,
            };
        }
        if m.ctrl || m.alt {
            return Reply::Ignored;
        }
        match key {
            Key::Backspace | Key::Delete => self.delete(t, ctx),
            Key::Char(c) => match c.as_str() {
                "n" => self.new_branch(ctx),
                "r" => self.rename(t, ctx),
                "p" => self.push(t, ctx),
                "P" => self.pull(t, ctx),
                "f" => self.fetch(ctx),
                "v" => self.open_pr(t, ctx),
                _ => Reply::Handled,
            },
            _ => Reply::Handled,
        }
    }

    fn action(&mut self, _page: &Page, index: u8, ctx: &Ctx) -> Reply {
        if ctx.repo.root.is_none() {
            return if index == ACT_NOTICE && ctx.repo.dir.is_some() { Reply::Command(Command::InitRepo) } else { Reply::Ignored };
        }
        if self.data.is_none() {
            return if index == ACT_NOTICE { self.retry(ctx) } else { Reply::Ignored };
        }
        self.note = None;
        let t = self.target(None, ctx);
        match index {
            BANNER => self.retry(ctx),
            ACT_FETCH => self.fetch(ctx),
            ACT_NEW => self.new_branch(ctx),
            ACT_CHECKOUT => self.checkout(t, ctx),
            ACT_RENAME => self.rename(t, ctx),
            ACT_PULL => self.pull(t, ctx),
            ACT_PUSH => self.push(t, ctx),
            ACT_DELETE => self.delete(t, ctx),
            ACT_OPEN_PR | ACT_NEW_PR => self.open_pr(t, ctx),
            ACT_FIELD => {
                if let Some(f) = self.field.as_mut() {
                    f.editing = true;
                }
                Reply::Handled
            }
            ACT_SUBMIT => self.submit(ctx),
            ACT_CANCEL => {
                if !self.naming() {
                    self.field = None;
                }
                Reply::Handled
            }
            _ => Reply::Ignored,
        }
    }

    fn confirmed(&mut self, tag: &str, check: bool, radio: usize, _text: &str, ctx: &Ctx) -> Reply {
        match (tag, self.asked.take()) {
            ("delete", Some(Asked::Delete { name, warned, upstream })) => {
                let id = local_id(&name);
                if let Some(n) = self.neighbour(&id, ctx) {
                    self.moved.insert(id, n);
                }
                // Exactly the remote branch the box named, once this one
                // is deleted.
                match upstream.filter(|_| check) {
                    Some(up) => self.then_remote.insert(name.clone(), up),
                    None => self.then_remote.remove(&name),
                };
                // Forced only when the dialog said what is lost, or when
                // nothing is: every commit on it is on another ref. The
                // answer names the branch, for its remote branch.
                let job = Job::on_repo(INDEX, "delete", move |r| {
                    let force = warned || r.unique_commits(&name)?.local_only == 0;
                    r.delete_branch(&name, force).map(|()| name)
                });
                self.run(job, ctx)
            }
            ("delete_remote", Some(Asked::DeleteRemote { remote, branch })) => {
                let id = remote_id(&remote, &branch);
                if let Some(n) = self.neighbour(&id, ctx) {
                    self.moved.insert(id, n);
                }
                self.run(Job::on_repo(REMOTE, "delete_remote", move |r| r.delete_remote_branch(&remote, &branch)), ctx)
            }
            // The branch the dialog named, wherever the selection is now.
            ("force_push", Some(Asked::Force { branch, target })) => {
                let mode = if radio == 0 { PushMode::ForceWithLease } else { PushMode::Force };
                self.last = Some(branch.clone());
                self.run(Job::on_repo(REMOTE, "force_push", force_push(branch, target, mode)), ctx)
            }
            _ => Reply::Handled,
        }
    }

    fn done(&mut self, done: Done, ctx: &Ctx) -> Reply {
        let tag = done.tag;
        match tag {
            "branches" => {
                match done.take::<Data>() {
                    Ok(d) => {
                        if self.saved.as_ref() != Some(&d)
                            && let Some(job) = super::shared::save_local(ctx.repo.root.as_deref(), ctx.github.local(), KEPT_KEY.into(), d.clone())
                        {
                            self.saved = Some(d.clone());
                            ctx.run(job);
                        }
                        self.data = Some(d);
                        self.kept = false;
                        self.error = None;
                    }
                    Err(e) => self.error = Some(e),
                }
                Reply::Handled
            }
            // From disk: only until the list is read.
            "branches-kept" => {
                if let Ok(Some(c)) = done.take::<Option<nyx_git::github::Cached<Data>>>()
                    && self.data.is_none()
                {
                    self.data = Some(c.value);
                    self.kept = true;
                }
                Reply::Handled
            }
            "local-save" => Reply::Handled,
            "unique" => {
                // Only the answer for the branch being counted now.
                let (name, counted) = match done.take::<(String, Result<UniqueCommits, Error>)>() {
                    Ok(a) => a,
                    Err(e) => match &self.asked {
                        Some(Asked::Counting(b)) => (b.name.clone(), Err(e)),
                        _ => return Reply::Handled,
                    },
                };
                let b = match self.asked.take() {
                    Some(Asked::Counting(b)) if b.name == name => b,
                    other => {
                        self.asked = other;
                        return Reply::Handled;
                    }
                };
                match counted {
                    Ok(u) => {
                        let base = self.data.as_ref().and_then(|d| d.base.as_deref());
                        let text = delete_text(&b, u, base);
                        // Only a branch on a remote: never one guessed from
                        // a local upstream's name.
                        let upstream = remote_upstream(&b);
                        let label = upstream.as_ref().map(|(r, br)| format!("{r}/{br}"));
                        self.asked = Some(Asked::Delete { name: b.name.clone(), warned: u.local_only > 0, upstream });
                        Reply::Confirm(screen::confirm_delete("delete", &b.name, &text, label.as_deref()))
                    }
                    Err(e) => {
                        self.problem = Some(problem(Op::Delete, &e));
                        Reply::Handled
                    }
                }
            }
            "remote_only" => {
                let (branch, read) = match done.take::<ForceAnswer>() {
                    Ok(a) => a,
                    Err(e) => match &self.asked {
                        Some(Asked::Reading { branch, .. }) => (branch.clone(), Err(e)),
                        _ => return Reply::Handled,
                    },
                };
                let refused = match self.asked.take() {
                    Some(Asked::Reading { branch: b, refused }) if b == branch => refused,
                    other => {
                        self.asked = other;
                        return Reply::Handled;
                    }
                };
                match read {
                    Ok((target, lost)) => {
                        let d = force_dialog(&branch, &target, &lost, refused);
                        self.asked = Some(Asked::Force { branch, target });
                        Reply::Confirm(d)
                    }
                    Err(e) => {
                        // Not knowing what it removes, it is not asked.
                        self.problem = Some(problem(Op::Push, &e));
                        Reply::Handled
                    }
                }
            }
            _ => {
                let Some(op) = Op::of_tag(tag) else { return Reply::Handled };
                self.inflight.remove(tag);
                match done.result {
                    Ok(answer) => {
                        match op {
                            Op::Create | Op::Rename => self.field = None,
                            Op::Delete => {
                                let up = answer.downcast::<String>().ok().and_then(|name| self.then_remote.remove(&*name));
                                if let Some((remote, branch)) = up {
                                    ctx.run(Job::on_repo(REMOTE, "delete_remote", move |r| r.delete_remote_branch(&remote, &branch)).changing());
                                }
                            }
                            _ => {}
                        }
                        Reply::Handled
                    }
                    // The remote has commits the branch lacks: offer a force
                    // push, saying what it would remove. Any other refusal
                    // (a hook, a protected branch) a force push would meet
                    // too: a banner says it.
                    Err(Error::Rejected(_) | Error::Diverged(_)) if tag == "push" => match self.last.clone() {
                        Some(b) => self.ask_force(b, true, ctx),
                        None => Reply::Handled,
                    },
                    Err(e) => {
                        if matches!(op, Op::Create | Op::Rename)
                            && let Some(f) = self.field.as_mut()
                        {
                            // The field stays, with git's word on the name.
                            f.error = Some(e.to_string());
                            f.editing = true;
                            return Reply::Handled;
                        }
                        let mut p = problem(op, &e);
                        // Retry is a plain push: after a force push, only
                        // when the remote was not reached.
                        let reached = tag == "force_push" && !matches!(e, Error::Offline(_) | Error::TimedOut | Error::Auth(_));
                        if !reached && !matches!(e, Error::Diverged(_) | Error::Conflict(_) | Error::Rejected(_) | Error::InvalidName(_)) {
                            p.retry = match op {
                                Op::Fetch => Some(Retry::Fetch),
                                Op::Pull => self.last.clone().map(Retry::Pull),
                                Op::Push => self.last.clone().map(Retry::Push),
                                _ => None,
                            };
                        }
                        self.problem = Some(p);
                        Reply::Handled
                    }
                }
            }
        }
    }

    /// The selection moved: why an action was off is said no more.
    fn moved(&mut self, _page: &Page, _row: Option<usize>, _ctx: &Ctx) {
        self.note = None;
    }

    fn reload(&mut self, _page: &Page, ctx: &Ctx) {
        self.load(ctx);
    }

    fn changed(&mut self, _page: &Page, ctx: &Ctx) {
        self.load(ctx);
    }

    fn forget(&mut self) {
        *self = Branches::default();
    }

    fn row_id(&self, page: &Page, row: usize, ctx: &Ctx) -> Option<String> {
        (*page == Page::List).then(|| self.at(row, ctx).map(|t| t.id()))?
    }

    fn row_of(&self, page: &Page, id: &str, ctx: &Ctx) -> Option<usize> {
        if *page != Page::List {
            return None;
        }
        let d = self.data.as_ref()?;
        let all = self.items(ctx);
        let find = |id: &str| all.iter().position(|&i| target_of(d, i).is_some_and(|t| t.id() == id));
        // The branch itself, else where it went (renamed, deleted).
        let mut id = id.to_string();
        for _ in 0..4 {
            if let Some(at) = find(&id) {
                return Some(at);
            }
            id = self.moved.get(&id)?.clone();
        }
        None
    }

    fn editing(&self, page: &Page) -> bool {
        *page == Page::List && self.field.as_ref().is_some_and(|f| f.editing)
    }

    fn insert(&mut self, text: &str, _ctx: &Ctx) {
        if let Some(f) = self.field.as_mut() {
            f.input.preedit.clear();
            f.input.insert(text);
            f.error = None;
        }
    }

    fn preedit(&mut self, text: String, _ctx: &Ctx) {
        if let Some(f) = self.field.as_mut() {
            f.input.preedit = text;
        }
    }

    fn end_composition(&mut self) -> bool {
        self.field.as_mut().is_some_and(|f| !std::mem::take(&mut f.input.preedit).is_empty())
    }

    /// A click elsewhere: the field keeps what was typed, without the keys
    /// (a click on it, or `n` / `r` again, gives them back).
    fn leave_field(&mut self) {
        if let Some(f) = self.field.as_mut() {
            f.editing = false;
            f.input.preedit.clear();
        }
    }

    fn shortcuts(&self) -> Vec<(Vec<String>, String)> {
        let k = |keys: &[&str], what: &str| (keys.iter().map(|s| s.to_string()).collect(), what.to_string());
        vec![
            k(&["↩"], "Check out"),
            k(&["n"], "New branch"),
            k(&["r"], "Rename"),
            k(&["⌫"], "Delete…"),
            k(&["p"], "Push"),
            k(&["⇧P"], "Pull"),
            k(&["⌥⌘P"], "Force push…"),
            k(&["f"], "Fetch"),
            k(&["v"], "Its pull request, or a new one"),
        ]
    }
}

#[cfg(test)]
pub(crate) mod tests;
