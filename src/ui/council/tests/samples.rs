//! Views to draw: one with everything in it, and one for each state.

use nyx_council::{DecisionId, EvidenceId, Hash, MemId, Mode, TurnId};

use super::super::*;
use colors::{Ink, SEATS};

pub type Sample = (&'static str, CouncilView);

const LONG: &str = "Operations and not whole states, so that two phones which were both offline can be put together again without one of them losing what the other did meanwhile. \
    A state would be smaller, but the last one to come back would win, and nobody would be told.";
const WORD: &str = "aVeryLongNameWithoutAnySpaceInItThatHasToBeBrokenSomewhereAsItIsWiderThanTheLineItStandsIn_and_goes_on_for_more";

pub fn button(text: &str, act: CouncilAct) -> Button {
    Button::new(text, act)
}

fn row(n: usize, title: &str, shape: Shape, words: &str) -> RowView {
    RowView { id: DecisionId(format!("d{n}")), title: title.into(), shape, words: words.into(), ..RowView::default() }
}

/// A row for each way the threads can run.
pub fn rows() -> Vec<RowView> {
    let texts = |a: Option<&str>, b: Option<&str>| [a, b].map(|t| t.map(|t| (t.to_owned(), "says it is fairly sure, backed".to_owned()))).to_vec();
    vec![
        RowView { text: Some(LONG.into()), approved: Approved::Yes, ..row(1, "What is sent", Shape::Agree, "= agreed") },
        RowView { approved: Approved::Changed, ..row(2, "Where the order comes from", Shape::Concern(1), "=! agreed, 1 concern") },
        RowView { approved: Approved::Waits, own: texts(Some("The server counts"), Some(LONG)), ..row(3, "Who counts, and what happens when two count at the same time", Shape::Part, "~ Codex has to sign") },
        RowView { needs_you: true, selected: true, own: texts(Some(LONG), Some("By the count")), ..row(4, "Order of operations", Shape::Dispute, "<> disputed") },
        RowView { own: texts(Some(WORD), Some(LONG)), ..row(5, "A second dispute right after it", Shape::Dispute, "<> disputed") },
        RowView { own: texts(Some("A test that turns the network off"), None), ..row(6, "How it is tested", Shape::Only(0), "< only Claude Code") },
        RowView { own: texts(None, Some("Old phones get the old form")), ..row(7, "Old versions", Shape::Only(1), "> only Codex") },
        row(8, "What the person sees meanwhile", Shape::Open, "? open"),
        row(9, "A question that is sealed", Shape::Sealed(false), "<> disputed"),
        row(10, "How long it is kept", Shape::Yours, "+ yours"),
        row(11, WORD, Shape::Over(2), "+ yours, Codex objects"),
        row(12, "A push from the server", Shape::Later, "- later"),
        RowView { needs_you: true, ..row(13, "The file format", Shape::Shaken, "! shaken") },
        row(14, "Sending all of it each time", Shape::Replaced, "x rejected"),
        RowView { folded: 7, ..row(15, "7 points", Shape::Agree, "= agreed") },
    ]
}

fn lanes() -> Vec<LaneView> {
    vec![
        LaneView { name: "Claude Code".into(), state: "is here".into(), now: Some("reads crates/nyx-remote/src/review/operations/merge.rs".into()), ..LaneView::default() },
        LaneView { name: "Codex".into(), lane: Lane { ink: 1, gone: false }, state: "is here".into(), guided: true, unsure: true, ..LaneView::default() },
    ]
}

fn edit(text: &str) -> crate::ui::TabEdit {
    crate::ui::TabEdit { text: text.into(), caret: text.len(), ..Default::default() }
}

pub fn field(text: &str, to: To) -> FieldView {
    let one = nyx_council::SeatId::B;
    FieldView {
        to,
        receivers: vec![("To both".into(), Ink::You, To::All), ("Claude Code".into(), Ink::Seat(0), To::One(nyx_council::SeatId::A)), ("Codex".into(), Ink::Seat(1), To::One(one)), ("Both, sealed".into(), Ink::Text, To::Sealed)],
        warns: matches!(to, To::One(_)).then(|| ("Only Codex gets this. Claude Code is not told.".into(), Ink::Need)),
        ..FieldView::new(FieldId::Say, edit(text), true, "Say something", button("Send", CouncilAct::Send).keys("↩"))
    }
}

fn turns() -> Vec<TurnView> {
    let turn = |n: usize, by: By, text: &str| TurnView { id: TurnId(format!("m{n}")), by, text: text.into(), ..TurnView::default() };
    let id = || TurnId("m4".into());
    vec![
        turn(1, By::You, "How do two phones agree again after both were offline?"),
        TurnView { kind: "proposes", idea: true, ..turn(2, By::Lane(0), LONG) },
        TurnView { same: true, ..turn(3, By::Lane(0), "And each operation has a name of its own, so sending one twice does no harm.") },
        TurnView {
            kind: "counters",
            selected: true,
            new: true,
            quote: Some(format!("Claude Code: {LONG}")),
            links: vec![("on Order of operations".into(), CouncilAct::Select("d4".into())), ("src/remote/merge.rs:61".into(), CouncilAct::Source)],
            buttons: vec![button("An idea", CouncilAct::Idea(id())).keys("i"), button("Make a point of it", CouncilAct::MakePoint(id())).keys("D"), button("Prove it", CouncilAct::ProveTurn(id())).keys("E"), button("Branch here", CouncilAct::AskFork(id())).keys("B")],
            fork: Some(FieldView::new(FieldId::Fork, edit("by count"), true, "A name for the branch", button("Branch", CouncilAct::Fork(id())).keys("↩").go())),
            ..turn(4, By::Lane(1), &[LONG; 5].join("\n"))
        },
        TurnView { kind: "", ..turn(5, By::Whisper(1), "Is that from the code, or do you guess?") },
        TurnView { guided: true, kind: "narrows it", ..turn(6, By::Lane(1), WORD) },
        turn(7, By::Asks(0), "May I run the tests of the phone?"),
        TurnView { assigned: true, branch: Some(("by-count".into(), "f1".into())), ..turn(8, By::Lane(0), "If the clock of one is wrong, its words come last for ever.") },
        turn(9, By::Nyx, "The talk was frozen."),
    ]
}

fn topic() -> TopicView {
    let id = || DecisionId("d4".into());
    TopicView {
        id: id(),
        title: "Order of operations".into(),
        words: "<> disputed · revision 2".into(),
        warns: vec!["It rests on “What is sent”, which is open.".into()],
        below: vec!["On this rest “Who counts”, “Old versions”.".into()],
        wording: Some(LONG.into()),
        stances: vec![
            StanceView { lane: 0, words: "objects".into(), why: Some(LONG.into()), confidence: "says it is very sure".into(), backed: "backed twice", ..StanceView::default() },
            StanceView { lane: 1, words: "agrees, with a concern, after private advice".into(), why: Some(WORD.into()), ..StanceView::default() },
        ],
        history: vec![
            Step { lane: None, words: "first wording, by Claude Code".into(), why: None },
            Step { lane: Some(1), words: "objects".into(), why: Some(("by evidence: the test failed twice".into(), true)) },
            Step { lane: Some(0), words: "agrees".into(), why: Some(("no reason given".into(), false)) },
        ],
        experiment: Some(experiment()),
        links: vec![("Evidence: the test failed twice".into(), CouncilAct::Follow(Follow::Evidence("e1".into())))],
        turns: turns().into_iter().take(3).collect(),
        older: 21,
        own: Some(FieldView::new(FieldId::Own, edit(LONG), true, "In your words", button("Decide", CouncilAct::DecideOwn(id())).keys("↩").go())),
        deadlock: Some(DeadlockView {
            agreed: vec!["Operations are sent, and no states".into()],
            positions: vec![(0, LONG.into(), "a test with two wrong clocks".into()), (1, "By the count".into(), String::new())],
            ways: vec![button("Take that of Claude Code", CouncilAct::Later(id())).keys("1"), button("Ask for better evidence", CouncilAct::AskEvidence(id())).keys("2"), button("In my own words", CouncilAct::AskOwn(id())).keys("3")],
            waits: "Waiting for it: Codex, 1 task.".into(),
        }),
        buttons: vec![button("In my own words", CouncilAct::AskOwn(id())).keys("c"), button("Ask sealed", CouncilAct::AskSealed(id())).keys("s"), button("Switch sides", CouncilAct::SwitchSides(id())).keys("x").off(true), button("Later", CouncilAct::Later(id()))],
    }
}

fn experiment() -> ExperimentView {
    ExperimentView {
        state: "It runs, by Codex".into(),
        claim: "Two wrong clocks lose a word".into(),
        holds_if: "the merged list has fewer than 4".into(),
        fails_if: "it has all 4".into(),
        where_: "cargo test -p nyx-remote clocks, without the network, at most 10 min and 2 threads".into(),
    }
}

fn evidence() -> EvidenceView {
    let output: String = (0..80).map(|n| format!("test line {n} of an output that is rather long and goes on beyond the edge ... ok\n")).collect();
    let piece = PieceView {
        id: EvidenceId("e1".into()),
        title: "With two wrong clocks one word is lost".into(),
        by: By::Lane(1),
        seen: "NyX saw the command end. Repeated once.".into(),
        shows: LONG.into(),
        command: Some(format!("cargo test -p nyx-remote --test clocks -- {WORD}")),
        head: output,
        rest: 412,
        touches: vec![("“Order of operations”".into(), CouncilAct::Select("d4".into()))],
        changed: vec![(0, "“Order of operations”".into())],
        ..PieceView::default()
    };
    let told = PieceView { id: EvidenceId("e2".into()), title: "A page says so".into(), by: By::You, told: true, seen: "Only told. NyX did not see it.".into(), command: None, head: String::new(), selected: true, ..piece.clone() };
    EvidenceView { pieces: vec![PieceView { selected: true, ..piece.clone() }, told, PieceView { id: EvidenceId("e3".into()), selected: false, ..piece }], running: vec![experiment()] }
}

/// A view with all of it: in the talk, the plan and a point.
pub fn rich() -> CouncilView {
    CouncilView {
        form: Form::Open,
        revision: 1,
        head: HeadView {
            word: "Open".into(),
            line: "Open, with one question sealed. Nobody sees another's answer before all are in.".into(),
            evidence: 12,
            view: View::Plan,
            objective: "Comments on a review that work without a network".into(),
            says: "2 things wait for you".into(),
            needs_you: true,
            branch: Some(branches(false)),
            ..HeadView::default()
        },
        lanes: lanes(),
        rows: rows(),
        topic: Some(topic()),
        talk: TalkView { turns: turns(), older: 3, now: vec![(0, "reads merge.rs".into())], sealed: Some(vec![(0, true), (1, false)]), rests: true, new: 2 },
        evidence: evidence(),
        needs: Some(NeedCard {
            text: "Talk does not settle “Order of operations”. You decide.".into(),
            urgent: true,
            buttons: vec![button("See it", CouncilAct::Follow(Follow::Point("d4".into()))), button("It still holds", CouncilAct::Confirm("d4".into()))],
        }),
        more: 1,
        field: Some(field("Is the order kept when two phones were offline?", To::All)),
        ..CouncilView::default()
    }
}

fn branches(open: bool) -> BranchBar {
    let row = |id: &str, name: &str, from: &str, here| BranchRow { id: id.into(), name: name.into(), from: from.into(), here };
    BranchBar { name: "main talk".into(), main: true, open, all: vec![row("main", "main talk", "", true), row("f1", "by-count-and-not-by-the-clock", "from main talk, rests", false), row("f2", WORD, "from by-count, set aside: too slow", false)] }
}

fn notice(ink: Ink, text: &str) -> NoticeView {
    NoticeView { ink, text: text.into(), ..NoticeView::default() }
}

fn start(f: impl FnOnce(&mut StartView)) -> CouncilView {
    let seat = |name: &str, n: u8, about: &str| StartSeat { name: name.into(), ink: Ink::Seat(n), chosen: true, about: about.into(), ..StartSeat::default() };
    let mut s = StartView {
        objective: FieldView::new(FieldId::Objective, edit(""), true, "What should come out of it?", button("", CouncilAct::Write(FieldId::Objective, None))),
        mode: Mode::Build,
        seats: vec![seat("Claude Code", 0, "has talked for 41 min"), StartSeat { accepts_all: true, ..seat("Codex", 1, "a new session") }, StartSeat { taken: true, chosen: false, ..seat("Codex, tests", 1, "") }],
        folder: "Each in a folder of its own, from main.".into(),
        wake: false,
        limit: FieldView::new(FieldId::Limit, edit("20"), false, "20", button("", CouncilAct::Write(FieldId::Limit, None))),
        commits: false,
        shared: false,
        starting: false,
        wrong: Some("They are of two companies. Allow each to read what the other's agent publishes.".into()),
        ready: false,
    };
    f(&mut s);
    CouncilView { form: Form::Open, revision: 1, panel: Some(PanelView::Start(s)), ..CouncilView::default() }
}

fn approve(state: ApproveState) -> PanelView {
    let id = Hash("7be2".repeat(16));
    let change = state == ApproveState::Changed;
    PanelView::Approve(ApproveView {
        name: "plan 3 · 7be2".into(),
        state,
        counts: vec![(7, "agreed by both", false), (1, "agreed, with a concern", false), (1, "decided by you, over an objection", true), (2, "still open", true)],
        keeps: vec![(1, LONG.into(), String::new(), true), (0, "The file can become large".into(), "It becomes a test.".into(), false)],
        before: change.then(|| "plan 2 · 91ac".into()),
        changed: if change { vec![("What is sent".into(), Some("States".into()), Some(LONG.into())), ("Old versions".into(), None, Some("Old phones get the old form".into())), ("A push".into(), Some(WORD.into()), None)] } else { Vec::new() },
        waits: if change { vec!["Write the merge".into()] } else { Vec::new() },
        nothing_holds: false,
        tasks: vec![(Some(0), "Write the merge".into(), "crates/nyx-remote/src/review/, src/remote/review.rs".into()), (None, "Test it on a phone".into(), String::new())],
        checks: vec![("cargo test -p nyx-remote".into(), false), (WORD.into(), true)],
        challenge: Some("Nobody has tried to break this plan.".into()),
        target: "main".into(),
        why: change.then(|| FieldView::new(FieldId::Why, edit(""), true, "What is wrong with it?", button("Reject", CouncilAct::Reject).keys("↩"))),
        buttons: vec![button("Approve plan 3 · 7be2", CouncilAct::Approve(id.clone())).keys("⌘↩").go().off(state == ApproveState::NotReady), button("Back to the plan", CouncilAct::ClosePanel).keys("Esc")],
        id,
    })
}

fn memory(found: bool) -> PanelView {
    let item = |n: u32, open: bool| MemoryItem {
        id: MemId(format!("m{n}")),
        title: "How often the phone asks".into(),
        about: "12 Dec 2026 · found by polling".into(),
        why: LONG.into(),
        open,
        wording: "It asks when something is open, and else not at all.".into(),
        also: vec!["Ask each 500 ms: it empties the battery".into()],
        objections: vec![format!("Codex had a concern: {WORD}")],
        evidence: "an hour of asking: 9 % of the battery".into(),
        buttons: vec![button("Keep it in this plan", CouncilAct::KeepMemory("m1".into())), button("Write it to a file", CouncilAct::ExportMemory("m1".into()))],
    };
    PanelView::Memory(MemoryView {
        find: FieldView::new(FieldId::Find, edit(if found { "polling" } else { "" }), true, "What was it about?", button("", CouncilAct::Write(FieldId::Find, None))),
        grants: vec![("Agents may read what this project decided".into(), true, Grant::Project), ("Anthropic may get it, by Claude Code".into(), true, Grant::Anthropic), ("OpenAI may get it, by Codex".into(), false, Grant::OpenAi)],
        may: "Claude Code can search it. Codex is not told of it.".into(),
        found: if found { vec![item(1, true), item(2, false)] } else { Vec::new() },
        damaged: found.then(|| "The memory cannot be read from line 40 on. What is before it is shown, and nothing was deleted.".into()),
        alone: !found,
    })
}

/// Every state that has a look of its own.
pub fn all() -> Vec<Sample> {
    let with = |f: &dyn Fn(&mut CouncilView)| {
        let mut v = rich();
        f(&mut v);
        v
    };
    let panel = |p: PanelView| with(&|v| v.panel = Some(p.clone()));
    let empty = CouncilView { form: Form::Open, revision: 1, lanes: lanes(), field: Some(field("", To::All)), head: HeadView { word: "Open".into(), line: "Open. What they publish here both can read.".into(), ..HeadView::default() }, ..CouncilView::default() };
    let sealed = |dotted: bool| CouncilView {
        head: HeadView {
            word: "Sealed".into(),
            line: "Sealed. Neither sees the other's work. Claude Code is ready, Codex writes.".into(),
            sealed: true,
            dotted,
            ..HeadView::default()
        },
        ..empty.clone()
    };
    let replay = |damaged| ReplayView {
        last: 90,
        at: 40,
        marks: vec![(3, None), (4, Some(0)), (40, Some(1)), (41, None), (88, None)],
        damaged,
        words: "10:14  Codex objected on “Order of operations”".into(),
        new: 2,
        buttons: vec![button("Branch from here, with new sessions", CouncilAct::ForkPast(40)), button("Back to now", CouncilAct::Now).keys("Esc")],
    };
    let past = |damaged| {
        with(&|v| {
            (v.head.past, v.head.word, v.head.ink) = (true, "Past".into(), Ink::Link);
            (v.replay, v.field, v.needs) = (Some(replay(damaged)), None, None);
        })
    };
    vec![
        ("plan", rich()),
        ("point", with(&|v| v.inside = true)),
        ("talk", with(&|v| v.head.view = View::Talk)),
        ("whisper", with(&|v| (v.head.view, v.field) = (View::Talk, Some(field(LONG, To::One(nyx_council::SeatId::B)))))),
        ("ask-sealed", with(&|v| (v.head.view, v.field) = (View::Talk, Some(field("", To::Sealed))))),
        ("evidence", with(&|v| v.head.view = View::Evidence)),
        ("branches", with(&|v| v.head.branch = Some(branches(true)))),
        ("no-plan", CouncilView { ..empty.clone() }),
        ("no-talk", CouncilView { head: HeadView { view: View::Talk, ..empty.head.clone() }, ..empty.clone() }),
        ("no-evidence", CouncilView { head: HeadView { view: View::Evidence, ..empty.head.clone() }, ..empty.clone() }),
        ("sealed", sealed(false)),
        ("sealed-one-folder", sealed(true)),
        (
            "reveal",
            CouncilView {
                proposals: (0..2).map(|lane| ProposalView { lane, summary: LONG.into(), claims: vec![("What is sent".into(), "Operations".into()), (WORD.into(), WORD.into())], knew: "a new session, after private advice".into() }).collect(),
                motion: Motion { reveal: 0.4, ..Motion::default() },
                ..empty.clone()
            },
        ),
        ("all-agree", with(&|v| v.rows = (1..=9).map(|n| row(n, "What is sent", Shape::Agree, "= agreed")).collect())),
        ("paused", with(&|v| (v.head.paused, v.head.word, v.head.ink) = (true, "Paused".into(), Ink::Need))),
        ("blind", with(&|v| {
            v.head.blind = true;
            (v.lanes[0].name, v.lanes[1].name) = ("X".into(), "Y".into());
        })),
        ("cannot-save", with(&|v| v.notices = vec![NoticeView { buttons: vec![button("Try again", CouncilAct::SaveAgain)], ..notice(Ink::Bad, "Council cannot save. Nothing new is accepted until it can.") }])),
        (
            "has-news",
            with(&|v| {
                let sentence = nyx_council::Notice::news().to_string();
                v.notices = vec![NoticeView { sentence: Some(sentence.clone()), buttons: vec![button("Copy", CouncilAct::Copy(sentence)), button("I sent it", CouncilAct::Sent), button("Allow 20 more", CouncilAct::MoreWakes)], ..notice(Ink::Need, "Codex has news. The limit of 20 wake-ups is reached. Send there:") }];
            }),
        ),
        ("failed", with(&|v| v.notices = vec![NoticeView { buttons: vec![button("Close", CouncilAct::Read)], ..notice(Ink::Text, "The plan changed while you looked at it: it is plan 4 now.") }])),
        ("lost-seat", with(&|v| {
            v.lanes[1].lane.gone = true;
            let b = nyx_council::SeatId::B;
            v.needs = Some(NeedCard { text: "Codex has ended. Its seat is kept.".into(), urgent: true, buttons: vec![button("Same session again", CouncilAct::Bring(b, true)), button("A new one, with the brief", CouncilAct::Bring(b, false))] });
        })),
        ("past", past(None)),
        ("past-damaged", past(Some(60))),
        ("start", start(|_| {})),
        ("start-ready", start(|s| {
            (s.wake, s.commits, s.shared, s.ready, s.wrong) = (true, true, true, true, None);
            s.objective.edit = edit(LONG);
        })),
        ("starting", start(|s| (s.starting, s.wrong) = (true, None))),
        ("no-agents", start(|s| (s.seats, s.wrong) = (Vec::new(), Some("It takes two agents. Choose them, or start two here.".into())))),
        ("objective", panel(PanelView::Objective { field: FieldView::new(FieldId::Objective, edit(LONG), true, "", button("", CouncilAct::SetObjective)), approved: true })),
        ("approve", panel(approve(ApproveState::Ready))),
        ("approve-not-ready", panel(approve(ApproveState::NotReady))),
        ("approve-changed", panel(approve(ApproveState::Changed))),
        ("approved", panel(approve(ApproveState::Approved))),
        ("compare", {
            let d = |take| DifferView { title: "Order of operations".into(), words: "= agreed".into(), text: LONG.into(), take };
            let take = button("Take this over", CouncilAct::TakeOver("f1".into(), "d4".into()));
            panel(PanelView::Compare(CompareView { moments: false, same: 7, sides: [("The main talk".into(), vec![d(None)]), ("by-count".into(), vec![d(Some(take)), DifferView { title: WORD.into(), ..d(None) }])], buttons: vec![button("Ask for the best of both", CouncilAct::Combine), button("Close", CouncilAct::ClosePanel).keys("Esc")] }))
        }),
        ("compare-same", panel(PanelView::Compare(CompareView { same: 9, ..CompareView::default() }))),
        ("memory", panel(memory(true))),
        ("memory-empty", panel(memory(false))),
        ("recovered", panel(PanelView::Recovered(RecoveredView {
            kept: "9 points, 21 turns, 1 approval".into(),
            seats: vec![(0, "is here".into(), Vec::new()), (1, "has ended".into(), vec![button("Same session again", CouncilAct::Bring(nyx_council::SeatId::B, true))])],
            warns: Some("The last line of the record was half written and is left out.".into()),
            buttons: vec![button("Go on", CouncilAct::GoOnAfterStop).go(), button("Only look", CouncilAct::ClosePanel).keys("Esc")],
        }))),
        ("keys", panel(PanelView::Keys)),
        ("five", with(&|v| {
            v.lanes = (0..5).map(|n| LaneView { name: format!("Agent {n}"), lane: Lane { ink: n, gone: false }, state: "is here".into(), ..LaneView::default() }).collect();
            v.rows.iter_mut().for_each(|r| r.sides = [-1, -1, 1, 0, 1]);
            v.rows.iter_mut().for_each(|r| r.own = Vec::new());
            assert_eq!(v.lanes.len(), SEATS);
        })),
    ]
}
