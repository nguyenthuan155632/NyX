//! A Council to try things on, with a clock and names that are the same each
//! time.
#![allow(dead_code)]

use nyx_council::*;
use serde_json::{Value, json};

/// Numbers that look random and are the same for the same seed.
pub struct Dice(pub u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 >> 3
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }

    pub fn one<'a, T>(&mut self, of: &'a [T]) -> Option<&'a T> {
        if of.is_empty() { None } else { of.get(self.below(of.len())) }
    }
}

impl Ids for Dice {
    fn random(&mut self) -> u64 {
        self.next()
    }
}

pub struct Lab {
    pub c: Council,
    pub at: Millis,
    pub dice: Dice,
    pub answers: Answers,
}

pub type Did = Result<Vec<Event>, Refusal>;

pub const A: SeatId = SeatId::A;
pub const B: SeatId = SeatId::B;

pub fn main() -> BranchId {
    BranchId::main()
}

pub fn d(id: &str) -> DecisionId {
    id.into()
}

pub fn t(id: &str) -> TaskId {
    id.into()
}

pub fn occupant(agent: AgentKind, session: &str) -> Occupant {
    Occupant {
        agent,
        session: session.into(),
        model: None,
        folder: String::new(),
        knew: Knowledge::NewSession,
        elsewhere: false,
        since: 0,
    }
}

impl Lab {
    pub fn new(start: Start) -> Self {
        let mut lab = Self {
            c: Council::new(),
            at: 1_800_000_000_000,
            dice: Dice::new(7),
            answers: Answers::default(),
        };
        lab.person(Do::Create(start)).expect("it begins");
        lab
    }

    /// Two agents who are there, and no thinking alone first.
    pub fn talking(mode: Mode) -> Self {
        let mut start = Start::new("First", mode, &[AgentKind::Claude, AgentKind::Codex]);
        start.alone = Some(false);
        start.wakes = true;
        start.shared = true;
        let mut lab = Self::new(start);
        lab.all_join();
        lab
    }

    pub fn all_join(&mut self) {
        self.all_join_in(&main());
    }

    pub fn all_join_in(&mut self, branch: &BranchId) {
        let seats = self.c.state(branch).unwrap().seats.clone();
        for seat in seats.iter().filter(|s| s.state == SeatState::Invited) {
            let code = seat.invitation.as_ref().unwrap().code.clone();
            let who =
                occupant(seat.agent, &format!("{branch}-{}-{}", seat.id, seat.occupants.len()));
            self.act_in(branch, Actor::seat(seat.id), Do::Join { code, occupant: who }).unwrap();
        }
    }

    pub fn act(&mut self, who: Actor, act: Act) -> Did {
        self.at += 1000;
        let sealed = act.body().map(|(_, a)| a.clone());
        let before = self.c.clone();
        let events = self.c.decide(who, act, self.at, &mut self.dice)?;
        assert!(*self.c == *before, "`decide` changed something");
        if let Some(answer) = sealed {
            self.c.hold(answer);
        }
        for event in &events {
            assert_eq!(log::read(&log::line(event)).as_ref(), Ok(event), "it reads back as it was");
            self.c.apply(event);
        }
        assert_eq!(self.c.broken, None);
        Ok(events)
    }

    pub fn act_in(&mut self, branch: &BranchId, who: Actor, what: Do) -> Did {
        self.act(who, Act::new(what).on(branch))
    }

    pub fn person(&mut self, what: Do) -> Did {
        self.act(Actor::window(), what.into())
    }

    pub fn seat(&mut self, seat: SeatId, what: Do) -> Did {
        self.act(Actor::seat(seat), what.into())
    }

    pub fn nyx(&mut self, what: Do) -> Did {
        self.act(Actor::Nyx, what.into())
    }

    pub fn s(&self) -> &State {
        self.c.main()
    }

    pub fn d(&self, id: &str) -> &Decision {
        self.s().decision(&id.into()).unwrap()
    }

    pub fn word(&self, id: &str) -> Word {
        self.s().word(self.d(id))
    }

    pub fn settled(&self, id: &str) -> bool {
        self.s().is_settled(&id.into())
    }

    pub fn rev(&self, id: &str) -> Rev {
        Rev::hash(&self.d(id).now().unwrap().hash)
    }

    pub fn standing(&self) -> Standing {
        Standing::of(&self.c, self.s())
    }

    pub fn changed(&self) -> Vec<String> {
        self.standing().changed.iter().map(|p| p.to_string()).collect()
    }

