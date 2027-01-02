//! The sixteen rules that always hold, over Councils that are made up: agents,
//! a person and NyX do things in an order that nobody thought of. The seed is
//! in the message when one of them fails.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use common::*;
use nyx_council::*;

/// Set `COUNCIL_SEEDS` to look longer, as after a change of a rule.
fn seeds() -> u64 {
    std::env::var("COUNCIL_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(18)
}

const STEPS: usize = 120;

fn world(seed: u64, n: usize) -> Lab {
    let mut dice = Dice::new(seed);
    let kinds: Vec<AgentKind> =
        (0..n).map(|i| if i % 2 == 0 { AgentKind::Claude } else { AgentKind::Codex }).collect();
    let modes = [Mode::Build, Mode::Build, Mode::Debate, Mode::Explore];
    let mut start = Start::new("First", *dice.one(&modes).unwrap(), &kinds);
    start.alone = Some(dice.below(3) == 0);
    start.shared = true;
    start.wakes = dice.below(3) > 0;
    start.wake_limit = 1 + dice.below(6) as u32;
    start.policy = *dice
        .one(&[Policy::Manual, Policy::Checkpoints, Policy::Adaptive, Policy::Autonomous])
        .unwrap();
    start.budget.minutes = 600;
    let mut lab = Lab::new(start);
    lab.dice = dice;
    if !seed.is_multiple_of(4) {
        lab.all_join();
    }
    lab
}

/// Something, by someone, somewhere. Most of it is refused, and that is as
/// good: a refusal changes nothing.
fn step(lab: &mut Lab, n: usize) {
    let branches: Vec<BranchId> = lab.c.branches.iter().map(|b| b.id.clone()).collect();
    let branch =
        if lab.dice.below(4) == 0 { lab.dice.one(&branches).unwrap().clone() } else { main() };
    let (who, what) = anything(lab, &branch, n);
    let mut act = Act::new(what).on(&branch);
    act.again = lab.dice.below(2) == 0;
    drop(lab.act(who, act));
}

fn anything(lab: &mut Lab, branch: &BranchId, n: usize) -> (Actor, Do) {
    let s = lab.c.state(branch).unwrap().clone();
    let dice = &mut lab.dice;
    let seats: Vec<SeatId> = s.seats.iter().map(|s| s.id).collect();
    let seat = *dice.one(&seats).unwrap();
    let speaker = Speaker {
        seat,
        sure: *dice.one(&[Sure::Client, Sure::Client, Sure::Process, Sure::Typed]).unwrap(),
        helper: dice.below(12) == 0,
    };
    let agent = Actor::Seat(speaker);
    let one = |dice: &mut Dice, all: Vec<String>| {
        dice.one(&all).cloned().unwrap_or_else(|| "d1".to_owned())
    };
    let id = one(dice, s.decisions.iter().map(|d| d.id.to_string()).collect());
    let decision = DecisionId::from(id.as_str());
    let other = DecisionId::from(
        one(dice, s.decisions.iter().map(|d| d.id.to_string()).collect()).as_str(),
    );
    let revision = s
        .decision(&decision)
        .and_then(|d| d.revisions.get(dice.below(d.revisions.len() + 1)).or(d.now()))
        .map_or_else(Rev::default, |r| Rev::hash(&r.hash));
    let task = TaskId::from(one(dice, s.tasks.iter().map(|t| t.id.to_string()).collect()).as_str());
    let text = format!("words {}", dice.below(40));
    let envelope = s.envelopes.iter().filter(|e| e.is_closed()).map(|e| e.id.to_string());
    let envelope = one(dice, envelope.collect());
    let plan = || Standing::of(&lab.c, &s).id;
    let person = Actor::window();
    // Half of the time they do what brings them on.
    if dice.below(2) == 0 {
        let open = s.decisions.iter().filter(|d| s.is_in_plan(d) && !s.word(d).is_settled());
        let open: Vec<&Decision> = open.filter(|d| d.now().is_some()).collect();
        let standing = Standing::of(&lab.c, &s);
        let ready = s.tasks.iter().filter(|t| t.state == TaskState::Ready && t.owner.is_some());
        let ready: Vec<&Task> = ready.collect();
        let running: Vec<&Task> =
            s.tasks.iter().filter(|t| t.state == TaskState::Running).collect();
        if lab.c.paused {
            return (person, Do::Resume);
        }
        if let (Some(d), 0..=2) = (dice.one(&open), dice.below(4)) {
            let revision = Rev::hash(&d.now().unwrap().hash);
            let decision = d.id.clone();
            if dice.below(4) == 0 {
                return (person, Do::Rule { decision, revision, yes: true, why: None });
            }
            return (
                Actor::seat(seat),
                Do::Stand { decision, revision, signature: Say::Agree.into() },
            );
        }
        if !s.decisions.is_empty() && open.is_empty() && !standing.is_valid() {
            return (person, Do::Approve { plan: standing.id, without: BTreeSet::new() });
        }
        if let (Some(t), 0) = (dice.one(&running), dice.below(2)) {
            let task = t.id.clone();
            return (Actor::seat(t.owner.unwrap()), Do::Done { task, files: Vec::new() });
        }
        if let Some(t) = dice.one(&ready) {
            return (Actor::seat(t.owner.unwrap()), Do::Take { task: t.id.clone() });
        }
    }
    match dice.below(44) {
        0..=2 => {
            let found = s.seats.iter().find(|s| s.state == SeatState::Invited);
            match found.and_then(|s| Some((s, s.invitation.as_ref()?))) {
                Some((seat, i)) => (
                    Actor::seat(seat.id),
                    Do::Join {
                        code: i.code.clone(),
                        occupant: occupant(seat.agent, &format!("s{n}")),
                    },
                ),
                None => (agent, Do::Inbox { ack: None }),
            }
        }
        3..=8 => {
            let say = match dice.below(6) {
                0..=2 => Say::Agree,
                3 => Say::AgreeBut { concern: Concern { text, becomes: Becomes::Check } },
                4 => Say::Object { last: dice.below(2) == 0 },
                _ => Say::Abstain,
            };
            (agent, Do::Stand { decision, revision, signature: say.into() })
        }
        9..=12 => {
            let about = (dice.below(4) > 0).then_some(decision);
            let kind = *dice.one(&[TurnKind::Claim, TurnKind::Question, TurnKind::GoOn]).unwrap();
            let words = Words { about, text, kind, ..Words::default() };
            (if dice.below(5) == 0 { person } else { agent }, Do::Say(words))
        }
        13 | 14 => {
            let who = if dice.below(3) == 0 { person } else { agent };
            let wording = Wording::of(text);
            let (title, parents, idea) = (None, Vec::new(), None);
            (who, Do::Reword { decision, revision, wording, title, parents, idea })
        }
        15..=17 => {
            let rests_on = if dice.below(2) == 0 { vec![decision] } else { Vec::new() };
            let wording = Some(Wording::of(text));
            let point =
                Point { title: format!("point {n}"), wording, rests_on, ..Point::default() };
            (if dice.below(3) == 0 { agent } else { person }, Do::Add(point))
        }
        18 | 19 => (person, Do::Rule { decision, revision, yes: dice.below(4) > 0, why: None }),
        20 => (
            if dice.below(2) == 0 { person } else { agent },
            Do::Reopen { decision, why: text, refs: vec![Ref::parse("src/a.rs:1").unwrap()] },
        ),
        21 => {
            let links = Links { rests_on: Some(vec![other]), ..Links::default() };
            (if dice.below(2) == 0 { person } else { agent }, Do::Link { decision, links })
        }
        22 | 23 => {
            let task = Task {
                title: format!("task {n}"),
                owner: Some(seat),
                carries_out: vec![decision],
                needs: if s.task(&task).is_some() && dice.below(2) == 0 {
                    vec![task]
                } else {
                    Vec::new()
                },
                area: vec![format!("src/{}", dice.below(5))],
                ..Task::default()
            };
            (person, Do::AddTask(task))
        }
        24..=26 => (person, Do::Approve { plan: plan(), without: BTreeSet::new() }),
        27 | 28 => {
            let owner = s.task(&task).and_then(|t| t.owner).unwrap_or(seat);
            (Actor::seat(owner), Do::Take { task })
        }
        29 => {
            let owner = s.task(&task).and_then(|t| t.owner).unwrap_or(seat);
            (Actor::seat(owner), Do::Done { task, files: Vec::new() })
        }
        30 => match dice.below(4) {
            0 => (person, Do::Objective { text: ["First", "Second"][dice.below(2)].into() }),
            1 => (person, Do::Later { decision }),
            2 => (person, Do::Confirm { decision, revision }),
            _ => (person, Do::ReplaceBy { decision, by: other }),
        },
        31..=33 => {
            let why = RingWhy::Due;
            let seats = if dice.below(2) == 0 { vec![seat] } else { seats };
            (Actor::Nyx, Do::Ring { seats, why, cents: None, used_up: false })
        }
        34 => {
            let allowed = [None, Some(true), Some(false)][dice.below(3)];
            let limit = (dice.below(2) == 0).then(|| dice.below(9) as u32);
            (person, Do::Wakes { allowed, limit, seats: None })
        }
        35 => match dice.below(5) {
            0 => (person, Do::Pause),
            1 | 2 => (person, Do::Resume),
            3 => (Actor::Nyx, Do::Lost { seat, why: "it ended".into() }),
            _ => {
                let sure = Sure::Client;
                (Actor::Nyx, Do::Returned { seat, session: format!("r{n}"), sure })
            }
        },
        36 => {
            let sure = *dice.one(&[Sure::Client, Sure::Client, Sure::Typed]).unwrap();
            (Actor::Nyx, Do::Known { seat, sure })
        }
        37 => {
            let at = (dice.below(2) == 0).then(|| 1 + dice.next() % lab.c.seq);
            let who =
                *dice.one(&[Who::NewSessions, Who::SameSessions, Who::OneSeat(seat)]).unwrap();
            if dice.below(3) > 0 {
                return (agent, Do::Inbox { ack: None });
            }
            (person, Do::Fork { name: text, parent: branch.clone(), at, from: None, who })
        }
        38 | 39 => {
            let answer = match s.envelope(&envelope.as_str().into()).map(|e| e.asks) {
                Some(Asked::Proposal) => Answer::Proposal(Proposal {
                    summary: text.clone(),
                    claims: vec![claim(ClaimKind::Solution, &text, "what")],
                    ..Proposal::default()
                }),
                Some(Asked::Map) => Answer::Map(Vec::new()),
                Some(Asked::Fair) => Answer::Fair { fair: true, why: String::new() },
                Some(Asked::Objection) => Answer::Objection { text },
                Some(Asked::Challenge) => Answer::Found { text: None },
                Some(Asked::Reconsider) => Answer::Reconsider { same: false, why: text },
                Some(Asked::Position) => Answer::Position {
                    text,
                    evidence: None,
                    would_change_if: String::new(),
                    if_wrong: String::new(),
                },
                _ => Answer::Opinion {
                    choice: text,
                    why: String::new(),
                    confidence: None,
                    say: Some(Say::Agree),
                    reason: None,
                    because: Vec::new(),
                },
            };
            (agent, Do::Seal { envelope: envelope.as_str().into(), answer: Some(answer) })
        }
        40 => match dice.below(5) {
            0 => (person, Do::SwitchSides { decision }),
            1 => (person, Do::ThirdIdea { decision }),
            2 => (person, Do::GiveUp { envelope: envelope.as_str().into() }),
            3 => (person, Do::Challenge),
            _ => {
                let (asks, opens) = (Asked::Opinion, Opens::AllIn);
                let question = text;
                (
                    person,
                    Do::AskSealed { asks, about: Some(decision), question, from: seats, opens },
                )
            }
        },
        41 => match s.unsure.first() {
            Some(u) => (person, Do::Vouch { id: u.id.clone(), yes: dice.below(3) > 0 }),
            None => (person, Do::Whisper { to: seat, text, about: None }),
        },
        42 => match dice.below(4) {
            0 => (
                Actor::Nyx,
                Do::TargetMoved {
                    tip: format!("tip{n}").as_str().into(),
                    files: vec![format!("src/{}/x", dice.below(5))],
                    rewritten: dice.below(5) == 0,
                    base: None,
                },
            ),
            1 => (person, Do::Policy { policy: Some(Policy::Adaptive), budget: None }),
            2 => (person, Do::Freeze { decision: Some(decision), on: dice.below(2) == 0 }),
            _ => {
                let agent = *dice.one(&[AgentKind::Claude, AgentKind::Codex]).unwrap();
                (person, Do::Replace { seat, agent })
            }
        },
        _ => {
            let ack = s.inbox.get(&seat).and_then(|i| i.open.as_ref()).map(|p| p.id.clone());
            (agent, Do::Inbox { ack })
        }
    }
}

/// What was done in one step, and the Council before and after it.
struct Moment {
    seed: u64,
    before: Lab,
    after: Lab,
    new: Vec<Event>,
}

/// Many of them, made once for all tests.
fn moments() -> &'static [Moment] {
    static ALL: OnceLock<Vec<Moment>> = OnceLock::new();
    ALL.get_or_init(|| {
        let each = |seed| {
            let mut lab = world(seed, 2 + (seed as usize % 4));
            let mut out = Vec::new();
            for n in 0..STEPS {
                let before = lab.copy();
                step(&mut lab, n);
                let new = lab.c.log().events().rev().take_while(|e| e.seq > before.c.seq);
                let mut new: Vec<Event> = new.cloned().collect();
                new.reverse();
                if !new.is_empty() {
                    out.push(Moment { seed, before, after: lab.copy(), new });
                }
            }
            out
        };
        std::thread::scope(|s| {
            let parts = (0..4).map(|i| {
                s.spawn(move || (1..=seeds()).filter(|n| n % 4 == i).flat_map(each).collect())
            });
            let parts: Vec<_> = parts.collect();
            parts.into_iter().flat_map(|p| -> Vec<Moment> { p.join().unwrap() }).collect()
        })
    })
}

