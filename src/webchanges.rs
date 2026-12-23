//! `nyx web read --changes`: what is new in a page's text since the agent was
//! last given it. It is compared with what the agent holds, not with the page
//! as it last was: a part, or some lines around a word, give only some of it,
//! and a change that is elsewhere is still to be told.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::webreading::lines;

/// Most characters of changes that are listed; more of them are no quicker to
/// read than the page.
const MOST: usize = 20_000;
/// Most characters of a line that is gone.
const GONE: usize = 160;
/// Most pairs of lines compared one by one, where no line tells which is which.
const PAIRS: usize = 1_000_000;

/// A page's text as an agent holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Known(Vec<Line>);

#[derive(Clone, Debug, PartialEq)]
struct Line {
    text: String,
    /// It was given. If not it stood in the page when another part was.
    seen: bool,
}

/// What an agent was given of a line of the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Given {
    Nothing,
    All,
    /// This, in its place.
    Cut(String),
}

/// What happened to a page's text.
#[derive(Debug, PartialEq)]
pub enum Changes {
    Nothing,
    /// How many places changed, and the lines there: `- ` before one that is
    /// gone, `+ ` before one that is new, `…` between two places.
    Some(usize, String),
    /// So much that the page is the shorter answer.
    Most,
}

impl Known {
    /// The page's text is `now`, of which `given` was given, by the numbers of
    /// `webreading::lines`.
    pub fn new(now: &str, given: &[Given]) -> Known {
        let line = |(n, (_, text)): (usize, (usize, &str))| Line { text: text.into(), seen: given.get(n) == Some(&Given::All) };
        Known(lines(now).into_iter().enumerate().map(line).collect())
    }

    /// Whether all of it was given.
    pub fn whole(&self) -> bool {
        self.0.iter().all(|line| line.seen)
    }

    /// Whether `text` stands only in lines that were never given.
    pub fn lacks(&self, text: &str) -> bool {
        let mut there = self.0.iter().filter(|line| line.text.contains(text)).peekable();
        there.peek().is_some() && !there.any(|line| line.seen)
    }

    /// What is another in `now`.
    pub fn since(&self, now: &str) -> Changes {
        let now = lines(now);
        let hunks = self.hunks(&now);
        let (mut out, mut count, mut new) = (String::new(), 0, 0);
        for (old, fresh) in hunks {
            // Nobody misses what they never had.
            let gone: Vec<&Line> = self.0[old].iter().filter(|line| line.seen).collect();
            if gone.is_empty() && fresh.is_empty() {
                continue;
            }
            if count > 0 {
                out.push_str("…\n");
            }
            count += 1;
            for line in gone {
                match line.text.char_indices().nth(GONE) {
                    Some((end, _)) => out.push_str(&format!("- {}…\n", &line.text[..end])),
                    None => out.push_str(&format!("- {}\n", line.text)),
                }
            }
            for (_, line) in &now[fresh] {
                new += line.len();
                out.push_str(&format!("+ {line}\n"));
            }
        }
        out.pop();
        let all: usize = now.iter().map(|l| l.1.len()).sum();
        match count {
            0 => Changes::Nothing,
            _ if new * 2 > all || out.chars().count() > MOST => Changes::Most,
            _ => Changes::Some(count, out),
        }
    }

    /// The changes to `now` were told.
    pub fn told(&mut self, now: &str) {
        let now = lines(now);
        let mut seen = vec![true; now.len()];
        self.same(&now, |old, new| seen[new] = self.0[old].seen);
        self.0 = now.iter().zip(seen).map(|(l, seen)| Line { text: l.1.into(), seen }).collect();
    }

