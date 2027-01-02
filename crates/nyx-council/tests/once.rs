//! One operation is one intent: the same again is done once, and another one
//! under its name is refused, whatever of it is another.

mod common;

use common::*;
use nyx_council::*;

/// Does `what` under a name, then the same once more, then each of `others`.
fn once(lab: &mut Lab, who: &Actor, what: Do, others: Vec<Do>) {
    let op = format!("op_{}", lab.c.seq);
    let act = |what: Do| Act::new(what).op(&op);
    let did = lab.act(who.clone(), act(what.clone())).unwrap_or_else(|r| panic!("{what:?}: {r:?}"));
    assert!(!did.is_empty(), "{what:?}");
    assert_eq!(lab.act(who.clone(), act(what.clone())), Ok(Vec::new()), "{what:?}");
    for other in others {
        let again = lab.act(who.clone(), act(other.clone()));
        assert_eq!(code(again), Some(Code::OpConflict), "{what:?}\n{other:?}");
    }
}

fn stand(lab: &Lab, id: &str, say: Say) -> Do {
    Do::Stand { decision: id.into(), revision: lab.rev(id), signature: say.into() }
}

fn person() -> Actor {
    Actor::window()
}

#[test]
fn a_signature_is_for_one_wording() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    let old = stand(&lab, "d1", Say::Agree);
    let act = Act::new(old.clone()).op("op_stand");
    lab.act(Actor::seat(A), act.clone()).unwrap();
    lab.reword(B, "d1", "other words").unwrap();
    // The same again is answered as then. The new words are not signed by it,
    // and who thinks so has to hear it.
    assert_eq!(lab.act(Actor::seat(A), act), Ok(Vec::new()));
    let new = Act::new(stand(&lab, "d1", Say::Agree)).op("op_stand");
    assert_eq!(code(lab.act(Actor::seat(A), new)), Some(Code::OpConflict));
    let by_number = Do::Stand {
        decision: "d1".into(),
        revision: Rev { n: Some(2), hash: None },
        signature: Say::Agree.into(),
    };
    let by_number = Act::new(by_number).op("op_stand");
    assert_eq!(code(lab.act(Actor::seat(A), by_number)), Some(Code::OpConflict));
    let first = Do::Stand {
        decision: "d1".into(),
        revision: Rev { n: Some(1), hash: None },
        signature: Say::Agree.into(),
    };
    assert_eq!(lab.act(Actor::seat(A), Act::new(first).op("op_stand")), Ok(Vec::new()));
}

#[test]
fn what_the_person_decides_is_for_one_wording() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    let rule = |lab: &Lab| Do::Rule {
        decision: "d1".into(),
        revision: lab.rev("d1"),
        yes: true,
        why: None,
    };
    let act = Act::new(rule(&lab)).op("op_rule");
    lab.act(person(), act.clone()).unwrap();
    lab.reword(B, "d1", "other words").unwrap_err();
    lab.reopen("d1").unwrap();
    lab.reword(B, "d1", "other words").unwrap();
    assert_eq!(lab.act(person(), act), Ok(Vec::new()));
    let new = Act::new(rule(&lab)).op("op_rule");
    assert_eq!(code(lab.act(person(), new)), Some(Code::OpConflict));
}

