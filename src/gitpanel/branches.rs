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

use std::collections::{HashMap, HashSet};

use nyx_git::{Branch, Branches as Data, Commit, Error, Head, PushMode, PushTarget, RemoteBranch, Repo, Status, UniqueCommits};

use super::dialog::Dialog;
use super::input::Input;
use super::list::Page;
use super::screen::{self, Command, Ctx, Reply, Screen};
use super::shared::{epoch, plural, short_secs, short_sha};
use super::worker::{Done, INDEX, Job, READ, REMOTE};
use super::{BANNER, Key, Mods};
use crate::ui::git::bar::{BarKind, BarView, LineItem};
use crate::ui::git::branchrow::{BranchRow, Line, PrMark, SyncCell};
use crate::ui::git::{ActionView, BannerView, Body, ButtonKind, ButtonView, ChipStyle, ChipView, Hint, Icon, RowView, RowWindow, ScreenView, Span, Tone};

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

/// The filter keeps branches whose name holds its text, in any case.
pub fn matches(name: &str, filter: &str) -> bool {
    let f = filter.trim();
    f.is_empty() || name.to_lowercase().contains(&f.to_lowercase())
}

/// One row of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// "detached at c41d0aa", over the local branches.
    Detached,
    LocalLabel,
    Local(usize),
    Gap,
    /// A remote's label, by its index in `Branches::remotes`.
    RemoteLabel(usize),
    /// A remote's branch: the remote's index and the branch's.
    Remote(usize, usize),
}

/// The rows for `d` with the filter `filter`, a detached HEAD or not.
pub fn items(d: &Data, filter: &str, detached: bool) -> Vec<Item> {
    let mut v = Vec::new();
    if detached {
        v.push(Item::Detached);
    }
    let local: Vec<usize> = (0..d.local.len()).filter(|&i| matches(&d.local[i].name, filter)).collect();
    if !local.is_empty() {
        v.push(Item::LocalLabel);
        v.extend(local.into_iter().map(Item::Local));
    }
    for (ri, r) in d.remotes.iter().enumerate() {
        let bs: Vec<usize> = (0..r.branches.len()).filter(|&i| matches(&r.branches[i].name(), filter)).collect();
        // A remote never fetched still shows, unless the filter is on.
        if bs.is_empty() && !filter.trim().is_empty() {
            continue;
        }
        if v.iter().any(|i| matches!(i, Item::LocalLabel | Item::RemoteLabel(_))) {
            v.push(Item::Gap);
        }
        v.push(Item::RemoteLabel(ri));
        v.extend(bs.into_iter().map(|i| Item::Remote(ri, i)));
    }
    v
}

/// How many rows of `items` are branches.
fn branch_rows(items: &[Item]) -> usize {
    items.iter().filter(|i| matches!(i, Item::Local(_) | Item::Remote(..))).count()
}

/// A local branch's id in the list.
pub fn local_id(name: &str) -> String {
    format!("L:{name}")
}

/// A remote branch's id: remote names and branch names may both hold `/`.
pub fn remote_id(remote: &str, branch: &str) -> String {
    format!("R:{remote}\n{branch}")
}

/// The branch of a row.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Local(Branch),
    Remote(RemoteBranch),
}

impl Target {
    pub fn id(&self) -> String {
        match self {
            Target::Local(b) => local_id(&b.name),
            Target::Remote(r) => remote_id(&r.remote, &r.branch),
        }
    }

    /// The name as shown: `feat/x`, `origin/feat/x`.
    pub fn name(&self) -> String {
        match self {
            Target::Local(b) => b.name.clone(),
            Target::Remote(r) => r.name(),
        }
    }
}

fn target_of(d: &Data, item: Item) -> Option<Target> {
    match item {
        Item::Local(i) => d.local.get(i).cloned().map(Target::Local),
        Item::Remote(r, i) => d.remotes.get(r)?.branches.get(i).cloned().map(Target::Remote),
        _ => None,
    }
}

/// The branch on a remote that `b`'s upstream is, as (remote, branch):
/// `None` without an upstream, when it is gone, and when it is another
/// local branch.
pub fn remote_upstream(b: &Branch) -> Option<(String, String)> {
    b.upstream.as_ref().filter(|u| !u.gone)?;
    Some((b.upstream_remote.clone()?, b.upstream_branch.clone()?))
}

/// Why an action waits for the job tagged `tag` on the remote lane, in
/// words.
pub fn wait_for(tag: &str) -> String {
    match tag {
        "fetch" => "Wait for the fetch to finish".into(),
        "pull" => "Wait for the pull to finish".into(),
        "push" => "Wait for the push to finish".into(),
        "force_push" => "Wait for the force push to finish".into(),
        "delete_remote" => "Wait for the remote branch to be deleted".into(),
        _ => "Wait for the remote to finish what it is doing".into(),
    }
}

/// What a force push of a branch is asked from: where it writes, and what
/// that remote branch has that the local one lacks.
pub type ForceAnswer = (String, Result<(PushTarget, Vec<Commit>), Error>);

/// Read what a force push of `branch` writes to and removes, for the
/// dialog: the job's answer names the branch, so an older answer is told
/// apart.
pub fn force_read(branch: String) -> impl FnOnce(&Repo) -> Result<ForceAnswer, Error> + Send + 'static {
    move |r| {
        let read = r.push_target(&branch).and_then(|t| Ok((t, r.remote_only_commits(&branch)?)));
        Ok((branch, read))
    }
}

/// Force push `branch` as the dialog said: only if it still exists and
/// would still go where the dialog said, with the remote branch where it
/// was then (a fetch since may have brought commits it did not list).
pub fn force_push(branch: String, target: PushTarget, mode: PushMode) -> impl FnOnce(&Repo) -> Result<(), Error> + Send + 'static {
    move |r| {
        if r.resolve(&format!("refs/heads/{branch}")).is_err() {
            return Err(Error::Other(format!("{branch} no longer exists: nothing was pushed.")));
        }
        if r.push_target(&branch)? != target {
            return Err(Error::Other(format!("{}/{} changed since you were asked: nothing was pushed. Ask again to see what a force push removes now.", target.remote, target.branch)));
        }
        r.push_branch(&branch, mode)
    }
}

/// The force push dialog for `branch`, from where it writes and what it
/// removes; `refused` when a push was just refused.
pub fn force_dialog(branch: &str, target: &PushTarget, lost: &[Commit], refused: bool) -> Dialog {
    let at = format!("{}/{}", target.remote, target.branch);
    let lease = if target.tracking.is_some() { format!("Stops if {at} changed since your last fetch.") } else { format!("Stops if {at} exists: you have not fetched it.") };
    screen::confirm_force_push("force_push", branch, force_text(target, lost, refused), &lease)
}

/// What the bar's actions can do for the selected branch, and why not.
#[derive(Clone, Debug, PartialEq)]
pub struct Actions {
    pub checkout: Result<(), String>,
    pub rename: Result<(), String>,
    pub pull: Result<(), String>,
    pub push: Result<(), String>,
    pub delete: Result<(), String>,
}

/// Why `t`'s actions are off, given the repository's status, whether it
/// has a remote, and the job running on the remote lane.
pub fn actions(t: &Target, d: &Data, st: Option<&Status>, has_remote: bool, running: Option<&str>) -> Actions {
    let busy = running.map(wait_for);
    let no_remote = || Err("This repository has no remote to push to or pull from".to_string());
    let mut a = match t {
        Target::Local(b) => {
            let pull = match &b.upstream {
                _ if !has_remote => no_remote(),
                None => Err("No upstream to pull from: Push sets one".into()),
                Some(u) if u.gone => Err(format!("{} is gone from the remote", u.name)),
                Some(_) if b.current && st.is_some_and(|s| s.operation.is_some()) => Err("Finish what is in progress in the terminal first".into()),
                Some(_) => Ok(()),
            };
            Actions {
                checkout: if b.current { Err("Already checked out".into()) } else { Ok(()) },
                rename: Ok(()),
                pull,
                push: if has_remote { Ok(()) } else { no_remote() },
                delete: if b.current { Err("The checked-out branch can't be deleted: check out another first".into()) } else { Ok(()) },
            }
        }
        Target::Remote(r) => {
            // Its local namesake, if there is one.
            let local = d.local.iter().find(|l| l.name == r.branch);
            // By the upstream's remote and branch, not its short name: both
            // may hold `/`.
            let tracks = |l: &Branch| l.upstream_remote.as_deref() == Some(r.remote.as_str()) && l.upstream_branch.as_deref() == Some(r.branch.as_str());
            let checkout = match local {
                Some(l) if tracks(l) && l.current => Err(format!("Already checked out as {}", l.name)),
                Some(l) if tracks(l) => Ok(()),
                Some(l) => Err(format!("A local branch {} already exists and does not track it", l.name)),
                None => Ok(()),
            };
            Actions {
                checkout,
                rename: Err("A remote branch is renamed on the remote: check it out, then push it under the new name".into()),
                pull: Err("Remote branches move with Fetch (f)".into()),
                push: Err("Check it out to push to it".into()),
                delete: Ok(()),
            }
        }
    };
    if let Some(b) = busy {
        a.pull = a.pull.and(Err(b.clone()));
        a.push = a.push.and(Err(b.clone()));
        if matches!(t, Target::Remote(_)) {
            a.delete = a.delete.and(Err(b));
        }
    }
    a
}

/// Whether Fetch can run, and why not.
pub fn fetch_state(has_remote: bool, running: Option<&str>) -> Result<(), String> {
    if !has_remote {
        return Err("This repository has no remote to fetch from".into());
    }
    match running {
        Some(t) => Err(wait_for(t)),
        None => Ok(()),
    }
}

fn chip(text: &str, style: ChipStyle, icon: Icon, tone: Tone) -> ChipView {
    ChipView { text: text.into(), style, icon: Some(icon), tone, ..ChipView::default() }
}

pub fn current_chip() -> ChipView {
    chip("current", ChipStyle::Pill, Icon::Check, Tone::Mint)
}

pub fn merged_chip() -> ChipView {
    chip("merged", ChipStyle::Pill, Icon::Merge, Tone::Purple)
}

/// Dim text in a dashed outline: never colour alone.
pub fn stale_chip() -> ChipView {
    chip("stale", ChipStyle::Pill, Icon::Clock, Tone::Dim)
}

/// The row of local branch `b` at `now` (seconds since the epoch); the
/// last commit's subject is left out when the panel is `narrow`.
pub fn local_row(b: &Branch, now: i64, narrow: bool, pr: Option<(u32, PrMark)>) -> BranchRow {
    let faded = !b.current && (b.merged || b.stale);
    let (icon, chip) = if b.current {
        (Icon::Branch, Some(current_chip()))
    } else if b.merged {
        (Icon::Merge, Some(merged_chip()))
    } else if b.stale {
        (Icon::Clock, Some(stale_chip()))
    } else {
        (Icon::Branch, None)
    };
    let tone = if b.current {
        Tone::Mint
    } else if faded {
        Tone::Dim
    } else {
        Tone::Text
    };
    let sync = match &b.upstream {
        Some(u) if u.gone => SyncCell::Text("gone".into(), Tone::Amber),
        Some(u) => SyncCell::Counts(u.ahead, u.behind),
        None => SyncCell::Text("—".into(), Tone::Dim),
    };
    BranchRow {
        icon,
        tone,
        name: b.name.clone(),
        name_tone: tone,
        bold: b.current,
        chip,
        sync,
        subject: (!narrow).then(|| b.subject.clone()),
        subject_tone: if faded { Tone::Dim } else { Tone::Text2 },
        age: short_secs((now - b.time).max(0) as u64),
        pr,
        pr_action: pr.map(|_| ACT_OPEN_PR),
    }
}

