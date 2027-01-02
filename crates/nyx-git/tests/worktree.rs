//! Worktrees for seats in real repositories: made, looked at, removed, made
//! again. What the person has is compared byte for byte.

mod lab;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use lab::{Lab, apart, commit, git, head, try_git, write};
use nyx_git::{Content, Moved, Removed, Repo, Snapshot};

fn names(files: &[PathBuf]) -> Vec<&str> {
    files.iter().map(|file| file.to_str().unwrap()).collect()
}

#[test]
fn worktree_is_made_on_a_branch_of_its_own_and_listed() {
    if apart() {
        return;
    }
    let lab = Lab::new("made");
    lab.messy();
    // A hook of the repository would run in the new folder.
    lab::script(&lab.dir.join(".git/hooks/post-checkout"), "touch hook-ran");
    let was = lab.person();
    let at = lab.at("codex ☃");
    let made = lab.repo.add_worktree(&at, "council/x/codex", "main").unwrap();
    assert_eq!((made.path.as_path(), made.branch.as_deref(), made.head.as_deref()), (at.as_path(), Some("council/x/codex"), Some(lab.base.as_str())));
    assert!(!made.main && made.locked.is_none() && made.gone.is_none());
    assert_eq!(fs::read_to_string(at.join("ü/č.txt")).unwrap(), "c\n");
    assert!(!at.join("hook-ran").exists() && !at.join("ü/new ☃.txt").exists());

    let seat = lab.repo.open_worktree(&at).unwrap();
    assert_eq!(seat, Repo::open(&at).unwrap());
    assert_eq!(seat.common_dir().unwrap(), lab.dir.join(".git"));
    let all = seat.worktrees().unwrap();
    assert_eq!(all.iter().map(|tree| (tree.path.as_path(), tree.main)).collect::<Vec<_>>(), [(lab.dir.as_path(), true), (at.as_path(), false)]);
    assert_eq!(lab.person(), was);
}

#[test]
fn worktree_is_not_made_where_it_does_not_belong() {
    if apart() {
        return;
    }
    let lab = Lab::new("refused");
    let was = lab.person();
    let seat = lab.seat("codex");
    let refused = |at: &Path, branch: &str, from: &str, why: &str| {
        let e = lab.repo.add_worktree(at, branch, from).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
    };
    refused(&lab.at("other"), "council/x/codex", "main", "There is a branch");
    refused(&lab.at("codex"), "council/x/b", "main", "There is something in");
    refused(&lab.dir.join("trees/b"), "council/x/b", "main", "is inside of");
    refused(&seat.root().join("b"), "council/x/b", "main", "is inside of");
    refused(Path::new("trees/b"), "council/x/b", "main", "not the whole path");
    refused(&lab.at("b"), "-b", "main", "not a valid branch name");
    refused(&lab.at("b"), "council/x/b", "nothing", "");
    // The branch goes again when git cannot make the folder.
    write(&lab.top, "trees/file", "");
    refused(&lab.at("file/b"), "council/x/b", "main", "");
    assert_eq!(try_git(&lab.dir, &["branch", "--list", "council/x/b"]).unwrap(), "");
    assert_eq!(lab.repo.worktrees().unwrap().len(), 2);
    assert_eq!(lab.person(), was);
}

#[test]
fn worktree_that_leads_elsewhere_is_not_opened() {
    if apart() {
        return;
    }
    let lab = Lab::new("leads");
    let seat = lab.seat("codex");
    let other = lab.top.join("other");
    fs::create_dir_all(&other).unwrap();
    git(&other, &["init", "-q"]);
    fs::write(seat.root().join(".git"), format!("gitdir: {}\n", other.join(".git").display())).unwrap();
    assert!(lab.repo.open_worktree(seat.root()).unwrap_err().to_string().contains("does not lead to this repository"));
    fs::remove_file(seat.root().join(".git")).unwrap();
    symlink(other.join(".git"), seat.root().join(".git")).unwrap();
    assert!(lab.repo.open_worktree(seat.root()).is_err());
    assert!(lab.repo.open_worktree(&other).unwrap_err().to_string().contains("is not a worktree"));
    assert!(lab.repo.open_worktree(&lab.dir).is_err());
}

