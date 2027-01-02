//! Runs a program of macOS for something secret: what it is given and what it says are in no
//! file, no log and no list of processes.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Most that is read of what it says. More is none of what is looked for.
const MOST: u64 = 512 * 1024;
const LOOKS: Duration = Duration::from_millis(20);

/// What is run. It has no `Debug`: `input` is secret.
pub struct Call {
    /// The whole path: nothing is looked for in `PATH`.
    pub program: &'static str,
    /// Anybody on the Mac can see these.
    pub args: Vec<&'static str>,
    pub input: Option<String>,
    pub limit: Duration,
}

/// How it ended, and what it said, which may be secret too.
pub struct Said {
    pub code: Option<i32>,
    pub text: String,
}

/// Why it said nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsaid {
    /// Nobody waited for it any more.
    Gone,
    /// It could not be started, or did not end within its time.
    Failed,
}

/// It is stopped when it does not end within its time, or `gone` says that nobody waits for it.
pub fn run(call: Call, gone: &dyn Fn() -> bool) -> Result<Said, Unsaid> {
    if gone() {
        return Err(Unsaid::Gone);
    }
    let mut command = Command::new(call.program);
    // Nothing of the environment can send it elsewhere, or have it write down the keys of TLS.
    command.args(&call.args).env_clear().stdout(Stdio::piped()).stderr(Stdio::null());
    command.stdin(if call.input.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = {
        // Not while a shell is started: neither gets what is open for the other.
        let _alone = nyx_pty::spawn_lock();
        command.spawn().map_err(|_| Unsaid::Failed)?
    };
    // It is less than a pipe holds.
    if let (Some(mut pipe), Some(input)) = (child.stdin.take(), call.input) {
        let _ = pipe.write_all(input.as_bytes());
    }
    let out = child.stdout.take().ok_or(Unsaid::Failed)?;
    let (send, read) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = out.take(MOST).read_to_end(&mut bytes);
        let _ = send.send(bytes);
    });
    let until = Instant::now() + call.limit;
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if Instant::now() < until && !gone() => std::thread::sleep(LOOKS),
            ended => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(if matches!(ended, Ok(None)) && Instant::now() < until { Unsaid::Gone } else { Unsaid::Failed });
            }
        }
    };
    let bytes = read.recv_timeout(until.saturating_duration_since(Instant::now()).max(LOOKS)).map_err(|_| Unsaid::Failed)?;
    Ok(Said { code, text: String::from_utf8(bytes).map_err(|_| Unsaid::Failed)? })
}
