//! What is known of a seat in this run of NyX, and in no log: where its agent sits, who it
//! is, what it was not told yet, and what of it waits for an answer.

use std::time::{Duration, Instant};

use nyx_council::{BranchId, Code, Refusal, SeatId};

use super::binding::Binding;
use super::notice::News;
use crate::instance::council::{Ask, Line};

/// A seat, and the branch in which its session sat down. Branches that came out of that
/// have the same session.
pub type Key = (BranchId, SeatId);

#[derive(Default)]
pub struct Desk {
    /// The pane it was invited in, or sits in.
    pub pane: Option<u64>,
    /// Its agent is to be started, with the invitation.
    pub new: bool,
    pub binding: Option<Binding>,
    /// Not told after a tool yet.
    pub news: Option<News>,
    /// Not fetched, and not rung for: one bell for all of it.
    pub due: Option<News>,
    /// A `wait` that is answered when there is news.
    pub waits: Option<Waits>,
    /// The waiting hook of Claude Code.
    pub hook: Option<Line>,
    pub bell: Bell,
    /// What was queued, until a turn begins.
    pub queued: Option<String>,
    /// When it was last rung.
    pub rung: Option<Instant>,
    /// Look again then whether it can be rung.
    pub again: Option<Instant>,
    /// Since when it is waited for that the pane says it shows the session.
    pub unseen: Option<Instant>,
    /// It has news, and only the person can tell it: with this sentence.
    pub mark: Option<String>,
    pub hands: Hands,
}

pub struct Waits {
    pub ask: Box<Ask>,
    pub line: Line,
    pub until: Instant,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bell {
    #[default]
    Rests,
    /// It is being written down, or the program runs. `began`: a turn began meanwhile.
    Rings { began: bool },
    /// `codex queue` took it. If no turn begins until then, it did not work.
    Queued(Instant),
}

impl Desk {
    /// The session fetched what there is.
    pub fn fetched(&mut self) {
        (self.news, self.due, self.mark, self.again, self.unseen) = (None, None, None, None, None);
    }

    /// Nobody sits here any more. Who waits is told that it is over.
    pub fn leave(&mut self) {
        self.stop_hook();
        if let Some(waits) = self.waits.take() {
            waits.line.answer(&Refusal::new(Code::NotMember, "This session has no seat here any more.").json());
        }
        *self = Self { pane: self.pane, ..Self::default() };
    }

    /// Ends the waiting hook without a word.
    pub fn stop_hook(&mut self) {
        if let Some(line) = self.hook.take() {
            line.answer(&super::ring::over());
        }
    }

    /// When something of it has to be looked at next.
    pub fn due_at(&self) -> Option<Instant> {
        let queued = match self.bell {
            Bell::Queued(until) => Some(until),
            _ => None,
        };
        [self.waits.as_ref().map(|waits| waits.until), queued, self.again].into_iter().flatten().min()
    }
}

/// The tools that an agent has open, as its hooks tell. A subagent of Claude Code runs in
/// the same process as the agent, so only this tells which of the two sent a command.
#[derive(Default)]
pub struct Hands(Vec<Open>);

struct Open {
    id: Option<String>,
    /// The subagent that runs it.
    of: Option<String>,
    /// It is a command that speaks to the Council.
    speaks: bool,
}

/// Tools at the same time. One whose end was never told goes when more come.
const OPEN: usize = 64;

impl Hands {
    pub fn starts(&mut self, id: Option<&str>, of: Option<&str>, speaks: bool) {
        if self.0.len() == OPEN {
            self.0.remove(0);
        }
        self.0.push(Open { id: id.map(String::from), of: of.map(String::from), speaks });
    }

    pub fn ends(&mut self, id: Option<&str>, of: Option<&str>) {
        if let Some(at) = self.0.iter().position(|open| open.of.as_deref() == of && open.id.as_deref() == id) {
            self.0.remove(at);
        }
    }

    /// A turn is over, of the agent or of one of its subagents: no tool of it is open.
    pub fn rests(&mut self, of: Option<&str>) {
        self.0.retain(|open| open.of.as_deref() != of);
    }

    /// If what comes now is of a subagent. Where both could have sent it, it is taken for
    /// one: the agent can send it again when the other has ended.
    pub fn is_helper(&self) -> bool {
        let speaks = |helper: bool| self.0.iter().any(|open| open.speaks && open.of.is_some() == helper);
        speaks(true) || !speaks(false) && self.0.iter().any(|open| open.of.is_some())
    }
}

/// So long an agent that ended its turn has to start the hook that waits.
pub const PARKS: Duration = Duration::from_secs(3);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_of_a_subagent_is_told_from_one_of_the_agent() {
        let mut hands = Hands::default();
        assert!(!hands.is_helper(), "nothing is known of it");
        // The agent waits for a subagent, which reads a file.
        hands.starts(Some("t1"), None, false);
        hands.starts(Some("t2"), Some("sub"), false);
        assert!(hands.is_helper());
        // Meanwhile the agent speaks itself.
        hands.starts(Some("t3"), None, true);
        assert!(!hands.is_helper());
        hands.starts(Some("t4"), Some("sub"), true);
        assert!(hands.is_helper(), "either could have sent it");
        hands.ends(Some("t4"), Some("sub"));
        hands.ends(Some("t3"), None);
        assert!(hands.is_helper());
        hands.rests(Some("sub"));
        assert!(!hands.is_helper());
    }

    #[test]
    fn the_end_of_a_tool_that_was_never_told_holds_nothing_up() {
        let mut hands = Hands::default();
        hands.starts(None, Some("sub"), true);
        for n in 0..OPEN {
            hands.starts(Some(&n.to_string()), None, false);
        }
        assert_eq!(hands.0.len(), OPEN);
        assert!(!hands.is_helper());
        hands.rests(None);
        assert!(hands.0.is_empty());
    }
}