    /// The page is `now`, and `given` of it was given. What changed elsewhere
    /// stays as the agent holds it. `start`: it was read from its start, so a
    /// page that is another for the most part is begun anew.
    pub fn learn(&mut self, now: &str, given: &[Given], start: bool) {
        let fresh = Known::new(now, given);
        let now = lines(now);
        let hunks = self.hunks(&now);
        let all: usize = now.iter().map(|l| l.1.len()).sum();
        let new: usize = hunks.iter().flat_map(|h| &now[h.1.clone()]).map(|l| l.1.len()).sum();
        if fresh.whole() || (start && new * 2 > all) {
            *self = fresh;
            return;
        }
        let is = |n: usize| given.get(n) == Some(&Given::All);
        let mut out: Vec<Line> = Vec::with_capacity(now.len());
        let (mut old, mut at) = (0, 0);
        for (gone, came) in hunks.into_iter().chain([(self.0.len()..self.0.len(), now.len()..now.len())]) {
            for (line, n) in self.0[old..gone.start].iter().zip(at..) {
                out.push(Line { text: line.text.clone(), seen: line.seen || is(n) });
            }
            (old, at) = (gone.end, came.end);
            // Where lines only went, those on both sides show it.
            let shows = if came.is_empty() {
                (came.start == 0 || is(came.start - 1)) && (came.start == now.len() || is(came.start))
            } else {
                came.clone().all(is)
            };
            let kept = if shows { gone.end..gone.end } else { gone };
            let mut held: HashSet<&str> = self.0[kept.clone()].iter().map(|line| line.text.as_str()).collect();
            out.extend(self.0[kept].iter().cloned());
            // What was given of it is held as well: it can go back to what it was.
            for n in came {
                let text = match given.get(n) {
                    Some(Given::All) => now[n].1,
                    Some(Given::Cut(text)) => text.as_str(),
                    _ => continue,
                };
                if held.insert(text) {
                    out.push(Line { text: text.into(), seen: true });
                }
            }
        }
        self.0 = out;
    }

    fn hunks(&self, now: &[(usize, &str)]) -> Vec<Hunk> {
        // Numbers in place of the lines: each is compared many times.
        let mut numbers = HashMap::new();
        let mut number = |text| {
            let next = numbers.len();
            *numbers.entry(text).or_insert(next)
        };
        let old: Vec<usize> = self.0.iter().map(|l| number(l.text.as_str())).collect();
        let new: Vec<usize> = now.iter().map(|l| number(l.1)).collect();
        let mut out = Vec::new();
        differ(&old, &new, (0, 0), 0, &mut out);
        out
    }

    /// Calls `each` with the numbers of a line here and in `now` that is the
    /// same.
    fn same(&self, now: &[(usize, &str)], mut each: impl FnMut(usize, usize)) {
        let (mut old, mut new) = (0, 0);
        for (gone, came) in self.hunks(now).into_iter().chain([(self.0.len()..self.0.len(), now.len()..now.len())]) {
            (old..gone.start).zip(new..came.start).for_each(|(o, n)| each(o, n));
            (old, new) = (gone.end, came.end);
        }
    }
}

/// Lines that are gone, and those in their place.
type Hunk = (Range<usize>, Range<usize>);

/// The places where `new` is not `old`, in order. Both start `at` there in the
/// whole.
fn differ(old: &[usize], new: &[usize], at: (usize, usize), depth: usize, out: &mut Vec<Hunk>) {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let (old, new) = (&old[start..], &new[start..]);
    let end = old.iter().rev().zip(new.iter().rev()).take_while(|(a, b)| a == b).count();
    let (old, new) = (&old[..old.len() - end], &new[..new.len() - end]);
    let at = (at.0 + start, at.1 + start);
    if old.is_empty() && new.is_empty() {
        return;
    }
    let mut pairs = if old.is_empty() || new.is_empty() || depth > 50 { Vec::new() } else { anchors(old, new) };
    let anchored = !pairs.is_empty();
    if !anchored && old.len() * new.len() <= PAIRS {
        pairs = common(old, new);
    }
    if pairs.is_empty() {
        out.push((at.0..at.0 + old.len(), at.1..at.1 + new.len()));
        return;
    }
    pairs.push((old.len(), new.len()));
    let (mut o, mut n) = (0, 0);
    for (a, b) in pairs {
        if anchored {
            differ(&old[o..a], &new[n..b], (at.0 + o, at.1 + n), depth + 1, out);
        } else if o < a || n < b {
            out.push((at.0 + o..at.0 + a, at.1 + n..at.1 + b));
        }
        (o, n) = (a + 1, b + 1);
    }
}

