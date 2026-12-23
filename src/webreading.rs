//! A page's text in the parts an agent reads it in. A part is what goes in
//! one reply; the next one is given only when it is still what follows the
//! parts before it.

/// Most characters of a part.
const MOST_CHARS: usize = 60_000;
/// Most bytes of one, below what a reply holds (see `browsing::REPLY`).
const MOST_BYTES: usize = 180_000;
/// Most references in one.
const MOST_MARKS: usize = 400;
/// The longest a mark gets, in bytes: `[e14 field its name: what it holds]`,
/// with what `assets/page.js` leaves of the two.
pub const LONGEST_MARK: usize = 1_600;
/// Bytes a page's main content has at the least, if it is not a tenth of it.
const LEAST: usize = 200;

use std::ops::Range;

/// What became of the page since it was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Since {
    /// The text before the part is the same.
    Same,
    /// It is another, but all that was left to read is the same.
    Before,
    /// The part asked for is not what follows any more.
    Changed,
}

/// The text of a page as it was read from the start.
#[derive(Debug)]
pub struct Reading {
    text: String,
    /// Where each part starts, in bytes; the first at 0.
    starts: Vec<usize>,
    /// Only the main content of the page.
    pub main: bool,
}

impl Reading {
    pub fn new(text: String, main: bool) -> Reading {
        let mut reading = Reading { text, starts: vec![0], main };
        reading.divide();
        reading
    }

    /// Where part `n` is in a text of `length` bytes that ends as this one
    /// does from there on.
    pub fn range(&self, n: usize, length: usize) -> Range<usize> {
        let ends = |i: usize| self.starts.get(i).copied().unwrap_or(self.text.len());
        let from = |at: usize| (length + at).saturating_sub(self.text.len());
        from(ends(n - 1))..from(ends(n))
    }

    /// How many parts there are, one at the least.
    pub fn parts(&self) -> usize {
        self.starts.len()
    }

    pub fn length(&self) -> usize {
        self.text.len()
    }

    /// Part `n`, from 1 on; empty when there is none.
    pub fn part(&self, n: usize) -> &str {
        let Some(&from) = n.checked_sub(1).and_then(|i| self.starts.get(i)) else { return "" };
        let to = self.starts.get(n).copied().unwrap_or(self.text.len());
        self.text[from..to].trim_start_matches('\n').trim_end()
    }

    /// The references in part `n`.
    pub fn marks(&self, n: usize) -> usize {
        let part = self.part(n);
        part.match_indices("[e").filter(|(at, _)| is_mark(&part[*at..])).count()
    }

    /// The page's text is `now`: whether part `n` can still be given. When
    /// only what comes later is new, that is divided again.
    pub fn goes_on(&mut self, n: usize, now: String) -> Since {
        let Some(&from) = n.checked_sub(1).and_then(|i| self.starts.get(i)) else { return Since::Changed };
        if now == self.text {
            return Since::Same;
        }
        if now.len() > from && now.as_bytes().starts_with(&self.text.as_bytes()[..from]) {
            self.text = now;
            self.starts.truncate(n);
            self.divide();
            return Since::Same;
        }
        if now.ends_with(&self.text[from..]) { Since::Before } else { Since::Changed }
    }

    /// Divides what follows the start of the last part.
    fn divide(&mut self) {
        loop {
            let from = self.starts.last().copied().unwrap_or_default();
            let to = from + end_of_part(&self.text[from..]);
            if to >= self.text.len() {
                return;
            }
            self.starts.push(to);
        }
    }
}

/// The lines of `text` that are not empty, each with where it starts.
pub fn lines(text: &str) -> Vec<(usize, &str)> {
    let mut at = 0;
    let all = text.split_inclusive('\n').map(|line| {
        at += line.len();
        (at - line.len(), line.trim_end())
    });
    all.filter(|(_, line)| !line.is_empty()).collect()
}

/// Pieces of a page's text that are read as one: where each is in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pieces(Vec<Range<usize>>);

/// What stands between two of them.
const BETWEEN: &str = "\n\n";

impl Pieces {
    /// All of `text`.
    pub fn whole(text: &str) -> Pieces {
        Pieces(std::iter::once(0..text.len()).collect())
    }

