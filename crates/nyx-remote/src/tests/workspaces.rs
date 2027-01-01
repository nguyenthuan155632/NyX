//! The folders with projects, between a phone and a host that has a list of them.

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::agent_wire::{both, requests};
use super::mac::{Fake, Folder, Hand, LONG, Mac, refused, times, until};
use crate::limits::{MAX_ERRANDS, MAX_ID, MAX_LINE, MAX_WORKSPACE_PATH, MAX_WORKSPACES};
use crate::timing::Timing;
use crate::{Host, Notice, Request, Workspace, WorkspaceFrom, WorkspaceParent, Workspaces, feature};

struct Shelf {
    usual: Arc<Fake>,
    all: Mutex<Workspaces>,
}

impl Shelf {
    fn told(&self, what: String) -> Result<Workspaces, String> {
        self.usual.act(what)?;
        Ok(self.all.lock().unwrap().clone())
    }
}

impl Host for Shelf {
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
        &[feature::WORKSPACES]
    }
    fn workspaces(&self) -> Result<Workspaces, String> {
        self.told("all".into())
    }
    fn workspace_add(&self, path: &str) -> Result<Workspaces, String> {
        self.told(format!("add {path}"))
    }
    fn workspace_remove(&self, workspace: &str) -> Result<Workspaces, String> {
        self.told(format!("remove {workspace}"))
    }
    fn notice(&self, what: Notice) {
        self.usual.notice(what);
    }
}

fn shelf() -> (Mac, Arc<Shelf>) {
    let clock = Arc::new(Hand::new());
    let timing = Timing { clock: clock.clone(), ..times() };
    let mut shelf = None;
    let mac = Mac::hosted(Folder::new(), timing, clock, |usual| shelf.insert(Arc::new(Shelf { usual, all: Mutex::default() })).clone());
    (mac, shelf.unwrap())
}

fn parent(id: &str) -> WorkspaceParent {
    WorkspaceParent { id: id.into(), label: "~/workspaces".into(), from: WorkspaceFrom::Phone, folders: Some(31), error: None }
}

#[test]
fn what_is_asked_of_them_is_written_as_the_document_says() {
    requests(vec![
        (Request::Workspaces, r#"{"id":4,"t":"workspaces"}"#),
        (Request::WorkspaceAdd { path: "~/workspaces".into() }, r#"{"id":4,"t":"workspace_add","path":"~/workspaces"}"#),
        (Request::WorkspaceRemove { workspace: "9f3c".into() }, r#"{"id":4,"t":"workspace_remove","workspace":"9f3c"}"#),
    ]);
    let gone = WorkspaceParent { from: WorkspaceFrom::Config, folders: None, error: Some("gone".into()), ..parent("77d2") };
    both(
        Workspaces { parents: vec![parent("9f3c"), gone] },
        r#"{"parents":[{"id":"9f3c","label":"~/workspaces","from":"phone","folders":31},
        {"id":"77d2","label":"~/workspaces","from":"config","error":"gone"}]}"#,
    );
    assert_eq!(json!(feature::WORKSPACES), json!("workspaces"));
}

#[test]
fn a_phone_sees_adds_and_removes_them() {
    let (mac, shelf) = shelf();
    let session = mac.session(&mac.pair("Phone"));
    let all = Workspaces { parents: vec![parent("9f3c")] };
    *shelf.all.lock().unwrap() = all.clone();
    assert_eq!(session.workspaces(LONG).unwrap(), all);
    assert_eq!(session.workspace_add("~/workspaces", LONG).unwrap(), all);
    assert_eq!(session.workspace_remove("9f3c", LONG).unwrap(), all);
    assert_eq!(*mac.host.done.lock().unwrap(), ["all", "add ~/workspaces", "remove 9f3c"]);
    *mac.host.refusal.lock().unwrap() = Some("not that one".into());
    assert_eq!(refused(session.workspace_add("/", LONG)), "not that one");
}

#[test]
fn what_is_too_long_never_gets_to_the_host() {
    let (mac, _shelf) = shelf();
    let session = mac.session(&mac.pair("Phone"));
    let why = refused(session.workspace_add(&"x".repeat(MAX_WORKSPACE_PATH + 1), LONG));
    assert_eq!(why, "the path is too long: 1025 bytes, and 1024 at most");
    assert!(refused(session.workspace_remove(&"x".repeat(MAX_ID + 1), LONG)).contains("is too long"));
    assert!(mac.host.done.lock().unwrap().is_empty());
}

#[test]
fn a_phone_is_not_told_more_of_them_than_it_can_show() {
    let (mac, shelf) = shelf();
    let session = mac.session(&mac.pair("Phone"));
    let long = || "é".repeat(MAX_LINE);
    let mut parents = vec![parent(&"x".repeat(MAX_ID + 1)), WorkspaceParent { label: long(), error: Some(long()), ..parent("1") }];
    parents.extend((2..MAX_WORKSPACES + 5).map(|n| parent(&n.to_string())));
    shelf.all.lock().unwrap().parents = parents;
    let told = session.workspaces(LONG).unwrap().parents;
    assert_eq!((told.len(), told[0].id.as_str()), (MAX_WORKSPACES, "1"));
    assert!([Some(&told[0].label), told[0].error.as_ref()].into_iter().flatten().all(|text| text.len() <= MAX_LINE && text.ends_with('…')));
}

/// A folder on a disk that sleeps is slow to say what is in it.
#[test]
fn they_hold_up_nothing_else_and_are_not_asked_for_without_end() {
    let (mac, shelf) = shelf();
    let session = mac.session(&mac.pair("Phone"));
    std::thread::scope(|scope| {
        let hold = shelf.all.lock().unwrap();
        for n in 0..MAX_ERRANDS {
            let session = &session;
            scope.spawn(move || match n {
                0 => session.workspaces(LONG),
                1 => session.workspace_remove("a", LONG),
                _ => session.workspace_add("~/a", LONG),
            });
        }
        until("all were asked for", || mac.host.done.lock().unwrap().len() == MAX_ERRANDS);
        assert!(session.request(Request::Ping, LONG).unwrap().ok);
        assert!(refused(session.workspaces(LONG)).contains("busy with 4"));
        drop(hold);
    });
}

#[test]
fn a_mac_without_them_says_so() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    let no = "this NyX has no folders with projects to choose";
    assert_eq!(refused(session.workspaces(LONG)), no);
    assert_eq!(refused(session.workspace_add("~/work", LONG)), no);
    assert_eq!(refused(session.workspace_remove("9f3c", LONG)), no);
}
