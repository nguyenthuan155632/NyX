//! Commits for a seat in real repositories: the checks of
//! `design/council/feasibility/commit.sh`, and what that left open.

mod lab;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use lab::{Lab, apart, commit, files, git, head, script, try_git, write};
use nyx_git::{Blob, CommitFor, CommittedFor, FoundCommit, LineChange, Mode, NotCommittedFor, Operation, Repo, Untrusted};

const BRANCH: &str = "council/x/codex";

/// A seat with work that is to be committed, and other things that lie about in
/// its worktree: staged, not staged, and both in one file.
struct Seat {
    lab: Lab,
    repo: Repo,
    at: PathBuf,
    parent: String,
}

impl Seat {
    fn new(name: &str) -> Seat {
        let lab = Lab::new(name);
        let repo = lab.seat("codex");
        let at = repo.root().to_path_buf();
        write(&at, "both.txt", "1\n2\n3\n");
        for file in ["task.txt", "staged.txt", "unstaged.txt", "gone.txt"] {
            write(&at, file, "1\n");
        }
        let parent = commit(&at, "Begin");
        Seat { lab, repo, at, parent }
    }

    /// The same as the script does.
    fn work(&self) {
        write(&self.at, "task.txt", "2\n");
        fs::remove_file(self.at.join("gone.txt")).unwrap();
        write(&self.at, "added file ☃.txt", "new\n");
        write(&self.at, "staged.txt", "mine\n");
        write(&self.at, "unstaged.txt", "mine\n");
        write(&self.at, "extra.txt", "mine\n");
        write(&self.at, "both.txt", "1\n2\n3\nmine\n");
        git(&self.at, &["add", "staged.txt", "extra.txt", "both.txt"]);
        write(&self.at, "both.txt", "theirs\n2\n3\nmine\n");
    }

    fn keep(&self, paths: &[&str]) -> BTreeMap<PathBuf, Option<Blob>> {
        self.repo.keep_contents(&self.parent, &paths.iter().map(Path::new).collect::<Vec<_>>()).unwrap()
    }

    fn approve(&self, files: BTreeMap<PathBuf, Option<Blob>>) -> CommitFor {
        CommitFor { branch: BRANCH.into(), base: self.parent.clone(), parent: head(&self.at), files, message: "Queue the changes".into() }
    }

    /// The work, approved: of the file with two hands only the first line.
    fn approved(&self) -> CommitFor {
        let mut files = self.keep(&["task.txt", "gone.txt", "added file ☃.txt", "both.txt"]);
        let old = Blob { mode: Mode::File, id: git(&self.at, &["rev-parse", "HEAD:both.txt"]) };
        let new = files[Path::new("both.txt")].clone().unwrap();
        let changes = self.repo.line_changes(Some(&old), &new).unwrap();
        assert_eq!(changes, [LineChange { old: 0..1, new: 0..1 }, LineChange { old: 3..3, new: 3..4 }]);
        files.insert("both.txt".into(), Some(self.repo.keep_part(Some(&old), &new, &changes[..1]).unwrap()));
        self.approve(files)
    }

    fn hook(&self, name: &str, text: &str) {
        script(&self.lab.dir.join(".git/hooks").join(name), text);
    }

    /// The commit is refused, and nothing changed by it.
    fn refused(&self, approved: &CommitFor) -> NotCommittedFor {
        let was = self.state();
        let CommittedFor::Refused(why) = self.repo.commit_for(approved).unwrap() else { panic!("it was committed") };
        assert_eq!(self.state(), was);
        why
    }

    /// The folder, what is staged, where the branch is, and what lies in the git
    /// directory.
    fn state(&self) -> (BTreeMap<PathBuf, Vec<u8>>, String, String, Vec<String>) {
        let mut own: Vec<String> = fs::read_dir(self.repo.git_dir()).unwrap().flatten().map(|entry| entry.file_name().into_string().unwrap()).collect();
        own.sort();
        (files(&self.at), git(&self.at, &["ls-files", "-s"]), head(&self.at), own)
    }
}

fn done(came: CommittedFor) -> (String, Vec<PathBuf>) {
    match came {
        CommittedFor::Done { sha, still_staged, .. } => (sha, still_staged.unwrap()),
        CommittedFor::Refused(why) => panic!("refused: {why:?}"),
    }
}

