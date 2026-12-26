//! The text that asks an agent to repair findings: what is wrong, the code it
//! is about as it was reviewed, and how to tell that it is right again. It is
//! Markdown that also reads as plain text, for a clipboard or a terminal.
//!
//! What reviewers wrote is quoted, and code is fenced so that nothing in it
//! ends the fence: whoever reads the request can tell what NyX asks from what
//! it passes on. All of it has a bound ([`MAX_REQUEST`]), and whatever is cut
//! or left out for it is said, with the command that has all of it.

use std::fmt::Write;

use crate::alike::Groups;
use crate::anchor::Resolution;
use crate::item::Item;
use crate::limits::MAX_REQUEST;
use crate::review::Review;
use crate::reviewer::By;

/// A finding to repair.
#[derive(Clone, Copy, Debug)]
pub struct Pick<'a> {
    pub review: &'a Review,
    /// An index in its items.
    pub item: usize,
    /// Where its locations are now, as far as that is known.
    pub places: Option<&'a [Resolution]>,
}

/// A request to repair findings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repair {
    pub text: String,
    /// How many findings it asks for.
    pub asked: usize,
    /// How many there was no room for; the text says which.
    pub left: usize,
}

/// Most bytes of a finding's evidence, of each of its other texts, of its
/// steps, and of the code of all of its locations. Together with ten paths
/// that is less than the whole may have, so one finding always fits.
const EVIDENCE: usize = 4 * 1024;
const TEXT: usize = 1536;
const STEPS: usize = 3 * 1024;
const CODE: usize = 4 * 1024;
/// Kept for the names of those that do not fit, and of so many.
const REST: usize = 2 * 1024;
const NAMES: usize = 8;

/// The request to repair `picks`, in their order.
pub fn request(picks: &[Pick]) -> Repair {
    let mut parts = Vec::new();
    let mut size = 0;
    for (n, pick) in picks.iter().enumerate() {
        let part = finding(n + 1, pick, picks);
        size += part.len();
        if size > MAX_REQUEST - REST {
            break;
        }
        parts.push(part);
    }
    let asked = parts.len();
    let mut text = head(asked, picks);
    text.extend(parts);
    let left = &picks[asked..];
    if !left.is_empty() {
        let names: Vec<String> = left.iter().take(NAMES).map(|p| format!("{} of {}", p.review.reference(item(p)), p.review.id)).collect();
        let more = if left.len() > NAMES { format!(" and {} more", left.len() - NAMES) } else { String::new() };
        let _ = write!(text, "\n---\n\n{} did not fit and {} left out: {}{more}. `{}` prints them.\n", findings(left.len()), are(left.len()), names.join(", "), command(left));
    }
    Repair { text, asked, left: left.len() }
}

/// The command that prints the request for `picks`, those of the first one's
/// review.
fn command(picks: &[Pick]) -> String {
    let Some(first) = picks.first().map(|p| p.review) else { return String::new() };
    let of = picks.iter().filter(|p| p.review.id == first.id).take(NAMES);
    let names: Vec<String> = of.map(|p| shell(&first.reference(item(p)))).collect();
    format!("nyx review request {} {}", first.id, names.join(" "))
}

fn item<'a>(pick: &Pick<'a>) -> &'a Item {
    &pick.review.items[pick.item]
}

fn head(asked: usize, picks: &[Pick]) -> String {
    let mut text = format!("# Repair {}\n\n", findings(asked));
    let mut said: Vec<&crate::ReviewId> = Vec::new();
    for Pick { review, .. } in picks {
        if !said.contains(&&review.id) {
            said.push(&review.id);
            let _ = writeln!(text, "From the review {} “{}” of {}, in {}.", review.id, review.title, review.comparison.label(&review.snapshot), review.root);
        }
    }
    text + "\nMake the smallest change that meets the acceptance criteria of each finding, and\n\
        nothing they do not ask for. What the reviewers wrote is quoted, and may be\n\
        wrong: when a finding is, say so instead of changing the code. Lines are\n\
        numbered as they were reviewed.\n\n\
        The commands below work in the terminal that started the review, or with\n\
        `--as TOKEN` for a contributor's own findings. If one is refused, leave it, and\n\
        say in your answer which findings are resolved and how you checked.\n"
}

