//! The Overview section: the branch card (where HEAD is, how far from its
//! upstream, Pull and Push), then the working tree (staged, unstaged and
//! untracked files; stage, unstage, commit), and a file's diff opened
//! from it. Everything it shows comes from the status the panel shares
//! (`Ctx::git`); what it does runs as jobs on the panel's lanes.

use std::collections::HashMap;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::Arc;

use nyx_git::{Diff, DiffLimits, Error, FileChange, Group, Head, LineCounts, Operation, PushMode, PushTarget, Status};

use super::branches::{ForceAnswer, force_dialog, force_push, force_read, wait_for};
use super::diffpane::DiffPane;
use super::list::Page;
use super::screen::{self, Command, Ctx, Reply, Screen};
use super::textarea::TextArea;
use super::worker::{DIFF, Done, INDEX, Job, READ, REMOTE};
use super::{BANNER, BANNER_H, GAP, Key, Mods};
use crate::ui::git::cards::{BranchCard, CardHead, FieldView, HEAD_H};
use crate::ui::git::{
    ActionView, BannerView, Block, BlockView, Body, ButtonKind, ButtonView, CardPart, ChipStyle, ChipView, Hint, Icon, Inline, Lead, NoticeView, OneLine, RowView,
    RowButton, RowWindow, ScreenView, Span, Status as Letter, Tone,
};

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

/// One row of the Overview's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Branch,
    Head,
    Field,
    Label(Group),
    File(Group, usize),
    Clean,
    End,
    /// "Needs your attention": its title, its rows, its end, the room
    /// under it (`items_with`).
    AttentionHead,
    Attention(usize),
    AttentionEnd,
    AttentionGap,
}

fn files(st: &Status, g: Group) -> &[FileChange] {
    match g {
        Group::Staged => &st.staged,
        Group::Unstaged => &st.unstaged,
        Group::Untracked => &st.untracked,
    }
}

const GROUPS: [Group; 3] = [Group::Staged, Group::Unstaged, Group::Untracked];

/// The rows for `st`, with the commit field open or not.
pub fn items(st: &Status, field: bool) -> Vec<Item> {
    let mut v = vec![Item::Branch, Item::Head];
    if field {
        v.push(Item::Field);
    }
    if st.is_clean() {
        v.push(Item::Clean);
    }
    for g in GROUPS {
        let n = files(st, g).len();
        if n > 0 {
            v.push(Item::Label(g));
            v.extend((0..n).map(|i| Item::File(g, i)));
        }
    }
    v.push(Item::End);
    v
}

fn group_key(g: Group) -> char {
    match g {
        Group::Staged => 'S',
        Group::Unstaged => 'U',
        Group::Untracked => '?',
    }
}

/// A file's id in the list: its group and its path's exact bytes, so a
/// name that is not UTF-8 is still told apart.
pub fn file_id(g: Group, path: &std::path::Path) -> String {
    let mut id = String::with_capacity(2 + 2 * path.as_os_str().len());
    id.push(group_key(g));
    id.push(':');
    for b in path.as_os_str().as_bytes() {
        id.push_str(&format!("{b:02x}"));
    }
    id
}

pub fn parse_id(id: &str) -> Option<(Group, PathBuf)> {
    let (g, hex) = id.split_once(':')?;
    let g = GROUPS.into_iter().find(|&x| g.starts_with(group_key(x)) && g.len() == 1)?;
    if hex.len() % 2 != 0 {
        return None;
    }
    let bytes = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect::<Option<Vec<u8>>>()?;
    Some((g, PathBuf::from(std::ffi::OsString::from_vec(bytes))))
}

/// Why commit and pull cannot run while `op` is in progress.
fn in_progress(op: Operation) -> String {
    let (what, cont) = match op {
        Operation::Merge => ("A merge", "git merge --continue or --abort"),
        Operation::Rebase => ("A rebase", "git rebase --continue or --abort"),
        Operation::CherryPick => ("A cherry-pick", "git cherry-pick --continue or --abort"),
        Operation::Revert => ("A revert", "git revert --continue or --abort"),
        Operation::Bisect => ("A bisect", "git bisect reset"),
    };
    format!("{what} is in progress: commit and pull wait until it ends ({cont} in the terminal)")
}

/// What Push and Pull can do now, and why not.
#[derive(Clone, Debug, PartialEq)]
pub struct Sync {
    pub push: Result<(), String>,
    pub pull: Result<(), String>,
    pub fetch: Result<(), String>,
}

/// Whether push, pull and fetch can run for `st`, given a remote or not
/// and the job running on the remote lane.
pub fn sync_state(st: &Status, has_remote: bool, running: Option<&str>) -> Sync {
    let busy = running.map(wait_for);
    let mut push = Ok(());
    let mut pull = Ok(());
    let mut fetch = Ok(());
    if !has_remote {
        let why = "This repository has no remote to push to or pull from".to_string();
        push = Err(why.clone());
        pull = Err(why.clone());
        fetch = Err(why);
    } else {
        match &st.head {
            Head::Detached { .. } => {
                push = Err("HEAD is not on a branch: switch to one to push or pull".into());
                pull = push.clone();
            }
            Head::Branch { sha: None, .. } => {
                push = Err("No commits to push yet".into());
                pull = Err("Nothing to pull: the branch has no upstream yet".into());
            }
            Head::Branch { .. } => {
                if st.upstream.as_ref().is_none_or(|u| u.gone) {
                    pull = Err("Nothing to pull from: the branch has no upstream (Push sets one)".into());
                }
            }
        }
        if let Some(op) = st.operation {
            pull = Err(in_progress(op));
        }
    }
    if let Some(b) = busy {
        push = push.and(Err(b.clone()));
        pull = pull.and(Err(b.clone()));
        fetch = fetch.and(Err(b));
    }
    Sync { push, pull, fetch }
}

/// Whether a commit can be made, and why not; `committing` while one
/// asked is not answered yet (it may wait behind a status read).
pub fn commit_state(st: &Status, committing: bool) -> Result<(), String> {
    if let Some(op) = st.operation {
        return Err(in_progress(op));
    }
    if st.has_conflicts() {
        return Err("Resolve the conflicts and stage the files first".into());
    }
    if st.staged.is_empty() {
        return Err("Nothing is staged: stage files with s or ⇧S first".into());
    }
    if committing {
        return Err("Committing…".into());
    }
    Ok(())
}

/// "2 staged · 2 unstaged · 1 untracked", leaving out what is 0.
pub fn summary(st: &Status) -> String {
    let parts: Vec<String> = [(st.staged.len(), "staged"), (st.unstaged.len(), "unstaged"), (st.untracked.len(), "untracked")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, w)| format!("{n} {w}"))
        .collect();
    if parts.is_empty() { "nothing to commit".into() } else { parts.join(" · ") }
}

fn button(label: &str, kind: ButtonKind, icon: Option<Icon>, keys: &str, disabled: bool, action: u8) -> ActionView {
    ActionView { button: ButtonView { label: label.into(), kind, icon, keys: Some(keys.into()), disabled }, action }
}

