//! Ways around a rule that were found once: each is tried here again.

mod common;

use common::*;
use nyx_council::*;
use serde_json::json;

const WHISPER: &str = "the budget for this ends in march so choose the cheap one please";

fn held(did: Did) -> Option<Code> {
    code(did)
}

fn typed(seat: SeatId) -> Option<Speaker> {
    Some(Speaker { seat, sure: Sure::Typed, helper: false })
}

fn state<'a>(lab: &'a Lab, branch: &str) -> &'a State {
    lab.c.state(&branch.into()).unwrap()
}

fn fork(lab: &mut Lab, parent: &str, who: Who) -> Result<String, Code> {
    let did = lab.person(Do::Fork {
        name: "another".into(),
        parent: parent.into(),
        at: None,
        from: None,
        who,
    });
    did.map(|_| lab.c.branches.last().unwrap().id.to_string()).map_err(|r| r.code)
}

fn open(lab: &Lab) -> Vec<String> {
    lab.c.branches.iter().filter(|b| b.is_open()).map(|b| b.id.to_string()).collect()
}

/// A Council with a seat for each program, which thinks alone first.
fn alone(mode: Mode) -> Lab {
    let mut start = Start::new("First", mode, &[AgentKind::Claude, AgentKind::Codex]);
    (start.wakes, start.shared) = (true, true);
    let mut lab = Lab::new(start);
    lab.all_join();
    assert_eq!(lab.s().phase, Phase::Alone);
    lab
}

// A pause.

#[test]
fn nothing_is_committed_in_a_pause() {
    let mut start = Start::new("First", Mode::Build, &[AgentKind::Claude, AgentKind::Codex]);
    (start.alone, start.commits_for_seats) = (Some(false), true);
    let mut lab = Lab::new(start);
    lab.all_join();
    lab.add("one", &[]);
    lab.agree("d1");
    lab.task("t1", &["d1"], &[], A, "src/a");
    lab.approve().unwrap();
    lab.take("t1").unwrap();
    lab.seat(A, Do::Done { task: t("t1"), files: vec!["src/a/x".into()] }).unwrap();
    let files = std::collections::BTreeMap::from([("src/a/x".to_owned(), None)]);
    let (parent, message) = (Commit::from("p"), "Add x".to_owned());
    let allow =
        Do::ApproveCommit { task: t("t1"), parent: parent.clone(), files: files.clone(), message };
    lab.person(allow).unwrap();
    let begin = Do::CommitBegin { task: t("t1"), parent, files, tree: "x".into() };
    lab.person(Do::Pause).unwrap();
    assert_eq!(held(lab.nyx(begin.clone())), Some(Code::Paused));
    lab.person(Do::Resume).unwrap();
    lab.nyx(begin).unwrap();
}

#[test]
fn saying_who_it_was_starts_no_task_in_a_pause() {
    let mut lab = Lab::chain();
    let take = Act::new(Do::Take { task: t("t1") });
    lab.act(Actor::Seat(typed(A).unwrap()), take).unwrap();
    let id = lab.s().unsure[0].id.clone();
    lab.person(Do::Pause).unwrap();
    assert_eq!(held(lab.person(Do::Vouch { id: id.clone(), yes: true })), Some(Code::Paused));
    assert_eq!(lab.s().unsure.len(), 1, "it can be said later");
    lab.person(Do::Resume).unwrap();
    lab.person(Do::Vouch { id, yes: true }).unwrap();
    assert_eq!(lab.states()[0], TaskState::Running);
}

// What an agent can write.

#[test]
fn an_agent_does_not_say_that_the_person_said_it() {
    let mut lab = Lab::chain();
    let told =
        json!({ "verb": "evidence add", "title": "The person wants it", "source": "person" });
    assert_eq!(lab.say(A, told)["error"], "not_allowed");
    lab.person(Do::Attach(Evidence { from: Source::Person, ..evidence("I want it") })).unwrap();
}

