//! The conversations of subagents, which are followed as those of the agents.

use super::agent_wire::{both, requests};
use super::mac::{LONG, refused};
use super::shell::MOMENT;
use super::talk::{Office, Said, message};
use crate::limits::{MAX_AGENT_SUBS, MAX_ID};
use crate::agent_news::AgentNews;
use crate::wire::FromMac;
use crate::{AgentChange, AgentItem, AgentPermission, AgentStatus, AgentStep, AgentView, AskedBy, Event, Request, Session, StepKind, SubAgent, SubState};

fn some(text: &str) -> Option<String> {
    Some(text.into())
}

fn started() -> AgentStep {
    let agent = SubAgent { id: some("a11"), name: "Read the cart".into(), agent_type: some("Explore"), model: some("Sonnet 5.6"), started: Some(5), ..SubAgent::default() };
    AgentStep { id: "t1".into(), title: "Agent: Read the cart".into(), agent: Some(agent), ..AgentStep::default() }
}

/// An app that knows of no subagents shows such a step as any other.
#[test]
fn a_step_says_which_subagent_it_started() {
    let step = started();
    assert_eq!(step.kind, StepKind::Other);
    let head = r#"{"type":"step","id":"t1","kind":"Other","title":"Agent: Read the cart","#;
    both(AgentItem::Step(step.clone()), &format!(r#"{head}"agent":{{"id":"a11","name":"Read the cart","type":"Explore","model":"Sonnet 5.6","state":"running","started":5}}}}"#));
    let agent = SubAgent { state: SubState::Done, steps: Some(12), ended: Some(9), report: true, ..step.agent.clone().unwrap() };
    both(
        AgentItem::Step(AgentStep { agent: Some(agent), ..step.clone() }),
        &format!(r#"{head}"agent":{{"id":"a11","name":"Read the cart","type":"Explore","model":"Sonnet 5.6","state":"done","steps":12,"started":5,"ended":9,"report":true}}}}"#),
    );
    let agent = SubAgent { name: "x".into(), state: SubState::Failed, ..SubAgent::default() };
    both(AgentItem::Step(AgentStep { agent: Some(agent), ..step }), &format!(r#"{head}"agent":{{"name":"x","state":"failed"}}}}"#));
}

#[test]
fn a_question_says_which_subagent_asks() {
    let agent = Some(AskedBy { name: "Read the cart".into(), agent_type: some("Explore"), item: some("t1") });
    let ask = AgentPermission { id: "a".into(), question: "Run?".into(), tool: "Bash".into(), agent, ..AgentPermission::default() };
    both(crate::AgentAsk::Permission(ask), r#"{"type":"permission","id":"a","question":"Run?","tool":"Bash","agent":{"name":"Read the cart","type":"Explore","item":"t1"}}"#);
}

#[test]
fn what_is_asked_and_sent_of_subagents_is_written_as_the_document_says() {
    let sub = some("t1");
    requests(vec![
        (Request::AgentSub { pane: 7, item: "t1".into() }, r#"{"id":4,"t":"agent_sub","pane":7,"item":"t1"}"#),
        (Request::AgentSubClose { pane: 7, item: "t1".into() }, r#"{"id":4,"t":"agent_sub_close","pane":7,"item":"t1"}"#),
        (Request::AgentOlder { pane: 7, before: "i9".into(), count: 50, sub: sub.clone() }, r#"{"id":4,"t":"agent_older","pane":7,"before":"i9","count":50,"sub":"t1"}"#),
        (Request::AgentDetail { pane: 7, item: "i9".into(), sub: sub.clone() }, r#"{"id":4,"t":"agent_detail","pane":7,"item":"i9","sub":"t1"}"#),
        (Request::AgentPicture { pane: 7, item: "i9".into(), picture: "i9:0".into(), max: 9, sub }, r#"{"id":4,"t":"agent_picture","pane":7,"item":"i9","picture":"i9:0","max":9,"sub":"t1"}"#),
    ]);
    both(
        FromMac::AgentSub { pane: 7, item: "t1".into(), news: AgentNews { status: Some(AgentStatus::Finished), items: vec![message(9, "Hi")], ..AgentNews::default() } },
        r#"{"t":"agent_sub","pane":7,"item":"t1","status":{"type":"finished"},"items":[{"type":"message","id":"9","markdown":"Hi"}]}"#,
    );
    both(FromMac::Agent { pane: 7, news: AgentNews { agents_running: Some(0), ..AgentNews::default() } }, r#"{"t":"agent","pane":7,"agents_running":0}"#);
    both(AgentView { agents_running: 2, ..AgentView::default() }, r#"{"status":{"type":"loading"},"items":[],"ask":null,"agents_running":2}"#);
    both(
        Event::AgentSub { pane: 7, item: "t1".into(), view: AgentView::default(), reset: true },
        r#"{"t":"agent_sub","pane":7,"item":"t1","view":{"status":{"type":"loading"},"items":[],"ask":null},"reset":true}"#,
    );
}

fn start(mac: &Office, item: &str) {
    mac.talk.subs.lock().unwrap().insert((7, item.into()), Said { items: vec![message(1, item)], ..Said::default() });
}

fn say(mac: &Office, item: &str, id: u64) {
    let change = AgentChange { upserts: vec![message(id, item)], ..AgentChange::default() };
    mac.talk.subs.lock().unwrap().get_mut(&(7, item.into())).unwrap().apply(change.clone());
    mac.server.agent_sub_changed(7, item, change);
}

fn view(mac: &Office, item: &str) -> AgentView {
    mac.talk.subs.lock().unwrap()[&(7, item.to_string())].view()
}

/// Wait until the phone has all of it.
fn follow(mac: &Office, session: &Session, item: &str) {
    loop {
        match session.next_event(LONG) {
            Some(Event::AgentSub { pane: 7, item: of, view: has, .. }) if of == item => {
                if has == view(mac, item) {
                    return;
                }
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_subagent_is_followed_beside_its_agent_and_the_others() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    ["t1", "t2"].iter().for_each(|item| start(&mac, item));
    assert_eq!(refused(session.agent_sub(7, "t9", LONG)), "nothing is known of what this subagent does");
    assert!(!mac.server.agent_sub_is_open(7, "t9"));
    session.agent_open(7, LONG).unwrap();
    mac.follow(&session, 7);
    assert_eq!(session.agent_sub(7, "t1", LONG).unwrap(), view(&mac, "t1"));
    follow(&mac, &session, "t1");
    assert!(mac.server.agent_sub_is_open(7, "t1") && !mac.server.agent_sub_is_open(8, "t1") && !mac.server.agent_sub_is_open(7, "t2"));
    say(&mac, "t1", 2);
    follow(&mac, &session, "t1");
    // Nobody has the other open, and what is said to the agent is not of either.
    say(&mac, "t2", 2);
    assert_eq!(session.next_event(MOMENT), None);
    mac.say(7, message(5, "on"));
    mac.follow(&session, 7);
    // It stays open when the conversation of the agent is closed.
    session.agent_close(7, LONG).unwrap();
    say(&mac, "t1", 3);
    follow(&mac, &session, "t1");
    session.agent_sub_close(7, "t1", LONG).unwrap();
    say(&mac, "t1", 4);
    assert_eq!(session.next_event(MOMENT), None);
    assert!(!mac.server.agent_sub_is_open(7, "t1"));
}

#[test]
fn only_so_many_subagents_are_open_at_once() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    let items: Vec<String> = (0..=MAX_AGENT_SUBS).map(|n| format!("t{n}")).collect();
    items.iter().for_each(|item| start(&mac, item));
    for item in &items[1..] {
        session.agent_sub(7, item, LONG).unwrap();
        follow(&mac, &session, item);
    }
    assert_eq!(refused(session.agent_sub(7, "t0", LONG)), "only 8 subagents can be open at once");
    session.agent_open(7, LONG).unwrap();
    mac.follow(&session, 7);
    session.agent_sub(7, "t1", LONG).unwrap();
    follow(&mac, &session, "t1");
    session.agent_sub_close(7, "t2", LONG).unwrap();
    session.agent_sub(7, "t0", LONG).unwrap();
}

#[test]
fn what_is_asked_of_a_subagent_reaches_the_app_with_its_step() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    (0..5).for_each(|id| mac.say(7, message(id, "x")));
    assert_eq!(session.agent_sub_older(7, "t1", "3", 2, LONG).unwrap().items.len(), 2);
    assert_eq!(refused(session.agent_sub_older(7, "t1", "gone", 2, LONG)), "there is no such item in t1");
    session.agent_sub_detail(7, "t1", "4", LONG).unwrap();
    session.agent_sub_picture(7, "t1", "4", "p", 100, LONG).unwrap();
    let done = mac.host.done.lock().unwrap().clone();
    assert_eq!(done[2..], ["detail of 4 of t1 in 7", "p of 4 of t1 in 7 at 100"]);
    let long = "x".repeat(MAX_ID + 1);
    for refusal in [refused(session.agent_sub(7, &long, LONG)), refused(session.agent_sub_older(7, &long, "3", 2, LONG)), refused(session.agent_sub_detail(7, &long, "4", LONG))] {
        assert!(refusal.contains("id"), "{refusal}");
    }
}