/// How each of the worlds ended, and a moment on the way there.
fn ends() -> impl Iterator<Item = (&'static Moment, &'static Moment)> {
    moments()
        .chunk_by(|a, b| a.seed == b.seed)
        .map(|all| (&all[all.len() - 1], &all[all.len() / 2]))
}

fn always(holds: impl Fn(&Lab, &Lab, &[Event])) {
    for m in moments() {
        let look = std::panic::AssertUnwindSafe(|| holds(&m.before, &m.after, &m.new));
        if let Err(e) = std::panic::catch_unwind(look) {
            let kinds: Vec<_> = m.new.iter().map(|e| e.body.kind()).collect();
            eprintln!("seed {}, event {}, after {kinds:?}", m.seed, m.before.c.seq);
            std::panic::resume_unwind(e);
        }
    }
}

fn states(lab: &Lab) -> impl Iterator<Item = (&BranchId, &State)> {
    lab.c.branches.iter().filter_map(|b| Some((&b.id, lab.c.state(&b.id)?)))
}

/// The steps reach what they are for. Without this all else could hold of
/// nothing.
#[test]
fn what_is_made_up_reaches_all_of_it() {
    let seen = std::cell::RefCell::new(BTreeMap::<&str, usize>::new());
    always(|_, _, new| {
        for e in new {
            *seen.borrow_mut().entry(e.body.kind()).or_default() += 1;
        }
    });
    let seen = seen.into_inner();
    for kind in [
        "joined",
        "sealed",
        "opened",
        "stood",
        "ruled",
        "approved",
        "task_state",
        "forked",
        "rung",
        "vouched",
        "objective_changed",
        "reopened",
        "replaced",
        "lost",
        "noted",
        "acknowledged",
        "turn",
        "linked",
        "decision_added",
        "reworded",
        "unsure",
        "paused",
        "target_moved",
    ] {
        assert!(seen.contains_key(kind), "never {kind}: {seen:?}");
    }
}

