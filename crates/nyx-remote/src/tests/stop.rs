//! Stopping the server, whatever goes on.

use std::net::TcpStream;
use std::time::{Duration, Instant};

use super::mac::{Folder, LONG, Mac, closed, times, title, until};
use super::raw::{Raw, gone, knock};
use crate::timing::Timing;
use crate::{ConnectError, Options, Request, Server};

/// Less than any time that a connection may take, and than `stop` waits.
const PROMPT: Duration = Duration::from_secs(5);

#[test]
fn stop_closes_everything_at_once() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let sessions = [mac.session(&phone), mac.session(&mac.pair("Other"))];
    assert!(sessions[0].request(Request::Watch, LONG).unwrap().ok);
    title(&sessions[0]);
    let mut stuck = Raw::greeted(&mac, &phone);
    assert!(stuck.ask(r#"{"t":"watch","id":2}"#).ok);
    for i in 0..4 {
        mac.change(&format!("{i}{}", "x".repeat(400_000)));
        title(&sessions[0]);
    }
    let mut stranger = knock(&mac);
    let addr = mac.addr();

    let started = Instant::now();
    mac.server.stop();
    assert!(started.elapsed() < PROMPT, "{:?}", started.elapsed());
    assert_eq!(mac.server.shared.threads.running(), 0);
    for session in &sessions {
        assert_eq!(closed(session), "the Mac closed the connection");
    }
    assert!(gone(&mut stranger));
    assert!(TcpStream::connect(&addr).is_err());
    assert_eq!(mac.connect(&phone).err(), Some(ConnectError::NotAnswering));
    // Again, and what the app may still call, does no harm.
    mac.server.stop();
    mac.server.changed();
    assert_eq!(mac.server.devices().len(), 2);
    mac.server.close_pairing();
}

#[test]
fn a_server_that_is_dropped_is_stopped() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    let addr = mac.addr();
    drop(mac);
    assert_eq!(closed(&session), "the Mac closed the connection");
    assert!(TcpStream::connect(addr).is_err());
}

#[test]
fn on_loopback_no_network_reaches_it() {
    let (mac, folder) = (Mac::new(), Folder::new());
    let options = Options { port: 0, store: folder.path().join("devices.json"), mac_name: "Studio".into(), nyx_version: "1".into() };
    let server = Server::start_on_loopback(options, mac.host.clone()).unwrap();
    assert!(TcpStream::connect(("127.0.0.1", server.port())).is_ok());
    // A server on every address answers here too.
    assert!(TcpStream::connect(("::1", server.port())).is_err());
}

/// The thread that stops the server may be the one the host waits for.
#[test]
fn stop_does_not_wait_forever_for_the_app() {
    let mac = Mac::with(Timing { stop: Duration::from_millis(80), ..times() });
    let session = mac.session(&mac.pair("Phone"));
    let hold = mac.host.hold.lock().unwrap();
    assert!(session.request(Request::Watch, LONG).unwrap().ok);
    until("the app is asked", || mac.host.asked() == 1);
    let started = Instant::now();
    mac.server.stop();
    assert!(started.elapsed() < PROMPT);
    // The others may take longer than it waited. This one cannot end yet.
    until("the others end", || mac.server.shared.threads.running() == 1);
    drop(hold);
    until("its thread ends too", || mac.server.shared.threads.running() == 0);
}
