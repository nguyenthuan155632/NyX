//! `nyx web read --find`: the lines of a page's text that hold some words,
//! with a little of what is around them. The text is the one `read` gives, so
//! its marks (`[e14 Sign in]`) are known here.

use std::collections::BTreeSet;
use std::ops::Range;

use crate::find::{combining_class, push_norm};
use crate::webreading::{LONGEST_MARK, is_mark, lines};

/// Lines given on each side of one that matches.
const AROUND: usize = 2;
/// Most characters of all that is given, but for one line in any case.
const MOST: usize = 8_000;
/// Longer lines are cut to what is around the match.
const LONG: usize = 400;
/// Characters on each side of a match in such a line.
const NEAR: usize = 150;
/// Most places given of one such line.
const PLACES: usize = 10;
/// What `assets/page.js` says an element is, after its mark's name.
const STATES: [&str; 7] = ["expanded", "collapsed", "pressed", "partly pressed", "invalid", "selected", "current"];
const KINDS: [&str; 4] = ["field", "select", "check", "radio"];

/// Where some words are in a page's text.
#[derive(Debug, PartialEq)]
pub struct Found {
    /// The lines to give, one after the other.
    pub text: String,
    pub matches: usize,
    /// How many of those are in `text`.
    pub shown: usize,
    /// The lines of the page that are in `text`, by their number in
    /// `webreading::lines`, and what stands there for one that was cut.
    pub given: Vec<(usize, Option<String>)>,
}

/// Every place `want` is in `text`: in small or capital letters, over line
/// breaks, with letters written in one piece or with their accents apart, and
/// also when a mark begins or ends within it. `None` when there is none.
pub fn find(text: &str, want: &str) -> Option<Found> {
    let mut places = places(&as_read(text, true), want);
    // As it is printed, marks and all.
    for raw in self::places(&as_read(text, false), want) {
        let at = places.partition_point(|p| p.end <= raw.start);
        if places.get(at).is_none_or(|p| p.start >= raw.end) {
            places.insert(at, raw);
        }
    }
    if places.is_empty() {
        return None;
    }
    let lines = lines(text);
    let line_of = |at: usize| lines.partition_point(|l| l.0 <= at).saturating_sub(1);
    let spans: Vec<(usize, usize)> = places.iter().map(|p| (line_of(p.start), line_of(p.end - 1))).collect();
    let near: BTreeSet<usize> = spans.iter().flat_map(|&(a, b)| a.saturating_sub(AROUND)..=(b + AROUND).min(lines.len() - 1)).collect();
    let mut found = Found { text: String::new(), matches: places.len(), shown: 0, given: Vec::new() };
    let mut seen = vec![true; places.len()];
    let (mut chars, mut first) = (0, 0);
    let mut last = None;
    for n in near {
        let (at, line) = lines[n];
        while first < spans.len() && spans[first].1 < n {
            first += 1;
        }
        let here = (first..spans.len()).take_while(|&i| spans[i].0 <= n);
        let mut within = Vec::new();
        for (count, i) in here.enumerate() {
            if count < PLACES {
                within.push(places[i].start.max(at) - at..places[i].end.min(at + line.len()) - at);
            } else if line.chars().nth(LONG).is_some() {
                seen[i] = false;
            }
        }
        let cut = shorten(line, &within);
        let more = cut.as_deref().unwrap_or(line);
        let length = more.chars().count() + 1;
        if chars > 0 && chars + length > MOST {
            break;
        }
        if last.is_some_and(|last| last + 1 < n) {
            found.text.push_str("…\n");
        }
        found.text.push_str(more);
        found.text.push('\n');
        chars += length;
        last = Some(n);
        found.given.push((n, cut));
    }
    found.text.pop();
    found.shown = spans.iter().zip(seen).filter(|(span, seen)| *seen && last.is_some_and(|last| span.1 <= last)).count();
    Some(found)
}

/// The characters of `text` as they are compared, each with where it comes
/// from. `bare`: of a mark only the words the page has there.
fn as_read(text: &str, bare: bool) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = Vec::with_capacity(text.len());
    let mut some = Vec::new();
    // What of marks is left out.
    let mut skips = if bare { marks(text).flat_map(|m| frame(text, m)).collect() } else { Vec::new() }.into_iter().peekable();
    for (at, c) in text.char_indices() {
        while skips.next_if(|s: &Range<usize>| s.end <= at).is_some() {}
        if skips.peek().is_some_and(|s| s.contains(&at)) {
            continue;
        }
        if c.is_whitespace() {
            if out.last().is_none_or(|l| l.0 != ' ') {
                out.push((' ', at));
            }
            continue;
        }
        push_norm(c, &mut some);
        out.extend(some.drain(..).map(|c| (c, at)));
    }
    // Accents typed in another order are the same.
    for run in out.split_mut(|(c, _)| combining_class(*c) == 0) {
        run.sort_by_key(|(c, _)| {
            #[cfg(test)]
            WORK.set(WORK.get() + 1);
            combining_class(*c)
        });
    }
    out
}

