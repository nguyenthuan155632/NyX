//! Tests that need other environment variables than the program has. Setting
//! them here is not safe: other tests run beside, and any thread may read
//! them. So each test runs again in a program of its own, which is started
//! with them.

use std::ffi::OsString;
use std::process::Command;

/// Set in the program that is started.
const APART: &str = "NYX_GIT_TEST_APART";

/// Runs the test that calls this again with `vars`, and fails when that does.
/// False in the program started for it, where the test is to go on:
/// `if apart(vars) { return; }`.
pub fn apart(vars: impl FnOnce() -> Vec<(&'static str, OsString)>) -> bool {
    if is_apart() {
        return false;
    }
    // Each test has a thread with its name.
    let test = std::thread::current().name().expect("a test's thread").to_string();
    let out = Command::new(std::env::current_exe().unwrap())
        .args([&test, "--exact", "--nocapture"])
        .envs(vars())
        .env(APART, "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    // A name that is not found is no failure to the program.
    assert!(out.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&out.stderr));
    true
}

/// Whether this is the program that `apart` started.
pub fn is_apart() -> bool {
    std::env::var_os(APART).is_some()
}
