//! What no phone sends: every request with something wrong in it, by chance, and always
//! the same chance. A Mac refuses or closes, and is there for the next one.

use std::io::Write;
use std::time::Instant;

use super::mac::{LONG, Mac, until};
use super::raw::{self, Raw};
use crate::frame;
use crate::seal::Opener;
use crate::wire::read_call;
use crate::{Credentials, Request};

/// Xorshift: numbers that look like chance.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, end: usize) -> usize {
        (self.next() % end.max(1) as u64) as usize
    }
}

/// One of each kind, but for those that end the connection when they are right.
const REQUESTS: &[&str] = &[
    r#"{"t":"hello","id":1,"app":"0.1","proto":1}"#,
    r#"{"t":"hello","id":1,"app":"0.1","proto":1,"knows":["agent_notes"]}"#,
    r#"{"t":"ping","id":1}"#,
    r#"{"t":"watch","id":1}"#,
    r#"{"t":"new_tab","id":1,"window":1}"#,
    r#"{"t":"answer","id":1,"pane":7,"text":"yes"}"#,
    r#"{"t":"term_open","id":1,"pane":7}"#,
    r#"{"t":"term_close","id":1,"pane":7}"#,
    r#"{"t":"term_history","id":1,"pane":7,"before":100,"count":50}"#,
    r#"{"t":"term_picture","id":1,"pane":7,"picture":"a","max":800}"#,
    r#"{"t":"term_type","id":1,"pane":7,"text":"ls"}"#,
    r#"{"t":"term_key","id":1,"pane":7,"key":"Enter","ctrl":true}"#,
    r#"{"t":"term_paste","id":1,"pane":7,"text":"a\nb"}"#,
    r#"{"t":"term_paste_file","id":1,"pane":7,"file":"ab"}"#,
    r#"{"t":"term_resize","id":1,"pane":7,"cols":80,"rows":24}"#,
    r#"{"t":"pane_split","id":1,"pane":7,"right":true}"#,
    r#"{"t":"pane_close","id":1,"pane":7,"force":false}"#,
    r#"{"t":"agent_open","id":1,"pane":7}"#,
    r#"{"t":"agent_close","id":1,"pane":7}"#,
    r#"{"t":"agent_older","id":1,"pane":7,"before":"a","count":50,"sub":"b"}"#,
    r#"{"t":"agent_detail","id":1,"pane":7,"item":"a"}"#,
    r#"{"t":"agent_picture","id":1,"pane":7,"item":"a","picture":"b","max":800}"#,
    r#"{"t":"agent_sub","id":1,"pane":7,"item":"a"}"#,
    r#"{"t":"agent_sub_close","id":1,"pane":7,"item":"a"}"#,
    r#"{"t":"agent_reply","id":1,"pane":7,"text":"go on","files":["ab"]}"#,
    r#"{"t":"agent_commands","id":1,"pane":7}"#,
    r#"{"t":"agent_approve","id":1,"pane":7,"ask":"a"}"#,
    r#"{"t":"agent_choose","id":1,"pane":7,"ask":"a","index":1}"#,
    r#"{"t":"agent_restart","id":1,"pane":7}"#,
    r#"{"t":"agent_like","id":1,"pane":7}"#,
    r#"{"t":"session_options","id":1}"#,
    r#"{"t":"workspaces","id":1}"#,
    r#"{"t":"workspace_add","id":1,"path":"~/work"}"#,
    r#"{"t":"workspace_remove","id":1,"workspace":"a"}"#,
    r#"{"t":"usage","id":1,"fresh":true}"#,
    r#"{"t":"new_session","id":1,"window":1,"folder":"a","program":"claude","model":"m","effort":"high","mode":"plan","prompt":"x"}"#,
    r#"{"t":"rename_tab","id":1,"tab":3,"name":"x"}"#,
    r#"{"t":"close_tab","id":1,"tab":3,"force":false}"#,
    r#"{"t":"close_tab","id":1,"tab":3,"force":true,"listed":"5f0c"}"#,
    r#"{"t":"git_repos","id":1}"#,
    r#"{"t":"git_diff","id":1,"repo":"a","path":"b","staged":true}"#,
    r#"{"t":"git_stage","id":1,"repo":"a","paths":["b","c"]}"#,
    r#"{"t":"git_discard","id":1,"repo":"a","paths":["b","c"]}"#,
    r#"{"t":"git_undo_discard","id":1,"repo":"a","undo":"b"}"#,
    r#"{"t":"git_commit","id":1,"repo":"a","message":"b"}"#,
    r#"{"t":"git_ask_to_mend","id":1,"repo":"a","refusal":{"what":"b","words":"c"}}"#,
    r#"{"t":"git_watch","id":1,"repo":"a"}"#,
    r#"{"t":"git_unwatch","id":1}"#,
    r#"{"t":"findings_reviews","id":1}"#,
    r#"{"t":"findings_lines","id":1,"finding":"a"}"#,
    r#"{"t":"findings_repair_text","id":1,"findings":["a"]}"#,
    r#"{"t":"findings_ask_repair","id":1,"findings":["a"],"pane":7,"note":"b"}"#,
    r#"{"t":"findings_ask_review","id":1,"pane":null,"note":null}"#,
    r#"{"t":"findings_watch","id":1}"#,
    r#"{"t":"look_targets","id":1}"#,
    r#"{"t":"look_shot","id":1,"target":{"type":"pane","id":7},"max":800}"#,
    r#"{"t":"look_watch","id":1,"target":{"type":"screen","id":1},"max":800,"every":500}"#,
    r#"{"t":"look_tap","id":1,"target":{"type":"pane","id":7},"x":0.5,"y":0.25,"mods":["cmd"]}"#,
    r#"{"t":"look_scroll","id":1,"target":{"type":"pane","id":7},"dx":0,"dy":0.5}"#,
    r#"{"t":"look_key","id":1,"target":{"type":"window","id":1},"key":"Tab","mods":["cmd"]}"#,
    r#"{"t":"look_nav","id":1,"target":{"type":"pane","id":7},"do":"back"}"#,
    r#"{"t":"notes_watch","id":1}"#,
    r#"{"t":"note_picture","id":1,"note":1,"max":800}"#,
    r#"{"t":"upload_begin","id":1,"kind":"file","name":"a.txt","size":3,"sha256":"00"}"#,
    r#"{"t":"upload_chunk","id":1,"upload":"a","seq":0,"data":"AAAA"}"#,
    r#"{"t":"upload_end","id":1,"upload":"a"}"#,
    r#"{"t":"upload_cancel","id":1,"upload":"a"}"#,
];

