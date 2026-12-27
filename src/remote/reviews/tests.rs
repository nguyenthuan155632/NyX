use nyx_remote::{FindingSide, FindingStatus, LineKind, ReviewState, Severity};
use nyx_review::Status;

use super::*;
use crate::gitpanel::branches::tests::commit;
use crate::gitpanel::findings::tests::{World, lines};
use crate::remote::repos::Repos;

fn known(w: &World, times: &Times) -> Known {
    Known { reviews: w.service.reviews(), times: times.clone(), left: HashSet::new(), panes: HashMap::new(), dirs: vec![w.work.clone()] }
}

fn texts(lines: &FindingLines) -> Vec<(LineKind, Option<u32>, &str)> {
    lines.hunk.lines.iter().map(|line| (line.kind, line.new, line.text.as_str())).collect()
}

#[test]
fn a_review_is_told_with_its_findings() {
    let mut w = World::new("remote-told");
    let (review, _) = w.start("Checkout");
    w.add(&review, "f1", (12, 12));
    w.start("Another");
    let mut times = Times::default();
    times.see(&w.service.reviews(), 100);
    let known = known(&w, &times);
    let repos = Repos::default().ids(&known.dirs);
    let list = Checks::default().list(&known, &repos);
    assert_eq!(list.iter().map(|review| review.title.as_str()).collect::<Vec<_>>(), ["Another", "Checkout"], "the newest first");
    let told = &list[1];
    assert_eq!((told.subject.as_str(), told.state, told.at, told.repo.as_ref()), ("feat against main", ReviewState::Running, 100, repos.first()));
    assert_eq!(told.reviewers, ["tester"]);
    let finding = &told.findings[0];
    assert_eq!((finding.id.as_str(), finding.reviewer.as_str(), finding.severity), ("r_1:0/f1", "tester", Severity::High));
    assert_eq!((finding.path.as_str(), finding.start, finding.end, finding.side), ("src/checkout.ts", 12, 12, FindingSide::New));
    assert_eq!(finding.text, "One checkout creates `two` orders.\n\nTwo POST requests.");
    assert_eq!((finding.status, finding.stale, &finding.repair, &finding.check), (FindingStatus::Open, false, &None, &None));

    // Its terminal is closed, and so is the tab of the repository.
    let left = Known { left: HashSet::from([review]), ..known };
    let told = &Checks::default().list(&left, &[])[1];
    assert_eq!((told.state, &told.repo), (ReviewState::Stopped, &None));
}

#[test]
fn what_became_of_a_finding_is_told_with_when() {
    let mut w = World::new("remote-became");
    let (review, _) = w.start("Checkout");
    w.add(&review, "f1", (12, 12));
    let mut times = Times::default();
    times.see(&w.service.reviews(), 100);
    let (_, id) = named("r_1:0/f1").unwrap();
    w.service.say(&review, std::slice::from_ref(&id), Status::Resolved, None).unwrap();
    times.see(&w.service.reviews(), 200);
    times.see(&w.service.reviews(), 250);
    w.service.checked(&review, &[id], Some(false)).unwrap();
    times.see(&w.service.reviews(), 300);
    let told = Checks::default().list(&known(&w, &times), &[]).remove(0);
    assert_eq!(told.at, 300);
    let finding = &told.findings[0];
    let repair = finding.repair.as_ref().unwrap();
    assert_eq!((finding.status, repair.by.as_str(), repair.at), (FindingStatus::Resolved, "person", 200));
    assert_eq!(finding.check.as_ref().map(|check| check.passed), Some(false));
}

#[test]
fn lines_are_shown_as_they_are_and_when_stale_as_they_were() {
    let mut w = World::new("remote-lines");
    let (review, _) = w.start("Checkout");
    w.add(&review, "f1", (12, 12));
    let checks = Checks::default();
    let known = known(&w, &Times::default());
    let fresh = checks.lines(&known, "r_1:0/f1", false).unwrap();
    assert!(!fresh.stale);
    assert_eq!((fresh.hunk.old_start, fresh.hunk.new_start), (10, 10));
    assert_eq!(texts(&fresh)[2..4], [(LineKind::Removed, None, "line 12;"), (LineKind::Added, Some(12), "price();")]);

    commit(&w.work, "src/checkout.ts", &lines(300, &[(12, "other();"), (200, "submit();"), (201, "submit();")]), "Change it");
    assert!(!checks.list(&known, &[])[0].findings[0].stale, "nobody said that the files are others");
    checks.again();
    assert!(checks.list(&known, &[])[0].findings[0].stale);
    let then = checks.lines(&known, "r_1:0/f1", false).unwrap();
    assert_eq!((then.stale, texts(&then)), (true, vec![(LineKind::Context, Some(12), "price();")]));
    let now = checks.lines(&known, "r_1:0/f1", true).unwrap();
    assert!(!now.stale && texts(&now).contains(&(LineKind::Added, Some(12), "other();")), "{now:?}");
}

#[test]
fn lines_of_a_file_have_a_few_around_them() {
    let mut w = World::new("remote-file");
    let (review, _) = w.start("Checkout");
    w.publish(&review, ("f1", 1, "Why."), serde_json::json!([{"kind": "file", "path": "src/order.ts", "start": 2, "end": 2}]));
    let shown = Checks::default().lines(&known(&w, &Times::default()), "r_1:0/f1", false).unwrap();
    assert_eq!(texts(&shown).iter().map(|line| line.1.unwrap()).collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
    assert_eq!(shown.hunk.lines[1].text, "line 2;");
}

#[test]
fn the_request_to_repair_is_the_one_of_the_panel() {
    let mut w = World::new("remote-repair");
    let (review, _) = w.start("Checkout");
    w.add(&review, "f1", (12, 12));
    w.add(&review, "f2", (200, 201));
    let known = known(&w, &Times::default());
    let checks = Checks::default();
    let text = checks.repair_text(&known, &["r_1:0/f2".into(), "r_1:0/f1".into()]).unwrap();
    assert!(text.find("Finding f2").unwrap() < text.find("Finding f1").unwrap() && text.contains("submit();"), "{text}");
    for gone in ["r_1:0/f3", "r_9:0/f1", "r_1", "", "r_1:x"] {
        assert_eq!(checks.repair_text(&known, &["r_1:0/f1".into(), gone.into()]), Err(GONE.into()), "{gone}");
        assert_eq!(checks.lines(&known, gone, false), Err(GONE.into()));
    }
}
