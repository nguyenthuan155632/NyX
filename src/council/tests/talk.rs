use super::super::disk::broken::{Broken, How};
use super::*;

#[test]
fn a_sealed_round_and_a_debate_and_all_of_it_is_there_after_a_restart() {
    let folder = Folder::new("whole");
    let mut nyx = Desk2::new(&folder);
    let id = nyx.begins(json!({ "mode": "debate" }));
    assert!(nyx.seated.has(CLAUDE) && nyx.seated.has(CODEX) && !nyx.seated.has(9));
    nyx.ok(Way::Command, proposal("Send operations", "op_prop_a"));
    // The other cannot see it, not even that it is there by its words.
    let inbox = nyx.ok(Way::Tool, json!({ "verb": "inbox" }));
    assert!(!inbox.to_string().contains("Send operations"));
    let all = nyx.ok(Way::Person, json!({ "do": "pause", "op": "op_pause" }));
    assert!(all["seq"].as_u64() > Some(0));
    nyx.ok(Way::Person, json!({ "do": "resume", "op": "op_resume" }));
    nyx.ok(Way::Tool, proposal("Send states", "op_prop_b"));
    nyx.settle();
    let inbox = nyx.ok(Way::Tool, json!({ "verb": "inbox" }));
    assert!(inbox.to_string().contains("Send operations"), "it is open now: {inbox}");
    // The maps are sealed as well, then there are points to talk about.
    let map = |mine: &str, theirs: &str, op: &str| json!({ "verb": "map", "op": op, "map": [{ "mine": mine, "theirs": theirs, "is": "conflicts", "title": "What is sent" }] });
    nyx.ok(Way::Command, map("a.1", "b.1", "op_map_a"));
    nyx.ok(Way::Tool, map("b.1", "a.1", "op_map_b"));
    let said = nyx.ok(Way::Command, json!({ "verb": "raise", "title": "What is sent first", "text": "Operations go first", "op": "op_raise" }));
    let point = said["decision"].as_str().unwrap().to_string();
    for (way, op) in [(Way::Command, "op_stand_a"), (Way::Tool, "op_stand_b")] {
        let stood = nyx.says(way, json!({ "verb": "stand", "decision": point, "say": "agree", "why": "It is small", "op": op }));
        assert!(stood["ok"] == true || stood["error"] == "op_conflict", "{stood}");
    }
    nyx.settle();
    let before = nyx.councils.now(&id).clone();
    assert!(before.seq > 15);
    drop(nyx);

    // Another NyX: nothing goes on by itself, and everything is there.
    let mut nyx = Desk2::new(&folder);
    assert_eq!(nyx.says(Way::Command, json!({ "verb": "inbox" }))["error"], "not_member");
    assert!(nyx.councils.writer.is_none(), "an agent without a seat starts nothing");
    let list = nyx.ok(Way::Person, json!({ "do": "pause" }));
    assert_eq!(list["ok"], true);
    let now = nyx.councils.now(&id);
    assert!(now.paused && now.seq > before.seq);
    assert_eq!(now.log().events().take(before.seq as usize).collect::<Vec<_>>(), before.log().events().collect::<Vec<_>>());
    assert_eq!(now.main().decisions.len(), before.main().decisions.len());
    // The same sessions sit down again once the person goes on, and not before.
    assert_eq!(nyx.says(Way::Command, json!({ "verb": "brief" }))["error"], "paused");
    nyx.ok(Way::Person, json!({ "do": "resume" }));
    // The same operation is known after the restart as well.
    let again = nyx.ok(Way::Command, json!({ "verb": "raise", "title": "What is sent first", "text": "Operations go first", "op": "op_raise" }));
    assert_eq!(again["again"], true);
    assert!(nyx.ok(Way::Tool, json!({ "verb": "brief" }))["brief"].as_str().unwrap().contains("seat b"));
    assert!(nyx.seated.has(CLAUDE));
}

