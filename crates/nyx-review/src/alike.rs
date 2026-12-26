//! Which findings are probably the same issue, found by several reviewers.
//! They are shown together and nothing else: every finding stays the one it
//! is, with its reviewer and with what was made of it.
//!
//! Two findings are alike when all of this holds, and nothing is guessed from
//! anything else:
//!
//! - they are of the same review, so of the same comparison, and of different
//!   reviewers: one who sends two findings means two;
//! - their category is the same;
//! - the location that stands for each, as its reviewer gave it, is in the
//!   same file, whichever of its names each used, on the same side, and the
//!   lines overlap or touch;
//! - their titles and impacts share at least [`SHARED`] words, and those are
//!   at least [`PART`] of the words of the one that has fewer.
//!
//! A finding joins the first group whose first finding it is like, unless its
//! reviewer has one in it already. So what is together never depends on a
//! chain of findings that are each a little like the next. The person can take
//! any out of it ([`Item::apart`](crate::Item)).

use std::cell::OnceCell;
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::finding::{Category, Side};
use crate::item::Item;
use crate::review::Review;

/// Fewest words that two findings share.
pub const SHARED: usize = 3;
/// The least part of the words of the shorter one that the other has too: so
/// many in so many.
pub const PART: (usize, usize) = (1, 3);
/// Most words looked at; the title comes first.
const WORDS: usize = 64;

/// Words that say nothing about what an issue is. Shorter ones are left out
/// anyway.
const COMMON: [&str; 40] = [
    "about", "after", "also", "and", "any", "are", "because", "been", "but", "can", "could", "does", "for", "from", "has", "have", "into", "its", "may", "more", "not", "only", "should", "that",
    "the", "their", "then", "there", "they", "this", "was", "when", "where", "which", "while", "will", "with", "without", "would", "you",
];

/// The findings of a review, those that are alike together. All are indices
/// in `Review::items`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Groups {
    /// In the order of their first findings; most have only that one.
    groups: Vec<Vec<usize>>,
    /// Which of them each finding is in.
    of: Vec<usize>,
}

impl Groups {
    pub fn new(review: &Review) -> Groups {
        let about: Vec<About> = review.items.iter().map(|item| About::new(item)).collect();
        let mut all = Groups { groups: Vec::new(), of: Vec::with_capacity(about.len()) };
        for (i, a) in about.iter().enumerate() {
            let joins = |g: &Vec<usize>| about[g[0]].is_like(a) && g.iter().all(|&m| about[m].item.by != a.item.by);
            let at = all.groups.iter().position(joins).unwrap_or_else(|| {
                all.groups.push(Vec::new());
                all.groups.len() - 1
            });
            all.groups[at].push(i);
            all.of.push(at);
        }
        all
    }

    pub fn iter(&self) -> impl Iterator<Item = &[usize]> {
        self.groups.iter().map(Vec::as_slice)
    }

    /// The findings that finding `i` is together with, itself among them, in
    /// their order. Empty when there is no such finding.
    pub fn of(&self, i: usize) -> &[usize] {
        self.of.get(i).map_or(&[], |&g| &self.groups[g])
    }
}

/// What a finding is compared by.
struct About<'a> {
    item: &'a Item,
    place: Option<(&'a str, Side, (u32, u32))>,
    /// A number for each word, sorted: hundreds of findings at one place are
    /// each compared with all the others. Made when another finding is at the
    /// same place, which few are.
    words: OnceCell<Vec<u64>>,
}

