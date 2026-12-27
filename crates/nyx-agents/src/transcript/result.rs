//! What can be read off the output of a command honestly: the count of a test
//! run, from the summaries of a few runners that are known, and what is shown
//! of an output.

use super::limits;
use crate::text::{CUT, capped, head, tail};

/// How much of the end of an output is looked at for a summary.
const LOOKED_AT: usize = 16 * 1024;

/// `25 passed` or `1 failed`, when `output` ends with the summary of cargo,
/// pytest, Jest, Vitest or Mocha. Nothing for anything else: a number that only
/// looks like a count is not told.
pub(crate) fn tests(output: &str) -> Option<String> {
    let (mut passed, mut failed, mut seen) = (0u64, 0u64, false);
    for line in tail(output, LOOKED_AT).lines().map(str::trim) {
        let counts = if line.starts_with("test result:") {
            // cargo: `test result: ok. 25 passed; 0 failed; …`, once per binary.
            Some((before(line, "passed"), before(line, "failed")))
        } else if line.starts_with('=') && line.ends_with('=') && line.contains(" in ") {
            // pytest: `==== 1 failed, 25 passed in 0.52s ====`.
            Some((before(line, "passed"), before(line, "failed").or(before(line, "error")).or(before(line, "errors"))))
        } else if line.starts_with("Tests:") || line.starts_with("Tests ") {
            // Jest: `Tests: 1 failed, 25 passed, 26 total`; Vitest: `Tests  25 passed (25)`.
            Some((before(line, "passed"), before(line, "failed")))
        } else if line.ends_with(" passing") || line.contains(" passing (") {
            // Mocha: `25 passing (1s)`, and `1 failing` on a line of its own.
            Some((before(line, "passing"), None))
        } else if line.ends_with(" failing") {
            Some((None, before(line, "failing")))
        } else {
            None
        };
        if let Some((p, f)) = counts.filter(|(p, f)| p.is_some() || f.is_some()) {
            seen = true;
            passed += p.unwrap_or(0);
            failed += f.unwrap_or(0);
        }
    }
    match (seen, failed, passed) {
        (false, ..) => None,
        (true, 0, passed) => Some(format!("{passed} passed")),
        (true, failed, _) => Some(format!("{failed} failed")),
    }
}

/// The number right before `word` in `line`.
fn before(line: &str, word: &str) -> Option<u64> {
    let mut words = line.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).peekable();
    while let Some(now) = words.next() {
        if words.peek() == Some(&word) {
            return now.parse().ok();
        }
    }
    None
}

/// How a command ended: the count of its tests, else its exit status.
pub(crate) fn of_command(output: &str, exit: Option<i64>) -> Option<String> {
    tests(output).or(exit.map(|code| format!("exit {code}")))
}

/// The last lines of `output`, for a look at how it ended.
pub(crate) fn excerpt(output: &str) -> Option<String> {
    let end = tail(output.trim_end(), limits::EXCERPT);
    let lines: Vec<&str> = end.lines().collect();
    let last = lines[lines.len().saturating_sub(limits::EXCERPT_LINES)..].join("\n");
    Some(last).filter(|text| !text.trim().is_empty())
}

/// `output` as it is kept: whole, or its start and its end.
pub(crate) fn output(output: &str) -> String {
    if output.len() <= limits::OUTPUT {
        return output.to_string();
    }
    let start = limits::OUTPUT / 4;
    format!("{}\n{CUT}\n{}", head(output, start), tail(output, limits::OUTPUT - start))
}

/// The lines of a diff as they are kept: at most [`limits::DIFF_LINES`], each
/// of at most [`limits::DIFF_LINE`] bytes.
pub(crate) fn diff<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for line in lines {
        if kept.len() == limits::DIFF_LINES {
            kept.push(CUT.to_string());
            break;
        }
        kept.push(capped(line, limits::DIFF_LINE));
    }
    kept
}

/// Lines added and removed in a diff, whose lines start with `+` and `-`. With
/// `headers`, it names its files in lines that start with `+++` and `---`, which
/// are not counted.
pub(crate) fn counted<'a>(lines: impl Iterator<Item = &'a str>, headers: bool) -> (u32, u32) {
    let (mut added, mut removed) = (0, 0);
    for line in lines {
        match line.as_bytes().first() {
            Some(b'+') if !(headers && line.starts_with("+++")) => added += 1,
            Some(b'-') if !(headers && line.starts_with("---")) => removed += 1,
            _ => {}
        }
    }
    (added, removed)
}

#[cfg(test)]
mod tests;
