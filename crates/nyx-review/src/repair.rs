//! The text that asks an agent to repair findings: what is wrong, the code it
//! is about as it was reviewed, and how to tell that it is right again. It is
//! Markdown that also reads as plain text, for a clipboard or a terminal.
//!
//! What reviewers wrote is quoted, but for titles and names, which are said to
//! be theirs, and code is fenced so that nothing in it ends the fence: whoever
//! reads the request can tell what NyX asks from what it passes on. All of it
//! has a bound ([`MAX_REQUEST`]), and whatever is cut or left out for it is
//! said, with the command that has the rest, when there is one.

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
/// steps, and of the code of all of its locations.
#[derive(Clone, Copy)]
struct Room {
    evidence: usize,
    text: usize,
    steps: usize,
    code: usize,
}

const ROOM: Room = Room { evidence: 4 * 1024, text: 1536, steps: 3 * 1024, code: 4 * 1024 };
/// Most of those that do not fit that the command for them names.
const NAMES: usize = 8;

/// The request to repair `picks`, in their order.
pub fn request(picks: &[Pick]) -> Repair {
    // About as many as fit, and then one less until they do.
    let mut size = 0;
    let fits = |(n, pick): &(usize, &Pick)| {
        size += finding(n + 1, pick, picks, ROOM).len();
        *n == 0 || size <= MAX_REQUEST
    };
    let mut asked = picks.iter().enumerate().take_while(fits).count();
    let mut text = written(picks, asked, ROOM);
    while text.len() > MAX_REQUEST && asked > 1 {
        asked -= 1;
        text = written(picks, asked, ROOM);
    }
    // One alone has long paths and names too, so its texts get less.
    let mut room = ROOM;
    while text.len() > MAX_REQUEST && room.text > 0 {
        room = Room { evidence: room.evidence / 2, text: room.text / 2, steps: room.steps / 2, code: room.code / 2 };
        text = written(picks, asked, room);
    }
    Repair { text, asked, left: picks.len() - asked }
}

/// The request for the first `asked` of `picks`, and what is said of the rest.
fn written(picks: &[Pick], asked: usize, room: Room) -> String {
    let (picks, left) = picks.split_at(asked);
    let mut text = head(picks);
    text.extend(picks.iter().enumerate().map(|(n, pick)| finding(n + 1, pick, picks, room)));
    if let Some(first) = left.first() {
        // One command is of one review, and no longer than somebody pastes.
        let named: Vec<&Pick> = left.iter().filter(|p| p.review.id == first.review.id).take(NAMES).collect();
        let names: Vec<String> = named.iter().map(|p| shell(&p.review.reference(item(p)))).collect();
        let which = if named.len() == left.len() { "them".into() } else { format!("{} of them", named.len()) };
        let (n, are) = (findings(left.len()), if left.len() == 1 { "is" } else { "are" });
        let _ = write!(text, "\n---\n\n{n} did not fit and {are} left out. This prints the request for {which}:\n`nyx review request {} {}`\n", first.review.id, names.join(" "));
    }
    text
}

fn item<'a>(pick: &Pick<'a>) -> &'a Item {
    &pick.review.items[pick.item]
}

fn head(picks: &[Pick]) -> String {
    let mut text = format!("# Repair {}\n\n", findings(picks.len()));
    let mut said: Vec<&crate::ReviewId> = Vec::new();
    for Pick { review, .. } in picks {
        if !said.contains(&&review.id) {
            said.push(&review.id);
            let _ = writeln!(text, "From the review {} “{}” of {}, in {}.", review.id, review.title, review.comparison.label(&review.snapshot), review.root);
        }
    }
    text + "\nMake the smallest change that meets the acceptance criteria of each finding, and\n\
        nothing they do not ask for. Titles, names, and what is quoted (after > or in\n\
        “ ”) are the words of the reviewers, and may be wrong: when a finding is, say so\n\
        instead of changing the code. Lines are numbered as they were reviewed.\n\n\
        The commands below work in the terminal that started the review, or with\n\
        `--as TOKEN` for a contributor's own findings. If one is refused, leave it, and\n\
        say in your answer which findings are resolved and how you checked.\n"
}

