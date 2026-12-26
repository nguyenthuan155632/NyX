//! What the person makes of findings, by key, from the menu and for several
//! rows at once, and how those of several reviewers are shown together. The
//! app is the service it has and nothing else: what the panel asks for is
//! done as the app does it.

use std::time::{Duration, Instant};

use nyx_review::wire::Request;
use nyx_review::{Finding, Status, Token};
use serde_json::json;

use super::super::{Outcome, Panel};
use super::tests::*;
use super::*;
use crate::ui::Hit;
use crate::ui::git::bar::BarKind;
use crate::ui::git::popover::PopRow;
use crate::ui::git::finding::Line;
use crate::ui::git::{Body, RowView, Tone};

/// A finding of whoever has `token`, or of who started the review, about line
/// `line` of the new checkout.
fn found(w: &mut World, review: &ReviewId, token: Option<&Token>, (id, line): (&str, u32), (title, impact, severity): (&str, &str, &str)) {
    let json = json!({
        "version": 1, "id": id, "sequence": 1, "severity": severity, "category": "correctness", "confidence": "likely",
        "title": title, "impact": impact, "evidence": format!("Seen by the reviewer of {id}."),
        "locations": [{"kind": "diff", "path": "src/checkout.ts", "side": "new", "start": line, "end": line}],
    });
    w.found(review, token, &json);
}

const TWICE: (&str, &str, &str) = ("Submitting twice creates two orders", "A second click creates a second order.", "medium");
const DROPPED: (&str, &str, &str) = ("A second submit creates no second order", "The server drops the duplicate order.", "high");

/// Two reviewers who say otherwise of line 200, and a finding of line 12
/// between.
fn reviewed(name: &str) -> (World, ReviewId) {
    let mut w = World::new(name);
    let (review, _) = w.start("Checkout");
    let perf = w.join(&review, "perf");
    found(&mut w, &review, None, ("submit", 200), TWICE);
    found(&mut w, &review, None, ("price", 12), ("The price is of last year", "Customers pay less.", "low"));
    found(&mut w, &review, Some(&perf), ("submit", 201), DROPPED);
    (w, review)
}

/// Do what the panel asked, as the app does it.
fn done(w: &mut World, p: &mut Panel, out: Outcome) {
    let Outcome::Review(Ask::Say(of, say)) = out else { panic!("{out:?}") };
    for (review, findings) in of {
        let change = say.tell(&mut w.service, &review, &findings).unwrap();
        p.show_reviews(&w.service.reviews(), Some(&change));
    }
}

fn press(w: &mut World, p: &mut Panel, key: &str) {
    let out = p.key(&ch(key), NONE);
    done(w, p, out);
}

fn titles(p: &Panel) -> Vec<String> {
    rows(p).into_iter().map(|r| r.title).collect()
}

/// The pills of each row.
fn pills(p: &Panel) -> Vec<Vec<String>> {
    rows(p).into_iter().map(|r| r.state.into_iter().map(|s| s.0).collect()).collect()
}

fn standing(w: &World) -> Vec<Status> {
    w.service.reviews()[0].items.iter().map(|i| i.status()).collect()
}

fn filter(p: &mut Panel, text: &str) {
    p.key(&ch("/"), NONE);
    p.key(&ch("u"), Mods { ctrl: true, ..NONE });
    p.paste(text);
    p.key(&Key::Escape, NONE);
}

