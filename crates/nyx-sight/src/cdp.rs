//! The DevTools protocol over a pair of pipes: calls with timeouts, and
//! events handed to whoever subscribed.
//!
//! One thread reads. It hands each message on as the bytes that arrived, so
//! that a half-megabyte frame is neither parsed nor copied before its
//! receiver looks at it; the receiver parses it into borrowed fields. The
//! buffers go back to a small pool when the message is dropped.

use std::collections::HashMap;
use std::io::{PipeReader, PipeWriter};
use std::os::fd::{AsRawFd, RawFd};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{Error, Result};

/// Room made for each read; more than a macOS pipe ever holds.
const READ: usize = 128 << 10;
/// How often the reader checks that the browser still runs, in case another
/// process keeps the far end of the pipe open after a crash.
const ALIVE_MS: i32 = 500;
/// Buffers kept for reuse, and the largest one worth keeping.
const POOL: usize = 8;
const POOL_BYTES: usize = 16 << 20;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

type Pool = Mutex<Vec<Vec<u8>>>;

/// One message from the browser, still as JSON text.
pub struct Message {
    bytes: Vec<u8>,
    pool: Arc<Pool>,
}

impl Message {
    fn parse<'a, T: Deserialize<'a>>(&'a self) -> Result<T> {
        serde_json::from_slice(&self.bytes).map_err(|e| Error::Bad(e.to_string()))
    }
}

impl Drop for Message {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.bytes);
        let mut pool = lock(&self.pool);
        if pool.len() < POOL && bytes.capacity() <= POOL_BYTES {
            bytes.clear();
            pool.push(bytes);
        }
    }
}

/// An event some [`Events`] asked for.
pub struct Event {
    pub method: &'static str,
    /// When its last byte was read.
    pub received: Instant,
    message: Arc<Message>,
}

impl Event {
    /// The session it came from; `None` for the browser's own.
    pub fn session(&self) -> Option<String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Head {
            session_id: Option<String>,
        }
        self.message.parse::<Head>().ok()?.session_id
    }

    /// The event's parameters, which may borrow from it.
    pub fn params<'a, T: Deserialize<'a>>(&'a self) -> Result<T> {
        #[derive(Deserialize)]
        struct Body<T> {
            params: T,
        }
        Ok(self.message.parse::<Body<T>>()?.params)
    }
}

/// A subscription. Events arrive in the order the browser sent them.
pub struct Events {
    id: u64,
    rx: Receiver<Event>,
    shared: Arc<Shared>,
}

impl Events {
    /// The next event, or `None` when `timeout` passes without one.
    pub fn next(&self, timeout: Duration) -> Result<Option<Event>> {
        match self.rx.recv_timeout(timeout) {
            Ok(event) => Ok(Some(event)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(self.shared.closed_error()),
        }
    }
}

impl Events {
    /// Ends this subscription from another thread.
    pub(crate) fn canceller(&self) -> impl Fn() + Send + Sync + 'static {
        let (id, shared) = (self.id, self.shared.clone());
        move || shared.unsubscribe(id)
    }
}

impl Drop for Events {
    fn drop(&mut self) {
        self.shared.unsubscribe(self.id);
    }
}

/// Keeps a [`Connection::watch`] going; dropping it ends that.
pub struct Subscription {
    id: u64,
    shared: Arc<Shared>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.shared.unsubscribe(self.id);
    }
}

type Sink = Arc<dyn Fn(Event) + Send + Sync>;

struct Subscriber {
    id: u64,
    session: Option<String>,
    methods: &'static [&'static str],
    sink: Sink,
}

/// Who gets the reply to a call.
enum Waiter {
    /// A caller that stands still for it.
    Here(SyncSender<Message>),
    /// What is to be done with it, on the reading thread.
    Then(Box<dyn FnOnce(Result<Message>) + Send>),
}

#[derive(Default)]
struct State {
    /// Why the connection ended, once it has.
    closed: Option<String>,
    waiters: HashMap<u64, Waiter>,
    subscribers: Vec<Subscriber>,
}