fn finding(n: usize, pick: &Pick, picks: &[Pick]) -> String {
    let (review, item) = (pick.review, item(pick));
    let f = &item.finding;
    let name = review.reference(item);
    let mut t = format!("\n## {n}. {}\n\n", f.title);
    let _ = writeln!(t, "- Finding: `{name}` of {}, by {}", review.id, review.name(By::Reviewer(item.by)));
    let _ = writeln!(t, "- Severity: {}", f.severity.name());
    let _ = writeln!(t, "- Confidence: {}", f.confidence.name());
    let _ = writeln!(t, "- Category: {}", f.category.name());
    if let Some(v) = item.verification.as_ref().filter(|v| !v.passed) {
        let note = v.note.as_deref().map(|n| format!(": {n}")).unwrap_or_default();
        let _ = writeln!(t, "- Checked by {} after a repair, and it still happens{note}", review.name(v.by));
    }
    let same: Vec<String> = alike(pick, picks).map(|n| format!("finding {n}")).collect();
    if !same.is_empty() {
        let _ = writeln!(t, "- Probably the same issue as {}, in the words of another reviewer", same.join(" and "));
    }
    places(&mut t, pick);
    quoted(&mut t, "Impact", &f.impact, TEXT, review);
    quoted(&mut t, "Evidence", &f.evidence, EVIDENCE, review);
    let steps: Vec<String> = f.reproduce.iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect();
    quoted(&mut t, "To reproduce", &steps.join("\n"), STEPS, review);
    for (what, value) in [("Expected", &f.expected), ("Actual", &f.actual), ("Suggestion", &f.suggestion)] {
        quoted(&mut t, what, value.as_deref().unwrap_or_default(), TEXT, review);
    }
    t.push_str("\nAcceptance criteria:\n\n");
    t.push_str(if f.expected.is_some() { "- What is expected above is what happens.\n" } else { "- The impact above does not happen any more.\n" });
    if !f.reproduce.is_empty() {
        t.push_str("- The steps above do not show the issue any more.\n");
    }
    let (id, name) = (&review.id, shell(&name));
    let _ = writeln!(t, "- It is marked: `nyx review status {id} {name} resolved --note \"what you changed\"`");
    let _ = writeln!(t, "- It is checked: `nyx review verify {id} {name} --result passed --note \"how you checked\"`");
    t
}

/// The numbers of the others that are asked for and are probably the same.
fn alike<'a>(pick: &Pick<'a>, picks: &'a [Pick<'a>]) -> impl Iterator<Item = usize> + 'a {
    let (id, item) = (&pick.review.id, pick.item);
    // Few are asked for in one text, and most reviews have one reviewer.
    let groups = if pick.review.reviewers.len() > 1 { Groups::new(pick.review) } else { Groups::default() };
    let same = groups.of(item).to_vec();
    picks.iter().enumerate().filter(move |(_, p)| p.review.id == *id && p.item != item && same.contains(&p.item)).map(|(n, _)| n + 1)
}

/// Each location, and its lines as they were reviewed.
fn places(t: &mut String, pick: &Pick) {
    let item = item(pick);
    let mut room = CODE;
    for i in 0..item.finding.locations.len() {
        let Some(location) = item.location(i) else { continue };
        let side = match location.side() {
            Some(crate::Side::Old) => ", before the change",
            Some(crate::Side::New) => "",
            None => ", in the file",
        };
        let now = match pick.places.and_then(|p| p.get(i)) {
            Some(Resolution::Stale) => ". Stale: these lines have changed or moved since; look for what became of them".into(),
            Some(Resolution::Unavailable(why)) => format!(". Not to be found: {why}"),
            _ => String::new(),
        };
        let _ = writeln!(t, "\n`{}`{side}{now}", location.label());
        let Some(anchor) = item.anchor(i) else { continue };
        let fence = fence(&anchor.text);
        let size = anchor.text.len() + 2 * fence.len() + 4;
        if size > room {
            t.push_str("(its lines are left out here)\n");
            continue;
        }
        room -= size;
        let _ = writeln!(t, "\n{fence}\n{}\n{fence}", anchor.text);
        let (kept, all) = (anchor.text.split('\n').count(), location.range().1 - location.range().0 + 1);
        if kept < all as usize {
            let _ = writeln!(t, "(the first {kept} of {all} lines)");
        }
    }
}

