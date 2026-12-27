//! The panel that pairs a phone: what it shows, which phone is lit in it, and
//! what its buttons and keys do. Plain state: `ui::phone` draws it, and
//! `app::remote::shown` does what is chosen in it.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use nyx_remote::{Device, DeviceId};

use super::qr::Qr;
use crate::sidebar_menu::Mods;
use crate::swarmlist::Press;

/// What can be done from the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    TurnOn,
    TurnOff,
    /// Asks whether to remove this phone.
    Remove(DeviceId),
    /// Removes it, once that was asked.
    Confirm(DeviceId),
    Keep,
    /// Copies the link that the QR code has.
    CopyLink,
    /// Keeps this pane on the Mac: phones neither see nor use it.
    Hide(u64),
    /// Lets the phones have it again.
    Show(u64),
    /// Whether phones get pictures of NyX's pages and windows from now on.
    Pages(bool),
    /// And of a whole screen.
    Screen(bool),
    /// Whether they send any.
    Pictures(bool),
    /// Whether those that are paired now click and type anywhere on this Mac.
    Control(bool),
}

impl Deed {
    /// Whether it gives phones something, or takes one away: only the person at the Mac
    /// does that, and no phone with the mouse in its hand.
    pub fn is_for_the_mac(self) -> bool {
        match self {
            Deed::TurnOn | Deed::Confirm(_) | Deed::CopyLink | Deed::Show(_) => true,
            Deed::Pages(on) | Deed::Screen(on) | Deed::Pictures(on) | Deed::Control(on) => on,
            Deed::TurnOff | Deed::Remove(_) | Deed::Keep | Deed::Hide(_) => false,
        }
    }

    /// The words on its button.
    pub fn says(self) -> &'static str {
        match self {
            Deed::TurnOn | Deed::Pages(true) | Deed::Screen(true) | Deed::Pictures(true) | Deed::Control(true) => "Turn on",
            Deed::TurnOff | Deed::Pages(false) | Deed::Screen(false) | Deed::Pictures(false) => "Turn off",
            Deed::Control(false) => "Stop",
            Deed::Remove(_) | Deed::Confirm(_) => "Remove",
            Deed::Keep => "Keep",
            Deed::CopyLink => "Copy link",
            Deed::Hide(_) => "Keep on the Mac",
            Deed::Show(_) => "Let phones see it",
        }
    }
}

/// Whether phones can reach NyX.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Off,
    On,
    /// It is on, and Tailscale is asked for the way of the phones.
    Asking,
    /// It is on, and there is no way for a phone to get here: why, and what to
    /// do about it.
    Waiting(String),
    /// It is to be on, and is not: why.
    Failed(String),
    /// Another NyX runs on this Mac, which has the phones.
    Elsewhere,
}

/// Why nobody can pair for `left`, as it is said in the panel and by
/// `nyx remote pair`.
pub fn paused(left: Duration) -> String {
    let minutes = left.as_secs().div_ceil(60).max(1);
    format!("Pairing is paused for about {minutes} minute{} after too many wrong codes.", if minutes == 1 { "" } else { "s" })
}

/// The code that pairs a phone now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub text: String,
    /// Seconds it is still good for.
    pub left: u64,
    pub qr: Option<Arc<Qr>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phone {
    pub id: DeviceId,
    pub name: String,
    pub connected: bool,
    pub seen: String,
}

/// The pane that has the focus, when an agent is in it or it is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Talk {
    pub pane: u64,
    /// Its agent.
    pub name: Option<&'static str>,
    /// It stays on the Mac.
    pub kept: bool,
}

/// What phones may look at, and whether they send pictures and files. A refusal names the switch with the same words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sights {
    pub pages: bool,
    pub screen: bool,
    pub pictures: bool,
    /// Never in the config: it is off when NyX starts.
    pub control: bool,
}

pub const SEE_PAGES: &str = "Let phones see NyX's pages and windows";
pub const SEE_SCREEN: &str = "Let phones see the whole screen";
/// It needs the one before it.
pub const CONTROL: &str = "Let phones control the whole screen";
pub const SEND_PICTURES: &str = "Let phones send pictures and files";

