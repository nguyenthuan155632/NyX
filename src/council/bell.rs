//! How an agent at rest is woken, if the person allowed it: by the hook of Claude Code that
//! waits, or by `codex queue`. There is no third way: NyX types nothing into a terminal.
//! Where neither works, or none is allowed, the agent is marked as having news, and the
//! person sends it the sentence.
//!
//! What costs tokens is counted in the log before it rings ([`nyx_council::Do::Ring`]),
//! where consent and limits are looked at. Here are the checks that only the Mac can make,
//! and the program that is run.

use std::ffi::OsString;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nyx_council::Millis;

use super::world::Does;
use crate::instance::agent::Process;

/// The pane has shown the session so lately.
pub const SHOWN: Millis = 2_000;
/// And for so long it is waited for that it says so again: its status line does every few
/// seconds.
pub const SHOWS: Duration = Duration::from_secs(7);
/// The person has not typed there for so long.
pub const USED: Duration = Duration::from_secs(3);
/// It was not rung for so long: a message that is queued cannot be taken back.
pub const AGAIN: Duration = Duration::from_secs(60);
/// The first version that knows `codex queue`.
const SINCE: (u32, u32) = (0, 149);
/// How long the program may take.
const RUNS: Duration = Duration::from_secs(15);

/// What is known of a Codex that is to be woken.
#[derive(Clone, Copy, Debug)]
pub struct Facts {
    pub now: Instant,
    pub millis: Millis,
    /// When the pane last said that it shows this very session. None: it shows another one.
    pub shown: Option<Millis>,
    pub typed: Option<Instant>,
    pub rung: Option<Instant>,
    pub does: Does,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum May {
    Go,
    /// Not before this.
    At(Instant),
    /// Once the pane says again that it shows the session.
    WhenShown,
    /// Its terminal is gone or shows something else: it would work on unseen.
    Never,
}

/// If `codex queue` may be run now.
pub fn may_queue(facts: &Facts) -> May {
    let Some(shown) = facts.shown.filter(|_| facts.does != Does::Ended) else { return May::Never };
    let used = facts.typed.map(|typed| typed + USED);
    let rung = facts.rung.map(|rung| rung + AGAIN);
    if let Some(later) = used.max(rung).filter(|later| *later > facts.now) {
        return May::At(later);
    }
    if facts.millis.saturating_sub(shown) >= SHOWN { May::WhenShown } else { May::Go }
}

/// If a Codex of this version knows `codex queue`, from `0.180.0` or `codex-cli 0.180.0`.
pub fn can_queue(version: &str) -> bool {
    let number = version.split_whitespace().last().unwrap_or_default();
    let mut parts = number.split(['.', '-']).map(|part| part.parse::<u32>().ok());
    matches!((parts.next().flatten(), parts.next().flatten()), (Some(major), Some(minor)) if (major, minor) >= SINCE)
}

/// Runs the program of a Codex that is open in a pane. Both wait for it, so they are called
/// in a thread of their own.
pub trait Ringer: Send + Sync {
    fn version(&self, codex: Process) -> Option<String>;
    /// Queues `sentence` for the session `thread`.
    fn queue(&self, codex: Process, thread: &str, sentence: &str) -> Result<(), String>;
}

pub struct Real;

impl Real {
    /// The same program with the same folder as the one that runs, so that it finds its
    /// sessions.
    fn command(codex: Process) -> Option<Command> {
        let program: PathBuf = nyx_pty::process_path(codex.pid).filter(|_| codex.runs())?;
        let [home] = nyx_pty::process_env(codex.pid, ["CODEX_HOME"]).unwrap_or_default();
        let mut command = Command::new(program);
        // Of NyX itself it may have another one.
        command.env_remove("CODEX_HOME").stdin(Stdio::null());
        if let Some(home) = home.filter(|home| !home.is_empty()) {
            command.env("CODEX_HOME", home);
        }
        Some(command)
    }
}

impl Ringer for Real {
    fn version(&self, codex: Process) -> Option<String> {
        run(Real::command(codex)?.arg("--version")).ok()
    }

