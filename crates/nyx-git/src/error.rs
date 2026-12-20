//! What went wrong, sorted into the cases the panel shows differently.
//! Failures of `gh` (the GitHub part) map onto the same type; see
//! `github::errors` for how its output is read.

use std::fmt;

/// A failed Git operation. Every message is short and meant to be shown as
/// is: it comes from git's own stderr with the `fatal:`/`error:` prefixes and
/// the `hint:` lines removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The directory is not inside a Git working tree.
    NotARepository,
    /// The `git` program could not be started, or is the macOS stub that asks
    /// for the Command Line Tools.
    GitMissing,
    /// The remote could not be reached: no network, unknown host, refused
    /// connection.
    Offline(String),
    /// The remote refused our credentials, or needs credentials and could not
    /// prompt for them.
    Auth(String),
    /// The remote refused the push because it has commits the pushed branch
    /// does not (someone pushed first: "fetch first", "non-fast-forward"),
    /// or a lease no longer matches ("stale info"). Only these: a force push
    /// would get past them. Also a local branch delete that git refuses
    /// because the branch is not merged.
    Rejected(String),
    /// A push refused for any other reason, with git's message: a protected
    /// branch, a declined pre-receive or pre-push hook, no write access to
    /// the repository, a file the host does not take. A force push would be
    /// refused the same way.
    Refused(String),
    /// A pull or branch update cannot fast-forward because both sides have new
    /// commits. Merging or rebasing is up to the user.
    Diverged(String),
    /// The operation stopped on conflicts, or would overwrite local changes,
    /// or the index has unresolved paths.
    Conflict(String),
    /// A branch or tag name git does not accept, or a revision argument that
    /// could be mistaken for an option.
    InvalidName(String),
    /// A network command ran past its time limit and was killed.
    TimedOut,
    /// The GitHub CLI (`gh`) could not be found or started.
    GhMissing,
    /// `gh` has no account for the repository's host: `gh auth login` is
    /// needed. Carries a short message naming the host.
    NotSignedIn(String),
    /// GitHub's API rate limit (primary or secondary) was hit; retry later.
    RateLimited(String),
    /// GitHub does not know the repository, pull request or other object, or
    /// the account may not see it.
    NotFound(String),
    /// Anything else, with git's message.
    Other(String),
}

/// Result with this crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotARepository => f.write_str("Not a Git repository"),
            Error::GitMissing => f.write_str("Git is not installed"),
            Error::TimedOut => f.write_str("The remote did not answer in time"),
            Error::GhMissing => f.write_str("The GitHub CLI (gh) is not installed"),
            Error::Offline(m)
            | Error::Auth(m)
            | Error::Rejected(m)
            | Error::Refused(m)
            | Error::Diverged(m)
            | Error::Conflict(m)
            | Error::InvalidName(m)
            | Error::NotSignedIn(m)
            | Error::RateLimited(m)
            | Error::NotFound(m)
            | Error::Other(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Error {}

/// The longest message kept from stderr, in bytes.
const MAX_MESSAGE: usize = 300;

/// Sorts a failed command's stderr into an [`Error`]. Git runs with
/// `LC_ALL=C`, so the messages are the English ones matched here.
pub(crate) fn classify(stderr: &[u8]) -> Error {
    let text = String::from_utf8_lossy(stderr);
    let lower = text.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| lower.contains(n));
    let message = summarize(&text);
    // Only git's own discovery failure, "not a git repository (or any of the
    // parent directories)" or "(or any parent up to mount point /)". A
    // broken submodule says "not a git repository: <its git dir>" inside a
    // repository that is fine; that one keeps its message.
    if has(&["not a git repository (or any"]) {
        return Error::NotARepository;
    }
    // /usr/bin/git without the Command Line Tools is a stub that prints this.
    if has(&["xcrun: error", "invalid active developer path", "no developer tools were found"]) {
        return Error::GitMissing;
    }
    if has(&[
        "could not resolve host",
        "could not resolve hostname",
        "could not resolve proxy",
        "failed to connect to",
        "couldn't connect to server",
        "connection refused",
        "connection timed out",
        "operation timed out",
        "network is unreachable",
        "no route to host",
        "temporary failure in name resolution",
        "nodename nor servname provided",
        "connection reset by peer",
        "the remote end hung up unexpectedly",
    ]) && !has(&["[rejected]", "[remote rejected]", "authentication failed", "permission denied"])
    {
        return Error::Offline(message);
    }
    if has(&[
        "authentication failed",
        "permission denied (publickey",
        "could not read username",
        "could not read password",
        "terminal prompts disabled",
        "invalid username or password",
        "http basic: access denied",
        "returned error: 401",
        "returned error: 403",
        "host key verification failed",
    ]) {
        return Error::Auth(message);
    }
    if has(&["not possible to fast-forward", "diverging branches can't be fast-forwarded"]) {
        return Error::Diverged(message);
    }
    let push_failed = has(&["failed to push some refs"]);
    // Refusals a force push gets past: the remote has commits we do not, or
    // the lease no longer matches.
    if has(&["(fetch first)", "(stale info)", "is not fully merged"]) || (push_failed && has(&["(non-fast-forward)"])) {
        return Error::Rejected(message);
    }
    // A fetch into a local branch that cannot fast-forward says
    // "[rejected] ... (non-fast-forward)" too; that one is a divergence.
    if has(&["(non-fast-forward)"]) {
        return Error::Diverged(message);
    }
    // Any other failed push: "[remote rejected] (protected branch hook
    // declined)", a pre-push hook that failed (git prints only its output and
    // "failed to push some refs"), "Permission to o/r.git denied", a tag that
    // already exists. The message is what the user needs to see.
    if push_failed || has(&["[remote rejected]", "pre-receive hook declined"]) || (has(&["permission to "]) && has(&[" denied"])) {
        return Error::Refused(message);
    }
    if has(&[
        "conflict",
        "would be overwritten",
        "needs merge",
        "resolve your current index first",
        "you have unmerged paths",
        "unmerged files",
    ]) {
        return Error::Conflict(message);
    }
    Error::Other(message)
}

