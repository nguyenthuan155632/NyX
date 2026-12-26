//! Who may do what to a review, and what is left of it after.

use super::*;
use crate::anchor::Anchor;
use crate::finding::Side;
use crate::finding::tests::CHECKOUT;

pub(crate) const ME: Pane = Pane { pid: 7, pane: 1 };
const OTHER: Pane = Pane { pid: 7, pane: 2 };

pub(crate) fn new() -> NewReview {
    NewReview {
        root: "/work/shop".into(),
        title: "Checkout review".into(),
        agent: Some("reviewer".into()),
        comparison: Comparison::Working,
        snapshot: Snapshot::default(),
        origin: Origin::Agent,
    }
}

/// The finding of the documentation as `id` at `sequence`, with no place.
pub(crate) fn finding(id: &str, sequence: u64, title: &str) -> (Finding, Vec<Binding>) {
    let f = Finding { id: id.into(), sequence, title: title.into(), ..Finding::parse(CHECKOUT.as_bytes()).unwrap() };
    let bindings = f.locations.iter().map(|_| Binding::Unavailable { reason: "no such file".into() }).collect();
    (f, bindings)
}

fn add(s: &mut Store, pane: Pane, id: &ReviewId, (f, b): (Finding, Vec<Binding>)) -> Result<Published, Refusal> {
    s.publish(pane, id, f, b).map(|(_, published)| published)
}

#[test]
fn a_finding_is_there_once_and_only_goes_forwards() {
    let mut s = Store::default();
    let id = s.start(ME, new()).unwrap();
    assert_eq!(id.to_string(), "r_1");
    assert_eq!(add(&mut s, ME, &id, finding("a", 2, "First")), Ok(Published::Added));
    assert_eq!(add(&mut s, ME, &id, finding("b", 1, "Second")), Ok(Published::Added));
    assert_eq!(add(&mut s, ME, &id, finding("a", 2, "First")), Ok(Published::Unchanged));
    let shown = s.reviews();
    assert_eq!(add(&mut s, ME, &id, finding("a", 3, "Better")), Ok(Published::Updated));
    for (got, title) in [(2, "First"), (1, "Older"), (3, "Other words")] {
        assert_eq!(add(&mut s, ME, &id, finding("a", got, title)), Err(Refusal::OutOfOrder { finding: "a".into(), have: 3, got }), "{title}");
    }
    let titles = |r: &Review| r.items.iter().map(|i| i.finding.title.clone()).collect::<Vec<_>>();
    assert_eq!(titles(s.get(&id).unwrap()), ["Better", "Second"], "in the order they first came");
    assert_eq!(titles(&shown[0]), ["First", "Second"], "who holds the reviews keeps what it has");
}

#[test]
fn only_who_started_a_review_adds_to_it_and_only_until_it_is_finished() {
    let mut s = Store::default();
    let id = s.start(ME, new()).unwrap();
    for pane in [OTHER, Pane { pid: 8, ..ME }] {
        assert_eq!(add(&mut s, pane, &id, finding("a", 1, "A")), Err(Refusal::NotYours(id.clone())));
        assert_eq!(s.finish(pane, &id), Err(Refusal::NotYours(id.clone())));
    }
    add(&mut s, ME, &id, finding("a", 1, "A")).unwrap();
    assert_eq!(s.finish(ME, &id), Ok(1));
    assert_eq!(add(&mut s, ME, &id, finding("a", 2, "A")), Err(Refusal::Finished(id.clone())));
    assert_eq!(s.finish(ME, &id), Err(Refusal::Finished(id.clone())));
    assert_eq!(s.get(&id).unwrap().items.len(), 1, "it can still be read");
    let none = ReviewId::parse("r_9").unwrap();
    assert_eq!(add(&mut s, ME, &none, finding("a", 1, "A")), Err(Refusal::NoReview(none)));
}

