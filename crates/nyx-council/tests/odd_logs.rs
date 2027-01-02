//! Logs and snapshots that no Council would write: damaged, put together by
//! hand, or with numbers at the edge. Reading one never ends the app, and never
//! hangs it.

mod common;

use common::*;
use nyx_council::*;
use serde_json::{Value, json};

fn seeds(few: u64) -> u64 {
    std::env::var("COUNCIL_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(few)
}

/// The same with another event behind it.
fn with(c: &Council, by: Actor, body: Body) -> Council {
    let mut c = c.clone();
    let branch = main();
    let event = Event { v: VERSION, seq: c.seq + 1, at: 5, by, op: "op_odd".into(), branch, body };
    c.apply(&event);
    c
}

fn forked(id: &str, parent: &str, at: Seq) -> Body {
    let fork =
        Branch { id: id.into(), parent: parent.into(), at, name: "x".into(), ..Branch::main() };
    Body::Forked { fork }
}

#[test]
fn a_turn_with_an_odd_name_is_read() {
    let lab = Lab::talking(Mode::Debate);
    for id in ["", "é", "é.é", ".", "m", "d1.", "漢字"] {
        let turn = Turn { id: id.into(), ..turn("hello") };
        let c = with(&lab.c, Actor::window(), Body::Said { turn });
        assert_eq!(c.broken, None);
        assert_eq!(c.main().turns.len(), 1);
    }
}

fn turn(text: &str) -> Turn {
    let turn = json!({ "id": "m1", "by": { "person": "window" }, "kind": "talk", "text": text });
    serde_json::from_value(turn.clone()).unwrap_or_else(|e| panic!("{e}: {turn}"))
}

#[test]
fn numbers_at_the_edge_do_not_run_over() {
    let mut lab = Lab::talking(Mode::Build);
    let point = lab.add("one", &[]);
    let mut added = lab.c.log().events().last().unwrap().clone();
    assert_eq!(point.as_str(), "d1");
    let Body::DecisionAdded { id, .. } = &mut added.body else { panic!() };
    *id = "d4294967295".into();
    lab.c = with(&lab.c, Actor::window(), added.body);
    // There is no name left. It is refused, or named anew: nothing is ended.
    let point = Point { title: "two".into(), ..Point::default() };
    drop(lab.c.decide(Actor::window(), Do::Add(point).into(), lab.at, &mut lab.dice));

    // A log whose numbers are at the end of all numbers.
    let mut event = lab.c.log().events().last().unwrap().clone();
    event.seq = u64::MAX;
    let line = log::line(&event);
    let (read, ended) = Log::read([line.as_str(), line.as_str()]);
    assert!(ended.is_some());
    assert_eq!(read.last(), u64::MAX);
    assert_eq!(read.get(1), None);
    assert!(Council::of(&read).broken.is_some());
    assert_eq!(Log::after(u64::MAX).get(3), None);
}

#[test]
fn a_clock_at_the_end_of_time_ends_nothing() {
    let mut lab = Lab::talking(Mode::Build);
    (lab.c, lab.at) = (Council::new(), u64::MAX - 1_000_000);
    let mut start = Start::new("First", Mode::Build, &[AgentKind::Claude, AgentKind::Codex]);
    (start.alone, start.wakes, start.shared) = (Some(false), true, true);
    lab.person(Do::Create(start)).unwrap();
    lab.all_join();
    lab.add("one", &[]);
    lab.person(Do::Replace { seat: B, agent: AgentKind::Codex }).unwrap();
    lab.all_join();
    lab.wake(Some(true), Some(9)).unwrap();
    lab.ring(&[A], "main").unwrap();
    lab.ring(&[A], "main").unwrap();
    assert!(lab.c.overdue(u64::MAX).len() > lab.c.overdue(0).len());
    lab.person(Do::Pause).unwrap();
    // Set back to the beginning.
    lab.at = 0;
    lab.person(Do::Resume).unwrap();
    lab.stand(A, "d1", Say::Agree).unwrap();
    wire::whole(&lab.c, &main(), true, 0).unwrap();
}

#[test]
fn a_branch_that_cannot_be_is_not_believed() {
    let mut lab = Lab::talking(Mode::Debate);
    lab.add("one", &[]);
    let now = lab.c.seq;
    for (body, why) in [
        (forked("f1", "f1", 3), "its own parent"),
        (forked("f1", "f9", 3), "no parent"),
        (forked("main", "main", 3), "there already"),
        (forked("f1", "main", now + 1), "from itself"),
        (forked("f1", "main", u64::MAX), "from what is to come"),
        (forked("", "main", 3), "no name"),
    ] {
        let c = with(&lab.c, Actor::window(), body);
        assert!(c.broken.is_some(), "{why}");
        assert_eq!(c.branches.len(), 1, "{why}");
        // It can be read still, also at each moment of its past.
        let mut log: Vec<Event> = lab.c.log().events().cloned().collect();
        log.push(Event { seq: now + 1, body: forked("f1", "f1", 3), ..log[0].clone() });
        let past = Council::at(&log.into_iter().collect(), "f1".into(), 2);
        assert!(past.head().seq <= 2);
    }
}

#[test]
fn a_snapshot_without_its_branches_is_damaged() {
    let mut lab = Lab::talking(Mode::Debate);
    lab.add("one", &[]);
    lab.forked();
    let whole: Value = serde_json::from_str(&lab.c.snapshot()).unwrap();
    assert!(Council::restore(&whole.to_string()).is_ok());
    for cut in ["/states/main", "/states/f1", "/branches/0", "/branches/1"] {
        let mut odd = whole.clone();
        let (at, key) = cut.rsplit_once('/').unwrap();
        match odd.pointer_mut(at).unwrap() {
            Value::Object(map) => drop(map.shift_remove(key).unwrap()),
            Value::Array(all) => drop(all.remove(key.parse().unwrap())),
            _ => panic!(),
        }
        let read = Council::restore(&odd.to_string());
        assert!(matches!(read, Err(Unread::Broken(_))), "{cut}");
    }
    let mut circle = whole;
    circle["branches"][1]["parent"] = "f1".into();
    assert!(matches!(Council::restore(&circle.to_string()), Err(Unread::Broken(_))));
}

/// What a branch from the past costs does not double with each one before it.
#[test]
fn many_branches_from_the_past_are_read_in_no_time() {
    let mut lab = Lab::talking(Mode::Debate);
    lab.add("one", &[]);
    for _ in 0..30 {
        let at = Some(lab.c.seq - 1);
        lab.fork(at, Who::NewSessions).unwrap();
        let branch = lab.c.branches.last().unwrap().id.clone();
        lab.person(Do::Archive { branch, why: String::new(), merged: false }).unwrap();
    }
    assert_eq!(Council::of(lab.c.log()).snapshot(), lab.c.snapshot());
}

#[test]
fn a_long_chain_is_walked_to_its_end() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("one", &[]);
    let Body::DecisionAdded { title, wording, .. } =
        lab.c.log().events().last().unwrap().body.clone()
    else {
        panic!()
    };
    let mut log: Vec<Event> = lab.c.log().events().cloned().collect();
    for n in 2..700 {
        let body = json!({ "decision_added": {
            "id": format!("d{n}"), "title": title, "wording": wording,
            "rests_on": [format!("d{}", n - 1)],
        }});
        let seq = log.len() as Seq + 1;
        log.push(Event { seq, body: serde_json::from_value(body).unwrap(), ..log[2].clone() });
    }
    // Only the last look at it is the long one.
    let c = Council::of(&log.into_iter().collect());
    assert_eq!(c.broken, None);
    assert!(Look::of(c.main()).is_open(&"d699".into()));
    assert_eq!(above(c.main(), [&"d699".into()]).len(), 699);
}

