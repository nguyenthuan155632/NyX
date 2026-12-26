//! Going from finding to finding, from place to place, to the editor and
//! back, with every kind of comparison, on a repository on disk.

use std::time::{Duration, Instant};

use nyx_edit::reviewed::{Reviewed, digest};
use nyx_git::github::PrEnds;
use nyx_review::source::What;
use serde_json::{Value, json};

use super::super::branches::tests::{commit, git};
use super::super::click_tests::layout_under;
use super::super::github::PULL_LANE;
use super::super::github::tests::{Temp, fake_gh, handle};
use super::super::pointing::InWindow;
use super::super::worker::{DIFF, Done};
use super::super::{Outcome, Panel, Section, Watched};
use super::tests::*;
use super::*;
use crate::ui::Hit;
use crate::ui::git::finding::Line;
use crate::ui::git::{Body, RowView};
use crate::ui::git::diff::DiffRowKind;
use crate::ui::git::review::{Column, Half};
use crate::ui::pilotbar::PilotView;

fn at(path: &str, side: &str, start: u32, end: u32) -> Value {
    json!({"kind": "diff", "path": path, "side": side, "start": start, "end": end})
}

fn in_file(path: &str, start: u32, end: u32) -> Value {
    json!({"kind": "file", "path": path, "start": start, "end": end})
}

/// The page of the first finding of the list, read.
fn opened(w: &World) -> Panel {
    let mut p = w.panel(1440.0);
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    p
}

fn press(p: &mut Panel, key: &str) -> Outcome {
    let out = p.key(&ch(key), NONE);
    p.run_jobs();
    out
}

fn width(p: &Panel) -> f32 {
    p.body_size().0
}

fn title(p: &Panel) -> String {
    words(p).lines().next().unwrap_or_default().into()
}

/// The marked rows of a diff, whichever way it is laid out: which part of
/// them, their numbers and the text of it.
fn marks(p: &Panel) -> Vec<(Column, Option<u32>, String)> {
    let half = |h: Option<Half>| h.map_or((None, String::new()), |h| (h.number, h.text));
    let rows = diff(p).expect("a diff").rows;
    rows.into_iter()
        .filter_map(|r| {
            let column = r.marked?;
            let (number, text) = match (r.kind, column) {
                (DiffRowKind::Line { old, new, text, .. }, _) => (new.or(old), text),
                (DiffRowKind::Pair { left, .. }, Column::Left) => half(left),
                (DiffRowKind::Pair { right, .. }, _) => half(right),
                (other, _) => panic!("{other:?} is marked"),
            };
            Some((column, number, text))
        })
        .collect()
}

fn edit_asked(out: Outcome) -> Edit {
    match out {
        Outcome::Review(Ask::Edit(to)) => to,
        other => panic!("{other:?}"),
    }
}

/// What a review must leave as it is: the index, HEAD, the refs, the files.
fn untouched(w: &World) -> Vec<Vec<u8>> {
    let dir = w.work.join(".git");
    let files = ["index", "HEAD"].map(|f| std::fs::read(dir.join(f)).unwrap());
    let mut all: Vec<Vec<u8>> = files.into();
    all.push(git(&w.work, &["for-each-ref"]).into_bytes());
    all.extend(["src/checkout.ts", "src/order.ts"].map(|f| std::fs::read(w.work.join(f)).unwrap_or_default()));
    all
}

#[test]
fn n_and_p_go_from_finding_to_finding_on_both_pages() {
    let mut w = World::new("steps");
    let (old, _) = w.start("Older");
    w.add(&old, "a", (12, 12));
    let (new, _) = w.start("Newer");
    w.add(&new, "b", (200, 200));
    w.add(&new, "c", (201, 201));
    let mut p = w.panel(1440.0);
    let mut seen = vec![selected(&p).unwrap()];
    for _ in 0..3 {
        press(&mut p, "n");
        seen.push(selected(&p).unwrap());
    }
    assert_eq!(seen, ["Finding b", "Finding c", "Finding a", "Finding a"], "over the title of a review, and no further");
    press(&mut p, "p");
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert_eq!((title(&p).as_str(), marks(&p)[0].1), ("Finding c", Some(201)));
    press(&mut p, "p");
    assert_eq!((title(&p).as_str(), marks(&p)[0].1), ("Finding b", Some(200)));
    press(&mut p, "n");
    press(&mut p, "n");
    assert_eq!((title(&p).as_str(), marks(&p)[0].1), ("Finding a", Some(12)));
    // Back on the row of the one that showed, not the one it was opened on.
    p.key(&Key::Escape, NONE);
    assert_eq!(selected(&p).as_deref(), Some("Finding a"));
}

