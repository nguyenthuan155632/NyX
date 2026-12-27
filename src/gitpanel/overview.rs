//! The Overview section: the branch card (where HEAD is, how far from its
//! upstream, Pull and Push), then the working tree (staged, unstaged and
//! untracked files; stage, unstage, commit), and a file's diff opened
//! from it. Everything it shows comes from the status the panel shares
//! (`Ctx::git`); what it does runs as jobs on the panel's lanes.

mod discarding;
mod doing;
mod pointing;
mod rows;
mod showing;

use std::collections::HashMap;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::Arc;

use nyx_git::{Diff, DiffLimits, Error, FileChange, Group, Head, LineCounts, Operation, PushMode, PushTarget, Status};

use super::branches::{ForceAnswer, force_dialog, force_push, force_read, wait_for};
use super::diffpane::DiffPane;
use super::list::Page;
use super::pointing::{Frame, Shown};
use super::screen::{self, Command, Ctx, Reply, Screen};
use super::textarea::TextArea;
use super::worker::{DIFF, Done, INDEX, Job, READ, REMOTE};
use super::{BANNER, BANNER_H, GAP, Key, Mods, Section, above_list, branches, create, github, pulls, shared, textarea, tops};
use crate::ui::git::cards::{BranchCard, CardHead, FieldView, HEAD_H};
use crate::ui::git::{
    ActionView, BannerView, Block, BlockView, Body, ButtonKind, ButtonView, CardPart, ChipStyle, ChipView, Hint, Icon, Inline, Lead, NoticeView, OneLine, RowView,
    RowButton, RowWindow, ScreenView, Span, Status as Letter, Tone,
};

pub use rows::*;

/// What a click on the Overview's buttons is (`Screen::action`): the
/// notice's button is always 0.
pub const ACT_NOTICE: u8 = 0;
pub const ACT_PULL: u8 = 1;
pub const ACT_PUSH: u8 = 2;
pub const ACT_STAGE_ALL: u8 = 3;
pub const ACT_COMMIT_FIELD: u8 = 4;
pub const ACT_FIELD: u8 = 5;
pub const ACT_COMMIT: u8 = 6;
/// A file row's button under the pointer, and the diff page's: stage or
/// unstage the file, as `s` and `u` do.
pub const ACT_STAGE: u8 = 7;
pub const ACT_UNSTAGE: u8 = 8;
/// The branch card's pull request chip: its page (`v`).
pub const ACT_OPEN_PR: u8 = 9;
/// New pull request of the branch, when it has none (`v`).
pub const ACT_NEW_PR: u8 = 10;
/// The file's page: back to the Overview.
pub const ACT_BACK: u8 = 11;
/// Ask to discard the file of the row, or of the page (`⌫`).
pub const ACT_DISCARD: u8 = 12;
/// The same for all files that are not staged, and for all new ones.
pub const ACT_DISCARD_UNSTAGED: u8 = 13;
pub const ACT_DISCARD_UNTRACKED: u8 = 14;

/// Room under the branch card, before the working tree's card.
const CARD_GAP: f32 = 10.0;
/// The working tree card's padding under its last row.
const END_H: f32 = 12.0;
/// A notice inside the working tree card (clean tree).
const CLEAN_H: f32 = 172.0;
/// Lines of the commit field: at least, at most.
const FIELD_MIN: usize = 3;
const FIELD_MAX: usize = 10;

/// Something the Overview does to the repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Fetch,
    Pull,
    Push,
    Stage,
    Unstage,
    StageAll,
    Commit,
}