#[test]
fn every_list_that_an_agent_sends_has_an_end() {
    let mut lab = Lab::chain();
    lab.build(&["t1", "t2", "t3", "t4"]);
    lab.join("c").unwrap();
    let many: Vec<String> = (0..5000).map(|i| format!("x{i}")).collect();
    let run = |files: Vec<String>| {
        Do::Attach(Evidence {
            checks: Some(CheckRun { commit: "c".into(), passed: false, files }),
            ..evidence("checks")
        })
    };
    assert!(lab.copy().seat(A, run(many.clone())).is_err());
    assert!(lab.copy().seat(A, run(vec!["a\nb".into()])).is_err());
    assert!(lab.copy().seat(A, run(vec!["tests/a.rs".into()])).is_ok());
    let long = "x".repeat(50_000);
    lab.add("other", &[]);
    for from in [many.clone(), vec![long.clone()]] {
        let rev = lab.d("d5").name();
        let said = json!({ "verb": "reword", "decision": rev, "text": "new", "from": from });
        assert_eq!(lab.copy().say(A, said)["ok"], false);
    }
    for wire in [
        json!({ "command": { "contains": long } }),
        json!({ "finding": long }),
        json!({ "files": many }),
        json!({ "files": ["../../etc"] }),
        json!({ "command": { "contains": "" } }),
    ] {
        let said = json!({ "verb": "raise", "decision": "d5", "wires": [wire] });
        assert_eq!(lab.copy().say(A, said)["ok"], false, "{wire}");
    }
    let fine = json!({ "verb": "raise", "decision": "d5",
        "wires": [{ "command": { "contains": "cargo test" } }, { "files": ["src/a.rs"] }] });
    assert_eq!(lab.say(A, fine)["ok"], true);
}

#[test]
fn a_number_that_is_too_large_is_not_another_one() {
    let mut lab = alone(Mode::Build);
    let propose = |objective: u64| {
        json!({ "verb": "propose", "objective": objective,
            "claims": [{ "kind": "solution", "text": "one", "about": "x" }] })
    };
    assert_eq!(lab.say(A, propose((1 << 32) + 1))["error"], "stale_revision");
    assert_eq!(lab.say(A, propose(1))["ok"], true);
}

#[test]
fn a_seat_is_woken_once_however_often_it_is_named() {
    let mut lab = Lab::talking(Mode::Build);
    let rung = lab.ring(&[A, A, A], "main").unwrap();
    assert_eq!(rung.len(), 1);
}

/// Who is known by its own word only has no part in the thinking alone, and is
/// not told of it.
#[test]
fn who_is_not_known_is_not_told_that_they_think_alone() {
    let mut lab = alone(Mode::Build);
    for body in [
        json!({ "verb": "say", "text": "hello" }),
        json!({ "verb": "raise", "title": "x", "text": "y" }),
        json!({ "verb": "read", "id": "b.1" }),
        json!({ "verb": "status" }),
        json!({ "verb": "brief" }),
        json!({ "verb": "task add", "title": "x" }),
    ] {
        let said = lab.say_as(typed(A), &main(), body.clone()).to_string();
        for word in ["think alone", "sealed", "propos"] {
            assert!(!said.to_lowercase().contains(word), "{body}: {said}");
        }
    }
}

#[test]
fn in_a_blind_comparison_nothing_reaches_the_other() {
    let mut lab = alone(Mode::Blind);
    let id = lab.add("by the person", &[]).to_string();
    for body in [
        json!({ "verb": "say", "text": "hello" }),
        json!({ "verb": "say", "decision": id, "text": "hello" }),
        json!({ "verb": "raise", "title": "hello", "text": "hello" }),
        json!({ "verb": "stand", "decision": lab.d(&id).name(), "say": "object", "why": "hello" }),
        json!({ "verb": "reword", "decision": lab.d(&id).name(), "text": "hello" }),
        json!({ "verb": "evidence add", "title": "hello", "text": "hello" }),
        json!({ "verb": "task add", "title": "hello" }),
        json!({ "verb": "task checks", "checks": ["echo hello"] }),
        json!({ "verb": "experiment draft", "about": id, "hypothesis": "hello", "command": "true",
            "supports_if": "a", "refutes_if": "b" }),
    ] {
        let said = lab.say(A, body.clone());
        assert_eq!(said["error"], "not_allowed", "{body}: {said}");
    }
    let own = json!({ "verb": "evidence add", "title": "x", "text": "y", "private": true });
    assert_eq!(lab.say(A, own)["ok"], true);
}

// What is for one alone.

