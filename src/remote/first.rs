//! The first prompt of a session that a phone started: when it is typed, and when it is
//! given up. It is for the agent alone. The shell around it would run it, and what an
//! agent asks before it begins, such as whether the folder is to be trusted, would take
//! its Return for an answer.

use std::time::Duration;

use nyx_agents::Status;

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
    /// The agent that was started.
    Agent,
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
    /// The agent was seen there.
    there: bool,
    /// Since when it rests, counted as `since` is.
    rests: Option<Duration>,
}

impl Waits {
    /// What to do, `since` the command was typed.
    pub fn next(&mut self, look: &Look, since: Duration) -> Next {
        self.there |= look.front == Front::Agent;
        let rests = look.front == Front::Agent && look.reads && look.does == Some(Status::Idle);
        self.rests = rests.then(|| self.rests.unwrap_or(since));
        match (&look.front, &look.does) {
            (Front::Shell, _) if self.there => Next::GiveUp(ENDED),
            (Front::Agent, Some(Status::Stopped)) => Next::GiveUp(ENDED),
            (Front::Agent, Some(Status::Working { .. } | Status::Finished)) => Next::GiveUp(BEGAN),
            _ if since >= WAITS => Next::GiveUp(LONG),
            _ if self.rests.is_some_and(|rests| since.saturating_sub(rests) >= RESTS) => Next::Type,
            _ => Next::Wait,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(front: Front, does: Option<Status>) -> Look {
        Look { front, does, reads: true }
    }

    fn at(waits: &mut Waits, look: &Look, ms: u64) -> Next {
        waits.next(look, Duration::from_millis(ms))
    }

    #[test]
    fn it_is_typed_once_the_agent_has_a_session_and_rests() {
        let mut waits = Waits::default();
        let idle = look(Front::Agent, Some(Status::Idle));
        assert_eq!(at(&mut waits, &look(Front::Shell, None), 0), Next::Wait, "the shell has not begun with it");
        assert_eq!(at(&mut waits, &look(Front::Other, None), 100), Next::Wait);
        // It reads what is typed, and asks whether the folder is to be trusted.
        assert_eq!(at(&mut waits, &look(Front::Agent, None), 60_000), Next::Wait);
        assert_eq!(at(&mut waits, &idle, 61_000), Next::Wait);
        assert_eq!(at(&mut waits, &Look { reads: false, ..idle.clone() }, 61_900), Next::Wait);
        assert_eq!(at(&mut waits, &idle, 62_000), Next::Wait, "the time begins anew");
        assert_eq!(at(&mut waits, &look(Front::Agent, Some(Status::Waiting)), 62_500), Next::Wait);
        assert_eq!((at(&mut waits, &idle, 63_000), at(&mut waits, &idle, 64_000)), (Next::Wait, Next::Type));
    }

    #[test]
    fn a_shell_never_gets_it() {
        let mut waits = Waits::default();
        for ms in (0..119_000).step_by(1000) {
            assert_eq!(at(&mut waits, &look(Front::Shell, Some(Status::Idle)), ms), Next::Wait);
        }
        assert_eq!(at(&mut waits, &look(Front::Shell, None), 120_000), Next::GiveUp(LONG), "there is no such command");
        assert_eq!(at(&mut waits, &look(Front::Agent, None), 1000), Next::Wait);
        assert_eq!(at(&mut waits, &look(Front::Shell, Some(Status::Idle)), 2000), Next::GiveUp(ENDED));
    }

    #[test]
    fn it_does_not_come_after_something_else() {
        for status in [Status::Working { activity: None }, Status::Finished] {
            assert_eq!(at(&mut Waits::default(), &look(Front::Agent, Some(status)), 5000), Next::GiveUp(BEGAN));
        }
        assert_eq!(at(&mut Waits::default(), &look(Front::Agent, Some(Status::Stopped)), 5000), Next::GiveUp(ENDED));
        // One that never says that it has a session.
        assert_eq!(at(&mut Waits::default(), &look(Front::Agent, None), 120_000), Next::GiveUp(LONG));
    }
}
