//! Runs a session on a thread of its own: finds the key, starts the
//! microphone, opens the socket, and carries messages between them.

use std::convert::Infallible;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use crate::audio::{self, Resampler};
use crate::flow::{Act, Flow};
use crate::key::Key;
use crate::mic::Mic;
use crate::protocol::{self, ServerMessage};
use crate::socket::{Socket, SocketEvent};
use crate::source::{Feed, Source};
use crate::supply::{Due, Supply};
use crate::{Event, Options, Reason};

/// How often the flow is asked what is due when nothing happens. As often as
/// it may have to send silence.
const TICK: Duration = Duration::from_millis(100);
/// Sound comes in blocks of about a tenth of a second. When the app says that
/// it is enough, the block with the end of the last word is still being
/// filled, and is waited for this long.
const LAST_BLOCK: Duration = Duration::from_millis(200);

/// What the session's thread is told.
pub(crate) enum Msg {
    Key(Option<Key>),
    Allowed(bool),
    /// `rate` when it is not the one the source gave at its start.
    Sound { samples: Vec<i16>, rate: Option<u32> },
    Socket(SocketEvent),
    Commit,
    Finish,
    Stop,
}

/// One stretch of listening. Dropping it stops it.
///
/// No call here blocks, so all may be made on the main thread.
pub struct Session {
    /// `None` once the session was told to end.
    to: Option<Sender<Msg>>,
}

impl Session {
    /// Starts to listen to the microphone. `key` is called on a thread of its
    /// own, as [`Key::find`] may take seconds; `on_event` on the session's
    /// thread. The last event is always the only [`Event::Stopped`].
    pub fn start(
        options: Options,
        key: impl FnOnce() -> Option<Key> + Send + 'static,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Session {
        Session::start_with(options, key, Mic::default, on_event)
    }

    /// The same with another source of sound, made by `source` on the
    /// session's thread.
    pub fn start_with<S: Source>(
        options: Options,
        key: impl FnOnce() -> Option<Key> + Send + 'static,
        source: impl FnOnce() -> S + Send + 'static,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Session {
        let (to, from) = mpsc::channel();
        let session = Session { to: Some(to.clone()) };
        let found = to.clone();
        std::thread::spawn(move || {
            // A panic there counts as no key, or we would wait for it forever.
            let key = catch_unwind(AssertUnwindSafe(key)).unwrap_or(None);
            let _ = found.send(Msg::Key(key));
        });
        std::thread::spawn(move || {
            // However this ends, the microphone is off and the socket closed
            // before the app hears that it is over, and it always hears it.
            let ended = catch_unwind(AssertUnwindSafe(|| {
                let mut worker = Worker {
                    options,
                    source: source(),
                    to,
                    on_event: &on_event,
                    key: None,
                    flow: None,
                    socket: None,
                    resampler: None,
                    supply: Supply::new(Instant::now()),
                    asked: false,
                    last_block: None,
                };
                let Err(reason) = worker.work(&from);
                worker.source.stop();
                reason
            }));
            let fault = |_| Reason::Mic("voice stopped because of a fault in NyX".into());
            on_event(Event::Stopped(ended.unwrap_or_else(fault)));
        });
        session
    }

    /// Ends the segment now, without waiting for a pause.
    ///
    /// With [`Segments::Pause`](crate::Segments::Pause) the service only goes
    /// by what it hears, so it is given a pause: silence, until the final
    /// text is there. What is said meanwhile is kept and sent after it.
    pub fn commit(&self) {
        self.tell(Msg::Commit);
    }

    /// Turns the microphone off, a moment later so that the last word is whole,
    /// and ends once the text of what was said so far has come. That is given
    /// three seconds, or with [`Segments::Pause`](crate::Segments::Pause) the
    /// pause and two more, in which the service is sent silence; when nothing
    /// was being said, all of that time passes. It is given longer when much
    /// was said before the service was ready. Another session may start
    /// meanwhile.
    pub fn finish(mut self) {
        self.tell(Msg::Finish);
        self.to = None;
    }

    /// Ends at once. Text that has not come yet is lost.
    pub fn stop(self) {}

    fn tell(&self, msg: Msg) {
        if let Some(to) = &self.to {
            // It may have ended by itself.
            let _ = to.send(msg);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.tell(Msg::Stop);
    }
}

struct Worker<'a, S, F> {
    options: Options,
    source: S,
    to: Sender<Msg>,
    on_event: &'a F,
    key: Option<Key>,
    /// There once the microphone runs.
    flow: Option<Flow>,
    socket: Option<Socket>,
    resampler: Option<Resampler>,
    supply: Supply,
    /// The person was asked whether we may listen.
    asked: bool,
    /// The app wants to finish: until when the last block of sound may come.
    last_block: Option<Instant>,
}

