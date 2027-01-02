use std::cell::RefCell;
use std::rc::Rc;

use nyx_agents::{Agent, HookEvent, hook};
use nyx_council::is_typed;

use super::*;

impl Desk2 {
    /// A hook of the agent in `pane`. What it prints comes once it is known.
    fn hook(&mut self, pane: u64, event: Value) -> Rc<RefCell<Option<Option<String>>>> {
        self.hook_that(pane, event, true)
    }

    /// The same with one that `hears` what it gets, or had no time left for it.
    fn hook_that(&mut self, pane: u64, mut event: Value, hears: bool) -> Rc<RefCell<Option<Option<String>>>> {
        let goes_on = event["stop_hook_active"] == true;
        let (agent, process) = if pane == CLAUDE { (Agent::Claude, self.claude.process()) } else { (Agent::Codex, self.codex.process()) };
        if event["session_id"].is_null() {
            event["session_id"] = if pane == CLAUDE { "s-claude" } else { THREAD }.into();
        }
        let event: HookEvent = hook::of_value(agent, &event).unwrap();
        let said = Rc::new(RefCell::new(None));
        let to = said.clone();
        let hook = Hook { pane, event: &event, process: Some(process), goes_on };
        let say = Say::to(move |text| {
            assert!(to.replace(Some(text)).is_none(), "said twice");
            hears
        });
        self.councils.hook(&hook, self.now, &self.world, say);
        said
    }

    fn hooked(&mut self, pane: u64, event: Value) -> Option<String> {
        let said = self.hook(pane, event);
        self.settle();
        said.take().expect("it was answered")
    }

    fn does(&mut self, pane: u64, does: Does) {
        self.world.sits.get_mut(&pane).unwrap().does = does;
    }

    /// Both have seats and have read what there is. Then seat a says something for which
    /// seat b has to answer, or the other way round.
    fn asks(&mut self, way: Way, op: &str) {
        // It is at work itself, as it says something.
        self.does(if way == Way::Tool { CODEX } else { CLAUDE }, Does::Works);
        self.ok(way, json!({ "verb": "raise", "title": format!("Point {op}"), "text": format!("Text of {op}"), "op": op }));
        self.settle();
    }

    fn reads(&mut self) {
        for way in [Way::Command, Way::Tool] {
            let page = self.ok(way, json!({ "verb": "inbox" }));
            self.ok(way, json!({ "verb": "inbox", "ack": page["page"] }));
        }
        self.settle();
    }

    fn rung(&self) -> usize {
        self.bells.rung.lock().unwrap().len()
    }

    fn used(&self, id: &CouncilId) -> usize {
        self.councils.now(id).wakes.used.len()
    }
}

fn start(name: &str, more: Value) -> (Folder, Desk2, CouncilId) {
    let folder = Folder::new(name);
    let mut nyx = Desk2::new(&folder);
    let mut all = json!({ "mode": "explore", "policy": "adaptive" });
    all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    // Else the invitation is the first bell.
    nyx.world.sits.get_mut(&CODEX).unwrap().shown = None;
    let id = nyx.begins(all);
    nyx.world.sits.get_mut(&CODEX).unwrap().shown = Some(nyx.now.millis);
    nyx.reads();
    (folder, nyx, id)
}

const STOP: &str = r#"{"hook_event_name":"Stop"}"#;
const AFTER: &str = r#"{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_use_id":"t1","tool_input":{"command":"ls"}}"#;

