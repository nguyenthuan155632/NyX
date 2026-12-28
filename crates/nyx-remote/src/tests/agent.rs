//! A phone that has conversations of agents open.

use super::mac::{LONG, Mac, refused, until};
use super::shell::MOMENT;
use super::talk::{Office, message, permission};
use crate::limits::{MAX_AGENT_ITEMS, MAX_AGENTS, MAX_DIFF_LINES, MAX_ID, MAX_LINE, MAX_OPTIONS, MAX_OUTPUT, MAX_REPLY, MAX_SAID};
use crate::{
    AgentAsk, AgentChange, AgentChoice, AgentInfo, AgentItem, AgentOption, AgentPermission, AgentStatus, AgentStep, EditKind, AskedBy, EditLine, Event, Request, StepDetail,
    feature,
};

fn change() -> AgentChange {
    AgentChange::default()
}

#[test]
fn a_conversation_that_is_opened_shows_what_is_there_and_what_comes() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    assert!(session.welcome().has(feature::AGENT) && !session.welcome().has(feature::TERM));
    mac.say(7, message(1, "hello"));
    assert_eq!(session.agent_open(7, LONG).unwrap(), mac.view(7));
    // It comes as an event too, and what the app had before is of no use.
    assert_eq!(session.next_event(LONG), Some(Event::Agent { pane: 7, view: mac.view(7), reset: true }));

    mac.happen(7, AgentChange { status: Some(AgentStatus::Working { activity: Some("Running".into()) }), ..change() });
    assert!(!mac.follow(&session, 7));
    let step = AgentStep { id: "2".into(), title: "Ran make".into(), ..AgentStep::default() };
    mac.say(7, AgentItem::Step(step.clone()));
    mac.follow(&session, 7);
    mac.say(7, message(3, "done"));
    mac.happen(7, AgentChange { upserts: vec![AgentItem::Step(AgentStep { result: Some("1 failed".into()), failed: true, ..step })], ..change() });
    mac.happen(7, AgentChange { status: Some(AgentStatus::Waiting), ask: Some(Some(permission("a"))), ..change() });
    assert!(!mac.follow(&session, 7));
    mac.happen(7, AgentChange { ask: Some(None), ..change() });
    assert!(!mac.follow(&session, 7));
    mac.happen(7, AgentChange { reset: true, upserts: vec![message(1, "anew")], ..change() });
    assert!(mac.follow(&session, 7), "it is another one");
    assert_eq!(mac.talk.read.load(std::sync::atomic::Ordering::SeqCst), 1, "the app is asked only once");
}

#[test]
fn what_is_the_same_is_not_sent_and_nothing_is_once_it_is_closed() {
    let mac = Office::new();
    let (one, two) = (mac.session(&mac.pair("One")), mac.session(&mac.pair("Two")));
    assert!(!mac.server.agent_is_open(7));
    for session in [&one, &two] {
        session.agent_open(7, LONG).unwrap();
        mac.follow(session, 7);
    }
    mac.happen(7, change());
    mac.happen(7, AgentChange { status: Some(AgentStatus::Loading), ask: Some(None), ..change() });
    assert_eq!(one.next_event(MOMENT), None);
    one.agent_close(7, LONG).unwrap();
    one.agent_close(7, LONG).unwrap();
    assert!(mac.server.agent_is_open(7) && !mac.server.agent_is_open(8), "the other has it still");
    mac.say(7, message(1, "on"));
    mac.follow(&two, 7);
    assert_eq!(one.next_event(MOMENT), None);
    drop(two);
    until("nobody has one open", || mac.server.devices().iter().filter(|device| device.connected).count() == 1);
    mac.say(7, message(2, "alone"));
    one.agent_open(7, LONG).unwrap();
    assert!(mac.follow(&one, 7));
}

#[test]
fn a_phone_has_many_conversations_open_but_not_any_number() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    let most = MAX_AGENTS as u64;
    for pane in 1..=most {
        session.agent_open(pane, LONG).unwrap();
        mac.follow(&session, pane);
    }
    assert!(refused(session.agent_open(most + 1, LONG)).contains("32 conversations"));
    session.agent_open(1, LONG).unwrap();
    mac.follow(&session, 1);
    session.agent_close(1, LONG).unwrap();
    session.agent_open(most + 1, LONG).unwrap();
    mac.follow(&session, most + 1);
    session.agent_close(2, LONG).unwrap();
    assert_eq!(refused(session.agent_open(99, LONG)), "there is no agent in this pane");
}

