//! Joining the work of seats and landing it, in real repositories, and what is
//! found after each step at which it can be broken off.

mod lab;

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use lab::{Lab, apart, commit, git, head, script, try_git, write};
use nyx_git::{FoundJoin, How, Joined, Landed, Landing, NotLanded, Operation, Repo, Replanted};

/// A lab with the work of two seats, committed, and the worktree to join in.
struct Work {
    lab: Lab,
    one: String,
    two: String,
    joined: Repo,
}

/// `same`: both change the same lines, and one removes what the other changes.
fn work(name: &str, same: bool) -> Work {
    let lab = Lab::new(name);
    let (one, two) = (lab.seat("one"), lab.seat("two"));
    let text = |line: usize, to: &str| (1..=20).map(|n| if n == line { format!("{to}\n") } else { format!("{n}\n") }).collect::<String>();
    write(one.root(), "a.txt", &text(3, "one"));
    write(one.root(), "by one é.txt", "one\n");
    write(two.root(), "a.txt", &(if same { format!("top\n{}", text(3, "two\nand two")) } else { text(15, "two") }));
    if same {
        write(one.root(), "ü/č.txt", "one\n");
        fs::remove_file(two.root().join("ü/č.txt")).unwrap();
    }
    let (one, two) = (commit(one.root(), "One"), commit(two.root(), "Two"));
    lab.messy();
    let joined = lab.seat("joined");
    Work { lab, one, two, joined }
}

impl Work {
    fn land(&self, joined: &str, how: How) -> Landed {
        self.lab.repo.land(Landing { target: "refs/heads/main", tip: &self.lab.base, joined, how }).unwrap()
    }
}

#[test]
fn worktree_join_of_what_goes_together() {
    if apart() {
        return;
    }
    let Work { lab, one, two, joined } = work("clean", false);
    let was = lab.person();
    // Hooks that the work of a seat could have brought are not run.
    for hook in ["pre-merge-commit", "commit-msg", "prepare-commit-msg", "post-merge"] {
        script(&lab.dir.join(".git/hooks").join(hook), "touch hook-ran; exit 1");
    }
    assert_eq!(joined.find_join(&lab.base, &one).unwrap(), FoundJoin::NeverBegan { left: vec![] });
    let Joined::Done(first) = joined.join(&lab.base, &one, "Join one\n\n# kept").unwrap() else { panic!() };
    // It is made, and nobody wrote so.
    assert_eq!(joined.find_join(&lab.base, &one).unwrap(), FoundJoin::Made(first.clone()));
    let Joined::Done(second) = joined.join(&first, &two, "Join two").unwrap() else { panic!() };
    assert_eq!(git(joined.root(), &["log", "-1", "--format=%P %s %an"]), format!("{first} {two} Join two Person"));
    assert_eq!(git(joined.root(), &["log", "-1", "--format=%P|%B", &first]), format!("{} {one}|Join one\n\n# kept", lab.base));
    assert_eq!(joined.find_join(&lab.base, &one).unwrap(), FoundJoin::Made(first.clone()), "with more on top");
    assert_eq!(joined.find_join(&first, &two).unwrap(), FoundJoin::Made(second.clone()));
    assert_eq!(joined.find_join(&lab.base, &two).unwrap(), FoundJoin::NeverBegan { left: vec![] }, "other parents are another merge");
    assert_eq!(joined.join(&second, &one, "Again").unwrap(), Joined::AlreadyIn);
    let found = joined.find_joins(&lab.base, &[&one, &two]).unwrap();
    assert_eq!((found.made, found.next), (vec![first, second], None));
    assert_eq!(fs::read_to_string(joined.root().join("by one é.txt")).unwrap(), "one\n");
    assert!(!joined.root().join("hook-ran").exists());
    assert_eq!(lab.person(), was);
}