#[cfg(test)]
thread_local! {
    /// Bytes read to see where marks end and accents asked for their order, on
    /// this thread: what can grow faster than the page.
    static WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Where `want` is in `text`, from and to, without one in another.
fn places(text: &[(char, usize)], want: &str) -> Vec<Range<usize>> {
    let want: Vec<char> = as_read(want.trim(), false).into_iter().map(|(c, _)| c).collect();
    let mut out = Vec::new();
    let Some(&first) = want.first() else { return out };
    let mut at = 0;
    while at + want.len() <= text.len() {
        let end = at + want.len();
        let is = text[at].0 == first
            && text[at..end].iter().zip(&want).all(|(t, w)| t.0 == *w)
            // `ha` is not in `hà`.
            && text.get(end).is_none_or(|next| combining_class(next.0) == 0);
        if is {
            let ends = text[at..end].iter().map(|t| t.1);
            let (from, to) = (ends.clone().min().unwrap_or(0), ends.max().unwrap_or(0));
            out.push(from..to + 1);
        }
        at = if is { end } else { at + 1 };
    }
    out
}

/// Every place `want` is in `text` as it stands there, marks and all.
pub fn exactly(text: &str, want: &str) -> Vec<Range<usize>> {
    places(&as_read(text, false), want).into_iter().map(|p| p.start..text.ceil_char_boundary(p.end)).collect()
}

/// The marks in `text`, brackets included.
fn marks(text: &str) -> impl Iterator<Item = Range<usize>> {
    let mut after = 0;
    text.match_indices("[e").filter_map(move |(at, _)| {
        if at < after || !is_mark(&text[at..]) {
            return None;
        }
        // A name may have brackets of its own.
        let (mut deep, mut read) = (0, 0);
        let mut first = None;
        // One that is not closed is none, however long the page goes on.
        for c in text.as_bytes()[at..].iter().take(LONGEST_MARK) {
            read += 1;
            match c {
                b'\n' => break,
                b'[' => deep += 1,
                b']' => {
                    deep -= 1;
                    first.get_or_insert(read);
                    if deep == 0 {
                        first = Some(read);
                        break;
                    }
                }
                _ => {}
            }
        }
        #[cfg(test)]
        WORK.set(WORK.get() + read);
        after = at + first?;
        Some(at..after)
    })
}

/// What of the mark at `mark` is not the page's own: `[e14 field ` and
/// ` (invalid)]`, or all of `[e14 …]`.
fn frame(text: &str, mark: Range<usize>) -> [Range<usize>; 2] {
    let all = &text[mark.clone()];
    let digits = all[2..].find(|c: char| !c.is_ascii_digit()).unwrap_or(0) + 2;
    let mut from = digits;
    for kind in KINDS {
        if let Some(rest) = all[digits..].strip_prefix(' ').and_then(|r| r.strip_prefix(kind))
            && rest.starts_with([' ', ':', ']'])
        {
            from = digits + 1 + kind.len();
        }
    }
    let mut to = all.len() - 1;
    if let Some((words, states)) = all[from..to].strip_suffix(')').and_then(|r| r.rsplit_once('('))
        && states.split(", ").all(|s| STATES.contains(&s))
    {
        to = from + words.len();
    }
    if all[from..to].trim() == "…" {
        to = from;
    }
    [mark.start..mark.start + from, mark.start + to..mark.end]
}

/// `line` cut to what is around `within`, or to its start when that is empty;
/// `None` for one that is short enough. No mark is cut in two.
fn shorten(line: &str, within: &[Range<usize>]) -> Option<String> {
    line.char_indices().nth(LONG)?;
    let marks: Vec<Range<usize>> = marks(line).collect();
    let back = |at: usize| line[..at].char_indices().rev().nth(NEAR - 1).map_or(0, |(i, _)| i);
    let on = |at: usize| line[at..].char_indices().nth(NEAR).map_or(line.len(), |(i, _)| at + i);
    let mut parts: Vec<Range<usize>> = Vec::new();
    let near = within.iter().map(|w| back(w.start)..on(line.ceil_char_boundary(w.end)));
    for mut part in near.chain(within.is_empty().then(|| 0..on(0))) {
        for mark in &marks {
            if mark.contains(&part.start) {
                part.start = mark.start;
            }
            if mark.start < part.end && part.end < mark.end {
                part.end = mark.end;
            }
        }
        match parts.last_mut() {
            Some(last) if part.start <= last.end => last.end = last.end.max(part.end),
            _ => parts.push(part),
        }
    }
    let mut out = String::new();
    for part in &parts {
        if part.start > 0 {
            out.push('…');
        }
        out.push_str(&line[part.clone()]);
    }
    if parts.last().is_some_and(|p| p.end < line.len()) {
        out.push('…');
    }
    Some(out).filter(|out| out != line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(page: &str, want: &str) -> String {
        find(page, want).map_or("-".into(), |f| f.text)
    }

    #[test]
    fn a_match_comes_with_the_lines_around_it() {
        let page = "a\n\nb\nc\nThe [e4 Send] button\nd\ne\nf\ng\nh\ni\nsend it\nj";
        let f = find(page, "SEND").unwrap();
        assert_eq!(f.text, "b\nc\nThe [e4 Send] button\nd\ne\n…\nh\ni\nsend it\nj");
        assert_eq!((f.matches, f.shown), (2, 2));
        assert_eq!(f.given.iter().map(|g| g.0).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 8, 9, 10, 11]);
        // What overlaps or touches is one piece.
        assert_eq!(text("x\n1\n2\n3\n4\nx", "x"), "x\n1\n2\n3\n4\nx");
        assert_eq!(find(page, "sent"), None);
        assert_eq!(find("", "x"), None);
        assert_eq!(find("x", " "), None);
    }

    #[test]
    fn vietnamese_is_found_however_it_is_written() {
        let (one, apart) = ("Khách sạn Hà Nội", "Kha\u{301}ch sa\u{323}n Ha\u{300} No\u{302}\u{323}i");
        for page in [one, apart] {
            for want in ["hà nội", "HÀ NỘI", "ha\u{300} no\u{323}\u{302}i", "Hà\u{a0} Nội"] {
                assert_eq!(text(page, want), page, "{want}");
            }
            // Accents count, also as the last letter.
            for want in ["ha noi", "ha", "hà nộ\u{301}i", "khach"] {
                assert_eq!(find(page, want), None, "{want} in {page}");
            }
        }
    }

    #[test]
    fn a_mark_hides_nothing() {
        for (page, want) in [
            ("Read [e5 the docs] now", "read the docs now"),
            ("[e5 …] Card with [e6 more] in it", "card with more in it"),
            ("[e5 field Email: a@b.test (invalid)]", "email: a@b.test"),
            ("[e5 Region (collapsed)] of sale", "region of sale"),
            ("[e5 Region (collapsed)]", "collapsed"),
            ("[e5 Item [1] of 2] left", "item [1] of 2 left"),
            ("[e5 field notes]", "field notes"),
            ("press [e5 Save] here", "[e5 save]"),
            ("two\n\n  lines", "two lines"),
        ] {
            assert!(find(page, want).is_some_and(|f| f.matches == 1), "{want} in {page}");
        }
        // Its number is no text of the page, but printed.
        assert_eq!(find("[e5 Save] 5", "5").unwrap().matches, 2);
    }

    #[test]
    fn a_long_line_is_cut_around_the_match_but_no_mark_is() {
        let page = format!("{} [e7 {}] needle {}", "a ".repeat(3000), "n".repeat(200), "b ".repeat(3000));
        let f = find(&page, "needle").unwrap();
        assert!(f.text.starts_with("…[e7 nn") && f.text.ends_with('…') && f.text.len() < 600, "{}", f.text);
        assert_eq!(f.given, [(0, Some(f.text.clone()))]);
        // One around a match is cut as well.
        let page = format!("{}\nneedle", "c".repeat(9000));
        assert_eq!(text(&page, "needle"), format!("{}…\nneedle", "c".repeat(NEAR)));
        // Many in one line.
        let f = find(&format!("needle {}", "x".repeat(500)).repeat(40), "needle").unwrap();
        assert_eq!((f.matches, f.shown), (40, PLACES));
        // Letters of several bytes.
        assert!(find(&format!("{0} đích {0}", "ộ🙂".repeat(900)), "đích").unwrap().text.contains(" đích "));
    }

    /// A line of `n` marks that are not closed.
    fn open_marks(n: usize) -> String {
        (1..=n).map(|i| format!("[e{i} [x] ")).collect()
    }

    /// One letter with `n` pairs of accents, each pair in the wrong order.
    fn piled_accents(n: usize) -> String {
        format!("a{}", "\u{301}\u{323}".repeat(n))
    }

    #[test]
    fn open_marks_and_piled_accents_are_searched_like_any_text() {
        let page = open_marks(20_000);
        assert_eq!(find(&page, "needle"), None);
        // All on one line, which is cut to what is around the first of them.
        let f = find(&page, "x").unwrap();
        assert_eq!((f.matches, f.given.len()), (20_000, 1));
        assert!(f.text.starts_with("[e1 [x] [e2 [x] ") && f.text.ends_with('…'), "{}", f.text);
        assert!(f.text.chars().count() <= PLACES * (2 * NEAR + 1), "{}", f.text.chars().count());

        let page = piled_accents(60_000);
        assert_eq!(find(&page, "needle"), None);
        assert_eq!(find(&page, "x"), None);
        // The letter has its accents, in whatever order they are typed.
        assert_eq!(find(&page, "a"), None);
        let sorted = format!("a{}{}", "\u{323}".repeat(60_000), "\u{301}".repeat(60_000));
        assert_eq!(find(&page, &sorted).unwrap().matches, 1);
    }

    /// Once every mark was read to the end of its line, and every accent moved
    /// past all before it: four times the work for twice the page.
    #[test]
    fn twice_the_open_marks_or_accents_are_twice_the_work() {
        let work = |page: String| {
            WORK.set(0);
            find(&page, "needle");
            find(&page, "x");
            WORK.get()
        };
        for (page, n) in [(open_marks as fn(usize) -> String, 5_000), (piled_accents, 10_000)] {
            let (half, all) = (work(page(n / 2)), work(page(n)));
            assert!(all < 3 * half, "{half} for {}, {all} for {n}", n / 2);
        }
    }

    /// The same by the clock: the median time to search pages of three sizes,
    /// each twice the one before, and how it grows. Fails when four times the
    /// page takes eight times as long: a search that reads each part of it once
    /// takes about 4, one that reads all of it for each part 16. That goes by
    /// the fastest search of each size, which other programs disturb least. Run
    /// with `cargo test --release page_find_growth -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn page_find_growth() {
        use std::hint::black_box;
        for (name, page, n) in [("open marks", open_marks as fn(usize) -> String, 5_000), ("pairs of accents", piled_accents, 15_000)] {
            let pages = [n, 2 * n, 4 * n].map(|n| (n, page(n)));
            let mut times = [const { Vec::new() }; 3];
            // One size after the other, so that a busy moment slows them all.
            for run in 0..22 {
                for ((_, page), times) in pages.iter().zip(&mut times) {
                    let start = std::time::Instant::now();
                    black_box(find(black_box(page), "needle"));
                    black_box(find(black_box(page), "x"));
                    // The first is to warm up.
                    if run > 0 {
                        times.push(start.elapsed().as_secs_f64() * 1000.0);
                    }
                }
            }
            for t in &mut times {
                t.sort_by(f64::total_cmp);
            }
            let medians = times.each_ref().map(|t| t[t.len() / 2]);
            for (i, (n, page)) in pages.iter().enumerate() {
                let growth = if i > 0 { format!(", ×{:.2}", medians[i] / medians[i - 1]) } else { String::new() };
                println!("{n:>6} {name} ({} bytes): {:.2} ms{growth}, fastest {:.2} ms", page.len(), medians[i], times[i][0]);
            }
            let growth = times[2][0] / times[0][0];
            assert!(growth < 8.0, "×{growth:.2} for 4 times the {name}");
        }
    }

    #[test]
    fn what_is_given_is_bounded_and_says_what_is_left() {
        let page: String = (1..=5000).map(|i| format!("[e{i} Order {i}] paid\n")).collect();
        let f = find(&page, "paid").unwrap();
        assert_eq!(f.matches, 5000);
        assert!(f.shown > 100 && f.shown == f.text.lines().count(), "{}", f.shown);
        assert!(f.text.chars().count() <= MOST);
        // On a page of 3 parts it is found wherever it is.
        let page: String = (0..1450).map(|i| format!("{i:<99}\n")).collect();
        let f = find(&page, "1449").unwrap();
        assert_eq!((f.matches, f.text.lines().count()), (1, 3));
    }
}