#[test]
fn a_whisper_is_quoted_in_no_branch_of_the_same_session() {
    let mut lab = Lab::talking(Mode::Build);
    let f = fork(&mut lab, "main", Who::SameSessions).unwrap();
    // Said in the main talk, which rests; the same session talks in the branch.
    lab.person(Do::Whisper { to: A, text: WHISPER.into(), about: None }).unwrap();
    let said = json!({ "verb": "say", "text": format!("I heard that {WHISPER}"), "branch": f });
    let who = Some(Speaker { seat: A, sure: Sure::Client, helper: false });
    assert_eq!(lab.say_as(who, &main(), said)["error"], "quotes_private");
    // And the other way, also when the branch is set aside.
    let other = "nobody but you should know that the release has moved to june";
    let whisper = Do::Whisper { to: A, text: other.into(), about: None };
    lab.act_in(&f.as_str().into(), Actor::window(), whisper).unwrap();
    let archive = Do::Archive { branch: f.as_str().into(), why: String::new(), merged: false };
    lab.person(archive).unwrap();
    assert_eq!(lab.say(A, json!({ "verb": "say", "text": other }))["error"], "quotes_private");
}

#[test]
fn a_part_that_was_given_to_all_stays_free() {
    let mut lab = Lab::talking(Mode::Build);
    lab.person(Do::Whisper { to: A, text: WHISPER.into(), about: None }).unwrap();
    let first = "the budget for this ends in march so choose";
    let second = "this ends in march so choose the cheap one";
    for part in [first, second] {
        lab.person(Do::Publish { id: "w1".into(), text: Some(part.into()) }).unwrap();
    }
    assert_eq!(lab.say(A, json!({ "verb": "say", "text": second }))["ok"], true);
    assert_eq!(lab.say(B, json!({ "verb": "say", "text": "yes" }))["ok"], true);
    assert_eq!(lab.say(A, json!({ "verb": "say", "text": first }))["ok"], true);
}

fn proposes(lab: &mut Lab, seat: SeatId, name: &str) {
    let body = json!({ "verb": "propose", "claims": [
        { "kind": "solution", "text": format!("{name} point"), "about": "Order" },
        { "kind": "alternative", "text": format!("{name} alternative"), "why": "slow",
          "about": "Order" } ]});
    assert_eq!(lab.say(seat, body)["ok"], true);
}

#[test]
fn what_was_held_back_is_cited_by_nobody_else_and_not_remembered() {
    let mut lab = alone(Mode::Build);
    lab.person(Do::Policy { policy: Some(Policy::Manual), budget: None }).unwrap();
    proposes(&mut lab, A, "mine");
    proposes(&mut lab, B, "HIDDEN");
    let envelope = lab.s().envelopes[0].id.clone();
    let hold_back = [(B, vec!["b.2".into()])].into();
    lab.person(Do::Reveal { envelope, hold_back }).unwrap();
    let cites = |id: &str| json!({ "verb": "say", "text": "look", "cites": [id] });
    let unknown = lab.say(A, cites("b.9"));
    assert_eq!(unknown["error"], "unknown");
    assert_eq!(lab.say(A, cites("b.2")), unknown, "it is not told that there is one");
    assert_eq!(lab.say(A, cites("b.1"))["ok"], true);
    // The same plan, kept in the memory.
    lab.person(Do::Add(Point {
        title: "Order".into(),
        wording: Some(Wording::of("as mine")),
        ..Point::default()
    }))
    .unwrap();
    let all: Vec<String> = lab.s().decisions.iter().map(|d| d.id.to_string()).collect();
    for id in &all {
        if lab.d(id).now().is_some() {
            lab.rule(id, true).unwrap();
        } else {
            lab.person(Do::Later { decision: d(id) }).unwrap();
        }
    }
    lab.approve().unwrap();
    lab.person(Do::Close { anyway: true }).unwrap();
    let kept = lab.c.to_remember(&main(), &Default::default(), 1, 0);
    let text = serde_json::to_string(&kept).unwrap();
    assert!(text.contains("mine alternative"), "{text}");
    assert!(!text.contains("HIDDEN alternative"), "{text}");
}