#[test]
fn worktree_join_with_conflicts_is_told_and_given_up() {
    if apart() {
        return;
    }
    let Work { lab, one, two, joined } = work("conflicts", true);
    // What a setting of the person would solve by itself is a conflict still.
    git(&lab.dir, &["config", "rerere.enabled", "true"]);
    git(&lab.dir, &["config", "rerere.autoUpdate", "true"]);
    let was = lab.person();
    let all = joined.join_all(&lab.base, &[(&one, "Join one"), (&two, "Join two")]).unwrap();
    assert_eq!(all.made.len(), 1);
    let Some(Joined::Conflicts(clashes)) = all.stopped else { panic!("{:?}", all.stopped) };
    assert_eq!(clashes.iter().map(|clash| (clash.path.clone(), clash.there)).collect::<Vec<_>>(), [(PathBuf::from("a.txt"), (true, true)), (PathBuf::from("ü/č.txt"), (true, false))]);
    assert_eq!(clashes[0].lines.len(), 1);
    let (ours, theirs) = &clashes[0].lines[0];
    assert!(ours.contains(&3) && theirs.contains(&4) && theirs.contains(&5), "{ours:?} {theirs:?}");

    // NyX ended here: it is found, and given up.
    let onto = &all.made[0];
    assert_eq!(joined.find_join(onto, &two).unwrap(), FoundJoin::BrokenOff);
    let found = joined.find_joins(&lab.base, &[&one, &two]).unwrap();
    assert_eq!((found.made, found.next), (all.made.clone(), Some(FoundJoin::BrokenOff)));
    assert!(joined.join(onto, &two, "Again").unwrap_err().to_string().contains("merge is under way"));
    assert!(joined.abort_join(&one).unwrap_err().to_string().contains("another one"));
    assert!(joined.abort_join(&two).unwrap());
    assert!(!joined.abort_join(&two).unwrap(), "there is none any more");
    assert_eq!(joined.find_join(onto, &two).unwrap(), FoundJoin::NeverBegan { left: vec![] });
    assert_eq!(&head(joined.root()), onto);
    // And offered again.
    assert!(matches!(joined.join(onto, &two, "Again").unwrap(), Joined::Conflicts(_)));
    assert_eq!(lab.person(), was);
}

#[test]
fn worktree_join_that_was_killed_is_told_by_looking() {
    if apart() {
        return;
    }
    let Work { lab, one, two, joined } = work("killed", false);
    let at = joined.root().to_path_buf();
    // Before the commit, with all of it merged.
    git(&at, &["merge", "--no-ff", "--no-commit", "-q", &one]);
    assert_eq!(joined.find_join(&lab.base, &one).unwrap(), FoundJoin::BrokenOff);
    assert_eq!(joined.find_join(&lab.base, &two).unwrap(), FoundJoin::Another(Operation::Merge));
    assert!(joined.abort_join(&one).unwrap());
    assert_eq!(git(&at, &["status", "--porcelain"]), "");
    // While it wrote the files: there is no sign of a merge, but the files.
    write(&at, "by one é.txt", "one\n");
    assert_eq!(joined.find_join(&lab.base, &one).unwrap(), FoundJoin::NeverBegan { left: vec!["by one é.txt".into()] });
    assert!(joined.join(&lab.base, &one, "Join").unwrap_err().to_string().contains("by one é.txt"));
    fs::remove_file(at.join("by one é.txt")).unwrap();
    // With a lock left behind, which is told and stays.
    let lock = joined.git_dir().join("index.lock");
    fs::write(&lock, "").unwrap();
    assert!(joined.index_lock().is_some_and(|since| SystemTime::now().duration_since(since).unwrap() < Duration::from_secs(60)));
    assert!(joined.join(&lab.base, &one, "Join").unwrap_err().to_string().contains("index.lock"));
    assert!(lock.exists());
    fs::remove_file(&lock).unwrap();
    assert!(joined.index_lock().is_none());
    // Killed for real: when it is about to commit, and while it writes the files.
    script(&lab.top.join("killer"), "kill -9 $PPID");
    git(&lab.dir, &["config", "commit.gpgSign", "true"]);
    git(&lab.dir, &["config", "gpg.program", lab.top.join("killer").to_str().unwrap()]);
    assert!(matches!(joined.join(&lab.base, &one, "Join").unwrap(), Joined::BrokenOff(_)));
    assert_eq!(joined.find_join(&lab.base, &one).unwrap(), FoundJoin::BrokenOff);
    assert!(joined.abort_join(&one).unwrap());
    git(&lab.dir, &["config", "commit.gpgSign", "false"]);
    git(&lab.dir, &["config", "filter.kill.smudge", "kill -9 $PPID"]);
    fs::write(lab.dir.join(".git/info/attributes"), "by* filter=kill\n").unwrap();
    assert!(matches!(joined.join(&lab.base, &one, "Join").unwrap(), Joined::BrokenOff(_)));
    let found = joined.find_join(&lab.base, &one).unwrap();
    assert!(matches!(&found, FoundJoin::NeverBegan { left } if !left.is_empty()), "{found:?}");
    assert!(joined.index_lock().is_some() && head(&at) == lab.base);
    // So it is joined in another worktree.
    fs::remove_file(lab.dir.join(".git/info/attributes")).unwrap();
    let joined = lab.seat("joined-2");
    // A commit that cannot be signed leaves the merge under way.
    git(&lab.dir, &["config", "commit.gpgSign", "true"]);
    git(&lab.dir, &["config", "gpg.program", "/usr/bin/false"]);
    let came = joined.join(&lab.base, &one, "Join").unwrap();
    assert!(matches!(&came, Joined::BrokenOff(why) if !why.is_empty()), "{came:?}");
    joined.abort_join(&one).unwrap();
    assert_eq!(joined.find_join(&lab.base, &one).unwrap(), FoundJoin::NeverBegan { left: vec![] });
}