/// The same line twice beside each other, and before and after the change:
/// only the one meant is marked, on its side, in both layouts.
#[test]
fn only_the_lines_meant_are_marked_unified_and_split() {
    let mut w = World::new("split");
    let (review, _) = w.start("Checkout");
    w.publish(&review, ("a", 1, "Why."), json!([at("src/checkout.ts", "new", 201, 201), at("src/checkout.ts", "old", 12, 12), at("src/checkout.ts", "new", 13, 13), at("src/checkout.ts", "old", 14, 14)]));
    let mut p = opened(&w);
    let row = |c, n, t: &str| vec![(c, Some(n), t.to_string())];
    assert_eq!(marks(&p), row(Column::Full, 201, "submit();"));
    let (narrow, down) = (width(&p), marked(&p)[0].2);
    press(&mut p, "d");
    assert!(width(&p) > narrow, "both sides take the whole window");
    assert_eq!(marks(&p), row(Column::Right, 201, "submit();"));
    assert!((diff(&p).unwrap().rows.iter().find(|r| r.marked.is_some()).unwrap().y - down).abs() < 60.0, "it stays about where it was");
    // Removed: on the left. And a line that did not change on the side said.
    press(&mut p, "]");
    assert_eq!(marks(&p), row(Column::Left, 12, "line 12;"));
    press(&mut p, "]");
    assert_eq!(marks(&p), row(Column::Right, 13, "line 13;"));
    press(&mut p, "]");
    assert_eq!(marks(&p), row(Column::Left, 14, "line 14;"));
    press(&mut p, "]");
    assert_eq!(marks(&p), row(Column::Left, 14, "line 14;"), "there are no more");
    press(&mut p, "d");
    assert_eq!((width(&p), marks(&p)), (narrow, row(Column::Full, 14, "line 14;")));
    press(&mut p, "[");
    press(&mut p, "[");
    assert_eq!(marks(&p), row(Column::Full, 12, "line 12;"));
    // How diffs are shown stays for the next finding.
    press(&mut p, "d");
    p.key(&Key::Escape, NONE);
    assert_eq!(width(&p), narrow, "the list does not need it");
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert_eq!(marks(&p), row(Column::Right, 201, "submit();"));
}

/// Each place leads to the editor: with the digest of its lines where the
/// file has them, and near where they were where it has not.
#[test]
fn each_place_opens_in_the_editor_at_its_lines() {
    let mut w = World::new("editor");
    git(&w.work, &["mv", "src/order.ts", "src/orders.ts"]);
    commit(&w.work, "src/orders.ts", &lines(30, &[(20, "twenty();")]).replace("line 5;\n", ""), "Rename");
    let (review, _) = w.start("Checkout");
    // By the old name and by the new one: it is one file.
    let places = json!([at("src/orders.ts", "old", 5, 5), at("src/order.ts", "new", 19, 19), in_file("src/checkout.ts", 200, 201)]);
    w.publish(&review, ("a", 1, "Why."), places);
    let before = untouched(&w);
    let mut p = opened(&w);
    let root = std::fs::canonicalize(&w.work).unwrap();

    assert_eq!(marks(&p), [(Column::Full, Some(5), "line 5;".to_string())]);
    let to = edit_asked(press(&mut p, "o"));
    assert_eq!((to.root.as_path(), to.path.as_str(), to.line, to.lines), (root.as_path(), "src/orders.ts", 5, None), "the line that took its place");
    assert_eq!(to.at, At { review: review.clone(), finding: FindingId::new(0, "a"), location: 0 });

    p.click_action(ACT_PLACE + 1);
    assert_eq!(marks(&p), [(Column::Full, Some(19), "twenty();".to_string())]);
    let to = edit_asked(p.key(&Key::Enter, NONE));
    assert_eq!((to.path.as_str(), to.lines), ("src/orders.ts", Some(Reviewed { start: 19, end: 19, digest: digest(["twenty();"]) })));

    // One of a file shows its lines here, and no diff.
    press(&mut p, "]");
    assert_eq!(page(&p).under, None);
    assert!(words(&p).contains("submit();\nsubmit();"), "{}", words(&p));
    let to = edit_asked(p.click_action(ACT_EDIT));
    assert_eq!((to.path.as_str(), to.line, to.lines), ("src/checkout.ts", 200, Some(Reviewed { start: 200, end: 201, digest: digest(["submit();", "submit();"]) })));
    assert_eq!(untouched(&w), before, "nothing was written");
}

