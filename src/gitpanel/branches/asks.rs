//! The words of the dialogs and banners: a force push, a delete, a name
//! refused, and an action that failed.

use super::*;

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
    pub(super) fn of_tag(tag: &str) -> Option<Op> {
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
