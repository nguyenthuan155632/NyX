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
    assert!(s.say(&id, &[mine[0].clone(), FindingId::new(4, "mine")], Status::Resolved, None).is_err());
    assert_eq!(standing(&s, 0).status, Status::Acknowledged, "all of them or none");
}

/// An agent may go on with what the person took for an issue, or gave to
/// somebody, but whatever it says first, it cannot open that again: in every
/// order of what agents can say.
#[test]
fn what_the_person_said_is_there_again_when_an_agent_opens_it() {
    let words = [(Status::Acknowledged, None), (Status::Assigned, Some("Kim".to_string()))];
    let says = [(Status::Resolved, None), (Status::Assigned, Some("bot".to_string())), (Status::Open, None)];
    for (status, to) in words {
        for first in 0..9 {
            for rest in 0..9 {
                let mut s = Store::default();
                let id = s.start(ME, new()).unwrap();
                let (f, b) = finding("a", 1, "A");
                s.publish(ME, &id, f, b).unwrap();
                let a = [FindingId::new(0, "a")];
                s.say(&id, &a, status, to.clone()).unwrap();
                let word = Standing { status, to: to.clone(), by: Some(By::Person), note: None };
                for say in [first / 3, first % 3, rest / 3, rest % 3] {
                    let was = s.get(&id).unwrap().items[0].standing.clone();
                    let (status, to) = says[say].clone();
                    let done = s.stand(ME, &id, "a", (status, to, Some("why".into())));
                    let now = &s.get(&id).unwrap().items[0];
                    match status {
                        Status::Open if was == word => assert!(matches!(done, Err(Refusal::Said { .. }))),
                        Status::Open => assert_eq!((done.is_ok(), &now.standing), (true, &word)),
                        _ => assert_eq!((done.is_ok(), now.status(), now.person.as_ref()), (true, status, Some(&word))),
                    }
                    now.check(1).unwrap();
                }
            }
        }
    }
    let mut s = Store::default();
    let id = s.start(ME, new()).unwrap();
    let (f, b) = finding("a", 1, "A");
    s.publish(ME, &id, f, b).unwrap();
    let a = [FindingId::new(0, "a")];
    let now = |s: &Store| s.get(&id).unwrap().items[0].clone();
    s.say(&id, &a, Status::Acknowledged, None).unwrap();
    s.stand(ME, &id, "a", (Status::Resolved, None, None)).unwrap();
    s.verify(ME, &id, "a", (true, None)).unwrap();
    // It is still so for the text that its reviewer sends next.
    let (f, b) = finding("a", 2, "B");
    s.publish(ME, &id, f, b).unwrap();
    s.verify(ME, &id, "a", (true, None)).unwrap();
    s.stand(ME, &id, "a", (Status::Open, None, None)).unwrap();
    assert_eq!((now(&s).status(), now(&s).verification.clone()), (Status::Acknowledged, None), "that it passed was of what is open again");
    // What the person says after counts, and only that.
    s.stand(ME, &id, "a", (Status::Resolved, None, None)).unwrap();
    s.say(&id, &a, Status::Open, None).unwrap();
    s.stand(ME, &id, "a", (Status::Resolved, None, None)).unwrap();
    s.stand(ME, &id, "a", (Status::Open, None, None)).unwrap();
    assert_eq!((now(&s).status(), now(&s).person.clone()), (Status::Open, None));
}

/// Of a file it is taken only as it can have come to be.
#[test]
fn a_word_of_the_person_that_nobody_can_have_said_is_refused() {
    let (f, b) = finding("a", 1, "A");
    let said = |status, by| Standing { status, to: (status == Status::Assigned).then(|| "Kim".into()), by: Some(by), note: None };
    let check = |person: Standing, standing: Standing| Item { person: Some(person), standing, ..Item::new(f.clone(), b.clone(), 0) }.check(1);
    let me = By::Reviewer(0);
    assert_eq!(check(said(Status::Acknowledged, By::Person), said(Status::Resolved, me)), Ok(()));
    assert_eq!(check(said(Status::Assigned, By::Person), said(Status::Assigned, me)), Ok(()));
    for (person, standing) in [
        (said(Status::Acknowledged, me), said(Status::Resolved, me)),
        (said(Status::Dismissed, By::Person), said(Status::Resolved, me)),
        (said(Status::Acknowledged, By::Person), said(Status::Open, me)),
        (said(Status::Acknowledged, By::Person), said(Status::Resolved, By::Person)),
    ] {
        assert!(check(person.clone(), standing.clone()).unwrap_err().contains("nothing that a reviewer goes on from"), "{person:?} under {standing:?}");
    }
}