/// What the editor says shows on the page of that place, and on no other.
#[test]
fn the_page_tells_what_the_editor_said() {
    let mut w = World::new("told");
    let (review, _) = w.start("Checkout");
    w.publish(&review, ("a", 1, "Why."), json!([at("src/checkout.ts", "new", 12, 12), at("src/checkout.ts", "new", 200, 200)]));
    let mut p = opened(&w);
    let of = |location, same| InEditor { at: At { review: review.clone(), finding: FindingId::new(0, "a"), location }, same };
    p.show_in_editor(&[of(0, true)]);
    assert!(words(&p).contains("Marked in the editor: it has the lines as reviewed."));
    p.show_in_editor(&[of(0, false)]);
    assert!(words(&p).contains("Not marked in the editor: the lines are different there."));
    p.show_in_editor(&[of(1, true)]);
    assert!(!words(&p).contains("in the editor"));
}

/// The lines moved: nothing is marked, the finding still has them as they
/// were, and the only place that has them now is offered. Only the person's
/// word moves it.
#[test]
fn lines_that_moved_are_offered_and_used_only_when_asked() {
    let mut w = World::new("moved");
    let (review, _) = w.start("Checkout");
    w.add(&review, "price", (12, 12));
    w.add(&review, "submit", (200, 200));
    let mut p = opened(&w);
    let here = At { review: review.clone(), finding: FindingId::new(0, "price"), location: 0 };
    assert!(!p.lost(&here));
    let was = std::fs::read_to_string(w.work.join("src/checkout.ts")).unwrap();
    commit(&w.work, "src/checkout.ts", &format!("first();\nsecond();\n{was}"), "Above");
    p.refresh();
    p.run_jobs();
    assert!(p.lost(&here), "an editor has to take its mark away too");
    // Only one that shows knows that: what a hidden one read is long over.
    p.toggle();
    assert!(!p.lost(&here));
    p.toggle();
    p.run_jobs();
    assert!(p.lost(&here));
    // Nor is it known once the files may be others, until they were read.
    p.refresh();
    for d in p.manual.run_all() {
        if let Some(d) = p.hub.receive(d) {
            p.deliver(d);
        }
    }
    assert!(!p.lost(&here) && !p.manual.waiting().is_empty());
    p.run_jobs();
    assert!(p.lost(&here));
    assert_eq!(page(&p).under, None);
    let said = words(&p);
    assert!(said.contains("src/checkout.ts:12 Stale") && said.contains("The same text is only at line 14 now.") && said.contains("price();"), "{said}");
    // It is opened there, but nothing is asked to be marked.
    assert_eq!(edit_asked(press(&mut p, "o")).lines, None);
    let asked = press(&mut p, "u");
    let Outcome::Review(Ask::Move(of, to)) = asked else { panic!("{asked:?}") };
    assert_eq!((&of, to.label().as_str()), (&here, "src/checkout.ts:14"));
    assert!(words(&p).contains("Stale"), "the app has not done it yet");
    let change = w.service.rebind(&of.review, &of.finding, of.location, to).unwrap();
    p.show_reviews(&w.service.reviews(), Some(&change));
    p.run_jobs();
    assert_eq!(marks(&p), [(Column::Full, Some(14), "price();".to_string())]);
    assert!(!p.lost(&here));
    // Of two places with the same text neither is a guess to make.
    press(&mut p, "n");
    let said = words(&p);
    assert!(said.contains("Finding submit") && said.contains("Stale") && !said.contains("The same text is only"), "{said}");
    assert_eq!(press(&mut p, "u"), Outcome::Handled);
}

