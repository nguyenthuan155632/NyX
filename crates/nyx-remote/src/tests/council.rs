//! A phone that looks at a Council and acts in it.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::mac::{Fake, Folder, Hand, LONG, Mac, refused, times, until};
use super::raw::Raw;
use super::shell::MOMENT;
use crate::limits::{MAX_COUNCIL_ID, MAX_COUNCIL_PIECE, MAX_COUNCIL_TURNS, MAX_REPLY};
use crate::timing::Timing;
use crate::wire::FromMac;
use crate::{CouncilAnswer, CouncilTaps, Credentials, DeviceId, Event, Host, Loaded, Notice, Request, RequestError, Session, TapState, Workspace, feature};

const ID: &str = "cn_7k2m9p4x";

/// A Council with one point, and rules just enough to tell one act from two.
struct Table {
    usual: Arc<Fake>,
    view: Mutex<Value>,
    /// It is kept on the Mac.
    kept: AtomicBool,
    looked: AtomicUsize,
    answers: Mutex<BTreeMap<String, CouncilAnswer>>,
    /// What was done, each once.
    acts: Mutex<Vec<Value>>,
    /// The link goes before the answer does.
    breaks: AtomicBool,
    who: Mutex<Option<DeviceId>>,
}

impl Table {
    fn seen(&self) -> Result<Value, String> {
        self.looked.fetch_add(1, Ordering::SeqCst);
        if self.kept.load(Ordering::SeqCst) { Err("there is no such Council".into()) } else { Ok(self.view.lock().unwrap().clone()) }
    }
    fn looked(&self) -> usize {
        self.looked.load(Ordering::SeqCst)
    }
    fn acts(&self) -> usize {
        self.acts.lock().unwrap().len()
    }
}

impl Host for Table {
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
        &[feature::COUNCIL]
    }
    fn councils(&self) -> Result<Vec<Value>, String> {
        Ok(self.seen().into_iter().map(|view| json!({ "id": ID, "seq": view["seq"] })).collect())
    }
    fn council(&self, council: &str, branch: Option<&str>) -> Result<Value, String> {
        if council != ID {
            return Err("there is no such Council".into());
        }
        let mut view = self.seen()?;
        view["branch"] = json!(branch.unwrap_or("main"));
        Ok(view)
    }
    fn council_turns(&self, council: &str, branch: Option<&str>, decision: &str, before: Option<u64>, count: u32) -> Result<Value, String> {
        self.usual.act(format!("turns {council} {branch:?} {decision:?} {before:?} {count}"))?;
        Ok(json!({ "decision": decision, "turns": [{ "id": "d3.1", "text": "Count" }], "more": false }))
    }
    fn council_thing(&self, council: &str, branch: Option<&str>, id: &str, from: u64, max: u32) -> Result<Value, String> {
        self.usual.act(format!("thing {council} {branch:?} {id} {from} {max}"))?;
        Ok(json!({ "id": id, "from": from, "bytes": 2, "part": "{}" }))
    }
    fn council_act(&self, device: DeviceId, _council: &str, body: &Value) -> Result<CouncilAnswer, String> {
        self.usual.act("act".into())?;
        *self.who.lock().unwrap() = Some(device);
        let op = body["op"].as_str().unwrap().to_owned();
        let mut answers = self.answers.lock().unwrap();
        let answer = match answers.get(&op) {
            Some(before) => CouncilAnswer { again: true, ..before.clone() },
            None if body["made"] == 1 => CouncilAnswer::refused(&json!({ "ok": false, "error": "old", "say": "You tapped this yesterday. Do you still want it?", "retry": false })),
            None => {
                let now = self.view.lock().unwrap()["plan"]["hash"].clone();
                if body["do"].get("approve").is_some_and(|approve| approve["plan"] != now) {
                    CouncilAnswer::refused(&json!({ "ok": false, "error": "stale", "say": "The plan is another one now.", "now": { "plan": now }, "retry": false }))
                } else {
                    self.acts.lock().unwrap().push(body.clone());
                    CouncilAnswer::done(89)
                }
            }
        };
        answers.insert(op, answer.clone());
        while self.breaks.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Ok(answer)
    }
    fn notice(&self, what: Notice) {
        self.usual.notice(what);
    }
}

const PLAN: &str = "7be2000000";