#[test]
fn worktree_join_never_in_a_folder_of_the_person() {
    if apart() {
        return;
    }
    let Work { lab, one, two, joined } = work("where", false);
    let was = lab.person();
    assert!(lab.repo.join(&lab.base, &one, "Join").unwrap_err().to_string().contains("the folder of the repository itself"));
    assert!(lab.repo.abort_join(&one).is_err() && lab.repo.replant(&lab.base, &lab.base, &one, true).is_err());
    let own = lab.at("own");
    git(&lab.dir, &["worktree", "add", "-q", "-b", "feature", own.to_str().unwrap()]);
    assert!(lab.repo.open_worktree(&own).unwrap().join(&lab.base, &one, "Join").unwrap_err().to_string().contains("not a branch that NyX made"));
    assert!(joined.join(&one, &two, "Join").unwrap_err().to_string().contains("not at the commit to join onto"));
    let six = [(one.as_str(), "x"); 6];
    assert!(joined.join_all(&lab.base, &six).is_err() && joined.join_all(&lab.base, &[]).is_err());
    assert_eq!(head(joined.root()), lab.base);
    assert_eq!(lab.person(), was);
}

#[test]
fn worktree_join_lands_where_the_branch_is_checked_out() {
    if apart() {
        return;
    }
    let work = work("land", false);
    let (lab, joined) = (&work.lab, &work.joined);
    let all = joined.join_all(&lab.base, &[(&work.one, "Join one"), (&work.two, "Join two")]).unwrap();
    let last = all.made.last().unwrap();
    script(&lab.dir.join(".git/hooks/post-merge"), "touch hook-ran");
    let was = lab.person();
    let refused = |why: NotLanded| {
        assert_eq!(work.land(last, How::FastForward), Landed::Refused(why));
        assert_eq!(head(&lab.dir), lab.base);
    };
    // Changes of the person where it would write: in a file, staged, new, and one
    // that git ignores.
    write(&lab.dir, "a.txt", "mine\n");
    write(&lab.dir, "by one é.txt", "mine too\n");
    refused(NotLanded::WouldOverwrite(vec!["a.txt".into(), "by one é.txt".into()]));
    fs::write(lab.dir.join(".git/info/exclude"), "by one*\n").unwrap();
    git(&lab.dir, &["add", "a.txt"]);
    refused(NotLanded::WouldOverwrite(vec!["a.txt".into(), "by one é.txt".into()]));
    assert_eq!(fs::read_to_string(lab.dir.join("by one é.txt")).unwrap(), "mine too\n");
    fs::remove_file(lab.dir.join("by one é.txt")).unwrap();
    git(&lab.dir, &["restore", "--staged", "--worktree", "a.txt"]);
    // A merge of the person is under way.
    fs::write(lab.dir.join(".git/MERGE_HEAD"), &work.one).unwrap();
    refused(NotLanded::UnderWay(Operation::Merge));
    fs::remove_file(lab.dir.join(".git/MERGE_HEAD")).unwrap();

    // What does not overlap stays as it was, staged or not.
    assert_eq!(work.land(last, How::FastForward), Landed::Done(last.clone()));
    assert_eq!(&head(&lab.dir), last);
    let now = lab.person();
    for file in ["b with space.txt", "ü/č.txt", "ü/new ☃.txt", "built/out"] {
        assert_eq!(now[&PathBuf::from(file)], was[&PathBuf::from(file)], "{file}");
    }
    assert_eq!(git(&lab.dir, &["show", ":b with space.txt"]), "staged");
    assert_eq!(git(&lab.dir, &["status", "--porcelain", "-z"]), "MM b with space.txt\0 M ü/č.txt\0?? ü/new ☃.txt\0");
    assert!(!lab.dir.join("hook-ran").exists());
    assert!(lab.repo.contains("refs/heads/main", last).unwrap(), "how a landing is told after a crash");
}

