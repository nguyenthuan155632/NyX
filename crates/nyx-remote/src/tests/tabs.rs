//! New sessions and the menu of a tab, between a phone and a host that says yes.

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::agent_wire::requests;
use super::mac::{Fake, Folder, Hand, LONG, Mac, refused, times, until, workspace};
use crate::limits::{MAX_ERRANDS, MAX_ERRANDS_IN_ALL, MAX_FOLDERS, MAX_ID, MAX_LINE, MAX_MODELS, MAX_OPTIONS, MAX_REPLY};
use crate::timing::Timing;
use crate::{AgentStarted, Closing, Host, NewSession, Notice, Picture, Request, Session, SessionFolder, SessionModel, SessionOptions, SessionProgram, TabCloseAnswer, Workspace, feature};

struct Desk {
    usual: Arc<Fake>,
    options: Mutex<SessionOptions>,
    closes: Mutex<TabCloseAnswer>,
    wanted: Mutex<Vec<NewSession>>,
    /// Locked by a test that wants pictures to take long.
    hold: Mutex<()>,
}

impl Host for Desk {
    fn workspace(&self) -> Result<Workspace, String> {
        self.usual.workspace()
    }
    fn new_tab(&self, window: u64) -> Result<(), String> {
        self.usual.new_tab(window)
    }
    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        self.usual.answer(pane, text)
    }
    fn features(&self) -> &'static [&'static str] {
        &[feature::NEW_SESSION, feature::TAB_MENU]
    }
    fn agent_picture(&self, _pane: u64, _item: &str, _picture: &str, _max: u32) -> Result<Picture, String> {
        self.usual.act("picture".into())?;
        let _hold = self.hold.lock();
        Err("there is no such picture".into())
    }
    fn agent_like(&self, pane: u64) -> Result<u64, String> {
        self.usual.act(format!("like {pane}"))?;
        Ok(13)
    }
    fn session_options(&self) -> Result<SessionOptions, String> {
        self.usual.act("options".into())?;
        Ok(self.options.lock().unwrap().clone())
    }
    fn new_session(&self, new: &NewSession) -> Result<u64, String> {
        self.usual.act(format!("new {} in {}", new.program, new.window))?;
        self.wanted.lock().unwrap().push(new.clone());
        Ok(12)
    }
    fn rename_tab(&self, tab: u64, name: &str) -> Result<(), String> {
        self.usual.act(format!("{tab} is {name:?}"))
    }
    fn close_tab(&self, tab: u64, force: bool, listed: Option<&str>) -> Result<Closing<TabCloseAnswer>, String> {
        self.usual.act(format!("close {tab} {force}{}", listed.map(|listed| format!(" as {listed}")).unwrap_or_default()))?;
        if force && listed.is_none_or(|listed| listed == "now") {
            return Ok(TabCloseAnswer::Closed.into());
        }
        Ok(Closing { answer: self.closes.lock().unwrap().clone(), listed: Some("now".into()) })
    }
    fn notice(&self, what: Notice) {
        self.usual.notice(what);
    }
}

fn desk() -> (Mac, Arc<Desk>) {
    let clock = Arc::new(Hand::new());
    let timing = Timing { clock: clock.clone(), ..times() };
    let mut desk = None;
    let mac = Mac::hosted(Folder::new(), timing, clock, |usual| {
        let new = Arc::new(Desk { usual, options: Mutex::default(), closes: Mutex::new(running(&["pnpm dev"], 0)), wanted: Mutex::default(), hold: Mutex::default() });
        desk.insert(new).clone()
    });
    (mac, desk.unwrap())
}

fn running(commands: &[&str], others: u32) -> TabCloseAnswer {
    TabCloseAnswer::Running { commands: commands.iter().map(|command| command.to_string()).collect(), others }
}

fn folder(id: &str, label: &str) -> SessionFolder {
    SessionFolder { id: id.into(), label: label.into(), ..SessionFolder::default() }
}

fn claude() -> NewSession {
    let some = |word: &str| Some(word.to_owned());
    NewSession { window: 1, folder: "9f3c".into(), program: "claude".into(), model: some("claude-opus-5-6"), effort: some("high"), mode: some("plan"), prompt: some("Look\naround") }
}

