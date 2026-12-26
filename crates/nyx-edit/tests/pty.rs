//! The editor on a real pseudo-terminal: keys in as NyX sends them, the
//! screen read back through nyx-vt's terminal model.

use std::os::fd::RawFd;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use nyx_edit::reviewed::{Reviewed, Show, digest};
use nyx_edit::tty::{self, Args};

struct Pty {
    master: RawFd,
    term: nyx_vt::Terminal,
}

impl Pty {
    fn send(&self, bytes: &[u8]) {
        let n = unsafe { libc::write(self.master, bytes.as_ptr().cast(), bytes.len()) };
        assert_eq!(n, bytes.len() as isize);
    }

    /// Reads what the editor writes until `done` holds for the screen.
    fn until(&mut self, what: &str, done: impl Fn(&Pty) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut buf = [0u8; 65536];
        while !done(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}; screen:\n{}", self.screen());
            let mut p = libc::pollfd { fd: self.master, events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut p, 1, 50) } > 0 {
                let n = unsafe { libc::read(self.master, buf.as_mut_ptr().cast(), buf.len()) };
                if n > 0 {
                    self.term.advance(&buf[..n as usize]);
                }
            }
        }
    }

    fn row(&self, y: usize) -> String {
        let mut s = String::new();
        for cell in self.term.viewport_row(y).cells() {
            if !cell.flags.contains(nyx_vt::Flags::WIDE_SPACER) {
                s.push(cell.ch);
            }
        }
        s.trim_end().to_string()
    }

    fn screen(&self) -> String {
        (0..self.term.lines()).map(|y| self.row(y)).collect::<Vec<_>>().join("\n")
    }

    fn has(&self, text: &str) -> bool {
        self.screen().contains(text)
    }
}

/// One editor at a time: the terminal to put back is the process's.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn open(cols: u16, rows: u16) -> (RawFd, RawFd) {
    let (mut master, mut slave) = (0, 0);
    let mut ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
    let r = unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &mut ws) };
    assert_eq!(r, 0);
    (master, slave)
}