/// Five hundred findings can each be within bounds and all of them too much.
#[test]
fn all_findings_of_a_review_have_a_bound() {
    let mut s = Store::default();
    let id = s.start(ME, new()).unwrap();
    let big = |n: usize, sequence, bytes: usize| {
        let (mut f, b) = finding(&format!("f{n}"), sequence, "F");
        f.evidence = "e".repeat(bytes);
        (f, b)
    };
    (0..MAX_FINDINGS).for_each(|n| assert_eq!(add(&mut s, ME, &id, big(n, 1, 15 << 10)), Ok(Published::Added)));
    let held = |s: &Store| s.get(&id).unwrap().items.iter().map(|i| i.size()).sum::<usize>();
    assert!(held(&s) < MAX_HELD);
    // Each may grow, but only until there is too much; one that shrinks makes
    // room again.
    let refused = (0..MAX_FINDINGS).find(|&n| add(&mut s, ME, &id, big(n, 2, 16 << 10)) == Err(Refusal::TooMuch(id.clone()))).unwrap();
    assert!(refused > 0 && held(&s) <= MAX_HELD && held(&s) > MAX_HELD - (2 << 10));
    assert_eq!(s.get(&id).unwrap().items[refused].finding.sequence, 1, "it is as it was");
    add(&mut s, ME, &id, big(0, 3, 10)).unwrap();
    add(&mut s, ME, &id, big(refused, 2, 16 << 10)).unwrap();
    assert!(Refusal::TooMuch(id).to_string().contains("more than 8 MB"));
}

