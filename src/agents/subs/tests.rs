use nyx_agents::Agent;
use nyx_agents::transcript::Conversation;
use nyx_remote::AgentItem;

use super::*;
use crate::agents::convo::Convo;

/// A copy of the session in the fixtures of the crate, to write in.
pub struct Session(PathBuf);

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/crates/nyx-agents/tests/fixtures/transcripts/subagents");
/// When the session of the fixtures began, 2026-12-20T10:00:00Z.
pub const BEGAN: u64 = 1_797_760_800_000;

impl Session {
    pub fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("nyx-subs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("session/subagents")).unwrap();
        std::fs::copy(format!("{FIXTURE}/session.jsonl"), folder.join("session.jsonl")).unwrap();
        for file in std::fs::read_dir(format!("{FIXTURE}/session/subagents")).unwrap().flatten() {
            std::fs::copy(file.path(), folder.join("session/subagents").join(file.file_name())).unwrap();
        }
        Self(folder)
    }

    pub fn path(&self) -> PathBuf {
        self.0.join("session.jsonl")
    }

    pub fn file(&self, id: &str) -> PathBuf {
        self.0.join(format!("session/subagents/agent-{id}.jsonl"))
    }

    fn open(&self, heard: &Heard) -> Convo {
        Convo::open(Agent::Claude, &self.path(), heard)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn add(path: &Path, text: &str) {
    use std::io::Write;
    std::fs::OpenOptions::new().append(true).create(true).open(path).unwrap().write_all(text.as_bytes()).unwrap();
}

/// A line in which a subagent uses a tool.
pub fn uses(n: u64) -> String {
    format!(r#"{{"type":"assistant","isSidechain":true,"uuid":"u{n}","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"x{n}","name":"Bash","input":{{"command":"ls {n}"}}}}]}}}}"#) + "\n"
}

/// The subagent with the id `id` of the step `item`, `since` so many seconds after the
/// session began.
pub fn heard(id: &str, item: Option<&str>, running: bool, since: u64) -> Sub {
    Sub { id: id.into(), agent_type: Some("Explore".into()), name: None, item: item.map(String::from), model: None, running, since: BEGAN + since * 1000 }
}

fn agents(items: &[AgentItem]) -> Vec<(&str, &SubAgent)> {
    items.iter().filter_map(|item| if let AgentItem::Step(step) = item { Some((&*step.id, step.agent.as_ref()?)) } else { None }).collect()
}

/// Its state and its steps.
fn states(items: &[AgentItem]) -> Vec<(&str, Told, Option<u32>)> {
    agents(items).into_iter().map(|(item, agent)| (item, agent.state, agent.steps)).collect()
}

/// What is known once somebody looked for a while.
fn later(convo: &mut Convo) -> Vec<AgentItem> {
    convo.look(&[]).unwrap();
    convo.view()
}

#[test]
fn each_subagent_is_told_with_its_step() {
    use Told::{Done, Failed, Running};
    let session = Session::new("each");
    let mut convo = session.open(&Heard::default());
    let first = convo.view();
    assert_eq!(states(&first), [("toolu_01BACK", Done, Some(7)), ("toolu_01MORE", Running, None), ("toolu_01FORE", Done, Some(3)), ("toolu_01NONE", Failed, None), ("toolu_01STOP", Failed, None), ("toolu_01RUNS", Running, None)]);
    assert_eq!(convo.running(), 2);
    let back = agents(&first)[0].1;
    assert_eq!((back.id.as_deref(), &*back.name, back.agent_type.as_deref(), back.model.as_deref()), (Some("aback000000000001"), "Read the cart", Some("Explore"), Some("Sonnet 5.6")));
    assert_eq!((back.started, back.ended, back.report), (Some(BEGAN / 1000 + 60), Some(BEGAN / 1000 + 180), true));
    let AgentItem::Step(step) = &first[4] else { panic!("{first:?}") };
    assert_eq!((step.kind, &*step.title), (nyx_remote::StepKind::Other, "Agent: Count the tests"));
    assert!(first.iter().all(|item| !matches!(item, AgentItem::Step(step) if step.pending && step.failed)), "what is gone does not run");
    // What one did so far is counted in its own transcript, of the one that works as of
    // the one that went on after it was done.
    let news = convo.look(&[]).unwrap();
    assert_eq!(states(&news.items), [("toolu_01MORE", Running, Some(3))]);
    assert_eq!(convo.look(&[]).unwrap().items, [], "told once");
}

#[test]
fn the_hooks_are_the_first_to_know() {
    use Told::{Done, Running};
    let session = Session::new("hooks");
    let mut convo = session.open(&Heard::default());
    later(&mut convo);
    let now = |convo: &mut Convo, subs: Vec<Sub>| {
        convo.hear(&Heard { subs, ..Heard::default() });
        convo.look(&[]).unwrap().items
    };
    let news = now(&mut convo, vec![heard("aruns000000000001", None, false, 500), heard("aback000000000001", None, true, 501)]);
    assert_eq!(states(&news), [("toolu_01BACK", Running, None), ("toolu_01RUNS", Done, None)]);
    assert_eq!((agents(&news)[1].1.ended, convo.running()), (Some(BEGAN / 1000 + 500), 2));
    // What they said before the transcript did counts no more.
    let news = now(&mut convo, vec![heard("aback000000000001", None, true, 100), heard("aruns000000000001", None, false, 100)]);
    assert_eq!(states(&news).iter().map(|(item, state, _)| (*item, *state)).collect::<Vec<_>>(), [("toolu_01BACK", Done), ("toolu_01RUNS", Running)]);
    // One that another of them started has no step here, and works all the same.
    now(&mut convo, vec![heard("anest000000000001", Some("toolu_02N"), true, 400)]);
    assert_eq!(convo.running(), 3);
}

#[test]
fn those_that_worked_go_with_the_agent() {
    use Told::{Done, Failed};
    let session = Session::new("gone");
    for gone in [Heard { over: true, ..Heard::default() }, Heard { began: Some(BEGAN + 9_000_000), ..Heard::default() }] {
        let mut convo = session.open(&Heard::default());
        later(&mut convo);
        convo.hear(&gone);
        let items = convo.look(&[]).unwrap().items;
        assert_eq!(states(&items).iter().map(|(item, state, _)| (*item, *state)).collect::<Vec<_>>(), [("toolu_01MORE", Failed), ("toolu_01RUNS", Failed)]);
        let AgentItem::Step(step) = &items[0] else { panic!("{items:?}") };
        assert_eq!((step.failed, step.result.as_deref(), convo.running()), (true, Some("stopped"), 0));
        assert_eq!(states(&convo.view())[0].1, Done);
    }
}

/// One that the agent waits for says who it is only when it is done.
#[test]
fn one_that_did_not_say_who_it_is_is_found_by_its_step() {
    let session = Session::new("found");
    let call = r#"{"type":"assistant","uuid":"w","timestamp":"2026-12-20T10:08:00.000Z","message":{"content":[{"type":"tool_use","id":"toolu_01WAIT","name":"Agent","input":{"description":"Wait for it","prompt":"x"}}]}}"#;
    add(&session.path(), &format!("{call}\n"));
    std::fs::write(session.file("await").with_extension("meta.json"), r#"{"agentType":"Plan","description":"Wait for it","toolUseId":"toolu_01WAIT","model":"claude-haiku-5-5"}"#).unwrap();
    add(&session.file("await"), &uses(1));
    let mut convo = session.open(&Heard::default());
    assert_eq!(agents(&convo.view()).last().unwrap().1.id, None);
    let items = later(&mut convo);
    let agent = agents(&items).last().unwrap().1.clone();
    assert_eq!((agent.id.as_deref(), agent.agent_type.as_deref(), agent.model.as_deref(), agent.steps), (Some("await"), Some("Plan"), Some("Haiku 5.5"), Some(1)));
    assert!(convo.sub("toolu_01WAIT").is_some() && convo.sub("toolu_nobody").is_none());
}

/// Most of a day's work is done by others: opening it reads none of their files.
#[test]
fn hundreds_of_them_are_not_read() {
    let folder = Session::new("hundreds");
    let mut text = String::new();
    for n in 0..500 {
        let at = |second: u32| format!("2026-12-20T1{}:{:02}:{second:02}.000Z", n / 60 % 8, n % 60);
        let id = format!("a{n:016}");
        text += &format!(r#"{{"type":"assistant","uuid":"c{n}","timestamp":"{}","message":{{"content":[{{"type":"tool_use","id":"t{n}","name":"Agent","input":{{"description":"Part {n}","prompt":"x"}}}}]}}}}"#, at(0));
        text += &format!("\n{}\n", format_args!(r#"{{"type":"user","uuid":"r{n}","timestamp":"{}","message":{{"content":[{{"type":"tool_result","tool_use_id":"t{n}","content":"x"}}]}},"toolUseResult":{{"isAsync":true,"status":"async_launched","agentId":"{id}"}}}}"#, at(1)));
        if n != 499 {
            text += &format!("{}\n", serde_json::json!({ "type": "queue-operation", "operation": "enqueue", "timestamp": at(9), "content": format!("<task-notification><task-id>{id}</task-id><status>completed</status><result>Done</result><usage><tool_uses>4</tool_uses></usage></task-notification>") }));
        }
        std::fs::write(folder.file(&id), uses(n)).unwrap();
        std::fs::write(folder.file(&id).with_extension("meta.json"), format!(r#"{{"toolUseId":"t{n}","description":"Part {n}"}}"#)).unwrap();
    }
    std::fs::write(folder.path(), text).unwrap();
    let mut all = Conversation::new(Agent::Claude);
    Tail::from_start(folder.path()).poll(usize::MAX).unwrap().lines.iter().for_each(|line| drop(all.feed(line)));
    let mut subs = Subs::new(nyx_agents::transcript::subagents_folder(&folder.path()));
    assert_eq!((all.items().len(), subs.running(all.items(), true)), (500, 1));
    subs.show(all.items());
    assert_eq!(subs.files(), 0);
    assert_eq!(subs.look(all.items()), [499]);
    assert_eq!(subs.files(), 1, "only of the one that works");
    subs.transcript(all.items(), "t7").unwrap();
    assert_eq!(subs.files(), 2, "and of the one that was opened");
}

#[test]
fn a_file_that_is_not_there_says_nothing() {
    let session = Session::new("missing");
    let mut convo = session.open(&Heard::default());
    // It was cleared away: only what the agent wrote of it is left.
    std::fs::remove_file(session.file("aback000000000001")).unwrap();
    assert_eq!(convo.sub("toolu_01BACK"), None);
    assert!(convo.detail("toolu_01BACK").is_ok());
    // This one has not written anything yet.
    assert!(!session.file("aruns000000000001").exists() && convo.sub("toolu_01RUNS").is_some());
}

#[test]
fn only_plain_files_in_the_folder_are_read() {
    let session = Session::new("links");
    let secret = session.0.join("secret.jsonl");
    std::fs::rename(session.file("aback000000000001"), &secret).unwrap();
    std::os::unix::fs::symlink(&secret, session.file("aback000000000001")).unwrap();
    let mut convo = session.open(&Heard::default());
    assert_eq!(convo.sub("toolu_01BACK"), None, "it leads out of the folder");
    // A pipe in the place of what says who one is: nobody writes to it.
    let meta = session.file("amore000000000001").with_extension("meta.json");
    std::fs::remove_file(&meta).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(&meta).status().unwrap().success());
    let (done, waits) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(convo.sub("toolu_01MORE").is_some()));
    assert_eq!(waits.recv_timeout(Duration::from_secs(5)), Ok(true));
    // One that is far too long is passed over.
    std::fs::remove_file(&meta).unwrap();
    std::fs::write(&meta, format!("{{\"toolUseId\":\"{}\"}}", "x".repeat(70_000))).unwrap();
    assert_eq!(small(&meta), None);
}

/// Another subagent started it, and no hook says anything of it.
#[test]
fn a_nested_one_is_done_once_its_file_says_so() {
    let session = Session::new("nested");
    let meta = session.file("anest000000000001").with_extension("meta.json");
    let says = |finished: bool| {
        let mut value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&meta).unwrap()).unwrap();
        value["finished"] = finished.into();
        std::fs::write(&meta, value.to_string()).unwrap();
    };
    says(false);
    let mut convo = session.open(&Heard::default());
    assert!(convo.sub("toolu_02N").is_some());
    assert_eq!(convo.sub_state("toolu_02N"), Told::Running);
    says(true);
    assert!(convo.sub("toolu_02N").is_some());
    assert_eq!(convo.sub_state("toolu_02N"), Told::Done);
}
