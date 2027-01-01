//! The first prompt of a session that a phone started: when it is typed, and when it is
//! given up. It is for the agent alone. The shell around it would run it, and what an
//! agent asks before it begins, such as whether the folder is to be trusted, would take
//! its Return for an answer.

use std::time::Duration;

use nyx_agents::Status;

use crate::pilot::destination::Job;

/// How often it is seen whether the agent reads it by now.
pub const LOOKS: Duration = Duration::from_millis(200);
/// How long an agent has to rest first: it draws its prompt a moment after it says that
/// its session began.
const RESTS: Duration = Duration::from_millis(1000);
/// How long it may take to come up. The person may have to answer something before.
const WAITS: Duration = Duration::from_secs(120);

const LONG: &str = "the agent did not say in time that it reads what is typed";
const ENDED: &str = "the agent has ended";
const BEGAN: &str = "the agent was told something else first";

/// What has the terminal of the pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Front {
    Shell,
    /// An agent of the kind that was started.
    Agent(Job),
    Other,
}

/// How it is with the pane.
#[derive(Clone, Debug)]
pub struct Look {
    pub front: Front,
    /// What the agent does, once it is known to have a session. Until then it may still
    /// ask whether it is to begin at all.
    pub does: Option<Status>,
    /// It asked for pasted text to be marked, and nothing else is on its way to it.
    pub reads: bool,
    /// A person typed or pasted something there since the last look.
    pub typed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Wait,
    Type,
    GiveUp(&'static str),
}

/// What is known of one that waits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waits {
    /// The agent that was seen there first: another one after it was not started for this.
    there: Option<Job>,
    /// That was seen to have a session: what is typed from then on is in its prompt, and
    /// would be sent with this. What was typed before answered what it asked.
    begun: bool,
    /// Since when it rests, counted as `since` is.
    rests: Option<Duration>,
}