fn holds_word(lab: &Lab, reader: Reader, branch: &BranchId, word: &str) -> bool {
    let Some(seen) = lab.c.visible_to(branch, reader) else { return false };
    let ids = (1..=lab.c.counts.envelopes).map(|n| format!("s{n}"));
    let notes = (1..=lab.c.counts.notes).map(|n| format!("w{n}"));
    let evidence = (1..=lab.c.counts.evidence).map(|n| format!("e{n}"));
    ids.chain(notes)
        .chain(evidence)
        .filter_map(|id| wire::show(&seen, &id).ok())
        .any(|v| v.to_string().contains(word))
}

/// 1 and 13: what is in a closed envelope is in no answer to any seat but its
/// author's, and no private word is in one to another seat, nor to one that is
/// known by its own word only.
#[test]
fn rules_1_and_13_what_is_private_stays_with_its_seat() {
    let tried = std::cell::Cell::new(0);
    for seed in 1..=30 {
        let n = 2 + seed as usize % 4;
        let mut lab = world(seed, n);
        lab.all_join();
        for step_n in 0..40 {
            step(&mut lab, step_n);
        }
        lab.person(Do::Resume).ok();
        let members: Vec<SeatId> = lab
            .s()
            .seats
            .iter()
            .filter(|s| s.is_present() && s.sure.is_sure())
            .map(|s| s.id)
            .collect();
        let [author, rest @ ..] = &members[..] else { continue };
        if rest.is_empty() || lab.c.branches[0].state != BranchState::Open {
            continue;
        }
        tried.set(tried.get() + 1);
        let text = "XYLOPHONE".to_owned();
        drop(lab.person(Do::Whisper { to: *author, text: text.clone(), about: None }));
        let ask = Do::AskSealed {
            asks: Asked::Opinion,
            about: None,
            question: "Which?".into(),
            from: members.clone(),
            opens: Opens::AllIn,
        };
        if lab.person(ask).is_ok() {
            let envelope = lab.s().waiting(Asked::Opinion).unwrap().id.clone();
            let answer = Answer::Opinion {
                choice: text.clone(),
                why: String::new(),
                confidence: None,
                say: None,
                reason: None,
                because: Vec::new(),
            };
            lab.seat(*author, Do::Seal { envelope, answer: Some(answer) }).unwrap();
        }
        let private = Evidence { private: true, ..evidence(&text) };
        lab.seat(*author, Do::Attach(private)).unwrap();
        assert!(holds_word(&lab, Reader::Seat(*author, Sure::Client), &main(), &text), "{seed}");
        assert!(!holds_word(&lab, Reader::Seat(*author, Sure::Typed), &main(), &text), "{seed}");
        for other in rest {
            for sure in [Sure::Client, Sure::Typed] {
                let reader = Reader::Seat(*other, sure);
                assert!(!holds_word(&lab, reader, &main(), &text), "{seed} {other}");
            }
        }
        assert!(!holds_word(&lab, Reader::Nobody, &main(), &text));
        let sealed = lab.c.log().events().filter(|e| !matches!(e.body, Body::Noted { .. }));
        let sealed = sealed.filter(|e| !matches!(e.body, Body::Attached { .. }));
        let log: String = sealed.map(log::line).collect();
        assert!(!log.contains(&text), "a sealed word is in the log");
    }
    assert!(tried.get() > 10, "{}", tried.get());
}

