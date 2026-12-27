use std::io::Write;
use std::sync::mpsc;

use nyx_remote::{AgentItem, AgentPermission};

use super::*;

/// Phones that have every conversation open, and what they were told.
#[derive(Clone)]
struct Phones(mpsc::Sender<(u64, AgentChange)>);

impl Viewers for Phones {
    fn is_open(&self, _: u64) -> bool {
        true
    }

    fn changed(&self, pane: u64, change: AgentChange) {
        let _ = self.0.send((pane, change));
    }
}

struct Desk {
    talks: Arc<Talks>,
    told: mpsc::Receiver<(u64, AgentChange)>,
    path: PathBuf,
}

impl Desk {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nyx-talks-{}-{name}.jsonl", std::process::id()));
        std::fs::write(&path, said("one")).unwrap();
        let (tell, told) = mpsc::channel();
        let talks = Arc::new(Talks::default());
        let (runs, phones) = (talks.clone(), Phones(tell));
        std::thread::spawn(move || runs.run(|| Some(phones.clone())));
        Self { talks, told, path }
    }

    fn posted(&self) -> Posted {
        Posted { agent: Agent::Claude, transcript: Some(self.path.clone()), status: AgentStatus::Ready, ask: None, info: AgentInfo::default(), kept: false }
    }

    fn add(&self, text: &str) {
        std::fs::OpenOptions::new().append(true).open(&self.path).unwrap().write_all(text.as_bytes()).unwrap();
    }

    fn next(&self) -> AgentChange {
        let (pane, change) = self.told.recv_timeout(Duration::from_secs(5)).expect("a change");
        assert_eq!(pane, 7);
        change
    }

    fn nothing_comes(&self) {
        assert_eq!(self.told.recv_timeout(EVERY * 2).ok(), None);
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.talks.end();
        let _ = std::fs::remove_file(&self.path);
    }
}

