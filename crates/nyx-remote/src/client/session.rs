//! A connection of a paired phone: requests and their replies, and what the
//! Mac sends on its own.

use std::collections::HashMap;
use std::io;
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::dial::dial;
use super::error::{ConnectError, RequestError, lost};
use super::events::{Event, Events};
use super::held::{Held, Outcome};
use crate::frame;
use crate::id::{DeviceId, Key};
use crate::incoming::Incoming;
use crate::limits::{MAX_MESSAGE, PROTOCOL};
use crate::noise::{self, Failure};
use crate::outbox::Outbox;
use crate::preamble::{Purpose, Status};
use crate::seal::{Opener, Sealer};
use crate::sync::lock;
use crate::term::TermStatus;
use crate::timed::Timed;
use crate::timing::Timing;
use crate::wire::{self, Call, FromMac, Numbered, Reply, Request, Welcome};

/// How a paired phone proves which one it is. `key` is a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    pub device_id: DeviceId,
    pub key: Key,
}

/// A connection to the Mac. It can be used from several threads at once, stays
/// open by itself, and is closed when dropped.
pub struct Session {
    inner: Arc<Inner>,
    welcome: Welcome,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

struct Inner {
    stream: Arc<TcpStream>,
    outbox: Outbox,
    events: Events,
    waiting: Mutex<Waiting>,
    /// The panes that are open. Locked while an event of one is added, so that
    /// none comes after the pane was closed.
    held: Mutex<Held>,
    /// The id of the last request.
    last: AtomicU64,
}

/// The requests that have no reply yet.
#[derive(Default)]
struct Waiting {
    calls: HashMap<u64, SyncSender<Reply>>,
    /// Why there will be none.
    closed: Option<String>,
}

impl Session {
    /// Connect to the Mac at `addr`, a `host:port`, and say hello. All of it
    /// takes `timeout` at most.
    pub fn connect(addr: &str, credentials: &Credentials, app_version: &str, timeout: Duration) -> Result<Self, ConnectError> {
        connect_with(addr, credentials, app_version, timeout, &Timing::default())
    }

    /// What the Mac said of itself.
    pub fn welcome(&self) -> &Welcome {
        &self.welcome
    }

    /// Ask for something and wait for the reply, for `timeout` at most. That
    /// the Mac does not do it is a [`Reply`] too, one that is not `ok`.
    pub fn request(&self, request: Request, timeout: Duration) -> Result<Reply, RequestError> {
        let id = self.inner.fresh();
        let message = wire::bytes(&Call { id, request: &request });
        if message.len() > MAX_MESSAGE {
            return Err(RequestError::NotSent("the request is too long".into()));
        }
        let (reply, wait) = mpsc::sync_channel(1);
        {
            let mut waiting = lock(&self.inner.waiting);
            if let Some(reason) = &waiting.closed {
                return Err(RequestError::Closed(reason.clone()));
            }
            waiting.calls.insert(id, reply);
        }
        // Before it is sent: the reply may be here before `send` returns.
        match request {
            Request::TermOpen { pane } => lock(&self.inner.held).open(id, pane),
            Request::TermClose { pane } => self.inner.close_term(pane),
            _ => {}
        }
        let sent = self.inner.outbox.send(message);
        if !sent {
            lock(&self.inner.held).unsent(id);
        }
        let error = match sent.then(|| wait.recv_timeout(timeout)) {
            Some(Ok(reply)) => return Ok(reply),
            Some(Err(RecvTimeoutError::Timeout)) => RequestError::TimedOut,
            Some(Err(RecvTimeoutError::Disconnected)) | None => RequestError::NotSent("too much waits to be sent to the Mac".into()),
        };
        let mut waiting = lock(&self.inner.waiting);
        waiting.calls.remove(&id);
        Err(waiting.closed.clone().map_or(error, RequestError::Closed))
    }

    /// Wait for the next event, for `timeout` at most; `None` when there was
    /// none. Only the newest workspace is given, and of each pane that is open
    /// only its newest screen. After [`Event::Closed`] every call gives that
    /// again.
    pub fn next_event(&self, timeout: Duration) -> Option<Event> {
        self.inner.events.next(timeout)
    }