#[test]
fn a_code_is_for_one_pane_and_a_session_has_one_seat() {
    let folder = Folder::new("codes");
    let mut nyx = Desk2::new(&folder);
    let began = nyx.ok(Way::Person, json!({ "do": "new", "objective": "x", "folder": "/", "seats": [{ "pane": CLAUDE }, { "pane": CODEX }] }));
    let code = |n: usize| began["seats"][n]["sentence"].as_str().unwrap().trim_end_matches('.').rsplit(' ').next().unwrap().to_string();
    let (a, b) = (code(0), code(1));
    assert_eq!(nyx.says(Way::Command, json!({ "verb": "join", "code": b }))["error"], "not_member", "it is for the other pane");
    assert_eq!(nyx.says(Way::Command, json!({ "verb": "join", "code": "XXXX" }))["error"], "not_member");
    assert_eq!(nyx.says(Way::Command, json!({ "verb": "inbox" }))["error"], "not_member");
    nyx.ok(Way::Command, json!({ "verb": "join", "code": a }));
    let again = nyx.ok(Way::Command, json!({ "verb": "join", "code": a }));
    assert_eq!(again["seat"], "a");
    assert_eq!(nyx.says(Way::Command, json!({ "verb": "join", "code": b }))["error"], "not_allowed");
    nyx.ok(Way::Tool, json!({ "verb": "join", "code": b }));
    // The pane has an agent with a seat, so it cannot be invited elsewhere.
    let other = json!({ "do": "new", "objective": "y", "folder": "/", "seats": [{ "pane": CLAUDE }, { "agent": "codex" }] });
    assert_eq!(nyx.says(Way::Person, other)["error"], "wrong_use");
}

#[test]
fn no_agent_gets_to_what_the_person_does() {
    let folder = Folder::new("person");
    let mut nyx = Desk2::new(&folder);
    let id = nyx.begins(json!({}));
    let before = nyx.councils.now(&id).seq;
    for body in [json!({ "do": "pause" }), json!({ "do": "approve", "plan": "9f".repeat(32) }), json!({ "do": "open", "envelope": "s1" }), json!({ "do": "close" }), json!({ "do": "wakes", "say": "on" })] {
        // The same order, with an agent above the command.
        let mut ask = nyx.ask(Way::Command, body.clone());
        ask.way = Way::Person;
        let answer = nyx.send_as(ask);
        assert_eq!(answer().unwrap()["error"], "needs_person", "{body}");
        // As a verb, and through the tool.
        for way in [Way::Command, Way::Tool] {
            let answer = nyx.says(way, body.clone());
            assert!(answer["ok"] == false || answer["help"].is_array(), "{answer}");
            let answer = nyx.says(way, json!({ "verb": body["do"], "envelope": "s1" }));
            assert!(answer["error"] == "needs_person" || answer["error"] == "wrong_use", "{answer}");
        }
    }
    // Through a tool server that the person did not start as one.
    let mut ask = nyx.ask(Way::Tool, json!({ "do": "pause" }));
    ask.way = Way::Person;
    assert_eq!(nyx.send_as(ask)().unwrap()["error"], "needs_person");
    assert_eq!(nyx.councils.now(&id).seq, before);
}

#[test]
fn a_wait_ends_with_news_or_with_its_time() {
    let folder = Folder::new("waits");
    let mut nyx = Desk2::new(&folder);
    nyx.begins(json!({ "mode": "explore" }));
    // What is there already is given at once.
    let first = nyx.ok(Way::Tool, json!({ "verb": "inbox" }));
    let waits = json!({ "verb": "wait", "for": 20, "ack": first["page"] });
    let answer = nyx.send(Way::Tool, waits);
    nyx.settle();
    assert_eq!(answer(), None);
    nyx.ok(Way::Command, json!({ "verb": "say", "text": "Shall we send operations?", "op": "op_say1" }));
    nyx.settle();
    let page = answer().expect("it was answered when the other spoke");
    assert!(page.to_string().contains("send operations"), "{page}");
    // Nothing comes: an empty page, and no error.
    let answer = nyx.send(Way::Tool, json!({ "verb": "wait", "for": 5, "ack": page["page"] }));
    nyx.settle();
    nyx.later(4.0);
    nyx.settle();
    assert_eq!(answer(), None);
    nyx.later(1.5);
    nyx.settle();
    let empty = answer().unwrap();
    assert_eq!((&empty["ok"], empty["items"].as_array().map(Vec::len)), (&json!(true), Some(0)), "{empty}");
}

