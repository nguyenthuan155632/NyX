//! Picks that are no targets yet: what is picked in an editor or a page is
//! asked of another process first. Until it answers the pick has its turn,
//! so that A and B are what was clicked first and second, whichever of them
//! came first.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{Keys, Picked, Pilot, Target, editor, web};

/// What has to be asked before a pick is a target, and of whom. What asks is
/// `app::pilot::sources::ask`, and of a page `app::pilot::pages`.
#[derive(Debug, PartialEq)]
pub enum Question {
    Editor(editor::Question),
    Web(web::Question),
}

/// A question, and the number its answer comes back with.
#[derive(Debug, PartialEq)]
pub struct Asked {
    pub ticket: u64,
    pub what: Question,
}

#[derive(Default)]
pub(super) struct Turns(VecDeque<Turn>);

struct Turn {
    ticket: u64,
    /// What came of it, once something did.
    came: Option<Option<Target>>,
}

impl Turns {
    fn add(&mut self, came: Option<Option<Target>>) -> u64 {
        // No other draft has the number either: the answer to a question of
        // one that was closed is not taken for that of another.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let ticket = NEXT.fetch_add(1, Ordering::Relaxed);
        self.0.push_back(Turn { ticket, came });
        ticket
    }

    pub(super) fn targets(&self) -> impl Iterator<Item = &Target> {
        self.0.iter().filter_map(|turn| turn.came.as_ref()?.as_ref())
    }

    pub(super) fn into_targets(self) -> impl Iterator<Item = Target> {
        self.0.into_iter().filter_map(|turn| turn.came?)
    }

    /// `target` waits for those that were picked before it.
    pub(super) fn queue(&mut self, target: Target) {
        self.add(Some(Some(target)));
    }

    /// The next one whose turn it is, if it came.
    fn next(&mut self) -> Option<Option<Target>> {
        self.0.front()?.came.as_ref()?;
        self.0.pop_front()?.came
    }
}

impl Pilot {
    /// A pick of what `what` asks for: it has its turn from now on. The keys
    /// come back to the instruction.
    pub fn ask(&mut self, what: Question) -> Picked {
        if self.goes() {
            return Picked::Nothing;
        }
        self.written();
        self.keys = Keys::Held;
        Picked::Waits(Some(Asked { ticket: self.turns.add(None), what }))
    }

    /// Whether `ticket` is that of something still asked for.
    pub fn waits_for(&self, ticket: u64) -> bool {
        self.turns.0.iter().any(|turn| turn.ticket == ticket && turn.came.is_none())
    }

    /// Whether something that was picked is still asked for.
    pub fn waits(&self) -> bool {
        !self.turns.0.is_empty()
    }

    /// The answer to the question `ticket`: the target, or that there is
    /// none. Gives what is not pointed at after all, to let go of.
    pub fn arrive(&mut self, ticket: u64, target: Option<Target>) -> Vec<Target> {
        let Some(turn) = self.turns.0.iter_mut().find(|turn| turn.ticket == ticket) else {
            return target.into_iter().collect();
        };
        turn.came = Some(target);
        let mut spare = Vec::new();
        while let Some(came) = self.turns.next() {
            let Some(target) = came else {
                continue;
            };
            if self.pointed().any(|t| t.source.is_same(&target.source)) {
                spare.push(target);
            } else if let Picked::Asks(Some(old)) = self.seat(target) {
                spare.push(*old);
            }
        }
        spare
    }
}