#[test]
fn what_is_asked_of_tabs_is_written_as_the_document_says() {
    let shell = NewSession { window: 1, folder: "9f3c".into(), program: "shell".into(), ..NewSession::default() };
    requests(vec![
        (Request::SessionOptions, r#"{"id":4,"t":"session_options"}"#),
        (Request::NewSession(shell), r#"{"id":4,"t":"new_session","window":1,"folder":"9f3c","program":"shell"}"#),
        (Request::NewSession(claude()), r#"{"id":4,"t":"new_session","window":1,"folder":"9f3c","program":"claude","model":"claude-opus-5-6","effort":"high","mode":"plan","prompt":"Look\naround"}"#),
        (Request::RenameTab { tab: 3, name: "Shop".into() }, r#"{"id":4,"t":"rename_tab","tab":3,"name":"Shop"}"#),
        (Request::CloseTab { tab: 3, force: false, listed: None }, r#"{"id":4,"t":"close_tab","tab":3,"force":false}"#),
        (Request::CloseTab { tab: 3, force: true, listed: Some("5f0c".into()) }, r#"{"id":4,"t":"close_tab","tab":3,"force":true,"listed":"5f0c"}"#),
    ]);
    let model = SessionModel { id: "claude-opus-5-6".into(), name: "Opus 5.6".into() };
    let programs = vec![
        SessionProgram { program: "shell".into(), ..SessionProgram::default() },
        SessionProgram { program: "claude".into(), models: vec![model], efforts: vec!["high".into()], modes: vec!["plan".into()] },
    ];
    let written = json!({
        "folders": [{"id": "9f3c", "label": "~/work/shop"}],
        "programs": [{"program": "shell"}, {"program": "claude", "models": [{"id": "claude-opus-5-6", "name": "Opus 5.6"}], "efforts": ["high"], "modes": ["plan"]}],
    });
    assert_eq!(json!(SessionOptions { folders: vec![folder("9f3c", "~/work/shop")], programs }), written);
    // What a phone from before these passes over.
    let told = json!({"id": "9f3c", "label": "~/work/shop", "open": true, "used": 1_800_000_000});
    assert_eq!(json!(SessionFolder { open: true, used: Some(1_800_000_000), ..folder("9f3c", "~/work/shop") }), told);
    assert_eq!(json!(TabCloseAnswer::Closed), json!({"type": "closed"}));
    assert_eq!(json!(running(&["pnpm dev"], 0)), json!({"type": "running", "commands": ["pnpm dev"]}));
    assert_eq!(json!(running(&[], 2)), json!({"type": "running", "commands": [], "others": 2}));
    let listed = Closing { answer: running(&["pnpm dev"], 1), listed: Some("5f0c".into()) };
    assert_eq!(json!(listed), json!({"type": "running", "commands": ["pnpm dev"], "others": 1, "listed": "5f0c"}));
    assert_eq!(json!(Closing::from(TabCloseAnswer::Closed)), json!({"type": "closed"}));
    // A phone from before there was one passes over it, and one of a Mac from then has none.
    assert_eq!(serde_json::from_value::<TabCloseAnswer>(json!(listed)).unwrap(), listed.answer);
    assert_eq!(serde_json::from_value::<Closing<TabCloseAnswer>>(json!(listed.answer)).unwrap().listed, None);
    // A tab says it only when the person named it.
    let mut named = workspace("Shop");
    assert!(!json!(named).to_string().contains("named"));
    named.windows[0].tabs[0].named = true;
    assert_eq!(json!(named)["windows"][0]["tabs"][0]["named"], json!(true));
}

#[test]
fn a_phone_starts_a_session_and_sees_to_a_tab() {
    let (mac, desk) = desk();
    let session = mac.session(&mac.pair("Phone"));
    let options = SessionOptions { folders: vec![folder("9f3c", "~/work/shop")], programs: vec![SessionProgram { program: "shell".into(), ..SessionProgram::default() }] };
    *desk.options.lock().unwrap() = options.clone();
    assert_eq!(session.session_options(LONG).unwrap(), options);
    assert_eq!(session.new_session(claude(), LONG).unwrap(), AgentStarted { pane: 12 });
    assert_eq!(*desk.wanted.lock().unwrap(), [claude()]);
    session.rename_tab(3, "Shop", LONG).unwrap();
    assert_eq!(session.close_tab(3, false, LONG).unwrap(), running(&["pnpm dev"], 0));
    assert_eq!(session.close_tab(3, true, LONG).unwrap(), TabCloseAnswer::Closed);
    assert_eq!(*mac.host.done.lock().unwrap(), ["options", "new claude in 1", "3 is \"Shop\"", "close 3 false", "close 3 true"]);
    *mac.host.refusal.lock().unwrap() = Some("not now".into());
    assert_eq!(refused(session.session_options(LONG)), "not now");
    assert_eq!(refused(session.new_session(claude(), LONG)), "not now");
    assert_eq!(refused(session.rename_tab(3, "", LONG)), "not now");
    assert_eq!(refused(session.close_tab(3, true, LONG)), "not now");
}

#[test]
fn a_tab_is_closed_as_it_was_listed() {
    let (mac, _desk) = desk();
    let session = mac.session(&mac.pair("Phone"));
    let now = Closing { answer: running(&["pnpm dev"], 0), listed: Some("now".into()) };
    assert_eq!(session.close_tab_listed(3, None, LONG).unwrap(), now);
    assert_eq!(session.close_tab_listed(3, Some("before"), LONG).unwrap(), now, "something else runs there");
    assert_eq!(session.close_tab_listed(3, Some("now"), LONG).unwrap(), TabCloseAnswer::Closed.into());
    assert_eq!(*mac.host.done.lock().unwrap(), ["close 3 false", "close 3 true as before", "close 3 true as now"]);
    assert!(refused(session.close_tab_listed(3, Some(&"x".repeat(MAX_ID + 1)), LONG)).contains("is too long"));
}

/// What agents run with may be read from long files first.
#[test]
fn a_new_session_holds_up_nothing_else() {
    let (mac, desk) = desk();
    let session = mac.session(&mac.pair("Phone"));
    std::thread::scope(|scope| {
        let hold = desk.options.lock().unwrap();
        let options = scope.spawn(|| session.session_options(LONG));
        until("it was asked for", || !mac.host.done.lock().unwrap().is_empty());
        assert!(session.request(Request::Ping, LONG).unwrap().ok);
        drop(hold);
        assert!(options.join().unwrap().is_ok());
        let hold = desk.wanted.lock().unwrap();
        let started = scope.spawn(|| session.new_session(claude(), LONG));
        until("it was asked for", || mac.host.done.lock().unwrap().len() == 2);
        assert!(session.request(Request::Ping, LONG).unwrap().ok);
        drop(hold);
        assert!(started.join().unwrap().is_ok());
    });
}

/// A conversation full of them loads as many as it may.
#[test]
fn a_session_is_started_while_pictures_load() {
    let (mac, desk) = desk();
    // Two connections of each, so that there is no room for all together either.
    let phones = [mac.pair("Phone"), mac.pair("Tablet")];
    let sessions: Vec<_> = (0..MAX_ERRANDS_IN_ALL / MAX_ERRANDS).map(|n| mac.session(&phones[n % 2])).collect();
    let session = &sessions[0];
    let begun = || mac.host.done.lock().unwrap().iter().filter(|done| *done == "picture").count();
    std::thread::scope(|scope| {
        let hold = desk.hold.lock().unwrap();
        let load = |session: &Session| drop(session.agent_picture(7, "m1", "p1", 100, LONG));
        for session in sessions.iter().flat_map(|session| [session; MAX_ERRANDS]) {
            scope.spawn(move || load(session));
        }
        until("all load", || begun() == MAX_ERRANDS_IN_ALL);
        assert!(refused(session.agent_picture(7, "m1", "p1", 100, LONG)).contains("busy with 4"));
        assert_eq!(session.session_options(LONG).unwrap(), SessionOptions::default());
        assert_eq!(session.new_session(claude(), LONG).unwrap(), AgentStarted { pane: 12 });
        assert_eq!(session.agent_like(7, LONG).unwrap(), AgentStarted { pane: 13 });
        drop(hold);
    });
}

#[test]
fn what_is_too_long_is_refused_before_the_host_sees_it() {
    let (mac, desk) = desk();
    let session = mac.session(&mac.pair("Phone"));
    let long = || "x".repeat(MAX_ID + 1);
    let all = [
        NewSession { folder: long(), ..claude() },
        NewSession { program: long(), ..claude() },
        NewSession { model: Some(long()), ..claude() },
        NewSession { effort: Some(long()), ..claude() },
        NewSession { mode: Some(long()), ..claude() },
        NewSession { prompt: Some("x".repeat(MAX_REPLY + 1)), ..claude() },
    ];
    for new in all {
        assert!(refused(session.new_session(new, LONG)).contains("is too long"));
    }
    assert!(refused(session.rename_tab(3, &"x".repeat(MAX_LINE + 1), LONG)).contains("the name is too long"));
    assert!(mac.host.done.lock().unwrap().is_empty() && desk.wanted.lock().unwrap().is_empty());
}

#[test]
fn a_phone_is_not_told_more_than_it_can_show() {
    let (mac, desk) = desk();
    let session = mac.session(&mac.pair("Phone"));
    let mut folders: Vec<_> = (0..MAX_FOLDERS + 5).map(|n| folder(&n.to_string(), "~")).collect();
    folders[0] = folder(&"x".repeat(MAX_ID + 1), "~");
    folders[1].label = "é".repeat(MAX_LINE);
    let models = (0..MAX_MODELS + 5).map(|n| SessionModel { id: n.to_string(), name: "x".into() }).collect();
    *desk.options.lock().unwrap() = SessionOptions { folders, programs: vec![SessionProgram { program: "claude".into(), models, ..SessionProgram::default() }] };
    let told = session.session_options(LONG).unwrap();
    assert_eq!((told.folders.len(), told.folders[0].id.as_str(), told.programs[0].models.len()), (MAX_FOLDERS, "1", MAX_MODELS));
    assert!(told.folders[0].label.len() <= MAX_LINE && told.folders[0].label.ends_with('…'));
    *desk.closes.lock().unwrap() = running(&["x"; MAX_OPTIONS + 5], 2);
    assert_eq!(session.close_tab(3, false, LONG).unwrap(), running(&["x"; MAX_OPTIONS], 7));
}

#[test]
fn a_mac_without_them_says_so() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    let no = "this NyX does not start sessions";
    assert_eq!(refused(session.session_options(LONG)), no);
    assert_eq!(refused(session.new_session(claude(), LONG)), no);
    let no = "this NyX does not rename or close tabs";
    assert_eq!(refused(session.rename_tab(3, "x", LONG)), no);
    assert_eq!(refused(session.close_tab(3, false, LONG)), no);
}
