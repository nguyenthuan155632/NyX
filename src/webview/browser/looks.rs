//! How a page is looked at that somebody waits for: small pictures while it is
//! still, which only tell that something changed, and full ones to see what.

use super::*;

/// How often: a third of the time a change has to rest, at little cost (see
/// docs/browser.md).
const LOOKS: Duration = Duration::from_millis(120);

/// So many small pictures are trusted before a full one is taken again, about
/// two seconds. What it catches should be rare: a change too small to show in a
/// small picture, or one that came between the two of [`Take::Both`], went
/// again and came back. It is told late then, but told.
const TRUSTED: u32 = 16;

/// What is taken of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Take {
    Small,
    Full,
    /// A small one and then a full one, as close to each other as can be. In
    /// this order: what changes between them is in the full one, and the next
    /// small one is another. The other way round it would be in the small one
    /// only, and be taken for what is known.
    Both,
}

/// What a look came to.
#[derive(Debug, PartialEq)]
enum Seen<T> {
    /// It could not be taken this once.
    Nothing,
    Same,
    /// The full picture, which is another than the one before.
    Other(T),
}

/// What is known of a page from the looks at it so far.
struct Looks<T> {
    /// The full picture taken last.
    full: Option<T>,
    /// The small one of the same moment. Only for a page that was still before
    /// it as well: one that moves is looked at in full each time, and has no
    /// use for it.
    small: Option<T>,
    /// The last two full ones were the same.
    still: bool,
    /// How often a small one was the same since then.
    trusted: u32,
}

impl<T: PartialEq> Looks<T> {
    fn new() -> Looks<T> {
        Looks { full: None, small: None, still: false, trusted: 0 }
    }

    /// One look with what `take` takes: the small picture and the full one, as
    /// far as they were asked for and could be had. `small`: small ones are
    /// worth it.
    fn look<E>(&mut self, small: bool, mut take: impl FnMut(Take) -> Result<(Option<T>, Option<T>), E>) -> Result<Seen<&T>, E> {
        let what = match self.small {
            _ if !small || !self.still => Take::Full,
            Some(_) if self.trusted < TRUSTED => Take::Small,
            _ => Take::Both,
        };
        let (mut small, mut full) = take(what)?;
        if what == Take::Small {
            if small.is_some() && small == self.small {
                self.trusted += 1;
                return Ok(Seen::Same);
            }
            // At once, so that nothing is told later for the small one. That is
            // of a moment before this and of no use any more.
            (small, full) = (None, take(Take::Full)?.1);
        }
        self.trusted = 0;
        self.still = full.is_some() && full == self.full;
        self.small = small.filter(|_| self.still);
        Ok(match full {
            None => Seen::Nothing,
            Some(_) if self.still => Seen::Same,
            Some(full) => Seen::Other(self.full.insert(full)),
        })
    }
}

/// Looks at the web view at this address until what is in view changed and came
/// to rest. `None` once nobody waits any more, or the view is gone. Not on the
/// main thread, which only asks WebKit for the pictures.
pub(super) fn until_moved(view: usize, tag: u64, wait: &Wait) -> Option<Moved> {
    let mut rest = wait.begin(Tolerance::EXACT);
    let (mut looks, mut image) = (Looks::new(), Image::default());
    // How many dots along each side are one in what is compared. A small picture
    // has no more than that, so it shows about as much. Where that is every dot,
    // on a screen with one to a point, a small one would have less than one for
    // a pixel of the page, too few for its text, and save little: there are only
    // full ones then.
    let mut by = 1;
    // Not at an even pace, or what turns at the same one would stand still.
    for tick in [LOOKS - LOOKS / 8, LOOKS + LOOKS / 8].into_iter().cycle() {
        let began = Instant::now();
        let seen = looks.look(by > 1, |what| take(view, tag, what, by)).ok()?;
        let now = Instant::now();
        rest.cover(&wait.cover.areas(), now);
        let moved = match seen {
            Seen::Nothing => None,
            Seen::Same => rest.take(now),
            Seen::Other(full) => {
                by = rest.sharp(full.size().0);
                let moved = if full.read(&mut image, by) { rest.push_reduced(&mut image, full.size(), now) } else { None };
                moved.or_else(|| rest.take(now))
            }
        };
        if moved.is_some() {
            return moved;
        }
        std::thread::sleep(tick.saturating_sub(began.elapsed()));
    }
    None
}

