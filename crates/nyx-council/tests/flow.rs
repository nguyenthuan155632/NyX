//! Whole Councils from the first word to the last, as the agents have them:
//! all that they do goes through the wire.

mod common;

use std::collections::BTreeMap;

use common::*;
use nyx_council::*;
use serde_json::{Value, json};

fn start(mode: Mode) -> Start {
    let mut start =
        Start::new("Make the phone edit reviews", mode, &[AgentKind::Claude, AgentKind::Codex]);
    start.shared = true;
    start.wakes = true;
    start.policy = Policy::Adaptive;
    start.ground = Ground {
        base: "b0".into(),
        target: "refs/heads/main".into(),
        tip: "b0".into(),
        ..Ground::default()
    };
    start
}

fn ok(answer: Value) -> Value {
    assert_eq!(answer["ok"], true, "{answer}");
    answer
}

fn error(answer: &Value) -> &str {
    answer["error"].as_str().unwrap_or("none")
}

/// Reads all pages to the end.
fn read_all(lab: &mut Lab, seat: SeatId) -> Vec<Value> {
    let mut all = Vec::new();
    let mut page = ok(lab.inbox(seat, None));
    for _ in 0..50 {
        let Some(id) = page["page"].as_str().map(str::to_owned) else { return all };
        all.extend(page["items"].as_array().unwrap().clone());
        page = ok(lab.inbox(seat, Some(&id)));
    }
    panic!("it has no end");
}

fn whats(items: &[Value]) -> Vec<&str> {
    items.iter().filter_map(|i| i["what"].as_str()).collect()
}

fn proposal(who: &str) -> Value {
    json!({ "verb": "propose", "summary": format!("by {who}"), "claims": [
        { "kind": "solution", "about": "What is sent", "text": format!("Operations, {who}"),
          "why": "small", "evidence": ["src/a.rs:12"], "would_change_if": "two cannot be ordered" },
        { "kind": "solution", "about": "Order", "text": format!("By the clock, {who}"), "why": "w" },
        { "kind": "risk", "text": format!("A risk, {who}"), "why": "w" } ]})
}

fn agree(lab: &mut Lab, id: &str) {
    for seat in lab.s().members() {
        let name = lab.d(id).name();
        ok(lab.say(seat, json!({ "verb": "stand", "decision": name, "say": "agree" })));
    }
}

fn answer_all(lab: &mut Lab, asks: Asked, answer: Value) {
    let envelope = lab.s().waiting(asks).unwrap_or_else(|| panic!("{asks:?} is not asked")).clone();
    for seat in envelope.from {
        let mut body = answer.clone();
        body["verb"] = "answer".into();
        body["envelope"] = json!(envelope.id);
        ok(lab.say(seat, body));
    }
}

/// From the proposals to two rows, of which the second is disputed.
fn compared() -> Lab {
    let mut lab = Lab::new(start(Mode::Build));
    lab.all_join();
    assert_eq!(lab.s().phase, Phase::Alone);
    assert!(!ok(lab.say(A, proposal("one")))["open"].as_bool().unwrap());
    assert!(ok(lab.say(B, proposal("two")))["open"].as_bool().unwrap());
    assert_eq!(lab.s().phase, Phase::Revealed);
    ok(lab.say(
        A,
        json!({ "verb": "map", "map": [
        { "mine": "a.1", "theirs": "b.1", "is": "same" },
        { "mine": "a.2", "theirs": "b.2", "is": "conflicts", "title": "Order of operations" } ]}),
    ));
    ok(lab.say(
        B,
        json!({ "verb": "map", "map": [
        { "mine": "b.1", "theirs": "a.1", "is": "same" },
        { "mine": "b.2", "theirs": "a.2", "is": "conflicts" } ]}),
    ));
    assert_eq!(lab.s().phase, Phase::Talking);
    assert_eq!(lab.word("d2"), Word::Disputed);
    lab
}

