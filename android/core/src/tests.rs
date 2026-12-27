//! The calls against a real server on this machine, as Kotlin makes them.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{fs, thread};

use nyx_remote::{Host, Kind, Layout, Notice, Options, Pane, Server, State, Tab, Window, Workspace, pairing_link};
use serde_json::{Value, json};

use crate::calls;

/// Longer than anything here takes.
const LONG: i64 = 20_000;

#[derive(Default)]
struct Fake {
    title: Mutex<String>,
    done: Mutex<Vec<String>>,
}

impl Host for Fake {
    fn workspace(&self) -> Result<Workspace, String> {
        let pane = Pane { id: 7, name: "agent".into(), kind: Kind::Agent, state: State::Waiting, detail: None, since: Some(1_800_000_000), question: Some("Go on? 🚀".into()), ask: None };
        let title = self.title.lock().unwrap().clone();
        let tab = Tab { id: 3, title, folder: None, branch: None, layout: Layout::Pane { pane: 7 }, panes: vec![pane] };
        Ok(Workspace { windows: vec![Window { id: 1, number: 1, tabs: vec![tab] }] })
    }

    fn new_tab(&self, window: u64) -> Result<(), String> {
        if window == 1 { Ok(()) } else { Err(format!("there is no window {window}")) }
    }

    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        self.done.lock().unwrap().push(format!("{text} into {pane}"));
        Ok(())
    }

    fn notice(&self, _: Notice) {}
}

struct Mac {
    server: Server,
    host: Arc<Fake>,
    folder: PathBuf,
}

impl Mac {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("nyx-core-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        let host = Arc::new(Fake::default());
        let options = Options { port: 0, store: folder.join("devices.json"), mac_name: "Studio".into(), nyx_version: "1.2.3".into() };
        let server = Server::start(options, host.clone()).unwrap();
        Self { server, host, folder }
    }

    fn addr(&self) -> String {
        format!("127.0.0.1:{}", self.server.port())
    }

    fn pair_with(&self, code: &str) -> Value {
        read(&calls::pair(&json!([self.addr()]).to_string(), code, "Pixel", LONG))
    }

    fn pair(&self) -> String {
        let paired = self.pair_with(&self.server.open_pairing().code);
        assert_eq!(paired["ok"], true, "{paired}");
        json!({ "device_id": paired["device_id"], "key": paired["key"] }).to_string()
    }

    fn session(&self) -> i64 {
        let answer = self.connect(&self.pair());
        answer["handle"].as_i64().unwrap_or_else(|| panic!("no handle in {answer}"))
    }

    fn connect(&self, credentials: &str) -> Value {
        read(&calls::connect(&self.addr(), credentials, "0.1.0", LONG))
    }
}