/// One row for both, by the worst of them; its page has what each says; and
/// taken apart they are two, until they are put back.
#[test]
fn two_reviewers_of_one_issue_are_one_row_until_taken_apart() {
    let (mut w, review) = reviewed("groups");
    let mut p = w.panel(1440.0);
    let first = rows(&p).remove(0);
    assert_eq!((first.title.as_str(), first.severity.as_str(), first.agents.as_slice()), (DROPPED.0, "High", &["tester".to_string(), "perf".into()][..]));
    assert_eq!(titles(&p), [DROPPED.0, "The price is of last year"], "where the first of them came");
    assert_eq!(p.findings(), Some(3));

    // The page: who speaks for the row first, and all of the other under it.
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    p.key(&ch("e"), NONE);
    let text = words(&p);
    for want in [DROPPED.0, "Medium tester · correctness · likely", "High perf · correctness · likely", "tester says", TWICE.0, TWICE.1, "Seen by the reviewer of submit."] {
        assert!(text.contains(want), "no {want:?} in {text}");
    }
    p.key(&ch("e"), NONE);
    assert_eq!(marked(&p)[0].0, Some(201));
    // To the other's words, and its own lines.
    p.key(&Key::Left, NONE);
    assert!(words(&p).starts_with(TWICE.0) && marked(&p)[0].0 == Some(200), "{}", words(&p));
    assert_eq!(p.key(&Key::Left, NONE), Outcome::Handled, "it is the first");
    p.click_action(ACT_REVIEWER + 1);
    assert!(words(&p).starts_with(DROPPED.0));
    // The next finding is the next row, whichever of them shows.
    p.key(&ch("h"), NONE);
    p.key(&ch("n"), NONE);
    assert!(words(&p).starts_with("The price is of last year"));
    p.key(&ch("p"), NONE);

    press(&mut w, &mut p, "b");
    assert!(words(&p).starts_with(DROPPED.0) && !words(&p).contains("tester says"), "its page stays");
    p.key(&Key::Escape, NONE);
    assert_eq!(titles(&p), [TWICE.0, "The price is of last year", DROPPED.0]);
    assert_eq!(selected(&p).as_deref(), Some(DROPPED.0), "and it is the one selected");
    assert_eq!(w.service.reviews()[0].items.iter().filter(|i| i.apart).count(), 1);
    // It stays so with what comes after, and goes back when asked.
    let change = w.add(&review, "later", (12, 12));
    w.tell(&mut p, &change);
    assert_eq!(rows(&p).len(), 4);
    p.key(&Key::Enter, NONE);
    press(&mut w, &mut p, "b");
    p.key(&Key::Escape, NONE);
    assert_eq!((rows(&p).len(), selected(&p).as_deref()), (3, Some(DROPPED.0)));
    // One that is with no other has nothing to be taken from.
    p.key(&ch("j"), NONE);
    p.key(&Key::Enter, NONE);
    assert_eq!(p.key(&ch("b"), NONE), Outcome::Handled);
}

/// A key says it and the same key takes it back. It is said of all that are
/// one row. The number in the title bar is of what is left: also what is
/// acknowledged or assigned, and what is said to be resolved and still happens.
#[test]
fn a_key_says_what_became_of_a_finding() {
    let (mut w, _) = reviewed("keys");
    let mut p = w.panel(1440.0);
    press(&mut w, &mut p, "x");
    assert_eq!((standing(&w), pills(&p)[0].clone(), p.findings()), (vec![Status::Dismissed, Status::Open, Status::Dismissed], vec!["Dismissed".to_string()], Some(1)));
    assert!(rows(&p)[0].settled && !rows(&p)[1].settled, "it steps back, and stays");
    press(&mut w, &mut p, "x");
    assert_eq!((standing(&w), p.findings()), (vec![Status::Open; 3], Some(3)));
    press(&mut w, &mut p, "a");
    assert_eq!((pills(&p)[0].clone(), p.findings()), (vec!["Acknowledged".to_string()], Some(3)));
    press(&mut w, &mut p, "v");
    assert_eq!(p.findings(), Some(1));
    press(&mut w, &mut p, "y");
    assert_eq!(pills(&p)[0], ["Resolved", "Verified"], "two facts");
    press(&mut w, &mut p, "y");
    assert_eq!(pills(&p)[0], ["Resolved"]);

    // To somebody: a name is asked for, and none is no answer.
    p.key(&ch("j"), NONE);
    p.key(&ch("t"), NONE);
    assert_eq!(p.key(&Key::Enter, NONE), Outcome::Handled);
    assert!(p.view(1.0).dialog.is_none() && pills(&p)[1].is_empty());
    p.key(&ch("t"), NONE);
    p.paste(" Kim\n(terminal 2) ");
    let out = p.key(&Key::Enter, NONE);
    done(&mut w, &mut p, out);
    assert_eq!(pills(&p)[1], ["Kim (terminal 2)"]);

    // On its page: what it is and who said so.
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert!(words(&p).contains("Assigned to Kim (terminal 2) by you · not checked"), "{}", words(&p));
    let before = (page(&p).under, marked(&p));
    press(&mut w, &mut p, "v");
    assert_eq!((page(&p).under, marked(&p)), before, "a status moves no line, and nothing is read again for it");
    assert!(p.manual.waiting().is_empty() && words(&p).contains("Resolved by you · not checked"));
}

