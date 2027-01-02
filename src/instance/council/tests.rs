use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};

use serde_json::json;

use super::*;

/// A connection that is served, and what the app hears of it.
fn line(request: &[u8]) -> (UnixStream, Receiver<Call>) {
    let (mut here, there) = UnixStream::pair().unwrap();
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let take: Take = Arc::new(move |call| tx.lock().unwrap().send(call).is_ok());
    let first = request.len().min(HEADER.len() + 3);
    serve(there, request[..first].to_vec(), &take);
    here.write_all(&request[first..]).unwrap();
    (here, rx)
}

fn asked(calls: &Receiver<Call>) -> (Ask, Line) {
    match calls.recv_timeout(Duration::from_secs(5)).unwrap() {
        Call::Asked(ask, line) => (*ask, line),
        other => panic!("{other:?}"),
    }
}

const SOON: Option<Duration> = Some(Duration::from_secs(5));

#[test]
fn a_message_arrives_with_who_sent_it() {
    let said = Said { thread: Some("01a2-b".into()), shows: None, model: Some("m".into()), version: Some("0.180.0".into()), helper: true };
    let (mut here, calls) = line(&encode(Some("12:3"), Way::Tool, &said, &json!({ "verb": "say", "text": "ä\nb" })));
    let (ask, line) = asked(&calls);
    assert_eq!((ask.pane, ask.way), (Some((12, 3)), Way::Tool));
    assert_eq!((ask.said, &ask.body["text"]), (said, &json!("ä\nb")));
    assert_eq!(ask.sender.map(|p| p.pid as u32), Some(std::process::id()), "the system says it");
    line.answer(&json!({ "ok": true }));
    assert_eq!(answer(&mut here, SOON).unwrap(), json!({ "ok": true }));
}

#[test]
fn what_cannot_be_read_back_is_not_sent() {
    let said = Said { thread: Some("a b".into()), model: Some("x\ny".into()), version: Some("z".repeat(200)), ..Said::default() };
    let bytes = encode(Some("junk"), Way::Command, &said, &json!({}));
    assert_eq!(String::from_utf8(bytes).unwrap(), "nyx 1 council - command length=2\n{}");
}

#[test]
fn evidence_may_be_long_and_nothing_else() {
    let of = |verb: &str, n: usize| encode(None, Way::Command, &Said::default(), &json!({ "verb": verb, "text": "x".repeat(n) }));
    let (mut here, calls) = line(&of("evidence add", MAX_EVIDENCE));
    let (ask, line_) = asked(&calls);
    assert_eq!(ask.body["text"].as_str().unwrap().len(), MAX_EVIDENCE);
    line_.answer(&json!({ "ok": true }));
    answer(&mut here, SOON).unwrap();
    let (mut here, calls) = line(&of("say", MAX_MESSAGE));
    assert_eq!(answer(&mut here, SOON).unwrap()["error"], "too_large");
    assert!(calls.recv().is_err(), "the app does not hear of it");
    // Refused by the first line, before any of it is read.
    let (mut here, _calls) = line(format!("{HEADER}- command length={}\n", MAX_BODY + 1).as_bytes());
    assert_eq!(answer(&mut here, SOON).unwrap()["error"], "too_large");
}

#[test]
fn a_bad_request_is_refused() {
    for bad in ["x command length=2\n{}", "1:2 what length=2\n{}", "1:2 command\n{}", "1:2 command length=a\n{}", "1:2 command length=2 op=x\n{}", "1:2 command length=2 thread=\n{}", "1:2\n{}"] {
        let (mut here, _calls) = line(format!("{HEADER}{bad}").as_bytes());
        assert!(answer(&mut here, SOON).is_err(), "{bad:?}");
    }
    let (mut here, _calls) = line(format!("{HEADER}1:2 command length=3\nno{{").as_bytes());
    assert_eq!(answer(&mut here, SOON).unwrap()["error"], "wrong_use");
    let (here, calls) = line(format!("{HEADER}1:2 command length=30\n{{").as_bytes());
    drop(here);
    assert!(calls.recv().is_err(), "cut off");
}

#[test]
fn who_is_gone_while_it_waits_is_noticed() {
    let (here, calls) = line(&encode(None, Way::Wake, &Said::default(), &json!({})));
    let (_, parked) = asked(&calls);
    parked.park();
    drop(here);
    assert!(matches!(calls.recv_timeout(Duration::from_secs(5)), Ok(Call::Left(id)) if id == parked.id));
}

#[test]
fn a_parked_one_is_answered_long_after_the_others_gave_up() {
    let (mut here, calls) = line(&encode(None, Way::Wake, &Said::default(), &json!({})));
    let (_, parked) = asked(&calls);
    parked.park();
    thread::sleep(ANSWER_WAIT + Duration::from_millis(200));
    parked.answer(&json!({ "ok": true, "say": "news" }));
    assert_eq!(answer(&mut here, SOON).unwrap()["say"], "news");
    // One that is not parked is told that NyX is busy.
    let (mut here, calls) = line(&encode(None, Way::Command, &Said::default(), &json!({})));
    let (_, late) = asked(&calls);
    assert_eq!(answer(&mut here, SOON).unwrap()["error"], "busy");
    drop(late);
}

#[test]
fn an_app_that_quits_ends_the_line() {
    let (mut here, calls) = line(&encode(None, Way::Wake, &Said::default(), &json!({})));
    let (_, parked) = asked(&calls);
    parked.park();
    drop(parked);
    assert!(answer(&mut here, SOON).is_err());
}
