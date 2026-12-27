//! What the worker makes of a git that prints too much, breaks off, does not
//! end or leaves something behind.

use std::path::{Path, PathBuf};

use super::*;
use crate::git::tests::{fake_git_checked, request, runs, start};
use crate::git::{GitInfo, PaneState, Repo, Running, Settings, Verdicts, finish, git_query};

/// The three commands of a query, in their order.
const COMMANDS: [&str; 3] = ["paths", "config", "status"];
const PATHS: &str = "/nonexistent/.git\n/nonexistent/.git\n";
const CONFIG: &str = "local\0file:.git/config\0core.bare\nfalse\0";
/// On `main`, with three changed files.
const STATUS: &str = "## main\0 M a\0R  new\0old\0?? b\0";

/// Longer than anything here takes; a test that waits for it has failed.
const LONG: Duration = Duration::from_secs(20);

/// A pane whose queries are made one at a time, with a stand-in for git that
/// prints the text above, and no more than that fits the limits.
struct Pane {
    git: PathBuf,
    log: PathBuf,
    state: PaneState,
    settings: Settings,
    verdicts: Verdicts,
}

impl Pane {
    fn new(name: &str) -> Pane {
        // Prints what the file for the command has, then does what a second
        // one says, if it is there.
        let say = |what: &str| format!("cat \"$0.{what}\"; if [ -e \"$0.{what}.then\" ]; then . \"$0.{what}.then\"; fi; exit 0");
        let (git, log) = fake_git_checked(name, &say("paths"), &say("config"), &say("status"));
        let settings = Settings {
            git: git.clone(),
            timeout: LONG,
            max_paths: PATHS.len(),
            max_config: CONFIG.len(),
            max_status: STATUS.len(),
            slow: LONG,
            ..Settings::default()
        };
        let pane = Pane { git, log, state: PaneState::default(), settings, verdicts: Verdicts::default() };
        for (what, text) in COMMANDS.into_iter().zip([PATHS, CONFIG, STATUS]) {
            std::fs::write(pane.file(what), text).unwrap();
        }
        pane
    }

    /// The file `git.<what>` beside the stand-in.
    fn file(&self, what: &str) -> PathBuf {
        self.git.with_extension(what)
    }

    /// One query, with a check of the repository that is not kept from the
    /// one before, and what is shown after it.
    fn ask(&mut self) -> GitInfo {
        self.verdicts = Verdicts::default();
        let cwd = self.git.parent().unwrap().to_path_buf();
        let outcome = git_query(&self.settings, &cwd, true, &self.verdicts);
        let r = Running { run: 0, pane: 1, cwd, process: None, remote_at: None, untracked: true, started: Instant::now(), give_up: Instant::now() };
        finish(&mut self.state, &r, outcome, &self.settings)
    }

    /// Asks and checks that the answer is all of `STATUS`.
    fn ask_well(&mut self) {
        let info = self.ask();
        assert_eq!((info.branch.as_deref(), info.changed), (Some("main"), 3));
        assert_eq!(info.files.map(|f| f.len()), Some(3));
        assert!(self.state.paused.is_none());
        assert_eq!(self.verdicts.get(self.git.parent().unwrap()), Some(Repo::Safe));
    }

    /// Asks while `what` cannot be answered, and checks that nothing of what
    /// was read is shown or kept, and that nothing goes on from there.
    fn ask_in_vain(&mut self, what: &str) -> GitInfo {
        let (before, ran) = (self.state.last_good.clone(), runs(&self.log).len());
        let info = self.ask();
        assert_eq!(self.state.last_good, before, "{what}: kept half an answer");
        assert_eq!(info.files, None, "{what}");
        if what != "status" {
            assert_eq!(self.verdicts.get(self.git.parent().unwrap()), None, "{what}: judged the repository by half an answer");
            assert_eq!(runs(&self.log).len(), ran, "{what}: git status ran");
        }
        info
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.git.parent().unwrap());
    }
}

