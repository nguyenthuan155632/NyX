//! The hand of a phone on a window or a screen: which button, where, and what is
//! held down with it.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::limits::MAX_ACTS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LookButton {
    #[default]
    Left,
    Right,
    Middle,
}

/// A place in a picture: `x` from the left and `y` from the top, each from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookPlace {
    pub x: f64,
    pub y: f64,
}

/// What is held down with a click or a key. As JSON it is a list of those that
/// are, such as `["cmd","shift"]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<Held>", into = "Vec<Held>")]
pub struct LookMods {
    pub cmd: bool,
    pub opt: bool,
    pub ctrl: bool,
    pub shift: bool,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Held {
    Cmd,
    Opt,
    Ctrl,
    Shift,
}

impl LookMods {
    pub const NONE: Self = Self { cmd: false, opt: false, ctrl: false, shift: false };

    pub fn is_none(&self) -> bool {
        *self == Self::NONE
    }
}

impl From<Vec<Held>> for LookMods {
    fn from(held: Vec<Held>) -> Self {
        let has = |one| held.contains(&one);
        Self { cmd: has(Held::Cmd), opt: has(Held::Opt), ctrl: has(Held::Ctrl), shift: has(Held::Shift) }
    }
}

impl From<LookMods> for Vec<Held> {
    fn from(mods: LookMods) -> Self {
        let all = [(mods.cmd, Held::Cmd), (mods.opt, Held::Opt), (mods.ctrl, Held::Ctrl), (mods.shift, Held::Shift)];
        all.into_iter().filter_map(|(down, held)| down.then_some(held)).collect()
    }
}

/// How often a connection did something to a window or a screen in the last second.
#[derive(Default)]
pub(crate) struct Pace(VecDeque<Instant>);

impl Pace {
    /// Whether one more is done at `now`. One that is not does not count.
    pub(crate) fn takes(&mut self, now: Instant) -> bool {
        while self.0.front().is_some_and(|at| now.saturating_duration_since(*at) >= Duration::from_secs(1)) {
            self.0.pop_front();
        }
        let room = self.0.len() < MAX_ACTS;
        if room {
            self.0.push_back(now);
        }
        room
    }
}
