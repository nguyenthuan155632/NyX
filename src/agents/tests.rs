use std::sync::mpsc::{Receiver, sync_channel};

use nyx_agents::{Status, hook};
use nyx_remote::State;

use super::*;

/// What a hook was given, as it was recorded: of Claude Code, or `codex/…`.
pub(crate) fn fixture(name: &str) -> String {
    let name = if name.contains('/') { name.into() } else { format!("claude/{name}") };
    let path = format!("{}/crates/nyx-agents/tests/fixtures/hooks/{name}.json", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

type Reply = SyncSender<Result<(), String>>;

fn reply() -> (Reply, Receiver<Result<(), String>>) {
    sync_channel(1)
}

struct Pane {
    agents: Agents,
    at: Instant,
    now: u64,
}

const CLAUDE: Agent = Agent::Claude;

impl Pane {
    fn new() -> Self {
        Self { agents: Agents::default(), at: Instant::now(), now: 1_000_000 }
    }

    fn later(&mut self, ms: u64) {
        self.at += Duration::from_millis(ms);
        self.now += ms;
    }

    fn hears(&mut self, name: &str) -> Told {
        let agent = if name.starts_with("codex/") { Agent::Codex } else { CLAUDE };
        self.agents.hear(7, &hook::parse(agent, &fixture(name)).unwrap(), None, true, self.now, self.at).0
    }

    fn asks(&mut self) -> String {
        match self.hears("permission_request_bash") {
            Told::Pending(id) => id,
            other => panic!("{other:?}"),
        }
    }

    fn polls(&mut self, id: &str) -> Told {
        self.agents.result(7, id, self.now, self.at).0
    }

    fn status(&self) -> &Status {
        &self.agents.of(7).unwrap().state.status
    }

    fn answers(&mut self, id: &str, decision: Decision, reply: &Reply) -> Result<How, String> {
        self.agents.answer(7, id, &decision, reply, self.at)
    }
}

fn own() -> Process {
    Process::of(std::process::id() as i32).unwrap()
}

/// A process that is gone.
fn gone() -> Process {
    Process { started: (1, 1), ..own() }
}

#[test]
fn an_answer_goes_to_the_hook_that_waits() {
    let mut pane = Pane::new();
    let id = pane.asks();
    assert_eq!((pane.polls(&id), pane.status()), (Told::Pending(id.clone()), &Status::Waiting));
    let (reply, went) = reply();
    assert_eq!(pane.answers(&id, Decision::Approve, &reply), Ok(How::Fetched));
    assert!(went.try_recv().is_err(), "not before the hook has it");
    assert!(pane.answers(&id, Decision::Deny { message: None }, &reply).is_err(), "it has an answer");
    let Told::Decision(json) = pane.polls(&id) else { panic!("no decision") };
    assert!(json.contains(r#""behavior":"allow""#));
    assert_eq!((went.try_recv(), pane.status()), (Ok(Ok(())), &Status::Working { activity: None }));
    // A second time it is gone.
    assert_eq!(pane.polls(&id), Told::Gone);
    assert_eq!(pane.answers(&id, Decision::Approve, &reply), Err(GONE.into()));
}

#[test]
fn a_question_answered_at_the_mac_ends_the_hook() {
    let mut pane = Pane::new();
    for ends in ["interrupt", "stop", "session_end", "user_prompt_submit"] {
        let id = pane.asks();
        pane.hears(ends);
        assert_eq!(pane.polls(&id), Told::Gone, "{ends}");
    }
    let id = pane.asks();
    pane.agents.command(7, false, pane.now);
    assert_eq!((pane.polls(&id), pane.status()), (Told::Gone, &Status::Stopped));
}

/// Two subagents ask at once, and the first is answered at the Mac: its hook is
/// killed, and nothing says so.
#[test]
fn a_question_whose_hook_is_gone_makes_way_for_the_next() {
    let mut pane = Pane::new();
    let first = pane.asks();
    let second = pane.asks();
    let current = |pane: &Pane| pane.agents.of(7).unwrap().state.ask.as_ref().unwrap().id.clone();
    // Both wait: the first stays the first, however long that is.
    for _ in 0..100 {
        pane.later(300);
        assert_eq!((pane.polls(&first), pane.polls(&second)), (Told::Pending(first.clone()), Told::Pending(second.clone())));
    }
    assert_eq!(current(&pane), first);
    pane.later(LEFT.as_millis() as u64 - 1);
    assert_eq!((pane.agents.result(7, &second, pane.now, pane.at), current(&pane)), ((Told::Pending(second.clone()), false), first.clone()));
    pane.later(1);
    assert_eq!(pane.agents.result(7, &second, pane.now, pane.at), (Told::Pending(second.clone()), true), "the phones are shown it");
    assert_eq!((current(&pane), pane.status()), (second.clone(), &Status::Waiting));
    let (reply, _went) = reply();
    assert_eq!(pane.answers(&second, Decision::Approve, &reply), Ok(How::Fetched));
    assert_eq!(pane.polls(&first), Told::Gone);
    assert!(matches!(pane.polls(&second), Told::Decision(_)));
}

#[test]
fn an_answer_that_no_hook_fetches_is_given_up() {
    let mut pane = Pane::new();
    let id = pane.asks();
    let (reply, went) = reply();
    pane.answers(&id, Decision::Approve, &reply).unwrap();
    assert_eq!(pane.agents.due(pane.at), Some(pane.at + FETCHES));
    pane.later(FETCHES.as_millis() as u64);
    assert_eq!(pane.agents.due(pane.at), None);
    assert_eq!((went.try_recv(), pane.status()), (Ok(Err(AT_THE_MAC.into())), &Status::Waiting));
    // And with no hook there it is not even tried.
    assert_eq!(pane.answers(&id, Decision::Approve, &reply), Err(AT_THE_MAC.into()));
}

#[test]
fn a_hook_does_not_wait_where_nobody_could_answer() {
    let mut pane = Pane::new();
    let asks = hook::parse(CLAUDE, &fixture("permission_request_bash")).unwrap();
    assert_eq!(pane.agents.hear(7, &asks, None, false, 1, pane.at).0, Told::Gone);
    pane.agents.keep(7, true);
    assert_eq!(pane.agents.hear(7, &asks, None, true, 1, pane.at).0, Told::Gone);
    // Codex shows nothing while its hook runs.
    let mut pane = Pane::new();
    assert_eq!(pane.hears("codex/permission_request"), Told::Gone);
    assert_eq!(pane.status(), &Status::Waiting);
}

#[test]
fn codex_is_answered_with_keys_once_it_shows_its_question() {
    let mut pane = Pane::new();
    pane.hears("codex/permission_request");
    let id = pane.agents.of(7).unwrap().state.ask.as_ref().unwrap().id.clone();
    let (reply, _) = reply();
    let Ok(How::Typed(typed, when)) = pane.answers(&id, Decision::Approve, &reply) else { panic!("not typed") };
    assert_eq!((typed.keys, when), (answer::CODEX_YES, pane.at + SHOWS));
    assert_eq!(pane.agents.may_type(7, &id), Ok(()));
    pane.agents.keep(7, true);
    assert_eq!(pane.agents.may_type(7, &id), Err(KEPT.into()), "it was kept while the key waited");
    pane.agents.keep(7, false);
    pane.hears("codex/post_tool_use");
    assert_eq!(pane.agents.may_type(7, &id), Err(GONE.into()), "it was answered at the Mac meanwhile");
}

#[test]
fn a_text_is_typed_only_where_return_picks_nothing() {
    let mut pane = Pane::new();
    assert_eq!(pane.agents.takes(7), Ok(None), "no agent is known there");
    pane.hears("user_prompt_submit");
    assert_eq!(pane.agents.takes(7), Ok(None));
    let id = pane.asks();
    assert_eq!(pane.agents.takes(7).unwrap().map(|ask| &ask.id), Some(&id));
    // Only that it waits is known: "no" and Return would be a yes.
    let mut pane = Pane::new();
    pane.hears("notification_permission");
    assert_eq!((pane.status(), pane.agents.takes(7)), (&Status::Waiting, Err(WAITS)));
    pane.hears("stop");
    assert_eq!(pane.agents.takes(7), Ok(None));
    pane.agents.keep(7, true);
    assert_eq!(pane.agents.takes(7), Err(KEPT));
}

#[test]
fn a_conversation_that_is_kept_says_only_how_it_is() {
    let mut pane = Pane::new();
    let id = pane.asks();
    pane.agents.keep(7, true);
    assert_eq!(pane.polls(&id), Told::Gone);
    let (reply, _) = reply();
    assert_eq!(pane.answers(&id, Decision::Approve, &reply), Err(KEPT.into()));
    let known = pane.agents.of(7).unwrap();
    let note = |kept| told::note(known, kept).unwrap();
    assert_eq!((note(true).state, note(true).question), (State::Waiting, None));
    assert_eq!(note(false).question.as_deref(), Some("Run this command?"));
}

#[test]
fn a_new_process_is_a_new_agent() {
    let mut pane = Pane::new();
    let prompt = hook::parse(CLAUDE, &fixture("user_prompt_submit")).unwrap();
    pane.agents.hear(7, &prompt, Some(gone()), true, 1, pane.at);
    let start = hook::parse(CLAUDE, &fixture("notification_permission")).unwrap();
    pane.agents.hear(7, &start, Some(own()), true, 2, pane.at);
    assert_eq!(pane.agents.of(7).unwrap().state.since, 2);
    // It runs, so neither a command nor a look ends it.
    pane.agents.command(7, false, 3);
    pane.agents.command(7, true, 3);
    assert!(pane.agents.sweep(3).is_empty());
    assert_eq!(pane.status(), &Status::Waiting);
}

#[test]
fn an_agent_that_is_gone_is_swept() {
    let mut pane = Pane::new();
    let prompt = hook::parse(CLAUDE, &fixture("user_prompt_submit")).unwrap();
    pane.agents.hear(7, &prompt, Some(gone()), true, 1, pane.at);
    assert_eq!((pane.agents.sweep(2), pane.agents.sweep(3)), (vec![7], vec![]));
    assert_eq!(pane.status(), &Status::Stopped);
    pane.agents.command(7, true, 4);
    assert!(pane.agents.of(7).is_none());
}

#[test]
fn an_agent_without_hooks_is_known_by_what_is_seen() {
    let mut pane = Pane::new();
    let file = |status: &str| Some(format!(r#"{{"sessionId":"s1","cwd":"/w","status":"{status}","statusUpdatedAt":900}}"#));
    let sight = |status| Sight { agent: CLAUDE, process: own(), file: file(status), transcript: Some(("s1".into(), "/t.jsonl".into())) };
    assert!(pane.agents.saw(7, sight("busy"), 1_000));
    assert_eq!(pane.status(), &Status::Working { activity: None });
    assert_eq!(pane.agents.of(7).unwrap().transcript(), Some("/t.jsonl".into()));
    assert!(!pane.agents.saw(7, sight("busy"), 2_000), "nothing new");
    assert!(pane.agents.saw(7, sight("waiting"), 3_000));
    assert_eq!(pane.status(), &Status::Waiting);
}

#[test]
fn what_a_program_writes_counts_once_an_agent_is_seen() {
    let mut pane = Pane::new();
    assert!(!pane.agents.wrote(7, "state=working:app=codex".into(), 1_000));
    assert!(pane.agents.of(7).is_none(), "a file that was printed can say that");
    let sight = Sight { agent: Agent::Codex, process: own(), file: None, transcript: None };
    assert!(pane.agents.saw(7, sight.clone(), 1_500));
    assert_eq!(pane.status(), &Status::Working { activity: None });
    assert!(pane.agents.wrote(7, "state=done:app=codex".into(), 2_000));
    assert_eq!(pane.status(), &Status::Finished);
    // Of one that says nothing nothing is told but that it is there.
    let mut silent = Pane::new();
    silent.agents.saw(7, sight, 1_500);
    assert_eq!(told::note(silent.agents.of(7).unwrap(), false), None);
    assert!(told::note(pane.agents.of(7).unwrap(), false).is_some());
}

fn shown(session: &str, transcript: Option<&str>, works: Option<bool>) -> Shown {
    Shown { session_id: session.into(), transcript_path: transcript.map(Into::into), cwd: None, works }
}

#[test]
fn codex_is_an_agent_from_the_moment_its_status_line_shows() {
    let mut pane = Pane::new();
    assert!(pane.agents.shown(7, &shown("s", None, Some(false)), Some(own()), 1_000));
    let known = |pane: &Pane| {
        let known = pane.agents.of(7).unwrap();
        (known.is_told(), known.is_new(), known.transcript())
    };
    assert_eq!((known(&pane), pane.status()), ((true, true, None), &Status::Idle));
    assert!(!pane.agents.shown(7, &shown("s", None, None), Some(own()), 2_000), "nothing new");
    // Its first prompt was typed.
    assert!(pane.agents.shown(7, &shown("s", Some("/t/s.jsonl"), Some(true)), Some(own()), 3_000));
    assert_eq!((known(&pane), pane.status()), ((true, false, Some("/t/s.jsonl".into())), &Status::Working { activity: None }));
    // `/new`: that has nothing yet, again.
    assert!(pane.agents.shown(7, &shown("t", None, Some(false)), Some(own()), 4_000));
    assert_eq!((known(&pane), pane.status()), ((true, true, None), &Status::Idle));
    // What was sent before it ended does not bring it back.
    let mut pane = Pane::new();
    assert!(!pane.agents.shown(7, &shown("s", None, None), Some(gone()), 1_000));
    assert!(pane.agents.of(7).is_none());
}

#[test]
fn a_codex_that_works_and_has_no_transcript_is_not_told_as_new() {
    let mut pane = Pane::new();
    pane.agents.shown(7, &shown("s", None, Some(true)), Some(own()), 1_000);
    assert!(!pane.agents.of(7).unwrap().is_new(), "it cannot be read, and that is said");
}

#[test]
fn a_status_line_says_what_the_hooks_do_not() {
    let mut agents = Agents::default();
    assert!(!agents.shows(1, "claude", "Opus 5.6 · ctx 14%"), "nobody is there");
    let event = |json: &str| nyx_agents::hook::parse(Agent::Claude, json).unwrap();
    let starts = r#"{"hook_event_name":"SessionStart","session_id":"s","source":"startup","model":"claude-opus-5-6","cwd":"/w"}"#;
    agents.hear(1, &event(starts), None, false, 1, Instant::now());
    assert!(agents.shows(1, "claude", "Opus 5.6 · ctx 14% · $0.32"));
    assert!(!agents.shows(1, "claude", "Opus 5.6 · ctx 14% · $0.32 · 5h 3%"), "what is left of the week is not of the agent");
    assert!(!agents.shows(1, "codex", "gpt-6-luna · ctx 90%") && !agents.shows(1, "branch", "main"));
    let info = told::info(agents.of(1).unwrap().state.info.clone(), Some("main"), |folder| format!("~{}", folder.display()));
    let word = |word: &str| Some(word.to_string());
    let short = nyx_remote::AgentInfo { model: word("Opus 5.6"), context_pct: Some(14), ..Default::default() };
    assert_eq!(told::info_short(info.clone()), Some(short.clone()));
    assert_eq!(info, nyx_remote::AgentInfo { cost: word("$0.32"), cwd: word("~/w"), branch: word("main"), ..short });
    assert_eq!(told::info_short(nyx_remote::AgentInfo { cost: word("$1"), ..Default::default() }), None);
}

#[test]
fn a_phone_is_told_the_settings_of_codex_as_its_transcript_has_them() {
    use nyx_agents::transcript::{Conversation, Line};
    let word = |word: &str| Some(word.to_string());
    let hook = nyx_remote::AgentInfo { model: word("gpt-6.2-sol"), mode: word("default"), branch: word("main"), ..Default::default() };
    let mut read = Conversation::new(Agent::Codex);
    let turn = r#"{"type":"turn_context","payload":{"model":"gpt-6-luna","effort":"high","approval_policy":"on-request","approvals_reviewer":"user","sandbox_policy":{"type":"read-only"}}}"#;
    read.feed(&Line { offset: 0, text: turn.into() });
    let told = told::info_with(hook.clone(), Some(read.info())).unwrap();
    assert_eq!(told, nyx_remote::AgentInfo { model: word("gpt-6-luna"), effort: word("high"), mode: word("on-request, read-only"), ..hook.clone() });
    assert_eq!(told::info_with(hook.clone(), Some(Conversation::new(Agent::Codex).info())), Some(hook));
}