#[test]
fn commit_for_has_what_was_approved_and_nothing_else() {
    if apart() {
        return;
    }
    let seat = Seat::new("approved");
    seat.work();
    seat.hook("pre-commit", &format!("git diff --cached --name-only -z HEAD -- '*.txt' > '{}'", seat.lab.top.join("seen").display()));
    let approved = seat.approved();
    write(&seat.at, "task.txt", "2\nlater\n"); // after it was approved
    let (was, person) = (files(&seat.at), seat.lab.person());
    let tree = seat.repo.tree_for(&approved).unwrap();
    let (sha, still_staged) = done(seat.repo.commit_for(&approved).unwrap());

    let show = |what: &str| git(&seat.at, &["show", what]);
    let paths = "added file ☃.txt\0both.txt\0gone.txt\0task.txt\0";
    assert_eq!(git(&seat.at, &["diff", "--name-only", "-z", &seat.parent, &sha]), paths, "only approved paths");
    assert_eq!(show(&format!("{sha}:task.txt")), "2", "the contents that were approved, not those of now");
    assert_eq!(show(&format!("{sha}:both.txt")), "theirs\n2\n3", "of a file with two hands only the approved lines");
    assert_eq!((show(":staged.txt"), show(":extra.txt"), show(":both.txt")), ("mine".into(), "mine".into(), "1\n2\n3\nmine".into()), "what was staged stays so");
    assert_eq!(still_staged, [PathBuf::from("both.txt")]);
    assert_eq!(git(&seat.at, &["diff", "--name-only"]), "both.txt\ntask.txt\nunstaged.txt", "what was not stays so");
    assert_eq!(git(&seat.at, &["diff", "--cached", "--name-only"]), "both.txt\nextra.txt\nstaged.txt");
    assert_eq!(files(&seat.at), was, "no file of the folder was written");
    assert_eq!(fs::read_to_string(seat.lab.top.join("seen")).unwrap(), paths, "the hook ran, and saw only that");
    assert_eq!(git(&seat.at, &["log", "-1", "--format=%an %ae %cn %ce|%P|%T|%B"]), format!("Person p@example.invalid Person p@example.invalid|{}|{tree}|Queue the changes", seat.parent));
    assert_eq!((head(&seat.at), git(&seat.at, &["symbolic-ref", "--short", "HEAD"])), (sha.clone(), BRANCH.into()));
    assert_eq!(git(&seat.at, &["log", "-g", "-1", "--format=%gs"]), "commit: Queue the changes");
    assert_eq!(seat.refused(&approved), NotCommittedFor::ParentMoved(Some(sha)), "on another parent");
    assert_eq!(seat.lab.person(), person);
}

#[test]
fn commit_for_runs_the_hooks_and_takes_no_change_of_theirs() {
    if apart() {
        return;
    }
    let seat = Seat::new("hooks");
    seat.work();
    let approved = seat.approved();
    seat.hook("pre-commit", "echo 'two spaces  missing'; exit 3");
    assert!(matches!(seat.refused(&approved), NotCommittedFor::Hook(why) if why == "two spaces  missing"));
    // One that changes the contents. What it made may be approved.
    seat.hook("pre-commit", "id=$(echo formatted | git hash-object -w --stdin); git update-index --cacheinfo 100644,$id,task.txt");
    let NotCommittedFor::HookChanged(files) = seat.refused(&approved) else { panic!() };
    assert_eq!(files.keys().collect::<Vec<_>>(), approved.files.keys().collect::<Vec<_>>());
    let (sha, _) = done(seat.repo.commit_for(&CommitFor { files, ..approved.clone() }).unwrap());
    assert_eq!(git(&seat.at, &["show", &format!("{sha}:task.txt")]), "formatted");

    // The message.
    fs::remove_file(seat.lab.dir.join(".git/hooks/pre-commit")).unwrap();
    let next = CommitFor { message: "\nWords\n\n\n# kept  \n\n".into(), ..seat.approve(seat.keep(&["task.txt"])) };
    seat.hook("commit-msg", "grep -q '^Ticket:' \"$1\" || { echo 'no ticket' >&2; exit 1; }");
    assert!(matches!(seat.refused(&next), NotCommittedFor::Hook(why) if why == "no ticket"));
    seat.hook("prepare-commit-msg", "[ \"$2\" = message ] || exit 1; grep -q '^Ticket:' \"$1\" || echo 'Ticket: 7' >> \"$1\"");
    // It is read back from the file that the hooks had.
    let CommittedFor::Done { message, .. } = seat.repo.commit_for(&next).unwrap() else { panic!() };
    assert_eq!(message, "Words\n\n# kept\nTicket: 7\n");
    assert_eq!(git(&seat.at, &["log", "-1", "--format=%B"]), message.trim_end());
    write(&seat.at, "task.txt", "3\n");
    seat.hook("commit-msg", ": > \"$1\"");
    assert!(matches!(seat.refused(&seat.approve(seat.keep(&["task.txt"]))), NotCommittedFor::Hook(why) if why.contains("nothing of the commit message")));
}

