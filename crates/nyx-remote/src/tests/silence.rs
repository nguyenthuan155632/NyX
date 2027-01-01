//! Peers that say nothing, or too little.

use std::io::{Read, Write};
use std::thread;
use std::time::{Duration, Instant};

use super::mac::{LONG, Mac, closed, times, until};
use super::raw::{Raw, ask, gone, knock, pipe};
use crate::client::connect_with;
use crate::preamble::Purpose;
use crate::timed::part;
use crate::timing::Timing;
use crate::{Request, Session};

const SHORT: Duration = Duration::from_millis(120);

/// How long the Mac kept `stream` open.
fn kept(mut stream: std::net::TcpStream, since: Instant) -> Duration {
    assert!(gone(&mut stream));
    since.elapsed()
}

#[test]
fn a_peer_that_says_nothing_is_dropped() {
    let mac = Mac::with(Timing { handshake: SHORT * 3, ..times() });
    mac.server.open_pairing();
    // Nothing at all, half a preamble, and no exchange after a whole one.
    let since = Instant::now();
    let silent = knock(&mac);
    let mut half = knock(&mac);
    half.write_all(b"NYX").unwrap();
    let mut pairs = knock(&mac);
    assert_eq!(ask(&mut pairs, &Purpose::Pair), 0);
    for stream in [silent, half, pairs] {
        assert!((SHORT..LONG).contains(&kept(stream, since)));
    }
}

#[test]
fn a_phone_that_stops_halfway_is_dropped() {
    // Paired by a Mac that has the time, however busy this machine is.
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let mac = Mac::at(mac.stop(), Timing { handshake: SHORT * 10, ..times() });
    // One that never proves who it is, and one that does and says no hello.
    let since = Instant::now();
    let mut stream = knock(&mac);
    assert_eq!(ask(&mut stream, &Purpose::Session(phone.device_id)), 0);
    let raw = Raw::connect(&mac, &phone);
    for stream in [stream, raw.stream] {
        assert!((SHORT * 5..LONG).contains(&kept(stream, since)));
    }
}

#[test]
fn a_byte_now_and_then_does_not_buy_time() {
    let mac = Mac::with(Timing { handshake: SHORT, ..times() });
    let since = Instant::now();
    let mut stream = knock(&mac);
    let preamble = Purpose::Session(super::raw::nobody()).preamble();
    let mut sent = 0;
    // 22 bytes would take four times as long as there is.
    for byte in preamble {
        if stream.write_all(&[byte]).is_err() {
            break;
        }
        sent += 1;
        thread::sleep(SHORT / 5);
        if since.elapsed() > SHORT * 2 {
            break;
        }
    }
    assert!(sent < 22);
    assert!(gone(&mut stream));
}

/// A phone that goes by other times than the Mac.
fn session(mac: &Mac, timing: &Timing) -> Session {
    connect_with(&mac.addr(), &mac.pair("Phone"), "0.1", &[], LONG, timing).unwrap()
}

#[test]
fn a_phone_that_goes_silent_is_dropped_and_so_is_a_mac() {
    let mac = Mac::with(Timing { silence: SHORT, ..times() });
    let quiet = session(&mac, &times());
    assert_eq!(closed(&quiet), "the Mac closed the connection");

    let mac = Mac::new();
    let quiet = session(&mac, &Timing { silence: SHORT, ..times() });
    assert_eq!(closed(&quiet), "the Mac went silent");
    until("the Mac notices", || !mac.server.devices()[0].connected);
}

#[test]
fn an_idle_phone_keeps_its_connection() {
    let silence = Duration::from_millis(600);
    let mac = Mac::with(Timing { silence, ..times() });
    let idle = session(&mac, &Timing { silence, ping: silence / 12, ..times() });
    assert_eq!(idle.next_event(silence * 2), None);
    assert!(idle.request(Request::Ping, LONG).unwrap().ok);
}

/// Closed with something unread, a connection takes back its last word.
#[test]
fn who_is_turned_away_has_time_to_hear_why() {
    let (mut near, mut far) = pipe();
    let end = thread::spawn(move || {
        far.write_all(b"no").unwrap();
        part(&far, LONG);
    });
    near.write_all(&[1; 50_000]).unwrap();
    let mut heard = Vec::new();
    near.read_to_end(&mut heard).unwrap();
    assert_eq!(heard, b"no");
    thread::sleep(SHORT / 4);
    assert!(!end.is_finished(), "it listens for as long as the other side is there");
    near.write_all(&[1; 50_000]).unwrap();
    drop(near);
    end.join().unwrap();

    // But not for longer than it was given.
    let (_near, far) = pipe();
    let since = Instant::now();
    part(&far, SHORT);
    assert!(since.elapsed() < LONG);
}