#[test]
fn a_filter_keeps_the_finding_that_is_selected() {
    let mut w = World::new("filter");
    let (review, _) = w.start("Checkout");
    for (id, path) in [("one", "src/checkout.ts"), ("two", "src/a.ts"), ("three", "src/checkout.ts")] {
        w.publish(&review, (id, 1, "Why."), json!([at(path, "new", 12, 12)]));
    }
    let mut p = w.panel(1440.0);
    press(&mut p, "n");
    press(&mut p, "n");
    let shown = |p: &Panel| rows(p).into_iter().map(|r| r.title).collect::<Vec<_>>();
    press(&mut p, "/");
    p.paste("file:check");
    assert_eq!((shown(&p), selected(&p).as_deref()), (vec!["Finding one".to_string(), "Finding three".into()], Some("Finding three")));
    // It is left out: another is selected, until it is there again.
    p.paste(" two");
    assert!(matches!(p.view(1.0).screen.body, Body::Notice(n) if n.title == "No finding like that"));
    for _ in 0.." two".len() {
        p.key(&Key::Backspace, NONE);
    }
    assert_eq!(selected(&p).as_deref(), Some("Finding three"));
    for _ in 0.."check".len() {
        p.key(&Key::Backspace, NONE);
    }
    p.paste("a.ts");
    assert_eq!(selected(&p).as_deref(), Some("Finding two"));
    for _ in 0.."file:a.ts".len() {
        p.key(&Key::Backspace, NONE);
    }
    assert_eq!((shown(&p).len(), selected(&p).as_deref()), (3, Some("Finding three")));
    // One that arrives meanwhile moves nothing, and n keeps to the filter.
    p.paste("file:check");
    let change = w.publish(&review, ("zero", 1, "Why."), json!([at("src/checkout.ts", "new", 13, 13)]));
    w.tell(&mut p, &change);
    assert_eq!(selected(&p).as_deref(), Some("Finding three"));
    p.key(&Key::Enter, NONE);
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    press(&mut p, "p");
    assert_eq!(title(&p), "Finding one");
}

/// Five hundred findings: the rows made are those near the view, and which
/// rows there are is not worked out again for a key.
#[test]
fn hundreds_of_findings_cost_what_shows() {
    let mut w = World::new("many");
    let (review, _) = w.start("Checkout");
    w.fill(&review, 499);
    let mut p = w.panel(1440.0);
    assert_eq!(p.findings(), Some(499));
    let made = |p: &Panel| rows(p).len();
    let most = (3.0 * 900.0 / crate::ui::git::finding::ROW_H) as usize + 2;
    assert!(made(&p) > 5 && made(&p) <= most, "{} rows of {most}", made(&p));
    let start = Instant::now();
    work();
    for _ in 0..200 {
        p.key(&ch("n"), NONE);
        assert!(made(&p) <= most);
    }
    let cost = work();
    assert!(cost.lists == 0 && cost.rows <= 200 * VIEWS * most, "{cost:?} for 200 keys and views");
    // Far more than it takes, for what is not counted.
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
    assert_eq!(selected(&p).as_deref(), Some("Finding f200"));
    let change = w.add(&review, "late", (12, 12));
    w.tell(&mut p, &change);
    assert_eq!(selected(&p).as_deref(), Some("Finding f200"));
    p.key(&ch("G"), NONE);
    assert_eq!(selected(&p).as_deref(), Some("Finding late"));
    assert!(made(&p) <= most);
}

