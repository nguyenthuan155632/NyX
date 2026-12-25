//! What the crate makes of a git that prints too much, breaks off, does not
//! end or leaves something behind. A stand-in comes first in `PATH`: for a
//! command that the repository has a script for, it runs that, else git. This
//! is a program of its own because `PATH` is one for all tests of a program.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use nyx_git::{Commit, Error, LogQuery, LogScope, Repo};

/// Longer than anything here takes; a test that waits for it has failed.
const LONG: Duration = Duration::from_secs(30);

const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn setup() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let path = std::env::var("PATH").unwrap();
        let real = std::env::split_paths(&path).map(|d| d.join("git")).find(|p| p.is_file()).expect("git is installed");
        // Kept: the program cannot tell which of its tests is the last.
        let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nyx-git-limits");
        std::fs::create_dir_all(&bin).unwrap();
        // Scripts end with `exit`, or git goes on as if there was none.
        let script = format!("#!/bin/sh\nfor a; do if [ -f \".git/fake/$a\" ]; then . \".git/fake/$a\"; fi; done\nexec '{}' \"$@\"\n", real.display());
        // In one step, as another run of the program may use it now.
        let new = bin.join(format!("git-{}", std::process::id()));
        std::fs::write(&new, script).unwrap();
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::rename(&new, bin.join("git")).unwrap();
        // SAFETY: every test calls setup() before anything else, and Once
        // holds the others back until the variables are set.
        unsafe {
            std::env::set_var("PATH", format!("{}:{path}", bin.display()));
            std::env::set_var("GIT_CONFIG_GLOBAL", "/dev/null");
            std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
            for who in ["AUTHOR", "COMMITTER"] {
                std::env::set_var(format!("GIT_{who}_NAME"), "Test Author");
                std::env::set_var(format!("GIT_{who}_EMAIL"), "test@example.com");
                std::env::set_var(format!("GIT_{who}_DATE"), "@1700000000 +0000");
            }
        }
    });
}

/// A repository in a temporary folder, with one commit on `main`.
struct Fixture {
    dir: PathBuf,
    repo: Repo,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        setup();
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
    let f = Fixture::new("warnings");
    f.fake("log", &format!("{} >&2; {}; {} >&2; printf 'Body\\0\\n'; exit 0", letters(3 << 20), head(), letters(3 << 20)));
    assert_eq!(f.log(LogQuery::default()).unwrap()[0].body, "Body");
    // The first of them say what went wrong.
    f.fake("log", &format!("echo 'fatal: bad object aaaa' >&2; {} >&2; exit 128", letters(3 << 20)));
    assert!(message(f.log(LogQuery::default()).unwrap_err()).starts_with("bad object aaaa"));
}

#[test]
fn a_full_page_stops_a_log_without_end() {
    let f = Fixture::new("endless");
    f.fake("log", &format!("echo $$ > .git/pid; while :; do {}; printf 'Body\\0\\n'; done", head()));
    let query = LogQuery { filter: Some("body".into()), limit: 3, skip: 2, ..LogQuery::default() };
    assert_eq!(f.log(query).unwrap().len(), 3);
    assert!(gone(&f.pid("pid")));
}

#[test]
fn a_silent_log_is_given_up() {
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
    let mut f = Fixture::new("trickle");
    f.repo.set_read_timeout(Duration::from_millis(1000));
    f.fake("log", &format!("while :; do {}; printf '\\0\\n'; done", head()));
    let filter = Some("nothing has this".into());
    assert!(message(f.log(LogQuery { filter, ..LogQuery::default() }).unwrap_err()).contains("took too long"));
}

#[test]
fn a_process_left_behind_does_not_hold_up_the_log() {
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

#[test]
fn a_repository_without_a_commit_has_an_empty_log() {
    let f = Fixture::new("unborn");
    git(&f.dir, &["checkout", "-q", "--orphan", "new"]);
    assert_eq!(f.log(LogQuery::default()), Ok(Vec::new()));
}
