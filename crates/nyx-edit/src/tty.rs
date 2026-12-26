//! Running the editor on a terminal: raw mode, the modes it turns on,
//! reading input, resizes and the clipboard.

use std::io;
use std::os::fd::RawFd;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use crate::doc::Doc;
use crate::editor::{Editor, OSC52_LIMIT, Options, Tone};
use crate::highlight;
use crate::input::Decoder;
use crate::pointing::{DOOR_VAR, Teller};
use crate::recover;
use crate::reviewed::{self, Reviewed, Said, Show};
use crate::view::Screen;

/// What `nyx edit` was asked to open.
#[derive(Clone, Debug)]
pub struct Args {
    pub path: PathBuf,
    /// Line (and column) to start at, from 1.
    pub line: Option<usize>,
    pub col: Option<usize>,
    /// Lines to start at and mark, if they are what was reviewed.
    pub reviewed: Option<Reviewed>,
    pub opts: Options,
}

/// The window title saved on the terminal's title stack (XTWINOPS 22),
/// alternate screen, mouse reports (button motion, SGR), bracketed paste,
/// focus reports (to look at the file on disk when the pane gets focus),
/// private mode 5522 and a blinking bar cursor; and back, the title taken
/// off the stack again (XTWINOPS 23). Mode 5522 tells NyX an editor runs
/// here that wants the Cmd keys NyX would otherwise act on (see
/// `TermMode::EDITOR` in nyx-vt); it is set once on the alternate screen
/// and cleared before leaving it (leaving clears it in NyX anyway). The
/// `ASKING` variable is cleared last, once the mode is gone.
const ENTER: &str = "\x1b[22;2t\x1b[?1049h\x1b[?1002h\x1b[?1006h\x1b[?2004h\x1b[?1004h\x1b[?5522h\x1b[5 q";
const LEAVE: &str = "\x1b[?5522l\x1b[?1004l\x1b[?2004l\x1b[?1006l\x1b[?1002l\x1b[0 q\x1b[?25h\x1b[?1049l\x1b]1337;SetUserVar=nyx_edit_asking=\x07\x1b]1337;SetUserVar=nyx_edit_modified=\x07\x1b]1337;SetUserVar=nyx_edit_reviewed=\x07\x1b]1337;SetUserVar=nyx_edit_file=\x07\x1b]1337;SetUserVar=nyx_edit_ask=\x07\x1b[23;2t";

/// The user variable (OSC 1337 SetUserVar) set while the editor asks
/// whether to save before closing, and cleared when it stops asking
/// without quitting: NyX, closing the pane, waits for the answer, and
/// gives up the close when the question is cancelled.
const ASKING: &str = "\x1b]1337;SetUserVar=nyx_edit_asking=MQ==\x07";
const NOT_ASKING: &str = "\x1b]1337;SetUserVar=nyx_edit_asking=\x07";

/// The user variable set while the file has unsaved changes (as the title's
/// dot), and cleared when it has none again: saved, undone back to the
/// saved text, reloaded, or the editor leaving. NyX marks the tab with it.
const MODIFIED: &str = "\x1b]1337;SetUserVar=nyx_edit_modified=MQ==\x07";
const NOT_MODIFIED: &str = "\x1b]1337;SetUserVar=nyx_edit_modified=\x07";

/// What to send for `MODIFIED`, if anything: only when `now` differs from
/// what was `sent` last.
fn modified_var(sent: bool, now: bool) -> Option<&'static str> {
    (sent != now).then_some(if now { MODIFIED } else { NOT_MODIFIED })
}

/// The user variables that tell NyX the file open (its absolute path, set
/// at the start and cleared on leaving) and the cursor (`LINE:COL`, from
/// 1, the column in characters), so the session can open it again there.
/// The cursor is reported once it has rested for `POS_REST`, and as the
/// editor quits.
const FILE_VAR: &str = "nyx_edit_file";
const POS_VAR: &str = "nyx_edit_pos";
const POS_REST: Duration = Duration::from_millis(500);

/// OSC 1337 SetUserVar for `name`, its value in base64.
pub(crate) fn user_var(name: &str, value: &[u8]) -> String {
    format!("\x1b]1337;SetUserVar={name}={}\x07", base64(value))
}

/// The file's absolute path, as reported in `FILE_VAR`.
pub(crate) fn absolute(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| path.to_path_buf())
        }
    })
}

/// The cursor as `POS_VAR` reports it.
pub fn position(ed: &Editor) -> (usize, usize) {
    let rope = &ed.doc.rope;
    let line = rope.char_to_line(ed.sel.head);
    (line + 1, ed.sel.head - rope.line_to_char(line) + 1)
}

/// How often the file on disk is looked at (a stat).
const DISK_LOOK: Duration = Duration::from_secs(1);