    /// Close the connection. Whoever waits for a reply or an event is told so.
    pub fn close(&self) {
        self.inner.end("this phone closed the connection");
        for thread in lock(&self.threads).drain(..) {
            let _ = thread.join();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

/// [`Session::connect`], with other times than usual.
pub(crate) fn connect_with(addr: &str, credentials: &Credentials, app_version: &str, timeout: Duration, timing: &Timing) -> Result<Session, ConnectError> {
    let until = Instant::now() + timeout;
    let purpose = Purpose::Session(credentials.device_id);
    let answer = dial(&[addr.to_owned()], &purpose, until).ok_or(ConnectError::NotAnswering)?;
    match answer.status {
        Status::Ok => {}
        Status::UnknownDevice => return Err(ConnectError::Unpaired),
        Status::Busy => return Err(ConnectError::Busy),
        Status::Version => return Err(ConnectError::Version),
        Status::PairingNotOpen => return Err(ConnectError::Other("the Mac took this for a phone to pair".into())),
    }
    let mut io = Timed::new(&answer.stream, until);
    let (mut sealer, mut opener) = noise::call(&mut io, &credentials.key.0, &purpose.preamble()).map_err(|failure| match failure {
        Failure::Key => ConnectError::Other("the Mac has another key for this phone; it has to be paired again".into()),
        Failure::Io(error) => error.into(),
    })?;
    let hello = Request::Hello { app: app_version.into(), proto: PROTOCOL };
    let welcome = greet(&mut io, &mut sealer, &mut opener, &hello)?;

    let stream = Arc::new(answer.stream);
    let inner = Arc::new(Inner { stream: stream.clone(), outbox: Outbox::default(), events: Events::default(), waiting: Mutex::default(), held: Mutex::default(), last: AtomicU64::new(HELLO) });
    let session = Session { inner: inner.clone(), welcome, threads: Mutex::default() };
    let incoming = Incoming::new(stream, opener, timing.silence);
    let (reader, writer) = (inner.clone(), inner);
    let (silence, ping) = (timing.silence, timing.ping);
    // Without one of them, the session is dropped, which ends the other.
    session.run("remote reader", move || reader.read(incoming))?;
    session.run("remote writer", move || writer.write(sealer, silence, ping))?;
    Ok(session)
}

/// The id of the first request.
const HELLO: u64 = 1;

fn greet(io: &mut Timed, sealer: &mut Sealer, opener: &mut Opener, hello: &Request) -> Result<Welcome, ConnectError> {
    let other = |why: String| ConnectError::Other(why);
    sealer.send(io, &wire::bytes(&Call { id: HELLO, request: hello }))?;
    let reply = opener.message(|body| frame::read(io, body))?;
    match serde_json::from_slice(&reply) {
        Ok(FromMac::Reply(numbered)) if numbered.id == HELLO => {
            let welcome = numbered.reply.outcome().map_err(other)?;
            serde_json::from_value(welcome).map_err(|error| other(format!("the Mac answered something else: {error}")))
        }
        _ => Err(other("the Mac did not answer the hello of this phone".into())),
    }
}

impl Session {
    fn run(&self, name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
        let thread = thread::Builder::new().name(name.into()).spawn(work)?;
        lock(&self.threads).push(thread);
        Ok(())
    }
}

impl Inner {
    fn fresh(&self) -> u64 {
        self.last.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Take what the Mac sends until the connection ends.
    fn read(&self, mut incoming: Incoming) {
        loop {
            let message = match incoming.next() {
                Ok(message) => message,
                Err(error) => return self.end(&lost(&error)),
            };
            match serde_json::from_slice(&message) {
                Ok(FromMac::Reply(numbered)) => {
                    self.take_screen(&numbered);
                    // Nobody waits for the one to a ping, or for one too late.
                    if let Some(call) = lock(&self.waiting).calls.remove(&numbered.id) {
                        let _ = call.send(numbered.reply);
                    }
                }
                Ok(FromMac::Workspace { workspace }) => self.events.show(workspace),
                Ok(FromMac::Term { pane, news }) => {
                    let mut held = lock(&self.held);
                    let outcome = held.news(pane, news);
                    self.settle(&mut held, pane, outcome);
                }
                Ok(FromMac::TermStatus { pane, status }) => {
                    let mut held = lock(&self.held);
                    if held.over(pane) {
                        self.events.end_term(pane, status);
                    }
                }
                // A newer Mac may have more to say than this knows.
                Ok(FromMac::Unknown) => {}
                Err(error) => return self.end(&format!("the Mac sent something this app does not understand: {error}")),
            }
        }
    }

    /// The reply may be to a request for a screen. What the Mac sends next
    /// follows it, so it has to be here before anything else is read.
    fn take_screen(&self, numbered: &Numbered) {
        let mut held = lock(&self.held);
        if let Some((pane, outcome)) = held.reply(numbered.id, &numbered.reply) {
            self.settle(&mut held, pane, outcome);
        }
    }

    fn settle(&self, held: &mut Held, pane: u64, outcome: Outcome) {
        match outcome {
            Outcome::Shows(screen) => self.events.show_term(pane, screen),
            Outcome::Failed(message) => self.events.end_term(pane, TermStatus::Failed { message }),
            Outcome::Lost => {
                let id = self.fresh();
                // When it is not taken, the next delta asks again.
                if self.outbox.send(wire::bytes(&Call { id, request: &Request::TermOpen { pane } })) {
                    held.ask(id, pane);
                }
            }
            Outcome::Nothing => {}
        }
    }

    fn close_term(&self, pane: u64) {
        lock(&self.held).close(pane);
        self.events.forget_term(pane);
    }

    fn write(&self, mut sealer: Sealer, silence: Duration, ping: Duration) {
        let message = || wire::bytes(&Call { id: self.fresh(), request: &Request::Ping });
        if let Err(error) = self.outbox.run(&self.stream, &mut sealer, silence, Some((ping, &message))) {
            self.end(&lost(&error));
        }
    }

    /// The session is over. The first reason counts.
    fn end(&self, reason: &str) {
        {
            let mut waiting = lock(&self.waiting);
            waiting.closed.get_or_insert_with(|| reason.into());
            // Whoever waits for a reply notices that nobody can send it.
            waiting.calls.clear();
        }
        self.events.close(reason);
        self.outbox.abandon();
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}
