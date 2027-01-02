//! The panels in the place of the views: the start, the approval, two branches
//! side by side, the memory, and what is kept after a stop.

use nyx_council::memory::{MemState, Memory, Query, Remembered};
use nyx_council::{Becomes, BranchId, Company, Council, DecisionId, PartId, Say, SeatState, Standing, State, TaskState, compare as differ, offers_challenge, was_challenged};

use super::{Source, button, topic};
use crate::ui::council::{
    ApproveState, ApproveView, Button, CompareView, CouncilAct, CouncilView, DifferView, FieldId, FieldView, Grant, MemoryItem, MemoryView, PanelId, PanelView, RecoveredView, StartSeat, StartView, colors::Ink,
};

pub fn panel(src: &Source, now: &Council, id: PanelId, v: &mut CouncilView) -> Option<PanelView> {
    Some(match id {
        PanelId::Start => {
            let s = start(src);
            v.main = s.ready.then_some(CouncilAct::Start);
            PanelView::Start(s)
        }
        PanelId::Objective => {
            v.main = Some(CouncilAct::SetObjective);
            PanelView::Objective { field: field(src, FieldId::Objective, "What should come out of it?"), approved: src.state.approval().is_some() }
        }
        PanelId::Approve => {
            let a = approve(src);
            v.main = a.buttons.iter().find(|b| b.go && !b.off).map(|b| b.act.clone());
            PanelView::Approve(a)
        }
        PanelId::Compare => PanelView::Compare(compare(src, now)?),
        PanelId::Memory => PanelView::Memory(memory(src, src.around.memory.unwrap_or(&Memory::default()))),
        PanelId::Recovered => PanelView::Recovered(recovered(src)),
        PanelId::Keys => PanelView::Keys,
    })
}

fn field(src: &Source, id: FieldId, hint: &str) -> FieldView {
    let edit = src.st.draft(id).map(|e| e.view());
    let edit = edit.unwrap_or_else(|| match id {
        FieldId::Limit => crate::ui::TabEdit { text: nyx_council::WAKES.to_string(), ..Default::default() },
        _ => Default::default(),
    });
    FieldView::new(id, edit, src.st.writes == Some(id), hint, button("", CouncilAct::Write(id, None)))
}

fn start(src: &Source) -> StartView {
    let (st, around) = (&src.st.start, src.around);
    let objective = field(src, FieldId::Objective, "What should come out of it?");
    let seats: Vec<StartSeat> = around
        .agents
        .iter()
        .enumerate()
        .map(|(n, a)| StartSeat { name: a.name.clone(), ink: Ink::Seat(a.kind as u8), chosen: st.seats.contains(&n) && !a.taken, taken: a.taken, about: a.about.clone(), accepts_all: a.accepts_all })
        .collect();
    let chosen = seats.iter().filter(|s| s.chosen).count();
    let companies: std::collections::BTreeSet<Company> = around.agents.iter().zip(&seats).filter(|(_, s)| s.chosen).map(|(a, _)| a.kind.company()).collect();
    let missing = match () {
        () if around.wrong.is_some() => around.wrong.map(str::to_owned),
        () if around.cannot_save => Some("Council cannot save, so none can begin.".into()),
        () if chosen < nyx_council::MIN_SEATS => Some("It takes two agents. Choose them, or start two here.".into()),
        () if chosen > nyx_council::MAX_SEATS => Some(format!("At most {} can take part.", nyx_council::MAX_SEATS)),
        () if !st.shared && companies.len() > 1 => Some("They are of two companies. Allow each to read what the other's agent publishes.".into()),
        () if st.wake && src.st.limit().is_none() => Some("The limit of wake-ups is a number from 1 to 999.".into()),
        () => None,
    };
    let ready = missing.is_none() && !objective.edit.text.trim().is_empty() && !around.starting;
    StartView {
        mode: st.mode,
        seats,
        folder: around.folder.to_owned(),
        wake: st.wake,
        limit: field(src, FieldId::Limit, "20"),
        commits: st.commits,
        shared: st.shared,
        starting: around.starting,
        wrong: missing.filter(|_| !around.starting || around.wrong.is_some()),
        ready,
        objective,
    }
}