fn leaves<'a>(value: &'a mut Value, out: &mut Vec<&'a mut Value>) {
    match value {
        Value::Array(all) => all.iter_mut().for_each(|v| leaves(v, out)),
        Value::Object(map) => map.values_mut().for_each(|v| leaves(v, out)),
        leaf => out.push(leaf),
    }
}

/// Changes one thing of a log, so that it is JSON of the right form still.
fn spoil(log: &mut Vec<Value>, dice: &mut Dice) {
    let names = [
        "",
        "é",
        "main",
        "f1",
        "f2",
        "d1",
        "d2",
        "c1",
        "t1",
        "s1",
        "a",
        "b",
        "e",
        "m1",
        "d1.1",
        "x1",
        "i3",
        "i3.2",
        "w1",
        "u1",
        "e1",
        "pg_1a",
        "d4294967295",
        "t99999999999",
        "a.1",
        "..",
    ];
    let at = 1 + dice.below(log.len() - 1);
    match dice.below(6) {
        0 => drop(log.remove(at)),
        1 => log.insert(at, log[dice.below(log.len())].clone()),
        2 => {
            let other = 1 + dice.below(log.len() - 1);
            log.swap(at, other);
        }
        _ => {
            let mut all = Vec::new();
            leaves(&mut log[at], &mut all);
            let n = dice.below(all.len());
            *all[n] = match &*all[n] {
                Value::String(_) => (*dice.one(&names).unwrap()).into(),
                Value::Number(_) => json!(dice.one(&[0, 1, 2, u64::from(u32::MAX), u64::MAX])),
                Value::Bool(b) => (!b).into(),
                other => other.clone(),
            };
        }
    }
}

