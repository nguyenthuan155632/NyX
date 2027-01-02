//! What waits for the person, as one line with at most two buttons.

use nyx_council::{Council, DecisionId, Need, Notice, TaskId, WAKES};

use super::{Source, button};
use crate::ui::council::{Button, CouncilAct, CouncilView, Follow, NeedCard, NoticeView, PanelId, colors::Ink};

pub fn add(src: &Source, now: &Council, v: &mut CouncilView) {
    let card = |n: &Need| card(src, n);
    // What was said last is in the talk already.
    let all: Vec<&Need> = src.needs.iter().filter(|n| **n != Need::TalkRests && **n != Need::Wakes).collect();
    v.more = all.len().saturating_sub(1);
    v.needs = all.first().map(|n| card(n));
    let urgent = all.iter().filter(|n| n.is_urgent()).count() + usize::from(now.paused && now.interrupted);
    v.head.needs_you = urgent > 0 || src.around.cannot_save;
    v.head.says = match (urgent, all.first()) {
        _ if src.around.cannot_save => "Council cannot save".into(),
        (0, _) => String::new(),
        (1, Some(Need::Question(_))) => "1 question for you".into(),
        (1, _) => "1 thing waits for you".into(),
        (n, _) => format!("{n} things wait for you"),
    };
}

fn card(src: &Source, n: &Need) -> NeedCard {
    let title = |d: &DecisionId| format!("“{}”", src.title(d));
    let task = |t: &TaskId| src.state.task(t).map_or_else(|| t.to_string(), |t| format!("“{}”", src.text(&t.title)));
    let see = |d: &DecisionId| button("See it", CouncilAct::Follow(Follow::Point(d.clone())));
    let (text, buttons): (String, Vec<Button>) = match n {
        Need::Vouch { id, seat } => {
            (format!("Is this from {}? NyX cannot tell who sent it.", src.name(*seat)), vec![button("Yes", CouncilAct::Vouch(id.clone(), true)), button("No", CouncilAct::Vouch(id.clone(), false))])
        }
        Need::Question(id) => {
            let note = src.state.note(id);
            let (who, text) = note.map_or((String::new(), String::new()), |n| (src.name(n.seat), src.text(n.text.as_deref().unwrap_or(""))));
            let answer = note.map(|n| button("Answer", CouncilAct::Receiver(crate::ui::council::To::One(n.seat))).go());
            (format!("{who} asks only you: {text}"), answer.into_iter().collect())
        }
        Need::Lost(seat) => (
            format!("{} has ended. Its seat is kept.", src.name(*seat)),
            vec![button("Same session again", CouncilAct::Bring(*seat, true)), button("A new one, with the brief", CouncilAct::Bring(*seat, false))],
        ),
        Need::Decide(d) => (format!("Talk does not settle {}. You decide.", title(d)), vec![see(d)]),
        Need::Confirm(d) => (format!("You decided {}, and something under it changed.", title(d)), vec![button("It still holds", CouncilAct::Confirm(d.clone())), see(d)]),
        Need::Shaken(d) => (format!("What {} rests on has failed.", title(d)), vec![button("Reopen", CouncilAct::Reopen(d.clone())), see(d)]),
        Need::Reopen(d) => (format!("One of them would not decide {} again.", title(d)), vec![button("Reopen", CouncilAct::Reopen(d.clone())), see(d)]),
        Need::Approve { changed, .. } => {
            let text = match (src.state.approval().is_some(), changed.len()) {
                (false, _) => "The plan is ready for you.".to_owned(),
                (true, 1) => "The plan changed in 1 part. That part waits for you, the rest goes on.".into(),
                (true, n) => format!("The plan changed in {n} parts. Those wait for you, the rest goes on."),
            };
            (text, vec![button("See what you approve", CouncilAct::Panel(PanelId::Approve)).go()])
        }
        Need::Reveal(e) => ("All are ready. Open what they wrote?".into(), vec![button("Reveal now", CouncilAct::Reveal(e.clone())).keys("v").go()]),
        Need::Judge => ("All results are there. Judge them before you see the names.".into(), vec![button("See them", CouncilAct::Judge).go()]),
        Need::NotWorthIt(x) => ("An experiment would change nobody's mind, whatever comes out.".into(), vec![button("See it", CouncilAct::Experiment(x.clone()))]),
        Need::Owner(t) => (format!("Nobody has the task {}.", task(t)), vec![button("Choose who", CouncilAct::Task(t.clone()))]),
        Need::SameFiles(a, b) => (format!("{} and {} may change the same files.", task(a), task(b)), vec![button("See them", CouncilAct::Task(a.clone()))]),
        Need::Commit(t) => (format!("{} is done, and its changes are in no commit.", task(t)), vec![button("See what goes in", CouncilAct::Commit(t.clone()))]),
        Need::Join => ("All tasks are done. Put them together and check them?".into(), vec![button("Join them", CouncilAct::Join).go()]),
        Need::JoinFailed => ("Their changes do not go together.".into(), vec![button("See where", CouncilAct::Join)]),
        Need::Land => ("It is joined and checked. Nothing is in your branch yet.".into(), vec![button("See it, and land it", CouncilAct::Land).go()]),
        Need::Rival(d) => (format!("A branch has another wording for {}.", title(d)), vec![see(d)]),
        Need::Suggestion(d) => (format!("{} is only a suggestion until someone takes it up.", title(d)), vec![button("Take it up", CouncilAct::TakeUp(d.clone())), see(d)]),
        Need::TalkRests => ("They have said what they had.".into(), vec![button("Go on", CouncilAct::GoOn)]),
        Need::Wakes => (limit(src), vec![button(format!("Allow {WAKES} more"), CouncilAct::MoreWakes)]),
        Need::Challenge => ("They agreed on nearly all from the start. Ask one to break the plan?".into(), vec![button("Ask for it", CouncilAct::Challenge)]),
    };
    NeedCard { text, urgent: n.is_urgent(), buttons }
}

fn limit(src: &Source) -> String {
    format!("The limit of {} wake-ups is reached.", src.head.wakes.limit)
}

/// Someone has news and nobody may tell it: the person can.
pub fn news(src: &Source) -> NoticeView {
    let who: Vec<String> = src.around.news.iter().map(|s| src.name(*s)).collect();
    let (wakes, one) = (&src.head.wakes, who.len() == 1);
    let spent = wakes.allowed && wakes.left() == 0;
    let why = if spent { limit(src) } else { format!("NyX may not wake {}.", if one { "it" } else { "them" }) };
    let sentence = Notice::news().to_string();
    let mut buttons = vec![button("Copy", CouncilAct::Copy(sentence.clone())), button("I sent it", CouncilAct::Sent)];
    if spent {
        buttons.push(button(format!("Allow {WAKES} more"), CouncilAct::MoreWakes));
    }
    NoticeView { ink: Ink::Need, text: format!("{} {} news. {why} Send there:", who.join(" and "), if one { "has" } else { "have" }), sentence: Some(sentence), buttons }
}