#[test]
fn what_a_phone_asks_reaches_the_app() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    (0..10).for_each(|id| mac.say(7, message(id, "x")));
    let page = session.agent_older(7, "5", 2, LONG).unwrap();
    assert!(page.more && page.items == [message(3, "x"), message(4, "x")]);
    let page = session.agent_older(7, "2", u32::MAX, LONG).unwrap();
    assert!(!page.more && page.items == [message(0, "x"), message(1, "x")]);
    assert!(session.agent_older(7, "0", 5, LONG).unwrap().items.is_empty());
    assert_eq!(refused(session.agent_older(7, "gone", 5, LONG)), "there is no such item");
    assert_eq!(session.agent_detail(7, "4", LONG).unwrap(), *mac.talk.detail.lock().unwrap());
    session.agent_reply(7, "go on", LONG).unwrap();
    session.agent_restart(7, LONG).unwrap();
    assert_eq!(session.agent_like(7, LONG).unwrap(), crate::AgentStarted { pane: 107 });
    let ask = |id: &str| mac.happen(7, AgentChange { ask: Some(Some(permission(id))), ..change() });
    ask("a");
    session.agent_approve(7, "a", LONG).unwrap();
    ask("b");
    session.agent_deny(7, "b", LONG).unwrap();
    ask("c");
    session.agent_choose(7, "c", 2, LONG).unwrap();
    // The next one is not answered by what was meant for the one before.
    ask("d");
    let late = "the agent does not ask this any more";
    assert_eq!(refused(session.agent_approve(7, "c", LONG)), late);
    assert_eq!(refused(session.agent_deny(7, "c", LONG)), late);
    assert_eq!(refused(session.agent_choose(7, "c", 0, LONG)), late);
    assert_eq!(mac.view(7).ask, Some(permission("d")));

    let done = mac.host.done.lock().unwrap().clone();
    let expected = [
        "2 before 5 of 7",
        "200 before 2 of 7",
        "5 before 0 of 7",
        "5 before gone of 7",
        "detail of 4 in 7",
        "reply of 5 bytes to 7",
        "restart 7",
        "another like 7",
        "Approve a in 7",
        "Deny b in 7",
        "Choose(2) c in 7",
    ];
    assert_eq!(done, expected);
    *mac.host.refusal.lock().unwrap() = Some("not now".into());
    assert_eq!(refused(session.agent_reply(7, "x", LONG)), "not now");
    assert_eq!(refused(session.agent_restart(7, LONG)), "not now");
    assert_eq!(refused(session.agent_like(7, LONG)), "not now");
    assert_eq!(refused(session.agent_detail(7, "4", LONG)), "not now");
}

#[test]
fn what_is_too_much_from_a_phone_is_refused_and_the_connection_stays() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    let (long, text) = ("x".repeat(MAX_ID + 1), "x".repeat(MAX_REPLY));
    session.agent_reply(7, &text, LONG).unwrap();
    let done = mac.host.done.lock().unwrap().len();
    let refusals = [
        refused(session.agent_reply(7, &(text + "x"), LONG)),
        refused(session.agent_older(7, &long, 1, LONG)),
        refused(session.agent_detail(7, &long, LONG)),
        refused(session.agent_approve(7, &long, LONG)),
        refused(session.agent_deny(7, &long, LONG)),
        refused(session.agent_choose(7, &long, 1, LONG)),
    ];
    assert!(refusals.iter().all(|why| why.contains("too long")), "{refusals:?}");
    assert_eq!(mac.host.done.lock().unwrap().len(), done, "the app hears of none");
    assert!(session.request(Request::Ping, LONG).unwrap().ok);
}

