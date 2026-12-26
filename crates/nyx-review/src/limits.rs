//! How much of everything is taken, and what a text or a path may hold. What
//! comes over the socket is never trusted, so the command checks here before
//! it sends and NyX checks here again when it gets it.

use std::path::{Component, Path};

/// Most bytes of one finding as an agent writes it, on standard input or in a
/// file. With the text of its locations it has to fit a request
/// ([`MAX_MESSAGE`]).
pub const MAX_DOCUMENT: usize = 32 * 1024;
/// Most bytes of one message to NyX, header included: the longest request its
/// socket takes.
pub const MAX_MESSAGE: usize = 64 * 1024;
/// Most bytes of a whole review in a file (`nyx review import`).
pub const MAX_REVIEW: usize = 16 * 1024 * 1024;
/// Most bytes of the findings of one review, with the text of their locations:
/// what NyX keeps of it. As a file it is longer, and still within the above.
pub const MAX_HELD: usize = 8 * 1024 * 1024;

/// Most findings of one review.
pub const MAX_FINDINGS: usize = 500;
/// Most attempts of browser tests that one review keeps.
pub const MAX_ATTEMPTS: usize = 1000;
/// Most bytes of the results of a run in a file (`nyx review import --from
/// swarm`).
pub const MAX_RESULTS: usize = 8 * 1024 * 1024;
/// Most reviews kept; the oldest finished one goes for a new one.
pub const MAX_REVIEWS: usize = 20;

/// Longest id of a finding.
pub const MAX_ID: usize = 80;
/// Longest title of a finding or of a review.
pub const MAX_TITLE: usize = 200;
/// Longest name of an agent.
pub const MAX_AGENT: usize = 60;
/// Most contributors of one review, beside who started it.
pub const MAX_CONTRIBUTORS: usize = 16;
/// Longest text on what a contributor looks for.
pub const MAX_ROLE: usize = 200;
/// Longest note with a status or a check.
pub const MAX_NOTE: usize = 500;
/// Longest impact, expected and actual outcome, and suggestion.
pub const MAX_TEXT: usize = 4 * 1024;
/// Longest evidence.
pub const MAX_EVIDENCE: usize = 16 * 1024;
/// Most steps to reproduce, and the longest one.
pub const MAX_STEPS: usize = 20;
pub const MAX_STEP: usize = 500;
/// Most locations of a finding.
pub const MAX_LOCATIONS: usize = 10;
/// Longest path.
pub const MAX_PATH: usize = 1024;
/// Most lines of a location.
pub const MAX_RANGE: u32 = 2000;
/// Longest text kept of a location's lines, as JSON writes it. The rest is
/// only known by the digest of all of it.
pub const MAX_ANCHOR: usize = 2 * 1024;
/// Most bytes of a request to repair findings.
pub const MAX_REQUEST: usize = 32 * 1024;
/// Most bytes read of a file that a location is in.
pub const MAX_FILE: usize = 8 * 1024 * 1024;

/// `text`, or as much of its beginning as `max` bytes take.
pub fn cut(text: &str, max: usize) -> &str {
    &text[..text.floor_char_boundary(max)]
}

/// `text` as the field `name`: at most `max` bytes, and, when `needed`, not
/// blank. Lines and tabs are fine; other control characters are not, as they
/// would drive the terminal that a finding is printed in.
pub(crate) fn text(name: &str, text: &str, max: usize, needed: bool) -> Result<(), String> {
    if needed && text.trim().is_empty() {
        return Err(format!("{name} is empty"));
    }
    if text.len() > max {
        return Err(format!("{name} has {} bytes; at most {max} are taken", text.len()));
    }
    if text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(format!("{name} has a control character; only new lines and tabs are taken"));
    }
    Ok(())
}

/// `text` as the field `name`, on one line.
pub(crate) fn line(name: &str, value: &str, max: usize) -> Result<(), String> {
    text(name, value, max, true)?;
    if value.contains(['\n', '\t']) {
        return Err(format!("{name} has to be one line"));
    }
    Ok(())
}

/// The id of a finding: letters, digits and `. _ : -`, but no dash first: a
/// command would take that for an option.
pub(crate) fn id(id: &str) -> Result<(), String> {
    if id.starts_with('-') {
        return Err(format!("id {id:?} starts with a dash, as an option does"));
    }
    if id.is_empty() || id.len() > MAX_ID || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b)) {
        return Err(format!("id has to be 1 to {MAX_ID} letters, digits, dots, colons, dashes or underscores"));
    }
    Ok(())
}

/// A path from the top folder of the repository, as git writes it.
pub(crate) fn path(name: &str, path: &str) -> Result<(), String> {
    line(name, path, MAX_PATH)?;
    if Path::new(path).is_absolute() {
        return Err(format!("{name} {path:?} is absolute; it has to start at the top folder of the repository"));
    }
    if !Path::new(path).components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(format!("{name} {path:?} may not have a \".\" or \"..\" in it"));
    }
    // `a//b`, `a/./b` and `a/` name a file that git calls something else.
    if path.split('/').any(|part| part.is_empty() || part == ".") {
        return Err(format!("{name} {path:?} is not written as git writes it"));
    }
    Ok(())
}