    pub fn waits(&self) -> Vec<String> {
        self.standing().waits.iter().map(|p| p.to_string()).collect()
    }

    pub fn held(&self) -> Vec<String> {
        self.standing().held.iter().map(|p| p.to_string()).collect()
    }

    pub fn states(&self) -> Vec<TaskState> {
        self.s().tasks.iter().map(|t| t.state).collect()
    }

    pub fn add(&mut self, text: &str, rests_on: &[&str]) -> DecisionId {
        let point = Point {
            title: text.to_owned(),
            wording: Some(Wording::of(format!("text of {text}"))),
            rests_on: rests_on.iter().map(|d| (*d).into()).collect(),
            ..Point::default()
        };
        self.person(Do::Add(point)).unwrap();
        self.s().decisions.last().unwrap().id.clone()
    }

    pub fn stand(&mut self, seat: SeatId, id: &str, say: Say) -> Did {
        let revision = self.rev(id);
        self.seat(seat, Do::Stand { decision: id.into(), revision, signature: say.into() })
    }

    pub fn agree(&mut self, id: &str) {
        for seat in self.s().members() {
            self.stand(seat, id, Say::Agree).unwrap();
        }
    }

    pub fn reword(&mut self, seat: SeatId, id: &str, text: &str) -> Did {
        let revision = self.rev(id);
        self.seat(
            seat,
            Do::Reword {
                decision: id.into(),
                revision,
                wording: Wording::of(text),
                title: None,
                parents: Vec::new(),
                idea: None,
            },
        )
    }

    pub fn rule(&mut self, id: &str, yes: bool) -> Did {
        let revision = self.rev(id);
        self.person(Do::Rule { decision: id.into(), revision, yes, why: None })
    }

    /// By the person: for what is approved an agent may only ask.
    pub fn reopen(&mut self, id: &str) -> Did {
        self.person(Do::Reopen { decision: id.into(), why: "x".into(), refs: Vec::new() })
    }

    pub fn approve(&mut self) -> Did {
        let plan = self.standing().id;
        self.person(Do::Approve { plan, without: Default::default() })
    }

    pub fn task(&mut self, title: &str, of: &[&str], needs: &[&str], owner: SeatId, area: &str) {
        let task = Task {
            title: title.into(),
            carries_out: of.iter().map(|d| (*d).into()).collect(),
            needs: needs.iter().map(|d| (*d).into()).collect(),
            owner: Some(owner),
            area: vec![area.into()],
            ..Task::default()
        };
        self.person(Do::AddTask(task)).unwrap();
    }

    fn owner(&self, id: &str) -> SeatId {
        self.s().task(&id.into()).unwrap().owner.unwrap()
    }

    pub fn take(&mut self, id: &str) -> Did {
        self.seat(self.owner(id), Do::Take { task: id.into() })
    }

    /// Done with one file in its area, and committed.
    pub fn done(&mut self, id: &str) -> Did {
        let owner = self.owner(id);
        let area = self.s().task(&id.into()).unwrap().area[0].clone();
        let files = vec![format!("{area}/x.rs")];
        let events = self.seat(owner, Do::Done { task: id.into(), files })?;
        let made = Made { commit: format!("c-{id}").as_str().into(), patch: format!("p-{id}") };
        self.nyx(Do::CommitSeen { task: id.into(), made }).unwrap();
        Ok(events)
    }

    pub fn build(&mut self, ids: &[&str]) {
        for id in ids {
            self.take(id).unwrap();
            self.done(id).unwrap();
        }
    }

    pub fn may_join(&self) -> bool {
        may_join(&self.c, self.s()).is_ok()
    }

    /// Joined, with checks that passed.
    pub fn join(&mut self, commit: &str) -> Did {
        let branches = [(A, "tip-a".into()), (B, "tip-b".into())].into_iter().collect();
        self.person(Do::JoinBegin { branches })?;
        self.nyx(Do::JoinEnd {
            commit: Some(commit.into()),
            conflicts: Vec::new(),
            repairs: None,
            found: false,
        })?;
        self.seat(
            A,
            Do::Attach(Evidence {
                checks: Some(CheckRun { commit: commit.into(), passed: true, files: Vec::new() }),
                ..evidence("checks")
            }),
        )
    }

    pub fn landing(&self) -> Option<Landing> {
        let j = self.s().joined.as_ref()?;
        Some(Landing {
            commit: j.commit.clone(),
            target: j.target.clone(),
            tip: j.tip.clone(),
            how: How::Merge,
        })
    }

