//! Requests and replies of a phone that is paired.

use std::io::Write;
use std::net::TcpStream;
use std::thread;
use std::time::Duration;

use super::mac::{LONG, Mac, closed, until};
use super::raw::{Raw, Tape, ask, gone, knock, nobody, status};
use crate::limits::{MAX_MESSAGE, MAX_REPLY};
use crate::preamble::Purpose;
use crate::{ConnectError, Credentials, Key, Notice, Reply, Request, RequestError, Welcome, noise};

fn ok() -> Reply {
    Reply { ok: true, result: None, error: None }
}

#[test]
fn a_paired_phone_connects_and_is_told_where_it_is() {
    let mac = Mac::new();
    let phone = mac.pair("Pixel");
    for _ in 0..3 {
        mac.notice();
    }
    mac.clock.forward(60);
    let session = mac.session(&phone);
    let run = session.welcome().run.clone();
    assert!(run.as_ref().is_some_and(|run| run.len() == 16 && run.bytes().all(|digit| digit.is_ascii_hexdigit())));
    assert_eq!(*session.welcome(), Welcome { mac: "Studio".into(), nyx: "1.2.3".into(), proto: 1, features: vec![], limits: None, run });
    assert_eq!(mac.notice(), Notice::PeersChanged);
    let device = mac.server.devices().remove(0);
    assert!(device.connected);
    assert_eq!(device.last_seen.duration_since(device.paired_at).unwrap(), Duration::from_secs(60));

    mac.clock.forward(60);
    drop(session);
    assert_eq!(mac.notice(), Notice::PeersChanged);
    let device = mac.server.devices().remove(0);
    assert!(!device.connected);
    assert_eq!(device.last_seen.duration_since(device.paired_at).unwrap(), Duration::from_secs(120));
}

#[test]
fn requests_reach_the_app_and_its_errors_come_back() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    assert_eq!(session.request(Request::NewTab { window: 4 }, LONG), Ok(ok()));
    let text = "yes, \"all\" of them\nこれも";
    assert_eq!(session.request(Request::Answer { pane: u64::MAX, text: text.into() }, LONG), Ok(ok()));
    assert_eq!(session.request(Request::Ping, LONG).unwrap().outcome(), Ok("pong".into()));
    *mac.host.refusal.lock().unwrap() = Some("there is no pane 9".into());
    let reply = session.request(Request::Answer { pane: 9, text: String::new() }, LONG).unwrap();
    assert_eq!(reply, Reply { ok: false, result: None, error: Some("there is no pane 9".into()) });
    assert_eq!(*mac.host.done.lock().unwrap(), ["new tab in 4".into(), format!("{text:?} into {}", u64::MAX), "\"\" into 9".into()]);
}

#[test]
fn a_long_answer_arrives_whole_and_one_too_long_is_not_sent() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    let text = "0123456789".repeat(MAX_REPLY / 10);
    assert_eq!(session.request(Request::Answer { pane: 1, text: text.clone() }, LONG), Ok(ok()));
    assert_eq!(*mac.host.done.lock().unwrap(), [format!("{text:?} into 1")]);
    let error = session.request(Request::Answer { pane: 1, text: "x".repeat(MAX_MESSAGE) }, LONG);
    assert!(matches!(error, Err(RequestError::NotSent(_))));
    // One that can be sent, and is more than an agent is given.
    let refused = session.request(Request::Answer { pane: 1, text: "x".repeat(MAX_REPLY + 1) }, LONG).unwrap();
    assert!(!refused.ok && refused.error.is_some_and(|why| why.contains("too long")));
    assert_eq!(mac.host.done.lock().unwrap().len(), 1);
    assert_eq!(session.request(Request::Watch, LONG), Ok(ok()));
}

#[test]
fn replies_go_to_whoever_asked() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    thread::scope(|scope| {
        for i in 0..4 {
            let session = &session;
            scope.spawn(move || {
                for _ in 0..25 {
                    let outcome = session.request(if i % 2 == 0 { Request::Ping } else { Request::Unknown }, LONG).unwrap();
                    assert_eq!(outcome.ok, i % 2 == 0);
                }
            });
        }
    });
}

