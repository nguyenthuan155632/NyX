//! What the crate makes of a git that prints too much, breaks off, does not
//! end or leaves something behind. A stand-in comes first in `PATH`: for a
//! command that the repository has a script for, it runs that, else git. Each
//! test has a program of its own for that (see `apart`).

mod apart;

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use apart::is_apart;
use nyx_git::{Commit, Error, FileChange, LogQuery, LogScope, Repo, Status};

/// Longer than anything here takes; a test that waits for it has failed.
const LONG: Duration = Duration::from_secs(30);

const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// Every test begins with `if apart() { return; }`.
fn apart() -> bool {
    apart::apart(|| {
        let path = std::env::var_os("PATH").unwrap();
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        let real = dirs.iter().map(|d| d.join("git")).find(|p| p.is_file()).expect("git is installed");
        // Kept: the program cannot tell which of its tests is the last.
        let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nyx-git-limits");
        std::fs::create_dir_all(&bin).unwrap();
        // Scripts end with `exit`, or git goes on as if there was none.
        let script = format!("#!/bin/sh\nfor a; do if [ -f \".git/fake/$a\" ]; then . \".git/fake/$a\"; fi; done\nexec '{}' \"$@\"\n", real.display());
        // In one step, as another test may use it now.
        let new = bin.join(format!("git-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::write(&new, script).unwrap();
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::rename(&new, bin.join("git")).unwrap();
        dirs.insert(0, bin);
        let mut vars: Vec<(&str, OsString)> = vec![
            ("PATH", std::env::join_paths(dirs).unwrap()),
            ("GIT_CONFIG_GLOBAL", "/dev/null".into()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
        ];
        for (name, email, date) in [("GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL", "GIT_AUTHOR_DATE"), ("GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL", "GIT_COMMITTER_DATE")] {
            vars.extend([(name, "Test Author".into()), (email, "test@example.com".into()), (date, "@1700000000 +0000".into())]);
        }
        vars
    })
}

/// A repository in a temporary folder, with one commit on `main`.
struct Fixture {
    dir: PathBuf,
    repo: Repo,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        assert!(is_apart(), "the test does not begin with `if apart() {{ return; }}`");
        let dir = std::env::temp_dir().join(format!("nyx-git-limits-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&dir, &["add", "a.txt"]);
        git(&dir, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "First"]);
        std::fs::create_dir(dir.join(".git/fake")).unwrap();
        let mut repo = Repo::open(&dir).unwrap();
        repo.set_read_timeout(LONG * 2);
        Fixture { dir, repo }
    }

    /// Has the shell run `script` instead of `git … command …`.
    fn fake(&self, command: &str, script: &str) {
        std::fs::write(self.dir.join(".git/fake").join(command), script).unwrap();
    }

    /// The file a script writes a process id to, as `$PWD/.git/<name>`.
    fn pid(&self, name: &str) -> PathBuf {
        self.dir.join(".git").join(name)
    }

    /// What `call` returns, which is not to take long.
    fn soon<T: Send + 'static>(&self, call: impl FnOnce(&Repo) -> T + Send + 'static) -> T {
        let (tx, rx) = mpsc::channel();
        let repo = self.repo.clone();
        std::thread::spawn(move || {
            let _ = tx.send(call(&repo));
        });
        rx.recv_timeout(LONG).expect("the call did not end")
    }

    fn log(&self, query: LogQuery) -> Result<Vec<Commit>, Error> {
        self.soon(move |repo| repo.log(&query))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git").current_dir(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
}

/// A shell command that prints a record of the log up to its body.
fn head() -> String {
    format!("printf '{SHA}\\0aaaaaaa\\0\\0you\\0you@x\\0001690000000\\0Subject\\0'")
}

/// Bytes of the seven fields that `head` prints, without their ends.
const HEAD: usize = 40 + 7 + 3 + 5 + 10 + 7;

/// A shell command that prints `n` times the letter x.
fn letters(n: usize) -> String {
    format!("head -c {n} /dev/zero | tr '\\0' x")
}

/// Waits until the process whose id is in `file` is gone, also as a zombie;
/// false when it stays.
fn gone(file: &Path) -> bool {
    let end = Instant::now() + LONG;
    while Instant::now() < end {
        let pid = std::fs::read_to_string(file).unwrap_or_default();
        if !pid.trim().is_empty() && !Command::new("kill").args(["-0", pid.trim()]).output().unwrap().status.success() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

/// Starts a process in a group of its own, which is not killed with git. It
/// has git's output and errors open, and ends when nobody reads them.
const LEAVE_BEHIND: &str = "set -m; (trap '' PIPE; while sleep 0.1; do echo x >&2 || exit; done) & echo $! > .git/left; set +m";

fn message(e: Error) -> String {
    match e {
        Error::Other(m) => m,
        e => panic!("{e:?}"),
    }
}

#[test]
fn a_short_page_of_the_log_is_not_an_error() {
    if apart() {
        return;
    }
    let f = Fixture::new("short");
    assert_eq!(f.log(LogQuery::default()).unwrap().len(), 1);
    f.fake("log", &format!("{0}; printf 'Body\\0\\n'; {0}; printf '\\0\\n'; exit 0", head()));
    let commits = f.log(LogQuery::default()).unwrap();
    assert_eq!(commits.iter().map(|c| c.body.as_str()).collect::<Vec<_>>(), ["Body", ""]);
    f.fake("log", "exit 0");
    assert_eq!(f.log(LogQuery::default()), Ok(Vec::new()));
}

#[test]
fn a_log_that_breaks_off_is_an_error() {
    if apart() {
        return;
    }
    let f = Fixture::new("broken");
    let whole = format!("{}; printf '\\0\\n'", head());
    // In a field, between two fields, and just before a body's end. Git
    // says each time that all went well.
    for part in ["printf aaaa", "printf 'aaaa\\0bbb\\0'", &format!("{}; printf Body", head())] {
        f.fake("log", &format!("{whole}; {part}; exit 0"));
        assert!(message(f.log(LogQuery::default()).unwrap_err()).contains("broke off"), "{part}");
    }
    // Git's own words come first when it has any.
    f.fake("log", &format!("{whole}; printf aaaa; echo 'fatal: bad object aaaa' >&2; exit 128"));
    assert_eq!(message(f.log(LogQuery::default()).unwrap_err()), "bad object aaaa");
    // Also when it stops between two commits, killed by somebody.
    f.fake("log", &format!("{whole}; kill -9 $$"));
    assert!(f.log(LogQuery::default()).is_err());
}

#[test]
fn a_commit_of_16_mb_is_read_and_a_larger_one_is_an_error() {
    if apart() {
        return;
    }
    let f = Fixture::new("record");
    let body = (16 << 20) - HEAD;
    f.fake("log", &format!("{}; {}; printf '\\0\\n'; exit 0", head(), letters(body)));
    let commits = f.log(LogQuery::default()).unwrap();
    assert_eq!((commits.len(), commits[0].body.len()), (1, body));
    f.fake("log", &format!("{}; {}; printf '\\0\\n'; exit 0", head(), letters(body + 1)));
    assert!(message(f.log(LogQuery::default()).unwrap_err()).contains("16 MB"));
    // Also when it never ends, and no commit is wanted of it.
    f.fake("log", &format!("echo $$ > .git/pid; {}; exec tr '\\0' x < /dev/zero", head()));
    let filter = Some("nothing has this".into());
    assert!(message(f.log(LogQuery { filter, ..LogQuery::default() }).unwrap_err()).contains("16 MB"));
    assert!(gone(&f.pid("pid")));
}

#[test]
fn a_page_of_too_many_bytes_is_an_error() {
    if apart() {
        return;
    }
    let f = Fixture::new("page");
    // Nine commits of 15 MB, where a page may have 128.
    let one = format!("{}; {}; printf '\\0\\n'", head(), letters(15 << 20));
    f.fake("log", &format!("for i in 1 2 3 4 5 6 7 8 9; do {one}; done; exit 0"));
    assert!(message(f.log(LogQuery::default()).unwrap_err()).contains("128 MB"));
    // As many as fit are read, and what a filter leaves out does not count.
    assert_eq!(f.log(LogQuery { limit: 8, after: Some("b".into()), ..LogQuery::default() }), Ok(Vec::new()));
}

#[test]
fn many_warnings_do_not_stop_the_log() {
    if apart() {
        return;
    }
    let f = Fixture::new("warnings");
    f.fake("log", &format!("{} >&2; {}; {} >&2; printf 'Body\\0\\n'; exit 0", letters(3 << 20), head(), letters(3 << 20)));
    assert_eq!(f.log(LogQuery::default()).unwrap()[0].body, "Body");
    // The first of them say what went wrong.
    f.fake("log", &format!("echo 'fatal: bad object aaaa' >&2; {} >&2; exit 128", letters(3 << 20)));
    assert!(message(f.log(LogQuery::default()).unwrap_err()).starts_with("bad object aaaa"));
}

#[test]
fn a_full_page_stops_a_log_without_end() {
    if apart() {
        return;
    }
    let f = Fixture::new("endless");
    f.fake("log", &format!("echo $$ > .git/pid; while :; do {}; printf 'Body\\0\\n'; done", head()));
    let query = LogQuery { filter: Some("body".into()), limit: 3, skip: 2, ..LogQuery::default() };
    assert_eq!(f.log(query).unwrap().len(), 3);
    assert!(gone(&f.pid("pid")));
}

#[test]
fn a_silent_log_is_given_up() {
    if apart() {
        return;
    }
    let mut f = Fixture::new("silent");
    f.repo.set_read_timeout(Duration::from_millis(1000));
    // Before its first byte, within a commit, and after the last one.
    for script in ["", &head(), &format!("{}; printf '\\0\\n'", head()), "exec >&-"] {
        let _ = std::fs::remove_file(f.pid("pid"));
        f.fake("log", &format!("echo $$ > .git/pid; {script}\nsleep 60"));
        assert!(message(f.log(LogQuery::default()).unwrap_err()).contains("took too long"), "{script}");
        assert!(gone(&f.pid("pid")), "{script}");
    }
}

#[test]
fn a_log_that_never_ends_is_given_up_too() {
    if apart() {
        return;
    }
    let mut f = Fixture::new("trickle");
    f.repo.set_read_timeout(Duration::from_millis(1000));
    f.fake("log", &format!("while :; do {}; printf '\\0\\n'; done", head()));
    let filter = Some("nothing has this".into());
    assert!(message(f.log(LogQuery { filter, ..LogQuery::default() }).unwrap_err()).contains("took too long"));
}

#[test]
fn a_process_left_behind_does_not_hold_up_the_log() {
    if apart() {
        return;
    }
    let f = Fixture::new("left");
    // Git ends, and has said all.
    f.fake("log", &format!("{LEAVE_BEHIND}; {}; printf '\\0\\n'; exit 0", head()));
    let t = Instant::now();
    assert_eq!(f.log(LogQuery::default()).unwrap().len(), 1);
    assert!(gone(&f.pid("left")), "somebody still reads");
    // Git is stopped, as the page is full.
    let _ = std::fs::remove_file(f.pid("left"));
    f.fake("log", &format!("{LEAVE_BEHIND}; {}; printf '\\0\\n'; sleep 60", head()));
    assert_eq!(f.log(LogQuery { limit: 1, ..LogQuery::default() }).unwrap().len(), 1);
    assert!(gone(&f.pid("left")), "somebody still reads");
    assert!(t.elapsed() < LONG / 2, "{:?}", t.elapsed());
}

/// The refs are read before the log, and tell whether there is a commit.
#[test]
fn refs_that_cannot_be_read_are_not_an_empty_log() {
    if apart() {
        return;
    }
    let mut f = Fixture::new("refs");
    f.fake("for-each-ref", &format!("{}; exit 0", letters((64 << 20) + 1)));
    assert!(message(f.log(LogQuery::default()).unwrap_err()).contains("64 MB"));
    std::fs::remove_file(f.dir.join(".git/fake/for-each-ref")).unwrap();
    f.repo.set_read_timeout(Duration::from_millis(1000));
    for command in ["rev-parse", "symbolic-ref", "for-each-ref"] {
        f.fake(command, "sleep 60");
        assert!(message(f.log(LogQuery::default()).unwrap_err()).contains("took too long"), "{command}");
        f.fake(command, "kill -9 $$");
        assert!(f.log(LogQuery::default()).is_err(), "{command}");
        std::fs::remove_file(f.dir.join(".git/fake").join(command)).unwrap();
    }
    assert_eq!(f.log(LogQuery { scope: LogScope::All, ..LogQuery::default() }).unwrap().len(), 1);
}

/// With exit status 1 git says that there is no commit, with others that it
/// cannot tell.
#[test]
fn a_fatal_error_is_not_an_empty_log() {
    if apart() {
        return;
    }
    let f = Fixture::new("fatal");
    for command in ["rev-parse", "symbolic-ref"] {
        for code in [2, 128] {
            f.fake(command, &format!("echo 'fatal: bad config line 8' >&2; exit {code}"));
            for scope in [LogScope::Head, LogScope::All] {
                let log = f.log(LogQuery { scope, ..LogQuery::default() });
                assert_eq!(message(log.unwrap_err()), "bad config line 8", "{command} {code}");
            }
        }
        std::fs::remove_file(f.dir.join(".git/fake").join(command)).unwrap();
    }
    assert_eq!(f.log(LogQuery::default()).unwrap().len(), 1);
    // A HEAD that is on no branch has none to name.
    git(&f.dir, &["checkout", "-q", "--detach"]);
    assert_eq!(f.log(LogQuery::default()).unwrap().len(), 1);
}

/// To `rev-parse` the branch of a damaged repository is as one without a
/// commit.
#[test]
fn a_damaged_branch_is_not_an_empty_log() {
    if apart() {
        return;
    }
    let f = Fixture::new("damaged");
    for text in ["", "garbage\n"] {
        std::fs::write(f.dir.join(".git/refs/heads/main"), text).unwrap();
        assert!(f.log(LogQuery::default()).is_err(), "{text:?}");
    }
}

#[test]
fn refs_that_break_off_are_an_error() {
    if apart() {
        return;
    }
    let f = Fixture::new("halfrefs");
    let whole = format!("printf '{SHA}\\0\\0refs/heads/main\\0\\0\\n'");
    f.fake("for-each-ref", &format!("{whole}; exit 0"));
    assert_eq!(f.log(LogQuery::default()).unwrap().len(), 1);
    for part in ["aaaa", "aaaa\\0", "aaaa\\0\\0refs/heads/ne", "aaaa\\0\\0refs/heads/new\\0"] {
        f.fake("for-each-ref", &format!("{whole}; printf '{part}'; exit 0"));
        assert!(message(f.log(LogQuery::default()).unwrap_err()).contains("broke off"), "{part}");
    }
}

#[test]
fn a_repository_without_a_commit_has_an_empty_log() {
    if apart() {
        return;
    }
    let f = Fixture::new("unborn");
    git(&f.dir, &["checkout", "-q", "--orphan", "new"]);
    assert_eq!(f.log(LogQuery::default()), Ok(Vec::new()));
}

/// What the panel cannot do without: a list that lacks its end would show a
/// file as not changed.
const PORCELAIN: &str = "printf '# branch.oid (initial)\\0# branch.head main\\0? new.txt\\0'";

impl Fixture {
    /// As [`fake`](Fixture::fake), for one of the two counts of a status.
    fn fake_counts(&self, staged: bool, script: &str) {
        let test = if staged { "=" } else { "!=" };
        self.fake("diff", &format!("case \" $* \" in *' --cached '*) c=1;; *) c=0;; esac\nif [ $c {test} 1 ]; then {script}; fi"));
    }

    fn status(&self) -> Result<Status, Error> {
        self.soon(Repo::status)
    }
}

#[test]
fn a_whole_status_is_read() {
    if apart() {
        return;
    }
    let f = Fixture::new("status");
    std::fs::write(f.dir.join("a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(f.dir.join("b.txt"), "b\n").unwrap();
    git(&f.dir, &["add", "b.txt"]);
    let st = f.status().unwrap();
    let lines = |files: &[FileChange]| files.iter().map(|f| (f.display_path(), f.lines.map(|l| (l.added, l.removed)))).collect::<Vec<_>>();
    assert_eq!(lines(&st.staged), [("b.txt".into(), Some((1, 0)))]);
    assert_eq!(lines(&st.unstaged), [("a.txt".into(), Some((1, 0)))]);
    assert_eq!(st.base.as_deref(), Some("main"));
}

#[test]
fn a_status_or_a_count_of_too_many_bytes_is_an_error() {
    if apart() {
        return;
    }
    let f = Fixture::new("long");
    let long = |start: &str, n: usize| format!("{start}; {}; printf '\\0'; exit 0", letters(n));
    // One untracked file with a very long name.
    f.fake("status", &long(&PORCELAIN.replace("new.txt\\0", ""), 128 << 20));
    assert!(message(f.status().unwrap_err()).contains("128 MB"));
    f.fake("status", &format!("{PORCELAIN}; exit 0"));
    assert_eq!(f.status().unwrap().untracked.len(), 1);
    for staged in [true, false] {
        f.fake_counts(staged, &long("printf '1\\t1\\t'", 128 << 20));
        assert!(message(f.status().unwrap_err()).contains("128 MB"), "{staged}");
    }
}

#[test]
fn a_status_that_stalls_or_dies_is_an_error() {
    if apart() {
        return;
    }
    let mut f = Fixture::new("stalls");
    f.repo.set_read_timeout(Duration::from_millis(1000));
    let stall = "echo $$ > .git/pid; sleep 60; exit 0";
    // What it said before does not count.
    f.fake("status", &format!("{PORCELAIN}; {stall}"));
    assert!(message(f.status().unwrap_err()).contains("took too long"));
    assert!(gone(&f.pid("pid")));
    f.fake("status", &format!("{PORCELAIN}; kill -9 $$"));
    assert!(f.status().is_err());
    f.fake("status", &format!("{PORCELAIN}; exit 0"));
    for staged in [true, false] {
        std::fs::remove_file(f.pid("pid")).unwrap();
        f.fake_counts(staged, stall);
        assert!(message(f.status().unwrap_err()).contains("took too long"), "{staged}");
        assert!(gone(&f.pid("pid")));
    }
}

/// Git says each time that all went well.
#[test]
fn a_status_that_breaks_off_is_an_error() {
    if apart() {
        return;
    }
    let f = Fixture::new("cut");
    let sha = "a".repeat(40);
    let ordinary = |n: usize| format!("N... 100644 100644 100644 {sha} {sha} {}", "R100 ".repeat(n));
    let parts = [
        // In a name, in the fields before it, and before the old name.
        "? half of a na".to_string(),
        "1 .M N... 100644 1006".into(),
        format!("1 .M {}a.t", ordinary(0)),
        format!("2 R. {}new.txt", ordinary(1)),
        format!("2 R. {}new.txt\\0", ordinary(1)),
        format!("2 R. {}new.txt\\0a.t", ordinary(1)),
        // Whole to look at, but without what is to be there.
        "? \\0".into(),
        "1 .M N... 100644\\0".into(),
        format!("2 R. {}new.txt\\0\\0", ordinary(1)),
        "u UU N... 100644\\0".into(),
    ];
    for part in parts {
        f.fake("status", &format!("{PORCELAIN}; printf '{part}'; exit 0"));
        assert!(message(f.status().unwrap_err()).contains("broke off"), "{part}");
    }
    // Not even where HEAD is.
    for part in ["", "# branch.oid (initial)\\0"] {
        f.fake("status", &format!("printf '{part}'; exit 0"));
        assert!(message(f.status().unwrap_err()).contains("broke off"), "{part}");
    }
    f.fake("status", &format!("{PORCELAIN}; exit 0"));
    for staged in [true, false] {
        for part in ["1", "1\\t1\\ta.tx", "1\\t1\\t\\0", "1\\t1\\t\\0a.txt\\0", "1\\t1\\t\\0a.txt\\0b.tx", "1\\t1\\0"] {
            f.fake_counts(staged, &format!("printf '1\\t1\\tnew.txt\\000{part}'; exit 0"));
            assert!(message(f.status().unwrap_err()).contains("broke off"), "{staged} {part}");
        }
        f.fake_counts(staged, "printf '1\\t1\\tnew.txt\\0-\\t-\\t\\0a.txt\\0b.txt\\0'; exit 0");
        assert_eq!(f.status().unwrap().untracked.len(), 1);
    }
}

#[test]
fn the_files_of_a_commit_that_break_off_are_an_error() {
    if apart() {
        return;
    }
    let f = Fixture::new("halfshow");
    let raw = ":100644 100644 aaaaaaa bbbbbbb M\\0a.txt\\000";
    f.fake("show", &format!("printf '{raw}1\\t1\\ta.txt\\0'; exit 0"));
    assert_eq!(f.soon(|repo| repo.commit_files(SHA)).unwrap().len(), 1);
    for part in [":100644 1006", ":100644 100644 aaaaaaa bbbbbbb M\\0", ":100644 100644 aaaaaaa bbbbbbb R100\\0a.txt\\0", "1\\t1\\ta.tx", "1\\t1\\0"] {
        f.fake("show", &format!("printf '{raw}{part}'; exit 0"));
        assert!(message(f.soon(|repo| repo.commit_files(SHA)).unwrap_err()).contains("broke off"), "{part}");
    }
}

/// The base branch is a hint in the status, and what counts as merged in the
/// list of branches.
#[test]
fn a_base_branch_that_cannot_be_read_is_left_out_of_the_status_only() {
    if apart() {
        return;
    }
    let mut f = Fixture::new("base");
    git(&f.dir, &["update-ref", "refs/remotes/origin/next", "HEAD"]);
    git(&f.dir, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/next"]);
    assert_eq!(f.status().unwrap().base.as_deref(), Some("next"));
    f.repo.set_read_timeout(Duration::from_millis(1000));
    for script in ["sleep 60", "kill -9 $$", &format!("{}; exit 0", letters(2 << 20))] {
        f.fake("symbolic-ref", script);
        assert_eq!(f.status().unwrap().base, None, "{script}");
        assert!(f.soon(|repo| repo.branches(0)).is_err(), "{script}");
    }
    // There is none, or it is damaged: the usual names are looked for.
    for code in [1, 128] {
        f.fake("symbolic-ref", &format!("exit {code}"));
        assert_eq!(f.status().unwrap().base.as_deref(), Some("main"), "{code}");
        assert_eq!(f.soon(|repo| repo.branches(0)).unwrap().base.as_deref(), Some("main"), "{code}");
    }
    f.fake("for-each-ref", "sleep 60");
    assert_eq!(f.status().unwrap().base, None);
}

#[test]
fn a_repository_has_a_remote_or_none() {
    if apart() {
        return;
    }
    let mut f = Fixture::new("remote");
    assert!(!f.soon(Repo::has_remote));
    git(&f.dir, &["remote", "add", "origin", "/nonexistent/origin"]);
    assert!(f.soon(Repo::has_remote));
    f.repo.set_read_timeout(Duration::from_millis(1000));
    f.fake("remote", "sleep 60");
    assert!(!f.soon(Repo::has_remote));
}
