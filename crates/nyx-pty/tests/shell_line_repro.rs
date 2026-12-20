//! Repro: the configured `shell` line is split on whitespace with no
//! quoting, so a common setting such as starting tmux runs a broken command;
//! the shell exits at once, its pane closes and, with one pane, NyX quits.

mod common;

use std::time::Duration;

use common::*;
use nyx_pty::Command;

#[test]
fn quoted_arguments_in_the_shell_line() {
    let cmd = Command::from_line("/bin/zsh -f -c 'echo started ok'").unwrap();
    let s = start(&cmd);
    let (status, out) = s.wait_exit(Duration::from_secs(5)).expect("exit");
    let out = String::from_utf8_lossy(&out);
    assert!(
        out.contains("started ok") && status.is_some_and(|s| s.success()),
        "status {status:?}, output {out:?}"
    );
}

#[test]
fn a_shell_path_with_a_space() {
    let dir = std::env::temp_dir().join("nyx repro shell");
    std::fs::create_dir_all(&dir).unwrap();
    let shell = dir.join("sh");
    let _ = std::fs::remove_file(&shell);
    std::os::unix::fs::symlink("/bin/sh", &shell).unwrap();
    let line = format!("{} -c 'echo started ok'", shell.display());
    let spawned = nyx_pty::Pty::spawn(
        &Command::from_line(&line).unwrap(),
        nyx_pty::WindowSize::new(80, 24),
        nyx_pty::Options::default(),
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert!(spawned.is_ok(), "{:?}", spawned.err());
}