#[test]
fn a_request_from_a_newer_phone_gets_an_error_and_the_connection_stays() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let session = mac.session(&phone);
    let reply = session.request(Request::Unknown, LONG).unwrap();
    assert!(!reply.ok);
    assert!(session.request(Request::Ping, LONG).unwrap().ok);

    let mut raw = Raw::greeted(&mac, &phone);
    let reply = raw.ask(r#"{"t":"read_terminal","id":2,"pane":7}"#);
    assert_eq!(reply.error.as_deref(), Some("this NyX does not know the request \"read_terminal\""));
    assert!(!raw.ask(r#"{"t":"new_tab","id":3}"#).ok);
    assert!(raw.ask(r#"{"t":"new_tab","id":4,"window":1,"beside":true}"#).ok);
    // What is no request has nobody to reply to.
    raw.send("hello?");
    assert!(raw.receive().is_err());
    assert!(session.request(Request::Ping, LONG).unwrap().ok);
}

#[test]
fn hello_comes_first() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let mut raw = Raw::connect(&mac, &phone);
    let reply = raw.ask(r#"{"t":"new_tab","id":1,"window":1}"#);
    assert!(reply.error.unwrap().contains("hello"));
    assert!(raw.receive().is_err());
    assert!(mac.host.done.lock().unwrap().is_empty());
    assert!(!mac.server.devices()[0].connected);
}

#[test]
fn another_key_gets_nowhere() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let other = mac.pair("Other");
    let mixed = [Credentials { key: Key([9; 32]), ..phone.clone() }, Credentials { key: other.key, ..phone.clone() }];
    for credentials in mixed {
        assert!(matches!(mac.connect(&credentials), Err(ConnectError::Other(why)) if why.contains("key")));
    }
    assert!(mac.server.devices().iter().all(|device| !device.connected));
    let stranger = Credentials { device_id: nobody(), key: phone.key.clone() };
    assert_eq!(mac.connect(&stranger).err(), Some(ConnectError::Unpaired));
    assert!(mac.connect(&phone).is_ok());
}

/// The start of a connection that somebody recorded opens nothing.
#[test]
fn a_recording_of_a_phone_is_not_the_phone() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let purpose = Purpose::Session(phone.device_id);
    let mut stream = knock(&mac);
    assert_eq!(ask(&mut stream, &purpose), 0);
    let mut tape = Tape { stream: &mut stream, written: Vec::new() };
    noise::call(&mut tape, &phone.key.0, &purpose.preamble()).unwrap();
    let recorded = tape.written;

    let mut replay = knock(&mac);
    assert_eq!(ask(&mut replay, &purpose), 0);
    replay.write_all(&recorded).unwrap();
    let mut answer = [0; 50];
    std::io::Read::read_exact(&mut replay, &mut answer).unwrap();
    assert!(!mac.server.devices()[0].connected);
    // It has no key to say anything with.
    replay.write_all(&[&[0, 32][..], &[1; 32]].concat()).unwrap();
    assert!(gone(&mut replay));
    assert!(!mac.server.devices()[0].connected);
}

#[test]
fn what_is_not_a_client_gets_no_answer_and_another_version_is_told_so() {
    let mac = Mac::new();
    let mut browser = knock(&mac);
    browser.write_all(b"GET / HTTP/1.1\r\nHost: studio\r\n\r\n").unwrap();
    assert!(gone(&mut browser));
    let mut newer = knock(&mac);
    newer.write_all(b"NYXR\x02\x01and more of it").unwrap();
    assert_eq!(status(&mut newer), 4);
    assert!(gone(&mut newer));
    assert_eq!(Mac::new().server.devices(), []);
}

#[test]
fn a_phone_that_closes_hears_of_it_everywhere() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    let _hold = mac.host.hold.lock().unwrap();
    thread::scope(|scope| {
        let waiting = scope.spawn(|| closed(&session));
        session.close();
        assert_eq!(waiting.join().unwrap(), "this phone closed the connection");
    });
    assert_eq!(session.request(Request::Ping, LONG), Err(RequestError::Closed("this phone closed the connection".into())));
    session.close();
    until("the Mac notices", || !mac.server.devices()[0].connected);
}

#[test]
fn a_mac_that_answers_no_hello_is_not_a_session() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let end = thread::spawn(move || {
        let (mut stream, _): (TcpStream, _) = listener.accept().unwrap();
        std::io::Read::read_exact(&mut stream, &mut [0; 22]).unwrap();
        stream.write_all(&[0]).unwrap();
        std::io::Read::read_exact(&mut stream, &mut [0; 50]).unwrap();
    });
    let credentials = Credentials { device_id: nobody(), key: Key([1; 32]) };
    assert_eq!(crate::Session::connect(&addr, &credentials, "0.1", LONG).err(), Some(ConnectError::Other("the Mac closed the connection".into())));
    end.join().unwrap();
}