/// The lines that are once in each, as many as are in the same order.
fn anchors(old: &[usize], new: &[usize]) -> Vec<(usize, usize)> {
    let once = |all: &[usize]| {
        let mut at: HashMap<usize, Option<usize>> = HashMap::new();
        for (i, line) in all.iter().enumerate() {
            at.entry(*line).and_modify(|at| *at = None).or_insert(Some(i));
        }
        at
    };
    let there = once(new);
    let mut both: Vec<(usize, usize)> = once(old).into_iter().filter_map(|(line, at)| Some((at?, (*there.get(&line)?)?))).collect();
    both.sort_unstable();
    // The longest run of them that rises in both.
    let mut ends: Vec<usize> = Vec::new();
    let mut before = vec![None; both.len()];
    for i in 0..both.len() {
        let to = ends.partition_point(|&e| both[e].1 < both[i].1);
        before[i] = to.checked_sub(1).map(|t| ends[t]);
        if to == ends.len() { ends.push(i) } else { ends[to] = i }
    }
    let mut run: Vec<_> = std::iter::successors(ends.last().copied(), |&i| before[i]).map(|i| both[i]).collect();
    run.reverse();
    run
}

/// The longest row of lines that is in both.
fn common(old: &[usize], new: &[usize]) -> Vec<(usize, usize)> {
    let wide = new.len() + 1;
    let mut most = vec![0u32; (old.len() + 1) * wide];
    for o in (0..old.len()).rev() {
        for n in (0..new.len()).rev() {
            most[o * wide + n] = if old[o] == new[n] {
                most[(o + 1) * wide + n + 1] + 1
            } else {
                most[(o + 1) * wide + n].max(most[o * wide + n + 1])
            };
        }
    }
    let (mut o, mut n, mut out) = (0, 0, Vec::new());
    while o < old.len() && n < new.len() {
        if old[o] == new[n] {
            out.push((o, n));
            (o, n) = (o + 1, n + 1);
        } else if most[(o + 1) * wide + n] >= most[o * wide + n + 1] {
            o += 1;
        } else {
            n += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(lines: &[&str]) -> String {
        lines.join("\n\n")
    }

    /// `n` lines with these in place of some.
    fn long(n: usize, other: &[(usize, &str)]) -> String {
        (0..n).map(|i| other.iter().find(|o| o.0 == i).map_or(format!("line {i}\n"), |o| format!("{}\n", o.1))).collect()
    }

    fn all(text: &str) -> Vec<Given> {
        vec![Given::All; lines(text).len()]
    }

    fn some(text: &str, of: Range<usize>) -> Vec<Given> {
        (0..lines(text).len()).map(|n| if of.contains(&n) { Given::All } else { Given::Nothing }).collect()
    }

    fn told(count: usize, text: &str) -> Changes {
        Changes::Some(count, text.into())
    }

    #[test]
    fn only_what_changed_is_told_and_only_once() {
        let first = page(&["# Orders", "[e1 Save]", "Total: 0", "a", "b", "c", "d"]);
        let mut known = Known::new(&first, &all(&first));
        assert_eq!(known.since(&first), Changes::Nothing);
        let next = page(&["# Orders", "[e1 Save]", "Total: 5", "a", "c", "d", "[e9 Undo]"]);
        assert_eq!(known.since(&next), told(3, "- Total: 0\n+ Total: 5\n…\n- b\n…\n+ [e9 Undo]"));
        known.told(&next);
        assert_eq!(known.since(&next), Changes::Nothing);
        assert!(known.whole());
        // Back again is a change.
        assert_eq!(known.since(&first), told(3, "- Total: 5\n+ Total: 0\n…\n+ b\n…\n- [e9 Undo]"));
        assert_eq!(known.since("something else"), Changes::Most);
    }

    #[test]
    fn a_change_in_a_part_not_given_is_not_lost() {
        let first = long(300, &[]);
        let mut known = Known::new(&first, &some(&first, 0..100));
        assert!(!known.whole());
        known.learn(&first, &some(&first, 200..300), false);
        // The page changes in all three parts, and the first is read again.
        let next = long(300, &[(50, "A"), (150, "B"), (250, "C")]);
        known.learn(&next, &some(&next, 0..100), true);
        // The second was never given: what it was is not told.
        assert_eq!(known.since(&next), told(2, "+ B\n…\n- line 250\n+ C"));
        // Read, the third is known as well.
        known.learn(&next, &some(&next, 200..300), false);
        assert_eq!(known.since(&next), told(1, "+ B"));
        known.told(&next);
        assert_eq!(known.since(&next), Changes::Nothing);
        assert!(!known.whole(), "the rest of the second part was never given");
    }

    #[test]
    fn a_text_is_lacking_where_no_line_with_it_was_given() {
        let first = long(20, &[(2, "Order 5"), (12, "Order 5"), (15, "Order 6")]);
        let known = Known::new(&first, &some(&first, 0..10));
        assert!(!known.lacks("Order 5") && known.lacks("Order 6") && !known.lacks("Order 7"));
    }

    #[test]
    fn what_was_seen_in_passing_is_held_as_well() {
        let first = long(100, &[]);
        let mut known = Known::new(&first, &all(&first));
        // A find shows the new line, and the page goes back to the old one.
        let next = long(100, &[(50, "3 results"), (80, "elsewhere")]);
        known.learn(&next, &some(&next, 48..53), false);
        assert_eq!(known.since(&next), told(1, "- line 80\n+ elsewhere"));
        assert_eq!(known.since(&first), told(1, "- 3 results\n+ line 50"));
        // One of two new lines: both are still told, and so is going back.
        let mut known = Known::new(&first, &all(&first));
        let next = long(100, &[(50, "x\ny")]);
        known.learn(&next, &some(&next, 0..51), false);
        assert_eq!(known.since(&next), told(2, "- line 50\n…\n+ y"));
        assert_eq!(known.since(&first), told(1, "- x"));
        // A line that was cut.
        let mut known = Known::new(&first, &all(&first));
        let next = long(100, &[(50, "a long line")]);
        let mut given = some(&next, 0..0);
        given[50] = Given::Cut("a lo…".into());
        known.learn(&next, &given, false);
        known.learn(&next, &given, false);
        assert_eq!(known.since(&next), told(1, "- line 50\n- a lo…\n+ a long line"));
        assert_eq!(known.since(&first), told(1, "- a lo…"));
    }

    #[test]
    fn a_line_that_went_is_known_only_where_both_sides_were_given() {
        let first = long(100, &[]);
        let next = first.replacen("line 50\n", "", 1);
        for (given, knows) in [(0..50, false), (50..99, false), (49..51, true)] {
            let mut known = Known::new(&first, &all(&first));
            known.learn(&next, &some(&next, given.clone()), false);
            assert_eq!(known.since(&next) == Changes::Nothing, knows, "{given:?}");
        }
    }

    #[test]
    fn another_page_read_from_its_start_is_begun_anew() {
        let first = long(100, &[]);
        let other: String = (0..100).map(|i| format!("other {i}\n")).collect();
        let mut known = Known::new(&first, &all(&first));
        known.learn(&other, &some(&other, 0..5), false);
        assert_eq!(known.since(&other), Changes::Most, "a few lines of it do not do");
        known.learn(&other, &some(&other, 0..50), true);
        assert_eq!(known.since(&other), Changes::Nothing);
        assert!(!known.whole());
    }

    #[test]
    fn lines_that_are_alike_are_told_apart_by_their_place() {
        let first = "x\nopen\nx\nopen\nx\nopen\nmany\nother\nwords\nhere";
        let known = Known::new(first, &all(first));
        assert_eq!(known.since(&first.replacen("open", "paid", 2)), told(2, "- open\n+ paid\n…\n- open\n+ paid"));
        // Too many of them to compare one by one: still right, if longer.
        let alike = |n: usize| "x\ny\n".repeat(n);
        let known = Known::new(&alike(2000), &all(&alike(2000)));
        assert_eq!(known.since(&alike(2000)), Changes::Nothing);
        assert_ne!(known.since(&format!("z\n{}z\n", alike(1999))), Changes::Nothing);
    }

    #[test]
    fn long_changes_are_no_list() {
        let first = long(9000, &[]);
        let known = Known::new(&first, &all(&first));
        let start = std::time::Instant::now();
        let next = first.replace("0\n", "0!\n");
        assert_eq!(known.since(&next), Changes::Most);
        assert!(start.elapsed().as_secs() < 5);
        let gone = format!("{}\n{first}", "g".repeat(500));
        assert_eq!(Known::new(&gone, &all(&gone)).since(&first), told(1, &format!("- {}…", "g".repeat(GONE))));
    }
}
