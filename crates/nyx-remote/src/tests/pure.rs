//! What needs no connection.

use serde_json::json;

use crate::wire::{self, Call, FromMac, Numbered};
use crate::{DeviceId, Event, Key, Kind, Layout, PairError, Pane, Reply, Request, State, Tab, Window, Workspace};
use crate::{address, code, limits, pairing_link, parse_pairing_link};

#[test]
fn a_code_has_six_letters_of_the_alphabet_and_no_two_are_alike() {
    assert_eq!(code::ALPHABET.len(), 31);
    assert!(!code::ALPHABET.contains(['0', 'O', '1', 'I', 'L']));
    let codes: std::collections::BTreeSet<String> = (0..500).map(|_| code::fresh()).collect();
    assert_eq!(codes.len(), 500);
    assert!(codes.iter().all(|code| code::normalize(code).as_ref() == Some(code)));
    // Every letter comes up: 3000 draws miss one of 31 once in 10^41 runs.
    assert!(code::ALPHABET.chars().all(|letter| codes.iter().any(|code| code.contains(letter))));
}

#[test]
fn a_code_may_be_typed_in_small_letters_and_with_spaces() {
    assert_eq!(code::normalize(" abc-2 3z\n").as_deref(), Some("ABC23Z"));
    for bad in ["", "ABC23", "ABC23ZZ", "ABC230", "ABCO23", "ABCI23", "ABC1L2", "ÀBC234", "ABC23é"] {
        assert_eq!(code::normalize(bad), None, "{bad}");
    }
}

#[test]
fn a_pairing_link_says_what_was_put_in() {
    let hosts = ["100.101.102.103", "studio.tail1234.ts.net", "192.168.1.20", "fd7a:115c:a1e0::1"].map(String::from);
    let plain = pairing_link(&hosts[..3], 7117, "ABC23Z", "Studio");
    assert_eq!(plain, "nyx://pair?h=100.101.102.103,studio.tail1234.ts.net,192.168.1.20&p=7117&c=ABC23Z&n=Studio");
    for name in ["Studio", "Thu's Mac & co. = 100% ?#/+", "Máy của tôi 🖥", "", "a,b;c", "%41"] {
        let link = pairing_link(&hosts, 65535, "ABC23Z", name);
        assert!(link.is_ascii() && !link.contains(' '), "{link}");
        let read = parse_pairing_link(&link).unwrap();
        assert_eq!((read.hosts.as_slice(), read.port, read.code.as_str(), read.mac_name.as_str()), (&hosts[..], 65535, "ABC23Z", name));
        assert_eq!(read.addrs()[0], "100.101.102.103:65535");
        assert_eq!(read.addrs()[3], "[fd7a:115c:a1e0::1]:65535");
    }
}

#[test]
fn a_link_is_read_with_parts_from_later_and_not_without_what_it_needs() {
    let read = parse_pairing_link("NYX://Pair?x=1&c=abc-23z&p=80&h=mac.local&n=A%20B&y").unwrap();
    assert_eq!((read.hosts, read.port, read.code, read.mac_name), (vec!["mac.local".to_owned()], 80, "ABC23Z".into(), "A B".into()));
    let bad = [
        "",
        "https://example.com/pair?h=a&p=1&c=ABC23Z",
        "nyx://pair",
        "nyx://pair?p=1&c=ABC23Z",
        "nyx://pair?h=,&p=1&c=ABC23Z",
        "nyx://pair?h=a&c=ABC23Z",
        "nyx://pair?h=a&p=0&c=ABC23Z",
        "nyx://pair?h=a&p=65536&c=ABC23Z",
        "nyx://pair?h=a&p=1",
        "nyx://pair?h=a&p=1&c=ABC230",
        "nyx://pair?h=a&p=1&c=ABC23Z&n=%4",
        "nyx://pair?h=a&p=1&c=ABC23Z&n=%zz",
        "nyx://pair?h=a&p=1&c=ABC23Z&n=%ff",
        "nyx://pairé?h=a",
    ];
    for link in bad {
        assert!(parse_pairing_link(link).is_err(), "{link}");
    }
}