/// How long a bracketed paste may go without bytes before it is taken as
/// ended: one whose end marker never comes would hold every key after it.
const PASTE_STALL: Duration = Duration::from_secs(3);

/// Inside NyX, where OSC 52 is the only way to the clipboard.
fn inside_nyx() -> bool {
    std::env::var_os("TERM_PROGRAM").is_some_and(|t| t == "nyx")
}

const PBCOPY: &str = "/usr/bin/pbcopy";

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
    let mut opts = args.opts.clone();
    // Outside NyX pbcopy takes a copy of any size.
    if !inside_nyx() && Path::new(PBCOPY).exists() {
        opts.clipboard_limit = None;
    }
    // NyX sends a wheel report per row of trackpad travel (three per notch).
    if inside_nyx() {
        opts.wheel_rows.get_or_insert(1);
    }
    let mut ed = Editor::new(doc, opts);
    if let Some(notice) = recover::notice(&args.path) {
        ed.set_message(notice, Tone::Info);
    }
    let saved = match raw_mode(input) {
        Ok(saved) => saved,
        Err(err) => {
            eprintln!("nyx edit: {err}");
            return 1;
        }
    };
    *RESTORE.lock().unwrap_or_else(|e| e.into_inner()) = Some((input, output, saved, std::thread::current().id()));
    install_panic_hook();
    let winch = if signals { signal_pipe() } else { None };

    let mut screen = Screen::new(dir_label(&args.path));
    let (w, h) = size(output);
    ed.resize(w, h);
    if let Some(line) = args.line {
        ed.go_to(line, args.col);
    }
    if let Some(lines) = args.reviewed {
        ed.show(Show::Lines(lines));
    }
    let _ = write_all(output, ENTER.as_bytes());
    {
        use std::os::unix::ffi::OsStrExt;
        let file = absolute(&args.path);
        let _ = write_all(output, user_var(FILE_VAR, file.as_os_str().as_bytes()).as_bytes());
    }
    // Only NyX points at the text.
    let mut teller = inside_nyx().then(Teller::new);
    if let Some(door) = teller.as_ref().and_then(Teller::door) {
        let _ = write_all(output, user_var(DOOR_VAR, door.as_bytes()).as_bytes());
    }
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        event_loop(input, output, &mut ed, &mut screen, teller.as_mut(), winch, signals)
    }));
    match run {
        Ok(code) => {
            restore();
            code
        }
        Err(panic) => {
            // The panic hook has put the terminal back; the unsaved changes
            // go to a recovery copy before the panic goes on.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| hung_up(&ed, 101)));
            restore();
            std::panic::resume_unwind(panic)
        }
    }
}

