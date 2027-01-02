//! The calls against a real server on this machine, as Kotlin makes them.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{fs, thread};

use nyx_remote::{
    AgentAnswer, AgentChange, AgentGone, AgentItem, AgentStatus, AgentStep, AgentView, CloseAnswer, Closing, Host, Kind, Layout, LookAct, LookOffer, LookTarget, Mime, Notice, Options, Pane, Picture, Server, Shot, Size, State,
    StepDetail, Tab, TermGone, TermHistory, TermInput, TermLine, TermRun, TermPicture, TermScreen, TermStatus, Upload, Window, Workspace, feature, pairing_link,
};
use serde_json::{Value, json};

use crate::calls;

mod look;
mod taps;
mod upload;

/// Longer than anything here takes.
const LONG: i64 = 20_000;

#[derive(Default)]
struct Fake {
    title: Mutex<String>,
    done: Mutex<Vec<String>>,
    /// The lines of the terminal of pane 7, which has no other.
    lines: Mutex<Vec<String>>,
    /// Why no picture can be taken.
    dark: Mutex<Option<String>>,
    /// How large each picture was that a phone sent.
    sent: Mutex<Vec<usize>>,
}

impl Fake {
    fn did(&self, what: String) -> Result<(), String> {
        self.done.lock().unwrap().push(what);
        Ok(())
    }
}

fn line(text: &str) -> TermLine {
    TermLine { runs: vec![TermRun { text: text.into(), ..TermRun::default() }], wrapped: false }
}

/// A picture that begins above the lines it comes with.
fn inlaid() -> TermPicture {
    TermPicture { id: "9f3c".into(), row: -1, col: 3, rows: 4, cols: 9, width: 320, height: 200, ..TermPicture::default() }
}

impl Host for Fake {
    fn workspace(&self) -> Result<Workspace, String> {
        let pane = Pane { id: 7, name: "agent".into(), kind: Kind::Agent, state: State::Waiting, detail: None, since: Some(1_800_000_000), question: Some("Go on? 🚀".into()), ask: None, info: None };
        let title = self.title.lock().unwrap().clone();
        let tab = Tab { id: 3, title, named: false, folder: None, branch: None, layout: Layout::Pane { pane: 7 }, panes: vec![pane] };
        Ok(Workspace { windows: vec![Window { id: 1, number: 1, tabs: vec![tab] }] })
    }

