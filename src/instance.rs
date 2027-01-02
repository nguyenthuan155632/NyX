//! One NyX per user: the running app holds a lock in its state directory
//! (next to the saved session) and listens on a Unix socket there, so `nyx
//! DIR` run in a shell asks it to open a window instead of starting a second
//! app that would restore, and then overwrite, the same session.
//!
//! The lock is an advisory `flock` on `nyx.lock`; the system drops it when
//! the process ends, however it ends. Whoever holds it owns the socket, so a
//! socket file left by a crash is simply replaced. A request is one
//! connection: the client writes it and shuts down its side, the app
//! answers `ok` or `error <reason>` and closes.
//!
//! Requests:
//!
//! - `nyx 1 open window` (or `tab`) and a newline, then the directory's
//!   bytes up to the end, nothing for the default directory. `nyx 1 open
//!   preview` and a newline, then a file's absolute path: a tab showing
//!   the file's preview (`nyx preview`).
//! - `nyx 1 segment <pane> <key>` and a newline, then the segment's text up
//!   to the end, nothing to clear it: sets a status segment of a pane, like
//!   `OSC 1337 SetUserVar=nyx_status_<key>` written by a program in it, but
//!   without sharing the pane's terminal with that program (a sequence
//!   written to the tty from another process can land inside one the
//!   program is writing, and both come out garbled). `<pane>` is the
//!   pane's `NYX_PANE`: `<app pid>:<pane id>`, so a shell that outlived
//!   its app (in tmux, say) cannot reach a pane of the next one. The client
//!   need not wait for the answer.
//! - `nyx 1 tabs` and a newline, nothing after it: lists the tabs of every
//!   window. The answer is `ok` and a newline, then a line per tab, windows
//!   from front to back and each window's tabs in tab bar order:
//!   `<window>\t<index>\t<selected>\t<title>\t<kind>\n`. `<window>` is the window's
//!   number (`NSWindow.windowNumber`, the CGWindowID other apps see),
//!   `<index>` the tab's place in the tab bar from 0, `<selected>` `1` for
//!   the window's active tab and `0` for the others, and `<title>` the text
//!   the tab bar shows for it (before any shortening), in UTF-8, with
//!   control characters (tabs and newlines among them) turned into spaces,
//!   and `<kind>` the tab's group, `session` or `file` (a field added
//!   after the first four, which keep their places). A window not on
//!   screen yet is left out.
//! - `nyx 1 tab <window> <index>` and a newline, nothing after it: makes tab
//!   `<index>` the active tab of window `<window>` (numbers as `tabs` gives
//!   them), as a click on it in the tab bar does. It does not bring the
//!   window to the front or focus it. An unknown window or tab is an error.
//! - `nyx 1 web <pane>` and a newline, then a JSON array of strings: the
//!   words after `nyx web`, for the web page the program in that pane
//!   drives (`["type","e4","two\nlines"]`). `<pane>` is the pane's
//!   `NYX_PANE`, as for `segment`; an app the pane does not belong to
//!   answers `ok` and an empty body. The body of the answer is the reply as
//!   `nyx web` prints it, or, when the reply is not known yet, `pending
//!   <ticket>` with a number: the client then asks for it with the words
//!   `["result","<ticket>"]`, over a new connection each time, until the
//!   body is something else. So no request waits for a page, and the
//!   others get their turn. After `<pane>` may come `sent=<ms>`, when the
//!   client sent it by the system's uptime clock (see `uptime`), and
//!   `timeout=<seconds>`, how long it waits for the reply: a command is not
//!   carried out once its client stopped waiting for this answer. And
//!   `session=<handle>`, once: the command is for the page of that session
//!   (see `swarm`) and never for the one the pane drives, also when the
//!   handle is good for nothing. The questions about its ticket need it too.
//! - `nyx 1 review <pane> sent=<ms>` and a newline, then a JSON object: a
//!   message of `nyx review`, which `nyx_review::wire` describes with its
//!   answers. An app the pane does not belong to answers as for `web`, and
//!   `sent` is the same as there: a message is not acted on once its client
//!   was told that NyX is busy, or gave up on the answer.
//! - `nyx 1 pilot <pane>` and a newline, then a JSON array of strings: the
//!   words after `nyx pilot`, `["point","p_…","label"]` or
//!   `["clear","p_…"]`, from an agent that was given the reference. `<pane>`
//!   is its `NYX_PANE`, and `sent=<ms>` may follow, as for `web`. The answer
//!   is `ok` and nothing more, or an error, which is the same for a reference
//!   that is unknown, over or another pane's. What counts is the reference,
//!   and that the process that sent it runs in the pane the reference was
//!   given to, which the system tells (see `pilot::sender`).
//! - `nyx 1 remote sent=<ms>` and a newline, then a JSON array of strings: the
//!   words of `nyx remote` (see `remote`). The answer to `["pair"]` begins with
//!   a ticket, and the client asks what became of it with `["wait","<ticket>"]`,
//!   over a new connection each time: a phone can pair for as long as it does.
//! - `nyx 1 agent <pane> <claude|codex> sent=<ms>` and a newline, then the JSON
//!   a hook of that agent was given; or `nyx 1 agent <pane> claude` and
//!   `{"result":"<id>"}`, which asks for the answer to a question. The body of
//!   the answer is empty, `pending <id>`, `gone`, or `decision`, a newline and
//!   what the hook has to print (see `agent`). As for `pilot`, the process that
//!   sent it has to run in that pane. With `shows=<pid>` before `sent`, a process
//!   that the server of Codex in the background started speaks for the Codex `pid`,
//!   which has to run in that pane. So does its status line, with
//!   `{"shown":{"session":"<id>",…}}`: which session is on the screen there. The
//!   status lines of both send `{"limits":[…]}`: how much of them is used.
//! - `nyx 1 council <pane|-> <command|tool|person|wake> length=<n> sent=<ms>` and a
//!   newline, then so many bytes of JSON: what an agent says to a Council, or the person
//!   does to one from a shell (see `council`). It alone may be longer than the others, is
//!   answered in a thread of its own, and may wait for news: its client does not close its
//!   end before it has the answer.
//!
//! The app answers `tabs` and `tab` once the event loop has done the work,
//! or with `error NyX is busy` when it has not within `ANSWER_WAIT`.

use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub mod agent;
pub mod council;
pub mod pilot;
pub mod remote;

const HEADER: &str = "nyx 1 open ";
const SEGMENT_HEADER: &str = "nyx 1 segment ";
const TABS_LINE: &str = "nyx 1 tabs";
const TAB_HEADER: &str = "nyx 1 tab ";
const WEB_HEADER: &str = "nyx 1 web ";
/// Longest answer a client reads; a list of a few hundred tabs is far
/// shorter.
const MAX_ANSWER: u64 = 1024 * 1024;
/// How long a request that needs the event loop waits for it. Shorter than
/// `IO_TIMEOUT`, so a client hears that the app is busy rather than giving
/// up on the answer.
pub const ANSWER_WAIT: Duration = Duration::from_secs(2);
/// The answer when the event loop is gone.
pub const QUITTING: &str = "NyX is quitting";
/// The answer when the event loop did not answer within `ANSWER_WAIT`.
pub const BUSY: &str = "NyX is busy";
/// Longest request accepted; a path is far shorter, and so is most text
/// typed into a page.
pub const MAX_REQUEST: usize = 64 * 1024;
// What `nyx review` takes for the longest message is one.
const _: () = assert!(nyx_review::limits::MAX_MESSAGE <= MAX_REQUEST);
/// Most bytes of segment text kept; the status bar shows far fewer
/// (`status::MAX_TEXT` characters).
pub const MAX_SEGMENT_TEXT: usize = 1024;
/// Longest `NYX_PANE` value: a pid, a colon and a pane id.
const MAX_PANE_REF: usize = 32;
/// Longest handle of a session: its name and its secret (see `swarm`).
pub const MAX_SESSION: usize = 80;
/// How long either side waits for the other to write.
const IO_TIMEOUT: Duration = Duration::from_secs(3);
// So `too_late` is also true of a client that gave up by itself.
const _: () = assert!(ANSWER_WAIT.as_millis() < IO_TIMEOUT.as_millis());

