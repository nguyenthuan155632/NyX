//! Discarding changes and having them back, in repositories of their own in
//! temporary folders. What is kept goes into one beside each.

mod apart;

use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use nyx_git::{Discard, Discarded, Group, KEPT_FOR, MAX_DISCARD, Repo, kept_copy, prune_kept};

fn apart() -> bool {
    apart::apart(|| {
        let ceiling = std::env::temp_dir().canonicalize().unwrap();
        let home = ceiling.join(format!("nyx-discard-home-{}", std::process::id()));
        let config = [("user.name", "Tester"), ("user.email", "tester@example.com"), ("commit.gpgsign", "false"), ("init.defaultBranch", "main")];
        let mut all: Vec<(&'static str, std::ffi::OsString)> = vec![
            ("GIT_CONFIG_GLOBAL", "/dev/null".into()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
            ("GIT_CEILING_DIRECTORIES", ceiling.into()),
            ("XDG_CONFIG_HOME", home.join(".config").into()),
            ("HOME", home.into()),
            ("GIT_CONFIG_COUNT", config.len().to_string().into()),
        ];
        let names = [("GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0"), ("GIT_CONFIG_KEY_1", "GIT_CONFIG_VALUE_1"), ("GIT_CONFIG_KEY_2", "GIT_CONFIG_VALUE_2"), ("GIT_CONFIG_KEY_3", "GIT_CONFIG_VALUE_3")];
        for ((key, value), (name, is)) in names.into_iter().zip(config) {
            all.extend([(key, name.into()), (value, is.into())]);
        }
        all
    })
}

/// A repository, and the folder for what is kept beside it.
struct World {
    top: PathBuf,
    dir: PathBuf,
    kept: PathBuf,
    repo: Repo,
}

impl World {
    fn new(name: &str) -> World {
        assert!(apart::is_apart(), "the test does not begin with `if apart() {{ return; }}`");
        let top = std::env::temp_dir().canonicalize().unwrap().join(format!("nyx-discard-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        let (dir, kept) = (top.join("work"), top.join("caches/kept"));
        fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        let repo = Repo::open(&dir).unwrap();
        let world = World { top, dir, kept, repo };
        world.write("a.txt", "one\ntwo\nthree\n");
        world.commit();
        world
    }

    fn path(&self, file: &str) -> PathBuf {
        self.dir.join(file)
    }

    fn write(&self, file: &str, text: impl AsRef<[u8]>) {
        let path = self.path(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, file: &str) -> Vec<u8> {
        fs::read(self.path(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
    }

    fn there(&self, file: &str) -> bool {
        fs::symlink_metadata(self.path(file)).is_ok()
    }

    fn mode(&self, file: &str) -> u32 {
        fs::symlink_metadata(self.path(file)).unwrap().mode() & 0o777
    }

    fn commit(&self) {
        git(&self.dir, &["add", "--all"]);
        git(&self.dir, &["commit", "-q", "-m", "Now"]);
    }

    /// What git says of it, a line for each file.
    fn status(&self) -> String {
        git(&self.dir, &["status", "--porcelain", "--untracked-files=all"])
    }

    fn try_discard(&self, files: &[&str]) -> Result<Discarded, String> {
        let paths: Vec<&Path> = files.iter().map(Path::new).collect();
        self.repo.discard(&paths, &self.kept).map_err(|why| why.to_string())
    }

    fn discard(&self, files: &[&str]) -> Discarded {
        self.try_discard(files).unwrap()
    }

    /// Discards these, sees that git finds `then`, and has them back as they were.
    fn there_and_back(&self, files: &[&str], then: &str) {
        let (before, was) = (self.status(), self.look());
        let done = self.discard(files);
        assert_eq!(self.status(), then, "{files:?} are discarded");
        assert_eq!(self.undo(&done), Ok(files.len()));
        assert_eq!((self.status(), self.look()), (before, was), "{files:?} are back");
        assert!(self.undo(&done).unwrap_err().starts_with("What was discarded is not kept any more"), "once");
        assert_eq!(self.kept(), 0, "nothing is left of it");
    }

    fn undo(&self, done: &Discarded) -> Result<usize, String> {
        self.repo.undo_discard(&done.id, &self.kept).map_err(|why| why.to_string())
    }

    /// Everything in the working tree: name, mode, and text or where it leads.
    fn look(&self) -> Vec<(PathBuf, u32, Vec<u8>)> {
        fn into(folder: &Path, all: &mut Vec<(PathBuf, u32, Vec<u8>)>) {
            for entry in fs::read_dir(folder).unwrap().map(Result::unwrap).filter(|entry| entry.file_name() != ".git") {
                let (path, is) = (entry.path(), entry.metadata().unwrap());
                if is.is_dir() {
                    into(&path, all);
                } else {
                    let text = if is.is_symlink() { fs::read_link(&path).unwrap().as_os_str().as_bytes().into() } else { fs::read(&path).unwrap() };
                    all.push((path, is.mode(), text));
                }
            }
        }
        let mut all = Vec::new();
        into(&self.dir, &mut all);
        all.sort();
        all
    }

    /// How many discards are kept.
    fn kept(&self) -> usize {
        let folders = |of: &Path| fs::read_dir(of).into_iter().flatten().map(|entry| entry.unwrap().path()).collect::<Vec<_>>();
        folders(&self.kept).iter().map(|repo| folders(repo).len()).sum()
    }

    /// `files` are refused with exactly this sentence, and nothing changes.
    fn refuses(&self, files: &[&str], why: &str) {
        let (status, was) = (self.status(), self.look());
        assert_eq!(self.try_discard(files).unwrap_err(), why);
        assert_eq!((self.status(), self.look(), self.kept()), (status, was, 0), "{files:?}");
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.top);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").current_dir(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim_end().into()
}

#[test]
fn changes_go_and_come_back() {
    if apart() {
        return;
    }
    let w = World::new("kinds");
    w.write("gone.txt", "gone\n");
    w.write("picture.png", b"\x89PNG\0\x01\x02");
    w.write("run.sh", "#!/bin/sh\n");
    w.write("my notes/tệp tin.txt", "xin chào\n");
    symlink("a.txt", w.path("link")).unwrap();
    symlink("a.txt", w.path("was-link")).unwrap();
    w.commit();

    // Modified, with an end that git would not show in a patch.
    w.write("a.txt", "one\nTWO\r\nthree");
    w.there_and_back(&["a.txt"], "");
    fs::remove_file(w.path("gone.txt")).unwrap();
    w.there_and_back(&["gone.txt"], " M a.txt");
    w.write("picture.png", b"\x89PNG\0\xff\xfe\0\0");
    fs::set_permissions(w.path("run.sh"), PermissionsExt::from_mode(0o755)).unwrap();
    w.write("my notes/tệp tin.txt", "tạm biệt\n");
    fs::remove_file(w.path("link")).unwrap();
    symlink("elsewhere", w.path("link")).unwrap();
    fs::remove_file(w.path("was-link")).unwrap();
    w.write("was-link", "a file now\n");
    let all = ["a.txt", "gone.txt", "picture.png", "run.sh", "my notes/tệp tin.txt", "link", "was-link"];
    for file in &all[2..] {
        let done = w.discard(&[file]);
        assert_eq!((done.restored, done.removed), (1, 0));
        assert!(!w.repo.status().unwrap().unstaged.iter().any(|left| left.path == Path::new(file)), "{file}: {}", w.status());
        w.undo(&done).unwrap();
    }
    assert_eq!((w.mode("run.sh"), w.read("was-link")), (0o755, b"a file now\n".to_vec()));
    w.there_and_back(&all, "");
}

#[test]
fn new_files_go_and_come_back() {
    if apart() {
        return;
    }
    let w = World::new("new");
    w.write(".gitignore", "*.log\n");
    w.commit();
    w.write("new.txt", "new\n");
    w.write("empty", "");
    w.write("run", "#!/bin/sh\n");
    fs::set_permissions(w.path("run"), PermissionsExt::from_mode(0o755)).unwrap();
    w.write("read-only", "x\n");
    fs::set_permissions(w.path("read-only"), PermissionsExt::from_mode(0o444)).unwrap();
    w.write("-n", "a name like an option\n");
    w.write(":(top)*", "a name like a pattern\n");
    w.write("deep/er/one", "1\n");
    w.write("deep/two", "2\n");
    w.write("mixed/new", "new\n");
    w.write("mixed/a.log", "ignored\n");
    // A link to a file outside of the repository, which stays.
    fs::write(w.top.join("outside"), "outside\n").unwrap();
    symlink("../outside", w.path("out")).unwrap();
    symlink("nowhere", w.path("dangling")).unwrap();

    let done = w.discard(&["deep/er/one"]);
    assert!(!w.there("deep/er") && w.there("deep/two"), "a folder with nothing in it goes");
    w.undo(&done).unwrap();
    let all = ["new.txt", "empty", "run", "read-only", "-n", ":(top)*", "deep/er/one", "deep/two", "mixed/new", "out", "dangling"];
    let (before, was) = (w.status(), w.look());
    let done = w.discard(&all);
    assert_eq!((done.restored, done.removed, w.status().as_str()), (0, all.len(), ""));
    assert!(!w.there("deep") && w.there("mixed/a.log"), "what is ignored stays");
    assert_eq!(fs::read(w.top.join("outside")).unwrap(), b"outside\n");
    assert_eq!(w.undo(&done), Ok(all.len()));
    assert_eq!((w.status(), w.look()), (before, was));
}

/// What is staged of a file is not touched: the rest goes back to it.
#[test]
fn a_file_that_is_staged_in_part_goes_back_to_what_is_staged() {
    if apart() {
        return;
    }
    let w = World::new("part");
    w.write("a.txt", "ONE\ntwo\nthree\n");
    w.write("added", "staged\n");
    git(&w.dir, &["add", "a.txt", "added"]);
    let staged = git(&w.dir, &["diff", "--cached"]);
    w.write("a.txt", "ONE\ntwo\nTHREE\n");
    fs::remove_file(w.path("added")).unwrap();
    assert_eq!(w.status(), "MM a.txt\nAD added");
    let done = w.discard(&["a.txt", "added"]);
    assert_eq!((w.read("a.txt"), w.read("added")), (b"ONE\ntwo\nthree\n".to_vec(), b"staged\n".to_vec()));
    assert_eq!((w.status().as_str(), git(&w.dir, &["diff", "--cached"])), ("M  a.txt\nA  added", staged.clone()));
    w.refuses_when_kept(&["a.txt"], "a.txt is staged: unstage it first");
    w.undo(&done).unwrap();
    assert_eq!((w.status().as_str(), git(&w.dir, &["diff", "--cached"])), ("MM a.txt\nAD added", staged));

    // A new name that is staged, with a change after it.
    git(&w.dir, &["reset", "-q", "--hard"]);
    git(&w.dir, &["mv", "a.txt", "b.txt"]);
    w.write("b.txt", "one\ntwo\nthree\nfour\n");
    w.there_and_back(&["b.txt"], "R  a.txt -> b.txt");
}

impl World {
    fn refuses_when_kept(&self, files: &[&str], why: &str) {
        assert_eq!(self.try_discard(files).unwrap_err(), why);
    }
}

/// Lines that end as on Windows are LF for git, and a patch would not tell.
#[test]
fn line_ends_come_back_as_they_were() {
    if apart() {
        return;
    }
    let w = World::new("crlf");
    w.write(".gitattributes", "*.txt text eol=crlf\n");
    w.write("win.txt", "one\r\ntwo\r\n");
    w.commit();
    assert_eq!(git(&w.dir, &["cat-file", "-s", "HEAD:win.txt"]), "8", "LF for git");
    w.write("win.txt", "one\r\nTWO\nthree\r\n");
    let done = w.discard(&["win.txt"]);
    assert_eq!((w.read("win.txt"), w.status()), (b"one\r\ntwo\r\n".to_vec(), String::new()));
    w.undo(&done).unwrap();
    assert_eq!(w.read("win.txt"), b"one\r\nTWO\nthree\r\n");
}

#[test]
fn what_is_not_discarded_says_why() {
    if apart() {
        return;
    }
    let w = World::new("refused");
    w.write(".gitignore", "*.log\n");
    w.write("dir/file", "x\n");
    w.write("dir/other", "x\n");
    w.commit();
    w.write("a.log", "ignored\n");
    w.write("staged", "x\n");
    git(&w.dir, &["add", "staged"]);
    w.write("a.txt", "changed\n");
    fs::write(w.top.join("outside"), "outside\n").unwrap();
    w.refuses(&[], "There is nothing to discard");
    w.refuses(&["staged"], "staged is staged: unstage it first");
    w.refuses(&["a.txt", "a.log"], "a.log is ignored by Git, and NyX does not discard it");
    w.refuses(&["a.txt", "nothing"], "nothing has no changes to discard");
    for outside in ["../outside", "/etc/hosts", ".git/config", "dir/../a.txt", "", ".", "dir"] {
        w.refuses(&["a.txt", outside], &format!("{outside} has no changes to discard"));
    }

    // Another repository in this one, and a file marked as new.
    git(&w.dir, &["init", "-q", "nested"]);
    w.write("nested/x", "x\n");
    git(&w.path("nested"), &["add", "."]);
    git(&w.path("nested"), &["commit", "-q", "-m", "x"]);
    w.refuses(&["nested/"], "nested/ is a repository of its own: NyX does not remove it");
    w.refuses(&["nested/x"], "nested/x has no changes to discard");
    w.write("marked", "new to all\n");
    git(&w.dir, &["add", "--intent-to-add", "marked"]);
    w.refuses(&["marked"], "marked is new to Git and has nothing to go back to: stage it, or unstage it first");

    // Which can make a rename of it.
    w.write("long", "some\nlines\nof\ntext\n");
    git(&w.dir, &["add", "long"]);
    git(&w.dir, &["commit", "-q", "-m", "Long", "long"]);
    fs::rename(w.path("long"), w.path("longer")).unwrap();
    git(&w.dir, &["add", "--intent-to-add", "longer"]);
    w.refuses(&["longer"], "longer was renamed, which NyX does not discard: stage it, or rename it back");

    // Something else where a file was, or on the way to it.
    fs::remove_file(w.path("dir/file")).unwrap();
    w.write("dir/file/new", "new\n");
    w.refuses(&["dir/file"], "There is a folder where dir/file was: move it away first");
    fs::remove_dir_all(w.path("dir")).unwrap();
    w.write("dir", "a file\n");
    w.refuses(&["dir/other"], "dir is not a folder any more, so dir/other has no place: move it away first");
    fs::remove_file(w.path("dir")).unwrap();
    fs::create_dir(w.top.join("elsewhere")).unwrap();
    fs::write(w.top.join("elsewhere/other"), "not of this repository\n").unwrap();
    symlink("../elsewhere", w.path("dir")).unwrap();
    w.refuses(&["dir/other"], "dir/other is behind dir, a link that NyX does not follow");
    assert_eq!(fs::read(w.top.join("elsewhere/other")).unwrap(), b"not of this repository\n");

    fs::write(w.repo.git_dir().join("index.lock"), "").unwrap();
    w.refuses(&["a.txt"], "Git is at work in this repository (it has an index.lock): try again when it is done");
}

#[test]
fn conflicts_and_submodules_are_not_discarded() {
    if apart() {
        return;
    }
    let w = World::new("conflict");
    git(&w.dir, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", w.dir.to_str().unwrap(), "sub"]);
    w.commit();
    git(&w.dir, &["checkout", "-q", "-b", "other"]);
    w.write("a.txt", "theirs\n");
    w.commit();
    git(&w.dir, &["checkout", "-q", "main"]);
    w.write("a.txt", "ours\n");
    w.commit();
    assert!(!Command::new("git").current_dir(&w.dir).args(["merge", "-q", "other"]).output().unwrap().status.success());
    w.write("sub/a.txt", "changed\n");
    w.refuses(&["a.txt"], "a.txt has conflicts: resolve them first");
    w.refuses(&["sub"], "sub is a submodule: discard its changes in its own folder");
    let status = w.repo.status().unwrap();
    assert!(status.unstaged.iter().all(|file| file.discard(Group::Unstaged).is_err()), "{status:?}");
}

#[test]
fn a_status_says_what_discarding_does() {
    if apart() {
        return;
    }
    let w = World::new("says");
    w.write("a.txt", "changed\n");
    w.write("new", "new\n");
    let status = w.repo.status().unwrap();
    assert_eq!(status.unstaged[0].discard(Group::Unstaged), Ok(Discard::Restore));
    assert_eq!(status.untracked[0].discard(Group::Untracked), Ok(Discard::Remove));
    assert!(status.unstaged[0].discard(Group::Staged).is_err());
}

#[test]
fn what_changed_again_is_not_overwritten_by_an_undo() {
    if apart() {
        return;
    }
    let w = World::new("again");
    w.write("a.txt", "mine\n");
    w.write("new", "new\n");
    let done = w.discard(&["a.txt", "new"]);
    let copy = kept_copy(&w.kept, w.repo.root(), &done.id);
    let kept = format!("changed after it was discarded, so nothing was put back. What was discarded is kept in {}", copy.display());
    w.write("a.txt", "one\ntwo\nthree\nfour\n");
    assert_eq!(w.undo(&done), Err(format!("a.txt {kept}")));
    assert!(!w.there("new") && w.read("a.txt").ends_with(b"four\n"));
    git(&w.dir, &["checkout", "-q", "a.txt"]);
    w.write("new", "another\n");
    assert_eq!(w.undo(&done), Err(format!("new {kept}")));
    assert_eq!(w.read("a.txt"), b"one\ntwo\nthree\n");
    // The copies can be had by hand, under their names.
    assert_eq!((fs::read(copy.join("files/a.txt")).unwrap(), fs::read(copy.join("files/new")).unwrap()), (b"mine\n".to_vec(), b"new\n".to_vec()));
    // As it was left, it can be put back after all.
    fs::remove_file(w.path("new")).unwrap();
    assert_eq!(w.undo(&done), Ok(2));
    assert_eq!((w.read("a.txt"), w.read("new")), (b"mine\n".to_vec(), b"new\n".to_vec()));
}

#[test]
fn an_undo_is_of_its_own_repository() {
    if apart() {
        return;
    }
    let (w, other) = (World::new("own"), World::new("other"));
    w.write("a.txt", "mine\n");
    let done = w.discard(&["a.txt"]);
    let gone = "What was discarded is not kept any more: it was put back, is older than 14 days, or made room for newer";
    for id in [done.id.as_str(), "", "..", "../..", "1-zzzzzzzz", "1-00000000"] {
        assert_eq!(other.repo.undo_discard(id, &w.kept).unwrap_err().to_string(), gone, "{id}");
    }
    assert_eq!(w.undo(&done), Ok(1));
}

#[test]
fn what_is_kept_is_for_this_user_only_and_has_an_end() {
    if apart() {
        return;
    }
    let w = World::new("kept");
    w.write("deep/new", "secret\n");
    fs::set_permissions(w.path("deep/new"), PermissionsExt::from_mode(0o644)).unwrap();
    let done = w.discard(&["deep/new"]);
    let left = done.until.duration_since(SystemTime::now()).unwrap();
    assert!(left <= KEPT_FOR && left > KEPT_FOR - Duration::from_secs(60));
    let mut path = kept_copy(&w.kept, w.repo.root(), &done.id).join("files/deep/new");
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    while path.pop() && path.starts_with(&w.kept) {
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o700, "{}", path.display());
    }
    // One of long ago goes, and nothing that is not of a discard.
    let copy = kept_copy(&w.kept, w.repo.root(), &done.id);
    let old = copy.with_file_name("1000000000-0123abcd");
    fs::create_dir(&old).unwrap();
    fs::create_dir(copy.with_file_name("notes")).unwrap();
    prune_kept(&w.kept);
    assert!(copy.exists() && copy.with_file_name("notes").exists() && !old.exists());
}

/// A file of `mb` that takes no room on the disk.
fn large(w: &World, file: &str, mb: u64) {
    fs::File::create(w.path(file)).unwrap().set_len(mb << 20).unwrap();
}

#[test]
fn a_huge_file_is_not_discarded_and_the_oldest_make_room() {
    if apart() {
        return;
    }
    let w = World::new("huge");
    large(&w, "huge", (MAX_DISCARD >> 20) + 1);
    w.refuses(&["huge"], "These files have 51 MB, and NyX keeps at most 50 MB of one discard: choose fewer");
    fs::remove_file(w.path("huge")).unwrap();
    let ids: Vec<_> = (0..5)
        .map(|i| {
            large(&w, "large", 45);
            let done = w.discard(&["large"]);
            // Those of one second are told apart by nothing: this one is older.
            let old = kept_copy(&w.kept, w.repo.root(), &done.id);
            let id = format!("{}-0000000{i}", SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs() - 100 + i);
            fs::rename(&old, old.with_file_name(&id)).unwrap();
            Discarded { id, ..done }
        })
        .collect();
    assert_eq!(w.kept(), 4, "200 MB have room for four");
    assert!(w.undo(&ids[0]).is_err());
    assert_eq!(w.undo(&ids[4]), Ok(1));
}

/// A filter of git that fails: the file would be lost, and is put back.
#[test]
fn when_git_fails_everything_is_as_it_was() {
    if apart() {
        return;
    }
    let w = World::new("fails");
    w.write("b.dat", "b\n");
    w.commit();
    git(&w.dir, &["config", "filter.broken.smudge", "false"]);
    git(&w.dir, &["config", "filter.broken.required", "true"]);
    w.write("a.txt", "mine\n");
    w.write("b.dat", "mine too\n");
    w.write("new/file", "new\n");
    w.write(".git/info/attributes", "*.dat filter=broken\n");
    let was = w.look();
    let why = w.try_discard(&["a.txt", "b.dat", "new/file"]).unwrap_err();
    assert!(why.ends_with(". Nothing was discarded") && why.contains("filter"), "{why}");
    assert_eq!((w.look(), w.kept()), (was, 0));
    // One that was deleted is deleted again.
    fs::remove_file(w.path("a.txt")).unwrap();
    assert!(w.try_discard(&["a.txt", "b.dat"]).is_err());
    assert!(!w.there("a.txt") && w.read("b.dat") == b"mine too\n");
}

/// A hook may have put the rest of the changes aside meanwhile.
#[test]
fn nothing_is_discarded_during_a_commit() {
    if apart() {
        return;
    }
    let w = World::new("commit");
    let (began, go) = (w.top.join("began"), w.top.join("go"));
    let hook = w.repo.git_dir().join("hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\nwhile [ ! -e '{}' ]; do sleep 0.02; done\n", began.display(), go.display())).unwrap();
    fs::set_permissions(&hook, PermissionsExt::from_mode(0o755)).unwrap();
    w.write("staged", "x\n");
    git(&w.dir, &["add", "staged"]);
    w.write("a.txt", "mine\n");
    std::thread::scope(|scope| {
        let commit = scope.spawn(|| w.repo.try_commit("Wait"));
        while !began.exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let why = w.try_discard(&["a.txt"]);
        fs::write(&go, "").unwrap();
        assert_eq!(why.unwrap_err(), "A commit is being made in this repository: try again when it is done");
        commit.join().unwrap().unwrap();
    });
    w.there_and_back(&["a.txt"], "");
}

#[test]
fn a_linked_worktree_has_its_own() {
    if apart() {
        return;
    }
    let w = World::new("linked");
    let linked = w.top.join("linked");
    git(&w.dir, &["worktree", "add", "-q", linked.to_str().unwrap()]);
    fs::write(linked.join("a.txt"), "mine\n").unwrap();
    w.write("a.txt", "of the first\n");
    let repo = Repo::open(&linked).unwrap();
    let done = repo.discard(&[Path::new("a.txt")], &w.kept).unwrap();
    assert_eq!((fs::read(linked.join("a.txt")).unwrap(), w.read("a.txt")), (b"one\ntwo\nthree\n".to_vec(), b"of the first\n".to_vec()));
    assert!(w.undo(&done).is_err());
    assert_eq!(repo.undo_discard(&done.id, &w.kept), Ok(1));
    assert_eq!(fs::read(linked.join("a.txt")).unwrap(), b"mine\n");
}