fn settled() -> Lab {
    let mut lab = compared();
    agree(&mut lab, "d1");
    let by = |lab: &mut Lab, text: &str| {
        lab.say(
            A,
            json!({
        "verb": "say", "decision": "d2", "text": text, "kind": "counter", "brings": "claim" }),
        )
    };
    let said = ok(by(&mut lab, "Two phones have no clock in common."));
    assert_eq!((&said["turn"], &said["next"]), (&json!("d2.1"), &json!("other")));
    assert_eq!(error(&by(&mut lab, "And another thing.")), "not_your_turn");
    ok(lab
        .say(B, json!({ "verb": "reword", "decision": "d2", "text": "By the count of the Mac" })));
    agree(&mut lab, "d2");
    lab
}

fn built() -> Lab {
    let mut lab = settled();
    assert_eq!(lab.s().phase, Phase::Approval);
    assert!(lab.c.needs(&main()).is_empty(), "while the work is cut nothing is to be approved");
    answer_all(
        &mut lab,
        Asked::Split,
        json!({ "tasks": [
        { "key": "x", "title": "Mac", "owner": "a", "carries_out": ["d1", "d2"], "area": ["src/mac"] },
        { "key": "y", "title": "Phone", "owner": "b", "carries_out": ["d1"], "needs": ["x"],
          "area": ["src/phone"] } ]}),
    );
    assert!(matches!(lab.c.needs(&main())[0], Need::Approve { .. }));
    lab.person(Do::SetChecks { checks: vec![Check::of("cargo test")] }).unwrap();
    lab.approve().unwrap();
    assert_eq!(lab.s().phase, Phase::Building);
    assert_eq!(error(&lab.say(B, json!({ "verb": "task take t2" }))), "held");
    for (seat, task, file) in [(A, "t1", "src/mac/x.rs"), (B, "t2", "src/phone/x.rs")] {
        work(&mut lab, seat, task, file);
    }
    assert!(lab.c.needs(&main()).contains(&Need::Join));
    lab
}

fn work(lab: &mut Lab, seat: SeatId, task: &str, file: &str) {
    ok(lab.say(seat, json!({ "verb": "task", "do": "take", "task": task })));
    ok(lab.say(seat, json!({ "verb": "task", "do": "done", "task": task, "files": [file] })));
    let made =
        Made { commit: format!("c-{task}-{}", lab.c.seq).as_str().into(), patch: "p".into() };
    lab.nyx(Do::CommitSeen { task: t(task), made }).unwrap();
}

fn join(lab: &mut Lab, commit: &str) {
    let branches = [(A, "tip-a".into()), (B, "tip-b".into())].into();
    lab.nyx(Do::JoinBegin { branches }).unwrap();
    let commit = Some(commit.into());
    lab.nyx(Do::JoinEnd { commit, conflicts: Vec::new(), repairs: None, found: false }).unwrap();
}

fn checks(lab: &mut Lab, commit: &str, passed: bool, files: &[&str]) -> Vec<Want> {
    let from = lab.c.seq;
    ok(lab.say(
        A,
        json!({ "verb": "evidence add", "title": "Checks", "command": "cargo test",
        "text": "12 tests", "commit": commit, "passed": passed, "files": files }),
    ));
    let new: Vec<Event> = lab.c.log().events().filter(|e| e.seq > from).cloned().collect();
    lab.c.wants(&new)
}

fn review(lab: &mut Lab, wants: &[Want], open: u32) {
    let all: Vec<_> = wants
        .iter()
        .filter_map(|w| match &w.what {
            Effect::StartReview { task, by } => Some((task.clone(), *by)),
            _ => None,
        })
        .collect();
    assert_eq!(all, [(t("t1"), B), (t("t2"), A)], "each looks at what the other made");
    for (task, by) in &all {
        let review = format!("r-{task}");
        lab.nyx(Do::ReviewBegin { review, task: task.clone(), by: *by }).unwrap();
    }
    for (i, (task, _)) in all.iter().enumerate() {
        let open = if i == 0 { open } else { 0 };
        lab.nyx(Do::ReviewEnd { review: format!("r-{task}"), open }).unwrap();
    }
}