impl Op {
    fn tag(self) -> &'static str {
        match self {
            Op::Fetch => "fetch",
            Op::Pull => "pull",
            Op::Push => "push",
            Op::Stage => "stage",
            Op::Unstage => "unstage",
            Op::StageAll => "stage_all",
            Op::Commit => "commit",
        }
    }

    fn of_tag(tag: &str) -> Option<Op> {
        Some(match tag {
            "fetch" => Op::Fetch,
            "pull" => Op::Pull,
            "push" | "force_push" => Op::Push,
            "stage" => Op::Stage,
            "unstage" => Op::Unstage,
            "stage_all" => Op::StageAll,
            "commit" => Op::Commit,
            _ => return None,
        })
    }

    /// The verb for messages ("Push failed").
    fn name(self) -> &'static str {
        match self {
            Op::Fetch => "Fetch",
            Op::Pull => "Pull",
            Op::Push => "Push",
            Op::Stage | Op::StageAll => "Stage",
            Op::Unstage => "Unstage",
            Op::Commit => "Commit",
        }
    }
}

/// A failed operation, as the banner says it.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub strong: String,
    pub text: String,
    /// What Retry does again.
    pub retry: Option<Op>,
}

/// The banner's words for `op` failing with `e`: short, human, and what
/// still works.
pub fn problem(op: Op, e: &Error) -> Problem {
    let network = matches!(op, Op::Fetch | Op::Pull | Op::Push);
    let retry = network.then_some(op);
    let (strong, text) = match e {
        Error::Offline(_) => ("Offline.".to_string(), format!("{} needs the remote; the working tree still works.", op.name())),
        Error::Auth(m) => ("Not allowed.".into(), format!("The remote refused your credentials: {m}")),
        Error::TimedOut => ("Timed out.".into(), format!("{} took longer than 3 minutes and was stopped.", op.name())),
        Error::Diverged(_) if op == Op::Pull => ("Diverged.".into(), "Both sides have new commits: merge or rebase in the terminal.".into()),
        Error::Conflict(m) => ("Conflict.".into(), m.clone()),
        Error::Rejected(m) => ("Rejected.".into(), m.clone()),
        Error::GitMissing => ("Git is not installed.".into(), "Install the Command Line Tools, then retry.".into()),
        other => (format!("{} failed.", op.name()), other.to_string()),
    };
    // Retrying what cannot work as it is only asks the same question.
    let retry = retry.filter(|_| !matches!(e, Error::Diverged(_) | Error::Conflict(_) | Error::Rejected(_)));
    Problem { strong, text, retry }
}

/// The file shown in the detail page.
#[derive(Debug, Default)]
struct Detail {
    group: Option<Group>,
    path: PathBuf,
    change: Option<FileChange>,
    pane: Option<DiffPane>,
    /// The group `pane` was read for.
    read: Option<Group>,
    error: Option<Error>,
    /// The file has no changes any more.
    gone: bool,
    /// Counts of a diff that disagreed with the file's row, for which the
    /// status was read again: asked once, so a disagreement that stays
    /// cannot read the status over and over.
    asked: Option<LineCounts>,
}

/// The line counts of a whole diff, when they can be compared with a
/// row's (`--numstat`): not when lines were cut or a file is binary.
fn diff_counts(diff: &Diff) -> Option<LineCounts> {
    if diff.truncated || diff.files.iter().any(|f| f.binary || f.truncated) {
        return None;
    }
    Some(diff.files.iter().fold(LineCounts { added: 0, removed: 0 }, |c, f| LineCounts { added: c.added + f.added, removed: c.removed + f.removed }))
}

#[derive(Default)]
pub struct Overview {
    /// Commit messages being written, by repository root, kept while NyX
    /// runs.
    drafts: HashMap<PathBuf, TextArea>,
    /// The message field shows, and has the keys.
    field: bool,
    editing: bool,
    problem: Option<Problem>,
    detail: Detail,
    /// A force push being read or asked.
    force: Option<Force>,
    /// The branch the last push was for: a refusal offers its force push.
    pushed: Option<String>,
    /// A commit is asked and not answered yet.
    committing: bool,
    discarding: discarding::Discarding,
}

/// The force push a refused push offers.
#[derive(Clone, Debug, PartialEq)]
enum Force {
    /// What a force push of the branch removes is being read.
    Reading(String),
    /// Asked: the branch and where it writes.
    Asking { branch: String, target: PushTarget },
}