#[test]
fn commit_for_is_refused_where_it_does_not_fit() {
    if apart() {
        return;
    }
    let seat = Seat::new("refused");
    seat.work();
    let approved = seat.approved();
    let err = |approved: &CommitFor, why: &str| {
        let e = seat.repo.commit_for(approved).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
    };
    err(&CommitFor { message: " \n".into(), ..approved.clone() }, "message is empty");
    for path in ["../out", "/etc/x", ".git/config", "a/.GIT/x", ""] {
        err(&seat.approve([(path.into(), None)].into()), "is not a file of this repository");
    }
    err(&CommitFor { files: [("task.txt".into(), Some(Blob { mode: Mode::File, id: "abc".into() }))].into(), ..approved.clone() }, "whole ids");
    err(&CommitFor { files: [("task.txt".into(), Some(Blob { mode: Mode::File, id: "1".repeat(40) }))].into(), ..approved.clone() }, "");
    // A file in place of a folder would take out what nobody approved.
    err(&seat.approve([("ü".into(), approved.files[Path::new("task.txt")].clone())].into()), "ü/č.txt too, which was not approved");

    assert_eq!(seat.refused(&seat.approve(BTreeMap::new())), NotCommittedFor::NothingChanged);
    fs::write(seat.repo.git_dir().join("MERGE_HEAD"), &seat.parent).unwrap();
    assert_eq!(seat.refused(&approved), NotCommittedFor::UnderWay(Operation::Merge));
    fs::remove_file(seat.repo.git_dir().join("MERGE_HEAD")).unwrap();
    fs::write(seat.repo.git_dir().join("index.lock"), "").unwrap();
    err(&approved, "index.lock");
    fs::remove_file(seat.repo.git_dir().join("index.lock")).unwrap();
    // Another branch is checked out, at the same commit.
    git(&seat.at, &["switch", "-q", "-c", "other"]);
    assert_eq!(seat.refused(&approved), NotCommittedFor::ParentMoved(None));
    git(&seat.at, &["switch", "-q", BRANCH]);
    git(&seat.lab.dir, &["config", "--unset", "user.email"]);
    git(&seat.lab.dir, &["config", "user.useConfigOnly", "true"]);
    assert!(matches!(seat.refused(&approved), NotCommittedFor::NoIdentity(_)));
}

#[test]
fn commit_for_refuses_when_the_branch_moves_while_a_hook_runs() {
    if apart() {
        return;
    }
    let seat = Seat::new("race");
    seat.work();
    let approved = seat.approved();
    seat.hook("commit-msg", &format!("unset GIT_INDEX_FILE; git update-ref refs/heads/{BRANCH} {}", seat.lab.base));
    let CommittedFor::Refused(why) = seat.repo.commit_for(&approved).unwrap() else { panic!() };
    assert_eq!(why, NotCommittedFor::ParentMoved(Some(seat.lab.base.clone())));
    assert_eq!(head(&seat.at), seat.lab.base);
}

