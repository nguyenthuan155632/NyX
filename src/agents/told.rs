//! What a phone is told of an agent, from what NyX knows of it.

use std::path::Path;

use nyx_agents::hook::Subagent;
use nyx_agents::state::{Ask, AskKind};
use nyx_agents::transcript::{self, Item, Notice, NoticeKind, Step};
use nyx_agents::{AgentState, Decision, Info, Status};
use nyx_remote::{AgentAsk, AgentChoice, AgentInfo, AgentItem, AgentNotice, AgentNoticeKind, AgentOption, AgentPermission, AgentPicture, AgentStatus, AgentStep, AskedBy, EditKind, EditLine, PictureSource, State, StepDetail, StepKind, SubState};

use super::Known;
use super::subs::Subs;
use crate::remote::AgentNote;
use crate::remote::uploads::prompt;

/// The tool that shows a plan, which says nothing without it.
const PLAN: &str = "ExitPlanMode";

/// How the pane of the agent is told, unless it has ended or nothing says it. `kept`: not what it
/// asks or does.
pub fn note(known: &Known, kept: bool) -> Option<AgentNote> {
    if !known.is_told() {
        return None;
    }
    let state = &known.state;
    let (told, activity) = match &state.status {
        // It is still there: only its session ended.
        Status::Idle | Status::Stopped => (State::Idle, None),
        Status::Working { activity } => (State::Working, activity.clone()),
        Status::Waiting => (State::Waiting, None),
        Status::Finished => (State::Finished, None),
    };
    let question = state.ask.as_ref().map(|ask| ask.question.clone()).or_else(|| state.waiting_for.clone());
    Some(AgentNote { agent: state.agent.program(), state: told, activity: activity.filter(|_| !kept), question: question.filter(|_| !kept), since: state.since / 1000 })
}

pub fn status(state: &AgentState) -> AgentStatus {
    match &state.status {
        Status::Idle => AgentStatus::Ready,
        Status::Working { activity } => AgentStatus::Working { activity: activity.clone() },
        Status::Waiting => AgentStatus::Waiting,
        Status::Finished => AgentStatus::Finished,
        Status::Stopped => AgentStatus::Stopped { reason: None },
    }
}

/// What it runs with. `tilde` writes a folder short.
pub fn info(info: Info, branch: Option<&str>, tilde: impl Fn(&Path) -> String) -> AgentInfo {
    AgentInfo {
        model: info.model,
        effort: info.effort,
        context_pct: info.context_pct,
        cost: info.cost,
        mode: info.mode,
        cwd: info.cwd.as_deref().map(tilde),
        branch: branch.map(String::from),
    }
}

/// The same, with what its transcript says where nothing else did. `None` when
/// nothing is known. Of Codex the transcript knows the settings better, see [`Info::over`].
pub fn info_with(mut info: AgentInfo, read: Option<&Info>) -> Option<AgentInfo> {
    if let Some(read) = read {
        let first = read.rights.is_some();
        for (known, read) in [(&mut info.model, &read.model), (&mut info.effort, &read.effort), (&mut info.mode, &read.mode)] {
            if first && read.is_some() {
                known.clone_from(read);
            }
        }
        for (known, read) in [(&mut info.model, &read.model), (&mut info.effort, &read.effort), (&mut info.cost, &read.cost), (&mut info.mode, &read.mode)] {
            if known.is_none() {
                known.clone_from(read);
            }
        }
        info.context_pct = info.context_pct.or(read.context_pct);
    }
    Some(info).filter(|info| *info != AgentInfo::default())
}

/// What of it stands with the pane, where every change is told to every phone.
pub fn info_short(info: AgentInfo) -> Option<AgentInfo> {
    info_with(AgentInfo { model: info.model, context_pct: info.context_pct, ..AgentInfo::default() }, None)
}