    fn new_tab(&self, window: u64) -> Result<(), String> {
        if window == 1 { Ok(()) } else { Err(format!("there is no window {window}")) }
    }

    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        self.done.lock().unwrap().push(format!("{text} into {pane}"));
        Ok(())
    }

    fn features(&self) -> &'static [&'static str] {
        &[feature::TERM, feature::AGENT, feature::LOOK, feature::UPLOAD, feature::UPLOAD_FILES]
    }

    fn term_screen(&self, pane: u64) -> Result<TermScreen, TermGone> {
        let lines = self.lines.lock().unwrap();
        if pane != 7 {
            return Err(TermGone::Closed);
        }
        Ok(TermScreen { cols: 80, rows: 24, lines: lines.iter().map(|text| line(text)).collect(), revision: lines.len() as u64 + 1, pictures: vec![inlaid()], ..TermScreen::default() })
    }

    fn term_picture(&self, _: u64, picture: &str, max: u32) -> Result<Picture, String> {
        if picture == "9f3c" { Ok(Picture { mime: Mime::Png, data: vec![1, 2, 3], width: max, height: 1 }) } else { Err("this picture is not in the terminal any more".into()) }
    }

    fn term_history(&self, _: u64, before: u64, count: u32) -> Result<TermHistory, String> {
        let range = TermHistory::range(before, count, 0..100);
        Ok(TermHistory { first: range.start, lines: range.map(|n| line(&n.to_string())).collect(), pictures: vec![inlaid()], ..TermHistory::default() })
    }

    fn term_input(&self, _: u64, input: TermInput) -> Result<(), String> {
        if let TermInput::Type(text) = &input {
            self.lines.lock().unwrap().push(text.clone());
        }
        self.did(format!("{input:?}"))
    }

    fn pane_close(&self, _: u64, force: bool, listed: Option<&str>) -> Result<Closing<CloseAnswer>, String> {
        let now = "5f0c";
        if force && listed.is_none_or(|listed| listed == now) {
            return Ok(CloseAnswer::Closed.into());
        }
        Ok(Closing { answer: CloseAnswer::Running { command: Some("pnpm dev".into()) }, listed: Some(now.into()) })
    }

    fn agent_view(&self, _: u64) -> Result<AgentView, AgentGone> {
        let step = AgentStep { id: "s1".into(), title: "Edited a.rs".into(), ..AgentStep::default() };
        Ok(AgentView { status: AgentStatus::Working { activity: None }, items: vec![AgentItem::Step(step)], ..AgentView::default() })
    }

    fn agent_detail(&self, _: u64, item: &str) -> Result<StepDetail, String> {
        Ok(StepDetail::Output { text: format!("of {item}") })
    }

    fn agent_picture(&self, _: u64, item: &str, picture: &str, max: u32) -> Result<Picture, String> {
        if picture == "gone" { Err(format!("there is no such picture in {item}")) } else { Ok(Picture { mime: Mime::Png, data: vec![1, 2, 3], width: max, height: 1 }) }
    }

    fn agent_answer(&self, _: u64, ask: &str, answer: AgentAnswer) -> Result<(), String> {
        if ask == "old" { Err("the agent asks something else now".into()) } else { self.did(format!("{answer:?} {ask}")) }
    }

    fn upload_store(&self, upload: Upload) -> Result<String, String> {
        if upload.name.as_deref() == Some("no") {
            return Err("Phones may not send pictures".into());
        }
        let mut sent = self.sent.lock().unwrap();
        sent.push(upload.data.len());
        Ok(format!("file-{}", sent.len()))
    }

    fn agent_reply_with(&self, pane: u64, text: &str, files: &[String]) -> Result<(), String> {
        self.did(format!("{text:?} with {} into {pane}", files.join(" and ")))
    }

    fn term_paste_file(&self, pane: u64, file: &str) -> Result<(), String> {
        if file == "gone" { Err("this picture is not kept any more: send it again".into()) } else { self.did(format!("{file} into {pane}")) }
    }

    fn look_targets(&self) -> Result<Vec<LookOffer>, String> {
        Ok(vec![LookOffer::Pane { id: 7, title: "Shop".into(), kind: "web".into(), url: None }, LookOffer::Screen { id: 1, name: "Built-in".into(), width: 3024, height: 1964 }])
    }

    fn look_shot(&self, _: LookTarget, max: u32) -> Result<Shot, String> {
        if let Some(why) = self.dark.lock().unwrap().clone() {
            return Err(why);
        }
        // Another picture for each thing that was done.
        let done = self.done.lock().unwrap().len() as u8;
        Ok(Shot { mime: Mime::Jpeg, data: vec![1, 2, done], width: max, height: 1, taken: 0, of: Size { width: 3024, height: 1964 } })
    }

    fn look_act(&self, target: LookTarget, act: LookAct) -> Result<(), String> {
        if target.id == 7 { self.did(format!("{act:?}")) } else { Err("a screen can only be looked at".into()) }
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

/// The first event that is as it should be. One that says again what the reply
/// to opening had may come before.
fn event_where(session: i64, right: impl Fn(&Value) -> bool) -> Value {
    (0..5).map(|_| event(session)).find(right).expect("the event")
}

/// What the Mac answers, which has to be yes.
fn result(session: i64, request: Value) -> Value {
    let mut answer = read(&calls::request(session, &request.to_string(), LONG));
    assert_eq!(answer["ok"], true, "{request}: {answer}");
    answer["result"].take()
}

#[test]
fn the_app_hears_what_else_the_mac_has() {
    let mac = Mac::new();
    let answer = mac.connect(&mac.pair());
    assert_eq!(answer["features"], json!(["term", "agent", "look", "upload", "upload_files"]));
    assert_eq!((&answer["limits"]["picture"], &answer["limits"]["file"]), (&json!(12 << 20), &json!(32 << 20)));
    calls::close(answer["handle"].as_i64().unwrap());
}

#[test]
fn a_terminal_is_opened_typed_into_and_ends() {
    let mac = Mac::new();
    mac.host.lines.lock().unwrap().push("one".into());
    let session = mac.session();
    let screen = result(session, json!({ "t": "term_open", "pane": 7 }));
    assert_eq!(screen["cols"], 80);
    assert_eq!(screen["lines"], json!([{ "runs": [{ "text": "one" }] }]));

    result(session, json!({ "t": "term_type", "pane": 7, "text": "Tiếng Việt 🚀" }));
    result(session, json!({ "t": "term_key", "pane": 7, "key": "c", "ctrl": true }));
    result(session, json!({ "t": "term_paste", "pane": 7, "text": "a\nb" }));
    let done = mac.host.done.lock().unwrap().clone();
    assert_eq!(done[0], r#"Type("Tiếng Việt 🚀")"#);
    assert_eq!(done[1], "Key { key: Character('c'), ctrl: true, alt: false, shift: false }");
    assert_eq!(done[2], r#"Paste("a\nb")"#);

    // Only the line that is new goes over the wire, but the app is given all.
    mac.server.term_changed(7);
    let changed = event_where(session, |event| event["t"] == "term" && event["screen"]["lines"].as_array().is_some_and(|lines| lines.len() == 2));
    assert_eq!(changed["pane"], 7);

    let history = result(session, json!({ "t": "term_history", "pane": 7, "before": 50, "count": 2 }));
    assert_eq!(history["first"], 48);
    assert_eq!(history["lines"], json!([{ "runs": [{ "text": "48" }] }, { "runs": [{ "text": "49" }] }]));

    let picture = json!([{ "id": "9f3c", "row": -1, "col": 3, "rows": 4, "cols": 9, "width": 320, "height": 200 }]);
    assert_eq!((&screen["pictures"], &changed["screen"]["pictures"], &history["pictures"]), (&picture, &picture, &picture));
    let shot = result(session, json!({ "t": "term_picture", "pane": 7, "picture": "9f3c", "max": 128 }));
    assert_eq!(shot, json!({ "mime": "image/png", "data": "AQID", "width": 128, "height": 1 }));
    assert_eq!(result(session, json!({ "t": "pane_close", "pane": 7, "force": false })), json!({ "type": "running", "command": "pnpm dev", "listed": "5f0c" }));
    assert_eq!(result(session, json!({ "t": "pane_close", "pane": 7, "force": true, "listed": "0000" }))["type"], "running");
    assert_eq!(result(session, json!({ "t": "pane_close", "pane": 7, "force": true, "listed": "5f0c" })), json!({ "type": "closed" }));
    assert_eq!(result(session, json!({ "t": "pane_close", "pane": 7, "force": true })), json!({ "type": "closed" }));
    assert_eq!(kind(&read(&calls::request(session, r#"{"t":"term_open","pane":9}"#, LONG))), "refused");

    mac.server.term_gone(7, TermStatus::Closed);
    let ended = event_where(session, |event| event["t"] == "term_status");
    assert_eq!(ended["status"], json!({ "type": "closed" }));
    calls::close(session);
}

#[test]
fn a_conversation_is_opened_followed_and_answered() {
    let mac = Mac::new();
    let session = mac.session();
    let view = result(session, json!({ "t": "agent_open", "pane": 7 }));
    assert_eq!(view["status"], json!({ "type": "working" }));
    assert_eq!(view["items"][0], json!({ "type": "step", "id": "s1", "kind": "Other", "title": "Edited a.rs" }));

    let news = AgentItem::Message { id: "m1".into(), markdown: "**Done**".into() };
    mac.server.agent_changed(7, AgentChange { status: Some(AgentStatus::Finished), upserts: vec![news], ..AgentChange::default() });
    let changed = event_where(session, |event| event["t"] == "agent" && event["view"]["status"]["type"] == "finished");
    assert_eq!(changed["pane"], 7);
    assert_eq!(changed["view"]["items"].as_array().unwrap().len(), 2);

    assert_eq!(result(session, json!({ "t": "agent_detail", "pane": 7, "item": "s1" })), json!({ "type": "output", "text": "of s1" }));
    result(session, json!({ "t": "agent_choose", "pane": 7, "ask": "a1", "index": 2 }));
    assert_eq!(*mac.host.done.lock().unwrap(), ["Choose(2) a1"]);
    let late = read(&calls::request(session, r#"{"t":"agent_approve","pane":7,"ask":"old"}"#, LONG));
    assert_eq!(kind(&late), "refused");
    assert_eq!(late["error"]["text"], "the agent asks something else now");
    calls::close(session);
}

#[test]
fn a_picture_comes_as_base64() {
    let mac = Mac::new();
    let session = mac.session();
    let picture = result(session, json!({ "t": "agent_picture", "pane": 7, "item": "s1", "picture": "s1:0", "max": 512 }));
    assert_eq!(picture, json!({ "mime": "image/png", "data": "AQID", "width": 512, "height": 1 }));
    let gone = read(&calls::request(session, r#"{"t":"agent_picture","pane":7,"item":"s1","picture":"gone","max":512}"#, LONG));
    assert_eq!(kind(&gone), "refused");
    assert_eq!(gone["error"]["text"], "there is no such picture in s1");
    calls::close(session);
}

#[test]
fn many_requests_go_in_order_and_each_has_its_answer() {
    let mac = Mac::new();
    let session = mac.session();
    let typed: Vec<_> = (0..30).map(|n| json!({ "t": "term_type", "pane": 7, "text": n.to_string() })).collect();
    let answers = read(&calls::request_all(session, &json!(typed).to_string(), LONG));
    assert_eq!(answers["answers"], json!(vec![json!({ "ok": true, "result": null }); 30]));
    let expected: Vec<_> = (0..30).map(|n| format!("Type(\"{n}\")")).collect();
    assert_eq!(*mac.host.done.lock().unwrap(), expected);

    let mixed = r#"[{"t":"new_tab","window":9},{"t":"dance"},{"t":"new_tab","window":1}]"#;
    let answers = read(&calls::request_all(session, mixed, LONG));
    assert_eq!(kind(&answers["answers"][0]), "refused");
    assert_eq!(kind(&answers["answers"][1]), "other");
    assert_eq!(answers["answers"][2]["ok"], true);
    calls::close(session);
    assert_eq!(kind(&read(&calls::request_all(session, "[]", LONG))), "closed");
}