struct Shared {
    writer: Mutex<PipeWriter>,
    state: Mutex<State>,
    next_id: AtomicU64,
}

impl Shared {
    /// Ends every waiter and subscription by dropping their senders.
    fn close(&self, why: &str) {
        let mut state = lock(&self.state);
        let why = state.closed.get_or_insert_with(|| why.to_string()).clone();
        // Let go of, and told, only once the state is free again: what they
        // do may ask for it.
        let waiters = std::mem::take(&mut state.waiters);
        let subscribers = std::mem::take(&mut state.subscribers);
        drop(state);
        for waiter in waiters.into_values() {
            if let Waiter::Then(then) = waiter {
                then(Err(Error::Closed(why.clone())));
            }
        }
        drop(subscribers);
    }

    fn unsubscribe(&self, id: u64) {
        let mut state = lock(&self.state);
        let gone: Vec<_> = state.subscribers.extract_if(.., |s| s.id == id).collect();
        drop(state);
        drop(gone);
    }

    fn closed_error(&self) -> Error {
        let why = lock(&self.state).closed.clone();
        Error::Closed(why.unwrap_or_else(|| "connection closed".into()))
    }

    /// Writes a whole message, or fails by `deadline`.
    fn write(&self, what: &str, mut bytes: &[u8], start: Instant, limit: Duration) -> Result<()> {
        let writer = lock(&self.writer);
        let fd = writer.as_raw_fd();
        let whole = bytes.len();
        while !bytes.is_empty() {
            // SAFETY: `fd` is open while `writer` is held, and the pointer
            // and length are those of `bytes`.
            let n = unsafe { libc::write(fd, bytes.as_ptr().cast(), bytes.len()) };
            if n >= 0 {
                bytes = &bytes[n as usize..];
                continue;
            }
            let err = std::io::Error::last_os_error();
            match err.kind() {
                std::io::ErrorKind::Interrupted => {}
                std::io::ErrorKind::WouldBlock => {
                    let left = limit.saturating_sub(start.elapsed());
                    if left.is_zero() {
                        // The rest of a message cut in half would be read as
                        // part of the next one.
                        if bytes.len() < whole {
                            self.close("the browser stopped reading");
                        }
                        return Err(Error::Timeout {
                            what: what.into(),
                            after: limit,
                        });
                    }
                    poll(fd, libc::POLLOUT, left.as_millis().clamp(1, 1000) as i32);
                }
                _ => {
                    self.close(&err.to_string());
                    return Err(self.closed_error());
                }
            }
        }
        Ok(())
    }
}

/// Waits for `fd`; true when there is something to do (also on hang-up).
fn poll(fd: RawFd, events: i16, ms: i32) -> bool {
    let mut p = libc::pollfd {
        fd,
        events,
        revents: 0,
    };
    // SAFETY: one valid pollfd.
    unsafe { libc::poll(&mut p, 1, ms) > 0 }
}

/// A connection to a browser. Clones share it.
#[derive(Clone)]
pub struct Connection {
    shared: Arc<Shared>,
}