/// 2: a decision is agreed only if each seat that has to answer stands `agree`
/// for the revision in force.
#[test]
fn rule_2_agreed_is_when_each_who_is_asked_said_yes_to_these_words() {
    let agreed = std::cell::Cell::new(0);
    always(|_, lab, _| {
        for (_, s) in states(lab) {
            for d in &s.decisions {
                if !matches!(s.word(d), Word::Agreed { .. }) {
                    continue;
                }
                agreed.set(agreed.get() + 1);
                let now = &d.now().unwrap().hash;
                let mut yes = 0;
                for seat in s.asked_of(d) {
                    let last = d.stances.iter().rev().find(|x| x.seat == seat && !x.void);
                    let last = last.unwrap_or_else(|| panic!("{} without {seat}", d.id));
                    assert_eq!(&last.revision, now);
                    assert!(matches!(last.say, Say::Agree | Say::AgreeBut { .. }));
                    yes += 1;
                }
                assert!(yes >= 2.min(s.seats.len()), "{} by {yes}", d.id);
            }
        }
    });
    assert!(agreed.get() > 100, "{}", agreed.get());
}

/// 3: what only the person may do has the person for its actor, and no other
/// actor gets it done.
#[test]
fn rule_3_acts_of_the_person_are_by_the_person() {
    let only = [
        "ruled",
        "approved",
        "commit_approved",
        "landed",
        "policy_changed",
        "objective_changed",
        "wakes_set",
        "vouched",
        "confirmed",
        "forked",
        "taken_over",
        "held_back",
        "mode_changed",
    ];
    always(|before, lab, new| {
        for e in new {
            if only.contains(&e.body.kind()) {
                assert!(e.by.is_person(), "{} by {:?}", e.body.kind(), e.by);
            }
        }
        // The same wishes, as an agent.
        let seat = before.s().seats[0].id;
        for what in [
            Do::Approve { plan: before.standing().id, without: [].into() },
            Do::Objective { text: "Mine".into() },
            Do::Wakes { allowed: Some(true), limit: None, seats: None },
            Do::Pause,
        ] {
            for who in [Actor::seat(seat), Actor::Nyx] {
                let did = before.c.decide(who, what.clone().into(), lab.at, &mut Dice::new(1));
                assert_eq!(code(did), Some(Code::NeedsPerson));
            }
        }
    });
}

