//! The rows of the list and the branches they are for, how a branch's
//! row looks, and what can be done to it.

use super::*;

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
pub(super) fn branch_rows(items: &[Item]) -> usize {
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

pub(super) fn target_of(d: &Data, item: Item) -> Option<Target> {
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
