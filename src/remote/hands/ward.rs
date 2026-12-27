//! What the hand of a phone leaves alone: the Phone panel of NyX. It pairs phones and
//! says what they may do, which is for the person at the Mac to say.

use super::{Frame, Point, Step};

pub const PANEL: &str = "The Phone panel of NyX is for whoever sits at the Mac: close it with Esc, or with a click beside it";

/// For the person at the Mac, whose click may be that of a phone.
pub const NOT_NOW: &str = "A phone uses the mouse and the keyboard of this Mac just now: try again in a moment";

/// The key that closes the panel.
const ESC: u16 = 53;

/// Where a phone would click, drag or scroll, and whether it would type.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Touch {
    points: Vec<Point>,
    types: bool,
}

/// A window of NyX in which the panel is open.
pub struct Open {
    /// Where the panel is on the desk.
    pub panel: Frame,
    /// The window has the keys.
    pub has_keys: bool,
}

impl Touch {
    /// That of `steps`. `pointer` is where the pointer is as they begin.
    pub fn of(steps: &[Step], pointer: Point) -> Self {
        let (mut touch, mut now) = (Self::default(), pointer);
        for step in steps {
            match step {
                Step::To { at, holds, .. } => {
                    now = *at;
                    if holds.is_some() {
                        touch.points.push(now);
                    }
                }
                Step::Down { at, .. } | Step::Up { at, .. } => touch.points.push(*at),
                Step::Scroll { .. } => touch.points.push(now),
                Step::Key { stroke, .. } => touch.types |= stroke.code != ESC,
                Step::Text(_) => touch.types = true,
                Step::Rest(_) => {}
            }
        }
        touch
    }

    /// Whether it would use the panel in `open`. `on_top` says whether that window is what
    /// is at a place, and not one that lies over it.
    pub fn uses(&self, open: &Open, on_top: impl Fn(Point) -> bool) -> bool {
        (self.types && open.has_keys) || self.points.iter().any(|at| open.panel.has(*at) && on_top(*at))
    }
}

#[cfg(test)]
mod tests {
    use nyx_remote::{LookAct, LookButton, LookKey, LookMods, LookPlace};

    use super::super::{keys::Keyboard, steps};
    use super::*;

    const SCREEN: Frame = Frame { x: 0.0, y: 0.0, w: 1000.0, h: 1000.0 };
    const PANEL: Frame = Frame { x: 500.0, y: 100.0, w: 300.0, h: 400.0 };

    fn uses(act: LookAct, has_keys: bool, on_top: bool) -> bool {
        let pointer = (600.0, 200.0);
        let touch = Touch::of(&steps(&act, SCREEN, pointer, &Keyboard::default()).unwrap(), pointer);
        touch.uses(&Open { panel: PANEL, has_keys }, |_| on_top)
    }

    #[test]
    fn no_click_and_no_drag_gets_to_the_panel() {
        let tap = |x: f64, y: f64| LookAct::Tap { x, y, mods: LookMods::NONE };
        assert!(uses(tap(0.6, 0.2), false, true));
        assert!(!uses(tap(0.6, 0.2), false, false), "another window lies over it");
        assert!(!uses(tap(0.4, 0.2), true, true), "beside it, which closes it");
        let press = LookAct::Press { x: 0.79, y: 0.49, button: LookButton::Right, count: 2, mods: LookMods::NONE };
        assert!(uses(press, false, true));
        let drag = |from: f64, to: f64| LookAct::Drag { from: LookPlace { x: from, y: 0.3 }, to: LookPlace { x: to, y: 0.3 }, ms: 400 };
        assert!(uses(drag(0.1, 0.6), false, true) && uses(drag(0.6, 0.1), false, true));
        assert!(uses(drag(0.1, 0.95), false, true), "over it");
        assert!(!uses(drag(0.1, 0.4), false, true));
        assert!(!uses(LookAct::Move { x: 0.6, y: 0.2 }, true, true), "to look at it is not to use it");
        assert!(uses(LookAct::Scroll { dx: 0.0, dy: 0.5 }, false, true), "the pointer is there");
    }

    #[test]
    fn nothing_is_typed_into_the_panel_but_what_closes_it() {
        let key = |key, mods| LookAct::Key(key, mods);
        let cmd = LookMods { cmd: true, ..LookMods::NONE };
        for act in [LookAct::Text("x".into()), key(LookKey::Enter, LookMods::NONE), key(LookKey::Backspace, cmd), key(LookKey::Tab, cmd)] {
            assert!(uses(act.clone(), true, true), "{act:?}");
            assert!(!uses(act, false, true), "another window has the keys");
        }
        assert!(!uses(key(LookKey::Esc, LookMods::NONE), true, true));
        assert!(uses(key(LookKey::Esc, cmd), true, true), "that is another one");
    }
}