#[test]
fn commit_for_runs_nothing_that_the_seat_could_have_written() {
    if apart() {
        return;
    }
    let seat = Seat::new("trust");
    seat.work();
    let ran = seat.lab.top.join("ran");
    let hook = format!("touch '{}'", ran.display());
    let untrusted = |hooks: &[&str], filters: &[&str]| NotCommittedFor::Untrusted(Untrusted { hooks: hooks.iter().map(PathBuf::from).collect(), filters: filters.iter().map(PathBuf::from).collect() });
    // Hooks in the repository, which the person does not know.
    git(&seat.lab.dir, &["config", "core.hooksPath", ".husky"]);
    script(&seat.at.join(".husky/pre-commit"), &hook);
    let approved = seat.approved();
    assert_eq!(seat.refused(&approved), untrusted(&[".husky/pre-commit"], &[]));
    assert!(!ran.exists());

    // Known ones run; changed, other ones beside them, links and missing ones do not.
    git(&seat.at, &["add", ".husky"]);
    git(&seat.at, &["commit", "-q", "--no-verify", "-m", "Hooks", "--", ".husky"]);
    fs::remove_file(&ran).ok();
    let base = head(&seat.at);
    let approved = CommitFor { base: base.clone(), parent: base.clone(), ..approved };
    write(&seat.at, ".husky/_/h sub", "x");
    assert_eq!(seat.refused(&approved), untrusted(&[".husky/_/h sub"], &[]));
    fs::remove_dir_all(seat.at.join(".husky/_")).unwrap();
    script(&seat.at.join(".husky/pre-commit"), &format!("{hook}; true"));
    assert_eq!(seat.refused(&approved), untrusted(&[".husky/pre-commit"], &[]));
    fs::remove_file(seat.at.join(".husky/pre-commit")).unwrap();
    assert_eq!(seat.refused(&approved), untrusted(&[".husky/pre-commit"], &[]));
    symlink(seat.lab.top.join("elsewhere"), seat.at.join(".husky/pre-commit")).unwrap();
    assert_eq!(seat.refused(&approved), untrusted(&[".husky/pre-commit"], &[]));
    fs::remove_file(seat.at.join(".husky/pre-commit")).unwrap();
    script(&seat.at.join(".husky/pre-commit"), &hook);
    write(&seat.at, "lefthook.yml", "pre-commit:\n");
    assert_eq!(seat.refused(&approved), untrusted(&["lefthook.yml"], &[]));
    fs::remove_file(seat.at.join("lefthook.yml")).unwrap();
    assert!(!ran.exists());

    // A filter that the person has set up, on files they have not.
    git(&seat.lab.dir, &["config", "filter.up.clean", &format!("touch '{}'; tr a-z A-Z", ran.display())]);
    write(&seat.at, ".gitattributes", "task.* filter=up\n");
    assert_eq!(seat.refused(&approved), untrusted(&[], &["task.txt"]));
    let keep = |base: &str| seat.repo.keep_contents(base, &[Path::new("task.txt"), Path::new("unstaged.txt")]);
    assert!(keep(&base).unwrap_err().to_string().contains("The filter that Git runs on task.txt was changed"));
    assert!(!ran.exists());
    git(&seat.at, &["add", ".gitattributes"]);
    git(&seat.at, &["commit", "-q", "--no-verify", "-m", "Filter", "--", ".gitattributes"]);
    let base = head(&seat.at);
    write(&seat.at, "task.txt", "up\n");
    let kept = keep(&base).unwrap();
    assert_eq!(git(&seat.at, &["cat-file", "blob", &kept[Path::new("task.txt")].as_ref().unwrap().id]), "UP");
    fs::remove_file(&ran).unwrap();
    done(seat.repo.commit_for(&CommitFor { base: base.clone(), parent: base, ..seat.approve(kept) }).unwrap());
    assert!(ran.exists(), "the known hook ran");
}

