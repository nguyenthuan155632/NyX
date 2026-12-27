//! Who is let in, and how many.

use std::io::Write;

use super::mac::{LONG, Mac, closed, until};
use super::raw::{gone, knock, pipe, status};
use crate::limits::{MAX_PEERS, MAX_PER_DEVICE, MAX_STRANGERS};
use crate::preamble::Purpose;
use crate::server::welcome;
use crate::{ConnectError, PairError, Request, Session};

#[test]
fn a_peer_from_a_public_address_is_dropped_unheard() {
    let mac = Mac::new();
    let answered = |from: &str| {
        let (mut near, far) = pipe();
        near.set_read_timeout(Some(LONG)).unwrap();
        near.write_all(&Purpose::Pair.preamble()).unwrap();
        welcome(&mac.server.shared, far, from.parse().unwrap());
        !gone(&mut near)
    };
    for from in ["8.8.8.8:4000", "100.128.0.1:4000", "[2001:4860:4860::8888]:4000", "[::ffff:8.8.8.8]:4000"] {
        assert!(!answered(from), "{from}");
    }
    for from in ["100.100.1.2:4000", "[::ffff:192.168.1.7]:4000", "[fd7a:115c:a1e0::1]:4000"] {
        assert!(answered(from), "{from}");
    }
}

#[test]
fn only_so_many_strangers_are_let_in() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let session = mac.session(&phone);
    until("the one that paired is gone", || mac.server.shared.peers.len() == 1);
    let mut strangers: Vec<_> = (0..MAX_STRANGERS).map(|_| knock(&mac)).collect();
    let mut one_more = knock(&mac);
    assert_eq!(status(&mut one_more), 3);
    assert!(gone(&mut one_more));
    let code = mac.server.open_pairing().code;
    assert_eq!(mac.try_code(&code, "Other"), Err(PairError::Busy));
    assert_eq!(mac.connect(&phone).err(), Some(ConnectError::Busy));
    // Who is known already notices nothing, and one that goes makes room.
    assert!(session.request(Request::Ping, LONG).unwrap().ok);
    strangers.pop();
    until("there is room", || mac.connect(&phone).is_ok());
}

#[test]
fn only_so_many_connections_are_let_in() {
    let mac = Mac::new();
    let phones: Vec<_> = (0..MAX_PEERS.div_ceil(MAX_PER_DEVICE)).map(|i| mac.pair(&format!("Phone {i}"))).collect();
    until("the ones that paired are gone", || mac.server.shared.peers.len() == 0);
    let sessions: Vec<Session> = (0..MAX_PEERS).map(|i| mac.session(&phones[i % phones.len()])).collect();
    assert_eq!(mac.connect(&phones[0]).err(), Some(ConnectError::Busy));
    assert!(sessions.iter().all(|session| session.request(Request::Ping, LONG).unwrap().ok));
    drop(sessions);
    until("there is room", || mac.connect(&phones[0]).is_ok());
}

#[test]
fn a_phone_that_comes_back_too_often_loses_its_oldest_connection() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let mut sessions: Vec<Session> = (0..=MAX_PER_DEVICE).map(|_| mac.session(&phone)).collect();
    let oldest = sessions.remove(0);
    assert_eq!(closed(&oldest), "the Mac closed the connection");
    assert!(sessions.iter().all(|session| session.request(Request::Ping, LONG).unwrap().ok));
}