/// The row of remote branch `r`.
pub fn remote_row(r: &RemoteBranch, now: i64, narrow: bool, pr: Option<(u32, PrMark)>) -> BranchRow {
    BranchRow {
        icon: Icon::Branch,
        tone: Tone::Text,
        name: r.name(),
        name_tone: Tone::Text,
        bold: false,
        chip: None,
        sync: SyncCell::Text("—".into(), Tone::Dim),
        subject: (!narrow).then(|| r.subject.clone()),
        subject_tone: Tone::Text2,
        age: short_secs((now - r.time).max(0) as u64),
        pr,
        pr_action: pr.map(|_| ACT_OPEN_PR),
    }
}

/// The legend over the bar: what current, merged and stale mean.
pub fn legend(base: Option<&str>) -> Vec<LineItem> {
    let base = base.unwrap_or("the base branch");
    vec![
        LineItem::Chip(current_chip()),
        LineItem::Text(Span::plain("checked out").tone(Tone::Dim)),
        LineItem::Chip(merged_chip()),
        LineItem::Text(Span::plain(&format!("in {base}, safe to delete")).tone(Tone::Dim)),
        LineItem::Chip(stale_chip()),
        LineItem::Text(Span::plain("no commits for 3 months").tone(Tone::Dim)),
    ]
}

/// What the Delete dialog says deleting `b` loses, from `u`: the commits
/// that are on no other branch, remote branch or tag, and those that its
/// upstream holds too.
pub fn delete_text(b: &Branch, u: UniqueCommits, base: Option<&str>) -> String {
    let mut t = match u.local_only {
        0 if b.merged => format!("It is merged into {}: deleting it loses no commit.", base.unwrap_or("the base branch")),
        0 => "Every commit on it is on another branch or tag: deleting it loses none.".to_string(),
        1 => "1 commit on this branch is not on any other branch. Deleting it loses that commit.".to_string(),
        n => format!("{n} commits on this branch are not on any other branch. Deleting it loses those commits."),
    };
    if let Some((remote, branch)) = remote_upstream(b)
        && u.with_upstream > u.local_only
    {
        t.push_str(&format!(" Deleting {remote}/{branch} as well loses {}.", plural(u.with_upstream, "commit", "commits")));
    }
    t
}

/// What a force push to `target` would remove from it, as of the last
/// fetch; `refused` when a push was just refused there.
pub fn force_text(target: &PushTarget, lost: &[Commit], refused: bool) -> Vec<Span> {
    let remote = &target.remote;
    let at = format!("{remote}/{}", target.branch);
    match lost {
        [] if target.tracking.is_none() && refused => {
            vec![Span::plain(&format!("{remote} has a branch {} you have not fetched. A force push replaces it with yours; fetch first to see what it holds.", target.branch))]
        }
        [] if target.tracking.is_none() => vec![Span::plain(&format!("{remote} had no branch {} at your last fetch. A force push makes it yours.", target.branch))],
        [] if refused => vec![Span::plain(&format!("{at} has commits you have not fetched. A force push replaces them with yours; fetch first to see them."))],
        [] => vec![Span::plain(&format!("{at} has no commits you don’t have, as of your last fetch. A force push replaces it with yours."))],
        [c] => vec![
            Span::plain(&format!("{at} has 1 commit you don’t have: ")),
            Span::mono(&c.short_sha),
            Span::plain(&format!(" by {}. A force push removes it from {remote}.", c.author_name)),
        ],
        many => {
            let mut v = vec![Span::plain(&format!("{at} has {} commits you don’t have: ", many.len()))];
            for (i, c) in many.iter().take(3).enumerate() {
                if i > 0 {
                    v.push(Span::plain(", "));
                }
                v.push(Span::mono(&c.short_sha));
            }
            if many.len() > 3 {
                v.push(Span::plain(&format!(" and {} more", many.len() - 3)));
            }
            v.push(Span::plain(&format!(". A force push removes them from {remote}.")));
            v
        }
    }
}

/// A name for a branch as typed: what is wrong with it, before git is
/// asked (which has the last word).
pub fn check_name(name: &str, taken: impl Fn(&str) -> bool) -> Result<(), String> {
    if name.is_empty() {
        return Err("Type a name".into());
    }
    if name.chars().any(char::is_whitespace) {
        return Err("A branch name has no spaces".into());
    }
    if name.starts_with('-') {
        return Err("A branch name can't start with -".into());
    }
    let bad = name.contains("..")
        || name.contains("//")
        || name.contains("@{")
        || name == "@"
        || name == "HEAD"
        || name.starts_with('/')
        || name.ends_with('/')
        || name.ends_with('.')
        || name.ends_with(".lock")
        || name.split('/').any(|part| part.starts_with('.'))
        || name.chars().any(|c| c.is_control() || "~^:?*[\\".contains(c));
    if bad {
        return Err(format!("“{name}” is not a valid branch name"));
    }
    if taken(name) {
        return Err(format!("A branch named {name} already exists"));
    }
    Ok(())
}

/// Something the screen does to the repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Read,
    Checkout,
    Create,
    Rename,
    Delete,
    DeleteRemote,
    Fetch,
    Pull,
    Push,
}

impl Op {
    fn of_tag(tag: &str) -> Option<Op> {
        Some(match tag {
            "branches" | "unique" | "remote_only" => Op::Read,
            "checkout" => Op::Checkout,
            "create" => Op::Create,
            "rename" => Op::Rename,
            "delete" => Op::Delete,
            "delete_remote" => Op::DeleteRemote,
            "fetch" => Op::Fetch,
            "pull" => Op::Pull,
            "push" | "force_push" => Op::Push,
            _ => return None,
        })
    }

    fn verb(self) -> &'static str {
        match self {
            Op::Read => "Reading",
            Op::Checkout => "Checkout",
            Op::Create => "Creating the branch",
            Op::Rename => "Renaming",
            Op::Delete => "Deleting",
            Op::DeleteRemote => "Deleting the remote branch",
            Op::Fetch => "Fetch",
            Op::Pull => "Pull",
            Op::Push => "Push",
        }
    }
}

/// What Retry runs again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Retry {
    Fetch,
    Pull(String),
    Push(String),
}

/// A failure, as the banner says it.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub strong: String,
    pub text: String,
    pub retry: Option<Retry>,
}

