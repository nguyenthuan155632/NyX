//! A phone that controls this Mac: whether it may, where what it does goes, and that
//! the person sees it and can stop it. The rules are in `crate::remote::control`, and
//! `crate::remote::hands` is the hand itself.

mod native;

use nyx_remote::{LookAct, LookKind, LookTarget};
use winit::platform::macos::MonitorHandleExtMacOS;

use super::look::allowed_window;
use super::*;
use crate::remote::control::{self, NEEDS_ACCESS, NEEDS_SIGHT, SEEN_FIRST};
use crate::remote::hands::{Frame, keys::Keyboard, post, steps};
use crate::remote::host::{SEEING, too_late};
use crate::remote::look::Reach;

pub(super) use native::Signs;

/// How often it is seen who looks at what, while a phone may control the Mac.
const LOOKS: Duration = Duration::from_millis(500);

impl App {
    /// Lets the phones that are paired now control this Mac, or no phone any more.
    pub(super) fn let_control(&mut self, on: bool) {
        if !on {
            return self.stop_control();
        }
        if !self.config.remote.show_screen {
            self.remote.said = Some(NEEDS_SIGHT.into());
            return;
        }
        let phones: Vec<_> = self.remote.running.iter().flat_map(|running| running.server.devices()).collect();
        self.remote.control.turn_on(phones.iter().map(|phone| phone.id));
        if self.remote.control.on() {
            eprintln!("nyx: phones may control this Mac now: {}", phones.iter().map(|phone| phone.name.as_str()).collect::<Vec<_>>().join(", "));
            self.remote.said = Some(if post::allowed() { format!("{} stops it from anywhere", control::STOP_KEYS) } else { NEEDS_ACCESS.into() });
        } else {
            self.remote.said = Some("No phone is paired: pair one first".into());
        }
        self.see_control();
    }

    /// Ends it at once, also what is under way.
    pub(in crate::app) fn stop_control(&mut self) {
        if self.remote.control.stop() {
            eprintln!("nyx: phones may not control this Mac any more");
            self.say("Phones do not control this Mac any more".into());
        }
        self.see_control();
        self.show_phones();
    }

    /// Whether `phone` could click in `target` now. It asks the person nothing.
    pub(super) fn acts(&self, phone: DeviceId, seen: Result<(), String>) -> bool {
        seen.is_ok() && self.remote.control.lets(phone) && self.config.remote.show_screen && post::allowed()
    }

    /// The steps for what `phone` does to a window or a screen, if it may; `None` while
    /// the window comes to the front.
    pub(super) fn reach(&mut self, event_loop: &ActiveEventLoop, phone: DeviceId, target: LookTarget, act: &LookAct, asked: Instant) -> Result<Option<Reach>, String> {
        if too_late(asked, instance::ANSWER_WAIT.min(SEEING), Instant::now()) {
            return Err(instance::BUSY.into());
        }
        let permit = self.remote.control.may(phone)?;
        let (frame, window) = match target.kind {
            LookKind::Screen => (post::screen(self.allowed_screen(event_loop, target.id)?.native_id()), None),
            LookKind::Window => {
                let wid = allowed_window(self, target.id)?;
                (self.frame_of(wid).ok_or(crate::remote::look::NOT_THERE)?, Some(wid))
            }
            LookKind::Pane => return Err(control::NO_PAGE.into()),
        };
        // The badge is there while it is looked at, so nothing is done without one.
        let looks = self.remote.running.as_ref().map(|running| running.server.looks()).unwrap_or_default();
        if !looks.contains(&(phone, target)) {
            return Err(SEEN_FIRST.into());
        }
        if !post::allowed() {
            self.ask_for_access();
            return Err(NEEDS_ACCESS.into());
        }
        let steps = steps(act, frame, post::pointer(), &Keyboard::now())?;
        if let Some(wid) = window
            && !self.is_in_front(wid, &steps)
        {
            if let Some(win) = self.windows.get(&wid) {
                win.window.set_minimized(false);
                win.window.focus_window();
            }
            return Ok(None);
        }
        self.see_control();
        if self.remote.control.first(phone) {
            // That it did something, and never what.
            let name = self.phone_names([phone]).pop().unwrap_or_default();
            eprintln!("nyx: {name} controls this Mac");
        }
        Ok(Some(Reach { steps, permit }))
    }