/// What it asks, where a phone can answer that. `tilde` writes a folder short.
pub fn ask(state: &AgentState, branch: Option<&str>, tilde: impl Fn(&Path) -> String) -> Option<AgentAsk> {
    let ask = state.ask.as_ref().filter(|ask| state.status == Status::Waiting && !ask.needs_terminal)?;
    let (id, since) = (ask.id.clone(), Some(state.since / 1000));
    let agent = ask.subagent.as_ref().map(asked_by);
    Some(match &ask.kind {
        AskKind::Permission { tool, command, folder, risky, note } => AgentAsk::Permission(AgentPermission {
            id,
            question: match note {
                Some(plan) if tool == PLAN => format!("{}\n\n{plan}", ask.question),
                _ => ask.question.clone(),
            },
            tool: tool.clone(),
            command: command.clone(),
            folder: folder.as_deref().map(tilde),
            branch: branch.map(String::from),
            risky: *risky,
            since,
            agent,
        }),
        AskKind::Choice { options } => AgentAsk::Choice(AgentChoice {
            id,
            question: ask.question.clone(),
            options: options.iter().map(|option| AgentOption { label: option.label.clone(), note: option.note.clone() }).collect(),
            since,
            agent,
        }),
    })
}

/// Which subagent asks, by what it was started for if that is known.
fn asked_by(sub: &Subagent) -> AskedBy {
    let name = sub.name.clone().or_else(|| sub.agent_type.clone()).unwrap_or_else(|| "a subagent".into());
    AskedBy { name, agent_type: sub.agent_type.clone(), item: sub.item.clone() }
}

/// What a line typed for the agent means, from a phone that only knows its
/// question: what is picked in the terminal by its number or its word is
/// picked. Everything else is an answer in the person's own words.
pub fn typed(ask: &Ask, text: &str) -> Decision {
    let word = text.trim().to_lowercase();
    match &ask.kind {
        AskKind::Permission { .. } if matches!(&*word, "1" | "y" | "yes") => Decision::Approve,
        AskKind::Permission { .. } if matches!(&*word, "n" | "no") => Decision::Deny { message: None },
        AskKind::Permission { .. } => Decision::Reply { text: text.into() },
        AskKind::Choice { options } => {
            let by_number = word.parse::<usize>().ok().and_then(|n| options.get(n.checked_sub(1)?));
            let option = options.iter().find(|option| option.label.to_lowercase() == word).or(by_number);
            option.map_or_else(|| Decision::Reply { text: text.into() }, |option| Decision::Choose { label: option.label.clone() })
        }
    }
}

/// `subs` knows more of the subagents.
pub fn item(item: &Item, subs: &Subs) -> AgentItem {
    match item {
        Item::Prompt { id, text, pictures, queued } => {
            let (text, files) = prompt::read(text);
            AgentItem::Prompt { id: id.clone(), text, pictures: self::pictures(pictures), files, queued: *queued }
        }
        Item::Message { id, markdown } => AgentItem::Message { id: id.clone(), markdown: markdown.clone() },
        Item::Step(step) => AgentItem::Step(self::step(step, subs)),
        Item::Thought { id, text, seconds } => AgentItem::Thought { id: id.clone(), text: text.clone(), seconds: *seconds },
        Item::Notice(notice) => AgentItem::Notice(self::notice(notice)),
    }
}

fn notice(notice: &Notice) -> AgentNotice {
    let kind = match notice.kind {
        NoticeKind::Interrupted => AgentNoticeKind::Interrupted,
        NoticeKind::Compacted => AgentNoticeKind::Compacted,
        NoticeKind::Summary => AgentNoticeKind::Summary,
        NoticeKind::Recap => AgentNoticeKind::Recap,
        NoticeKind::Info => AgentNoticeKind::Info,
        NoticeKind::Task => AgentNoticeKind::Task,
        NoticeKind::Agent => AgentNoticeKind::Agent,
        NoticeKind::Worked => AgentNoticeKind::Worked,
        NoticeKind::Scheduled => AgentNoticeKind::Scheduled,
        NoticeKind::Error => AgentNoticeKind::Error,
    };
    AgentNotice { id: notice.id.clone(), kind, title: notice.title.clone(), text: notice.text.clone() }
}

