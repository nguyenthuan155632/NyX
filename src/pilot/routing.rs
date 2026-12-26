//! Where the mouse goes while Pilot is open. `App`'s handlers ask this after
//! NyX's own controls had the pointer, whether Pilot is open or not, so the
//! rules of a press, its release and the motion between them are in one
//! place: nothing of a pick reaches the program in the pane.

use crate::capture::Capture;
use crate::ui::Hit;

/// Where a press goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// To no pane. Neither does its release, wherever that is.
    Nowhere,
    /// It picks what is under the pointer in this pane.
    Pick(u64),
    /// To this pane, which gets the release too.
    Pane(u64),
}

/// A press of the button `code` over `hit` and the pane `under` it. One that
/// goes to a pane is held in `captured`, which its release looks in; so the
/// release of any other finds nothing.
pub fn press(pilot: bool, hit: Hit, under: Option<u64>, code: u8, captured: &mut Capture) -> Press {
    if hit != Hit::None {
        return Press::Nowhere;
    }
    match under {
        Some(pane) if pilot && code == 0 => Press::Pick(pane),
        _ if pilot => Press::Nowhere,
        _ => captured.press(code, under).map_or(Press::Nowhere, Press::Pane),
    }
}

/// The pane that is told the pointer moved: the one that has a button held
/// since before Pilot opened, else the one under the pointer, but not while
/// that is to be pointed at.
pub fn motion(pilot: bool, hit: Hit, over: Option<u64>, captured: Option<u64>) -> Option<u64> {
    captured.or_else(|| over.filter(|_| hit == Hit::None && !pilot))
}
