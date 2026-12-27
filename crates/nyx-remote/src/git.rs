//! The repositories of the open tabs and what changed in them, as a phone
//! shows it.
//!
//! The names of the fields are the protocol, those of `Git.kt` in the app. What
//! the app has to be given is written also when it is null.

use serde::{Deserialize, Serialize};

use crate::agent::is_false;
use crate::clip;
use crate::limits::{MAX_DIFF_BYTES, MAX_DIFF_LINES, MAX_FILES, MAX_LINE, MAX_LIST_BYTES, MAX_PATH, MAX_REPOS, MAX_WORDS};

/// The repository of the folder of a tab.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repo {
    /// What the requests name it by.
    pub id: String,
    /// The name of its folder.
    pub name: String,
    pub folder: String,
    /// `None` on a detached HEAD.
    pub branch: Option<String>,
    /// The agent that runs in it and can write a message, or mend a commit
    /// that was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatus {
    pub files: Vec<ChangedFile>,
}

/// A file with changes. One that is staged only in part is there twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    pub path: String,
    pub kind: ChangeKind,
    pub staged: bool,
    pub added: u32,
    pub removed: u32,
    /// Where a file that was renamed was before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// What discarding this change does, when it can be discarded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discard: Option<DiscardKind>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscardKind {
    /// The file goes back to what is staged of it, or else to the last commit.
    Restore,
    /// The file is new, and is removed.
    Remove,
}

/// What came of a discard.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiscarded {
    /// How many files.
    pub discarded: u32,
    /// What takes it back, in the same repository.
    pub undo: String,
    /// Until when that is kept, in seconds since 1970. Much that is discarded
    /// later can make it go sooner.
    pub kept_until: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: String,
    pub hunks: Vec<Hunk>,
    /// There is more than was sent. The server says so too, when it cuts.
    #[serde(default, skip_serializing_if = "is_false")]
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub binary: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    pub old_start: u32,
    pub new_start: u32,
    /// What git writes after the numbers: the function that the lines are in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    pub lines: Vec<DiffLine>,
}

/// `old` is `None` for a line that was added, `new` for one that was removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineKind {
    Context,
    Added,
    Removed,
}

/// What came of a commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum CommitAnswer {
    Done(CommitDone),
    /// Git or a hook did not do it.
    Refused(GitRefusal),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitDone {
    /// The short id of the commit.
    pub id: String,
    /// The first line of its message.
    pub summary: String,
    /// How many files are in it.
    pub files: u32,
}

/// Why git did not do it: `what` in a sentence, and `words` as git or a hook
/// printed them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitRefusal {
    pub what: String,
    pub words: String,
}

/// As they are sent, each without those whose id is too long.
pub(crate) fn tidy_repos(mut repos: Vec<Repo>) -> Vec<Repo> {
    repos.retain(|repo| repo.id.len() <= MAX_PATH);
    for repo in &mut repos {
        clip::text(&mut repo.name, MAX_LINE);
        clip::text(&mut repo.folder, MAX_LINE);
        clip::maybe(&mut repo.branch, MAX_LINE);
        clip::maybe(&mut repo.agent, MAX_LINE);
    }
    clip::first(&mut repos, MAX_REPOS, MAX_LIST_BYTES);
    repos
}

impl GitStatus {
    pub(crate) fn tidy(mut self) -> Self {
        self.files.retain(|file| file.path.len() <= MAX_PATH);
        self.files.iter_mut().for_each(|file| _ = clip::maybe(&mut file.from, MAX_PATH));
        clip::first(&mut self.files, MAX_FILES, MAX_LIST_BYTES);
        self
    }
}

impl Hunk {
    /// Take away what does not fit in `lines` lines of `bytes` bytes together.
    /// Whether anything had to go.
    pub(crate) fn cut(&mut self, lines: usize, bytes: usize) -> bool {
        let mut cut = clip::maybe(&mut self.section, MAX_LINE);
        for line in &mut self.lines {
            cut |= clip::text(&mut line.text, MAX_LINE);
        }
        clip::first(&mut self.lines, lines, bytes) || cut
    }
}

impl FileDiff {
    pub(crate) fn tidy(mut self) -> Self {
        clip::text(&mut self.path, MAX_PATH);
        let (mut lines, mut bytes) = (MAX_DIFF_LINES, MAX_DIFF_BYTES);
        for mut hunk in std::mem::take(&mut self.hunks) {
            self.truncated |= clip::maybe(&mut hunk.section, MAX_LINE);
            let around = clip::size(&Hunk { section: hunk.section.clone(), lines: Vec::new(), ..hunk }) + 1;
            if lines == 0 || around > bytes {
                self.truncated = true;
                break;
            }
            let had = hunk.lines.len();
            self.truncated |= hunk.cut(lines, bytes - around);
            let left = hunk.lines.len();
            lines -= left;
            bytes = bytes.saturating_sub(clip::size(&hunk) + 1);
            if left > 0 || had == 0 {
                self.hunks.push(hunk);
            }
            if left < had {
                break;
            }
        }
        self
    }
}

impl CommitAnswer {
    pub(crate) fn tidy(mut self) -> Self {
        match &mut self {
            CommitAnswer::Done(done) => {
                clip::text(&mut done.id, MAX_LINE);
                clip::text(&mut done.summary, MAX_LINE);
            }
            CommitAnswer::Refused(refusal) => {
                clip::text(&mut refusal.what, MAX_LINE);
                clip::end(&mut refusal.words, MAX_WORDS);
            }
        }
        self
    }
}
