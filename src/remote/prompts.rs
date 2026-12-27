//! What NyX says to an agent for a button on the phone: to write a commit
//! message, to mend a commit that was refused, to review. Plain text, as the
//! person would type it. What others wrote (a hook, a reviewer) is quoted or
//! fenced, so that the agent can tell it from what it is asked.

use nyx_remote::GitRefusal;
use nyx_review::{Comparison, Item, Review};

/// Most of what a hook printed that goes along: its end, where the errors are.
const MAX_WORDS: usize = 16 * 1024;
/// Most findings of an earlier review that are named.
const MAX_NAMED: usize = 40;

/// How a request for a message begins, by which it is found in the conversation.
pub const MESSAGE: &str = "Write the commit message for what is staged in ";

pub fn message(root: &str) -> String {
    format!(
        "{MESSAGE}{root}. Read it with `git diff --cached`, and `git log -n 15` for the style of \
         the messages here: follow that.\n\n\
         Do not commit, and do not change or stage anything. Answer with the message alone, in one fenced code block: \
         NyX puts what is in it in the commit field. What you think of the change goes below the block, and a line such as \
         `Co-Authored-By` goes nowhere unless the other messages have it."
    )
}

/// The message in what the agent answered: what is in its last fenced block, or
/// all of it.
pub fn message_in(answer: &str) -> Option<String> {
    let mut last: Option<String> = None;
    let mut open: Option<(usize, Vec<&str>)> = None;
    for line in answer.lines() {
        let ticks = line.trim_start().bytes().take_while(|&b| b == b'`').count();
        open = match open {
            None if ticks >= 3 => Some((ticks, Vec::new())),
            None => None,
            Some((with, block)) if ticks >= with && line.trim().bytes().all(|b| b == b'`') => {
                last = Some(block.join("\n"));
                None
            }
            Some((with, mut block)) => {
                block.push(line);
                Some((with, block))
            }
        };
    }
    let message = last.unwrap_or_else(|| answer.into());
    let message = message.trim();
    (!message.is_empty()).then(|| message.into())
}

pub fn mend(root: &str, refusal: &GitRefusal) -> String {
    let words = end_of(refusal.words.trim(), MAX_WORDS);
    let fence = fence(words);
    let said = if words.is_empty() { String::new() } else { format!("\n\nThis is what was printed:\n\n{fence}\n{words}\n{fence}") };
    format!("A commit in {root} did not work: {}{said}\n\nFix what it reports, and nothing else. \
         Stage the fix with `git add`, as only what is staged is committed. Do not commit: say when it is done, and I commit it again.", line(&refusal.what))
}

/// A review: of what the person's note names (a pull request, a branch, a
/// commit), and of what changed where the agent is when it names nothing.
pub fn review(note: Option<&str>) -> String {
    const CURRENT: &str = "the current changes in this repository: what is not committed, untracked files too, or when there is \
                           nothing, what this branch changed since it left the main branch.";
    let what = match note.map(str::trim).filter(|note| !note.is_empty()) {
        Some(note) => format!(
            "Review what is asked for here:\n\n{note}\n\n\
             When that names what to review (a pull request, a branch, a commit), review that, and not the working tree. \
             When it is of another repository than this one, run `nyx review` in the folder of that repository on this Mac, \
             and when it is not on this Mac, write what you find in your answer. \
             When it names nothing, review {CURRENT}"
        ),
        None => format!("Review {CURRENT}"),
    };
    format!(
        "{what}\n\n{}",
        publishing(
            "--title TITLE --agent YOUR-NAME",
            "`--pr NUMBER`, `--base REF` or `--commit SHA` say what is compared, and nothing at all is the working tree."
        )
    )
}