impl Waits {
    /// What to do, `since` the command was typed.
    pub fn next(&mut self, look: &Look, since: Duration) -> Next {
        let agent = if let Front::Agent(job) = look.front { Some(job) } else { None };
        self.there = self.there.or(agent);
        let told = look.typed && self.begun;
        self.begun |= agent.is_some() && look.does.is_some();
        let rests = agent.is_some() && look.reads && look.does == Some(Status::Idle);
        self.rests = rests.then(|| self.rests.unwrap_or(since));
        match (&look.front, &look.does) {
            (Front::Shell, _) if self.there.is_some() => Next::GiveUp(ENDED),
            (Front::Agent(now), _) if self.there.is_some_and(|first| first.is_replaced_by(*now)) => Next::GiveUp(ENDED),
            (Front::Agent(_), Some(Status::Stopped)) => Next::GiveUp(ENDED),
            _ if told => Next::GiveUp(BEGAN),
            (Front::Agent(_), Some(Status::Working { .. } | Status::Finished)) => Next::GiveUp(BEGAN),
            _ if since >= WAITS => Next::GiveUp(LONG),
            _ if self.rests.is_some_and(|rests| since.saturating_sub(rests) >= RESTS) => Next::Type,
            _ => Next::Wait,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pilot::destination::AgentKind;

    fn look(front: Front, does: Option<Status>) -> Look {
        Look { front, does, reads: true, typed: false }
    }

    /// The agent `pid`, which runs nowhere.
    fn agent(pid: i32) -> Front {
        Front::Agent(Job::stand_in(AgentKind::Claude, pid))
    }

    fn at(waits: &mut Waits, look: &Look, ms: u64) -> Next {
        waits.next(look, Duration::from_millis(ms))
    }

    #[test]
    fn it_is_typed_once_the_agent_has_a_session_and_rests() {
        let mut waits = Waits::default();
        let idle = look(agent(7), Some(Status::Idle));
        assert_eq!(at(&mut waits, &look(Front::Shell, None), 0), Next::Wait, "the shell has not begun with it");
        assert_eq!(at(&mut waits, &look(Front::Other, None), 100), Next::Wait);
        // It reads what is typed, and asks whether the folder is to be trusted.
        assert_eq!(at(&mut waits, &look(agent(7), None), 60_000), Next::Wait);
        assert_eq!(at(&mut waits, &idle, 61_000), Next::Wait);
        assert_eq!(at(&mut waits, &Look { reads: false, ..idle.clone() }, 61_900), Next::Wait);
        assert_eq!(at(&mut waits, &idle, 62_000), Next::Wait, "the time begins anew");
        assert_eq!(at(&mut waits, &look(agent(7), Some(Status::Waiting)), 62_500), Next::Wait);
        assert_eq!((at(&mut waits, &idle, 63_000), at(&mut waits, &idle, 64_000)), (Next::Wait, Next::Type));
    }

    #[test]
    fn a_shell_never_gets_it() {
        let mut waits = Waits::default();
        for ms in (0..119_000).step_by(1000) {
            assert_eq!(at(&mut waits, &look(Front::Shell, Some(Status::Idle)), ms), Next::Wait);
        }
        assert_eq!(at(&mut waits, &look(Front::Shell, None), 120_000), Next::GiveUp(LONG), "there is no such command");
        assert_eq!(at(&mut waits, &look(agent(7), None), 1000), Next::Wait);
        assert_eq!(at(&mut waits, &look(Front::Shell, Some(Status::Idle)), 2000), Next::GiveUp(ENDED));
    }

    #[test]
    fn it_does_not_come_after_something_else() {
        for status in [Status::Working { activity: None }, Status::Finished] {
            assert_eq!(at(&mut Waits::default(), &look(agent(7), Some(status)), 5000), Next::GiveUp(BEGAN));
        }
        assert_eq!(at(&mut Waits::default(), &look(agent(7), Some(Status::Stopped)), 5000), Next::GiveUp(ENDED));
        // One that never says that it has a session.
        assert_eq!(at(&mut Waits::default(), &look(agent(7), None), 120_000), Next::GiveUp(LONG));
    }

    /// Return would send both.
    #[test]
    fn it_does_not_go_behind_what_a_person_typed() {
        let typed = |does| Look { typed: true, ..look(agent(7), does) };
        let idle = look(agent(7), Some(Status::Idle));
        let mut waits = Waits::default();
        // The answer to whether the folder is to be trusted, seen with what came of it.
        assert_eq!(at(&mut waits, &typed(None), 1000), Next::Wait);
        assert_eq!(at(&mut waits, &typed(Some(Status::Idle)), 1200), Next::Wait);
        assert_eq!(at(&mut waits, &idle, 1400), Next::Wait);
        assert_eq!(at(&mut waits.clone(), &idle, 2400), Next::Type);
        assert_eq!(at(&mut waits.clone(), &typed(Some(Status::Idle)), 2400), Next::GiveUp(BEGAN));
        // Also in an editor that the agent opened for its prompt.
        assert_eq!(at(&mut waits, &Look { typed: true, ..look(Front::Other, Some(Status::Idle)) }, 2400), Next::GiveUp(BEGAN));
    }

    #[test]
    fn another_agent_in_the_pane_does_not_get_it() {
        let idle = |pid| look(agent(pid), Some(Status::Idle));
        let mut waits = Waits::default();
        assert_eq!(at(&mut waits, &look(agent(7), None), 1000), Next::Wait);
        // The shell between the two was not seen.
        assert_eq!(at(&mut waits.clone(), &look(agent(8), None), 1200), Next::GiveUp(ENDED));
        assert_eq!(at(&mut waits.clone(), &idle(8), 1200), Next::GiveUp(ENDED));
        assert_eq!((at(&mut waits, &idle(7), 1200), at(&mut waits, &idle(7), 2200)), (Next::Wait, Next::Type));
    }
}