#[test]
fn from_the_objective_to_the_landing() {
    let mut lab = built();
    join(&mut lab, "j1");
    assert_eq!(lab.s().phase, Phase::Joining);
    assert!(whats(&read_all(&mut lab, A)).contains(&"checks"));

    // Red: who made the file that fails repairs it.
    checks(&mut lab, "j1", false, &["src/phone/x.rs"]);
    assert_eq!(lab.s().phase, Phase::Building);
    assert!(whats(&read_all(&mut lab, B)).contains(&"repair"));
    assert!(!whats(&read_all(&mut lab, A)).contains(&"repair"));
    work(&mut lab, B, "t2", "src/phone/x.rs");

    // Where it is not clear, each says it without the other.
    join(&mut lab, "j2");
    checks(&mut lab, "j2", false, &[]);
    answer_all(&mut lab, Asked::Whose, json!({ "task": "t1", "why": "It is the digest." }));
    assert!(whats(&read_all(&mut lab, A)).contains(&"repair"));
    work(&mut lab, A, "t1", "src/mac/x.rs");
    assert!(lab.c.needs(&main()).contains(&Need::JoinFailed), "twice without success");

    join(&mut lab, "j3");
    let wants = checks(&mut lab, "j3", true, &[]);
    assert_eq!(lab.s().phase, Phase::Review);
    review(&mut lab, &wants, 1);
    assert_eq!(lab.s().phase, Phase::Building);
    assert!(whats(&read_all(&mut lab, A)).contains(&"repair"));
    work(&mut lab, A, "t1", "src/mac/x.rs");
    join(&mut lab, "j4");
    let wants = checks(&mut lab, "j4", true, &[]);
    review(&mut lab, &wants, 0);
    assert_eq!(lab.s().phase, Phase::Result);
    assert_eq!(lab.c.needs(&main()), [Need::Land]);

    // To land is an act apart, and from a phone only if that was allowed.
    let landing = lab.landing().unwrap();
    let phone = Actor::Person(Person::Phone("p1".into()));
    let did = lab.act(phone, Do::Land(landing.clone()).into());
    assert_eq!(code(did), Some(Code::NotAllowed));
    assert_eq!(code(lab.seat(A, Do::Land(landing.clone()))), Some(Code::NeedsPerson));
    let events = lab.person(Do::Land(landing.clone())).unwrap();
    assert_eq!(lab.c.wants(&events)[0].what, Effect::Land { how: How::Merge });
    lab.person(Do::Landed { landing, found: false }).unwrap();
    assert!(lab.c.needs(&main()).is_empty());

    // What is kept of it, and from a line back to the first idea.
    let kept = lab.c.to_remember(&main(), &BTreeMap::new(), 1, lab.at);
    let titles: Vec<_> = kept.iter().map(|k| k.title.as_str()).collect();
    assert_eq!(titles, ["What is sent", "Order of operations"]);
    let commit = lab.s().task(&t("t1")).unwrap().commits[0].commit.0.clone();
    let line = why(lab.s(), &commit, "").unwrap();
    assert_eq!((line.task, line.decisions), (t("t1"), vec![d("d1"), d("d2")]));
    assert!(!line.claims.is_empty());
}

#[test]
fn joining_has_a_seat_a_code_and_one_use() {
    let mut lab = Lab::new(start(Mode::Build));
    let code = lab.s().seat(A).unwrap().invitation.as_ref().unwrap().code.clone();
    let caller = |session: &str| wire::Caller {
        who: Some(Speaker { seat: A, sure: Sure::Client, helper: false }),
        occupant: Some(occupant(AgentKind::Claude, session)),
        ..wire::Caller::default()
    };
    let say = |lab: &mut Lab, session: &str, code: &str| {
        let body = json!({ "verb": "join", "args": [code] });
        let reply = wire::serve(
            &lab.c,
            &lab.answers,
            &wire::Shelf::default(),
            &caller(session),
            &body,
            lab.at,
            &mut lab.dice,
        );
        lab.c = reply.after;
        reply.answer
    };
    assert_eq!(say(&mut lab, "s1", "jc_wrong")["ok"], false);
    let joined = ok(say(&mut lab, "s1", &code));
    assert_eq!(joined["seat"], "a");
    assert_eq!(joined["known"], "client");
    assert_eq!(joined["wait_max"], 25);
    assert_eq!(joined["other"], "the other participant");
    assert!(joined["brief"].as_str().unwrap().contains("You have seat a"));
    let can = joined["can"].as_array().unwrap();
    assert!(!can.contains(&"recall".into()), "the memory was not opened");
    assert_eq!(say(&mut lab, "s2", &code)["ok"], false, "a code is good once");
}

