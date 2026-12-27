//! What a phone does to a window or a screen, as the steps of a hand on the mouse and
//! the keyboard of this Mac. They are made on the thread of the windows, which knows
//! where everything is, and taken on a thread of the server ([`turn`]), one phone after the
//! other: [`post`] makes events of them.

pub mod away;
pub mod keys;
pub mod marker;
pub mod post;
pub mod turn;
pub mod ward;

use nyx_remote::{LookAct, LookButton, LookMods, LookPlace};
use unicode_segmentation::UnicodeSegmentation;

use super::control::NO_PAGE;
use keys::{Keyboard, Stroke};

/// A place on the desk, in points from the top left corner of the main screen, as
/// CoreGraphics has it. What is left of that screen, or above it, is less than 0.
pub type Point = (f64, f64);

/// Where what the phone looks at is on the desk, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Frame {
    /// The point at a place of the picture. The last of it is still inside: the one
    /// after it is on the next screen, or nowhere.
    pub fn point(&self, at: LookPlace) -> Point {
        let along = |from: f64, side: f64, part: f64| from + (part * side).min(side - 1.0).max(0.0);
        (along(self.x, self.w, at.x), along(self.y, self.h, at.y))
    }

    pub fn has(&self, (x, y): Point) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }

    pub fn middle(&self) -> Point {
        self.point(LookPlace { x: 0.5, y: 0.5 })
    }
}

/// One thing that the hand does.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// The pointer goes there, with this button down if there is one.
    To { at: Point, holds: Option<LookButton>, mods: LookMods },
    /// The button goes down, for the `click`th time in a row.
    Down { at: Point, button: LookButton, click: u8, mods: LookMods },
    Up { at: Point, button: LookButton, click: u8, mods: LookMods },
    /// In points: to the right, and down.
    Scroll { dx: i32, dy: i32 },
    Key { stroke: Stroke, down: bool, mods: LookMods },
    /// Text by itself, whatever keyboard this Mac has.
    Text(String),
    /// So many milliseconds.
    Rest(u64),
}

/// How long a program has to notice that the pointer is there, and that a button is down.
const SETTLES: u64 = 15;
/// How often the pointer moves as it drags.
const EVERY: u64 = 16;
/// Most UTF-16 units that one event takes.
const PIECE: usize = 20;
/// How long after each of them, so that no text comes faster than about a thousand
/// characters a second, and most of a long one is still to come when it is stopped.
const PACE: u64 = 20;
/// How long all of it may take: the phone waits, and so do the others.
const LONGEST: u64 = 5_500;
const TOO_LONG: &str = "This is too much to type at once: send it in parts";

/// The steps for `act` in `frame`. `pointer` is where the pointer is now.
pub fn steps(act: &LookAct, frame: Frame, pointer: Point, keyboard: &Keyboard) -> Result<Vec<Step>, String> {
    let plain = LookMods::NONE;
    let steps = match act {
        LookAct::Tap { x, y, mods } => clicks(frame.point(LookPlace { x: *x, y: *y }), LookButton::Left, 1, *mods),
        LookAct::Press { x, y, button, count, mods } => clicks(frame.point(LookPlace { x: *x, y: *y }), *button, *count, *mods),
        LookAct::Move { x, y } => vec![Step::To { at: frame.point(LookPlace { x: *x, y: *y }), holds: None, mods: plain }],
        LookAct::Drag { from, to, ms } => drag(frame.point(*from), frame.point(*to), (*ms).into()),
        LookAct::Scroll { dx, dy } => {
            // What is under the pointer scrolls, so it has to be over this.
            let there = (!frame.has(pointer)).then(|| [Step::To { at: frame.middle(), holds: None, mods: plain }, Step::Rest(SETTLES)]);
            let scroll = Step::Scroll { dx: (dx * frame.w).round() as i32, dy: (dy * frame.h).round() as i32 };
            there.into_iter().flatten().chain([scroll]).collect()
        }
        LookAct::Text(text) => typed(text, keyboard),
        LookAct::Key(key, mods) => match keyboard.stroke(*key, *mods)? {
            // A letter by itself is text.
            None if mods.shift => typed(&key.to_string().to_uppercase(), keyboard),
            None => typed(&key.to_string(), keyboard),
            Some((stroke, mods)) => pressed(stroke, mods),
        },
        LookAct::Nav(_) => return Err(NO_PAGE.into()),
    };
    let takes: u64 = steps.iter().map(|step| if let Step::Rest(ms) = step { *ms } else { 0 }).sum();
    if takes > LONGEST { Err(TOO_LONG.into()) } else { Ok(steps) }
}