#[test]
fn what_is_too_much_for_a_phone_is_cut() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    // Two bytes a letter, so that the end is within one.
    let long = "é".repeat(MAX_SAID);
    let detail = Some(StepDetail::Output { text: "all of it".into() });
    mac.say(7, AgentItem::Step(AgentStep { id: "s".into(), title: long.clone(), excerpt: Some(long.clone()), detail, ..AgentStep::default() }));
    mac.say(7, message("x".repeat(MAX_ID + 1), "nobody could ask for this one"));
    let options = vec![AgentOption { label: long.clone(), note: Some(long.clone()) }; MAX_OPTIONS + 1];
    let choice = AgentAsk::Choice(AgentChoice { id: "a".into(), question: long.clone(), options, since: None, agent: Some(AskedBy { name: long.clone(), agent_type: None, item: Some(long.clone()) }) });
    let info = AgentInfo { model: Some(long.clone()), branch: Some(long.clone()), context_pct: Some(255), ..AgentInfo::default() };
    mac.happen(7, AgentChange { ask: Some(Some(choice)), info: Some(Some(info)), ..change() });
    let view = session.agent_open(7, LONG).unwrap();
    let cut = |text: &str, most: usize| text.ends_with("é…") && (most - 4..=most).contains(&text.len());
    let [AgentItem::Step(step)] = &view.items[..] else { panic!("{} items", view.items.len()) };
    assert!(cut(&step.title, MAX_LINE) && cut(step.excerpt.as_deref().unwrap(), MAX_SAID) && step.detail.is_none());
    let info = view.info.unwrap();
    assert!(cut(&info.model.unwrap(), MAX_LINE) && cut(&info.branch.unwrap(), MAX_LINE) && info.context_pct == Some(100));
    let Some(AgentAsk::Choice(ask)) = view.ask else { panic!("no choice") };
    let by = ask.agent.unwrap();
    assert!(cut(&by.name, MAX_LINE) && by.item.is_none());
    assert!(cut(&ask.question, MAX_SAID) && ask.options.len() == MAX_OPTIONS && cut(&ask.options[0].label, MAX_LINE));
    let command = AgentAsk::Permission(AgentPermission { id: "b".into(), command: Some(long), ..AgentPermission::default() });
    mac.happen(7, AgentChange { ask: Some(Some(command)), ..change() });
    let view = session.agent_open(7, LONG).unwrap();
    assert!(matches!(view.ask, Some(AgentAsk::Permission(ask)) if cut(ask.command.as_deref().unwrap(), MAX_SAID)));

    // Of the conversation the newest, by number and by length.
    (0..300).for_each(|id| mac.say(8, message(id, "x")));
    assert_eq!(session.agent_open(8, LONG).unwrap(), mac.view(8));
    assert_eq!(session.agent_older(8, "299", 250, LONG).unwrap().items.len(), MAX_AGENT_ITEMS);
    (0..100).for_each(|id| mac.say(9, message(id, &"\u{1b}".repeat(MAX_SAID))));
    let last = session.agent_open(9, LONG).unwrap().items;
    assert!((2..10).contains(&last.len()) && last.last().unwrap().id() == "99");
    let page = session.agent_older(9, "99", 50, LONG).unwrap();
    assert!((2..10).contains(&page.items.len()) && page.more && page.items.last().unwrap().id() == "98");
}

#[test]
fn a_long_detail_is_cut_where_it_matters_least() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    let detail = |detail| {
        *mac.talk.detail.lock().unwrap() = detail;
        session.agent_detail(7, "s", LONG).unwrap()
    };
    let output: String = (0..200_000).map(|i| format!("line {i}\n")).collect();
    let StepDetail::Output { text } = detail(StepDetail::Output { text: output }) else { panic!("a diff") };
    assert!(text.starts_with("…\nline ") && text.ends_with("line 199999\n") && (MAX_OUTPUT - 20..=MAX_OUTPUT).contains(&text.len()));
    let StepDetail::Output { text } = detail(StepDetail::Output { text: "é".repeat(MAX_OUTPUT) }) else { panic!("a diff") };
    assert!(text.starts_with("…\né") && text.len() <= MAX_OUTPUT);

    let line = |text: &str| EditLine { kind: EditKind::Same, text: text.into(), number: Some(1) };
    let gap = EditLine { kind: EditKind::Gap, text: String::new(), number: None };
    let StepDetail::Diff { lines } = detail(StepDetail::Diff { lines: vec![line("x"); MAX_DIFF_LINES + 1] }) else { panic!("output") };
    assert!(lines.len() == MAX_DIFF_LINES + 1 && lines.last() == Some(&gap));
    let StepDetail::Diff { lines } = detail(StepDetail::Diff { lines: vec![line(&"\u{1b}".repeat(9000)); 100] }) else { panic!("output") };
    assert!((10..99).contains(&lines.len()) && lines.last() == Some(&gap));
    let whole = StepDetail::Diff { lines: vec![line("x"); MAX_DIFF_LINES] };
    assert_eq!(detail(whole.clone()), whole);
}

#[test]
fn an_app_without_conversations_says_that_it_has_none() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    assert!(session.welcome().features.is_empty());
    let no = "this NyX does not show the conversations of agents";
    assert_eq!(refused(session.agent_open(7, LONG)), no);
    assert_eq!(refused(session.agent_older(7, "1", 1, LONG)), no);
    assert_eq!(refused(session.agent_detail(7, "1", LONG)), no);
    assert_eq!(refused(session.agent_reply(7, "x", LONG)), no);
    assert_eq!(refused(session.agent_commands(7, LONG)), no);
    assert_eq!(refused(session.agent_approve(7, "a", LONG)), no);
    assert_eq!(refused(session.agent_deny(7, "a", LONG)), no);
    assert_eq!(refused(session.agent_choose(7, "a", 0, LONG)), no);
    assert_eq!(refused(session.agent_restart(7, LONG)), no);
    assert_eq!(refused(session.agent_like(7, LONG)), "this NyX does not start agents");
    mac.server.agent_changed(7, AgentChange { upserts: vec![message(1, "x")], ..change() });
    assert_eq!(session.next_event(MOMENT), None);
}