/// What an agent says shows too, with its note; and it is not the person's.
#[test]
fn what_an_agent_says_shows_with_who_said_it() {
    let (mut w, review) = reviewed("agents");
    let mut p = w.panel(1440.0);
    let say = |w: &mut World, p: &mut Panel, request: Request| {
        let done = w.service.handle(AGENT, request);
        p.show_reviews(&w.service.reviews(), done.change.as_ref());
        done.answer
    };
    say(&mut w, &mut p, Request::Status { review: review.clone(), token: None, finding: "price".into(), status: Status::Resolved, to: None, note: Some("Prices come from the server".into()) }).unwrap();
    say(&mut w, &mut p, Request::Verify { review: review.clone(), token: None, finding: "price".into(), passed: false, note: Some("still last year".into()) }).unwrap();
    assert_eq!((pills(&p)[1].clone(), rows(&p)[1].state[1].1), (vec!["Resolved".to_string(), "Check failed".into()], Tone::Danger));
    assert!(!rows(&p)[1].settled, "it still happens");
    p.key(&ch("j"), NONE);
    p.key(&Key::Enter, NONE);
    let text = words(&p);
    assert!(text.contains("Resolved by tester · the check by tester failed") && text.contains("“Prices come from the server”") && text.contains("“still last year”"), "{text}");
    press(&mut w, &mut p, "x");
    let answer = say(&mut w, &mut p, Request::Status { review, token: None, finding: "price".into(), status: Status::Open, to: None, note: None });
    assert!(answer.unwrap_err().contains("only they take that back"));
}