fn approve(src: &Source) -> ApproveView {
    let (state, standing) = (src.state, Standing::of(src.head, src.state));
    let t = state.tally();
    let open = t.open + t.to_confirm > 0;
    let counts = [
        (t.agreed, "agreed by both", false),
        (t.with_concern, "agreed, with a concern", false),
        (t.by_you, "decided by you", false),
        (t.over_an_objection, "decided by you, over an objection", true),
        (t.to_confirm, "to be confirmed", true),
        (t.later, "put off", false),
        (t.open, "still open", true),
    ];
    let many = state.seats.len() > 2;
    let counts = counts.into_iter().filter(|(n, ..)| *n > 0).map(|(n, what, warn)| (n, if many && what == "agreed by both" { "agreed by all" } else { what }, warn));
    let all_hold = standing.is_valid();
    let status = match &standing.approval {
        _ if all_hold => ApproveState::Approved,
        Some(_) => ApproveState::Changed,
        None if open || t.agreed + t.with_concern + t.by_you + t.over_an_objection == 0 => ApproveState::NotReady,
        None => ApproveState::Ready,
    };
    let can = !all_hold && !src.past && !src.head.closed && (status != ApproveState::NotReady) && !(open && standing.approval.is_none());
    let text = match status {
        ApproveState::Changed => format!("Approve the change · {}", standing.id.short(4)),
        _ => format!("Approve {}", standing.name()),
    };
    let mut buttons = Vec::new();
    if !all_hold && !src.past {
        buttons.push(button(text, CouncilAct::Approve(standing.id.clone())).keys("⌘↩").go().off(!can));
        buttons.push(button("Reject", CouncilAct::Reject).keys("⌘⌫").off(src.head.closed));
    }
    if src.st.writes == Some(FieldId::Why) {
        buttons.clear();
    }
    let nobody = !was_challenged(state) && !all_hold;
    if nobody && offers_challenge(state) {
        buttons.push(button("Ask one to break it", CouncilAct::Challenge));
    }
    buttons.push(button("Back to the plan", CouncilAct::ClosePanel).keys("Esc"));
    let before = standing.approval.as_ref();
    let changed: Vec<(String, Option<String>, Option<String>)> = if before.is_some() { standing.changed.iter().map(|p| change(src, p)).collect() } else { Vec::new() };
    let target = state.ground.target.rsplit("refs/heads/").next().unwrap_or("").to_owned();
    let tasks = state.tasks.iter().filter(|t| t.state != TaskState::Dropped);
    let was: Vec<String> = before.map_or_else(Vec::new, |_| if standing.changed.iter().any(|p| p.as_str() == "checks") { Vec::new() } else { commands(state) });
    ApproveView {
        name: standing.name(),
        id: standing.id.clone(),
        state: status,
        counts: counts.collect(),
        keeps: keeps(src),
        before: before.map(|a| format!("plan {} · {}", a.n, a.plan.short(4))),
        waits: if before.is_some() { standing.waits.iter().map(|p| part(src, p)).collect() } else { Vec::new() },
        nothing_holds: before.is_some_and(|a| !a.parts.keys().any(|p| standing.is_good(p.as_str()))),
        changed,
        tasks: tasks.map(|t| (t.owner.map(|s| src.lane(s)), src.text(&t.title), t.area.join(", "))).collect(),
        checks: commands(state).into_iter().map(|c| (c.clone(), !was.contains(&c))).collect(),
        challenge: (nobody && state.phase == nyx_council::Phase::Approval && offers_challenge(state)).then(|| "Nobody has tried to break this plan.".into()),
        target: if target.is_empty() { "no branch yet".into() } else { target },
        buttons,
        why: (src.st.writes == Some(FieldId::Why)).then(|| {
            let mut f = field(src, FieldId::Why, "What is wrong with it?");
            f.send = button("Reject", CouncilAct::Reject).keys("↩").off(f.edit.text.trim().is_empty());
            f
        }),
    }
}

