//! Which program has the terminal of each pane. Telling takes a look at its
//! processes, so that is done on a thread of its own, and only while a phone is
//! connected (see `app::remote::watch`).

use std::collections::HashMap;

use crate::agents::sight::{self, Sight};
use crate::pilot::destination::{AgentKind, Held};

/// How often the panes are looked at while a phone is connected.
pub const EVERY: std::time::Duration = std::time::Duration::from_secs(2);
/// How soon after a command started or ended: until then what it runs has
/// become what it is going to be.
pub const SOON: std::time::Duration = std::time::Duration::from_millis(250);

/// Who has a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Front {
    /// The shell, at its prompt.
    Shell,
    Agent(AgentKind),
    Program(String),
}

/// What was seen of a pane, and who had its terminal then: when that is
/// somebody else, it is old.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub held: Held,
    pub front: Front,
    /// When it was first seen so, in seconds since 1970.
    pub since: u64,
}

/// The panes as they were seen last.
#[derive(Debug, Default)]
pub struct Fronts {
    seen: HashMap<u64, Seen>,
    /// What each last ran, for what is told once it ended.
    ran: HashMap<u64, Front>,
}

impl Fronts {
    /// `looks` is what all panes are now. Whether anything is different.
    pub fn take(&mut self, looks: Vec<(u64, Held, Front)>, now: u64) -> bool {
        let mut seen = HashMap::with_capacity(looks.len());
        for (pane, held, front) in looks {
            let since = self.seen.get(&pane).filter(|old| (old.held, &old.front) == (held, &front)).map_or(now, |old| old.since);
            if front != Front::Shell {
                self.ran.insert(pane, front.clone());
            }
            seen.insert(pane, Seen { held, front, since });
        }
        self.ran.retain(|pane, _| seen.contains_key(pane));
        let changed = seen != self.seen;
        self.seen = seen;
        changed
    }

    /// What was seen of `pane`, if `held` has its terminal still.
    pub fn of(&self, pane: u64, held: Option<Held>) -> Option<&Seen> {
        self.seen.get(&pane).filter(|seen| Some(seen.held) == held)
    }

    pub fn ran(&self, pane: u64) -> Option<&Front> {
        self.ran.get(&pane)
    }

    /// Another command starts in `pane`: what ran before is over.
    pub fn starts(&mut self, pane: u64) {
        self.ran.remove(&pane);
    }
}

/// What was seen of a pane.
#[derive(Debug)]
pub struct Look {
    pub pane: u64,
    pub held: Held,
    pub front: Front,
    /// More of the agent in front.
    pub agent: Option<Sight>,
}

/// Looks at who has each terminal. Asks the system about several processes for
/// each, so not on the thread of the windows.
pub fn look(panes: Vec<(u64, Held)>) -> Vec<Look> {
    let look = |(pane, held): (u64, Held)| match held.job() {
        Some(job) => Look { pane, held, front: Front::Agent(job.kind), agent: Some(sight::of(job)) },
        None => {
            let front = held.program().map_or(Front::Shell, |name| Front::Program(crate::status::clean(&name)));
            Look { pane, held, front, agent: None }
        }
    };
    panes.into_iter().map(look).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(name: &str) -> Front {
        Front::Program(name.into())
    }

    #[test]
    fn what_is_in_front_is_told_since_it_was_first_seen() {
        let mut fronts = Fronts::default();
        let (shell, job) = (Held::stand_in(1, 1), Held::stand_in(1, 2));
        assert!(fronts.take(vec![(7, shell, Front::Shell)], 100));
        assert!(fronts.take(vec![(7, job, runs("cargo"))], 102));
        assert!(!fronts.take(vec![(7, job, runs("cargo"))], 104), "nothing new");
        assert_eq!(fronts.of(7, Some(job)).unwrap().since, 102);
        // Somebody else has the terminal by now, or nobody.
        assert_eq!((fronts.of(7, Some(shell)), fronts.of(7, None), fronts.of(8, Some(job))), (None, None, None));
    }

    #[test]
    fn the_program_that_ran_is_known_until_another_command_starts() {
        let mut fronts = Fronts::default();
        let (shell, job) = (Held::stand_in(1, 1), Held::stand_in(1, 2));
        fronts.take(vec![(7, job, Front::Agent(AgentKind::Claude)), (8, job, runs("make"))], 1);
        fronts.take(vec![(7, shell, Front::Shell), (8, shell, Front::Shell)], 2);
        assert_eq!((fronts.ran(7), fronts.ran(8)), (Some(&Front::Agent(AgentKind::Claude)), Some(&runs("make"))));
        fronts.starts(8);
        assert_eq!(fronts.ran(8), None);
        // Its pane closed.
        fronts.take(Vec::new(), 3);
        assert_eq!(fronts.ran(7), None);
    }
}