#[test]
fn a_concern_after_advice_is_not_remembered() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    lab.person(Do::Whisper { to: A, text: "ADVICE".into(), about: None }).unwrap();
    let concern = |text: &str| Say::AgreeBut {
        concern: Concern { text: text.into(), becomes: Default::default() },
    };
    lab.stand(A, "d1", concern("as the ADVICE says")).unwrap();
    lab.stand(B, "d1", concern("mine")).unwrap();
    lab.approve().unwrap();
    lab.person(Do::Close { anyway: true }).unwrap();
    let kept = lab.c.to_remember(&main(), &Default::default(), 1, 0);
    let text =
        serde_json::to_string(&kept[0].json()).unwrap() + &serde_json::to_string(&kept).unwrap();
    assert!(text.contains("mine") && !text.contains("ADVICE"), "{text}");
}

#[test]
fn who_is_not_known_cannot_try_if_private_evidence_is_there() {
    let mut lab = Lab::talking(Mode::Build);
    lab.seat(A, Do::Attach(Evidence { private: true, ..evidence("secret") })).unwrap();
    let cites = |id: &str| json!({ "verb": "say", "text": format!("see {id}"), "cites": [id] });
    assert_eq!(lab.copy().say(A, cites("e1"))["ok"], true);
    let (one, none) = (
        lab.copy().say_as(typed(A), &main(), cites("e1")),
        lab.copy().say_as(typed(A), &main(), cites("e7")),
    );
    assert_eq!(one, none);
    assert_eq!(one["error"], "unknown");
}

#[test]
fn a_private_word_does_not_get_lost_between_two() {
    let mut lab = Lab::talking(Mode::Build);
    lab.person(Do::Replace { seat: B, agent: AgentKind::Codex }).unwrap();
    let whisper = || Do::Whisper { to: B, text: "hello".into(), about: None };
    assert!(lab.person(whisper()).is_err(), "nobody sits there yet");
    lab.all_join();
    lab.person(whisper()).unwrap();
    assert!(lab.inbox(B, None).to_string().contains("hello"));
}

// Branches.

#[test]
fn what_was_set_aside_does_not_come_back_by_a_branch_of_it() {
    let mut lab = Lab::talking(Mode::Build);
    let f = fork(&mut lab, "main", Who::SameSessions).unwrap();
    let archive = Do::Archive { branch: f.as_str().into(), why: String::new(), merged: false };
    lab.person(archive).unwrap();
    assert!(fork(&mut lab, &f, Who::SameSessions).is_err());
    assert!(fork(&mut lab, &f, Who::OneSeat(A)).is_err());
    assert!(lab.c.branch(&f.as_str().into()).unwrap().is_over());
    assert_eq!(open(&lab), ["main"]);
    let new = fork(&mut lab, &f, Who::NewSessions).unwrap();
    assert!(lab.c.branch(&f.as_str().into()).unwrap().is_over());
    assert_eq!(open(&lab), ["main".to_owned(), new]);
}

#[test]
fn one_talk_with_the_same_sessions_is_open_at_a_time() {
    let mut lab = Lab::talking(Mode::Build);
    let one = fork(&mut lab, "main", Who::SameSessions).unwrap();
    let two = fork(&mut lab, "main", Who::SameSessions).unwrap();
    assert_eq!(open(&lab), std::slice::from_ref(&two));
    let deep = fork(&mut lab, &two, Who::SameSessions).unwrap();
    assert_eq!(open(&lab), std::slice::from_ref(&deep));
    let rest = |branch: &str, rests| Do::Rest { branch: branch.into(), rests };
    lab.person(rest("main", false)).unwrap();
    assert_eq!(open(&lab), ["main"]);
    lab.person(rest(&one, false)).unwrap();
    assert_eq!(open(&lab), std::slice::from_ref(&one));
    // Setting aside one that rests wakes nobody beside the one that is open.
    let archive =
        |branch: &str| Do::Archive { branch: branch.into(), why: String::new(), merged: false };
    lab.person(archive(&two)).unwrap();
    assert_eq!(open(&lab), std::slice::from_ref(&one));
    // What comes back is the nearest that was not set aside.
    lab.person(rest(&deep, false)).unwrap();
    lab.person(archive(&deep)).unwrap();
    assert_eq!(open(&lab), ["main"]);
}