fn table() -> (Mac, Arc<Table>) {
    let clock = Arc::new(Hand::new());
    let timing = Timing { clock: clock.clone(), ..times() };
    let mut table = None;
    let mac = Mac::hosted(Folder::new(), timing, clock, |usual| {
        let view = json!({ "id": ID, "seq": 88, "plan": { "hash": PLAN, "holds": false } });
        table
            .insert(Arc::new(Table {
                usual,
                view: Mutex::new(view),
                kept: AtomicBool::default(),
                looked: AtomicUsize::default(),
                answers: Mutex::default(),
                acts: Mutex::default(),
                breaks: AtomicBool::default(),
                who: Mutex::default(),
            }))
            .clone()
    });
    (mac, table.unwrap())
}

fn knowing(mac: &Mac, credentials: &Credentials) -> Session {
    mac.knowing(credentials, &[feature::COUNCIL])
}

fn seen(session: &Session) -> Result<Value, String> {
    match session.next_event(LONG) {
        Some(Event::Council { council, view: Loaded::Ready { value, read_at: Some(_), .. }, .. }) if council == ID => Ok(value),
        Some(Event::Council { view: Loaded::Failed { message }, .. }) => Err(message),
        other => panic!("no Council but {other:?}"),
    }
}

fn listed(session: &Session) -> Vec<Value> {
    match session.next_event(LONG) {
        Some(Event::Councils { councils: Loaded::Ready { value, .. } }) => value,
        other => panic!("no list but {other:?}"),
    }
}

fn approve(plan: &str) -> Value {
    json!({ "approve": { "plan": plan, "without": [] } })
}