/// How long a read of a request sleeps before it looks again. macOS does not always
/// wake one up for the end of the request, when that comes just as the app takes the
/// connection: once in some ten thousand requests with several agents at work. The end
/// is there when it looks again. Else nobody got an answer for all of `IO_TIMEOUT`.
const LOOKS_AGAIN: Duration = Duration::from_millis(20);
/// How long a client waits for an app that holds the lock but is not
/// listening yet (it is starting up).
const STARTING_WAIT: Duration = Duration::from_secs(5);

/// Open a window, or a tab, with the shell in `dir` (the default directory
/// when `None`); with `preview`, a file tab in the front window showing
/// the preview of the file `dir` names (`nyx preview`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub dir: Option<PathBuf>,
    pub tab: bool,
    pub preview: bool,
}

/// Set (or, with empty text, clear) status segment `key` of a pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    /// The app the pane belongs to; others ignore the request.
    pub pid: u32,
    pub pane: u64,
    /// Checked like a user variable's key: `A-Z a-z 0-9 _ -`, at most
    /// `status::MAX_KEY` bytes.
    pub key: String,
    /// At most `MAX_SEGMENT_TEXT` bytes, not yet cleaned.
    pub text: String,
}

/// A command for the web page that the program in a pane drives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Web {
    /// The app the pane belongs to; others ignore the request.
    pub pid: u32,
    /// The terminal pane the command was run in, not the page's.
    pub pane: u64,
    /// The words after `nyx web`, never empty; or `result` and a ticket,
    /// asking for the reply to an earlier command.
    pub args: Vec<String>,
    /// The handle of the session it is for, as it was given: whether it names
    /// one is not known here.
    pub session: Option<String>,
    pub timing: Timing,
}

/// What a client says of the time of its command, if it does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timing {
    /// When it was sent, as `uptime` then gave it.
    pub sent: Option<Duration>,
    /// How long the client waits for the reply (`--timeout`).
    pub timeout: Option<Duration>,
}

/// The time since the Mac started, asleep or not counted: the same clock in
/// every process, and one that nobody sets.
pub fn uptime() -> Duration {
    let mut at = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: writes the time to `at`; left at zero should it fail.
    unsafe { libc::clock_gettime(libc::CLOCK_UPTIME_RAW, &mut at) };
    Duration::new(at.tv_sec.try_into().unwrap_or(0), at.tv_nsec.try_into().unwrap_or(0))
}

impl Web {
    /// It only asks for the reply to an earlier command.
    pub fn is_result(&self) -> bool {
        matches!(&self.args[..], [word, _] if word == "result")
    }
}

impl Timing {
    /// When it was sent, for `too_late`. `now` and `uptime` are the same
    /// moment, when the app took it from the socket: it may have waited
    /// there for its turn.
    pub fn asked(&self, now: Instant, uptime: Duration) -> Instant {
        let waited = self.sent.map_or(Duration::ZERO, |sent| uptime.saturating_sub(sent));
        now.checked_sub(waited).unwrap_or(now)
    }
}

/// `Timing::asked` for a request that only says when it was `sent`.
pub fn asked(sent: Option<Duration>, now: Instant, uptime: Duration) -> Instant {
    Timing { sent, timeout: None }.asked(now, uptime)
}

/// The tab a `tab` request makes its window's active tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectTab {
    /// Tab `index` of the window numbered `window`.
    At { window: i64, index: usize },
    /// The tab with this id (`nyx tabs`' sixth field), in any window: it
    /// stays the same tab while tabs move.
    Id(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Open(Open),
    Segment(Segment),
    /// List the tabs of every window.
    Tabs,
    SelectTab(SelectTab),
    Web(Web),
    Review(Box<nyx_review::wire::Message>),
    Pilot(pilot::Ask),
    Remote(remote::Ask),
    Agent(Box<agent::Ask>),
}

/// What the app makes of a request: the text after the `ok` line (empty
/// for most requests), or why it refused.
pub type Answer = Result<String, String>;

/// A tab as `tabs` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabEntry {
    /// The window's number (`NSWindow.windowNumber`).
    pub window: i64,
    /// Place in the tab bar, from 0.
    pub index: usize,
    /// The window's active tab.
    pub selected: bool,
    /// As the tab bar shows it, not yet cleaned.
    pub title: String,
    /// `session` or `file` (see `groups::Kind::name`).
    pub kind: &'static str,
    /// The tab's id, unique in the app while it runs.
    pub id: u64,
}

/// The `tabs` answer for `tabs`, in the order given: a line per tab.
pub fn format_tabs(tabs: &[TabEntry]) -> String {
    let mut out = String::new();
    for tab in tabs {
        let title: String = tab
            .title
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        out.push_str(&format!(
            "{}\t{}\t{}\t{title}\t{}\t{}\n",
            tab.window,
            tab.index,
            u8::from(tab.selected),
            tab.kind,
            tab.id
        ));
    }
    out
}

/// Whether whoever sent a request at `asked` was told `BUSY` by `now`, or is
/// about to be: a command carried out then would run although it is said to
/// have failed.
pub fn too_late(asked: Instant, now: Instant) -> bool {
    now.saturating_duration_since(asked) + Duration::from_millis(100) >= ANSWER_WAIT
}

/// Wait up to `limit` (`ANSWER_WAIT` in the app) for the event loop to
/// answer on `rx`.
pub fn wait_answer<T>(rx: &mpsc::Receiver<T>, limit: Duration) -> Result<T, String> {
    match rx.recv_timeout(limit) {
        Ok(answer) => Ok(answer),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(BUSY.into()),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(QUITTING.into()),
    }
}

/// `nyx 1 tab <window> <index>` or `nyx 1 tab id <id>` after its header.
fn decode_select_tab(args: &str) -> Result<SelectTab, String> {
    let (window, index) = args.split_once(' ').ok_or("no tab index")?;
    let digits = |s: &str| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit());
    if window == "id" {
        return index.parse().ok().filter(|_| digits(index)).map(SelectTab::Id).ok_or_else(|| "bad tab id".into());
    }
    if !digits(window) {
        return Err("bad window number".into());
    }
    if !digits(index) {
        return Err("bad tab index".into());
    }
    Ok(SelectTab::At {
        window: window.parse().map_err(|_| "bad window number")?,
        index: index.parse().map_err(|_| "bad tab index")?,
    })
}

pub fn encode_select_tab(select: SelectTab) -> Vec<u8> {
    match select {
        SelectTab::At { window, index } => format!("{TAB_HEADER}{window} {index}\n").into_bytes(),
        SelectTab::Id(id) => format!("{TAB_HEADER}id {id}\n").into_bytes(),
    }
}

pub fn encode_tabs() -> Vec<u8> {
    format!("{TABS_LINE}\n").into_bytes()
}

/// `NYX_PANE` for pane `pane` of this process.
pub fn pane_ref(pane: u64) -> String {
    format!("{}:{pane}", std::process::id())
}

fn parse_pane_ref(text: &str) -> Option<(u32, u64)> {
    let (pid, pane) = text.split_once(':')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (digits(pid) && digits(pane)).then_some(())?;
    Some((pid.parse().ok()?, pane.parse().ok()?))
}

/// A segment key as `status::Segments` takes it.
pub fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= crate::status::MAX_KEY
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The segment request for `pane` (a `NYX_PANE` value). `None` when the
/// pane reference or key could not be read back.
pub fn encode_segment(pane: &str, key: &str, text: &[u8]) -> Option<Vec<u8>> {
    if parse_pane_ref(pane).is_none() || !valid_key(key) {
        return None;
    }
    let mut out = format!("{SEGMENT_HEADER}{pane} {key}\n").into_bytes();
    out.extend_from_slice(&text[..text.len().min(MAX_SEGMENT_TEXT)]);
    Some(out)
}