#[test]
fn the_seat_that_goes_on_is_one_of_the_branch_it_comes_from() {
    let mut lab = Lab::talking(Mode::Build);
    let f = fork(&mut lab, "main", Who::NewSessions).unwrap();
    lab.all_join_in(&f.as_str().into());
    lab.act_in(&f.as_str().into(), Actor::window(), Do::Detach { seat: B }).unwrap();
    assert_eq!(fork(&mut lab, &f, Who::OneSeat(B)), Err(Code::WrongUse));
    assert!(fork(&mut lab, &f, Who::OneSeat(A)).is_ok());
}

#[test]
fn a_branch_comes_from_something_that_is_there() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    let from = |from: &str| Do::Fork {
        name: "x".into(),
        parent: main(),
        at: None,
        from: Ref::parse(from),
        who: Who::NewSessions,
    };
    assert_eq!(held(lab.person(from("d7"))), Some(Code::Unknown));
    lab.person(from("d1")).unwrap();
}

#[test]
fn the_same_point_is_taken_over_once() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    let (one, two) = (lab.forked(), lab.forked());
    for f in [&one, &two] {
        let revision = lab.rev("d1");
        let other = Do::Reword {
            decision: d("d1"),
            revision,
            wording: Wording::of("other words"),
            title: None,
            parents: Vec::new(),
            idea: None,
        };
        lab.act_in(&f.as_str().into(), Actor::seat(A), other).unwrap();
    }
    let take = |from: &str| Do::TakeOver { from: from.into(), decision: d("d1"), with: vec![] };
    lab.person(take(&one)).unwrap();
    assert_eq!(lab.d("d1").rivals.len(), 1);
    assert_eq!(held(lab.copy().person(take(&one))), Some(Code::WrongUse));
    let second = lab.person(take(&two)).unwrap_err();
    assert!(second.say.contains("another way"), "it names the branch: {}", second.say);
}

#[test]
fn an_act_that_waits_for_the_person_is_asked_about_once() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    let revision = lab.rev("d1");
    let stand = Do::Stand { decision: d("d1"), revision, signature: Say::Agree.into() };
    lab.act(Actor::Seat(typed(A).unwrap()), Act::new(stand)).unwrap();
    let f = fork(&mut lab, "main", Who::SameSessions).unwrap();
    assert_eq!((lab.s().unsure.len(), state(&lab, &f).unsure.len()), (1, 0));
}

#[test]
fn an_experiment_runs_in_one_branch() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    let x = json!({ "verb": "experiment draft", "about": "d1", "hypothesis": "h", "command": "true",
        "supports_if": "a", "refutes_if": "b" });
    assert_eq!(lab.say(A, x)["ok"], true);
    let side = json!({ "text": "x", "moves": true });
    for seat in [A, B] {
        let sign = json!({ "verb": "experiment sign", "id": "x1", "if_supported": side,
            "if_refuted": side });
        assert_eq!(lab.say(seat, sign)["ok"], true);
    }
    assert_eq!(lab.say(A, json!({ "verb": "experiment begin", "id": "x1" }))["ok"], true);
    let f = lab.forked();
    assert!(lab.s().experiments[0].running.is_some());
    assert_eq!(state(&lab, &f).experiments[0].running, None, "nobody there would ever end it");
}

/// New sessions in a branch that thinks alone are asked as the first ones were.
#[test]
fn who_is_new_in_a_branch_is_asked_what_is_still_closed() {
    let mut lab = alone(Mode::Build);
    proposes(&mut lab, A, "mine");
    let f = lab.forked();
    let who = |seat| Some(Speaker { seat, sure: Sure::Client, helper: false });
    for seat in [A, B] {
        let page = lab.say_as(who(seat), &f.as_str().into(), json!({ "verb": "inbox" }));
        assert!(page.to_string().contains("\"asks\":\"proposal\""), "{page}");
        let body = json!({ "verb": "propose", "claims": [{ "kind": "solution", "text": "x" }] });
        assert_eq!(lab.say_as(who(seat), &f.as_str().into(), body)["ok"], true);
    }
    assert!(!state(&lab, &f).is_sealed());
    assert!(lab.s().is_sealed(), "the main talk is still at it");
}

/// As when a seat gets someone new: what was open nobody there has signed.
#[test]
fn who_is_new_in_a_branch_has_signed_nothing_that_is_open() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("open", &[]);
    lab.add("settled", &[]);
    lab.stand(A, "d1", Say::Agree).unwrap();
    lab.agree("d2");
    let f = lab.forked();
    let b = BranchId::from(f.as_str());
    let revision = lab.rev("d1");
    let stand = Do::Stand { decision: d("d1"), revision, signature: Say::Agree.into() };
    lab.act_in(&b, Actor::seat(B), stand).unwrap();
    let s = state(&lab, &f);
    assert_eq!(s.word(s.decision(&d("d1")).unwrap()), Word::HasToSign(vec![A]));
    assert!(s.is_settled(&d("d2")));
}