#[test]
fn worktree_is_removed_only_when_nothing_is_lost() {
    if apart() {
        return;
    }
    let lab = Lab::new("removed");
    lab.messy();
    let was = lab.person();
    let seat = lab.seat("codex");
    let at = seat.root().to_path_buf();
    let kept = || match lab.repo.remove_worktree(&at).unwrap() {
        Removed::Kept(losses) => {
            assert!(at.join("a.txt").exists() && !losses.is_empty());
            losses
        }
        Removed::Done => panic!("it was removed"),
    };
    // Files.
    write(&at, "a.txt", "changed\n");
    write(&at, "sub dir/né.txt", "new\n");
    write(&at, "built/out", "built\n");
    git(&at, &["rm", "-q", "--", "b with space.txt"]);
    let losses = kept();
    assert_eq!((names(&losses.changed), names(&losses.untracked), names(&losses.ignored)), (vec!["a.txt", "b with space.txt"], vec!["sub dir/né.txt"], vec!["built/"]));
    assert!(losses.commits.is_empty());
    // Commits in no other branch. A tag is no branch.
    let sha = commit(&at, "Work of the seat");
    git(&at, &["tag", "kept"]);
    let losses = kept();
    assert_eq!(losses.commits.iter().map(|commit| (commit.sha.as_str(), commit.subject.as_str())).collect::<Vec<_>>(), [(sha.as_str(), "Work of the seat")]);
    assert!(losses.changed.is_empty() && losses.untracked.is_empty());
    // On no branch they count as well.
    git(&at, &["switch", "-q", "--detach"]);
    git(&at, &["branch", "-q", "-D", "council/x/codex"]);
    assert_eq!(kept().commits.len(), 1);
    git(&at, &["switch", "-q", "-c", "council/x/codex"]);
    // Locked.
    git(&lab.dir, &["branch", "council/x/joined", &sha]);
    git(&lab.dir, &["worktree", "lock", "--reason", "on a disk", at.to_str().unwrap()]);
    assert!(lab.repo.remove_worktree(&at).unwrap_err().to_string().contains("on a disk"));
    git(&lab.dir, &["worktree", "unlock", at.to_str().unwrap()]);
    // In another branch: gone, and the branch stays.
    let losses = lab.repo.worktree_losses(&at).unwrap();
    assert!(losses.is_empty() && names(&losses.ignored) == ["built/"]);
    assert_eq!(lab.repo.remove_worktree(&at).unwrap(), Removed::Done);
    assert!(!at.exists());
    assert_eq!(git(&lab.dir, &["rev-parse", "council/x/codex"]), sha);
    assert!(lab.repo.remove_worktree(&at).is_err() && lab.repo.remove_worktree(&lab.dir).is_err());
    assert_eq!(lab.person(), was);
}

#[test]
fn worktree_that_is_gone_is_made_again() {
    if apart() {
        return;
    }
    let lab = Lab::new("again");
    let was = lab.person();
    let seat = lab.seat("codex");
    let at = seat.root().to_path_buf();
    write(&at, "a.txt", "committed\n");
    let sha = commit(&at, "Work");
    write(&at, "ü/č.txt", "staged only\n");
    git(&at, &["add", "-A"]);
    let again = |tip: &str| lab.repo.remake_worktree(&at, "council/x/codex", tip);

    // The folder is gone. What was staged in it is not.
    fs::remove_dir_all(&at).unwrap();
    assert!(lab.repo.worktrees().unwrap()[1].gone.is_some());
    assert!(lab.repo.open_worktree(&at).is_err());
    let Removed::Kept(losses) = lab.repo.remove_worktree(&at).unwrap() else { panic!("it was removed") };
    assert_eq!((names(&losses.changed), losses.commits.len()), (vec!["ü/č.txt"], 1));
    let made = again(&lab.base).unwrap();
    assert_eq!((made.head.as_deref(), made.gone), (Some(sha.as_str()), None), "the branch tells, and not the commit that was known");
    assert_eq!(git(&at, &["status", "--porcelain", "-z"]), "M  ü/č.txt\0");
    assert_eq!(fs::read_to_string(at.join("ü/č.txt")).unwrap(), "staged only\n");
    git(&at, &["restore", "--staged", "--worktree", "."]);

    // The folder and what git knew of it are gone.
    fs::remove_dir_all(&at).unwrap();
    git(&lab.dir, &["worktree", "prune"]);
    assert_eq!(again(&lab.base).unwrap().head, Some(sha.clone()));

    // The branch is gone, and its last commit is there.
    git(&lab.dir, &["update-ref", "-d", "refs/heads/council/x/codex"]);
    assert!(lab.repo.remove_worktree(&at).unwrap_err().to_string().contains("branch"));
    assert_eq!(again(&sha).unwrap().head, Some(sha.clone()));
    assert_eq!(git(&at, &["status", "--porcelain"]), "");

    // Both.
    git(&lab.dir, &["update-ref", "-d", "refs/heads/council/x/codex"]);
    fs::remove_dir_all(&at).unwrap();
    assert_eq!(again(&sha).unwrap().head, Some(sha.clone()));
    assert_eq!(git(&at, &["status", "--porcelain"]), "");

    // Git was killed while it made one.
    let admin = seat.git_dir().to_path_buf();
    fs::write(admin.join("locked"), "initializing\n").unwrap();
    fs::remove_file(admin.join("index")).unwrap();
    fs::remove_file(at.join("a.txt")).unwrap();
    let made = again(&sha).unwrap();
    assert_eq!(made.locked, None);
    assert_eq!(git(&at, &["status", "--porcelain"]), "");

    // Something else is there now.
    fs::remove_dir_all(&at).unwrap();
    write(&at, "mine", "");
    assert!(again(&sha).unwrap_err().to_string().contains("There are files in"));
    assert!(lab.repo.remake_worktree(&at, "council/x/other", &sha).unwrap_err().to_string().contains("and not on council/x/other"));
    assert_eq!(lab.person(), was);
}