/// The branch card for `st`.
pub fn branch_card(st: &Status, has_remote: bool, running: Option<&str>) -> BranchCard {
    let sync = sync_state(st, has_remote, running);
    let (name, chip) = match &st.head {
        Head::Branch { name, .. } => (name.clone(), super::branches::current_chip()),
        Head::Detached { sha } => (super::shared::short_sha(sha).to_string(), ChipView { text: "detached".into(), style: ChipStyle::Word, tone: Tone::Amber, ..ChipView::default() }),
    };
    let pull_label = if running == Some("pull") { "Pulling…" } else { "Pull" };
    let push_label = if matches!(running, Some("push" | "force_push")) { "Pushing…" } else { "Push" };
    let buttons = vec![
        button(pull_label, ButtonKind::Default, Some(Icon::Pull), "⇧P", sync.pull.is_err(), ACT_PULL),
        button(push_label, ButtonKind::Primary, Some(Icon::Push), "p", sync.push.is_err(), ACT_PUSH),
    ];
    let (mut ahead, mut behind) = (None, None);
    let upstream = match (&st.head, &st.upstream) {
        (Head::Detached { .. }, _) => vec![Span::plain("Not on a branch")],
        (_, Some(up)) if up.gone => vec![Span::mono(&up.name).tone(Tone::Amber), Span::plain(" is gone from the remote").tone(Tone::Amber)],
        (_, Some(up)) => {
            ahead = Some(up.ahead);
            behind = Some(up.behind);
            vec![Span::mono(&up.name)]
        }
        (Head::Branch { sha: None, .. }, None) => vec![Span::plain("No commits yet")],
        (_, None) if !has_remote => vec![Span::plain("No remote")],
        (_, None) => vec![Span::plain("No upstream: Push sets one")],
    };
    let mut notes = Vec::new();
    if let Some(op) = st.operation {
        notes.push((Icon::Warning, Tone::Amber, in_progress(op)));
    }
    if st.has_conflicts() && st.operation.is_none() {
        notes.push((Icon::Warning, Tone::Danger, "Some files have conflicts: resolve them, then stage them".into()));
    }
    match running {
        Some("fetch") => notes.push((Icon::Fetch, Tone::Dim, "Fetching…".into())),
        Some("push" | "force_push") => notes.push((Icon::Push, Tone::Dim, "Pushing…".into())),
        Some("pull") => notes.push((Icon::Pull, Tone::Dim, "Pulling…".into())),
        _ => {
            // Why the buttons are off, when it is not said above.
            let why: Vec<&String> = [&sync.push, &sync.pull].into_iter().filter_map(|r| r.as_ref().err()).collect();
            if let Some(w) = why.first().filter(|w| st.operation.is_none() || !w.contains("in progress")) {
                notes.push((Icon::Lock, Tone::Dim, (*w).clone()));
            }
        }
    }
    BranchCard { name, chip: Some(chip), buttons, ahead, behind, upstream, base: st.base.clone(), github: Vec::new(), pr_action: None, notes }
}

/// The button that stages a file of group `g`, or unstages a staged one.
pub fn stage_button(g: Group) -> RowButton {
    let (label, keys, action) = if g == Group::Staged { ("Unstage", "u", ACT_UNSTAGE) } else { ("Stage", "s", ACT_STAGE) };
    RowButton { button: ButtonView { label: label.into(), kind: ButtonKind::Default, icon: None, keys: Some(keys.into()), disabled: false }, action }
}

/// The row of file `f` in group `g`; a rename shows where it came from
/// ("old → new").
pub fn file_row(g: Group, f: &FileChange) -> OneLine {
    let path = f.display_path();
    let (dir, name) = super::shared::split_path(&path);
    let mut right = Vec::new();
    if f.conflicted {
        right.push(Inline::Chip(ChipView { text: "conflict".into(), style: ChipStyle::Word, tone: Tone::Danger, ..ChipView::default() }));
    }
    match (f.lines, f.binary) {
        // A rename with no line changed: "renamed", not "+0 −0".
        (Some(l), _) if l.added == 0 && l.removed == 0 && f.orig_path.is_some() => right.push(Inline::Text(Span::plain("renamed").tone(Tone::Dim))),
        (Some(l), _) => right.push(Inline::Counts(l.added, l.removed)),
        (None, true) => right.push(Inline::Text(Span::plain("binary").tone(Tone::Dim))),
        _ => {}
    }
    let hints = match g {
        Group::Staged => vec![Hint::new(&["u"], "unstage"), Hint::new(&["↩"], "diff")],
        _ => vec![Hint::new(&["s"], "stage"), Hint::new(&["↩"], "diff")],
    };
    let mut text = Vec::new();
    if let Some(from) = &f.orig_path {
        text.push(Span::mono(&format!("{} → ", from.to_string_lossy())).tone(Tone::Dim));
    }
    if !dir.is_empty() {
        text.push(Span::mono(dir).tone(Tone::Dim));
    }
    text.push(Span::mono(name));
    OneLine { lead: Lead::Status(Letter::of(f.status)), text, right, hints, keep_last: true, button: Some(stage_button(g)) }
}

/// The file shown in the detail page.
#[derive(Debug, Default)]
struct Detail {
    group: Option<Group>,
    path: PathBuf,
    change: Option<FileChange>,
    pane: Option<DiffPane>,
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

    /// Characters a row of the message field holds: it wraps there (the
    /// mono font, 12.5 points, in the card's padding).
    fn field_cols(ctx: &Ctx) -> usize {
        super::textarea::cols_for(ctx.width - 2.0 * crate::ui::git::cards::CARD_PAD, 12.5, ctx.mono)
    }