/// 4: an assigned turn is in no `because`.
#[test]
fn rule_4_what_was_assigned_is_no_reason() {
    always(|_, lab, _| {
        for (_, s) in states(lab) {
            let assigned: Vec<_> = s.turns.iter().filter(|t| t.assigned).map(|t| &t.id).collect();
            for stance in s.decisions.iter().flat_map(|d| &d.stances) {
                let cited = stance.because.iter();
                assert!(
                    !cited.into_iter().any(|r| matches!(r, Ref::Turn(t) if assigned.contains(&t)))
                );
            }
        }
    });
}

/// 5: what a decision rests on has no circle.
#[test]
fn rule_5_nothing_rests_on_itself() {
    fn goes_back(s: &State, from: &DecisionId, at: &DecisionId, left: usize) -> bool {
        let Some(d) = s.decision(at).filter(|_| left > 0) else { return false };
        d.rests_on.iter().any(|r| r == from || goes_back(s, from, r, left - 1))
    }
    always(|_, lab, new| {
        if !new.iter().any(|e| matches!(e.body, Body::Linked { .. } | Body::DecisionAdded { .. })) {
            return;
        }
        for (_, s) in states(lab) {
            for d in &s.decisions {
                assert!(!goes_back(s, &d.id, &d.id, 12), "{}", d.id);
            }
        }
    });
}