fn commands(state: &State) -> Vec<String> {
    state.checks.iter().map(|c| if c.folder.is_empty() { c.command.join(" ") } else { format!("{}  in {}", c.command.join(" "), c.folder) }).collect()
}

/// Objections the person went over, and concerns with what becomes of them.
fn keeps(src: &Source) -> Vec<(usize, String, String, bool)> {
    let state = src.state;
    let mut all = Vec::new();
    for d in state.decisions.iter().filter(|d| state.is_in_plan(d)) {
        for (lane, seat) in state.seats.iter().enumerate() {
            // After a ruling its wording may be a new one, which nobody signed:
            // the last word of each on the point is what is told.
            let last = d.stance(seat.id).or_else(|| d.stances.iter().rev().find(|s| s.seat == seat.id && !s.void).filter(|_| d.ruling.is_some()));
            match last.map(|s| (&s.say, &s.why)) {
                Some((Say::Object { .. }, why)) => all.push((lane, format!("{} ({})", src.text(why), src.text(&d.title)), String::new(), true)),
                Some((Say::AgreeBut { concern }, _)) => {
                    let then = match concern.becomes {
                        Becomes::Test => "It becomes a test.",
                        Becomes::Check => "It becomes a check before landing.",
                        Becomes::Watch => "It stands in the result, as something to watch.",
                        Becomes::Later => "It is put off.",
                        Becomes::Condition => "It is a condition for going on.",
                    };
                    all.push((lane, format!("{} ({})", src.text(&concern.text), src.text(&d.title)), then.into(), false));
                }
                _ => {}
            }
        }
    }
    all
}

/// What a part of the plan is called.
fn part(src: &Source, p: &PartId) -> String {
    match p.as_str() {
        "objective" => "The objective".into(),
        "checks" => "The commands that check it".into(),
        "scope" => "What they may do and how much".into(),
        "target" => "The branch to land on".into(),
        id if id.starts_with('t') => src.state.task(&id.into()).map_or_else(|| id.to_owned(), |t| src.text(&t.title)),
        id => src.title(&id.into()),
    }
}

/// A part that is another one than what was approved: its words then and now.
fn change(src: &Source, p: &PartId) -> (String, Option<String>, Option<String>) {
    let (state, name) = (src.state, part(src, p));
    let Some(at) = state.approval().map(|a| a.at) else { return (name, None, None) };
    let (old, new) = match p.as_str() {
        "objective" => {
            let text = |o: &nyx_council::Objective| o.text.clone();
            (state.objective.iter().rev().find(|o| o.at <= at).map(text), state.objective().map(text))
        }
        "checks" => (None, Some(commands(state).join("\n")).filter(|c| !c.is_empty())),
        "target" => (None, Some(state.ground.target.clone())),
        "scope" => (None, None),
        id if id.starts_with('t') => (None, state.task(&id.into()).filter(|t| t.state != TaskState::Dropped).map(|t| format!("{}: {}", src.text(&t.title), t.area.join(", ")))),
        id => match state.decision(&id.into()) {
            Some(d) => {
                let text = |r: &nyx_council::Revision| src.text(&r.wording.text);
                let now = if state.is_in_plan(d) { d.now().map(text) } else { None };
                (d.revisions.iter().rev().find(|r| r.at <= at).map(text), now)
            }
            None => (None, None),
        },
    };
    // With the same words it is something beside them that changed.
    if old == new { (name, None, new) } else { (name, old, new) }
}