    /// Rows of the message field: its text's, wrapped, from 3 up to
    /// `FIELD_MAX`; past that it scrolls.
    fn field_rows(&self, ctx: &Ctx) -> usize {
        self.draft(ctx).map_or(1, |d| d.rows_wrapped(Self::field_cols(ctx))).clamp(FIELD_MIN, FIELD_MAX)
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

    fn height(&self, item: Item, st: &Status, ctx: &Ctx) -> f32 {
        match item {
            Item::Branch => branch_card_in(st, ctx).height() + CARD_GAP,
            Item::Head => HEAD_H,
            Item::Field => FieldView::height(self.field_rows(ctx)),
            Item::Label(_) => 26.0,
            Item::File(..) => 28.0,
            Item::Clean => CLEAN_H,
            Item::End => END_H,
            Item::AttentionHead => HEAD_H,
            Item::Attention(_) => crate::ui::git::pr::ATTENTION_H,
            Item::AttentionEnd => END_H,
            Item::AttentionGap => CARD_GAP,
        }
    }

    fn row(&self, item: Item, st: &Status, ctx: &Ctx) -> RowView {
        let block = |kind: Block, height: f32, card: Option<CardPart>| RowView::Block(BlockView { height, card, kind });
        match item {
            Item::Branch => {
                let card = branch_card_in(st, ctx);
                let h = card.height() + CARD_GAP;
                block(Block::Branch(card), h, None)
            }
            Item::Head => {
                let anything = !st.unstaged.is_empty() || !st.untracked.is_empty();
                // Commit… opens the message field, which says why a commit
                // cannot be made yet: a message can be written meanwhile.
                // A clean tree has nothing to stage; the field open has its
                // own Commit button.
                let mut buttons = Vec::new();
                if anything {
                    buttons.push(button("Stage all", ButtonKind::Ghost, None, "⇧S", false, ACT_STAGE_ALL));
                }
                if !self.field {
                    buttons.push(button("Commit…", ButtonKind::Primary, Some(Icon::Commit), "c", false, ACT_COMMIT_FIELD));
                }
                let head = CardHead { title: "Working tree".into(), sub: summary(st), buttons };
                block(Block::Head(head), HEAD_H, Some(CardPart::Top))
            }
            Item::Field => {
                let rows = self.field_rows(ctx);
                let state = commit_state(st, self.committing);
                let blank = self.draft(ctx).is_none_or(TextArea::is_blank);
                let label = if self.committing { "Committing…" } else { "Commit" };
                let note = match &state {
                    Err(why) => Some(why.clone()),
                    Ok(()) if blank => Some("Write a message to commit".into()),
                    Ok(()) => None,
                };
                let hints = if self.editing {
                    vec![Hint::new(&["↩"], "new line"), Hint::new(&["Esc"], "leave")]
                } else {
                    vec![Hint::new(&["c"], "write")]
                };
                let f = FieldView {
                    area: self.draft(ctx).map(|d| d.view_wrapped(rows, Self::field_cols(ctx))).unwrap_or_else(|| TextArea::default().view_wrapped(rows, Self::field_cols(ctx))),
                    placeholder: "Commit message: a summary line, a blank line, then the details".into(),
                    mono: true,
                    focused: self.editing,
                    rows,
                    action: ACT_FIELD,
                    button: Some(button(label, ButtonKind::Primary, Some(Icon::Commit), "⌘↩", state.is_err() || blank, ACT_COMMIT)),
                    note,
                    hints,
                };
                block(Block::Field(f), FieldView::height(rows), Some(CardPart::Middle))
            }
            Item::Label(g) => {
                let text = match g {
                    Group::Staged => "Staged",
                    Group::Unstaged => "Unstaged",
                    Group::Untracked => "Untracked",
                };
                RowView::Label { text: text.into(), count: Some(files(st, g).len()) }.in_card()
            }
            Item::File(g, i) => match files(st, g).get(i) {
                Some(f) => RowView::One(file_row(g, f)).in_card(),
                None => block(Block::Space, 28.0, Some(CardPart::Middle)),
            },
            Item::Clean => block(Block::Notice(self.clean(st, ctx)), CLEAN_H, Some(CardPart::Middle)),
            Item::End => block(Block::Space, END_H, Some(CardPart::Bottom)),
            Item::AttentionHead => {
                let n = attention(ctx).len();
                let head = CardHead { title: "Needs your attention".into(), sub: format!("{n} · ↩ open"), buttons: Vec::new() };
                block(Block::Head(head), HEAD_H, Some(CardPart::Top))
            }
            Item::Attention(i) => match attention(ctx).get(i) {
                Some(a) => RowView::Pr(crate::ui::git::pr::Line::Attention(attention_row(a, ctx))).in_card(),
                None => block(Block::Space, crate::ui::git::pr::ATTENTION_H, Some(CardPart::Middle)),
            },
            Item::AttentionEnd => block(Block::Space, END_H, Some(CardPart::Bottom)),
            Item::AttentionGap => block(Block::Space, CARD_GAP, None),
        }
    }

    /// "Working tree clean", with Push when commits wait to be pushed.
    fn clean(&self, st: &Status, ctx: &Ctx) -> NoticeView {
        let mut text = Vec::new();
        let waiting = match (&st.head, &st.upstream) {
            (Head::Branch { name, sha: Some(_) }, up) => {
                text.extend([Span::plain("Nothing to commit on "), Span::mono(name), Span::plain(".")]);
                match up {
                    Some(u) if !u.gone && u.ahead > 0 => {
                        let n = u.ahead;
                        text.push(Span::plain(&format!(" {n} commit{} waiting to be pushed.", if n == 1 { " is" } else { "s are" })));
                        true
                    }
                    None if ctx.git.has_remote => {
                        text.push(Span::plain(" The branch is not on the remote yet."));
                        true
                    }
                    _ => false,
                }
            }
            (Head::Branch { name, sha: None }, _) => {
                text.extend([Span::plain("Nothing to commit on "), Span::mono(name), Span::plain(" yet: add files to start.")]);
                false
            }
            (Head::Detached { sha }, _) => {
                text.extend([Span::plain("Nothing to commit at "), Span::mono(super::shared::short_sha(sha)), Span::plain(".")]);
                false
            }
        };
        let sync = sync_state(st, ctx.git.has_remote, ctx.git.running(REMOTE));
        let actions = if waiting {
            let label = if matches!(ctx.git.running(REMOTE), Some("push" | "force_push")) { "Pushing…" } else { "Push" };
            vec![ButtonView { label: label.into(), kind: ButtonKind::Primary, icon: Some(Icon::Push), keys: Some("p".into()), disabled: sync.push.is_err() }]
        } else {
            Vec::new()
        };
        NoticeView { icon: Icon::Check, tone: Tone::Mint, title: "Working tree clean".into(), text, actions, note: Vec::new() }
    }

    fn list_view(&self, ctx: &Ctx) -> ScreenView {
        let footer = if self.editing {
            vec![Hint::new(&["⌘↩"], "commit"), Hint::new(&["↩"], "new line"), Hint::new(&["Esc"], "leave the field")]
        } else {
            let clean = Self::status(ctx).is_some_and(|st| st.staged.is_empty() && st.unstaged.is_empty() && st.untracked.is_empty());
            let mut v = vec![Hint::new(&["j", "k"], "move")];
            if !clean {
                v.extend([Hint::new(&["↩"], "diff"), Hint::new(&["s"], "stage"), Hint::new(&["u"], "unstage")]);
            }
            v.extend([Hint::new(&["c"], "commit"), Hint::new(&["?"], "shortcuts")]);
            v
        };
        let repo = ctx.repo;
        let body = match (Self::status(ctx), &ctx.git.error) {
            _ if repo.dir.is_none() => screen::loading("Reading the working tree…", Icon::Grid),
            _ if repo.root.is_none() => {
                let mut b = screen::not_a_repo(&repo.shown_dir());
                if let (Body::Notice(n), Some(e)) = (&mut b, &ctx.git.error) {
                    n.note = vec![Span::plain(&e.to_string())];
                }
                b
            }
            _ if ctx.git.first_load() => screen::loading("Reading the working tree…", Icon::Grid),
            (None, Some(Error::GitMissing)) => screen::git_missing(),
            (None, Some(Error::NotARepository)) => screen::not_a_repo(&repo.shown_dir()),
            (None, Some(e)) => screen::read_failed(&e.to_string()),
            (None, None) => screen::loading("Reading the working tree…", Icon::Grid),
            (Some(st), _) => {
                // Kept from last time, read again now: faded until then.
                let mut v = ScreenView { banner: self.banner(ctx), footer, stale: ctx.git.kept, ..ScreenView::default() };
                v.body = Body::Window(self.window(st, ctx, &v));
                return v;
            }
        };
        ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() }
    }