fn step(step: &Step, subs: &Subs) -> AgentStep {
    let agent = subs.told_of(step);
    // It went with the agent, which says nothing of that.
    let gone = !step.failed && agent.as_ref().map_or(step.pending && subs.is_over(), |agent| agent.state == SubState::Failed);
    AgentStep {
        id: step.id.clone(),
        kind: match step.kind {
            transcript::StepKind::Read => StepKind::Read,
            transcript::StepKind::Edit => StepKind::Edit,
            transcript::StepKind::Run => StepKind::Run,
            transcript::StepKind::Search => StepKind::Search,
            // A phone from before there were subagents knows no other kind.
            transcript::StepKind::Agent | transcript::StepKind::Other => StepKind::Other,
        },
        title: step.title.clone(),
        note: step.note.clone(),
        added: step.added,
        removed: step.removed,
        result: if gone { Some("stopped".into()) } else { step.result.clone() },
        failed: step.failed || gone,
        pending: step.pending && !gone,
        excerpt: step.excerpt.clone(),
        detail: None,
        pictures: pictures(&step.pictures),
        agent,
    }
}

/// How large they are is known only once one is read.
fn pictures(pictures: &[transcript::Picture]) -> Vec<AgentPicture> {
    let source = |source| match source {
        transcript::PictureSource::Prompt => PictureSource::Prompt,
        transcript::PictureSource::Read => PictureSource::Read,
        transcript::PictureSource::Tool => PictureSource::Tool,
        transcript::PictureSource::Screenshot => PictureSource::Screenshot,
    };
    pictures.iter().map(|picture| AgentPicture { id: picture.id.clone(), title: picture.title.clone(), source: source(picture.source), width: None, height: None }).collect()
}

pub fn detail(detail: transcript::StepDetail) -> StepDetail {
    match detail {
        transcript::StepDetail::Output(text) => StepDetail::Output { text },
        transcript::StepDetail::Diff(lines) => StepDetail::Diff { lines: diff(&lines) },
    }
}

/// The lines of a diff, with their numbers where its `@@` lines say them. What
/// stands between two parts is a gap; what comes before the first is none.
fn diff(lines: &[String]) -> Vec<EditLine> {
    let mut told: Vec<EditLine> = Vec::new();
    let mut at: Option<(u32, u32)> = None;
    for line in lines {
        if line.starts_with("@@") {
            at = numbers(line);
            if !told.is_empty() {
                told.push(EditLine { kind: EditKind::Gap, text: String::new(), number: None });
            }
            continue;
        }
        // The name of the next file: where its lines are is not said yet.
        if line.starts_with("# ") {
            at = None;
        }
        let (kind, text) = match line.split_at_checked(1) {
            Some(("+", text)) => (EditKind::Added, text),
            Some(("-", text)) => (EditKind::Removed, text),
            Some((" ", text)) => (EditKind::Same, text),
            _ => (EditKind::Same, &**line),
        };
        let number = at.as_mut().map(|(old, new)| match kind {
            EditKind::Removed => next(old),
            EditKind::Added => next(new),
            _ => {
                next(old);
                next(new)
            }
        });
        told.push(EditLine { kind, text: text.into(), number });
    }
    told
}

fn next(line: &mut u32) -> u32 {
    let is = *line;
    *line = line.saturating_add(1);
    is
}

/// The first old and new line of `@@ -12,3 +14,5 @@`.
fn numbers(line: &str) -> Option<(u32, u32)> {
    let first = |sign: char| line.split(' ').find_map(|word| word.strip_prefix(sign))?.split(',').next()?.parse().ok();
    Some((first('-')?, first('+')?))
}

#[cfg(test)]
mod tests {
    use nyx_agents::{Agent, hook};

    use super::*;
    use crate::agents::tests::fixture;

