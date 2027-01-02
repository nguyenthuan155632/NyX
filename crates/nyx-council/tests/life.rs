//! What happens to a Council on the way: sessions end and come back, seats
//! change, work strays, a commit is made for a seat, words are kept back.

mod common;

use std::collections::BTreeMap;

use common::*;
use nyx_council::*;
use serde_json::json;

fn kinds(events: &[Event]) -> Vec<&str> {
    events.iter().map(|e| e.body.kind()).collect()
}

fn contract(text: &str, files: &[&str]) -> Wording {
    let files = files.iter().map(|f| (*f).to_owned()).collect();
    Wording {
        contract: Some(Contract { files, shape: format!("shape of {text}"), check: None }),
        ..Wording::of(text)
    }
}

/// Of a policy, with a contract that two tasks use; all approved and begun.
fn with_contract(policy: Policy) -> Lab {
    let mut lab = Lab::talking(Mode::Build);
    if lab.s().policy != policy {
        lab.person(Do::Policy { policy: Some(policy), budget: None }).unwrap();
    }
    lab.add("Base", &[]);
    lab.agree("d1");
    let wording = contract("one", &["src/a/api.rs"]);
    lab.person(Do::Add(Point { title: "Wire".into(), wording: Some(wording), ..Point::default() }))
        .unwrap();
    lab.agree("c1");
    for (title, owner, area) in [("One", A, "src/a"), ("Two", B, "src/b")] {
        lab.person(Do::AddTask(Task {
            title: title.into(),
            carries_out: vec![d("d1")],
            contracts: vec![d("c1")],
            owner: Some(owner),
            area: vec![area.into()],
            ..Task::default()
        }))
        .unwrap();
    }
    lab.approve().unwrap();
    lab.take("t1").unwrap();
    lab
}

fn change(lab: &mut Lab, files: &[&str]) {
    let wording = contract("two", files);
    lab.seat(
        A,
        Do::ChangeContract { decision: d("c1"), wording, why: "a field is missing".into() },
    )
    .unwrap();
}

#[test]
fn a_contract_changed_by_all_inside_the_scope_goes_on_by_rule_where_that_was_chosen() {
    let mut lab = with_contract(Policy::Adaptive);
    change(&mut lab, &["src/a/api.rs"]);
    assert_eq!(lab.held(), ["t1", "t2"], "nobody builds on what is not settled");
    lab.stand(A, "c1", Say::Agree).unwrap();
    let events = lab.stand(B, "c1", Say::Agree).unwrap();
    let renewed = events.iter().find(|e| e.body.kind() == "renewed").unwrap();
    assert_eq!(renewed.by, Actor::Nyx, "it is no approval of the person");
    assert!(lab.held().is_empty());

    // With files that nobody had approved it is for the person.
    change(&mut lab, &["src/secret.rs"]);
    lab.agree("c1");
    assert_eq!(lab.held(), ["t1", "t2"]);

    // And so is all of it where the person looks at each step.
    let mut lab = with_contract(Policy::Checkpoints);
    change(&mut lab, &["src/a/api.rs"]);
    lab.agree("c1");
    assert_eq!(lab.held(), ["t1", "t2"]);
    lab.approve().unwrap();
    assert!(lab.held().is_empty());
}

#[test]
fn a_session_ends_comes_back_and_is_replaced() {
    let mut lab = Lab::chain();
    lab.take("t1").unwrap();
    let did = lab.nyx(Do::Lost { seat: A, why: "the pane was closed".into() }).unwrap();
    assert_eq!(kinds(&did)[0], "lost");
    assert!(lab.settled("d1"), "what it signed stays signed");
    let other = Do::Returned { seat: A, session: "someone".into(), sure: Sure::Client };
    assert_eq!(code(lab.nyx(other)), Some(Code::NotMember));
    let same = Do::Returned { seat: A, session: "main-a-0".into(), sure: Sure::Client };
    lab.nyx(same).unwrap();
    assert!(lab.s().seat(A).unwrap().is_present());

    // `/clear`: the same pane, and nobody in it who knows of anything.
    let who = occupant(AgentKind::Claude, "after-clear");
    lab.nyx(Do::Anew { seat: A, occupant: who, sure: Sure::Client }).unwrap();
    assert!(lab.settled("d1"));
    assert!(lab.inbox(A, None)["items"].as_array().is_some_and(|i| !i.is_empty()));

    // By another program: it comes with a code of its own.
    let did = lab.person(Do::Replace { seat: B, agent: AgentKind::Claude }).unwrap();
    assert_eq!(kinds(&did)[..2], ["replaced", "invited"]);
    assert_eq!(code(lab.stand(B, "d1", Say::Agree)), Some(Code::NotMember));
    lab.all_join();
    assert_eq!(lab.s().seat(B).unwrap().agent, AgentKind::Claude);

    lab.seat(B, Do::Leave).unwrap();
    assert!(!lab.s().members().contains(&B));
    assert!(lab.settled("d1"), "a yes of then stays");
}

