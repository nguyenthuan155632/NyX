//! The agent points back: what `nyx pilot` asks of a request that is with an
//! agent, and what the window shows of it. The rules are in
//! `crate::pilot::reply`; this knows the panes, and which process runs where.
//! Nothing here writes to a pane, gives it the focus or moves its text.

use super::*;
use crate::pilot::destination::{is_in, is_over};
use crate::pilot::{Agent, reply::TooOften};
use instance::pilot::{Ask, Does, UNKNOWN};
use ui::pilotbar::{Ghost, Pointer, Told};

/// The answer to an agent that does nothing but point.
const TOO_OFTEN: &str = "too many labels in a row: nobody can read them; try again in a second";

impl App {
    /// Does what `nyx pilot` asks. The answer is that it is done, or why not,
    /// and tells nothing else.
    pub(in crate::app) fn pilot_request(&mut self, ask: &Ask) -> instance::Answer {
        let pilots = self.windows.iter_mut().filter_map(|(&wid, win)| win.pointing(&self.panes).map(|(pilot, on)| (wid, pilot, on)));
        let (answer, shows) = answer_in(pilots, ask, Instant::now(), less_motion());
        if let Some(wid) = shows {
            self.redraw(wid);
        }
        answer.map(|()| String::new()).map_err(String::from)
    }

    /// The pointer moves, and an agent that may have ended is looked for. When
    /// to come back: `None` while no pointer moves and no agent prints.
    pub(in crate::app) fn pilot_due(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        for win in self.windows.values_mut() {
            let Some(pilot) = win.pilot.as_mut() else {
                continue;
            };
            let (draw, at) = due_in(pilot, &self.panes, now);
            if draw {
                win.window.request_redraw();
            }
            next = next.into_iter().chain(at).min();
        }
        next
    }

    /// Pane `id` printed something: it may be a shell whose agent has ended.
    pub(in crate::app) fn owner_spoke(&mut self, id: u64) {
        for pilot in self.windows.values_mut().filter_map(|w| w.pilot.as_mut()) {
            if pilot.given().is_some_and(|to| to.agent.pane == id)
                && let Some(reply) = pilot.reply_mut()
            {
                reply.spoke(Instant::now());
            }
        }
    }

    /// The panes `ids` closed, or their programs ended.
    pub(in crate::app) fn see_owners(&mut self, ids: &[u64]) {
        for win in self.windows.values_mut() {
            if let Some(pilot) = win.pilot.as_mut().filter(|p| p.given().is_some_and(|to| ids.contains(&to.agent.pane)))
                && left_in(pilot, &self.panes)
            {
                win.window.request_redraw();
            }
        }
    }

    /// Before the marks of `wid` are drawn: what is gone from its source is
    /// pointed at no more, and the labels say where the rest is.
    pub(in crate::app) fn see_marks(&mut self, wid: WindowId) {
        let now = Instant::now();
        if let Some((pilot, on)) = self.windows.get_mut(&wid).and_then(|w| w.pointing(&self.panes)) {
            sources::follow_in(pilot, on, now);
            lose_in(pilot, on, now);
        }
    }

    /// The draft of `wid` is with an agent now. What that was asked before,
    /// from another window, is over.
    pub(super) fn replace_requests(&mut self, wid: WindowId) {
        let pilots = self.windows.iter().filter_map(|(&id, win)| Some((id, win.pilot.as_ref()?)));
        for old in replaced(pilots, wid) {
            self.close_pilot(old);
        }
    }
}

/// Does what `ask` says to the one of `pilots` that is with the agent of the
/// pane it names; each comes with what it points into. What to answer, and
/// which of them looks different now.
///
/// Nothing in the question is taken for granted: the process that sent it has
/// to run in that pane, and is told no more than that the reference is not
/// known otherwise. One that does is counted before anything else is looked at,
/// with a reference that counts or without: too many are refused alike.
pub(in crate::app) fn answer_in<'a, K>(
    mut pilots: impl Iterator<Item = (K, &'a mut Pilot, Surfaces<'a>)>,
    ask: &Ask,
    now: Instant,
    still: bool,
) -> (Result<(), &'static str>, Option<K>) {
    let Some((key, pilot, on)) = pilots.find(|(_, pilot, _)| pilot.given().is_some_and(|to| to.agent.pane == ask.pane)) else {
        return (Err(UNKNOWN), None);
    };
    // A few short system calls, and all that a stranger can have done.
    let from = on.panes.get(&ask.pane).zip(ask.from).is_some_and(|(pane, pid)| is_in(&pane.pty, pid));
    let Some(reply) = pilot.reply_mut().filter(|_| from) else {
        return (Err(UNKNOWN), None);
    };
    if let Err(TooOften) = reply.spend(now) {
        return (Err(TOO_OFTEN), None);
    }
    let Some(slot) = reply.slot(&ask.order.reference, now) else {
        return (Err(UNKNOWN), None);
    };
    if left_in(pilot, on.panes) || lose_in(pilot, on, now).contains(&Some(slot)) {
        return (Err(UNKNOWN), Some(key));
    }
    let Some(reply) = pilot.reply_mut() else {
        return (Err(UNKNOWN), None);
    };
    let news = match &ask.order.does {
        Does::Point(words) => reply.mark(slot, words.clone(), now, still),
        Does::Clear => reply.clear(slot),
    };
    (Ok(()), news.then_some(key))
}

