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
//! Request format: the line `nyx 1 open window` (or `tab`), then the
//! directory's bytes up to the end, nothing for the default directory.

use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const HEADER: &str = "nyx 1 open ";
/// Longest request accepted; a path is far shorter.
const MAX_REQUEST: u64 = 64 * 1024;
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

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Lock {
    /// Listen for requests, handing each to `handle` on a background thread.
    /// `handle` returns false once the app can no longer take requests. A
    /// socket file left behind by an earlier run is replaced: holding the
    /// lock means nobody else is listening on it.
    pub fn serve(&self, handle: impl Fn(Open) -> bool + Send + 'static) -> io::Result<Server> {
        let path = socket_path(&self.dir);
        match std::fs::remove_file(&path) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
            _ => {}
        }
        let listener = UnixListener::bind(&path)?;
        thread::Builder::new().name("nyx-instance".into()).spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let reply = match read_request(&mut stream).map(&handle) {
                    Ok(true) => "ok\n".to_string(),
                    Ok(false) => "error Nyx is quitting\n".to_string(),
                    Err(err) => format!("error {err}\n"),
                };
                let _ = stream.write_all(reply.as_bytes());
            }
        })?;
        Ok(Server { path })
    }
}

fn read_request(stream: &mut UnixStream) -> Result<Open, String> {
    stream.set_read_timeout(Some(IO_TIMEOUT)).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    stream
        .take(MAX_REQUEST)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    decode(&bytes)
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

    #[test]
    fn one_lock_holder_at_a_time() {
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
                        let server = lock.serve(move |o| tx.lock().unwrap().send(o).is_ok()).unwrap();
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
        let dir = scratch("serve");
        drop(UnixListener::bind(socket_path(&dir)).unwrap());
        let lock = lock(&dir).unwrap().unwrap();
        let (tx, rx) = mpsc::channel();
        let server = lock
            .serve(move |open| {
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