/// Dismissing asks first, is the app's to do, and leaves nothing here.
#[test]
fn a_dismissed_review_is_gone_from_the_panel() {
    let mut w = World::new("dismiss");
    let (first, _) = w.start("First");
    w.add(&first, "a", (12, 12));
    let (second, _) = w.start("Second");
    w.add(&second, "b", (200, 200));
    let mut p = opened(&w);
    let cmd = Mods { cmd: true, ..NONE };
    p.key(&ch("X"), NONE);
    assert!(p.view(1.0).dialog.is_some());
    p.key(&Key::Escape, NONE);
    assert!(p.view(1.0).dialog.is_none() && title(&p) == "Finding b");
    p.key(&ch("X"), NONE);
    assert_eq!(p.key(&Key::Backspace, cmd), Outcome::Review(Ask::Dismiss(second.clone())));
    let change = w.service.dismiss(&second).unwrap();
    w.tell(&mut p, &change);
    assert_eq!(rows(&p).iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["Finding a"], "back on the list");
    // From the title of a review, which the pointer finds. The button is of
    // that review and the key of the one selected in, so it names none; and
    // it is not called what the person says of a finding.
    let Body::Window(l) = p.view(1.0).screen.body else { panic!() };
    let head = l.rows.into_iter().find_map(|r| if let RowView::InCard { row, .. } = r && let RowView::Finding(Line::Head(h)) = *row { h.button } else { None });
    assert_eq!(head.map(|b| (b.button.label, b.button.keys)), Some(("Remove review".to_string(), None)));
    assert_eq!(p.click_item(rows::code(&first)), Outcome::Handled);
    assert_eq!(p.key(&Key::Backspace, cmd), Outcome::Review(Ask::Dismiss(first.clone())));
    let change = w.service.dismiss(&first).unwrap();
    w.tell(&mut p, &change);
    assert!(matches!(p.view(1.0).screen.body, Body::Notice(n) if n.title == "No reviews yet"));
    assert!(!p.lost(&At { review: first, finding: FindingId::new(0, "a"), location: 0 }));
}

/// A review says which terminal it was started in, by the name its tab has now,
/// and a click on that asks to go there.
#[test]
fn a_review_says_which_terminal_it_is_from() {
    let mut w = World::new("terminal");
    let (first, _) = w.start("First");
    let (second, _) = w.start("Second");
    let mut p = w.panel(1440.0);
    let from = |p: &Panel| -> Vec<(String, Option<(String, bool)>)> {
        let Body::Window(l) = p.view(1.0).screen.body else { panic!() };
        let head = |r| if let RowView::InCard { row, .. } = r && let RowView::Finding(Line::Head(h)) = *row { Some((h.title, h.from.map(|(from, code)| (from, code.is_some())))) } else { None };
        l.rows.into_iter().filter_map(head).collect()
    };
    let is = |from: &str, leads: bool| Some((from.to_string(), leads));
    assert_eq!(from(&p), [("Second".into(), None), ("First".into(), None)], "it is not known of one from before");
    let of = |review: &ReviewId, tab: Option<&str>| Terminal { review: review.clone(), tab: tab.map(String::from) };
    assert!(p.show_terminals(vec![of(&first, Some("api")), of(&second, None)]));
    assert_eq!(from(&p), [("Second".into(), is("its terminal is closed", false)), ("First".into(), is("in api", true))]);
    assert_eq!(p.click_item(rows::terminal_code(&first)), Outcome::Review(Ask::Terminal(first.clone())));
    assert!(p.show_terminals(vec![of(&first, Some("release"))]) && !p.show_terminals(vec![of(&first, Some("release"))]));
    assert_eq!(from(&p), [("Second".into(), None), ("First".into(), is("in release", true))]);
}

/// What is staged, what is not, a commit, and a pull request, each against
/// what it is compared with, and each found again after it changed.
#[test]
fn each_comparison_shows_its_own_lines() {
    let mut w = World::new("comparisons");
    let file = |changes: &[(u32, &str)]| {
        let mut all = vec![(12, "price();"), (200, "submit();"), (201, "submit();")];
        all.extend_from_slice(changes);
        lines(300, &all)
    };
    let path = w.work.join("src/checkout.ts");
    std::fs::write(&path, file(&[(100, "staged();")])).unwrap();
    git(&w.work, &["add", "src/checkout.ts"]);
    std::fs::write(&path, file(&[(100, "staged();"), (150, "working();")])).unwrap();
    let begin = |w: &mut World, id: &str, what: &What, place: Value| {
        let (review, _) = w.start_on(id, what);
        w.publish(&review, (id, 1, "Why."), json!([place]));
    };
    begin(&mut w, "commit", &What::Commit("HEAD".into()), at("src/checkout.ts", "old", 200, 200));
    begin(&mut w, "working", &What::Working, at("src/checkout.ts", "new", 150, 150));
    begin(&mut w, "staged", &What::Staged, at("src/checkout.ts", "new", 100, 100));
    let before = untouched(&w);
    let mut p = opened(&w);
    for (id, line, text) in [("staged", 100, "staged();"), ("working", 150, "working();"), ("commit", 200, "line 200;")] {
        assert_eq!((title(&p), marks(&p)), (format!("Finding {id}"), vec![(Column::Full, Some(line), text.to_string())]));
        press(&mut p, "n");
    }
    assert_eq!(untouched(&w), before, "a review only reads");
    // Neither change is there any more; the commit is what it is.
    git(&w.work, &["reset", "-q", "--hard"]);
    p.refresh();
    p.run_jobs();
    p.key(&Key::Escape, NONE);
    p.run_jobs();
    let states: Vec<_> = rows(&p).into_iter().map(|r| r.state.into_iter().next().map(|s| s.0)).collect();
    assert_eq!(states, [Some("Stale".into()), Some("Stale".into()), None]);
}