#[test]
fn a_review_begins_only_in_a_pane_that_is_there() {
    let mut s = crate::Service::default();
    let gone = crate::Caller { pane: ME, there: false };
    let done = s.handle(gone, crate::wire::Request::Start { new: new() });
    assert_eq!((done.answer.unwrap_err().as_str(), done.change, s.is_empty()), ("this NyX has no pane 7:1; a review begins in the pane it is started in", None, true));
    // What an agent began goes on when its pane is closed, as in tmux.
    s.handle(ME, crate::wire::Request::Start { new: new() }).answer.unwrap();
    let (finding, bindings) = finding("a", 1, "A");
    let review = ReviewId::parse("r_1").unwrap();
    s.handle(gone, crate::wire::Request::Add { review, token: None, finding, bindings }).answer.unwrap();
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

mod tried {
    use super::*;
    use crate::attempt::Outcome;
    use crate::attempt::tests::{after_sleep, attempt};
    use crate::proof::Proof;

    const RUN: (&str, u64) = ("run_1.ab", 1000);
    const ID: &str = "checkout.single-order";

    fn order(n: u32, build: &str, holds: bool) -> Attempt {
        attempt(RUN, "checkout", n, build, if holds { Outcome::Passed } else { Outcome::Failed }, &[("single-order", holds)])
    }

    /// A review with the finding of the first attempt.
    fn failed() -> (Store, ReviewId) {
        let mut s = Store::default();
        let id = s.start(ME, new()).unwrap();
        s.attempt(ME, &id, order(1, "shop-1", false)).unwrap();
        s.publish(ME, &id, finding(ID, 1, "Two orders").0, finding(ID, 1, "").1).unwrap();
        (s, id)
    }

    fn stands(s: &Store, id: &ReviewId) -> (Status, &'static str, bool) {
        let item = &s.get(id).unwrap().items[0];
        (item.status(), crate::standing::verified(item.verification.as_ref()), item.is_settled())
    }

    #[test]
    fn an_attempt_is_kept_once_and_never_changes() {
        let (mut s, id) = failed();
        let before = s.reviews();
        assert_eq!(s.attempt(ME, &id, order(1, "shop-1", false)), Ok((Published::Unchanged, Vec::new())));
        assert_eq!(s.reviews(), before);
        assert!(s.attempt(ME, &id, order(1, "shop-1", true)).unwrap_err().to_string().contains("has attempt 1 at checkout in run_1.ab already, and it was another"));
        let other = Attempt { suite: Some("other".into()), ..order(2, "shop-1", true) };
        assert!(s.attempt(ME, &id, other).unwrap_err().to_string().contains("those of the suite other go into another review"));
        assert_eq!(s.attempt(OTHER, &id, order(2, "shop-2", true)), Err(Refusal::NotYours(id.clone())));
        assert!(s.attempt(ME, &id, Attempt { attempt: 0, ..order(2, "shop-2", true) }).unwrap_err().to_string().contains("count from 1"));
        s.finish(ME, &id).unwrap();
        assert_eq!(s.attempt(ME, &id, order(2, "shop-2", true)), Err(Refusal::Finished(id.clone())));
        assert_eq!(s.get(&id).unwrap().attempts.len(), 1);
    }

    #[test]
    fn the_review_of_a_suite_is_found_again_by_who_may_add_to_it() {
        let (mut s, id) = failed();
        let suite = Some("shop-demo");
        assert_eq!(s.of_run(ME, "/work/shop", suite, "run_9.zz"), Some(&id));
        assert_eq!(s.of_run(OTHER, "/work/shop", suite, "run_1.ab"), None);
        assert_eq!(s.of_run(ME, "/work/other", suite, "run_1.ab"), None);
        assert_eq!(s.of_run(ME, "/work/shop", None, "run_1.ab"), None);
        s.finish(ME, &id).unwrap();
        assert_eq!(s.of_run(ME, "/work/shop", suite, "run_1.ab"), None);
        // Without a suite it is the run that counts.
        let id = s.start(ME, new()).unwrap();
        s.attempt(ME, &id, Attempt { suite: None, ..order(1, "shop-1", false) }).unwrap();
        assert_eq!((s.of_run(ME, "/work/shop", None, "run_1.ab"), s.of_run(ME, "/work/shop", None, "run_2.ab")), (Some(&id), None));
    }

    #[test]
    fn a_check_is_what_an_attempt_shows_and_nothing_changes_when_none_does() {
        let (mut s, id) = failed();
        s.stand(ME, &id, ID, (Status::Resolved, None, None)).unwrap();
        let why = s.prove(ME, &id, ID, "shop-2").unwrap_err().to_string();
        assert_eq!(why, "checkout.single-order is not checked by this: checkout was not tried again since attempt 1 at checkout in run_1.ab");
        assert_eq!(stands(&s, &id), (Status::Resolved, "unverified", true));
        s.attempt(ME, &id, order(2, "shop-2", true)).unwrap();
        s.prove(ME, &id, ID, "shop-2").unwrap();
        assert_eq!(stands(&s, &id), (Status::Resolved, "verified", true));
        let v = s.get(&id).unwrap().items[0].verification.clone().unwrap();
        assert_eq!((v.attempt.unwrap().attempt, v.by), (2, By::Reviewer(0)));
        // What nobody ran a test for is checked by whoever looks.
        s.publish(ME, &id, finding("b", 1, "B").0, finding("b", 1, "").1).unwrap();
        assert!(s.prove(ME, &id, "b", "shop-2").unwrap_err().to_string().contains("not of a run of browser tests"));
    }

    #[test]
    fn a_finding_that_fails_again_is_open_again() {
        let (mut s, id) = failed();
        s.stand(ME, &id, ID, (Status::Resolved, None, None)).unwrap();
        s.attempt(ME, &id, order(2, "shop-2", true)).unwrap();
        s.prove(ME, &id, ID, "shop-2").unwrap();
        // The build it failed on fails still: that is nothing new.
        assert_eq!(s.attempt(ME, &id, order(3, "shop-1", false)), Ok((Published::Added, Vec::new())));
        assert_eq!(stands(&s, &id), (Status::Resolved, "verified", true));
        assert_eq!(s.attempt(ME, &id, order(4, "shop-3", false)), Ok((Published::Added, vec![FindingId::new(0, ID)])));
        assert_eq!(stands(&s, &id), (Status::Open, "failed", false));
        assert_eq!(s.get(&id).unwrap().items[0].finding.title, "Two orders", "the first failure is as it was");
        // A repair that did not work, when that is asked.
        s.stand(ME, &id, ID, (Status::Resolved, None, None)).unwrap();
        s.prove(ME, &id, ID, "shop-3").unwrap();
        assert_eq!(stands(&s, &id), (Status::Open, "failed", false));
    }

    #[test]
    fn what_the_person_said_stays_theirs_when_it_fails_again() {
        let (mut s, id) = failed();
        let it = [FindingId::new(0, ID)];
        s.say(&id, &it, Status::Dismissed, None).unwrap();
        assert_eq!(s.attempt(ME, &id, order(2, "shop-2", false)), Ok((Published::Added, Vec::new())));
        assert_eq!(stands(&s, &id), (Status::Dismissed, "unverified", true));
        s.say(&id, &it, Status::Resolved, None).unwrap();
        assert_eq!(s.attempt(ME, &id, order(3, "shop-3", false)).unwrap().1.len(), 1);
        assert_eq!(stands(&s, &id), (Status::Resolved, "failed", false), "it is said to be resolved, and needs them");
        // Assigned by the person, and taken for resolved by the reviewer.
        s.say(&id, &it, Status::Assigned, Some("Kim".into())).unwrap();
        s.stand(ME, &id, ID, (Status::Resolved, None, None)).unwrap();
        s.attempt(ME, &id, order(4, "shop-4", false)).unwrap();
        assert_eq!(stands(&s, &id).0, Status::Assigned);
    }

    fn came(s: &mut Store, id: &ReviewId, a: Attempt) -> usize {
        s.attempt(ME, id, a).unwrap().1.len()
    }

    /// The results of several attempts come at once, the newest one first.
    #[test]
    fn a_repair_is_not_undone_by_what_was_mended_since() {
        let (mut s, id) = failed();
        s.stand(ME, &id, ID, (Status::Resolved, None, None)).unwrap();
        assert_eq!((came(&mut s, &id, order(3, "shop-3", true)), came(&mut s, &id, order(2, "shop-2", false))), (0, 0));
        assert_eq!(stands(&s, &id), (Status::Resolved, "unverified", true));
        s.prove(ME, &id, ID, "shop-3").unwrap();
        // After that shop-2 fails still, which was known, and what ran on
        // another build than it was to says nothing.
        let elsewhere = Attempt { served: Some("shop-9".into()), ..order(5, "shop-4", false) };
        assert_eq!((came(&mut s, &id, order(4, "shop-2", false)), came(&mut s, &id, elsewhere)), (0, 0));
        assert_eq!(stands(&s, &id), (Status::Resolved, "verified", true));
        assert_eq!((came(&mut s, &id, order(6, "shop-4", false)), stands(&s, &id)), (1, (Status::Open, "failed", false)));

        // That it holds is no answer when it did not stop, nor on a build on
        // which it fails, nor in another engine.
        for (n, answer) in [Attempt { outcome: Outcome::TimedOut, ..order(3, "shop-3", true) }, Attempt { outcome: Outcome::Failed, ..order(3, "shop-3", true) }, order(3, "shop-2", true), order(3, "shop-1", true), Attempt { engine: "chrome".into(), ..order(3, "shop-3", true) }].into_iter().enumerate() {
            let (mut s, id) = failed();
            s.stand(ME, &id, ID, (Status::Resolved, None, None)).unwrap();
            assert_eq!((came(&mut s, &id, answer), came(&mut s, &id, order(2, "shop-2", false))), (0, 1), "{n}");
        }
    }

    /// To ask about a build from before the repair takes nothing back.
    #[test]
    fn a_build_from_before_the_repair_is_no_news() {
        let old = "checkout.single-order is not checked by this: it failed on shop-2, in attempt 2 at checkout in run_1.ab, and that is older than what says that it is gone";
        let (mut s, id) = failed();
        s.attempt(ME, &id, order(2, "shop-2", false)).unwrap();
        s.checked(&id, &[FindingId::new(0, ID)], Some(true)).unwrap();
        assert_eq!(s.prove(ME, &id, ID, "shop-2").unwrap_err().to_string(), old, "the person looked after that");
        s.checked(&id, &[FindingId::new(0, ID)], None).unwrap();
        s.attempt(ME, &id, order(3, "shop-3", true)).unwrap();
        s.prove(ME, &id, ID, "shop-3").unwrap();
        assert_eq!(s.prove(ME, &id, ID, "shop-2").unwrap_err().to_string(), old);
        assert_eq!(stands(&s, &id), (Status::Open, "verified", false));
        // While nobody takes it for gone it is what the attempts say.
        let (mut s, id) = failed();
        s.attempt(ME, &id, order(2, "shop-2", false)).unwrap();
        s.prove(ME, &id, ID, "shop-2").unwrap();
        assert_eq!(stands(&s, &id), (Status::Open, "failed", false));
    }

    /// Of the two that failed the last one is what the check names.
    #[test]
    fn an_older_failure_does_not_take_the_place_of_a_later_one() {
        let (mut s, id) = failed();
        s.say(&id, &[FindingId::new(0, ID)], Status::Resolved, None).unwrap();
        assert_eq!((came(&mut s, &id, order(3, "shop-3", false)), came(&mut s, &id, order(2, "shop-2", false))), (1, 0));
        assert_eq!(s.get(&id).unwrap().items[0].verification.as_ref().unwrap().attempt.as_ref().unwrap().attempt, 3);
    }

    /// What ran before the person looked says nothing against what they saw.
    #[test]
    fn what_the_person_saw_is_undone_only_by_what_ran_after() {
        let (mut s, id) = failed();
        let it = [FindingId::new(0, ID)];
        let before = now();
        s.checked(&id, &it, Some(true)).unwrap();
        let at = s.get(&id).unwrap().items[0].verification.as_ref().unwrap().at.unwrap();
        assert!((before..=now()).contains(&at));
        let on = |n, build, began| Attempt { began, ..order(n, build, false) };
        // These ended before they looked, and what failed then fails still.
        assert_eq!((came(&mut s, &id, order(2, "shop-2", false)), came(&mut s, &id, on(3, "shop-2", at + 60_000))), (0, 0));
        assert_eq!(stands(&s, &id), (Status::Open, "verified", false));
        assert_eq!((came(&mut s, &id, on(4, "shop-3", at + 60_000)), stands(&s, &id)), (1, (Status::Open, "failed", false)));
        // Of what no run found there is no time to keep, and an older NyX reads it.
        s.publish(ME, &id, finding("b", 1, "B").0, finding("b", 1, "").1).unwrap();
        s.checked(&id, &[FindingId::new(0, "b")], Some(true)).unwrap();
        assert_eq!(s.get(&id).unwrap().items[1].verification.as_ref().unwrap().at, None);
    }

    const MINUTE: u64 = 60_000;

    /// Attempt 1 or later of `run` when the Mac had been awake for `awake` minutes of
    /// it, and had slept for an hour when it `slept`.
    fn ran(run: (&str, u64), n: u32, (build, holds): (&str, bool), awake: u64, slept: bool) -> Attempt {
        let of_run = Attempt { run: run.0.into(), began: run.1, ..order(n, build, holds) };
        let timed = Attempt { started: Some(awake * MINUTE), ended: Some(awake * MINUTE + 5000), ..of_run };
        after_sleep(if slept { 60 * MINUTE } else { 0 }, timed)
    }

    /// The clock by which a run tells how long something took stands still while
    /// the Mac sleeps. What failed after they looked is no older for that.
    #[test]
    fn what_failed_after_the_person_looked_counts_also_when_the_mac_had_slept() {
        let (mut s, id) = failed();
        s.checked(&id, &[FindingId::new(0, ID)], Some(true)).unwrap();
        let looked = s.get(&id).unwrap().items[0].verification.as_ref().unwrap().at.unwrap();
        // They looked 62 minutes after it began, of which the Mac slept for 60.
        let run = ("run_1.ab", looked - 62 * MINUTE);
        assert_eq!(came(&mut s, &id, ran(run, 2, ("shop-2", false), 1, true)), 0, "a minute before that");
        assert_eq!(stands(&s, &id).1, "verified");
        assert_eq!(came(&mut s, &id, ran(run, 3, ("shop-3", false), 3, true)), 1, "a minute after that");
        assert_eq!(stands(&s, &id), (Status::Open, "failed", false));
    }

    /// Two runs, of which the older one goes on after the Mac slept, and after the
    /// newer one began.
    #[test]
    fn what_failed_in_a_run_that_slept_is_later_than_what_held_in_a_newer_one() {
        let (old, new) = (("run_1.ab", 1000), ("run_2.cd", 65 * MINUTE));
        let (mut s, id) = failed();
        s.attempt(ME, &id, ran(new, 1, ("shop-2", true), 1, false)).unwrap();
        s.prove(ME, &id, ID, "shop-2").unwrap();
        assert_eq!(came(&mut s, &id, ran(old, 2, ("shop-3", false), 7, true)), 1);
        assert_eq!(stands(&s, &id), (Status::Open, "failed", false));
        let why = s.prove(ME, &id, ID, "shop-2").unwrap_err().to_string();
        assert!(why.contains("it held in attempt 1 at checkout in run_2.cd, and failed again after that, in attempt 2 at checkout in run_1.ab"), "{why}");
    }

    #[test]
    fn what_held_in_a_run_that_slept_is_the_proof_of_a_repair() {
        let (old, new) = (("run_1.ab", 1000), ("run_2.cd", 65 * MINUTE));
        let proved = |held: Attempt| {
            let mut s = Store::default();
            let id = s.start(ME, super::new()).unwrap();
            s.attempt(ME, &id, ran(new, 1, ("shop-1", false), 1, false)).unwrap();
            s.publish(ME, &id, finding(ID, 1, "Two orders").0, finding(ID, 1, "").1).unwrap();
            s.attempt(ME, &id, held).unwrap();
            s.prove(ME, &id, ID, "shop-2").map(|_| stands(&s, &id).1)
        };
        let held = ran(old, 1, ("shop-2", true), 7, true);
        assert_eq!(proved(held.clone()), Ok("verified"));
        // An older NyX did not write when that was: it is read as it was.
        let why = proved(Attempt { started_at: None, ended_at: None, ..held }).unwrap_err().to_string();
        assert!(why.ends_with("checkout was not tried again since attempt 1 at checkout in run_2.cd"), "{why}");
    }

    /// Two runs whose results come in the wrong order: the build of the repair
    /// had failed before it held.
    #[test]
    fn a_check_goes_when_its_own_build_turns_out_to_fail() {
        for dismissed in [false, true] {
            let (mut s, id) = failed();
            s.attempt(ME, &id, order(3, "shop-2", true)).unwrap();
            s.prove(ME, &id, ID, "shop-2").unwrap();
            if dismissed {
                s.say(&id, &[FindingId::new(0, ID)], Status::Dismissed, None).unwrap();
            }
            assert_eq!(came(&mut s, &id, order(2, "shop-2", false)), usize::from(!dismissed));
            let left = if dismissed { (Status::Dismissed, "unverified", true) } else { (Status::Open, "failed", false) };
            assert_eq!(stands(&s, &id), left);
        }
        // Also when that was before all that was known of it.
        let (mut s, id) = failed();
        s.attempt(ME, &id, order(3, "shop-2", true)).unwrap();
        s.prove(ME, &id, ID, "shop-2").unwrap();
        assert_eq!(came(&mut s, &id, Attempt { began: 1, started: Some(0), ended: Some(5), ..order(2, "shop-2", false) }), 1);
        assert_eq!(stands(&s, &id), (Status::Open, "failed", false));
    }

    /// The results of a run in Chrome come late: it failed there too, on the
    /// build of the first failure, and nothing shows that it is gone in there.
    #[test]
    fn a_check_does_not_outlast_what_another_engine_shows() {
        let chrome = |n, build, holds| Attempt { run: "run_2.b".into(), began: 1500, engine: "chrome".into(), ..order(n, build, holds) };
        let verified = |status| {
            let (mut s, id) = failed();
            s.attempt(ME, &id, Attempt { run: "run_3.c".into(), began: 2000, ..order(1, "shop-2", true) }).unwrap();
            s.prove(ME, &id, ID, "shop-2").unwrap();
            // It is open already, and to say so would take the check away.
            if status != Status::Open {
                s.say(&id, &[FindingId::new(0, ID)], status, None).unwrap();
            }
            (s, id)
        };
        for (status, settled) in [(Status::Open, false), (Status::Resolved, true), (Status::Dismissed, true)] {
            let (mut s, id) = verified(status);
            let was = s.get(&id).unwrap().items[0].verification.clone().unwrap();
            // It is not said to have failed again: that is on a build from before.
            assert_eq!(came(&mut s, &id, chrome(1, "shop-1", false)), 0);
            assert_eq!(stands(&s, &id), (status, "unverified", settled));
            let review = s.get(&id).unwrap();
            let why = "it failed in another test too (chrome, not webkit), and attempt 1 at checkout in run_3.c was another test: webkit, not chrome";
            assert_eq!(review.lapsed(&review.items[0], &was).as_deref(), Some(why));
            assert_eq!(s.prove(ME, &id, ID, "shop-2").unwrap_err().to_string(), format!("{ID} is not checked by this: {why}"));
            // Once it holds in there as well it is gone.
            assert_eq!(came(&mut s, &id, chrome(2, "shop-2", true)), 0);
            s.prove(ME, &id, ID, "shop-2").unwrap();
            assert_eq!(stands(&s, &id).1, "verified");
        }
        // Tried again on the build of the repair, and stopped: the last one counts.
        let (mut s, id) = verified(Status::Resolved);
        let was = s.get(&id).unwrap().items[0].verification.clone().unwrap();
        assert_eq!(came(&mut s, &id, Attempt { outcome: Outcome::Cancelled, asserted: Vec::new(), ..order(2, "shop-2", true) }), 0);
        assert_eq!(stands(&s, &id).1, "verified", "that was before it held");
        assert_eq!(came(&mut s, &id, Attempt { run: "run_3.c".into(), began: 2000, outcome: Outcome::Cancelled, asserted: Vec::new(), ..order(2, "shop-2", true) }), 0);
        assert_eq!(stands(&s, &id), (Status::Resolved, "unverified", true));
        let review = s.get(&id).unwrap();
        assert_eq!(review.lapsed(&review.items[0], &was).as_deref(), Some("attempt 2 at checkout in run_3.c did not report single-order: it ended as cancelled"));
        // It held on shop-2, failed there and is gone since: shop-3 has the repair.
        let (mut s, id) = failed();
        s.attempt(ME, &id, order(2, "shop-2", true)).unwrap();
        s.prove(ME, &id, ID, "shop-2").unwrap();
        let was = s.get(&id).unwrap().items[0].verification.clone().unwrap();
        assert_eq!((came(&mut s, &id, order(4, "shop-3", true)), came(&mut s, &id, order(3, "shop-2", false))), (0, 0));
        assert_eq!(stands(&s, &id), (Status::Open, "unverified", false));
        let review = s.get(&id).unwrap();
        assert_eq!(review.lapsed(&review.items[0], &was).as_deref(), Some("it failed on shop-2 too, in attempt 3 at checkout in run_1.ab"));
        s.prove(ME, &id, ID, "shop-3").unwrap();
        // What a person saw for themselves needs no attempt.
        let (mut s, id) = failed();
        s.checked(&id, &[FindingId::new(0, ID)], Some(true)).unwrap();
        assert_eq!((came(&mut s, &id, chrome(1, "shop-1", false)), stands(&s, &id).1), (0, "verified"));
    }

    /// The finding, once its check is seen to be what its attempts say.
    fn stands_by_its_attempts<'a>(s: &'a Store, id: &ReviewId) -> &'a Item {
        let review = s.get(id).unwrap();
        let item = &review.items[0];
        item.check_proof(review.attempts.iter().map(|a| &**a)).unwrap();
        if let Some(v) = item.verification.as_ref().filter(|v| v.passed) {
            let build = review.attempts.iter().find(|a| v.attempt.as_ref().is_some_and(|id| a.is(id))).unwrap().tested().unwrap();
            assert!(matches!(review.proof(item, build), Some(Proof::Passed(_))), "{build}: {:#?}", review.attempts);
        }
        item
    }

    /// Whatever comes in, in whichever order, and whatever is asked in between:
    /// what a check names shows it, and would be said again, so that every
    /// review can be read from its file.
    #[test]
    fn a_check_is_always_one_that_its_attempt_shows() {
        let builds = ["shop-1", "shop-2", "shop-3"];
        let one = |n: u32, what: usize| {
            let a = order(n, builds[what % 3], what % 6 < 3);
            match what {
                0..6 => a,
                6..12 => Attempt { engine: "chrome".into(), ..a },
                _ => Attempt { outcome: Outcome::Cancelled, asserted: Vec::new(), ..order(n, "shop-2", true) },
            }
        };
        let mut seen = [0; 3];
        for what in 0..13 * 13 * 13 {
            let all = [one(2, what % 13), one(3, what / 13 % 13), one(4, what / 169)];
            for turn in [[0, 1, 2], [2, 1, 0], [1, 2, 0], [2, 0, 1]] {
                let (mut s, id) = failed();
                for i in turn {
                    s.attempt(ME, &id, all[i].clone()).unwrap();
                    stands_by_its_attempts(&s, &id);
                    for build in builds {
                        let _ = s.prove(ME, &id, ID, build);
                    }
                    let item = stands_by_its_attempts(&s, &id);
                    seen[item.verification.as_ref().map_or(0, |v| 1 + usize::from(v.passed))] += 1;
                }
            }
        }
        assert!(seen.iter().all(|&n| n > 100), "{seen:?}");
    }

    #[test]
    fn the_name_of_a_build_is_read_as_results_have_it() {
        let (mut s, id) = failed();
        s.attempt(ME, &id, order(2, "shop 2", true)).unwrap();
        s.prove(ME, &id, ID, " shop  2\n").unwrap();
        assert_eq!(stands(&s, &id).1, "verified");
    }

    #[test]
    fn a_file_has_what_was_tried_and_no_check_that_nothing_shows() {
        let (mut s, id) = failed();
        s.attempt(ME, &id, order(2, "shop-2", true)).unwrap();
        s.prove(ME, &id, ID, "shop-2").unwrap();
        let review = s.get(&id).unwrap();
        let doc = crate::document::Document::new(review.header(), review.items.iter().map(|i| Item::clone(i)).collect()).with(review.attempts.iter().map(|a| Attempt::clone(a)).collect());
        let parse = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut json = serde_json::to_value(&doc).unwrap();
            change(&mut json);
            crate::document::Document::parse(json.to_string().as_bytes())
        };
        assert_eq!(parse(&|_| {}), Ok(doc.clone()));
        for (change, why) in [
            (&(|v: &mut serde_json::Value| _ = v["attempts"].as_array_mut().unwrap().pop()) as &dyn Fn(&mut serde_json::Value), "findings[0]: attempt 2 at checkout in run_1.ab does not show"),
            (&|v| v["attempts"][1]["asserted"][0]["passed"] = false.into(), "does not show what is said to be checked"),
            (&|v| v["attempts"][1]["task"] = "login".into(), "attempt 2 at checkout in run_1.ab does not show"),
            (&|v| (v["attempts"][1]["task"], v["findings"][0]["verification"]["attempt"]["task"]) = ("login".into(), "login".into()), "attempt 2 at login in run_1.ab does not show"),
            (&|v| v["attempts"][1]["outcome"] = "timed-out".into(), "does not show"),
            (&|v| v["attempts"][1]["outcome"] = "failed".into(), "does not show"),
            (&|v| v["attempts"][1]["served"] = "shop-1".into(), "does not show"),
            (&|v| v["attempts"][1]["build"] = "shop-1".into(), "does not show"),
            (&|v| v["attempts"][1]["build"] = serde_json::Value::Null, "does not show"),
            (&|v| v["findings"][0]["verification"]["at"] = 5.into(), "only a look of the person's own has a time"),
            (&|v| v["attempts"][1]["attempt"] = 1.into(), "attempts[1]: attempt 1 at checkout in run_1.ab is there twice"),
            (&|v| v["attempts"][1]["suite"] = "x".into(), "attempts[1] is of another suite"),
            (&|v| v["attempts"][0]["handle"] = "x".into(), "unknown field `handle`"),
            (&|v| v["attempts"][0]["task"] = "../x".into(), "attempts[0]: task is up to 32"),
        ] {
            let said = parse(change).unwrap_err();
            assert!(said.contains(why), "{why}: {said}");
        }
        // And neither does a message that goes around the file.
        let to = s.start(ME, NewReview { origin: Origin::Import, ..new() }).unwrap();
        assert!(s.import(ME, &to, doc.findings[0].clone()).unwrap_err().to_string().contains("does not show"));
        for a in doc.attempts {
            s.attempt(ME, &to, a).unwrap();
        }
        assert_eq!(s.import(ME, &to, doc.findings[0].clone()).map(|(_, p)| p), Ok(Published::Added));
        // Nobody looked in a time to come.
        let mut seen = Item { finding: Finding { sequence: 2, ..doc.findings[0].finding.clone() }, ..doc.findings[0].clone() };
        seen.verification = Some(Verification { passed: true, by: By::Person, note: None, attempt: None, at: Some(u64::MAX) });
        s.import(ME, &to, Item { finding: Finding { id: "checkout.total".into(), ..seen.finding.clone() }, ..seen }).unwrap();
        assert!(s.get(&to).unwrap().items[1].verification.as_ref().unwrap().at.unwrap() <= now());
    }
}
