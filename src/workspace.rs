//! What is open in NyX, taken out of `App` piece by piece. So far the numbers
//! of the panes; the windows and the panes themselves are still in `App`.

/// Gives every pane its number, the first shell's too. The app has one, made
/// in `main`, and nothing else decides a number.
#[derive(Debug)]
pub struct PaneIds {
    next: u64,
}

/// The number of a pane about to be made (see `Pane::start`). Only `PaneIds`
/// makes one, and it cannot be copied: a pane uses it up. So no pane gets the
/// number of one that was there before, whose events may still come.
#[derive(Debug, PartialEq, Eq)]
pub struct PaneId(u64);

/// The number of the first pane of a run.
const FIRST: u64 = 1;

impl PaneIds {
    pub fn new() -> Self {
        Self { next: FIRST }
    }

    /// A number no pane has had.
    pub fn fresh(&mut self) -> PaneId {
        let id = PaneId(self.next);
        self.next += 1;
        id
    }

    /// Numbers for what `make` makes. When it gives up they were no pane's yet
    /// and are given again, so it must not have put one aside.
    pub fn if_made<T>(&mut self, make: impl FnOnce(&mut PaneIds) -> Option<T>) -> Option<T> {
        let mut trial = PaneIds { next: self.next };
        let made = make(&mut trial)?;
        *self = trial;
        Some(made)
    }
}

impl PaneId {
    /// As the maps, the split trees, events and `NYX_PANE` have it.
    pub fn get(&self) -> u64 {
        self.0
    }

    /// The first pane of the run.
    pub fn is_first(&self) -> bool {
        self.0 == FIRST
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_go_up_and_only_what_is_made_uses_them() {
        let mut ids = PaneIds::new();
        let first = ids.fresh();
        assert!(first.is_first());
        let given_up: Option<()> = ids.if_made(|ids| {
            assert_eq!([ids.fresh().get(), ids.fresh().get()], [2, 3]);
            None
        });
        assert_eq!(given_up, None);
        let made = ids.if_made(|ids| Some([ids.fresh(), ids.fresh()])).unwrap();
        assert_eq!(made.map(|id| id.get()), [2, 3], "nothing had them");
        let next = ids.fresh();
        assert_eq!((next.get(), next.is_first()), (4, false));
    }
}