/// The commits of a pull request are asked for, and nothing else of GitHub.
#[test]
fn a_pull_request_follows_its_head() {
    let mut w = World::new("pull");
    let gh = Temp::new("findings-pull");
    let work = w.work.clone();
    let sha = |rev: &str| git(&work, &["rev-parse", rev]).trim().to_string();
    let (base, head) = (sha("main"), sha("feat"));
    let answer = |head: &str| {
        let ends = json!({"baseRefName": "main", "baseRefOid": base, "headRefName": "feat", "headRefOid": head});
        std::fs::write(gh.0.join("response"), json!({"data": {"repository": {"pullRequest": ends}}}).to_string()).unwrap();
    };
    let ends = PrEnds { base: "main".into(), base_sha: base.clone(), head: "feat".into(), head_sha: head.clone() };
    let (review, _) = w.start_on("Pull", &What::Pull(418, ends));
    w.add(&review, "a", (12, 12));
    let mut p = w.panel(1440.0);
    let program = fake_gh(&gh, "");
    answer(&head);
    p.env.github.set_ready(handle(program), "you-dev");
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert_eq!(marks(&p), [(Column::Full, Some(12), "price();".to_string())]);
    // Pushed to, and fetched: other lines are there now.
    let was = std::fs::read_to_string(w.work.join("src/checkout.ts")).unwrap();
    commit(&w.work, "src/checkout.ts", &format!("first();\n{was}"), "Push");
    answer(sha("feat").as_str());
    press(&mut p, "r");
    assert!(words(&p).contains("Stale") && page(&p).under.is_none(), "{}", words(&p));
    // What it compares now is asked beside the diff, which does not wait for
    // the answer: what is known shows until that is here.
    git(&w.work, &["reset", "-q", "--hard", &head]);
    let mut p = w.panel(1440.0);
    p.env.github.set_ready(handle(gh.0.join("gh")), "you-dev");
    p.key(&Key::Enter, NONE);
    let waiting = p.manual.waiting();
    assert!(waiting.contains(&(DIFF, "review_check")) && waiting.contains(&(PULL_LANE, "review_ends")), "{waiting:?}");
    let take = |p: &mut Panel, all: Vec<Done>| {
        for d in all {
            if let Some(d) = p.hub.receive(d) {
                p.deliver(d);
            }
        }
    };
    // All but the answer of GitHub, which is held back.
    let quick = |p: &mut Panel| {
        let mut slow = Vec::new();
        loop {
            let (late, now): (Vec<_>, Vec<_>) = p.manual.run_all().into_iter().partition(|d| d.lane == PULL_LANE);
            slow.extend(late);
            if now.is_empty() {
                return slow;
            }
            take(p, now);
        }
    };
    let slow = quick(&mut p);
    assert_eq!(marks(&p), [(Column::Full, Some(12), "price();".to_string())]);
    take(&mut p, slow);
    assert!(p.manual.waiting().contains(&(DIFF, "review_check")), "it was pushed to");
    p.run_jobs();
    assert!(words(&p).contains("Stale"), "{}", words(&p));
    // Asked again for the same, nothing is read again.
    answer(&head);
    let mut p = w.panel(1440.0);
    p.env.github.set_ready(handle(gh.0.join("gh")), "you-dev");
    p.key(&Key::Enter, NONE);
    let slow = quick(&mut p);
    assert_eq!(slow.len(), 1);
    take(&mut p, slow);
    assert!(!p.manual.waiting().iter().any(|(lane, _)| *lane == DIFF), "{:?}", p.manual.waiting());
    assert_eq!(marks(&p).len(), 1);
    let asked = std::fs::read_to_string(gh.0.join("args")).unwrap();
    assert!(asked.lines().count() > 0 && !asked.contains("mutation") && !asked.to_lowercase().contains("post"), "{asked}");
}