    fn asked(name: &str) -> AgentState {
        let mut state = AgentState::new(Agent::Claude, 1_000);
        state.apply(&hook::parse(Agent::Claude, &fixture(name)).unwrap(), 5_000);
        state
    }

    #[test]
    fn a_permission_is_told_with_all_it_says() {
        let ask = ask(&asked("permission_request_bash"), Some("main"), |folder| format!("~{}", folder.display()));
        let Some(AgentAsk::Permission(ask)) = ask else { panic!("{ask:?}") };
        assert_eq!((&*ask.question, &*ask.tool, ask.command.as_deref()), ("Run this command?", "Bash", Some("touch hello.txt")));
        assert_eq!((ask.folder.as_deref(), ask.branch.as_deref(), ask.risky, ask.since), (Some("~/Users/sam/work/shop"), Some("main"), false, Some(5)));
    }

    #[test]
    fn a_question_is_told_with_its_options() {
        let Some(AgentAsk::Choice(choice)) = ask(&asked("permission_request_question"), None, |_| String::new()) else { panic!("no choice") };
        assert_eq!(choice.question, "Which color do you want?");
        assert_eq!(choice.options.iter().map(|option| &*option.label).collect::<Vec<_>>(), ["Red", "Green", "Blue"]);
        assert_eq!(choice.options[0].note.as_deref(), Some("Choose red"));
    }

    #[test]
    fn a_plan_is_told_with_the_plan() {
        let mut state = AgentState::new(Agent::Claude, 0);
        let input = r##"{"session_id":"s","hook_event_name":"PermissionRequest","tool_name":"ExitPlanMode","tool_input":{"plan":"# Do it"}}"##;
        state.apply(&hook::parse(Agent::Claude, input).unwrap(), 0);
        let Some(AgentAsk::Permission(ask)) = ask(&state, None, |_| String::new()) else { panic!("no permission") };
        assert_eq!(ask.question, "Go ahead with this plan?\n\n# Do it");
    }

    #[test]
    fn a_word_that_picks_in_the_terminal_picks() {
        let (permission, question) = (asked("permission_request_bash").ask.unwrap(), asked("permission_request_question").ask.unwrap());
        assert_eq!((typed(&permission, "1"), typed(&permission, " Yes ")), (Decision::Approve, Decision::Approve));
        assert_eq!(typed(&permission, "no"), Decision::Deny { message: None });
        assert_eq!(typed(&permission, "yes, but in src"), Decision::Reply { text: "yes, but in src".into() });
        let chose = |label: &str| Decision::Choose { label: label.into() };
        assert_eq!((typed(&question, "green"), typed(&question, "3")), (chose("Green"), chose("Blue")));
        for other in ["0", "4", "purple"] {
            assert_eq!(typed(&question, other), Decision::Reply { text: other.into() });
        }
    }

    #[test]
    fn the_lines_of_a_diff_get_their_numbers() {
        let lines: Vec<String> = ["@@ -3,2 +3,3 @@", " a", "-b", "+c", "+d", "@@ -20 +21 @@", "-e"].map(String::from).into();
        let told: Vec<_> = diff(&lines).into_iter().map(|line| (line.kind, line.text, line.number)).collect();
        let line = |kind, text: &str, number| (kind, text.to_string(), number);
        assert_eq!(told, [
            line(EditKind::Same, "a", Some(3)),
            line(EditKind::Removed, "b", Some(4)),
            line(EditKind::Added, "c", Some(4)),
            line(EditKind::Added, "d", Some(5)),
            line(EditKind::Gap, "", None),
            line(EditKind::Removed, "e", Some(20)),
        ]);
        assert_eq!(diff(&["+x".into()])[0].number, None, "nothing says where it is");
        let files: Vec<String> = ["@@ -1 +1 @@", "+a", "# /w/b.rs", "+b"].map(String::from).into();
        assert_eq!(diff(&files).iter().map(|line| line.number).collect::<Vec<_>>(), [Some(1), None, None]);
    }
}