#[test]
fn work_outside_its_area_is_said_and_the_area_can_be_changed() {
    let mut lab = Lab::chain();
    lab.take("t1").unwrap();
    let tree = |seat: SeatId| (format!("/w/{seat}"), format!("council/{seat}"));
    let (path, branch) = tree(A);
    lab.nyx(Do::TreeMade { seat: A, path: path.clone(), branch, from: "b0".into() }).unwrap();
    assert_eq!(lab.s().trees[&A].path, path);
    let did = lab.nyx(Do::Stray { task: t("t1"), files: vec!["docs/x.md".into()] }).unwrap();
    assert_eq!(kinds(&did)[0], "strayed");
    let told = lab.c.wants(&did);
    let to = told.iter().filter_map(|w| match &w.what {
        Effect::Tell { seat, notice, .. } => Some((*seat, notice.to_string())),
        _ => None,
    });
    let to: Vec<_> = to.collect();
    assert!(to.iter().any(|(seat, n)| *seat == A && n.contains("docs/x.md")), "{to:?}");
    lab.person(Do::Area {
        task: t("t1"),
        area: Some(vec!["src/a".into(), "src/d".into()]),
        owner: None,
    })
    .unwrap();
    assert_eq!(lab.held(), ["t1"], "another area is another scope");
    lab.approve().unwrap();
    assert!(lab.held().is_empty());
    lab.nyx(Do::TreeRemoved { seat: A, path }).unwrap();
    assert!(lab.s().trees.is_empty());
}

/// A task of `a` that is done, and its contents approved for a commit.
fn committing() -> (Lab, BTreeMap<String, Option<Blob>>) {
    let mut start = Start::new("First", Mode::Build, &[AgentKind::Claude, AgentKind::Codex]);
    (start.alone, start.shared, start.commits_for_seats) = (Some(false), true, true);
    let mut lab = Lab::new(start);
    lab.all_join();
    lab.add("d1", &[]);
    lab.agree("d1");
    lab.task("t1", &["d1"], &[], A, "src/a");
    lab.approve().unwrap();
    lab.take("t1").unwrap();
    lab.seat(A, Do::Done { task: t("t1"), files: vec!["src/a/x.rs".into()] }).unwrap();
    let blob = Blob { mode: "100644".into(), blob: "b1".into() };
    let files: BTreeMap<_, _> = [("src/a/x.rs".to_owned(), Some(blob))].into();
    let (parent, message) = ("p".into(), "Add x".to_owned());
    lab.person(Do::ApproveCommit { task: t("t1"), parent, files: files.clone(), message }).unwrap();
    (lab, files)
}

#[test]
fn a_commit_for_a_seat_is_begun_and_ended_once() {
    let (mut lab, files) = committing();
    let begin = |files: &BTreeMap<_, _>| Do::CommitBegin {
        task: t("t1"),
        parent: "p".into(),
        files: files.clone(),
        tree: "tree1".into(),
    };
    lab.nyx(begin(&files)).unwrap();
    assert_eq!(code(lab.nyx(begin(&files))), Some(Code::Busy));
    let made = Some(Made { commit: "c1".into(), patch: "p1".into() });
    let end = Do::CommitEnd { task: t("t1"), made, why: String::new(), found: false };
    lab.nyx(end.clone()).unwrap();
    assert_eq!(lab.s().task(&t("t1")).unwrap().commits.len(), 1);
    assert_eq!(code(lab.nyx(end)), Some(Code::Unknown));
    assert_eq!(code(lab.nyx(begin(&files))), Some(Code::NeedsPerson), "approved for one commit");
}