/// The menu has all of it: moved in by the keys of a list, chosen by ↩ or a
/// click, closed by Esc, and a letter in it does what it always does.
#[test]
fn the_menu_has_every_status() {
    let (mut w, review) = reviewed("menu");
    let mut p = w.panel(1440.0);
    let menu = |p: &Panel| p.view(1.0).screen.popover;
    let labels = |p: &Panel| -> Vec<(String, bool, bool)> {
        let row = |r: PopRow| if let PopRow::Item { label, selected, current, .. } = r { (label, selected, current) } else { panic!() };
        menu(p).unwrap().rows.into_iter().map(row).collect()
    };
    p.key(&ch("j"), NONE);
    p.key(&ch("s"), NONE);
    assert_eq!(menu(&p).unwrap().anchor, Hit::GitRow(p.view(1.0).selected.unwrap()));
    let names: Vec<String> = labels(&p).into_iter().map(|l| l.0).collect();
    assert_eq!(names, ["Open", "Acknowledged", "Assigned…", "Resolved", "Dismissed", "Verified", "Check failed", "Ask an agent to fix it", "Copy repair request"]);
    assert_eq!(labels(&p)[0], ("Open".into(), true, true));
    let was = selected(&p);
    for key in ["j", "j", "j", "k", "j"] {
        p.key(&ch(key), NONE);
    }
    assert_eq!((labels(&p)[3].1, selected(&p)), (true, was), "the list under it stays");
    let out = p.key(&Key::Enter, NONE);
    done(&mut w, &mut p, out);
    assert_eq!((menu(&p), pills(&p)[1].clone()), (None, vec!["Resolved".to_string()]));
    // By a click, on an entry; one elsewhere closes it.
    p.key(&ch("s"), NONE);
    assert_eq!(labels(&p)[3], ("Resolved".into(), true, true));
    let PopRow::Item { hit, .. } = menu(&p).unwrap().rows[6].clone() else { panic!() };
    let out = p.press(hit, Instant::now());
    done(&mut w, &mut p, out);
    assert_eq!(pills(&p)[1], ["Resolved", "Check failed"]);
    let head = |p: &Panel| {
        let Body::Window(l) = p.view(1.0).screen.body else { panic!() };
        let head = |r: RowView| if let RowView::InCard { row, .. } = r && let RowView::Finding(Line::Head(h)) = *row { Some(h.sub) } else { None };
        l.rows.into_iter().find_map(head).unwrap()
    };
    assert!(p.findings() == Some(3) && !head(&p).contains("left") && !rows(&p)[1].settled, "all of them are: {}", head(&p));
    p.key(&ch("s"), NONE);
    p.press(Hit::Git, Instant::now());
    assert_eq!(menu(&p), None);
    p.key(&ch("s"), NONE);
    assert_eq!(p.key(&Key::Escape, NONE), Outcome::Handled);
    assert_eq!(menu(&p), None);
    p.key(&ch("s"), NONE);
    press(&mut w, &mut p, "x");
    assert_eq!((menu(&p), pills(&p)[1].clone()), (None, vec!["Dismissed".to_string(), "Check failed".into()]));
    assert!(p.findings() == Some(2) && head(&p).contains("3 findings · 2 left"), "{}", head(&p));
    // On a page with two reviewers it can take them apart too, and it goes
    // with the page.
    p.key(&ch("k"), NONE);
    p.key(&Key::Enter, NONE);
    p.click_action(ACT_STATUS);
    assert_eq!((menu(&p).unwrap().anchor, labels(&p)[7].0.as_str()), (Hit::GitAction(ACT_STATUS), "Not a duplicate"));
    p.key(&ch("n"), NONE);
    assert_eq!(menu(&p), None);
    // Or with the review, whoever dismissed it.
    p.key(&Key::Escape, NONE);
    p.key(&ch("s"), NONE);
    assert!(menu(&p).is_some());
    let change = w.service.dismiss(&review).unwrap();
    p.show_reviews(&w.service.reviews(), Some(&change));
    assert_eq!((menu(&p), p.findings()), (None, None));
    assert_eq!(p.key(&ch("s"), NONE), Outcome::Handled);
    assert_eq!(menu(&p), None, "there is nothing to say anything of");
}

/// What is found while the menu is open can add an entry to it: ↩, and a
/// click, still do what they were on.
#[test]
fn the_menu_stays_on_its_entry_when_another_comes() {
    let mut w = World::new("menu-entry");
    let (review, _) = w.start("Checkout");
    let perf = w.join(&review, "perf");
    found(&mut w, &review, None, ("submit", 200), TWICE);
    let mut p = w.panel(1440.0);
    let on = |p: &Panel| {
        let rows = p.view(1.0).screen.popover.unwrap().rows;
        let row = |r: PopRow| if let PopRow::Item { label, selected, hit, .. } = r { (label, selected, hit) } else { panic!() };
        rows.into_iter().map(row).filter(|r| r.1).map(|r| (r.0, r.2)).collect::<Vec<_>>()
    };
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    p.key(&ch("s"), NONE);
    p.key(&Key::End, NONE);
    let before = on(&p);
    assert_eq!((before.len(), before[0].0.as_str()), (1, "Copy repair request"));
    let entries = |p: &Panel| p.view(1.0).screen.popover.unwrap().rows.len();
    let n = entries(&p);
    found(&mut w, &review, Some(&perf), ("submit", 201), DROPPED);
    p.show_reviews(&w.service.reviews(), None);
    assert_eq!((entries(&p), on(&p)), (n + 1, before.clone()));
    assert!(matches!(p.key(&Key::Enter, NONE), Outcome::Copy(_)));
    p.key(&ch("s"), NONE);
    assert!(matches!(p.press(before[0].1, Instant::now()), Outcome::Copy(_)));
}