impl Connection {
    /// Takes over the two pipes. `alive` tells whether the process at the
    /// other end still runs.
    pub fn new(
        reader: PipeReader,
        writer: PipeWriter,
        alive: impl Fn() -> bool + Send + 'static,
    ) -> Result<Connection> {
        let fd = writer.as_raw_fd();
        // SAFETY: fcntl with integers on a descriptor we own.
        let ok = unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            flags != -1 && libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) != -1
        };
        if !ok {
            return Err(Error::Launch(std::io::Error::last_os_error().to_string()));
        }
        let shared = Arc::new(Shared {
            writer: Mutex::new(writer),
            state: Mutex::default(),
            next_id: AtomicU64::new(1),
        });
        let theirs = shared.clone();
        std::thread::Builder::new()
            .name("nyx-sight-cdp".into())
            .spawn(move || {
                let why = read_loop(&theirs, &reader, &alive);
                theirs.close(&why);
            })
            .map_err(|e| Error::Launch(e.to_string()))?;
        Ok(Connection { shared })
    }

    /// Calls a method and waits for its result.
    pub fn call(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value> {
        result(method, &self.exchange(session, method, params, timeout)?)
    }

    /// The raw reply to a call; read it with [`result`].
    pub(crate) fn exchange(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Message> {
        let start = Instant::now();
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel(1);
        {
            let mut state = lock(&self.shared.state);
            if state.closed.is_some() {
                drop(state);
                return Err(self.shared.closed_error());
            }
            state.waiters.insert(id, Waiter::Here(tx));
        }
        let sent = self
            .shared
            .write(method, &encode(id, session, method, params), start, timeout);
        if let Err(e) = sent {
            lock(&self.shared.state).waiters.remove(&id);
            return Err(e);
        }
        match rx.recv_timeout(timeout.saturating_sub(start.elapsed())) {
            Ok(reply) => Ok(reply),
            Err(RecvTimeoutError::Disconnected) => Err(self.shared.closed_error()),
            Err(RecvTimeoutError::Timeout) => {
                // A reply that comes after this finds no waiter and is dropped.
                lock(&self.shared.state).waiters.remove(&id);
                Err(Error::Timeout {
                    what: method.into(),
                    after: timeout,
                })
            }
        }
    }

    /// Calls a method without waiting: `then` gets its result, or why there is
    /// none, on the thread that reads for every page. It must be quick, and
    /// must not call the browser and wait. There is no time limit.
    pub fn ask(
        &self,
        session: Option<&str>,
        method: &'static str,
        params: Value,
        then: impl FnOnce(Result<Value>) + Send + 'static,
    ) {
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        let mut state = lock(&self.shared.state);
        if state.closed.is_some() {
            drop(state);
            return then(Err(self.shared.closed_error()));
        }
        let then = move |reply: Result<Message>| then(reply.and_then(|m| result(method, &m)));
        state.waiters.insert(id, Waiter::Then(Box::new(then)));
        drop(state);
        let bytes = encode(id, session, method, params);
        let sent = self.shared.write(method, &bytes, Instant::now(), Duration::from_secs(2));
        if let Err(e) = sent {
            // It was told already if the connection ended.
            let waiter = lock(&self.shared.state).waiters.remove(&id);
            if let Some(Waiter::Then(then)) = waiter {
                then(Err(e));
            }
        }
    }

    /// Hands the given events of one session (or the browser's own) to `sink`
    /// from now on, on the thread that reads for every page: it must be
    /// quick. `sink` is dropped when the connection ends.
    pub fn watch(
        &self,
        session: Option<&str>,
        methods: &'static [&'static str],
        sink: impl Fn(Event) + Send + Sync + 'static,
    ) -> Subscription {
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        let mut state = lock(&self.shared.state);
        // On a closed connection `sink` is dropped here.
        if state.closed.is_none() {
            state.subscribers.push(Subscriber {
                id,
                session: session.map(str::to_string),
                methods,
                sink: Arc::new(sink),
            });
        }
        drop(state);
        Subscription { id, shared: self.shared.clone() }
    }

    /// Sends a call without waiting for its reply, which is dropped.
    pub fn send(&self, session: Option<&str>, method: &str, params: Value) -> Result<()> {
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        self.shared.write(
            method,
            &encode(id, session, method, params),
            Instant::now(),
            Duration::from_secs(2),
        )
    }

    /// Receives the given events of one session (or the browser's own) from
    /// now on. Subscribe before the call that starts them.
    pub fn subscribe(&self, session: Option<&str>, methods: &'static [&'static str]) -> Events {
        let (tx, rx): (Sender<Event>, _) = mpsc::channel();
        let subscription = self.watch(session, methods, move |event| {
            let _ = tx.send(event);
        });
        let id = subscription.id;
        // It ends with the `Events`.
        std::mem::forget(subscription);
        Events {
            id,
            rx,
            shared: self.shared.clone(),
        }
    }

    pub fn is_closed(&self) -> bool {
        lock(&self.shared.state).closed.is_some()
    }
}