/// 6: an operation that was carried out once changes nothing the second time.
#[test]
fn rule_6_the_same_operation_again_does_nothing() {
    for seed in 1..=12 {
        let mut lab = world(seed, 2);
        let mut done = 0;
        for n in 0..STEPS {
            let (who, what) = anything(&mut lab, &main(), n);
            let act = Act::new(what).op(&format!("op_{n}_test"));
            if lab.act(who.clone(), act.clone()).is_ok_and(|e| !e.is_empty()) {
                let after = lab.copy();
                let again = lab.act(who, act.clone());
                assert_eq!(again, Ok(Vec::new()), "seed {seed}, {act:?}");
                assert!(*lab.c == *after.c);
                done += 1;
            }
        }
        assert!(done > 8, "{done}");
    }
}

/// 7: applying a log twice from the start gives the same state, also in two
/// parts with a snapshot between them, and through the text of the file.
#[test]
fn rule_7_a_log_gives_one_state() {
    for (end, middle) in ends() {
        let (lab, seed) = (&end.after, end.seed);
        let lines: Vec<String> = lab.c.log().events().map(log::line).collect();
        let (read, problem) = Log::read(lines.iter().map(String::as_str));
        assert_eq!(problem, None);
        let whole = Council::of(&read).snapshot();
        same(&whole, &lab.c.snapshot(), seed);
        let (snapshot, seq) = (middle.after.c.snapshot(), middle.after.c.seq);
        let rest = || read.events().filter(|e| e.seq > seq);
        let mut two = Council::restore(&snapshot).unwrap();
        rest().for_each(|e| two.apply(e));
        let past = |e: &Event| matches!(&e.body, Body::Forked { fork } if fork.at + 1 < e.seq);
        if rest().any(past) {
            assert!(two.broken.is_some(), "it is not guessed what was before");
            two = Council::restore(&snapshot).unwrap();
            two.remember(read.events().filter(|e| e.seq <= seq).cloned().collect());
            rest().for_each(|e| two.apply(e));
        }
        same(&two.snapshot(), &whole, seed);
    }
}

/// Compares two long texts, and shows only where they part.
fn same(one: &str, other: &str, seed: u64) {
    if one != other {
        let at = one.bytes().zip(other.bytes()).take_while(|(a, b)| a == b).count();
        let part = |s: &str| {
            let all = s.as_bytes();
            let (from, to) = (at.saturating_sub(300), (at + 80).min(all.len()));
            String::from_utf8_lossy(&all[from..to]).into_owned()
        };
        panic!("seed {seed}:\n{}\n\n{}", part(one), part(other));
    }
}

/// 8: a seat never has two open turns to answer.
#[test]
fn rule_8_one_turn_at_a_time() {
    always(|_, lab, _| {
        for (b, s) in states(lab) {
            for (seat, inbox) in &s.inbox {
                let turns =
                    inbox.items.iter().filter(|i| matches!(i.what, What::Turn(_)) && i.is_due());
                let turns: Vec<_> = turns.collect();
                assert!(turns.len() <= 1, "{b} {seat} {turns:?}");
            }
        }
    });
}

