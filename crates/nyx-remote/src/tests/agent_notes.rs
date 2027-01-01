//! What an agent thinks and what its terminal says beside the conversation: for a
//! phone that knows of it, and for one that does not.

use serde_json::json;

use super::agent_wire::both;
use super::mac::{LONG, refused};
use super::shell::MOMENT;
use super::talk::{Office, Said, message};
use crate::agent_notes::plain_page;
use crate::limits::{MAX_AGENT_ITEMS, MAX_LINE, MAX_SAID};
use crate::{AgentChange, AgentItem, AgentNotice, AgentNoticeKind, AgentPage, AgentView, Event, feature};

fn thought(id: impl ToString) -> AgentItem {
    AgentItem::Thought { id: id.to_string(), text: None, seconds: None }
}

fn notice(id: impl ToString, kind: AgentNoticeKind, title: &str) -> AgentItem {
    AgentItem::Notice(AgentNotice { id: id.to_string(), kind, title: Some(title.into()), text: None })
}

fn upserts(items: Vec<AgentItem>) -> AgentChange {
    AgentChange { upserts: items, ..AgentChange::default() }
}

fn ids(items: &[AgentItem]) -> Vec<&str> {
    items.iter().map(AgentItem::id).collect()
}

/// The next conversation that `session` is shown.
fn shown(session: &crate::Session) -> AgentView {
    match session.next_event(LONG) {
        Some(Event::Agent { view, .. } | Event::AgentSub { view, .. }) => view,
        other => panic!("no conversation but {other:?}"),
    }
}