#[test]
fn a_message_without_a_seat_gets_help_and_nothing_else() {
    let mut lab = settled();
    for verb in wire::VERBS {
        let answer = lab.say_as(None, &main(), json!({ "verb": verb.name }));
        if verb.name == "help" {
            ok(answer);
        } else {
            assert_eq!(answer["ok"], false, "{}: {answer}", verb.name);
            assert!(!answer.to_string().contains("phone"), "{answer}");
        }
    }
}

#[test]
fn a_deadlock_has_two_positions_and_goes_to_the_person() {
    let mut lab = compared();
    for (seat, text) in [(A, "By the clock"), (B, "By the count")] {
        ok(lab.say(seat, json!({ "verb": "say", "decision": "d2", "text": text })));
    }
    let name = match lab.s().topic(&d("d2")).ended {
        Some(_) => None,
        None => lab.s().topic(&d("d2")).next,
    };
    if let Some(next) = name {
        ok(lab.say(next, json!({ "verb": "say", "decision": "d2", "text": "As I said before" })));
    }
    assert!(lab.s().topic(&d("d2")).ended.is_some(), "nothing new, twice");
    answer_all(
        &mut lab,
        Asked::Position,
        json!({
        "text": "Mine holds", "would_change_if": "a test fails", "if_wrong": "one day" }),
    );
    answer_all(&mut lab, Asked::Fair, json!({ "fair": true }));
    assert!(lab.c.needs(&main()).contains(&Need::Decide(d("d2"))));
    let card = deadlock(lab.s(), &d("d2")).unwrap();
    assert_eq!(card.positions.len(), 2);
    assert!(card.positions.iter().all(|p| p.fair == Some(true)));
    assert!(!card.ways.is_empty());
    // The person gives it words of its own.
    lab.person(Do::Reword {
        decision: d("d2"),
        revision: Rev::default(),
        wording: Wording::of("By the count"),
        title: None,
        parents: Vec::new(),
        idea: None,
    })
    .unwrap();
    assert!(lab.settled("d2"));
    assert!(!lab.c.needs(&main()).contains(&Need::Decide(d("d2"))));
}

#[test]
fn sides_are_switched_once_and_bind_nobody() {
    let mut lab = compared();
    lab.person(Do::SwitchSides { decision: d("d2") }).unwrap();
    for (seat, text) in [(A, "The count is simple"), (B, "The clock is there already")] {
        ok(lab.say(seat, json!({ "verb": "say", "decision": "d2", "text": text })));
    }
    let assigned: Vec<_> = lab.s().turns.iter().filter(|t| t.assigned).cloned().collect();
    assert_eq!(assigned.len(), 2);
    let reference = assigned[0].id.to_string();
    let answer = lab.say(
        B,
        json!({
        "verb": "say", "decision": "d2", "text": "So you agree", "cites": [reference] }),
    );
    assert_eq!(error(&answer), "assigned");
    answer_all(&mut lab, Asked::Opinion, json!({ "choice": "the count", "why": "One clock" }));
    let again = lab.person(Do::SwitchSides { decision: d("d2") });
    assert_eq!(code(again), Some(Code::Limit));
    assert!(!lab.settled("d2"));
}

#[test]
fn a_third_idea_says_what_it_needs_that_neither_had() {
    let mut lab = compared();
    lab.person(Do::ThirdIdea { decision: d("d2") }).unwrap();
    answer_all(&mut lab, Asked::Objection, json!({ "text": "It loses edits" }));
    answer_all(&mut lab, Asked::Fair, json!({ "fair": true }));
    let text = "A count for each phone";
    let plain = json!({ "verb": "reword", "decision": "d2", "text": text });
    assert_eq!(error(&lab.say(A, plain.clone())), "wrong_use");
    let mut whole = plain;
    whole["idea"] =
        json!({ "meets": "It loses edits", "needs": "a number per phone", "costs": "8 bytes" });
    ok(lab.say(A, whole));
    assert!(lab.d("d2").now().unwrap().idea.is_some());
}