/// What stands in the place of a value.
fn odd(chance: &mut Chance) -> String {
    let deep = |open: &str, close: &str, n: usize| open.repeat(n) + &close.repeat(n);
    match chance.below(16) {
        0 => "null".into(),
        1 => "-1".into(),
        2 => "18446744073709551616".into(),
        3 => "1e400".into(),
        4 => "0.5".into(),
        5 => "true".into(),
        6 => "[]".into(),
        7 => "{}".into(),
        8 => "\"\"".into(),
        9 => format!("\"{}\"", "ư".repeat(chance.below(20_000))),
        10 => deep("[", "]", 100_000),
        11 => format!("{}1{}", "{\"a\":".repeat(5_000), "}".repeat(5_000)),
        12 => "\"\\u0000\\u202e\\u001b[201~\"".into(),
        13 => "\"\\ud800\"".into(),
        14 => "18446744073709551615".into(),
        _ => deep("[", "]", 100),
    }
}

/// `request` with something wrong in it, or by chance with nothing.
fn spoiled(request: &str, chance: &mut Chance) -> Vec<u8> {
    let mut text = request.to_string();
    match chance.below(8) {
        // Another value in the place of one, or behind it under the same name.
        kind @ 0..=3 => {
            let colons: Vec<usize> = text.match_indices(':').map(|(at, _)| at).collect();
            let at = colons[chance.below(colons.len())];
            let end = text[at..].find([',', '}']).map_or(text.len(), |end| at + end);
            let value = odd(chance);
            if kind == 3 {
                let from = text[..at].rfind([',', '{']).unwrap_or(0) + 1;
                let name = text[from..at].to_string();
                text.insert_str(end, &format!(",{name}:{value}"));
            } else {
                text.replace_range(at + 1..end, &value);
            }
        }
        4 => text.truncate(chance.below(text.len())),
        5 => text.insert_str(text.len() - 1, &format!(",\"more\":{}", odd(chance))),
        _ => {}
    }
    let mut bytes = text.into_bytes();
    if chance.below(8) == 0 && !bytes.is_empty() {
        let at = chance.below(bytes.len());
        bytes[at] = chance.next() as u8;
    }
    bytes
}

#[test]
fn the_requests_here_are_requests() {
    for request in REQUESTS {
        let read = read_call(request.as_bytes());
        assert!(matches!(&read, Some((1, Ok(asks))) if *asks != Request::Unknown), "{request}: {read:?}");
    }
}

#[test]
fn a_request_with_anything_wrong_is_read_or_refused_and_never_more() {
    let mut chance = Chance(0x9e37_79b9_7f4a_7c15);
    let began = Instant::now();
    for _ in 0..60 {
        for request in REQUESTS {
            let bytes = spoiled(request, &mut chance);
            if let Some((_, Err(why))) = read_call(&bytes) {
                assert!(why.len() < 5_000, "{} bytes are said of it", why.len());
            }
        }
    }
    assert!(began.elapsed() < LONG, "{:?}", began.elapsed());
}

