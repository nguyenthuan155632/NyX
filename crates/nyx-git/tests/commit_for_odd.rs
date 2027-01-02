//! Commits for a seat in repositories and with files that are not as usual.

mod lab;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use lab::{Lab, apart, commit, git, head, script, write};
use nyx_git::{Blob, CommitFor, CommittedFor, LineChange, Mode, NotCommittedFor, Repo};

const BRANCH: &str = "council/x/codex";

struct Seat {
    lab: Lab,
    repo: Repo,
    at: PathBuf,
}

impl Seat {
    fn new(name: &str) -> Seat {
        let lab = Lab::new(name);
        let repo = lab.seat("codex");
        let at = repo.root().to_path_buf();
        Seat { lab, repo, at }
    }

    fn try_keep(&self, paths: &[&str]) -> nyx_git::Result<BTreeMap<PathBuf, Option<Blob>>> {
        self.repo.keep_contents(&head(&self.at), &paths.iter().map(Path::new).collect::<Vec<_>>())
    }

    fn approve(&self, files: BTreeMap<PathBuf, Option<Blob>>) -> CommitFor {
        CommitFor { branch: BRANCH.into(), base: head(&self.at), parent: head(&self.at), files, message: "Work".into() }
    }

    /// Commits the files as they are, and tells what of them is staged still.
    fn commit(&self, paths: &[&str]) -> Vec<PathBuf> {
        match self.repo.commit_for(&self.approve(self.try_keep(paths).unwrap())).unwrap() {
            CommittedFor::Done { still_staged, .. } => still_staged.unwrap(),
            CommittedFor::Refused(why) => panic!("{why:?}"),
        }
    }

    fn clean(&self) {
        assert_eq!(git(&self.at, &["status", "--porcelain"]), "");
    }