fn said(text: &str) -> String {
    format!(r#"{{"type":"assistant","uuid":"{text}","message":{{"role":"assistant","content":[{{"type":"text","text":"{text}"}}]}}}}"#) + "\n"
}

fn ask() -> AgentAsk {
    AgentAsk::Permission(AgentPermission { id: "a".into(), question: "Run this command?".into(), ..AgentPermission::default() })
}

fn texts(items: &[AgentItem]) -> Vec<&str> {
    items.iter().map(|item| if let AgentItem::Message { markdown, .. } = item { &**markdown } else { "" }).collect()
}

#[test]
fn a_conversation_that_is_open_is_told_as_it_goes_on() {
    let desk = Desk::new("goes-on");
    assert_eq!(desk.talks.view(7).unwrap_err(), AgentGone::Closed);
    desk.talks.post(7, Some(desk.posted()));
    let view = desk.talks.view(7).unwrap();
    assert_eq!((view.status, texts(&view.items), view.ask), (AgentStatus::Ready, vec!["one"], None));
    desk.nothing_comes();
    desk.add(&said("two"));
    assert_eq!(texts(&desk.next().upserts), ["two"]);
    desk.talks.post(7, Some(Posted { status: AgentStatus::Waiting, ask: Some(ask()), ..desk.posted() }));
    assert_eq!(desk.next(), AgentChange { status: Some(AgentStatus::Waiting), ask: Some(Some(ask())), ..AgentChange::default() });
    desk.talks.post(7, Some(desk.posted()));
    assert_eq!(desk.next(), AgentChange { status: Some(AgentStatus::Ready), ask: Some(None), ..AgentChange::default() });
    // The agent is gone, and what was said stays.
    desk.talks.post(7, None);
    assert_eq!(desk.next(), AgentChange { status: Some(AgentStatus::Stopped { reason: None }), ..AgentChange::default() });
}

/// An agent writes its last words down after its last hook, and NyX itself looks
/// often while it waits for them.
#[test]
fn whoever_asks_all_the_time_does_not_keep_it_from_being_read() {
    let desk = Desk::new("asked");
    desk.talks.post(7, Some(desk.posted()));
    desk.talks.view(7).unwrap();
    desk.nothing_comes();
    desk.add(&said("two"));
    let end = Instant::now() + EVERY * 5;
    while desk.talks.view(7).unwrap().items.len() < 2 {
        assert!(Instant::now() < end, "it is never read again");
        std::thread::sleep(EVERY / 4);
    }
}

#[test]
fn one_that_is_kept_on_the_mac_goes_from_the_phone() {
    let desk = Desk::new("kept");
    let recorded = include_str!("../../../crates/nyx-agents/tests/fixtures/transcripts/pictures.jsonl");
    desk.add(&format!("{}\n", recorded.lines().next().unwrap()));
    desk.talks.post(7, Some(desk.posted()));
    let view = desk.talks.view(7).unwrap();
    let AgentItem::Prompt { id, pictures, .. } = &view.items[1] else { panic!("{view:?}") };
    let sent = desk.talks.picture(7, id, &pictures[0].id, 100).unwrap();
    assert_eq!((sent.width, sent.height), (1, 1));
    desk.talks.post(7, Some(Posted { ask: Some(ask()), kept: true, ..desk.posted() }));
    assert_eq!(desk.next(), AgentChange { status: Some(AgentStatus::Unavailable), reset: true, ..AgentChange::default() });
    assert!(desk.talks.older(7, "one", 5).is_err() && desk.talks.detail(7, "one").is_err() && desk.talks.picture(7, id, &pictures[0].id, 100).is_err());
    assert_eq!(desk.talks.view(7).unwrap(), AgentView { status: AgentStatus::Unavailable, ..AgentView::default() });
    desk.add(&said("secret"));
    desk.nothing_comes();
    desk.talks.post(7, Some(desk.posted()));
    let change = desk.next();
    assert_eq!((change.reset, texts(&change.upserts), change.status), (true, vec!["one", "", "secret"], Some(AgentStatus::Ready)));
}

#[test]
fn another_session_is_another_conversation() {
    let (desk, other) = (Desk::new("session"), Desk::new("other-session"));
    desk.talks.post(7, Some(desk.posted()));
    desk.talks.view(7).unwrap();
    other.add(&said("else"));
    desk.talks.post(7, Some(other.posted()));
    let change = desk.next();
    assert_eq!((change.reset, texts(&change.upserts)), (true, vec!["one", "else"]));
}

#[test]
fn an_agent_whose_transcript_is_not_known_has_no_conversation() {
    let desk = Desk::new("none");
    desk.talks.post(7, Some(Posted { transcript: None, ask: Some(ask()), ..desk.posted() }));
    let view = desk.talks.view(7).unwrap();
    assert_eq!((view.status, view.ask), (AgentStatus::Unavailable, Some(ask())), "and what it asks can be answered");
}

#[test]
fn what_an_agent_runs_with_is_told_once_a_second_at_most() {
    let desk = Desk::new("info");
    let used = |used| Posted { info: AgentInfo { context_pct: Some(used), ..AgentInfo::default() }, ..desk.posted() };
    desk.add("{\"type\":\"assistant\",\"uuid\":\"x\",\"effort\":\"high\",\"message\":{\"model\":\"claude-opus-5-6\",\"content\":[]}}\n");
    desk.talks.post(7, Some(used(10)));
    // What only the transcript says goes with it.
    let info = |used| AgentInfo { model: Some("Opus 5.6".into()), effort: Some("high".into()), context_pct: Some(used), ..AgentInfo::default() };
    assert_eq!(desk.talks.view(7).unwrap().info, Some(info(10)));
    desk.talks.post(7, Some(used(11)));
    assert_eq!(desk.next(), AgentChange { info: Some(Some(info(11))), ..AgentChange::default() });
    let told = Instant::now();
    for now in 12..20 {
        desk.talks.post(7, Some(used(now)));
        std::thread::sleep(Duration::from_millis(20));
    }
    // The newest, once it may be told.
    assert_eq!(desk.next(), AgentChange { info: Some(Some(info(19))), ..AgentChange::default() });
    assert!(told.elapsed() >= INFO_EVERY - Duration::from_millis(50), "{:?}", told.elapsed());
    // What is kept on the Mac goes at once.
    desk.talks.post(7, Some(Posted { kept: true, ..used(19) }));
    let change = desk.next();
    assert_eq!((change.info, change.reset), (Some(None), true));
}
