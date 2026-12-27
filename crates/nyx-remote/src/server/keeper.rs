//! The one thread that speaks to the host on the server's own account: it
//! tells it what changed, asks for the workspace and shows it to the phones,
//! makes a new pairing code when the time of the last one is up, and forgets the
//! uploads of which nothing more comes and the phones that never came.

use std::sync::Arc;
use std::time::Instant;

use super::Notice;
use super::desk::Job;
use super::shared::Shared;
use crate::limits::MAX_MESSAGE;
use crate::wire;
use crate::wire::FromMac;

pub(crate) fn run(shared: &Shared) {
    loop {
        // This alone makes the new code, and leaves the notice of it.
        let left = shared.book(|book, now| book.left(now));
        let idle = shared.uploads.tidy(Instant::now(), shared.timing.upload);
        let (dropped, awaited) = shared.devices.drop_awaited(shared.timing.clock.now(), shared.timing.awaits);
        if dropped {
            shared.desk.tell(Notice::DevicesChanged);
        }
        match shared.desk.next([left, idle, awaited].into_iter().flatten().min()) {
            Job::Tell(notice) => shared.host.notice(notice),
            Job::Show => show(shared),
            Job::Look => {}
            Job::End => return,
        }
    }
}

/// Ask the host once, and show all who watch what it says.
fn show(shared: &Shared) {
    let watchers = shared.peers.watchers();
    if watchers.is_empty() {
        return;
    }
    // Before the host is asked: a change from here on may not be in what it
    // says, and has to count.
    shared.desk.watched();
    let workspace = shared.host.workspace().map(|workspace| wire::bytes(&FromMac::Workspace { workspace: workspace.tidy() }));
    match workspace {
        Ok(bytes) if bytes.len() <= MAX_MESSAGE => {
            let bytes: Arc<[u8]> = bytes.into();
            watchers.iter().for_each(|outbox| outbox.show(&bytes));
            shared.desk.rest(shared.timing.gap, false);
        }
        _ => shared.desk.rest(shared.timing.retry, true),
    }
}
