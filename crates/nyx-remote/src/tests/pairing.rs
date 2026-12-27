//! Pairing, and what keeps a code from being tried out.

use std::collections::BTreeSet;
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use super::mac::{Folder, LONG, Mac, times};
use super::raw::{ask, gone, knock};
use crate::preamble::Purpose;
use crate::timing::{Timing, Wall};
use crate::{ConnectError, Notice, PairError, Session, pair};

/// A code that is well formed and not `code`.
fn wrong(code: &str) -> String {
    let last = if code.ends_with('A') { "B" } else { "A" };
    format!("{}{last}", &code[..5])
}

#[test]
fn the_right_code_pairs_a_phone() {
    let mac = Mac::new();
    let pairing = mac.server.open_pairing();
    let typed = format!(" {}-{}", &pairing.code[..3], &pairing.code[3..]).to_lowercase();
    let paired = mac.try_code(&typed, " Pixel\n9 ").unwrap();
    assert_eq!((paired.mac_name.as_str(), paired.addr), ("Studio", mac.addr()));

    // The code is used up, and there is another for the next phone.
    assert_eq!(mac.notice(), Notice::CodeChanged);
    let next = mac.server.pairing().unwrap();
    assert_ne!(next.code, pairing.code);
    assert_eq!(mac.try_code(&pairing.code, "Another"), Err(PairError::WrongCode));

    let devices = mac.server.devices();
    assert_eq!(devices.len(), 1);
    assert_eq!((devices[0].id, devices[0].name.as_str(), devices[0].connected), (paired.device_id, "Pixel 9", false));
    assert_eq!(devices[0].paired_at, SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000));
    assert_eq!(mac.notice(), Notice::Paired { device: devices[0].clone() });
    assert_eq!(mac.notice(), Notice::DevicesChanged);
}

#[test]
fn every_phone_gets_a_key_of_its_own() {
    let mac = Mac::new();
    let (one, two) = (mac.pair("One"), mac.pair("Two"));
    assert_ne!(one.device_id, two.device_id);
    assert_ne!(one.key, two.key);
    assert_eq!(mac.server.devices().iter().map(|device| device.name.as_str()).collect::<Vec<_>>(), ["One", "Two"]);
}

#[test]
fn the_third_wrong_try_voids_the_code() {
    let mac = Mac::new();
    let code = mac.server.open_pairing().code;
    for _ in 0..2 {
        assert_eq!(mac.try_code(&wrong(&code), "Phone"), Err(PairError::WrongCode));
        assert_eq!(mac.server.pairing().unwrap().code, code);
    }
    assert!(mac.quiet());
    assert_eq!(mac.try_code(&wrong(&code), "Phone"), Err(PairError::WrongCode));
    assert_eq!(mac.notice(), Notice::CodeChanged);
    let next = mac.server.pairing().unwrap().code;
    assert_ne!(next, code);
    assert_eq!(mac.try_code(&code, "Phone"), Err(PairError::WrongCode));
    assert!(mac.server.devices().is_empty());
    // That was a try at the new code too, and this one is right.
    assert!(mac.try_code(&next, "Phone").is_ok());
}

#[test]
fn what_is_no_code_costs_no_try() {
    let mac = Mac::new();
    let code = mac.server.open_pairing().code;
    for _ in 0..5 {
        assert_eq!(mac.try_code("O0IL11", "Phone"), Err(PairError::WrongCode));
    }
    assert_eq!(mac.server.pairing().unwrap().code, code);
}

#[test]
fn garbage_in_place_of_the_exchange_is_a_wrong_try() {
    let mac = Mac::new();
    let code = mac.server.open_pairing().code;
    for _ in 0..3 {
        let mut stream = knock(&mac);
        assert_eq!(ask(&mut stream, &Purpose::Pair), 0);
        stream.write_all(&[0, 3, 1, 2, 3]).unwrap();
        let mut answer = Vec::new();
        std::io::Read::read_to_end(&mut stream, &mut answer).unwrap();
        // The Mac's half, which says nothing of the code, and the refusal.
        assert_eq!((answer.len(), &answer[..2], &answer[35..]), (37, &[0, 33][..], &[0, 0][..]));
    }
    assert_ne!(mac.server.pairing().unwrap().code, code);
}

#[test]
fn nobody_pairs_while_pairing_is_not_open() {
    let mac = Mac::new();
    assert_eq!(mac.server.pairing(), None);
    assert_eq!(mac.try_code("ABC234", "Phone"), Err(PairError::PairingNotOpen));
    let code = mac.server.open_pairing().code;
    mac.server.close_pairing();
    assert_eq!(mac.server.pairing(), None);
    assert_eq!(mac.try_code(&code, "Phone"), Err(PairError::PairingNotOpen));
    assert_ne!(mac.server.open_pairing().code, code);
    assert!(mac.quiet());
}