/// Has the pictures taken for the wait `tag`; an error once it is over.
fn take(view: usize, tag: u64, what: Take, by: u32) -> Result<(Option<Pixels>, Option<Pixels>), mpsc::RecvError> {
    let ((small, smalls), (full, fulls)) = (mpsc::channel(), mpsc::channel());
    on_main(move || {
        if what != Take::Full {
            look(view, tag, by, small);
        }
        if what != Take::Small {
            look(view, tag, 1, full);
        }
    });
    let pixels = |taken: mpsc::Receiver<Option<Snapshot>>| Ok(taken.recv()?.and_then(|taken| taken.pixels()));
    let small = if what == Take::Full { None } else { pixels(smalls)? };
    let full = if what == Take::Small { None } else { pixels(fulls)? };
    Ok((small, full))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;

    /// A page that is in the next of `states` for each picture taken of it, and
    /// stays in the last. 10 and 11 are the same in a small one.
    struct Page {
        states: Vec<i32>,
        at: usize,
        /// Pictures that cannot be had, by their number.
        fails: fn(usize) -> bool,
        looks: Looks<i32>,
        /// What was taken for each look.
        took: Vec<Vec<Take>>,
        /// The states that were found to be others.
        told: Vec<i32>,
    }

    impl Page {
        fn new(states: &[i32]) -> Page {
            Page { states: states.into(), at: 0, fails: |_| false, looks: Looks::new(), took: vec![], told: vec![] }
        }

        fn look(&mut self, small: bool) -> &[Take] {
            let (states, at, fails) = (&self.states, &mut self.at, self.fails);
            let mut picture = |small: bool| {
                let state = states[(*at).min(states.len() - 1)];
                *at += 1;
                // Never like a full one.
                (!fails(*at)).then_some(if small { 1000 + state.min(10) } else { state })
            };
            let mut took = vec![];
            let seen = self.looks.look(small, |what| {
                took.push(what);
                let small = if what == Take::Full { None } else { picture(true) };
                Ok::<_, Infallible>((small, if what == Take::Small { None } else { picture(false) }))
            });
            if let Ok(Seen::Other(state)) = seen {
                self.told.push(*state);
            }
            self.took.push(took);
            self.took.last().unwrap()
        }

        fn looks(&mut self, times: u32) {
            for _ in 0..times {
                self.look(true);
            }
        }
    }

    #[test]
    fn a_still_page_is_looked_at_with_small_pictures() {
        let mut page = Page::new(&[1]);
        assert_eq!([page.look(true).to_vec(), page.look(true).to_vec(), page.look(true).to_vec()], [[Take::Full], [Take::Full], [Take::Both]]);
        for _ in 0..3 {
            (0..TRUSTED).for_each(|_| assert_eq!(page.look(true), [Take::Small]));
            assert_eq!(page.look(true), [Take::Both]);
        }
        assert_eq!(page.told, [1]);
        // Where they are not worth it there are none.
        let mut page = Page::new(&[1]);
        (0..40).for_each(|_| assert_eq!(page.look(false), [Take::Full]));
    }

    #[test]
    fn a_page_that_moves_costs_no_small_picture() {
        let mut page = Page::new(&(0..50).collect::<Vec<_>>());
        (0..50).for_each(|_| assert_eq!(page.look(true), [Take::Full]));
        assert_eq!(page.told, (0..50).collect::<Vec<_>>());
    }

    #[test]
    fn a_change_is_seen_in_full_in_the_same_look() {
        let mut page = Page::new(&[1]);
        page.looks(7);
        page.states = vec![2];
        assert_eq!(page.look(true), [Take::Small, Take::Full]);
        assert_eq!(page.told, [1, 2]);
        assert_eq!([page.look(true).to_vec(), page.look(true).to_vec(), page.look(true).to_vec()], [[Take::Full], [Take::Both], [Take::Small]]);
    }

    #[test]
    fn a_change_that_no_small_picture_shows_is_told_later() {
        let mut page = Page::new(&[10]);
        page.looks(5);
        page.states = vec![11];
        page.looks(TRUSTED);
        assert_eq!(page.told, [10, 11]);
    }

    /// Also between the two pictures of one look.
    #[test]
    fn a_change_is_told_in_the_next_look_whenever_it_comes() {
        for before in 1..60 {
            let mut page = Page::new(&[vec![1; before], vec![2]].concat());
            while page.at <= before {
                page.look(true);
            }
            page.look(true);
            assert_eq!(page.told, [1, 2], "after {before}");
        }
    }

    /// Whatever a page did, and in whatever moment, the state it stays in is
    /// the last that is told: after a while if it flickered just as both
    /// pictures were taken.
    #[test]
    fn the_state_a_page_stays_in_is_always_told() {
        const LONG: usize = 14;
        let never: fn(usize) -> bool = |_| false;
        for fails in [never, |n| n % 5 == 0, |n| n % 7 < 2] {
            for bits in 0..1 << LONG {
                let states: Vec<i32> = (0..LONG).map(|n| bits >> n & 1).collect();
                let last = states[LONG - 1];
                let mut page = Page { fails, ..Page::new(&states) };
                while page.at < LONG {
                    page.look(true);
                }
                page.looks(TRUSTED + 6);
                assert_eq!(page.told.last(), Some(&last), "{states:?}");
                assert!(page.told.windows(2).all(|two| two[0] != two[1]), "{states:?}");
            }
        }
    }
}