fn event_loop(
    input: RawFd,
    output: RawFd,
    ed: &mut Editor,
    screen: &mut Screen,
    mut teller: Option<&mut Teller>,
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
    let mut asking = false;
    // NyX starts from not modified.
    let mut modified = false;
    // What was last told of the lines of a review.
    let mut said: Option<Said> = None;
    // The cursor as last reported, and when it last moved.
    let mut reported = (0, 0);
    let mut moved = started;
    // When the file on disk was last looked at.
    let mut looked = Instant::now();
    // The editor may show something else than the last frame: only then
    // is a frame composed.
    let mut dirty = true;
    loop {
        out.clear();
        if dirty {
            screen.draw(ed, &mut out);
            if let Some(teller) = &mut teller {
                teller.tell(ed, &mut out);
            }
            dirty = false;
        }
        let pos = position(ed);
        let resting = Instant::now().duration_since(moved) >= POS_REST;
        if pos != reported && (resting || ed.quit) {
            out.extend_from_slice(user_var(POS_VAR, format!("{}:{}", pos.0, pos.1).as_bytes()).as_bytes());
            reported = pos;
        }
        let title = window_title(ed);
        if title != shown_title {
            out.extend_from_slice(format!("\x1b]2;{title}\x07").as_bytes());
            shown_title = title;
        }
        if let Some(var) = modified_var(modified, ed.modified()) {
            out.extend_from_slice(var.as_bytes());
            modified = !modified;
        }
        if said != ed.said() {
            said = ed.said();
            let said = said.map(|s| s.to_string()).unwrap_or_default();
            out.extend_from_slice(user_var(reviewed::VAR, said.as_bytes()).as_bytes());
        }
        // Quitting after the question leaves it set: the pane closes.
        if !ed.quit && asking != ed.asking() {
            asking = !asking;
            out.extend_from_slice(if asking { ASKING } else { NOT_ASKING }.as_bytes());
        }
        if let Some(text) = ed.clipboard.take() {
            copy(&text, &mut out);
        }
        if !out.is_empty() && write_all(output, &out).is_err() {
            return hung_up(ed, 1);
        }
        if ed.quit {
            return 0;
        }
        // Wait for input; meanwhile finish an Esc, watch for the syntax
        // set to load, or colour more of the file.
        let loading = colours && !ready && started.elapsed() < Duration::from_secs(10);
        // Wake to report the cursor once it has rested.
        let rest = (position(ed) != reported)
            .then(|| POS_REST.saturating_sub(moved.elapsed()).as_millis().max(1) as i32);
        let timeout = if decoder.in_paste() {
            PASTE_STALL.saturating_sub(moved.elapsed()).as_millis() as i32 + 1
        } else if decoder.has_pending() {
            25
        } else if loading {
            10
        } else if ready && more {
            // While the highlighter's thread parses, look for its lines
            // every millisecond; input still wakes at once.
            if ed.hl.waiting() { 1 } else { 0 }
        } else if !signals {
            50
        } else {
            // Once a second, to look at the file on disk.
            DISK_LOOK.saturating_sub(looked.elapsed()).as_millis() as i32 + 1
        };
        let timeout = match rest {
            Some(rest) if timeout < 0 || rest < timeout => rest,
            _ => timeout,
        };
        let mut fds = [
            libc::pollfd { fd: input, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: winch.unwrap_or(-1), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: teller.as_ref().map_or(-1, |t| t.fd()), events: libc::POLLIN, revents: 0 },
        ];
        let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        if n < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return 1;
        }
        let now = Instant::now();
        if now.duration_since(looked) >= DISK_LOOK {
            looked = now;
            let before = shown_state(ed);
            ed.check_disk();
            dirty |= shown_state(ed) != before;
        }
        let resized = if fds[1].revents & libc::POLLIN != 0 {
            let mut got = [0u8; 64];
            let n = winch.map_or(0, |fd| unsafe { libc::read(fd, got.as_mut_ptr().cast(), got.len()) });
            // Hung up or told to end: keep unsaved changes, then go.
            if let Some(&sig) = got[..n.max(0) as usize].iter().find(|&&b| i32::from(b) != libc::SIGWINCH) {
                return hung_up(ed, 128 + i32::from(sig));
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
                dirty = true;
            }
        }
        if fds[2].revents & libc::POLLIN != 0 {
            dirty |= teller.as_mut().is_some_and(|t| t.serve(ed));
        }
        if fds[0].revents & (libc::POLLERR | libc::POLLNVAL) != 0 && fds[0].revents & libc::POLLIN == 0 {
            return hung_up(ed, 1);
        }
        if fds[0].revents & (libc::POLLIN | libc::POLLHUP) != 0 {
            let got = unsafe { libc::read(input, buf.as_mut_ptr().cast(), buf.len()) };
            if got <= 0 {
                if got < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                // The terminal went away.
                return hung_up(ed, 1);
            }
            for event in decoder.feed(&buf[..got as usize]) {
                ed.handle(event, now);
            }
            // Whatever else is queued already goes in before the frame
            // (several wheel reports make one scroll), for a while: a
            // flood still shows a frame now and then.
            let mut taken = got as usize;
            while taken < DRAIN_BYTES && now.elapsed() < DRAIN_TIME {
                let mut p = libc::pollfd { fd: input, events: libc::POLLIN, revents: 0 };
                if unsafe { libc::poll(&mut p, 1, 0) } <= 0 || p.revents & libc::POLLIN == 0 {
                    break;
                }
                let got = unsafe { libc::read(input, buf.as_mut_ptr().cast(), buf.len()) };
                if got <= 0 {
                    // Seen again by the next poll.
                    break;
                }
                taken += got as usize;
                let at = Instant::now();
                for event in decoder.feed(&buf[..got as usize]) {
                    ed.handle(event, at);
                }
            }
            moved = Instant::now();
            more = true;
            dirty = true;
            continue;
        }
        if n == 0 {
            if decoder.in_paste() && moved.elapsed() >= PASTE_STALL {
                for event in decoder.end_paste() {
                    ed.handle(event, now);
                    dirty = true;
                }
            }
            if decoder.has_pending() {
                for event in decoder.flush() {
                    ed.handle(event, now);
                    dirty = true;
                }
            }
            if colours && !ready {
                ready = ed.hl.ready();
                dirty |= ready;
            } else if ready && more {
                // Lines before the first not yet coloured are done: only
                // colouring at or before the last line in view shows, and
                // only once the background has got further.
                let done = ed.hl.highlighted_lines();
                let in_view = done <= ed.top + ed.text_rows();
                more = ed.hl.work(&ed.doc.rope, Duration::ZERO);
                dirty |= in_view && ed.hl.highlighted_lines() != done;
            }
        }
    }
}

