//! The editor as its own process on a pseudo-terminal, as NyX runs it:
//! closing it the way NyX does, signals, and the recovery copy of unsaved
//! changes.
//!
//! The editor runs in a child process: this test binary again, running
//! only `child_editor`, which edits the file named in `NYX_EDIT_CHILD`.

use std::os::fd::{FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const CHILD: &str = "NYX_EDIT_CHILD";
const CLOSE: &[u8] = b"\x1b[119;9u";

/// Not a test on its own: the editor of the tests below, in a child.
#[test]
fn child_editor() {
    let Some(path) = std::env::var_os(CHILD) else {
        return;
    };
    let args = nyx_edit::tty::Args { path: path.into(), line: None, col: None, reviewed: None, opts: Default::default() };
    std::process::exit(nyx_edit::tty::run(args));
}

struct Pty {
    master: RawFd,
    slave: RawFd,
    term: nyx_vt::Terminal,
    /// Values of the editor's "asking" user variable, in order.
    asking: Vec<String>,
    /// Every user variable set, in order.
    vars: Vec<(String, String)>,
    /// The terminal's settings before the editor.
    lflag: libc::tcflag_t,
}

impl Pty {
    fn new() -> Pty {
        let (mut master, mut slave) = (0, 0);
        let mut ws = libc::winsize { ws_row: 10, ws_col: 60, ws_xpixel: 0, ws_ypixel: 0 };
        let r = unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &mut ws) };
        assert_eq!(r, 0);
        unsafe {
            libc::fcntl(master, libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(slave, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        let term = nyx_vt::Terminal::new(60, 10, nyx_vt::Config::default());
        let mut t: libc::termios = unsafe { std::mem::zeroed() };
        unsafe { libc::tcgetattr(slave, &mut t) };
        t.c_lflag |= libc::ICANON | libc::ECHO | libc::ISIG;
        unsafe { libc::tcsetattr(slave, libc::TCSANOW, &t) };
        unsafe { libc::tcgetattr(slave, &mut t) };
        Pty { master, slave, term, asking: Vec::new(), vars: Vec::new(), lflag: t.c_lflag }
    }

    /// The editor on `file`.
    fn spawn(&self, file: &Path) -> Child {
        self.spawn_in(file, false)
    }

    /// The editor on `file`; with `session`, in its own session with this
    /// terminal as its controlling one, as a pane's program is. (Its
    /// terminal's settings cannot be read back once such a session leader
    /// has exited.)
    fn spawn_in(&self, file: &Path, session: bool) -> Child {
        let io = |fd: RawFd| unsafe { Stdio::from_raw_fd(libc::dup(fd)) };
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", "child_editor", "--nocapture", "--test-threads=1", "-q"])
            .env(CHILD, file)
            .env("TERM_PROGRAM", "nyx")
            // Copies that cannot go next to the file stay out of the
            // user's own directory.
            .env(nyx_edit::recover::DIR_VAR, std::env::temp_dir().join(format!("nyx-edit-process-{}-recover", std::process::id())))
            .stdin(io(self.slave))
            .stdout(io(self.slave))
            .stderr(io(self.slave));
        if session {
            unsafe {
                cmd.pre_exec(|| {
                    libc::setsid();
                    libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                    Ok(())
                });
            }
        }
        cmd.spawn().unwrap()
    }

    fn send(&self, bytes: &[u8]) {
        let n = unsafe { libc::write(self.master, bytes.as_ptr().cast(), bytes.len()) };
        assert_eq!(n, bytes.len() as isize);
    }

    fn pump(&mut self, ms: u64) {
        let deadline = Instant::now() + Duration::from_millis(ms);
        let mut buf = [0u8; 65536];
        while Instant::now() < deadline {
            let mut p = libc::pollfd { fd: self.master, events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut p, 1, 20) } > 0 {
                let n = unsafe { libc::read(self.master, buf.as_mut_ptr().cast(), buf.len()) };
                if n <= 0 {
                    return;
                }
                self.term.advance(&buf[..n as usize]);
                for event in self.term.drain_events() {
                    if let nyx_vt::Event::UserVar { name, value } = event {
                        if name == "nyx_edit_asking" {
                            self.asking.push(value.clone());
                        }
                        self.vars.push((name, value));
                    }
                }
            }
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Pty) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what} (modes {:?}):\n{}", self.term.mode(), self.screen());
            self.pump(20);
        }
    }

    fn screen(&self) -> String {
        (0..self.term.lines())
            .map(|y| self.term.viewport_row(y).cells().iter().map(|c| c.ch).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn has(&self, text: &str) -> bool {
        self.screen().contains(text)
    }

    /// Whether the terminal is back as it was: main screen, no editor mode,
    /// no bracketed paste, the terminal's settings from before.
    fn restored(&self) -> bool {
        let mut t: libc::termios = unsafe { std::mem::zeroed() };
        unsafe { libc::tcgetattr(self.slave, &mut t) };
        let modes = nyx_vt::TermMode::ALT_SCREEN | nyx_vt::TermMode::EDITOR | nyx_vt::TermMode::BRACKETED_PASTE;
        // PENDIN (input to be reprinted) is the kernel's own.
        !self.term.mode().intersects(modes) && t.c_lflag & !libc::PENDIN == self.lflag
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.master);
            libc::close(self.slave);
        }
    }
}