/// What the panel does on a letter of its own does not leave the menu open:
/// the next key would be the menu's, under a filter or the shortcuts.
#[test]
fn no_key_passes_by_an_open_menu() {
    let (w, _) = reviewed("menu-keys");
    let mut p = w.panel(1440.0);
    let menu = |p: &Panel| p.view(1.0).screen.popover.is_some();
    for key in ["/", "?", "f", "g"] {
        p.key(&ch("s"), NONE);
        assert!(menu(&p));
        p.key(&ch(key), NONE);
        assert!(!menu(&p), "{key} left it open");
        // And it did what it does.
        let did = match key {
            "/" => p.field().is_some(),
            "?" => p.sheet.is_some(),
            "g" => p.pending,
            _ => true,
        };
        assert!(did, "{key}");
        p.key(&Key::Escape, NONE);
    }
}

/// Rows are picked with space, each key is then about all of them, and what is
/// copied asks to repair exactly those.
#[test]
fn several_findings_are_picked_and_their_repair_asked_for() {
    let (mut w, review) = reviewed("marks");
    w.add(&review, "third", (13, 13));
    let mut p = w.panel(1440.0);
    let bar = |p: &Panel| p.view(1.0).screen.bar.map(|b| if let BarKind::Item { name, .. } = b.kind { name } else { panic!() });
    let copied = |out: Outcome| if let Outcome::Copy(text) = out { text } else { panic!("{out:?}") };
    let headings = |text: &str| text.lines().filter(|l| l.starts_with("## ")).map(String::from).collect::<Vec<_>>();
    assert_eq!(bar(&p), None);
    // None picked: the row selected, both of its reviewers.
    let text = copied(p.key(&ch("c"), NONE));
    assert_eq!(headings(&text), [format!("## 1. {}", TWICE.0), format!("## 2. {}", DROPPED.0)]);
    assert!(text.contains("Probably the same issue as finding 2") && text.contains("submit();"));
    assert_eq!(p.view(1.0).screen.notice.map(|n| n.text).as_deref(), Some("the request to repair 2 findings."));

    p.key(&ch("j"), NONE);
    p.key(&ch(" "), NONE);
    p.key(&ch("j"), NONE);
    p.key(&ch(" "), NONE);
    assert_eq!((bar(&p).as_deref(), rows(&p).iter().map(|r| r.marked).collect::<Vec<_>>()), (Some("2 selected"), vec![false, true, true]));
    let text = copied(p.key(&ch("c"), NONE));
    assert_eq!(headings(&text), ["## 1. The price is of last year", "## 2. Finding third"]);
    assert!(text.contains("Acceptance criteria:") && text.contains(&format!("nyx review status {review} price resolved")) && text.lines().count() > 40, "its lines are kept");
    assert_eq!(copied(p.click_action(ACT_COPY)), text);
    // One that a filter hides is not meant.
    filter(&mut p, "price");
    assert_eq!(bar(&p).as_deref(), Some("1 selected"));
    assert_eq!(headings(&copied(p.key(&ch("c"), NONE))), ["## 1. The price is of last year"]);
    filter(&mut p, "");
    assert_eq!(bar(&p).as_deref(), Some("2 selected"));
    // Nor is anything made of its mark by a key that is about others.
    filter(&mut p, "price");
    press(&mut w, &mut p, "a");
    assert_eq!((bar(&p), pills(&p)), (None, vec![vec!["Acknowledged".to_string()]]));
    filter(&mut p, "");
    assert_eq!((bar(&p).as_deref(), rows(&p).iter().map(|r| r.marked).collect::<Vec<_>>()), (Some("1 selected"), vec![false, false, true]));
    p.key(&ch("g"), NONE);
    p.key(&ch("g"), NONE);
    p.key(&ch("j"), NONE);
    press(&mut w, &mut p, "a");
    assert_eq!((bar(&p), pills(&p)), (None, vec![vec![], vec!["Acknowledged".to_string()], vec!["Acknowledged".into()]]), "the one picked, not the one selected");
    p.key(&ch(" "), NONE);
    press(&mut w, &mut p, "a");
    p.key(&ch("j"), NONE);
    press(&mut w, &mut p, "a");
    assert!(pills(&p).iter().all(Vec::is_empty));
    p.key(&ch("k"), NONE);
    p.key(&ch(" "), NONE);
    p.key(&ch("j"), NONE);
    p.key(&ch(" "), NONE);
    // Space again, and Esc for all of them, before it leaves the list.
    p.key(&ch(" "), NONE);
    assert_eq!(bar(&p).as_deref(), Some("1 selected"));
    p.key(&ch(" "), NONE);
    press(&mut w, &mut p, "a");
    assert_eq!((pills(&p), bar(&p)), (vec![vec![], vec!["Acknowledged".to_string()], vec!["Acknowledged".into()]], None));
    p.key(&ch(" "), NONE);
    p.key(&Key::Escape, NONE);
    assert_eq!((bar(&p), p.focused), (None, true));
    // On a page it is the one that shows, and no other.
    p.key(&ch("g"), NONE);
    p.key(&ch("g"), NONE);
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert_eq!(headings(&copied(p.key(&ch("c"), NONE))), [format!("## 1. {}", DROPPED.0)]);
}