/// Every one gets a reply or ends the connection, and nothing it did stays behind.
#[test]
fn a_mac_that_gets_anything_goes_on() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let mut chance = Chance(42);
    let mut ended = 0;
    let mut raw = Raw::greeted(&mac, &phone);
    for round in 0..10 {
        for request in REQUESTS {
            let bytes = spoiled(request, &mut chance);
            let is_one = read_call(&bytes).is_some();
            if !raw.try_send_bytes(&bytes) {
                panic!("round {round}: the Mac left after a message that was fine");
            }
            // What is sent beside the replies is passed over.
            let replied = loop {
                match raw.receive() {
                    Ok(message) if message.starts_with(br#"{"t":"reply""#) => break true,
                    Ok(_) => {}
                    Err(_) => break false,
                }
            };
            assert_eq!(replied, is_one, "{}", String::from_utf8_lossy(&bytes[..bytes.len().min(300)]));
            if !replied {
                ended += 1;
                raw = Raw::greeted(&mac, &phone);
            }
        }
    }
    assert!(ended > 8, "{ended}");
    drop(raw);
    nothing_is_left(&mac, &phone);
}

fn nothing_is_left(mac: &Mac, phone: &Credentials) {
    until("all are gone", || mac.server.shared.peers.len() == 0);
    assert!(mac.server.looks().is_empty() && !mac.server.devices()[0].connected);
    assert!(mac.session(phone).request(Request::Ping, LONG).unwrap().ok);
}

/// Frames that are cut off, too long, empty or of chance alone, before and after the
/// phone is known.
#[test]
fn frames_of_chance_end_only_their_own_connection() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let beside = mac.session(&phone);
    let mut chance = Chance(7);
    for round in 0..60 {
        let mut bytes: Vec<u8> = (0..chance.below(400)).map(|_| chance.next() as u8).collect();
        if round % 3 == 0 {
            bytes.splice(..0, [0xff, 0xff]);
        }
        let mut stream = if round % 2 == 0 { raw::knock(&mac) } else { Raw::greeted(&mac, &phone).stream };
        let _ = stream.write_all(&bytes);
        let _ = stream.shutdown(std::net::Shutdown::Write);
        assert!(until_gone(&mut stream));
    }
    assert!(beside.request(Request::Ping, LONG).unwrap().ok);
    drop(beside);
    nothing_is_left(&mac, &phone);
}

/// Whether the Mac closes `stream`, whatever it says before.
fn until_gone(stream: &mut std::net::TcpStream) -> bool {
    use std::io::Read;
    let mut some = [0; 1024];
    loop {
        match stream.read(&mut some) {
            Ok(0) => return true,
            Ok(_) => {}
            Err(error) => return error.kind() == std::io::ErrorKind::ConnectionReset,
        }
    }
}

/// What comes in on one connection is of no use on the next, though the key is the same.
#[test]
fn what_was_sealed_for_one_connection_does_not_open_in_another() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let (mut one, mut other) = (Raw::greeted(&mac, &phone), Raw::greeted(&mac, &phone));
    let taken = one.sealed(br#"{"t":"new_tab","id":2,"window":1}"#);
    other.stream.write_all(&taken).unwrap();
    assert!(other.receive().is_err());
    assert!(mac.host.done.lock().unwrap().is_empty());
    one.stream.write_all(&taken).unwrap();
    assert!(one.receive().is_ok() && mac.host.done.lock().unwrap().len() == 1);
    // Nor again in its own.
    one.stream.write_all(&taken).unwrap();
    assert!(one.receive().is_err() && mac.host.done.lock().unwrap().len() == 1);
}

/// The app does something for the phone, more waits behind it, and the phone is removed.
#[test]
fn what_a_phone_asked_for_is_not_done_once_it_is_removed() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let mut raw = Raw::greeted(&mac, &phone);
    let done = mac.host.done.lock().unwrap();
    for window in 1..6 {
        raw.send(&format!(r#"{{"t":"new_tab","id":{window},"window":{window}}}"#));
    }
    // The first waits for the app, which the lock holds up.
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(mac.server.remove(&phone.device_id).unwrap());
    drop(done);
    until("it is gone", || mac.server.shared.peers.len() == 0);
    assert!(mac.host.done.lock().unwrap().len() <= 1, "{:?}", mac.host.done.lock().unwrap());
}

/// An opener takes nothing that it was not given whole.
#[test]
fn an_opener_gets_through_anything() {
    let mut chance = Chance(99);
    let opened = |opener: &mut Opener, bytes: &[u8]| {
        let mut from = bytes;
        opener.message(|body| frame::read(&mut from, body)).is_ok()
    };
    for _ in 0..500 {
        let (_, mut opener) = super::channel::channel();
        opener.trust();
        let bytes: Vec<u8> = (0..chance.below(3000)).map(|_| chance.next() as u8).collect();
        assert!(!opened(&mut opener, &bytes));
    }
}