/// Whether the agent of `pane` is over, in what was `panes` a moment ago.
fn is_gone(panes: &HashMap<u64, Pane>, agent: Agent) -> bool {
    panes.get(&agent.pane).is_none_or(|pane| pane.ended || is_over(&pane.pty, agent.job))
}

/// Ends what the agent of `pilot` may do if that is over. Whether it is news.
pub(in crate::app) fn left_in(pilot: &mut Pilot, panes: &HashMap<u64, Pane>) -> bool {
    let over = pilot.given().is_some_and(|to| is_gone(panes, to.agent));
    over && pilot.reply_mut().is_some_and(|reply| reply.leave())
}

/// Ends the references of `pilot` whose target is gone: which those are.
pub(in crate::app) fn lose_in(pilot: &mut Pilot, on: Surfaces, now: Instant) -> [Option<Slot>; 2] {
    let gone = Slot::ALL.map(|slot| {
        let target = pilot.target(slot).filter(|_| pilot.reply().is_some_and(|reply| reply.has(slot)))?;
        (sources::look(on, target, now) == Look::Gone).then_some(slot)
    });
    if let Some(reply) = pilot.reply_mut() {
        gone.into_iter().flatten().for_each(|slot| reply.lose(slot));
    }
    gone
}

/// What is due at `now` for `pilot`: whether to draw, and when to come back.
pub(in crate::app) fn due_in(pilot: &mut Pilot, panes: &HashMap<u64, Pane>, now: Instant) -> (bool, Option<Instant>) {
    let looks = pilot.reply_mut().is_some_and(|reply| reply.looks(now));
    let left = looks && left_in(pilot, panes);
    let (draw, at) = pilot.reply_mut().map_or((false, None), |reply| reply.due(now));
    (draw || left, at)
}

/// Those of `pilots` that are with the agent that the one of `new` is with
/// now: an agent has one request at a time.
pub(in crate::app) fn replaced<'a, K: PartialEq + Copy>(pilots: impl Iterator<Item = (K, &'a Pilot)>, new: K) -> Vec<K> {
    let given: Vec<(K, u64)> = pilots.filter_map(|(key, pilot)| Some((key, pilot.given()?.agent.pane))).collect();
    let pane = given.iter().find(|(key, _)| *key == new).map(|(_, pane)| *pane);
    given.into_iter().filter(|(key, at)| *key != new && Some(*at) == pane).map(|(key, _)| key).collect()
}

/// Adds to `view`, which has the targets in place already, what the agent
/// points at and how that stands.
pub(in crate::app) fn show(view: &mut PilotView, pilot: &Pilot, now: Instant) {
    let (Some(to), Some(reply)) = (pilot.given(), pilot.reply()) else {
        return;
    };
    let kind = to.agent.job.kind;
    for (slot, words) in reply.marks() {
        // Out of view it is not drawn anywhere else instead.
        if let Some(at) = view.outlines.iter().find(|o| o.slot == Some(slot)) {
            view.ghosts.push(Ghost { slot, kind, words: words.into(), rows: at.rows.clone(), pane: at.pane, on: at.on });
        }
    }
    view.pointer = reply.pointer(now).map(|(at, from)| Pointer { at, from });
    let points = Slot::ALL.map(|slot| reply.marks().any(|(marked, _)| marked == slot));
    view.told = match reply.left() {
        true => Told::Left,
        false if points.contains(&true) => Told::Points(points),
        false => Told::Nothing,
    };
}

#[cfg(test)]
pub(in crate::app) mod tests;