/// Lines that changed since are asked about as such.
#[test]
fn the_request_says_which_lines_are_stale() {
    let (w, _) = reviewed("stale-request");
    let mut p = w.panel(1440.0);
    super::super::branches::tests::commit(&w.work, "src/checkout.ts", &lines(300, &[(12, "other();"), (200, "submit();"), (201, "submit();")]), "Prices");
    p.refresh();
    p.run_jobs();
    p.key(&ch("j"), NONE);
    let Outcome::Copy(text) = p.key(&ch("c"), NONE) else { panic!() };
    assert!(text.contains("`src/checkout.ts:12`. Stale: these lines have changed") && text.contains("\nprice();\n"), "{text}");
}

#[test]
fn a_filter_asks_for_a_status() {
    let (mut w, _) = reviewed("is");
    let mut p = w.panel(1440.0);
    p.key(&ch("j"), NONE);
    press(&mut w, &mut p, "v");
    for (line, want) in [("is:resolved", vec!["The price is of last year"]), ("is:open", vec![DROPPED.0]), ("is:dismissed", vec![]), ("is:unverified agent:tester sev:medium", vec![TWICE.0]), ("conf:likely is:res", vec!["The price is of last year"])] {
        filter(&mut p, line);
        let shown = if matches!(p.view(1.0).screen.body, Body::Window(_)) { titles(&p) } else { Vec::new() };
        assert_eq!(shown, want, "{line}");
    }
    // What is settled leaves the list of what is open, and the last one
    // leaves nothing.
    filter(&mut p, "is:open");
    press(&mut w, &mut p, "x");
    assert!(matches!(p.view(1.0).screen.body, Body::Notice(n) if n.title == "No finding like that"));
}

/// The row that a key leaves with is not selected any more; another is, which
/// the next key is about. From the last, the first and one between, and when
/// it goes with its review.
#[test]
fn the_next_finding_is_selected_when_one_leaves_the_list() {
    let mut w = World::new("leaves");
    let (review, _) = w.start("Checkout");
    for (id, line) in [("one", 12), ("two", 100), ("three", 200), ("four", 201)] {
        w.add(&review, id, (line, line));
    }
    let mut p = w.panel(1440.0);
    filter(&mut p, "is:open");
    p.key(&ch("G"), NONE);
    assert_eq!(selected(&p).as_deref(), Some("Finding four"));
    press(&mut w, &mut p, "x");
    assert_eq!((selected(&p).as_deref(), titles(&p).len()), (Some("Finding three"), 3));
    p.key(&ch("k"), NONE);
    press(&mut w, &mut p, "v");
    assert_eq!(selected(&p).as_deref(), Some("Finding three"), "the one after it");
    press(&mut w, &mut p, "x");
    assert_eq!(selected(&p).as_deref(), Some("Finding one"));
    assert_eq!(standing(&w), [Status::Open, Status::Resolved, Status::Dismissed, Status::Dismissed]);
    press(&mut w, &mut p, "x");
    assert_eq!((standing(&w)[0], p.key(&ch("x"), NONE)), (Status::Dismissed, Outcome::Handled), "there is none left");

    // A whole review, by the key and as when it is too old.
    filter(&mut p, "");
    let (newer, change) = w.start("Newer");
    w.tell(&mut p, &change);
    for id in ["five", "six"] {
        let change = w.add(&newer, id, (12, 12));
        w.tell(&mut p, &change);
    }
    p.key(&ch("g"), NONE);
    p.key(&ch("g"), NONE);
    p.key(&ch("j"), NONE);
    assert_eq!(selected(&p).as_deref(), Some("Finding six"));
    let change = w.service.dismiss(&newer).unwrap();
    p.show_reviews(&w.service.reviews(), Some(&change));
    assert_eq!((selected(&p).as_deref(), standing(&w)[1]), (Some("Finding two"), Status::Resolved));
    press(&mut w, &mut p, "x");
    assert_eq!(standing(&w)[1], Status::Dismissed, "what shows as selected is what the key is about");
}