/// What can stand in a request as the handle of a session.
fn valid_session(handle: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-';
    !handle.is_empty() && handle.len() <= MAX_SESSION && handle.bytes().all(plain)
}

/// The web request for `pane` (a `NYX_PANE` value) with the words `args`, for
/// the session with the handle `session` if there is one, sent now by a client
/// that waits `timeout` for the reply. An error when the pane reference or the
/// handle could not be read back, or when the words make a request longer than
/// the app takes.
pub fn encode_web(pane: &str, session: Option<&str>, args: &[String], timing: Timing) -> Result<Vec<u8>, String> {
    if parse_pane_ref(pane).is_none() {
        return Err("bad pane".into());
    }
    let mut line = format!("{WEB_HEADER}{pane}");
    if let Some(session) = session {
        if !valid_session(session) {
            return Err("that is no handle of a session: it comes from nyx web session create".into());
        }
        line.push_str(&format!(" session={session}"));
    }
    if let Some(sent) = timing.sent {
        line.push_str(&format!(" sent={}", sent.as_millis()));
    }
    if let Some(timeout) = timing.timeout {
        line.push_str(&format!(" timeout={}", timeout.as_secs()));
    }
    line.push('\n');
    let mut out = line.into_bytes();
    out.extend(serde_json::to_vec(args).map_err(|err| err.to_string())?);
    if out.len() > MAX_REQUEST {
        return Err(format!("the words are too long: {} bytes to send, at most {MAX_REQUEST}", out.len()));
    }
    Ok(out)
}

/// A web request, header included.
fn decode_web(bytes: &[u8]) -> Result<Web, String> {
    let newline = bytes.iter().position(|&b| b == b'\n').ok_or("no request line")?;
    let line = bytes.get(WEB_HEADER.len()..newline).and_then(|line| std::str::from_utf8(line).ok()).ok_or("bad pane")?;
    let mut fields = line.split(' ');
    let pane = fields.next().filter(|pane| pane.len() <= MAX_PANE_REF);
    let (pid, pane) = pane.and_then(parse_pane_ref).ok_or("bad pane")?;
    let mut timing = Timing::default();
    let mut session = None;
    for field in fields {
        let (name, number) = field.split_once('=').ok_or("bad request line")?;
        if name == "session" {
            // Two would leave open whose page it is.
            if session.is_some() || !valid_session(number) {
                return Err("bad session".into());
            }
            session = Some(number.to_string());
            continue;
        }
        let number = Some(number).filter(|n| n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok()).ok_or("bad time")?;
        match name {
            "sent" => timing.sent = Some(Duration::from_millis(number)),
            "timeout" => timing.timeout = Some(Duration::from_secs(number)),
            _ => return Err("bad request line".into()),
        }
    }
    let args: Vec<String> =
        serde_json::from_slice(&bytes[newline + 1..]).map_err(|_| "the words are not a JSON array of strings")?;
    if args.is_empty() {
        return Err("no web command".into());
    }
    Ok(Web { pid, pane, args, session, timing })
}

/// Any request.
pub fn decode_request(bytes: &[u8]) -> Result<Request, String> {
    if bytes.starts_with(WEB_HEADER.as_bytes()) {
        return decode_web(bytes).map(Request::Web);
    }
    if bytes.starts_with(nyx_review::wire::HEADER.as_bytes()) {
        return nyx_review::wire::decode(bytes).map(Box::new).map(Request::Review);
    }
    if bytes.starts_with(pilot::HEADER.as_bytes()) {
        return pilot::decode(bytes).map(Request::Pilot);
    }
    if bytes.starts_with(agent::HEADER.as_bytes()) {
        return agent::decode(bytes).map(Box::new).map(Request::Agent);
    }
    if bytes.starts_with(remote::HEADER.as_bytes()) {
        return remote::decode(bytes).map(Request::Remote);
    }
    if bytes.starts_with(TABS_LINE.as_bytes()) || bytes.starts_with(TAB_HEADER.as_bytes()) {
        let newline = bytes.iter().position(|&b| b == b'\n').ok_or("no request line")?;
        if newline + 1 != bytes.len() {
            return Err("unexpected text after the request line".into());
        }
        let line = std::str::from_utf8(&bytes[..newline]).map_err(|_| "request line is not text")?;
        if line == TABS_LINE {
            return Ok(Request::Tabs);
        }
        if let Some(args) = line.strip_prefix(TAB_HEADER) {
            return decode_select_tab(args).map(Request::SelectTab);
        }
        return Err(format!("unknown request {line:?}"));
    }
    if !bytes.starts_with(SEGMENT_HEADER.as_bytes()) {
        return decode(bytes).map(Request::Open);
    }
    let newline = bytes.iter().position(|&b| b == b'\n').ok_or("no request line")?;
    let line = std::str::from_utf8(&bytes[SEGMENT_HEADER.len()..newline])
        .map_err(|_| "request line is not text")?;
    let (pane, key) = line.split_once(' ').ok_or("no segment key")?;
    if pane.len() > MAX_PANE_REF {
        return Err("bad pane".into());
    }
    let (pid, pane) = parse_pane_ref(pane).ok_or("bad pane")?;
    if !valid_key(key) {
        return Err("bad segment key".into());
    }
    let rest = &bytes[newline + 1..];
    let text = String::from_utf8_lossy(&rest[..rest.len().min(MAX_SEGMENT_TEXT)]).into_owned();
    Ok(Request::Segment(Segment {
        pid,
        pane,
        key: key.to_string(),
        text,
    }))
}

/// The app's state directory: where the session, lock and socket live.
pub fn state_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("Nyx"))
}

fn lock_path(dir: &Path) -> PathBuf {
    dir.join("nyx.lock")
}

pub fn socket_path(dir: &Path) -> PathBuf {
    dir.join("nyx.sock")
}

pub fn encode(open: &Open) -> Vec<u8> {
    let how = match (open.preview, open.tab) {
        (true, _) => "preview",
        (false, true) => "tab",
        (false, false) => "window",
    };
    let mut out = format!("{HEADER}{how}\n").into_bytes();
    if let Some(dir) = &open.dir {
        out.extend_from_slice(dir.as_os_str().as_bytes());
    }
    out
}

pub fn decode(bytes: &[u8]) -> Result<Open, String> {
    let newline = bytes.iter().position(|&b| b == b'\n').ok_or("no request line")?;
    let line = std::str::from_utf8(&bytes[..newline]).map_err(|_| "request line is not text")?;
    let (tab, preview) = match line.strip_prefix(HEADER) {
        Some("window") => (false, false),
        Some("tab") => (true, false),
        Some("preview") => (true, true),
        _ => return Err(format!("unknown request {line:?}")),
    };
    let rest = &bytes[newline + 1..];
    let dir = if rest.is_empty() {
        None
    } else {
        let dir = PathBuf::from(OsStr::from_bytes(rest));
        if !dir.is_absolute() {
            return Err("directory is not an absolute path".into());
        }
        Some(dir)
    };
    if preview && dir.is_none() {
        return Err("no file to preview".into());
    }
    Ok(Open { dir, tab, preview })
}

/// This process is the one NyX; held for as long as the app runs.
pub struct Lock {
    _file: File,
    dir: PathBuf,
}

/// Open `path` for locking: `flock` needs no write access, so a lock file
/// this user cannot write (one left by `sudo nyx`, owned by root) still
/// works. Created when missing.
fn open_lock_file(path: &Path) -> io::Result<File> {
    match File::open(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path),
        other => other,
    }
}

/// Take the lock in `dir`. `Ok(None)` when another process holds it.
pub fn lock(dir: &Path) -> io::Result<Option<Lock>> {
    std::fs::create_dir_all(dir)?;
    let file = open_lock_file(&lock_path(dir))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(Lock {
            _file: file,
            dir: dir.to_path_buf(),
        })),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(err)) => Err(err),
    }
}

/// The listening socket; removed when dropped.
pub struct Server {
    path: PathBuf,
}

/// A bound socket not yet taking requests: bound early, so shells started
/// before the app can take requests already know where to send them.
pub struct Listener {
    listener: UnixListener,
    server: Server,
}

