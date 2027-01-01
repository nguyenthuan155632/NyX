use std::io::Write;
use std::sync::mpsc;

use nyx_remote::{AgentItem, AgentPermission};

use super::*;
use crate::agents::subs::tests::{Session, add, heard, uses};

/// Phones that have every conversation open, and what they were told.
#[derive(Clone)]
struct Phones(mpsc::Sender<(u64, Option<String>, AgentChange)>);

impl Viewers for Phones {
    fn is_open(&self, _: u64, _: Option<&str>) -> bool {
        true
    }

    fn changed(&self, pane: u64, sub: Option<&str>, change: AgentChange) {
        let _ = self.0.send((pane, sub.map(String::from), change));
    }
}

struct Desk {
    talks: Arc<Talks>,
    told: mpsc::Receiver<(u64, Option<String>, AgentChange)>,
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
        Posted { agent: Agent::Claude, transcript: Some(self.path.clone()), new: false, status: AgentStatus::Ready, ask: None, info: AgentInfo::default(), subs: Vec::new(), began: None, kept: false }
    }

    fn add(&self, text: &str) {
        std::fs::OpenOptions::new().append(true).open(&self.path).unwrap().write_all(text.as_bytes()).unwrap();
    }

    fn next(&self) -> AgentChange {
        let (pane, sub, change) = self.told.recv_timeout(Duration::from_secs(5)).expect("a change");
        assert_eq!((pane, sub), (7, None));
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

/// Its transcript says that something waits, and only NyX knows what.
#[test]
fn a_text_from_a_phone_is_told_once_the_transcript_says_that_it_waits() {
    let desk = Desk::new("sent");
    desk.talks.post(7, Some(desk.posted()));
    desk.talks.view(7).unwrap();
    desk.talks.sent(7, "And test it".into(), nyx_time("15:20:00.900"));
    desk.nothing_comes();
    let prompt = r#"{"type":"user","uuid":"p","timestamp":"2026-12-27T15:20:00.100Z","promptSource":"typed","message":{"role":"user","content":"Go"}}"#;
    desk.add(&(r#"{"type":"queue-operation","operation":"enqueue","timestamp":"2026-12-27T15:20:01.000Z"}"#.to_string() + "\n" + prompt + "\n"));
    let told: Vec<_> = desk.next().upserts.into_iter().map(|item| if let AgentItem::Prompt { text, queued, .. } = item { (text, queued) } else { panic!("{item:?}") }).collect();
    assert_eq!(told, [("Go".into(), false), ("And test it".into(), true)]);
}

/// Milliseconds since 1970 of a time on the day of the lines above.
fn nyx_time(clock: &str) -> u64 {
    let parts: Vec<f64> = clock.split(':').map(|part| part.parse().unwrap()).collect();
    1_798_329_600_000 + ((parts[0] * 3600.0 + parts[1] * 60.0 + parts[2]) * 1000.0).round() as u64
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
    let sent = desk.talks.picture(7, None, id, &pictures[0].id, 100).unwrap();
    assert_eq!((sent.width, sent.height), (1, 1));
    desk.talks.post(7, Some(Posted { ask: Some(ask()), kept: true, ..desk.posted() }));
    assert_eq!(desk.next(), AgentChange { status: Some(AgentStatus::Unavailable), reset: true, ..AgentChange::default() });
    assert!(desk.talks.older(7, None, "one", 5).is_err() && desk.talks.detail(7, None, "one").is_err() && desk.talks.picture(7, None, id, &pictures[0].id, 100).is_err());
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

/// Codex writes nothing before the first prompt.
#[test]
fn an_agent_that_was_told_nothing_yet_has_an_empty_conversation() {
    let desk = Desk::new("new");
    desk.talks.post(7, Some(Posted { transcript: None, new: true, ..desk.posted() }));
    assert_eq!(desk.talks.view(7).unwrap(), AgentView { status: AgentStatus::Ready, info: desk.talks.view(7).unwrap().info, ..AgentView::default() });
    desk.nothing_comes();
    desk.talks.post(7, Some(desk.posted()));
    let change = desk.next();
    assert_eq!((change.reset, change.status, texts(&change.upserts)), (true, None, vec!["one"]));
    // Kept, it says as little as any other.
    desk.talks.post(7, Some(Posted { transcript: None, new: true, kept: true, ..desk.posted() }));
    assert_eq!(desk.next().status, Some(AgentStatus::Unavailable));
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

#[test]
fn another_like_it_is_started_with_what_the_transcript_says() {
    let desk = Desk::new("like");
    desk.add("{\"type\":\"assistant\",\"uuid\":\"x\",\"effort\":\"high\",\"message\":{\"model\":\"claude-opus-5-6\",\"content\":[]}}\n");
    assert_eq!(desk.talks.runs_with(7), None, "nothing is known of that pane");
    desk.talks.post(7, Some(desk.posted()));
    let read = desk.talks.runs_with(7).unwrap();
    assert_eq!(nyx_agents::start::like(Agent::Claude, &read), "claude --model claude-opus-5-6 --effort high");
    desk.talks.post(7, Some(Posted { kept: true, ..desk.posted() }));
    assert_eq!(desk.talks.runs_with(7), None);
}

/// The subagents of the session in the fixtures, and who has what open.
fn with_subs(name: &str) -> (Desk, Session) {
    let session = Session::new(name);
    let mut desk = Desk::new(name);
    let _ = std::fs::remove_file(std::mem::replace(&mut desk.path, session.path()));
    desk.talks.post(7, Some(desk.posted()));
    (desk, session)
}

impl Desk {
    /// The next that is told of the subagent of the step `item`.
    fn next_of(&self, item: &str) -> AgentChange {
        loop {
            let (pane, sub, change) = self.told.recv_timeout(Duration::from_secs(5)).expect("a change");
            if (pane, sub.as_deref()) == (7, Some(item)) {
                return change;
            }
        }
    }
}

fn told(items: &[AgentItem]) -> Vec<String> {
    let one = |item: &AgentItem| match item {
        AgentItem::Prompt { text, .. } => text.clone(),
        AgentItem::Message { markdown, .. } => markdown.clone(),
        AgentItem::Step(step) => step.title.clone(),
        AgentItem::Thought { .. } | AgentItem::Notice(_) => panic!("{item:?}"),
    };
    items.iter().map(one).collect()
}

#[test]
fn a_subagent_that_is_open_is_told_as_it_goes_on() {
    let (desk, session) = with_subs("sub");
    assert_eq!(desk.talks.sub(7, "toolu_nobody"), Err(AgentGone::Closed));
    let view = desk.talks.sub(7, "toolu_01MORE").unwrap();
    assert_eq!(told(&view.items), ["Look at it.", "Ran pnpm count", "41 queries.", "And with the index?", "Ran pnpm count --index", "Agent: Check the count"]);
    assert_eq!((view.status, view.agents_running), (AgentStatus::Working { activity: None }, 1));
    let info = view.info.unwrap();
    assert_eq!((info.model.as_deref(), info.effort.as_deref(), info.cwd), (Some("Sonnet 5.6"), Some("medium"), None));
    add(&session.file("amore000000000001"), &uses(9));
    while !told(&desk.next_of("toolu_01MORE").upserts).contains(&"Run ls 9".into()) {}
    // One that it started itself is opened the same way.
    let nested = desk.talks.sub(7, "toolu_02N").unwrap();
    assert_eq!(told(&nested.items), ["Look at it.", "I count 3 too."]);
    assert_eq!(desk.talks.detail(7, Some("toolu_01MORE"), "toolu_02B").unwrap(), StepDetail::Output { text: "3 queries".into() });
    let page = desk.talks.older(7, Some("toolu_01MORE"), "toolu_02B", 2).unwrap();
    assert_eq!((told(&page.items), page.more), (vec!["41 queries.".to_string(), "And with the index?".into()], true));
    assert!(desk.talks.detail(7, None, "toolu_02B").is_err(), "that is not of the agent");
    // Its hook says that it is done, and that it asks something before.
    let by = nyx_remote::AskedBy { name: "Measure the queries".into(), item: Some("toolu_01MORE".into()), ..Default::default() };
    let ask = AgentAsk::Permission(AgentPermission { id: "a".into(), agent: Some(by), ..AgentPermission::default() });
    desk.talks.post(7, Some(Posted { status: AgentStatus::Waiting, ask: Some(ask.clone()), ..desk.posted() }));
    let change = desk.next_of("toolu_01MORE");
    assert_eq!((change.status, change.ask), (Some(AgentStatus::Waiting), Some(Some(ask))));
    desk.talks.post(7, Some(Posted { subs: vec![heard("amore000000000001", None, false, 900)], ..desk.posted() }));
    let change = desk.next_of("toolu_01MORE");
    assert_eq!((change.status, change.ask), (Some(AgentStatus::Finished), Some(None)));
}

#[test]
fn what_subagents_do_stays_on_the_mac_with_their_pane() {
    let (desk, session) = with_subs("sub-kept");
    desk.talks.sub(7, "toolu_01MORE").unwrap();
    desk.talks.post(7, Some(Posted { kept: true, ..desk.posted() }));
    let change = desk.next_of("toolu_01MORE");
    assert_eq!((change.reset, change.upserts.len(), change.status, change.info), (true, 0, Some(AgentStatus::Unavailable), Some(None)));
    add(&session.file("amore000000000001"), &uses(9));
    assert_eq!(desk.talks.sub(7, "toolu_01BACK"), Err(AgentGone::Closed));
    assert!(desk.talks.detail(7, Some("toolu_01MORE"), "toolu_02B").is_err());
    desk.talks.post(7, Some(desk.posted()));
    let change = desk.next_of("toolu_01MORE");
    assert_eq!((change.reset, change.upserts.len(), change.status), (true, 7, Some(AgentStatus::Working { activity: None })));
}

#[test]
fn how_many_subagents_work_is_told_with_the_agent() {
    let (desk, _session) = with_subs("sub-count");
    assert_eq!(desk.talks.view(7).unwrap().agents_running, 2);
    let subs = vec![heard("aruns000000000001", None, false, 900), heard("amore000000000001", None, false, 900)];
    desk.talks.post(7, Some(Posted { subs, ..desk.posted() }));
    let mut running = None;
    while running.is_none() {
        running = desk.next().agents_running;
    }
    assert_eq!(running, Some(0));
    let end = desk.talks.view(7).unwrap();
    assert!(end.items.iter().all(|item| !matches!(item, AgentItem::Step(step) if step.agent.as_ref().is_some_and(|agent| agent.state == SubState::Running))));
}

/// Nobody looks between what is posted and what a phone asks: the thread that would take
/// it back is slower than the phone now and then.
#[test]
fn what_is_kept_is_gone_before_the_thread_has_looked() {
    let desk = Desk::new("at-once");
    let session = Session::new("at-once");
    let talks = Talks::default();
    let of = |path: PathBuf, kept| Some(Posted { transcript: Some(path), kept, ..desk.posted() });
    talks.post(7, of(session.path(), false));
    assert!(!talks.view(7).unwrap().items.is_empty() && talks.sub(7, "toolu_01MORE").is_ok());
    talks.post(7, of(session.path(), true));
    assert_eq!(talks.view(7), Ok(AgentView { status: AgentStatus::Unavailable, ..AgentView::default() }));
    assert_eq!(talks.sub(7, "toolu_01MORE"), Err(AgentGone::Closed));
    assert!(talks.detail(7, Some("toolu_01MORE"), "toolu_02B").is_err());
    // Another session has none of what was said in the one before it.
    talks.post(7, of(desk.path.clone(), false));
    assert_eq!(talks.view(7), Ok(AgentView { status: AgentStatus::Ready, ..AgentView::default() }));
    assert_eq!(talks.sub(7, "toolu_01MORE"), Err(AgentGone::Closed));
}

/// The file is large, or another phone has it read just then.
#[test]
fn what_is_kept_while_it_is_read_does_not_get_out() {
    let (desk, _session) = with_subs("kept-meanwhile");
    let open = |posted: &Posted| desk.talks.post(7, Some(posted.clone()));
    let (item, shown) = ("toolu_01MORE".to_string(), desk.posted());
    open(&shown);
    assert!(!desk.talks.view(7).unwrap().items.is_empty() && desk.talks.sub(7, &item).is_ok());
    let kept = Posted { kept: true, ..shown.clone() };
    let read = desk.talks.with(7, None, |_| {
        open(&kept);
        Ok("what was said")
    });
    assert_eq!(read, Err(GONE.into()));
    // Both wait for the conversation, which is read, as the pane is kept.
    for sub in [false, true] {
        open(&shown);
        std::thread::sleep(EVERY / 2);
        let _ = (desk.talks.view(7), desk.talks.sub(7, &item));
        let talk = lock(&desk.talks.open).get(&(7, None)).unwrap().clone();
        let held = lock(&talk);
        let (talks, item) = (desk.talks.clone(), item.clone());
        let asks = std::thread::spawn(move || if sub { talks.sub(7, &item).map(|view| view.items) } else { talks.view(7).map(|view| view.items) });
        std::thread::sleep(EVERY / 4);
        open(&kept);
        drop(held);
        assert_eq!(asks.join().unwrap(), if sub { Err(AgentGone::Closed) } else { Ok(Vec::new()) });
    }
}

#[test]
fn what_was_read_of_a_kept_pane_is_no_part_of_what_is_told() {
    let item = |id: &str| AgentItem::Message { id: id.into(), markdown: id.into() };
    let read = AgentChange { status: Some(AgentStatus::Finished), upserts: vec![item("a")], agents_running: Some(2), ..AgentChange::default() };
    let kept = AgentChange { status: Some(AgentStatus::Unavailable), reset: true, ..AgentChange::default() };
    assert_eq!(then(read.clone(), kept.clone()), AgentChange { agents_running: Some(2), ..kept });
    assert_eq!(then(read.clone(), AgentChange::default()), read);
}

#[test]
fn a_subagent_goes_on_where_its_session_does() {
    let (desk, _session) = with_subs("sub-moves");
    desk.talks.sub(7, "toolu_01MORE").unwrap();
    let other = Session::new("sub-moved");
    add(&other.file("amore000000000001"), &uses(9));
    desk.talks.post(7, Some(Posted { transcript: Some(other.path()), ..desk.posted() }));
    // What the one before did may still be told first.
    let change = std::iter::repeat_with(|| desk.next_of("toolu_01MORE")).find(|change| change.reset).unwrap();
    assert!(told(&change.upserts).contains(&"Run ls 9".into()), "{change:?}");
}