    /// What lies in the git directory.
    fn own(&self) -> Vec<String> {
        let mut all: Vec<_> = fs::read_dir(self.repo.git_dir()).unwrap().flatten().map(|entry| entry.file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }
}

#[test]
fn commit_for_tells_names_apart_by_case() {
    if apart() {
        return;
    }
    let seat = Seat::new("case");
    fs::rename(seat.at.join("a.txt"), seat.at.join("A.txt")).unwrap();
    fs::rename(seat.at.join("ü"), seat.at.join("between")).unwrap();
    fs::rename(seat.at.join("between"), seat.at.join("Ü")).unwrap();
    let files = seat.try_keep(&["a.txt", "A.txt", "ü/č.txt", "Ü/č.txt"]).unwrap();
    assert_eq!(files.values().map(Option::is_some).collect::<Vec<_>>(), [true, false, true, false], "{files:?}");
    let e = seat.repo.tree_for(&seat.approve(seat.try_keep(&["A.txt"]).unwrap())).unwrap_err().to_string();
    assert!(e.contains("both a.txt and A.txt"), "{e}");
    assert!(seat.commit(&["a.txt", "A.txt", "ü/č.txt", "Ü/č.txt"]).is_empty());
    assert_eq!(git(&seat.at, &["ls-tree", "-r", "-z", "--name-only", "HEAD"]), ".gitignore\0A.txt\0b with space.txt\0Ü/č.txt\0");
    seat.clean();
    // A name that no file has: not a second file beside the one it means.
    write(&seat.at, "A.txt", "changed\n");
    assert!(seat.try_keep(&["a.TXT"]).unwrap_err().to_string().contains("There is no file"));
}

#[test]
fn commit_for_keeps_the_ends_of_lines_as_git_add_does() {
    if apart() {
        return;
    }
    let seat = Seat::new("crlf");
    write(&seat.at, "windows.txt", "1\r\n2\r\n3\r\n");
    commit(&seat.at, "Windows");
    git(&seat.lab.dir, &["config", "core.autocrlf", "input"]);
    write(&seat.at, "windows.txt", "1\r\n2\r\n3\r\n4\r\n");
    write(&seat.at, "new.txt", "1\r\n");
    seat.commit(&["windows.txt", "new.txt"]);
    assert_eq!(git(&seat.at, &["diff", "--numstat", "HEAD~", "HEAD"]), "1\t0\tnew.txt\n1\t0\twindows.txt");
    assert_eq!(git(&seat.at, &["cat-file", "-s", "HEAD:new.txt"]), "2");
    seat.clean();
}

#[test]
fn commit_for_finds_every_file_of_a_hook_manager() {
    if apart() {
        return;
    }
    let seat = Seat::new("managers");
    write(&seat.at, "a.txt", "changed\n");
    let approved = seat.approve(seat.try_keep(&["a.txt"]).unwrap());
    for file in ["lefthook-local.yml", "lefthook.toml", ".lefthook-local.json", ".config/lefthook.yml", ".husky/pre-commit", ".Husky/pre-commit"] {
        write(&seat.at, file, "x\n");
        let CommittedFor::Refused(NotCommittedFor::Untrusted(why)) = seat.repo.commit_for(&approved).unwrap() else { panic!("{file}") };
        assert_eq!(why.hooks.len(), 1, "{file}");
        let _ = fs::remove_dir_all(seat.at.join(file).parent().filter(|dir| *dir != seat.at).map_or(seat.at.join("none"), Path::to_path_buf));
        let _ = fs::remove_file(seat.at.join(file));
    }
    seat.commit(&["a.txt"]);
}

#[test]
fn commit_for_in_a_sparse_checkout() {
    if apart() {
        return;
    }
    let seat = Seat::new("sparse");
    write(&seat.at, "in/x", "x\n");
    write(&seat.at, "out/y", "y\n");
    commit(&seat.at, "More");
    for more in [&["--no-sparse-index"][..], &["--sparse-index"]] {
        git(&seat.at, &[&["sparse-checkout", "set", "--cone"], more, &["in"]].concat());
        assert!(!seat.at.join("out").exists());
        // It is not there, and nobody removed it.
        assert!(seat.try_keep(&["out/y"]).unwrap_err().to_string().contains("not checked out"));
        write(&seat.at, "in/x", &format!("{more:?}\n"));
        assert!(seat.commit(&["in/x"]).is_empty());
        assert_eq!(git(&seat.at, &["diff", "--name-only", "HEAD~", "HEAD"]), "in/x");
        seat.clean();
        assert!(!seat.at.join("out").exists());
    }
}

#[test]
fn commit_for_with_another_kind_of_index_and_small_changes() {
    if apart() {
        return;
    }
    let seat = Seat::new("kinds");
    for (name, value) in [("core.splitIndex", "true"), ("core.untrackedCache", "true"), ("index.version", "4"), ("diff.interHunkContext", "9"), ("diff.external", "false"), ("diff.mnemonicPrefix", "true")] {
        git(&seat.lab.dir, &["config", name, value]);
    }
    git(&seat.at, &["update-index", "--split-index"]);
    // Only that it can be run; and a file with nothing in it.
    fs::set_permissions(seat.at.join("a.txt"), fs::Permissions::from_mode(0o755)).unwrap();
    write(&seat.at, "-x", "");
    write(&seat.at, "HEAD", "no commit\n");
    write(&seat.at, ":(top)*", "no pattern\n");
    write(&seat.at, "staged", "mine\n");
    git(&seat.at, &["add", "staged"]);
    assert!(seat.commit(&["a.txt", "-x", "HEAD", ":(top)*"]).is_empty());
    assert_eq!(git(&seat.at, &["status", "--porcelain"]), "A  staged");
    assert_eq!(git(&seat.at, &["ls-tree", "-r", "--format=%(objectmode) %(objectsize) %(path)", "HEAD", "--", "-x", "HEAD", "a.txt"]), "100644 0 -x\n100644 10 HEAD\n100755 51 a.txt");
    // The disk does not tell whether a file can be run: it is as it was.
    git(&seat.lab.dir, &["config", "core.fileMode", "false"]);
    fs::set_permissions(seat.at.join("a.txt"), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(seat.try_keep(&["a.txt"]).unwrap()[Path::new("a.txt")].as_ref().unwrap().mode, Mode::Executable);
    // Each place of a file is one to choose, however near they are.
    let old = Blob { mode: Mode::Executable, id: git(&seat.at, &["rev-parse", "HEAD:a.txt"]) };
    write(&seat.at, "a.txt", &(1..=20).map(|n| if n % 4 == 0 { "x\n".into() } else { format!("{n}\n") }).collect::<String>());
    let new = seat.try_keep(&["a.txt"]).unwrap()[Path::new("a.txt")].clone().unwrap();
    let changes = seat.repo.line_changes(Some(&old), &new).unwrap();
    assert_eq!(changes, [3, 7, 11, 15, 19].map(|line| LineChange { old: line..line + 1, new: line..line + 1 }));
}

#[test]
fn commit_for_leaves_nothing_behind_when_it_fails() {
    if apart() {
        return;
    }
    let seat = Seat::new("left");
    write(&seat.at, "a.txt", "changed\n");
    let files = seat.try_keep(&["a.txt"]).unwrap();
    let own = seat.own();
    let wrong = Blob { mode: Mode::File, id: "1".repeat(40) };
    seat.repo.commit_for(&seat.approve([("a.txt".into(), Some(wrong))].into())).unwrap_err();
    script(&seat.lab.dir.join(".git/hooks/commit-msg"), "rm \"$1\"");
    seat.repo.commit_for(&seat.approve(files.clone())).unwrap_err();
    // On no branch there is none to move.
    git(&seat.at, &["switch", "-q", "--detach"]);
    assert_eq!(seat.repo.commit_for(&seat.approve(files)).unwrap(), CommittedFor::Refused(NotCommittedFor::ParentMoved(None)));
    assert_eq!(seat.own(), own);
}

#[test]
fn commit_for_moves_no_branch_that_another_name_leads_to() {
    if apart() {
        return;
    }
    let seat = Seat::new("leads");
    let was = seat.lab.person();
    write(&seat.at, "a.txt", "changed\n");
    let files = seat.try_keep(&["a.txt"]).unwrap();
    git(&seat.at, &["symbolic-ref", &format!("refs/heads/{BRANCH}"), "refs/heads/main"]);
    assert!(matches!(seat.repo.commit_for(&seat.approve(files)).unwrap(), CommittedFor::Refused(NotCommittedFor::ParentMoved(None))));
    git(&seat.at, &["restore", "a.txt"]);
    let other = git(&seat.at, &["commit-tree", "-m", "Other", "-p", "main", "main^{tree}"]);
    assert!(seat.repo.join(&seat.lab.base, &other, "Join").is_err());
    assert!(seat.repo.replant(&other, &seat.lab.base, &seat.lab.base, true).is_err());
    assert_eq!(seat.lab.person(), was);
}

#[test]
fn commit_for_goes_by_its_own_repository_whatever_the_environment_says() {
    if apart() {
        return;
    }
    const AGAIN: &str = "NYX_GIT_TEST_ENV";
    if std::env::var_os(AGAIN).is_none() {
        // As in a NyX that was started from a hook of another repository.
        let other = Lab::new("other");
        let own = other.dir.join(".git");
        let was = other.person();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["commit_for_goes_by_its_own_repository_whatever_the_environment_says", "--exact", "--nocapture"])
            .envs([(AGAIN, "1".into()), ("GIT_DIR", own.clone()), ("GIT_WORK_TREE", other.dir.clone()), ("GIT_INDEX_FILE", own.join("index")), ("GIT_COMMON_DIR", own.clone())])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert_eq!((other.person(), git(&other.dir, &["branch", "--list"])), (was, "* main".into()));
        return;
    }
    // The helpers of the tests have to go by their folder too.
    let plain = |dir: &Path, args: &[&str]| {
        let out = std::process::Command::new("env").args(["-u", "GIT_DIR", "-u", "GIT_WORK_TREE", "-u", "GIT_INDEX_FILE", "-u", "GIT_COMMON_DIR", "git"]).args(args).current_dir(dir).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim_end().to_string()
    };
    let top = std::env::temp_dir().canonicalize().unwrap().join(format!("nyx-env-{}", std::process::id()));
    let dir = top.join("home");
    write(&dir, "a.txt", "1\n");
    plain(&dir, &["init", "-q", "-b", "main"]);
    plain(&dir, &["config", "user.name", "Person"]);
    plain(&dir, &["config", "user.email", "p@example.invalid"]);
    plain(&dir, &["add", "-A"]);
    plain(&dir, &["commit", "-q", "-m", "Base"]);
    let base = plain(&dir, &["rev-parse", "HEAD"]);
    script(&dir.join(".git/hooks/pre-commit"), &format!("git diff --cached --name-only > '{}'", top.join("seen").display()));
    let repo = Repo::open(&dir).unwrap();
    let at = top.join("seat");
    repo.add_worktree(&at, BRANCH, "main").unwrap();
    let seat = repo.open_worktree(&at).unwrap();
    write(&at, "a.txt", "2\n");
    let files = seat.keep_contents(&base, &[Path::new("a.txt")]).unwrap();
    let approved = CommitFor { branch: BRANCH.into(), base: base.clone(), parent: base.clone(), files, message: "Work".into() };
    let CommittedFor::Done { sha, .. } = seat.commit_for(&approved).unwrap() else { panic!() };
    assert_eq!(fs::read_to_string(top.join("seen")).unwrap(), "a.txt\n");
    assert_eq!((plain(&at, &["show", "HEAD:a.txt"]), plain(&at, &["status", "--porcelain"]), plain(&dir, &["status", "--porcelain"])), ("2".into(), String::new(), String::new()));
    let landing = nyx_git::Landing { target: "refs/heads/main", tip: &base, joined: &sha, how: nyx_git::How::FastForward };
    assert_eq!(repo.land(landing).unwrap(), nyx_git::Landed::Done(sha));
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "2\n");
    fs::remove_dir_all(&top).unwrap();
}