/// What the panel shows besides its own state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub status: Status,
    pub code: Option<Code>,
    /// Why there is no code that a phone could pair with.
    pub paused: Option<String>,
    /// What to type on the phone for this Mac: its name in Tailscale.
    pub place: String,
    pub phones: Vec<Phone>,
    /// Of each window its own.
    pub talk: Option<Talk>,
    pub sights: Sights,
    /// Who can control this Mac at this moment, in words.
    pub controls: Option<String>,
    /// What just happened, such as "Paired with Pixel 9".
    pub said: Option<String>,
}

/// The panel of one window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    pub open: bool,
    lit: Option<DeviceId>,
    /// The phone it asks about, whether to remove it.
    pub asks: Option<DeviceId>,
}

impl Panel {
    pub fn open() -> Self {
        Self { open: true, ..Self::default() }
    }

    /// `phones` are paired now: it does not ask about one that is gone.
    pub fn sees(&mut self, phones: &[Phone]) {
        let there = |id: &DeviceId| phones.iter().any(|phone| phone.id == *id);
        self.lit = self.lit.filter(there);
        self.asks = self.asks.filter(there);
    }

    pub fn is_lit(&self, id: DeviceId) -> bool {
        self.lit == Some(id)
    }

    /// To the phone `by` further, round at the ends.
    pub fn step(&mut self, phones: &[Phone], by: isize) {
        self.asks = None;
        let n = phones.len() as isize;
        if n == 0 {
            return;
        }
        let at = phones.iter().position(|phone| self.lit == Some(phone.id));
        let to = at.map_or(if by > 0 { 0 } else { n - 1 }, |at| (at as isize + by).rem_euclid(n));
        self.lit = phones.get(to as usize).map(|phone| phone.id);
    }

    /// What a key does. What removes a phone takes ⌘, and is asked about first.
    pub fn deed(&self, status: &Status, press: Press, mods: Mods) -> Option<Deed> {
        let plain = mods == Mods::default();
        match (press, self.asks) {
            (Press::Enter, Some(id)) if plain => Some(Deed::Confirm(id)),
            (Press::Enter, None) if plain && matches!(status, Status::Off | Status::Failed(_)) => Some(Deed::TurnOn),
            (Press::Backspace, None) if mods == (Mods { cmd: true, ..Mods::default() }) => self.lit.map(Deed::Remove),
            _ => None,
        }
    }
}

/// `code` in two halves, which is easier to read and to type.
pub fn spaced(code: &str) -> String {
    match code.split_at_checked(code.len() / 2) {
        Some((first, second)) => format!("{first} {second}"),
        None => code.into(),
    }
}

/// A paired device as a row, at `now`; `offset` is that of the local time.
pub fn phone(device: &Device, now: SystemTime, offset: i64) -> Phone {
    let seen = match crate::history::age(super::unix(now), super::unix(device.last_seen), offset) {
        _ if device.connected => "Connected".into(),
        _ if device.awaited => "Has not connected yet".into(),
        age if age == "now" => "Here just now".into(),
        age if age.ends_with(['m', 'h', 'd']) => format!("Last here {age} ago"),
        day => format!("Last here {day}"),
    };
    Phone { id: device.id, name: device.name.clone(), connected: device.connected, seen }
}

/// What is typed on a phone for this Mac: the first of `hosts`, and the port
/// where a phone would not look by itself.
pub fn place(hosts: &[String], port: u16) -> String {
    let host = hosts.first().map_or("", String::as_str);
    if port == crate::config::REMOTE_PORT { host.into() } else { format!("{host}:{port}") }
}

/// Seconds until `expires`, a begun one as a whole.
pub fn left(expires: SystemTime, now: SystemTime) -> u64 {
    let left = expires.duration_since(now).unwrap_or(Duration::ZERO);
    left.as_secs() + u64::from(left.subsec_nanos() > 0)
}

#[cfg(test)]
mod tests {
    use super::super::tests::phone as device;
    use super::*;

