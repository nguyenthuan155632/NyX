//! Requests that may take the app long, such as a commit with its hooks. Each
//! has a thread of its own, so that the phone goes on meanwhile: it could not
//! even tell a Mac at work from one that is gone.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use super::connection::Visit;
use super::dispatch;
use super::session::reply;
use crate::limits::{MAX_ERRANDS, MAX_ERRANDS_IN_ALL};
use crate::outbox::Outbox;
use crate::request::Request;

/// How many a connection, or the server, has under way: each has one of these.
#[derive(Default)]
pub(crate) struct Errands(Arc<()>);

/// Whether `request` is one of them.
pub(crate) fn is_long(request: &Request) -> bool {
    matches!(
        request,
        Request::GitRefresh { .. }
            | Request::FindingsRefresh
            | Request::GitCommit { .. }
            | Request::GitDiscard { .. }
            | Request::GitUndoDiscard { .. }
            | Request::GitWriteMessage { .. }
            | Request::AgentCommands { .. }
            | Request::AgentLike { .. }
            | Request::SessionOptions
            | Request::NewSession(_)
            | Request::AgentPicture { .. }
            | Request::TermPicture { .. }
            | Request::LookShot { .. }
            | Request::NotePicture { .. }
    )
}

impl Errands {
    /// Do what the phone asks and send the reply once it is done. An error when
    /// it is not even begun.
    pub(crate) fn start(&self, visit: &Visit, outbox: &Arc<Outbox>, id: u64, request: Request) -> Result<(), String> {
        if Arc::strong_count(&self.0) > MAX_ERRANDS {
            return Err(format!("NyX is still busy with {MAX_ERRANDS} other things for this phone"));
        }
        let all = &visit.shared.errands.0;
        if Arc::strong_count(all) > MAX_ERRANDS_IN_ALL {
            return Err("NyX is still busy with what phones asked for before: try again shortly".into());
        }
        let (counted, outbox) = ((self.0.clone(), all.clone()), outbox.clone());
        let glance = if let Request::LookShot { target, .. } = &request { Some((visit.id, *target)) } else { None };
        let work = move |shared: Arc<super::shared::Shared>| {
            // Whatever comes of it, there is one reply.
            let outcome = catch_unwind(AssertUnwindSafe(|| dispatch::host(&shared, request, &|| outbox.is_closed()))).unwrap_or_else(|_| Err("something went wrong in NyX".into()));
            if let (Some((peer, target)), Ok(_)) = (glance, &outcome) {
                shared.gaze.glanced(peer, target);
            }
            drop(counted);
            if !outbox.send(reply(id, outcome)) {
                outbox.abandon();
            }
        };
        visit.shared.spawn("remote errand", work).map_err(|error| format!("NyX could not begin: {error}"))
    }
}