/// Everything that is asked of a Council when it is drawn or answered.
fn look_at_all(c: &Council, dice: &mut Dice) {
    let events: Vec<Event> = c.log().events().cloned().collect();
    drop(c.wants(&events[events.len().saturating_sub(5)..]));
    drop(c.overdue(u64::MAX));
    wire::entry(c, true);
    for b in c.branches.iter().take(4) {
        drop(c.needs(&b.id));
        drop(wire::whole(c, &b.id, true, 9));
        let state = c.state(&b.id).unwrap();
        let mut readers = vec![Reader::Person, Reader::Phone { told: true }];
        for s in &state.seats {
            readers.extend([Reader::Seat(s.id, Sure::Client), Reader::Seat(s.id, Sure::Typed)]);
        }
        for d in &state.decisions {
            drop((turning_points(state, &d.id), patterns(state, &d.id), deadlock(state, &d.id)));
        }
        drop((offers_challenge(state), concerns(state), overlaps(state), join_order(state)));
        drop((reviewers(state), fault(state), loose_ends(state)));
        for reader in readers {
            let Some(seen) = c.visible_to(&b.id, reader) else {
                continue;
            };
            drop(wire::brief(c, &b.id, &seen));
            for id in
                ["plan", "objective", "d1", "c1", "t1", "s1", "s2", "e1", "x1", "w1", "a.1", "i9"]
            {
                drop(wire::show(&seen, id));
            }
            drop(wire::phone_turns(&seen, "d1", None, 9));
        }
        drop(c.to_remember(&b.id, &Default::default(), 1, 1));
        let seat = Actor::seat(SeatId::nth(dice.below(5)).unwrap());
        for (who, what) in [
            (Actor::window(), Do::Resume),
            (seat.clone(), Do::Inbox { ack: None }),
            (Actor::window(), Do::Approve { plan: Standing::of(c, state).id, without: [].into() }),
            (Actor::Nyx, Do::Interrupt),
            (Actor::window(), Do::Objective { text: "Other".into() }),
            (Actor::window(), Do::Add(Point { title: "new".into(), ..Point::default() })),
            (seat.clone(), Do::Say(Words { text: "hello".into(), ..Words::default() })),
            (
                Actor::window(),
                Do::Fork {
                    name: "x".into(),
                    parent: b.id.clone(),
                    at: None,
                    from: None,
                    who: Who::NewSessions,
                },
            ),
            (Actor::window(), Do::Archive { branch: b.id.clone(), why: "".into(), merged: false }),
            (Actor::window(), Do::Close { anyway: true }),
        ] {
            if let Ok(events) = c.decide(who, Act::new(what).on(&b.id), 7, dice) {
                let mut after = c.clone();
                events.iter().for_each(|e| after.apply(e));
                drop(after.wants(&events));
            }
        }
    }
}

#[test]
fn a_log_with_something_wrong_in_it_ends_nothing() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/logs");
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "log"));
    files.sort();
    let logs: Vec<Vec<Value>> = files
        .iter()
        .map(|f| {
            let text = std::fs::read_to_string(f).unwrap();
            text.lines().map(|l| serde_json::from_str(&l[9..]).unwrap()).collect()
        })
        .collect();
    for seed in 1..=seeds(12) {
        let mut dice = Dice::new(seed);
        let mut log = dice.one(&logs).unwrap().clone();
        for _ in 0..1 + dice.below(5) {
            spoil(&mut log, &mut dice);
        }
        let tried = std::panic::AssertUnwindSafe(|| {
            let mut c = Council::new();
            for mut json in log {
                json["seq"] = (c.seq + 1).into();
                let Ok(event) = log::read_json(&json.to_string()) else {
                    continue;
                };
                let before = c.clone();
                c.apply(&event);
                if c.broken.is_some() {
                    c = before;
                }
            }
            look_at_all(&c, &mut dice);
            let back = Council::restore(&c.snapshot()).expect("what it wrote it can read");
            assert_eq!(back.snapshot(), c.snapshot());
            assert_eq!(Council::of(c.log()).snapshot(), c.snapshot());
        });
        if let Err(e) = std::panic::catch_unwind(tried) {
            eprintln!("seed {seed}");
            std::panic::resume_unwind(e);
        }
    }
}