    const CMD: Mods = Mods { cmd: true, shift: false, alt: false, ctrl: false };
    const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };

    fn phones() -> [Phone; 2] {
        [device("ab12", "Pixel 9"), device("cd34", "Tablet")].map(|d| phone(&d, d.last_seen, 0))
    }

    #[test]
    fn what_gives_phones_something_is_for_the_person_at_the_mac() {
        let id = phones()[0].id;
        for gives in [Deed::TurnOn, Deed::Confirm(id), Deed::CopyLink, Deed::Show(1), Deed::Pages(true), Deed::Screen(true), Deed::Pictures(true), Deed::Control(true)] {
            assert!(gives.is_for_the_mac(), "{gives:?}");
        }
        // Whatever stops a phone works at any moment.
        for stops in [Deed::TurnOff, Deed::Remove(id), Deed::Keep, Deed::Hide(1), Deed::Pages(false), Deed::Screen(false), Deed::Pictures(false), Deed::Control(false)] {
            assert!(!stops.is_for_the_mac(), "{stops:?}");
        }
    }

    #[test]
    fn a_phone_is_removed_only_once_that_was_asked() {
        let [first, second] = phones();
        let mut panel = Panel::open();
        let deed = |panel: &Panel, press, mods| panel.deed(&Status::On, press, mods);
        assert_eq!(deed(&panel, Press::Backspace, CMD), None, "none is lit");
        panel.step(&phones(), 1);
        assert_eq!(deed(&panel, Press::Backspace, NONE), None);
        assert_eq!(deed(&panel, Press::Enter, NONE), None);
        assert_eq!(deed(&panel, Press::Backspace, CMD), Some(Deed::Remove(first.id)));
        panel.asks = Some(first.id);
        assert_eq!(deed(&panel, Press::Enter, NONE), Some(Deed::Confirm(first.id)));
        // Another row: it asks no more.
        panel.step(&phones(), 1);
        assert!(panel.is_lit(second.id) && panel.asks.is_none());
        panel.step(&phones(), 1);
        assert!(panel.is_lit(first.id), "round at the end");
        // The phone went by itself while it was asked about.
        panel.asks = Some(first.id);
        panel.sees(&phones()[1..]);
        assert_eq!(panel, Panel::open());
        panel.step(&[], 1);
        assert_eq!(panel, Panel::open());
    }

    #[test]
    fn return_turns_on_what_is_off() {
        let deed = |status: &Status| Panel::open().deed(status, Press::Enter, NONE);
        assert_eq!(deed(&Status::Off), Some(Deed::TurnOn));
        assert_eq!(deed(&Status::Failed("the port is taken".into())), Some(Deed::TurnOn));
        assert_eq!((deed(&Status::On), deed(&Status::Elsewhere), deed(&Status::Waiting("turn it on".into()))), (None, None, None));
    }

    #[test]
    fn when_a_phone_was_here_is_said_in_words() {
        let mut d = device("ab12", "Pixel 9");
        let after = |d: &Device, secs| phone(d, d.last_seen + Duration::from_secs(secs), 0).seen;
        assert_eq!(after(&d, 5), "Here just now");
        assert_eq!(after(&d, 7_200), "Last here 2h ago");
        assert_eq!(after(&d, 30 * 86_400), "Last here 15 Jan");
        d.awaited = true;
        assert_eq!(after(&d, 5), "Has not connected yet");
        d.connected = true;
        assert_eq!(after(&d, 7_200), "Connected");
    }

    #[test]
    fn how_long_pairing_is_paused_is_said_in_minutes() {
        let of = |secs| paused(Duration::from_secs(secs));
        assert_eq!(of(541), "Pairing is paused for about 10 minutes after too many wrong codes.");
        assert_eq!((of(60), of(0)), (of(1), of(1)));
        assert!(of(1).contains("about 1 minute after"));
    }

    #[test]
    fn the_port_is_said_only_when_it_is_another() {
        let hosts = ["studio.tail1234.ts.net".to_string(), "100.101.102.103".into()];
        assert_eq!(place(&hosts, 47600), "studio.tail1234.ts.net");
        assert_eq!(place(&hosts, 47601), "studio.tail1234.ts.net:47601");
    }

    #[test]
    fn a_code_is_easy_to_read_and_its_time_never_ends_early() {
        assert_eq!(spaced("ABC234"), "ABC 234");
        assert_eq!(spaced(""), " ");
        let now = SystemTime::UNIX_EPOCH;
        assert_eq!(left(now + Duration::from_millis(1_200), now), 2);
        assert_eq!(left(now, now + Duration::from_secs(5)), 0);
    }
}