impl Overview {
    fn root(ctx: &Ctx) -> PathBuf {
        ctx.repo.root.clone().unwrap_or_default()
    }

    fn draft(&self, ctx: &Ctx) -> Option<&TextArea> {
        self.drafts.get(&Self::root(ctx))
    }

    fn draft_mut(&mut self, ctx: &Ctx) -> &mut TextArea {
        self.drafts.entry(Self::root(ctx)).or_default()
    }

    fn status<'a>(ctx: &'a Ctx) -> Option<&'a Arc<Status>> {
        ctx.git.status.as_ref()
    }

    /// The file of row `row` of the list.
    fn file_at(&self, row: usize, ctx: &Ctx) -> Option<(Group, FileChange)> {
        let st = Self::status(ctx)?;
        match items_with(st, self.field, attention(ctx).len()).get(row)? {
            Item::File(g, i) => files(st, *g).get(*i).map(|f| (*g, f.clone())),
            _ => None,
        }
    }
}

impl Screen for Overview {
    fn diff(&self, _page: &Page, frame: &Frame, ctx: &Ctx) -> Option<Shown> {
        self.shown_diff(frame, ctx)
    }

    fn view(&self, page: &Page, ctx: &Ctx) -> ScreenView {
        match page {
            Page::List => self.list_view(ctx),
            Page::Detail(_) => self.detail_view(ctx),
        }
    }

    fn enter(&mut self, page: &Page, row: Option<usize>, ctx: &Ctx) -> Reply {
        // A row of "Needs your attention" opens its pull request.
        let item = Self::status(ctx).zip(row).and_then(|(st, r)| items_with(st, self.field, attention(ctx).len()).get(r).copied());
        match (page, item) {
            (Page::List, Some(Item::Attention(i))) if !self.editing => match attention(ctx).get(i) {
                Some(a) => Reply::Command(Command::Show(super::Section::PullRequests, Page::Detail(a.pr.number.to_string()))),
                None => Reply::Handled,
            },
            _ => Reply::Ignored,
        }
    }

    fn open(&mut self, page: &Page, row: usize, ctx: &Ctx) -> Option<Page> {
        if *page != Page::List {
            return None;
        }
        let (group, change) = self.file_at(row, ctx)?;
        self.end_field();
        let id = file_id(group, &change.path);
        self.detail = Detail { group: Some(group), path: change.path.clone(), change: Some(change), ..Detail::default() };
        self.load_diff(ctx);
        Some(Page::Detail(id))
    }

