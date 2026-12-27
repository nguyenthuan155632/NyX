//! A phone that controls this Mac: whether it may, where what it does goes, and that
//! the person sees it and can stop it. The rules are in `crate::remote::control`, and
//! `crate::remote::hands` is the hand itself.

mod native;

use nyx_remote::{LookAct, LookKind, LookTarget};
use winit::platform::macos::MonitorHandleExtMacOS;

use super::look::allowed_window;
use super::*;
use crate::remote::control::{self, AWAY, ENDLESS, MOVED, NEEDS_ACCESS, NEEDS_SIGHT, NO_KEYS, Permit, SEEN_FIRST};
use crate::remote::hands::{Frame, Step, away, keys::Keyboard, post, steps, ward};
use crate::remote::hands::turn::OVER;
use crate::remote::host::{SEEING, too_late};
use crate::remote::look::{NOT_THERE, Reach, SCREEN_OFF};

pub(super) use native::Signs;

/// How often it is seen who looks at what, while a phone may control the Mac.
const LOOKS: Duration = Duration::from_millis(500);
/// How often it is seen whether a phone may still do what it does at this moment. What
/// happens on this thread is seen at once.
const AGAIN: Duration = Duration::from_millis(50);
/// So long after a phone did something a click or a key may still be of it.
const LATE: Duration = Duration::from_millis(300);

/// What a phone does at this moment: a drag takes its time, and so does a long text.
pub(super) struct Doing {
    phone: DeviceId,
    target: LookTarget,
    /// Where that was as it began.
    frame: Frame,
    /// It types, and so only where the keys were as it began.
    types: bool,
    touch: ward::Touch,
    began: Instant,
    act: Permit,
}

impl Doing {
    /// Whether it may go on, with the target being there now, `has_keys` for a window.
    fn goes_on(&self, frame: Frame, has_keys: Option<bool>) -> Result<(), &'static str> {
        match has_keys {
            // A window goes along when it is dragged by its title. A screen does not.
            None if frame != self.frame => Err(MOVED),
            Some(false) if self.types => Err(NO_KEYS),
            _ => Ok(()),
        }
    }
}