/// 9: a task runs only if all below it is settled and it is the approved one.
/// Looked up by a second way of reckoning it, slow and simple.
#[test]
fn rule_9_a_task_runs_only_on_settled_ground_that_was_approved() {
    /// Everything a task stands on, by walking until nothing new is found.
    fn ground(s: &State, task: &Task) -> (BTreeSet<TaskId>, BTreeSet<DecisionId>) {
        let mut tasks = BTreeSet::from([task.id.clone()]);
        let mut decisions = BTreeSet::new();
        loop {
            let size = tasks.len() + decisions.len();
            for id in tasks.clone() {
                let Some(t) = s.task(&id) else { continue };
                tasks.extend(t.needs.iter().cloned());
                decisions.extend(t.carries_out.iter().chain(&t.contracts).cloned());
            }
            for id in decisions.clone() {
                let Some(d) = s.decision(&id) else { continue };
                decisions.extend(d.rests_on.iter().cloned());
                decisions.extend(d.replaced_by.iter().cloned());
                decisions.extend(d.split_into.iter().cloned());
            }
            if tasks.len() + decisions.len() == size {
                return (tasks, decisions);
            }
        }
    }
    let (ran, held) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
    always(|before, lab, new| {
        for (b, s) in states(lab) {
            let look = Look::of(s);
            for t in &s.tasks {
                let (_, below) = ground(s, t);
                let open = below.iter().any(|d| {
                    let d = s.decision(d).unwrap();
                    d.replaced_by.is_none() && d.split_into.is_empty() && !s.word(d).is_settled()
                });
                assert_eq!(look.waits(&t.id), open, "{b} {}", t.id);
                if look.is_held(t) {
                    held.set(held.get() + 1);
                }
            }
        }
        for e in new {
            let Body::TaskChanged { task, state, .. } = &e.body else { continue };
            if matches!(state, TaskState::Running | TaskState::Done) {
                // As it was when it began: what was approved then, and settled.
                let s = before.c.state(&e.branch).unwrap();
                let look = Look::of(s);
                let t = s.task(task).unwrap();
                assert!(!look.waits(task) && look.is_approved(task), "{task} began");
                let approved = &s.approval().unwrap().parts[&PartId::from(task.as_str())];
                assert_eq!(Some(approved), look.task_hash(&t.id));
                ran.set(ran.get() + 1);
            }
        }
    });
    assert!(ran.get() > 30 && held.get() > 100, "{} ran, {} held", ran.get(), held.get());
}

/// 9, its other half: a task without a way to a change is not touched by it.
#[test]
fn rule_9_a_task_without_a_way_to_a_change_is_not_touched() {
    for seed in 1..=40 {
        let mut dice = Dice::new(seed);
        let mut lab = Lab::talking(Mode::Build);
        let n = 4 + dice.below(5);
        for i in 0..n {
            let on: Vec<String> =
                (0..i).filter(|_| dice.below(3) == 0).map(|j| format!("d{}", j + 1)).collect();
            let on: Vec<&str> = on.iter().map(String::as_str).collect();
            let id = lab.add(&format!("p{i}"), &on);
            lab.agree(id.as_str());
            let needs = format!("t{}", i.max(1));
            let needs: &[&str] = if i > 0 && dice.below(4) == 0 { &[&needs] } else { &[] };
            lab.task(&format!("t{i}"), &[id.as_str()], needs, A, &format!("src/{i}"));
        }
        lab.approve().unwrap();
        let changed = format!("d{}", 1 + dice.below(n));
        lab.reword(B, &changed, "other").unwrap();
        // By hand: does any way from the task lead there?
        fn leads(s: &State, d: &DecisionId, to: &str) -> bool {
            d.as_str() == to || s.decision(d).unwrap().rests_on.iter().any(|r| leads(s, r, to))
        }
        fn way(s: &State, t: &Task, to: &str) -> bool {
            t.carries_out.iter().any(|d| leads(s, d, to))
                || t.needs.iter().any(|n| way(s, s.task(n).unwrap(), to))
        }
        let held = lab.held();
        for task in &lab.s().tasks {
            let is = held.contains(&task.id.to_string());
            assert_eq!(is, way(lab.s(), task, &changed), "seed {seed}, {} {changed}", task.id);
        }
    }
}

/// 10: no event of a branch changes the state of another. Who sits in both is
/// known in both, and consent, its limit and a pause are of the whole Council.
#[test]
fn rule_10_branches_do_not_touch_each_other() {
    let both = [
        "invited",
        "joined",
        "left",
        "lost",
        "returned",
        "sure_changed",
        "replaced",
        "forked",
        "branch_rested",
        "branch_archived",
        "closed",
        "paused",
        "resumed",
        "rung",
        "wakes_set",
    ];
    let tried = std::cell::Cell::new(0);
    always(|before, lab, new| {
        if lab.c.branches.len() < 2 || new.iter().any(|e| both.contains(&e.body.kind())) {
            return;
        }
        let touched: BTreeSet<&BranchId> = new.iter().map(|e| &e.branch).collect();
        for (id, s) in states(lab).filter(|(id, _)| !touched.contains(id)) {
            assert_eq!(Some(s), before.c.state(id), "{id}");
            tried.set(tried.get() + 1);
        }
    });
    assert!(tried.get() > 100, "{}", tried.get());
}

