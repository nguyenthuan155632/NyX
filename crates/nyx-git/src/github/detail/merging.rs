use super::*;

/// One merge method in the merge box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeMethodOption {
    /// The method.
    pub method: MergeMethod,
    /// It can be chosen.
    pub available: bool,
    /// Why not, when it cannot: "branch has a merge commit", "not allowed
    /// in this repository".
    pub reason: Option<String>,
}

/// The merge box's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeBox {
    /// The three methods in order, each with whether it can be chosen.
    pub methods: Vec<MergeMethodOption>,
    /// The method preselected: the first available one.
    pub default: Option<MergeMethod>,
    /// Merging is blocked ("Blocked.").
    pub blocked: bool,
    /// Nothing stands in the way, nothing is failing, pending or still
    /// being checked ("Ready."): not blocked yet not ready says "Can
    /// merge.", with what is wrong, as GitHub lets a failing check that
    /// is not required be merged past.
    pub ready: bool,
    /// The sentence under it: why it is blocked, what is still pending, or
    /// that it is ready.
    pub message: String,
}

/// Fills the merge box from a pull request: which methods can be used and
/// why not, whether merging is blocked, and one sentence saying why, such
/// as "Build NyX.app is failing, and Kenji Mori’s review is still pending
/// (2 approvals required)."
pub fn merge_box(d: &PullRequestDetail) -> MergeBox {
    let pr = &d.summary;
    let open = pr.state.is_open();
    let has_merge_commit = d.commits.iter().any(|c| c.is_merge);
    let methods: Vec<MergeMethodOption> = MergeMethod::ALL
        .iter()
        .map(|&method| {
            let reason = if !d.merge_methods.allows(method) {
                Some("not allowed in this repository")
            } else if method == MergeMethod::Rebase && has_merge_commit {
                Some("branch has a merge commit")
            } else if method == MergeMethod::Rebase && !d.can_be_rebased && open {
                Some("cannot be rebased cleanly")
            } else {
                None
            };
            MergeMethodOption { method, available: open && reason.is_none(), reason: reason.map(String::from) }
        })
        .collect();
    let default = methods.iter().find(|m| m.available).map(|m| m.method);
    match pr.state {
        PrState::Merged => return MergeBox { methods, default: None, blocked: true, ready: false, message: "Merged.".into() },
        PrState::Closed => return MergeBox { methods, default: None, blocked: true, ready: false, message: "This pull request is closed.".into() },
        _ => {}
    }

    let mut reasons: Vec<String> = Vec::new();
    if pr.state == PrState::Draft {
        reasons.push("this is still a draft".into());
    }
    let conflicting = d.mergeable == Mergeable::Conflicting || d.merge_state == MergeState::Dirty;
    if conflicting {
        reasons.push(format!("the branch has conflicts with {}", pr.base));
    }
    let names = |state: CheckState| -> Vec<&str> { d.checks.iter().filter(|c| c.state == state).map(|c| c.name.as_str()).collect() };
    let failing = names(CheckState::Failed);
    let running = names(CheckState::Pending);
    match failing.as_slice() {
        [] => {}
        [one] => reasons.push(format!("{one} is failing")),
        [a, b] => reasons.push(format!("{a} and {b} are failing")),
        more => reasons.push(format!("{} checks are failing", more.len())),
    }
    if failing.is_empty() {
        match running.as_slice() {
            [] => {}
            [one] => reasons.push(format!("{one} is still running")),
            more => reasons.push(format!("{} checks are still running", more.len())),
        }
    }
    let with_state = |state: ReviewState| -> Vec<&str> { d.reviewers.iter().filter(|r| r.state == state).map(|r| r.who.display_name()).collect() };
    let changes = with_state(ReviewState::ChangesRequested);
    if !changes.is_empty() {
        reasons.push(format!("{} requested changes", join_and(&changes)));
    }
    let waiting = with_state(ReviewState::Pending);
    let approvals = d.reviewers.iter().filter(|r| r.state == ReviewState::Approved).count() as u32;
    let missing = d.required_approvals.filter(|&n| approvals < n);
    let approvals_text = |n: u32| if n == 1 { "1 approval".to_string() } else { format!("{n} approvals") };
    if !waiting.is_empty() {
        let mut text = match waiting.as_slice() {
            [one] => format!("{one}’s review is still pending"),
            more => format!("reviews from {} are still pending", join_and(more)),
        };
        if let Some(n) = missing {
            text.push_str(&format!(" ({} required)", approvals_text(n)));
        }
        reasons.push(text);
    } else if let Some(n) = missing {
        reasons.push(format!("it needs {} ({approvals} so far)", approvals_text(n)));
    }
    if d.merge_state == MergeState::Behind {
        reasons.push(format!("the branch is behind {}", pr.base));
    }

    let blocked = pr.state == PrState::Draft || conflicting || matches!(d.merge_state, MergeState::Blocked | MergeState::Behind | MergeState::Draft) || default.is_none();
    let ready = !blocked && reasons.is_empty() && !matches!(d.merge_state, MergeState::Unknown);
    let message = if !reasons.is_empty() {
        sentence(&reasons)
    } else {
        match d.merge_state {
            MergeState::Blocked => "A branch rule blocks merging.".into(),
            MergeState::Unknown => "GitHub is still checking whether this can be merged.".into(),
            _ if default.is_none() => "No merge method is allowed for this pull request.".into(),
            _ => "Ready to merge.".into(),
        }
    };
    MergeBox { methods, default, blocked, ready, message }
}

/// "A, and B." / "A, B, and C." with the first letter capitalized.
fn sentence(parts: &[String]) -> String {
    let mut text = match parts {
        [one] => one.clone(),
        [init @ .., last] => format!("{}, and {last}", init.join(", ")),
        [] => String::new(),
    };
    if let Some(first) = text.chars().next() {
        let upper: String = first.to_uppercase().collect();
        text.replace_range(..first.len_utf8(), &upper);
    }
    text.push('.');
    text
}