#[test]
fn commit_for_keeps_contents_as_they_are() {
    if apart() {
        return;
    }
    let seat = Seat::new("kept");
    write(&seat.at, "run me", "#!/bin/sh\n");
    fs::set_permissions(seat.at.join("run me"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("/nowhere/ü", seat.at.join("link")).unwrap();
    fs::remove_file(seat.at.join("task.txt")).unwrap();
    write(&seat.at, "task.txt/now a folder", "x\n");
    fs::remove_dir_all(seat.at.join("ü")).unwrap();
    let odd = "line\nbreak \"q\" \\ tab\t.txt";
    write(&seat.at, odd, "odd\n");
    let paths = ["run me", "link", "task.txt", "task.txt/now a folder", "ü/č.txt", odd];
    let files = seat.keep(&paths);
    let of = |path: &str| files[Path::new(path)].as_ref().map(|blob| (blob.mode, git(&seat.at, &["cat-file", "blob", &blob.id])));
    assert_eq!((of("run me"), of("link")), (Some((Mode::Executable, "#!/bin/sh".into())), Some((Mode::Link, "/nowhere/ü".into()))));
    assert_eq!((of("task.txt"), of("ü/č.txt")), (None, None));
    let (sha, still_staged) = done(seat.repo.commit_for(&seat.approve(files)).unwrap());
    assert!(still_staged.is_empty());
    assert_eq!(git(&seat.at, &["status", "--porcelain"]), "");
    assert_eq!(git(&seat.at, &["ls-tree", "--format=%(objectmode)", &sha, "run me", "link"]), "120000\n100755");

    // Where NyX does not go.
    fs::create_dir(seat.lab.top.join("outside")).unwrap();
    write(&seat.lab.top, "outside/secret", "s\n");
    symlink(seat.lab.top.join("outside"), seat.at.join("way")).unwrap();
    fs::create_dir(seat.at.join("own")).unwrap();
    git(&seat.at.join("own"), &["init", "-q"]);
    write(&seat.at, "own/file", "x\n");
    for (path, why) in [("way/secret", "a link that NyX does not follow"), ("own/file", "a repository of its own"), ("never there", "There is no file"), ("../outside/secret", "is not a file of this")] {
        let e = seat.repo.keep_contents(&seat.parent, &[Path::new(path)]).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
    }
    // A new file with lines to choose, and one that has none.
    write(&seat.at, "new", "a\nb\n");
    fs::write(seat.at.join("binary"), [0, 1, 2]).unwrap();
    let files = seat.keep(&["new", "binary"]);
    let [binary, new] = [&files[Path::new("binary")], &files[Path::new("new")]].map(|blob| blob.clone().unwrap());
    assert_eq!(seat.repo.line_changes(None, &new).unwrap(), [LineChange { old: 0..0, new: 0..2 }]);
    let one = seat.repo.keep_part(None, &new, &[LineChange { old: 0..0, new: 1..2 }]).unwrap();
    assert_eq!(git(&seat.at, &["cat-file", "blob", &one.id]), "b");
    assert!(seat.repo.line_changes(Some(&new), &binary).is_err());
    assert!(seat.repo.keep_part(Some(&new), &one, &[LineChange { old: 0..9, new: 0..1 }]).is_err());
}

#[test]
fn commit_for_that_was_broken_off_is_told_by_looking() {
    if apart() {
        return;
    }
    let seat = Seat::new("broken-off");
    seat.work();
    let approved = seat.approved();
    let was = seat.state();
    let tree = seat.repo.tree_for(&approved).unwrap();
    assert_eq!(seat.state(), was, "it is only told");
    let find = || seat.repo.find_commit_for(BRANCH, &seat.parent, &tree).unwrap();
    assert_eq!(find(), FoundCommit::NeverMade);
    // Ended after the commit, and before the branch moved.
    let sha = git(&seat.at, &["commit-tree", &tree, "-p", &seat.parent, "-m", "Queue the changes"]);
    assert_eq!(find(), FoundCommit::NeverMade);
    // Ended after that, and before the index followed.
    git(&seat.at, &["update-ref", &format!("refs/heads/{BRANCH}"), &sha, &seat.parent]);
    assert_eq!(find(), FoundCommit::Made(sha.clone()));
    assert_eq!(git(&seat.at, &["show", ":task.txt"]), "1");
    let finish = || seat.repo.finish_commit_for(&seat.parent, &sha).unwrap();
    assert_eq!(finish(), [PathBuf::from("both.txt")]);
    assert_eq!(files(&seat.at), was.0);
    assert_eq!(git(&seat.at, &["diff", "--cached", "--name-only"]), "both.txt\nextra.txt\nstaged.txt");
    assert_eq!(git(&seat.at, &["diff", "--name-only"]), "both.txt\nunstaged.txt");
    let state = seat.state();
    assert_eq!(finish(), [PathBuf::from("both.txt")]);
    assert_eq!(seat.state(), state, "once more changes nothing");

    // Found with more on top, whose index is not touched.
    git(&seat.at, &["commit", "-q", "-m", "By hand"]);
    let (later, state) = (head(&seat.at), seat.state());
    assert_eq!(find(), FoundCommit::Made(sha.clone()));
    assert!(finish().is_empty());
    assert_eq!(seat.state(), state);
    // Elsewhere.
    assert_eq!(seat.repo.find_commit_for(BRANCH, &sha, &tree).unwrap(), FoundCommit::Elsewhere(Some(later)));
    git(&seat.at, &["update-ref", &format!("refs/heads/{BRANCH}"), &seat.lab.base]);
    assert_eq!(find(), FoundCommit::Elsewhere(Some(seat.lab.base.clone())));
    assert_eq!(seat.repo.find_commit_for("council/x/gone", &seat.parent, &tree).unwrap(), FoundCommit::Elsewhere(None));

    // What a NyX that was killed left in the git directory goes after a day.
    let left = ["nyx-scratch-1-old", "nyx-scratch-2-new"].map(|name| seat.repo.git_dir().join(name));
    left.iter().for_each(|dir| fs::create_dir(dir).unwrap());
    fs::File::open(&left[0]).unwrap().set_modified(SystemTime::now() - Duration::from_secs(100_000)).unwrap();
    seat.repo.tree_for(&approved).unwrap();
    assert!(!left[0].exists() && left[1].exists());
}

#[test]
fn commit_for_leaves_the_index_to_who_has_it() {
    if apart() {
        return;
    }
    let seat = Seat::new("index");
    // Announced, but not staged: nothing of it is lost.
    write(&seat.at, "announced", "new\n");
    git(&seat.at, &["add", "-N", "announced"]);
    // Approved and staged by hand already; removed and staged again.
    write(&seat.at, "task.txt", "2\n");
    git(&seat.at, &["add", "task.txt"]);
    let files = seat.keep(&["announced", "task.txt"]);
    let approved = seat.approve(files);
    assert!(done(seat.repo.commit_for(&approved).unwrap()).1.is_empty());
    assert_eq!(git(&seat.at, &["status", "--porcelain"]), "");

    // Another git takes the lock while the commit is made, and keeps it: the
    // commit is made, and the index follows later.
    let parent = head(&seat.at);
    write(&seat.at, "task.txt", "3\n");
    let lock = seat.repo.git_dir().join("index.lock");
    seat.hook("commit-msg", &format!("touch '{}'", lock.display()));
    let CommittedFor::Done { sha, still_staged, .. } = seat.repo.commit_for(&seat.approve(seat.keep(&["task.txt"]))).unwrap() else { panic!() };
    assert!(still_staged.unwrap_err().to_string().contains("index.lock") && lock.exists());
    assert_eq!(head(&seat.at), sha);
    fs::remove_file(&lock).unwrap();
    assert!(seat.repo.finish_commit_for(&parent, &sha).unwrap().is_empty());
    assert_eq!(git(&seat.at, &["status", "--porcelain"]), "");
}

#[test]
fn commit_for_is_signed_as_the_repository_says() {
    if apart() {
        return;
    }
    let seat = Seat::new("signed");
    seat.work();
    let approved = seat.approved();
    let key = seat.lab.top.join("key");
    let made = Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-C", "p@example.invalid", "-f"]).arg(&key).output();
    if !made.is_ok_and(|out| out.status.success()) {
        eprintln!("skipped: there is no ssh-keygen");
        return;
    }
    let public = fs::read_to_string(key.with_extension("pub")).unwrap();
    let signers = seat.lab.top.join("signers");
    fs::write(&signers, format!("p@example.invalid {public}")).unwrap();
    let set = |name: &str, value: &str| git(&seat.lab.dir, &["config", name, value]);
    set("gpg.format", "ssh");
    set("commit.gpgSign", "yes");
    set("gpg.ssh.allowedSignersFile", signers.to_str().unwrap());
    set("user.signingKey", "/nowhere/key");
    assert!(matches!(seat.refused(&approved), NotCommittedFor::NotSigned(why) if !why.is_empty()));
    // One with a passphrase, which nobody is there to tell.
    let locked = seat.lab.top.join("locked");
    assert!(Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "a passphrase", "-f"]).arg(&locked).status().unwrap().success());
    set("user.signingKey", locked.to_str().unwrap());
    assert!(matches!(seat.refused(&approved), NotCommittedFor::NotSigned(why) if !why.is_empty()));
    set("user.signingKey", key.to_str().unwrap());
    let (sha, _) = done(seat.repo.commit_for(&approved).unwrap());
    try_git(&seat.at, &["verify-commit", &sha]).unwrap();
    assert_eq!(git(&seat.at, &["log", "-1", "--format=%G?", &sha]), "G");
}