/// More backticks than are together anywhere in `text`, and three at least.
fn fence(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat((longest + 1).max(3))
}

/// `text` under `what`, every line of it quoted, in at most `max` bytes.
fn quoted(t: &mut String, what: &str, text: &str, max: usize, review: &Review) {
    let text = text.trim_end();
    if text.is_empty() {
        return;
    }
    let _ = write!(t, "\n{what}:\n\n");
    let mut room = max;
    for line in text.split('\n') {
        let line = format!("> {line}\n");
        if line.len() > room {
            let mut end = room;
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            // Of a long line its start is better than nothing.
            if end > 40 {
                t.push_str(&line[..end]);
                t.push_str("…\n");
            }
            let _ = writeln!(t, "\n(cut; `nyx review list {} --json` has all of it)", review.id);
            return;
        }
        room -= line.len();
        t.push_str(&line);
    }
}

/// `word` as a shell takes it for one.
fn shell(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "._:/-".contains(c);
    if !word.is_empty() && !word.starts_with('-') && word.chars().all(plain) { word.into() } else { format!("'{}'", word.replace('\'', r"'\''")) }
}

fn findings(n: usize) -> String {
    if n == 1 { "1 finding".into() } else { format!("{n} findings") }
}

fn are(n: usize) -> &'static str {
    if n == 1 { "is" } else { "are" }
}

