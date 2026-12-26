//! Pilot over a page of Chrome's: the scenarios are in `webview::pilotshown`.
//! The page is seen in the view the app has for it, in no window: no test here
//! runs on the main thread, which a window needs.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send, msg_send_id};

use super::super::super::view::{Chrome, mouse_away};
use super::*;
use crate::webview::Frame;
use crate::webview::browser;
use crate::webview::pilotshown::{JOINED, PAGE, Picks, SCENARIOS, Stage};

fn shows(name: &str) {
    let (_, test) = SCENARIOS.into_iter().find(|(n, _)| *n == name).unwrap();
    test(&mut Rig::new());
}

macro_rules! shows {
    ($($test:ident $name:literal),*) => {$(
        #[test]
        #[ignore = "needs a browser"]
        fn $test() {
            shows($name);
        }
    )*};
}

shows!(
    pilot_web_press "pilot-web-press", pilot_web_kinds "pilot-web-kinds", pilot_web_secrets "pilot-web-secrets", pilot_web_private "pilot-web-private",
    pilot_web_follows "pilot-web-follows", pilot_web_alike "pilot-web-alike", pilot_web_taken_over "pilot-web-taken-over", pilot_web_leaves "pilot-web-leaves",
    pilot_web_late "pilot-web-late", pilot_web_unread "pilot-web-unread", pilot_web_zoomed "pilot-web-zoomed", pilot_web_barriers "pilot-web-barriers",
    pilot_web_answers "pilot-web-answers", pilot_web_rests "pilot-web-rests", pilot_web_moved "pilot-web-moved", pilot_web_reused "pilot-web-reused",
    pilot_web_renamed "pilot-web-renamed", pilot_web_fields "pilot-web-fields", pilot_web_unseen "pilot-web-unseen"
);

/// With an agent beside the page. What gives it the draft and answers it is the
/// app's own code, which the program for WebKit does not have: only a `#[test]`
/// is left out of that.
macro_rules! joined {
    ($($test:ident $name:literal),*) => {$(
        #[test]
        #[ignore = "needs a browser"]
        fn $test() {
            let (name, test, says) = JOINED.into_iter().find(|(n, ..)| *n == $name).unwrap();
            test(&mut Rig::new(), &mut crate::app::PanesOfPilot::new(name.trim_start_matches("pilot-"), says));
        }
    )*};
}

joined!(pilot_scenario_button "pilot-scenario-button", pilot_scenario_alike "pilot-scenario-alike");

#[test]
fn pilot_web_scenarios_all_run_here() {
    let text = include_str!("tests_pilot.rs");
    for name in SCENARIOS.map(|(name, _)| name).into_iter().chain(JOINED.map(|(name, ..)| name)) {
        assert!(text.contains(&format!("{} \"{name}\"", name.replace('-', "_"))), "{name}");
    }
}

impl Picks for Rig {
    fn stage(&mut self) -> Stage {
        // SAFETY: AppKit's messages with the types it declares, on views of
        // this thread alone.
        let stage = self.view.get_or_insert_with(|| unsafe {
            let plain = || -> Retained<AnyObject> {
                let frame = Frame { x: 0.0, y: 0.0, w: PAGE.0, h: PAGE.1 };
                msg_send_id![msg_send_id![class!(NSView), alloc], initWithFrame: frame]
            };
            let (around, content) = (plain(), plain());
            let _: () = msg_send![&around, addSubview: &*content];
            let page = Chrome::view_of(&content, 1, &self.tab).expect("a view");
            let frame = Frame { x: 0.0, y: 0.0, w: PAGE.0, h: PAGE.1 };
            let _: () = msg_send![&page, setFrame: frame];
            let _: () = msg_send![&page, setHidden: objc2::runtime::Bool::NO];
            Stage { page, around, content, window: 0 }
        });
        stage.clone()
    }

    fn ask(&mut self, tag: u64, script: &str) {
        self.send(Msg::Eval { tag, script: script.into(), gesture: false });
    }

    fn document(&self) -> u64 {
        self.page.document()
    }

    fn told(&mut self) -> Vec<Event> {
        // Those of the views come another way than those of the page.
        let ours = |event: &Event| matches!(event, Event::PilotMoved { .. } | Event::PilotPressed { .. });
        self.pilot.extend(browser::take_events().into_iter().filter(ours));
        std::mem::take(&mut self.pilot)
    }

    fn mouse_away(&mut self, on: bool) {
        mouse_away(&self.stage().page, on);
    }

    fn zoom(&mut self, to: f64) {
        self.send(Msg::Zoom(to));
    }
}