#[test]
fn worktree_join_is_not_landed_when_the_target_moved() {
    if apart() {
        return;
    }
    let work = work("target", false);
    let (lab, joined) = (&work.lab, &work.joined);
    let Joined::Done(made) = joined.join(&lab.base, &work.one, "Join").unwrap() else { panic!() };
    git(&lab.dir, &["commit", "-q", "--allow-empty", "-m", "Somebody was faster", "--only"]);
    let (moved, was) = (head(&lab.dir), lab.person());
    assert_eq!(work.land(&made, How::FastForward), Landed::Refused(NotLanded::Moved(Some(moved.clone()))));
    assert_eq!(work.land(&made, How::Merge("Land")), Landed::Refused(NotLanded::Moved(Some(moved.clone()))));
    let land = |target: &str, tip: &str, joined: &str| lab.repo.land(Landing { target, tip, joined, how: How::FastForward }).unwrap();
    assert_eq!(land("refs/heads/main", &moved, &made), Landed::Refused(NotLanded::NotOnTip));
    assert_eq!(land("refs/heads/main", &moved, &lab.base), Landed::Refused(NotLanded::NothingNew));
    assert_eq!(land("refs/heads/gone", &moved, &made), Landed::Refused(NotLanded::Moved(None)));
    assert!(lab.repo.land(Landing { target: "main", tip: &moved, joined: &made, how: How::FastForward }).is_err());
    assert_eq!(lab.person(), was);
}

#[test]
fn worktree_join_lands_on_a_branch_that_nobody_has_open() {
    if apart() {
        return;
    }
    let work = work("closed", false);
    let (lab, joined) = (&work.lab, &work.joined);
    let Joined::Done(made) = joined.join(&lab.base, &work.one, "Join").unwrap() else { panic!() };
    git(&lab.dir, &["branch", "release", &lab.base]);
    let was = lab.person();
    let landing = Landing { target: "refs/heads/release", tip: &lab.base, joined: &made, how: How::Merge("Land the queue\n") };
    // A worktree that is about to rewrite it does not say that it has it.
    let at = lab.at("own");
    git(&lab.dir, &["worktree", "add", "-q", at.to_str().unwrap(), "release"]);
    let own = Repo::open(&at).unwrap();
    git(&at, &["switch", "-q", "--detach"]);
    fs::create_dir(own.git_dir().join("rebase-merge")).unwrap();
    fs::write(own.git_dir().join("rebase-merge/head-name"), "refs/heads/release\n").unwrap();
    assert_eq!(lab.repo.land(landing).unwrap(), Landed::Refused(NotLanded::UnderWay(Operation::Rebase)));
    fs::remove_dir_all(own.git_dir().join("rebase-merge")).unwrap();

    let Landed::Done(new) = lab.repo.land(landing).unwrap() else { panic!() };
    assert_eq!(git(&lab.dir, &["log", "-1", "--format=%H %P %s %cn", "release"]), format!("{new} {} {made} Land the queue Person", lab.base));
    assert_eq!(git(&lab.dir, &["diff", "--stat", &new, &made]), "");
    assert_eq!(lab.person(), was);
}