    fn key(&mut self, page: &Page, row: Option<usize>, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        if self.editing && *page == Page::List {
            return self.field_key(key, m, ctx);
        }
        let repo = ctx.repo;
        if repo.root.is_none() || Self::status(ctx).is_none() {
            // Not a repository (or not read): ⌘↩ starts one, `r` reads again.
            return match key {
                Key::Enter if m.cmd && !m.shift && !m.alt && !m.ctrl && repo.dir.is_some() && repo.root.is_none() => Reply::Command(Command::InitRepo),
                Key::Char(c) if c == "r" && !m.cmd && !m.ctrl && !m.alt => Reply::Command(Command::Retry),
                _ => Reply::Ignored,
            };
        }
        if m.cmd || m.ctrl || m.alt {
            return Reply::Ignored;
        }
        if let Page::Detail(_) = page {
            let room = self.detail_room(ctx);
            if let Some(p) = self.detail.pane.as_mut()
                && p.key(key, m, ctx.width, room, ctx.mono)
            {
                return Reply::Handled;
            }
            let (Some(g), path) = (self.detail.group, self.detail.path.clone()) else {
                return Reply::Handled;
            };
            return match key {
                Key::Char(c) if c == "s" => self.stage_file(true, g, &path, ctx),
                Key::Char(c) if c == "u" => self.stage_file(false, g, &path, ctx),
                Key::Backspace if !m.shift && !self.detail.gone => self.ask_discard(g, &path, ctx),
                Key::Char(c) if c == "z" => self.undo_discard(ctx),
                Key::Char(c) if c == "r" => {
                    self.detail.error = None;
                    self.load_diff(ctx);
                    Reply::Command(Command::Retry)
                }
                _ => Reply::Handled,
            };
        }
        let file = row.and_then(|r| self.file_at(r, ctx));
        match key {
            Key::Char(c) => match c.as_str() {
                "s" => file.map_or(Reply::Handled, |(g, f)| self.stage_file(true, g, &f.path, ctx)),
                "u" => file.map_or(Reply::Handled, |(g, f)| self.stage_file(false, g, &f.path, ctx)),
                "S" => {
                    let st = Self::status(ctx).cloned();
                    if st.is_some_and(|st| !st.unstaged.is_empty() || !st.untracked.is_empty()) { self.run(Op::StageAll, None, ctx) } else { Reply::Handled }
                }
                "c" => self.open_field(),
                "p" => self.try_sync(Op::Push, ctx),
                "P" => self.try_sync(Op::Pull, ctx),
                "f" => self.try_sync(Op::Fetch, ctx),
                "v" => self.open_pr(ctx),
                "z" => self.undo_discard(ctx),
                "r" => match self.problem.take().and_then(|p| p.retry) {
                    Some(op) => self.try_sync(op, ctx),
                    None => Reply::Command(Command::Retry),
                },
                _ => Reply::Handled,
            },
            Key::Backspace => match file {
                Some((g, _)) if m.shift => self.ask_discard_all(g, ctx),
                Some((g, f)) => self.ask_discard(g, &f.path, ctx),
                None => Reply::Handled,
            },
            _ => Reply::Handled,
        }
    }

    fn escape(&mut self, page: &Page) -> bool {
        *page == Page::List && self.hide_discarded()
    }

    fn action(&mut self, page: &Page, index: u8, ctx: &Ctx) -> Reply {
        if ctx.repo.root.is_none() {
            return if index == ACT_NOTICE && ctx.repo.dir.is_some() { Reply::Command(Command::InitRepo) } else { Reply::Ignored };
        }
        if index == ACT_BACK {
            return Reply::Command(Command::Back);
        }
        if Self::status(ctx).is_none() {
            // The notice of a failed first read: Retry.
            return if index == ACT_NOTICE { Reply::Command(Command::Retry) } else { Reply::Ignored };
        }
        if index == BANNER {
            if *page != Page::List && self.detail.error.take().is_some() {
                self.load_diff(ctx);
                return Reply::Handled;
            }
            if self.tells_of_discard(ctx) {
                return self.undo_discard(ctx);
            }
            return match self.problem.take().and_then(|p| p.retry) {
                Some(op) => self.try_sync(op, ctx),
                None => Reply::Command(Command::Retry),
            };
        }
        match index {
            ACT_PULL => self.try_sync(Op::Pull, ctx),
            ACT_PUSH | ACT_NOTICE => self.try_sync(Op::Push, ctx),
            ACT_STAGE_ALL => self.key(page, None, &Key::Char("S".into()), Mods::default(), ctx),
            ACT_COMMIT_FIELD | ACT_FIELD => self.open_field(),
            ACT_COMMIT => self.commit(ctx),
            ACT_OPEN_PR | ACT_NEW_PR => self.open_pr(ctx),
            ACT_DISCARD_UNSTAGED => self.ask_discard_all(Group::Unstaged, ctx),
            ACT_DISCARD_UNTRACKED => self.ask_discard_all(Group::Untracked, ctx),
            ACT_DISCARD => match page {
                Page::Detail(_) => self.key(page, None, &Key::Backspace, Mods::default(), ctx),
                Page::List => self.key(page, ctx.selected, &Key::Backspace, Mods::default(), ctx),
            },
            ACT_STAGE | ACT_UNSTAGE => {
                let stage = index == ACT_STAGE;
                match page {
                    Page::Detail(_) => match self.detail.group {
                        Some(g) if !self.detail.gone => {
                            let path = self.detail.path.clone();
                            self.stage_file(stage, g, &path, ctx)
                        }
                        _ => Reply::Handled,
                    },
                    Page::List => match ctx.selected.and_then(|r| self.file_at(r, ctx)) {
                        Some((g, f)) => self.stage_file(stage, g, &f.path, ctx),
                        None => Reply::Handled,
                    },
                }
            }
            _ => Reply::Ignored,
        }
    }