#[test]
fn what_comes_in_is_checked_again() {
    let mut s = Store::default();
    let mut start = |change: &dyn Fn(&mut NewReview)| {
        let mut n = new();
        change(&mut n);
        s.start(ME, n).unwrap_err().to_string()
    };
    assert!(start(&|n| n.root = "work".into()).contains("absolute"));
    assert!(start(&|n| n.title = "\u{1b}]0;x".into()).contains("control character"));
    assert!(start(&|n| n.agent = Some("a\nb".into())).contains("one line"));
    assert!(start(&|n| n.comparison = Comparison::Branch { base: "main".into() }).contains("needs its base"));
    assert!(start(&|n| n.snapshot.head = Some("--output=x".into())).contains("not a commit"));
    let id = s.start(ME, new()).unwrap();
    let (mut f, b) = finding("a", 1, "A");
    assert!(add(&mut s, ME, &id, (f.clone(), Vec::new())).unwrap_err().to_string().contains("binding"));
    f.locations[0] = crate::Location::File { path: "../x".into(), start: 1, end: 1 };
    assert!(add(&mut s, ME, &id, (f, b)).unwrap_err().to_string().contains(".."));
    assert!(s.get(&id).unwrap().items.is_empty());
}

/// Let `name` into `id`, and what it sends with, from another pane.
fn join(s: &mut Store, id: &ReviewId, name: &str) -> Sender {
    let token = s.contributor(ME, id, Reviewer { name: Some(name.into()), role: None }).unwrap();
    Sender { pane: OTHER, token: Some(token) }
}

#[test]
fn a_contributor_adds_with_its_token_from_any_pane_and_has_its_own_ids() {
    let mut s = Store::default();
    let id = s.start(ME, new()).unwrap();
    let perf = join(&mut s, &id, "perf");
    let mut publish = |from: &Sender, sequence, title: &str| {
        let (f, b) = finding("a", sequence, title);
        s.publish(from.clone(), &id, f, b)
    };
    let (mine, theirs) = (FindingId::new(0, "a"), FindingId::new(1, "a"));
    assert_eq!(publish(&ME.into(), 5, "Mine"), Ok((mine.clone(), Published::Added)));
    assert_eq!(publish(&perf, 1, "Theirs"), Ok((theirs.clone(), Published::Added)), "a sequence of its own too");
    assert_eq!(publish(&Sender { pane: ME, ..perf.clone() }, 2, "Theirs still"), Ok((theirs.clone(), Published::Updated)), "the token says who");
    let wrong = Sender { pane: ME, token: Some(Token::given("c_0")) };
    assert_eq!(publish(&wrong, 9, "Whose"), Err(Refusal::NoContributor(id.clone())), "also from the pane that started it");
    let review = s.get(&id).unwrap();
    assert_eq!((review.item(&mine).unwrap().finding.title.as_str(), review.item(&theirs).unwrap().finding.title.as_str()), ("Mine", "Theirs still"));
    assert_eq!((review.agent(&review.items[0]), review.agent(&review.items[1])), (Some("reviewer"), Some("perf")));
    // Only who started it lets others in, finishes it or dismisses it.
    assert_eq!(s.contributor(perf.clone(), &id, Reviewer { name: Some("x".into()), role: None }), Err(Refusal::NotYours(id.clone())));
    assert_eq!((s.finish(perf.clone(), &id), s.dismiss(perf.clone(), &id)), (Err(Refusal::NotYours(id.clone())), Err(Refusal::NotYours(id.clone()))));
    // And a token is of one review only.
    let other = s.start(ME, new()).unwrap();
    let (f, b) = finding("a", 1, "A");
    assert_eq!(s.publish(perf.clone(), &other, f.clone(), b.clone()), Err(Refusal::NoContributor(other)));
    s.finish(ME, &id).unwrap();
    assert_eq!(s.publish(perf, &id, f, b), Err(Refusal::Finished(id.clone())));
    assert_eq!(s.contributor(ME, &id, Reviewer { name: Some("late".into()), role: None }), Err(Refusal::Finished(id)));
}

