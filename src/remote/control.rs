//! Whether a phone may click and type anywhere on this Mac: a switch of its own, in
//! memory alone. It is off when NyX starts, and on for the phones that were paired as
//! it was turned on: one that pairs later has to be let as well. Nothing is saved, so
//! that a Mac nobody sits at is not open to a phone after a crash or an update.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use nyx_remote::DeviceId;

pub const OFF: &str = "View only: turn on “Let phones control the whole screen” in the Phone panel on the Mac to do something here";
pub const LATER: &str = "This phone was paired after phones were let control the Mac: turn “Let phones control the whole screen” off and on again in the Phone panel";
pub const SEEN_FIRST: &str = "Look at the screen from this phone first: it is controlled only while it is seen";
pub const NEEDS_ACCESS: &str = "NyX needs Accessibility permission on this Mac: System Settings › Privacy & Security › Accessibility";
pub const NEEDS_SIGHT: &str = "Turn on “Let phones see the whole screen” first: a phone controls only what it sees";
pub const STOPPED: &str = "Control was stopped on the Mac";
/// It was removed, while others may go on.
pub const REMOVED: &str = "This phone is not paired any more";
pub const MOVED: &str = "The screens of the Mac changed just then: look again";
pub const NO_KEYS: &str = "Another window on the Mac has the keys now, so the rest was not typed";
pub const AWAY: &str = "This Mac is locked, or its screen saver runs: a phone does nothing there until somebody unlocks it at the Mac";
pub const COVERED: &str = "This window did not come to the front on the Mac, so nothing was done";
pub const ENDLESS: &str = "This took too long on the Mac, so the rest was not done";
pub const NO_PAGE: &str = "Only a web page goes back, forward or reloads";
/// What stops it from anywhere on the Mac.
pub const STOP_KEYS: &str = "⌃⌥⌘.";

/// Whether what a phone began may go on: until it is ended, and what is said then. All
/// that have the same one hear it at once, on whichever thread they are.
#[derive(Clone, Debug, Default)]
pub struct Permit(Arc<OnceLock<&'static str>>);

impl Permit {
    /// The first reason stays.
    pub fn end(&self, why: &'static str) {
        let _ = self.0.set(why);
    }

    pub fn over(&self) -> Option<&'static str> {
        self.0.get().copied()
    }
}

/// The phones that may, each with a permit of its own. The threads of the server look
/// here first, so that any other phone costs the thread of the windows nothing.
#[derive(Clone, Default)]
pub struct Gate(Arc<Mutex<BTreeMap<DeviceId, Permit>>>);

impl Gate {
    fn phones(&self) -> MutexGuard<'_, BTreeMap<DeviceId, Permit>> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Whether `phone` may do something, or what it is told.
    pub fn may(&self, phone: DeviceId) -> Result<Permit, &'static str> {
        let phones = self.phones();
        match phones.get(&phone) {
            Some(permit) => Ok(permit.clone()),
            None if phones.is_empty() => Err(OFF),
            None => Err(LATER),
        }
    }
}

#[derive(Default)]
pub struct Control {
    gate: Gate,
    /// Those of which it was said that they did something since it was turned on.
    told: BTreeSet<DeviceId>,
}

impl Control {
    pub fn gate(&self) -> Gate {
        self.gate.clone()
    }

    pub fn on(&self) -> bool {
        !self.gate.phones().is_empty()
    }

    /// Lets `phones`, those that are paired now. With none it stays off.
    pub fn turn_on(&mut self, phones: impl IntoIterator<Item = DeviceId>) {
        self.stop();
        *self.gate.phones() = phones.into_iter().map(|phone| (phone, Permit::default())).collect();
    }

    /// Whether it was on. What is under way ends now.
    pub fn stop(&mut self) -> bool {
        self.told.clear();
        let phones = std::mem::take(&mut *self.gate.phones());
        phones.values().for_each(|permit| permit.end(STOPPED));
        !phones.is_empty()
    }

    /// `phone` is not paired any more: what it does ends now. Whether that turned it off.
    pub fn forget(&mut self, phone: DeviceId) -> bool {
        let mut phones = self.gate.phones();
        let gone = phones.remove(&phone);
        self.told.remove(&phone);
        gone.map(|permit| permit.end(REMOVED)).is_some() && phones.is_empty()
    }

