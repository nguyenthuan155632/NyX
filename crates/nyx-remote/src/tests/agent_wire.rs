//! How everything about a conversation is written. The names are those of
//! `AgentConversation.kt` in the app on the phone, which reads it without any
//! other step.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;

use super::talk::message;
use crate::agent_news::AgentNews;
use crate::wire::{self, Call, FromMac};
use crate::{
    AgentAsk, AgentChoice, AgentInfo, AgentItem, AgentOption, AgentPage, AgentPermission, AgentStatus, AgentStep, AgentView, EditKind, EditLine, Event, Kind, Pane, Request,
    State, StepDetail, StepKind,
};

/// `value` is written as `text`, letter by letter, and read from it.
#[track_caller]
pub(super) fn both<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(value: T, text: &str) {
    let text: String = text.lines().map(str::trim_start).collect();
    assert_eq!(serde_json::to_string(&value).unwrap(), text);
    assert_eq!(serde_json::from_str::<T>(&text).unwrap(), value);
}

/// Each request is written like this, and is read again.
#[track_caller]
pub(super) fn requests(all: Vec<(Request, &str)>) {
    for (request, text) in all {
        assert_eq!(String::from_utf8(wire::bytes(&Call { id: 4, request: &request })).unwrap(), text);
        assert_eq!(wire::read_call(text.as_bytes()), Some((4, Ok(request))));
    }
}

fn some(text: &str) -> Option<String> {
    Some(text.into())
}

fn ask() -> AgentAsk {
    AgentAsk::Permission(AgentPermission {
        id: "ask-1".into(),
        question: "Deploy to staging?".into(),
        tool: "Bash".into(),
        command: some("make deploy"),
        folder: some("~/shop"),
        branch: some("main"),
        risky: true,
        since: Some(1_790_000_000),
        agent: None,
    })
}

const ASK: &str = r#"{"type":"permission","id":"ask-1","question":"Deploy to staging?","tool":"Bash","command":"make deploy","folder":"~/shop","branch":"main","risky":true,"since":1790000000}"#;