#[test]
fn a_code_that_goes_while_a_phone_is_at_it_is_wrong() {
    let mac = Mac::new();
    let code = mac.server.open_pairing().code;
    let mut stream = knock(&mac);
    assert_eq!(ask(&mut stream, &Purpose::Pair), 0);
    let (exchange, ours) = crate::spake::phone(&code);
    crate::frame::write(&mut stream, &ours).unwrap();
    let mut theirs = Vec::new();
    crate::frame::read(&mut stream, &mut theirs).unwrap();
    mac.server.close_pairing();
    mac.server.open_pairing();
    let key = exchange.key(&theirs).unwrap();
    let failure = crate::noise::call(&mut stream, &key, &Purpose::Pair.preamble()).err();
    assert!(matches!(failure, Some(crate::noise::Failure::Key)));
    assert!(gone(&mut stream));
    assert!(mac.server.devices().is_empty());
}

#[test]
fn the_code_changes_every_two_minutes() {
    let mac = Mac::with(Timing { code: Timing::default().code, ..times() });
    let first = mac.server.open_pairing();
    assert_eq!(first.expires, SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_120));
    mac.clock.forward(119);
    assert_eq!(mac.server.open_pairing(), first);
    assert_eq!(mac.server.pairing(), Some(first.clone()));
    assert!(mac.quiet());
    mac.clock.forward(1);
    let second = mac.server.pairing().unwrap();
    assert_ne!(second.code, first.code);
    assert_eq!(second.expires, SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_240));
    assert_eq!(mac.notice(), Notice::CodeChanged);
    // A phone that comes with the old one is too late, also when nobody
    // looked since.
    mac.clock.forward(500);
    assert_eq!(mac.try_code(&second.code, "Phone"), Err(PairError::WrongCode));
    assert_eq!(mac.notice(), Notice::CodeChanged);
    // A clock that is set back does not make a code last longer.
    let third = mac.server.pairing().unwrap();
    mac.clock.back(3600);
    assert_ne!(mac.server.pairing().unwrap().code, third.code);
}

#[test]
fn the_app_hears_of_a_new_code_without_asking() {
    let timing = Timing { clock: Arc::new(Wall), code: Duration::from_millis(40), ..times() };
    let clock = Mac::new().clock.clone();
    let mac = Mac::ticking(Folder::new(), timing, clock);
    let mut codes = BTreeSet::from([mac.server.open_pairing().code]);
    for _ in 0..3 {
        assert_eq!(mac.notice(), Notice::CodeChanged);
        codes.insert(mac.server.pairing().unwrap().code);
    }
    assert!(codes.len() >= 3, "{codes:?}");
    mac.server.close_pairing();
}

#[test]
fn a_phone_is_not_paired_when_the_mac_cannot_save_it() {
    let mac = Mac::new();
    std::fs::write(mac.folder.path().join("remote"), "in the way of the folder").unwrap();
    let code = mac.server.open_pairing().code;
    assert!(matches!(mac.try_code(&code, "Phone"), Err(PairError::Other(why)) if why.contains("could not save")));
    assert!(mac.server.devices().is_empty());
}

#[test]
fn the_first_address_that_answers_is_the_one() {
    let mac = Mac::new();
    let code = mac.server.open_pairing().code;
    // Nothing listens at the first any more, and the second is no address.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    let addrs = [free.clone(), "no address".into(), format!("localhost:{}", mac.server.port())];
    let paired = pair(&addrs, &code, "Phone", LONG).unwrap();
    assert_eq!(paired.addr, addrs[2]);
    assert_eq!(pair(&addrs[..2], "ABC234", "Phone", LONG), Err(PairError::NotAnswering));
    assert_eq!(pair(&[], "ABC234", "Phone", LONG), Err(PairError::NotAnswering));
    assert_eq!(Session::connect(&free, &paired.credentials(), "0.1", LONG).err(), Some(ConnectError::NotAnswering));
}

#[test]
fn something_else_that_listens_does_not_hold_up_a_phone() {
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = silent.local_addr().unwrap().to_string();
    let started = std::time::Instant::now();
    assert_eq!(pair(&[addr], "ABC234", "Phone", Duration::from_millis(100)), Err(PairError::NotAnswering));
    assert!(started.elapsed() < LONG / 4);
}
