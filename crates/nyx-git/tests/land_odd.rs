//! Landing in a folder of the person that is not as usual. Whatever comes of it,
//! nothing of theirs is written over, and a refusal leaves all as it was.

mod lab;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use lab::{Lab, apart, commit, git, head, write};
use nyx_git::{How, Landed, Landing, NotLanded, Repo};

struct Work {
    lab: Lab,
    seat: Repo,
}

impl Work {
    fn new(name: &str) -> Work {
        let lab = Lab::new(name);
        let seat = lab.seat("joined");
        Work { lab, seat }
    }

    fn try_land(&self, target: &str) -> nyx_git::Result<Landed> {
        let (tip, joined) = (git(&self.lab.dir, &["rev-parse", "main"]), head(self.seat.root()));
        self.lab.repo.land(Landing { target, tip: &tip, joined: &joined, how: How::FastForward })
    }

    /// It lands, and the folder is as the commit.
    fn lands(&self) {
        let joined = head(self.seat.root());
        assert_eq!(self.try_land("refs/heads/main").unwrap(), Landed::Done(joined.clone()));
        assert_eq!((head(&self.lab.dir), git(&self.lab.dir, &["status", "--porcelain"])), (joined, String::new()));
    }

    /// It is refused, and the person has all as before.
    fn refused(&self) -> NotLanded {
        let was = self.lab.person();
        let Landed::Refused(why) = self.try_land("refs/heads/main").unwrap() else { panic!("it landed") };
        assert_eq!(self.lab.person(), was);
        why
    }
}

#[test]
fn land_a_rename_that_changes_only_the_case() {
    if apart() {
        return;
    }
    let work = Work::new("case");
    let (dir, at) = (&work.lab.dir, work.seat.root());
    write(dir, "src/x", "x\n");
    commit(dir, "More");
    git(at, &["merge", "-q", "--ff-only", "main"]);
    git(at, &["mv", "a.txt", "A.txt"]);
    git(at, &["mv", "src", "other"]);
    git(at, &["mv", "other", "Src"]);
    commit(at, "Rename");
    // With a change of the person in it, it does not.
    write(dir, "a.txt", "mine\n");
    let NotLanded::WouldOverwrite(files) = work.refused() else { panic!() };
    assert!(files.contains(&PathBuf::from("a.txt")));
    git(dir, &["restore", "a.txt"]);
    work.lands();
    let names: Vec<_> = fs::read_dir(dir).unwrap().flatten().map(|entry| entry.file_name()).collect();
    assert!(names.iter().any(|name| name == "A.txt"), "{names:?}");
    // Git itself does not know other letters than those of English as the same. It
    // refuses, and writes nothing.
    git(at, &["mv", "ü", "other"]);
    git(at, &["mv", "other", "Ü"]);
    commit(at, "Rename");
    if dir.join("Ü").exists() {
        assert!(matches!(work.refused(), NotLanded::Git(_)));
    }
}

#[test]
fn land_where_folders_files_and_links_change_places() {
    if apart() {
        return;
    }
    let work = Work::new("places");
    let (dir, at) = (&work.lab.dir, work.seat.root());
    // A link to a folder that has a file of the same name becomes a folder.
    write(&work.lab.top, "outside/x", "outside\n");
    symlink("../outside", dir.join("link")).unwrap();
    commit(dir, "Link");
    git(at, &["merge", "-q", "--ff-only", "main"]);
    fs::remove_file(at.join("link")).unwrap();
    write(at, "link/x", "inside\n");
    commit(at, "A folder");
    work.lands();
    assert_eq!((fs::read_to_string(dir.join("link/x")).unwrap(), fs::read_to_string(work.lab.top.join("outside/x")).unwrap()), ("inside\n".into(), "outside\n".into()));

    // A file, and a link, that git ignores where a folder is to be.
    write(at, "x.log/new", "new\n");
    git(at, &["add", "-f", "x.log/new"]);
    commit(at, "New");
    write(dir, "x.log", "mine\n");
    assert_eq!(work.refused(), NotLanded::WouldOverwrite(vec!["x.log".into()]));
    fs::remove_file(dir.join("x.log")).unwrap();
    symlink("../outside", dir.join("x.log")).unwrap();
    assert_eq!(work.refused(), NotLanded::WouldOverwrite(vec!["x.log".into()]));
    assert_eq!(fs::read_dir(work.lab.top.join("outside")).unwrap().count(), 1);
    fs::remove_file(dir.join("x.log")).unwrap();
    work.lands();

    // A folder with files that git ignores where a file is to be.
    git(at, &["rm", "-q", "-r", "x.log"]);
    write(at, "built", "a file\n");
    git(at, &["add", "-f", "built"]);
    commit(at, "A file");
    write(dir, "built/out", "mine\n");
    assert!(matches!(work.refused(), NotLanded::Git(_) | NotLanded::WouldOverwrite(_)));
    fs::remove_dir_all(dir.join("built")).unwrap();
    work.lands();
}