/// Waits until `is` holds; false when it did not in time.
fn wait_for(mut is: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + LONG;
    while !is() {
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

/// Whether the process whose id is in `file` is gone, also as a zombie.
fn gone(file: &Path) -> bool {
    let pid: i32 = std::fs::read_to_string(file).unwrap().trim().parse().unwrap();
    // SAFETY: signal 0 only asks whether the process is there.
    unsafe { libc::kill(pid, 0) != 0 }
}

#[test]
fn an_answer_as_long_as_the_limit_counts_and_a_byte_more_does_not() {
    let mut pane = Pane::new("limit");
    pane.ask_well();
    for what in COMMANDS {
        // What came before the last byte is an answer that looks complete.
        std::fs::write(pane.file(&format!("{what}.then")), "printf x").unwrap();
        let info = pane.ask_in_vain(what);
        // As after a time-out: the last answer stays, and git rests.
        assert_eq!((info.branch.as_deref(), info.changed), (Some("main"), 3), "{what}");
        assert!(matches!(pane.state.paused, Some((_, 1, until)) if until > Instant::now()), "{what}");
        // The next time git is asked, all is well again.
        std::fs::remove_file(pane.file(&format!("{what}.then"))).unwrap();
        pane.ask_well();
    }
}

#[test]
fn a_status_cut_anywhere_is_not_shown() {
    let mut pane = Pane::new("cut");
    let after = |part: &str| STATUS.find(part).unwrap() + part.len();
    // Between two records, between the names of a rename, and in a name.
    for max in [after(" M a\0"), after("R  new\0"), after("R  ne"), after("old\0")] {
        pane.settings.max_status = max;
        let info = pane.ask_in_vain("status");
        assert_eq!((info.branch, info.changed), (None, 0), "cut at {max}");
    }
    pane.settings.max_status = STATUS.len();
    pane.ask_well();
}

/// Git says that all went well, and what it printed lacks a part.
#[test]
fn half_an_answer_is_not_believed() {
    let mut pane = Pane::new("half");
    pane.ask_well();
    let cut = |text: &'static str, by: usize| &text[..text.len() - by];
    let status = ["", "## ma", "## main", "## main\0 M", "## main\0 M a", "## main\0 M \0", "## main\0R  new", "## main\0R  new\0", "## main\0R  new\0ol", "## main\0R  new\0\0", " M a\0"];
    let answers = [("paths", cut(PATHS, 1)), ("paths", cut(PATHS, 5)), ("config", cut(CONFIG, 1)), ("config", cut(CONFIG, 9))];
    for (what, text) in answers.into_iter().chain(status.map(|text| ("status", text))) {
        let whole = std::fs::read(pane.file(what)).unwrap();
        std::fs::write(pane.file(what), text).unwrap();
        let info = pane.ask_in_vain(what);
        assert_eq!((info.branch, info.changed), (None, 0), "{what} {text:?}");
        std::fs::write(pane.file(what), whole).unwrap();
        pane.ask_well();
    }
}

#[test]
fn a_long_status_is_read_to_its_end() {
    let mut pane = Pane::new("long");
    let files: String = (0..20_000).map(|i| format!("?? some/folder/file{i:05}\0")).collect();
    let text = format!("## main\0{files}");
    std::fs::write(pane.file("status"), &text).unwrap();
    pane.settings.max_status = text.len();
    assert_eq!(pane.ask().changed, 20_000);
    pane.settings.max_status -= 1;
    pane.ask_in_vain("status");
    assert!(pane.state.paused.is_some());
}

#[test]
fn what_came_before_a_read_error_is_no_answer() {
    /// Gives `STATUS`, then fails.
    struct Broken(bool);
    impl Read for Broken {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if std::mem::replace(&mut self.0, true) {
                return Err(std::io::Error::from_raw_os_error(libc::EIO));
            }
            buf[..STATUS.len()].copy_from_slice(STATUS.as_bytes());
            Ok(STATUS.len())
        }
    }
    let (mut pipe, mut out) = (Broken(false), Vec::new());
    assert!(matches!(read(&mut pipe, &mut out, STATUS.len()), Ok(Got::Some)));
    assert_eq!(out, STATUS.as_bytes());
    // Neither the end nor something to wait for.
    assert!(matches!(read(&mut pipe, &mut out, STATUS.len()), Err(Outcome::Failed)));
}

#[test]
fn a_git_that_hangs_after_an_answer_is_killed_and_reaped() {
    let mut pane = Pane::new("hangs");
    pane.ask_well();
    for what in COMMANDS {
        let pid = pane.file("pid");
        std::fs::write(pane.file(&format!("{what}.then")), format!("echo $$ > '{}'; exec sleep 60", pid.display())).unwrap();
        pane.settings.timeout = Duration::from_millis(1500);
        let t = Instant::now();
        let info = pane.ask_in_vain(what);
        assert!(t.elapsed() < LONG / 2, "{what}: {:?}", t.elapsed());
        assert_eq!((info.branch.as_deref(), info.changed), (Some("main"), 3), "{what}");
        assert!(matches!(pane.state.paused, Some((_, 1, _))), "{what}");
        if pid.exists() {
            assert!(wait_for(|| gone(&pid)), "{what}: git is still there");
        }
        let _ = std::fs::remove_file(pid);
        std::fs::remove_file(pane.file(&format!("{what}.then"))).unwrap();
        pane.settings.timeout = LONG;
        pane.ask_well();
    }
}

#[test]
fn a_git_that_dies_of_a_signal_said_nothing() {
    let mut pane = Pane::new("dies");
    pane.ask_well();
    for what in COMMANDS {
        std::fs::write(pane.file(&format!("{what}.then")), "kill -9 $$").unwrap();
        pane.ask_in_vain(what);
        // Nothing that takes long: git may be asked again at once.
        assert!(pane.state.paused.is_none(), "{what}");
        std::fs::remove_file(pane.file(&format!("{what}.then"))).unwrap();
        pane.ask_well();
    }
}

/// Starts a process in a group of its own, which is not killed with git. It
/// has git's output open, and ends when nobody reads that any more.
fn leave_behind(pid: &Path) -> String {
    format!("set -m; (while sleep 0.1; do echo; done) & echo $! > '{}'; set +m", pid.display())
}

#[test]
fn a_process_left_behind_does_not_hold_up_the_answer() {
    let mut pane = Pane::new("left");
    let pid = pane.file("pid");
    pane.settings.max_status += 1000;
    std::fs::write(pane.file("status.then"), leave_behind(&pid)).unwrap();
    let t = Instant::now();
    pane.ask_well();
    assert!(t.elapsed() < LONG / 2, "{:?}", t.elapsed());
    assert!(wait_for(|| gone(&pid)), "somebody still reads");
}

#[test]
fn a_process_left_behind_by_a_killed_git_has_no_reader() {
    let mut pane = Pane::new("reader");
    let pid = pane.file("pid");
    pane.settings.max_status += 1000;
    pane.settings.timeout = Duration::from_millis(1500);
    std::fs::write(pane.file("status.then"), format!("{}; sleep 60", leave_behind(&pid))).unwrap();
    pane.ask_in_vain("status");
    if pid.exists() {
        assert!(wait_for(|| gone(&pid)), "somebody still reads");
    }
}

/// The same from outside: the pane that asks, and the one worker.
#[test]
fn the_worker_shows_the_last_answer_after_one_that_is_too_long() {
    let pane = Pane::new("worker");
    let (tx, rx) = start(pane.settings.clone());
    let shown = || {
        request(&tx, 1);
        let (_, info) = rx.recv_timeout(LONG).unwrap();
        (info.branch.unwrap_or_default(), info.changed, info.files.map(|f| f.len()))
    };
    assert_eq!(shown(), ("main".into(), 3, Some(3)));
    std::fs::write(pane.file("status.then"), "printf '\\0?? c\\0'").unwrap();
    assert_eq!(shown(), ("main".into(), 3, None));
    let ran = runs(&pane.log).len();
    assert_eq!(ran, 2);
    // Paused for this directory: answered without git.
    std::fs::remove_file(pane.file("status.then")).unwrap();
    assert_eq!(shown(), ("main".into(), 3, None));
    assert_eq!(runs(&pane.log).len(), ran);
}

#[test]
fn the_processor_time_of_a_run_is_told() {
    let cpu = |script: &str| {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", script]);
        run(cmd, 10, Instant::now() + LONG).ok().flatten().unwrap().cpu
    };
    // Also that of what it waited for.
    let busy = cpu("(i=0; while [ $i -lt 200000 ]; do i=$((i+1)); done); :");
    let idle = cpu("sleep 0.5");
    assert!(busy > Duration::from_millis(50), "{busy:?}");
    assert!(idle < busy, "{idle:?} {busy:?}");
}
