//! The items of the working tree's card and how each looks, the branch
//! card, and what can be done now.

use super::*;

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

pub(super) fn files(st: &Status, g: Group) -> &[FileChange] {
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

pub(super) fn button(label: &str, kind: ButtonKind, icon: Option<Icon>, keys: &str, disabled: bool, action: u8) -> ActionView {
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

/// What a click does with file `f` of group `g`: Discard… when it can be, and
/// Stage or Unstage.
pub fn file_buttons(g: Group, f: &FileChange) -> Vec<RowButton> {
    discarding::discard_button(g, f).into_iter().chain([stage_button(g)]).collect()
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
    OneLine { lead: Lead::Status(Letter::of(f.status)), text, right, hints, keep_last: true, buttons: file_buttons(g, f) }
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
pub(super) fn attention<'a>(ctx: &'a Ctx) -> &'a [nyx_git::github::Attention] {
    match ctx.github.access {
        // Checking: the rows kept on disk, until gh answers.
        super::github::Access::Ready | super::github::Access::Checking => ctx.github.attention.as_deref().unwrap_or_default(),
        _ => &[],
    }
}

/// A row of "Needs your attention": why, as an icon and a chip.
pub(super) fn attention_row(a: &nyx_git::github::Attention, ctx: &Ctx) -> crate::ui::git::pr::AttentionRow {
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
pub(super) fn branch_card_in(st: &Status, ctx: &Ctx) -> BranchCard {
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