/// The diff over a finding is not one that Pilot points at: with Pilot open
/// a click there is the page's own, and what is marked stays.
#[test]
fn pilot_takes_no_click_on_the_page_of_a_finding() {
    let mut w = World::new("pilot");
    let (id, _) = w.start("Checkout");
    w.add(&id, "twice", (200, 201));
    let p = Watched::new(opened(&w));
    let before = marks(&p);
    assert_eq!(before.len(), 2);
    let scale = 2.0;
    let window = InWindow { panel: &p, size: (1440.0 * scale, 900.0 * scale), scale };
    assert!(window.shown().is_none());
    let l = layout_under(&p, Hit::None, Some(&PilotView::default()));
    let of_panel: Vec<_> = l.hits.iter().filter(|(_, h)| matches!(h, Hit::Git | Hit::GitAction(_) | Hit::GitLink(_))).collect();
    assert!(of_panel.len() > 3, "{of_panel:?}");
    for (r, hit) in of_panel {
        assert!(!window.is_on_diff(*hit, (r.x + r.w / 2.0, r.y + r.h / 2.0)), "{hit:?}");
    }
    assert_eq!(marks(&p), before);
}

/// ⌘[ from the editor: the page as it was left, whatever was looked at since.
#[test]
fn a_spot_is_come_back_to_as_it_was() {
    let mut w = World::new("spot");
    let (review, _) = w.start("Checkout");
    for i in 0..40 {
        w.publish(&review, (&format!("f{i}"), 1, "Why."), json!([in_file("src/order.ts", 1, 2), at("src/checkout.ts", "new", 200, 201)]));
    }
    let mut p = w.panel(1440.0);
    for _ in 0..30 {
        p.key(&ch("n"), NONE);
    }
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    press(&mut p, "]");
    p.scroll(37.0);
    let (view, spot) = (page(&p), p.spot());
    assert_eq!(marks(&p).len(), 2);
    // The editor has the keys, and the person went elsewhere in the panel.
    p.let_go(true);
    p.go(Section::Commits);
    p.run_jobs();
    p.toggle();
    p.return_to(&spot);
    p.run_jobs();
    assert!(p.open && p.focused && p.section() == Section::Review);
    assert_eq!(page(&p), view);
    // With another repository shown there is no such page, until the panel is
    // back with this one.
    p.follow(Some(&w.top), None);
    assert!(!p.has(&spot) && spot.place() == w.work.file_name().unwrap().to_str().unwrap());
    p.follow(Some(&w.work), None);
    assert!(p.has(&spot));
    p.return_to(&spot);
    p.run_jobs();
    assert_eq!(page(&p), view);
    // What was opened over the page is not over it when it is back.
    p.key(&ch("X"), NONE);
    p.return_to(&spot);
    assert!(p.view(1.0).dialog.is_none());
    p.key(&ch("?"), NONE);
    p.return_to(&spot);
    p.run_jobs();
    assert!(p.sheet.is_none());
    assert_eq!(page(&p), view);
    p.key(&Key::Escape, NONE);
    assert_eq!(selected(&p).as_deref(), Some("Finding f30"));
    // From the list, with both sides of a diff in the whole window between.
    let (top, spot, wide) = (top_of(&p), p.spot(), width(&p));
    p.key(&Key::Enter, NONE);
    press(&mut p, "d");
    p.return_to(&spot);
    p.run_jobs();
    assert_eq!((selected(&p).as_deref(), top_of(&p), width(&p)), (Some("Finding f30"), top, wide));
    // The finding is gone by then: so its page says.
    p.key(&Key::Enter, NONE);
    let spot = p.spot();
    p.key(&Key::Escape, NONE);
    let change = w.service.dismiss(&review).unwrap();
    w.tell(&mut p, &change);
    p.return_to(&spot);
    p.run_jobs();
    assert!(matches!(p.view(1.0).screen.body, Body::Notice(n) if n.title == "This finding is gone"));
}