    fn confirmed(&mut self, tag: &str, _check: bool, radio: usize, _text: &str, ctx: &Ctx) -> Reply {
        match tag {
            discarding::DISCARD => return self.discard(ctx),
            discarding::COPY_PLACE => return self.copy_place(),
            _ => {}
        }
        // The branch the dialog named, even if HEAD moved since.
        if let ("force_push", Some(Force::Asking { branch, target })) = (tag, self.force.take()) {
            self.problem = None;
            let mode = if radio == 0 { PushMode::ForceWithLease } else { PushMode::Force };
            self.pushed = Some(branch.clone());
            ctx.run(Job::on_repo(REMOTE, "force_push", force_push(branch, target, mode)).changing());
        }
        Reply::Handled
    }

    fn done(&mut self, done: Done, ctx: &Ctx) -> Reply {
        match done.tag {
            discarding::DISCARD => self.discarded(done, ctx),
            discarding::UNDO => self.discard_undone(done),
            "file_diff" => {
                match done.take::<Arc<Diff>>() {
                    Ok(diff) => {
                        self.detail.error = None;
                        self.detail.read = self.detail.group;
                        // The file changed since the status was read (lines
                        // added to a file already changed leave the number
                        // of changed files as it was, so nothing read it
                        // again): read it now, for the row's counts.
                        let row = self.detail.change.as_ref().and_then(|c| c.lines);
                        let counts = diff_counts(&diff);
                        let stale = row.is_some() && counts.is_some() && counts != row && counts != self.detail.asked;
                        match self.detail.pane.as_mut() {
                            Some(p) => p.set(diff),
                            None => self.detail.pane = Some(DiffPane::new(diff)),
                        }
                        if stale {
                            self.detail.asked = counts;
                            return Reply::Command(Command::Retry);
                        }
                    }
                    Err(e) => self.detail.error = Some(e),
                }
                Reply::Handled
            }
            "remote_only" => {
                // Only the answer for the branch being read now.
                let (branch, read) = match done.take::<ForceAnswer>() {
                    Ok(a) => a,
                    Err(e) => match &self.force {
                        Some(Force::Reading(b)) => (b.clone(), Err(e)),
                        _ => return Reply::Handled,
                    },
                };
                if self.force != Some(Force::Reading(branch.clone())) {
                    return Reply::Handled;
                }
                self.force = None;
                match read {
                    Ok((target, lost)) => {
                        let d = force_dialog(&branch, &target, &lost, true);
                        self.force = Some(Force::Asking { branch, target });
                        Reply::Confirm(d)
                    }
                    Err(e) => {
                        self.problem = Some(problem(Op::Push, &e));
                        Reply::Handled
                    }
                }
            }
            tag => {
                let Some(op) = Op::of_tag(tag) else {
                    return Reply::Handled;
                };
                if op == Op::Commit {
                    self.committing = false;
                }
                match done.result {
                    Ok(_) => {
                        if op == Op::Commit {
                            self.drafts.remove(&Self::root(ctx));
                            self.field = false;
                            self.editing = false;
                        }
                        Reply::Handled
                    }
                    // The remote has commits the branch lacks: offer a force
                    // push of the branch that was pushed, saying what it
                    // would remove. Any other refusal (a hook, a protected
                    // branch) a force push would meet too: a banner says it.
                    Err(Error::Rejected(_) | Error::Diverged(_)) if op == Op::Push => {
                        let Some(branch) = self.pushed.clone() else {
                            return Reply::Handled;
                        };
                        self.force = Some(Force::Reading(branch.clone()));
                        ctx.run(Job::on_repo(READ, "remote_only", force_read(branch)));
                        Reply::Handled
                    }
                    Err(e) => {
                        let mut p = problem(op, &e);
                        // Retry is a plain push: after a force push, only
                        // when the remote was not reached.
                        if tag == "force_push" && !matches!(e, Error::Offline(_) | Error::TimedOut | Error::Auth(_)) {
                            p.retry = None;
                        }
                        self.problem = Some(p);
                        Reply::Handled
                    }
                }
            }
        }
    }