impl<S: Source, F: Fn(Event)> Worker<'_, S, F> {
    /// `Err` is the way out from anywhere; there is no other.
    fn work(&mut self, from: &Receiver<Msg>) -> Result<Infallible, Reason> {
        match self.source.allowed() {
            Some(true) => self.start_source()?,
            Some(false) => return Err(Reason::MicDenied),
            // Asked once there is a key: without one there is no use for it.
            None => {}
        }
        loop {
            let wait = match self.last_block {
                Some(until) => until.saturating_duration_since(Instant::now()).min(TICK),
                None => TICK,
            };
            match from.recv_timeout(wait) {
                Ok(msg) => self.take(msg)?,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Reason::Asked),
            }
            let now = Instant::now();
            if self.last_block.is_some_and(|until| now >= until) {
                self.finish(now)?;
            }
            // Not while the last block is awaited: that is over in a moment, and
            // running idle just then would hide that the app asked.
            if self.socket.is_some() && self.last_block.is_none() {
                self.with_flow(|flow| flow.tick(now))?;
            }
            self.restart_dry_source(now)?;
        }
    }

    fn take(&mut self, msg: Msg) -> Result<(), Reason> {
        let now = Instant::now();
        match msg {
            Msg::Key(None) => Err(Reason::NoKey),
            Msg::Key(key) => {
                self.key = key;
                if self.flow.is_none() {
                    self.asked = true;
                    let to = self.to.clone();
                    self.source.ask(Box::new(move |yes| {
                        let _ = to.send(Msg::Allowed(yes));
                    }));
                }
                self.open_socket()
            }
            Msg::Allowed(false) => Err(Reason::MicDenied),
            Msg::Allowed(true) => {
                self.start_source()?;
                self.open_socket()
            }
            Msg::Sound { samples, rate } => {
                self.supply.sound(now);
                let (Some(flow), Some(resampler)) = (&self.flow, &mut self.resampler) else {
                    return Ok(());
                };
                if let Some(rate) = rate.filter(|&rate| rate != resampler.from()) {
                    *resampler = Resampler::new(rate, flow.rate());
                }
                let samples = resampler.push(samples);
                self.with_flow(|flow| flow.sound(&samples))?;
                if self.last_block.is_some() {
                    self.finish(now)?;
                }
                Ok(())
            }
            Msg::Socket(SocketEvent::Text(frame)) => {
                let message = protocol::parse(&frame);
                if matches!(&message, ServerMessage::Error { kind, .. } if kind == "auth_error") {
                    self.forget_key();
                }
                self.with_flow(|flow| flow.heard(message, now))
            }
            Msg::Socket(SocketEvent::Closed { why, key_refused }) => {
                if key_refused {
                    self.forget_key();
                }
                Err(match &self.flow {
                    Some(flow) => flow.closed(why),
                    None => Reason::Network(why),
                })
            }
            Msg::Commit => self.with_flow(|flow| flow.commit(now)),
            Msg::Finish => {
                if self.flow.is_none() {
                    // Without a key yet, macOS did not ask anything.
                    return Err(if self.asked { Reason::MicUnasked } else { Reason::Asked });
                }
                // It may be finishing by itself.
                if self.flow.as_ref().is_some_and(|flow| !flow.finishing()) {
                    self.last_block = Some(now + LAST_BLOCK);
                }
                Ok(())
            }
            Msg::Stop => Err(Reason::Asked),
        }
    }

    /// The last sound is here.
    fn finish(&mut self, now: Instant) -> Result<(), Reason> {
        self.last_block = None;
        self.source.stop();
        if let Some(why) = self.supply.never_heard(now) {
            return Err(Reason::Mic(why));
        }
        self.with_flow(|flow| flow.finish(now))
    }

    fn forget_key(&self) {
        if let Some(key) = &self.key {
            key.forget();
        }
    }

    fn with_flow(&mut self, step: impl FnOnce(&mut Flow) -> Vec<Act>) -> Result<(), Reason> {
        let acts = self.flow.as_mut().map(step).unwrap_or_default();
        for act in acts {
            match act {
                Act::Send(text) => {
                    if let Some(socket) = &self.socket {
                        socket.send(&text);
                    }
                }
                Act::Tell(event) => (self.on_event)(event),
                Act::MicOff => self.source.stop(),
                Act::End(reason) => return Err(reason),
            }
        }
        Ok(())
    }

    fn start_source(&mut self) -> Result<(), Reason> {
        let rate = self.source.start(Feed(self.to.clone()));
        let now = Instant::now();
        self.supply.started(now, rate.as_ref().err().cloned());
        let rate = match rate {
            Ok(rate) => rate,
            // It worked before, so it may again once the devices have settled.
            Err(_) if self.flow.is_some() => return Ok(()),
            Err(why) => return Err(Reason::Mic(why)),
        };
        let o = &self.options;
        let flow = self.flow.get_or_insert_with(|| {
            Flow::new(audio::sending_rate(rate), o.segments, o.idle, now)
        });
        // The rate the session was opened with stays, whatever the next
        // device has.
        self.resampler = Some(Resampler::new(rate, flow.rate()));
        Ok(())
    }

    fn restart_dry_source(&mut self, now: Instant) -> Result<(), Reason> {
        if self.last_block.is_some() || self.flow.as_ref().is_none_or(Flow::finishing) {
            return Ok(());
        }
        match self.supply.due(now) {
            Due::Nothing => Ok(()),
            Due::Restart => {
                self.source.stop();
                self.start_source()
            }
            Due::GiveUp(why) => self.with_flow(|flow| flow.end(Reason::Mic(why), now)),
        }
    }

    /// Opens the socket once there is both a key and a sample rate.
    fn open_socket(&mut self) -> Result<(), Reason> {
        let (Some(key), Some(flow), None) = (&self.key, &mut self.flow, &self.socket) else {
            return Ok(());
        };
        let o = &self.options;
        let url = protocol::url(o.model, flow.rate(), o.segments, o.language.as_deref());
        flow.opening(Instant::now());
        let to = self.to.clone();
        let socket = Socket::open(&url, key, move |event| {
            let _ = to.send(Msg::Socket(event));
        });
        let invalid = || Reason::Network("the address of the service is not valid".into());
        self.socket = Some(socket.ok_or_else(invalid)?);
        Ok(())
    }
}