#[test]
fn land_with_what_git_was_told_to_overlook() {
    if apart() {
        return;
    }
    let work = Work::new("overlooked");
    let (dir, at) = (&work.lab.dir, work.seat.root());
    write(at, "a.txt", "theirs\n");
    write(at, "ü/č.txt", "theirs\n");
    commit(at, "Work");
    for (flag, back) in [("--assume-unchanged", "--no-assume-unchanged"), ("--skip-worktree", "--no-skip-worktree")] {
        git(dir, &["update-index", flag, "a.txt"]);
        write(dir, "a.txt", "mine\n");
        work.refused();
        git(dir, &["update-index", back, "a.txt"]);
        git(dir, &["restore", "a.txt"]);
    }
    // Settings of the person for merges by hand.
    git(dir, &["config", "branch.main.mergeOptions", "--no-ff --squash --no-commit"]);
    git(dir, &["config", "merge.autoStash", "true"]);
    git(dir, &["config", "submodule.recurse", "true"]);
    work.lands();
}

#[test]
fn land_moves_no_other_ref() {
    if apart() {
        return;
    }
    let work = Work::new("refs");
    let (dir, at) = (&work.lab.dir, work.seat.root());
    write(at, "a.txt", "theirs\n");
    commit(at, "Work");
    git(dir, &["tag", "v1"]);
    git(dir, &["update-ref", "refs/remotes/origin/main", "main"]);
    // Another name of the branch that is checked out: the folder would not follow.
    git(dir, &["symbolic-ref", "refs/heads/master", "refs/heads/main"]);
    let was = (work.lab.person(), git(dir, &["for-each-ref"]));
    for target in ["refs/heads/master", "refs/heads/Main", "refs/HEADS/main", "refs/tags/v1", "refs/remotes/origin/main", "refs/heads/main~0", "refs/heads/main^{commit}", "HEAD", "main"] {
        let came = work.try_land(target);
        assert!(!matches!(came, Ok(Landed::Done(_))), "{target}: {came:?}");
        assert_eq!((work.lab.person(), git(dir, &["for-each-ref"])), was, "{target}");
    }
    git(dir, &["pack-refs", "--all"]);
    work.lands();
}

#[test]
fn land_that_git_breaks_off_in_the_middle_is_told() {
    if apart() {
        return;
    }
    let work = Work::new("middle");
    let (dir, at) = (&work.lab.dir, work.seat.root());
    write(at, "a.txt", "theirs\n");
    write(at, "ü/č.txt", "theirs\n");
    commit(at, "Work");
    git(dir, &["config", "filter.bad.smudge", "false"]);
    git(dir, &["config", "filter.bad.clean", "cat"]);
    git(dir, &["config", "filter.bad.required", "true"]);
    fs::write(dir.join(".git/info/attributes"), "č.txt filter=bad\n").unwrap();
    let came = work.try_land("refs/heads/main").unwrap();
    assert_eq!(head(dir), work.lab.base);
    let Landed::Refused(NotLanded::HalfWritten { files, said }) = came else { panic!("{came:?}") };
    assert_eq!(files[0], PathBuf::from("a.txt"), "the folder is not as it was, and that is said");
    assert!(!said.is_empty());
}