#[test]
fn a_status_is_written_as_the_phone_reads_it() {
    both(AgentStatus::Loading, r#"{"type":"loading"}"#);
    both(AgentStatus::Ready, r#"{"type":"ready"}"#);
    both(AgentStatus::Working { activity: None }, r#"{"type":"working"}"#);
    both(AgentStatus::Working { activity: some("Editing a.ts") }, r#"{"type":"working","activity":"Editing a.ts"}"#);
    both(AgentStatus::Waiting, r#"{"type":"waiting"}"#);
    both(AgentStatus::Finished, r#"{"type":"finished"}"#);
    both(AgentStatus::Stopped { reason: some("It ended.") }, r#"{"type":"stopped","reason":"It ended."}"#);
    both(AgentStatus::Unavailable, r#"{"type":"unavailable"}"#);
}

#[test]
fn the_items_are_written_as_the_phone_reads_them() {
    both(AgentItem::Prompt { id: "1".into(), text: "Fix it".into(), pictures: vec![], files: vec![], queued: false }, r#"{"type":"prompt","id":"1","text":"Fix it"}"#);
    both(AgentItem::Prompt { id: "queued:9".into(), text: "And test it".into(), pictures: vec![], files: vec![], queued: true }, r#"{"type":"prompt","id":"queued:9","text":"And test it","queued":true}"#);
    both(message(2, "**Done**"), r#"{"type":"message","id":"2","markdown":"**Done**"}"#);
    let plain = AgentStep { id: "3".into(), kind: StepKind::Read, title: "Read 3 files".into(), ..AgentStep::default() };
    let under_way = AgentStep { pending: true, ..plain.clone() };
    both(AgentItem::Step(plain), r#"{"type":"step","id":"3","kind":"Read","title":"Read 3 files"}"#);
    both(AgentItem::Step(under_way), r#"{"type":"step","id":"3","kind":"Read","title":"Read 3 files","pending":true}"#);
    let full = AgentStep {
        id: "4".into(),
        kind: StepKind::Run,
        title: "Ran make".into(),
        note: some("src"),
        added: Some(3),
        removed: Some(0),
        result: some("1 failed"),
        failed: true,
        pending: false,
        excerpt: some("\u{1b}[31mFAIL"),
        detail: Some(StepDetail::Output { text: "FAIL".into() }),
        pictures: vec![],
        agent: None,
    };
    both(
        AgentItem::Step(full),
        r#"{"type":"step","id":"4","kind":"Run","title":"Ran make","note":"src","added":3,"removed":0,"result":"1 failed","failed":true,
        "excerpt":"\u001b[31mFAIL","detail":{"type":"output","text":"FAIL"}}"#,
    );
    let line = |kind, text: &str, number| EditLine { kind, text: text.into(), number };
    both(
        StepDetail::Diff { lines: vec![line(EditKind::Same, "a", Some(1)), line(EditKind::Removed, "b", Some(2)), line(EditKind::Added, "c", Some(2)), line(EditKind::Gap, "", None)] },
        r#"{"type":"diff","lines":[{"kind":"Same","text":"a","number":1},{"kind":"Removed","text":"b","number":2},{"kind":"Added","text":"c","number":2},{"kind":"Gap","text":""}]}"#,
    );
    both(vec![StepKind::Read, StepKind::Edit, StepKind::Run, StepKind::Search, StepKind::Other], r#"["Read","Edit","Run","Search","Other"]"#);
}

#[test]
fn an_ask_is_written_as_the_phone_reads_it() {
    both(ask(), ASK);
    let short = AgentPermission { id: "a".into(), question: "Run?".into(), tool: "Bash".into(), ..AgentPermission::default() };
    both(AgentAsk::Permission(short), r#"{"type":"permission","id":"a","question":"Run?","tool":"Bash"}"#);
    let options = vec![AgentOption { label: "Keep".into(), note: None }, AgentOption { label: "Drop".into(), note: some("For good") }];
    both(
        AgentAsk::Choice(AgentChoice { id: "a".into(), question: "Which?".into(), options, since: Some(5), agent: None }),
        r#"{"type":"choice","id":"a","question":"Which?","options":[{"label":"Keep"},{"label":"Drop","note":"For good"}],"since":5}"#,
    );
    // Also with what is as usual written out, and what a later version adds.
    let long = r#"{"type":"permission","id":"a","question":"Run?","tool":"Bash","command":null,"risky":false,"since":null,"later":1}"#;
    assert!(matches!(serde_json::from_str(long).unwrap(), AgentAsk::Permission(ask) if ask.command.is_none() && !ask.risky));
}

/// Beside the plain question, and only when there is one.
#[test]
fn a_pane_may_have_what_can_be_answered() {
    let pane = Pane { id: 7, name: "claude".into(), kind: Kind::Agent, state: State::Waiting, detail: None, since: None, question: some("Deploy to staging?"), ask: Some(ask()), info: None };
    let plain = r#"{"id":7,"name":"claude","kind":"Agent","state":"Waiting","detail":null,"since":null,"question":"Deploy to staging?""#;
    both(pane.clone(), &format!(r#"{plain},"ask":{ASK}}}"#));
    both(Pane { ask: None, ..pane.clone() }, &format!("{plain}}}"));
    let info = AgentInfo { model: some("Opus 5.6"), context_pct: Some(14), ..AgentInfo::default() };
    both(Pane { ask: None, info: Some(info), ..pane }, &format!(r#"{plain},"info":{{"model":"Opus 5.6","context_pct":14}}}}"#));
}

#[test]
fn a_conversation_is_written_as_the_document_says() {
    let view = AgentView { status: AgentStatus::Waiting, items: vec![message(1, "Hi")], ask: Some(ask()), info: None, agents_running: 0 };
    let text = format!(r#"{{"status":{{"type":"waiting"}},"items":[{{"type":"message","id":"1","markdown":"Hi"}}],"ask":{ASK}}}"#);
    both(view.clone(), &text);
    both(Event::Agent { pane: 7, view: view.clone(), reset: true }, &format!(r#"{{"t":"agent","pane":7,"view":{text},"reset":true}}"#));
    both(Event::Agent { pane: 7, view, reset: false }, &format!(r#"{{"t":"agent","pane":7,"view":{text}}}"#));
    let info = AgentInfo {
        model: some("Opus 5.6"),
        effort: some("high"),
        context_pct: Some(14),
        cost: some("$0.32"),
        mode: some("bypass permissions"),
        cwd: some("~/work/shop"),
        branch: some("main"),
    };
    let all = r#"{"model":"Opus 5.6","effort":"high","context_pct":14,"cost":"$0.32","mode":"bypass permissions","cwd":"~/work/shop","branch":"main"}"#;
    both(AgentView { info: Some(info), ..AgentView::default() }, &format!(r#"{{"status":{{"type":"loading"}},"items":[],"ask":null,"info":{all}}}"#));
    both(AgentView::default(), r#"{"status":{"type":"loading"},"items":[],"ask":null}"#);
    both(AgentPage { items: vec![message(1, "Hi")], more: true }, r#"{"items":[{"type":"message","id":"1","markdown":"Hi"}],"more":true}"#);
}

#[test]
fn what_changed_is_written_as_the_document_says() {
    let push = |news| FromMac::Agent { pane: 7, news };
    let news = AgentNews::default;
    both(push(AgentNews { drop: 2, items: vec![message(9, "Hi")], ..news() }), r#"{"t":"agent","pane":7,"drop":2,"items":[{"type":"message","id":"9","markdown":"Hi"}]}"#);
    both(push(AgentNews { status: Some(AgentStatus::Finished), ask: Some(None), ..news() }), r#"{"t":"agent","pane":7,"status":{"type":"finished"},"ask":null}"#);
    both(push(AgentNews { ask: Some(Some(ask())), ..news() }), &format!(r#"{{"t":"agent","pane":7,"ask":{ASK}}}"#));
    let info = AgentInfo { model: some("Opus 5.6"), context_pct: Some(15), ..AgentInfo::default() };
    both(push(AgentNews { info: Some(Some(info)), ..news() }), r#"{"t":"agent","pane":7,"info":{"model":"Opus 5.6","context_pct":15}}"#);
    both(push(AgentNews { info: Some(None), ..news() }), r#"{"t":"agent","pane":7,"info":null}"#);
    both(push(AgentNews { reset: true, ..news() }), r#"{"t":"agent","pane":7,"reset":true}"#);
}

#[test]
fn requests_about_conversations_are_written_as_the_document_says() {
    requests(vec![
        (Request::AgentOpen { pane: 7 }, r#"{"id":4,"t":"agent_open","pane":7}"#),
        (Request::AgentClose { pane: 7 }, r#"{"id":4,"t":"agent_close","pane":7}"#),
        (Request::AgentOlder { pane: 7, before: "i9".into(), count: 50, sub: None }, r#"{"id":4,"t":"agent_older","pane":7,"before":"i9","count":50}"#),
        (Request::AgentDetail { pane: 7, item: "i9".into(), sub: None }, r#"{"id":4,"t":"agent_detail","pane":7,"item":"i9"}"#),
        (Request::AgentReply { pane: 7, text: "Go on".into(), files: Vec::new() }, r#"{"id":4,"t":"agent_reply","pane":7,"text":"Go on"}"#),
        (Request::AgentApprove { pane: 7, ask: "a".into() }, r#"{"id":4,"t":"agent_approve","pane":7,"ask":"a"}"#),
        (Request::AgentDeny { pane: 7, ask: "a".into() }, r#"{"id":4,"t":"agent_deny","pane":7,"ask":"a"}"#),
        (Request::AgentChoose { pane: 7, ask: "a".into(), index: 1 }, r#"{"id":4,"t":"agent_choose","pane":7,"ask":"a","index":1}"#),
        (Request::AgentRestart { pane: 7 }, r#"{"id":4,"t":"agent_restart","pane":7}"#),
        (Request::AgentLike { pane: 7 }, r#"{"id":4,"t":"agent_like","pane":7}"#),
    ]);
    let bad = wire::read_call(br#"{"t":"agent_choose","id":4,"pane":7,"ask":"a","index":-1}"#).unwrap().1;
    assert!(bad.unwrap_err().contains("agent_choose"));
    assert_eq!(json!([crate::feature::AGENT, crate::feature::AGENT_LIKE]), json!(["agent", "agent_like"]));
    assert_eq!(json!(crate::AgentStarted { pane: 12 }), json!({ "pane": 12 }));
}