    /// Only these are paired by now. Whether that turned it off.
    pub fn keep(&mut self, paired: &[DeviceId]) -> bool {
        let gone: Vec<_> = self.gate.phones().keys().filter(|phone| !paired.contains(phone)).copied().collect();
        let was = self.on();
        for phone in gone {
            self.forget(phone);
        }
        was && !self.on()
    }

    pub fn lets(&self, phone: DeviceId) -> bool {
        self.gate.phones().contains_key(&phone)
    }

    /// As [`Gate::may`].
    pub fn may(&self, phone: DeviceId) -> Result<Permit, &'static str> {
        self.gate.may(phone)
    }

    /// `phone` does something: whether that is the first time, which is noted.
    pub fn first(&mut self, phone: DeviceId) -> bool {
        self.told.insert(phone)
    }
}

/// "Pixel 9 can control this Mac", of the phones with these names.
pub fn says(names: &[String]) -> Option<String> {
    let who = match names {
        [] => return None,
        [one] => one.clone(),
        [one, other] => format!("{one} and {other}"),
        [one, others @ ..] => format!("{one} and {} other phones", others.len()),
    };
    Some(format!("{who} can control this Mac"))
}

#[cfg(test)]
mod tests {
    use super::super::panel::{CONTROL, SEE_SCREEN};
    use super::super::tests::phone;
    use super::*;

    fn ids() -> [DeviceId; 3] {
        ["a1", "b2", "c3"].map(|id| phone(id, "").id)
    }

    #[test]
    fn it_is_off_until_it_is_turned_on_and_a_later_phone_has_none_of_it() {
        let [one, two, late] = ids();
        let mut control = Control::default();
        assert_eq!((control.on(), control.may(one).err()), (false, Some(OFF)));
        control.turn_on([]);
        assert!(!control.on(), "there is no phone to let");
        control.turn_on([one, two]);
        assert!(control.may(one).unwrap().over().is_none() && control.may(two).is_ok());
        assert_eq!(control.may(late).err(), Some(LATER));
        control.turn_on([one, two, late]);
        assert!(control.may(late).is_ok());
    }

    #[test]
    fn stopping_ends_what_is_under_way_and_turning_it_on_again_does_not_bring_it_back() {
        let [one, ..] = ids();
        let mut control = Control::default();
        control.turn_on([one]);
        let began = control.may(one).unwrap();
        assert!(control.stop() && !control.stop());
        assert_eq!(control.may(one).err(), Some(OFF));
        control.turn_on([one]);
        assert_eq!((began.over(), control.may(one).unwrap().over()), (Some(STOPPED), None));
    }

    #[test]
    fn a_phone_that_is_removed_takes_its_right_with_it() {
        let [one, two, _] = ids();
        let mut control = Control::default();
        control.turn_on([one, two]);
        let (first, permit) = (control.may(one).unwrap(), control.may(two).unwrap());
        assert!(!control.keep(&[two]) && !control.lets(one) && control.on());
        // What it was doing ends, and what the other does goes on.
        assert_eq!((first.over(), permit.over()), (Some(REMOVED), None));
        // The threads of the server see the same.
        assert!(control.gate().may(one).err() == Some(LATER) && control.gate().may(two).is_ok());
        assert!(control.keep(&[]) && !control.on() && permit.over() == Some(REMOVED));
        assert!(!control.keep(&[]), "it was off already");
    }

    #[test]
    fn it_is_noted_once_that_a_phone_did_something() {
        let [one, two, _] = ids();
        let mut control = Control::default();
        control.turn_on([one, two]);
        assert_eq!((control.first(one), control.first(one), control.first(two)), (true, false, true));
        control.turn_on([one]);
        assert!(control.first(one), "and again after it was turned on anew");
    }

    #[test]
    fn who_can_is_said_in_words() {
        let of = |names: &[&str]| says(&names.iter().map(|name| name.to_string()).collect::<Vec<_>>());
        assert_eq!(of(&[]), None);
        assert_eq!(of(&["Nothing Phone"]).as_deref(), Some("Nothing Phone can control this Mac"));
        assert_eq!(of(&["A", "B"]).as_deref(), Some("A and B can control this Mac"));
        assert_eq!(of(&["A", "B", "C"]).as_deref(), Some("A and 2 other phones can control this Mac"));
    }

    #[test]
    fn a_refusal_names_its_switch() {
        assert!(OFF.contains(CONTROL) && LATER.contains(CONTROL) && NEEDS_SIGHT.contains(SEE_SCREEN));
    }
}