impl Drop for Mac {
    fn drop(&mut self) {
        self.server.stop();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn read(json: &str) -> Value {
    serde_json::from_str(json).unwrap()
}

fn kind(answer: &Value) -> &str {
    assert_eq!(answer["ok"], false, "{answer}");
    answer["error"]["kind"].as_str().unwrap()
}

fn event(handle: i64) -> Value {
    read(&calls::next_event(handle, LONG).expect("an event"))
}

#[test]
fn a_phone_is_paired_and_told_the_mac() {
    let mac = Mac::new();
    let paired = mac.pair_with(&mac.server.open_pairing().code);
    assert_eq!(paired["ok"], true);
    assert_eq!(paired["mac_name"], "Studio");
    assert_eq!(paired["addr"], mac.addr());
    assert_eq!(mac.server.devices()[0].id.to_string(), paired["device_id"]);
    assert_eq!(mac.server.devices()[0].name, "Pixel");
}

#[test]
fn what_goes_wrong_as_a_phone_is_paired_is_told_apart() {
    let mac = Mac::new();
    assert_eq!(kind(&mac.pair_with("ABCDEF")), "pairing_not_open");
    let code = mac.server.open_pairing().code;
    let other = if code == "ABCDEF" { "ABCDEG" } else { "ABCDEF" };
    assert_eq!(kind(&mac.pair_with(other)), "wrong_code");
    assert_eq!(kind(&read(&calls::pair("[]", &code, "Pixel", 100))), "not_answering");
    assert_eq!(kind(&read(&calls::pair("no list", &code, "Pixel", 100))), "other");
}

#[test]
fn the_workspace_comes_and_follows_its_changes() {
    let mac = Mac::new();
    *mac.host.title.lock().unwrap() = "one".into();
    let session = mac.session();
    assert_eq!(calls::next_event(session, 0), None);
    assert_eq!(read(&calls::request(session, r#"{"t":"watch"}"#, LONG)), json!({ "ok": true, "result": null }));

    let first = event(session);
    assert_eq!(first["t"], "workspace");
    let tab = &first["workspace"]["windows"][0]["tabs"][0];
    assert_eq!(tab["title"], "one");
    assert_eq!(tab["layout"], json!({ "type": "pane", "pane": 7 }));
    assert_eq!(tab["panes"][0]["question"], "Go on? 🚀");

    *mac.host.title.lock().unwrap() = "two".into();
    mac.server.changed();
    assert_eq!(event(session)["workspace"]["windows"][0]["tabs"][0]["title"], "two");
    calls::close(session);
}

#[test]
fn requests_reach_the_mac_and_its_no_comes_back() {
    let mac = Mac::new();
    let session = mac.session();
    assert_eq!(read(&calls::request(session, r#"{"t":"answer","pane":7,"text":"yes ✅"}"#, LONG))["ok"], true);
    assert_eq!(*mac.host.done.lock().unwrap(), ["yes ✅ into 7"]);
    let refused = read(&calls::request(session, r#"{"t":"new_tab","window":9}"#, LONG));
    assert_eq!(kind(&refused), "refused");
    assert_eq!(refused["error"]["text"], "there is no window 9");
    assert_eq!(kind(&read(&calls::request(session, r#"{"t":"dance"}"#, LONG))), "other");
    assert_eq!(kind(&read(&calls::request(session, "{", LONG))), "other");
    calls::close(session);
}

#[test]
fn a_phone_that_is_forgotten_has_to_be_paired_again() {
    let mac = Mac::new();
    let credentials = mac.pair();
    let session = mac.connect(&credentials)["handle"].as_i64().unwrap();
    assert_eq!(read(&calls::request(session, r#"{"t":"forget"}"#, LONG))["ok"], true);
    assert_eq!(event(session)["t"], "closed");
    calls::close(session);
    assert!(mac.server.devices().is_empty());
    assert_eq!(kind(&mac.connect(&credentials)), "unpaired");
}

#[test]
fn closing_wakes_whoever_waits() {
    let mac = Mac::new();
    let session = mac.session();
    let waiting = thread::spawn(move || event(session));
    thread::sleep(Duration::from_millis(50));
    let start = Instant::now();
    calls::close(session);
    assert_eq!(waiting.join().unwrap()["t"], "closed");
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_handle_that_is_not_open_does_no_harm() {
    let mac = Mac::new();
    let session = mac.session();
    calls::close(session);
    calls::close(session);
    for handle in [session, 0, -1, i64::MAX] {
        calls::close(handle);
        assert_eq!(kind(&read(&calls::request(handle, r#"{"t":"ping"}"#, LONG))), "closed");
        assert_eq!(event(handle)["t"], "closed");
    }
}

#[test]
fn a_stored_pairing_that_is_damaged_does_not_show_in_the_error() {
    let answer = calls::connect("127.0.0.1:1", r#"{"device_id":"00","key":"5ec2e7"}"#, "0.1.0", 100);
    assert_eq!(kind(&read(&answer)), "other");
    assert!(!answer.contains("5ec2e7"), "{answer}");
}

#[test]
fn a_link_is_taken_apart() {
    let link = pairing_link(&["studio.local".into(), "fd7a::1".into()], 47600, "K7MPQ2", "Zoë’s Mac");
    let read_link = read(&calls::parse_pairing_link(&link));
    assert_eq!(read_link, json!({ "ok": true, "addrs": ["studio.local:47600", "[fd7a::1]:47600"], "code": "K7MPQ2", "mac_name": "Zoë’s Mac" }));
    assert_eq!(kind(&read(&calls::parse_pairing_link("https://example.com"))), "other");
}

#[test]
fn a_panic_is_an_answer() {
    let answer = crate::answer::answer(|| panic!("the test wants it"));
    assert_eq!(kind(&read(&answer)), "other");
}
