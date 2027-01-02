//! How much of their limits the agents have used, between a phone and a host that knows it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::agent_wire::{both, requests};
use super::mac::{Fake, Folder, Hand, LONG, Mac, refused, times, until};
use crate::limits::{MAX_ERRANDS, MAX_LINE, MAX_USAGE_WINDOWS, MAX_USAGE_WORDS};
use crate::timing::Timing;
use crate::{Host, Notice, ProgramUsage, Request, Usage, UsageFrom, UsageWindow, Workspace, feature};

struct Meter {
    usual: Arc<Fake>,
    usage: Mutex<Usage>,
    /// It takes until the phone is gone.
    slow: AtomicBool,
}

impl Host for Meter {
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
        &[feature::USAGE]
    }
    fn usage(&self, fresh: bool, gone: &(dyn Fn() -> bool + Sync)) -> Result<Usage, String> {
        self.usual.act(format!("usage {fresh}"))?;
        if self.slow.load(Ordering::Relaxed) {
            until("the phone is gone", gone);
            self.usual.act("given up".into())?;
        }
        Ok(self.usage.lock().unwrap().clone())
    }
    fn notice(&self, what: Notice) {
        self.usual.notice(what);
    }
}

fn meter() -> (Mac, Arc<Meter>) {
    let clock = Arc::new(Hand::new());
    let timing = Timing { clock: clock.clone(), ..times() };
    let mut meter = None;
    let mac = Mac::hosted(Folder::new(), timing, clock, |usual| meter.insert(Arc::new(Meter { usual, usage: Mutex::default(), slow: AtomicBool::default() })).clone());
    (mac, meter.unwrap())
}

fn window(minutes: u32, used_pct: u8) -> UsageWindow {
    UsageWindow { minutes, used_pct, resets_at: Some(1_798_866_000), ..UsageWindow::default() }
}

fn both_programs() -> Usage {
    let opus = UsageWindow { label: Some("Opus".into()), seen_at: Some(1_798_859_800), ..window(10_080, 66) };
    let claude = ProgramUsage { program: "claude".into(), from: Some(UsageFrom::Status), seen_at: Some(1_798_860_000), plan: Some("max".into()), windows: vec![window(300, 12), opus], error: None };
    Usage { now: Some(1_798_860_005), programs: vec![claude, ProgramUsage { program: "codex".into(), error: Some("not signed in".into()), ..ProgramUsage::default() }] }
}

#[test]
fn it_is_written_as_the_document_says() {
    requests(vec![(Request::Usage { fresh: false }, r#"{"id":4,"t":"usage"}"#), (Request::Usage { fresh: true }, r#"{"id":4,"t":"usage","fresh":true}"#)]);
    both(
        both_programs(),
        r#"{"now":1798860005,"programs":[
        {"program":"claude","from":"status","seen_at":1798860000,"plan":"max","windows":[
            {"minutes":300,"used_pct":12,"resets_at":1798866000},
            {"minutes":10080,"used_pct":66,"resets_at":1798866000,"label":"Opus","seen_at":1798859800}]},
        {"program":"codex","error":"not signed in"}]}"#,
    );
    both(Usage::default(), r#"{"programs":[]}"#);
    assert_eq!((json!(UsageFrom::Account), json!(feature::USAGE)), (json!("account"), json!("usage")));
}

#[test]
fn a_phone_asks_for_it_and_for_it_anew() {
    let (mac, meter) = meter();
    let session = mac.session(&mac.pair("Phone"));
    *meter.usage.lock().unwrap() = both_programs();
    assert_eq!(session.usage(false, LONG).unwrap(), both_programs());
    assert_eq!(session.usage(true, LONG).unwrap(), both_programs());
    assert_eq!(*mac.host.done.lock().unwrap(), ["usage false", "usage true"]);
    *mac.host.refusal.lock().unwrap() = Some("not now".into());
    assert_eq!(refused(session.usage(false, LONG)), "not now");
}

#[test]
fn a_phone_is_not_told_more_of_it_than_it_can_show() {
    let (mac, meter) = meter();
    let session = mac.session(&mac.pair("Phone"));
    let long = || Some("é".repeat(MAX_LINE));
    let much = UsageWindow { label: long(), ..window(300, 255) };
    *meter.usage.lock().unwrap() = Usage { now: None, programs: vec![ProgramUsage { program: "claude".into(), plan: long(), error: long(), windows: vec![much; MAX_USAGE_WINDOWS + 9], ..ProgramUsage::default() }] };
    let told = session.usage(false, LONG).unwrap().programs.remove(0);
    assert_eq!((told.windows.len(), told.windows[0].used_pct), (MAX_USAGE_WINDOWS, 100));
    for (text, most) in [(told.plan, MAX_USAGE_WORDS), (told.windows[0].label.clone(), MAX_USAGE_WORDS), (told.error, MAX_LINE)] {
        assert!(text.is_some_and(|text| text.len() <= most && text.ends_with('…')));
    }
}

/// The Mac may have to ask somebody who is far away.
#[test]
fn it_holds_up_nothing_else() {
    let (mac, meter) = meter();
    let session = mac.session(&mac.pair("Phone"));
    std::thread::scope(|scope| {
        let hold = meter.usage.lock().unwrap();
        for _ in 0..MAX_ERRANDS {
            scope.spawn(|| session.usage(false, LONG));
        }
        until("all were asked for", || mac.host.done.lock().unwrap().len() == MAX_ERRANDS);
        assert!(session.request(Request::Ping, LONG).unwrap().ok);
        assert!(refused(session.usage(false, LONG)).contains("busy with 4"));
        drop(hold);
    });
}

/// Else a question of macOS would stay on the screen for nobody.
#[test]
fn a_host_is_told_that_the_phone_is_gone() {
    let (mac, meter) = meter();
    meter.slow.store(true, Ordering::Relaxed);
    let session = mac.session(&mac.pair("Phone"));
    let done = || mac.host.done.lock().unwrap().clone();
    std::thread::scope(|scope| {
        scope.spawn(|| session.usage(false, LONG));
        until("it was asked for", || done() == ["usage false"]);
        session.close();
        until("it was given up", || done() == ["usage false", "given up"]);
    });
}

#[test]
fn a_mac_without_it_says_so() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    assert_eq!(refused(session.usage(true, LONG)), "this NyX does not know how much of their limits the agents have used");
}