    fn queue(&self, codex: Process, thread: &str, sentence: &str) -> Result<(), String> {
        let mut command = Real::command(codex).ok_or("this Codex has ended")?;
        run(command.args(queue_args(thread, sentence))).map(drop)
    }
}

fn queue_args(thread: &str, sentence: &str) -> [OsString; 5] {
    ["queue", "--thread", thread, "--message", sentence].map(OsString::from)
}

/// What `command` printed, if it ended well and in time.
fn run(command: &mut Command) -> Result<String, String> {
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|err| err.to_string())?;
    // One more thread, which ends the program if it takes too long.
    let (over, ended) = std::sync::mpsc::channel::<()>();
    let pid = child.id() as i32;
    let started = nyx_pty::process_started(pid);
    std::thread::scope(|scope| {
        scope.spawn(move || {
            if ended.recv_timeout(RUNS) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) && nyx_pty::process_started(pid) == started {
                // SAFETY: a signal to the program that was started above and is not waited for
                // yet, so its number is still its own.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        });
        let mut out = String::new();
        let _ = child.stdout.take().map(|stdout| stdout.take(4096).read_to_string(&mut out));
        let status = child.wait();
        drop(over);
        match status {
            Ok(status) if status.success() => Ok(out),
            Ok(status) => Err(format!("it ended with {status}")),
            Err(err) => Err(err.to_string()),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(now: Instant) -> Facts {
        Facts { now, millis: 100_000, shown: Some(99_000), typed: None, rung: None, does: Does::Rests }
    }

    #[test]
    fn each_check_can_say_no() {
        let now = Instant::now() + Duration::from_secs(100);
        assert_eq!(may_queue(&facts(now)), May::Go);
        assert_eq!(may_queue(&Facts { does: Does::Asks, ..facts(now) }), May::Go, "it comes after the answer");
        assert_eq!(may_queue(&Facts { shown: None, ..facts(now) }), May::Never);
        assert_eq!(may_queue(&Facts { does: Does::Ended, ..facts(now) }), May::Never);
        assert_eq!(may_queue(&Facts { shown: Some(98_000), ..facts(now) }), May::WhenShown);
        let ago = |seconds| now - Duration::from_secs(seconds);
        assert_eq!(may_queue(&Facts { typed: Some(ago(1)), ..facts(now) }), May::At(ago(1) + USED));
        assert_eq!(may_queue(&Facts { typed: Some(ago(3)), ..facts(now) }), May::Go);
        assert_eq!(may_queue(&Facts { rung: Some(ago(59)), ..facts(now) }), May::At(ago(59) + AGAIN));
        assert_eq!(may_queue(&Facts { rung: Some(ago(60)), typed: Some(ago(2)), ..facts(now) }), May::At(ago(2) + USED));
    }

    #[test]
    fn only_a_codex_that_knows_the_command_is_rung() {
        for good in ["0.149.0", "0.180.0", "codex-cli 0.180.0\n", "1.0.0", "0.149.0-alpha.2"] {
            assert!(can_queue(good), "{good}");
        }
        for bad in ["0.148.9", "codex-cli 0.90.0", "", "codex", "0.x"] {
            assert!(!can_queue(bad), "{bad}");
        }
    }

    #[test]
    fn it_is_run_as_a_program_with_arguments() {
        let words = queue_args("01a2; rm -rf ~", "NyX Council: $(x)");
        let out = run(Command::new("/bin/echo").args(&words)).unwrap();
        assert_eq!(out, "queue --thread 01a2; rm -rf ~ --message NyX Council: $(x)\n");
        assert!(run(&mut Command::new("/usr/bin/false")).is_err());
        assert!(run(&mut Command::new("/no/such/program")).is_err());
    }
}
