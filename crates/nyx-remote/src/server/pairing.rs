//! Pairing a phone: it proves that it has the code, says its name and gets an
//! id and a key.

use std::io::{self, ErrorKind, Write};

use super::Notice;
use super::connection::Visit;
use crate::frame;
use crate::noise::{self, Failure};
use crate::preamble::{Purpose, Status};
use crate::spake;
use crate::timed::Timed;
use crate::wire::{self, Admission, Introduction};

pub(crate) fn serve(visit: &Visit, mut io: Timed) -> io::Result<()> {
    let shared = &visit.shared;
    let attempt = match shared.book(|book, now| book.attempt(now)) {
        Ok(attempt) => attempt,
        Err(why) => return visit.refuse(&mut io, why),
    };
    io.write_all(&[Status::Ok as u8])?;

    let (exchange, ours) = spake::mac(&attempt.code);
    let mut theirs = Vec::new();
    frame::read(&mut io, &mut theirs)?;
    frame::write(&mut io, &ours)?;
    let proved = match exchange.key(&theirs) {
        Some(key) => match noise::hear(&mut io, &key, &Purpose::Pair.preamble()) {
            Ok(proved) => Some(proved),
            Err(Failure::Key) => None,
            // It went without a try, and has learned nothing.
            Err(Failure::Io(error)) => return Err(error),
        },
        None => None,
    };
    // Counted before anything is answered, so nobody gets a try for free.
    let good = shared.book(|book, now| book.settle(&attempt, proved.is_some(), now));
    let Some(proved) = proved.filter(|_| good) else {
        return visit.wrong_key(&mut io);
    };

    let (mut sealer, mut opener) = proved.answer(&mut io).map_err(failed)?;
    let introduction = opener.message(|body| frame::read(&mut io, body))?;
    let Introduction::Pair { name } = serde_json::from_slice(&introduction)?;
    let record = match shared.devices.add(&name, shared.timing.clock.now()) {
        Ok(record) => record,
        Err(error) => {
            let error = format!("the Mac could not save this phone: {error}");
            return sealer.send(&mut io, &wire::bytes(&Admission::Refused { error }));
        }
    };
    let admission = Admission::Paired { device: record.id, key: record.key.clone(), mac: shared.welcome.mac.clone() };
    if let Err(error) = sealer.send(&mut io, &wire::bytes(&admission)) {
        // The phone has no key, so there is nothing to keep.
        shared.devices.remove(&record.id);
        let _ = shared.devices.save();
        return Err(error);
    }
    shared.desk.tell(Notice::Paired { device: record.device(false) });
    shared.desk.tell(Notice::DevicesChanged);
    Ok(())
}

pub(crate) fn failed(failure: Failure) -> io::Error {
    match failure {
        Failure::Key => io::Error::new(ErrorKind::InvalidData, "another key"),
        Failure::Io(error) => error,
    }
}