    fn reload(&mut self, page: &Page, ctx: &Ctx) {
        if let Page::Detail(_) = page {
            self.load_diff(ctx);
        }
    }

    fn changed(&mut self, page: &Page, ctx: &Ctx) {
        if let Page::Detail(_) = page {
            self.follow_detail(ctx);
        }
    }

    fn forget(&mut self) {
        self.detail = Detail::default();
        self.problem = None;
        self.force = None;
        self.pushed = None;
        self.committing = false;
        self.discarding = Default::default();
        self.field = false;
        self.end_field();
    }

    fn row_id(&self, page: &Page, row: usize, ctx: &Ctx) -> Option<String> {
        (*page == Page::List).then(|| self.file_at(row, ctx).map(|(g, f)| file_id(g, &f.path)))?
    }

    fn row_of(&self, page: &Page, id: &str, ctx: &Ctx) -> Option<usize> {
        if *page != Page::List {
            return None;
        }
        let (group, path) = parse_id(id)?;
        let st = Self::status(ctx)?;
        let all = items_with(st, self.field, attention(ctx).len());
        // Only in its group: a file staged leaves the selection where it
        // was, on the next file, so `s` again stages that one.
        all.iter().position(|it| matches!(it, Item::File(g, i) if *g == group && files(st, *g).get(*i).is_some_and(|f| f.path == path)))
    }

    fn scroll(&mut self, page: &Page, points: f32, ctx: &Ctx) -> bool {
        if *page == Page::List {
            return false;
        }
        let room = self.detail_room(ctx);
        if let Some(p) = self.detail.pane.as_mut() {
            p.scroll(points, ctx.width, room, ctx.mono);
        }
        true
    }

    fn editing(&self, page: &Page) -> bool {
        self.editing && *page == Page::List
    }

    fn insert(&mut self, text: &str, ctx: &Ctx) {
        let d = self.draft_mut(ctx);
        d.preedit.clear();
        d.insert(text);
    }

    fn preedit(&mut self, text: String, ctx: &Ctx) {
        self.draft_mut(ctx).preedit = text;
    }

    fn end_composition(&mut self) -> bool {
        let composing = self.drafts.values().any(|d| !d.preedit.is_empty());
        for d in self.drafts.values_mut() {
            d.preedit.clear();
        }
        composing
    }

    fn leave_field(&mut self) {
        self.end_field();
    }

    fn shortcuts(&self) -> Vec<(Vec<String>, String)> {
        let k = |keys: &[&str], what: &str| (keys.iter().map(|s| s.to_string()).collect(), what.to_string());
        vec![
            k(&["s"], "Stage file"),
            k(&["u"], "Unstage file"),
            k(&["⇧S"], "Stage all"),
            k(&["⌫"], "Discard the file's changes…"),
            k(&["⇧⌫"], "Discard all of its group…"),
            k(&["z"], "Undo the last discard"),
            k(&["c"], "Commit…"),
            k(&["⌘↩"], "Commit (in message field)"),
            k(&["↩"], "The file's diff"),
            k(&["p"], "Push"),
            k(&["⇧P"], "Pull"),
            k(&["f"], "Fetch"),
            k(&["v"], "The branch's pull request, or a new one"),
            k(&["r"], "Refresh, or retry"),
        ]
    }
}

#[cfg(test)]
mod tests;
