//! Repro: Nyx started from Finder or the Dock has no LANG; its shells get
//! only `LC_CTYPE=UTF-8`, a locale name that exists on macOS alone. macOS's
//! ssh sends LC_* (SendEnv LANG LC_*), Debian/Ubuntu sshd accepts it, and
//! every login there warns "setlocale: LC_CTYPE: cannot change locale
//! (UTF-8)" (perl, apt, bash). Terminal.app sets LANG=<lang>_<REGION>.UTF-8.

mod common;

use std::time::Duration;

use common::*;
use nyx_pty::Command;

#[test]
fn finder_launch_gives_a_portable_locale() {
    // SAFETY: before any other thread reads these.
    unsafe {
        for k in ["LANG", "LC_ALL", "LC_CTYPE"] {
            std::env::remove_var(k);
        }
    }
    let mut cmd = Command::new("/usr/bin/env");
    cmd.term_program(Some(("nyx", None)));
    let s = start(&cmd);
    s.wait_exit(Duration::from_secs(5));
    let env = s.text();
    let locale: Vec<&str> = env
        .lines()
        .filter(|l| l.starts_with("LANG=") || l.starts_with("LC_"))
        .map(str::trim_end)
        .collect();
    assert!(
        locale.iter().all(|l| l.split_once('=').is_some_and(|(_, v)| v.contains('_') || v.starts_with("C."))),
        "locale variables a remote Linux host cannot use: {locale:?}"
    );
}
