//! Repros for the environment a new shell gets. Each test runs in its own
//! process (one test per binary would be cleaner; these only read or set
//! variables that no other test here uses).

mod common;

use std::time::Duration;

use common::*;
use nyx_pty::Command;

/// The environment `/usr/bin/env` sees, as Nyx's startup.rs configures it.
fn child_env() -> String {
    let mut cmd = Command::new("/usr/bin/env");
    cmd.term("xterm-256color");
    cmd.term_program(Some(("nyx", None)));
    let s = start(&cmd);
    s.wait_exit(Duration::from_secs(5));
    s.text()
}

/// Nyx started from an agent session (cargo run from Claude Code, or the
/// bundled binary run with stdin not a tty) hands the agent's variables to
/// every shell: `claude` in a Nyx pane then refuses to start ("cannot be
/// launched inside another Claude Code session"), and `GIT_EDITOR=true`
/// makes `git commit` abort with an empty message.
#[test]
fn agent_session_variables_do_not_leak_into_shells() {
    // SAFETY: set before any thread of this test binary reads the
    // environment for these names.
    unsafe {
        std::env::set_var("CLAUDECODE", "1");
        std::env::set_var("CLAUDE_CODE_ENTRYPOINT", "cli");
        std::env::set_var("GIT_EDITOR", "true");
        std::env::set_var("VSCODE_GIT_IPC_HANDLE", "/tmp/vscode-git-x.sock");
        std::env::set_var("NVIM", "/tmp/nvim.sock");
    }
    let env = child_env();
    let leaked: Vec<&str> = env
        .lines()
        .filter(|l| {
            ["CLAUDECODE=", "CLAUDE_CODE_ENTRYPOINT=", "GIT_EDITOR=", "VSCODE_GIT_IPC_HANDLE=", "NVIM="]
                .iter()
                .any(|p| l.starts_with(p))
        })
        .collect();
    assert!(leaked.is_empty(), "leaked into the shell: {leaked:?}");
}
