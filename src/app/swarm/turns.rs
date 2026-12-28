//! How attempts end, and who goes on then. All that is said to those who wait
//! is said here. It takes what the app holds of its panes and not the app, so
//! it can be tested without a window (see `teardown`).

use super::super::teardown::{Stays, Teardown};
use super::*;

/// What `App` still has to do after a `turn`.
#[derive(Default)]
#[must_use]
pub(in crate::app) struct Turn {
    /// They have a slot now: each `open` that waited is to be carried out.
    pub(in crate::app) go: Vec<(SessionId, Queued)>,
    /// The pages nobody needs any more.
    pub(in crate::app) close: Vec<u64>,
    /// Pages whose attempt ended: nobody drives them.
    pub(in crate::app) left: Vec<Stays>,
}

impl<V, B> Teardown<'_, V, B> {
    /// Whether `session` goes on now with the `open` that it sent. One that it sent
    /// before and that waits yet does so no longer: the last one counts.
    pub(in crate::app) fn asks(&mut self, session: SessionId, now: Instant) -> Gate {
        if let Some(before) = self.line.take(session) {
            self.tickets.reply(before.ticket, "cancelled  before it was sent to the page: the session sent another one after it".into(), now);
        }
        self.swarm.asks(session, now)
    }

    /// The attempt of `session` ends as `outcome`: what it waited for is
    /// answered, with whether it had reached the page. How many commands that
    /// were, and what its page asks of its view. `None` when it had ended.
    ///
    /// A page that the person has taken over by then stays theirs, whatever ended
    /// the attempt: nothing closes it under their hands.
    pub(in crate::app) fn end_attempt(&mut self, session: SessionId, (outcome, why): (Outcome, Option<String>), now: Instant) -> Option<(usize, Option<Stays>)> {
        let page = self.swarm.page(session);
        let web = page.and_then(|id| self.panes.get(&id)?.web.as_ref());
        // What was under way is known only until it is stopped.
        let (cut, taken) = (web.and_then(|w| w.page.under_way()), web.is_some_and(Web::taken_over));
        if !self.swarm.end(session, outcome, why, cut, now) {
            return None;
        }
        let mut waited = page.map_or(0, |id| self.tickets.waiting(id));
        if let Some(queued) = self.line.take(session) {
            waited += 1;
            self.tickets.reply(queued.ticket, "cancelled  before it was sent to the page: the task had no page yet".into(), now);
        }
        let effects = page.and_then(|id| {
            let page = &mut self.panes.get_mut(&id)?.web.as_mut()?.page;
            let mut effects = page.cancel(now);
            // Nobody drives it from here on: it closes, or is looked at.
            effects.extend(page.leave("the task has ended", now));
            Some((id, effects))
        });
        if taken {
            self.gives_page_away(session);
        }
        Some((waited, effects.map(|(id, effects)| (id, self.answers(effects, now)))))
    }

    /// The page of `session` is the person's from now on, and nothing of the run
    /// closes it. Its place for cookies and logins, when it is apart, goes with it.
    /// Which page that is.
    pub(in crate::app) fn gives_page_away(&mut self, session: SessionId) -> Option<u64> {
        let page = self.swarm.page(session)?;
        self.swarm.gives_page_away(session);
        self.panes.get_mut(&page)?.web.as_mut()?.leaves_run();
        Some(page)
    }

    /// Stops what `session` waits for, and nothing else of it: how many commands
    /// that were, and what its page asks of its view.
    pub(in crate::app) fn cancel_commands(&mut self, session: SessionId, now: Instant) -> (usize, Option<Stays>) {
        if let Some(queued) = self.line.take(session) {
            self.swarm.gives_up(session);
            self.tickets.reply(queued.ticket, "cancelled  before it was sent to the page: the task had no page yet".into(), now);
            return (1, None);
        }
        let Some(page) = self.swarm.page(session) else { return (0, None) };
        let waited = self.tickets.waiting(page);
        let effects = self.panes.get_mut(&page).and_then(|p| p.web.as_mut()).map(|web| web.page.cancel(now)).unwrap_or_default();
        (waited, Some((page, self.answers(effects, now))))
    }

    /// Hands the replies among `effects` over, and gives the rest back.
    fn answers(&mut self, effects: Vec<browsing::Effect>, now: Instant) -> Vec<browsing::Effect> {
        let mut rest = Vec::new();
        for effect in effects {
            match effect {
                browsing::Effect::Reply { ticket, text } => self.tickets.reply(ticket, text, now),
                effect => rest.push(effect),
            }
        }
        rest
    }

    /// `run` closes, and as `why` says ends all that still goes on in it: how many
    /// tasks that were, and what their pages ask of their views.
    pub(in crate::app) fn close_run(&mut self, run: RunId, why: &str, now: Instant) -> (usize, Vec<Stays>) {
        self.swarm.no_more_tasks(run, now);
        let going = self.swarm.going(run);
        let ended = going.iter().filter_map(|&session| self.end_attempt(session, (Outcome::Cancelled, Some(why.into())), now));
        let left = ended.filter_map(|(_, left)| left).collect();
        self.swarm.close_run(run, now);
        (going.len(), left)
    }

    /// Does what is due for all runs at `now`: ends what took too long, answers
    /// who waits in vain, gives free slots to those that are next, and says which
    /// pages can go.
    pub(in crate::app) fn turn(&mut self, now: Instant) -> Turn {
        let mut turn = Turn::default();
        for run in self.swarm.runs_overdue(now) {
            self.swarm.no_more_tasks(run, now);
            self.swarm.out_of_time(run);
        }
        for (session, outcome, why) in self.swarm.overdue(now) {
            turn.left.extend(self.end_attempt(session, (outcome, Some(why)), now).and_then(|(_, left)| left));
        }
        for (session, queued) in self.line.take_those(|session, _| self.swarm.live(session).is_err()) {
            let why = self.swarm.live(session).err().map(|why| why.to_string()).unwrap_or_default();
            self.tickets.reply(queued.ticket, format!("error  {why}"), now);
        }
        for (session, queued) in self.line.take_those(|_, q| q.until <= now) {
            let why = self.swarm.waits_for(session).unwrap_or_default();
            self.swarm.gives_up(session);
            self.tickets.reply(queued.ticket, format!("queued  {why}: nothing was done, and the task keeps its place; send the same again"), now);
        }
        for session in self.swarm.admit(now) {
            turn.go.extend(self.line.take(session).map(|queued| (session, queued)));
        }
        turn.close = self.swarm.ended_pages().0;
        turn
    }
}