#[test]
fn what_the_person_holds_back_the_other_does_not_read() {
    let mut start = Start::new("First", Mode::Debate, &[AgentKind::Claude, AgentKind::Codex]);
    (start.shared, start.policy) = (true, Policy::Manual);
    let mut lab = Lab::new(start);
    lab.all_join();
    for (seat, word) in [(A, "apple"), (B, "pear")] {
        let claims = [
            json!({ "kind": "solution", "about": "One", "text": word, "why": "w" }),
            json!({ "kind": "risk", "text": format!("secret {word}"), "why": "w" }),
        ];
        let done = lab.say(seat, json!({ "verb": "propose", "summary": "s", "claims": claims }));
        assert_eq!(done["ok"], true, "{done}");
    }
    assert_eq!(lab.s().phase, Phase::Alone, "the person opens them");
    let hold_back = [(B, vec!["b.2".into()])].into();
    lab.person(Do::Reveal { envelope: "s1".into(), hold_back }).unwrap();
    let read =
        |lab: &mut Lab, seat| lab.say(seat, json!({ "verb": "read", "id": "s1" })).to_string();
    let (by_a, by_b) = (read(&mut lab, A), read(&mut lab, B));
    assert!(by_a.contains("pear") && !by_a.contains("secret pear"), "{by_a}");
    assert!(by_b.contains("secret apple") && by_b.contains("secret pear"), "{by_b}");
    let asked = lab.say(A, json!({ "verb": "read", "id": "b.2" }));
    assert!(!asked.to_string().contains("secret pear"), "{asked}");
}

#[test]
fn a_point_is_split_replaced_frozen_and_put_off() {
    let mut lab = Lab::talking(Mode::Debate);
    for name in ["One", "Two", "Three"] {
        lab.add(name, &[]);
    }
    let part = |title: &str| Point {
        title: title.into(),
        wording: Some(Wording::of(format!("only {title}"))),
        ..Point::default()
    };
    lab.seat(A, Do::Split { decision: d("d1"), into: vec![part("x"), part("y")] }).unwrap();
    let parts: Vec<_> = lab.s().decisions[3..].iter().map(|d| d.id.0.clone()).collect();
    assert_eq!(parts, ["d4", "d5"]);
    assert!(!lab.s().is_in_plan(lab.d("d1")));
    lab.seat(B, Do::ReplaceBy { decision: d("d2"), by: d("d3") }).unwrap();
    assert!(!lab.s().is_in_plan(lab.d("d2")));

    lab.person(Do::Freeze { decision: Some(d("d3")), on: true }).unwrap();
    let words =
        |text: &str| Do::Say(Words { about: Some(d("d3")), text: text.into(), ..Words::default() });
    assert_eq!(code(lab.seat(A, words("Why three?"))), Some(Code::Frozen));
    lab.person(Do::Freeze { decision: Some(d("d3")), on: false }).unwrap();
    lab.seat(A, words("Why three?")).unwrap();
    let turn: TurnId = lab.s().turns.last().unwrap().id.clone();
    lab.person(Do::Mark { turn: turn.clone(), idea: true }).unwrap();
    assert!(lab.s().turn(&turn).unwrap().idea);
    lab.person(Do::Later { decision: d("d3") }).unwrap();
    assert!(lab.d("d3").later);
}

