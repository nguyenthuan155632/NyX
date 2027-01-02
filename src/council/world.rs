//! What a Council has to know of the panes, asked when it is needed. `app::council` answers
//! from the app, and a test from a list: nothing in `crate::council` has a window.

use std::path::PathBuf;
use std::time::Instant;

use nyx_council::{AgentKind, Millis};

use crate::instance::agent::Process;

/// The agent in a pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sits {
    pub agent: AgentKind,
    /// None when it cannot be told which process it is.
    pub process: Option<Process>,
    /// As its hooks or its status line say it.
    pub session: Option<String>,
    pub model: Option<String>,
    pub folder: Option<PathBuf>,
    pub does: Does,
    /// When the status line of Codex last said that it shows this session.
    pub shown: Option<Millis>,
    /// When its first turn began.
    pub began: Option<Millis>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Works,
    /// It waits for a yes or an answer of the person.
    Asks,
    Rests,
    Ended,
}

pub trait World {
    /// The shell of a pane, or the program that the pane was started with.
    fn shell(&self, pane: u64) -> Option<u32>;
    fn sits(&self, pane: u64) -> Option<Sits>;
    /// All panes, in the order in which a person sees them.
    fn panes(&self) -> Vec<u64>;
    /// What its tab is called.
    fn title(&self, pane: u64) -> String;
    fn folder(&self, pane: u64) -> Option<PathBuf>;
    /// When the person last typed into it.
    fn typed(&self, pane: u64) -> Option<Instant>;
    /// The limit of its subscription is used up, as last heard.
    fn used_up(&self, agent: AgentKind) -> bool;
}

/// One moment, by both clocks.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    pub at: Instant,
    pub millis: Millis,
}

impl Now {
    pub fn new() -> Self {
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        Self { at: Instant::now(), millis: since.map_or(0, |since| since.as_millis() as u64) }
    }
}

#[cfg(test)]
pub mod stand_in {
    use std::collections::BTreeMap;

    use super::*;

    /// Panes as a test wants them.
    #[derive(Default)]
    pub struct Panes {
        pub shells: BTreeMap<u64, u32>,
        pub sits: BTreeMap<u64, Sits>,
        pub typed: BTreeMap<u64, Instant>,
        pub used_up: bool,
    }

    impl World for Panes {
        fn shell(&self, pane: u64) -> Option<u32> {
            self.shells.get(&pane).copied()
        }
        fn sits(&self, pane: u64) -> Option<Sits> {
            self.sits.get(&pane).cloned()
        }
        fn panes(&self) -> Vec<u64> {
            self.shells.keys().copied().collect()
        }
        fn title(&self, pane: u64) -> String {
            format!("tab {pane}")
        }
        fn folder(&self, pane: u64) -> Option<PathBuf> {
            self.sits(pane)?.folder
        }
        fn typed(&self, pane: u64) -> Option<Instant> {
            self.typed.get(&pane).copied()
        }
        fn used_up(&self, _: AgentKind) -> bool {
            self.used_up
        }
    }
}