#[test]
fn what_the_disk_refuses_did_not_happen_and_the_council_waits() {
    let folder = Folder::new("full");
    let broken = Broken::new(How::Fails, usize::MAX);
    let steps = broken.steps.clone();
    // Breaks at the step that is set below.
    let at = Arc::new(std::sync::atomic::AtomicUsize::new(usize::MAX));
    struct At(Arc<std::sync::atomic::AtomicUsize>, Broken);
    impl At {
        fn disk(&self) -> Broken {
            Broken { at: self.0.load(Ordering::SeqCst), ..self.1.clone() }
        }
    }
    impl Disk for At {
        fn folder(&self, path: &std::path::Path) -> std::io::Result<()> {
            self.disk().folder(path)
        }
        fn write_new(&self, path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
            self.disk().write_new(path, bytes)
        }
        fn sync(&self, path: &std::path::Path) -> std::io::Result<()> {
            self.disk().sync(path)
        }
        fn rename(&self, from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
            self.disk().rename(from, to)
        }
        fn append(&self, path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
            self.disk().append(path, bytes)
        }
        fn cut(&self, path: &std::path::Path, length: u64) -> std::io::Result<()> {
            self.disk().cut(path, length)
        }
    }
    let make = at.clone();
    let mut nyx = Desk2::on(&folder, move || Box::new(At(make.clone(), broken.clone())));
    let id = nyx.begins(json!({ "mode": "explore" }));
    let before = nyx.councils.now(&id).seq;
    at.store(steps.load(Ordering::SeqCst), Ordering::SeqCst);
    let (one, two) = (nyx.send(Way::Command, json!({ "verb": "say", "text": "Lost words", "op": "op_lost" })), nyx.send(Way::Tool, json!({ "verb": "status" })));
    nyx.settle();
    assert_eq!(one().unwrap()["error"], "cannot_save");
    assert_eq!(two().unwrap()["error"], "busy", "it was asked of a state that did not come to be");
    assert_eq!(nyx.councils.now(&id).seq, before);
    assert!(!nyx.ok(Way::Tool, json!({ "verb": "status" })).to_string().contains("Lost words"));
    assert_eq!(nyx.says(Way::Tool, json!({ "verb": "say", "text": "More", "op": "op_more" }))["error"], "cannot_save");
    // There is room again, and the person goes on. The same act is taken now.
    assert_eq!(nyx.says(Way::Person, json!({ "do": "wakes", "say": "on" }))["error"], "cannot_save");
    nyx.ok(Way::Person, json!({ "do": "resume", "op": "op_on" }));
    nyx.ok(Way::Command, json!({ "verb": "say", "text": "Lost words", "op": "op_lost" }));
    assert!(!nyx.councils.now(&id).paused);
}

#[test]
fn an_act_that_takes_long_is_pending_and_answered_when_it_is_asked_again() {
    let folder = Folder::new("pending");
    let mut nyx = Desk2::new(&folder);
    nyx.begins(json!({ "mode": "explore" }));
    let say = json!({ "verb": "say", "text": "Slowly", "op": "op_slow" });
    let first = nyx.send(Way::Command, say.clone());
    nyx.later(1.0);
    assert_eq!(first(), None);
    nyx.later(0.6);
    assert_eq!((&first().unwrap()["pending"], first()), (&json!(true), None));
    let second = nyx.send(Way::Command, say.clone());
    assert_eq!(second(), None);
    nyx.settle();
    assert_eq!(second().unwrap()["ok"], true);
    let third = nyx.ok(Way::Command, say);
    assert_eq!(third["again"], true);
    let other = nyx.says(Way::Command, json!({ "verb": "say", "text": "Another", "op": "op_slow" }));
    assert_eq!(other["error"], "op_conflict");
}

