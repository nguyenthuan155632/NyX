//! Unpairing a phone, from either end.

use super::mac::{LONG, Mac, closed, title};
use super::raw::{Raw, nobody};
use crate::{ConnectError, Notice, Request, RequestError};

#[test]
fn a_device_that_is_removed_is_cut_off_and_stays_out() {
    let mac = Mac::new();
    let (phone, other) = (mac.pair("Phone"), mac.pair("Other"));
    let sessions = [mac.session(&phone), mac.session(&phone)];
    let beside = mac.session(&other);
    assert!(sessions[0].request(Request::Watch, LONG).unwrap().ok);
    title(&sessions[0]);
    while !matches!(mac.notice(), Notice::PeersChanged) {}

    assert!(mac.server.remove(&phone.device_id).unwrap());
    for session in &sessions {
        assert_eq!(closed(session), "the Mac closed the connection");
        assert!(matches!(session.request(Request::Ping, LONG), Err(RequestError::Closed(_))));
    }
    assert_eq!(mac.connect(&phone).err(), Some(ConnectError::Unpaired));
    assert_eq!(mac.server.devices().iter().map(|device| device.id).collect::<Vec<_>>(), [other.device_id]);
    assert!(beside.request(Request::Ping, LONG).unwrap().ok);
    while !matches!(mac.notice(), Notice::DevicesChanged) {}

    assert!(!mac.server.remove(&phone.device_id).unwrap());
    assert!(!mac.server.remove(&nobody()).unwrap());
}

#[test]
fn a_phone_that_wants_to_be_forgotten_hears_that_it_is() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let (session, second) = (mac.session(&phone), mac.session(&phone));
    assert!(session.request(Request::Forget, LONG).unwrap().ok);
    assert!(mac.server.devices().is_empty());
    assert_eq!(closed(&session), "the Mac closed the connection");
    assert_eq!(closed(&second), "the Mac closed the connection");
    assert_eq!(mac.connect(&phone).err(), Some(ConnectError::Unpaired));
}

/// One that proved who it is, and is unpaired before it says hello.
#[test]
fn a_device_that_is_removed_while_it_connects_does_not_get_in() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let mut raw = Raw::connect(&mac, &phone);
    assert!(mac.server.remove(&phone.device_id).unwrap());
    raw.send(r#"{"t":"hello","id":1,"app":"raw","proto":1}"#);
    assert!(raw.receive().is_err());
}