#[test]
fn commit_for_stores_large_files_through_lfs() {
    if apart() {
        return;
    }
    let seat = Seat::new("lfs");
    if try_git(&seat.at, &["lfs", "version"]).is_err() {
        eprintln!("skipped: there is no git-lfs");
        return;
    }
    for (name, value) in [("clean", "git-lfs clean -- %f"), ("smudge", "git-lfs smudge -- %f"), ("process", "git-lfs filter-process"), ("required", "true")] {
        git(&seat.lab.dir, &["config", &format!("filter.lfs.{name}"), value]);
    }
    write(&seat.at, ".gitattributes", "*.bin filter=lfs diff=lfs merge=lfs -text\n");
    let base = commit(&seat.at, "Large files");
    write(&seat.at, "ü big.bin", "the whole content\n");
    let files = seat.repo.keep_contents(&base, &[Path::new("ü big.bin")]).unwrap();
    let was = lab::files(&seat.at);
    let (sha, _) = done(seat.repo.commit_for(&CommitFor { base, ..seat.approve(files) }).unwrap());
    // The commit has the pointer, and the store of the repository the content.
    let pointer = git(&seat.at, &["show", &format!("{sha}:ü big.bin")]);
    assert!(pointer.starts_with("version https://git-lfs") && pointer.ends_with("size 18"), "{pointer}");
    let id = pointer.lines().find_map(|line| line.strip_prefix("oid sha256:")).unwrap();
    assert_eq!(fs::read_to_string(seat.lab.dir.join(".git/lfs/objects").join(&id[..2]).join(&id[2..4]).join(id)).unwrap(), "the whole content\n");
    assert_eq!((lab::files(&seat.at), git(&seat.at, &["status", "--porcelain"])), (was, String::new()));
    // Joined, the file is whole.
    let joined = seat.lab.seat("joined");
    joined.join(&seat.lab.base, &sha, "Join").unwrap();
    assert_eq!(fs::read_to_string(joined.root().join("ü big.bin")).unwrap(), "the whole content\n");
}