fn compare(src: &Source, now: &Council) -> Option<CompareView> {
    let st = src.st;
    if st.replay.is_some() {
        return moments(src, now);
    }
    let other = st.other.clone().or_else(|| now.branches.iter().map(|b| b.id.clone()).find(|b| *b != st.branch))?;
    let (one, two) = (now.state(&st.branch)?, now.state(&other)?);
    let c = differ(one, two);
    let name = |id: &BranchId| if id.is_main() { "The main talk".to_owned() } else { now.branch(id).map_or_else(String::new, |b| b.name.clone()) };
    let view = |from: &BranchId, state: &State, into: bool, d: &DecisionId| {
        let d = state.decision(d)?;
        let take = (into && state.is_settled(&d.id) && !now.closed).then(|| button("Take this over", CouncilAct::TakeOver(from.clone(), d.id.clone())));
        Some(DifferView { take, ..differs(src, state, d) })
    };
    let side = |id: &BranchId, state: &State, into: bool, only: &[DecisionId]| {
        let both = c.differ.iter().map(|d| &d.decision).chain(only);
        (name(id), both.filter_map(|d| view(id, state, into, d)).collect::<Vec<_>>())
    };
    let mut buttons = Vec::new();
    if !now.closed {
        buttons.push(button("Ask for the best of both", CouncilAct::Combine));
        if !other.is_main() {
            buttons.push(button(format!("Set {} aside", name(&other)), CouncilAct::SetAside(other.clone())));
        }
    }
    buttons.push(button("Close", CouncilAct::ClosePanel).keys("Esc"));
    Some(CompareView { moments: false, same: c.same, sides: [side(&st.branch, one, false, &c.only_first), side(&other, two, true, &c.only_second)], buttons })
}

/// A point as it stands in one of the two.
fn differs(src: &Source, state: &State, d: &nyx_council::Decision) -> DifferView {
    let word = state.word(d);
    DifferView { title: src.text(&d.title), words: format!("{} {}", word.sign(), word.say(|s| src.name(s))), text: src.text(d.text()), take: None }
}

/// The marked moment and the one in view, the earlier one first.
fn moments(src: &Source, now: &Council) -> Option<CompareView> {
    let (here, marked, other) = (src.st.replay?, src.st.marked?, src.around.marked?);
    let past = src.around.past?;
    let mut two = [(marked, other), (here, past)];
    two.sort_by_key(|(at, _)| *at);
    let c = two[0].1.compare(two[1].1);
    let side = |(at, past): &(nyx_council::Seq, &nyx_council::Past), only: &[DecisionId]| {
        let name = now.log().get(*at).map_or_else(String::new, |e| src.clock(e.at));
        let all = c.differ.iter().map(|d| &d.decision).chain(only).filter_map(|d| past.state().decision(d));
        (name, all.map(|d| differs(src, past.state(), d)).collect())
    };
    let sides = [side(&two[0], &c.only_first), side(&two[1], &c.only_second)];
    Some(CompareView { moments: true, same: c.same, sides, buttons: vec![button("Close", CouncilAct::ClosePanel).keys("Esc")] })
}

fn memory(src: &Source, m: &Memory) -> MemoryView {
    let find = field(src, FieldId::Find, "What was it about?");
    let text = find.edit.text.trim().to_owned();
    let records: Vec<(&Remembered, String)> = if text.is_empty() {
        let mut all: Vec<&Remembered> = m.records.iter().filter(|r| r.state != MemState::Archived).collect();
        all.sort_by_key(|r| std::cmp::Reverse(r.at));
        all.into_iter().map(|r| (r, String::new())).collect()
    } else {
        let query = Query { text: &text, replaced: true, ..Query::default() };
        m.find(&query).into_iter().map(|f| (f.record, format!("found by {}", f.by.join(", ")))).collect()
    };
    let grants = src.around.grants;
    let has = |c: Company| grants.is_some_and(|g| g.companies.contains_key(&c));
    let project = grants.is_some_and(|g| g.project.is_some());
    let may = match (project, has(Company::Anthropic), has(Company::OpenAi)) {
        (false, ..) | (true, false, false) => "No agent can read it.",
        (true, true, true) => "Claude Code and Codex can search it. What they read was read, also when you take this back.",
        (true, true, false) => "Claude Code can search it. Codex is not told of it.",
        (true, false, true) => "Codex can search it. Claude Code is not told of it.",
    };
    MemoryView {
        grants: vec![
            ("Agents may read what this project decided".into(), project, Grant::Project),
            ("Anthropic may get it, by Claude Code".into(), has(Company::Anthropic), Grant::Anthropic),
            ("OpenAI may get it, by Codex".into(), has(Company::OpenAi), Grant::OpenAi),
        ],
        may: may.into(),
        found: records.into_iter().map(|(r, by)| record(src, r, by)).collect(),
        damaged: src.around.memory_damaged.map(|n| format!("The memory cannot be read from line {n} on. What is before it is shown, and nothing was deleted.")),
        alone: src.state.is_sealed(),
        find,
    }
}