#[test]
fn private_evidence_is_published_and_a_council_ends() {
    let mut lab = Lab::chain();
    let private = Evidence { private: true, ..evidence("Mine") };
    lab.seat(B, Do::Attach(private)).unwrap();
    let by_a = |lab: &mut Lab| lab.say(A, json!({ "verb": "read", "id": "e1" }));
    assert_eq!(by_a(&mut lab)["ok"], false);
    lab.person(Do::Publish { id: "e1".into(), text: None }).unwrap();
    assert_eq!(by_a(&mut lab)["ok"], true);

    lab.seat(A, Do::Recall { records: vec!["m4".into()] }).unwrap();
    let branch = BranchId(lab.forked_at(None));
    assert_eq!(code(lab.person(Do::Close { anyway: false })), Some(Code::Held));
    lab.person(Do::Archive { branch: branch.clone(), why: "no".into(), merged: false }).unwrap();
    lab.person(Do::Close { anyway: false }).unwrap();
    let kept = lab.c.to_remember(&main(), &BTreeMap::new(), 7, lab.at);
    assert_eq!(kept[0].id, "m7".into());
    let records = kept.iter().map(|k| (k.from.1.clone(), k.id.clone())).collect();
    lab.nyx(Do::Kept { records }).unwrap();
    assert!(lab.c.to_remember(&main(), &BTreeMap::new(), 9, lab.at).is_empty(), "once");
    assert_eq!(code(lab.stand(A, "d1", Say::Agree)), Some(Code::Closed));
}

#[test]
fn a_landing_that_fails_can_be_tried_again() {
    let mut lab = Lab::chain();
    lab.build(&["t1", "t2", "t3", "t4"]);
    lab.join("j1").unwrap();
    let landing = lab.landing().unwrap();
    for _ in 0..2 {
        lab.person(Do::Land(landing.clone())).unwrap();
        lab.nyx(Do::LandFailed { why: "the branch has moved".into() }).unwrap();
        assert!(lab.s().landing.is_none() && lab.s().landed.is_none());
    }
}

#[test]
fn another_mode_and_branches_that_rest() {
    let mut lab = Lab::talking(Mode::Debate);
    lab.add("One", &[]);
    lab.person(Do::Mode { mode: Mode::Build }).unwrap();
    assert_eq!(lab.s().mode, Mode::Build);
    lab.fork(None, Who::SameSessions).unwrap();
    assert!(!lab.c.branches[0].is_open() && lab.c.branches[1].is_open());
    lab.person(Do::Rest { branch: main(), rests: false }).unwrap();
    assert!(lab.c.branches[0].is_open() && !lab.c.branches[1].is_open(), "never both at once");
}

/// The rest waits, and comes by itself when its turn has come.
#[test]
fn a_seat_has_one_turn_to_answer_over_all_topics() {
    let mut lab = Lab::talking(Mode::Debate);
    for name in ["One", "Two", "Three"] {
        lab.add(name, &[]);
    }
    let say = |lab: &mut Lab, seat, about: &str, text: &str| {
        let words = Words { about: Some(d(about)), text: text.into(), ..Words::default() };
        lab.seat(seat, Do::Say(words)).unwrap()
    };
    say(&mut lab, A, "d1", "Why not the other way round?");
    let second = say(&mut lab, A, "d2", "And what does this cost?");
    let turn = |lab: &Lab| lab.s().inbox[&B].turn().cloned();
    assert_eq!(turn(&lab), Some("d1.1".into()));
    let wakes = |lab: &Lab, events: &[Event]| {
        let all = lab.c.wants(events).into_iter().filter_map(|w| match w.what {
            Effect::Tell { seat: B, wake, .. } => Some(wake.is_some()),
            _ => None,
        });
        all.collect::<Vec<_>>()
    };
    assert_eq!(wakes(&lab, &second), [false], "it is told, and not rung for it");
    let page = lab.inbox(B, None).to_string();
    assert!(page.contains("Another turn of yours comes first"), "{page}");

    let answered = say(&mut lab, B, "d1", "Because of the order of events.");
    assert_eq!(turn(&lab), Some("d2.1".into()));
    assert_eq!(wakes(&lab, &answered), [true]);
    assert!(lab.inbox(B, None).to_string().contains("what does this cost"));

    // A word of the person goes before all others.
    let words = Words { to: Some(B), text: "Look at Three now.".into(), ..Words::default() };
    lab.person(Do::Say(Words { about: Some(d("d3")), ..words })).unwrap();
    assert_eq!(turn(&lab), Some("d3.1".into()));
    say(&mut lab, B, "d3", "It is fine as it is.");
    assert_eq!(turn(&lab), Some("d2.1".into()));
}