#[test]
fn only_private_addresses_are_let_in() {
    let private = [
        "127.0.0.1", "127.8.8.8", "10.0.0.1", "10.255.255.255", "172.16.0.1", "172.31.255.255", "192.168.0.1", "169.254.7.7",
        "100.64.0.1", "100.127.255.255", "::1", "fe80::1", "febf::1", "fc00::1", "fd7a:115c:a1e0::1", "::ffff:192.168.1.2", "::ffff:100.100.1.1",
    ];
    let public = [
        "8.8.8.8", "0.0.0.0", "11.0.0.1", "9.255.255.255", "172.15.255.255", "172.32.0.1", "192.167.1.1", "192.169.0.1", "169.253.1.1",
        "100.63.255.255", "100.128.0.1", "255.255.255.255", "224.0.0.1", "::", "2001:4860:4860::8888", "fec0::1", "fe00::1", "fbff::1", "ff02::1", "::ffff:8.8.8.8",
    ];
    for ip in private {
        assert!(address::private(ip.parse().unwrap()), "{ip}");
    }
    for ip in public {
        assert!(!address::private(ip.parse().unwrap()), "{ip}");
    }
}

/// What the app on the phone reads, name by name.
#[test]
fn the_workspace_is_written_as_the_phone_reads_it() {
    let pane = |id, name: &str, kind, state| Pane { id, name: name.into(), kind, state, detail: None, since: None, question: None, ask: None, info: None };
    let agent = Pane { detail: Some("Editing src/main.rs".into()), since: Some(1_790_000_000), question: Some("Run the tests?".into()), ..pane(11, "agent", Kind::Agent, State::Waiting) };
    let layout = Layout::Split {
        vertical: true,
        ratio: 0.3,
        first: Box::new(Layout::Pane { pane: 11 }),
        second: Box::new(Layout::Split { vertical: false, ratio: 0.5, first: Box::new(Layout::Pane { pane: 12 }), second: Box::new(Layout::Pane { pane: 13 }) }),
    };
    let panes = vec![agent, pane(12, "zsh", Kind::Shell, State::Idle), pane(13, "cargo", Kind::Command, State::Failed)];
    let tab = Tab { id: 2, title: "shop".into(), named: false, folder: Some("/src/shop".into()), branch: None, layout, panes };
    let workspace = Workspace { windows: vec![Window { id: 1, number: 1, tabs: vec![tab] }] };

    let fixture = r#"{"t":"workspace","workspace":{"windows":[{"id":1,"number":1,"tabs":[{"id":2,"title":"shop","folder":"/src/shop","branch":null,
        "layout":{"type":"split","vertical":true,"ratio":0.3,"first":{"type":"pane","pane":11},
            "second":{"type":"split","vertical":false,"ratio":0.5,"first":{"type":"pane","pane":12},"second":{"type":"pane","pane":13}}},
        "panes":[
            {"id":11,"name":"agent","kind":"Agent","state":"Waiting","detail":"Editing src/main.rs","since":1790000000,"question":"Run the tests?"},
            {"id":12,"name":"zsh","kind":"Shell","state":"Idle","detail":null,"since":null,"question":null},
            {"id":13,"name":"cargo","kind":"Command","state":"Failed","detail":null,"since":null,"question":null}]}]}]}}"#;
    let push = FromMac::Workspace { workspace: workspace.clone() };
    // As text, not as values: `ratio` is written as short as it is here.
    let text: String = fixture.lines().map(str::trim_start).collect();
    assert_eq!(String::from_utf8(wire::bytes(&push)).unwrap(), text);
    assert_eq!(serde_json::from_str::<FromMac>(fixture).unwrap(), push);
    assert_eq!(serde_json::to_string(&Event::Workspace { workspace }).unwrap(), text);

    let kinds = [Kind::Shell, Kind::Command, Kind::Agent, Kind::Web, Kind::Editor];
    assert_eq!(json!(kinds), json!(["Shell", "Command", "Agent", "Web", "Editor"]));
    let states = [State::Idle, State::Running, State::Working, State::Waiting, State::Finished, State::Failed];
    assert_eq!(json!(states), json!(["Idle", "Running", "Working", "Waiting", "Finished", "Failed"]));
}

