//! Where lines that are not at their place any more may have gone. This only
//! ever finds something to ask the person about: the same text, once in the
//! same file. Text that is there twice is nowhere, as nothing tells which one
//! was meant, and so are lines with nothing on them.

use crate::anchor::Anchor;
use crate::lines::Lines;

/// Most places that are looked at to the last line, and most lines of places
/// that begin like the text and do not go on like it. Text that needs more
/// repeats so much that no place of it would be the only one, and whoever
/// shows a diff waits for the answer.
const PLACES: usize = 16;
const LOOKS: usize = 1 << 20;

/// The first line and the last of the one run of `count` lines in `lines`
/// that says what `anchor` does; `None` when there is none, or a second one,
/// or too many that could be one.
pub(crate) fn only(anchor: &Anchor, count: u32, lines: &Lines) -> Option<(u32, u32)> {
    // What is kept of the text rules out nearly every place before the digest
    // of all of it has to be made.
    let kept = anchor.kept();
    let count = count as usize;
    if count == 0 || kept.len() > count || kept.iter().all(|l| l.trim().is_empty()) {
        return None;
    }
    let (mut places, mut looks, mut found) = (0, 0, None);
    for at in 0..(lines.count() + 1).saturating_sub(count) {
        let same = kept.iter().enumerate().take_while(|(i, kept)| lines.get(at + i).is_some_and(|line| anchor.keeps(kept, line))).count();
        looks += same;
        if same == kept.len() {
            places += 1;
            if places > PLACES {
                return None;
            }
            if anchor.matches(&lines.run(at, count)?) && found.replace(at).is_some() {
                return None;
            }
        }
        if looks > LOOKS {
            return None;
        }
    }
    let start = u32::try_from(found? + 1).ok()?;
    Some((start, start + count as u32 - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(lines: &[&str]) -> Anchor {
        Anchor::new((None, None), lines)
    }

    fn only(anchor: &Anchor, count: u32, content: &str) -> Option<(u32, u32)> {
        super::only(anchor, count, &Lines::new(content.into()))
    }

    #[test]
    fn text_that_is_there_once_is_found_and_text_that_is_there_twice_is_not() {
        let a = anchor(&["  pay();", "  wait();"]);
        assert_eq!(only(&a, 2, "new();\nnew();\n  pay();\n  wait();\n"), Some((3, 4)));
        assert_eq!(only(&a, 2, "  pay();\r\n  wait();\r\n"), Some((1, 2)), "however its lines end");
        assert_eq!(only(&a, 2, "  pay();\n  wait();\nx\n  pay();\n  wait();\n"), None);
        assert_eq!(only(&a, 2, "  pay();\n  pay();\n"), None);
        assert_eq!((only(&a, 2, "  pay();"), only(&a, 2, "")), (None, None));
        // Lines that overlap themselves are two places too.
        assert_eq!(only(&anchor(&["x", "x"]), 2, "x\nx\nx\n"), None);
        assert_eq!(only(&anchor(&["", " "]), 2, "a\n\n \nb\n"), None, "nothing is on them");
    }

    #[test]
    fn all_of_a_long_range_counts() {
        let lines: Vec<String> = (0..400).map(|i| format!("let a{i} = {i};")).collect();
        let mut lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let a = anchor(&lines);
        assert!(a.text.lines().count() < 400);
        assert_eq!(only(&a, 400, &format!("first\n{}\n", lines.join("\n"))), Some((2, 401)));
        lines[399] = "changed";
        assert_eq!(only(&a, 400, &lines.join("\n")), None);
    }

    /// A range of which only the beginning is kept, in a file where nearly
    /// every line begins so: it is given up, and always at the same place.
    #[test]
    fn text_that_repeats_too_often_is_nowhere() {
        // More lines than an anchor keeps, all the same, but for the last.
        let mut range = vec!["same();"; 1000];
        range.push("last();");
        let (a, count) = (anchor(&range), range.len() as u32);
        assert!(a.kept().len() < 1000);
        let after = |n: usize| format!("{}{}\n", "same();\n".repeat(n), range.join("\n"));
        let before = PLACES as u32 - 1;
        assert_eq!(only(&a, count, &after(before as usize)), Some((before + 1, before + count)));
        assert_eq!(only(&a, count, &after(PLACES)), None);
        assert_eq!(only(&a, count, &after(200_000)), None);
        // The same when it is the kept lines that nearly match each time.
        let mut near = vec!["same();"; 150];
        near.push("last();");
        let a = anchor(&near);
        assert_eq!(a.kept().len(), 151);
        assert_eq!(only(&a, 151, &format!("{}last();\n", "same();\n".repeat(LOOKS))), None);
    }
}