#[test]
fn what_is_set_by_the_person_is_compared_in_full() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    lab.add("two", &[]);
    let wakes = |allowed, limit, seats| Do::Wakes { allowed, limit, seats };
    once(
        &mut lab,
        &person(),
        wakes(Some(false), None, None),
        vec![
            wakes(Some(true), None, None),
            wakes(Some(false), Some(9), None),
            wakes(Some(false), None, Some(vec![A])),
        ],
    );
    let policy = |p| Do::Policy { policy: Some(p), budget: None };
    once(&mut lab, &person(), policy(Policy::Adaptive), vec![policy(Policy::Autonomous)]);
    let budget = Budget { turns: 9, ..Budget::default() };
    let set = |budget| Do::Policy { policy: None, budget: Some(budget) };
    once(&mut lab, &person(), set(budget.clone()), vec![set(Budget { minutes: 999, ..budget })]);
    once(
        &mut lab,
        &person(),
        Do::Mode { mode: Mode::Debate },
        vec![Do::Mode { mode: Mode::Explore }],
    );
    let freeze = |d: Option<&str>, on| Do::Freeze { decision: d.map(Into::into), on };
    once(
        &mut lab,
        &person(),
        freeze(Some("d1"), true),
        vec![freeze(None, true), freeze(Some("d2"), true), freeze(Some("d1"), false)],
    );
    let checks = |c| Do::SetChecks { checks: vec![Check::of(c)] };
    once(&mut lab, &person(), checks("cargo test"), vec![checks("rm -r x")]);
    let target = |name: &str| Do::NameTarget {
        name: format!("refs/heads/{name}"),
        tip: "abc".into(),
        contains_base: true,
        files: Vec::new(),
    };
    once(&mut lab, &person(), target("one"), vec![target("two")]);
    once(&mut lab, &person(), Do::Pause, vec![Do::Resume]);
    once(&mut lab, &person(), Do::Resume, vec![Do::Pause]);
    let links = Links { circle: Some(vec![A]), ..Links::default() };
    let link = |links| Do::Link { decision: "d1".into(), links };
    let other = Links { circle: Some(vec![B]), ..Links::default() };
    once(&mut lab, &person(), link(links), vec![link(other)]);
    let whisper = |about: Option<&str>| Do::Whisper {
        to: A,
        text: "hello".into(),
        about: about.map(Into::into),
    };
    once(&mut lab, &person(), whisper(None), vec![whisper(Some("d1"))]);
    let replace = |by: &str| Do::ReplaceBy { decision: "d1".into(), by: by.into() };
    lab.add("three", &[]);
    once(&mut lab, &person(), replace("d2"), vec![replace("d3")]);
    let seat = |seat| Do::Detach { seat };
    once(&mut lab, &person(), seat(B), vec![seat(A)]);
}

#[test]
fn what_an_agent_makes_is_compared_in_full() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    lab.add("two", &[]);
    let a = Actor::seat(A);
    let words = |kind, about: &str| {
        Do::Say(Words { about: Some(about.into()), text: "words".into(), kind, ..Words::default() })
    };
    once(
        &mut lab,
        &a,
        words(TurnKind::Claim, "d1"),
        vec![words(TurnKind::Question, "d1"), words(TurnKind::Claim, "d2")],
    );
    let told = |shows: &str, private| {
        Do::Attach(Evidence { shows: shows.into(), private, ..evidence("e") })
    };
    once(&mut lab, &a, told("yes", false), vec![told("no", false), told("yes", true)]);
    let draft = |supports: &str| {
        Do::Draft(Experiment {
            id: Default::default(),
            about: "d1".into(),
            hypothesis: "it holds".into(),
            setup: String::new(),
            command: vec!["true".into()],
            collect: Vec::new(),
            supports_if: supports.into(),
            refutes_if: "no".into(),
            limits: Limits::default(),
            signed: Default::default(),
            running: None,
            results: Default::default(),
        })
    };
    once(&mut lab, &a, draft("yes"), vec![draft("always")]);
    let would = |moves| {
        let side = |moves| Move { text: "x".into(), moves };
        Do::SignExperiment {
            id: "x1".into(),
            would: Would { if_supported: side(moves), if_refuted: side(false) },
        }
    };
    once(&mut lab, &a, would(true), vec![would(false)]);
    let point = |text: &str| {
        let wording = Some(Wording::of(text));
        Do::Add(Point { title: "three".into(), wording, ..Point::default() })
    };
    once(&mut lab, &a, point("yes"), vec![point("no")]);
    let ask = |about: Option<&str>| Do::Ask { text: "may I?".into(), about: about.map(Into::into) };
    once(&mut lab, &a, ask(None), vec![ask(Some("d1"))]);
    let task = |owner, area: &str| {
        let area = vec![area.into()];
        Do::AddTask(Task { title: "t".into(), owner, area, ..Task::default() })
    };
    once(&mut lab, &a, task(None, "src"), vec![task(Some(B), "src"), task(None, "docs")]);
    // One that nobody has is taken first.
    once(&mut lab, &a, Do::Take { task: "t1".into() }, vec![Do::Take { task: "t2".into() }]);
    let area =
        |area: &str| Do::Area { task: "t1".into(), area: Some(vec![area.into()]), owner: None };
    once(&mut lab, &a, area("src/a"), vec![area("src/b")]);
    for id in ["d1", "d2", "d3"] {
        lab.agree(id);
    }
    lab.approve().unwrap();
    let take = Do::Take { task: "t1".into() };
    let progress = |text: &str| Do::Progress { task: "t1".into(), text: text.into() };
    let done = |files: &[&str]| Do::Done {
        task: "t1".into(),
        files: files.iter().map(|f| (*f).into()).collect(),
    };
    once(&mut lab, &a, take, vec![progress("half"), done(&[])]);
    once(&mut lab, &a, progress("half"), vec![progress("all"), done(&[])]);
    once(&mut lab, &a, done(&["src/a/x"]), vec![done(&["src/a/y"]), progress("all")]);
}