#[test]
fn requests_and_replies_are_written_as_the_document_says() {
    let sent = |request: &Request| serde_json::to_value(Call { id: 4, request }).unwrap();
    let all = [
        (Request::Hello { app: "1.0".into(), proto: 1, knows: vec![] }, json!({"t": "hello", "id": 4, "app": "1.0", "proto": 1})),
        (Request::Hello { app: "1.0".into(), proto: 1, knows: vec!["agent_notes".into()] }, json!({"t": "hello", "id": 4, "app": "1.0", "proto": 1, "knows": ["agent_notes"]})),
        (Request::Ping, json!({"t": "ping", "id": 4})),
        (Request::Watch, json!({"t": "watch", "id": 4})),
        (Request::NewTab { window: 9 }, json!({"t": "new_tab", "id": 4, "window": 9})),
        (Request::Answer { pane: 9, text: "yes".into() }, json!({"t": "answer", "id": 4, "pane": 9, "text": "yes"})),
        (Request::Forget, json!({"t": "forget", "id": 4})),
    ];
    for (request, written) in all {
        assert_eq!(sent(&request), written);
        assert_eq!(wire::read_call(written.to_string().as_bytes()), Some((4, Ok(request))));
    }
    let reply = |outcome: Result<serde_json::Value, String>| serde_json::to_value(FromMac::Reply(Numbered { id: 4, reply: Reply::from(outcome) })).unwrap();
    assert_eq!(reply(Ok(json!("pong"))), json!({"t": "reply", "id": 4, "ok": true, "result": "pong"}));
    assert_eq!(reply(Ok(json!(null))), json!({"t": "reply", "id": 4, "ok": true}));
    assert_eq!(reply(Err("no".into())), json!({"t": "reply", "id": 4, "ok": false, "error": "no"}));
}

#[test]
fn what_is_not_known_is_told_apart_from_what_is_no_request() {
    let read = |text: &str| wire::read_call(text.as_bytes());
    let (id, unknown) = read(r#"{"t":"read_terminal","id":18446744073709551615,"pane":3}"#).unwrap();
    assert_eq!(id, u64::MAX);
    assert!(unknown.unwrap_err().contains("read_terminal"));
    assert!(read(r#"{"t":"new_tab","id":5}"#).unwrap().1.unwrap_err().contains("window"));
    assert_eq!(read(r#"{"t":"new_tab","id":5,"window":1,"more":[1]}"#).unwrap().1, Ok(Request::NewTab { window: 1 }));
    for bad in ["", "[]", "7", r#"{"t":"ping"}"#, r#"{"id":1}"#, r#"{"t":"ping","id":-1}"#, r#"{"t":"ping","id":"1"}"#] {
        assert_eq!(read(bad), None, "{bad}");
    }
    let later = r#"{"t":"terminal","pane":3,"rows":[]}"#;
    assert_eq!(serde_json::from_str::<FromMac>(later).unwrap(), FromMac::Unknown);
}

#[test]
fn errors_and_ids_are_json_for_the_app() {
    assert_eq!(json!(PairError::WrongCode), json!({"kind": "wrong_code"}));
    assert_eq!(json!(PairError::Other("full".into())), json!({"kind": "other", "text": "full"}));
    let id = DeviceId([0xab; 16]);
    assert_eq!(json!(id), json!("ab".repeat(16)));
    assert_eq!("AB".repeat(16).parse(), Ok(id));
    for bad in ["", "ab", &"zz".repeat(16), &"é".repeat(16)] {
        assert!(bad.parse::<DeviceId>().is_err(), "{bad}");
    }
    let key = Key([0x5c; 32]);
    assert_eq!(serde_json::from_value::<Key>(json!(key)).unwrap(), key);
    assert!(!format!("{key:?}").contains("5c"));
}

#[test]
fn a_name_is_one_short_line() {
    assert_eq!(limits::name("  Pixel\n9\u{1b}[31m ", "Phone"), "Pixel 9[31m");
    assert_eq!(limits::name(" \u{7}\n", "Phone"), "Phone");
    assert_eq!(limits::name(&"é".repeat(200), "Phone").chars().count(), limits::MAX_NAME);
}

#[test]
fn what_is_said_of_a_bad_request_is_short() {
    let long = "x".repeat(1024 * 1024);
    for text in [format!(r#"{{"id":4,"t":"{long}"}}"#), format!(r#"{{"id":4,"t":"term_key","pane":7,"key":"{long}"}}"#), format!(r#"{{"id":4,"t":"git_status","repo":7,"{long}":1}}"#)] {
        let why = wire::read_call(text.as_bytes()).unwrap().1.unwrap_err();
        assert!(why.len() < 10_000, "{} bytes", why.len());
    }
}