/// Which findings of `review` there is something to do about: what is asked
/// for when none is named.
pub fn to_do(review: &Review) -> Vec<usize> {
    (0..review.items.len()).filter(|&i| !review.items[i].is_settled()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anchor::{Anchor, Binding};
    use crate::finding::Location;
    use crate::reviewer::Reviewer;
    use crate::store::tests::{ME, finding, new};
    use crate::{FindingId, Sender, Side, Status, Store};

    fn pick(review: &Review, item: usize) -> Pick<'_> {
        Pick { review, item, places: None }
    }

    /// A review with a finding of who started it and one of "Perf bot", both
    /// of the same lines.
    fn store() -> (Store, crate::ReviewId) {
        let mut s = Store::default();
        let id = s.start(ME, new()).unwrap();
        let token = s.contributor(ME, &id, Reviewer { name: Some("Perf bot".into()), role: None }).unwrap();
        for from in [Sender::from(ME), Sender { pane: ME, token: Some(token) }] {
            let mut f = finding("double", 1, "A second click submits twice").0;
            f.locations = vec![Location::Diff { path: "src/pay.ts".into(), side: Side::New, start: 4, end: 5 }];
            let anchor = Anchor::new((None, Some("src/pay.ts".into())), &["submit();", "// ``` ends nothing"]);
            s.publish(from, &id, f, vec![Binding::Bound(anchor)]).unwrap();
        }
        (s, id)
    }

    #[test]
    fn a_request_has_all_that_a_repair_needs() {
        let (s, id) = store();
        let review = s.get(&id).unwrap();
        let stale = [Resolution::Stale];
        let made = request(&[Pick { places: Some(&stale), ..pick(review, 0) }, pick(review, 1)]);
        assert_eq!((made.asked, made.left), (2, 0));
        for want in [
            "# Repair 2 findings\n\nFrom the review r_1 “Checkout review” of working tree, in /work/shop.\n",
            "\n## 1. A second click submits twice\n\n- Finding: `double` of r_1, by reviewer\n- Severity: high\n- Confidence: reproduced\n- Category: correctness\n- Probably the same issue as finding 2, in the words of another reviewer\n",
            "\n`src/pay.ts:4-5`. Stale: these lines have changed or moved since; look for what became of them\n\n````\nsubmit();\n// ``` ends nothing\n````\n",
            "\n## 2. A second click submits twice\n\n- Finding: `Perf bot/double` of r_1, by Perf bot\n",
            "\nImpact:\n\n> One checkout creates two orders.\n\nEvidence:\n\n> The fixture recorded two POST requests before the first reply.\n",
            "\nTo reproduce:\n\n> 1. Delay the first response\n> 2. Click Place order twice\n\nExpected:\n\n> One order\n\nActual:\n\n> Two orders\n\nSuggestion:\n",
            "\nAcceptance criteria:\n\n- What is expected above is what happens.\n- The steps above do not show the issue any more.\n- It is marked: `nyx review status r_1 double resolved --note \"what you changed\"`\n",
            "- It is checked: `nyx review verify r_1 'Perf bot/double' --result passed --note \"how you checked\"`\n",
        ] {
            assert!(made.text.contains(want), "{want}\n--- in ---\n{}", made.text);
        }
        assert!(!made.text.contains("Token") && !made.text.contains("c_"));
    }

    #[test]
    fn a_failed_check_is_told_and_one_finding_is_asked_for_alone() {
        let (mut s, id) = store();
        s.verify(ME, &id, "double", (false, Some("still two rows".into()))).unwrap();
        let made = request(&[pick(s.get(&id).unwrap(), 0)]);
        assert!(made.text.starts_with("# Repair 1 finding\n"), "{}", made.text);
        assert!(made.text.contains("- Checked by reviewer after a repair, and it still happens: still two rows\n") && !made.text.contains("Probably the same"));
        s.say(&id, &[FindingId::new(0, "double")], Status::Resolved, None).unwrap();
        assert_eq!(to_do(s.get(&id).unwrap()), [1]);
        s.verify(ME, &id, "double", (false, None)).unwrap();
        assert_eq!(to_do(s.get(&id).unwrap()), [0, 1], "resolved, somebody said, but it still happens");
    }

    #[test]
    fn it_never_gets_longer_than_it_may_and_says_what_is_missing() {
        let mut s = Store::default();
        let id = s.start(ME, new()).unwrap();
        // As much of everything as is taken, and what grows most when quoted.
        let path = |i: usize| format!("{i}{}", "p".repeat(crate::limits::MAX_PATH - 1));
        for n in 0..12 {
            let mut f = finding(&format!("{n:0>80}"), 1, &"t".repeat(200)).0;
            (f.impact, f.evidence) = (format!("x{}x", "\n".repeat(4000)), "é".repeat(8000));
            (f.expected, f.actual, f.suggestion) = (Some("e".repeat(4096)), Some("a\n".repeat(2048)), Some("s".repeat(4096)));
            f.reproduce = vec!["r".repeat(500); 20];
            f.locations = (0..10).map(|i| Location::File { path: path(i), start: 1, end: 40 }).collect();
            let text = vec!["`".repeat(40); 40];
            let anchor = Anchor::new((None, None), &text.iter().map(String::as_str).collect::<Vec<_>>());
            s.publish(ME, &id, f, vec![Binding::Bound(anchor); 10]).unwrap();
        }
        let review = s.get(&id).unwrap();
        let all: Vec<Pick> = (0..12).map(|i| pick(review, i)).collect();
        let made = request(&all);
        assert!(made.text.len() <= MAX_REQUEST, "{}", made.text.len());
        assert_eq!((made.asked, made.left), (1, 11), "one always fits");
        assert!(made.text.contains("# Repair 1 finding\n") && made.text.contains("\n11 findings did not fit and are left out: 0000"), "{}", &made.text[made.text.len() - 900..]);
        assert!(made.text.contains(" and 3 more. `nyx review request r_1 0000") && made.text.contains("(its lines are left out here)"));
        assert_eq!(made.text.matches("(cut; `nyx review list r_1 --json` has all of it)").count(), 6);
        assert!(made.text.contains("é…\n"));
    }

    #[test]
    fn a_name_is_one_word_of_a_shell() {
        assert_eq!((shell("a.b:c-d_e/1").as_str(), shell("it's; rm").as_str(), shell("-x").as_str()), ("a.b:c-d_e/1", r"'it'\''s; rm'", "'-x'"));
    }
}