/// Five hundred findings of five reviewers, many of them together and with a
/// status: the same bounds as for as many that are plain.
#[test]
fn hundreds_of_findings_of_several_reviewers_cost_what_shows() {
    let mut w = World::new("many-reviewers");
    let (review, _) = w.start("Checkout");
    let mut tokens: Vec<Option<Token>> = vec![None];
    tokens.extend((1..5).map(|i| Some(w.join(&review, &format!("reviewer {i}")))));
    found(&mut w, &review, None, ("first", 12), TWICE);
    let first = Arc::clone(&w.service.reviews()[0].items[0]);
    // A hundred issues of one line, each found by all five.
    for n in 0..499usize {
        let k = n / 5;
        let finding = Finding { id: format!("f{n}"), title: format!("order{k} row{k}"), impact: format!("sum{k} tax{k}"), ..first.finding.clone() };
        let done = w.service.handle(AGENT, Request::Add { review: review.clone(), token: tokens[n % 5].clone(), finding, bindings: first.bindings.clone() });
        assert!(done.change.is_some(), "{:?}", done.answer);
    }
    let ids: Vec<_> = w.service.reviews()[0].items.iter().step_by(3).map(|i| i.id()).collect();
    w.service.say(&review, &ids, Status::Resolved, None).unwrap();
    let mut p = w.panel(1440.0);
    let most = (3.0 * 900.0 / crate::ui::git::finding::ROW_H) as usize + 2;
    let heights = |p: &Panel| if let Body::Window(l) = p.view(1.0).screen.body { l.heights.len() } else { panic!() };
    assert!(rows(&p).len() <= most && heights(&p) < 110, "{} rows, {} made", heights(&p), rows(&p).len());
    assert_eq!(rows(&p)[3].agents.len(), 5);
    assert_eq!(p.findings(), Some(500 - ids.len()));
    let start = Instant::now();
    work();
    for k in 0..90 {
        p.key(&ch(if k % 3 == 0 { " " } else { "n" }), NONE);
        assert!(rows(&p).len() <= most);
    }
    let cost = work();
    assert!(cost.lists == 0 && cost.rows <= 90 * VIEWS * most, "{cost:?} for 90 keys and views");
    press(&mut w, &mut p, "x");
    let cost = work();
    // One change is one new list, whichever number of rows it is about.
    assert!((1..=3).contains(&cost.lists) && cost.rows <= 3 * VIEWS * most, "{cost:?} to say it of thirty rows and show it");
    // Far more than it takes, for what is not counted.
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
    assert_eq!(standing(&w).iter().filter(|s| **s == Status::Dismissed).count(), 1 + 29 * 5);
}

/// A status moves no line, so no diff is read for one.
#[test]
fn a_status_reads_nothing_again() {
    let (mut w, review) = reviewed("known");
    let mut p = w.panel(1440.0);
    super::super::branches::tests::commit(&w.work, "src/checkout.ts", &lines(300, &[(200, "submit();"), (201, "submit();")]), "Prices");
    p.refresh();
    p.run_jobs();
    p.key(&ch("j"), NONE);
    press(&mut w, &mut p, "a");
    assert!(p.manual.waiting().is_empty());
    assert_eq!(pills(&p)[1], ["Stale", "Acknowledged"], "and what was known of its place still is");
    assert!(p.lost(&At { review, finding: FindingId::new(0, "price"), location: 0 }));
}