impl Pty {
    /// Waits for the editor to exit, reading what it writes meanwhile (a
    /// full terminal would hold it up).
    fn wait(&mut self, child: &mut Child) -> ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(s) = child.try_wait().unwrap() {
                self.pump(50);
                return s;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                panic!("the editor is still running:\n{}", self.screen());
            }
            self.pump(20);
        }
    }
}

/// Kills the editor, and clears away its socket, which it cannot any more.
fn kill(pty: &Pty, child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
    let told = pty.var(nyx_edit::pointing::DOOR_VAR);
    if let Some(door) = told.first().and_then(|told| nyx_edit::pointing::Door::parse(told)) {
        std::fs::remove_dir_all(door.path().parent().unwrap()).unwrap();
    }
}

/// Waits for an editor whose terminal is gone.
fn wait(child: &mut Child) -> ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("the editor is still running");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nyx-edit-process-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// An editor with "hello" typed into a file holding "one".
fn modified(pty: &mut Pty, path: &Path) -> Child {
    modified_in(pty, path, false)
}

fn modified_in(pty: &mut Pty, path: &Path, session: bool) -> Child {
    std::fs::write(path, "one\n").unwrap();
    let child = pty.spawn_in(path, session);
    pty.until("the first paint", |p| p.has("one"));
    pty.send(b"hello ");
    pty.until("the typing", |p| p.has("hello one"));
    child
}

#[test]
fn the_close_key_asks_and_says_so_then_discard_save_and_cancel_work() {
    let dir = dir("close");
    let path = dir.join("a.txt");

    // Unmodified: it just exits, without asking.
    std::fs::write(&path, "one\n").unwrap();
    let mut pty = Pty::new();
    let mut child = pty.spawn(&path);
    pty.until("the first paint", |p| p.has("one"));
    pty.send(CLOSE);
    assert!(pty.wait(&mut child).success());
    pty.pump(100);
    assert!(pty.asking.iter().all(String::is_empty), "{:?}", pty.asking);
    drop(pty);

    // Modified: it asks and sets the variable; Esc cancels and clears it.
    let mut pty = Pty::new();
    let mut child = modified(&mut pty, &path);
    pty.send(CLOSE);
    pty.until("the question", |p| p.has("Save changes?") && p.asking.last().is_some_and(|v| v == "1"));
    pty.send(b"\x1b");
    pty.until("the question to go", |p| p.asking.last().is_some_and(String::is_empty));
    assert!(child.try_wait().unwrap().is_none(), "cancelled, it still runs");
    // Asked again, D discards: it exits without clearing the variable
    // before leaving its screen, so NyX sees an exit, not a cancel.
    pty.send(CLOSE);
    pty.until("the question again", |p| p.asking.last().is_some_and(|v| v == "1"));
    let before = pty.asking.len();
    pty.send(b"d");
    assert!(pty.wait(&mut child).success());
    pty.until("the terminal back", Pty::restored);
    assert_eq!(pty.asking.len(), before + 1, "cleared once, after leaving: {:?}", pty.asking);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\n");
    drop(pty);

    // Modified, Enter saves and exits.
    let mut pty = Pty::new();
    let mut child = modified(&mut pty, &path);
    pty.send(CLOSE);
    pty.until("the question", |p| p.has("Save changes?"));
    pty.send(b"\r");
    assert!(pty.wait(&mut child).success());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello one\n");
    std::fs::remove_dir_all(dir).unwrap();
}