    /// Those from and to `ends`, in UTF-16 units and in order. `None` when they
    /// are not in `text` or hold next to nothing of it, as the main part of a
    /// page does that is not there yet, or that is named wrongly.
    pub fn new(text: &str, ends: &[(usize, usize)]) -> Option<Pieces> {
        let mut chars = text.char_indices().map(|(at, c)| (at, c.len_utf16()));
        let mut units = 0;
        let mut byte = |unit: usize| {
            while units < unit {
                units += chars.next()?.1;
            }
            Some(chars.clone().next().map_or(text.len(), |c| c.0))
        };
        let mut pieces = Vec::new();
        for &(from, to) in ends {
            let (from, to) = (byte(from)?, byte(to)?);
            let piece = text.get(from..to)?;
            let start = from + piece.len() - piece.trim_start_matches('\n').len();
            let end = from + piece.trim_end().len();
            if start < end {
                pieces.push(start..end);
            }
        }
        let held: usize = pieces.iter().map(|p| p.len()).sum();
        (held > 0 && (held >= LEAST || held >= text.len() / 10)).then_some(Pieces(pieces))
    }

    pub fn of(&self, text: &str) -> String {
        self.0.iter().map(|p| &text[p.clone()]).collect::<Vec<_>>().join(BETWEEN)
    }

    /// Where what is at `part` of `of` is in the text itself.
    pub fn within(&self, part: Range<usize>) -> Vec<Range<usize>> {
        let mut at = 0;
        let mut out = Vec::new();
        for piece in &self.0 {
            let (from, to) = (part.start.max(at), part.end.min(at + piece.len()));
            if from < to {
                out.push(piece.start + from - at..piece.start + to - at);
            }
            at += piece.len() + BETWEEN.len();
        }
        out
    }
}

/// Whether `text` starts with the mark of an element. The page's own text
/// never does (see `assets/page.js`).
pub fn is_mark(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("[e") else { return false };
    let after = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    after.len() < rest.len() && after.starts_with([' ', ':', ']'])
}