fn event(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn without_consent_nobody_is_woken_and_the_person_has_the_sentence() {
    let (_folder, mut nyx, id) = start("no-consent", json!({}));
    nyx.asks(Way::Command, "op_ask1");
    nyx.later(90.0);
    nyx.settle();
    assert_eq!((nyx.rung(), nyx.used(&id)), (0, 0));
    let mark = nyx.desk(&id, SeatId::B).mark.clone().expect("way 3");
    assert!(mark.starts_with("NyX Council: ") && !is_typed(&mark));
    // A hook that waits has nothing to wait for, and an end of a turn is not held up.
    assert_eq!(nyx.says(Way::Wake, Value::Null)["over"], true);
    nyx.asks(Way::Tool, "op_ask2");
    assert_eq!(nyx.hooked(CLAUDE, event(STOP)), None);
    // At work it hears it after a tool, once.
    let told = nyx.hooked(CODEX, event(AFTER)).unwrap();
    assert!(told.contains("additionalContext") && told.contains("NyX Council: "), "{told}");
    assert_eq!(nyx.hooked(CODEX, event(AFTER)), None);
    assert_eq!(nyx.desk(&id, SeatId::B).mark, None);
}

#[test]
fn codex_is_rung_once_and_each_check_holds_it_back() {
    let (_folder, mut nyx, id) = start("queue", json!({ "wakes": 3 }));
    // The person types there.
    nyx.world.typed.insert(CODEX, nyx.now.at);
    nyx.asks(Way::Command, "op_ask1");
    assert_eq!((nyx.rung(), nyx.used(&id)), (0, 0));
    nyx.world.sits.get_mut(&CODEX).unwrap().shown = Some(nyx.now.millis + 3_000);
    nyx.later(3.1);
    nyx.settle();
    assert_eq!((nyx.rung(), nyx.used(&id)), (1, 1));
    let (codex, thread, sentence) = nyx.bells.rung.lock().unwrap()[0].clone();
    assert_eq!((codex, thread.as_str()), (nyx.codex.process(), THREAD));
    assert!(sentence.starts_with("NyX Council: an answer is due on d"), "{sentence}");
    // Its turn begins, and it does not look. It is not rung for the same again.
    nyx.hooked(CODEX, json!({ "hook_event_name": "UserPromptSubmit", "prompt": sentence }));
    nyx.later(60.0);
    nyx.settle();
    assert_eq!(nyx.rung(), 1);
    // Something new, within a minute after the last: later.
    nyx.reads();
    nyx.world.sits.get_mut(&CODEX).unwrap().shown = Some(nyx.now.millis);
    nyx.asks(Way::Command, "op_ask2");
    nyx.settle();
    assert_eq!(nyx.rung(), 2, "a minute has gone by");
    nyx.hooked(CODEX, json!({ "hook_event_name": "UserPromptSubmit", "prompt": sentence }));
    nyx.reads();
    nyx.asks(Way::Command, "op_ask3");
    nyx.later(30.0);
    nyx.settle();
    assert_eq!(nyx.rung(), 2);
    nyx.world.sits.get_mut(&CODEX).unwrap().shown = Some(nyx.now.millis + 31_000);
    nyx.later(31.0);
    nyx.settle();
    assert_eq!((nyx.rung(), nyx.used(&id)), (3, 3));
    // The limit is reached, whatever comes.
    nyx.reads();
    nyx.later(120.0);
    nyx.world.sits.get_mut(&CODEX).unwrap().shown = Some(nyx.now.millis);
    nyx.asks(Way::Command, "op_ask4");
    nyx.later(120.0);
    nyx.settle();
    assert_eq!((nyx.rung(), nyx.used(&id)), (3, 3));
    assert!(nyx.desk(&id, SeatId::B).mark.is_some());
}

#[test]
fn where_codex_cannot_be_rung_the_person_is_told() {
    for case in ["hidden", "other", "stale", "old", "fails", "used up", "silent"] {
        let (_folder, mut nyx, id) = start(&format!("way3-{}", case.replace(' ', "-")), json!({ "wakes": 3 }));
        let sits = nyx.world.sits.get_mut(&CODEX).unwrap();
        match case {
            "hidden" => sits.shown = None,
            "other" => sits.session = Some("another".into()),
            "stale" => sits.shown = Some(nyx.now.millis - 5_000),
            "old" => nyx.bells.old.store(true, Ordering::SeqCst),
            "fails" => nyx.bells.fails.store(true, Ordering::SeqCst),
            "used up" => nyx.world.used_up = true,
            _ => {}
        }
        nyx.asks(Way::Command, "op_ask1");
        nyx.settle();
        let waits = matches!(case, "stale" | "silent");
        assert_eq!(nyx.desk(&id, SeatId::B).mark.is_none(), waits, "{case}");
        nyx.later(21.0);
        nyx.settle();
        assert!(nyx.desk(&id, SeatId::B).mark.is_some(), "{case}");
        let tried = usize::from(matches!(case, "fails" | "silent"));
        assert_eq!((nyx.rung(), nyx.used(&id)), (tried, tried), "{case}: what was not tried is not counted");
        // And no second try.
        nyx.world.sits.get_mut(&CODEX).unwrap().shown = Some(nyx.now.millis + 100_000);
        nyx.later(100.0);
        nyx.settle();
        assert_eq!(nyx.rung(), tried, "{case}");
    }
}

#[test]
fn a_pane_that_says_again_what_it_shows_is_rung() {
    let (_folder, mut nyx, _) = start("shown", json!({ "wakes": 3 }));
    nyx.world.sits.get_mut(&CODEX).unwrap().shown = Some(nyx.now.millis - 4_000);
    nyx.asks(Way::Command, "op_ask1");
    assert_eq!(nyx.rung(), 0);
    nyx.later(1.0);
    nyx.world.sits.get_mut(&CODEX).unwrap().shown = Some(nyx.now.millis);
    nyx.councils.changed(CODEX, nyx.now, &nyx.world);
    nyx.settle();
    assert_eq!(nyx.rung(), 1);
}

#[test]
fn the_hook_of_claude_waits_once_and_ends_with_news() {
    let (_folder, mut nyx, id) = start("hook", json!({ "wakes": 2 }));
    let first = nyx.send(Way::Wake, Value::Null);
    assert_eq!(first(), None);
    // A later one ends the one before.
    let second = nyx.send(Way::Wake, Value::Null);
    assert_eq!((first().unwrap(), second()), (ring::over(), None));
    nyx.asks(Way::Tool, "op_ask1");
    let rung = second().unwrap();
    assert!(rung["ring"].as_str().unwrap().starts_with("NyX Council: an answer is due"), "{rung}");
    assert_eq!(nyx.used(&id), 1);
    // Written down before it rang.
    let log = std::fs::read_to_string(nyx.councils.root.join(id.as_str()).join("log.jsonl")).unwrap();
    assert!(log.contains("\"rung\""));
    // It works now, so news waits for the next tool, or the end of the turn.
    nyx.reads();
    nyx.does(CLAUDE, Does::Works);
    let third = nyx.send(Way::Wake, Value::Null);
    nyx.asks(Way::Tool, "op_ask2");
    assert_eq!((third(), nyx.used(&id)), (None, 1));
    nyx.does(CLAUDE, Does::Rests);
    let stop = nyx.hooked(CLAUDE, event(STOP)).unwrap();
    assert!(stop.contains(r#""decision":"block""#), "{stop}");
    assert_eq!((third(), nyx.used(&id)), (None, 2), "one bell for it, and not two");
    // That was the last, so nothing waits any more.
    assert_eq!(nyx.says(Way::Wake, Value::Null)["over"], true);
}

#[test]
fn the_end_of_a_turn_is_held_up_only_for_an_answer_that_is_due() {
    let (_folder, mut nyx, id) = start("stop", json!({ "wakes": 9 }));
    assert_eq!(nyx.hooked(CLAUDE, event(STOP)), None, "nothing is due");
    nyx.does(CLAUDE, Does::Works);
    nyx.asks(Way::Tool, "op_ask1");
    let goes_on = json!({ "hook_event_name": "Stop", "stop_hook_active": true });
    assert_eq!(nyx.hooked(CLAUDE, goes_on), None, "it goes on because of a hook already");
    let sub = json!({ "hook_event_name": "Stop", "agent_id": "sub1", "agent_type": "Explore" });
    assert_eq!(nyx.hooked(CLAUDE, sub), None);
    assert_eq!(nyx.used(&id), 0);
    nyx.ok(Way::Person, json!({ "do": "pause" }));
    nyx.settle();
    assert_eq!(nyx.hooked(CLAUDE, event(STOP)), None, "it is paused");
    nyx.ok(Way::Person, json!({ "do": "resume" }));
    nyx.settle();
    assert!(nyx.hooked(CLAUDE, event(STOP)).unwrap().contains("block"));
}

#[test]
fn news_that_no_hook_heard_is_not_lost() {
    let (_folder, mut nyx, id) = start("late", json!({ "wakes": 9 }));
    nyx.does(CLAUDE, Does::Works);
    nyx.asks(Way::Tool, "op_ask1");
    // The disk was slow, and the hooks went on without an answer.
    nyx.hook_that(CLAUDE, event(AFTER), false);
    assert!(nyx.hooked(CLAUDE, event(AFTER)).is_some(), "the next one has it");
    nyx.hook_that(CLAUDE, event(STOP), false);
    nyx.settle();
    nyx.does(CLAUDE, Does::Rests);
    let waits = nyx.send(Way::Wake, Value::Null);
    nyx.settle();
    assert!(waits().is_some_and(|rung| rung["ring"].is_string()));
    assert_eq!(nyx.used(&id), 2);
}

#[test]
fn a_hook_that_ends_with_its_agent_gives_the_seat_up() {
    let (_folder, mut nyx, id) = start("killed-agent", json!({ "wakes": 9 }));
    let gone = |nyx: &Desk2| nyx.councils.now(&id).main().seat(SeatId::A).unwrap().state == nyx_council::SeatState::Gone;
    for ends in [false, true] {
        assert_eq!(nyx.send(Way::Wake, Value::Null)(), None);
        let line = nyx.desk(&id, SeatId::A).hook.as_ref().unwrap().id;
        if ends {
            nyx.claude.end();
        }
        nyx.councils.hear(Event::Left(line), nyx.now, &nyx.world);
        nyx.settle();
        assert_eq!((gone(&nyx), nyx.desk(&id, SeatId::A).hook.is_none()), (ends, true));
    }
    assert!(!nyx.seated.has(CLAUDE));
}

#[test]
fn taking_the_consent_back_ends_what_waits() {
    for order in [json!({ "do": "wakes", "say": "off" }), json!({ "do": "pause" }), json!({ "do": "close" })] {
        let (_folder, mut nyx, _) = start(&format!("stops-{}", order["do"].as_str().unwrap()), json!({ "wakes": 9 }));
        let waits = nyx.send(Way::Wake, Value::Null);
        assert_eq!(waits(), None);
        nyx.ok(Way::Person, order.clone());
        nyx.settle();
        assert_eq!(waits(), Some(ring::over()), "{order}");
    }
}

#[test]
fn a_prompt_of_the_person_ends_the_hook_and_is_known_as_theirs() {
    let (_folder, mut nyx, id) = start("prompt", json!({ "wakes": 9 }));
    let typed = |nyx: &Desk2| nyx.councils.now(&id).log().events().filter(|event| serde_json::to_string(&event.body).unwrap().contains("typed")).count();
    let waits = nyx.send(Way::Wake, Value::Null);
    let before = typed(&nyx);
    nyx.hooked(CLAUDE, json!({ "hook_event_name": "UserPromptSubmit", "prompt": "NyX Council: something is waiting for you. Look in your council inbox." }));
    assert_eq!((waits(), typed(&nyx)), (Some(ring::over()), before));
    nyx.hooked(CLAUDE, json!({ "hook_event_name": "UserPromptSubmit", "prompt": "Take the other way" }));
    assert!(nyx.councils.now(&id).seq > 0);
    let log = nyx.councils.now(&id).log().events().map(|event| serde_json::to_string(event).unwrap()).collect::<String>();
    assert!(!log.contains("Take the other way"), "what was typed is in no log");
}

#[test]
fn another_conversation_in_the_program_is_someone_new() {
    let (_folder, mut nyx, id) = start("clear", json!({}));
    let told = nyx.hooked(CLAUDE, json!({ "hook_event_name": "SessionStart", "source": "compact" })).unwrap();
    assert!(told.contains(notice::BRIEF) && told.contains("SessionStart"));
    assert_eq!(nyx.councils.now(&id).main().seat(SeatId::A).unwrap().occupants.len(), 1);
    assert_eq!(nyx.hooked(CLAUDE, json!({ "hook_event_name": "SessionEnd", "reason": "clear" })), None);
    nyx.hooked(CLAUDE, json!({ "hook_event_name": "SessionStart", "source": "clear", "session_id": "s-other" }));
    let seat = nyx.councils.now(&id).main().seat(SeatId::A).unwrap().clone();
    assert_eq!((seat.occupants.len(), seat.occupant().unwrap().session.as_str(), seat.is_present()), (2, "s-other", true));
    nyx.ok(Way::Command, json!({ "verb": "brief" }));
    nyx.hooked(CLAUDE, json!({ "hook_event_name": "SessionEnd", "reason": "prompt_input_exit", "session_id": "s-other" }));
    assert_eq!(nyx.says(Way::Command, json!({ "verb": "brief" }))["error"], "not_member");
}

#[test]
fn while_it_is_sealed_the_files_of_the_other_stay_closed() {
    let folder = Folder::new("fence");
    let mut nyx = Desk2::new(&folder);
    nyx.world.sits.get_mut(&CODEX).unwrap().folder = Some("/w2".into());
    nyx.begins(json!({ "mode": "debate" }));
    let read = |path: &str| json!({ "hook_event_name": "PreToolUse", "tool_name": "Read", "tool_use_id": "t", "tool_input": { "file_path": path }, "cwd": "/w" });
    let no = nyx.hooked(CLAUDE, read("/w2/src/a.rs")).unwrap();
    assert!(no.contains(r#""permissionDecision":"deny""#) && !no.contains("/w2"), "{no}");
    assert_eq!(nyx.hooked(CLAUDE, read("/w/src/a.rs")), None);
    nyx.ok(Way::Command, proposal("One", "op_prop_a"));
    nyx.ok(Way::Tool, proposal("Two", "op_prop_b"));
    nyx.settle();
    let sealed = nyx.hooked(CLAUDE, read("/w2/src/a.rs")).is_some();
    let phase = nyx.ok(Way::Command, json!({ "verb": "status" }))["phase"].clone();
    assert_eq!(sealed, phase == "comparing", "{phase}");
}

#[test]
fn a_subagent_cannot_sign_or_sit_down() {
    let (_folder, mut nyx, _) = start("helper", json!({}));
    nyx.asks(Way::Tool, "op_ask1");
    let point = nyx.ok(Way::Command, json!({ "verb": "read", "id": "plan" }))["thing"]["points"][0]["revision"].clone();
    let starts = |of: Value| json!({ "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_use_id": "t7", "agent_id": of, "tool_input": { "command": "nyx council stand" } });
    nyx.hooked(CLAUDE, starts(json!("sub1")));
    let stand = json!({ "verb": "stand", "decision": point, "say": "agree", "why": "Small" });
    assert_eq!(nyx.says(Way::Command, stand.clone())["error"], "not_you");
    nyx.hooked(CLAUDE, json!({ "hook_event_name": "SubagentStop", "agent_id": "sub1", "agent_type": "x" }));
    nyx.ok(Way::Command, stand);
}

#[test]
fn who_waited_for_the_other_is_told_what_is_due_after_the_reveal() {
    for wakes in [json!({}), json!({ "wakes": 3 })] {
        let folder = Folder::new("reveal");
        let mut nyx = Desk2::new(&folder);
        let mut all = json!({ "mode": "debate" });
        all.as_object_mut().unwrap().extend(wakes.as_object().unwrap().clone());
        nyx.world.sits.get_mut(&CODEX).unwrap().shown = None;
        let id = nyx.begins(all);
        nyx.does(CLAUDE, Does::Works);
        nyx.ok(Way::Command, json!({ "verb": "inbox" }));
        nyx.ok(Way::Command, proposal("One way", "op_a"));
        nyx.hooked(CLAUDE, event(STOP));
        nyx.does(CLAUDE, Does::Rests);
        nyx.ok(Way::Tool, json!({ "verb": "inbox" }));
        nyx.ok(Way::Tool, proposal("Another", "op_b"));
        nyx.settle();
        let desk = nyx.desk(&id, SeatId::A);
        assert!(desk.mark.is_some(), "{wakes} {:?} {:?} {:?}", desk.due, desk.news, desk.bell);
    }
}