/// The finding `item` of `review` is of lines that changed since. `own`: the
/// agent it goes to started that review.
pub fn again(review: &Review, item: &Item, own: bool) -> String {
    let title = line(&item.finding.title);
    let place = item.finding.primary().and_then(|at| item.location(at)).map(|at| format!(", in {}", line(at.path()))).unwrap_or_default();
    let what = format!("Look again at the finding “{title}”{place}, of the review “{}”: the lines it is about changed since.", line(&review.title));
    let change = "Do not change the code.";
    if own {
        let name = shell(&review.reference(item));
        let id = &review.id;
        return format!(
            "{what} {change}\n\n\
             - When it is gone: `nyx review status {id} {name} resolved --note \"WHY\"`, then `nyx review verify {id} {name} --result passed --note \"HOW YOU CHECKED\"`.\n\
             - When it still happens: send it again with the lines it is at now, the same `id` and a higher `sequence`, with \
             `nyx review add {id} --json -`. `nyx review list {id}` has it as it is. When the review takes no more, say in your answer where it is now."
        );
    }
    format!("{what} {change} Say in your answer whether it still happens, and how you checked.\n\nWhen it does, publish it as it is now. {}", publishing(&start(review), "It compares the same as that review."))
}

/// `review` stopped before it was finished.
pub fn go_on(review: &Review, own: bool) -> String {
    let title = line(&review.title);
    let what = format!("The review “{title}” ({}) stopped before it was finished. Go on with it: look at what was not looked at yet.", line(&review.comparison.label(&review.snapshot)));
    if own {
        let id = &review.id;
        return format!(
            "{what}\n\n`nyx review list {id}` prints what is published. Publish each further finding as you have it with \
             `nyx review add {id} --json -`, and end with `nyx review finish {id}`. Do not change the code."
        );
    }
    let mut known: Vec<String> = review.items.iter().take(MAX_NAMED).map(|item| format!("- “{}”", line(&item.finding.title))).collect();
    if review.items.len() > MAX_NAMED {
        known.push(format!("- and {} more", review.items.len() - MAX_NAMED));
    }
    let known = if known.is_empty() { String::new() } else { format!("\n\nThese were found, so leave them out:\n{}", known.join("\n")) };
    format!("{what}{known}\n\n{}", publishing(&start(review), "It is a new review of the same: the terminal of the other one is closed."))
}

/// How findings get into the Git panel: the short of `skills/nyx-review`.
fn publishing(start: &str, about: &str) -> String {
    format!(
        "Show what you find in NyX's Git panel with `nyx review` (use the skill nyx-review if you have it; `nyx review help` has the fields):\n\
         1. `nyx review start {start}` prints the id of the review. {about}\n\
         2. `nyx review add ID --json -` for each finding, as soon as you have it.\n\
         3. `nyx review finish ID` when nothing more comes.\n\n\
         Do not change the code. End with what matters most, in a sentence or two."
    )
}

/// The words for `nyx review start` that compare what `review` did.
fn start(review: &Review) -> String {
    let what = match &review.comparison {
        Comparison::Working => String::new(),
        Comparison::Staged => "--staged ".into(),
        Comparison::Branch { base } => format!("--base {} ", shell(base)),
        Comparison::Commit { commit } => format!("--commit {} ", shell(commit)),
        Comparison::PullRequest { number } => format!("--pr {number} "),
    };
    format!("{what}--title {} --agent YOUR-NAME", shell(&line(&review.title)))
}

/// `text` as one line: a title is no place for more.
fn line(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

fn shell(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "._:/-".contains(c);
    if !word.is_empty() && !word.starts_with('-') && word.chars().all(plain) { word.into() } else { format!("'{}'", word.replace('\'', r"'\''")) }
}

/// Longer than any row of backticks in `text`.
fn fence(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat((longest + 1).max(3))
}

/// The last whole lines of `text`, in at most `max` bytes.
fn end_of(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let from = text.ceil_char_boundary(text.len() - max);
    let end = &text[from..];
    end.split_once('\n').map_or(end, |(_, whole)| whole)
}

#[cfg(test)]
mod tests;