/// The result inside a reply.
pub(crate) fn result<'a, T: Deserialize<'a>>(method: &str, reply: &'a Message) -> Result<T> {
    #[derive(Deserialize)]
    struct Failure {
        message: String,
    }
    #[derive(Deserialize)]
    struct Reply<T> {
        result: Option<T>,
        error: Option<Failure>,
    }
    let reply: Reply<T> = reply.parse()?;
    match (reply.result, reply.error) {
        (Some(result), None) => Ok(result),
        (_, Some(e)) => Err(Error::Protocol {
            method: method.into(),
            message: e.message,
        }),
        (None, None) => Err(Error::Bad(format!("empty reply to {method}"))),
    }
}

fn encode(id: u64, session: Option<&str>, method: &str, params: Value) -> Vec<u8> {
    let mut message = json!({"id": id, "method": method, "params": params});
    if let Some(session) = session {
        message["sessionId"] = session.into();
    }
    let mut bytes = message.to_string().into_bytes();
    bytes.push(0);
    bytes
}

/// Reads until the pipe or the browser ends; returns why.
fn read_loop(shared: &Shared, reader: &PipeReader, alive: &dyn Fn() -> bool) -> String {
    let fd = reader.as_raw_fd();
    let pool: Arc<Pool> = Arc::default();
    let mut buf: Vec<u8> = Vec::new();
    loop {
        if !poll(fd, libc::POLLIN, ALIVE_MS) {
            if !alive() {
                return "the browser process ended".into();
            }
            continue;
        }
        buf.reserve(READ);
        let old = buf.len();
        let room = buf.capacity() - old;
        // SAFETY: the spare capacity is writable for `room` bytes, and only
        // the bytes the read filled in are added to the length.
        let n = unsafe {
            let n = libc::read(fd, buf.as_mut_ptr().add(old).cast(), room);
            if n > 0 {
                buf.set_len(old + n as usize);
            }
            n
        };
        if n == 0 {
            return "the browser closed the pipe".into();
        }
        if n < 0 {
            let err = std::io::Error::last_os_error();
            if matches!(
                err.kind(),
                std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock
            ) {
                continue;
            }
            return err.to_string();
        }
        let mut from = old;
        while let Some(end) = find_nul(&buf, from) {
            let mut next = lock(&pool).pop().unwrap_or_default();
            next.extend_from_slice(&buf[end + 1..]);
            buf.truncate(end);
            let bytes = std::mem::replace(&mut buf, next);
            from = 0;
            dispatch(
                shared,
                Message {
                    bytes,
                    pool: pool.clone(),
                },
            );
        }
    }
}

/// Position of the first NUL at or after `from`.
fn find_nul(buf: &[u8], from: usize) -> Option<usize> {
    let rest = &buf[from..];
    // SAFETY: the pointer and length are those of `rest`.
    let at = unsafe { libc::memchr(rest.as_ptr().cast(), 0, rest.len()) };
    (!at.is_null()).then(|| at as usize - buf.as_ptr() as usize)
}

