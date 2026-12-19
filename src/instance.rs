//! One Nyx per user: the running app holds a lock in its state directory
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
//!   bytes up to the end, nothing for the default directory.
//! - `nyx 1 segment <pane> <key>` and a newline, then the segment's text up
//!   to the end, nothing to clear it: sets a status segment of a pane, like
//!   `OSC 1337 SetUserVar=nyx_status_<key>` written by a program in it, but
//!   without sharing the pane's terminal with that program (a sequence
//!   written to the tty from another process can land inside one the
//!   program is writing, and both come out garbled). `<pane>` is the
//!   pane's `NYX_PANE`: `<app pid>:<pane id>`, so a shell that outlived
//!   its app (in tmux, say) cannot reach a pane of the next one. The client
//!   need not wait for the answer.

use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const HEADER: &str = "nyx 1 open ";
const SEGMENT_HEADER: &str = "nyx 1 segment ";
/// Longest request accepted; a path is far shorter.
const MAX_REQUEST: usize = 64 * 1024;
/// Most bytes of segment text kept; the status bar shows far fewer
/// (`status::MAX_TEXT` characters).
pub const MAX_SEGMENT_TEXT: usize = 1024;
/// Longest `NYX_PANE` value: a pid, a colon and a pane id.
const MAX_PANE_REF: usize = 32;
/// How long either side waits for the other to write.
const IO_TIMEOUT: Duration = Duration::from_secs(3);
/// How long a client waits for an app that holds the lock but is not
/// listening yet (it is starting up).
const STARTING_WAIT: Duration = Duration::from_secs(5);

/// Open a window, or a tab, with the shell in `dir` (the default directory
/// when `None`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub dir: Option<PathBuf>,
    pub tab: bool,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Open(Open),
    Segment(Segment),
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

/// Any request.
pub fn decode_request(bytes: &[u8]) -> Result<Request, String> {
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
    let mut out = format!("{HEADER}{}\n", if open.tab { "tab" } else { "window" }).into_bytes();
    if let Some(dir) = &open.dir {
        out.extend_from_slice(dir.as_os_str().as_bytes());
    }
    out
}

pub fn decode(bytes: &[u8]) -> Result<Open, String> {
    let newline = bytes.iter().position(|&b| b == b'\n').ok_or("no request line")?;
    let line = std::str::from_utf8(&bytes[..newline]).map_err(|_| "request line is not text")?;
    let tab = match line.strip_prefix(HEADER) {
        Some("window") => false,
        Some("tab") => true,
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
    Ok(Open { dir, tab })
}

/// This process is the one Nyx; held for as long as the app runs.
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
    pub fn path(&self) -> &Path {
        &self.server.path
    }

    /// Take requests, handing each to `handle` on a background thread.
    /// `handle` returns false once the app can no longer take requests.
    pub fn serve(self, handle: impl Fn(Request) -> bool + Send + 'static) -> io::Result<Server> {
        let Listener { listener, server } = self;
        thread::Builder::new().name("nyx-instance".into()).spawn(move || {
            // One at a time, each within IO_TIMEOUT in all, and of bounded
            // size: a client that stalls holds up the others for a while
            // but costs no memory.
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let reply = match read_request(&mut stream).map(&handle) {
                    Ok(true) => "ok\n".to_string(),
                    Ok(false) => "error Nyx is quitting\n".to_string(),
                    Err(err) => format!("error {err}\n"),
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
    pub fn serve(&self, handle: impl Fn(Request) -> bool + Send + 'static) -> io::Result<Server> {
        self.listen()?.serve(handle)
    }
}

/// Read one request: at most `MAX_REQUEST` bytes, within `IO_TIMEOUT` in
/// all (not per read, so a client trickling bytes cannot stretch it).
fn read_request(stream: &mut UnixStream) -> Result<Request, String> {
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
        let _ = stream.set_read_timeout(Some(left));
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) if bytes.len() + n > MAX_REQUEST => return Err("request too long".into()),
            Ok(n) => bytes.extend_from_slice(&buf[..n]),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(err.to_string()),
        }
    }
    decode_request(&bytes)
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
                    return Err(io::Error::other(format!("Nyx is running but does not answer ({err})")));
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

fn deliver(mut stream: UnixStream, open: &Open) -> io::Result<()> {
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.write_all(&encode(open))?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut reply = String::new();
    stream.take(1024).read_to_string(&mut reply)?;
    match reply.trim_end().strip_prefix("error ") {
        None if reply.trim_end() == "ok" => Ok(()),
        Some(reason) => Err(io::Error::other(reason.to_string())),
        None => Err(io::Error::other(format!("unexpected reply {reply:?}"))),
    }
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
            Open { dir: Some("/Users/me/work".into()), tab: false },
            Open { dir: Some("/tmp/with\nnewline and spaces".into()), tab: true },
            Open { dir: None, tab: false },
            Open { dir: None, tab: true },
        ] {
            assert_eq!(decode(&encode(&open)), Ok(open));
        }
        assert_eq!(encode(&Open { dir: Some("/a".into()), tab: true }), b"nyx 1 open tab\n/a");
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
        let open = Open { dir: Some("/a".into()), tab: true };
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
                true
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
        let sent = send(&dir, &Open { dir: None, tab: false });
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(taken, Ok(true)), "lock: {taken:?}");
        assert_eq!(sent.unwrap(), Sent::NotRunning);
    }

    /// `nyx A; nyx B` (or both at once) with Nyx not running: one app is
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
            let open = Open { dir: Some(PathBuf::from(format!("/{name}"))), tab: false };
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
                                Request::Open(o) => tx.lock().unwrap().send(o).is_ok(),
                                Request::Segment(_) => true,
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
        let open = Open { dir: None, tab: false };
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
                    return true;
                };
                let tab = open.tab;
                tx.send(open).unwrap();
                !tab
            })
            .unwrap();
        let open = Open { dir: Some("/tmp/x y".into()), tab: false };
        assert_eq!(send(&dir, &open).unwrap(), Sent::Delivered);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), open);
        // The app refuses: the client reports why.
        let err = send(&dir, &Open { dir: None, tab: true }).unwrap_err();
        assert_eq!(err.to_string(), "Nyx is quitting");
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
}
