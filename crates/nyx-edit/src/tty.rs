//! Running the editor on a terminal: raw mode, the modes it turns on,
//! reading input, resizes and the clipboard.

use std::io;
use std::os::fd::RawFd;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use crate::doc::Doc;
use crate::editor::{Editor, Options};
use crate::highlight;
use crate::input::Decoder;
use crate::view::Screen;

/// What `nyx edit` was asked to open.
#[derive(Clone, Debug)]
pub struct Args {
    pub path: PathBuf,
    /// Line (and column) to start at, from 1.
    pub line: Option<usize>,
    pub col: Option<usize>,
    pub opts: Options,
}

/// The window title saved on the terminal's title stack (XTWINOPS 22),
/// alternate screen, mouse reports (button motion, SGR), bracketed paste,
/// private mode 5522 and a blinking bar cursor; and back, the title taken
/// off the stack again (XTWINOPS 23). Mode 5522 tells NyX an editor runs
/// here that wants the Cmd keys NyX would otherwise act on (see
/// `TermMode::EDITOR` in nyx-vt).
const ENTER: &str = "\x1b[22;2t\x1b[?1049h\x1b[?1002h\x1b[?1006h\x1b[?2004h\x1b[?5522h\x1b[5 q";
const LEAVE: &str = "\x1b[?5522l\x1b[?2004l\x1b[?1006l\x1b[?1002l\x1b[0 q\x1b[?25h\x1b[?1049l\x1b[23;2t";

/// Edits a file on this process's terminal; returns the exit status.
pub fn run(args: Args) -> i32 {
    let tty = |fd| unsafe { libc::isatty(fd) == 1 };
    if !tty(0) || !tty(1) {
        eprintln!("nyx edit: needs a terminal");
        return 1;
    }
    run_on(0, 1, args, true)
}

/// Edits on the terminal at `input` / `output`. With `signals`, a resize
/// arrives as SIGWINCH; without (tests), the size is checked now and then.
pub fn run_on(input: RawFd, output: RawFd, args: Args, signals: bool) -> i32 {
    let doc = match Doc::open(&args.path) {
        Ok(doc) => doc,
        Err(err) => {
            eprintln!("nyx edit: {}: {err}", args.path.display());
            return 1;
        }
    };
    let mut ed = Editor::new(doc, args.opts.clone());
    let saved = match raw_mode(input) {
        Ok(saved) => saved,
        Err(err) => {
            eprintln!("nyx edit: {err}");
            return 1;
        }
    };
    *RESTORE.lock().unwrap_or_else(|e| e.into_inner()) = Some((input, output, saved, std::thread::current().id()));
    install_panic_hook();
    let winch = if signals { winch_pipe() } else { None };

    let mut screen = Screen::new(dir_label(&args.path));
    let (w, h) = size(output);
    ed.resize(w, h);
    if let Some(line) = args.line {
        ed.go_to(line, args.col);
    }
    let _ = write_all(output, ENTER.as_bytes());
    let code = event_loop(input, output, &mut ed, &mut screen, winch, signals);
    restore();
    code
}

fn event_loop(
    input: RawFd,
    output: RawFd,
    ed: &mut Editor,
    screen: &mut Screen,
    winch: Option<RawFd>,
    signals: bool,
) -> i32 {
    let mut decoder = Decoder::new();
    let mut out = Vec::with_capacity(1 << 16);
    let mut buf = vec![0u8; 1 << 16];
    let started = Instant::now();
    let colours = ed.lang.syntax.is_some() && ed.doc.bytes <= highlight::MAX_FILE_BYTES;
    let mut ready = ed.hl.ready();
    let mut more = true;
    let mut shown_title = String::new();
    loop {
        out.clear();
        screen.draw(ed, &mut out);
        let title = window_title(ed);
        if title != shown_title {
            out.extend_from_slice(format!("\x1b]2;{title}\x07").as_bytes());
            shown_title = title;
        }
        if let Some(text) = ed.clipboard.take() {
            copy(&text, &mut out);
        }
        if !out.is_empty() && write_all(output, &out).is_err() {
            return 1;
        }
        if ed.quit {
            return 0;
        }
        // Wait for input; meanwhile finish an Esc, watch for the syntax
        // set to load, or colour more of the file.
        let loading = colours && !ready && started.elapsed() < Duration::from_secs(10);
        let timeout = if decoder.has_pending() {
            25
        } else if loading {
            10
        } else if ready && more {
            0
        } else if !signals {
            50
        } else {
            -1
        };
        let mut fds = [
            libc::pollfd { fd: input, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: winch.unwrap_or(-1), events: libc::POLLIN, revents: 0 },
        ];
        let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) };
        if n < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return 1;
        }
        let now = Instant::now();
        let resized = if fds[1].revents & libc::POLLIN != 0 {
            if let Some(fd) = winch {
                let mut drain = [0u8; 64];
                unsafe { libc::read(fd, drain.as_mut_ptr().cast(), drain.len()) };
            }
            true
        } else {
            !signals
        };
        if resized {
            let (w, h) = size(output);
            if (w, h) != (ed.width, ed.height) {
                ed.resize(w, h);
                screen.invalidate();
            }
        }
        if fds[0].revents & (libc::POLLIN | libc::POLLHUP) != 0 {
            let got = unsafe { libc::read(input, buf.as_mut_ptr().cast(), buf.len()) };
            if got <= 0 {
                if got < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                // The terminal went away.
                return 1;
            }
            for event in decoder.feed(&buf[..got as usize]) {
                ed.handle(event, now);
            }
            more = true;
            continue;
        }
        if n == 0 {
            if decoder.has_pending() {
                for event in decoder.flush() {
                    ed.handle(event, now);
                }
            }
            if colours && !ready {
                ready = ed.hl.ready();
            } else if ready && more {
                more = ed.hl.work(&ed.doc.rope, Duration::from_millis(4));
            }
        }
    }
}