/// The banner's words for `op` failing with `e`: short, human, and what
/// still works.
pub fn problem(op: Op, e: &Error) -> Problem {
    let verb = op.verb();
    let (strong, text): (String, String) = match e {
        Error::Offline(_) => ("Offline.".into(), format!("{verb} needs the remote; branches still work here.")),
        Error::Auth(m) => ("Not allowed.".into(), format!("The remote refused your credentials: {m}")),
        Error::TimedOut => ("Timed out.".into(), format!("{verb} took longer than 3 minutes and was stopped.")),
        Error::Diverged(_) => ("Diverged.".into(), "The branch and its upstream both have new commits: merge or rebase in the terminal.".into()),
        Error::Conflict(m) if op == Op::Checkout => ("Not checked out.".into(), format!("{m} Nothing was changed.")),
        Error::Conflict(m) => ("Conflict.".into(), m.clone()),
        Error::Rejected(m) if op == Op::Delete => ("Not deleted.".into(), m.clone()),
        Error::Rejected(m) => ("Rejected.".into(), m.clone()),
        Error::InvalidName(m) => ("Not a valid name.".into(), m.clone()),
        Error::GitMissing => ("Git is not installed.".into(), "Install the Command Line Tools, then retry.".into()),
        other => (format!("{verb} failed."), other.to_string()),
    };
    Problem { strong, text, retry: None }
}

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

    fn status<'a>(ctx: &'a Ctx) -> Option<&'a Status> {
        ctx.git.status.as_deref()
    }

    fn detached(ctx: &Ctx) -> Option<String> {
        match Self::status(ctx).map(|s| &s.head) {
            Some(Head::Detached { sha }) => Some(short_sha(sha).to_string()),
            _ => None,
        }
    }

    fn has_remote(&self, ctx: &Ctx) -> bool {
        self.data.as_ref().map_or(ctx.git.has_remote, |d| !d.remotes.is_empty() || ctx.git.has_remote)
    }

    fn items(&self, ctx: &Ctx) -> Vec<Item> {
        self.data.as_ref().map_or_else(Vec::new, |d| items(d, ctx.filter, Self::detached(ctx).is_some()))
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

    fn row(&self, item: Item, d: &Data, ctx: &Ctx) -> RowView {
        let now = epoch(ctx.now);
        let line = match item {
            Item::Detached => Line::Note(vec![Span::plain("detached at ").tone(Tone::Amber), Span::mono(&Self::detached(ctx).unwrap_or_default()).tone(Tone::Amber)]),
            Item::LocalLabel => {
                let n = self.items(ctx).iter().filter(|i| matches!(i, Item::Local(_))).count();
                Line::Label { text: "Local".into(), count: n, note: String::new() }
            }
            Item::Gap => Line::Gap(GAP_H),
            Item::RemoteLabel(ri) => {
                let r = &d.remotes[ri];
                let n = self.items(ctx).iter().filter(|i| matches!(i, Item::Remote(x, _) if *x == ri)).count();
                let at = r.location.as_ref().map(|l| l.display()).or_else(|| r.url.clone()).unwrap_or_default();
                let note = if at.is_empty() { r.name.clone() } else { format!("{} · {at}", r.name) };
                Line::Label { text: "Remote".into(), count: n, note }
            }
            Item::Local(i) => {
                let b = &d.local[i];
                Line::Branch(local_row(b, now, ctx.narrow, self.pr(&b.name, ctx)))
            }
            Item::Remote(ri, i) => {
                let r = &d.remotes[ri].branches[i];
                Line::Branch(remote_row(r, now, ctx.narrow, self.pr(&r.branch, ctx)))
            }
        };
        RowView::Branch(line)
    }

    fn height(item: Item) -> f32 {
        match item {
            Item::Gap => GAP_H,
            Item::Local(_) | Item::Remote(..) => crate::ui::git::branchrow::ROW_H,
            _ => crate::ui::git::branchrow::LABEL_H,
        }
    }

    fn window(&self, d: &Data, all: &[Item], ctx: &Ctx, v: &ScreenView) -> RowWindow {
        let heights: Vec<f32> = all.iter().map(|&i| Self::height(i)).collect();
        let stops: Vec<bool> = all.iter().map(|i| matches!(i, Item::Local(_) | Item::Remote(..))).collect();
        let room = (ctx.room - super::above_list(v)).max(0.0);
        let tops = super::tops(&heights);
        let (lo, hi) = (ctx.top - room, ctx.top + 2.0 * room);
        let first = tops.partition_point(|&t| t < lo).saturating_sub(1);
        let end = tops.partition_point(|&t| t <= hi).max(first).min(all.len());
        let rows = all[first..end].iter().map(|&i| self.row(i, d, ctx)).collect();
        RowWindow { heights, stops, first, rows }
    }

    fn tools(&self, ctx: &Ctx) -> Vec<ActionView> {
        let running = ctx.git.running(REMOTE);
        let fetch = fetch_state(self.has_remote(ctx), running);
        let unborn = Self::status(ctx).is_some_and(|s| s.head.sha().is_none());
        vec![
            button(if running == Some("fetch") { "Fetching…" } else { "Fetch" }, ButtonKind::Ghost, Some(Icon::Fetch), "f", fetch.is_err(), ACT_FETCH),
            button("New branch", ButtonKind::Primary, Some(Icon::Plus), "n", unborn || self.naming(), ACT_NEW),
        ]
    }

    /// The line over the bar: an error or what a field does, why an action
    /// is off, what runs, else the legend.
    fn line(&self, ctx: &Ctx) -> Vec<LineItem> {
        let d = self.data.as_ref();
        if let Some(f) = &self.field {
            let taken = |n: &str| d.is_some_and(|d| d.local.iter().any(|b| b.name == n));
            let typed = f.input.text.trim();
            let check = match &f.kind {
                FieldKind::Rename { old } if typed == old => Ok(()),
                _ => check_name(typed, taken),
            };
            let error = f.error.clone().or_else(|| check.err().filter(|_| !typed.is_empty()));
            if let Some(e) = error {
                return vec![LineItem::Icon(Icon::Warning, Tone::Danger), LineItem::Text(Span::plain(&e).tone(Tone::Danger))];
            }
            return match &f.kind {
                FieldKind::New { from, .. } => vec![
                    LineItem::Text(Span::plain("New branch from").tone(Tone::Dim)),
                    LineItem::Text(Span::mono(from).tone(Tone::Text2)),
                    LineItem::Text(Span::plain("· checked out once made").tone(Tone::Dim)),
                ],
                FieldKind::Rename { old } => vec![LineItem::Text(Span::plain("Rename").tone(Tone::Dim)), LineItem::Text(Span::mono(old).tone(Tone::Text2))],
            };
        }
        if let Some(n) = &self.note {
            return vec![LineItem::Icon(Icon::Lock, Tone::Dim), LineItem::Text(Span::plain(n).tone(Tone::Text2))];
        }
        let running = match ctx.git.running(REMOTE) {
            Some("fetch") => Some((Icon::Fetch, "Fetching…")),
            Some("push" | "force_push") => Some((Icon::Push, "Pushing…")),
            Some("pull") => Some((Icon::Pull, "Pulling…")),
            Some("delete_remote") => Some((Icon::Branch, "Deleting the remote branch…")),
            _ => None,
        };
        if let Some((icon, t)) = running {
            return vec![LineItem::Icon(icon, Tone::Dim), LineItem::Text(Span::plain(t).tone(Tone::Text2))];
        }
        legend(d.and_then(|d| d.base.as_deref()))
    }

    fn bar(&self, ctx: &Ctx) -> Option<BarView> {
        let line = self.line(ctx);
        if let Some(f) = &self.field {
            let (label, busy) = match f.kind {
                FieldKind::New { .. } => ("Create", self.inflight.contains("create")),
                FieldKind::Rename { .. } => ("Rename", self.inflight.contains("rename")),
            };
            let typed = f.input.text.trim();
            let taken = |n: &str| self.data.as_ref().is_some_and(|d| d.local.iter().any(|b| b.name == n));
            let ok = match &f.kind {
                FieldKind::Rename { old } => typed != old && check_name(typed, taken).is_ok(),
                FieldKind::New { .. } => check_name(typed, taken).is_ok(),
            };
            let label = if busy { format!("{}…", if label == "Create" { "Creating" } else { "Renaming" }) } else { label.to_string() };
            let buttons = vec![button(&label, ButtonKind::Primary, None, "↩", !ok || busy, ACT_SUBMIT), button("Cancel", ButtonKind::Ghost, None, "Esc", false, ACT_CANCEL)];
            let placeholder = match f.kind {
                FieldKind::New { .. } => "new-branch-name",
                FieldKind::Rename { .. } => "new name",
            };
            return Some(BarView { line, kind: BarKind::Field { icon: Icon::Branch, input: f.input.view(f.editing, placeholder), action: ACT_FIELD, buttons } });
        }
        let t = self.target(None, ctx)?;
        let a = self.actions(&t, ctx)?;
        let running = ctx.git.running(REMOTE);
        let checkout = if self.inflight.contains("checkout") { "Checking out…" } else { "Checkout" };
        let pull = if running == Some("pull") { "Pulling…" } else { "Pull" };
        let push = if matches!(running, Some("push" | "force_push")) { "Pushing…" } else { "Push" };
        let buttons = vec![
            button(checkout, ButtonKind::Default, None, "↩", a.checkout.is_err() || self.inflight.contains("checkout"), ACT_CHECKOUT),
            button("Rename", ButtonKind::Ghost, None, "r", a.rename.is_err(), ACT_RENAME),
            button(pull, ButtonKind::Ghost, None, "⇧P", a.pull.is_err(), ACT_PULL),
            button(push, ButtonKind::Ghost, None, "p", a.push.is_err(), ACT_PUSH),
            button("Delete", ButtonKind::Danger, None, "⌫", a.delete.is_err(), ACT_DELETE),
        ];
        let mut buttons = buttons;
        if let Target::Local(b) = &t
            && self.pr(&b.name, ctx).is_none()
            && self.can_new_pr(&b.name, ctx)
        {
            buttons.insert(1, button("New pull request", ButtonKind::Ghost, None, "v", false, ACT_NEW_PR));
        }
        Some(BarView { line, kind: BarKind::Item { icon: Icon::Branch, name: t.name(), buttons } })
    }

    fn banner(&self) -> Option<BannerView> {
        if let Some(p) = &self.problem {
            let retry = p.retry.as_ref().map(|_| ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: None, disabled: false });
            return Some(BannerView { strong: p.strong.clone(), text: p.text.clone(), action: retry });
        }
        self.error.as_ref().map(|e| BannerView {
            strong: "Could not read the branches.".into(),
            text: format!("{e} Showing what was read before."),
            action: Some(ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: None, disabled: false }),
        })
    }

    fn footer(&self) -> Vec<Hint> {
        if self.field.as_ref().is_some_and(|f| f.editing) {
            let word = match self.field.as_ref().map(|f| &f.kind) {
                Some(FieldKind::Rename { .. }) => "rename",
                _ => "create",
            };
            return vec![Hint::new(&["↩"], word), Hint::new(&["Esc"], "cancel")];
        }
        vec![
            Hint::new(&["j", "k"], "move"),
            Hint::new(&["↩"], "checkout"),
            Hint::new(&["n"], "new"),
            Hint::new(&["⌫"], "delete"),
            Hint::new(&["f"], "fetch"),
            Hint::new(&["/"], "filter"),
            Hint::new(&["?"], "shortcuts"),
        ]
    }

    fn list_view(&self, ctx: &Ctx) -> ScreenView {
        let repo = ctx.repo;
        let waiting = || screen::loading("Reading branches…", Icon::Branch);
        let body = match (&self.data, &self.error) {
            _ if repo.dir.is_none() => waiting(),
            _ if repo.root.is_none() => screen::not_a_repo(&repo.shown_dir()),
            (None, Some(Error::GitMissing)) => screen::git_missing(),
            (None, Some(Error::NotARepository)) => screen::not_a_repo(&repo.shown_dir()),
            (None, Some(e)) => screen::read_failed(&e.to_string()),
            (None, None) => waiting(),
            (Some(d), _) => return self.data_view(d, ctx),
        };
        ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() }
    }

    fn data_view(&self, d: &Data, ctx: &Ctx) -> ScreenView {
        let none = d.local.is_empty() && d.remotes.iter().all(|r| r.branches.is_empty());
        if none && Self::detached(ctx).is_none() {
            let name = match Self::status(ctx).map(|s| &s.head) {
                Some(Head::Branch { name, .. }) => name.clone(),
                _ => "main".into(),
            };
            let text = vec![Span::mono(&name), Span::plain(" has no commits yet. Commit once in the Overview and it shows here; then branch from it.")];
            let body = screen::empty(Icon::Branch, Tone::Text2, "No branches yet", text, Vec::new());
            return ScreenView { banner: self.banner(), body, footer: screen::section_hints(), ..ScreenView::default() };
        }
        let mut v = ScreenView { filter: Some("Filter branches".into()), tools: self.tools(ctx), banner: self.banner(), footer: self.footer(), ..ScreenView::default() };
        let all = items(d, ctx.filter, Self::detached(ctx).is_some());
        if branch_rows(&all) == 0 && !ctx.filter.trim().is_empty() {
            let text = vec![Span::plain("No branch name holds "), Span::mono(ctx.filter.trim()), Span::plain(". Change the filter, or Esc in it and ⌘⌫ to clear it.")];
            v.body = screen::empty(Icon::Search, Tone::Text2, "No branches match", text, Vec::new());
            v.bar = self.field.as_ref().and_then(|_| self.bar(ctx));
            return v;
        }
        v.bar = self.bar(ctx);
        v.body = Body::Window(self.window(d, &all, ctx, &v));
        v.stale = self.kept;
        v
    }

    /// Run `job`, which changes the repository; a failure before shows no
    /// more.
    fn run(&mut self, job: Job, ctx: &Ctx) -> Reply {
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
    fn naming(&self) -> bool {
        self.inflight.contains("create") || self.inflight.contains("rename")
    }

    fn fetch(&mut self, ctx: &Ctx) -> Reply {
        match fetch_state(self.has_remote(ctx), ctx.git.running(REMOTE)) {
            Ok(()) => self.run(Job::on_repo(REMOTE, "fetch", |r| r.fetch()), ctx),
            Err(why) => self.off(why),
        }
    }

    /// Say why an action is off.
    fn off(&mut self, why: String) -> Reply {
        self.note = Some(why);
        Reply::Handled
    }

    fn checkout(&mut self, t: Option<Target>, ctx: &Ctx) -> Reply {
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

    fn pull(&mut self, t: Option<Target>, ctx: &Ctx) -> Reply {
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

    fn push(&mut self, t: Option<Target>, ctx: &Ctx) -> Reply {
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
    fn ask_force(&mut self, branch: String, refused: bool, ctx: &Ctx) -> Reply {
        self.asked = Some(Asked::Reading { branch: branch.clone(), refused });
        ctx.run(Job::on_repo(READ, "remote_only", force_read(branch)));
        Reply::Handled
    }

    fn delete(&mut self, t: Option<Target>, ctx: &Ctx) -> Reply {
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
    fn neighbour(&self, id: &str, ctx: &Ctx) -> Option<String> {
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

    fn new_branch(&mut self, ctx: &Ctx) -> Reply {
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

    fn rename(&mut self, t: Option<Target>, ctx: &Ctx) -> Reply {
        let Some(t) = t else { return Reply::Handled };
        let Some(a) = self.actions(&t, ctx) else { return Reply::Handled };
        match (a.rename, t) {
            (Err(why), _) => self.off(why),
            (Ok(()), Target::Local(b)) => self.open_field(FieldKind::Rename { old: b.name }),
            _ => Reply::Handled,
        }
    }

    /// Make or rename the branch the field names.
    fn submit(&mut self, ctx: &Ctx) -> Reply {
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
    fn field_key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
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

    fn retry(&mut self, ctx: &Ctx) -> Reply {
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
pub(crate) mod tests {
    use super::*;
    use crate::gitpanel::screen::Repo;
    use crate::gitpanel::shared::Loaded;
    use crate::gitpanel::worker::{self, Stamp, To};
    use crate::gitpanel::{Control, Outcome, Panel, Section};
    use crate::ui::git::bar::BarKind;
    use nyx_git::{Remote, RemoteUrl, Upstream};
    use std::path::{Path, PathBuf};

    const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };
    const CMD: Mods = Mods { cmd: true, shift: false, alt: false, ctrl: false };
    const ALT_CMD: Mods = Mods { cmd: true, shift: false, alt: true, ctrl: false };
    /// Ages are from the panel's clock.
    fn now() -> i64 {
        epoch(std::time::SystemTime::now())
    }
    const HOUR: i64 = 3_600;
    const DAY: i64 = 86_400;
    const IME: &str = "feature/ime-composition-overlay-respects-cursor-shape-and-wide-glyphs-in-cjk-locales";

    fn ch(c: &str) -> Key {
        Key::Char(c.into())
    }

    fn up(name: &str, ahead: u32, behind: u32) -> Option<Upstream> {
        Some(Upstream { name: name.into(), ahead, behind, gone: false })
    }

    fn local(name: &str, current: bool, upstream: Option<Upstream>, ago: i64, subject: &str) -> Branch {
        // As git says it: an upstream named origin/… is on origin.
        let on = upstream.as_ref().and_then(|u| u.name.strip_prefix("origin/")).map(str::to_string);
        let upstream_remote = on.as_ref().map(|_| "origin".to_string());
        Branch { name: name.into(), sha: format!("{:040}", 1), current, upstream, upstream_remote, upstream_branch: on, subject: subject.into(), time: now() - ago, merged: false, stale: false }
    }

    #[test]
    fn the_lease_names_the_remote_branch_pushed_to() {
        let mut t = target("feat/x", true);
        t.remote = "upstream".into();
        t.branch = "feat/x-remote".into();
        let d = force_dialog("feat/x", &t, &[], false);
        assert_eq!(d.radios, [("With lease".to_string(), Some("Stops if upstream/feat/x-remote changed since your last fetch.".to_string())), ("Force".to_string(), None)]);
        t.tracking = None;
        let d = force_dialog("feat/x", &t, &[], false);
        assert_eq!(d.radios[0].1.as_deref(), Some("Stops if upstream/feat/x-remote exists: you have not fetched it."));
        assert!(d.radios.iter().all(|(label, note)| !label.contains("origin") && !note.as_deref().unwrap_or("").contains("origin")));
        // Whoever asks says which remote branch it is about.
        let d = screen::confirm_force_push("t", "main", Vec::new(), "Stops if fork/main changed since your last fetch.");
        assert_eq!(d.radios[0].1.as_deref(), Some("Stops if fork/main changed since your last fetch."));
    }

    /// Where a push of `branch` writes in a repository of its own with
    /// `origin` as its remote, which has the branch as of the last fetch
    /// when `fetched`.
    pub(crate) fn target(branch: &str, fetched: bool) -> PushTarget {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("nyx-target-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "--quiet"]);
        quiet(&dir);
        git(&dir, &["remote", "add", "origin", "/nonexistent/origin.git"]);
        if fetched {
            commit(&dir, "a.txt", "a\n", "First");
            git(&dir, &["update-ref", &format!("refs/remotes/origin/{branch}"), "HEAD"]);
        }
        let t = nyx_git::Repo::open(&dir).unwrap().push_target(branch).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        t
    }

    /// The answer of the counting job for `name`.
    fn unique(name: &str, local_only: u32, with_upstream: u32) -> worker::Payload {
        Box::new((name.to_string(), Ok::<_, Error>(UniqueCommits { local_only, with_upstream })))
    }

    /// The answer of the force push read for `branch`.
    fn force_answer(branch: &str, lost: Vec<Commit>) -> worker::Payload {
        let a: ForceAnswer = (branch.to_string(), Ok((target(branch, true), lost)));
        Box::new(a)
    }

    fn remote(branch: &str, ago: i64, subject: &str) -> RemoteBranch {
        RemoteBranch { remote: "origin".into(), branch: branch.into(), sha: format!("{:040}", 2), subject: subject.into(), time: now() - ago }
    }

    /// The mockup's branches, in the order nyx-git gives them.
    fn data() -> Data {
        let o = |b: &str| format!("origin/{b}");
        Data {
            local: vec![
                local("feat/history-palette", true, up(&o("feat/history-palette"), 2, 1), 2 * HOUR, "Rank history entries by directory before recency"),
                local("main", false, up("origin/main", 0, 0), DAY, "Release 0.14.2"),
                local("perf/glyph-atlas-batching", false, up(&o("perf/glyph-atlas-batching"), 1, 8), 2 * DAY, "Upload atlas pages in one queue submit"),
                local("fix/csv-columns", false, up(&o("fix/csv-columns"), 0, 0), DAY, "Pin CSV columns on reflow"),
                local(IME, false, up(&o(IME), 0, 5), 7 * DAY, "Track composition range per wide glyph"),
                Branch { merged: true, ..local("fix/scrollback-clamp", false, up(&o("fix/scrollback-clamp"), 0, 3), 2 * DAY, "Clamp scrollback to 100k lines by default") },
                Branch { stale: true, ..local("spike/metal-direct", false, None, 120 * DAY, "WIP: draw glyphs with Metal directly") },
            ],
            remotes: vec![Remote {
                name: "origin".into(),
                url: Some("git@github.com:nyx-term/nyx.git".into()),
                location: Some(RemoteUrl { host: "github.com".into(), owner: "nyx-term".into(), repo: "nyx".into() }),
                branches: vec![
                    remote("main", DAY, "Release 0.14.2"),
                    remote("feat/history-palette", 3 * HOUR, "Add ⌃R binding and palette view"),
                    remote("fix/csv-columns", DAY, "Pin CSV columns on reflow"),
                    remote("perf/pty-ring-buffer", 3 * HOUR, "Move PTY reads off the main thread"),
                    remote("feat/sixel-graphics", 4 * DAY, "Decode sixel bands into an RGBA atlas page"),
                ],
            }],
            base: Some("main".into()),
        }
    }

    fn on(name: &str) -> Head {
        Head::Branch { name: name.into(), sha: Some("c41d0aa0123456789".into()) }
    }

    fn status(head: Head) -> Status {
        Status { head, upstream: None, base: Some("main".into()), last_fetch: None, operation: None, staged: Vec::new(), unstaged: Vec::new(), untracked: Vec::new() }
    }

    fn deliver(p: &mut Panel, lane: &'static str, tag: &'static str, result: Result<worker::Payload, Error>) {
        p.deliver(Done { to: To::Screen(Section::Branches), lane, tag, coalesce: false, changes: false, stamp: Stamp { generation: 0, seq: 0 }, result });
    }

    /// An open, focused panel on the Branches of a repository at a path
    /// that is not read, with `d` as its branches.
    fn panel_with(d: Data, head: Head, width: f32) -> Panel {
        let mut p = Panel::default();
        p.set_window(width, 900.0);
        let root = PathBuf::from("/nonexistent/nyx-branches-test");
        p.env.repo = Repo { dir: Some(root.clone()), root: Some(root.clone()), branch: None };
        p.hub.set_place(Some(root));
        p.open = true;
        p.focused = true;
        p.env.git.loaded(Ok(Loaded { status: status(head), has_remote: !d.remotes.is_empty() }));
        p.go(Section::Branches);
        deliver(&mut p, LIST, "branches", Ok(Box::new(d)));
        clear(&p);
        p
    }

    fn panel() -> Panel {
        panel_with(data(), on("feat/history-palette"), 1440.0)
    }

    fn view(p: &Panel) -> ScreenView {
        p.view(1.0).screen
    }

    fn lines(p: &Panel) -> Vec<Line> {
        match view(p).body {
            Body::Window(w) => w.rows.into_iter().map(|r| if let RowView::Branch(l) = r { l } else { panic!("{r:?}") }).collect(),
            other => panic!("{other:?}"),
        }
    }

    fn row_named(p: &Panel, name: &str) -> BranchRow {
        lines(p).into_iter().find_map(|l| if let Line::Branch(b) = l { (b.name == name).then_some(b) } else { None }).unwrap_or_else(|| panic!("{name}"))
    }

    fn waiting(p: &Panel) -> Vec<(&'static str, &'static str)> {
        p.manual.waiting()
    }

    fn clear(p: &Panel) {
        p.manual.tasks.lock().unwrap().clear();
    }

    fn with_ctx<R>(p: &Panel, f: impl FnOnce(&dyn Screen, &Ctx) -> R) -> R {
        let i = Section::Branches.index();
        let frame = p.stacks[i].top();
        let c = crate::gitpanel::ctx(&p.env, &p.filters[i].text, p.narrow(), &frame.list, p.body_size());
        f(p.screens[i].as_ref(), &c)
    }

    fn select(p: &mut Panel, id: &str) {
        let row = with_ctx(p, |s, c| s.row_of(&Page::List, id, c)).unwrap_or_else(|| panic!("{id}"));
        p.on_list(1, |l, h, v| l.select(row, h, v));
    }

    fn selected_id(p: &Panel) -> Option<String> {
        let row = p.stacks[Section::Branches.index()].top().list.selected?;
        with_ctx(p, |s, c| s.row_id(&Page::List, row, c))
    }

    fn bar_buttons(p: &Panel) -> Vec<(String, bool)> {
        match view(p).bar.expect("the bar").kind {
            BarKind::Item { buttons, .. } | BarKind::Field { buttons, .. } => buttons.into_iter().map(|b| (b.button.label, b.button.disabled)).collect(),
        }
    }

    fn line_text(p: &Panel) -> String {
        view(p)
            .bar
            .expect("the bar")
            .line
            .into_iter()
            .filter_map(|i| match i {
                LineItem::Text(s) => Some(s.text),
                LineItem::Chip(c) => Some(c.text),
                LineItem::Icon(..) => None,
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn ages_are_short() {
        let t = |s: i64| short_secs(s as u64);
        assert_eq!([t(5), t(5 * 60), t(2 * HOUR), t(DAY), t(7 * DAY), t(120 * DAY), t(800 * DAY)], ["now", "5m", "2h", "1d", "1w", "4mo", "2y"]);
    }

    /// The rows of the mockup: sections with counts, the columns of each
    /// branch, chips with their own icons, and the remote's line.
    #[test]
    fn the_rows_of_the_mockup() {
        let p = panel();
        let all = lines(&p);
        assert_eq!(all[0], Line::Label { text: "Local".into(), count: 7, note: String::new() });
        assert_eq!(all[9], Line::Label { text: "Remote".into(), count: 5, note: "origin · github.com/nyx-term/nyx".into() });
        assert_eq!(all[8], Line::Gap(GAP_H));
        let cur = row_named(&p, "feat/history-palette");
        assert_eq!((cur.bold, cur.name_tone, cur.sync.clone(), cur.age.as_str()), (true, Tone::Mint, SyncCell::Counts(2, 1), "2h"));
        assert_eq!(cur.chip.as_ref().map(|c| (c.text.as_str(), c.style)), Some(("current", ChipStyle::Pill)));
        assert_eq!(cur.subject.as_deref(), Some("Rank history entries by directory before recency"));
        assert_eq!(cur.pr, None, "the pull request slot waits for its data");
        let merged = row_named(&p, "fix/scrollback-clamp");
        assert_eq!((merged.icon, merged.name_tone, merged.chip.as_ref().map(|c| (c.text.as_str(), c.style, c.icon))), (Icon::Merge, Tone::Dim, Some(("merged", ChipStyle::Pill, Some(Icon::Merge)))));
        let stale = row_named(&p, "spike/metal-direct");
        assert_eq!((stale.icon, stale.subject_tone, stale.age.as_str()), (Icon::Clock, Tone::Dim, "4mo"));
        assert_eq!(stale.chip.map(|c| (c.text, c.style)), Some(("stale".into(), ChipStyle::Pill)), "a word in a pill, not colour alone");
        assert_eq!(stale.sync, SyncCell::Text("—".into(), Tone::Dim));
        // The long name whole in the row: drawing cuts it to the column.
        assert_eq!(row_named(&p, IME).age, "1w");
        let r = row_named(&p, "origin/feat/sixel-graphics");
        assert_eq!((r.sync, r.chip), (SyncCell::Text("—".into(), Tone::Dim), None));
        // The heights of the sections.
        let Body::Window(w) = view(&p).body else { unreachable!() };
        assert_eq!(w.heights.len(), 1 + 7 + 1 + 1 + 5);
        assert_eq!(w.stops.iter().filter(|s| **s).count(), 12, "only branches take the selection");
        assert_eq!(view(&p).filter.as_deref(), Some("Filter branches"));
        let tools: Vec<String> = view(&p).tools.into_iter().map(|t| t.button.label).collect();
        assert_eq!(tools, ["Fetch", "New branch"]);
        assert!(line_text(&p).contains("in main, safe to delete"), "the legend");
    }

    /// A branch's pull request number is a link to its page, and `v` on the
    /// row goes there too.
    #[test]
    fn a_rows_pull_request_opens_its_page() {
        use crate::gitpanel::list::Page as P;
        use crate::ui::Hit;
        use nyx_git::github::{BranchPr, PrState};
        let mut p = panel();
        let pr = BranchPr { number: 418, state: PrState::Open, branch: "feat/history-palette".into(), from_fork: false, updated_at: 0, url: String::new() };
        p.env.github.branch_prs = vec![pr];
        assert_eq!(row_named(&p, "feat/history-palette").pr_action, Some(ACT_OPEN_PR));
        assert_eq!(row_named(&p, "main").pr_action, None, "no pull request, no link");
        let row = |p: &Panel, name: &str| match view(p).body {
            Body::Window(w) => w.first + w.rows.iter().position(|r| matches!(r, RowView::Branch(Line::Branch(b)) if b.name == name)).unwrap(),
            other => panic!("{other:?}"),
        };
        let i = row(&p, "origin/feat/history-palette");
        assert_eq!(p.press(Hit::GitRowAction(i, ACT_OPEN_PR), std::time::Instant::now()), Outcome::Handled);
        assert_eq!((p.section, p.stacks[Section::PullRequests.index()].top().page.clone()), (Section::PullRequests, P::Detail("418".into())));
        // `v` on the row.
        let mut p = panel();
        p.env.github.branch_prs = p.env.github.branch_prs.iter().cloned().chain([BranchPr { number: 7, state: PrState::Draft, branch: "feat/history-palette".into(), from_fork: false, updated_at: 0, url: String::new() }]).collect();
        select(&mut p, &local_id("feat/history-palette"));
        p.key(&ch("v"), NONE);
        assert_eq!((p.section, p.stacks[Section::PullRequests.index()].top().page.clone()), (Section::PullRequests, P::Detail("7".into())));
        // On a branch without one, nothing.
        let mut p = panel();
        select(&mut p, &local_id("main"));
        p.key(&ch("v"), NONE);
        assert_eq!(p.section, Section::Branches);
    }

    /// Below 1180 points of window the subject column goes; the pull
    /// request slot shows GitHub's pull request of the branch, with its
    /// checks when the store has them.
    #[test]
    fn narrow_rows_and_the_pull_request_slot() {
        use nyx_git::github::{BranchPr, CheckState, PrState};
        let mut p = panel_with(data(), on("feat/history-palette"), 1100.0);
        assert_eq!(row_named(&p, "main").subject, None);
        let pr = BranchPr { number: 418, state: PrState::Open, branch: "feat/history-palette".into(), from_fork: false, updated_at: 0, url: String::new() };
        p.env.github.branch_prs = vec![pr];
        assert_eq!(row_named(&p, "feat/history-palette").pr, Some((418, PrMark::Open)));
        let mut attention: Vec<nyx_git::github::Attention> = crate::gitpanel::github::tests::parsed("watch.json", |gh| gh.watch().unwrap()).attention;
        attention.retain(|a| a.pr.number == 418);
        assert_eq!(attention[0].pr.checks.state, Some(CheckState::Failed));
        p.env.github.attention = Some(attention);
        assert_eq!(row_named(&p, "feat/history-palette").pr, Some((418, PrMark::Failing)));
        assert_eq!(row_named(&p, "origin/feat/history-palette").pr, Some((418, PrMark::Failing)));
        assert_eq!(row_named(&p, "main").pr, None);
        assert_eq!(PrMark::Merged.icon(), (Icon::Merge, Tone::Purple));
        assert_eq!(PrMark::with_checks(PrState::Merged, Some(CheckState::Failed)), PrMark::Merged);
        assert_eq!(PrMark::with_checks(PrState::Open, Some(CheckState::Pending)), PrMark::Pending);
        assert_eq!(PrMark::with_checks(PrState::Open, Some(CheckState::Passed)), PrMark::Passing);
    }

    #[test]
    fn disabled_reasons() {
        let d = data();
        let st = status(on("feat/history-palette"));
        let t = |name: &str| Target::Local(d.local.iter().find(|b| b.name == name).unwrap().clone());
        let a = actions(&t("feat/history-palette"), &d, Some(&st), true, None);
        assert!(a.checkout.unwrap_err().contains("Already checked out"));
        assert!(a.delete.unwrap_err().contains("can't be deleted"));
        assert!(a.rename.is_ok() && a.pull.is_ok() && a.push.is_ok());
        let a = actions(&t("spike/metal-direct"), &d, Some(&st), true, None);
        assert!(a.pull.unwrap_err().contains("No upstream"), "no upstream: Pull is off");
        assert!(a.push.is_ok(), "Push sets the upstream");
        assert!(a.checkout.is_ok() && a.delete.is_ok());
        let a = actions(&t("main"), &d, Some(&st), false, None);
        assert!(a.push.unwrap_err().contains("no remote") && a.pull.is_err());
        let a = actions(&t("main"), &d, Some(&st), true, Some("fetch"));
        assert!(a.push.unwrap_err().contains("Wait for the fetch"));
        let gone = Branch { upstream: Some(Upstream { gone: true, ..up("origin/x", 0, 0).unwrap() }), ..t("main").into_local() };
        assert!(actions(&Target::Local(gone), &d, Some(&st), true, None).pull.unwrap_err().contains("gone"));
        // A remote branch: checkout makes a tracking branch, delete deletes
        // it on the remote; the rest is for local branches.
        let r = Target::Remote(remote("perf/pty-ring-buffer", 0, ""));
        let a = actions(&r, &d, Some(&st), true, None);
        assert!(a.checkout.is_ok() && a.delete.is_ok());
        assert!(a.rename.is_err() && a.pull.is_err() && a.push.is_err());
        let a = actions(&Target::Remote(remote("main", 0, "")), &d, Some(&st), true, None);
        assert!(a.checkout.is_ok(), "main tracks it: its checkout is main's");
        let a = actions(&Target::Remote(remote("feat/history-palette", 0, "")), &d, Some(&st), true, None);
        assert!(a.checkout.unwrap_err().contains("Already checked out"));
        assert!(fetch_state(false, None).unwrap_err().contains("no remote"));
        assert!(fetch_state(true, Some("push")).is_err() && fetch_state(true, None).is_ok());
        // Names before git sees them.
        let taken = |n: &str| n == "main";
        assert!(check_name("feat/x", taken).is_ok());
        for bad in ["", "a b", "-x", "a..b", "x/", "x.lock", "a:b", ".x", "a/.b", "HEAD", "x~1"] {
            assert!(check_name(bad, taken).is_err(), "{bad:?}");
        }
        assert!(check_name("main", taken).unwrap_err().contains("already exists"));
    }

    impl Target {
        fn into_local(self) -> Branch {
            match self {
                Target::Local(b) => b,
                Target::Remote(_) => panic!("a remote branch"),
            }
        }
    }

    /// The Delete dialog's words come from the commits only the branch has.
    #[test]
    fn dialog_text_from_unique_commits() {
        let d = data();
        let perf = d.local[2].clone();
        let u = |local_only, with_upstream| UniqueCommits { local_only, with_upstream };
        assert_eq!(delete_text(&perf, u(1, 1), Some("main")), "1 commit on this branch is not on any other branch. Deleting it loses that commit.");
        assert_eq!(delete_text(&perf, u(3, 3), Some("main")), "3 commits on this branch are not on any other branch. Deleting it loses those commits.");
        let merged = d.local[5].clone();
        assert_eq!(delete_text(&merged, u(0, 0), Some("main")), "It is merged into main: deleting it loses no commit.");
        assert_eq!(
            delete_text(&d.local[3], u(0, 2), Some("main")),
            "Every commit on it is on another branch or tag: deleting it loses none. Deleting origin/fix/csv-columns as well loses 2 commits."
        );
        let c = Commit {
            sha: "c41d0aa0".into(),
            short_sha: "c41d0aa".into(),
            parents: Vec::new(),
            subject: "Fix".into(),
            body: String::new(),
            author_name: "Zoë Ångström".into(),
            author_email: String::new(),
            author_time: 0,
            refs: Vec::new(),
        };
        let t = target("feat/x", true);
        let words = |lost: &[Commit], refused: bool, t: &PushTarget| force_text(t, lost, refused).into_iter().map(|s| s.text).collect::<String>();
        assert_eq!(words(std::slice::from_ref(&c), false, &t), "origin/feat/x has 1 commit you don’t have: c41d0aa by Zoë Ångström. A force push removes it from origin.");
        let many = words(&vec![c; 5], false, &t);
        assert!(many.starts_with("origin/feat/x has 5 commits") && many.contains("and 2 more"));
        assert_eq!(words(&[], false, &t), "origin/feat/x has no commits you don’t have, as of your last fetch. A force push replaces it with yours.");
        assert!(words(&[], true, &t).contains("has commits you have not fetched"), "refused with nothing known: never 'nothing lost'");
        let never = target("feat/x", false);
        assert!(words(&[], false, &never).starts_with("origin had no branch feat/x"));
        assert!(words(&[], true, &never).starts_with("origin has a branch feat/x you have not fetched"));
        // A local upstream is no branch on a remote: never offered, never
        // said to lose anything.
        let tracks_main = Branch { upstream_remote: None, upstream_branch: None, ..local("feat", false, up("main", 2, 0), 0, "") };
        assert_eq!(remote_upstream(&tracks_main), None);
        assert_eq!(delete_text(&tracks_main, u(2, 5), Some("main")), "2 commits on this branch are not on any other branch. Deleting it loses those commits.");
        // A remote's branch of another name, by its own name.
        let other = Branch { upstream_branch: Some("theirs".into()), ..local("mine", false, up("origin/theirs", 0, 0), 0, "") };
        assert_eq!(remote_upstream(&other), Some(("origin".into(), "theirs".into())));
        assert_eq!(wait_for("delete_remote"), "Wait for the remote branch to be deleted");
        assert_eq!(wait_for("force_push"), "Wait for the force push to finish");
    }

    /// The dialogs ask first: plain Return never deletes or force pushes,
    /// the box shows only with an upstream, the action runs with its keys.
    #[test]
    fn plain_return_never_deletes_or_force_pushes() {
        let mut p = panel();
        select(&mut p, &local_id("perf/glyph-atlas-batching"));
        p.key(&Key::Backspace, NONE);
        assert_eq!(waiting(&p), [("read", "unique")]);
        clear(&p);
        deliver(&mut p, READ, "unique", Ok(unique("perf/glyph-atlas-batching", 1, 1)));
        let d = p.view(1.0).dialog.expect("the delete dialog");
        assert_eq!(d.text.iter().map(|s| s.text.as_str()).collect::<String>(), "1 commit on this branch is not on any other branch. Deleting it loses that commit.");
        assert_eq!(d.check, Some(("Also delete origin/perf/glyph-atlas-batching".into(), false)));
        assert_eq!(d.focus, Control::Cancel, "Cancel has the focus");
        p.key(&Key::Tab, NONE);
        assert_eq!(p.key(&Key::Enter, NONE), Outcome::Handled);
        assert!(p.view(1.0).dialog.is_some() && waiting(&p).is_empty(), "Return on Delete does nothing");
        p.key(&Key::Backspace, CMD);
        assert_eq!(waiting(&p), [("index", "delete")]);
        // No upstream, no box.
        let mut p = panel();
        select(&mut p, &local_id("spike/metal-direct"));
        p.key(&Key::Backspace, NONE);
        deliver(&mut p, READ, "unique", Ok(unique("spike/metal-direct", 4, 4)));
        assert_eq!(p.view(1.0).dialog.unwrap().check, None);
        p.key(&Key::Enter, NONE);
        assert!(p.view(1.0).dialog.is_none(), "Return cancels");
        // ⌥⌘P: what the force push removes, then the dialog.
        let mut p = panel();
        clear(&p);
        p.key(&ch("p"), ALT_CMD);
        assert_eq!(waiting(&p), [("read", "remote_only")]);
        clear(&p);
        deliver(&mut p, READ, "remote_only", Ok(force_answer("feat/history-palette", Vec::new())));
        let d = p.view(1.0).dialog.expect("the force push dialog");
        assert_eq!(d.radios[0], ("With lease".into(), Some("Stops if origin/feat/history-palette changed since your last fetch.".into())));
        assert_eq!(d.radio, 0, "with lease first");
        assert!(d.text[0].text.starts_with("origin/feat/history-palette has"));
        p.key(&Key::Enter, NONE);
        assert!(waiting(&p).is_empty() && p.view(1.0).dialog.is_none());
        p.key(&ch("p"), ALT_CMD);
        deliver(&mut p, READ, "remote_only", Ok(force_answer("feat/history-palette", Vec::new())));
        clear(&p);
        p.key(&Key::Tab, NONE);
        p.key(&Key::Tab, NONE);
        p.key(&Key::Tab, NONE);
        assert_eq!(p.key(&Key::Enter, NONE), Outcome::Handled);
        assert!(waiting(&p).is_empty(), "Return on Force push does nothing");
        p.key(&ch("p"), ALT_CMD);
        assert_eq!(waiting(&p), [("remote", "force_push")]);
        // A push refused asks the same.
        let mut p = panel();
        p.key(&ch("p"), NONE);
        clear(&p);
        deliver(&mut p, REMOTE, "push", Err(Error::Rejected("non-fast-forward".into())));
        assert!(waiting(&p).contains(&("read", "remote_only")));
        assert!(view(&p).banner.is_none(), "a refused push asks, it is no failure");
    }

    #[test]
    fn keys_map_to_actions() {
        let mut p = panel();
        // The list opens on the current branch, and the bar is its.
        assert_eq!(selected_id(&p), Some(local_id("feat/history-palette")), "the current branch, selected");
        let b = bar_buttons(&p);
        assert_eq!(b.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Checkout", "Rename", "Pull", "Push", "Delete"]);
        assert_eq!(b.iter().map(|x| x.1).collect::<Vec<_>>(), [true, false, false, false, true]);
        // ⌫ on the current branch: why not, no job.
        p.key(&Key::Backspace, NONE);
        assert!(waiting(&p).is_empty());
        assert!(line_text(&p).contains("can't be deleted"));
        p.key(&ch("j"), NONE);
        assert!(!line_text(&p).contains("can't be deleted"), "the next key clears it");
        for (k, want) in [(ch("p"), ("remote", "push")), (ch("P"), ("remote", "pull")), (Key::Enter, ("index", "checkout"))] {
            let mut p = panel();
            select(&mut p, &local_id("main"));
            clear(&p);
            p.key(&k, NONE);
            assert_eq!(waiting(&p), [want], "{k:?}");
        }
        let mut p = panel();
        p.key(&ch("f"), NONE);
        assert_eq!(waiting(&p), [("remote", "fetch")]);
        p.env.git.running.insert(REMOTE, "fetch");
        assert_eq!(view(&p).tools[0].button.label, "Fetching…");
        assert!(view(&p).tools[0].button.disabled, "off while a remote job runs");
        // `n`: the name field, from the selected branch; Esc closes it.
        let mut p = panel();
        select(&mut p, &local_id("main"));
        p.key(&ch("n"), NONE);
        assert!(p.editing());
        assert!(line_text(&p).contains("New branch from main"));
        p.commit("feat new");
        assert!(line_text(&p).contains("no spaces"), "checked as typed");
        assert!(bar_buttons(&p)[0].1, "Create is off");
        p.key(&Key::Enter, NONE);
        assert!(waiting(&p).is_empty());
        p.key(&Key::Escape, NONE);
        assert!(!p.editing() && view(&p).bar.is_some_and(|b| matches!(b.kind, BarKind::Item { .. })));
        p.key(&ch("n"), NONE);
        p.commit("feat/new");
        p.key(&Key::Enter, NONE);
        assert_eq!(waiting(&p), [("index", "create")]);
        // `r`: prefilled, all selected; a remote branch says why not.
        let mut p = panel();
        select(&mut p, &local_id("fix/csv-columns"));
        p.key(&ch("r"), NONE);
        let Some(BarKind::Field { input, .. }) = view(&p).bar.map(|b| b.kind) else { panic!() };
        assert_eq!((input.text.as_str(), input.selection), ("fix/csv-columns", Some((0, 15))));
        assert_eq!(p.key(&ch("v"), CMD), Outcome::Paste);
        p.key(&Key::Escape, NONE);
        select(&mut p, &remote_id("origin", "perf/pty-ring-buffer"));
        p.key(&ch("r"), NONE);
        assert!(!p.editing() && line_text(&p).contains("renamed on the remote"));
        // ↩ on a remote branch makes a branch tracking it.
        clear(&p);
        p.key(&Key::Enter, NONE);
        assert_eq!(waiting(&p), [("index", "checkout")]);
        // Git's word on a name shows in the field, which stays.
        let mut p = panel();
        p.key(&ch("n"), NONE);
        p.commit("ok");
        p.key(&Key::Enter, NONE);
        deliver(&mut p, INDEX, "create", Err(Error::InvalidName("“ok” is not a valid branch name".into())));
        assert!(p.editing() && line_text(&p).contains("not a valid branch name"));
        // A checkout refused keeps everything, and says why.
        let mut p = panel();
        deliver(&mut p, INDEX, "checkout", Err(Error::Conflict("Your local changes to the following files would be overwritten by checkout: a.txt".into())));
        let b = view(&p).banner.unwrap();
        assert_eq!(b.strong, "Not checked out.");
        assert!(b.text.ends_with("Nothing was changed."));
        let sheet = p.screens[Section::Branches.index()].shortcuts();
        assert_eq!(sheet[0], (vec!["↩".to_string()], "Check out".to_string()));
        assert!(sheet.iter().any(|(k, w)| k == &["⌥⌘P".to_string()] && w == "Force push…"));
    }

    #[test]
    fn banners_say_what_failed() {
        assert_eq!(problem(Op::Fetch, &Error::Offline("x".into())).strong, "Offline.");
        assert_eq!(problem(Op::Push, &Error::Auth("denied".into())).strong, "Not allowed.");
        assert_eq!(problem(Op::Pull, &Error::TimedOut).strong, "Timed out.");
        assert_eq!(problem(Op::Pull, &Error::Diverged("x".into())).strong, "Diverged.");
        assert_eq!(problem(Op::Delete, &Error::Rejected("not fully merged".into())).strong, "Not deleted.");
        assert_eq!(problem(Op::Rename, &Error::InvalidName("bad".into())).strong, "Not a valid name.");
        assert_eq!(problem(Op::Create, &Error::Other("exists".into())).strong, "Creating the branch failed.");
        let mut p = panel();
        p.key(&ch("f"), NONE);
        deliver(&mut p, REMOTE, "fetch", Err(Error::Offline("no route".into())));
        let b = view(&p).banner.unwrap();
        assert_eq!(b.strong, "Offline.");
        assert!(b.action.is_some(), "Retry");
        clear(&p);
        p.click_action(BANNER);
        assert!(waiting(&p).contains(&("remote", "fetch")) || p.hub.pending("remote", "fetch"), "Retry fetches again");
    }

    /// The selection stays on its branch across reads, follows a rename
    /// and goes to the branch beside one deleted.
    #[test]
    fn the_selection_follows_rename_and_delete() {
        let mut p = panel();
        select(&mut p, &local_id("fix/csv-columns"));
        // A new list in another order: still on it.
        let mut d = data();
        d.local.swap(1, 3);
        deliver(&mut p, LIST, "branches", Ok(Box::new(d.clone())));
        assert_eq!(selected_id(&p), Some(local_id("fix/csv-columns")));
        // Renamed: on the new name.
        p.key(&ch("r"), NONE);
        p.commit("fix/csv-reflow");
        p.key(&Key::Enter, NONE);
        assert!(waiting(&p).contains(&("index", "rename")));
        deliver(&mut p, INDEX, "rename", Ok(Box::new(())));
        assert!(!p.editing(), "the field closes");
        d.local[1].name = "fix/csv-reflow".into();
        d.local.swap(0, 1);
        deliver(&mut p, LIST, "branches", Ok(Box::new(d.clone())));
        assert_eq!(selected_id(&p), Some(local_id("fix/csv-reflow")));
        // Deleted: on the branch after it.
        select(&mut p, &local_id("main"));
        p.key(&Key::Backspace, NONE);
        deliver(&mut p, READ, "unique", Ok(unique("main", 0, 0)));
        p.key(&Key::Backspace, CMD);
        d.local.retain(|b| b.name != "main");
        deliver(&mut p, LIST, "branches", Ok(Box::new(d.clone())));
        assert_eq!(selected_id(&p), Some(local_id(IME)));
        // The last local one: on the one before.
        select(&mut p, &local_id("spike/metal-direct"));
        p.key(&Key::Backspace, NONE);
        deliver(&mut p, READ, "unique", Ok(unique("spike/metal-direct", 0, 0)));
        p.key(&Key::Backspace, CMD);
        d.local.pop();
        deliver(&mut p, LIST, "branches", Ok(Box::new(d)));
        assert_eq!(selected_id(&p), Some(local_id("fix/scrollback-clamp")));
    }

    #[test]
    fn the_states() {
        // The first read waits.
        let mut p = panel();
        p.set_screen(Section::Branches, Box::<Branches>::default());
        assert!(matches!(view(&p).body, Body::Loading { .. }));
        // A failed read later keeps the list, under a banner.
        let mut p = panel();
        deliver(&mut p, LIST, "branches", Err(Error::Other("index.lock".into())));
        assert!(matches!(view(&p).body, Body::Window(_)));
        assert!(view(&p).banner.unwrap().text.contains("index.lock"));
        // No commits: no branches yet.
        let empty = Data { local: Vec::new(), remotes: Vec::new(), base: None };
        let p = panel_with(empty, Head::Branch { name: "main".into(), sha: None }, 1440.0);
        let Body::Notice(n) = view(&p).body else { panic!() };
        assert_eq!(n.title, "No branches yet");
        assert!(view(&p).filter.is_none());
        // A filter that keeps nothing.
        let mut p = panel();
        p.key(&ch("/"), NONE);
        p.commit("zzz");
        let Body::Notice(n) = view(&p).body else { panic!() };
        assert_eq!(n.title, "No branches match");
        assert!(view(&p).bar.is_none());
        p.key(&Key::Escape, NONE);
        p.key(&ch("/"), NONE);
        p.key(&Key::Backspace, CMD);
        p.commit("CSV");
        let names: Vec<String> = lines(&p).into_iter().filter_map(|l| if let Line::Branch(b) = l { Some(b.name) } else { None }).collect();
        assert_eq!(names, ["fix/csv-columns", "origin/fix/csv-columns"], "over names, in any case");
        // No remotes: no Remote section, Fetch off with why.
        let mut d = data();
        d.remotes.clear();
        let mut p = panel_with(d, on("feat/history-palette"), 1440.0);
        assert!(!lines(&p).iter().any(|l| matches!(l, Line::Label { text, .. } if text == "Remote")));
        assert!(view(&p).tools[0].button.disabled);
        p.key(&ch("f"), NONE);
        assert!(waiting(&p).is_empty() && line_text(&p).contains("no remote to fetch"));
        // Detached: said above Local, no branch is current.
        let mut d = data();
        d.local[0].current = false;
        let p = panel_with(d, Head::Detached { sha: "c41d0aa0123".into() }, 1440.0);
        let all = lines(&p);
        let Line::Note(spans) = &all[0] else { panic!("{:?}", all[0]) };
        assert_eq!(spans.iter().map(|s| s.text.as_str()).collect::<String>(), "detached at c41d0aa");
        assert!(matches!(all[1], Line::Label { .. }));
        assert!(!row_named(&p, "feat/history-palette").bold);
    }

    // Real repositories ------------------------------------------------

    /// Git for building fixtures, without the user's global and system
    /// configuration.
    pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// What the panel's own git runs need from the repository's config:
    /// who commits, and no signing or hooks of the user's.
    pub(crate) fn quiet(dir: &Path) {
        git(dir, &["config", "user.name", "Panel Test"]);
        git(dir, &["config", "user.email", "panel@example.invalid"]);
        git(dir, &["config", "commit.gpgsign", "false"]);
        git(dir, &["config", "push.gpgsign", "false"]);
        git(dir, &["config", "core.hooksPath", dir.join("no-hooks").to_str().unwrap()]);
    }

    pub(crate) fn commit(dir: &Path, file: &str, text: &str, msg: &str) {
        std::fs::write(dir.join(file), text).unwrap();
        git(dir, &["add", file]);
        git(dir, &["commit", "--quiet", "-m", msg]);
    }

    fn names(p: &Panel) -> Vec<String> {
        lines_all(p).into_iter().filter_map(|l| if let Line::Branch(b) = l { Some(b.name) } else { None }).collect()
    }

    /// Every line, not only those near the view.
    fn lines_all(p: &Panel) -> Vec<Line> {
        let i = Section::Branches.index();
        let frame = p.stacks[i].top();
        let c = crate::gitpanel::ctx(&p.env, &p.filters[i].text, false, &frame.list, (10_000.0, 100_000.0));
        match p.screens[i].view(&Page::List, &c).body {
            Body::Window(w) => w.rows.into_iter().filter_map(|r| if let RowView::Branch(l) = r { Some(l) } else { None }).collect(),
            other => panic!("{other:?}"),
        }
    }

    fn current(p: &Panel) -> Option<String> {
        p.env.git.status.as_ref().and_then(|s| s.head.branch().map(str::to_string))
    }

    /// Create, rename, check out (refused over local changes), delete
    /// merged and unmerged branches, delete one with its remote branch,
    /// and push one without an upstream, all through the panel's jobs, in
    /// a folder of their own with a bare repository as origin.
    #[test]
    fn real_branches_through_the_panel() {
        let top = std::env::temp_dir().join(format!("nyx-branches-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(&top).unwrap();
        let top = top.canonicalize().unwrap();
        let (origin, work) = (top.join("origin.git"), top.join("work"));
        std::fs::create_dir_all(&work).unwrap();
        git(&top, &["init", "--quiet", "--bare", origin.to_str().unwrap()]);
        git(&origin, &["config", "core.hooksPath", origin.join("no-hooks").to_str().unwrap()]);
        git(&work, &["init", "--quiet"]);
        git(&work, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        quiet(&work);
        commit(&work, "a.txt", "one\n", "First");
        git(&work, &["remote", "add", "origin", origin.to_str().unwrap()]);
        git(&work, &["push", "--quiet", "-u", "origin", "main"]);
        git(&work, &["branch", "merged"]);
        git(&work, &["switch", "--quiet", "-c", "topic"]);
        commit(&work, "b.txt", "b\n", "Topic work");
        git(&work, &["switch", "--quiet", "-c", "shared", "main"]);
        commit(&work, "c.txt", "c\n", "Shared work");
        git(&work, &["push", "--quiet", "-u", "origin", "shared"]);
        git(&work, &["switch", "--quiet", "-c", "other", "main"]);
        commit(&work, "a.txt", "two\n", "Other a");
        git(&work, &["switch", "--quiet", "main"]);

        let mut p = Panel::default();
        p.set_window(1440.0, 900.0);
        p.toggle();
        p.follow(Some(&work), None);
        p.go(Section::Branches);
        p.run_jobs();
        let all = names(&p);
        for n in ["main", "merged", "topic", "shared", "other", "origin/main", "origin/shared"] {
            assert!(all.contains(&n.to_string()), "{n} in {all:?}");
        }
        assert_eq!(all[0], "main", "the current branch first");
        let is = |p: &Panel, n: &str| names(p).contains(&n.to_string());

        // New branch from main, checked out once made.
        select(&mut p, &local_id("main"));
        p.key(&ch("n"), NONE);
        p.commit("feat/new");
        p.key(&Key::Enter, NONE);
        p.run_jobs();
        assert_eq!(current(&p).as_deref(), Some("feat/new"));
        assert!(!p.editing());
        // Back to main with ↩.
        select(&mut p, &local_id("main"));
        p.key(&Key::Enter, NONE);
        p.run_jobs();
        assert_eq!(current(&p).as_deref(), Some("main"));

        // Rename: the selection follows the new name.
        select(&mut p, &local_id("topic"));
        p.key(&ch("r"), NONE);
        p.commit("topic2");
        p.key(&Key::Enter, NONE);
        p.run_jobs();
        assert!(is(&p, "topic2") && !is(&p, "topic"));
        assert_eq!(selected_id(&p), Some(local_id("topic2")));

        // Checkout over local changes git would overwrite: refused, said,
        // and the change is still there.
        std::fs::write(work.join("a.txt"), "local change\n").unwrap();
        p.refresh();
        p.run_jobs();
        select(&mut p, &local_id("other"));
        p.key(&Key::Enter, NONE);
        p.run_jobs();
        let b = view(&p).banner.expect("why it was not checked out");
        assert_eq!(b.strong, "Not checked out.");
        assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "local change\n");
        assert_eq!(current(&p).as_deref(), Some("main"));
        git(&work, &["checkout", "--quiet", "--", "a.txt"]);

        // A merged branch: nothing lost, said so; Return does not delete.
        select(&mut p, &local_id("merged"));
        p.key(&Key::Backspace, NONE);
        p.run_jobs();
        let d = p.view(1.0).dialog.expect("the delete dialog");
        assert_eq!(d.text.iter().map(|s| s.text.as_str()).collect::<String>(), "It is merged into main: deleting it loses no commit.");
        p.key(&Key::Tab, NONE);
        p.key(&Key::Enter, NONE);
        p.run_jobs();
        assert!(is(&p, "merged"));
        p.key(&Key::Backspace, CMD);
        p.run_jobs();
        assert!(!is(&p, "merged"));
        assert!(selected_id(&p).is_some_and(|id| id != local_id("merged")), "on a neighbour");

        // An unmerged branch: the commit it loses is said, and it goes.
        select(&mut p, &local_id("topic2"));
        p.key(&Key::Backspace, NONE);
        p.run_jobs();
        let d = p.view(1.0).dialog.expect("the delete dialog");
        assert_eq!(d.text.iter().map(|s| s.text.as_str()).collect::<String>(), "1 commit on this branch is not on any other branch. Deleting it loses that commit.");
        assert_eq!(d.check, None, "no upstream, no box");
        p.key(&Key::Backspace, CMD);
        p.run_jobs();
        assert!(!is(&p, "topic2"));

        // With its upstream: the box deletes origin/shared too.
        select(&mut p, &local_id("shared"));
        p.key(&Key::Backspace, NONE);
        p.run_jobs();
        let d = p.view(1.0).dialog.expect("the delete dialog");
        assert_eq!(d.check, Some(("Also delete origin/shared".into(), false)));
        assert!(d.text.iter().any(|s| s.text.contains("Deleting origin/shared as well loses 1 commit.")));
        p.key(&Key::Tab, Mods { shift: true, ..NONE });
        p.key(&ch(" "), NONE);
        p.key(&Key::Backspace, CMD);
        p.run_jobs();
        assert!(!is(&p, "shared") && !is(&p, "origin/shared"));
        assert!(!git(&origin, &["branch", "--list"]).contains("shared"), "gone from origin");

        // A branch without an upstream: Push sets it.
        select(&mut p, &local_id("feat/new"));
        assert_eq!(row_named_all(&p, "feat/new").sync, SyncCell::Text("—".into(), Tone::Dim));
        p.key(&ch("p"), NONE);
        p.run_jobs();
        assert_eq!(view(&p).banner, None);
        assert_eq!(row_named_all(&p, "feat/new").sync, SyncCell::Counts(0, 0));
        assert!(git(&origin, &["branch", "--list"]).contains("feat/new"));
        let _ = std::fs::remove_dir_all(&top);
    }

    /// ⌫ on one branch, then on another before the first is counted: the
    /// first answer opens nothing, the second asks about its own branch
    /// with its own counts, and ⌘⌫ deletes it. The same for ⌥⌘P.
    #[test]
    fn an_answer_for_an_earlier_request_is_dropped() {
        let mut p = panel();
        select(&mut p, &local_id("main"));
        p.key(&Key::Backspace, NONE);
        select(&mut p, &local_id("perf/glyph-atlas-batching"));
        p.key(&Key::Backspace, NONE);
        clear(&p);
        deliver(&mut p, READ, "unique", Ok(unique("main", 0, 0)));
        assert!(p.view(1.0).dialog.is_none(), "main's count opens no dialog about another branch");
        deliver(&mut p, READ, "unique", Ok(unique("perf/glyph-atlas-batching", 3, 3)));
        let d = p.view(1.0).dialog.expect("the delete dialog");
        assert_eq!(d.title.iter().map(|s| s.text.as_str()).collect::<String>(), "Delete perf/glyph-atlas-batching?");
        assert!(d.text[0].text.starts_with("3 commits"), "{:?}", d.text);
        p.key(&Key::Backspace, CMD);
        assert_eq!(waiting(&p), [("index", "delete")], "the confirm deletes");
        // A failed count for an earlier branch says nothing either.
        let mut p = panel();
        select(&mut p, &local_id("main"));
        p.key(&Key::Backspace, NONE);
        let failed: (String, Result<UniqueCommits, Error>) = ("fix/csv-columns".into(), Err(Error::Other("x".into())));
        deliver(&mut p, READ, "unique", Ok(Box::new(failed)));
        assert!(view(&p).banner.is_none());
        // ⌥⌘P on main, then on another: main's answer is dropped.
        let mut p = panel();
        select(&mut p, &local_id("main"));
        p.key(&ch("p"), ALT_CMD);
        select(&mut p, &local_id("fix/csv-columns"));
        p.key(&ch("p"), ALT_CMD);
        deliver(&mut p, READ, "remote_only", Ok(force_answer("main", Vec::new())));
        assert!(p.view(1.0).dialog.is_none());
        deliver(&mut p, READ, "remote_only", Ok(force_answer("fix/csv-columns", Vec::new())));
        let d = p.view(1.0).dialog.expect("the force push dialog");
        assert_eq!(d.title.iter().map(|s| s.text.as_str()).collect::<String>(), "Force push fix/csv-columns?");
        // A push refused for another reason than missing commits: a
        // banner with git's words, no force push offered.
        let mut p = panel();
        select(&mut p, &local_id("main"));
        p.key(&ch("p"), NONE);
        clear(&p);
        deliver(&mut p, REMOTE, "push", Err(Error::Refused("protected branch hook declined".into())));
        assert!(!waiting(&p).contains(&("read", "remote_only")) && p.view(1.0).dialog.is_none());
        let b = view(&p).banner.expect("why");
        assert_eq!((b.strong.as_str(), b.text.as_str()), ("Push failed.", "protected branch hook declined"));
        // Why the bar waits is said in words.
        let mut p = panel();
        p.env.git.running.insert(REMOTE, "delete_remote");
        p.key(&ch("p"), NONE);
        assert!(line_text(&p).contains("Wait for the remote branch to be deleted"), "{}", line_text(&p));
    }

    /// A repository in a folder of its own, with a bare origin and `main`
    /// pushed to it, read by an open panel on Branches.
    pub(crate) fn real_repo(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let top = std::env::temp_dir().join(format!("nyx-branches-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(&top).unwrap();
        let top = top.canonicalize().unwrap();
        let (origin, work) = (top.join("origin.git"), top.join("work"));
        std::fs::create_dir_all(&work).unwrap();
        git(&top, &["init", "--quiet", "--bare", origin.to_str().unwrap()]);
        git(&origin, &["config", "core.hooksPath", origin.join("no-hooks").to_str().unwrap()]);
        git(&work, &["init", "--quiet"]);
        git(&work, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        quiet(&work);
        commit(&work, "a.txt", "one\n", "First");
        git(&work, &["remote", "add", "origin", origin.to_str().unwrap()]);
        git(&work, &["push", "--quiet", "-u", "origin", "main"]);
        (top, origin, work)
    }

    fn real_panel(work: &Path) -> Panel {
        let mut p = Panel::default();
        p.set_window(1440.0, 900.0);
        p.toggle();
        p.follow(Some(work), None);
        p.go(Section::Branches);
        p.run_jobs();
        p
    }

    pub(crate) fn sha(dir: &Path, rev: &str) -> String {
        git(dir, &["rev-parse", rev]).trim().to_string()
    }

    pub(crate) fn dialog_words(p: &Panel) -> (String, String) {
        let d = p.view(1.0).dialog.expect("a dialog");
        (d.title.iter().map(|s| s.text.as_str()).collect(), d.text.iter().map(|s| s.text.as_str()).collect())
    }

    /// A branch whose upstream is another local branch: its delete dialog
    /// offers no remote branch (it once offered origin's `main`), Push
    /// writes a branch of its own name on origin and leaves the local
    /// upstream where it was, and the force push dialog names that.
    #[test]
    fn a_local_upstream_is_no_remote_branch() {
        let (top, origin, work) = real_repo("local-up");
        git(&origin, &["branch", "develop", "main"]);
        git(&work, &["fetch", "--quiet", "origin"]);
        git(&work, &["branch", "--track", "feat", "main"]);
        git(&work, &["branch", "--track", "dev", "main"]);
        git(&work, &["switch", "--quiet", "feat"]);
        commit(&work, "b.txt", "b\n", "Feat work");
        git(&work, &["switch", "--quiet", "main"]);
        let mut p = real_panel(&work);
        let main_before = sha(&work, "main");

        // Delete: no box, and origin keeps its main.
        select(&mut p, &local_id("feat"));
        p.key(&Key::Backspace, NONE);
        p.run_jobs();
        assert_eq!(p.view(1.0).dialog.expect("the delete dialog").check, None, "no remote branch to offer");
        p.key(&Key::Escape, NONE);

        // Push: origin/feat made, local main where it was.
        p.key(&ch("p"), NONE);
        p.run_jobs();
        assert_eq!(view(&p).banner, None);
        assert_eq!(sha(&work, "main"), main_before, "a push never moves a local branch");
        assert_eq!(sha(&origin, "feat"), sha(&work, "feat"));
        assert_eq!(sha(&origin, "main"), main_before);
        assert_eq!(git(&work, &["config", "branch.feat.merge"]).trim(), "refs/heads/main", "the local upstream stays");

        // ⌥⌘P: the dialog names origin/feat.
        p.key(&ch("p"), ALT_CMD);
        p.run_jobs();
        let (title, text) = dialog_words(&p);
        assert_eq!(title, "Force push feat?");
        assert!(text.starts_with("origin/feat has no commits"), "{text}");
        p.key(&Key::Escape, NONE);

        // The box deletes exactly the upstream's remote and branch: a
        // local `mine` tracking origin's `develop`.
        git(&work, &["branch", "--track", "mine", "origin/develop"]);
        p.refresh();
        p.run_jobs();
        select(&mut p, &local_id("mine"));
        p.key(&Key::Backspace, NONE);
        p.run_jobs();
        assert_eq!(p.view(1.0).dialog.unwrap().check, Some(("Also delete origin/develop".into(), false)));
        p.key(&Key::Tab, Mods { shift: true, ..NONE });
        p.key(&ch(" "), NONE);
        p.key(&Key::Backspace, CMD);
        p.run_jobs();
        let left = git(&origin, &["branch", "--list"]);
        assert!(!left.contains("develop") && left.contains("main") && left.contains("feat"), "{left}");
        let _ = std::fs::remove_dir_all(&top);
    }

    /// A branch with no upstream while origin has a branch of its name
    /// with a commit it lacks: the refused push's dialog lists that commit
    /// (it once said nothing would be lost), and confirming force pushes
    /// the branch it named although the selection moved.
    #[test]
    fn a_force_push_without_upstream_says_what_it_removes() {
        let (top, origin, work) = real_repo("no-up");
        // Someone else's commit on origin's fix.
        let other = top.join("other");
        git(&top, &["clone", "--quiet", origin.to_str().unwrap(), other.to_str().unwrap()]);
        quiet(&other);
        git(&other, &["switch", "--quiet", "-c", "fix"]);
        commit(&other, "o.txt", "theirs\n", "Their fix");
        git(&other, &["push", "--quiet", "origin", "fix"]);
        git(&work, &["fetch", "--quiet", "origin"]);
        git(&work, &["switch", "--quiet", "--no-track", "-c", "fix", "main"]);
        commit(&work, "m.txt", "mine\n", "My fix");
        let theirs = sha(&origin, "fix");
        let mut p = real_panel(&work);

        select(&mut p, &local_id("fix"));
        p.key(&ch("p"), NONE);
        p.run_jobs();
        assert_eq!(view(&p).banner, None, "refused for missing commits: asked, not a failure");
        let (title, text) = dialog_words(&p);
        assert_eq!(title, "Force push fix?");
        assert!(text.starts_with("origin/fix has 1 commit you don’t have: ") && text.contains(&theirs[..7]) && text.contains("Panel Test"), "{text}");
        assert_eq!(sha(&origin, "fix"), theirs, "nothing pushed yet");
        // The selection moves; the confirm still pushes fix, with lease.
        select(&mut p, &local_id("main"));
        p.key(&ch("p"), ALT_CMD);
        p.run_jobs();
        assert_eq!(view(&p).banner, None);
        assert_eq!(sha(&origin, "fix"), sha(&work, "fix"));
        let _ = std::fs::remove_dir_all(&top);
    }

    /// The branch named in the force push dialog is gone when it is
    /// confirmed: said, and nothing pushed.
    #[test]
    fn a_force_push_of_a_branch_gone_pushes_nothing() {
        let (top, origin, work) = real_repo("gone");
        git(&work, &["branch", "doomed"]);
        let mut p = real_panel(&work);
        select(&mut p, &local_id("doomed"));
        p.key(&ch("p"), ALT_CMD);
        p.run_jobs();
        assert_eq!(dialog_words(&p).0, "Force push doomed?");
        git(&work, &["branch", "-D", "doomed"]);
        p.key(&ch("p"), ALT_CMD);
        p.run_jobs();
        let b = view(&p).banner.expect("why nothing was pushed");
        assert_eq!((b.strong.as_str(), b.text.as_str()), ("Push failed.", "doomed no longer exists: nothing was pushed."));
        assert!(b.action.is_none(), "no Retry");
        assert!(!git(&origin, &["branch", "--list"]).contains("doomed"));
        let _ = std::fs::remove_dir_all(&top);
    }

    /// ↩ twice and Create twice while the first waits behind other work
    /// on the lane: each runs once, so no false failure follows a success.
    #[test]
    fn checkout_and_create_run_once() {
        let (top, origin, work) = real_repo("once");
        git(&origin, &["branch", "remote-only", "main"]);
        git(&work, &["fetch", "--quiet", "origin"]);
        git(&work, &["branch", "side"]);
        let mut p = real_panel(&work);
        // A status read on the lane first, so what follows waits.
        select(&mut p, &remote_id("origin", "remote-only"));
        p.refresh();
        p.key(&Key::Enter, NONE);
        p.key(&Key::Enter, NONE);
        assert_eq!(bar_buttons(&p)[0], ("Checking out…".into(), true));
        p.run_jobs();
        assert_eq!(view(&p).banner, None, "the checkout ran once");
        assert_eq!(current(&p).as_deref(), Some("remote-only"));
        // Create, twice, behind a status read.
        select(&mut p, &local_id("main"));
        p.refresh();
        p.key(&ch("n"), NONE);
        p.commit("feat/once");
        p.key(&Key::Enter, NONE);
        assert_eq!(bar_buttons(&p)[0], ("Creating…".into(), true));
        p.key(&Key::Enter, NONE);
        p.key(&Key::Escape, NONE);
        assert!(p.editing(), "the field waits for its answer");
        p.run_jobs();
        assert_eq!(view(&p).banner, None, "the branch was made once");
        assert_eq!(current(&p).as_deref(), Some("feat/once"));
        assert_eq!(sha(&work, "feat/once"), sha(&work, "main"), "made from main");
        assert!(!p.editing());
        let _ = std::fs::remove_dir_all(&top);
    }

    fn row_named_all(p: &Panel, name: &str) -> BranchRow {
        lines_all(p).into_iter().find_map(|l| if let Line::Branch(b) = l { (b.name == name).then_some(b) } else { None }).unwrap_or_else(|| panic!("{name}"))
    }
}
