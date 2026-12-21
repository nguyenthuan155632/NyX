//! Pull requests on GitHub for the Git panel, through the GitHub CLI (`gh`)
//! the user is already signed in with: no HTTP client and no token handling
//! here. Reads are GraphQL queries (`gh api graphql`), writes are GraphQL
//! mutations, and two things go through gh's own commands: `gh pr checkout`
//! and `gh pr diff`.
//!
//! Every request is built by a pure function (its argv and its JSON body are
//! tested), and every response is read by a pure parser over JSON, so the
//! data model is testable on fixtures. User text (comment bodies, review
//! bodies, commit messages) only ever travels inside the JSON body that gh
//! reads from stdin: it never reaches gh's command line, where a value could
//! be taken for a flag or, with `-F`, for an `@file` to read.
//!
//! All calls block and have a time limit; run them on a worker thread.
//!
//! ```no_run
//! use nyx_git::{Repo, github::{GitHub, PrFilter}};
//!
//! let repo = Repo::open("/path/to/checkout")?;
//! let gh = GitHub::for_repo(&repo)?;
//! let counts = gh.pr_counts()?;
//! let page = gh.pull_requests(PrFilter::Open, None)?;
//! println!("{} open on {}", counts.open, gh.name_with_owner());
//! for pr in &page.prs {
//!     println!("#{} {} ({})", pr.number, pr.title, pr.review.label());
//! }
//! # Ok::<(), nyx_git::Error>(())
//! ```

mod actions;
mod cache;
mod detail;
mod errors;
mod files;
mod list;
mod locate;
mod raw;
mod repo;
mod time;

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::run::{Program, REPO_ENV, run_process};

pub use actions::{LineComment, MergeOptions, PendingReview, ReviewEvent, ReviewTarget, Side};
pub use cache::Cached;
pub use detail::{
    Check, Label, MergeBox, MergeMethodOption, MergeState, Mergeable, PrComment, PrCommit, PullRequestDetail, Review, ReviewState, ReviewThread, Reviewer, TabCounts,
    ThreadComment, TimelineItem, merge_box,
};
pub use files::{FileViewed, PrFile, PrFiles, split_path};
pub use list::{
    Attention, AttentionReason, BranchPr, CheckState, ChecksSummary, Person, PrCounts, PrFilter, PrPage, PrState, PullRequest, ReviewSummary, Watch, attention, filter_prs,
    find_branch_pr, sort_by_updated,
};
pub use locate::find_gh;
pub use repo::{MergeMethod, MergeMethods, RepoInfo};

/// How long a read may take before gh is killed.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a write (a mutation, a checkout) may take.
const WRITE_TIMEOUT: Duration = Duration::from_secs(120);

/// Variables that would point gh at another repository or host than the one
/// we name, or change its output. A shell NyX was started from may set them.
const GH_ENV: &[&str] = &["GH_REPO", "GH_HOST", "GH_DEBUG", "DEBUG", "GH_FORCE_TTY", "GH_BROWSER", "BROWSER", "GH_EDITOR", "CLICOLOR_FORCE"];

/// A repository on GitHub (or a GitHub Enterprise host), reached through
/// `gh`. Cheap to clone; every method runs gh and blocks until it finishes.
#[derive(Clone, Debug, PartialEq)]
pub struct GitHub {
    host: String,
    owner: String,
    name: String,
    /// The working tree, for `gh pr checkout`.
    root: Option<PathBuf>,
    /// The gh program; `None` when it was not found.
    program: Option<PathBuf>,
    /// `owner/name` (lower case) of the checkout's remotes on this host:
    /// this repository and the forks its branches are pushed to. A pull
    /// request from one of them is from a branch of the checkout.
    checkout_repos: Vec<String>,
    read_timeout: Duration,
    write_timeout: Duration,
}

/// The arguments of one gh run and the bytes for its stdin.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Invocation {
    pub args: Vec<String>,
    pub stdin: Option<Vec<u8>>,
}

/// A GraphQL document with its variables, sent as one JSON body on stdin.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Request {
    pub query: &'static str,
    pub variables: Value,
    /// A mutation: any error fails it, even with partial data.
    pub mutation: bool,
}

impl Request {
    pub fn query(query: &'static str, variables: Value) -> Request {
        Request { query, variables, mutation: false }
    }

    pub fn mutation(query: &'static str, variables: Value) -> Request {
        Request { query, variables, mutation: true }
    }

    /// The HTTP body: `{"query": …, "variables": …}`.
    pub fn body(&self) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({ "query": self.query, "variables": self.variables })).expect("a JSON value serializes")
    }
}