#[test]
fn commit_for_moves_a_submodule() {
    if apart() {
        return;
    }
    let seat = Seat::new("submodule");
    let (library, sub) = (seat.lab.top.join("library"), seat.at.join("libs/ü sub"));
    fs::create_dir(&library).unwrap();
    git(&library, &["init", "-q"]);
    git(&library, &["config", "user.name", "Other"]);
    git(&library, &["config", "user.email", "o@example.invalid"]);
    write(&library, "x", "1\n");
    let first = commit(&library, "First");
    fs::create_dir_all(sub.parent().unwrap()).unwrap();
    git(&seat.at, &["clone", "-q", library.to_str().unwrap(), sub.to_str().unwrap()]);
    let path = [Path::new("libs/ü sub")];
    let keep = || seat.repo.keep_contents(&seat.parent, &path);
    assert!(keep().unwrap_err().to_string().contains("and no submodule"));

    // A new one, that .gitmodules names.
    write(&seat.at, ".gitmodules", "[submodule \"sub\"]\n\tpath = libs/ü sub\n\turl = ../library\n");
    let blob = |id: &str| Some(Blob { mode: Mode::Submodule, id: id.into() });
    let mut files = keep().unwrap();
    assert_eq!(files[path[0]], blob(&first));
    files.extend(seat.keep(&[".gitmodules"]));
    let (sha, still_staged) = done(seat.repo.commit_for(&seat.approve(files)).unwrap());
    assert!(still_staged.is_empty());
    assert_eq!(git(&seat.at, &["ls-tree", "--format=%(objectmode) %(objectname)", &sha, "libs/ü sub"]), format!("160000 {first}"));
    assert_eq!(git(&seat.at, &["status", "--porcelain"]), "");

    // At another commit. What is not committed in there is not part of it.
    write(&library, "x", "2\n");
    let second = commit(&library, "Second");
    git(&sub, &["pull", "-q"]);
    write(&sub, "mine", "");
    let files = keep().unwrap();
    assert_eq!(files[path[0]], blob(&second));
    let (sha, _) = done(seat.repo.commit_for(&seat.approve(files)).unwrap());
    assert_eq!(git(&seat.at, &["rev-parse", &format!("{sha}:libs/ü sub")]), second);
    assert!(sub.join("mine").exists() && head(&sub) == second);

    // Not checked out is not removed; gone is.
    fs::remove_dir_all(&sub).unwrap();
    fs::create_dir(&sub).unwrap();
    assert!(keep().unwrap_err().to_string().contains("is not checked out"));
    fs::remove_dir(&sub).unwrap();
    let (sha, _) = done(seat.repo.commit_for(&seat.approve(keep().unwrap())).unwrap());
    assert!(try_git(&seat.at, &["rev-parse", &format!("{sha}:libs/ü sub")]).is_err());
}