impl<'a> About<'a> {
    fn new(item: &'a Item) -> About<'a> {
        let place = item.finding.primary().filter(|_| !item.apart).map(|i| {
            let location = &item.finding.locations[i];
            // Lines of a file are those it has now.
            let side = location.side().unwrap_or(Side::New);
            let path = item.anchor(i).and_then(|a| a.path_on(side)).unwrap_or_else(|| location.path());
            (path, side, location.range())
        });
        About { item, place, words: OnceCell::new() }
    }

    fn is_like(&self, other: &About) -> bool {
        self.item.by != other.item.by && self.category() == other.category() && self.is_near(other) && self.says_like(other)
    }

    fn category(&self) -> Category {
        self.item.finding.category
    }

    fn is_near(&self, other: &About) -> bool {
        let (Some((path, side, (start, end))), Some((other_path, other_side, (other_start, other_end)))) = (self.place, other.place) else { return false };
        path == other_path && side == other_side && start <= other_end.saturating_add(1) && other_start <= end.saturating_add(1)
    }

    fn says_like(&self, other: &About) -> bool {
        #[cfg(test)]
        tests::WORK.with(|w| w.set((w.get().0, w.get().1 + 1)));
        let (a, b) = (self.words(), other.words());
        let shared = shared(a, b);
        shared >= SHARED && shared * PART.1 >= a.len().min(b.len()) * PART.0
    }

    fn words(&self) -> &[u64] {
        let f = &self.item.finding;
        self.words.get_or_init(|| {
            #[cfg(test)]
            tests::WORK.with(|w| w.set((w.get().0 + 1, w.get().1)));
            let mut all: Vec<u64> = words(&f.title).chain(words(&f.impact)).take(WORDS).map(|w| number(&w)).collect();
            all.sort_unstable();
            all.dedup();
            all
        })
    }
}

fn number(word: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    word.hash(&mut hasher);
    hasher.finish()
}

/// How many of the sorted numbers `a` are in `b` too.
fn shared(a: &[u64], mut b: &[u64]) -> usize {
    let mut n = 0;
    for x in a {
        b = &b[b.iter().take_while(|&y| y < x).count()..];
        n += usize::from(b.first() == Some(x));
    }
    n
}

/// The words of `text` that say something, small, and without the `s` of
/// more than one.
fn words(text: &str) -> impl Iterator<Item = String> {
    let parts = text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2);
    parts.map(str::to_lowercase).filter(|w| !COMMON.contains(&w.as_str())).map(|w| match w.strip_suffix('s') {
        Some(one) if one.len() > 2 && !one.ends_with('s') => one.into(),
        _ => w,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anchor::{Anchor, Binding};
    use crate::finding::Location;
    use crate::reviewer::Reviewer;
    use crate::store::tests::{ME, finding, new};
    use crate::{FindingId, Sender, Store};

    thread_local! {
        /// How many findings were cut into words, and how many pairs were
        /// compared by them.
        pub(super) static WORK: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    }

    fn new_lines(path: &str, start: u32, end: u32) -> Location {
        Location::Diff { path: path.into(), side: Side::New, start, end }
    }

    /// A finding of reviewer `by`.
    fn item(by: usize, at: Location, title: &str, impact: &str) -> Item {
        let mut f = finding(&format!("f{by}"), 1, title).0;
        (f.impact, f.locations) = (impact.into(), vec![at]);
        Item::new(f, vec![Binding::Unavailable { reason: "x".into() }], by)
    }

    fn alike(a: &Item, b: &Item) -> bool {
        let (ab, ba) = (About::new(a).is_like(&About::new(b)), About::new(b).is_like(&About::new(a)));
        assert_eq!(ab, ba, "whichever comes first");
        ab
    }

    #[test]
    fn the_same_issue_in_other_words_is_one() {
        let at = |start, end| new_lines("src/checkout.ts", start, end);
        for (one, other) in [
            (("A second click submits the same order twice", "One checkout creates two orders."), ("Double click on Place order creates duplicate orders", "The customer is charged for a second order.")),
            (("Every row runs its own query", "Opening the list of orders runs 200 queries."), ("N+1 query for the rows of the order list", "The page needs a query for each row, 3 s with 200 orders.")),
            (("Two clicks on Place order create two orders", "Whoever clicks twice pays for two orders."), ("A second click on Place order sends a request for nothing", "The server drops the second order of a cart, so only the request is lost.")),
            (("Missing timeout on the payment request", "A slow provider blocks the worker."), ("Payment request can hang forever", "There is no timeout, so a worker is blocked.")),
        ] {
            let (a, b) = (item(0, at(41, 45), one.0, one.1), item(1, at(43, 50), other.0, other.1));
            assert!(alike(&a, &b), "{} / {}", one.0, other.0);
        }
    }

    #[test]
    fn two_issues_on_the_same_lines_are_two() {
        let at = || new_lines("src/checkout.ts", 41, 45);
        for (one, other) in [
            (("A second click submits the same order twice", "One checkout creates two orders."), ("The error of a failed payment is swallowed", "The page says that all went well.")),
            (("Missing timeout on the payment request", "A slow provider blocks the worker."), ("The payment request logs the card number", "Card numbers are in the log of the server.")),
            (("The total is rounded before tax", "Totals are off by a cent."), ("The function does too much", "It is hard to test.")),
        ] {
            assert!(!alike(&item(0, at(), one.0, one.1), &item(1, at(), other.0, other.1)), "{} / {}", one.0, other.0);
        }
    }

    #[test]
    fn each_part_of_the_rule_is_needed() {
        let (title, impact) = ("A second click submits the same order twice", "One checkout creates two orders.");
        let of = |by, at| item(by, at, title, impact);
        let here = || new_lines("a.ts", 10, 12);
        let a = of(0, here());
        assert!(alike(&a, &of(1, here())));
        assert!(alike(&a, &of(1, new_lines("a.ts", 13, 13))), "the next line touches");
        assert!(!alike(&a, &of(1, new_lines("a.ts", 14, 14))));
        assert!(!alike(&a, &of(0, here())), "of one reviewer");
        assert!(!alike(&a, &of(1, new_lines("b.ts", 10, 12))));
        assert!(!alike(&a, &of(1, Location::Diff { path: "a.ts".into(), side: Side::Old, start: 10, end: 12 })));
        assert!(alike(&a, &of(1, Location::File { path: "a.ts".into(), start: 10, end: 12 })), "the file as it is now");
        let mut other = of(1, here());
        other.finding.category = Category::Reliability;
        assert!(!alike(&a, &other));
        let mut other = of(1, here());
        other.apart = true;
        assert!(!alike(&a, &other), "the person said so");
        let mut nowhere = of(1, here());
        (nowhere.finding.locations, nowhere.bindings) = (Vec::new(), Vec::new());
        assert!(!alike(&a, &nowhere));
        // Two words are not enough, however short both are.
        assert!(!alike(&item(0, here(), "Timeout missing", "None."), &item(1, here(), "Timeouts missing", "Bad.")));
    }

    /// The most there can be, all of one line and no two alike: worked out on
    /// each change, where the window is drawn. The words of each are made once,
    /// and no pair is looked at twice; at any other place, neither is done.
    #[test]
    fn as_many_as_there_can_be_at_one_place_are_each_read_once() {
        let mut review = Store::default();
        let id = review.start(ME, new()).unwrap();
        let mut review = Review::clone(review.get(&id).unwrap());
        let words = |n: usize| (0..30).map(|k| format!("word{}", n * 30 + k)).collect::<Vec<_>>().join(" ");
        review.items = (0..500).map(|n| std::sync::Arc::new(item(n % 17, new_lines("a.ts", 5, 5), &words(n), "None."))).collect();
        let work = |review: &Review| {
            WORK.with(|w| w.set((0, 0)));
            let start = std::time::Instant::now();
            assert_eq!(Groups::new(review).iter().count(), 500);
            // Far more than it takes, in case each pair costs much more.
            assert!(start.elapsed() < std::time::Duration::from_secs(10), "{:?}", start.elapsed());
            WORK.with(std::cell::Cell::get)
        };
        let (read, pairs) = work(&review);
        assert_eq!(read, 500);
        assert!((100_000..=500 * 499 / 2).contains(&pairs), "{pairs}");
        review.items = (0..500).map(|n| std::sync::Arc::new(item(n % 17, new_lines("a.ts", 5 * n as u32 + 1, 5 * n as u32 + 1), &words(n), "None."))).collect();
        assert_eq!(work(&review), (0, 0));
    }

    #[test]
    fn a_renamed_file_is_one_file_by_either_name() {
        let paths = || (Some("old.ts".to_string()), Some("new.ts".to_string()));
        let of = |by, path: &str| {
            let mut i = item(by, new_lines(path, 3, 3), "Wrong total of an order", "Totals are wrong.");
            i.bindings = vec![Binding::Bound(Anchor::new(paths(), &["x"]))];
            i
        };
        assert!(alike(&of(0, "old.ts"), &of(1, "new.ts")));
    }

    #[test]
    fn a_group_has_one_of_each_reviewer_and_one_taken_out_stays_out() {
        let mut s = Store::default();
        let id = s.start(ME, new()).unwrap();
        let mut senders = vec![Sender::from(ME)];
        for name in ["perf", "safety"] {
            let token = s.contributor(ME, &id, Reviewer { name: Some(name.into()), role: None }).unwrap();
            senders.push(Sender { pane: ME, token: Some(token) });
        }
        let at = |line| new_lines("a.ts", line, line);
        for (by, name, line) in [(0, "a", 5), (1, "a", 6), (0, "b", 6), (1, "b", 7), (2, "a", 90), (2, "b", 4)] {
            let Item { mut finding, bindings, .. } = item(by, at(line), "A second click submits the same order twice", "Two orders.");
            finding.id = name.into();
            s.publish(senders[by].clone(), &id, finding, bindings).unwrap();
        }
        let groups = |s: &Store| Groups::new(s.get(&id).unwrap()).iter().map(<[usize]>::to_vec).collect::<Vec<_>>();
        // The third is of who has the first already, so it starts one, and the
        // fourth touches the lines of that one only.
        assert_eq!(groups(&s), [vec![0, 1, 5], vec![2, 3], vec![4]]);
        let all = Groups::new(s.get(&id).unwrap());
        assert_eq!((all.of(5), all.of(4), all.of(6)), (&[0, 1, 5][..], &[4][..], &[][..]));
        s.set_apart(&id, &[FindingId::new(1, "a")], true).unwrap();
        assert_eq!(groups(&s), [vec![0, 5], vec![1], vec![2, 3], vec![4]]);
        // Also when its reviewer sends it again.
        let mut again = s.get(&id).unwrap().items[1].finding.clone();
        again.sequence = 2;
        s.publish(senders[1].clone(), &id, again, vec![Binding::Unavailable { reason: "x".into() }]).unwrap();
        assert_eq!(groups(&s)[1], [1]);
        s.set_apart(&id, &[FindingId::new(1, "a")], false).unwrap();
        assert_eq!(groups(&s)[0], [0, 1, 5]);
        assert_eq!(s.get(&id).unwrap().items.len(), 6, "none is ever gone");
    }
}