#[test]
fn who_does_not_name_the_feature_is_sent_nothing_and_sends_nothing() {
    let (mac, table) = table();
    let credentials = mac.pair("Phone");
    // An app from before there was a Council.
    let mut old = Raw::greeted(&mac, &credentials);
    for request in [r#"{"t":"council_watch","id":2}"#, r#"{"t":"council_watch","id":3,"council":"cn_7k2m9p4x"}"#, r#"{"t":"council_act","id":4,"council":"cn_7k2m9p4x","op":"op_1","made":5,"do":"pause"}"#] {
        assert!(old.ask(request).error.unwrap().contains("too old"));
    }
    mac.server.councils_changed();
    mac.server.council_changed(ID);
    assert!(old.ask(r#"{"t":"ping","id":5}"#).ok, "nothing came between");
    assert_eq!((table.looked(), table.acts()), (0, 0));

    // And a NyX from before.
    let mac = Mac::new();
    let session = knowing(&mac, &mac.pair("Phone"));
    assert!(!session.welcome().has(feature::COUNCIL));
    let not_sent = |outcome: Result<(), RequestError>| assert!(matches!(outcome, Err(RequestError::NotSent(_))), "{outcome:?}");
    not_sent(session.councils_watch(LONG));
    not_sent(session.council_watch(ID, None, LONG));
    not_sent(session.request(CouncilTaps::default().tap(ID, None, json!("pause"), 5).unwrap(), LONG).map(drop));
    assert!(session.request(Request::Ping, LONG).unwrap().ok);
    // One that asks all the same is told so.
    let mut raw = Raw::connect(&mac, &mac.pair("Raw"));
    assert!(raw.ask(r#"{"t":"hello","id":1,"app":"raw","proto":1,"knows":["council"]}"#).ok);
    assert_eq!(raw.ask(r#"{"t":"council_watch","id":2}"#).error.as_deref(), Some("this NyX has no Council"));
}

#[test]
fn a_change_is_sent_once_and_only_when_it_is_one() {
    let (mac, table) = table();
    let session = knowing(&mac, &mac.pair("Phone"));
    assert!(session.welcome().has(feature::COUNCIL));
    mac.server.council_changed(ID);
    assert_eq!((session.next_event(MOMENT), table.looked()), (None, 0), "nobody watches, so nobody asks");
    session.council_watch(ID, None, LONG).unwrap();
    assert_eq!(seen(&session).unwrap()["seq"], 88);
    table.view.lock().unwrap()["seq"] = json!(89);
    (0..5).for_each(|_| mac.server.council_changed(ID));
    assert_eq!(seen(&session).unwrap()["seq"], 89);
    let looked = table.looked();
    mac.clock.forward(60);
    mac.server.council_changed(ID);
    until("it is looked at", || table.looked() > looked);
    // Another one is no news here, and the list neither.
    mac.server.council_changed("cn_other");
    mac.server.councils_changed();
    assert_eq!(session.next_event(MOMENT), None);

    session.councils_watch(LONG).unwrap();
    assert_eq!(listed(&session), [json!({ "id": ID, "seq": 89 })]);
    session.council_unwatch(ID, Some("main"), LONG).unwrap();
    table.view.lock().unwrap()["seq"] = json!(90);
    mac.server.council_changed(ID);
    mac.server.councils_changed();
    assert_eq!(listed(&session)[0]["seq"], 90);
    session.councils_unwatch(LONG).unwrap();
    mac.server.councils_changed();
    assert_eq!(session.next_event(MOMENT), None);
    assert_eq!(refused(session.council_watch("cn_other", None, LONG)), "there is no such Council");
}

#[test]
fn every_branch_that_is_watched_is_seen_for_itself() {
    let (mac, table) = table();
    let session = knowing(&mac, &mac.pair("Phone"));
    session.council_watch(ID, Some("main"), LONG).unwrap();
    assert_eq!(seen(&session).unwrap()["branch"], "main");
    session.council_watch(ID, Some("f1"), LONG).unwrap();
    assert_eq!(seen(&session).unwrap()["branch"], "f1");
    table.view.lock().unwrap()["seq"] = json!(89);
    mac.server.council_changed(ID);
    let mut both = [seen(&session).unwrap(), seen(&session).unwrap()].map(|view| view["branch"].as_str().unwrap().to_owned());
    both.sort();
    assert_eq!(both, ["f1", "main"]);
}

#[test]
fn a_phone_that_falls_behind_skips_what_is_old() {
    let (mac, table) = table();
    let credentials = mac.pair("Stuck");
    let mut stuck = Raw::connect(&mac, &credentials);
    assert!(stuck.ask(r#"{"t":"hello","id":1,"app":"raw","proto":1,"knows":["council"]}"#).ok);
    assert!(stuck.ask(r#"{"t":"council_watch","id":2,"council":"cn_7k2m9p4x"}"#).ok);
    let session = knowing(&mac, &mac.pair("Phone"));
    session.council_watch(ID, None, LONG).unwrap();
    seen(&session).unwrap();
    const CHANGES: u64 = 150;
    for seq in 1..=CHANGES {
        *table.view.lock().unwrap() = json!({ "seq": seq, "title": "x".repeat(60_000) });
        mac.server.council_changed(ID);
        assert_eq!(seen(&session).unwrap()["seq"], seq);
    }
    let mut taken = 0;
    loop {
        taken += 1;
        let FromMac::Council { view: Loaded::Ready { value, .. }, .. } = serde_json::from_slice(&stuck.receive().unwrap()).unwrap() else { panic!("something else") };
        if value["seq"] == CHANGES {
            break;
        }
    }
    assert!(taken < CHANGES, "{taken} pushes");
}

/// A pane of it was kept on the Mac.
#[test]
fn what_is_kept_on_the_mac_goes_from_the_phone() {
    let (mac, table) = table();
    let session = knowing(&mac, &mac.pair("Phone"));
    session.councils_watch(LONG).unwrap();
    assert_eq!(listed(&session).len(), 1);
    session.council_watch(ID, None, LONG).unwrap();
    seen(&session).unwrap();
    table.kept.store(true, Ordering::SeqCst);
    mac.server.council_changed(ID);
    assert_eq!(seen(&session), Err("there is no such Council".into()));
    mac.server.councils_changed();
    assert_eq!(listed(&session), Vec::<Value>::new());
    assert_eq!(refused(session.council_watch(ID, None, LONG)), "there is no such Council");
}

#[test]
fn turns_and_long_texts_are_fetched_and_bounded() {
    let (mac, table) = table();
    let session = knowing(&mac, &mac.pair("Phone"));
    assert_eq!(session.council_turns(ID, None, "d3", Some(88), 500, LONG).unwrap()["turns"][0]["id"], "d3.1");
    session.council_turns(ID, Some("main"), "", None, 0, LONG).unwrap();
    assert_eq!(session.council_thing(ID, Some("f1"), "e1", 7, u32::MAX, LONG).unwrap()["part"], "{}");
    let expected = [
        format!("turns {ID} None \"d3\" Some(88) {MAX_COUNCIL_TURNS}"),
        format!("turns {ID} None \"\" None 1"),
        format!("thing {ID} Some(\"f1\") e1 7 {MAX_COUNCIL_PIECE}"),
    ];
    assert_eq!(*mac.host.done.lock().unwrap(), expected);
    let long = "x".repeat(MAX_COUNCIL_ID + 1);
    let act = |op: &str, act: Value| Request::CouncilAct { council: ID.into(), op: op.into(), made: 5, branch: None, act };
    let refusals = [
        refused(session.council_watch(&long, None, LONG)),
        refused(session.council_turns(ID, Some(&long), "d3", None, 1, LONG)),
        refused(session.council_turns(ID, None, &long, None, 1, LONG)),
        refused(session.council_thing(ID, None, &long, 0, 9, LONG)),
        refused(session.council_act(act(&long, json!("pause")), LONG)),
        refused(session.council_act(act("op_1", json!("x".repeat(MAX_REPLY))), LONG)),
    ];
    assert!(refusals.iter().all(|why| why.contains("too long")), "{refusals:?}");
    assert!(refused(session.council_act(act("", json!("pause")), LONG)).contains("name"));
    assert_eq!((mac.host.done.lock().unwrap().len(), table.acts()), (3, 0));
}

#[test]
fn a_tap_that_lost_its_link_is_asked_about_first_and_done_once() {
    let (mac, table) = table();
    let credentials = mac.pair("Phone");
    let mut taps = CouncilTaps::default();
    let request = taps.tap(ID, None, approve(PLAN), 1_790_000_000_000).unwrap();
    let op = taps.all()[0].op.clone();

    let session = knowing(&mac, &credentials);
    table.breaks.store(true, Ordering::SeqCst);
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| session.council_act(request.clone(), LONG));
        until("it arrived", || table.acts() == 1);
        session.close();
        assert!(matches!(waits.join().unwrap(), Err(RequestError::Closed(_))));
    });
    table.breaks.store(false, Ordering::SeqCst);
    taps.lost(&op);
    assert_eq!(*table.who.lock().unwrap(), Some(credentials.device_id));

    // The app was ended meanwhile, and starts again.
    let mut taps: CouncilTaps = serde_json::from_str(&serde_json::to_string(&taps).unwrap()).unwrap();
    taps.reopened();
    let session = knowing(&mac, &credentials);
    assert_eq!(taps.again(&op, 1_790_000_001_000), Err(TapState::Lost), "first the state");
    session.council_watch(ID, None, LONG).unwrap();
    taps.seen(ID, None, &seen(&session).unwrap(), 1_790_000_001_000);
    assert_eq!(taps.all()[0].state, TapState::Asks);
    let again = taps.again(&op, 1_790_000_002_000).unwrap();
    assert_eq!(again, request);
    let answer = session.council_act(again, LONG).unwrap();
    assert!(answer.ok && answer.again);
    taps.answered(&op, &answer);
    assert_eq!((taps.all().len(), table.acts()), (0, 1), "done once");
}

#[test]
fn a_plan_that_changed_meanwhile_is_not_approved_by_an_old_tap() {
    let (mac, table) = table();
    let session = knowing(&mac, &mac.pair("Phone"));
    let mut taps = CouncilTaps::default();
    let request = taps.tap(ID, None, approve(PLAN), 1_790_000_000_000).unwrap();
    table.view.lock().unwrap()["plan"]["hash"] = json!("aaaa000000");
    // It was on its way as the plan changed.
    let answer = session.council_act(request, LONG).unwrap();
    assert_eq!((answer.ok, answer.error.as_deref(), answer.now.unwrap()["plan"].as_str()), (false, Some("stale"), Some("aaaa000000")));
    // It never left.
    let op = taps.all()[0].op.clone();
    taps.lost(&op);
    session.council_watch(ID, None, LONG).unwrap();
    taps.seen(ID, None, &seen(&session).unwrap(), 1_790_000_000_000);
    assert_eq!(taps.again(&op, 1_790_000_000_000), Err(TapState::Stale));
    assert_eq!(table.acts(), 0);
}

#[test]
fn a_tap_from_yesterday_is_old() {
    let (mac, table) = table();
    let session = knowing(&mac, &mac.pair("Phone"));
    let mut taps = CouncilTaps::default();
    let answer = session.council_act(taps.tap(ID, None, json!("pause"), 1).unwrap(), LONG).unwrap();
    assert_eq!(answer.error.as_deref(), Some("old"));
    let op = taps.all()[0].op.clone();
    taps.answered(&op, &answer);
    assert_eq!((taps.all()[0].state, table.acts()), (TapState::Old, 0));
    let now = 1_790_000_000_000;
    assert!(session.council_act(taps.again(&op, now).unwrap(), LONG).unwrap().ok);
    assert_eq!(table.acts(), 1);
    *mac.host.refusal.lock().unwrap() = Some("NyX quits".into());
    assert_eq!(refused(session.council_act(taps.tap(ID, None, json!("resume"), now).unwrap(), LONG)), "NyX quits");
}