/// 11: an approval changes no stance, and no stance an approval.
#[test]
fn rule_11_to_approve_is_not_to_sign() {
    always(|before, _, new| {
        let mut lab = before.c.clone();
        for e in new {
            let old = lab.state(&e.branch).cloned();
            lab.apply(e);
            let (Some(old), Some(new)) = (old, lab.state(&e.branch)) else { continue };
            match &e.body {
                Body::Approved { .. } | Body::Renewed { .. } => {
                    for (a, b) in old.decisions.iter().zip(&new.decisions) {
                        assert_eq!((&a.stances, &a.ruling), (&b.stances, &b.ruling));
                    }
                }
                Body::Stood { .. } | Body::Confirmed { .. } => {
                    assert_eq!(old.approvals, new.approvals);
                }
                _ => {}
            }
        }
    });
}

/// 12: an item that needs an answer stays until it is completed or cancelled.
#[test]
fn rule_12_what_is_due_does_not_get_lost() {
    always(|before, lab, new| {
        for (b, s) in states(before) {
            let Some(after) = lab.c.state(b) else { continue };
            for (seat, inbox) in &s.inbox {
                let now = &after.inbox[seat];
                for item in inbox.items.iter().filter(|i| i.is_due()) {
                    let found = now.item(&item.id).unwrap_or_else(|| panic!("{} is gone", item.id));
                    let kinds: Vec<_> = new.iter().map(|e| e.body.kind()).collect();
                    let only_read = kinds.iter().all(|k| ["delivered", "acknowledged"].contains(k));
                    if only_read {
                        assert!(!found.state.is_over(), "{} was only read", item.id);
                    }
                    if found.state == ItemState::Cancelled {
                        assert!(found.why.is_some());
                    }
                }
            }
        }
    });
}

/// 14: after the objective changed no part of an earlier approval is valid,
/// whatever the text is.
#[test]
fn rule_14_another_objective_ends_every_approval() {
    let tried = std::cell::Cell::new(0);
    always(|_, lab, _| {
        for (b, s) in states(lab) {
            let Some(approval) = s.approval() else { continue };
            let since = s.objective().unwrap().at;
            if since > approval.at {
                let now = Standing::of(&lab.c, s);
                for part in approval.parts.keys().filter(|p| p.as_str() != "target") {
                    assert!(!now.is_good(part.as_str()), "{b} {part}");
                }
                tried.set(tried.get() + 1);
            }
        }
    });
    assert!(tried.get() > 2, "{}", tried.get());
}

/// 15: every item of an inbox comes in some page after finitely many `ack`s.
#[test]
fn rule_15_every_item_comes() {
    let mut tried = 0;
    for (end, _) in ends() {
        let (mut lab, seed) = (end.after.copy(), end.seed);
        drop(lab.person(Do::Resume));
        // Nothing is given out in a branch that rests.
        drop(lab.person(Do::Rest { branch: main(), rests: false }));
        for seat in [A, B] {
            let here = lab.s().seat(seat).is_some_and(|s| s.is_present() && s.sure.is_sure());
            if !here {
                continue;
            }
            tried += 1;
            let wanted: BTreeSet<String> = {
                let all = lab.s().inbox[&seat].items.iter();
                let new = [ItemState::Available, ItemState::Delivered];
                all.filter(|i| new.contains(&i.state)).map(|i| i.id.to_string()).collect()
            };
            let mut came = BTreeSet::new();
            let mut page = lab.inbox(seat, None);
            for _ in 0..wanted.len() + 2 {
                let Some(id) = page["page"].as_str().map(str::to_owned) else { break };
                let items = page["items"].as_array().unwrap();
                assert!(!items.is_empty());
                came.extend(items.iter().map(|i| i["id"].as_str().unwrap().to_owned()));
                page = lab.inbox(seat, Some(&id));
            }
            assert!(page["page"].is_null());
            let lost: Vec<_> = wanted.difference(&came).collect();
            let lost: Vec<_> =
                lost.iter().map(|i| lab.s().inbox[&seat].item(&i.as_str().into())).collect();
            assert!(lost.is_empty(), "seed {seed}: {lost:?}");
        }
    }
    assert!(tried > 8, "{tried}");
}

/// 16: never more wake-ups than the limit, and none without consent.
#[test]
fn rule_16_no_wake_beyond_the_limit_or_without_consent() {
    let rang = std::cell::Cell::new(0);
    always(|before, lab, new| {
        for e in new.iter().filter(|e| matches!(e.body, Body::Rung { .. })) {
            rang.set(rang.get() + 1);
            assert!(before.c.wakes.allowed && !before.c.paused && !before.c.closed, "{e:?}");
            assert!(lab.c.wakes.used.len() <= before.c.wakes.limit as usize);
        }
    });
    assert!(rang.get() > 20, "{}", rang.get());
}