#[test]
fn a_plan_is_challenged_once_with_another_question_for_each() {
    let mut lab = settled();
    lab.person(Do::Challenge).unwrap();
    let e = lab.s().waiting(Asked::Challenge).unwrap().clone();
    assert_ne!(e.each[&A], e.each[&B]);
    answer_all(&mut lab, Asked::Challenge, json!({}));
    assert_eq!(code(lab.person(Do::Challenge)), Some(Code::Limit));
}

#[test]
fn an_experiment_is_agreed_on_before_it_runs() {
    let mut lab = compared();
    let draft = json!({ "verb": "experiment draft", "about": "d2", "hypothesis": "The clock is late",
        "command": "cargo test clock", "supports_if": "it fails", "refutes_if": "it passes" });
    let id = ok(lab.say(A, draft))["experiment"].as_str().unwrap().to_owned();
    let do_ = |what: &str| json!({ "verb": "experiment", "do": what, "id": id });
    assert_eq!(lab.say(A, do_("begin"))["ok"], false, "not all agreed on it");
    for seat in [A, B] {
        let mut sign = do_("sign");
        sign["if_supported"] = json!({ "text": "I take the count", "moves": seat == B });
        sign["if_refuted"] = json!({ "text": "I take the clock", "moves": seat == A });
        ok(lab.say(seat, sign));
    }
    ok(lab.say(A, do_("begin")));
    let output = ok(lab.say(
        A,
        json!({
        "verb": "evidence add", "title": "Output", "about": ["d2"], "text": "1 failed" }),
    ));
    let mut end = do_("end");
    end["outcome"] = "supports".into();
    end["evidence"] = output["evidence"].clone();
    ok(lab.say(A, end));
    assert!(!lab.settled("d2"), "a result is no signature");
    assert!(!lab.s().experiments[0].results.is_empty());
}

#[test]
fn a_blind_comparison_hides_who_made_what_until_it_is_judged() {
    let mut lab = Lab::new(start(Mode::Blind));
    lab.all_join();
    assert_eq!(lab.s().phase, Phase::Alone);
    let text = "It works, by Claude Code. Tested with 12 tests.";
    answer_all(&mut lab, Asked::Review, json!({ "text": text }));
    assert_eq!(lab.s().phase, Phase::Judging);
    assert!(lab.c.needs(&main()).contains(&Need::Judge));
    let shown = wire::whole(&lab.c, &main(), true, lab.at).unwrap().to_string();
    assert!(!shown.contains("Claude") && !shown.contains("Codex"), "{shown}");
    lab.person(Do::Judge { winner: "X".into(), why: "faster".into() }).unwrap();
    assert_eq!(lab.s().phase, Phase::Result);
    let shown = wire::whole(&lab.c, &main(), true, lab.at).unwrap().to_string();
    assert!(shown.contains("Claude Code"), "{shown}");
}

#[test]
fn a_branch_goes_its_own_way_and_gives_back_what_is_wanted() {
    let mut lab = settled();
    let before = serde_json::to_string(lab.s()).unwrap();
    let b = BranchId::from(lab.forked().as_str());
    let sign = |lab: &mut Lab, id: &str| {
        for seat in [A, B] {
            let revision =
                Rev::hash(&lab.c.state(&b).unwrap().decision(&d(id)).unwrap().now().unwrap().hash);
            let signature = Say::Agree.into();
            lab.act_in(&b, Actor::seat(seat), Do::Stand { decision: d(id), revision, signature })
                .unwrap();
        }
    };
    let revision = lab.rev("d2");
    lab.act_in(
        &b,
        Actor::seat(A),
        Do::Reword {
            decision: d("d2"),
            revision,
            wording: Wording::of("By both"),
            title: None,
            parents: Vec::new(),
            idea: None,
        },
    )
    .unwrap();
    sign(&mut lab, "d2");
    assert_eq!(serde_json::to_string(lab.s()).unwrap(), before, "nothing changed in the main talk");
    lab.person(Do::TakeOver { from: b.clone(), decision: d("d2"), with: Vec::new() }).unwrap();
    let here = lab
        .s()
        .decisions
        .iter()
        .any(|d| d.text() == "By both" || d.rivals.iter().any(|r| r.wording.text == "By both"));
    assert!(here);
    lab.person(Do::Archive { branch: b, why: String::new(), merged: true }).unwrap();
}

