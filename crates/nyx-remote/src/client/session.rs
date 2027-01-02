//! A connection of a paired phone: requests and their replies, and what the
//! Mac sends on its own.

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::net::TcpStream;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::dial::dial;
use super::error::{ConnectError, RequestError};
use super::events::{Event, Events};
use super::held::Held;
use super::talks::Agents;
use crate::frame;
use crate::id::{DeviceId, Key};
use crate::incoming::Incoming;
use crate::limits::{MAX_MESSAGE, PROTOCOL};
use crate::noise::{self, Failure};
use crate::outbox::Outbox;
use crate::preamble::{Purpose, Status};
use crate::seal::{Opener, Sealer};
use crate::sync::lock;
use crate::timed::Timed;
use crate::timing::Timing;
use crate::topic::Topic;
use crate::request::Request;
use crate::wire::{self, Call, FromMac, Reply, Welcome, feature};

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

pub(super) struct Inner {
    pub stream: Arc<TcpStream>,
    pub outbox: Outbox,
    pub events: Events,
    pub waiting: Mutex<Waiting>,
    /// The panes that are open. Locked while an event of one is added, so that
    /// none comes after the pane was closed.
    pub held: Mutex<Held>,
    /// The conversations that are open, locked in the same way.
    pub agents: Mutex<Agents>,
    /// What else is watched, locked in the same way.
    pub watched: Mutex<BTreeSet<Topic>>,
    /// The id of the last request.
    pub last: AtomicU64,
}

/// The requests that have no reply yet.
#[derive(Default)]
pub(super) struct Waiting {
    pub calls: HashMap<u64, SyncSender<Reply>>,
    /// Why there will be none.
    pub closed: Option<String>,
}

const FULL: &str = "too much waits to be sent to the Mac";

/// A request that is on its way. Whoever drops it does not hear what came of it.
pub struct Pending<'a> {
    inner: &'a Inner,
    id: u64,
    wait: Receiver<Reply>,
}

impl Pending<'_> {
    /// Wait for the reply, for `timeout` at most.
    pub fn wait(self, timeout: Duration) -> Result<Reply, RequestError> {
        match self.wait.recv_timeout(timeout) {
            Ok(reply) => Ok(reply),
            Err(RecvTimeoutError::Timeout) => Err(self.failed(RequestError::TimedOut)),
            Err(RecvTimeoutError::Disconnected) => Err(self.failed(RequestError::NotSent(FULL.into()))),
        }
    }

    /// `error`, or that the session is over when that is why.
    fn failed(&self, error: RequestError) -> RequestError {
        lock(&self.inner.waiting).closed.clone().map_or(error, RequestError::Closed)
    }
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        lock(&self.inner.waiting).calls.remove(&self.id);
    }
}

impl Session {
    /// Connect to the Mac at `addr`, a `host:port`, and say hello. All of it
    /// takes `timeout` at most.
    pub fn connect(addr: &str, credentials: &Credentials, app_version: &str, timeout: Duration) -> Result<Self, ConnectError> {
        Self::connect_knowing(addr, credentials, app_version, &[], timeout)
    }

    /// The same, and say that what the Mac sends unasked of these
    /// [features](crate::feature) is understood, such as
    /// [`AGENT_NOTES`](crate::feature::AGENT_NOTES). A Mac without them sends nothing
    /// of them.
    pub fn connect_knowing(addr: &str, credentials: &Credentials, app_version: &str, knows: &[&str], timeout: Duration) -> Result<Self, ConnectError> {
        connect_with(addr, credentials, app_version, knows, timeout, &Timing::default())
    }

    /// What the Mac said of itself.
    pub fn welcome(&self) -> &Welcome {
        &self.welcome
    }

    /// Ask for something and wait for the reply, for `timeout` at most. That
    /// the Mac does not do it is a [`Reply`] too, one that is not `ok`.
    pub fn request(&self, request: Request, timeout: Duration) -> Result<Reply, RequestError> {
        self.send(request)?.wait(timeout)
    }

    /// Ask for something, and wait for the reply later. Requests go to the Mac
    /// in the order in which this is called, so several can be on their way at
    /// once: that takes one round trip, not one for each.
    pub fn send(&self, request: Request) -> Result<Pending<'_>, RequestError> {
        if request.is_of_council() && !self.welcome.has(feature::COUNCIL) {
            return Err(RequestError::NotSent("the NyX on the Mac has no Council".into()));
        }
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
        let pending = Pending { inner: &self.inner, id, wait };
        // Before it is sent: the reply may be here before `send` returns.
        self.inner.asks(id, &request);
        if self.inner.outbox.send(message) {
            return Ok(pending);
        }
        self.inner.unsent(id);
        Err(pending.failed(RequestError::NotSent(FULL.into())))
    }

    /// Wait for the next event, for `timeout` at most; `None` when there was
    /// none. Only the newest workspace is given, and of each pane that is open
    /// only its newest screen and conversation. The same goes for what else is
    /// watched. After [`Event::Closed`] every call gives that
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
pub(crate) fn connect_with(addr: &str, credentials: &Credentials, app_version: &str, knows: &[&str], timeout: Duration, timing: &Timing) -> Result<Session, ConnectError> {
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
    let hello = Request::Hello { app: app_version.into(), proto: PROTOCOL, knows: knows.iter().map(|feature| feature.to_string()).collect() };
    let welcome = greet(&mut io, &mut sealer, &mut opener, &hello)?;

    let stream = Arc::new(answer.stream);
    let inner = Arc::new(Inner { stream: stream.clone(), outbox: Outbox::default(), events: Events::default(), waiting: Mutex::default(), held: Mutex::default(), agents: Mutex::default(), watched: Mutex::default(), last: AtomicU64::new(HELLO) });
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