#[test]
fn worktree_join_without_the_changes_of_the_person() {
    if apart() {
        return;
    }
    let lab = Lab::new("with-changes");
    assert_eq!(lab.repo.snapshot_commit().unwrap(), None);
    lab.messy();
    let was = lab.person();
    let start = lab.repo.snapshot_commit().unwrap().unwrap();
    assert_eq!(lab.person(), was);
    assert_eq!(git(&lab.dir, &["show", &format!("{start}:b with space.txt")]), "staged\nand more");
    assert!(try_git(&lab.dir, &["show", &format!("{start}:ü/new ☃.txt")]).is_err());

    // A seat starts from it, and its work is put on the real base.
    let at = lab.at("one");
    lab.repo.add_worktree(&at, "council/x/one", &start).unwrap();
    write(&at, "a.txt", "one\n");
    commit(&at, "First");
    write(&at, "second", "two\n");
    let tip = commit(&at, "Second");
    git(&lab.dir, &["config", "rebase.updateRefs", "true"]);
    let joined = lab.seat("joined");
    let Replanted::Done(new) = joined.replant(&lab.base, &start, &tip, false).unwrap() else { panic!() };
    assert_eq!(git(&lab.dir, &["log", "--format=%s", &new]), "Second\nFirst\nBase");
    assert_eq!(git(&lab.dir, &["show", &format!("{new}:b with space.txt")]), "b");
    assert_eq!((head(&at), head(joined.root())), (tip.clone(), lab.base.clone()), "no branch moved");
    assert_eq!(joined.head_branch().unwrap().as_deref(), Some("council/x/joined"));
    assert!(matches!(joined.join(&lab.base, &new, "Join").unwrap(), Joined::Done(_)));

    // Work on the lines of the person does not go without them.
    write(&at, "b with space.txt", "staged\nand mine\n");
    let tip = commit(&at, "On top of the person's");
    let onto = head(joined.root());
    let Replanted::Conflicts(clashes) = joined.replant(&lab.base, &start, &tip, true).unwrap() else { panic!() };
    assert_eq!(clashes[0].path, PathBuf::from("b with space.txt"));
    assert_eq!((head(joined.root()), git(joined.root(), &["status", "--porcelain"])), (onto.clone(), String::new()));

    // Broken off in the middle.
    assert!(try_git(joined.root(), &["rebase", "--onto", &lab.base, &start, &tip]).is_err());
    joined.abort_replant("council/x/joined").unwrap();
    assert_eq!((head(joined.root()), joined.status().unwrap().operation), (onto, None));
    assert!(joined.abort_replant("main").is_err());
    assert_eq!(lab.person(), was);
}

#[test]
fn worktree_join_is_not_given_up_with_the_work_of_somebody_in_it() {
    if apart() {
        return;
    }
    let Work { lab, one, two, joined } = work("solved", true);
    let at = joined.root().to_path_buf();
    joined.join(&lab.base, &one, "Join one").unwrap();
    let onto = head(&at);
    assert!(matches!(joined.join(&onto, &two, "Join two").unwrap(), Joined::Conflicts(_)));
    let left = fs::read(at.join("a.txt")).unwrap();
    // Somebody solves it, and has not committed it yet.
    write(&at, "a.txt", "solved by hand\n");
    assert!(joined.abort_join(&two).unwrap_err().to_string().contains("a.txt"));
    git(&at, &["add", "a.txt"]);
    assert!(joined.abort_join(&two).unwrap_err().to_string().contains("a.txt"));
    assert_eq!(fs::read_to_string(at.join("a.txt")).unwrap(), "solved by hand\n");
    // As git left it, it goes, and so it does when giving up was broken off.
    git(&at, &["checkout", "-q", "--merge", "--", "a.txt"]);
    fs::write(at.join("a.txt"), left).unwrap();
    fs::write(at.join("ü/č.txt"), git(&at, &["show", "HEAD:ü/č.txt"]) + "\n").unwrap();
    assert!(joined.abort_join(&two).unwrap());
    assert_eq!((head(&at), git(&at, &["status", "--porcelain"])), (onto, String::new()));
}