fn record(src: &Source, r: &Remembered, by: String) -> MemoryItem {
    let state = match &r.state {
        MemState::Stands => String::new(),
        MemState::Challenged(_) => "challenged now".into(),
        MemState::Replaced(id) => format!("replaced by {id}"),
        MemState::Archived => "archived".into(),
    };
    let about = [day(r.at, src.around.offset), state, by].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
    let objections = r.stances.iter().filter_map(|(who, say, text)| {
        let text = text.as_ref()?;
        Some(format!("{who} {}: {text}", if say.is_no() { "objected" } else { "had a concern" }))
    });
    let evidence: Vec<String> = r.evidence.iter().map(|e| format!("{}: {}", e.what, e.result)).collect();
    let id = || r.id.clone();
    let mut buttons: Vec<Button> = Vec::new();
    if src.head.start.is_some() && !src.past && !src.head.closed && !matches!(r.state, MemState::Replaced(_)) {
        buttons.push(button("Keep it in this plan", CouncilAct::KeepMemory(id())));
        buttons.push(button("Challenge it", CouncilAct::ChallengeMemory(id())));
    }
    buttons.push(button("Write it to a file", CouncilAct::ExportMemory(id())));
    MemoryItem {
        title: r.title.clone(),
        about,
        why: r.why.clone(),
        open: src.st.record.as_ref() == Some(&r.id),
        wording: r.wording.clone(),
        also: r.rejected.iter().map(|(what, why)| if why.is_empty() { what.clone() } else { format!("{what}: {why}") }).collect(),
        objections: objections.collect(),
        evidence: evidence.join("\n"),
        buttons,
        id: id(),
    }
}

/// "12 Dec 2026", here.
fn day(at: u64, offset: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, m, d) = crate::history::civil((at as i64 / 1000 + offset).div_euclid(86_400));
    format!("{d} {} {y}", MONTHS[(m as usize - 1) % 12])
}

fn recovered(src: &Source) -> RecoveredView {
    let (head, state) = (src.head, src.state);
    let kept: Vec<String> = [
        topic::count(state.decisions.len(), "point"),
        topic::count(state.turns.len(), "turn"),
        topic::count(state.evidence.len(), "piece").map(|t| format!("{t} of evidence")),
        topic::count(state.approvals.len(), "approval"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let seats = state.seats.iter().filter(|s| s.state != SeatState::Left).map(|s| {
        let bring = |same: bool, text: &str| button(text, CouncilAct::Bring(s.id, same));
        let (words, buttons) = match s.state {
            SeatState::Present => ("is here", Vec::new()),
            _ => ("has ended", vec![bring(true, "Same session again"), bring(false, "A new one, with the brief")]),
        };
        (src.lane(s.id), words.to_owned(), buttons)
    });
    RecoveredView {
        kept: if kept.is_empty() { "what there was".into() } else { kept.join(", ") },
        seats: seats.collect(),
        warns: src.around.stopped.flatten().map(str::to_owned),
        buttons: vec![button("Go on", CouncilAct::GoOnAfterStop).go().off(head.closed), button("Only look", CouncilAct::ClosePanel).keys("Esc")],
    }
}

