use serde_json::json;

use super::*;
use crate::hook::Agent;
use crate::transcript::{Conversation, Item, Line, Step, StepDetail, StepKind, Tail, Update};

const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/transcripts/subagents");

fn lines(path: &Path) -> Vec<Line> {
    Tail::from_start(path).poll(usize::MAX).unwrap().lines
}

fn session() -> PathBuf {
    Path::new(FOLDER).join("session.jsonl")
}

fn read(path: &Path, mut all: Conversation) -> Conversation {
    lines(path).iter().for_each(|line| drop(all.feed(line)));
    all
}

fn step<'a>(all: &'a Conversation, id: &str) -> &'a Step {
    let step = all.items().iter().find_map(|item| if let Item::Step(step) = item { Some(step).filter(|step| step.id == id) } else { None });
    step.unwrap_or_else(|| panic!("no step {id}"))
}

fn agent<'a>(all: &'a Conversation, id: &str) -> &'a SubAgent {
    step(all, id).agent.as_ref().expect("a subagent")
}

/// Its state, how many steps, and since when and until when it runs, in seconds
/// since the session began.
fn told(agent: &SubAgent) -> (SubState, Option<u32>, Option<u64>, Option<u64>) {
    let began = millis("2026-12-20T10:00:00.000Z").unwrap();
    let at = |time: Option<Millis>| time.map(|time| (time - began) / 1000);
    (agent.state, agent.steps, at(agent.started), at(agent.ended))
}

fn report(all: &Conversation, id: &str) -> Option<String> {
    all.detail(&session(), id).unwrap().map(|detail| if let StepDetail::Output(text) = detail { text } else { panic!("a diff") })
}

#[test]
fn each_subagent_is_the_step_that_started_it() {
    use SubState::{Done, Failed, Running};
    let all = read(&session(), Conversation::new(Agent::Claude));
    let ids: Vec<&str> = all.items().iter().filter(|item| matches!(item, Item::Step(step) if step.kind == StepKind::Agent)).map(Item::id).collect();
    assert_eq!(ids, ["toolu_01BACK", "toolu_01MORE", "toolu_01FORE", "toolu_01NONE", "toolu_01STOP", "toolu_01RUNS"]);

    let back = agent(&all, "toolu_01BACK");
    assert_eq!((back.id.as_deref(), &*back.name, back.agent_type.as_deref(), back.model.as_deref()), (Some("aback000000000001"), "Read the cart", Some("Explore"), Some("Sonnet 5.6")));
    assert_eq!(told(back), (Done, Some(7), Some(60), Some(180)));
    assert_eq!(report(&all, "toolu_01BACK").unwrap(), "The cart asks for each price alone.\n\nSee `cart.ts`, and its words <result>so</result>.");

    // One that the agent waited for says who it was only in the end.
    let fore = agent(&all, "toolu_01FORE");
    assert_eq!((fore.id.as_deref(), fore.model.as_deref(), told(fore)), (Some("afore000000000001"), Some("Haiku 5.5"), (Done, Some(3), Some(62), Some(100))));
    assert_eq!(report(&all, "toolu_01FORE").unwrap(), "There are 42 tests.", "without what is for the agent only");

    let none = step(&all, "toolu_01NONE");
    assert_eq!((none.failed, told(agent(&all, "toolu_01NONE"))), (true, (Failed, None, Some(101), Some(101))));
    let stopped = step(&all, "toolu_01STOP");
    assert_eq!((stopped.failed, stopped.result.as_deref(), stopped.detail_ref, told(agent(&all, "toolu_01STOP"))), (true, Some("stopped"), None, (Failed, None, Some(360), Some(390))));
    let runs = step(&all, "toolu_01RUNS");
    assert_eq!((runs.pending, runs.failed, runs.excerpt.as_deref(), told(agent(&all, "toolu_01RUNS"))), (false, false, None, (Running, None, Some(420), None)));
    assert_eq!(report(&all, "toolu_01RUNS"), None);
}