    pub fn moved(&mut self, tip: &str, files: &[&str], rewritten: bool) -> Did {
        self.nyx(Do::TargetMoved {
            tip: tip.into(),
            files: files.iter().map(|f| (*f).into()).collect(),
            rewritten,
            base: None,
        })
    }

    pub fn ring(&mut self, seats: &[SeatId], branch: &str) -> Did {
        let what =
            Do::Ring { seats: seats.to_vec(), why: RingWhy::Due, cents: None, used_up: false };
        self.act_in(&branch.into(), Actor::Nyx, what)
    }

    pub fn fork(&mut self, at: Option<Seq>, who: Who) -> Did {
        let name = "another way".into();
        self.person(Do::Fork { name, parent: main(), at, from: None, who })
    }

    /// The name of a new branch in which agents of its own sit.
    pub fn forked(&mut self) -> String {
        self.forked_at(None)
    }

    pub fn forked_at(&mut self, at: Option<Seq>) -> String {
        self.fork(at, Who::NewSessions).unwrap();
        let id = self.c.branches.last().unwrap().id.clone();
        self.all_join_in(&id);
        id.to_string()
    }

    /// The same once more, to try something that it does not keep.
    pub fn copy(&self) -> Self {
        Self {
            c: self.c.clone(),
            at: self.at,
            dice: Dice(self.dice.0),
            answers: self.answers.clone(),
        }
    }

    pub fn wake(&mut self, allowed: Option<bool>, limit: Option<u32>) -> Did {
        self.person(Do::Wakes { allowed, limit, seats: None })
    }

    /// A message of an agent, as it comes over the wire.
    pub fn say(&mut self, seat: SeatId, body: Value) -> Value {
        let who = Speaker { seat, sure: Sure::Client, helper: false };
        self.say_as(Some(who), &main(), body)
    }

    pub fn say_as(&mut self, who: Option<Speaker>, branch: &BranchId, body: Value) -> Value {
        self.at += 1000;
        let caller = wire::Caller { who, branch: branch.clone(), ..wire::Caller::default() };
        let shelf = wire::Shelf::default();
        let reply =
            wire::serve(&self.c, &self.answers, &shelf, &caller, &body, self.at, &mut self.dice);
        let mut again = self.c.clone();
        for kept in &reply.bodies {
            if let wire::Kept::Sealed(_, answer) = kept {
                again.hold(answer.clone());
            }
        }
        reply.events.iter().for_each(|e| again.apply(e));
        assert!(*again == *reply.after, "events and state differ");
        self.c = reply.after;
        if let Some((op, asked)) = reply.keep {
            self.answers.keep(&op, asked, reply.answer.clone());
        }
        reply.answer
    }

    pub fn inbox(&mut self, seat: SeatId, ack: Option<&str>) -> Value {
        let mut body = json!({ "verb": "inbox" });
        if let Some(ack) = ack {
            body["ack"] = ack.into();
        }
        self.say(seat, body)
    }

    /// A chain d1 <- d2 <- d3, one apart (d4, the `d9` of the prototype), and
    /// tasks on them; all signed and approved.
    pub fn chain() -> Self {
        let mut lab = Self::talking(Mode::Build);
        for (name, on) in [("d1", &[][..]), ("d2", &["d1"]), ("d3", &["d2"]), ("d9", &[])] {
            let id = lab.add(name, on);
            lab.agree(id.as_str());
        }
        lab.task("t1", &["d1"], &[], A, "src/a");
        lab.task("t3", &["d3"], &[], B, "src/b");
        lab.task("t4", &[], &["t2"], B, "src/c");
        lab.task("t9", &["d4"], &[], A, "docs");
        lab.person(Do::SetChecks { checks: vec![Check::of("cargo test")] }).unwrap();
        lab.approve().unwrap();
        lab
    }
}

pub fn evidence(title: &str) -> Evidence {
    Evidence {
        id: Default::default(),
        title: title.into(),
        shows: String::new(),
        about: Vec::new(),
        from: Source::Command,
        command: None,
        head: String::new(),
        body: None,
        seen: Seen::ByNyx,
        repeats: None,
        partial: false,
        private: false,
        checks: None,
        by: None,
        own_word: false,
        at: 0,
    }
}

pub fn claim(kind: ClaimKind, text: &str, about: &str) -> Claim {
    Claim {
        id: Default::default(),
        kind,
        text: text.into(),
        why: format!("because of {text}"),
        about: Some(about.into()),
        evidence: Vec::new(),
        would_change_if: None,
        effort: None,
    }
}

pub fn code(did: Did) -> Option<Code> {
    did.err().map(|r| r.code)
}