fn dispatch(shared: &Shared, message: Message) {
    // Everything else in the message is skipped over, not built.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Head<'a> {
        id: Option<u64>,
        method: Option<&'a str>,
        session_id: Option<&'a str>,
    }
    let received = Instant::now();
    let Ok(head) = message.parse::<Head>() else {
        return;
    };
    let mut state = lock(&shared.state);
    if let Some(id) = head.id {
        let waiter = state.waiters.remove(&id);
        drop(state);
        match waiter {
            Some(Waiter::Here(tx)) => drop(tx.try_send(message)),
            Some(Waiter::Then(then)) => then(Ok(message)),
            None => {}
        }
        return;
    }
    let Some(method) = head.method else { return };
    // Shared, not copied, by all who asked for it.
    let mut wanted = Vec::new();
    for s in &state.subscribers {
        if s.session.as_deref() == head.session_id
            && let Some(method) = s.methods.iter().find(|m| **m == method)
        {
            wanted.push((s.sink.clone(), *method));
        }
    }
    drop(state);
    let message = Arc::new(message);
    for (sink, method) in wanted {
        sink(Event {
            method,
            received,
            message: message.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write, pipe};

    /// A connection and the other ends of its pipes.
    fn peer() -> (Connection, BufReader<PipeReader>, PipeWriter) {
        let (their_in, our_out) = pipe().unwrap();
        let (our_in, their_out) = pipe().unwrap();
        let conn = Connection::new(our_in, our_out, || true).unwrap();
        (conn, BufReader::new(their_in), their_out)
    }

    fn read_call(from: &mut BufReader<PipeReader>) -> Value {
        let mut bytes = Vec::new();
        from.read_until(0, &mut bytes).unwrap();
        bytes.pop();
        serde_json::from_slice(&bytes).unwrap()
    }

    const SEC: Duration = Duration::from_secs(1);

    #[test]
    fn replies_reach_their_own_callers() {
        let (conn, mut from, mut to) = peer();
        let calls: Vec<_> = ["A.a", "B.b"]
            .into_iter()
            .map(|m| {
                let conn = conn.clone();
                std::thread::spawn(move || conn.call(Some("s"), m, json!({}), 5 * SEC))
            })
            .collect();
        let first = read_call(&mut from);
        let second = read_call(&mut from);
        assert_eq!(first["sessionId"], "s");
        // Answered in the opposite order, cut at an awkward place.
        for call in [second, first] {
            let reply = json!({"id": call["id"], "result": {"was": call["method"]}}).to_string();
            let (a, b) = reply.as_bytes().split_at(7);
            to.write_all(a).unwrap();
            std::thread::sleep(Duration::from_millis(10));
            to.write_all(&[b, &[0]].concat()).unwrap();
        }
        for (call, name) in calls.into_iter().zip(["A.a", "B.b"]) {
            assert_eq!(call.join().unwrap().unwrap()["was"], name);
        }
    }

    #[test]
    fn a_refused_call_carries_the_reason() {
        let (conn, mut from, mut to) = peer();
        let call = std::thread::spawn(move || conn.call(None, "A.a", json!({}), 5 * SEC));
        let id = read_call(&mut from)["id"].clone();
        write!(
            to,
            "{}\0",
            json!({"id": id, "error": {"code": -1, "message": "no"}})
        )
        .unwrap();
        assert_eq!(
            call.join().unwrap(),
            Err(Error::Protocol {
                method: "A.a".into(),
                message: "no".into()
            })
        );
    }

    #[test]
    fn events_go_to_the_session_that_asked_in_order() {
        let (conn, _from, mut to) = peer();
        let gone = conn.subscribe(Some("one"), &["P.x"]);
        drop(gone);
        let events = conn.subscribe(Some("one"), &["P.x"]);
        let also = conn.subscribe(Some("one"), &["P.y", "P.x"]);
        for (session, n) in [("two", 0), ("one", 1), ("one", 2)] {
            write!(
                to,
                "{}\0",
                json!({"method": "P.x", "sessionId": session, "params": {"n": n}})
            )
            .unwrap();
        }
        #[derive(Deserialize)]
        struct N {
            n: u32,
        }
        for want in [1, 2] {
            let event = events.next(SEC).unwrap().unwrap();
            assert_eq!(event.params::<N>().unwrap().n, want);
        }
        assert_eq!(also.next(SEC).unwrap().unwrap().method, "P.x");
        assert!(events.next(Duration::from_millis(20)).unwrap().is_none());
    }

    #[test]
    fn a_silent_browser_times_out_and_the_connection_lives_on() {
        let (conn, mut from, mut to) = peer();
        let r = conn.call(None, "A.a", json!({}), Duration::from_millis(30));
        assert!(matches!(r, Err(Error::Timeout { .. })), "{r:?}");
        let late = read_call(&mut from)["id"].clone();
        write!(to, "{}\0", json!({"id": late, "result": {}})).unwrap();
        let next = {
            let conn = conn.clone();
            std::thread::spawn(move || conn.call(None, "B.b", json!({}), 5 * SEC))
        };
        let id = read_call(&mut from)["id"].clone();
        write!(to, "{}\0", json!({"id": id, "result": {"ok": true}})).unwrap();
        assert_eq!(next.join().unwrap().unwrap()["ok"], true);
    }

    #[test]
    fn a_browser_that_stops_reading_does_not_block_a_call() {
        let (conn, _from, _to) = peer();
        let start = Instant::now();
        let big = "x".repeat(4 << 20);
        let r = conn.call(
            None,
            "A.a",
            json!({ "big": big }),
            Duration::from_millis(100),
        );
        assert!(matches!(r, Err(Error::Timeout { .. })), "{r:?}");
        assert!(start.elapsed() < 3 * SEC);
        // Half a message went out, so nothing more can be said.
        assert!(conn.is_closed());
    }

    #[test]
    fn a_closed_pipe_ends_every_waiter() {
        let (conn, from, to) = peer();
        let events = conn.subscribe(None, &["P.x"]);
        let waiting: Vec<_> = (0..4)
            .map(|_| {
                let conn = conn.clone();
                std::thread::spawn(move || conn.call(None, "A.a", json!({}), 60 * SEC))
            })
            .collect();
        std::thread::sleep(Duration::from_millis(50));
        drop((from, to));
        for w in waiting {
            assert!(matches!(w.join().unwrap(), Err(Error::Closed(_))));
        }
        assert!(matches!(events.next(60 * SEC), Err(Error::Closed(_))));
        let late = conn.subscribe(None, &["P.x"]);
        assert!(matches!(late.next(60 * SEC), Err(Error::Closed(_))));
        assert!(matches!(
            conn.call(None, "A.a", json!({}), 60 * SEC),
            Err(Error::Closed(_))
        ));
    }

    #[test]
    fn a_call_that_is_not_waited_for_is_answered_once_either_way() {
        let (conn, mut from, mut to) = peer();
        let (tx, rx) = mpsc::channel();
        let ask = |method| {
            let tx = tx.clone();
            conn.ask(None, method, json!({}), move |r| tx.send(r).unwrap());
        };
        ask("A.a");
        let id = read_call(&mut from)["id"].clone();
        write!(to, "{}\0", json!({"id": id, "result": {"ok": 1}})).unwrap();
        assert_eq!(rx.recv_timeout(SEC).unwrap().unwrap()["ok"], 1);
        // One on its way when the browser goes, and one after that.
        ask("B.b");
        read_call(&mut from);
        let watched = conn.watch(None, &["P.x"], |_| {});
        drop((from, to));
        assert!(matches!(rx.recv_timeout(SEC).unwrap(), Err(Error::Closed(_))));
        ask("C.c");
        assert!(matches!(rx.recv_timeout(SEC).unwrap(), Err(Error::Closed(_))));
        drop(watched);
    }

    #[test]
    fn a_watcher_hears_of_the_end_by_being_dropped() {
        struct Told(Sender<&'static str>);
        impl Drop for Told {
            fn drop(&mut self) {
                let _ = self.0.send("over");
            }
        }
        let (conn, from, mut to) = peer();
        let (tx, rx) = mpsc::channel();
        let told = Told(tx);
        let _watch = conn.watch(Some("s"), &["P.x"], move |event| {
            let _ = told.0.send(event.method);
        });
        write!(to, "{}\0", json!({"method": "P.x", "sessionId": "s", "params": {}})).unwrap();
        assert_eq!(rx.recv_timeout(SEC).unwrap(), "P.x");
        drop((from, to));
        assert_eq!(rx.recv_timeout(SEC).unwrap(), "over");
    }

    /// A crashed browser whose pipe end lives on in some other process.
    #[test]
    fn a_dead_process_ends_the_connection_even_with_the_pipe_open() {
        let (_their_in, our_out) = pipe().unwrap();
        let (our_in, _their_out) = pipe().unwrap();
        let conn = Connection::new(our_in, our_out, || false).unwrap();
        let r = conn.call(None, "A.a", json!({}), 60 * SEC);
        assert!(matches!(r, Err(Error::Closed(_))), "{r:?}");
    }
}