impl Listener {
    /// One of a test, which is not that of NyX.
    #[cfg(test)]
    pub fn of(listener: UnixListener, path: PathBuf) -> Self {
        Self { listener, server: Server { path } }
    }

    pub fn path(&self) -> &Path {
        &self.server.path
    }

    /// Take requests, handing each to `handle` on a background thread.
    /// `handle` refuses with `QUITTING` once the app can no longer take
    /// requests.
    #[cfg(test)]
    pub fn serve(self, handle: impl Fn(Request) -> Answer + Send + 'static) -> io::Result<Server> {
        self.serve_with(handle, None)
    }

    /// The same, and what is for a Council goes to `council`. Without it nothing is.
    pub fn serve_with(self, handle: impl Fn(Request) -> Answer + Send + 'static, council: Option<council::Take>) -> io::Result<Server> {
        let Listener { listener, server } = self;
        thread::Builder::new().name("nyx-instance".into()).spawn(move || {
            // One at a time, each within IO_TIMEOUT in all (plus up to
            // ANSWER_WAIT for the event loop), and of bounded size: a
            // client that stalls holds up the others for a while but costs
            // no memory.
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let request = match read_request(&mut stream) {
                    Ok(Came::Council(first)) => match &council {
                        Some(take) => {
                            council::serve(stream, first, take);
                            continue;
                        }
                        None => Err("there is no Council here".into()),
                    },
                    Ok(Came::Whole(request)) => Ok(*request),
                    Err(why) => Err(why),
                };
                let reply = match request.and_then(&handle) {
                    Ok(body) => format!("ok\n{body}"),
                    Err(err) => format!("error {}\n", err.replace(['\r', '\n'], " ")),
                };
                let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
                let _ = stream.write_all(reply.as_bytes());
            }
        })?;
        Ok(server)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Lock {
    /// Bind the socket. A socket file left behind by an earlier run is
    /// replaced: holding the lock means nobody else is listening on it.
    pub fn listen(&self) -> io::Result<Listener> {
        let path = socket_path(&self.dir);
        match std::fs::remove_file(&path) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
            _ => {}
        }
        let listener = UnixListener::bind(&path)?;
        Ok(Listener {
            listener,
            server: Server { path },
        })
    }

    /// `listen`, then `Listener::serve`.
    #[cfg(test)]
    pub fn serve(&self, handle: impl Fn(Request) -> Answer + Send + 'static) -> io::Result<Server> {
        self.listen()?.serve(handle)
    }
}

/// What came over a connection.
enum Came {
    Whole(Box<Request>),
    /// The first bytes of one for a Council, which is read elsewhere.
    Council(Vec<u8>),
}

/// Read one request: at most `MAX_REQUEST` bytes, within `IO_TIMEOUT` in
/// all (not per read, so a client trickling bytes cannot stretch it).
fn read_request(stream: &mut UnixStream) -> Result<Came, String> {
    let deadline = Instant::now() + IO_TIMEOUT;
    let mut bytes = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("timed out".into());
        }
        // macOS refuses this (EINVAL) once the client has closed its end,
        // as `nyx segment` does at once; reads then end without waiting.
        let _ = stream.set_read_timeout(Some(left.min(LOOKS_AGAIN)));
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) if bytes.len() + n > MAX_REQUEST => return Err("request too long".into()),
            Ok(n) => bytes.extend_from_slice(&buf[..n]),
            Err(err) if matches!(err.kind(), io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            Err(err) => return Err(err.to_string()),
        }
        if council::begins(&bytes) {
            return Ok(Came::Council(bytes));
        }
    }
    let mut request = decode_request(&bytes)?;
    if let Request::Pilot(ask) = &mut request {
        ask.from = pilot::sender(stream);
    }
    if let Request::Agent(ask) = &mut request {
        ask.from = agent::From::of(stream, ask.shows);
    }
    Ok(Came::Whole(Box::new(request)))
}

