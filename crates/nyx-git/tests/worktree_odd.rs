//! Worktrees in repositories and folders that are not as usual: another git
//! folder, names in other letters, files that git was told not to look at, and a
//! NyX that was ended in the middle.

mod lab;

use std::fs;
use std::path::{Path, PathBuf};

use lab::{Lab, apart, commit, git, head, try_git, write};
use nyx_git::{How, Landed, Landing, Removed, Repo};

fn err<T: std::fmt::Debug>(came: nyx_git::Result<T>) -> String {
    came.unwrap_err().to_string()
}

#[test]
fn worktree_list_has_the_folder_of_a_repository_with_its_git_elsewhere() {
    if apart() {
        return;
    }
    let lab = Lab::new("elsewhere");
    let own = lab.top.join("own");
    git(&lab.top, &["clone", "-q", "--separate-git-dir", lab.top.join("own.git").to_str().unwrap(), lab.dir.to_str().unwrap(), own.to_str().unwrap()]);
    let sub = lab.dir.join("sub");
    git(&lab.dir, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", lab.dir.to_str().unwrap(), "sub"]);
    for (i, dir) in [own, sub].into_iter().enumerate() {
        git(&dir, &["config", "user.name", "Person"]);
        git(&dir, &["config", "user.email", "p@example.invalid"]);
        let repo = Repo::open(&dir).unwrap();
        assert_eq!(repo.worktrees().unwrap()[0].path, dir);
        assert!(err(repo.add_worktree(&dir.join("in it"), "council/x/a", "main")).contains("is inside of"));
        assert!(err(repo.remove_worktree(&dir)).contains("the repository itself"));
        // And what is joined lands in that folder.
        let at = lab.at(&format!("seat-{i}"));
        repo.add_worktree(&at, "council/x/one", "main").unwrap();
        write(&at, "new", "new\n");
        let joined = commit(&at, "Work");
        let landing = Landing { target: "refs/heads/main", tip: &lab.base, joined: &joined, how: How::FastForward };
        assert_eq!(repo.land(landing).unwrap(), Landed::Done(joined.clone()));
        assert_eq!((fs::read_to_string(dir.join("new")).unwrap(), git(&dir, &["status", "--porcelain"])), ("new\n".into(), String::new()));
    }
}

#[test]
fn worktree_branch_of_somebody_who_was_faster_stays() {
    if apart() {
        return;
    }
    let lab = Lab::new("faster");
    for round in 0..8 {
        let branch = format!("council/{round}/a");
        let places = ["one", "two", "three"].map(|name| lab.at(&format!("{round}-{name}")));
        let made = std::thread::scope(|scope| {
            let all = places.each_ref().map(|at| scope.spawn(|| lab.repo.add_worktree(at, &branch, &lab.base).is_ok()));
            all.map(|one| one.join().unwrap()).into_iter().filter(|made| *made).count()
        });
        assert_eq!(made, 1);
        assert_eq!(git(&lab.dir, &["rev-parse", &branch]), lab.base, "the branch of the one that was made");
    }
    // One whose files cannot be written leaves nothing.
    git(&lab.dir, &["config", "filter.bad.smudge", "false"]);
    git(&lab.dir, &["config", "filter.bad.clean", "cat"]);
    git(&lab.dir, &["config", "filter.bad.required", "true"]);
    fs::write(lab.dir.join(".git/info/attributes"), "a.txt filter=bad\n").unwrap();
    let count = lab.repo.worktrees().unwrap().len();
    lab.repo.add_worktree(&lab.at("bad"), "council/x/bad", &lab.base).unwrap_err();
    assert!(!lab.at("bad").exists() && try_git(&lab.dir, &["rev-parse", "--verify", "refs/heads/council/x/bad"]).is_err());
    assert_eq!(lab.repo.worktrees().unwrap().len(), count);
}

#[test]
fn worktree_is_found_by_its_folder_however_it_is_written() {
    if apart() {
        return;
    }
    let lab = Lab::new("letters");
    // `é` and `ệ` as letters with accents apart, as some programs name folders.
    let at = lab.at("Vie\u{302}\u{323}t e\u{301}/codex");
    lab.repo.add_worktree(&at, "council/x/codex", "main").unwrap();
    write(&at, "a.txt", "staged\n");
    git(&at, &["add", "a.txt"]);
    for written in [at.clone(), lab.at("Vi\u{1ec7}t \u{e9}/codex"), lab.at("vI\u{1ec7}T \u{e9}/CODEX")] {
        if written.exists() {
            assert_eq!(lab.repo.open_worktree(&written).unwrap(), Repo::open(&at).unwrap(), "{written:?}");
            assert!(err(lab.repo.add_worktree(&written.join("sub"), "council/x/b", "main")).contains("is inside of"));
        }
    }
    fs::remove_dir_all(&at).unwrap();
    let made = lab.repo.remake_worktree(&at, "council/x/codex", &lab.base).unwrap();
    assert_eq!((made.gone, fs::read_to_string(at.join("a.txt")).unwrap()), (None, "staged\n".into()));
    git(&at, &["restore", "--staged", "--worktree", "."]);
    // Gone with the folder it was in, and removed then.
    fs::remove_dir_all(at.parent().unwrap()).unwrap();
    assert_eq!(lab.repo.remove_worktree(&at).unwrap(), Removed::Done);
    assert_eq!(lab.repo.worktrees().unwrap().len(), 1);
}

#[test]
fn worktree_made_again_is_whole_or_says_so() {
    if apart() {
        return;
    }
    let lab = Lab::new("half");
    let seat = lab.seat("codex");
    let at = seat.root().to_path_buf();
    write(&at, "ü/č.txt", "staged only\n");
    git(&at, &["add", "-A"]);
    let again = || lab.repo.remake_worktree(&at, "council/x/codex", &lab.base);
    // Its files cannot be written at first. Another try goes on with it.
    fs::remove_dir_all(&at).unwrap();
    git(&lab.dir, &["config", "filter.bad.smudge", "false"]);
    git(&lab.dir, &["config", "filter.bad.clean", "cat"]);
    git(&lab.dir, &["config", "filter.bad.required", "true"]);
    let attributes = lab.dir.join(".git/info/attributes");
    fs::write(&attributes, "a.txt filter=bad\n").unwrap();
    again().unwrap_err();
    again().unwrap_err();
    fs::remove_file(&attributes).unwrap();
    assert_eq!(again().unwrap().locked, None);
    assert_eq!(git(&at, &["status", "--porcelain", "-z"]), "M  ü/č.txt\0");
    assert_eq!(fs::read_to_string(at.join("a.txt")).unwrap().lines().count(), 20);

    // Git was killed while it wrote a file: nobody is given half of it.
    fs::write(seat.git_dir().join("locked"), "initializing\n").unwrap();
    write(&at, "a.txt", "1\n2\n");
    assert!(err(again()).contains("a.txt"));
    assert_eq!(fs::read_to_string(at.join("a.txt")).unwrap(), "1\n2\n", "nothing that is there is replaced");
    fs::remove_file(at.join("a.txt")).unwrap();
    assert_eq!(again().unwrap().locked, None);
    assert_eq!(git(&at, &["status", "--porcelain", "-z"]), "M  ü/č.txt\0");
}

#[test]
fn worktree_with_changes_that_git_was_told_to_overlook_is_kept() {
    if apart() {
        return;
    }
    let lab = Lab::new("overlooked");
    let seat = lab.seat("codex");
    let at = seat.root().to_path_buf();
    let kept = || match lab.repo.remove_worktree(&at).unwrap() {
        Removed::Kept(losses) => losses.changed.iter().chain(&losses.untracked).cloned().collect::<Vec<_>>(),
        Removed::Done => panic!("it was removed"),
    };
    git(&at, &["update-index", "--assume-unchanged", "a.txt", ".gitignore"]);
    git(&at, &["update-index", "--skip-worktree", "ü/č.txt", "b with space.txt"]);
    write(&at, "a.txt", "changed\n");
    write(&at, "ü/č.txt", "changed\n");
    fs::remove_file(at.join("b with space.txt")).unwrap(); // as in a sparse checkout
    let index = fs::read(seat.git_dir().join("index")).unwrap();
    assert_eq!(kept(), ["a.txt", "ü/č.txt"].map(PathBuf::from));
    assert_eq!(fs::read(seat.git_dir().join("index")).unwrap(), index);
    git(&at, &["update-index", "--no-assume-unchanged", "a.txt", ".gitignore"]);
    git(&at, &["update-index", "--no-skip-worktree", "ü/č.txt", "b with space.txt"]);
    git(&at, &["restore", "."]);
    // New files that the settings of the person hide.
    git(&lab.dir, &["config", "status.showUntrackedFiles", "no"]);
    write(&at, "new", "");
    assert_eq!(kept(), [PathBuf::from("new")]);
    fs::remove_file(at.join("new")).unwrap();
    // Without its `.git` nobody knows what is in the folder.
    fs::rename(at.join(".git"), lab.top.join("its git")).unwrap();
    write(&at, "a.txt", "changed\n");
    lab.repo.remove_worktree(&at).unwrap_err();
    assert!(at.join("a.txt").exists() && seat.git_dir().exists());
    fs::rename(lab.top.join("its git"), at.join(".git")).unwrap();
    git(&at, &["restore", "."]);
    assert_eq!(lab.repo.remove_worktree(&at).unwrap(), Removed::Done);
}

#[test]
fn worktree_of_a_bare_a_shallow_and_an_empty_repository() {
    if apart() {
        return;
    }
    let lab = Lab::new("kinds");
    write(&lab.dir, "a.txt", "second\n");
    let second = commit(&lab.dir, "Second");
    git(&lab.top, &["clone", "-q", "--bare", "home", "bare.git"]);
    let first = lab.at("first");
    git(&lab.top.join("bare.git"), &["worktree", "add", "-q", "-b", "mine", first.to_str().unwrap(), "main"]);
    git(&first, &["config", "user.name", "Person"]);
    git(&first, &["config", "user.email", "p@example.invalid"]);
    let repo = Repo::open(&first).unwrap();
    assert!(err(repo.add_worktree(&lab.top.join("bare.git/x"), "council/x/a", "main")).contains("is inside of"));
    repo.add_worktree(&lab.at("bare"), "council/x/a", "main").unwrap();
    write(&lab.at("bare"), "new", "new\n");
    let joined = commit(&lab.at("bare"), "Work");
    // Nobody has `main` open, and a bare repository names it as its own.
    let landing = Landing { target: "refs/heads/main", tip: &second, joined: &joined, how: How::FastForward };
    assert_eq!(repo.land(landing).unwrap(), Landed::Done(joined.clone()));
    assert_eq!(git(&first, &["rev-parse", "main"]), joined);

    git(&lab.top, &["clone", "-q", "--depth", "1", &format!("file://{}", lab.dir.display()), "shallow"]);
    let repo = Repo::open(lab.top.join("shallow")).unwrap();
    assert!(!repo.contains("main", &lab.base).unwrap());
    repo.add_worktree(&lab.at("shallow"), "council/x/a", "main").unwrap();
    assert_eq!(repo.remove_worktree(&lab.at("shallow")).unwrap(), Removed::Done);

    fs::create_dir(lab.top.join("empty")).unwrap();
    git(&lab.top.join("empty"), &["init", "-q"]);
    let repo = Repo::open(lab.top.join("empty")).unwrap();
    assert!(repo.worktrees().unwrap()[0].head.is_none());
    assert!(repo.add_worktree(&lab.at("empty"), "council/x/a", "HEAD").is_err() && !lab.at("empty").exists());
    assert!(repo.snapshot().unwrap().head.is_none() && repo.snapshot_commit().is_err());
}

#[test]
fn worktree_targets_are_whole_names_of_refs() {
    if apart() {
        return;
    }
    let lab = Lab::new("names");
    write(&lab.dir, "a.txt", "second\n");
    let second = commit(&lab.dir, "Second");
    for name in ["refs/heads/main~1", "refs/heads/main@{0}", "refs/heads/main^{tree}", "refs/heads/main:a.txt", "refs/heads/../heads/main", "-refs/heads/main", "refs/"] {
        assert!(lab.repo.moved_since(name, &second).is_err(), "{name}");
    }
    assert!(Path::new(&head(&lab.dir)).to_str() == Some(&second));
}