#[test]
fn the_notes_are_written_as_the_phone_reads_them() {
    both(thought(1), r#"{"type":"thought","id":"1"}"#);
    both(AgentItem::Thought { id: "1".into(), text: Some("The **unit** is wrong.".into()), seconds: Some(4) }, r#"{"type":"thought","id":"1","text":"The **unit** is wrong.","seconds":4}"#);
    both(notice(2, AgentNoticeKind::Worked, "Worked for 51s"), r#"{"type":"notice","id":"2","kind":"worked","title":"Worked for 51s"}"#);
    both(AgentItem::Notice(AgentNotice { id: "3".into(), kind: AgentNoticeKind::Recap, title: None, text: Some("All is done.".into()) }), r#"{"type":"notice","id":"3","kind":"recap","text":"All is done."}"#);
    use AgentNoticeKind::*;
    both(vec![Interrupted, Compacted, Summary, Recap, Info, Task, Agent, Worked, Scheduled, Error], r#"["interrupted","compacted","summary","recap","info","task","agent","worked","scheduled","error"]"#);
    assert_eq!(serde_json::from_value::<AgentNoticeKind>(json!("of tomorrow")).unwrap(), Other);
    assert_eq!(feature::AGENT_NOTES, "agent_notes");
}

#[test]
fn a_phone_that_does_not_know_notes_sees_what_it_always_saw() {
    let mac = Office::new();
    let old = mac.session(&mac.pair("Old"));
    let new = mac.knowing(&mac.pair("New"), &["something_else", feature::AGENT_NOTES]);
    mac.happen(7, upserts(vec![message("a", "Hi"), thought("b"), message("c", "Done"), notice("d", AgentNoticeKind::Worked, "Worked for 2s")]));
    // Whichever opens it first, each has its own.
    assert_eq!(ids(&new.agent_open(7, LONG).unwrap().items), ["a", "b", "c", "d"]);
    assert_eq!(ids(&old.agent_open(7, LONG).unwrap().items), ["a", "c"]);
    assert_eq!((shown(&new), ids(&shown(&old).items)), (mac.view(7), vec!["a", "c"]));
    // A note alone is nothing to the old one: the next it hears of is the message.
    mac.say(7, thought("e"));
    assert_eq!(ids(&shown(&new).items), ["a", "b", "c", "d", "e"]);
    assert_eq!(old.next_event(MOMENT), None);
    mac.happen(7, upserts(vec![message("c", "Done!"), notice("f", AgentNoticeKind::Info, "Saved"), message("g", "More")]));
    assert_eq!(shown(&new), mac.view(7));
    assert_eq!(shown(&old).items, [message("a", "Hi"), message("c", "Done!"), message("g", "More")]);
    // Also in another conversation.
    mac.happen(7, AgentChange { reset: true, ..upserts(vec![thought("x"), message("y", "Anew")]) });
    assert_eq!((ids(&shown(&new).items), ids(&shown(&old).items)), (vec!["x", "y"], vec!["y"]));
}

#[test]
fn an_error_is_a_message_to_a_phone_that_does_not_know_it() {
    let mac = Office::new();
    let (old, new) = (mac.session(&mac.pair("Old")), mac.knowing(&mac.pair("New"), &[feature::AGENT_NOTES]));
    let long = AgentItem::Notice(AgentNotice { id: "b".into(), kind: AgentNoticeKind::Error, title: Some("The limit".into()), text: Some("The limit\nis reached".into()) });
    mac.happen(7, upserts(vec![notice("a", AgentNoticeKind::Error, "API Error"), long]));
    assert_eq!(new.agent_open(7, LONG).unwrap(), mac.view(7));
    assert_eq!(old.agent_open(7, LONG).unwrap().items, [message("a", "API Error"), message("b", "The limit\nis reached")]);
    shown(&old);
    mac.happen(7, upserts(vec![notice("c", AgentNoticeKind::Error, "Again")]));
    assert_eq!(shown(&old).items[2..], [message("c", "Again")]);
}

#[test]
fn the_same_goes_for_a_subagent() {
    let mac = Office::new();
    let (old, new) = (mac.session(&mac.pair("Old")), mac.knowing(&mac.pair("New"), &[feature::AGENT_NOTES]));
    mac.talk.subs.lock().unwrap().insert((7, "s".into()), Said { items: vec![thought("a"), message("b", "Hm")], ..Said::default() });
    assert_eq!(ids(&new.agent_sub(7, "s", LONG).unwrap().items), ["a", "b"]);
    assert_eq!(ids(&old.agent_sub(7, "s", LONG).unwrap().items), ["b"]);
    shown(&new);
    shown(&old);
    mac.server.agent_sub_changed(7, "s", upserts(vec![thought("c"), message("d", "Yes")]));
    assert_eq!((ids(&shown(&new).items), ids(&shown(&old).items)), (vec!["a", "b", "c", "d"], vec!["b", "d"]));
}

#[test]
fn a_phone_without_notes_has_as_many_of_the_rest() {
    let mac = Office::new();
    let (old, new) = (mac.session(&mac.pair("Old")), mac.knowing(&mac.pair("New"), &[feature::AGENT_NOTES]));
    // Two of three are notes.
    mac.happen(7, upserts((0..900).map(|id| if id % 3 == 0 { message(id, "x") } else { thought(id) }).collect()));
    let (all, rest) = (new.agent_open(7, LONG).unwrap().items, old.agent_open(7, LONG).unwrap().items);
    assert_eq!((all.len(), all[0].id(), rest.len(), rest[0].id()), (MAX_AGENT_ITEMS, "700", MAX_AGENT_ITEMS, "300"));
    shown(&new);
    shown(&old);
    mac.say(7, message(900, "x"));
    assert_eq!((shown(&new).items[0].id(), shown(&old).items[0].id()), ("701", "303"));

    let page = new.agent_older(7, "701", 4, LONG).unwrap();
    assert_eq!((ids(&page.items), page.more), (vec!["697", "698", "699", "700"], true));
    let page = old.agent_older(7, "303", 4, LONG).unwrap();
    assert_eq!((ids(&page.items), page.more), (vec!["300"], true), "what is left of four");
    let page = old.agent_older(7, "300", 2, LONG).unwrap();
    assert_eq!((ids(&page.items), page.more), (vec!["294", "297"], true), "the last of those that came with them");
    let page = old.agent_older(7, "9", 50, LONG).unwrap();
    assert_eq!((ids(&page.items), page.more), (vec!["0", "3", "6"], false));
    assert!(refused(old.agent_older(7, "nothing", 4, LONG)).contains("no such item"));
}

#[test]
fn a_page_of_notes_only_is_not_taken_for_the_beginning() {
    let all: Vec<AgentItem> = [vec![message("a", "x")], (0..1_000).map(thought).collect(), vec![message("z", "x")]].concat();
    let read = |before: &str, count: u32| {
        let end = all.iter().position(|item| item.id() == before).ok_or("it is gone")?;
        let start = end.saturating_sub(count as usize);
        Ok(AgentPage { items: all[start..end].to_vec(), more: start > 0 })
    };
    let page = plain_page("z", 1, read).unwrap();
    assert_eq!((ids(&page.items), page.more), (vec!["a"], false));
    // An error is told, unless there is something to give.
    let fails_at = |place: &'static str| move |before: &str, count: u32| if before == place { Err("not now".to_owned()) } else { read(before, count) };
    assert_eq!(plain_page("z", 1, fails_at("999")), Err("not now".into()));
    // Once there is something nothing more is read for it.
    let asked = std::cell::Cell::new(0);
    let some = [message("a", "x"), thought("b"), message("c", "x"), thought("d")];
    let counts = |page: AgentPage| {
        asked.set(asked.get() + 1);
        Ok(page)
    };
    let page = plain_page("z", 50, |_, _| counts(AgentPage { items: some.to_vec(), more: true })).unwrap();
    assert_eq!((ids(&page.items), page.more, asked.take()), (vec!["a", "c"], true, 1));
    // A host that gives nothing, or notes without end, is not asked for ever.
    assert!(plain_page("z", 3, |_, _| counts(AgentPage { items: vec![], more: true })).unwrap().items.is_empty());
    assert_eq!(asked.take(), 1);
    let page = plain_page("z", 3, |_, _| counts(AgentPage { items: vec![thought("b")], more: true })).unwrap();
    assert_eq!((page, asked.take()), (AgentPage { items: vec![], more: true }, 8));
}

#[test]
fn a_note_is_no_longer_than_the_rest() {
    let long = "x".repeat(MAX_SAID * 2);
    let item = AgentItem::Notice(AgentNotice { id: "1".into(), kind: AgentNoticeKind::Task, title: Some(long.clone()), text: Some(long.clone()) });
    let Some(AgentItem::Notice(notice)) = item.tidy() else { panic!("a notice") };
    assert!(notice.title.unwrap().len() <= MAX_LINE && notice.text.unwrap().len() <= MAX_SAID);
    let Some(AgentItem::Thought { text: Some(text), .. }) = (AgentItem::Thought { id: "1".into(), text: Some(long.clone()), seconds: None }).tidy() else { panic!("a thought") };
    assert!(text.len() <= MAX_SAID);
    assert_eq!(thought(&long).tidy(), None, "its id cannot be cut");
}
