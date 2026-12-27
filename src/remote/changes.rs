//! Files and diffs of `nyx_git` as a phone gets them.

mod new;

use nyx_git::{Discard, FileChange, FileStatus, Group};
use nyx_remote::{ChangeKind, ChangedFile, DiffLine, DiscardKind, FileDiff, Hunk, LineKind};

pub use new::Lines;

/// `added` are the lines of a file that is new, which git does not count.
pub fn file(file: &FileChange, group: Group, added: Option<u32>) -> ChangedFile {
    let kind = match file.status {
        _ if file.conflicted => ChangeKind::Conflicted,
        FileStatus::Unmerged => ChangeKind::Conflicted,
        FileStatus::Added | FileStatus::Copied => ChangeKind::Added,
        FileStatus::Deleted => ChangeKind::Deleted,
        FileStatus::Renamed => ChangeKind::Renamed,
        FileStatus::Untracked => ChangeKind::Untracked,
        _ => ChangeKind::Modified,
    };
    let lines = file.lines.unwrap_or(nyx_git::LineCounts { added: added.unwrap_or(0), removed: 0 });
    ChangedFile {
        path: file.path.to_string_lossy().into_owned(),
        kind,
        staged: group == Group::Staged,
        added: lines.added,
        removed: lines.removed,
        from: file.orig_path.as_ref().filter(|_| kind == ChangeKind::Renamed).map(|path| path.to_string_lossy().into_owned()),
        discard: file.discard(group).ok().map(|does| match does {
            Discard::Restore => DiscardKind::Restore,
            Discard::Remove => DiscardKind::Remove,
        }),
    }
}

/// The diff of the file at `path`, which `diff` is all of.
pub fn diff(path: &str, diff: nyx_git::Diff) -> FileDiff {
    let truncated = diff.truncated || diff.files.iter().any(|file| file.truncated);
    let binary = diff.files.iter().any(|file| file.binary);
    FileDiff { path: path.into(), hunks: diff.files.iter().flat_map(|file| &file.hunks).map(hunk).collect(), truncated, binary }
}

pub fn hunk(hunk: &nyx_git::Hunk) -> Hunk {
    Hunk { old_start: hunk.old_start, new_start: hunk.new_start, section: section(&hunk.header), lines: hunk.lines.iter().map(line).collect() }
}

/// What git writes after the numbers of `header`. That of a conflict has one more `@`
/// for each side.
pub fn section(header: &str) -> Option<String> {
    let numbers = header.trim_start_matches('@');
    let mark = &header[..header.len() - numbers.len()];
    let rest = numbers.split_once(mark).filter(|_| mark.len() > 1)?.1.trim();
    (!rest.is_empty()).then(|| rest.into())
}

pub fn line(line: &nyx_git::DiffLine) -> DiffLine {
    let kind = match line.kind {
        nyx_git::LineKind::Context => LineKind::Context,
        nyx_git::LineKind::Added => LineKind::Added,
        nyx_git::LineKind::Removed => LineKind::Removed,
    };
    DiffLine { kind, old: line.old_line, new: line.new_line, text: line.text.clone() }
}
