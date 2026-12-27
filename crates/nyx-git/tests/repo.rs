//! Runs the crate against real repositories built with git in temporary
//! folders. Git's global and system configuration are switched off, so the
//! user's settings (signing, hooks, default branch) cannot change results. Each
//! test has a program of its own for that (see `apart`).

mod apart;

use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use apart::is_apart;
use nyx_git::{
    CommitRefusal, Committed, DiffLimits, Error, FileStatus, Graph, Group, Head, LineKind, LogQuery, LogScope, NotCommitted, Operation, PushMode, PushTarget, RefKind, Repo, Upstream,
};

/// A fixed time for commits made through the crate (2023-11-14).
const T0: i64 = 1_700_000_000;
const DAY: i64 = 86_400;

/// Every test begins with `if apart() { return; }`.
fn apart() -> bool {
    apart::apart(|| {
        let ceiling = std::env::temp_dir().canonicalize().unwrap();
        // The default global ignore and attributes files live under these; a
        // user's `*.png` ignore rule must not reach the tests.
        let home = ceiling.join(format!("nyx-git-home-{}", std::process::id()));
        let date = format!("@{T0} +0000");
        vec![
            ("GIT_CONFIG_GLOBAL", "/dev/null".into()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
            ("GIT_CONFIG_COUNT", "5".into()),
            ("GIT_CONFIG_KEY_0", "user.name".into()),
            ("GIT_CONFIG_VALUE_0", "Test Author".into()),
            ("GIT_CONFIG_KEY_1", "user.email".into()),
            ("GIT_CONFIG_VALUE_1", "test@example.com".into()),
            ("GIT_CONFIG_KEY_2", "commit.gpgsign".into()),
            ("GIT_CONFIG_VALUE_2", "false".into()),
            ("GIT_CONFIG_KEY_3", "init.defaultBranch".into()),
            ("GIT_CONFIG_VALUE_3", "main".into()),
            ("GIT_CONFIG_KEY_4", "tag.gpgsign".into()),
            ("GIT_CONFIG_VALUE_4", "false".into()),
            ("GIT_CEILING_DIRECTORIES", ceiling.into()),
            ("XDG_CONFIG_HOME", home.join(".config").into()),
            ("HOME", home.into()),
            ("GIT_AUTHOR_DATE", date.clone().into()),
            ("GIT_COMMITTER_DATE", date.into()),
        ]
    })
}

/// A temporary folder removed at the end of the test.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        assert!(is_apart(), "the test does not begin with `if apart() {{ return; }}`");
        let dir = std::env::temp_dir().join(format!("nyx-git-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir.canonicalize().unwrap())
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs git for building fixtures; panics on failure.
fn git(dir: &Path, args: &[&str]) -> String {
    git_at(dir, args, T0)
}

/// Runs git with commit dates at `time`.
fn git_at(dir: &Path, args: &[&str], time: i64) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_AUTHOR_DATE", format!("@{time} +0000"))
        .env("GIT_COMMITTER_DATE", format!("@{time} +0000"))
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim_end().to_string()
}

fn write(dir: &Path, rel: &str, content: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

/// Writes, stages and commits one file at `time`; returns the SHA.
fn commit_file(dir: &Path, rel: &str, content: &str, message: &str, time: i64) -> String {
    write(dir, rel, content);
    git(dir, &["add", "--", rel]);
    git_at(dir, &["commit", "-q", "-m", message], time);
    git(dir, &["rev-parse", "HEAD"])
}

/// A new repository with one commit of `a.txt`.
fn repo_with_commit(t: &Temp, name: &str) -> (PathBuf, Repo) {
    let dir = t.path(name);
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q"]);
    commit_file(&dir, "a.txt", "one\ntwo\nthree\n", "First", T0);
    let repo = Repo::open(&dir).unwrap();
    (dir, repo)
}

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

#[test]
fn open_init_and_not_a_repository() {
    if apart() {
        return;
    }
    let t = Temp::new("open");
    let plain = t.path("plain");
    std::fs::create_dir_all(&plain).unwrap();
    assert_eq!(Repo::open(&plain).unwrap_err(), Error::NotARepository);
    assert!(matches!(Repo::open(t.path("missing")), Err(Error::Other(m)) if m.contains("No such folder")));

    let repo = Repo::init(&plain).unwrap();
    assert_eq!(repo.root(), plain);
    assert_eq!(repo.name(), "plain");
    assert_eq!(repo.git_dir(), plain.join(".git"));

    std::fs::create_dir_all(plain.join("deep/er")).unwrap();
    let inner = Repo::open(plain.join("deep/er")).unwrap();
    assert_eq!(inner.root(), plain);

    // A bare repository and the inside of `.git` have no working tree.
    let bare = t.path("bare.git");
    git(&t.0, &["init", "-q", "--bare", bare.to_str().unwrap()]);
    assert_eq!(Repo::open(&bare).unwrap_err(), Error::NotARepository);
    assert_eq!(Repo::open(plain.join(".git")).unwrap_err(), Error::NotARepository);

    let st = repo.status().unwrap();
    assert_eq!(st.head, Head::Branch { name: "main".into(), sha: None });
    assert!(st.is_clean() && st.upstream.is_none() && st.base.is_none() && st.last_fetch.is_none());
    assert!(repo.log(&LogQuery::default()).unwrap().is_empty());
    assert!(repo.log(&LogQuery { scope: LogScope::All, ..LogQuery::default() }).unwrap().is_empty());
}

#[test]
fn status_groups_and_line_counts() {
    if apart() {
        return;
    }
    let t = Temp::new("status");
    let (dir, repo) = repo_with_commit(&t, "r");
    commit_file(&dir, "move me.txt", "a\nb\nc\nd\ne\n", "Second", T0 + 1);
    commit_file(&dir, "gone.txt", "x\n", "Third", T0 + 2);

    write(&dir, "a.txt", "one\n2\nthree\nfour\n");
    git(&dir, &["add", "a.txt"]);
    write(&dir, "a.txt", "one\n2\nthree\nfour\nfive\n");
    git(&dir, &["mv", "move me.txt", "moved.txt"]);
    std::fs::write(dir.join("logo.png"), b"\x89PNG\r\n\x1a\n\0\0\0binary").unwrap();
    git(&dir, &["add", "logo.png"]);
    std::fs::remove_file(dir.join("gone.txt")).unwrap();
    write(&dir, "docs/new.md", "hello\n");

    let st = repo.status().unwrap();
    let staged: Vec<_> = st.staged.iter().map(|f| (f.status, f.path.clone(), f.orig_path.clone(), f.lines.map(|l| (l.added, l.removed)), f.binary)).collect();
    assert_eq!(
        staged,
        [
            (FileStatus::Modified, p("a.txt"), None, Some((2, 1)), false),
            (FileStatus::Added, p("logo.png"), None, None, true),
            (FileStatus::Renamed, p("moved.txt"), Some(p("move me.txt")), Some((0, 0)), false),
        ]
    );
    let unstaged: Vec<_> = st.unstaged.iter().map(|f| (f.status, f.path.clone(), f.lines.map(|l| (l.added, l.removed)))).collect();
    assert_eq!(unstaged, [(FileStatus::Modified, p("a.txt"), Some((1, 0))), (FileStatus::Deleted, p("gone.txt"), Some((0, 1)))]);
    let untracked: Vec<_> = st.untracked.iter().map(|f| (f.status, f.path.clone(), f.lines)).collect();
    assert_eq!(untracked, [(FileStatus::Untracked, p("docs/new.md"), None)]);
    assert!(!st.has_conflicts());
    assert_eq!(st.operation, None);
    assert_eq!(st.base.as_deref(), Some("main"));
    match &st.head {
        Head::Branch { name, sha: Some(sha) } => assert!(name == "main" && sha.len() == 40),
        other => panic!("unexpected head {other:?}"),
    }

    // Unstaging the rename by both paths puts it back as it was.
    repo.unstage(&st.staged[2].paths()).unwrap();
    let st = repo.status().unwrap();
    assert!(st.staged.iter().all(|f| f.path != p("moved.txt")));
    assert!(st.unstaged.iter().any(|f| f.path == p("move me.txt") && f.status == FileStatus::Deleted));
    assert!(st.untracked.iter().any(|f| f.path == p("moved.txt")));

    repo.stage_all().unwrap();
    let st = repo.status().unwrap();
    assert!(st.unstaged.is_empty() && st.untracked.is_empty());
    assert!(st.staged.iter().any(|f| f.status == FileStatus::Deleted && f.path == p("gone.txt")));
}

#[test]
fn stage_unstage_and_commit_before_the_first_commit() {
    if apart() {
        return;
    }
    let t = Temp::new("unborn");
    let dir = t.path("r");
    std::fs::create_dir_all(&dir).unwrap();
    let repo = Repo::init(&dir).unwrap();
    write(&dir, "f.txt", "x\ny\n");

    repo.stage(&[Path::new("f.txt")]).unwrap();
    let st = repo.status().unwrap();
    assert_eq!(st.staged.len(), 1);
    assert_eq!(st.staged[0].status, FileStatus::Added);
    assert_eq!(st.staged[0].lines.map(|l| (l.added, l.removed)), Some((2, 0)));
    let d = repo.file_diff(&st.staged[0], Group::Staged, DiffLimits::default()).unwrap();
    assert_eq!(d.files[0].status, FileStatus::Added);
    assert_eq!(d.files[0].added, 2);

    repo.unstage(&[Path::new("f.txt")]).unwrap();
    let st = repo.status().unwrap();
    assert!(st.staged.is_empty());
    assert_eq!(st.untracked.len(), 1);

    repo.stage(&[Path::new("f.txt")]).unwrap();
    let message = "Start: \"quoted\" and $HOME and `ticks`\n\n# not a comment here\n-dash line\n";
    let sha = repo.commit(message).unwrap();
    let c = repo.find_commit(&sha).unwrap();
    assert_eq!(c.sha, sha);
    assert_eq!(c.subject, "Start: \"quoted\" and $HOME and `ticks`");
    assert_eq!(c.body, "# not a comment here\n-dash line");
    assert_eq!((c.author_name.as_str(), c.author_email.as_str(), c.author_time), ("Test Author", "test@example.com", T0));
    assert!(c.parents.is_empty());
    assert_eq!(c.refs.iter().map(|r| (r.kind, r.name.as_str(), r.current)).collect::<Vec<_>>(), [(RefKind::Head, "HEAD", false), (RefKind::Branch, "main", true)]);

    assert!(matches!(repo.commit("  \n"), Err(Error::Other(_))));
    // Nothing staged: git says so on stdout, which becomes the message.
    assert!(matches!(repo.commit("again"), Err(Error::Other(m)) if m.contains("nothing to commit")));
}

#[test]
fn odd_file_names_are_kept_exact() {
    if apart() {
        return;
    }
    let t = Temp::new("names");
    let (dir, repo) = repo_with_commit(&t, "r");
    let names = ["line\nbreak.txt", "quote\"d.txt", "-dash.txt", "star*.txt", "tab\there.txt", "café ünï.txt"];
    for n in names {
        write(&dir, n, "content\n");
    }
    // A file that a glob `star*.txt` would also match.
    write(&dir, "starry.txt", "other\n");

    let st = repo.status().unwrap();
    let mut got: Vec<Vec<u8>> = st.untracked.iter().map(|f| f.path.as_os_str().as_bytes().to_vec()).collect();
    got.sort();
    let mut want: Vec<Vec<u8>> = names.iter().map(|n| n.as_bytes().to_vec()).chain([b"starry.txt".to_vec()]).collect();
    want.sort();
    assert_eq!(got, want);

    let paths: Vec<&Path> = names.iter().map(Path::new).collect();
    repo.stage(&paths).unwrap();
    let st = repo.status().unwrap();
    assert_eq!(st.staged.len(), names.len());
    // The glob was taken literally: starry.txt is still untracked.
    assert_eq!(st.untracked.iter().map(|f| f.path.clone()).collect::<Vec<_>>(), [p("starry.txt")]);

    for f in &st.staged {
        let d = repo.file_diff(f, Group::Staged, DiffLimits::default()).unwrap();
        assert_eq!(d.files.len(), 1, "{:?}", f.path);
        assert_eq!(d.files[0].new_path.as_deref(), Some(f.path.as_path()));
        assert_eq!(d.files[0].hunks[0].lines[0].text, "content");
    }
    let sha = repo.commit("Odd names").unwrap();
    let files = repo.commit_files(&sha).unwrap();
    let mut got: Vec<Vec<u8>> = files.iter().map(|f| f.path.as_os_str().as_bytes().to_vec()).collect();
    got.sort();
    let mut want: Vec<Vec<u8>> = names.iter().map(|n| n.as_bytes().to_vec()).collect();
    want.sort();
    assert_eq!(got, want);
    let diff = repo.commit_diff(&sha, DiffLimits::default()).unwrap();
    let mut got: Vec<Vec<u8>> = diff.files.iter().map(|f| f.path().unwrap().as_os_str().as_bytes().to_vec()).collect();
    got.sort();
    assert_eq!(got, want);
}

#[test]
fn working_tree_diffs() {
    if apart() {
        return;
    }
    let t = Temp::new("diffs");
    let (dir, repo) = repo_with_commit(&t, "r");
    commit_file(&dir, "code.rs", "fn score() -> f32 {\n    recency(entry.last_used)\n}\n", "Code", T0 + 1);
    commit_file(&dir, "tail.txt", "end\n", "Tail", T0 + 2);
    commit_file(&dir, "run.sh", "echo hi\n", "Script", T0 + 3);

    write(&dir, "code.rs", "fn score() -> f32 {\n    let base = recency(entry.last_used);\n}\n");
    std::fs::write(dir.join("tail.txt"), "end\nmore").unwrap();
    git(&dir, &["update-index", "--chmod=+x", "run.sh"]);
    write(&dir, "new.txt", "a\nb");

    let st = repo.status().unwrap();
    let code = st.unstaged.iter().find(|f| f.path == p("code.rs")).unwrap();
    let d = repo.file_diff(code, Group::Unstaged, DiffLimits::default()).unwrap();
    let f = &d.files[0];
    assert_eq!(f.status, FileStatus::Modified);
    let h = &f.hunks[0];
    assert_eq!(h.header, "@@ -1,3 +1,3 @@");
    let kinds: Vec<_> = h.lines.iter().map(|l| l.kind).collect();
    assert_eq!(kinds, [LineKind::Context, LineKind::Removed, LineKind::Added, LineKind::Context]);
    let added = &h.lines[2];
    assert_eq!((added.old_line, added.new_line), (None, Some(2)));
    let spans: Vec<&str> = added.changes.iter().map(|r| &added.text[r.clone()]).collect();
    assert_eq!(spans, ["let base = ", ";"]);
    assert!(h.lines[1].changes.is_empty());

    let tail = st.unstaged.iter().find(|f| f.path == p("tail.txt")).unwrap();
    let d = repo.file_diff(tail, Group::Unstaged, DiffLimits::default()).unwrap();
    let last = d.files[0].hunks[0].lines.last().unwrap();
    assert_eq!((last.kind, last.text.as_str(), last.no_newline), (LineKind::Added, "more", true));

    let script = st.staged.iter().find(|f| f.path == p("run.sh")).unwrap();
    let d = repo.file_diff(script, Group::Staged, DiffLimits::default()).unwrap();
    assert!(d.files[0].mode_changed());
    assert_eq!((d.files[0].old_mode, d.files[0].new_mode), (Some(0o100644), Some(0o100755)));
    assert!(d.files[0].hunks.is_empty());

    let new = &st.untracked[0];
    let d = repo.file_diff(new, Group::Untracked, DiffLimits::default()).unwrap();
    let f = &d.files[0];
    assert_eq!((f.status, f.added, f.new_mode), (FileStatus::Added, 2, Some(0o100644)));
    assert!(f.hunks[0].lines[1].no_newline);

    std::fs::write(dir.join("blob.bin"), b"a\0b").unwrap();
    let st = repo.status().unwrap();
    let blob = st.untracked.iter().find(|f| f.path == p("blob.bin")).unwrap();
    assert!(repo.file_diff(blob, Group::Untracked, DiffLimits::default()).unwrap().files[0].binary);

    // A big change is cut, and says so.
    let big: String = (0..500).map(|i| format!("line {i}\n")).collect();
    write(&dir, "a.txt", &big);
    let st = repo.status().unwrap();
    let a = st.unstaged.iter().find(|f| f.path == p("a.txt")).unwrap();
    let d = repo.file_diff(a, Group::Unstaged, DiffLimits { max_lines: 100, ..DiffLimits::default() }).unwrap();
    assert!(d.truncated && d.files[0].truncated);
    assert_eq!(d.files[0].hunks[0].lines.len(), 100);
    assert_eq!(d.files[0].added, 500);
    let d = repo.file_diff(a, Group::Unstaged, DiffLimits { max_bytes: 1000, ..DiffLimits::default() }).unwrap();
    assert!(d.truncated && d.files[0].truncated);
}

/// main: c1 → c2 → merge(c2, t2) → c4; topic: c1 → t1 → t2 (merged); open:
/// c2 → o1 (not merged). Returns the SHAs by name.
fn history(dir: &Path) -> std::collections::HashMap<&'static str, String> {
    let mut sha = std::collections::HashMap::new();
    git(dir, &["init", "-q"]);
    sha.insert("c1", commit_file(dir, "a.txt", "1\n", "c1 start", T0));
    git(dir, &["branch", "topic"]);
    sha.insert("c2", commit_file(dir, "a.txt", "1\n2\n", "c2 on main", T0 + 10));
    git(dir, &["branch", "open"]);
    git(dir, &["switch", "-q", "topic"]);
    sha.insert("t1", commit_file(dir, "t.txt", "t1\n", "t1 topic work", T0 + 20));
    sha.insert("t2", commit_file(dir, "t.txt", "t1\nt2\n", "t2 more topic", T0 + 30));
    git(dir, &["switch", "-q", "open"]);
    sha.insert("o1", commit_file(dir, "o.txt", "o\n", "o1 open work", T0 + 35));
    git(dir, &["switch", "-q", "main"]);
    git_at(dir, &["merge", "-q", "--no-ff", "-m", "Merge topic", "topic"], T0 + 40);
    sha.insert("m", git(dir, &["rev-parse", "HEAD"]));
    sha.insert("c4", commit_file(dir, "a.txt", "1\n2\n4\n", "c4 after merge", T0 + 50));
    git(dir, &["tag", "-a", "-m", "release", "v1.0", sha["m"].as_str()]);
    git(dir, &["tag", "light", sha["c1"].as_str()]);
    sha
}

#[test]
fn log_refs_paging_filter_and_graph() {
    if apart() {
        return;
    }
    let t = Temp::new("log");
    let dir = t.path("r");
    std::fs::create_dir_all(&dir).unwrap();
    let sha = history(&dir);
    let repo = Repo::open(&dir).unwrap();

    let head = repo.log(&LogQuery::default()).unwrap();
    let names = |cs: &[nyx_git::Commit]| cs.iter().map(|c| c.subject.split(' ').next().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(names(&head), ["c4", "Merge", "t2", "t1", "c2", "c1"]);
    assert_eq!(head[0].refs.iter().map(|r| (r.kind, r.name.as_str())).collect::<Vec<_>>(), [(RefKind::Head, "HEAD"), (RefKind::Branch, "main")]);
    assert_eq!(head[1].refs.iter().map(|r| (r.kind, r.name.as_str())).collect::<Vec<_>>(), [(RefKind::Tag, "v1.0")]);
    assert!(head[1].is_merge());
    assert_eq!(head[1].parents, [sha["c2"].clone(), sha["t2"].clone()]);
    assert_eq!(head[5].refs.iter().map(|r| (r.kind, r.name.as_str())).collect::<Vec<_>>(), [(RefKind::Tag, "light")]);
    assert!(head[0].short_sha.len() >= 7 && sha["c4"].starts_with(&head[0].short_sha));

    // Paging two ways gives the same commits.
    let page = |skip, limit| repo.log(&LogQuery { skip, limit, ..LogQuery::default() }).unwrap();
    assert_eq!(names(&page(0, 2)), ["c4", "Merge"]);
    assert_eq!(names(&page(2, 2)), ["t2", "t1"]);
    assert_eq!(names(&page(4, 10)), ["c2", "c1"]);
    let after = repo.log(&LogQuery { after: Some(head[1].sha.clone()), limit: 2, ..LogQuery::default() }).unwrap();
    assert_eq!(names(&after), ["t2", "t1"]);

    // The graph laid out page by page equals the whole layout.
    let whole = Graph::layout(head.iter().map(|c| (c.sha.as_str(), c.parents.as_slice())));
    let mut g = Graph::new();
    let paged: Vec<_> = [page(0, 2), page(2, 2), page(4, 10)].iter().flatten().map(|c| g.row(&c.sha, &c.parents)).collect();
    assert_eq!(whole, paged);
    assert!(whole[1].merge);
    assert_eq!(whole[1].edges.iter().map(|e| (e.from, e.to)).collect::<Vec<_>>(), [(0, 0), (0, 1)]);
    // t1 (lane 1) and c2 (lane 0) both lead to c1: the topic lane joins
    // lane 0 on c2's row, and c1 stays on the left.
    assert_eq!(whole[3].lane, 1);
    assert_eq!(whole[3].edges.iter().map(|e| (e.from, e.to)).collect::<Vec<_>>(), [(0, 0), (1, 1)]);
    assert_eq!(whole[4].lane, 0);
    assert_eq!(whole[4].edges.iter().map(|e| (e.from, e.to)).collect::<Vec<_>>(), [(0, 0), (1, 0)]);
    assert_eq!((whole[5].lane, whole[5].edges.len()), (0, 0));

    // All branches adds the open branch.
    let all = repo.log(&LogQuery { scope: LogScope::All, ..LogQuery::default() }).unwrap();
    assert_eq!(all.len(), 7);
    let o1 = all.iter().find(|c| c.sha == sha["o1"]).unwrap();
    assert_eq!(o1.refs.iter().map(|r| (r.kind, r.name.as_str())).collect::<Vec<_>>(), [(RefKind::Branch, "open")]);
    let rows = Graph::layout(all.iter().map(|c| (c.sha.as_str(), c.parents.as_slice())));
    assert!(rows.iter().all(|r| r.width <= 3));

    // Filters: message, author, SHA prefix; paging applies after filtering.
    let filter = |f: &str, skip| repo.log(&LogQuery { filter: Some(f.into()), skip, ..LogQuery::default() }).unwrap();
    assert_eq!(names(&filter("TOPIC", 0)), ["Merge", "t2", "t1"]);
    assert_eq!(names(&filter("topic", 1)), ["t2", "t1"]);
    assert_eq!(names(&filter(&sha["c2"][..8], 0)), ["c2"]);
    assert_eq!(filter("test author", 0).len(), 6);
    assert!(filter("nobody", 0).is_empty());

    let rev = repo.log(&LogQuery { scope: LogScope::Rev("topic".into()), ..LogQuery::default() }).unwrap();
    assert_eq!(names(&rev), ["t2", "t1", "c1"]);
    assert!(matches!(repo.log(&LogQuery { scope: LogScope::Rev("--all".into()), ..LogQuery::default() }), Err(Error::InvalidName(_))));
}

#[test]
fn commit_detail_for_root_normal_and_merge() {
    if apart() {
        return;
    }
    let t = Temp::new("detail");
    let dir = t.path("r");
    std::fs::create_dir_all(&dir).unwrap();
    let sha = history(&dir);
    let repo = Repo::open(&dir).unwrap();

    let root = repo.commit_detail(&sha["c1"], DiffLimits::default()).unwrap();
    assert_eq!(root.commit.subject, "c1 start");
    assert!(root.commit.parents.is_empty());
    assert_eq!(root.files.len(), 1);
    assert_eq!((root.files[0].status, root.files[0].lines.map(|l| (l.added, l.removed))), (FileStatus::Added, Some((1, 0))));
    assert_eq!(root.diff.files[0].status, FileStatus::Added);

    let c4 = repo.commit_detail(&sha["c4"], DiffLimits::default()).unwrap();
    assert_eq!(c4.commit.parents, [sha["m"].clone()]);
    assert_eq!(c4.files.iter().map(|f| (f.status, f.path.clone())).collect::<Vec<_>>(), [(FileStatus::Modified, p("a.txt"))]);
    let h = &c4.diff.files[0].hunks[0];
    assert_eq!((h.old_start, h.old_count, h.new_start, h.new_count), (1, 2, 1, 3));

    // A merge shows what it brought in from the merged branch.
    let m = repo.commit_detail(&sha["m"], DiffLimits::default()).unwrap();
    assert!(m.commit.is_merge());
    assert_eq!(m.files.iter().map(|f| (f.status, f.path.clone(), f.lines.map(|l| l.added))).collect::<Vec<_>>(), [(FileStatus::Added, p("t.txt"), Some(2))]);
    assert_eq!(m.diff.files.len(), 1);
    assert_eq!(m.diff.files[0].added, 2);

    assert_eq!(repo.resolve("v1.0").unwrap(), sha["m"]);
    assert_eq!(repo.resolve(&sha["c2"][..10]).unwrap(), sha["c2"]);
    assert!(matches!(repo.resolve("-p"), Err(Error::InvalidName(_))));
}

#[test]
fn branch_and_tag_at_a_commit() {
    if apart() {
        return;
    }
    let t = Temp::new("create");
    let dir = t.path("r");
    std::fs::create_dir_all(&dir).unwrap();
    let sha = history(&dir);
    let repo = Repo::open(&dir).unwrap();

    repo.create_branch("from-c2", Some(&sha["c2"]), false).unwrap();
    assert_eq!(repo.resolve("from-c2").unwrap(), sha["c2"]);
    assert_eq!(repo.status().unwrap().head.branch(), Some("main"));
    repo.create_branch("work/next", None, true).unwrap();
    assert_eq!(repo.status().unwrap().head, Head::Branch { name: "work/next".into(), sha: Some(sha["c4"].clone()) });

    repo.create_tag("v0.1", &sha["c2"], None).unwrap();
    repo.create_tag("v0.2", &sha["c4"], Some("Release notes\n\nline two")).unwrap();
    assert_eq!(repo.resolve("v0.1").unwrap(), sha["c2"]);
    assert_eq!(repo.resolve("v0.2").unwrap(), sha["c4"]);
    assert_eq!(git(&dir, &["cat-file", "-t", "v0.2"]), "tag");

    for bad in ["", "-x", "a..b", "has space", "end.lock", "HEAD", "@{-1}", "x~1", "a:b"] {
        assert!(matches!(repo.create_branch(bad, None, false), Err(Error::InvalidName(_))), "{bad:?}");
    }
    assert!(matches!(repo.create_tag("bad tag", "HEAD", None), Err(Error::InvalidName(_))));
    assert!(matches!(repo.create_branch("ok", Some("--orphan"), false), Err(Error::InvalidName(_))));
    assert!(matches!(repo.create_branch("from-c2", None, false), Err(Error::Other(m)) if m.contains("already exists")));
}

/// A bare "remote" next to a clone of it, both with `history` in them.
fn remote_and_clone(t: &Temp) -> (PathBuf, PathBuf, Repo) {
    let src = t.path("src");
    std::fs::create_dir_all(&src).unwrap();
    history(&src);
    let remote = t.path("remote.git");
    git(&t.0, &["clone", "-q", "--bare", src.to_str().unwrap(), remote.to_str().unwrap()]);
    let work = t.path("work");
    git(&t.0, &["clone", "-q", remote.to_str().unwrap(), work.to_str().unwrap()]);
    let repo = Repo::open(&work).unwrap();
    (remote, work, repo)
}

#[test]
fn push_pull_fetch_and_force() {
    if apart() {
        return;
    }
    let t = Temp::new("sync");
    let (remote, work, repo) = remote_and_clone(&t);
    // A second clone plays the other person.
    let other = t.path("other");
    git(&t.0, &["clone", "-q", remote.to_str().unwrap(), other.to_str().unwrap()]);

    let st = repo.status().unwrap();
    assert_eq!(st.upstream, Some(Upstream { name: "origin/main".into(), ahead: 0, behind: 0, gone: false }));
    assert_eq!(st.base.as_deref(), Some("main"));

    // Push a new branch: it gets an upstream.
    repo.create_branch("feature", None, true).unwrap();
    commit_file(&work, "f.txt", "f\n", "feature work", T0 + 100);
    repo.push(PushMode::Normal).unwrap();
    let st = repo.status().unwrap();
    assert_eq!(st.upstream, Some(Upstream { name: "origin/feature".into(), ahead: 0, behind: 0, gone: false }));
    assert_eq!(git(&remote, &["rev-parse", "feature"]), git(&work, &["rev-parse", "HEAD"]));

    // The other person adds to main; fetch shows we are behind, pull catches up.
    let theirs = commit_file(&other, "o.txt", "theirs\n", "their commit", T0 + 200);
    git(&other, &["push", "-q", "origin", "main"]);
    repo.checkout("main").unwrap();
    repo.fetch().unwrap();
    let st = repo.status().unwrap();
    assert_eq!(st.upstream.as_ref().map(|u| (u.ahead, u.behind)), Some((0, 1)));
    assert!(st.last_fetch.is_some());
    repo.pull().unwrap();
    assert_eq!(git(&work, &["rev-parse", "HEAD"]), theirs);

    // Both sides move: pull cannot fast-forward, push is rejected.
    commit_file(&other, "o.txt", "theirs\nagain\n", "their second", T0 + 300);
    git(&other, &["push", "-q", "origin", "main"]);
    let ours = commit_file(&work, "a.txt", "mine\n", "our change", T0 + 310);
    repo.fetch().unwrap();
    assert!(matches!(repo.pull(), Err(Error::Diverged(_))), "{:?}", repo.pull());
    assert!(matches!(repo.push(PushMode::Normal), Err(Error::Rejected(_))));

    // What a force push would drop, by its author and subject.
    let lost = repo.remote_only_commits("main").unwrap();
    assert_eq!(lost.iter().map(|c| (c.subject.as_str(), c.author_name.as_str())).collect::<Vec<_>>(), [("their second", "Test Author")]);

    // The lease fails when the remote moved since our fetch.
    commit_file(&other, "o.txt", "third\n", "their third", T0 + 400);
    git(&other, &["push", "-q", "origin", "main"]);
    assert!(matches!(repo.push(PushMode::ForceWithLease), Err(Error::Rejected(_))));
    repo.fetch().unwrap();
    repo.push(PushMode::ForceWithLease).unwrap();
    assert_eq!(git(&remote, &["rev-parse", "main"]), ours);

    // Plain force needs no fetch.
    let again = commit_file(&other, "o.txt", "x\n", "ignored", T0 + 500);
    git(&other, &["push", "-q", "--force", "origin", &format!("{again}:refs/heads/main")]);
    repo.push(PushMode::Force).unwrap();
    assert_eq!(git(&remote, &["rev-parse", "main"]), ours);

    // Pulling a branch that is not checked out moves it without a checkout.
    git(&other, &["fetch", "-q"]);
    git(&other, &["switch", "-q", "feature"]);
    let f2 = commit_file(&other, "f.txt", "f\nf2\n", "feature from other", T0 + 600);
    git(&other, &["push", "-q", "origin", "feature"]);
    repo.fetch().unwrap();
    repo.pull_branch("feature").unwrap();
    assert_eq!(git(&work, &["rev-parse", "feature"]), f2);
    assert_eq!(repo.status().unwrap().head.branch(), Some("main"));

    // Deleting the remote branch; prune then marks the upstream gone.
    repo.delete_remote_branch("origin", "feature").unwrap();
    assert!(git(&remote, &["branch", "--list", "feature"]).is_empty());
    repo.fetch().unwrap();
    let b = repo.branches(T0).unwrap();
    let feature = b.local.iter().find(|x| x.name == "feature").unwrap();
    assert!(feature.upstream.as_ref().unwrap().gone);
    assert!(repo.remote_only_commits("feature").unwrap().is_empty());
}

#[test]
fn branches_list_and_actions() {
    if apart() {
        return;
    }
    let t = Temp::new("branches");
    let (_remote, work, repo) = remote_and_clone(&t);
    // Local branches from the remote ones, then local-only work.
    repo.checkout_remote("origin", "topic").unwrap();
    repo.checkout_remote("origin", "open").unwrap();
    repo.checkout("main").unwrap();
    repo.create_branch("old-spike", Some("HEAD~3"), true).unwrap();
    commit_file(&work, "spike.txt", "s\n", "WIP spike", T0 - 200 * DAY);
    repo.create_branch("fresh", Some("main"), true).unwrap();
    commit_file(&work, "fresh.txt", "x\n", "fresh work", T0 + 60);
    repo.checkout("main").unwrap();

    let now = T0 + DAY;
    let b = repo.branches(now).unwrap();
    assert_eq!(b.base.as_deref(), Some("main"));
    let names: Vec<&str> = b.local.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["main", "fresh", "open", "topic", "old-spike"]);
    let get = |n: &str| b.local.iter().find(|x| x.name == n).unwrap();
    assert!(get("main").current && !get("main").merged);
    assert!(get("topic").merged && !get("topic").stale);
    assert!(!get("open").merged);
    assert!(get("old-spike").stale && !get("old-spike").merged);
    assert_eq!(get("fresh").subject, "fresh work");
    assert_eq!(get("fresh").time, T0 + 60);
    assert_eq!(get("open").upstream.as_ref().map(|u| u.name.as_str()), Some("origin/open"));
    assert!(get("fresh").upstream.is_none());

    assert_eq!(b.remotes.len(), 1);
    let origin = &b.remotes[0];
    assert_eq!(origin.name, "origin");
    assert!(origin.url.as_deref().unwrap().ends_with("remote.git"));
    assert_eq!(origin.location, None);
    let mut remote_names: Vec<String> = origin.branches.iter().map(|x| x.name()).collect();
    remote_names.sort();
    assert_eq!(remote_names, ["origin/main", "origin/open", "origin/topic"]);
    assert_eq!(origin.branches[0].branch, "main", "most recent first");

    // Unique commits: fresh has one commit nowhere else; topic none.
    assert_eq!(repo.unique_commits("fresh").unwrap(), nyx_git::UniqueCommits { local_only: 1, with_upstream: 1 });
    assert_eq!(repo.unique_commits("topic").unwrap(), nyx_git::UniqueCommits { local_only: 0, with_upstream: 0 });
    // open's commit is on origin/open: only lost when that goes too.
    assert_eq!(repo.unique_commits("open").unwrap(), nyx_git::UniqueCommits { local_only: 0, with_upstream: 1 });

    assert!(matches!(repo.delete_branch("fresh", false), Err(Error::Rejected(_))));
    repo.delete_branch("fresh", true).unwrap();
    repo.rename_branch("old-spike", "spike/metal").unwrap();
    assert!(matches!(repo.rename_branch("spike/metal", "bad name"), Err(Error::InvalidName(_))));
    let b = repo.branches(now).unwrap();
    let names: Vec<&str> = b.local.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["main", "open", "topic", "spike/metal"]);

    // A dirty working tree blocks a checkout that would overwrite it.
    write(&work, "a.txt", "local edit\n");
    repo.create_branch("elsewhere", Some("topic~2"), false).unwrap();
    assert!(matches!(repo.checkout("elsewhere"), Err(Error::Conflict(_))));
    assert!(matches!(repo.checkout("no-such-branch"), Err(Error::Other(_))));
}

#[test]
fn merge_conflicts_show_in_status() {
    if apart() {
        return;
    }
    let t = Temp::new("conflict");
    let (dir, repo) = repo_with_commit(&t, "r");
    git(&dir, &["switch", "-q", "-c", "other"]);
    commit_file(&dir, "a.txt", "one\nOTHER\nthree\n", "other side", T0 + 1);
    git(&dir, &["switch", "-q", "main"]);
    commit_file(&dir, "a.txt", "one\nMAIN\nthree\n", "main side", T0 + 2);
    let out = Command::new("git").current_dir(&dir).args(["merge", "-q", "other"]).output().unwrap();
    assert!(!out.status.success());

    let st = repo.status().unwrap();
    assert_eq!(st.operation, Some(Operation::Merge));
    assert!(st.has_conflicts());
    let f = st.unstaged.iter().find(|f| f.conflicted).unwrap();
    assert_eq!((f.status, f.path.clone()), (FileStatus::Unmerged, p("a.txt")));
    let d = repo.file_diff(f, Group::Unstaged, DiffLimits::default()).unwrap();
    let texts: Vec<&str> = d.files[0].hunks.iter().flat_map(|h| &h.lines).map(|l| l.text.as_str()).collect();
    assert!(texts.contains(&"<<<<<<< HEAD") && texts.contains(&"OTHER"), "{texts:?}");
    assert!(matches!(repo.commit("try"), Err(Error::Conflict(_))));
}

#[test]
fn last_fetch_in_a_linked_worktree() {
    if apart() {
        return;
    }
    let t = Temp::new("worktree");
    let (_remote, work, repo) = remote_and_clone(&t);
    let linked = t.path("linked");
    git(&work, &["worktree", "add", "-q", linked.to_str().unwrap(), "-b", "wt"]);
    let wt = Repo::open(&linked).unwrap();
    assert_eq!(wt.root(), linked);
    assert_ne!(wt.git_dir(), repo.git_dir());
    assert!(wt.status().unwrap().last_fetch.is_none());
    wt.fetch().unwrap();
    assert!(wt.status().unwrap().last_fetch.is_some());
}

#[test]
fn network_errors_and_time_limit() {
    if apart() {
        return;
    }
    let t = Temp::new("network");
    let (dir, mut repo) = repo_with_commit(&t, "r");

    // Nothing listens on port 1 of this machine.
    git(&dir, &["remote", "add", "origin", "http://127.0.0.1:1/x.git"]);
    assert!(matches!(repo.fetch(), Err(Error::Offline(_))), "{:?}", repo.fetch());

    // A remote that never answers is killed at the time limit, helpers too.
    git(&dir, &["remote", "set-url", "origin", "ext::sleep 600"]);
    git(&dir, &["config", "protocol.ext.allow", "always"]);
    repo.set_network_timeout(Duration::from_millis(300));
    let start = Instant::now();
    assert_eq!(repo.push(PushMode::Normal), Err(Error::TimedOut));
    // Far below the 600 s the helper would have held the pipes open.
    assert!(start.elapsed() < Duration::from_secs(60));
}

/// A repository with a submodule `s` whose checkout moved one commit past
/// the recorded one.
fn with_moved_submodule(t: &Temp) -> (PathBuf, Repo) {
    let (sub, _) = repo_with_commit(t, "sub");
    let (dir, repo) = repo_with_commit(t, "super");
    git(&dir, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", sub.to_str().unwrap(), "s"]);
    git(&dir, &["commit", "-q", "-m", "Add s"]);
    commit_file(&dir.join("s"), "a.txt", "changed\n", "Move s", T0 + 10);
    (dir, repo)
}

#[test]
fn a_broken_submodule_is_not_a_missing_repository() {
    if apart() {
        return;
    }
    let t = Temp::new("broken-sub");
    let (dir, repo) = with_moved_submodule(&t);
    std::fs::remove_dir_all(dir.join(".git/modules/s")).unwrap();
    // git status: "fatal: not a git repository: s/../.git/modules/s"; newer
    // gits word it "gitfile does not point to a valid repository: s/.git".
    match repo.status() {
        Err(Error::Other(m)) => assert!(m.contains("repository") && m.contains("s/"), "{m}"),
        other => panic!("the real cause, not NotARepository: {other:?}"),
    }
}

#[test]
fn submodule_diffs_ignore_the_users_format() {
    if apart() {
        return;
    }
    let t = Temp::new("sub-diff");
    let (dir, repo) = with_moved_submodule(&t);
    for format in ["short", "log", "diff"] {
        git(&dir, &["config", "diff.submodule", format]);
        let st = repo.status().unwrap();
        let s = st.unstaged.iter().find(|f| f.path == p("s")).unwrap_or_else(|| panic!("{format}: {st:?}"));
        let d = repo.file_diff(s, Group::Unstaged, DiffLimits::default()).unwrap();
        assert_eq!(d.files.len(), 1, "{format}: one entry, not the submodule's own files");
        assert_eq!(d.files[0].path(), Some(Path::new("s")), "{format}");
        let texts: Vec<&str> = d.files[0].hunks.iter().flat_map(|h| &h.lines).map(|l| l.text.as_str()).collect();
        assert_eq!(texts.len(), 2, "{format}: {texts:?}");
        assert!(texts.iter().all(|l| l.starts_with("Subproject commit ")), "{format}: {texts:?}");
    }
}

/// Makes hook `name` in the `hooks` folder run `script`.
fn hook(hooks: &Path, name: &str, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(hooks).unwrap();
    let path = hooks.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Kills the processes whose pids hooks wrote to `file`, one per line.
fn kill_left_behind(file: &Path) {
    for pid in std::fs::read_to_string(file).unwrap_or_default().lines() {
        let _ = Command::new("kill").arg(pid.trim()).status();
    }
}

#[test]
fn a_commit_that_is_refused_says_why_and_in_which_words() {
    if apart() {
        return;
    }
    let t = Temp::new("refused");
    let (dir, repo) = repo_with_commit(&t, "r");
    let refused = |message: &str| match repo.try_commit(message).unwrap() {
        Committed::Refused(CommitRefusal { why, words }) => (why, words),
        done => panic!("{done:?}"),
    };
    assert!(repo.try_commit(" \n").is_err(), "it is not even tried");
    let (why, words) = refused("Nothing");
    assert_eq!(why, NotCommitted::NothingStaged);
    assert!(words.contains("nothing to commit"), "{words}");
    write(&dir, "a.txt", "one\n");
    assert_eq!(refused("Not staged").0, NotCommitted::NothingStaged);

    // All that the hook prints is there, however long.
    repo.stage(&[Path::new("a.txt")]).unwrap();
    let hooks = dir.join(".git/hooks");
    hook(&hooks, "pre-commit", "i=0; while [ $i -lt 100 ]; do echo \"lint: line $i\"; i=$((i + 1)); done; echo 'error: 100 problems' >&2; exit 1");
    let (why, words) = refused("Hooked");
    assert_eq!(why, NotCommitted::Hook);
    assert!(words.starts_with("lint: line 0\n") && words.ends_with("lint: line 99\nerror: 100 problems"), "{words}");
    assert_eq!(repo.status().unwrap().staged.len(), 1, "it is staged still");

    std::fs::remove_file(hooks.join("pre-commit")).unwrap();
    let Committed::Done(sha) = repo.try_commit("Second\n\nWith a body").unwrap() else { panic!("not done") };
    assert_eq!(sha, git(&dir, &["rev-parse", "HEAD"]));
    assert_eq!(repo.find_commit(&sha).unwrap().subject, "Second");

    git(&dir, &["switch", "-q", "-c", "other", "HEAD~1"]);
    commit_file(&dir, "a.txt", "OTHER\n", "other side", T0 + 1);
    assert!(!Command::new("git").current_dir(&dir).args(["merge", "-q", "main"]).output().unwrap().status.success());
    assert_eq!(refused("Merge").0, NotCommitted::Conflicts);
}

#[test]
fn hooks_that_leave_a_process_behind_do_not_hold_up_the_call() {
    if apart() {
        return;
    }
    let t = Temp::new("hook-bg");
    let (remote, work, mut repo) = remote_and_clone(&t);
    // The background process inherits git's stdout and stderr and holds them
    // open for 20 s after git itself is done.
    let pids = t.path("pids");
    hook(&work.join(".git/hooks"), "post-commit", &format!("sleep 20 & echo $! >> '{}'", pids.display()));
    hook(&work.join(".git/hooks"), "pre-push", &format!("sleep 20 & echo $! >> '{}'", pids.display()));
    repo.set_network_timeout(Duration::from_secs(15));

    let start = Instant::now();
    write(&work, "n.txt", "n\n");
    repo.stage(&[Path::new("n.txt")]).unwrap();
    repo.commit("With a hook").unwrap();
    // Far below the 20 s the process holds the pipes.
    assert!(start.elapsed() < Duration::from_secs(8), "commit took {:?}", start.elapsed());

    let start = Instant::now();
    assert_eq!(repo.push(PushMode::Normal), Ok(()), "done when git is done, not timed out");
    assert!(start.elapsed() < Duration::from_secs(8), "push took {:?}", start.elapsed());
    assert_eq!(git(&remote, &["rev-parse", "main"]), git(&work, &["rev-parse", "HEAD"]));
    kill_left_behind(&pids);
}

#[test]
fn push_refusals_other_than_missing_commits() {
    if apart() {
        return;
    }
    let t = Temp::new("refused");
    let (remote, work, repo) = remote_and_clone(&t);
    commit_file(&work, "n.txt", "n\n", "New", T0 + 10);

    // A pre-push hook that fails: its message, and no force push offered.
    hook(&work.join(".git/hooks"), "pre-push", "echo 'lint failed: 3 problems' >&2; exit 1");
    match repo.push(PushMode::Normal) {
        Err(Error::Refused(m)) => assert!(m.contains("lint failed: 3 problems"), "{m}"),
        other => panic!("{other:?}"),
    }
    std::fs::remove_file(work.join(".git/hooks/pre-push")).unwrap();

    // The remote's pre-receive hook (a protected branch) declines it.
    hook(&remote.join("hooks"), "pre-receive", "echo 'GH006: Protected branch update failed for refs/heads/main.' >&2; exit 1");
    match repo.push(PushMode::Normal) {
        Err(Error::Refused(m)) => assert!(m.contains("GH006"), "{m}"),
        other => panic!("{other:?}"),
    }
    // A force push is refused the same way, not as a lease or a race.
    assert!(matches!(repo.push(PushMode::Force), Err(Error::Refused(_))));
}

#[test]
fn push_targets_and_local_upstreams() {
    if apart() {
        return;
    }
    let t = Temp::new("push-target");
    let (remote, work, repo) = remote_and_clone(&t);
    let other = t.path("other");
    git(&t.0, &["clone", "-q", remote.to_str().unwrap(), other.to_str().unwrap()]);
    let main_before = git(&work, &["rev-parse", "main"]);

    // A branch that tracks local main.
    git(&work, &["branch", "-q", "--track", "feat", "main"]);
    git(&work, &["switch", "-q", "feat"]);
    let feat = commit_file(&work, "feat.txt", "f\n", "Feat", T0 + 10);
    let b = repo.branches(T0).unwrap();
    let row = b.local.iter().find(|x| x.name == "feat").unwrap();
    assert_eq!(row.upstream.as_ref().map(|u| (u.name.as_str(), u.ahead)), Some(("main", 1)));
    assert_eq!((row.upstream_remote.as_deref(), row.upstream_branch.as_deref()), (None, None));
    let main_row = b.local.iter().find(|x| x.name == "main").unwrap();
    assert_eq!((main_row.upstream_remote.as_deref(), main_row.upstream_branch.as_deref()), (Some("origin"), Some("main")));

    let PushTarget { remote: to, branch: name, tracking, sets_upstream, .. } = repo.push_target("feat").unwrap();
    assert_eq!((to.as_str(), name.as_str(), tracking, sets_upstream), ("origin", "feat", None, false));
    for mode in [PushMode::Normal, PushMode::Force] {
        repo.push(mode).unwrap();
        assert_eq!(git(&work, &["rev-parse", "main"]), main_before, "{mode:?}: local main is never moved");
        assert_eq!(git(&remote, &["rev-parse", "refs/heads/feat"]), feat, "{mode:?}: pushed under its own name");
        assert_eq!(git(&remote, &["rev-parse", "refs/heads/main"]), main_before, "{mode:?}");
        assert_eq!(git(&work, &["rev-parse", "--abbrev-ref", "feat@{upstream}"]), "main", "{mode:?}: its upstream is kept");
    }

    // No upstream, but the remote has a branch of that name with someone
    // else's commit: a force push would remove it, and the lease expects it.
    git(&other, &["switch", "-q", "-c", "fix"]);
    let theirs = commit_file(&other, "o.txt", "o\n", "Their fix", T0 + 20);
    git(&other, &["push", "-q", "origin", "fix"]);
    repo.fetch().unwrap();
    repo.create_branch("fix", Some("main"), true).unwrap();
    commit_file(&work, "m.txt", "m\n", "My fix", T0 + 30);
    let target = repo.push_target("fix").unwrap();
    assert_eq!((target.remote.as_str(), target.branch.as_str(), target.tracking.as_deref(), target.sets_upstream), ("origin", "fix", Some("refs/remotes/origin/fix"), true));
    let lost = repo.remote_only_commits("fix").unwrap();
    assert_eq!(lost.iter().map(|c| c.sha.as_str()).collect::<Vec<_>>(), [theirs.as_str()]);
    assert!(matches!(repo.push(PushMode::Normal), Err(Error::Rejected(_))));

    // The remote moves again after our fetch: the lease refuses.
    commit_file(&other, "o.txt", "o2\n", "Their second", T0 + 40);
    git(&other, &["push", "-q", "origin", "fix"]);
    assert!(matches!(repo.push(PushMode::ForceWithLease), Err(Error::Rejected(_))));
    repo.fetch().unwrap();
    assert_eq!(repo.remote_only_commits("fix").unwrap().len(), 2);
    repo.push(PushMode::ForceWithLease).unwrap();
    assert_eq!(git(&remote, &["rev-parse", "refs/heads/fix"]), git(&work, &["rev-parse", "fix"]));
    assert_eq!(git(&work, &["rev-parse", "--abbrev-ref", "fix@{upstream}"]), "origin/fix", "it became the upstream");

    // Never fetched: the lease expects no branch there, and there is one.
    git(&other, &["switch", "-q", "-c", "unseen"]);
    commit_file(&other, "u.txt", "u\n", "Unseen", T0 + 50);
    git(&other, &["push", "-q", "origin", "unseen"]);
    repo.create_branch("unseen", Some("main"), false).unwrap();
    assert_eq!(repo.push_target("unseen").unwrap().tracking, None);
    assert!(repo.remote_only_commits("unseen").unwrap().is_empty());
    assert!(matches!(repo.push_branch("unseen", PushMode::ForceWithLease), Err(Error::Rejected(_))));
}

/// What `diff` says of each file: its status letter, path and line counts.
fn summary(diff: &nyx_git::Diff) -> Vec<(char, String, u32, u32)> {
    diff.files.iter().map(|f| (f.status.letter(), f.path().unwrap().display().to_string(), f.added, f.removed)).collect()
}

#[test]
fn a_branch_is_compared_with_where_it_left_its_base() {
    if apart() {
        return;
    }
    let t = Temp::new("compare-branch");
    let (work, repo) = repo_with_commit(&t, "work");
    let left = git(&work, &["rev-parse", "HEAD"]);
    git(&work, &["switch", "-q", "-c", "feat"]);
    git(&work, &["mv", "a.txt", "b.txt"]);
    let head = commit_file(&work, "src/new.txt", "x\ny\n", "Feat", T0 + 10);
    git(&work, &["switch", "-q", "main"]);
    let main = commit_file(&work, "main.txt", "m\n", "Main goes on", T0 + 20);
    git(&work, &["switch", "-q", "feat"]);

    assert_eq!((repo.head_branch().unwrap().as_deref(), repo.head_commit().unwrap()), (Some("feat"), Some(head.clone())));
    let names = ["feat", "HEAD", "refs/heads/main", "main~1", &left].map(|rev| repo.ref_name(rev).unwrap());
    assert_eq!(names.each_ref().map(Option::as_deref), [Some("refs/heads/feat"), Some("refs/heads/feat"), Some("refs/heads/main"), None, None]);
    assert!(repo.ref_name("nowhere").unwrap().is_none() && repo.ref_name("--all").is_err());
    let base = repo.merge_base("main", "HEAD").unwrap();
    assert_eq!(base.as_ref(), Some(&left));
    let diff = repo.range_diff(&left, &head, DiffLimits::default()).unwrap();
    // The rename is one, and what main did since is not in it.
    assert_eq!(summary(&diff), [('R', "b.txt".into(), 0, 0), ('A', "src/new.txt".into(), 2, 0)]);
    assert!(!diff.truncated);

    let at = |rev: &str, path: &str| repo.file_at(rev, &p(path), 100).unwrap().map(|b| String::from_utf8(b).unwrap());
    assert_eq!(at(&head, "src/new.txt").as_deref(), Some("x\ny\n"));
    assert_eq!(at(&left, "a.txt").as_deref(), Some("one\ntwo\nthree\n"));
    assert_eq!((at(&left, "src/new.txt"), at(&head, "a.txt")), (None, None));
    assert_eq!(at(&head, "src"), None, "a folder is no file");
    assert_eq!(at(&head, "src/*"), None, "a path is no pattern");
    assert!(repo.file_at(&head, &p("b.txt"), 5).unwrap_err().to_string().contains("b.txt has more than"));

    // Histories with nothing in common, and what is not a revision.
    git(&work, &["switch", "-q", "--orphan", "other"]);
    commit_file(&work, "o.txt", "o\n", "Other", T0 + 30);
    assert_eq!(repo.merge_base(&main, "other").unwrap(), None);
    assert!(repo.merge_base("nowhere", "other").is_err());
    assert!(matches!(repo.range_diff("--output=x", &head, DiffLimits::default()), Err(Error::InvalidName(_))));
}

#[test]
fn the_working_tree_is_compared_with_head_as_a_whole() {
    if apart() {
        return;
    }
    let t = Temp::new("compare-working");
    let (work, repo) = repo_with_commit(&t, "work");
    commit_file(&work, "gone.txt", "g\n", "Second", T0 + 10);
    write(&work, ".gitignore", "ignored\n");
    git(&work, &["add", ".gitignore"]);
    // Staged, then changed again: one diff of both.
    write(&work, "a.txt", "one\n2\nthree\n");
    git(&work, &["add", "a.txt"]);
    write(&work, "a.txt", "one\n2\nthree\nfour\n");
    std::fs::remove_file(work.join("gone.txt")).unwrap();
    write(&work, "ignored", "no\n");
    write(&work, "new dir/n.txt", "n1\nn2\n");
    let diff = repo.working_diff(DiffLimits::default()).unwrap();
    assert_eq!(summary(&diff), [('A', ".gitignore".into(), 1, 0), ('M', "a.txt".into(), 2, 1), ('D', "gone.txt".into(), 0, 1), ('A', "new dir/n.txt".into(), 2, 0)]);
    // The limit counts over the untracked files too.
    let cut = repo.working_diff(DiffLimits { max_lines: 8, ..DiffLimits::default() }).unwrap();
    assert!(cut.truncated);

    let read = |path: &str| repo.working_file(&p(path), 100).unwrap();
    assert_eq!(read("new dir/n.txt").as_deref(), Some(&b"n1\nn2\n"[..]));
    assert_eq!((read("gone.txt"), read("new dir")), (None, None));
    std::fs::write(t.path("outside"), "secret").unwrap();
    std::os::unix::fs::symlink(t.path("outside"), work.join("link")).unwrap();
    assert_eq!((read("link"), read("../outside"), read(t.path("outside").to_str().unwrap())), (None, None, None));
    assert!(repo.working_file(&p("new dir/n.txt"), 3).is_err());

    // Before the first commit everything is added.
    let empty = t.path("empty");
    std::fs::create_dir_all(&empty).unwrap();
    git(&empty, &["init", "-q"]);
    let repo = Repo::open(&empty).unwrap();
    assert_eq!(repo.head_commit().unwrap(), None);
    write(&empty, "s.txt", "s\n");
    git(&empty, &["add", "s.txt"]);
    write(&empty, "u.txt", "u\n");
    assert_eq!(summary(&repo.working_diff(DiffLimits::default()).unwrap()), [('A', "s.txt".into(), 1, 0), ('A', "u.txt".into(), 1, 0)]);
}

#[test]
fn what_is_staged_is_compared_with_head_and_read_from_the_index() {
    if apart() {
        return;
    }
    let t = Temp::new("compare-staged");
    let (work, repo) = repo_with_commit(&t, "work");
    git(&work, &["mv", "a.txt", "b.txt"]);
    write(&work, "b.txt", "one\n2\nthree\n");
    write(&work, "[n].txt", "staged\n");
    git(&work, &["add", "--all"]);
    // Changed again, and a file git does not track: neither is in it.
    write(&work, "b.txt", "one\n2\n3\n");
    write(&work, "[n].txt", "later\n");
    write(&work, "n.txt", "other\n");
    let before = std::fs::read(work.join(".git/index")).unwrap();
    let diff = repo.staged_diff(DiffLimits::default()).unwrap();
    assert_eq!(summary(&diff), [('A', "[n].txt".into(), 1, 0), ('R', "b.txt".into(), 1, 1)]);
    let read = |path: &str| repo.staged_file(&p(path), 100).unwrap().map(|b| String::from_utf8(b).unwrap());
    assert_eq!((read("b.txt").as_deref(), read("[n].txt").as_deref()), (Some("one\n2\nthree\n"), Some("staged\n")));
    assert_eq!((read("a.txt"), read("n.txt"), read("*.txt"), read(".")), (None, None, None, None), "a path is no pattern");
    assert!(repo.staged_file(&p("b.txt"), 5).unwrap_err().to_string().contains("b.txt has more than"));
    assert_eq!(std::fs::read(work.join(".git/index")).unwrap(), before, "the index is only read");

    let first = git(&work, &["rev-parse", "HEAD"]);
    assert_eq!(repo.parent(&first).unwrap(), None);
    let second = commit_file(&work, "c.txt", "c\n", "Second", T0 + 10);
    assert_eq!(repo.parent(&second).unwrap(), Some(first));

    // Before the first commit everything staged is added.
    let empty = t.path("empty");
    std::fs::create_dir_all(&empty).unwrap();
    git(&empty, &["init", "-q"]);
    write(&empty, "s.txt", "s\n");
    git(&empty, &["add", "s.txt"]);
    write(&empty, "u.txt", "u\n");
    assert_eq!(summary(&Repo::open(&empty).unwrap().staged_diff(DiffLimits::default()).unwrap()), [('A', "s.txt".into(), 1, 0)]);
}