#[test]
fn contributors_are_told_apart_by_name_and_are_only_so_many() {
    let mut s = Store::default();
    let id = s.start(ME, new()).unwrap();
    let mut join = |name: Option<&str>| s.contributor(ME, &id, Reviewer { name: name.map(Into::into), role: None }).map(|_| ()).map_err(|e| e.to_string());
    join(Some("perf")).unwrap();
    for (name, why) in [(Some("PERF"), "a reviewer called PERF already"), (Some("reviewer"), "already"), (Some("person"), "the person at the screen"), (None, "needs a name"), (Some("a\nb"), "one line")] {
        assert!(join(name).unwrap_err().contains(why), "{name:?}");
    }
    for i in 1..MAX_CONTRIBUTORS {
        join(Some(&format!("c{i}"))).unwrap();
    }
    assert!(join(Some("more")).unwrap_err().contains("16 contributors, which is the most"));
    assert_eq!(s.get(&id).unwrap().reviewers.len(), MAX_CONTRIBUTORS + 1);
}

#[test]
fn a_name_and_an_id_are_one_finding_or_a_question() {
    let mut s = Store::default();
    let id = s.start(ME, new()).unwrap();
    let (a, b) = (join(&mut s, &id, "a/b"), join(&mut s, &id, "c"));
    for (from, name) in [(Sender::from(ME), "x"), (a.clone(), "x"), (a, "y"), (b.clone(), "y"), (b, "z")] {
        let (f, bindings) = finding(name, 1, name);
        s.publish(from, &id, f, bindings).unwrap();
    }
    let review = s.get(&id).unwrap();
    let names: Vec<String> = review.items.iter().map(|i| review.reference(i)).collect();
    assert_eq!(names, ["x", "a/b/x", "a/b/y", "c/y", "c/z"]);
    for (i, name) in names.iter().enumerate() {
        assert_eq!(review.named(name, 0), Ok(i));
    }
    assert_eq!((review.named("x", 1), review.named("reviewer/x", 1), review.named("C/z", 0), review.named("z", 0)), (Ok(1), Ok(0), Ok(4), Ok(4)));
    assert_eq!(review.named("y", 0).unwrap_err(), "several reviewers have a finding y: say which, as in a/b/y or c/y");
    assert_eq!(review.named("c/x", 0).unwrap_err(), "r_1 has no finding c/x");
}

#[test]
fn who_says_what_of_a_finding() {
    let mut s = Store::default();
    let id = s.start(ME, new()).unwrap();
    let perf = join(&mut s, &id, "perf");
    let me = Sender::from(ME);
    for (from, name) in [(&me, "mine"), (&perf, "theirs")] {
        let (f, b) = finding(name, 1, name);
        s.publish(from.clone(), &id, f, b).unwrap();
    }
    s.finish(ME, &id).unwrap();
    let stand = |s: &mut Store, from: &Sender, name: &str, status, to: Option<&str>| s.stand(from.clone(), &id, name, (status, to.map(Into::into), Some("why".into()))).map(|_| ());
    // After it is finished too: its own, and for who started it all.
    stand(&mut s, &perf, "theirs", Status::Resolved, None).unwrap();
    stand(&mut s, &me, "theirs", Status::Assigned, Some("Kim")).unwrap();
    let standing = |s: &Store, i: usize| s.get(&id).unwrap().items[i].standing.clone();
    assert_eq!(standing(&s, 1), Standing { status: Status::Assigned, to: Some("Kim".into()), by: Some(By::Reviewer(0)), note: Some("why".into()) });
    assert_eq!(stand(&mut s, &perf, "mine", Status::Resolved, None), Err(Refusal::NotTheirs("mine".into())));
    assert_eq!(s.verify(perf.clone(), &id, "mine", (true, None)), Err(Refusal::NotTheirs("mine".into())));
    assert_eq!(stand(&mut s, &Sender::from(OTHER), "mine", Status::Resolved, None), Err(Refusal::NotYours(id.clone())));
    for status in [Status::Dismissed, Status::Acknowledged] {
        assert_eq!(stand(&mut s, &me, "mine", status, None), Err(Refusal::PersonOnly(status)));
    }
    assert!(stand(&mut s, &me, "mine", Status::Assigned, None).unwrap_err().to_string().contains("whom it is assigned to is not said"));
    assert!(stand(&mut s, &me, "mine", Status::Resolved, Some("Kim")).unwrap_err().to_string().contains("only assigned is"));
    assert!(standing(&s, 0).is_default(), "none of that did anything");

    // What the person said is theirs to take back.
    let mine = [FindingId::new(0, "mine")];
    s.say(&id, &mine, Status::Dismissed, None).unwrap();
    for status in [Status::Open, Status::Resolved] {
        assert_eq!(stand(&mut s, &me, "mine", status, None), Err(Refusal::Said { finding: "mine".into(), status: Status::Dismissed }));
    }
    s.say(&id, &mine, Status::Resolved, None).unwrap();
    assert!(stand(&mut s, &me, "mine", Status::Assigned, Some("Kim")).is_err());
    s.say(&id, &mine, Status::Acknowledged, None).unwrap();
    assert!(stand(&mut s, &me, "mine", Status::Open, None).is_err());
    stand(&mut s, &me, "mine", Status::Resolved, None).unwrap();
    stand(&mut s, &me, "mine", Status::Open, None).unwrap();
    assert!(s.say(&id, &[mine[0].clone(), FindingId::new(4, "mine")], Status::Resolved, None).is_err());
    assert_eq!(standing(&s, 0).status, Status::Open, "all of them or none");
}

