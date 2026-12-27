//! What an agent writes in its prompt for a picture that it took: Claude Code and
//! Codex have `[Image #1]` in place of the path. They read the file first, so it
//! comes a moment after the path was pasted.

use nyx_vt::{Row, Terminal};

const LABEL: &str = "[Image #";

/// Those on a screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Labels {
    count: usize,
    /// The highest number.
    last: u32,
}

impl Labels {
    pub fn on(term: &Terminal) -> Self {
        // One can go on in the next line.
        let rows = (0..term.lines() as i32).filter_map(|y| term.row(y));
        Self::of(&rows.flat_map(Row::cells).map(|cell| cell.ch).collect::<String>())
    }

    fn of(text: &str) -> Self {
        let numbers = text.split(LABEL).skip(1).filter_map(|rest| {
            let (number, _) = rest.split_once(']')?;
            number.parse().ok()
        });
        numbers.fold(Self::default(), |all, number: u32| Self { count: all.count + 1, last: all.last.max(number) })
    }

    /// Whether there is one that was not there `before`. An old one may have left
    /// the screen as it came.
    pub fn more_than(self, before: Self) -> bool {
        self.count > before.count || self.last > before.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_picture_is_seen_however_the_screen_moved() {
        let none = Labels::of("> look at this [Image] #1");
        let one = Labels::of("> [Image #1] ");
        assert_eq!((none, one), (Labels::default(), Labels { count: 1, last: 1 }));
        assert!(one.more_than(none) && !one.more_than(one) && !none.more_than(one));
        assert!(Labels::of("> [Image #1] [Image #2]").more_than(one));
        assert!(Labels::of("> [Image #2]").more_than(one), "the first left the screen");
        assert!(Labels::of("⎿ [Image #1]\n> [Image #1]").more_than(one), "Codex counts anew for each request");
        assert_eq!(Labels::of("[Image #x] [Image #99999999999] [Image #"), Labels::default());
    }

    #[test]
    fn one_that_is_broken_over_two_lines_counts() {
        let mut term = Terminal::new(10, 4, nyx_vt::Config::default());
        term.advance(b"> abcd [Image #12] x");
        assert_eq!(Labels::on(&term), Labels { count: 1, last: 12 });
    }
}