/// It keeps its step and its id. That it had ended is written down once more after it
/// went on, and says nothing of now.
#[test]
fn one_that_is_told_more_goes_on_as_the_same() {
    let (mut all, mut seen) = (Conversation::new(Agent::Claude), Vec::new());
    for line in lines(&session()) {
        for update in all.feed(&line) {
            if let Update::Changed(at) = update
                && all.items()[at].id() == "toolu_01MORE"
            {
                let agent = agent(&all, "toolu_01MORE");
                seen.push((agent.state, agent.steps, all.place("toolu_01MORE").is_some()));
            }
        }
    }
    assert_eq!(seen, [(SubState::Running, None, false), (SubState::Done, Some(5), true), (SubState::Running, None, false)]);
    let news = |at, what| SubNews { agent: "amore000000000001".into(), at, what };
    let ends = || SubWhat::Ended { failed: false, result: None, steps: Some(2), report: true };
    let mut agent = agent(&all, "toolu_01MORE").clone();
    let since = agent.said;
    assert!(!agent.hear(&news(since - 1, ends())), "from before it went on");
    assert!(agent.hear(&news(since + 9_000, ends())));
    // Whether that is all of its steps or the last ones is not said.
    assert_eq!((agent.state, agent.steps, agent.ended), (SubState::Done, None, Some(since + 9_000)));
    assert!(!agent.hear(&news(since + 9_001, ends())), "the same once more");
    assert_eq!((agent.id.as_deref(), agent.started), (Some("amore000000000001"), millis("2026-12-20T10:01:01Z")));
}

/// What is read from the end first and what lies before it come to the same.
#[test]
fn it_does_not_matter_where_the_pages_meet() {
    let lines = lines(&session());
    let whole = read(&session(), Conversation::new(Agent::Claude));
    for at in 0..lines.len() {
        let mut all = Conversation::new(Agent::Claude);
        lines[at..].iter().for_each(|line| drop(all.feed(line)));
        all.prepend(&lines[..at]);
        assert_eq!(all.items(), whole.items(), "cut before line {at}");
        assert_eq!(all.place("toolu_01BACK"), whole.place("toolu_01BACK"));
    }
}

#[test]
fn a_subagent_has_a_conversation_of_its_own() {
    let folder = subagents_folder(&session());
    let path = subagent_transcript(&folder, "amore000000000001").unwrap();
    let all = read(&path, Conversation::of_subagent(Agent::Claude));
    let said: Vec<String> = all.items().iter().map(|item| match item {
        Item::Prompt { text, .. } => format!("prompt {text}"),
        Item::Message { markdown, .. } => format!("message {markdown}"),
        Item::Step(step) => format!("step {}", step.title),
        note => crate::transcript::notice_tests::noted(note),
    }).collect();
    assert_eq!(said, ["prompt Look at it.", "step Ran pnpm count", "message 41 queries.", "prompt And with the index?", "step Ran pnpm count --index", "step Agent: Check the count"]);
    assert_eq!((all.info().model.as_deref(), all.info().effort.as_deref()), (Some("Sonnet 5.6"), Some("medium")));
    // And one that it started itself.
    assert_eq!(agent(&all, "toolu_02N").id.as_deref(), Some("anest000000000001"));
    assert_eq!(all.detail(&path, "toolu_02B").unwrap(), Some(StepDetail::Output("3 queries".into())));
    // In the conversation of the agent such lines are none.
    assert!(read(&path, Conversation::new(Agent::Claude)).items().is_empty());
    let mut again = all.clone();
    again.clear();
    assert!(!again.feed(&lines(&path)[0]).is_empty(), "it stays one of a subagent");
    assert_eq!(lines(&path).iter().map(|line| steps_in(&line.text)).sum::<u32>(), 3);
}