impl GitHub {
    /// The GitHub repository a checkout belongs to, picked from its remotes
    /// the way gh picks one: the remote gh marked as resolved, else
    /// `upstream`, `github`, `origin`, then any other whose URL names a
    /// host, owner and repository. Finds gh on `PATH` and in the usual
    /// install folders; when it is missing the handle is still made and its
    /// calls fail with [`Error::GhMissing`].
    ///
    /// Like gh, only remotes on a GitHub host count: `github.com`,
    /// `*.ghe.com`, and the hosts gh is signed in to (its `hosts.yml`); an
    /// SSH host alias counts for the host it resolves to (`ssh -G`).
    /// [`Error::NotFound`] when no remote is on one.
    pub fn for_repo(repo: &Repo) -> Result<GitHub> {
        let out = repo.read().args(["config", "-z", "--get-regexp", r"^remote\..*\.(url|gh-resolved)$"]).output()?;
        // `config --get-regexp` exits with 1 when nothing matches.
        let remotes = locate::parse_remote_config(&out.stdout);
        let known = locate::gh_hosts();
        let picked = locate::pick_remote(&remotes, &|host, url| locate::github_host(host, url, &known, &locate::ssh_hostname)).map_err(|others| {
            Error::NotFound(if others.is_empty() {
                "This repository has no GitHub remote".into()
            } else {
                format!("No remote is on a GitHub host gh knows ({})", others.join(", "))
            })
        })?;
        let mut gh = GitHub::new(&picked.url.host, &picked.url.owner, &picked.url.repo)?;
        gh.root = Some(repo.root().to_path_buf());
        gh.checkout_repos = picked.repos;
        Ok(gh)
    }

    /// A handle for `owner/name` on `host` (`github.com`, or an Enterprise
    /// host), without a working tree, so [`GitHub::checkout`] is not
    /// available. [`Error::InvalidName`] for names GitHub would not accept.
    pub fn new(host: &str, owner: &str, name: &str) -> Result<GitHub> {
        check_host(host)?;
        check_repo_part(owner)?;
        check_repo_part(name)?;
        Ok(GitHub {
            host: host.to_ascii_lowercase(),
            owner: owner.to_string(),
            name: name.to_string(),
            root: None,
            program: locate::locate_gh(),
            checkout_repos: Vec::new(),
            read_timeout: READ_TIMEOUT,
            write_timeout: WRITE_TIMEOUT,
        })
    }

