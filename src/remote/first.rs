//! The first prompt of a session that a phone started: when it is typed, and when it is
//! given up. It is for the agent alone. The shell around it would run it, and what an
//! agent asks before it begins, such as whether the folder is to be trusted, would take
//! its Return for an answer.

use std::time::Duration;

use nyx_agents::Status;

use super::typed::{Put, Typed};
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Wait,
    Type,
    GiveUp(&'static str),
}

/// Where what a person typed went, as far as the last look said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Went {
    /// To an agent that is not known to have a session: to what it asks before, or into
    /// its prompt, which has all that came before it was there.
    #[default]
    Somewhere,
    /// To a question of the agent.
    Question,
    Prompt,
}

/// What is known of one that waits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waits {
    /// An agent was seen there.
    seen: bool,
    /// The first that had a session: another one after it was not started for this. One
    /// before it may have been a step of a command that starts the agent, such as a look
    /// for a newer version.
    there: Option<Job>,
    went: Went,
    /// Since when it rests, counted as `since` is.
    rests: Option<Duration>,
}

impl Waits {
    /// What to do, `since` the command was typed. `typed` is what a person put in, and is
    /// forgotten once it is known where that went.
    pub fn next(&mut self, look: &Look, typed: &mut Typed, since: Duration) -> Next {
        let agent = if let Front::Agent(job) = look.front { Some(job) } else { None };
        self.seen |= agent.is_some();
        self.there = self.there.or(agent.filter(|_| look.does.is_some()));
        let told = self.there.is_some() && self.is_told(look.does == Some(Status::Waiting), typed);
        let rests = agent.is_some() && look.reads && look.does == Some(Status::Idle);
        self.rests = rests.then(|| self.rests.unwrap_or(since));
        match (&look.front, &look.does) {
            (Front::Shell, _) if self.seen => Next::GiveUp(ENDED),
            (Front::Agent(now), _) if self.there.is_some_and(|first| first.is_replaced_by(*now)) => Next::GiveUp(ENDED),
            (Front::Agent(_), Some(Status::Stopped)) => Next::GiveUp(ENDED),
            _ if told => Next::GiveUp(BEGAN),
            (Front::Agent(_), Some(Status::Working { .. } | Status::Finished)) => Next::GiveUp(BEGAN),
            _ if since >= WAITS => Next::GiveUp(LONG),
            _ if self.rests.is_some_and(|rests| since.saturating_sub(rests) >= RESTS) => Next::Type,
            _ => Next::Wait,
        }
    }