#[test]
fn the_file_beside_it_says_which_call_it_is_of() {
    let folder = subagents_folder(&session());
    assert_eq!(folder, Path::new(FOLDER).join("session/subagents"));
    let read = |id: &str| SubMeta::parse(&std::fs::read_to_string(subagent_meta(&folder, id).unwrap()).unwrap()).unwrap();
    let back = read("aback000000000001");
    assert_eq!((back.item.as_deref(), back.name.as_deref(), back.agent_type.as_deref(), back.model.as_deref(), back.finished), (Some("toolu_01BACK"), Some("Read the cart"), Some("Explore"), Some("Sonnet 5.6"), true));
    assert!(!read("amore000000000001").finished);
    assert_eq!(of_meta_name("agent-aback000000000001.meta.json"), Some("aback000000000001"));
    for odd in ["agent-a.jsonl", "agent-.meta.json", "agent-a/b.meta.json", "x.meta.json"] {
        assert_eq!(of_meta_name(odd), None, "{odd}");
    }
    // Nothing leads out of the folder.
    for odd in ["../x", "", "a/b", ".."] {
        assert_eq!((subagent_transcript(&folder, odd), subagent_meta(&folder, odd)), (None, None), "{odd}");
    }
    assert_eq!(SubMeta::parse("[]"), None);
    assert_eq!(SubMeta::parse(r#"{"later":1}"#), Some(SubMeta::default()));
}

#[test]
fn what_is_not_understood_changes_nothing() {
    let line = |content: &str| json!({ "type": "queue-operation", "operation": "enqueue", "timestamp": "2026-12-20T10:00:00.000Z", "content": content });
    let heard = |line: &Value| notice(line.as_object().unwrap());
    assert!(heard(&line("<task-notification><task-id>a1</task-id><status>completed</status></task-notification>")).is_some());
    for odd in [
        "<task-notification>",
        "<task-notification><task-id>a1</task-id></task-notification>",
        "<task-notification><task-id>a1</task-id><status>resting</status></task-notification>",
        "<task-notification><task-id>../a</task-id><status>completed</status></task-notification>",
        // Only told of in a report.
        "<task-notification><result><task-id>a1</task-id><status>completed</status></result></task-notification>",
        "He wrote <task-notification><task-id>a1</task-id><status>completed</status></task-notification>",
    ] {
        assert_eq!(heard(&line(odd)), None, "{odd}");
    }
    let mut undated = line("<task-notification><task-id>a1</task-id><status>completed</status></task-notification>");
    undated["timestamp"] = json!("yesterday");
    assert_eq!(heard(&undated), None);
}

#[test]
fn a_time_is_read() {
    for (time, at) in [
        ("1970-01-01T00:00:00Z", Some(0)),
        ("2000-02-29T12:00:00.5Z", Some(951_825_600_500)),
        ("2026-12-27T19:11:03.520Z", Some(1_798_398_663_520)),
        ("2027-03-01T00:00:00.000Z", Some(1_803_859_200_000)),
        ("2026-12-27T19:11:03", None),
        ("2026-13-27T19:11:03Z", None),
        ("0000-00-00T00:00:00Z", None),
        ("", None),
    ] {
        assert_eq!(millis(time), at, "{time}");
    }
}

/// Claude Code writes these as its own lines, in words of its own around them.
#[test]
fn what_is_said_to_one_that_works_is_a_prompt_of_it() {
    let line = |kind: &str, text: &str| serde_json::json!({ "type": "user", "isSidechain": true, "isMeta": true, "uuid": "m", "origin": { "kind": kind }, "message": { "role": "user", "content": text } }).to_string();
    let said = |mut all: Conversation, text: String| {
        all.feed(&Line { offset: 0, text });
        all.items().iter().map(|item| if let Item::Prompt { text, .. } = item { text.clone() } else { format!("{item:?}") }).collect::<Vec<_>>()
    };
    let side = || Conversation::of_subagent(Agent::Claude);
    let more = "The coordinator sent a message while you were working:\nCount them too.\n\nAll of them.\n\nAddress this before completing your current task.";
    assert_eq!(said(side(), line("coordinator", more)), ["Count them too.\n\nAll of them."]);
    let more = "The user sent a new message while you were working:\nOnly the new ones\n\nThis is how Claude Code surfaces messages.";
    assert_eq!(said(side(), line("human", more)), ["Only the new ones"]);
    let none: [String; 0] = [];
    assert_eq!(said(side(), line("task-notification", more)), none);
    assert_eq!(said(side(), line("coordinator", "Something else")), none);
    assert_eq!(said(Conversation::new(Agent::Claude), line("coordinator", more)), none);
}