/// Where the part that starts `text` ends: after a line if there is one near
/// the most it may hold, else after a word, and never within a mark.
fn end_of_part(text: &str) -> usize {
    let (mut end, mut marks, mut last) = (text.len(), 0, None);
    for (chars, (at, c)) in text.char_indices().enumerate() {
        let mark = c == '[' && is_mark(&text[at..]);
        if chars == MOST_CHARS || at + c.len_utf8() > MOST_BYTES || (mark && marks == MOST_MARKS) {
            end = at;
            break;
        }
        if mark {
            marks += 1;
            last = Some(at);
        }
    }
    if end == text.len() {
        return end;
    }
    let near = end - end / 4;
    let after = |c: char| text[..end].rfind(c).map(|at| at + 1).filter(|&at| at >= near);
    if let Some(line) = after('\n') {
        return line;
    }
    let at = after(' ').unwrap_or(end);
    match last {
        // It may reach past there; its end is not looked for.
        Some(mark) if mark > 0 && at > mark && at - mark < LONGEST_MARK => mark,
        _ => at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `n` lines of 100 characters, each with its number.
    fn lines(n: usize) -> String {
        (0..n).map(|i| format!("{i:<99}\n")).collect()
    }

    /// All parts, put together again.
    fn whole(r: &Reading) -> String {
        let ends = r.starts.iter().skip(1).copied().chain([r.text.len()]);
        r.starts.iter().zip(ends).map(|(&from, to)| &r.text[from..to]).collect()
    }

    #[test]
    fn a_short_page_is_one_part() {
        for text in ["", "a", "Modes\n[e2 Link 2]"] {
            let r = Reading::new(text.into(), false);
            assert_eq!((r.parts(), r.part(1), r.part(2), r.part(0)), (1, text, "", ""));
        }
        assert_eq!(Reading::new("é".repeat(MOST_CHARS), false).parts(), 1);
    }

    #[test]
    fn a_long_page_is_cut_after_a_line_and_nothing_is_lost() {
        let r = Reading::new(lines(1450), false);
        assert_eq!(r.parts(), 3);
        assert_eq!(whole(&r), lines(1450));
        assert!(r.part(1).ends_with("599") && r.part(2).starts_with("600 ") && r.part(3).ends_with("1449"));
    }

    #[test]
    fn a_part_fits_in_a_reply_whatever_its_letters() {
        for letter in ["x", "漢", "🙂"] {
            let r = Reading::new(letter.repeat(150_000), false);
            assert!(r.starts.windows(2).all(|w| w[1] - w[0] <= MOST_BYTES), "{letter}");
            assert_eq!(whole(&r).chars().count(), 150_000);
        }
    }

    #[test]
    fn a_part_holds_no_more_references_than_one_may() {
        let text: String = (1..=900).map(|i| format!("[e{i} Link {i}] ")).collect();
        let r = Reading::new(text.clone(), false);
        assert_eq!((1..=r.parts()).map(|n| r.marks(n)).sum::<usize>(), 900);
        assert!((1..=r.parts()).all(|n| r.marks(n) <= MOST_MARKS && r.part(n).starts_with("[e") && r.part(n).ends_with(']')));
        assert_eq!(whole(&r), text);
    }

    #[test]
    fn a_reference_is_never_cut_in_two() {
        // One line, with marks full of spaces at every place the cut may fall.
        for before in 0..60 {
            let text = format!("{}{}", "x".repeat(MOST_CHARS - 30 - before), "[e7 field a name of words: and what it holds] ".repeat(9));
            let r = Reading::new(text, false);
            assert_eq!(r.parts(), 2, "{before}");
            for n in 1..=2 {
                assert_eq!(r.part(n).matches('[').count(), r.part(n).matches(']').count(), "{before}: {}", r.part(2));
            }
        }
    }

    #[test]
    fn only_a_mark_is_one() {
        for (text, is) in [("[e1]", true), ("[e14 Sign in]", true), ("[e5: x]", true), ("[e]", false), ("[ e1]", false), ("[e1x]", false), ("[east]", false)] {
            assert_eq!(is_mark(text), is, "{text}");
        }
    }

    #[test]
    fn the_same_page_goes_on() {
        let mut r = Reading::new(lines(1450), false);
        assert_eq!(r.goes_on(2, lines(1450)), Since::Same);
        assert_eq!(r.goes_on(3, lines(1450)), Since::Same);
        assert_eq!(r.goes_on(4, lines(1450)), Since::Changed);
        assert_eq!(r.goes_on(0, lines(1450)), Since::Changed);
    }

    #[test]
    fn a_page_that_grew_at_its_end_goes_on_with_what_is_there_now() {
        let mut r = Reading::new(lines(700), false);
        assert_eq!(r.parts(), 2);
        assert_eq!(r.goes_on(2, lines(1450)), Since::Same);
        assert_eq!((r.parts(), whole(&r)), (3, lines(1450)));
        assert!(r.part(2).starts_with("600 "));
        // It got shorter than what was read.
        assert_eq!(r.goes_on(2, lines(600)), Since::Changed);
        assert_eq!(r.goes_on(2, lines(3)), Since::Changed);
    }

    #[test]
    fn a_change_before_the_part_does_not_hide_what_is_left() {
        let mut r = Reading::new(lines(1450), false);
        let ticks = lines(1450).replacen("5  ", "five", 1);
        assert_eq!(r.goes_on(2, ticks), Since::Before);
        assert!(r.part(2).starts_with("600 "));
    }

    #[test]
    fn a_page_that_changed_on_both_sides_is_never_mixed() {
        let mut r = Reading::new(lines(1450), false);
        let other = lines(1450).replacen("5  ", "five", 1).replacen("1449", "last", 1);
        assert_eq!(r.goes_on(2, other), Since::Changed);
        assert_eq!(r.goes_on(2, String::new()), Since::Changed);
        assert_eq!(whole(&r), lines(1450));
        // The cut falls within a character of the other text.
        let mut r = Reading::new("x".repeat(70_000), false);
        assert_eq!(r.goes_on(2, format!("{}🙂", "x".repeat(59_999))), Since::Changed);
    }

    #[test]
    fn pieces_are_read_as_one_and_known_in_the_whole() {
        let text = "Menu 🙂\n\nMain đ\nmore\n\nFooter\n\nDialog";
        let at = |s: &str| text[..text.find(s).unwrap()].encode_utf16().count();
        // With the breaks before them, as the page tells it.
        let ends = [(at("Main") - 2, at("Footer")), (at("Dialog") - 2, at("Dialog") + 6)];
        let p = Pieces::new(text, &ends).unwrap();
        let main = p.of(text);
        assert_eq!(main, "Main đ\nmore\n\nDialog");
        let back = |part: &str| {
            let from = main.find(part).unwrap();
            p.within(from..from + part.len()).into_iter().map(|r| &text[r]).collect::<Vec<_>>()
        };
        assert_eq!(back("Main đ"), ["Main đ"]);
        assert_eq!(back("more\n\nDia"), ["more", "Dia"]);
        assert_eq!(Pieces::whole(text).of(text), text);
        assert_eq!(Pieces::new(text, &[]), None);
        assert_eq!(Pieces::new(text, &[(5, 9_999)]), None);
        assert_eq!(Pieces::new(&"x".repeat(5000), &[(0, 100)]), None, "nearly nothing of it");
    }

    #[test]
    fn a_part_is_known_in_the_text_it_comes_from() {
        let mut r = Reading::new(lines(1450), false);
        assert_eq!(r.range(2, r.text.len()), 60_000..120_000);
        let longer = format!("new\n{}", lines(1450));
        assert_eq!(r.goes_on(2, longer.clone()), Since::Before);
        assert_eq!(&longer[r.range(2, longer.len())], &r.text[60_000..120_000]);
    }
}