#[test]
fn the_person_reads_and_takes_it_along() {
    let folder = Folder::new("reads");
    let mut nyx = Desk2::new(&folder);
    let id = nyx.begins(json!({ "mode": "explore" }));
    let long = "a line of it\n".repeat(200);
    nyx.ok(Way::Command, json!({ "verb": "evidence", "do": "add", "title": "The run", "shows": "It works in /Users/x/work", "command": "cargo test", "text": long, "op": "op_ev" }));
    let mut read = |body: Value| {
        let mut ask = nyx.ask(Way::Person, body);
        ask.way = Way::Command;
        let answer = nyx.send_as(ask);
        nyx.settle();
        answer().unwrap()
    };
    assert_eq!(read(json!({ "verb": "list" }))["councils"][0]["council"], id.as_str());
    assert_eq!(read(json!({ "verb": "read", "id": "e1" }))["thing"]["text"], long);
    let status = read(json!({ "verb": "status" }));
    assert_eq!((&status["seats"][0]["pane"], &status["wakes"]["allowed"]), (&json!(CLAUDE), &json!(false)));
    let log = read(json!({ "verb": "log" })).to_string();
    assert!(log.contains("invited") && !log.contains("\"code\""), "{log}");
    let export = read(json!({ "verb": "export" }));
    assert_eq!(export["name"], "which-way-to-sync.md");
    let text = export["text"].as_str().unwrap();
    assert!(text.contains("# Which way to sync") && text.contains("…/work") && !text.contains("/Users"), "{text}");
    let panes = read(json!({ "verb": "panes" }));
    assert_eq!((panes["panes"].as_array().unwrap().len(), &panes["panes"][0]["seat"]), (2, &json!("a")));
    assert_eq!(read(json!({ "verb": "say", "text": "x" }))["error"], "not_member");
    // The agent reads the whole of it as well.
    assert_eq!(nyx.ok(Way::Tool, json!({ "verb": "read", "id": "e1" }))["thing"]["text"], long);
}

#[test]
fn a_seat_goes_with_its_program_and_can_be_given_again() {
    let folder = Folder::new("gone");
    let mut nyx = Desk2::new(&folder);
    let id = nyx.begins(json!({ "mode": "explore" }));
    let seat = |nyx: &Desk2, seat| nyx.councils.now(&id).main().seat(seat).unwrap().state;
    nyx.claude.end();
    nyx.councils.changed(CLAUDE, nyx.now, &nyx.world);
    nyx.settle();
    assert_eq!(seat(&nyx, SeatId::A), nyx_council::SeatState::Gone);
    assert!(!nyx.seated.has(CLAUDE) && nyx.seated.has(CODEX));
    nyx.councils.closed(CODEX, nyx.now, &nyx.world);
    nyx.settle();
    assert_eq!(seat(&nyx, SeatId::B), nyx_council::SeatState::Gone);
    // Someone new in the pane takes the place.
    nyx.claude = Runs::new();
    let process = nyx.claude.process();
    let sits = nyx.world.sits.get_mut(&CLAUDE).unwrap();
    (sits.process, sits.session) = (Some(process), Some("s-new".into()));
    assert_eq!(nyx.says(Way::Command, json!({ "verb": "brief" }))["error"], "not_member");
    let invited = nyx.ok(Way::Person, json!({ "do": "invite", "seat": "a", "pane": CLAUDE }));
    let sentence = invited["seats"][0]["sentence"].as_str().unwrap();
    let code = sentence.trim_end_matches('.').rsplit(' ').next().unwrap();
    nyx.ok(Way::Command, json!({ "verb": "join", "code": code }));
    assert_eq!(seat(&nyx, SeatId::A), nyx_council::SeatState::Present);
    // A new agent is started with the sentence, and nothing is typed.
    nyx.ok(Way::Person, json!({ "do": "invite", "seat": "b", "agent": "codex" }));
    let [Out::Start { council, key, agent, sentence, .. }] = &nyx.councils.take_out()[..] else { panic!() };
    assert_eq!((council, key.1, agent), (&id, SeatId::B, &AgentKind::Codex));
    assert!(sentence.starts_with("NyX Council: you are invited."));
    let (key, sentence) = (key.clone(), sentence.clone());
    nyx.councils.started(&id, &key, None, sentence.clone());
    assert_eq!(nyx.desk(&id, SeatId::B).mark, Some(sentence), "it could not be started, so the person passes it on");
}