    /// The host, such as `github.com`.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The repository's owner, a user or an organization.
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// The repository's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// `owner/name`, as GitHub shows it.
    pub fn name_with_owner(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    /// The gh program that will run, if one was found.
    pub fn program(&self) -> Option<&Path> {
        self.program.as_deref()
    }

    /// Uses another gh program (or none, which makes every call fail with
    /// [`Error::GhMissing`]).
    pub fn set_program(&mut self, program: Option<PathBuf>) {
        self.program = program;
    }

    /// Sets how long reads and writes may run before gh is killed and the
    /// call fails with [`Error::TimedOut`]. 30 s and 2 min by default.
    pub fn set_timeouts(&mut self, read: Duration, write: Duration) {
        self.read_timeout = read;
        self.write_timeout = write;
    }

    /// The repository's page, for "open on GitHub".
    pub fn web_url(&self) -> String {
        format!("https://{}/{}/{}", self.host, self.owner, self.name)
    }

    /// A pull request's page, for "open on GitHub" and "copy link". The
    /// same as [`PullRequest::url`] without asking GitHub.
    pub fn pull_request_url(&self, number: u32) -> String {
        format!("{}/pull/{number}", self.web_url())
    }

    /// `[HOST/]OWNER/REPO` as gh's `--repo` takes it.
    pub(crate) fn repo_arg(&self) -> String {
        format!("{}/{}/{}", self.host, self.owner, self.name)
    }

    /// The argv of a GraphQL call; the body goes on stdin.
    pub(crate) fn graphql_args(&self) -> Vec<String> {
        ["api", "graphql", "--hostname", &self.host, "--input", "-"].map(String::from).to_vec()
    }

    /// Runs gh with `inv`, in the working tree when there is one (gh pr
    /// checkout needs it) and in `/` otherwise.
    pub(crate) fn run(&self, inv: Invocation, timeout: Duration, max_stdout: Option<usize>) -> Result<crate::run::Output> {
        let program = self.program.as_ref().ok_or(Error::GhMissing)?;
        let mut cmd = Command::new(program);
        let dir = self.root.as_deref().filter(|d| d.is_dir()).unwrap_or(Path::new("/"));
        cmd.args(&inv.args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1")
            .env("GH_SPINNER_DISABLED", "1")
            .env("GH_PAGER", "cat")
            .env("PAGER", "cat")
            .env("NO_COLOR", "1")
            .env("CLICOLOR", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            // Its own group, so a time-out also kills the git gh started.
            .process_group(0);
        for name in GH_ENV.iter().chain(REPO_ENV) {
            cmd.env_remove(name);
        }
        run_process(&mut cmd, inv.stdin, Some(timeout), max_stdout, Program::Gh)
    }

    /// Runs gh and returns stdout when it succeeded, else the classified
    /// error.
    pub(crate) fn run_ok(&self, inv: Invocation, timeout: Duration) -> Result<Vec<u8>> {
        let out = self.run(inv, timeout, None)?;
        if out.status.success() {
            Ok(out.stdout)
        } else {
            Err(self.host_error(errors::classify(&out.stderr, out.status.code())))
        }
    }

    /// Sends a GraphQL request and returns its `data`.
    pub(crate) fn graphql(&self, req: &Request) -> Result<Value> {
        let timeout = if req.mutation { self.write_timeout } else { self.read_timeout };
        let out = self.run(Invocation { args: self.graphql_args(), stdin: Some(req.body()) }, timeout, None)?;
        errors::read_graphql(&out.stdout, &out.stderr, out.status.code(), req.mutation).map_err(|e| self.host_error(e))
    }

    /// Names the host in a not-signed-in error.
    fn host_error(&self, e: Error) -> Error {
        match e {
            Error::NotSignedIn(_) => Error::NotSignedIn(format!("Not signed in to {} · run gh auth login", self.host)),
            e => e,
        }
    }

    pub(crate) fn read_timeout(&self) -> Duration {
        self.read_timeout
    }

    pub(crate) fn write_timeout(&self) -> Duration {
        self.write_timeout
    }

    pub(crate) fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }
}

/// A host name as gh takes it: letters, digits, dots, dashes, and a port.
fn check_host(host: &str) -> Result<()> {
    let ok = !host.is_empty() && !host.starts_with(['-', '.']) && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    if ok { Ok(()) } else { Err(Error::InvalidName(format!("Not a valid GitHub host: {host:?}"))) }
}

/// An owner or repository name: GitHub allows letters, digits, `-`, `_`
/// and `.`; a leading `-` could also be read as a flag.
pub(crate) fn check_repo_part(part: &str) -> Result<()> {
    let ok = !part.is_empty() && !part.starts_with('-') && part != "." && part != ".." && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok { Ok(()) } else { Err(Error::InvalidName(format!("Not a valid GitHub owner or repository name: {part:?}"))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn gh() -> GitHub {
        let mut gh = GitHub::new("github.com", "nyx-term", "nyx").unwrap();
        gh.set_program(None);
        gh
    }

    #[test]
    fn names_are_checked() {
        assert!(GitHub::new("github.com", "nyx-term", "nyx.rs").is_ok());
        assert!(GitHub::new("ghe.example.com:8443", "Org_1", "a-b").is_ok());
        for (host, owner, name) in [("github.com", "-x", "nyx"), ("github.com", "a/b", "nyx"), ("github.com", "a", ".."), ("-h", "a", "b"), ("", "a", "b"), ("github.com", "a", "b c")] {
            assert!(matches!(GitHub::new(host, owner, name), Err(Error::InvalidName(_))), "{host} {owner} {name}");
        }
    }

    #[test]
    fn urls_and_repo_argument() {
        let gh = gh();
        assert_eq!(gh.web_url(), "https://github.com/nyx-term/nyx");
        assert_eq!(gh.pull_request_url(418), "https://github.com/nyx-term/nyx/pull/418");
        assert_eq!(gh.repo_arg(), "github.com/nyx-term/nyx");
        assert_eq!(gh.name_with_owner(), "nyx-term/nyx");
        assert_eq!(gh.graphql_args(), ["api", "graphql", "--hostname", "github.com", "--input", "-"]);
        assert_eq!(GitHub::new("GitHub.com", "a", "b").unwrap().host(), "github.com");
    }

    #[test]
    fn missing_gh_fails_every_call() {
        let gh = gh();
        assert_eq!(gh.pr_counts(), Err(Error::GhMissing));
        assert_eq!(gh.auth(), Err(Error::GhMissing));
    }

    #[test]
    fn request_body_is_one_json_object() {
        let req = Request::query("query($n: Int!) { x }", serde_json::json!({ "n": 1 }));
        let body: Value = serde_json::from_slice(&req.body()).unwrap();
        assert_eq!(body, serde_json::json!({ "query": "query($n: Int!) { x }", "variables": { "n": 1 } }));
    }
}
