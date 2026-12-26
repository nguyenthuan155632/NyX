//! Where lines that are not at their place any more may have gone. This only
//! ever finds something to ask the person about: the same text, once in the
//! same file. Text that is there twice is nowhere, as nothing tells which one
//! was meant, and so are lines with nothing on them.

use crate::anchor::Anchor;

/// The first line and the last of the one run of `count` lines in `content`
/// that says what `anchor` does; `None` when there is none, or a second one.
pub(crate) fn only(anchor: &Anchor, count: u32, content: &str) -> Option<(u32, u32)> {
    // What is kept of the text rules out nearly every place before the digest
    // of all of it has to be made.
    let kept: Vec<&str> = anchor.text.split('\n').collect();
    let count = count as usize;
    if count == 0 || kept.len() > count || kept.iter().all(|l| l.trim().is_empty()) {
        return None;
    }
    let lines: Vec<&str> = content.strip_suffix('\n').unwrap_or(content).split('\n').collect();
    let says = |at: &usize| {
        let run = &lines[*at..*at + count];
        kept.iter().zip(run).all(|(kept, line)| crate::anchor::kept_as(line, kept)) && anchor.matches(run)
    };
    let mut found = (0..(lines.len() + 1).saturating_sub(count)).filter(says);
    let (first, second) = (found.next()?, found.next());
    let start = u32::try_from(first + 1).ok()?;
    second.is_none().then_some((start, start + count as u32 - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(lines: &[&str]) -> Anchor {
        Anchor::new((None, None), lines)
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
}