#[test]
fn worktree_join_whatever_the_settings_of_the_person() {
    if apart() {
        return;
    }
    let Work { lab, one, two, joined } = work("settings", false);
    for (name, value) in [("merge.ff", "only"), ("merge.log", "true"), ("rebase.backend", "apply"), ("rebase.autoSquash", "true"), ("rebase.rebaseMerges", "true"), ("core.autocrlf", "input"), ("core.splitIndex", "true"), ("diff.renames", "copies"), ("diff.noprefix", "true"), ("merge.conflictStyle", "zdiff3")] {
        git(&lab.dir, &["config", name, value]);
    }
    let was = lab.person();
    let all = joined.join_all(&lab.base, &[(&one, "Join one"), (&two, "Join two")]).unwrap();
    assert!(all.stopped.is_none() && all.made.len() == 2, "{all:?}");
    let last = all.made[1].clone();
    let text = |commit: &str| git(&lab.dir, &["log", "--format=%s", commit]);
    let Replanted::Done(flat) = joined.replant(&lab.base, &lab.base, &last, true).unwrap() else { panic!() };
    assert_eq!(text(&flat).lines().count(), 3);
    write(&lab.at("one"), "onto", "onto\n");
    let onto = commit(&lab.at("one"), "Onto");
    let Replanted::Done(again) = joined.replant(&onto, &lab.base, &last, false).unwrap() else { panic!() };
    assert!(text(&again).contains("Join two"));
    assert_eq!((head(joined.root()), git(joined.root(), &["status", "--porcelain"])), (last, String::new()));
    // Another history is no conflict, and leaves nothing under way.
    let other = git(&lab.dir, &["commit-tree", "-m", "Other", &git(&lab.dir, &["rev-parse", "main^{tree}"])]);
    let onto = head(joined.root());
    assert!(matches!(joined.join(&onto, &other, "Join").unwrap(), Joined::BrokenOff(_)));
    assert!(!joined.abort_join(&other).unwrap());
    assert_eq!(lab.person(), was);
}

#[test]
fn worktree_join_from_changes_that_were_only_announced() {
    if apart() {
        return;
    }
    let lab = Lab::new("announced");
    lab.messy();
    git(&lab.dir, &["add", "-N", "ü/new ☃.txt"]);
    let was = lab.person();
    let start = lab.repo.snapshot_commit().unwrap().unwrap();
    assert_eq!(lab.person(), was);
    assert_eq!(git(&lab.dir, &["diff", "--name-only", "-z", &lab.base, &start]), "b with space.txt\0ü/č.txt\0");
    // A file changed in the same moment as the index was written, and as long as
    // before, is not taken for one that did not change.
    write(&lab.dir, "ü/č.txt", "MINE\n");
    git(&lab.dir, &["add", "ü/č.txt"]);
    write(&lab.dir, "ü/č.txt", "mine\n");
    std::thread::sleep(Duration::from_millis(1100));
    let start = lab.repo.snapshot_commit().unwrap().unwrap();
    assert_eq!(git(&lab.dir, &["show", &format!("{start}:ü/č.txt")]), "mine");
}

#[test]
fn worktree_join_that_was_killed_after_its_commit() {
    if apart() {
        return;
    }
    let Work { lab, one, two, joined } = work("notes", false);
    let Joined::Done(first) = joined.join(&lab.base, &one, "Join one").unwrap() else { panic!() };
    // Git takes its notes of the merge away only after that.
    let notes = || {
        fs::write(joined.git_dir().join("MERGE_HEAD"), format!("{one}\n")).unwrap();
        fs::write(joined.git_dir().join("MERGE_MSG"), "Join one\n").unwrap();
    };
    notes();
    assert_eq!(joined.find_join(&lab.base, &one).unwrap(), FoundJoin::Made(first.clone()));
    assert_eq!(joined.find_join(&first, &two).unwrap(), FoundJoin::NeverBegan { left: vec![] });
    let Joined::Done(second) = joined.join(&first, &two, "Join two").unwrap() else { panic!() };
    assert_eq!(git(joined.root(), &["log", "-1", "--format=%P"]), format!("{first} {two}"));
    notes();
    assert!(matches!(joined.replant(&lab.base, &lab.base, &second, true).unwrap(), Replanted::Done(_)));
    assert!(!joined.git_dir().join("MERGE_HEAD").exists());
}