#[test]
fn worktree_snapshots_tell_what_somebody_changed() {
    if apart() {
        return;
    }
    let lab = Lab::new("snapshot");
    let seat = lab.seat("codex");
    let at = seat.root().to_path_buf();
    let clean = seat.snapshot().unwrap();
    assert!(clean.files.is_empty() && clean.operation.is_none());
    assert_eq!((clean.head.as_ref(), clean.branch.as_deref()), (Some(&lab.base), Some("council/x/codex")));

    write(&at, "a.txt", "changed\n");
    write(&at, "né w.txt", "new\n");
    write(&at, "x.log", "ignored\n");
    fs::remove_file(at.join("b with space.txt")).unwrap();
    symlink("../outside", at.join("link")).unwrap();
    let was = seat.snapshot().unwrap();
    assert_eq!(was.files.len(), 4, "files changed that are not committed");
    let content = |path: &str| was.files.iter().find(|file| file.path == Path::new(path)).map(|file| file.content.clone()).unwrap();
    assert_eq!((content("b with space.txt"), content("link")), (Content::Nothing, Content::Link("../outside".into())));
    let read: Snapshot = serde_json::from_str(&serde_json::to_string(&was).unwrap()).unwrap();
    assert_eq!(read, was);

    // Written again with the same: nothing was changed.
    write(&at, "a.txt", "changed\n");
    assert!(was.until(&seat.snapshot().unwrap()).is_empty());
    // As long as before, staged, and taken back.
    write(&at, "a.txt", "chanGed\n");
    git(&at, &["add", "né w.txt"]);
    git(&at, &["restore", "b with space.txt"]);
    let now = seat.snapshot().unwrap();
    let differ = was.until(&now);
    assert_eq!(names(&differ.files), ["a.txt", "b with space.txt", "né w.txt"]);
    assert!(!differ.head && !differ.branch && !differ.operation);
    // Committed by somebody.
    let sha = commit(&at, "By hand");
    let differ = now.until(&seat.snapshot().unwrap());
    assert!(differ.head && !differ.branch && differ.files.len() == 3);
    let commits = lab.repo.commits_since(&lab.base, &sha, 10).unwrap();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].files.iter().map(|file| file.path.to_str().unwrap()).collect::<Vec<_>>(), ["a.txt", "link", "né w.txt"]);
}

#[test]
fn worktree_targets_that_moved() {
    if apart() {
        return;
    }
    let lab = Lab::new("moved");
    let since = |known: &str| lab.repo.moved_since("refs/heads/main", known).unwrap();
    assert_eq!(since(&lab.base), Moved::Still);
    git(&lab.dir, &["mv", "ü/č.txt", "ü/moved.txt"]);
    let second = commit(&lab.dir, "Rename");
    let both = vec![PathBuf::from("ü/moved.txt"), PathBuf::from("ü/č.txt")];
    assert_eq!(since(&lab.base), Moved::Ahead { now: second.clone(), files: both.clone() });
    assert!(lab.repo.contains("main", &lab.base).unwrap() && lab.repo.contains("main", "main").unwrap());
    // Rewritten, and set back.
    git(&lab.dir, &["commit", "-q", "--amend", "-m", "Rename, in other words"]);
    let third = head(&lab.dir);
    assert_eq!(since(&second), Moved::Rewritten { now: third.clone(), files: Some(vec![]) });
    assert!(!lab.repo.contains(&third, &second).unwrap());
    git(&lab.dir, &["reset", "-q", "--hard", &lab.base]);
    assert_eq!(since(&third), Moved::Rewritten { now: lab.base.clone(), files: Some(both) });
    // The old commit is nowhere.
    let nowhere = "1".repeat(40);
    assert_eq!(since(&nowhere), Moved::Rewritten { now: lab.base.clone(), files: None });
    assert!(!lab.repo.contains("main", &nowhere).unwrap());
    // Another target with and without the base in it, and one that is gone.
    git(&lab.dir, &["branch", "with", &third]);
    git(&lab.dir, &["checkout", "-q", "--orphan", "without"]);
    git(&lab.dir, &["commit", "-q", "-m", "Another history"]);
    assert!(lab.repo.contains("refs/heads/with", &lab.base).unwrap() && !lab.repo.contains("refs/heads/without", &lab.base).unwrap());
    assert_eq!(lab.repo.moved_since("refs/heads/gone", &lab.base).unwrap(), Moved::Gone);
    assert!(lab.repo.moved_since("main", &lab.base).is_err() && lab.repo.moved_since("HEAD", &lab.base).is_err());
}