#[test]
fn edits_saves_and_quits_on_a_pty() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("nyx-edit-pty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path: PathBuf = dir.join("main.rs");
    std::fs::write(&path, "fn main() {\n    let s = \"日本\";\n}\n").unwrap();

    let (master, slave) = open(60, 12);
    let args = Args { path: path.clone(), line: Some(2), col: Some(5), reviewed: None, opts: Default::default() };
    let editor = thread::spawn(move || tty::run_on(slave, slave, args, false));
    let mut pty = Pty { master, term: nyx_vt::Terminal::new(60, 12, nyx_vt::Config::default()) };
    // A title from before the editor, put back when it leaves.
    pty.term.advance(b"\x1b]2;shell\x07");

    pty.until("the first paint", |p| p.has("Ln 2, Col 5"));
    pty.until("the title", |p| p.term.title() == Some("main.rs"));
    assert!(pty.term.mode().contains(nyx_vt::TermMode::EDITOR), "the editor announces itself");
    assert!(pty.term.mode().contains(nyx_vt::TermMode::ALT_SCREEN));
    assert!(pty.term.mode().contains(nyx_vt::TermMode::BRACKETED_PASTE));
    assert!(pty.row(0).contains("main.rs") && pty.row(0).ends_with("Rust"), "{}", pty.row(0));
    assert_eq!(pty.row(2), "   2      let s = \"日本\";");
    let c = pty.term.cursor();
    assert_eq!((c.line, c.col), (2, 10));
    assert_eq!(c.shape, nyx_vt::CursorShape::Beam);

    // Colours arrive once the syntax set has loaded: `let` is violet.
    pty.until("highlighting", |p| p.term.viewport_row(2).cells()[10].fg == nyx_vt::Color::rgb(0xB7, 0x9C, 0xFF));

    // Typing, a paste and Cmd+S as NyX sends them.
    pty.send(b"mut ");
    pty.send(b"\x1b[200~// pasted\r\n\x1b[201~");
    pty.until("the modified title", |p| p.term.title() == Some("● main.rs"));
    pty.send(b"\x1b[115;9u");
    pty.until("the save", |p| p.has("Saved"));
    pty.until("the saved title", |p| p.term.title() == Some("main.rs"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "fn main() {\n    mut // pasted\nlet s = \"日本\";\n}\n");

    // Find: Cmd+F, a query, the count.
    pty.send(b"\x1b[102;9u");
    pty.send("日".as_bytes());
    pty.until("find", |p| p.row(11).contains("Find  日") && p.row(11).ends_with("1 of 1"));
    pty.send(b"\x1b");
    pty.until("find to close", |p| p.row(11).contains("Ln 3"));

    // Cmd+Z twice and Cmd+W asks, D discards.
    pty.send(b"\x1b[122;9u\x1b[122;9u\x1b[119;9u");
    pty.until("the question", |p| p.has("Save changes?"));
    pty.send(b"d");
    assert_eq!(editor.join().unwrap(), 0);
    // The terminal is as it was: no announcement, main screen.
    pty.until("the editor to leave", |p| !p.term.mode().contains(nyx_vt::TermMode::EDITOR));
    assert!(!pty.term.mode().contains(nyx_vt::TermMode::ALT_SCREEN));
    assert_eq!(pty.term.title(), Some("shell"), "the title from before is back");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "fn main() {\n    mut // pasted\nlet s = \"日本\";\n}\n");

    unsafe {
        libc::close(master);
        libc::close(slave);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// The lines of a review, asked for at the start and then through the
/// terminal: marked where they say what was reviewed, and only there.
#[test]
fn shows_the_lines_of_a_review_on_a_pty() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("nyx-edit-pty-review-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path: PathBuf = dir.join("notes.txt");
    const TEXT: &str = "one\ntwo\nthree\ntwo\n";
    std::fs::write(&path, TEXT).unwrap();
    let asked = |line, text: &str| Reviewed { start: line, end: line, digest: digest([text]) };
    let marked = |p: &Pty| (1..11).filter(|y| p.term.viewport_row(*y).cells()[0].ch == '▎').collect::<Vec<_>>();

    let (master, slave) = open(60, 12);
    let args = Args { path: path.clone(), line: None, col: None, reviewed: Some(asked(4, "two")), opts: Default::default() };
    let editor = thread::spawn(move || tty::run_on(slave, slave, args, false));
    let mut pty = Pty { master, term: nyx_vt::Terminal::new(60, 12, nyx_vt::Config::default()) };
    pty.until("the mark at the start", |p| p.has("As reviewed"));
    assert_eq!(marked(&pty), [4], "not the same text on line 2");
    pty.send(Show::Lines(asked(2, "two")).sequence().as_bytes());
    pty.until("the other line", |p| marked(p) == [2]);
    pty.send(Show::Lines(asked(3, "two")).sequence().as_bytes());
    pty.until("the mismatch", |p| p.has("Not what was reviewed"));
    assert_eq!(marked(&pty), [0_usize; 0]);
    pty.send(b"\x1b[119;9u");
    assert_eq!(editor.join().unwrap(), 0, "nothing to save");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), TEXT);
    unsafe {
        libc::close(master);
        libc::close(slave);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// The file rewritten on disk while the editor runs: the screen follows,
/// then, with unsaved changes, a notice and the question on Cmd+S.
#[test]
fn follows_the_file_on_disk() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("nyx-edit-pty-disk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path: PathBuf = dir.join("notes.md");
    std::fs::write(&path, "first version\n").unwrap();

    let (master, slave) = open(60, 12);
    let args = Args { path: path.clone(), line: None, col: None, reviewed: None, opts: Default::default() };
    let editor = thread::spawn(move || tty::run_on(slave, slave, args, false));
    let mut pty = Pty { master, term: nyx_vt::Terminal::new(60, 12, nyx_vt::Config::default()) };
    pty.until("the first paint", |p| p.has("first version"));
    assert!(pty.term.mode().contains(nyx_vt::TermMode::FOCUS_IN_OUT), "focus reports are on");

    std::fs::write(&path, "second version, from another program\n").unwrap();
    pty.until("the reload", |p| p.has("second version") && p.has("Reloaded"));

    // Unsaved changes: the buffer stays, a notice shows.
    pty.send(b"!");
    pty.until("the typing", |p| p.has("!second"));
    std::fs::write(&path, "third version\n").unwrap();
    // Focus coming back looks at once.
    pty.send(b"\x1b[I");
    pty.until("the notice", |p| p.has("File changed on disk"));
    assert!(pty.has("!second version"));
    pty.send(b"\x1b[115;9u");
    pty.until("the question", |p| p.has("(O) overwrite"));
    pty.send(b"o");
    pty.until("the save", |p| p.has("Saved"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "!second version, from another program\n");

    pty.send(b"\x1b[119;9u");
    assert_eq!(editor.join().unwrap(), 0);
    unsafe {
        libc::close(master);
        libc::close(slave);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