#[test]
fn an_operation_is_done_once_and_answered_the_same() {
    let mut lab = compared();
    let body = json!({ "op": "op_1234", "verb": "say", "decision": "d2", "text": "A word" });
    let first = ok(lab.say(A, body.clone()));
    let seq = lab.c.seq;
    let second = ok(lab.say(A, body.clone()));
    assert_eq!(second["turn"], first["turn"]);
    assert_eq!(second["again"], true);
    assert_eq!(lab.c.seq, seq);
    let other = json!({ "op": "op_1234", "verb": "say", "decision": "d2", "text": "Another" });
    assert_eq!(error(&lab.say(A, other.clone())), "op_conflict");
    // After a restart the answers are gone, and the names are still in the log.
    lab.answers = Answers::default();
    let third = ok(lab.say(A, body));
    assert_eq!((&third["again"], &third["result"]), (&json!(true), &json!("recorded")));
    lab.answers = Answers::default();
    assert_eq!(error(&lab.say(A, other)), "op_conflict");
    assert_eq!(lab.c.seq, seq);
}

#[test]
fn a_subagent_reads_and_talks_and_binds_nobody() {
    let mut lab = settled();
    lab.reword(A, "d1", "New words").unwrap();
    let helper = Some(Speaker { seat: A, sure: Sure::Client, helper: true });
    let name = lab.d("d1").name();
    for body in [
        json!({ "verb": "stand", "decision": name, "say": "agree" }),
        proposal("helper"),
        json!({ "verb": "join", "code": "jc_123456" }),
        json!({ "verb": "leave" }),
        json!({ "verb": "reword", "decision": name, "text": "Other words" }),
    ] {
        let answer = lab.say_as(helper, &main(), body.clone());
        assert!(["not_you", "unknown"].contains(&error(&answer)), "{body}: {answer}");
    }
    ok(lab.say_as(helper, &main(), json!({ "verb": "read", "id": "d1@2" })));
    ok(lab.say_as(
        helper,
        &main(),
        json!({ "verb": "evidence add", "title": "Seen", "text": "x" }),
    ));
}

#[test]
fn wrong_use_says_the_right_form() {
    let mut lab = settled();
    for verb in wire::VERBS {
        let helped = ok(lab.say(A, json!({ "verb": verb.name, "args": ["--help"] })));
        assert!(helped.to_string().contains(verb.name));
    }
    let bare = lab.say(A, json!({ "verb": "say" }));
    assert_eq!(error(&bare), "wrong_use");
    assert!(bare["say"].as_str().unwrap().contains("nyx council say d3"), "{bare}");
    let name = lab.d("d1").name();
    assert_eq!(ok(lab.say(A, json!({ "verb": "read", "args": [name] })))["thing"]["id"], "d1");
    assert_eq!(error(&lab.say(A, json!({ "verb": "read", "args": ["d1@1#ffffff"] }))), "unknown");
    assert_eq!(error(&lab.say(A, json!({ "verb": "approve" }))), "needs_person");
    for args in [&["say", "d1", "a", "b"][..], &["nonsense"], &["stand", "d1", "maybe"], &[]] {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        let answer = match wire::from_command(&args, None) {
            Ok(body) => lab.say(A, body),
            Err(refusal) => refusal.json(),
        };
        if args.is_empty() {
            ok(answer);
        } else {
            assert_eq!(error(&answer), "wrong_use", "{args:?}");
            assert!(answer["say"].as_str().unwrap().len() > 20);
        }
    }
}