    /// Whether `typed` has something that the agent was told, or that stands in its prompt
    /// and would be sent with this. `asks`: it has a question now.
    fn is_told(&mut self, asks: bool, typed: &mut Typed) -> bool {
        let told = match (self.went, asks) {
            // Judged when that is over: an answer may be typed letter by letter.
            (Went::Question, true) => return false,
            (Went::Question, false) => typed.open() == Put::Text,
            (Went::Somewhere, _) | (Went::Prompt, true) => typed.most() == Put::Text,
            (Went::Prompt, false) => typed.most() != Put::Nothing,
        };
        self.went = if asks { Went::Question } else { Went::Prompt };
        typed.forget();
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pilot::destination::AgentKind;

    fn look(front: Front, does: Option<Status>) -> Look {
        Look { front, does, reads: true }
    }

    /// The agent `pid`, which runs nowhere.
    fn agent(pid: i32) -> Front {
        Front::Agent(Job::stand_in(AgentKind::Claude, pid))
    }

    fn at(waits: &mut Waits, look: &Look, ms: u64) -> Next {
        waits.next(look, &mut Typed::default(), Duration::from_millis(ms))
    }

    /// The looks `all` a fifth of a second apart, each with what was typed before it, and
    /// what came of the last one.
    fn after(all: &[(&str, Front, Option<Status>)]) -> Next {
        let (mut waits, mut typed) = (Waits::default(), Typed::default());
        let mut next = Next::Wait;
        for (n, (keys, front, does)) in all.iter().enumerate() {
            assert_eq!(next, Next::Wait, "before look {n}");
            typed.put(keys.as_bytes());
            next = waits.next(&look(*front, does.clone()), &mut typed, LOOKS * n as u32);
        }
        next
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

    const IDLE: Option<Status> = Some(Status::Idle);
    const ASKS: Option<Status> = Some(Status::Waiting);

    /// Return would send both.
    #[test]
    fn it_does_not_go_behind_what_a_person_typed() {
        let here = agent(7);
        for keys in ["h", "y", "1", "\x1b[200~Look\x1b[201~", "Look\r"] {
            assert_eq!(after(&[("", here, None), ("", here, IDLE), (keys, here, IDLE)]), Next::GiveUp(BEGAN), "{keys:?}");
        }
        // Also in an editor that the agent opened for its prompt.
        assert_eq!(after(&[("", here, IDLE), ("h", Front::Other, IDLE)]), Next::GiveUp(BEGAN));
    }

    /// The terminal keeps it for the agent, which has it in its prompt once it is there.
    #[test]
    fn what_was_typed_while_the_agent_started_is_in_its_prompt() {
        let here = agent(7);
        assert_eq!(after(&[("Lo", Front::Shell, None), ("ok", here, None), ("", here, None), ("", here, IDLE)]), Next::GiveUp(BEGAN));
        assert_eq!(after(&[("", here, None), ("Look\r", here, IDLE)]), Next::GiveUp(BEGAN));
        assert_eq!(after(&[("y", here, None), (" do it", here, None), ("", here, IDLE)]), Next::GiveUp(BEGAN));
        // An answer to what it asked, such as whether the folder is to be trusted.
        for keys in ["y", "1", "\r", "\x1b[B\r", "\x1b", "no\r"] {
            let mut all = vec![("", here, None), (keys, here, None), ("", here, None)];
            all.extend(vec![("", here, IDLE); 6]);
            assert_eq!(after(&all), Next::Type, "{keys:?}");
            assert_eq!(after(&[("", here, None), (keys, here, IDLE), ("", here, IDLE)]), Next::Wait, "{keys:?}");
        }
        // It stood there before that, and nothing of it is left to count with what comes.
        assert_eq!(after(&[("y", here, None), ("", here, IDLE), ("h", here, IDLE)]), Next::GiveUp(BEGAN));
    }

    #[test]
    fn a_key_that_leaves_nothing_in_the_prompt_does_not_drop_it() {
        let here = agent(7);
        let mut all = vec![("", here, IDLE)];
        all.extend(["\x1b", "\x1b[A", "\x1b[Z", "\r", "\x1bOB"].map(|keys| (keys, here, IDLE)));
        assert_eq!(after(&all), Next::Type);
    }

    #[test]
    fn what_answers_a_question_of_the_agent_is_not_in_its_prompt() {
        let here = agent(7);
        for (one, two) in [("1", ""), ("", "\r"), ("y", "es\r"), ("Not this", " one\r"), ("\x1b[B", "2")] {
            assert_eq!(after(&[("", here, IDLE), ("", here, ASKS), (one, here, ASKS), (two, here, IDLE)]), Next::Wait, "{one:?} {two:?}");
        }
        // What came before it asked, or after that was answered.
        assert_eq!(after(&[("", here, IDLE), ("Look", here, ASKS)]), Next::GiveUp(BEGAN));
        assert_eq!(after(&[("", here, IDLE), ("", here, ASKS), ("1\rLook", here, IDLE)]), Next::GiveUp(BEGAN));
    }

    #[test]
    fn another_agent_in_the_pane_does_not_get_it() {
        let idle = |pid| look(agent(pid), Some(Status::Idle));
        let mut waits = Waits::default();
        assert_eq!(at(&mut waits, &idle(7), 1000), Next::Wait);
        // The shell between the two was not seen.
        assert_eq!(at(&mut waits.clone(), &look(agent(8), None), 1200), Next::GiveUp(ENDED));
        assert_eq!(at(&mut waits.clone(), &idle(8), 1200), Next::GiveUp(ENDED));
        assert_eq!((at(&mut waits, &idle(7), 1200), at(&mut waits, &idle(7), 2200)), (Next::Wait, Next::Type));
    }

    /// A command of the person's own may look for a newer version first, and start it then.
    #[test]
    fn one_without_a_session_may_come_before_the_agent() {
        let (first, then) = (agent(7), agent(8));
        let mut all = vec![("", first, None), ("", Front::Other, None), ("", then, None)];
        all.extend(vec![("", then, IDLE); 6]);
        assert_eq!(after(&all), Next::Type);
        // When it was all there was, it has ended.
        assert_eq!(after(&[("", first, None), ("", Front::Shell, None)]), Next::GiveUp(ENDED));
        // From its session on it is that one.
        assert_eq!(after(&[("", first, None), ("", then, IDLE), ("", agent(9), IDLE)]), Next::GiveUp(ENDED));
    }
}
