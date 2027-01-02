//! Git data for the NyX Git panel: the working tree, history with a graph
//! layout, branches and remotes, and parsed diffs.
//!
//! Everything goes through the `git` command-line program, run without a
//! shell and with its machine-readable output formats (`-z`, porcelain v2,
//! NUL-separated `--format`s). The parsers are pure functions over bytes, kept
//! apart from the code that runs git, so the panel's data model is testable on
//! fixtures. All calls block; run them on a worker thread.
//!
//! ```no_run
//! use nyx_git::{Repo, LogQuery, Graph};
//!
//! let repo = Repo::open("/path/to/checkout")?;
//! let status = repo.status()?;
//! println!("{} on {:?}, {} staged", repo.name(), status.head, status.staged.len());
//! let commits = repo.log(&LogQuery::default())?;
//! let mut graph = Graph::new();
//! for commit in &commits {
//!     let row = graph.row(&commit.sha, &commit.parents);
//!     println!("lane {} {}", row.lane, commit.subject);
//! }
//! # Ok::<(), nyx_git::Error>(())
//! ```
//!
//! Paths stay as [`PathBuf`](std::path::PathBuf) (exact bytes; file names
//! may hold newlines or invalid UTF-8). Text meant only for display, such as
//! diff lines and commit messages, is converted lossily to `String`.
//!
//! Pull requests, reviews and checks on GitHub are in [`github`], through
//! the GitHub CLI (`gh`) the user is signed in with.

mod branch;
mod commit;
mod commit_for;
mod compare;
mod diff;
mod discard;
mod error;
pub mod github;
mod graph;
mod log;
mod repo;
mod run;
mod scratch;
mod status;
mod sync;
mod tree;
mod turns;
mod words;
mod worktree;

pub use branch::{Branch, Branches, PushTarget, Remote, RemoteBranch, RemoteUrl, UniqueCommits};
pub use commit::{CommitRefusal, Committed, NotCommitted};
pub use commit_for::{Blob, CommitFor, CommittedFor, FoundCommit, LineChange, Mode, NotCommittedFor, Untrusted};
pub use diff::{Diff, DiffLimits, DiffLine, FileDiff, Hunk, LineKind, SplitRow, parse_diff, split_rows};
pub use discard::{Discard, Discarded, KEPT_FOR, MAX_DISCARD, MAX_KEPT, kept_copy, prune_kept};
pub use error::{Error, Result};
pub use graph::{Edge, Graph, GraphRow};
pub use log::{Commit, CommitDetail, LogQuery, LogScope, RefKind, RefLabel};
pub use repo::Repo;
pub use status::{FileChange, FileStatus, Group, Head, LineCounts, Operation, Status, Upstream};
pub use sync::PushMode;
pub use worktree::{
    Clash, CommitFiles, Content, Differences, FoundJoin, FoundJoins, How, Joined, JoinedAll, Landed, Landing, Losses, MAX_JOIN, Moved, NotLanded, Removed, Replanted, SeenFile, Snapshot, Worktree,
};