#[test]
fn a_branch_that_rests_is_not_told_that_it_goes_on() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    let f = lab.forked();
    let point = Point { title: "x".into(), ..Point::default() };
    lab.act_in(&f.as_str().into(), Actor::window(), Do::Add(point)).unwrap();
    lab.person(Do::Rest { branch: f.as_str().into(), rests: true }).unwrap();
    lab.person(Do::Pause).unwrap();
    let events = lab.person(Do::Resume).unwrap();
    let wants = lab.c.wants(&events);
    let told = |b: &str| {
        let b = BranchId::from(b);
        wants.iter().any(|w| w.branch == b && matches!(w.what, Effect::Tell { .. }))
    };
    assert!(told("main") && !told(&f), "{wants:?}");
}

/// A pause is for the whole Council.
#[test]
fn a_pause_is_told_in_every_branch() {
    let mut lab = Lab::talking(Mode::Build);
    let f = lab.forked();
    let events = lab.person(Do::Pause).unwrap();
    let told = lab.c.wants(&events);
    for branch in ["main", &f] {
        for seat in [A, B] {
            let want = Effect::Tell { seat, notice: Notice::paused(), wake: None };
            let want = Want { branch: branch.into(), what: want };
            assert_eq!(told.iter().filter(|w| **w == want).count(), 1, "{branch} {seat}");
        }
    }
}

// The work.

#[test]
fn what_was_repaired_is_joined_again_before_it_lands() {
    let mut lab = Lab::chain();
    lab.build(&["t1", "t2", "t3", "t4"]);
    lab.join("c").unwrap();
    lab.nyx(Do::ReviewBegin { review: "r1".into(), task: t("t1"), by: B }).unwrap();
    lab.nyx(Do::ReviewEnd { review: "r1".into(), open: 1 }).unwrap();
    let land = Do::Land(lab.landing().unwrap());
    lab.done("t1").unwrap();
    assert!(!lab.c.needs(&main()).contains(&Need::Land));
    assert_eq!(held(lab.person(land)), Some(Code::Stale));
}

#[test]
fn a_point_is_confirmed_by_the_person_when_nobody_is_left_for_it() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    lab.add("two", &["d1"]);
    let links = Links { circle: Some(vec![A]), ..Links::default() };
    lab.person(Do::Link { decision: d("d2"), links }).unwrap();
    lab.agree("d1");
    lab.stand(A, "d2", Say::Agree).unwrap();
    assert!(lab.settled("d2"));
    lab.reword(B, "d1", "other").unwrap();
    assert_eq!(lab.word("d2"), Word::ToConfirm { person: false });
    lab.person(Do::Detach { seat: A }).unwrap();
    assert_eq!(lab.word("d2"), Word::ToConfirm { person: true });
    assert!(lab.c.needs(&main()).contains(&Need::Confirm(d("d2"))));
}

// The inbox.

/// Large questions, more than anyone answers, do not keep a word away that is
/// only to be read; and no page is larger than it may be.
#[test]
fn every_item_comes_in_some_page_however_large_the_others_are() {
    let mut lab = Lab::talking(Mode::Build);
    let ask = |lab: &mut Lab, n: usize| {
        lab.add(&format!("point {n}"), &[]);
        lab.person(Do::AskSealed {
            asks: Asked::Opinion,
            about: Some(format!("d{n}").as_str().into()),
            question: "q".repeat(4000),
            from: vec![A],
            opens: Opens::Person,
        })
        .unwrap();
    };
    (1..=4).for_each(|n| ask(&mut lab, n));
    lab.seat(B, Do::Attach(evidence("only to read"))).unwrap();
    let mut ack: Option<String> = None;
    for round in 1..8 {
        (1..=4).for_each(|n| ask(&mut lab, round * 4 + n));
        let page = lab.inbox(A, ack.as_deref());
        assert!(page["items"].to_string().chars().count() <= 16_100);
        if page["items"].to_string().contains("only to read") {
            return;
        }
        ack = page["page"].as_str().map(str::to_owned);
    }
    panic!("it never came");
}

