//! A repository of a person and worktrees of seats beside it, for the tests of
//! both. Each test has a program of its own (see `apart`).

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use nyx_git::Repo;

#[path = "../apart/mod.rs"]
pub mod apart;

/// Every test begins with `if apart() { return; }`.
pub fn apart() -> bool {
    apart::apart(|| {
        let ceiling = std::env::temp_dir().canonicalize().unwrap();
        let home = ceiling.join(format!("nyx-seats-home-{}", std::process::id()));
        let all: Vec<(&'static str, OsString)> = vec![
            ("GIT_CONFIG_GLOBAL", "/dev/null".into()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
            ("GIT_CEILING_DIRECTORIES", ceiling.into()),
            ("XDG_CONFIG_HOME", home.join(".config").into()),
            ("HOME", home.into()),
        ];
        all
    })
}

pub struct Lab {
    /// The folder of everything, which has a space and another letter.
    pub top: PathBuf,
    /// The folder of the person, on `main`.
    pub dir: PathBuf,
    pub repo: Repo,
    /// The first commit.
    pub base: String,
}

impl Lab {
    pub fn new(name: &str) -> Lab {
        assert!(apart::is_apart(), "the test does not begin with `if apart() {{ return; }}`");
        let top = std::env::temp_dir().canonicalize().unwrap().join(format!("nyx seats é {name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        let dir = top.join("home");
        fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        git(&dir, &["config", "user.name", "Person"]);
        git(&dir, &["config", "user.email", "p@example.invalid"]);
        write(&dir, "a.txt", &(1..=20).map(|n| format!("{n}\n")).collect::<String>());
        write(&dir, "b with space.txt", "b\n");
        write(&dir, "ü/č.txt", "c\n");
        write(&dir, ".gitignore", "built/\n*.log\n");
        let base = commit(&dir, "Base");
        let repo = Repo::open(&dir).unwrap();
        Lab { top, dir, repo, base }
    }

    /// Where the worktree of a seat is.
    pub fn at(&self, seat: &str) -> PathBuf {
        self.top.join("trees").join(seat)
    }

    /// A worktree for a seat at the first commit, on `council/x/<seat>`.
    pub fn seat(&self, seat: &str) -> Repo {
        let at = self.at(seat);
        self.repo.add_worktree(&at, &format!("council/x/{seat}"), &self.base).unwrap();
        self.repo.open_worktree(&at).unwrap()
    }

    /// Everything of the person: each file of the folder with its bytes, the
    /// index, and where HEAD and `main` are.
    pub fn person(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut all = files(&self.dir);
        all.insert("the index".into(), fs::read(self.dir.join(".git/index")).unwrap());
        all.insert("HEAD".into(), fs::read(self.dir.join(".git/HEAD")).unwrap());
        all.insert("main".into(), git(&self.dir, &["rev-parse", "main"]).into());
        all.insert("stashes".into(), git(&self.dir, &["stash", "list"]).into());
        all
    }

    /// Leaves work of the person lying about: staged, not staged, both in one
    /// file, and new.
    pub fn messy(&self) {
        write(&self.dir, "b with space.txt", "staged\n");
        git(&self.dir, &["add", "--", "b with space.txt"]);
        write(&self.dir, "b with space.txt", "staged\nand more\n");
        write(&self.dir, "ü/č.txt", "mine\n");
        write(&self.dir, "ü/new ☃.txt", "new\n");
        write(&self.dir, "built/out", "built\n");
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.top);
    }
}

/// The files below `dir` with their bytes, without `.git`.
pub fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let (mut all, mut open) = (BTreeMap::new(), vec![dir.to_path_buf()]);
    while let Some(folder) = open.pop() {
        for entry in fs::read_dir(&folder).unwrap().flatten().filter(|entry| entry.file_name() != ".git") {
            let (path, kind) = (entry.path(), entry.file_type().unwrap());
            if kind.is_dir() {
                open.push(path);
            } else if kind.is_file() {
                let mut bytes = fs::read(&path).unwrap();
                bytes.push(entry.metadata().unwrap().permissions().mode() as u8);
                all.insert(path.strip_prefix(dir).unwrap().into(), bytes);
            }
        }
    }
    all
}

/// What git printed, without the last newline; with its words when it fails.
pub fn try_git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").current_dir(dir).args(args).output().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end_matches('\n').to_string();
    if out.status.success() { Ok(text(&out.stdout)) } else { Err(text(&out.stdout) + &text(&out.stderr)) }
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    try_git(dir, args).unwrap_or_else(|why| panic!("git {args:?}: {why}"))
}

pub fn write(dir: &Path, file: &str, content: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// Commits everything there is in `dir`.
pub fn commit(dir: &Path, message: &str) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
    head(dir)
}

pub fn head(dir: &Path) -> String {
    git(dir, &["rev-parse", "HEAD"])
}

pub fn script(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("#!/bin/sh\n{text}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}