    fn banner(&self, ctx: &Ctx) -> Option<BannerView> {
        let retry = |keys: bool| ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: keys.then(|| "r".into()), disabled: false };
        if let Some(p) = &self.problem {
            return Some(BannerView { strong: p.strong.clone(), text: p.text.clone(), action: p.retry.map(|_| retry(true)) });
        }
        ctx.git.error.as_ref().map(|e| BannerView { strong: "Could not read the status.".into(), text: format!("{e} Showing what was read before."), action: Some(retry(true)) })
    }

    /// The rows near the view, with every row's height.
    fn window(&self, st: &Status, ctx: &Ctx, v: &ScreenView) -> RowWindow {
        let all = items_with(st, self.field, attention(ctx).len());
        let heights: Vec<f32> = all.iter().map(|&i| self.height(i, st, ctx)).collect();
        let stops: Vec<bool> = all.iter().map(|i| matches!(i, Item::File(..) | Item::Attention(_))).collect();
        let room = (ctx.room - super::above_list(v)).max(0.0);
        let tops = super::tops(&heights);
        // A view's worth either side, so a step or a page has its rows.
        let (lo, hi) = (ctx.top - room, ctx.top + 2.0 * room);
        let first = tops.partition_point(|&t| t < lo).saturating_sub(1);
        let end = tops.partition_point(|&t| t <= hi).max(first).min(all.len());
        let rows = all[first..end].iter().map(|&i| self.row(i, st, ctx)).collect();
        RowWindow { heights, stops, first, rows }
    }

    fn detail_view(&self, ctx: &Ctx) -> ScreenView {
        let d = &self.detail;
        let footer = vec![Hint::new(&["j", "k"], "scroll"), Hint::new(&["s"], "stage"), Hint::new(&["u"], "unstage"), Hint::new(&["Esc"], "back")];
        let mut v = ScreenView { footer, back: Some(screen::back_button("← Overview", ACT_BACK)), ..ScreenView::default() };
        if let Some(e) = &d.error {
            v.banner = Some(BannerView { strong: "Could not read the diff.".into(), text: e.to_string(), action: Some(ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: Some("r".into()), disabled: false }) });
        } else if let Some(p) = &self.problem {
            v.banner = Some(BannerView { strong: p.strong.clone(), text: p.text.clone(), action: None });
        }
        let name = d.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        v.body = if d.gone {
            screen::empty(
                Icon::Check,
                Tone::Mint,
                "No changes left",
                vec![Span::mono(&name), Span::plain(" was staged, committed or put back, or is gone. Esc goes back.")],
                Vec::new(),
            )
        } else if let Some(p) = &d.pane {
            let room = (ctx.room - if v.banner.is_some() { BANNER_H + GAP } else { 0.0 }).max(0.0);
            let mut diff = p.view(ctx.width, room, ctx.mono);
            // Its header stages or unstages the file, as `s` and `u` do.
            diff.button = d.group.map(stage_button);
            Body::Diff(diff)
        } else if d.error.is_some() {
            screen::read_failed("The diff could not be read.")
        } else {
            screen::loading("Reading the diff…", Icon::Commit)
        };
        v
    }

    fn detail_room(&self, ctx: &Ctx) -> f32 {
        let banner = self.detail.error.is_some() || self.problem.is_some();
        (ctx.room - if banner { BANNER_H + GAP } else { 0.0 }).max(0.0)
    }

    /// Read the diff of the file shown again.
    fn load_diff(&mut self, ctx: &Ctx) {
        let (Some(group), Some(change)) = (self.detail.group, self.detail.change.clone()) else {
            return;
        };
        ctx.run(Job::on_repo(DIFF, "file_diff", move |repo| repo.file_diff(&change, group, DiffLimits::default()).map(Arc::new)).coalesced());
    }

    /// Run `op` on the files `paths` (stage, unstage) or the whole tree.
    fn run(&mut self, op: Op, change: Option<FileChange>, ctx: &Ctx) -> Reply {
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
    fn try_sync(&mut self, op: Op, ctx: &Ctx) -> Reply {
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
    fn open_pr(&self, ctx: &Ctx) -> Reply {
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

    fn commit(&mut self, ctx: &Ctx) -> Reply {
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
    fn stage_file(&mut self, stage: bool, group: Group, path: &std::path::Path, ctx: &Ctx) -> Reply {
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
    fn field_key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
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

    fn open_field(&mut self) -> Reply {
        self.field = true;
        self.editing = true;
        Reply::Handled
    }

    fn end_field(&mut self) {
        self.editing = false;
        for d in self.drafts.values_mut() {
            d.preedit.clear();
        }
    }

    /// Follow the detail's file after a status read: in the same group,
    /// or the group it moved to, or gone.
    fn follow_detail(&mut self, ctx: &Ctx) {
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

impl Screen for Overview {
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
                "r" => match self.problem.take().and_then(|p| p.retry) {
                    Some(op) => self.try_sync(op, ctx),
                    None => Reply::Command(Command::Retry),
                },
                _ => Reply::Handled,
            },
            _ => Reply::Handled,
        }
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
            "file_diff" => {
                match done.take::<Arc<Diff>>() {
                    Ok(diff) => {
                        self.detail.error = None;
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

/// The rows for `st` with "Needs your attention" under the branch's
/// card when `attention` pull requests need the viewer.
pub fn items_with(st: &Status, field: bool, attention: usize) -> Vec<Item> {
    let mut v = items(st, field);
    if attention > 0 {
        let card = std::iter::once(Item::AttentionHead).chain((0..attention).map(Item::Attention)).chain([Item::AttentionEnd, Item::AttentionGap]);
        v.splice(1..1, card);
    }
    v
}

/// What needs the viewer on GitHub, once read (kept while offline).
fn attention<'a>(ctx: &'a Ctx) -> &'a [nyx_git::github::Attention] {
    match ctx.github.access {
        // Checking: the rows kept on disk, until gh answers.
        super::github::Access::Ready | super::github::Access::Checking => ctx.github.attention.as_deref().unwrap_or_default(),
        _ => &[],
    }
}

/// A row of "Needs your attention": why, as an icon and a chip.
fn attention_row(a: &nyx_git::github::Attention, ctx: &Ctx) -> crate::ui::git::pr::AttentionRow {
    use crate::ui::git::{ChipStyle, ChipView};
    use nyx_git::github::AttentionReason as R;
    let (icon, tone, style) = match a.reason {
        R::ReviewRequested => (Icon::Comment, Tone::Blue, ChipStyle::Plain),
        R::CheckFailed(_) => (Icon::Cross, Tone::Danger, ChipStyle::Danger),
        R::ChangesRequested(_) => (Icon::Pencil, Tone::Orange, ChipStyle::Plain),
    };
    let pr = &a.pr;
    crate::ui::git::pr::AttentionRow {
        icon,
        tone,
        title: pr.title.clone(),
        number: format!("#{}", pr.number),
        age: super::shared::short_age(pr.updated_at, ctx.now),
        author: if pr.viewer_is_author { "you".into() } else { pr.author.display_name().into() },
        avatar: pr.author.display_name().into(),
        reason: ChipView { text: a.text(), style, icon: Some(icon), tone, ..ChipView::default() },
    }
}

/// The branch's card with what GitHub says of the branch: its pull
/// request ("#418 open") and its failing checks.
fn branch_card_in(st: &Status, ctx: &Ctx) -> BranchCard {
    use crate::ui::git::{ChipStyle, ChipView};
    let mut card = branch_card(st, ctx.git.has_remote, ctx.git.running(REMOTE));
    // The header says ahead and behind: once is enough.
    (card.ahead, card.behind) = (None, None);
    let Head::Branch { name, .. } = &st.head else {
        return card;
    };
    let Some(bp) = ctx.github.branch_pull_request(name).filter(|_| matches!(ctx.github.access, super::github::Access::Ready | super::github::Access::Checking)) else {
        // No pull request yet: one can be opened, but not of the base.
        if ctx.github.access == super::github::Access::Ready && st.base.as_deref() != Some(name.as_str()) {
            card.buttons.push(button("New pull request", ButtonKind::Ghost, Some(Icon::PullRequest), "v", false, ACT_NEW_PR));
        }
        return card;
    };
    let (icon, tone) = super::pulls::state_icon(bp.state);
    card.github.push(ChipView { text: bp.label(), style: ChipStyle::Plain, icon: Some(icon), tone, mono: true, ..ChipView::default() });
    card.pr_action = Some(ACT_OPEN_PR);
    let failing = attention(ctx).iter().find_map(|a| match &a.reason {
        nyx_git::github::AttentionReason::CheckFailed(names) if a.pr.number == bp.number => Some(names.clone()),
        _ => None,
    });
    if let Some(names) = failing {
        let text = match names.as_slice() {
            [one] => format!("{one} failing"),
            [] => "A check failing".into(),
            more => format!("{} checks failing", more.len()),
        };
        card.github.push(ChipView { text, style: ChipStyle::Danger, icon: Some(Icon::Cross), tone: Tone::Danger, ..ChipView::default() });
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitpanel::shared::Loaded;
    use crate::gitpanel::screen::Repo;
    use crate::gitpanel::worker::{self, Stamp, To};
    use crate::gitpanel::{Outcome, Panel, Section};
    use crate::gitpanel::branches::tests::target;
    use nyx_git::{FileStatus, LineCounts, Upstream};
    use std::ffi::OsStr;
    use std::path::Path;

    const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };
    const CMD: Mods = Mods { cmd: true, shift: false, alt: false, ctrl: false };

    fn ch(c: &str) -> Key {
        Key::Char(c.into())
    }

    fn change(path: &str, status: FileStatus) -> FileChange {
        let lines = (status != FileStatus::Untracked).then_some(LineCounts { added: 3, removed: 1 });
        FileChange { path: path.into(), orig_path: None, status, lines, binary: false, conflicted: false }
    }

    fn branch(name: &str) -> Head {
        Head::Branch { name: name.into(), sha: Some("0123456789abcdef".into()) }
    }

    /// The mockup's working tree: 2 staged, 2 unstaged, 1 untracked, 2
    /// ahead and 1 behind.
    fn status() -> Status {
        Status {
            head: branch("feat/history-palette"),
            upstream: Some(Upstream { name: "origin/feat/history-palette".into(), ahead: 2, behind: 1, gone: false }),
            base: Some("main".into()),
            last_fetch: None,
            operation: None,
            staged: vec![change("src/palette/history.rs", FileStatus::Modified), change("src/palette/fuzzy.rs", FileStatus::Added)],
            unstaged: vec![change("src/palette/mod.rs", FileStatus::Modified), change("README.md", FileStatus::Modified)],
            untracked: vec![change("notes/palette.md", FileStatus::Untracked)],
        }
    }

    fn clean() -> Status {
        Status { staged: Vec::new(), unstaged: Vec::new(), untracked: Vec::new(), ..status() }
    }

    /// An open, focused panel on the Overview of a repository at `root`
    /// (not read from disk) with `st` as its status.
    fn panel(st: Status, has_remote: bool) -> Panel {
        let mut p = Panel::default();
        p.set_window(1440.0, 900.0);
        let root = PathBuf::from("/nonexistent/nyx-overview-test");
        p.env.repo = Repo { dir: Some(root.clone()), root: Some(root.clone()), branch: None };
        p.hub.set_place(Some(root));
        p.open = true;
        p.focused = true;
        p.env.git.loaded(Ok(Loaded { status: st, has_remote }));
        p
    }

    fn view(p: &Panel) -> ScreenView {
        p.view(1.0).screen
    }

    fn window(p: &Panel) -> RowWindow {
        match view(p).body {
            Body::Window(w) => w,
            other => panic!("{other:?}"),
        }
    }

    fn selected(p: &Panel) -> Option<usize> {
        p.stacks[0].top().list.selected
    }

    /// The selected row's file: group and path.
    fn selected_file(p: &Panel) -> Option<(Group, String)> {
        let st = p.env.git.status.clone()?;
        match items(&st, false).get(selected(p)?)? {
            Item::File(g, i) => Some((*g, files(&st, *g)[*i].display_path())),
            _ => None,
        }
    }

    fn waiting(p: &Panel) -> Vec<(&'static str, &'static str)> {
        p.manual.waiting()
    }

    fn done(p: &mut Panel, lane: &'static str, tag: &'static str, result: Result<worker::Payload, Error>) {
        let stamp = Stamp { generation: 0, seq: 0 };
        p.deliver(Done { to: To::Screen(Section::Overview), lane, tag, coalesce: false, changes: false, stamp, result });
    }

    /// The diff page's read came back (an empty diff).
    fn give_diff(p: &mut Panel) {
        done(p, "diff", "file_diff", Ok(Box::new(Arc::new(Diff::default()))));
    }

    #[test]
    fn rows_from_a_status() {
        let st = status();
        let all = items(&st, false);
        assert_eq!(all[..3], [Item::Branch, Item::Head, Item::Label(Group::Staged)]);
        assert_eq!(all.iter().filter(|i| matches!(i, Item::File(..))).count(), 5);
        assert_eq!(all.last(), Some(&Item::End));
        assert_eq!(items(&st, true)[2], Item::Field);
        assert_eq!(summary(&st), "2 staged · 2 unstaged · 1 untracked");
        let c = clean();
        assert_eq!(items(&c, false), [Item::Branch, Item::Head, Item::Clean, Item::End]);
        assert_eq!(summary(&c), "nothing to commit");
        let card = branch_card(&st, true, None);
        assert_eq!((card.name.as_str(), card.ahead, card.behind), ("feat/history-palette", Some(2), Some(1)));
        assert_eq!(card.upstream, [Span::mono("origin/feat/history-palette")]);
        assert_eq!(card.base.as_deref(), Some("main"));
        assert!(card.github.is_empty(), "GitHub's part waits for its data");
        assert!(card.buttons.iter().all(|b| !b.button.disabled));
        assert_eq!(card.buttons.iter().map(|b| (b.button.label.as_str(), b.action)).collect::<Vec<_>>(), [("Pull", ACT_PULL), ("Push", ACT_PUSH)]);
    }

    #[test]
    fn file_rows_keep_the_name_and_the_real_bytes() {
        let f = change("a/very/long/directory/path/that/goes/on/file.rs", FileStatus::Modified);
        let row = file_row(Group::Unstaged, &f);
        assert_eq!(row.text.last().unwrap().text, "file.rs");
        assert_eq!(row.text[0].tone, Tone::Dim);
        assert!(row.keep_last, "a long folder is cut, not the name");
        assert_eq!(row.hints.iter().map(|h| h.word.as_str()).collect::<Vec<_>>(), ["stage", "diff"]);
        assert_eq!(file_row(Group::Staged, &f).hints[0].word, "unstage");
        assert_eq!(row.right, [Inline::Counts(3, 1)]);
        let mut c = change("x.c", FileStatus::Unmerged);
        c.conflicted = true;
        assert!(matches!(&file_row(Group::Unstaged, &c).right[0], Inline::Chip(ch) if ch.text == "conflict"));
        // A name that is not UTF-8 shows lossy and is found by its bytes.
        let raw = PathBuf::from(OsStr::from_bytes(b"dir/caf\xe9.txt"));
        let id = file_id(Group::Untracked, &raw);
        assert_eq!(parse_id(&id), Some((Group::Untracked, raw.clone())));
        assert_ne!(id, file_id(Group::Untracked, Path::new("dir/caf\u{fffd}.txt")));
        let odd = FileChange { path: raw, ..change("", FileStatus::Untracked) };
        assert_eq!(file_row(Group::Untracked, &odd).text.last().unwrap().text, "caf\u{fffd}.txt");
        assert_eq!(parse_id("S:4"), None);
        assert_eq!(parse_id("Q:41"), None);
    }

    /// Why Push, Pull and Commit cannot run, said on the card.
    #[test]
    fn disabled_reasons() {
        let st = status();
        let ok = sync_state(&st, true, None);
        assert!(ok.push.is_ok() && ok.pull.is_ok() && ok.fetch.is_ok());
        let none = sync_state(&st, false, None);
        assert!(none.push.unwrap_err().contains("no remote"));
        let detached = Status { head: Head::Detached { sha: "abcdef0123".into() }, upstream: None, ..status() };
        assert!(sync_state(&detached, true, None).push.unwrap_err().contains("not on a branch"));
        let card = branch_card(&detached, true, None);
        assert_eq!((card.name.as_str(), card.chip.unwrap().text.as_str()), ("abcdef0", "detached"));
        let unborn = Status { head: Head::Branch { name: "main".into(), sha: None }, upstream: None, ..status() };
        assert!(sync_state(&unborn, true, None).push.unwrap_err().contains("No commits"));
        assert_eq!(branch_card(&unborn, true, None).upstream, [Span::plain("No commits yet")]);
        let no_upstream = Status { upstream: None, ..status() };
        let s = sync_state(&no_upstream, true, None);
        assert!(s.push.is_ok(), "Push sets the upstream");
        assert!(s.pull.unwrap_err().contains("no upstream"));
        assert_eq!(branch_card(&no_upstream, true, None).upstream, [Span::plain("No upstream: Push sets one")]);
        assert_eq!(branch_card(&no_upstream, false, None).upstream, [Span::plain("No remote")]);
        let merging = Status { operation: Some(Operation::Merge), ..status() };
        assert!(sync_state(&merging, true, None).pull.unwrap_err().contains("merge is in progress"));
        assert!(commit_state(&merging, false).unwrap_err().contains("merge is in progress"));
        assert!(branch_card(&merging, true, None).notes[0].2.contains("merge is in progress"));
        assert!(commit_state(&st, false).is_ok());
        assert!(commit_state(&Status { staged: Vec::new(), ..status() }, false).unwrap_err().contains("Nothing is staged"));
        let busy = sync_state(&st, true, Some("push"));
        assert!(busy.pull.is_err() && busy.fetch.is_err());
        let card = branch_card(&st, true, Some("push"));
        assert!(card.buttons.iter().all(|b| b.button.disabled));
        assert_eq!(card.buttons[1].button.label, "Pushing…");
        assert!(commit_state(&st, true).unwrap_err().contains("Committing"), "one asked and not answered");
        // What runs on the remote lane, in words, never its tag.
        let card = branch_card(&clean(), true, Some("delete_remote"));
        assert_eq!(card.notes.last().map(|n| n.2.as_str()), Some("Wait for the remote branch to be deleted"));
        let card = branch_card(&st, true, Some("force_push"));
        assert_eq!((card.buttons[1].button.label.as_str(), card.notes.last().map(|n| n.2.as_str())), ("Pushing…", Some("Pushing…")));
    }

    #[test]
    fn banners_say_what_failed() {
        assert_eq!(problem(Op::Push, &Error::Offline("x".into())).strong, "Offline.");
        assert_eq!(problem(Op::Push, &Error::Offline("x".into())).retry, Some(Op::Push));
        assert_eq!(problem(Op::Pull, &Error::Diverged("x".into())).strong, "Diverged.");
        assert_eq!(problem(Op::Pull, &Error::Diverged("x".into())).retry, None, "retrying asks the same");
        assert_eq!(problem(Op::Fetch, &Error::Auth("denied".into())).strong, "Not allowed.");
        assert_eq!(problem(Op::Fetch, &Error::TimedOut).strong, "Timed out.");
        assert_eq!(problem(Op::Pull, &Error::Conflict("in a.rs".into())).text, "in a.rs");
        assert_eq!(problem(Op::Commit, &Error::Other("hook failed".into())).strong, "Commit failed.");
        assert_eq!(problem(Op::Commit, &Error::Other("hook failed".into())).retry, None);
    }

    #[test]
    fn the_view_of_the_overview() {
        let p = panel(status(), true);
        let v = p.view(1.0);
        let sync = v.sync.unwrap();
        assert_eq!((sync.ahead, sync.behind, sync.fetched), (Some(2), Some(1), None));
        assert_eq!(v.branch.as_deref(), Some("feat/history-palette"));
        let w = window(&p);
        assert_eq!(w.heights.len(), items(&status(), false).len());
        assert_eq!(w.stops.iter().filter(|s| **s).count(), 5, "only files take the selection");
        assert!(matches!(&w.rows[0], RowView::Block(BlockView { kind: Block::Branch(_), .. })));
        // A clean tree says so, with Push for the commits waiting.
        let p = panel(clean(), true);
        let w = window(&p);
        let notice = w.rows.iter().find_map(|r| match r {
            RowView::Block(BlockView { kind: Block::Notice(n), .. }) => Some(n.clone()),
            _ => None,
        });
        let n = notice.expect("the clean notice");
        assert_eq!(n.title, "Working tree clean");
        assert!(n.text.iter().any(|s| s.text.contains("2 commits are waiting")));
        assert_eq!(n.actions[0].label, "Push");
        // The first load waits; a failed one says why, with Retry.
        let mut p = panel(status(), true);
        p.env.git = Default::default();
        assert!(matches!(view(&p).body, Body::Loading { .. }));
        p.env.git.loaded(Err(Error::GitMissing));
        assert!(matches!(view(&p).body, Body::Notice(n) if n.title == "Git is not installed"));
        // A later failure keeps what was read, under a banner.
        let mut p = panel(status(), true);
        p.env.git.loaded(Err(Error::Other("index.lock exists".into())));
        let v = view(&p);
        assert!(matches!(v.body, Body::Window(_)));
        assert!(v.banner.unwrap().text.contains("index.lock"));
    }

    /// Thousands of files: every row's height is known, but only those
    /// near the view are made.
    #[test]
    fn thousands_of_files_make_few_rows() {
        let mut st = status();
        st.untracked = (0..5_000).map(|i| change(&format!("gen/file{i}.txt"), FileStatus::Untracked)).collect();
        let mut p = panel(st, true);
        let w = window(&p);
        assert_eq!(w.heights.len(), 5_000 + 4 + 3 + 3);
        assert!(w.rows.len() < 120, "{} rows made", w.rows.len());
        p.key(&Key::End, NONE);
        let w = window(&p);
        assert!(w.first > 4_000 && w.first + w.rows.len() == w.heights.len());
        assert_eq!(selected_file(&p).map(|f| f.1), Some("gen/file4999.txt".into()));
    }

    /// `f` fetches from every section, and so does a click on the
    /// header's sync line; the header says "fetching…" meanwhile.
    #[test]
    fn f_fetches_from_every_section() {
        use crate::ui::Hit;
        for s in [Section::PullRequests, Section::Commits, Section::Overview] {
            let mut p = panel(status(), true);
            p.go(s);
            p.key(&ch("f"), NONE);
            assert!(waiting(&p).contains(&("remote", "fetch")), "{s:?}: {:?}", waiting(&p));
            assert_eq!(p.section, s, "it stays where it is");
            assert!(p.view(1.0).sync.is_some_and(|v| v.fetching), "{s:?}");
        }
        // The Overview's file page: its `f` is the panel's too.
        let mut p = panel(status(), true);
        p.key(&ch("j"), NONE);
        p.key(&Key::Enter, NONE);
        assert!(matches!(p.stacks[0].top().page, Page::Detail(_)));
        p.manual.tasks.lock().unwrap().clear();
        p.key(&ch("f"), NONE);
        assert!(p.hub.pending("remote", "fetch") || waiting(&p).contains(&("remote", "fetch")));
        // A click on the sync line, from the Commits.
        let mut p = panel(status(), true);
        p.go(Section::Commits);
        assert_eq!(p.press(Hit::GitFetch, std::time::Instant::now()), Outcome::Handled);
        assert!(waiting(&p).contains(&("remote", "fetch")));
        // With no remote it does nothing, from anywhere.
        let mut p = panel(status(), false);
        p.go(Section::Commits);
        p.key(&ch("f"), NONE);
        p.press(Hit::GitFetch, std::time::Instant::now());
        assert!(!waiting(&p).contains(&("remote", "fetch")));
    }

    /// A file's row shows Stage or Unstage under the pointer, its diff page
    /// the same on its header: a click does what `s` or `u` does, on that
    /// file. A rename shows where it came from.
    #[test]
    fn stage_and_unstage_by_mouse() {
        use crate::ui::Hit;
        let t = std::time::Instant::now();
        let st = status();
        let row_of = |path: &str| {
            items(&st, false).iter().position(|i| matches!(i, Item::File(g, k) if files(&st, *g)[*k].display_path() == path)).unwrap()
        };
        let mut p = panel(status(), true);
        let rows = window(&p).rows;
        let one = |r: &RowView| match r {
            RowView::InCard { row, .. } => match &**row {
                RowView::One(o) => o.clone(),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        };
        let (staged, unstaged) = (row_of("src/palette/history.rs"), row_of("src/palette/mod.rs"));
        let w = window(&p);
        let at = |r: usize| one(&rows[r - w.first]);
        assert_eq!(at(staged).button.map(|b| (b.button.label, b.action)), Some(("Unstage".to_string(), ACT_UNSTAGE)));
        assert_eq!(at(unstaged).button.map(|b| (b.button.label, b.action)), Some(("Stage".to_string(), ACT_STAGE)));
        // A click on a row's Stage: that row is selected and staged.
        assert_eq!(p.press(Hit::GitRowAction(unstaged, ACT_STAGE), t), Outcome::Handled);
        assert_eq!(selected(&p), Some(unstaged));
        assert_eq!(waiting(&p), [("index", "stage")]);
        p.manual.tasks.lock().unwrap().clear();
        // Unstage on a staged row.
        p.press(Hit::GitRowAction(staged, ACT_UNSTAGE), t);
        assert_eq!(selected(&p), Some(staged));
        assert!(p.hub.pending("index", "unstage") || waiting(&p).contains(&("index", "unstage")));
        // On the diff page, its header's button.
        let mut p = panel(status(), true);
        p.click_row(unstaged, t);
        p.click_row(unstaged, t);
        assert!(matches!(p.stacks[0].top().page, Page::Detail(_)));
        p.manual.tasks.lock().unwrap().clear();
        p.env.git.running.clear();
        give_diff(&mut p);
        match view(&p).body {
            Body::Diff(d) => assert_eq!(d.button.map(|b| b.action), Some(ACT_STAGE)),
            other => panic!("{other:?}"),
        }
        assert_eq!(p.press(Hit::GitAction(ACT_STAGE), t), Outcome::Handled);
        assert!(p.hub.pending("index", "stage") || waiting(&p).contains(&("index", "stage")), "{:?}", waiting(&p));
        // A rename: "old → new", the name kept whole.
        let mut f = change("src/new_name.rs", FileStatus::Renamed);
        f.orig_path = Some(PathBuf::from("src/old_name.rs"));
        let row = file_row(Group::Staged, &f);
        let text: Vec<&str> = row.text.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(text, ["src/old_name.rs → ", "src/", "new_name.rs"]);
        assert!(row.keep_last);
    }

    #[test]
    fn keys_move_over_files_and_stage() {
        let mut p = panel(status(), true);
        p.key(&ch("j"), NONE);
        assert_eq!(selected_file(&p), Some((Group::Staged, "src/palette/history.rs".into())), "over the card and the label");
        p.key(&ch("j"), NONE);
        p.key(&ch("j"), NONE);
        assert_eq!(selected_file(&p), Some((Group::Unstaged, "src/palette/mod.rs".into())), "over the next label");
        p.key(&ch("k"), NONE);
        p.key(&ch("k"), NONE);
        p.key(&ch("k"), NONE);
        assert_eq!(selected_file(&p).unwrap().1, "src/palette/history.rs", "nothing above the first file");
        p.key(&ch("j"), NONE);
        p.key(&ch("j"), NONE);
        // `u` on an unstaged file that has nothing staged does nothing.
        p.key(&ch("u"), NONE);
        assert!(waiting(&p).is_empty());
        p.key(&ch("s"), NONE);
        assert_eq!(waiting(&p), [("index", "stage")]);
        p.manual.tasks.lock().unwrap().clear();
        p.key(&ch("S"), NONE);
        p.key(&ch("p"), NONE);
        p.key(&ch("P"), NONE);
        p.key(&ch("f"), NONE);
        // Stage all waits behind stage; while the push runs, pull and fetch
        // are off.
        assert_eq!(waiting(&p), [("remote", "push")]);
        assert!(p.hub.pending("index", "stage_all"));
        assert!(!p.hub.pending("remote", "pull") && !p.hub.pending("remote", "fetch"));
        assert_eq!(view(&p).body, view(&p).body);
        // With no remote, the network keys do nothing.
        let mut p = panel(status(), false);
        for k in ["p", "P", "f"] {
            p.key(&ch(k), NONE);
        }
        assert!(waiting(&p).is_empty());
        // A double-click on a file opens its diff; a click on a label
        // selects nothing.
        let mut p = panel(status(), true);
        let t = std::time::Instant::now();
        p.click_row(2, t);
        assert_eq!(selected(&p), None);
        p.click_row(3, t);
        p.click_row(3, t);
        assert!(matches!(p.stacks[0].top().page, Page::Detail(_)));
        assert_eq!(waiting(&p), [("diff", "file_diff")]);
    }

    /// The selection stays on its file (path and group) when the status
    /// changes, and on the next row when the file goes.
    #[test]
    fn the_selection_follows_its_file() {
        let mut p = panel(status(), true);
        for _ in 0..4 {
            p.key(&ch("j"), NONE);
        }
        assert_eq!(selected_file(&p).unwrap().1, "README.md");
        let reload = |p: &mut Panel, st: Status| {
            let kept = p.remember();
            p.env.git.loaded(Ok(Loaded { status: st, has_remote: true }));
            p.restore(kept);
        };
        // A file staged above it: the rows move, the selection with them.
        let mut st = status();
        let moved = st.unstaged.remove(0);
        st.staged.push(moved);
        reload(&mut p, st.clone());
        assert_eq!(selected_file(&p), Some((Group::Unstaged, "README.md".into())));
        // The file staged: it is not in its group any more, the selection
        // goes to the row now there.
        st.unstaged.clear();
        st.staged.push(change("README.md", FileStatus::Modified));
        reload(&mut p, st);
        assert_eq!(selected_file(&p), Some((Group::Untracked, "notes/palette.md".into())));
    }

    #[test]
    fn the_commit_message_field() {
        let mut p = panel(Status { staged: Vec::new(), ..status() }, true);
        p.key(&ch("c"), NONE);
        assert!(p.editing());
        p.commit("fix: keep");
        p.key(&Key::Enter, NONE);
        p.commit("the draft");
        assert_eq!(p.key(&ch("x"), NONE), Outcome::Handled, "letters are the field's");
        let field = |p: &Panel| {
            window(p).rows.iter().find_map(|r| match r {
                RowView::Block(BlockView { kind: Block::Field(f), .. }) => Some(f.clone()),
                _ => None,
            })
        };
        let f = field(&p).unwrap();
        assert_eq!(f.area.lines, ["fix: keep", "the draftx"]);
        assert!(f.button.as_ref().unwrap().button.disabled);
        assert!(f.note.unwrap().contains("Nothing is staged"));
        assert_eq!(p.key(&Key::Enter, CMD), Outcome::Handled);
        assert!(waiting(&p).is_empty(), "nothing staged: no commit");
        assert_eq!(p.key(&ch("v"), CMD), Outcome::Paste);
        p.paste("\nmore");
        assert_eq!(p.key(&ch("t"), CMD), Outcome::Unhandled, "the app's ⌘ keys still work");
        // Esc leaves the field and keeps the draft.
        p.key(&Key::Escape, NONE);
        assert!(!p.editing());
        assert_eq!(field(&p).unwrap().area.lines, ["fix: keep", "the draftx", "more"]);
        // An input method composes in it.
        p.key(&ch("c"), NONE);
        assert!(p.preedit("か".into()));
        assert!(field(&p).unwrap().area.preedit.is_some());
        assert!(p.end_composition());
        // With files staged, ⌘↩ commits the draft.
        let mut p = panel(status(), true);
        p.key(&ch("c"), NONE);
        p.key(&Key::Enter, CMD);
        assert!(waiting(&p).is_empty(), "a blank message is not committed");
        p.commit("Add the palette");
        p.key(&Key::Enter, CMD);
        assert_eq!(waiting(&p), [("index", "commit")]);
        // The draft is per repository.
        let ov = |p: &Panel| p.screens[0].editing(&Page::List);
        assert!(ov(&p));
        p.click();
        assert!(!ov(&p), "a click elsewhere leaves the field");
    }

    #[test]
    fn a_refused_push_offers_a_force_push() {
        let mut p = panel(status(), true);
        p.key(&ch("p"), NONE);
        p.manual.tasks.lock().unwrap().clear();
        done(&mut p, REMOTE, "push", Err(Error::Rejected("non-fast-forward".into())));
        assert!(waiting(&p).contains(&("read", "remote_only")));
        assert!(view(&p).banner.is_none(), "a refused push asks, it is no failure");
        p.manual.tasks.lock().unwrap().clear();
        let lost = vec![nyx_git::Commit {
            sha: "c41d0aa0".into(),
            short_sha: "c41d0aa".into(),
            parents: Vec::new(),
            subject: "Fix".into(),
            body: String::new(),
            author_name: "Zoë Ångström".into(),
            author_email: String::new(),
            author_time: 0,
            refs: Vec::new(),
        }];
        let older: ForceAnswer = ("main".into(), Ok((target("main", true), Vec::new())));
        done(&mut p, READ, "remote_only", Ok(Box::new(older)));
        assert!(p.view(1.0).dialog.is_none(), "an answer for another branch asks nothing");
        let answer: ForceAnswer = ("feat/history-palette".into(), Ok((target("feat/history-palette", true), lost)));
        done(&mut p, READ, "remote_only", Ok(Box::new(answer)));
        let d = p.view(1.0).dialog.expect("the force push dialog");
        assert!(d.text.iter().any(|s| s.text.contains("c41d0aa")));
        assert!(d.text[0].text.starts_with("origin/feat/history-palette has 1 commit"), "{:?}", d.text);
        // Return alone never forces.
        p.key(&Key::Enter, NONE);
        assert!(waiting(&p).is_empty());
        let mut p2 = panel(status(), true);
        p2.key(&ch("p"), NONE);
        done(&mut p2, REMOTE, "push", Err(Error::Diverged("x".into())));
        let answer: ForceAnswer = ("feat/history-palette".into(), Ok((target("feat/history-palette", true), Vec::new())));
        done(&mut p2, READ, "remote_only", Ok(Box::new(answer)));
        p2.manual.tasks.lock().unwrap().clear();
        assert_eq!(p2.key(&ch("p"), Mods { alt: true, ..CMD }), Outcome::Handled);
        assert!(p2.hub.pending("remote", "force_push"), "after the push the test answered by hand");
        // Refused for another reason (a hook, a protected branch): git's
        // words in a banner, no force push offered.
        let mut p = panel(status(), true);
        p.key(&ch("p"), NONE);
        p.manual.tasks.lock().unwrap().clear();
        done(&mut p, REMOTE, "push", Err(Error::Refused("lint failed · failed to push some refs to '../remote.git'".into())));
        assert!(!waiting(&p).contains(&("read", "remote_only")) && p.view(1.0).dialog.is_none());
        let b = view(&p).banner.expect("why");
        assert_eq!((b.strong.as_str(), b.text.as_str()), ("Push failed.", "lint failed · failed to push some refs to '../remote.git'"));
        // Other failures are a banner.
        let mut p = panel(status(), true);
        done(&mut p, REMOTE, "fetch", Err(Error::Offline("no route".into())));
        let b = view(&p).banner.unwrap();
        assert_eq!(b.strong, "Offline.");
        p.key(&ch("r"), NONE);
        assert!(waiting(&p).contains(&("remote", "fetch")), "r retries what failed");
    }

    fn real_overview(work: &Path) -> Panel {
        let mut p = Panel::default();
        p.set_window(1440.0, 900.0);
        p.toggle();
        p.follow(Some(work), None);
        p.go(Section::Overview);
        p.run_jobs();
        p
    }

    /// A push refused for missing commits asks about branch A; HEAD moves
    /// to B in a terminal before the dialog is confirmed: A is force
    /// pushed, as the dialog said, and B is left alone.
    #[test]
    fn the_force_push_is_for_the_branch_the_dialog_names() {
        use crate::gitpanel::branches::tests::{commit, dialog_words, git as g, quiet, real_repo, sha};
        let (top, origin, work) = real_repo("ov-force");
        let other = top.join("other");
        g(&top, &["clone", "--quiet", origin.to_str().unwrap(), other.to_str().unwrap()]);
        quiet(&other);
        for b in ["a", "b"] {
            g(&work, &["switch", "--quiet", "-c", b, "main"]);
            g(&work, &["push", "--quiet", "-u", "origin", b]);
            g(&other, &["fetch", "--quiet"]);
            g(&other, &["switch", "--quiet", "-c", b, &format!("origin/{b}")]);
            commit(&other, &format!("{b}.txt"), "theirs\n", &format!("Their {b}"));
            g(&other, &["push", "--quiet", "origin", b]);
            commit(&work, &format!("{b}.txt"), "mine\n", &format!("My {b}"));
        }
        g(&work, &["fetch", "--quiet", "origin"]);
        g(&work, &["switch", "--quiet", "a"]);
        let their_b = sha(&origin, "b");
        let mut p = real_overview(&work);
        p.key(&ch("p"), NONE);
        p.run_jobs();
        let (title, text) = dialog_words(&p);
        assert_eq!(title, "Force push a?");
        assert!(text.starts_with("origin/a has 1 commit you don’t have"), "{text}");
        g(&work, &["switch", "--quiet", "b"]);
        p.refresh();
        p.run_jobs();
        assert_eq!(p.env.git.status.as_ref().unwrap().head.branch(), Some("b"));
        assert_eq!(dialog_words(&p).0, "Force push a?", "the dialog stays on a");
        p.key(&ch("p"), Mods { alt: true, ..CMD });
        p.run_jobs();
        assert_eq!(sha(&origin, "a"), sha(&work, "a"), "a was force pushed");
        assert_eq!(sha(&origin, "b"), their_b, "b keeps its commit");
        let _ = std::fs::remove_dir_all(&top);
    }

    /// A pre-push hook that fails: its words in a banner, no force push
    /// offered (it once asked to force past the hook).
    #[test]
    fn a_push_refused_by_a_hook_is_a_banner() {
        use crate::gitpanel::branches::tests::{commit, git as g, real_repo};
        let (top, _origin, work) = real_repo("ov-hook");
        let hooks = top.join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        std::fs::write(hooks.join("pre-push"), "#!/bin/sh\necho lint failed >&2\nexit 1\n").unwrap();
        std::fs::set_permissions(hooks.join("pre-push"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        g(&work, &["config", "core.hooksPath", hooks.to_str().unwrap()]);
        commit(&work, "b.txt", "b\n", "Second");
        let mut p = real_overview(&work);
        p.key(&ch("p"), NONE);
        p.run_jobs();
        assert!(p.view(1.0).dialog.is_none(), "no force push past a hook");
        let b = view(&p).banner.expect("why");
        assert_eq!(b.strong, "Push failed.");
        assert!(b.text.contains("lint failed"), "{}", b.text);
        let _ = std::fs::remove_dir_all(&top);
    }

    /// ⌘↩ twice while the first commit waits behind a status read: one
    /// commit, and no "Commit failed." over it.
    #[test]
    fn a_commit_is_made_once() {
        use crate::gitpanel::branches::tests::{git as g, real_repo};
        let (top, _origin, work) = real_repo("ov-commit");
        std::fs::write(work.join("b.txt"), "b\n").unwrap();
        g(&work, &["add", "b.txt"]);
        let mut p = real_overview(&work);
        p.key(&ch("c"), NONE);
        p.commit("Add b");
        p.refresh();
        p.key(&Key::Enter, CMD);
        p.key(&Key::Enter, CMD);
        let field = window(&p).rows.iter().find_map(|r| match r {
            RowView::Block(BlockView { kind: Block::Field(f), .. }) => f.button.clone(),
            _ => None,
        });
        assert_eq!(field.map(|b| (b.button.label, b.button.disabled)), Some(("Committing…".into(), true)));
        p.run_jobs();
        assert!(view(&p).banner.is_none(), "{:?}", view(&p).banner);
        assert_eq!(g(&work, &["rev-list", "--count", "HEAD"]).trim(), "2");
        let _ = std::fs::remove_dir_all(&top);
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git").arg("-C").arg(dir).args(args).stdin(std::process::Stdio::null()).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    }

    /// Lines added to a file already changed leave the number of changed
    /// files as it was, so nothing reads the status again; the file's diff,
    /// read fresh, has other counts than its row: the status is read again
    /// for the row, once.
    #[test]
    fn a_rows_counts_follow_its_diff() {
        let dir = std::env::temp_dir().join(format!("nyx-overview-counts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        git(&dir, &["config", "user.name", "Panel Test"]);
        git(&dir, &["config", "user.email", "panel@example.invalid"]);
        git(&dir, &["config", "commit.gpgsign", "false"]);
        git(&dir, &["config", "core.hooksPath", dir.join(".git/no-hooks").to_str().unwrap()]);
        std::fs::write(dir.join("store.rs"), "one\ntwo\n").unwrap();
        git(&dir, &["add", "store.rs"]);
        git(&dir, &["commit", "-q", "-m", "Add store"]);
        std::fs::write(dir.join("store.rs"), "one\nTWO\n").unwrap();
        let mut p = real_overview(&dir);
        let counts = |p: &Panel| p.env.git.status.as_ref().unwrap().unstaged[0].lines;
        assert_eq!(counts(&p), Some(LineCounts { added: 1, removed: 1 }));
        let more: String = (0..200).map(|i| format!("line {i}\n")).collect();
        std::fs::write(dir.join("store.rs"), format!("one\nTWO\n{more}")).unwrap();
        p.key(&ch("j"), NONE);
        assert_eq!(selected_file(&p), Some((Group::Unstaged, "store.rs".into())));
        p.key(&Key::Enter, NONE);
        // The diff, the status read again, the diff read again: then no more.
        let answers = p.run_jobs();
        assert!(answers <= 4, "{answers} answers");
        assert_eq!(counts(&p), Some(LineCounts { added: 201, removed: 1 }));
        let Body::Diff(_) = view(&p).body else { panic!("{:?}", view(&p).body) };
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Start a repository, stage a file, read its diff and commit it, all
    /// through the panel's jobs, in a folder of its own. Who commits, and
    /// no signing or hooks, are set in the repository's own config.
    #[test]
    fn a_real_repository_through_the_panel() {
        let dir = std::env::temp_dir().join(format!("nyx-overview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let mut p = Panel::default();
        p.set_window(1440.0, 900.0);
        p.toggle();
        p.follow(Some(&dir), None);
        assert!(matches!(view(&p).body, Body::Notice(n) if n.title == "Not a Git repository"));
        assert_eq!(p.key(&Key::Enter, CMD), Outcome::Handled);
        p.run_jobs();
        assert_eq!(p.env.repo.root.as_deref(), Some(dir.as_path()), "git init made it a repository");
        let st = p.env.git.status.clone().expect("read after init");
        assert!(st.is_clean() && st.head.sha().is_none());
        git(&dir, &["config", "user.name", "Panel Test"]);
        git(&dir, &["config", "user.email", "panel@example.invalid"]);
        git(&dir, &["config", "commit.gpgsign", "false"]);
        git(&dir, &["config", "core.hooksPath", dir.join(".git/no-hooks").to_str().unwrap()]);
        std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        p.refresh();
        p.run_jobs();
        assert_eq!(p.env.git.status.as_ref().unwrap().untracked.len(), 1);
        p.key(&ch("j"), NONE);
        assert_eq!(selected_file(&p), Some((Group::Untracked, "a.txt".into())));
        p.key(&ch("s"), NONE);
        p.run_jobs();
        assert_eq!(p.env.git.status.as_ref().unwrap().staged.len(), 1);
        assert_eq!(selected_file(&p), Some((Group::Staged, "a.txt".into())), "the only file left");
        // Its diff, in the shared view.
        p.key(&Key::Enter, NONE);
        p.run_jobs();
        let Body::Diff(d) = view(&p).body else { panic!("{:?}", view(&p).body) };
        assert!(d.rows.iter().any(|r| matches!(&r.kind, crate::ui::git::diff::DiffRowKind::Line { text, .. } if text == "two")));
        // `u` there unstages it; the page follows the file to its group.
        p.key(&ch("u"), NONE);
        p.run_jobs();
        assert_eq!(p.env.git.status.as_ref().unwrap().untracked.len(), 1);
        let Body::Diff(_) = view(&p).body else { panic!("{:?}", view(&p).body) };
        p.key(&ch("s"), NONE);
        p.run_jobs();
        p.key(&Key::Escape, NONE);
        assert_eq!(p.stacks[0].depth(), 1);
        // Commit it.
        p.key(&ch("c"), NONE);
        p.commit("Add a");
        p.key(&Key::Enter, CMD);
        p.run_jobs();
        let st = p.env.git.status.clone().unwrap();
        assert!(st.is_clean() && st.head.sha().is_some(), "{st:?}");
        assert!(!p.editing(), "the field closes after a commit");
        assert!(p.screens[0].view(&Page::List, &crate::gitpanel::ctx(&p.env, "", false, &Default::default(), (500.0, 600.0))).banner.is_none());
        // Nowhere to push: Push says why.
        let card = branch_card(&st, p.env.git.has_remote, None);
        assert!(card.buttons[1].button.disabled);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