    /// Has macOS tell the person where NyX gets the permission: once, as a phone that
    /// drags would have them asked again and again.
    fn ask_for_access(&self) {
        let asked = instance::state_dir().map(|dir| dir.join(crate::remote::ASKED_CONTROL));
        if asked.is_some_and(|file| std::fs::File::create_new(file).is_ok()) {
            post::ask();
        }
    }

    /// Where what NyX draws in window `wid` is on the desk.
    fn frame_of(&self, wid: WindowId) -> Option<Frame> {
        let window = &self.windows.get(&wid)?.window;
        let scale = window.scale_factor();
        let (at, size) = (window.inner_position().ok()?.to_logical::<f64>(scale), window.inner_size().to_logical::<f64>(scale));
        Some(Frame { x: at.x, y: at.y, w: size.width, h: size.height })
    }

    /// Whether window `wid` gets all of `steps`: it has the keys, and nothing lies over
    /// the places where they click.
    fn is_in_front(&self, wid: WindowId, steps: &[crate::remote::hands::Step]) -> bool {
        use crate::remote::hands::Step;
        let Some(win) = self.windows.get(&wid) else { return false };
        let points = steps.iter().filter_map(|step| match step {
            Step::To { at, .. } | Step::Down { at, .. } | Step::Up { at, .. } => Some(*at),
            _ => None,
        });
        win.focused && points.chain(steps.iter().any(|step| matches!(step, Step::Scroll { .. })).then(post::pointer)).all(|at| native::window_at(at) == listed_number(&win.window))
    }

    fn phone_names(&self, phones: impl IntoIterator<Item = DeviceId>) -> Vec<String> {
        let devices = self.remote.running.as_ref().map(|running| running.server.devices()).unwrap_or_default();
        let name = |id: DeviceId| devices.iter().find(|device| device.id == id).map(|device| device.name.clone());
        phones.into_iter().filter_map(name).collect()
    }

    /// Puts up the signs that a phone can control this Mac, or takes them down.
    pub(super) fn see_control(&mut self) {
        let on = self.remote.control.on();
        self.remote.looks_again = on.then(|| Instant::now() + LOOKS);
        let looks = self.remote.running.as_ref().filter(|_| on).map(|running| running.server.looks()).unwrap_or_default();
        let mut who: Vec<DeviceId> = looks.iter().filter(|(phone, target)| target.kind != LookKind::Pane && self.remote.control.lets(*phone)).map(|(phone, _)| *phone).collect();
        who.dedup();
        let says = control::says(&self.phone_names(who));
        self.remote.signs.keys(on, &self.proxy);
        self.remote.signs.show(says.as_deref(), &self.proxy);
        if self.remote.controls != says {
            self.remote.controls = says;
            for win in self.windows.values() {
                win.window.request_redraw();
            }
            self.show_phones();
        }
    }

    /// While it is on: whether a phone looks at the Mac by now. When to look again.
    pub(super) fn control_due(&mut self, now: Instant) -> Option<Instant> {
        if self.remote.looks_again? <= now {
            self.see_control();
        }
        self.remote.looks_again
    }

    /// Who can control this Mac now, for the badge of every window.
    pub(in crate::app) fn controlled_by(&self) -> Option<String> {
        self.remote.controls.clone()
    }

    /// Phones were paired, removed, or came and went.
    pub(super) fn control_phones(&mut self) {
        let paired: Vec<_> = self.remote.running.iter().flat_map(|running| running.server.devices()).map(|phone| phone.id).collect();
        if self.remote.control.keep(&paired) {
            eprintln!("nyx: phones may not control this Mac any more: the last one was removed");
        }
        self.see_control();
        #[cfg(debug_assertions)]
        self.control_for_a_test();
    }

    /// A build for tests turns the switch as the file `control-test` in the state folder
    /// says. No other build does, and no command turns it on: whoever runs commands in a
    /// pane could then pair a phone and have the permissions of NyX.
    #[cfg(debug_assertions)]
    fn control_for_a_test(&mut self) {
        let says = instance::state_dir().and_then(|dir| std::fs::read_to_string(dir.join("control-test")).ok());
        match says.as_deref().map(str::trim) {
            Some("on") => {
                self.config.remote.show_screen = true;
                self.let_control(true);
            }
            Some("off") => self.stop_control(),
            _ => {}
        }
    }
}
