//! A paired phone that is connected: its requests one after the other, and
//! beside them whatever is sent to it.

use std::io::{self, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::thread;

use super::connection::Visit;
use super::dispatch::{self, Then};
use super::errands::{self, Errands};
use super::pairing::failed;
use super::terminal;
use crate::frame;
use crate::id::DeviceId;
use crate::incoming::Incoming;
use crate::limits::MAX_MESSAGE;
use crate::noise::{self, Failure};
use crate::outbox::Outbox;
use crate::preamble::{Purpose, Status};
use crate::timed::{self, Timed};
use crate::topic::Topic;
use crate::request::Request;
use crate::wire::{self, FromMac, Numbered, Reply};

pub(crate) fn serve(visit: &Visit, mut io: Timed, device: DeviceId) -> io::Result<()> {
    let shared = &visit.shared;
    let Some(key) = shared.devices.key(&device) else {
        return visit.refuse(&mut io, Status::UnknownDevice);
    };
    io.write_all(&[Status::Ok as u8])?;
    let proved = match noise::hear(&mut io, &key.0, &Purpose::Session(device).preamble()) {
        Ok(proved) => proved,
        Err(Failure::Key) => return visit.wrong_key(&mut io),
        Err(Failure::Io(error)) => return Err(error),
    };
    let (mut sealer, mut opener) = proved.answer(&mut io).map_err(failed)?;

    // What was heard so far may be a recording of the phone. This cannot be:
    // it is sealed with keys that are new on both sides.
    let first = opener.message(|body| frame::read(&mut io, body))?;
    let Some((id, request)) = wire::read_call(&first) else { return Ok(()) };
    let Ok(Request::Hello { knows, .. }) = request else {
        let error = Err("the first request has to be hello".into());
        sealer.send(&mut io, &reply(id, error))?;
        timed::part(&visit.stream, shared.timing.refusal);
        return Ok(());
    };
    let outbox = Arc::new(Outbox::knowing(&knows));
    if !shared.meet(visit.id, device, &outbox) {
        return Ok(());
    }
    outbox.send(reply(id, dispatch::welcome(visit)));

    let mut incoming = Incoming::new(visit.stream.clone(), opener, shared.timing.silence);
    thread::scope(|scope| {
        let writer = thread::Builder::new().name("remote writer".into()).spawn_scoped(scope, || {
            let sent = outbox.run(&visit.stream, &mut sealer, shared.timing.silence, None);
            if sent.is_err() {
                let _ = visit.stream.shutdown(Shutdown::Both);
            }
        })?;
        let _ending = Ending { outbox: &outbox, stream: &visit.stream };
        if listen(visit, device, &mut incoming, &outbox) {
            outbox.finish();
            let _ = writer.join();
            timed::part(&visit.stream, shared.timing.refusal);
        }
        Ok(())
    })
}

/// Ends the writer once nobody listens to the phone any more, also when that is
/// because the host panicked: its thread is waited for.
struct Ending<'a> {
    outbox: &'a Outbox,
    stream: &'a TcpStream,
}

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        self.outbox.abandon();
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Do what the phone asks until the connection ends. Whether that is because
/// the phone was told goodbye, which still has to be sent.
fn listen(visit: &Visit, device: DeviceId, incoming: &mut Incoming, outbox: &Arc<Outbox>) -> bool {
    let errands = Errands::default();
    while let Ok(message) = incoming.next() {
        let Some((id, request)) = wire::read_call(&message) else { return false };
        let (outcome, then) = match request {
            // Its reply comes later, unless it is not even begun.
            Ok(request) if errands::is_long(&request) => match errands.start(visit, outbox, id, request) {
                Ok(()) => continue,
                Err(error) => (Err(error), Then::Nothing),
            },
            Ok(request) => dispatch::answer(visit, outbox, device, request),
            Err(error) => (Err(error), Then::Nothing),
        };
        let reply = reply(id, outcome);
        let sent = match &then {
            Then::View { pane, screen } => outbox.open_term(reply, *pane, screen.clone()),
            Then::Show { topic, shot, .. } => outbox.open_topic(reply, topic.clone(), shot.clone()),
            Then::Look { target, revision } => outbox.expect_topic(reply, Topic::Look(*target), *revision),
            Then::Notes => outbox.open_notes(reply, visit.shared.notes.board()),
            Then::Follow { whose, moment } => outbox.open_agent(reply, whose.clone(), moment.clone()),
            _ => outbox.send(reply),
        };
        // A phone that leaves this many replies unread has stopped listening.
        if !sent {
            return false;
        }
        match then {
            Then::Nothing => {}
            Then::View { pane, screen } => terminal::begin(visit, outbox, pane, screen.revision),
            Then::Follow { whose, .. } => visit.shared.agents.begin(&whose, visit.id),
            Then::Show { topic, mark, .. } => {
                if let Some(watches) = visit.shared.watches(&topic) {
                    watches.begin(topic, visit.id, outbox, mark);
                }
            }
            // One may have come before the outbox took any.
            Then::Notes => outbox.show_notes(&visit.shared.notes.board()),
            Then::Look { target, .. } => visit.shared.gaze.begin(visit.id, &target),
            Then::Watch => {
                outbox.show_again();
                let first = visit.shared.peers.watch(visit.id);
                visit.shared.desk.watch(first);
            }
            Then::Close => return true,
        }
    }
    false
}

/// What does not fit into a message is not worth the connection.
pub(crate) fn reply(id: u64, outcome: Result<serde_json::Value, String>) -> Vec<u8> {
    let bytes = |outcome| wire::bytes(&FromMac::Reply(Numbered { id, reply: Reply::from(outcome) }));
    let whole = bytes(outcome);
    if whole.len() <= MAX_MESSAGE { whole } else { bytes(Err("the answer is too long to send".into())) }
}