/// Whether a click or a key that comes `now` may be of a phone, which does something at
/// this moment or `did` so last.
fn may_be_of_a_phone(doing: bool, did: Option<Instant>, now: Instant) -> bool {
    doing || did.is_some_and(|at| now.saturating_duration_since(at) < LATE)
}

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
            away::watch();
        }
        self.see_control();
        self.remote.said = Some(match (self.remote.control.on(), post::allowed()) {
            (false, _) => "No phone is paired: pair one first".into(),
            (true, false) => NEEDS_ACCESS.into(),
            (true, true) if self.remote.signs.has_keys() => format!("{} stops it from anywhere", control::STOP_KEYS),
            (true, true) => format!("The menu bar has a button that stops it. {} do not: another program has them", control::STOP_KEYS),
        });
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
        let (frame, window) = self.reachable(event_loop, phone, target)?;
        if away::is_away() {
            return Err(AWAY.into());
        }
        if !post::allowed() {
            self.ask_for_access();
            return Err(NEEDS_ACCESS.into());
        }
        let pointer = post::pointer();
        let steps = steps(act, frame, pointer, &Keyboard::now())?;
        let touch = ward::Touch::of(&steps, pointer);
        self.leaves_panels(&touch)?;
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
        let types = steps.iter().any(|step| matches!(step, Step::Text(_) | Step::Key { .. }));
        let act = Permit::default();
        self.remote.doing = Some(Doing { phone, target, frame, types, touch, began: Instant::now(), act: act.clone() });
        Ok(Some(Reach { steps, permits: [permit, act] }))
    }

    /// Where `target` is, and which window it is, if `phone` may do something to it at
    /// this moment: it is asked before anything is done, and again and again meanwhile.
    fn reachable(&self, event_loop: &ActiveEventLoop, phone: DeviceId, target: LookTarget) -> Result<(Frame, Option<WindowId>), &'static str> {
        self.remote.control.may(phone)?;
        if !self.config.remote.show_screen {
            return Err(SCREEN_OFF);
        }
        let (frame, window) = match target.kind {
            LookKind::Screen => (post::screen(self.allowed_screen(event_loop, target.id)?.native_id()), None),
            LookKind::Window => {
                let wid = allowed_window(self, target.id)?;
                (self.frame_of(wid).ok_or(NOT_THERE)?, Some(wid))
            }
            LookKind::Pane => return Err(control::NO_PAGE),
        };
        if frame.w < 1.0 || frame.h < 1.0 {
            return Err(NOT_THERE);
        }
        // The badge is there while it is looked at, so nothing is done without one.
        let looks = self.remote.running.as_ref().map(|running| running.server.looks()).unwrap_or_default();
        if !looks.contains(&(phone, target)) {
            return Err(SEEN_FIRST);
        }
        Ok((frame, window))
    }

    /// Ends what a phone does at this moment when it may not go on: a private page came
    /// into sight, a pane is kept from now on, a screen went, the phone looks away.
    pub(super) fn doing_due(&mut self, event_loop: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        let doing = self.remote.doing.as_ref()?;
        let goes_on = self.reachable(event_loop, doing.phone, doing.target).and_then(|(frame, window)| {
            let has_keys = window.map(|wid| self.windows.get(&wid).is_some_and(|win| win.focused));
            doing.goes_on(frame, has_keys)?;
            self.leaves_panels(&doing.touch)
        });
        // Nothing looks after it from here on, so it ends.
        let late = now.saturating_duration_since(doing.began) > OVER;
        if let Err(why) = goes_on.and(if late { Err(ENDLESS) } else { Ok(()) }) {
            doing.act.end(why);
            self.remote.doing = None;
        }
        self.remote.doing.as_ref().map(|_| now + AGAIN)
    }

    /// Whether `touch` leaves the Phone panels alone that are open.
    fn leaves_panels(&self, touch: &ward::Touch) -> Result<(), &'static str> {
        let uses = |(wid, win): (&WindowId, &Win)| {
            let whole = self.frame_of(*wid).unwrap_or(Frame { x: 0.0, y: 0.0, w: 0.0, h: 0.0 });
            // One that is not drawn yet can be anywhere in the window.
            let panel = win.chrome.as_ref().and_then(|(_, layout)| layout.hits.iter().find(|(_, hit)| *hit == Hit::Phone)).map_or(whole, |(rect, _)| {
                let points = |px: f32| f64::from(px / win.scale());
                Frame { x: whole.x + points(rect.x), y: whole.y + points(rect.y), w: points(rect.w), h: points(rect.h) }
            });
            touch.uses(&ward::Open { panel, has_keys: win.focused }, |at| native::window_at(at) == listed_number(&win.window))
        };
        if self.windows.iter().filter(|(_, win)| win.phone.open).any(uses) { Err(ward::PANEL) } else { Ok(()) }
    }

    /// Whether what is clicked or typed `now` may come from a phone: what it does is
    /// looked at before, and the panel may have opened since.
    pub(super) fn is_by_a_phone(&self, now: Instant) -> bool {
        may_be_of_a_phone(self.remote.doing.is_some(), self.remote.did, now)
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
    fn is_in_front(&self, wid: WindowId, steps: &[Step]) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_on_only_where_it_began() {
        let frame = Frame { x: 0.0, y: 0.0, w: 100.0, h: 50.0 };
        let phone = crate::remote::tests::phone("a1", "").id;
        let doing = |types| Doing { phone, target: LookTarget::screen(1), frame, types, touch: Default::default(), began: Instant::now(), act: Permit::default() };
        let other = Frame { x: 100.0, ..frame };
        assert_eq!((doing(false).goes_on(frame, None), doing(false).goes_on(other, None)), (Ok(()), Err(MOVED)));
        // A window that is dragged by its title is where the hand takes it.
        assert_eq!(doing(false).goes_on(other, Some(true)), Ok(()));
        let now = Instant::now();
        assert_eq!((may_be_of_a_phone(true, None, now), may_be_of_a_phone(false, None, now)), (true, false));
        assert_eq!((may_be_of_a_phone(false, Some(now), now + LATE / 2), may_be_of_a_phone(false, Some(now), now + LATE)), (true, false));
        assert_eq!((doing(true).goes_on(frame, Some(true)), doing(true).goes_on(frame, Some(false))), (Ok(()), Err(NO_KEYS)));
    }
}