/// The window title (OSC 2): the file's name, after a dot while it has
/// unsaved changes. NyX names the tab with it.
pub fn window_title(ed: &Editor) -> String {
    let name: String = ed.doc.file_name().chars().filter(|c| !c.is_control()).collect();
    if ed.modified() { format!("● {name}") } else { name }
}

/// OSC 52 to the terminal; outside NyX also pbcopy, as not every terminal
/// takes OSC 52.
fn copy(text: &str, out: &mut Vec<u8>) {
    out.extend_from_slice(b"\x1b]52;c;");
    out.extend_from_slice(base64(text.as_bytes()).as_bytes());
    out.push(0x07);
    if std::env::var_os("TERM_PROGRAM").is_some_and(|t| t == "nyx") {
        return;
    }
    use std::io::Write;
    use std::process::{Command, Stdio};
    if let Ok(mut child) = Command::new("/usr/bin/pbcopy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
    }
}

pub fn base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The file's directory as the title shows it: absolute, home as `~`.
fn dir_label(path: &Path) -> String {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| path.to_path_buf())
    };
    let Some(dir) = abs.parent() else {
        return String::new();
    };
    let dir = dir.to_string_lossy().into_owned();
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && dir == home => "~".into(),
        Ok(home) if !home.is_empty() && dir.starts_with(&format!("{home}/")) => format!("~{}", &dir[home.len()..]),
        _ => dir,
    }
}

fn size(fd: RawFd) -> (usize, usize) {
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    if unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut ws) } == 0 && ws.ws_col > 0 && ws.ws_row > 0 {
        (ws.ws_col as usize, ws.ws_row as usize)
    } else {
        (80, 24)
    }
}

fn write_all(fd: RawFd, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        let n = unsafe { libc::write(fd, bytes.as_ptr().cast(), bytes.len()) };
        if n < 0 {
            let err = io::Error::last_os_error();
            match err.kind() {
                io::ErrorKind::Interrupted => continue,
                io::ErrorKind::WouldBlock => {
                    let mut p = libc::pollfd { fd, events: libc::POLLOUT, revents: 0 };
                    unsafe { libc::poll(&mut p, 1, 100) };
                    continue;
                }
                _ => return Err(err),
            }
        }
        bytes = &bytes[n as usize..];
    }
    Ok(())
}

fn raw_mode(fd: RawFd) -> io::Result<libc::termios> {
    let mut saved: libc::termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(fd, &mut saved) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut raw = saved;
    unsafe { libc::cfmakeraw(&mut raw) };
    raw.c_cc[libc::VMIN] = 1;
    raw.c_cc[libc::VTIME] = 0;
    if unsafe { libc::tcsetattr(fd, libc::TCSAFLUSH, &raw) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(saved)
}

/// The terminal to put back as it was: input fd, output fd, settings,
/// and the thread running the editor.
static RESTORE: Mutex<Option<(RawFd, RawFd, libc::termios, std::thread::ThreadId)>> = Mutex::new(None);

fn restore() {
    let taken = {
        let mut guard = RESTORE.lock().unwrap_or_else(|e| e.into_inner());
        // Only the editor's own thread puts the terminal back.
        if guard.as_ref().is_some_and(|r| r.3 != std::thread::current().id()) {
            return;
        }
        guard.take()
    };
    if let Some((input, output, saved, _)) = taken {
        let _ = write_all(output, LEAVE.as_bytes());
        unsafe { libc::tcsetattr(input, libc::TCSANOW, &saved) };
    }
}

fn install_panic_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore();
            previous(info);
        }));
    });
}

static WINCH_WRITE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_winch(_: libc::c_int) {
    let fd = WINCH_WRITE.load(Ordering::Relaxed);
    if fd >= 0 {
        let b = 1u8;
        unsafe { libc::write(fd, (&b as *const u8).cast(), 1) };
    }
}

/// A pipe that gets a byte on every SIGWINCH; its read end.
fn winch_pipe() -> Option<RawFd> {
    let mut fds = [0; 2];
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return None;
    }
    for fd in fds {
        unsafe {
            libc::fcntl(fd, libc::F_SETFL, libc::fcntl(fd, libc::F_GETFL) | libc::O_NONBLOCK);
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
    }
    WINCH_WRITE.store(fds[1], Ordering::Relaxed);
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_winch as *const () as usize;
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(libc::SIGWINCH, &action, std::ptr::null_mut());
    }
    Some(fds[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_rfc() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn announce_is_part_of_enter_and_leave() {
        assert!(ENTER.contains("\x1b[?5522h"));
        assert!(LEAVE.contains("\x1b[?5522l"));
        // The title is saved first and put back last.
        assert!(ENTER.starts_with("\x1b[22;2t"));
        assert!(LEAVE.ends_with("\x1b[23;2t"));
    }

    #[test]
    fn title_is_the_file_name_marked_while_modified() {
        let doc = Doc::open(Path::new("/nonexistent/dir/a\x07b.rs")).unwrap();
        let mut ed = Editor::new(doc, Options::default());
        assert_eq!(window_title(&ed), "ab.rs");
        ed.handle(crate::input::Event::Paste("x".into()), Instant::now());
        assert_eq!(window_title(&ed), "● ab.rs");
    }
}