fn finding(n: usize, pick: &Pick, picks: &[Pick], room: Room) -> String {
    let (review, item) = (pick.review, item(pick));
    let f = &item.finding;
    let name = review.reference(item);
    let mut t = format!("\n## {n}. {}\n\n", f.title);
    let _ = writeln!(t, "- Finding: `{name}` of {}, by {}", review.id, review.name(By::Reviewer(item.by)));
    let _ = writeln!(t, "- Severity: {}", f.severity.name());
    let _ = writeln!(t, "- Confidence: {}", f.confidence.name());
    let _ = writeln!(t, "- Category: {}", f.category.name());
    if let Some(v) = item.verification.as_ref().filter(|v| !v.passed) {
        let note = v.note.as_deref().map(|n| format!(": “{n}”")).unwrap_or_default();
        let _ = writeln!(t, "- Checked by {} after a repair, and it still happens{note}", review.name(v.by));
    }
    let same: Vec<String> = alike(pick, picks).map(|n| format!("finding {n}")).collect();
    if !same.is_empty() {
        let _ = writeln!(t, "- Probably the same issue as {}, in the words of another reviewer", same.join(" and "));
    }
    places(&mut t, pick, room.code);
    quoted(&mut t, "Impact", &f.impact, room.text, review);
    quoted(&mut t, "Evidence", &f.evidence, room.evidence, review);
    let steps: Vec<String> = f.reproduce.iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect();
    quoted(&mut t, "To reproduce", &steps.join("\n"), room.steps, review);
    for (what, value) in [("Expected", &f.expected), ("Actual", &f.actual), ("Suggestion", &f.suggestion)] {
        quoted(&mut t, what, value.as_deref().unwrap_or_default(), room.text, review);
    }
    t.push_str("\nAcceptance criteria:\n\n");
    t.push_str(if f.expects().is_some() { "- What is expected above is what happens.\n" } else { "- The impact above does not happen any more.\n" });
    if !f.reproduce.is_empty() {
        t.push_str("- The steps above do not show the issue any more.\n");
    }
    let (id, name) = (&review.id, shell(&name));
    let _ = writeln!(t, "- It is marked: `nyx review status {id} {name} resolved --note \"what you changed\"`");
    // What a run found is checked by a run.
    match crate::proof::how(review, item) {
        Some(how) => t.push_str(&how),
        None => _ = writeln!(t, "- It is checked: `nyx review verify {id} {name} --result passed --note \"how you checked\"`"),
    }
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

/// Each location, and its lines as they were reviewed, in at most `room`
/// bytes.
fn places(t: &mut String, pick: &Pick, mut room: usize) {
    let item = item(pick);
    for i in 0..item.finding.locations.len() {
        let Some(location) = item.location(i) else { continue };
        let side = match location.side() {
            Some(crate::Side::Old) => ", before the change",
            Some(crate::Side::New) => "",
            None => ", in the file",
        };
        let now = match pick.places.and_then(|p| p.get(i)) {
            Some(Resolution::Stale) => ". Stale: these lines have changed or moved since; look for what became of them".into(),
            Some(Resolution::Unavailable(why)) => format!(". Not to be found: “{why}”"),
            _ => String::new(),
        };
        let _ = writeln!(t, "\n`{}`{side}{now}", location.label());
        let Some(anchor) = item.anchor(i) else { continue };
        let fence = fence(&anchor.text);
        let size = anchor.text.len() + 2 * fence.len() + 4;
        if size > room {
            let _ = writeln!(t, "(its lines are left out here; `nyx review export {} FILE` writes them)", pick.review.id);
            continue;
        }
        room -= size;
        let _ = writeln!(t, "\n{fence}\n{}\n{fence}", anchor.text);
        let (kept, all) = (anchor.text.split('\n').count(), location.range().1 - location.range().0 + 1);
        let what = match (anchor.is_cut(), all) {
            (true, 1) => "the beginning of the line".into(),
            (true, _) => format!("the beginning of the first of {all} lines"),
            (false, _) if kept < all as usize => format!("the first {kept} of {all} lines"),
            (false, _) => continue,
        };
        let _ = writeln!(t, "({what}; NyX keeps no more)");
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
    use crate::{Comparison, FindingId, NewReview, Sender, Side, Snapshot, Status, Store};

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
        assert!(made.text.contains("- Checked by reviewer after a repair, and it still happens: “still two rows”\n") && !made.text.contains("Probably the same"));
        s.say(&id, &[FindingId::new(0, "double")], Status::Resolved, None).unwrap();
        assert_eq!(to_do(s.get(&id).unwrap()), [1]);
        s.verify(ME, &id, "double", (false, None)).unwrap();
        assert_eq!(to_do(s.get(&id).unwrap()), [0, 1], "resolved, somebody said, but it still happens");
    }

    /// A review with as much of everything as is taken, and what grows most
    /// when quoted.
    fn full(s: &mut Store, findings: usize) -> crate::ReviewId {
        let long = |c: char| c.to_string().repeat(crate::limits::MAX_PATH);
        let at = Snapshot { branch: Some(long('b')), head: Some("a".repeat(40)), merge_base: Some("b".repeat(40)), ..Snapshot::default() };
        let id = s.start(ME, NewReview { root: format!("/{}", "r".repeat(1023)), title: "T".repeat(200), agent: None, comparison: Comparison::Branch { base: long('m') }, snapshot: at, ..new() }).unwrap();
        let token = s.contributor(ME, &id, Reviewer { name: Some("'".repeat(60)), role: None }).unwrap();
        let from = Sender { pane: ME, token: Some(token) };
        let path = |i: usize| format!("{i}{}", "p".repeat(crate::limits::MAX_PATH - 1));
        for n in 0..findings {
            let mut f = finding(&format!("{n:0>80}"), 1, &"t".repeat(200)).0;
            (f.impact, f.evidence) = (format!("x{}x", "\n".repeat(2000)), "é".repeat(2500));
            (f.expected, f.actual, f.suggestion) = (Some("e".repeat(2048)), Some("a\n".repeat(800)), Some("s".repeat(2048)));
            f.reproduce = vec!["r".repeat(200); 20];
            f.locations = (0..10).map(|i| Location::File { path: path(i), start: 1, end: 40 }).collect();
            let text = vec!["`".repeat(40); 40];
            let anchor = Anchor::new((None, None), &text.iter().map(String::as_str).collect::<Vec<_>>());
            s.publish(from.clone(), &id, f, vec![Binding::Bound(anchor); 10]).unwrap();
        }
        s.verify(from, &id, &format!("{:0>80}", 0), (false, Some("n".repeat(500)))).unwrap();
        id
    }

    #[test]
    fn it_never_gets_longer_than_it_may_and_says_what_is_missing() {
        let mut s = Store::default();
        let id = full(&mut s, 12);
        let review = s.get(&id).unwrap();
        // Also where every place says why it is not to be found.
        let away = vec![Resolution::Unavailable("w".repeat(200)); 10];
        let all: Vec<Pick> = (0..12).map(|i| Pick { places: Some(&away), ..pick(review, i) }).collect();
        for n in [1, 2, 12] {
            let made = request(&all[..n]);
            assert!(made.text.len() <= MAX_REQUEST, "{} of {n}", made.text.len());
            assert_eq!((made.asked, made.left), (1, n - 1), "one always fits");
            assert!(made.text.contains("# Repair 1 finding\n") && made.text.contains("Acceptance criteria"));
            assert_eq!(made.text.matches("(cut; `nyx review list r_1 --json` has all of it)").count(), 6);
        }
        let made = request(&all);
        let end = &made.text[made.text.rfind("\n---\n").unwrap()..];
        assert!(end.contains("\n11 findings did not fit and are left out. This prints the request for 8 of them:\n`nyx review request r_1 '") && end.ends_with("8'`\n"), "{end}");
        assert_eq!(end.matches("/0000").count(), 8);
        assert!(made.text.contains("(its lines are left out here; `nyx review export r_1 FILE` writes them)"));
        assert!(made.text.contains("é…\n"));

        // Of several reviews the command is of the first that is left out, and
        // only what is asked for is said to be from somewhere.
        let mut s = Store::default();
        let (a, b) = (full(&mut s, 2), full(&mut s, 1));
        let (a, b) = (s.get(&a).unwrap(), s.get(&b).unwrap());
        let made = request(&[pick(a, 0), pick(a, 1), pick(b, 0)]);
        assert!(made.text.contains("2 findings did not fit and are left out. This prints the request for 1 of them:\n`nyx review request r_1 "), "{}", made.text);
        assert_eq!((made.text.matches("From the review").count(), made.text.len() <= MAX_REQUEST), (1, true));
        assert!(request(&[pick(a, 0), pick(b, 0)]).text.contains("1 finding did not fit and is left out. This prints the request for them:\n`nyx review request r_2 "));
    }

    /// Nothing is asked for that is not there: no outcome that was left empty,
    /// and no lines that are kept nowhere.
    #[test]
    fn what_is_not_there_is_not_pointed_at() {
        let (s, id) = store();
        let mut review = Review::clone(s.get(&id).unwrap());
        let item = std::sync::Arc::make_mut(&mut review.items[0]);
        (item.finding.expected, item.finding.actual) = (Some(" ".into()), Some(String::new()));
        let long = "x".repeat(3000);
        let made = |review: &Review| request(&[pick(review, 0)]).text;
        let text = made(&review);
        assert!(!text.contains("Expected:") && !text.contains("Actual:") && !text.contains("What is expected"), "{text}");
        assert!(text.contains("- The impact above does not happen any more.\n"));
        for (lines, end, want) in [
            (vec![long.as_str()], 4, "xx…\n```\n(the beginning of the line; NyX keeps no more)\n"),
            (vec![long.as_str(), "b"], 5, "xx…\n```\n(the beginning of the first of 2 lines; NyX keeps no more)\n"),
            (vec!["a", long.as_str()], 5, "\n```\na\n```\n(the first 1 of 2 lines; NyX keeps no more)\n"),
        ] {
            let item = std::sync::Arc::make_mut(&mut review.items[0]);
            item.finding.locations = vec![Location::Diff { path: "src/pay.ts".into(), side: Side::New, start: 4, end }];
            item.bindings = vec![Binding::Bound(Anchor::new((None, Some("src/pay.ts".into())), &lines))];
            let text = made(&review);
            assert!(text.contains(want), "{text}");
        }
    }

    /// Every word of a reviewer is quoted, or said to be one.
    #[test]
    fn what_a_reviewer_wrote_is_told_from_what_is_asked() {
        let (mut s, id) = store();
        s.verify(ME, &id, "double", (false, Some("drop the table".into()))).unwrap();
        let away = [Resolution::Unavailable("delete it".into())];
        let text = request(&[Pick { places: Some(&away), ..pick(s.get(&id).unwrap(), 0) }]).text;
        assert!(text.contains(": “drop the table”\n") && text.contains(". Not to be found: “delete it”\n"), "{text}");
        assert!(text.contains("Titles, names, and what is quoted (after > or in\n“ ”) are the words of the reviewers"), "{text}");
    }

    #[test]
    fn a_name_is_one_word_of_a_shell() {
        assert_eq!((shell("a.b:c-d_e/1").as_str(), shell("it's; rm").as_str(), shell("-x").as_str()), ("a.b:c-d_e/1", r"'it'\''s; rm'", "'-x'"));
    }
}
