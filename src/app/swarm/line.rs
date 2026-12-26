//! The first commands of tasks that have no slot yet: each is kept here, and is
//! carried out under the ticket it has once its task goes on.

use super::*;

/// An `open` that waits, with all it takes to carry it out later.
pub(crate) struct Queued {
    pub(crate) ticket: u64,
    /// The terminal pane it was run in.
    pub(crate) terminal: u64,
    /// The page's name for the person.
    pub(crate) name: String,
    pub(crate) command: browsing::Command,
    pub(crate) timeout: Option<Duration>,
    /// When it is no longer waited for.
    pub(crate) until: Instant,
}

/// One of each session at most: the one it sent last.
#[derive(Default)]
pub(crate) struct Line(HashMap<SessionId, Queued>);

impl Line {
    /// `queued` waits for `session` from now on. Gives back the one before it,
    /// which does not any more.
    pub(crate) fn hold(&mut self, session: SessionId, queued: Queued) -> Option<Queued> {
        self.0.insert(session, queued)
    }

    pub(crate) fn take(&mut self, session: SessionId) -> Option<Queued> {
        self.0.remove(&session)
    }

    /// Takes out the one with `ticket`: whose it was.
    pub(crate) fn forget(&mut self, ticket: u64) -> Option<SessionId> {
        let session = self.0.iter().find(|(_, q)| q.ticket == ticket).map(|(&session, _)| session)?;
        self.0.remove(&session);
        Some(session)
    }

    /// Takes out all that are so.
    pub(crate) fn take_those(&mut self, are: impl Fn(SessionId, &Queued) -> bool) -> Vec<(SessionId, Queued)> {
        let which: Vec<SessionId> = self.0.iter().filter(|(session, q)| are(**session, q)).map(|(&session, _)| session).collect();
        which.into_iter().filter_map(|session| Some((session, self.0.remove(&session)?))).collect()
    }

    /// Whether a command of `session` waits.
    pub(crate) fn has(&self, session: SessionId) -> bool {
        self.0.contains_key(&session)
    }

    pub(crate) fn due(&self) -> Option<Instant> {
        self.0.values().map(|q| q.until).min()
    }
}