#[test]
fn a_check_is_apart_from_the_status_and_of_the_finding_as_it_was() {
    let mut s = Store::default();
    let id = s.start(ME, new()).unwrap();
    let (f, b) = finding("a", 1, "A");
    s.publish(ME, &id, f, b).unwrap();
    let a = [FindingId::new(0, "a")];
    let now = |s: &Store| {
        let item = &s.get(&id).unwrap().items[0];
        (item.status(), item.verification.as_ref().map(|v| (v.passed, v.by)))
    };
    s.verify(ME, &id, "a", (false, Some("still".into()))).unwrap();
    assert_eq!(now(&s), (Status::Open, Some((false, By::Reviewer(0)))), "it says nothing of the status");
    s.stand(ME, &id, "a", (Status::Resolved, None, None)).unwrap();
    assert_eq!(now(&s), (Status::Resolved, None), "the check that failed was of the code before");
    s.checked(&id, &a, Some(true)).unwrap();
    assert_eq!(now(&s), (Status::Resolved, Some((true, By::Person))));
    s.set_apart(&id, &a, true).unwrap();
    // Said in other words, it is not what was checked.
    let (f, b) = finding("a", 2, "B");
    s.publish(ME, &id, f, b).unwrap();
    assert_eq!((now(&s), s.get(&id).unwrap().items[0].apart), ((Status::Resolved, None), true));
    s.checked(&id, &a, Some(true)).unwrap();
    s.say(&id, &a, Status::Open, None).unwrap();
    assert_eq!(now(&s), (Status::Open, None));
}

#[test]
fn only_a_review_of_a_file_takes_what_was_said_elsewhere() {
    let mut s = Store::default();
    let (f, b) = finding("a", 1, "A");
    let mut item = Item::new(f, b, 1);
    item.standing = Standing { status: Status::Dismissed, by: Some(By::Person), ..Standing::default() };
    let id = s.start(ME, new()).unwrap();
    join(&mut s, &id, "perf");
    assert!(s.import(ME, &id, item.clone()).unwrap_err().to_string().contains("not imported"));
    let id = s.start(ME, NewReview { origin: Origin::Import, ..new() }).unwrap();
    assert!(s.import(ME, &id, item.clone()).unwrap_err().to_string().contains("not among those of the review"));
    let perf = join(&mut s, &id, "perf");
    assert_eq!(s.import(perf, &id, item.clone()), Err(Refusal::NotYours(id.clone())));
    s.import(ME, &id, item.clone()).unwrap();
    assert_eq!(*s.get(&id).unwrap().items[0], item);
}

/// A finding with one location of a diff and one of a file, both bound.
fn placed() -> (Finding, Vec<Binding>) {
    let mut f = finding("a", 1, "A").0;
    f.locations = vec![crate::Location::Diff { path: "a.rs".into(), side: Side::New, start: 3, end: 4 }, crate::Location::File { path: "b.rs".into(), start: 1, end: 1 }];
    let paths = (Some("a.rs".into()), Some("a.rs".into()));
    (f, vec![Binding::Bound(Anchor::new(paths, &["one", "two"])), Binding::Unavailable { reason: "no such file".into() }])
}