impl Pty {
    /// The values the editor gave user variable `name`, in order.
    fn var(&self, name: &str) -> Vec<&str> {
        self.vars.iter().filter(|(n, _)| n == name).map(|(_, v)| v.as_str()).collect()
    }
}

#[test]
fn the_file_and_the_cursor_are_reported_for_the_session() {
    let dir = dir("report");
    let path = dir.join("a.txt");
    std::fs::write(&path, "one\ntwo\nthree\n").unwrap();
    let file = std::fs::canonicalize(&path).unwrap();
    let file = file.to_str().unwrap();
    let mut pty = Pty::new();
    let mut child = pty.spawn(&path);
    // The file's absolute path at the start; the cursor once it rests.
    pty.until("the file", |p| p.var("nyx_edit_file") == [file]);
    pty.until("the cursor at rest", |p| p.var("nyx_edit_pos") == ["1:1"]);
    // Moved: reported once it rests again, not on every key.
    pty.send(b"\x1b[B\x1b[C\x1b[C");
    pty.until("the cursor moved", |p| p.var("nyx_edit_pos").last() == Some(&"2:3"));
    assert_eq!(pty.var("nyx_edit_pos"), ["1:1", "2:3"]);
    // Moved and closed at once: reported as it quits, then the file is
    // cleared.
    pty.send(b"\x1b[B");
    pty.send(CLOSE);
    assert!(pty.wait(&mut child).success());
    pty.until("the terminal back", Pty::restored);
    assert_eq!(pty.var("nyx_edit_pos").last(), Some(&"3:3"));
    assert_eq!(pty.var("nyx_edit_file"), [file, ""]);
    let pos = pty.vars.iter().rposition(|(n, _)| n == "nyx_edit_pos").unwrap();
    let cleared = pty.vars.iter().rposition(|(n, _)| n == "nyx_edit_file").unwrap();
    assert!(pos < cleared);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Which lines are on screen, and where to ask for them: with the frame, and
/// for as long as the editor runs.
#[test]
fn the_lines_on_screen_are_told_and_their_text_is_given_out_when_asked() {
    use nyx_edit::pointing::{DOOR_VAR, Door, Got, Most, Take, View, What};
    let view = |p: &Pty| p.term.editor_view().and_then(View::parse);
    let dir = dir("pointing");
    let path = dir.join("a.txt");
    std::fs::write(&path, "one\ntwo\nthree\n").unwrap();
    let mut pty = Pty::new();
    let mut child = pty.spawn(&path);
    pty.until("the view", |p| view(p).is_some_and(|v| v.line_at(2) == Some(1)));
    pty.send(b"X");
    pty.until("the change", |p| p.has("Xone") && view(p).is_some_and(|v| v.unsaved));
    let door = Door::parse(pty.var(DOOR_VAR)[0]).unwrap();
    let rev = view(&pty).unwrap().rev;
    let take = move |line| Take { rev, what: What::Line(line), most: Most { lines: 60, chars: 6000 } };
    let (got, pid) = door.take(&take(0), Duration::from_secs(5)).unwrap();
    let Got::Taken(taken) = got else { panic!("{got:?}") };
    assert_eq!((taken.text.as_str(), taken.unsaved, pid), ("Xone", true, child.id() as i32));
    pty.until("the pin", |p| view(p).is_some_and(|v| v.pins.iter().any(|(id, _)| *id == taken.pin)));
    // Gone with the editor, and so is the way to it.
    pty.send(CLOSE);
    pty.until("the question", |p| p.has("Save changes?"));
    pty.send(b"d");
    assert!(pty.wait(&mut child).success());
    pty.until("the terminal back", Pty::restored);
    assert_eq!((pty.term.editor_view(), pty.var(DOOR_VAR).last()), (None, Some(&"")));
    assert!(door.take(&take(1), Duration::from_secs(5)).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unsaved_changes_are_reported_for_the_tab() {
    const SAVE: &[u8] = b"\x1b[115;9u";
    const UNDO: &[u8] = b"\x1b[122;9u";
    let dir = dir("modified");
    let path = dir.join("a.txt");
    std::fs::write(&path, "one\n").unwrap();
    let mut pty = Pty::new();
    let mut child = pty.spawn(&path);
    pty.until("the first paint", |p| p.has("one"));
    pty.pump(100);
    assert!(pty.var("nyx_edit_modified").is_empty(), "unmodified at the start");
    // An edit sets it; more edits do not send it again.
    pty.send(b"a");
    pty.until("modified", |p| p.var("nyx_edit_modified") == ["1"]);
    pty.send(b"b");
    pty.until("the typing", |p| p.has("abone"));
    pty.pump(100);
    assert_eq!(pty.var("nyx_edit_modified"), ["1"]);
    // Saved: cleared.
    pty.send(SAVE);
    pty.until("saved", |p| p.var("nyx_edit_modified") == ["1", ""]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "abone\n");
    // Undone back to the saved text: cleared.
    pty.send(b"c");
    pty.until("modified again", |p| p.var("nyx_edit_modified") == ["1", "", "1"]);
    pty.send(UNDO);
    pty.until("undone", |p| p.var("nyx_edit_modified") == ["1", "", "1", ""]);
    // Reloaded from disk, losing the changes: cleared.
    pty.send(b"d");
    pty.until("modified again", |p| p.var("nyx_edit_modified").len() == 5);
    std::fs::write(&path, "theirs\n").unwrap();
    pty.send(SAVE);
    pty.until("the conflict", |p| p.has("File changed on disk"));
    pty.send(b"r");
    pty.until("reloaded", |p| p.has("theirs") && p.var("nyx_edit_modified").len() == 6);
    // Modified as it quits: cleared on leaving.
    pty.send(b"e");
    pty.until("modified again", |p| p.var("nyx_edit_modified").len() == 7);
    pty.send(CLOSE);
    pty.until("the question", |p| p.has("Save changes?"));
    pty.send(b"d");
    assert!(pty.wait(&mut child).success());
    pty.until("the terminal back", Pty::restored);
    assert_eq!(pty.var("nyx_edit_modified"), ["1", "", "1", "", "1", "", "1", ""]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn sighup_keeps_unsaved_changes_in_a_recovery_copy() {
    let dir = dir("hup");
    let path = dir.join("a.txt");
    let mut pty = Pty::new();
    let mut child = modified(&mut pty, &path);
    unsafe { libc::kill(child.id() as i32, libc::SIGHUP) };
    let status = pty.wait(&mut child);
    assert_eq!(std::os::unix::process::ExitStatusExt::signal(&status), None, "it ended itself");
    assert_eq!(status.code(), Some(128 + libc::SIGHUP));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\n", "the file is untouched");
    assert_eq!(std::fs::read_to_string(dir.join(".a.txt.nyx-recover")).unwrap(), "hello one\n");
    pty.until("the terminal back", Pty::restored);
    drop(pty);

    // The next open says where the copy is.
    let mut pty = Pty::new();
    let mut child = pty.spawn(&path);
    pty.until("the notice", |p| p.has(".a.txt.nyx-recover"));
    // Unmodified now: hanging up writes no other copy.
    unsafe { libc::kill(child.id() as i32, libc::SIGHUP) };
    pty.wait(&mut child);
    assert!(!dir.join(".a.txt.nyx-recover-2").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn closing_its_terminal_keeps_unsaved_changes_in_a_recovery_copy() {
    let dir = dir("close-pty");
    let path = dir.join("b.txt");
    let mut pty = Pty::new();
    let mut child = modified_in(&mut pty, &path, true);
    // The pane goes away: its terminal is closed under the editor.
    drop(pty);
    let status = wait(&mut child);
    assert!(!status.success());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\n");
    assert_eq!(std::fs::read_to_string(dir.join(".b.txt.nyx-recover")).unwrap(), "hello one\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn sigterm_restores_the_terminal() {
    let dir = dir("term");
    let path = dir.join("c.txt");
    std::fs::write(&path, "hello\n").unwrap();
    let mut pty = Pty::new();
    let mut child = pty.spawn(&path);
    pty.until("the first paint", |p| p.has("hello"));
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
    assert_eq!(pty.wait(&mut child).code(), Some(128 + libc::SIGTERM));
    pty.until("the terminal back", Pty::restored);
    // Nothing was changed: no copy.
    assert!(!dir.join(".c.txt.nyx-recover").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_drag_after_the_text_got_shorter_keeps_the_editor_running() {
    let dir = dir("drag");
    let path = dir.join("d.txt");
    std::fs::write(&path, "hello world\n").unwrap();
    let mut pty = Pty::new();
    let mut child = pty.spawn(&path);
    pty.until("the first paint", |p| p.has("hello"));
    pty.send(b"\x1b[<0;40;2M"); // press past the end of line 1, held
    pty.send(b"\x1b[97;9u\x7f"); // ⌘A, Backspace
    pty.send(b"\x1b[<32;3;2M"); // drag
    pty.send(b"x");
    pty.until("the typing", |p| p.screen().lines().nth(1).is_some_and(|l| l.contains('x')));
    assert!(child.try_wait().unwrap().is_none(), "the editor died:\n{}", pty.screen());
    pty.send(b"\x1b[0;40;2m");
    kill(&pty, &mut child);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Every signal that would end the editor unhandled (SIGINT from `kill
/// -INT` or a supervisor, SIGUSR1, SIGALRM, ...) keeps the unsaved changes
/// in a recovery copy and puts the terminal back, as SIGHUP does.
#[test]
fn ending_signals_keep_unsaved_changes_and_restore_the_terminal() {
    for (sig, name) in [(libc::SIGINT, "int"), (libc::SIGUSR1, "usr1"), (libc::SIGALRM, "alrm")] {
        let dir = dir(name);
        let path = dir.join("a.txt");
        let mut pty = Pty::new();
        let mut child = modified(&mut pty, &path);
        unsafe { libc::kill(child.id() as i32, sig) };
        let status = pty.wait(&mut child);
        assert_eq!(status.code(), Some(128 + sig), "signal {name}");
        assert_eq!(std::fs::read_to_string(dir.join(".a.txt.nyx-recover")).ok().as_deref(), Some("hello one\n"), "signal {name}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\n");
        pty.until("the terminal back", Pty::restored);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// A storm of resizes (SIGWINCH after SIGWINCH, sizes down to 1×1) while
/// typing: the editor keeps running, and once the storm ends the screen is
/// whole at the last size with all the typing in it.
#[test]
fn a_resize_storm_while_typing() {
    let dir = dir("storm");
    let path = dir.join("s.txt");
    std::fs::write(&path, "first line\nsecond line\n").unwrap();
    let mut pty = Pty::new();
    let mut child = pty.spawn(&path);
    pty.until("the first paint", |p| p.has("first line"));
    let mut seed = 7u64;
    for i in 0..300 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let (cols, rows) = (1 + (seed % 70) as u16, 1 + ((seed >> 8) % 20) as u16);
        let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
        unsafe { libc::ioctl(pty.master, libc::TIOCSWINSZ, &ws) };
        if i % 10 == 0 {
            pty.send(b"x");
        }
        pty.pump(1);
    }
    let ws = libc::winsize { ws_row: 10, ws_col: 60, ws_xpixel: 0, ws_ypixel: 0 };
    unsafe { libc::ioctl(pty.master, libc::TIOCSWINSZ, &ws) };
    pty.term.resize(60, 10);
    pty.send(b"\x1b[97;9u"); // ⌘A: something to redraw
    pty.send(b"\x1b"); // Esc
    pty.until("the typing at the last size", |p| p.has(&format!("{}first line", "x".repeat(30))));
    assert!(child.try_wait().unwrap().is_none(), "the editor died in the storm");
    let screen = pty.screen();
    let rows: Vec<&str> = screen.lines().collect();
    assert_eq!(rows.len(), 10);
    assert!(rows[9].contains("Ln 1"), "status row not on the last row:\n{screen}");
    kill(&pty, &mut child);
    std::fs::remove_dir_all(&dir).unwrap();
}