/// `nyx segment`: hand a segment to the app listening on `socket`, without
/// waiting for its answer. Never starts an app.
pub fn send_segment(socket: &Path, request: &[u8]) -> io::Result<()> {
    let mut stream = UnixStream::connect(socket)?;
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    stream.write_all(request)?;
    stream.shutdown(std::net::Shutdown::Write)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Sent {
    /// The running app took the request.
    Delivered,
    /// No app is running.
    NotRunning,
}

/// Hand `open` to the running app, if there is one.
pub fn send(dir: &Path, open: &Open) -> io::Result<Sent> {
    let socket = socket_path(dir);
    let mut deadline = None;
    loop {
        match UnixStream::connect(&socket) {
            Ok(stream) => return deliver(stream, open).map(|()| Sent::Delivered),
            Err(err) => {
                // Nobody listening. If nobody holds the lock either, no app
                // runs (a socket file there is stale); otherwise one is
                // starting and will listen shortly.
                if !dir.exists() || lock(dir)?.is_some() {
                    return Ok(Sent::NotRunning);
                }
                let deadline = *deadline.get_or_insert_with(|| Instant::now() + STARTING_WAIT);
                if Instant::now() >= deadline {
                    return Err(io::Error::other(format!("NyX is running but does not answer ({err})")));
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// Hand `open` to the running app, or start one with `launch` (which passes
/// `open` along itself). `Sent::NotRunning` means it was launched.
///
/// Launching is one client at a time, under `nyx.launch.lock`, and lasts
/// until the new app listens: until then nothing shows that an app is on its
/// way, and a second `nyx DIR` would start it again, which Launch Services
/// turns into a reopen of the app starting up, without that DIR. So a
/// client that finds nobody running waits for any launch under way, asks
/// again, and launches only if there is still nobody.
pub fn send_or_launch(
    dir: &Path,
    open: &Open,
    launch: impl FnOnce() -> io::Result<()>,
) -> io::Result<Sent> {
    if send(dir, open)? == Sent::Delivered {
        return Ok(Sent::Delivered);
    }
    std::fs::create_dir_all(dir)?;
    let launching = open_lock_file(&launch_lock_path(dir))?;
    launching.lock()?;
    if send(dir, open)? == Sent::Delivered {
        return Ok(Sent::Delivered);
    }
    launch()?;
    wait_listening(dir, STARTING_WAIT);
    Ok(Sent::NotRunning)
}

fn launch_lock_path(dir: &Path) -> PathBuf {
    dir.join("nyx.launch.lock")
}

/// Wait up to `limit` for an app to listen in `dir`. Whether it does.
fn wait_listening(dir: &Path, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        // An empty request: the app answers it with an error and does
        // nothing.
        if UnixStream::connect(socket_path(dir)).is_ok() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn deliver(stream: UnixStream, open: &Open) -> io::Result<()> {
    exchange(stream, &encode(open)).map(drop)
}

/// Send `request` and read the answer: the text after `ok` and its
/// newline, or the reason given with `error` as the error. Only a reason
/// the app gave has the kind `Other`.
fn exchange(mut stream: UnixStream, request: &[u8]) -> io::Result<String> {
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.write_all(request)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut reply = Vec::new();
    stream.take(MAX_ANSWER).read_to_end(&mut reply)?;
    let reply = String::from_utf8_lossy(&reply);
    if let Some(body) = reply.strip_prefix("ok\n") {
        return Ok(body.to_string());
    }
    match reply.trim_end().strip_prefix("error ") {
        None if reply.trim_end() == "ok" => Ok(String::new()),
        Some(reason) => Err(io::Error::other(reason.to_string())),
        None => Err(io::Error::new(io::ErrorKind::InvalidData, format!("unexpected reply {reply:?}"))),
    }
}

/// Ask the app listening on `socket` for `request` (an encoded `tabs`,
/// `tab`, `web`, `review`, `pilot` or `remote` request) and return its answer. Never
/// starts an app.
pub fn ask(socket: &Path, request: &[u8]) -> io::Result<String> {
    let stream = UnixStream::connect(socket).map_err(|err| {
        // So a sandbox says, such as the one agents run commands in, also while NyX runs.
        let why = if err.kind() == io::ErrorKind::PermissionDenied { "NyX cannot be reached from here: a sandbox may keep this command from its socket" } else { "NyX is not running" };
        io::Error::new(err.kind(), format!("{why} ({err})"))
    })?;
    exchange(stream, request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// Held by tests that need a lock file or socket they close to be
    /// closed for good: a pane another test forks meanwhile holds copies of
    /// both until it closes the descriptors it inherited, which `spawn`
    /// waits for under this lock.
    fn no_forks() -> std::sync::MutexGuard<'static, ()> {
        nyx_pty::spawn_lock()
    }

    fn scratch(name: &str) -> PathBuf {
        // Short: socket paths are limited to about 100 bytes.
        let dir = PathBuf::from(format!("/tmp/nyx-inst-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn requests_round_trip() {
        for open in [
            Open { dir: Some("/Users/me/work".into()), tab: false, preview: false },
            Open { dir: Some("/tmp/with\nnewline and spaces".into()), tab: true, preview: false },
            Open { dir: None, tab: false, preview: false },
            Open { dir: None, tab: true, preview: false },
            Open { dir: Some("/w/a b#?.md".into()), tab: true, preview: true },
        ] {
            assert_eq!(decode(&encode(&open)), Ok(open));
        }
        let preview = Open { dir: Some("/w/x.png".into()), tab: true, preview: true };
        assert_eq!(encode(&preview), b"nyx 1 open preview\n/w/x.png");
        assert!(decode(b"nyx 1 open preview\n").is_err());
        assert!(decode(b"nyx 1 open preview\nrelative.md").is_err());
        assert_eq!(encode(&Open { dir: Some("/a".into()), tab: true, preview: false }), b"nyx 1 open tab\n/a");
    }

    #[test]
    fn bad_requests_are_refused() {
        for bad in [
            &b""[..],
            b"nyx 1 open window",
            b"nyx 2 open window\n/a",
            b"nyx 1 open pane\n/a",
            b"nyx 1 open window\nrelative/dir",
            b"\xff\xfe\n/a",
        ] {
            assert!(decode(bad).is_err(), "{bad:?}");
        }
    }

    fn segment(pid: u32, pane: u64, key: &str, text: &str) -> Request {
        Request::Segment(Segment { pid, pane, key: key.into(), text: text.into() })
    }

    #[test]
    fn segment_requests_round_trip() {
        let bytes = encode_segment("123:7", "claude", "Opus · ctx 8%".as_bytes()).unwrap();
        assert_eq!(bytes, "nyx 1 segment 123:7 claude\nOpus · ctx 8%".as_bytes());
        assert_eq!(decode_request(&bytes), Ok(segment(123, 7, "claude", "Opus · ctx 8%")));
        // Empty text clears; newlines and the like are the status bar's
        // business (it cleans the text as it does a user variable's).
        let bytes = encode_segment("1:2", "a-b_C9", b"").unwrap();
        assert_eq!(decode_request(&bytes), Ok(segment(1, 2, "a-b_C9", "")));
        let bytes = encode_segment("1:2", "k", b"two\nlines \xff").unwrap();
        assert_eq!(decode_request(&bytes), Ok(segment(1, 2, "k", "two\nlines \u{fffd}")));
        // Open requests still decode as before.
        let open = Open { dir: Some("/a".into()), tab: true, preview: false };
        assert_eq!(decode_request(&encode(&open)), Ok(Request::Open(open)));
        assert_eq!(pane_ref(5), format!("{}:5", std::process::id()));
    }

    #[test]
    fn segment_requests_are_bounded() {
        // Text past the limit is cut, on both sides.
        let long = vec![b'x'; 3 * MAX_SEGMENT_TEXT];
        let bytes = encode_segment("1:2", "k", &long).unwrap();
        assert!(bytes.len() < MAX_SEGMENT_TEXT + 64);
        let mut raw = b"nyx 1 segment 1:2 k\n".to_vec();
        raw.extend_from_slice(&long);
        let Ok(Request::Segment(seg)) = decode_request(&raw) else { panic!() };
        assert_eq!(seg.text.len(), MAX_SEGMENT_TEXT);
        // Cut inside a character: replaced, not a panic.
        let mut raw = b"nyx 1 segment 1:2 k\n".to_vec();
        raw.extend(std::iter::repeat_n("é".as_bytes(), MAX_SEGMENT_TEXT).flatten());
        raw.insert(raw.len() - 2 * MAX_SEGMENT_TEXT, b'x');
        assert!(decode_request(&raw).is_ok());
        let key = "k".repeat(crate::status::MAX_KEY);
        assert!(encode_segment("1:2", &key, b"").is_some());
        assert!(encode_segment("1:2", &format!("{key}k"), b"").is_none());
    }

    #[test]
    fn bad_segment_requests_are_refused() {
        for bad in [
            &b"nyx 1 segment 1:2\nx"[..],
            b"nyx 1 segment 1:2 \nx",
            b"nyx 1 segment 1:2 a b\nx",
            b"nyx 1 segment 1:2 a.b\nx",
            b"nyx 1 segment 2 k\nx",
            b"nyx 1 segment :2 k\nx",
            b"nyx 1 segment 1: k\nx",
            b"nyx 1 segment -1:2 k\nx",
            b"nyx 1 segment 1:+2 k\nx",
            b"nyx 1 segment 99999999999:2 k\nx",
            b"nyx 1 segment 1:99999999999999999999999 k\nx",
            b"nyx 1 segment 1:2 k",
            b"nyx 1 segment \xff:2 k\nx",
            b"nyx 1 segment ",
        ] {
            assert!(decode_request(bad).is_err(), "{:?}", String::from_utf8_lossy(bad));
        }
        for pane in ["", "7", "1:2:3", "a:b", "1:2\nnyx 1 open window", " 1:2"] {
            assert!(encode_segment(pane, "k", b"").is_none(), "{pane:?}");
        }
        for key in ["", "a b", "a\nb", "é"] {
            assert!(encode_segment("1:2", key, b"").is_none(), "{key:?}");
        }
        // Whatever the bytes, no panic.
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..2000 {
            let mut bytes = b"nyx 1 segment ".to_vec();
            for _ in 0..next() % 48 {
                bytes.push(b"0123456789: \nk-_\xff"[(next() % 17) as usize]);
            }
            let _ = decode_request(&bytes);
        }
    }

    /// Segments reach the app over the socket, and a request too large is
    /// refused without being kept.
    #[test]
    fn segments_reach_the_holder() {
        let _no_forks = no_forks();
        let dir = scratch("seg");
        let lock = lock(&dir).unwrap().unwrap();
        let (tx, rx) = mpsc::channel();
        let listener = lock.listen().unwrap();
        assert_eq!(listener.path(), socket_path(&dir));
        let server = listener
            .serve(move |request| {
                tx.send(request).unwrap();
                Ok(String::new())
            })
            .unwrap();
        let bytes = encode_segment("4:9", "build", b"ok").unwrap();
        send_segment(&socket_path(&dir), &bytes).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), segment(4, 9, "build", "ok"));
        let mut raw = UnixStream::connect(socket_path(&dir)).unwrap();
        let mut big = b"nyx 1 segment 4:9 k\n".to_vec();
        big.resize(MAX_REQUEST + 1, b'x');
        // The app stops reading at the limit; the rest may not be taken.
        let _ = raw.write_all(&big);
        let _ = raw.shutdown(std::net::Shutdown::Write);
        let mut reply = String::new();
        let _ = raw.read_to_string(&mut reply);
        assert_eq!(reply, "error request too long\n");
        assert!(rx.try_recv().is_err());
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A request whose end comes at any moment after the app took the connection is
    /// answered at once (see `LOOKS_AGAIN`), and one that takes its time is waited for.
    #[test]
    fn the_end_of_a_request_is_seen() {
        let _no_forks = no_forks();
        let dir = scratch("end");
        let lock = lock(&dir).unwrap().unwrap();
        let server = lock.serve(|_| Ok("here".into())).unwrap();
        let ask = |pauses: [Duration; 2]| {
            let began = Instant::now();
            let pause = |of: Duration| {
                let since = Instant::now();
                while since.elapsed() < of {
                    std::hint::spin_loop();
                }
            };
            let mut stream = UnixStream::connect(socket_path(&dir)).unwrap();
            pause(pauses[0]);
            stream.write_all(&encode_tabs()).unwrap();
            pause(pauses[1]);
            stream.shutdown(std::net::Shutdown::Write).unwrap();
            let mut reply = String::new();
            stream.read_to_string(&mut reply).unwrap();
            assert_eq!(reply, "ok\nhere", "after {:?}", began.elapsed());
            began.elapsed()
        };
        let slowest = thread::scope(|s| {
            let clients: Vec<_> = (0..3u64).map(|n| s.spawn(move || (0..8000u64).map(|i| ask([(i * 7 + n) % 11, (i * 13 + n) % 10].map(Duration::from_micros))).max())).collect();
            clients.into_iter().filter_map(|c| c.join().unwrap()).max().unwrap()
        });
        assert!(slowest < Duration::from_secs(1), "{slowest:?}");
        ask([Duration::from_millis(60); 2]);
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_lock_holder_at_a_time() {
        let _no_forks = no_forks();
        let dir = scratch("lock");
        let first = lock(&dir).unwrap();
        assert!(first.is_some());
        assert!(lock(&dir).unwrap().is_none());
        drop(first);
        assert!(lock(&dir).unwrap().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A `nyx.lock` this user cannot write (left by `sudo nyx DIR`, which
    /// creates it as root) must not stop the app from taking the lock, nor
    /// `nyx DIR` from starting it: flock needs no write access.
    #[test]
    fn repro_read_only_lock_file() {
        use std::os::unix::fs::PermissionsExt;
        let _no_forks = no_forks();
        let dir = scratch("rolock");
        std::fs::write(lock_path(&dir), "").unwrap();
        std::fs::set_permissions(lock_path(&dir), std::fs::Permissions::from_mode(0o444)).unwrap();
        // Released at once, so the `send` below finds nobody running.
        let taken = lock(&dir).map(|l| l.is_some());
        let sent = send(&dir, &Open { dir: None, tab: false, preview: false });
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(taken, Ok(true)), "lock: {taken:?}");
        assert_eq!(sent.unwrap(), Sent::NotRunning);
    }

    /// `nyx A; nyx B` (or both at once) with NyX not running: one app is
    /// started, with A, and B reaches it over the socket rather than
    /// starting it again (which would lose B).
    #[test]
    fn a_second_client_waits_for_the_app_the_first_one_starts() {
        use std::sync::{Arc, Mutex};
        let _no_forks = no_forks();
        let dir = scratch("launch");
        let (tx, rx) = mpsc::channel::<Open>();
        let app: Arc<Mutex<Vec<(Lock, Server)>>> = Arc::default();
        let launches = Arc::new(Mutex::new(0));
        let client = |name: &str| {
            let (dir, tx, app, launches) = (dir.clone(), tx.clone(), app.clone(), launches.clone());
            let open = Open { dir: Some(PathBuf::from(format!("/{name}"))), tab: false, preview: false };
            thread::spawn(move || {
                let launch_open = open.clone();
                let app_dir = dir.clone();
                send_or_launch(&dir, &open, move || {
                    *launches.lock().unwrap() += 1;
                    // The app takes a moment before it holds the lock, and
                    // another before it listens.
                    thread::spawn(move || {
                        thread::sleep(Duration::from_millis(150));
                        // A client checking for a running app holds the
                        // lock for a moment; the real app retries too.
                        let lock = loop {
                            if let Some(lock) = lock(&app_dir).unwrap() {
                                break lock;
                            }
                            thread::sleep(Duration::from_millis(5));
                        };
                        tx.send(launch_open).unwrap();
                        thread::sleep(Duration::from_millis(150));
                        let tx = Mutex::new(tx);
                        let server = lock
                            .serve(move |r| match r {
                                Request::Open(o) => {
                                    tx.lock().unwrap().send(o).map_err(|_| QUITTING.to_string())?;
                                    Ok(String::new())
                                }
                                _ => Ok(String::new()),
                            })
                            .unwrap();
                        app.lock().unwrap().push((lock, server));
                    });
                    Ok(())
                })
                .unwrap()
            })
        };
        let a = client("a");
        let b = client("b");
        let mut sent = [a.join().unwrap(), b.join().unwrap()];
        sent.sort_by_key(|s| *s == Sent::Delivered);
        assert_eq!(sent, [Sent::NotRunning, Sent::Delivered]);
        // And one more, right after.
        assert_eq!(client("c").join().unwrap(), Sent::Delivered);
        let mut got: Vec<PathBuf> = (0..3)
            .map(|_| rx.recv_timeout(Duration::from_secs(2)).unwrap().dir.unwrap())
            .collect();
        got.sort();
        assert_eq!(got, ["/a", "/b", "/c"].map(PathBuf::from));
        assert_eq!(*launches.lock().unwrap(), 1);
        app.lock().unwrap().clear();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_running() {
        let _no_forks = no_forks();
        let dir = scratch("none");
        let open = Open { dir: None, tab: false, preview: false };
        assert_eq!(send(&dir, &open).unwrap(), Sent::NotRunning);
        // A socket file nobody listens on and nobody locks: left by a crash.
        drop(UnixListener::bind(socket_path(&dir)).unwrap());
        assert!(socket_path(&dir).exists());
        assert_eq!(send(&dir, &open).unwrap(), Sent::NotRunning);
        // No state directory at all.
        assert_eq!(send(&dir.join("missing"), &open).unwrap(), Sent::NotRunning);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn requests_reach_the_holder_and_stale_sockets_are_replaced() {
        let _no_forks = no_forks();
        let dir = scratch("serve");
        drop(UnixListener::bind(socket_path(&dir)).unwrap());
        let lock = lock(&dir).unwrap().unwrap();
        let (tx, rx) = mpsc::channel();
        let server = lock
            .serve(move |request| {
                let Request::Open(open) = request else {
                    return Ok(String::new());
                };
                let tab = open.tab;
                tx.send(open).unwrap();
                if tab { Err(QUITTING.into()) } else { Ok(String::new()) }
            })
            .unwrap();
        let open = Open { dir: Some("/tmp/x y".into()), tab: false, preview: false };
        assert_eq!(send(&dir, &open).unwrap(), Sent::Delivered);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), open);
        // The app refuses: the client reports why.
        let err = send(&dir, &Open { dir: None, tab: true, preview: false }).unwrap_err();
        assert_eq!(err.to_string(), "NyX is quitting");
        // A bad request gets an error reply rather than a hang.
        let mut raw = UnixStream::connect(socket_path(&dir)).unwrap();
        raw.write_all(b"hello\n").unwrap();
        raw.shutdown(std::net::Shutdown::Write).unwrap();
        let mut reply = String::new();
        raw.read_to_string(&mut reply).unwrap();
        assert!(reply.starts_with("error "), "{reply}");
        drop(server);
        assert!(!socket_path(&dir).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tab_requests_round_trip() {
        assert_eq!(encode_tabs(), b"nyx 1 tabs\n");
        assert_eq!(decode_request(&encode_tabs()), Ok(Request::Tabs));
        let select = SelectTab::At { window: 4521, index: 3 };
        assert_eq!(encode_select_tab(select), b"nyx 1 tab 4521 3\n");
        assert_eq!(decode_request(&encode_select_tab(select)), Ok(Request::SelectTab(select)));
        let big = SelectTab::At { window: i64::MAX, index: 0 };
        assert_eq!(decode_request(&encode_select_tab(big)), Ok(Request::SelectTab(big)));
        for id in [0, 17, u64::MAX] {
            let select = SelectTab::Id(id);
            assert_eq!(encode_select_tab(select), format!("nyx 1 tab id {id}\n").as_bytes());
            assert_eq!(decode_request(&encode_select_tab(select)), Ok(Request::SelectTab(select)));
        }
        // The others still decode as before.
        let open = Open { dir: None, tab: true, preview: false };
        assert_eq!(decode_request(&encode(&open)), Ok(Request::Open(open)));
    }

    #[test]
    fn bad_tab_requests_are_refused() {
        for bad in [
            &b"nyx 1 tabs"[..],
            b"nyx 1 tabs\nx",
            b"nyx 1 tabs \n",
            b"nyx 1 tabsx\n",
            b"nyx 1 tab\n",
            b"nyx 1 tab \n",
            b"nyx 1 tab 12\n",
            b"nyx 1 tab 12 \n",
            b"nyx 1 tab  12 0\n",
            b"nyx 1 tab 12 0 1\n",
            b"nyx 1 tab -12 0\n",
            b"nyx 1 tab 12 -1\n",
            b"nyx 1 tab 12 +1\n",
            b"nyx 1 tab x 0\n",
            b"nyx 1 tab 12 0",
            b"nyx 1 tab 12 0\nx",
            b"nyx 1 tab 99999999999999999999 0\n",
            b"nyx 1 tab 12 99999999999999999999\n",
            b"nyx 1 tab 12 999999999999999999999\n",
            b"nyx 1 tab \xff 0\n",
            b"nyx 1 tab id\n",
            b"nyx 1 tab id \n",
            b"nyx 1 tab id x\n",
            b"nyx 1 tab id -1\n",
            b"nyx 1 tab id +1\n",
            b"nyx 1 tab id 1 2\n",
            b"nyx 1 tab id 18446744073709551616\n",
            b"nyx 1 tab ID 1\n",
            b"nyx 2 tabs\n",
        ] {
            assert!(decode_request(bad).is_err(), "{:?}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn tab_lists_are_one_line_per_tab() {
        let tab = |window, index, selected, title: &str| TabEntry {
            window,
            index,
            selected,
            title: title.into(),
            kind: if title.contains("main.rs") { "file" } else { "session" },
            id: 100 + index as u64,
        };
        assert_eq!(format_tabs(&[]), "");
        let list = [
            tab(4521, 0, false, "~/work"),
            tab(4521, 1, true, "vim\tmain.rs\nline two\r"),
            tab(4521, 2, false, "Nyx"),
            tab(88, 0, true, "日本語 · ✨ café"),
            tab(88, 1, false, "bell\u{7}esc\u{1b}[1mdel\u{7f}c1\u{9b}"),
        ];
        assert_eq!(
            format_tabs(&list),
            "4521\t0\t0\t~/work\tsession\t100\n\
             4521\t1\t1\tvim main.rs line two \tfile\t101\n\
             4521\t2\t0\tNyx\tsession\t102\n\
             88\t0\t1\t日本語 · ✨ café\tsession\t100\n\
             88\t1\t0\tbell esc [1mdel c1 \tsession\t101\n"
        );
        // Every line has exactly six fields, whatever the title, the
        // first five where they always were.
        for line in format_tabs(&list).lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            assert_eq!(fields.len(), 6, "{line:?}");
            assert!(fields[2] == "0" || fields[2] == "1");
            assert!(fields[4] == "session" || fields[4] == "file");
            assert!(fields[5].parse::<u64>().is_ok());
        }
    }

    #[test]
    fn web_requests_round_trip() {
        let words = |list: &[&str]| -> Vec<String> { list.iter().map(|w| w.to_string()).collect() };
        let bytes = encode_web("123:7", None, &words(&["type", "e4", "a \"b\"\nc"]), Timing::default()).unwrap();
        assert_eq!(bytes, b"nyx 1 web 123:7\n[\"type\",\"e4\",\"a \\\"b\\\"\\nc\"]");
        for args in [
            words(&["read"]),
            words(&["", "", ""]),
            words(&["type", "e4", "two\nlines\r\n\ttab \\ back\\n"]),
            words(&["type", "e4", "it's \"quoted\" `x` $HOME"]),
            words(&["type", "e4", "日本語 é e\u{301} 👩‍💻 \u{202e}\u{feff}\u{2028}"]),
            words(&["type", "e4", "\0\u{1b}[31m\u{7f}\u{9b}"]),
            words(&["type", "e4", "\nnyx 1 tabs\n"]),
            words(&["\"]", "[\"result\",\"1\"]", ",", "]"]),
            words(&["result", "18446744073709551615"]),
        ] {
            let bytes = encode_web("123:7", None, &args, Timing::default()).unwrap();
            assert_eq!(decode_request(&bytes), Ok(Request::Web(Web { pid: 123, pane: 7, args, session: None, timing: Timing::default() })));
        }
        let (sent, timeout) = (Some(Duration::from_millis(81_234)), Some(Duration::from_secs(90)));
        for timing in [Timing { sent, timeout }, Timing { sent, timeout: None }, Timing { sent: None, timeout }] {
            let bytes = encode_web("123:7", None, &words(&["read"]), timing).unwrap();
            assert_eq!(decode_request(&bytes), Ok(Request::Web(Web { pid: 123, pane: 7, args: words(&["read"]), session: None, timing })));
        }
        // The others still decode as before.
        assert_eq!(decode_request(&encode_tabs()), Ok(Request::Tabs));
    }

    /// Beside the times, in any order, with every kind of request.
    #[test]
    fn a_web_request_carries_the_session_it_is_for() {
        let words = |args: &[&str]| args.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let handle = "s_log-in_2-a5a5a5a5a5a5a5a5a5a5a50f";
        let timing = Timing { sent: Some(Duration::from_millis(5)), timeout: Some(Duration::from_secs(90)) };
        for args in [words(&["read"]), words(&["result", "7"]), words(&["type", "e4", "session=x"])] {
            let bytes = encode_web("123:7", Some(handle), &args, timing).unwrap();
            assert_eq!(decode_request(&bytes), Ok(Request::Web(Web { pid: 123, pane: 7, args, session: Some(handle.into()), timing })));
        }
        let Ok(Request::Web(web)) = decode_request(b"nyx 1 web 1:2 timeout=9 session=s_a-1 sent=5\n[\"read\"]") else { panic!() };
        assert_eq!((web.session.as_deref(), web.timing.timeout), (Some("s_a-1"), Some(Duration::from_secs(9))));
        // One that names none, as from an older client.
        let Ok(Request::Web(web)) = decode_request(b"nyx 1 web 1:2\n[\"read\"]") else { panic!() };
        assert_eq!(web.session, None);
        // What would not be read back, or ends the line, is not sent.
        for bad in ["", "s a", "s_a-1\nnyx 1 tabs", "s_a-1 timeout=1", "S_A-1", "é", &"x".repeat(MAX_SESSION + 1)] {
            assert!(encode_web("1:2", Some(bad), &words(&["read"]), Timing::default()).is_err(), "{bad:?}");
        }
    }

    /// Each kind has a line of its own, and what one may say beside the pane is
    /// nothing to another.
    #[test]
    fn a_session_is_for_web_requests_alone() {
        let review = b"nyx 1 review 1:2 sent=5\n{\"op\":\"finish\",\"review\":\"r_1\"}";
        let Ok(Request::Review(message)) = decode_request(review) else { panic!() };
        assert_eq!((message.pane.pid, message.pane.pane, message.sent), (1, 2, Some(Duration::from_millis(5))));
        assert!(matches!(decode_request(b"nyx 1 web 1:2 sent=5 session=s_a-1\n[\"read\"]"), Ok(Request::Web(Web { session: Some(_), .. }))));
        let order = pilot::Order::parse(&["clear", "p_0123456789abcdef"]).unwrap();
        let point = String::from_utf8(pilot::encode("1:2", &order, Duration::from_millis(5)).unwrap()).unwrap();
        assert!(matches!(decode_request(point.as_bytes()), Ok(Request::Pilot(_))));
        assert!(decode_request(point.replace(" sent=", " session=s_a-1 sent=").as_bytes()).is_err());
        assert!(decode_request(b"nyx 1 review 1:2 session=s_a-1\n{\"op\":\"finish\",\"review\":\"r_1\"}").is_err());
    }

    #[test]
    fn a_command_is_too_late_once_its_sender_was_told_busy() {
        let asked = Instant::now();
        assert!(!too_late(asked, asked));
        assert!(!too_late(asked, asked + ANSWER_WAIT / 2));
        assert!(too_late(asked, asked + ANSWER_WAIT));
        assert!(too_late(asked, asked + ANSWER_WAIT * 10));
    }

    #[test]
    fn a_command_that_waited_in_line_is_as_old_as_it_was_sent() {
        let (now, up) = (Instant::now(), uptime());
        let web = |sent| Web { pid: 1, pane: 2, args: vec!["click".into()], session: None, timing: Timing { sent, timeout: None } };
        let waited = |sent| now.duration_since(web(sent).timing.asked(now, up));
        assert_eq!(waited(None), Duration::ZERO);
        assert_eq!(waited(Some(up - ANSWER_WAIT)), ANSWER_WAIT);
        assert!(too_late(web(Some(up - ANSWER_WAIT)).timing.asked(now, up), now));
        // A clock that makes no sense counts for nothing.
        assert_eq!(waited(Some(up + ANSWER_WAIT)), Duration::ZERO);
        assert!(uptime() >= up);
    }

    #[test]
    fn only_result_and_a_ticket_ask_for_a_reply() {
        let web = |args: &[&str]| Web { pid: 1, pane: 2, args: args.iter().map(|a| a.to_string()).collect(), session: None, timing: Timing::default() };
        assert!(web(&["result", "7"]).is_result());
        assert!(!web(&["result"]).is_result());
        assert!(!web(&["click", "e7"]).is_result());
    }

    #[test]
    fn web_requests_are_bounded() {
        let long = |n: usize| vec!["type".to_string(), "e4".to_string(), "é\n".repeat(n)];
        // Several kilobytes typed into a field pass.
        let bytes = encode_web("1:2", None, &long(5000), Timing::default()).unwrap();
        assert!(bytes.len() > 15_000);
        assert_eq!(decode_request(&bytes), Ok(Request::Web(Web { pid: 1, pane: 2, args: long(5000), session: None, timing: Timing::default() })));
        let err = encode_web("1:2", None, &long(MAX_REQUEST), Timing::default()).unwrap_err();
        assert!(err.contains("too long"), "{err}");
        // Up to the last byte the app takes.
        let empty = encode_web("1:2", None, &[String::new()], Timing::default()).unwrap().len();
        assert_eq!(encode_web("1:2", None, &["x".repeat(MAX_REQUEST - empty)], Timing::default()).unwrap().len(), MAX_REQUEST);
        assert!(encode_web("1:2", None, &["x".repeat(MAX_REQUEST - empty + 1)], Timing::default()).is_err());
    }

    #[test]
    fn bad_web_requests_are_refused() {
        for bad in [
            &b"nyx 1 web 1:2"[..],
            b"nyx 1 web 1:2\n",
            b"nyx 1 web 1:2\n[]",
            b"nyx 1 web 1:2\nread",
            b"nyx 1 web 1:2\n[\"read\"",
            b"nyx 1 web 1:2\n[\"read\"] x",
            b"nyx 1 web 1:2\n[\"read\", 3]",
            b"nyx 1 web 1:2\n{\"read\": \"e1\"}",
            b"nyx 1 web 1:2\n[\"\xff\"]",
            b"nyx 1 web 1:2\n[\"\\ud800\"]",
            b"nyx 1 web 1:2 read\n[\"read\"]",
            b"nyx 1 web 1:2 \n[\"read\"]",
            b"nyx 1 web 1:2 sent=\n[\"read\"]",
            b"nyx 1 web 1:2 sent=+5\n[\"read\"]",
            b"nyx 1 web 1:2 timeout=99999999999999999999999\n[\"read\"]",
            b"nyx 1 web 1:2 later=5\n[\"read\"]",
            b"nyx 1 web 1:2 session=\n[\"read\"]",
            b"nyx 1 web 1:2 session\n[\"read\"]",
            b"nyx 1 web 1:2 session=s_a-1 session=s_b-2\n[\"read\"]",
            b"nyx 1 web 1:2 session=S_A-1\n[\"read\"]",
            b"nyx 1 web 1:2 session=s_a=1\n[\"read\"]",
            b"nyx 1 web 1:2 session=s_\xc3\xa9-1\n[\"read\"]",
            b"nyx 1 web 1:2 session=0123456789012345678901234567890123456789012345678901234567890123456789012345678901\n[\"read\"]",
            b"nyx 1 web \n[\"read\"]",
            b"nyx 1 web 2\n[\"read\"]",
            b"nyx 1 web -1:2\n[\"read\"]",
            b"nyx 1 web \xff:2\n[\"read\"]",
            b"nyx 1 web 00000000000000000000000000000001:2\n[\"read\"]",
            b"nyx 1 web\n[\"read\"]",
            b"nyx 2 web 1:2\n[\"read\"]",
        ] {
            assert!(decode_request(bad).is_err(), "{:?}", String::from_utf8_lossy(bad));
        }
        for pane in ["", "7", "a:b", "1:2\nnyx 1 tabs", " 1:2"] {
            assert!(encode_web(pane, None, &["read".into()], Timing::default()).is_err(), "{pane:?}");
        }
    }

    /// `tabs` and `tab` over the socket: the answer carries the list, a
    /// refusal its reason, and an event loop that does not answer in time
    /// gets the client an error rather than a hang.
    #[test]
    fn tab_requests_reach_the_holder() {
        let _no_forks = no_forks();
        let dir = scratch("tabs");
        let lock = lock(&dir).unwrap().unwrap();
        let (tx, rx) = mpsc::channel::<mpsc::SyncSender<Answer>>();
        let tx = std::sync::Mutex::new(tx);
        // Stands in for the event loop: each request waits for an answer
        // from it, as the app's handler does.
        let server = lock
            .serve(move |request| {
                let (answer_tx, answer_rx) = mpsc::sync_channel(1);
                tx.lock().unwrap().send(answer_tx).map_err(|_| QUITTING.to_string())?;
                // Short: the test holds `no_forks` while it waits.
                let answer = wait_answer(&answer_rx, Duration::from_millis(200))?;
                match request {
                    Request::Tabs | Request::SelectTab(_) => answer,
                    _ => Err("unexpected request".into()),
                }
            })
            .unwrap();
        let socket = socket_path(&dir);
        let event_loop = thread::spawn(move || {
            let list = format_tabs(&[
                TabEntry { window: 7, index: 0, selected: true, title: "a\tb".into(), kind: "session", id: 3 },
                TabEntry { window: 9, index: 0, selected: false, title: "c".into(), kind: "file", id: 5 },
            ]);
            rx.recv().unwrap().send(Ok(list)).unwrap();
            rx.recv().unwrap().send(Ok(String::new())).unwrap();
            rx.recv().unwrap().send(Err("no window 5".into())).unwrap();
            // Never answers the next one.
            let _late = rx.recv().unwrap();
            thread::sleep(Duration::from_millis(500));
        });
        assert_eq!(ask(&socket, &encode_tabs()).unwrap(), "7\t0\t1\ta b\tsession\t3\n9\t0\t0\tc\tfile\t5\n");
        let select = encode_select_tab(SelectTab::Id(5));
        assert_eq!(ask(&socket, &select).unwrap(), "");
        let err = ask(&socket, &encode_select_tab(SelectTab::At { window: 5, index: 0 })).unwrap_err();
        assert_eq!(err.to_string(), "no window 5");
        let start = Instant::now();
        let err = ask(&socket, &encode_tabs()).unwrap_err();
        assert_eq!(err.to_string(), BUSY);
        assert!(start.elapsed() < Duration::from_millis(450));
        event_loop.join().unwrap();
        // A bad request is refused before it reaches the event loop.
        let err = ask(&socket, b"nyx 1 tab 1\n").unwrap_err();
        assert_eq!(err.to_string(), "no tab index");
        drop(server);
        assert!(ask(&socket, &encode_tabs()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