#[test]
fn a_seat_where_nobody_sat_is_replaced_once() {
    let start = Start::new("First", Mode::Build, &[AgentKind::Claude, AgentKind::Codex]);
    let mut lab = Lab::new(start);
    let replace = |agent| Do::Replace { seat: B, agent };
    once(
        &mut lab,
        &person(),
        replace(AgentKind::Claude),
        vec![replace(AgentKind::Codex), Do::Invite { seat: A, agent: None }],
    );
}

#[test]
fn an_approval_is_for_what_was_left_out_of_it() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    lab.add("two", &[]);
    lab.agree("d1");
    let plan = lab.standing().id;
    let approve = |without: &[&str]| Do::Approve {
        plan: plan.clone(),
        without: without.iter().map(|p| (*p).into()).collect(),
    };
    once(&mut lab, &person(), approve(&["d2"]), vec![approve(&["d1"]), approve(&["d1", "d2"])]);
}

/// A tap that comes again after the plan has changed approves nothing.
#[test]
fn a_repeated_approval_does_not_approve_another_plan() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    lab.agree("d1");
    let tap = Act::new(Do::Approve { plan: lab.standing().id, without: [].into() }).op("op_tap");
    lab.act(person(), tap.clone()).unwrap();
    lab.add("two", &[]);
    lab.agree("d2");
    assert_eq!(lab.act(person(), tap), Ok(Vec::new()));
    assert!(!lab.standing().is_valid());
    let new = Act::new(Do::Approve { plan: lab.standing().id, without: [].into() }).op("op_tap");
    assert_eq!(code(lab.act(person(), new)), Some(Code::OpConflict));
}

/// What waits for the person is not called done when it is sent again, also
/// when the answer of then is gone.
#[test]
fn what_is_not_sure_yet_is_not_recorded_as_done() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    let who = Some(Speaker { seat: A, sure: Sure::Typed, helper: false });
    let rev = lab.d("d1").name();
    let body = serde_json::json!({
        "verb": "stand", "decision": rev, "say": "agree", "op": "op_typed",
    });
    let first = lab.say_as(who, &main(), body.clone());
    assert_eq!(first["error"], "not_sure_who", "{first}");
    lab.answers = Answers::default();
    let again = lab.say_as(who, &main(), body);
    assert_eq!(again["error"], "not_sure_who", "{again}");
}