#[test]
fn what_was_answered_leaves_the_inbox() {
    let mut lab = compared();
    let items = ok(lab.inbox(A, None));
    let has = |page: &Value, need: &str| {
        page["items"].as_array().unwrap().iter().any(|i| i["need"] == need)
    };
    assert!(has(&items, "sign"));
    agree(&mut lab, "d1");
    // The page was never acknowledged, and comes again without what was done.
    let items = ok(lab.inbox(A, None));
    assert!(!has(&items, "sign"), "{items}");
}

#[test]
fn a_brief_is_short_however_old_the_council_is() {
    let mut lab = Lab::talking(Mode::Build);
    lab.person(Do::Objective { text: "Ä long objective. ".repeat(200) }).unwrap();
    for n in 0..42 {
        let id = lab.add(&format!("point {n} {}", "with a long title ".repeat(4)), &[]);
        if n % 3 == 0 {
            lab.agree(id.as_str());
        }
    }
    for seat in [A, B] {
        let brief =
            ok(lab.say(seat, json!({ "verb": "brief" })))["brief"].as_str().unwrap().to_owned();
        assert!(brief.chars().count() <= wire::MAX_BRIEF, "{}", brief.chars().count());
        assert!(brief.contains("NyX Council:"));
        assert!(brief.contains("and 18 more: `inbox`"), "{brief}");
        assert!(brief.contains("14 settled and 28 open points"), "{brief}");
        assert!(brief.contains("more: `read plan`"), "{brief}");
    }
    let whole = wire::whole(&lab.c, &main(), true, lab.at).unwrap().to_string();
    assert!(whole.len() < wire::MAX_WHOLE, "{}", whole.len());
    let entry = wire::entry(&lab.c, true).unwrap().to_string();
    assert!(entry.len() < wire::MAX_ENTRY, "{entry}");
}

#[test]
fn a_phone_reads_in_parts_and_does_only_what_it_may() {
    let mut lab = settled();
    let text = "é".repeat(1100);
    for n in 0..25 {
        lab.person(Do::Say(Words { text: format!("{n} {text}"), ..Words::default() })).unwrap();
    }
    let seen = lab.c.visible_to(&main(), Reader::Phone { told: true }).unwrap();
    let page = wire::phone_turns(&seen, "", None, 20);
    assert_eq!(page["turns"].as_array().unwrap().len(), 20);
    assert_eq!(page["more"], true);
    let before = page["turns"][0]["seq"].as_u64();
    let rest = wire::phone_turns(&seen, "", before, 20);
    assert_eq!((rest["turns"].as_array().unwrap().len(), &rest["more"]), (5, &json!(false)));

    let whole = wire::show(&seen, "plan").unwrap().to_string();
    let mut parts = String::new();
    while parts.len() < whole.len() {
        let part = wire::phone_thing(&seen, "plan", parts.len(), 100).unwrap();
        parts.push_str(part["part"].as_str().unwrap());
    }
    assert_eq!(parts, whole);

    let act = |what: Value| wire::phone_act(&json!({ "op": "op_77", "made": lab.at, "do": what }));
    let approve = act(json!({ "approve": { "plan": lab.standing().id, "without": [] } })).unwrap();
    assert!(act(json!({ "take": { "task": "t1" } })).is_err(), "no act of a seat");
    assert!(wire::phone_act(&json!({ "do": "pause" })).is_err(), "without an `op`");
    let phone = || Actor::Person(Person::Phone("p1".into()));
    let wake = act(json!({ "wakes": { "allowed": true, "limit": 99, "seats": null } })).unwrap();
    assert_eq!(code(lab.act(phone(), wake)), Some(Code::NotAllowed));
    let mut late = approve.clone();
    late.made = Some(lab.at - 25 * 3_600_000);
    assert_eq!(code(lab.act(phone(), late)), Some(Code::Old));
    lab.act(phone(), approve.clone()).unwrap();
    assert!(lab.act(phone(), approve).unwrap().is_empty(), "the same tap, sent once more");
}