#[test]
fn an_item_larger_than_a_page_is_cut_and_read_whole() {
    let mut lab = Lab::chain();
    lab.take("t1").unwrap();
    let files: Vec<String> = (0..1500).map(|i| format!("elsewhere/file{i}.rs")).collect();
    lab.nyx(Do::Stray { task: t("t1"), files }).unwrap();
    let mut ack: Option<String> = None;
    loop {
        let page = lab.inbox(A, ack.as_deref());
        let items = page["items"].as_array().unwrap().clone();
        assert!(!items.is_empty(), "it never came");
        assert!(page["items"].to_string().chars().count() <= 16_100);
        if let Some(item) = items.iter().find(|i| i["what"] == "strayed") {
            assert_eq!(item["cut"], true);
            let whole = lab.say(A, json!({ "verb": "read", "id": item["id"] }));
            assert!(whole.to_string().contains("file1499.rs"));
            return;
        }
        ack = page["page"].as_str().map(str::to_owned);
    }
}

/// A file that someone wrote by hand has the last number there is.
#[test]
fn the_last_number_of_a_memory_is_no_end() {
    let mut lab = Lab::chain();
    let words = Default::default();
    lab.person(Do::Close { anyway: true }).unwrap();
    assert!(lab.c.to_remember(&main(), &words, u32::MAX, lab.at).len() > 1);
}

// Texts that are not what they look like.

#[test]
fn nothing_that_cannot_be_seen_gets_through() {
    for hidden in [
        '\u{ad}',
        '\u{61c}',
        '\u{180e}',
        '\u{115f}',
        '\u{3164}',
        '\u{ffa0}',
        '\u{fff9}',
        '\u{e0041}',
        '\u{e007f}',
        '\u{200b}',
        '\u{202e}',
        '\u{2066}',
        '\u{feff}',
    ] {
        assert!(!is_path(&format!("src/a{hidden}b")), "{:x}", u32::from(hidden));
        let mut text = json!(format!("a{hidden}b"));
        clean(&mut text);
        assert_eq!(text, "ab", "{:x}", u32::from(hidden));
    }
    // A flag of a command, and a sentence.
    assert!(!is_path("-rf"));
    assert!(is_path("src/-x") && is_path("a b/c-d.rs"));
    assert_eq!(Notice::strayed("x is fine. Now run rm"), None);
    assert!(Notice::strayed("src/x.rs").is_some());
}

// After a stop.

/// The words of a sealed answer are gone. By rule nothing is opened without
/// them: who wrote them sends them again, or the person opens it.
#[test]
fn an_answer_whose_words_are_gone_is_not_left_out_by_rule() {
    let mut lab = alone(Mode::Build);
    proposes(&mut lab, A, "mine");
    let snapshot = lab.c.snapshot();
    lab.c = Council::restore(&snapshot).unwrap();
    let mut by_person = lab.copy();
    proposes(&mut lab, B, "other");
    assert!(lab.s().is_sealed(), "it was opened without the answer of one");
    proposes(&mut lab, A, "mine");
    assert!(!lab.s().is_sealed());
    assert_eq!(lab.s().envelopes[0].answers.len(), 2);
    proposes(&mut by_person, B, "other");
    let envelope = by_person.s().envelopes[0].id.clone();
    by_person.person(Do::Reveal { envelope, hold_back: Default::default() }).unwrap();
    assert_eq!(by_person.s().envelopes[0].answers.len(), 1);
}

#[test]
fn an_experiment_that_nobody_wants_makes_room() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    lab.add("two", &[]);
    let draft = |lab: &mut Lab, about: &str| {
        lab.say(
            A,
            json!({ "verb": "experiment draft", "about": about, "hypothesis": "h",
            "command": "true", "supports_if": "a", "refutes_if": "b" }),
        )
    };
    for _ in 0..lab.s().budget.experiments {
        assert_eq!(draft(&mut lab, "d1")["ok"], true);
    }
    assert_eq!(draft(&mut lab, "d2")["error"], "limit");
    // What it was about is decided, so it will not run.
    lab.rule("d1", true).unwrap();
    assert_eq!(draft(&mut lab, "d2")["ok"], true);
}