/// How much queued input is read in before a frame is drawn.
const DRAIN_BYTES: usize = 1 << 20;
const DRAIN_TIME: Duration = Duration::from_millis(4);

/// What the 1-second look at the file on disk can change on screen.
fn shown_state(ed: &Editor) -> (u64, Option<crate::editor::DiskNote>, Option<(String, Tone)>, bool, bool) {
    (ed.version, ed.disk_note, ed.message.clone(), ed.modified(), ed.doc.new_file)
}

/// The terminal went away, a signal ends the editor or it panicked:
/// unsaved changes go to a recovery copy (see `recover`); returns `code`.
fn hung_up(ed: &Editor, code: i32) -> i32 {
    if ed.modified() {
        match recover::write(&ed.doc) {
            Ok(path) => eprintln!("nyx edit: unsaved changes kept in {}", path.display()),
            Err(err) => eprintln!("nyx edit: cannot keep unsaved changes: {err}"),
        }
    }
    code
}

/// The window title (OSC 2): the file's name, after a dot while it has
/// unsaved changes. NyX names the tab with it.
pub fn window_title(ed: &Editor) -> String {
    let name: String = ed.doc.file_name().chars().filter(|c| !c.is_control()).collect();
    if ed.modified() { format!("● {name}") } else { name }
}

/// OSC 52 to the terminal; outside NyX also pbcopy, as not every terminal
/// takes OSC 52 (nor one over `OSC52_LIMIT`, which is then left out). The
/// editor refuses a copy NyX cannot take (`Options::clipboard_limit`).
fn copy(text: &str, out: &mut Vec<u8>) {
    copy_for(text, out, inside_nyx());
}

/// `copy`, inside NyX or not as `nyx` says.
pub fn copy_for(text: &str, out: &mut Vec<u8>, nyx: bool) {
    if nyx || crate::editor::base64_len(text.len()) <= OSC52_LIMIT {
        out.extend_from_slice(b"\x1b]52;c;");
        out.extend_from_slice(base64(text.as_bytes()).as_bytes());
        out.push(0x07);
    }
    if nyx {
        return;
    }
    use std::io::Write;
    use std::process::{Command, Stdio};
    if let Ok(mut child) = Command::new(PBCOPY)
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
    // TCSANOW, not TCSAFLUSH: keys typed while the editor starts are kept.
    if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &raw) } != 0 {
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

static SIGNAL_WRITE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_signal(sig: libc::c_int) {
    let fd = SIGNAL_WRITE.load(Ordering::Relaxed);
    if fd >= 0 {
        let b = sig as u8;
        unsafe { libc::write(fd, (&b as *const u8).cast(), 1) };
    }
}

/// Signals that end the editor unless handled: each keeps the unsaved
/// changes in a recovery copy, then ends it.
const ENDING: [libc::c_int; 10] = [
    libc::SIGHUP,
    libc::SIGINT,
    libc::SIGQUIT,
    libc::SIGTERM,
    libc::SIGUSR1,
    libc::SIGUSR2,
    libc::SIGALRM,
    libc::SIGVTALRM,
    libc::SIGPROF,
    libc::SIGXCPU,
];

/// A pipe that gets the signal's number for every SIGWINCH and every
/// `ENDING` signal; its read end. The event loop acts on them. SIGXFSZ is
/// ignored: a write past the file size limit then fails, and the save says
/// so, rather than ending the editor.
fn signal_pipe() -> Option<RawFd> {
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
    SIGNAL_WRITE.store(fds[1], Ordering::Relaxed);
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_signal as *const () as usize;
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask);
        for sig in std::iter::once(libc::SIGWINCH).chain(ENDING) {
            libc::sigaction(sig, &action, std::ptr::null_mut());
        }
        libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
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
        // On the alternate screen only: set after entering it, cleared
        // before leaving it; the question's variable cleared after both.
        assert!(ENTER.find("?5522h") > ENTER.find("?1049h"));
        assert!(LEAVE.find("?5522l") < LEAVE.find("?1049l"));
        assert!(LEAVE.find(NOT_ASKING) > LEAVE.find("?1049l"));
        assert!(LEAVE.find(NOT_MODIFIED) > LEAVE.find("?1049l"));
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

    #[test]
    fn modified_is_sent_only_when_it_changes() {
        assert_eq!(modified_var(false, false), None);
        assert_eq!(modified_var(true, true), None);
        assert_eq!(modified_var(false, true), Some(MODIFIED));
        assert_eq!(modified_var(true, false), Some(NOT_MODIFIED));
        assert_eq!(MODIFIED, user_var("nyx_edit_modified", b"1"));
        assert_eq!(NOT_MODIFIED, user_var("nyx_edit_modified", b""));
    }
}
