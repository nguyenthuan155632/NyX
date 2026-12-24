//! Finds the key of the service, and keeps it out of every message.
//!
//! An app opened from /Applications does not get what `~/.zshrc` exports, so
//! when our own environment has no key the person's login shell is asked.

use std::ffi::OsString;
use std::fmt;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

const VARIABLE: &str = "ELEVENLABS_API_KEY";
const BEGIN: &str = "<<nyx-voice-key:";
const END: &str = ":nyx-voice-key>>";
const SHELL_TIMEOUT: Duration = Duration::from_secs(5);

/// The key found last, so that only the first session waits for a shell.
static FOUND: Mutex<Option<Key>> = Mutex::new(None);
/// The key the service refused last.
static REFUSED: Mutex<Option<Key>> = Mutex::new(None);
/// Held while a shell is asked, so that sessions started in a row do not each
/// start one.
static ASKING: Mutex<()> = Mutex::new(());
/// How much of a shell's output is kept. The key comes last.
const OUTPUT_KEPT: usize = 64 * 1024;

/// A key of the service. It does not show itself in `Debug`, and has no
/// `Display`.
#[derive(Clone, PartialEq, Eq)]
pub struct Key(String);

impl Key {
    /// `None` when this cannot be a key: empty, or with characters that must
    /// not get into an HTTP header.
    pub fn new(text: &str) -> Option<Key> {
        let text = text.trim();
        let fits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_graphic());
        fits.then(|| Key(text.to_string()))
    }

    /// Looks in our environment, then asks the login shell. Asking can take
    /// up to five seconds, so do not call this on the main thread. A key that
    /// was found is remembered until [`Key::forget`]; a miss is not, so a key
    /// added to the shell's files is seen on the next try.
    pub fn find() -> Option<Key> {
        if let Some(key) = lock(&FOUND).clone() {
            return Some(key);
        }
        let _asking = lock(&ASKING);
        // Whoever was asking before us may have found it.
        if let Some(key) = lock(&FOUND).clone() {
            return Some(key);
        }
        let ours = std::env::var(VARIABLE).ok().and_then(|text| Key::new(&text));
        let refused = lock(&REFUSED).clone();
        let ask = || ask_shell(&shell(std::env::var_os("SHELL")), SHELL_TIMEOUT);
        let key = choose(ours, refused.as_ref(), ask)?;
        *lock(&FOUND) = Some(key.clone());
        Some(key)
    }

    /// Makes the next [`Key::find`] look again: the service refused this one.
    pub fn forget(&self) {
        // Another session may have found a new one meanwhile.
        lock(&FOUND).take_if(|found| found == self);
        *lock(&REFUSED) = Some(self.clone());
    }

    /// The key itself, for the header.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }

    /// `text` with the key blotted out, for anything that may be shown.
    pub(crate) fn scrub(&self, text: &str) -> String {
        text.replace(&self.0, "[key]")
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(hidden)")
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Our own key, unless it was refused: we may have been started before the
/// person changed it, and then the shell knows better. When it does not, the
/// refused one is tried again, as its permissions can be changed too.
fn choose(
    ours: Option<Key>,
    refused: Option<&Key>,
    ask: impl FnOnce() -> Option<Key>,
) -> Option<Key> {
    match ours {
        Some(key) if Some(&key) != refused => Some(key),
        ours => ask().or(ours),
    }
}

/// The shell to ask. Only an absolute path: a bare name would be searched
/// for in `PATH`.
fn shell(named: Option<OsString>) -> OsString {
    named.filter(|s| Path::new(s).is_absolute()).unwrap_or_else(|| "/bin/zsh".into())
}

fn ask_shell(shell: &OsString, timeout: Duration) -> Option<Key> {
    // `"$NAME"` without braces: fish does not know `${NAME}`.
    let script = format!("printf '%s%s%s' '{BEGIN}' \"${VARIABLE}\" '{END}'");
    let mut command = Command::new(shell);
    command.arg("-lic").arg(script);
    // Its own files must set it: ours would only come back to us.
    command.env_remove(VARIABLE);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    // SAFETY: setsid is safe to call between fork and exec. In a session of
    // its own, the interactive shell cannot take over the terminal we were
    // started from, and can be ended together with all it started.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = command.spawn().ok()?;
    let mut pipe = child.stdout.take()?;

    // Read on a thread: something an rc file leaves running can hold the
    // pipe open long after the shell is done.
    let (send, parts) = mpsc::sync_channel(16);
    std::thread::spawn(move || {
        let mut part = [0; 4096];
        while let Ok(n @ 1..) = pipe.read(&mut part) {
            if send.send(part[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + timeout;
    let mut output = Vec::new();
    let mut between = None;
    while between.is_none() {
        let left = deadline.saturating_duration_since(Instant::now());
        // Without the first check, a shell that never stops printing would
        // never be out of time: what is there is received even then.
        if left.is_zero() {
            break;
        }
        let Ok(part) = parts.recv_timeout(left) else {
            break;
        };
        output.extend(part);
        output.drain(..output.len().saturating_sub(OUTPUT_KEPT));
        between = between_marks(&String::from_utf8_lossy(&output)).map(str::to_string);
    }
    // SAFETY: the child is not waited for yet, so its number, which is also
    // its group's, cannot belong to anyone else.
    unsafe {
        libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
    }
    let _ = child.wait();
    Key::new(&between?)
}

/// What the shell printed between the two marks, whatever else its files
/// printed around them. `None` until both are there.
fn between_marks(output: &str) -> Option<&str> {
    let start = output.rfind(BEGIN)? + BEGIN.len();
    let rest = &output[start..];
    Some(&rest[..rest.find(END)?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn noise_around_the_marks_is_ignored() {
        let output = format!("Welcome!\n{BEGIN}abc{END}\x1b[0m bye");
        assert_eq!(between_marks(&output), Some("abc"));
    }

    #[test]
    fn unset_and_unfinished() {
        assert_eq!(between_marks(&format!("{BEGIN}{END}")), Some(""));
        assert_eq!(between_marks(&format!("{BEGIN}ab")), None);
        assert_eq!(between_marks(&format!("ab{END}")), None);
        assert_eq!(between_marks(""), None);
    }

    #[test]
    fn what_can_be_a_key() {
        assert_eq!(Key::new(" sk_1\n"), Some(Key("sk_1".into())));
        assert_eq!(Key::new("  "), None);
        assert_eq!(Key::new("a\r\nHost: b"), None);
        assert_eq!(Key::new("khóa"), None);
    }

    #[test]
    fn never_shown() {
        let key = Key::new("sk_secret").unwrap();
        assert!(!format!("{key:?}").contains("secret"));
        assert_eq!(key.scrub("bad key sk_secret!"), "bad key [key]!");
    }

    #[test]
    fn a_refused_key_makes_the_shell_be_asked() {
        let key = |text| Key::new(text);
        let (old, new) = (key("old"), key("new"));
        assert_eq!(choose(old.clone(), None, || panic!("no need to ask")), old);
        assert_eq!(choose(old.clone(), old.as_ref(), || key("new")), new);
        assert_eq!(choose(old.clone(), old.as_ref(), || None), old);
        assert_eq!(choose(new.clone(), old.as_ref(), || panic!("no need to ask")), new);
        assert_eq!(choose(None, None, || key("new")), new);
        assert_eq!(choose(None, None, || None), None);
    }

    #[test]
    fn only_an_absolute_shell() {
        assert_eq!(shell(Some("/opt/bin/fish".into())), "/opt/bin/fish");
        assert_eq!(shell(Some("zsh".into())), "/bin/zsh");
        assert_eq!(shell(None), "/bin/zsh");
    }

    /// A stand-in for the shell that runs `body`, with the script in `$2`.
    fn stand_in(name: &str, body: &str) -> OsString {
        let path = std::env::temp_dir().join(format!("nyx-voice-{name}-{}", std::process::id()));
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        path.into()
    }

    #[test]
    fn asks_a_shell_even_when_a_child_keeps_the_pipe() {
        let body = "echo hello; sleep 30 & ELEVENLABS_API_KEY=k1; eval \"$2\"; wait";
        let shell = stand_in("asks", body);
        let start = Instant::now();
        assert_eq!(ask_shell(&shell, SHELL_TIMEOUT), Key::new("k1"));
        assert!(start.elapsed() < SHELL_TIMEOUT);
        let _ = std::fs::remove_file(shell);
    }

    #[test]
    fn gives_up_on_a_slow_shell() {
        let shell = stand_in("slow", "sleep 30");
        let start = Instant::now();
        assert_eq!(ask_shell(&shell, Duration::from_millis(200)), None);
        assert!(start.elapsed() < Duration::from_secs(5));
        let _ = std::fs::remove_file(shell);
    }

    #[test]
    fn gives_up_on_a_shell_that_prints_without_end() {
        let shell = stand_in("endless", "yes");
        let start = Instant::now();
        assert_eq!(ask_shell(&shell, Duration::from_millis(300)), None);
        assert!(start.elapsed() < Duration::from_secs(5));
        let _ = std::fs::remove_file(shell);
    }

    #[test]
    fn finds_the_key_after_a_lot_of_output() {
        let body = "yes | head -c 300000; ELEVENLABS_API_KEY=k1; eval \"$2\"";
        let shell = stand_in("chatty", body);
        assert_eq!(ask_shell(&shell, SHELL_TIMEOUT), Key::new("k1"));
        let _ = std::fs::remove_file(shell);
    }

    /// Needs the variable in the login shell of whoever runs it:
    /// `cargo test -p nyx-voice -- --ignored`.
    #[test]
    #[ignore = "asks the real login shell"]
    fn the_login_shell_has_a_key() {
        assert!(ask_shell(&shell(std::env::var_os("SHELL")), SHELL_TIMEOUT).is_some());
    }
}
