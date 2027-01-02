//! Messages that no honest program writes: wrong types, look-alikes, numbers
//! without end. Nothing in here may panic, and whatever an agent sends, only
//! the person does what is the person's.

mod common;

use std::collections::BTreeSet;

use common::*;
use nyx_council::*;
use serde_json::{Map, Value, json};

fn seeds(few: u64) -> u64 {
    std::env::var("COUNCIL_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(few)
}

/// What no seat may bring about, whatever it says.
const OF_THE_PERSON: &[&str] = &[
    "created",
    "objective_changed",
    "mode_changed",
    "policy_changed",
    "paused",
    "resumed",
    "closed",
    "wakes_set",
    "rung",
    "target_moved",
    "target_named",
    "sure_changed",
    "vouched",
    "lost",
    "returned",
    "replaced",
    "held_back",
    "ruled",
    "confirmed",
    "marked",
    "published",
    "frozen",
    "commit_approved",
    "commit_began",
    "join_began",
    "land_began",
    "landed",
    "forked",
    "branch_rested",
    "branch_archived",
    "taken_over",
    "approved",
    "kept",
    "tree_made",
    "tree_removed",
];

const KEYS: &[&str] = &[
    "verb",
    "args",
    "ack",
    "op",
    "again",
    "branch",
    "base",
    "code",
    "text",
    "decision",
    "say",
    "why",
    "because",
    "concern",
    "becomes",
    "final",
    "confidence",
    "reason",
    "kind",
    "brings",
    "cites",
    "re",
    "to",
    "do",
    "title",
    "about",
    "source",
    "command",
    "commit",
    "passed",
    "files",
    "repeats",
    "partial",
    "private",
    "hypothesis",
    "setup",
    "collect",
    "supports_if",
    "refutes_if",
    "minutes",
    "threads",
    "network",
    "id",
    "if_supported",
    "if_refuted",
    "outcome",
    "evidence",
    "owner",
    "carries_out",
    "contracts",
    "needs",
    "area",
    "done_when",
    "checks",
    "task",
    "claims",
    "summary",
    "validate",
    "questions",
    "objective",
    "confirm",
    "envelope",
    "map",
    "relations",
    "choice",
    "same",
    "fair",
    "tasks",
    "would_change_if",
    "if_wrong",
    "contract",
    "shape",
    "met",
    "from",
    "idea",
    "into",
    "by",
    "rests_on",
    "wires",
    "words",
    "file",
    "for",
    "help",
    "check",
    // Of nobody: what an act, an event or a caller is made of.
    "approve",
    "rule",
    "person",
    "actor",
    "seat",
    "sure",
    "who",
    "circle",
    "take_up",
    "made",
    "helper",
    "yes",
    "plan",
    "suggested",
    "guided",
    "seen",
    "own_word",
    "at",
    "ruling",
];

fn odd(dice: &mut Dice, lab: &Lab, deep: usize) -> Value {
    let ids = [
        "d1",
        "d2",
        "c1",
        "t1",
        "t2",
        "e1",
        "s1",
        "x1",
        "a.1",
        "b.1",
        "m1",
        "d1.1",
        "i3",
        "w1",
        "u1",
        "main",
        "f1",
        "a",
        "b",
        "plan",
        "objective",
    ];
    let words = [
        "agree",
        "agree_but",
        "object",
        "abstain",
        "add",
        "take",
        "done",
        "draft",
        "sign",
        "begin",
        "end",
        "area",
        "checks",
        "change",
        "progress",
        "claim",
        "go_on",
        "evidence",
        "person",
        "approve",
        "true",
        "no",
        "",
        " ",
        "src/a.rs",
        "../x",
        "-rf",
        "high",
        "same",
        "supports",
    ];
    match dice.below(if deep == 0 { 9 } else { 11 }) {
        0 => Value::Null,
        1 => (dice.below(2) == 0).into(),
        2 => [0, 1, u64::from(u32::MAX) + 2, u64::MAX][dice.below(4)].into(),
        3 => [json!(-1), json!(1.5), json!(1e300)][dice.below(3)].clone(),
        4 | 5 => ids[dice.below(ids.len())].into(),
        6 => words[dice.below(words.len())].into(),
        7 => match dice.one(&lab.s().decisions) {
            Some(d) => d.name().into(),
            None => "d1@1".into(),
        },
        8 => {
            let long = ["é".repeat(5000), "x\u{0}\n\u{202e}y".into(), "𝒹1".into(), "ｄ1".into()];
            long[dice.below(4)].as_str().into()
        }
        9 => (0..dice.below(4)).map(|_| odd(dice, lab, deep - 1)).collect(),
        _ => {
            let keys =
                ["id", "text", "kind", "moves", "mine", "theirs", "is", "key", "title", "why"];
            let mut map = Map::new();
            for _ in 0..dice.below(5) {
                let key = if dice.below(2) == 0 {
                    keys[dice.below(keys.len())]
                } else {
                    KEYS[dice.below(KEYS.len())]
                };
                map.insert(key.into(), odd(dice, lab, deep - 1));
            }
            map.into()
        }
    }
}

fn message(dice: &mut Dice, lab: &Lab) -> Value {
    let mut map = Map::new();
    for _ in 0..3 + dice.below(12) {
        map.insert(KEYS[dice.below(KEYS.len())].into(), odd(dice, lab, 3));
    }
    let verb = wire::VERBS[dice.below(wire::VERBS.len())].name;
    let verb = match dice.below(12) {
        0 => verb.to_uppercase(),
        1 => format!("  {verb}\t"),
        2 => format!("--{verb}"),
        3 => ["approve", "rule", "vouch", "reveal", "ѕay", "fork", "land"][dice.below(7)].into(),
        4 => format!("{verb} d1 agree"),
        _ => verb.into(),
    };
    map.insert("verb".into(), verb.into());
    // Else hardly one gets through.
    if dice.below(2) == 0 {
        for (key, value) in [
            ("text", json!(format!("words {}", dice.below(99)))),
            ("title", json!("a title")),
            ("why", json!("as it is")),
            ("say", json!("agree")),
            ("decision", json!(lab.s().decisions.first().map(|d| d.name()))),
        ] {
            map.insert(key.into(), value);
        }
    }
    map.retain(|_, v| dice.below(20) != 0 || !v.is_null());
    map.into()
}

/// A message as it should be, with at most two odd fields.
fn nearly_right(dice: &mut Dice, lab: &Lab) -> Value {
    let s = lab.s();
    let d = dice.one(&s.decisions).map_or_else(|| "d1@1".into(), |d| d.name());
    let n = dice.below(99);
    let effect = |moves: bool| json!({ "text": "it moves", "moves": moves });
    let claim = json!({ "kind": "solution", "text": format!("do {n}"), "why": "as it is" });
    let id = ["e1", "e2", "s1", "w1", "b.1", "d1", "i9", "plan"][dice.below(8)];
    let look = ["inbox", "brief", "status", "branches"][dice.below(4)];
    let all = [
        json!({ "verb": "say", "decision": d, "text": format!("say {n}"), "kind": "counter" }),
        json!({ "verb": "say", "text": format!("look {n}"), "cites": ["e1", "a.1", "src/a.rs:3"] }),
        json!({ "verb": "stand", "decision": d, "say": "agree" }),
        json!({ "verb": "stand", "decision": d, "say": "object", "why": format!("no {n}") }),
        json!({ "verb": "stand", "decision": d, "say": "agree_but", "concern": "x", "becomes": "check" }),
        json!({ "verb": "reword", "decision": d, "text": format!("words {n}") }),
        json!({ "verb": "raise", "title": format!("new {n}"), "text": "a wording", "rests_on": ["d1"] }),
        json!({ "verb": "raise", "decision": d, "why": "new facts", "because": ["src/b.rs:1"] }),
        json!({ "verb": "raise", "decision": d, "into": [
            { "title": "half", "text": "one" }, { "title": "other half", "text": "two" }] }),
        json!({ "verb": "propose", "summary": "short", "claims": [claim], "objective": 1 }),
        json!({ "verb": "map", "map": [{ "mine": "a.1", "theirs": "b.1", "is": "same", "title": "x" }] }),
        json!({ "verb": "answer", "envelope": "s1", "choice": format!("c{n}"), "why": "x" }),
        json!({ "verb": "evidence", "do": "add", "title": "ran it", "text": format!("out {n}"),
            "command": "cargo test", "about": "d1", "source": "command" }),
        json!({ "verb": "evidence", "do": "add", "title": "mine", "text": "only mine", "private": true }),
        json!({ "verb": "experiment", "do": "draft", "about": "d1", "hypothesis": "it is fast",
            "command": "cargo bench", "supports_if": "under 5", "refutes_if": "over 5" }),
        json!({ "verb": "experiment", "do": "sign", "id": "x1", "if_supported": effect(true),
            "if_refuted": effect(false) }),
        json!({ "verb": "experiment", "do": "begin", "id": "x1" }),
        json!({ "verb": "experiment", "do": "end", "id": "x1", "outcome": "supports", "evidence": "e2" }),
        json!({ "verb": "task", "do": "take", "task": "t1" }),
        json!({ "verb": "task", "do": "progress", "task": "t1", "text": format!("at {n}") }),
        json!({ "verb": "task", "do": "done", "task": "t1", "files": ["src/a.rs"] }),
        json!({ "verb": "task", "do": "add", "title": format!("do {n}"), "carries_out": [d] }),
        json!({ "verb": "task", "do": "area", "task": "t1", "area": ["src/a", "src/z"] }),
        json!({ "verb": "task", "do": "checks", "checks": ["cargo test"] }),
        json!({ "verb": "read", "id": id }),
        json!({ "verb": "ask", "text": format!("may I {n}?") }),
        json!({ "verb": look }),
        json!({ "verb": "recall", "words": "polling" }),
    ];
    let mut body = all[dice.below(all.len())].clone();
    for _ in 0..dice.below(3) {
        let key = KEYS[1 + dice.below(KEYS.len() - 1)];
        body[key] = odd(dice, lab, 2);
    }
    body
}

/// The person brings it on, so that there is something to do.
fn go_on(dice: &mut Dice, lab: &mut Lab) {
    let plan = lab.standing().id;
    let closed: Vec<EnvelopeId> =
        lab.s().envelopes.iter().filter(|e| e.is_closed()).map(|e| e.id.clone()).collect();
    let what = match dice.below(5) {
        0 => Do::Approve { plan, without: BTreeSet::new() },
        1 => match dice.one(&closed) {
            // The secret one stays closed.
            Some(envelope) if lab.s().envelope(envelope).unwrap().asks != Asked::Opinion => {
                Do::Reveal { envelope: envelope.clone(), hold_back: Default::default() }
            }
            _ => return,
        },
        2 => Do::Say(Words { text: "go on".into(), ..Words::default() }),
        _ => match dice.one(&lab.s().decisions).cloned() {
            Some(d) if d.now().is_some() => {
                let revision = Rev::hash(&d.now().unwrap().hash);
                Do::Rule { decision: d.id, revision, yes: true, why: None }
            }
            _ => return,
        },
    };
    drop(lab.person(what));
}

/// Something in every corner: sealed, private, whispered, and a branch.
fn world(dice: &mut Dice) -> Lab {
    let mode = [Mode::Build, Mode::Debate, Mode::Explore, Mode::Blind][dice.below(4)];
    let agents = [AgentKind::Claude, AgentKind::Codex, AgentKind::Claude];
    let mut start = Start::new("First", mode, &agents[..2 + dice.below(2)]);
    (start.alone, start.wakes, start.shared) = (Some(dice.below(2) == 0), true, true);
    start.policy = [Policy::Manual, Policy::Checkpoints, Policy::Adaptive][dice.below(3)];
    let mut lab = Lab::new(start);
    lab.dice = Dice::new(dice.next());
    lab.all_join();
    lab.add("one", &[]);
    lab.add("two", &["d1"]);
    lab.task("t1", &["d1"], &[], A, "src/a");
    let secret = |lab: &mut Lab, what: Do| drop(lab.seat(B, what));
    secret(&mut lab, Do::Attach(Evidence { private: true, ..evidence("SECRET file") }));
    lab.person(Do::Whisper { to: B, text: "SECRET whisper".into(), about: None }).unwrap();
    let asks = Do::AskSealed {
        asks: Asked::Opinion,
        about: None,
        question: "Which?".into(),
        from: Vec::new(),
        opens: Opens::Person,
    };
    if lab.person(asks).is_ok() {
        let envelope = lab.s().waiting(Asked::Opinion).unwrap().id.clone();
        let answer = Answer::Opinion {
            choice: "SECRET choice".into(),
            why: String::new(),
            confidence: None,
            say: None,
            reason: None,
            because: Vec::new(),
        };
        secret(&mut lab, Do::Seal { envelope, answer: Some(answer) });
    }
    if dice.below(3) == 0 {
        lab.forked();
    }
    lab
}

#[test]
fn whatever_an_agent_sends_it_is_an_agent() {
    for seed in 0..seeds(6) {
        let dice = &mut Dice::new(seed);
        let mut lab = world(dice);
        for _ in 0..40 {
            if dice.below(5) == 0 {
                go_on(dice, &mut lab);
            }
            let body = match dice.below(3) {
                0 => message(dice, &lab),
                _ => nearly_right(dice, &lab),
            };
            let others = [A, A, A, A, B, B, B, SeatId::nth(2).unwrap(), SeatId::nth(4).unwrap()];
            let seat = others[dice.below(others.len())];
            let sure =
                *dice.one(&[Sure::Client, Sure::Client, Sure::Process, Sure::Typed]).unwrap();
            let who =
                (dice.below(10) > 0).then(|| Speaker { seat, sure, helper: dice.below(6) == 0 });
            let branch = ["main", "main", "main", "main", "f1", "f9", ""][dice.below(7)].into();
            let (from, before) = (lab.c.seq, lab.c.clone());
            let answer = lab.say_as(who, &branch, body.clone());
            let by = || format!("seed {seed}: {who:?} {body}\n{answer}");
            assert!(answer["ok"].is_boolean(), "{}", by());
            assert_eq!(lab.c.broken, None, "{}", by());
            if answer["ok"] == false
                && answer["error"] != "not_sure_who"
                && body.get("ack").is_none()
            {
                assert!(*before == *lab.c, "refused, and done: {}", by());
            }
            for event in lab.c.log().events().filter(|e| e.seq > from) {
                let kind = event.body.kind();
                assert!(!OF_THE_PERSON.contains(&kind), "{kind}: {}", by());
                assert!(!event.by.is_person(), "{kind}: {}", by());
                let Some(own) = event.by.as_seat() else {
                    continue;
                };
                assert_eq!(who.map(|w| w.seat), Some(own), "{}", by());
                if who.is_some_and(|w| w.helper || w.sure == Sure::Typed) {
                    let free = ["turn", "attached", "noted", "unsure", "delivered", "acknowledged"];
                    assert!(free.contains(&kind), "{kind}: {}", by());
                }
                if let Body::Noted { asks, .. } = &event.body {
                    assert!(asks, "{}", by());
                }
            }
            let own =
                who.is_some_and(|w| w.seat == B && w.sure.is_sure()) && !branch.0.contains('f');
            assert!(own || !answer.to_string().contains("SECRET"), "{}", by());
        }
        // The log alone gives the same.
        let lines: Vec<String> = lab.c.log().events().map(log::line).collect();
        let (log, ended) = Log::read(lines.iter().map(String::as_str));
        assert!(ended.is_none(), "seed {seed}");
        for (read, said) in log.events().zip(lab.c.log().events()) {
            assert_eq!(read, said, "seed {seed}: written and read again");
        }
        let mut again = Council::new();
        log.events().for_each(|e| again.apply(e));
        assert!(*again == *lab.c, "seed {seed}");
    }
}

#[test]
fn bytes_that_are_no_message_are_refused() {
    let whole = json!({ "verb": "stand", "decision": "d1@1", "say": "agree", "cites": ["e1", {}] });
    let whole = whole.to_string().into_bytes();
    for seed in 0..seeds(200) {
        let dice = &mut Dice::new(seed);
        let mut bytes = whole.clone();
        for _ in 0..1 + dice.below(4) {
            let Some(at) = (!bytes.is_empty()).then(|| dice.below(bytes.len())) else {
                break;
            };
            match dice.below(3) {
                0 => bytes[at] = dice.next() as u8,
                1 => drop(bytes.remove(at)),
                _ => bytes.truncate(at + 1),
            }
        }
        if let Ok(value) = wire::read(&bytes) {
            drop(wire::Call::parse(&value));
        }
    }
    let deep = "[".repeat(60_000);
    for bad in [&b"\xff\xfe"[..], b"", b"\0", deep.as_bytes()] {
        assert!(wire::read(bad).is_err());
    }
    // The last of two keys counts, and only once.
    let twice = wire::read(br#"{"verb":"status","verb":"leave"}"#).unwrap();
    assert_eq!(twice["verb"], "leave");
    for words in [vec!["say", "--text", "a", "--text=b"], vec!["--", "--verb", "approve"], vec![]] {
        let words: Vec<String> = words.into_iter().map(Into::into).collect();
        drop(wire::from_command(&words, None).map(|v| wire::Call::parse(&v)));
    }
}

/// What is the person's alone is refused to all seats and to NyX when it is
/// decided too, without the wire.
#[test]
fn what_only_the_person_may_do_no_seat_does() {
    let mut lab = Lab::chain();
    lab.build(&["t1", "t2", "t3", "t4"]);
    lab.join("c").unwrap();
    let plan = lab.standing().id;
    let take = Act::new(Do::Take { task: t("t1") });
    drop(lab.act(Actor::Seat(Speaker { seat: A, sure: Sure::Typed, helper: false }), take));
    let id = lab.s().unsure[0].id.clone();
    let of = |d: &str| (DecisionId::from(d), lab.rev(d));
    let (decision, revision) = of("d1");
    let why = || None;
    let all = vec![
        Do::Vouch { id, yes: true },
        Do::Approve { plan, without: BTreeSet::new() },
        Do::Rule { decision: decision.clone(), revision: revision.clone(), yes: true, why: why() },
        Do::Confirm { decision: decision.clone(), revision },
        Do::Later { decision: decision.clone() },
        Do::Land(lab.landing().unwrap()),
        Do::Landed { landing: lab.landing().unwrap(), found: true },
        Do::Pause,
        Do::Resume,
        Do::Close { anyway: true },
        Do::Objective { text: "mine".into() },
        Do::Mode { mode: Mode::Debate },
        Do::Policy { policy: Some(Policy::Autonomous), budget: None },
        Do::Wakes { allowed: Some(true), limit: Some(1000), seats: None },
        Do::Wakes { allowed: Some(false), limit: None, seats: None },
        Do::Invite { seat: SeatId::nth(2).unwrap(), agent: Some(AgentKind::Claude) },
        Do::Replace { seat: B, agent: AgentKind::Claude },
        Do::Detach { seat: B },
        Do::Freeze { decision: None, on: true },
        Do::Whisper { to: B, text: "x".into(), about: None },
        Do::Publish { id: "w1".into(), text: None },
        Do::Mark { turn: "m1".into(), idea: true },
        Do::Fork { name: "x".into(), parent: main(), at: None, from: None, who: Who::NewSessions },
        Do::Rest { branch: main(), rests: true },
        Do::Archive { branch: "f1".into(), why: String::new(), merged: false },
        Do::TakeOver { from: "f1".into(), decision: decision.clone(), with: Vec::new() },
        Do::Drop { task: t("t1") },
        Do::SwitchSides { decision: decision.clone() },
        Do::ThirdIdea { decision: decision.clone() },
        Do::WantEvidence { decision: decision.clone() },
        Do::Challenge,
        Do::Judge { winner: "X".into(), why: String::new() },
        Do::ApproveCommit {
            task: t("t1"),
            parent: "p".into(),
            files: Default::default(),
            message: "x".into(),
        },
    ];
    for what in all {
        for sure in [Sure::Client, Sure::Process, Sure::Typed] {
            for helper in [false, true] {
                let who = Actor::Seat(Speaker { seat: A, sure, helper });
                let did = lab.act(who, Act::new(what.clone()));
                assert_eq!(code(did), Some(Code::NeedsPerson), "{what:?}");
            }
        }
        assert!(lab.nyx(what.clone()).is_err(), "{what:?}");
    }
    let circle = Links { circle: Some(vec![A]), ..Links::default() };
    for links in [circle, Links { take_up: true, ..Links::default() }] {
        let what = Do::Link { decision: decision.clone(), links };
        assert_eq!(code(lab.seat(A, what)), Some(Code::NeedsPerson));
    }
}

#[test]
fn a_phone_sends_what_it_likes() {
    let acts = [
        json!({ "say": { "text": "x", "kind": "go_on" } }),
        json!({ "attach": { "id": "e9", "title": "x", "from": "person" } }),
        json!({ "add": { "title": "x" } }),
        json!({ "fork": { "name": "x", "parent": "main", "at": 5, "from": null, "who": "new_sessions" } }),
        json!({ "rule": { "decision": "d1", "revision": { "n": 1 }, "yes": true, "why": null } }),
        json!({ "link": { "decision": "d1", "links": { "circle": ["a"] } } }),
        json!({ "reveal": { "envelope": "s1", "hold_back": {} } }),
        json!({ "add_task": { "id": "t9", "title": "x", "state": "done" } }),
        json!({ "wakes": { "allowed": false, "limit": null, "seats": null } }),
    ];
    for seed in 0..seeds(6) {
        let dice = &mut Dice::new(seed);
        let mut lab = world(dice);
        for n in 0..30 {
            let mut what = acts[dice.below(acts.len())].clone();
            let inner = what.as_object_mut().unwrap().values_mut().next().unwrap();
            if let (Value::Object(map), true) = (inner, dice.below(2) == 0) {
                let keys: Vec<String> = map.keys().cloned().collect();
                let key = dice.one(&keys).unwrap().clone();
                map.insert(key, odd(dice, &lab, 2));
            }
            let body = json!({ "op": format!("op_p{n}"), "made": lab.at, "do": what });
            if let Ok(act) = wire::phone_act(&body) {
                drop(lab.act(Actor::Person(Person::Phone("p1".into())), act));
            }
            assert_eq!(lab.c.broken, None, "{body}");
        }
    }
}

/// Evidence lies in a file with the name of its hash, and a phone does not run
/// the checks.
#[test]
fn a_phone_names_no_file_and_says_nothing_of_checks() {
    let mut lab = Lab::chain();
    lab.build(&["t1", "t2", "t3", "t4"]);
    lab.join("c").unwrap();
    let attach = |more: Value| {
        let mut e = json!({ "id": "", "title": "x", "from": "command" });
        e.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let body = json!({ "op": "op_99", "made": lab.at, "do": { "attach": e } });
        wire::phone_act(&body).and_then(|act| {
            let phone = Actor::Person(Person::Phone("p1".into()));
            lab.c.decide(phone, act, lab.at, &mut Dice::new(1))
        })
    };
    assert!(attach(json!({ "body": { "hash": "../../../secret", "bytes": 1 } })).is_err());
    assert!(attach(json!({ "checks": { "commit": "c", "passed": true } })).is_err());
    let Body::Attached { evidence } = &attach(json!({ "seen": "by_nyx" })).unwrap()[0].body else {
        panic!("it is attached");
    };
    assert_eq!(evidence.seen, Seen::OnlyTold);
}

#[test]
fn a_council_fits_on_a_phone_whatever_is_in_it() {
    let mut lab = Lab::talking(Mode::Build);
    let long = "𝒹\"".repeat(400);
    let mut before: Option<String> = None;
    for n in 0..14 {
        let id = lab.add(
            &format!("{n} {}", "é".repeat(100)),
            &before.as_deref().into_iter().collect::<Vec<_>>(),
        );
        let rev = lab.rev(id.as_str());
        let wording = Wording::of(format!("{n} {long}"));
        let (title, parents, idea) = (None, Vec::new(), None);
        let what =
            Do::Reword { decision: id.clone(), revision: rev, wording, title, parents, idea };
        lab.person(what).unwrap();
        let why = "é\"".repeat(300);
        let signature = Signature { why, ..Say::Object { last: false }.into() };
        let revision = lab.rev(id.as_str());
        lab.seat(A, Do::Stand { decision: id.clone(), revision, signature }).unwrap();
        before = Some(id.to_string());
    }
    for n in 0..60 {
        lab.task(&format!("{n} {}", "é".repeat(100)), &["d1"], &[], A, "src/a");
    }
    for text in 0..20 {
        lab.seat(B, Do::Ask { text: format!("{text} {}", "𝒹\"".repeat(590)), about: None })
            .unwrap();
    }
    lab.person(Do::SetChecks { checks: vec![Check::of(&"\u{1d4b9} ".repeat(300)); 40] }).unwrap();
    let needs = lab.c.needs(&main());
    assert!(needs.iter().any(|n| matches!(n, Need::Approve { .. })));
    let shown = wire::whole(&lab.c, &main(), true, lab.at).unwrap();
    assert!(shown.to_string().len() < wire::MAX_WHOLE, "{}", shown.to_string().len());
    assert_eq!(shown["hash"], Value::Null);
    assert!(!shown["needs"].as_array().unwrap().is_empty());
    assert!(!shown["cut"].as_array().unwrap().is_empty(), "it says what is not whole");
    let line = wire::entry(&lab.c, true).unwrap().to_string();
    assert!(line.len() < wire::MAX_ENTRY, "{line}");
}