/// The first one or two meaningful lines of stderr, without git's prefixes
/// and hints, cut to a readable length.
pub(crate) fn summarize(stderr: &str) -> String {
    let mut lines = Vec::new();
    for line in stderr.lines() {
        let mut line = line.trim();
        if line.starts_with("hint:") || line.is_empty() {
            continue;
        }
        for prefix in ["fatal:", "error:", "remote:", "warning:", "ERROR:"] {
            if let Some(rest) = line.strip_prefix(prefix) {
                line = rest.trim();
            }
        }
        // The push status line starts with "! [rejected]"; the bang adds
        // nothing in a sentence.
        line = line.strip_prefix("! ").unwrap_or(line).trim();
        if line.is_empty() || line.starts_with("To ") || line.chars().all(|c| c == '=' || c == '-') {
            continue;
        }
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !lines.contains(&line) {
            lines.push(line);
        }
        if lines.len() == 2 {
            break;
        }
    }
    if lines.is_empty() {
        return "Git failed without saying why".into();
    }
    let mut message = lines.join(" · ");
    if message.len() > MAX_MESSAGE {
        let mut end = MAX_MESSAGE;
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        message.truncate(end);
        message.push('…');
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(stderr: &str) -> Error {
        classify(stderr.as_bytes())
    }

    #[test]
    fn repository_and_missing_git() {
        assert_eq!(kind("fatal: not a git repository (or any of the parent directories): .git\n"), Error::NotARepository);
        assert_eq!(kind("fatal: not a git repository (or any parent up to mount point /Volumes/x)\nStopping at filesystem boundary (GIT_DISCOVERY_ACROSS_FILESYSTEM not set).\n"), Error::NotARepository);
        // A broken submodule inside a good repository is not "no repository".
        assert_eq!(kind("fatal: not a git repository: s/../.git/modules/s\n"), Error::Other("not a git repository: s/../.git/modules/s".into()));
        assert_eq!(kind("xcrun: error: invalid active developer path (/Library/Developer/CommandLineTools), missing xcrun at: /Library/Developer/CommandLineTools/usr/bin/xcrun\n"), Error::GitMissing);
    }

    #[test]
    fn offline() {
        assert_eq!(
            kind("fatal: unable to access 'https://github.com/a/b.git/': Could not resolve host: github.com\n"),
            Error::Offline("unable to access 'https://github.com/a/b.git/': Could not resolve host: github.com".into())
        );
        let ssh = "ssh: Could not resolve hostname github.com: nodename nor servname provided, or not known\r\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.\n";
        assert!(matches!(kind(ssh), Error::Offline(_)));
        assert!(matches!(kind("fatal: unable to access 'http://127.0.0.1:1/x.git/': Failed to connect to 127.0.0.1 port 1 after 0 ms: Couldn't connect to server\n"), Error::Offline(_)));
    }

    #[test]
    fn auth() {
        assert!(matches!(kind("git@github.com: Permission denied (publickey).\r\nfatal: Could not read from remote repository.\n"), Error::Auth(_)));
        assert!(matches!(kind("fatal: could not read Username for 'https://github.com': terminal prompts disabled\n"), Error::Auth(_)));
        assert!(matches!(kind("remote: Invalid username or token.\nfatal: Authentication failed for 'https://github.com/a/b.git/'\n"), Error::Auth(_)));
    }

    #[test]
    fn rejected_and_diverged() {
        let push = "To github.com:a/b.git\n ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs to 'github.com:a/b.git'\nhint: Updates were rejected because the remote contains work that you do not\nhint: have locally.\n";
        assert_eq!(kind(push), Error::Rejected("[rejected] main -> main (fetch first) · failed to push some refs to 'github.com:a/b.git'".into()));
        let lease = "To ../remote\n ! [rejected]        main -> main (stale info)\nerror: failed to push some refs to '../remote'\n";
        assert!(matches!(kind(lease), Error::Rejected(_)));
        assert!(matches!(kind("error: the branch 'x' is not fully merged\nhint: If you are sure you want to delete it, run 'git branch -D x'\n"), Error::Rejected(_)));
        assert!(matches!(kind("hint: Diverging branches can't be fast-forwarded, you need to either:\nfatal: Not possible to fast-forward, aborting.\n"), Error::Diverged(_)));
        assert!(matches!(kind("From ../remote\n ! [rejected]        main       -> topic  (non-fast-forward)\n"), Error::Diverged(_)));
        let nff = "To ../remote\n ! [rejected]        main -> main (non-fast-forward)\nerror: failed to push some refs to '../remote'\n";
        assert!(matches!(kind(nff), Error::Rejected(_)));
    }

    #[test]
    fn other_push_refusals_are_not_rejections() {
        // As git 2.50 prints them: a pre-push hook that exits 1, a pre-receive
        // hook, GitHub's protected branch and size limit, and no write access.
        let pre_push = "lint failed\nerror: failed to push some refs to '../remote.git'\n";
        assert_eq!(kind(pre_push), Error::Refused("lint failed · failed to push some refs to '../remote.git'".into()));
        let pre_receive = "remote: protected branch hook declined        \nTo ../remote.git\n ! [remote rejected] mine -> main (pre-receive hook declined)\nerror: failed to push some refs to '../remote.git'\n";
        assert_eq!(kind(pre_receive), Error::Refused("protected branch hook declined · [remote rejected] mine -> main (pre-receive hook declined)".into()));
        let github = "remote: error: GH006: Protected branch update failed for refs/heads/main.\nremote: error: Changes must be made through a pull request.\nTo github.com:a/b.git\n ! [remote rejected] main -> main (protected branch hook declined)\nerror: failed to push some refs to 'github.com:a/b.git'\n";
        assert!(matches!(kind(github), Error::Refused(m) if m.contains("GH006")));
        let large = "remote: error: File big.bin is 120.00 MB; this exceeds GitHub's file size limit of 100.00 MB\nTo github.com:a/b.git\n ! [remote rejected] main -> main (pre-receive hook declined)\nerror: failed to push some refs to 'github.com:a/b.git'\n";
        assert!(matches!(kind(large), Error::Refused(_)));
        let access = "ERROR: Permission to a/b.git denied to someone.\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.\n";
        assert_eq!(kind(access), Error::Refused("Permission to a/b.git denied to someone. · Could not read from remote repository.".into()));
        let tag = "To ../remote\n ! [rejected]        v1 -> v1 (already exists)\nerror: failed to push some refs to '../remote'\n";
        assert!(matches!(kind(tag), Error::Refused(_)));
        // A hook that mentions a conflict does not make the push a conflict.
        assert!(matches!(kind("merge conflict markers found in a.txt\nerror: failed to push some refs to '../r'\n"), Error::Refused(_)));
    }

    #[test]
    fn conflicts_and_other() {
        assert!(matches!(kind("error: Your local changes to the following files would be overwritten by checkout:\n\tf\nPlease commit your changes or stash them before you switch branches.\nAborting\n"), Error::Conflict(_)));
        assert!(matches!(kind("CONFLICT (content): Merge conflict in f\nAutomatic merge failed; fix conflicts and then commit the result.\n"), Error::Conflict(_)));
        assert_eq!(kind("fatal: ambiguous argument 'nope': unknown revision\n"), Error::Other("ambiguous argument 'nope': unknown revision".into()));
        assert_eq!(kind(""), Error::Other("Git failed without saying why".into()));
    }

    #[test]
    fn long_messages_are_cut_on_a_char_boundary() {
        let m = summarize(&format!("fatal: {}\n", "é".repeat(400)));
        assert!(m.len() <= MAX_MESSAGE + '…'.len_utf8());
        assert!(m.ends_with('…'));
    }
}