#[test]
fn a_new_place_is_the_persons_and_the_agents_stays() {
    let mut s = Store::default();
    let id = s.start(ME, new()).unwrap();
    let (f, b) = placed();
    s.publish(ME, &id, f.clone(), b.clone()).unwrap();
    s.finish(ME, &id).unwrap();
    let a = FindingId::new(0, "a");
    let at = |start, end| crate::Location::Diff { path: "a.rs".into(), side: Side::New, start, end };
    s.rebind(&id, &a, 0, at(7, 8)).unwrap();
    s.rebind(&id, &a, 0, at(9, 10)).unwrap();
    let item = Arc::clone(&s.get(&id).unwrap().items[0]);
    assert_eq!((item.location(0), &item.finding, &item.bindings, item.moved.len()), (Some(&at(9, 10)), &f, &b, 1));
    assert_eq!(item.primary().unwrap().0, &at(9, 10));
    assert_eq!(s.get(&id).unwrap().target(&item, 0, &crate::Resolution::Stale).unwrap().start, 9);
    // The same lines in the file, where the diff does not show them.
    s.rebind(&id, &a, 0, crate::Location::File { path: "a.rs".into(), start: 9, end: 10 }).unwrap();
    for (i, to, why) in [
        (0, at(7, 9), "not one of the same lines"),
        (0, crate::Location::Diff { path: "a.rs".into(), side: Side::Old, start: 3, end: 4 }, "not one of the same lines"),
        (0, crate::Location::File { path: "../a.rs".into(), start: 3, end: 4 }, ".."),
        (1, crate::Location::File { path: "b.rs".into(), start: 2, end: 2 }, "never had lines"),
        (2, at(1, 2), "no such location"),
    ] {
        let err = s.rebind(&id, &a, i, to).unwrap_err().to_string();
        assert!(err.contains(why), "{err}");
    }
    assert!(s.rebind(&id, &FindingId::new(0, "b"), 0, at(7, 8)).is_err());
    // Its own place takes it back.
    s.rebind(&id, &a, 0, at(3, 4)).unwrap();
    assert!(s.get(&id).unwrap().items[0].moved.is_empty());
}

#[test]
fn a_dismissed_review_is_gone_with_all_it_held() {
    let mut s = Store::default();
    let (a, b) = (s.start(ME, new()).unwrap(), s.start(OTHER, new()).unwrap());
    s.finish(ME, &a).unwrap();
    assert_eq!(s.dismiss(OTHER, &a), Err(Refusal::NotYours(a.clone())));
    let held = Arc::downgrade(s.get(&a).unwrap());
    assert_eq!(s.dismiss(ME, &a), Ok(()), "also one that is finished");
    assert!(held.upgrade().is_none());
    assert_eq!(s.dismiss(ME, &a), Err(Refusal::NoReview(a.clone())));
    assert!(s.forget(&b) && !s.forget(&b), "the person may dismiss any");
    assert!(s.is_empty());
    assert_eq!(s.start(ME, new()).unwrap().to_string(), "r_3", "an id is never used again");
}

#[test]
fn there_are_only_so_many() {
    let mut s = Store::default();
    let first = s.start(ME, new()).unwrap();
    let second = s.start(ME, new()).unwrap();
    s.finish(ME, &second).unwrap();
    for _ in 2..MAX_REVIEWS {
        s.start(ME, new()).unwrap();
    }
    s.start(ME, new()).unwrap();
    assert!(s.get(&first).is_ok(), "one that is open stays");
    assert_eq!(s.get(&second), Err(Refusal::NoReview(second)));
    let last = s.start(ME, new()).unwrap();
    assert_eq!(s.get(&first), Err(Refusal::NoReview(first)), "unless all are");
    assert_eq!((s.reviews().len(), last.to_string()), (MAX_REVIEWS, "r_22".into()), "an id is never used again");
    for i in 0..MAX_FINDINGS {
        add(&mut s, ME, &last, finding(&format!("f{i}"), 1, "F")).unwrap();
    }
    assert_eq!(add(&mut s, ME, &last, finding("more", 1, "F")), Err(Refusal::Full(last.clone())));
    assert_eq!(add(&mut s, ME, &last, finding("f0", 2, "G")), Ok(Published::Updated), "those there can still change");
}