fn clicks(at: Point, button: LookButton, count: u8, mods: LookMods) -> Vec<Step> {
    let there = [Step::To { at, holds: None, mods }, Step::Rest(SETTLES)];
    let click = |click| [Step::Down { at, button, click, mods }, Step::Rest(SETTLES), Step::Up { at, button, click, mods }];
    there.into_iter().chain((1..=count).flat_map(click)).collect()
}

fn drag(from: Point, to: Point, ms: u64) -> Vec<Step> {
    let (button, mods, click) = (LookButton::Left, LookMods::NONE, 1);
    // Also a quick one goes over what is between.
    let moves = (ms / EVERY).max(8);
    let rest = ms / moves;
    let mut steps = vec![Step::To { at: from, holds: None, mods }, Step::Rest(SETTLES), Step::Down { at: from, button, click, mods }];
    for i in 1..=moves {
        let part = i as f64 / moves as f64;
        let at = (from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part);
        steps.extend([Step::Rest(rest), Step::To { at, holds: Some(button), mods }]);
    }
    steps.extend([Step::Rest(SETTLES), Step::Up { at: to, button, click, mods }]);
    steps
}

/// A key with what is held down, each of those as a key of its own: ⌘Tab is over only
/// once ⌘ is let go.
fn pressed(stroke: Stroke, mods: LookMods) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut held = LookMods::NONE;
    let mine = keys::modifiers(mods);
    for (key, hold) in &mine {
        hold(&mut held, true);
        steps.push(Step::Key { stroke: *key, down: true, mods: held });
    }
    steps.extend([Step::Key { stroke, down: true, mods }, Step::Rest(SETTLES), Step::Key { stroke, down: false, mods }]);
    for (key, hold) in mine.iter().rev() {
        hold(&mut held, false);
        steps.push(Step::Key { stroke: *key, down: false, mods: held });
    }
    steps
}

/// Text in pieces that an event takes, with the keys for a new line and a tab. No
/// other control character is one that a person types.
fn typed(text: &str, keyboard: &Keyboard) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut piece = String::new();
    let give = |piece: &mut String, steps: &mut Vec<Step>| {
        if !piece.is_empty() {
            steps.extend([Step::Text(std::mem::take(piece)), Step::Rest(PACE)]);
        }
    };
    let units = |text: &str| text.encode_utf16().count();
    for part in text.replace("\r\n", "\n").graphemes(true) {
        let key = match part {
            "\n" | "\r" => Some(nyx_remote::TermKey::Enter),
            "\t" => Some(nyx_remote::TermKey::Tab),
            _ => None,
        };
        if let Some(key) = key {
            give(&mut piece, &mut steps);
            if let Ok(Some((stroke, mods))) = keyboard.stroke(key, LookMods::NONE) {
                steps.extend(pressed(stroke, mods));
            }
        } else if !part.chars().any(char::is_control) {
            if units(&piece) + units(part) > PIECE {
                give(&mut piece, &mut steps);
            }
            // A letter with a heap of marks on it is more than an event takes.
            for c in part.chars() {
                if units(&piece) + c.len_utf16() > PIECE {
                    give(&mut piece, &mut steps);
                }
                piece.push(c);
            }
        }
    }
    give(&mut piece, &mut steps);
    steps
}

#[cfg(test)]
mod tests;
