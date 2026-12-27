//! A whole screen that a phone can control: a desk with a window and a bar, on which
//! shows what the hand of the phone did last. A click leaves a ring for each click in
//! a row, in the color of its button; a drag leaves a line; what is typed, and each key,
//! is a bar in the window; and the pointer is a cross.

use nyx_remote::{LookAct, LookButton, LookKey, LookMods, LookPlace, Size};

use super::sights::{INK, LINES, MARKER, PAPER};

pub const SIZE: Size = Size { width: 1920, height: 1080 };
const DESK: u8 = 4;
const RIGHT: u8 = 6;
const MIDDLE: u8 = 7;
/// What is pressed with something held down.
const HELD: u8 = 3;

#[derive(Default)]
pub struct Desk {
    pointer: Option<LookPlace>,
    /// Where a button was pressed last, which, and how often in a row.
    pressed: Option<(LookPlace, LookButton, u8)>,
    dragged: Option<(LookPlace, LookPlace)>,
    /// A bar for each character and key, in this color.
    bars: Vec<u8>,
    /// How far down it is scrolled.
    down: f64,
}

impl Desk {
    pub fn act(&mut self, act: LookAct) -> Result<(), String> {
        let ink = |mods: LookMods| if mods.is_none() { INK } else { HELD };
        match act {
            LookAct::Tap { x, y, .. } => self.press(LookPlace { x, y }, LookButton::Left, 1),
            LookAct::Press { x, y, button, count, .. } => self.press(LookPlace { x, y }, button, count),
            LookAct::Drag { from, to, ms } => {
                std::thread::sleep(std::time::Duration::from_millis(ms.into()));
                (self.dragged, self.pressed, self.pointer) = (Some((from, to)), None, Some(to));
            }
            LookAct::Move { x, y } => self.pointer = Some(LookPlace { x, y }),
            LookAct::Scroll { dy, .. } => self.down = (self.down + dy).clamp(0.0, 3.0),
            LookAct::Text(text) => self.bars.extend(text.chars().map(|_| INK)),
            LookAct::Key(LookKey::Backspace, _) => drop(self.bars.pop()),
            LookAct::Key(LookKey::Enter, LookMods::NONE) => self.bars.clear(),
            LookAct::Key(_, mods) => self.bars.push(ink(mods)),
            LookAct::Nav(_) => return Err("Only a web page goes back, forward or reloads".into()),
        }
        Ok(())
    }

    fn press(&mut self, at: LookPlace, button: LookButton, count: u8) {
        (self.pressed, self.pointer, self.dragged) = (Some((at, button, count)), Some(at), None);
    }

    /// The color at a place of the screen.
    pub fn dot(&self, x: u32, y: u32) -> u8 {
        let (fx, fy) = (f64::from(x), f64::from(y));
        let of = |place: LookPlace| (place.x * f64::from(SIZE.width), place.y * f64::from(SIZE.height));
        if let Some((left, top)) = self.pointer.map(of)
            && ((fx - left).abs() < 3.0 && (fy - top).abs() < 14.0 || (fy - top).abs() < 3.0 && (fx - left).abs() < 14.0)
        {
            return INK;
        }
        if let Some((at, button, count)) = self.pressed {
            let far = (fx - of(at).0).hypot(fy - of(at).1);
            // One ring around the other.
            if (0..count).any(|ring| (0.0..8.0).contains(&(far - 22.0 - 16.0 * f64::from(ring)))) {
                return match button {
                    LookButton::Left => MARKER,
                    LookButton::Right => RIGHT,
                    LookButton::Middle => MIDDLE,
                };
            }
        }
        if let Some((from, to)) = self.dragged.map(|(from, to)| (of(from), of(to))) {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let along = (((fx - from.0) * dx + (fy - from.1) * dy) / (dx * dx + dy * dy).max(1.0)).clamp(0.0, 1.0);
            if (fx - from.0 - along * dx).hypot(fy - from.1 - along * dy) < 5.0 {
                return MARKER;
            }
        }
        let within = |left: u32, top: u32, width: u32, height: u32| (left..left + width).contains(&x) && (top..top + height).contains(&y);
        let line = y + (self.down * 600.0) as u32;
        if y < 30 {
            PAPER
        } else if within(360, 200, 1200, 40) {
            LINES
        } else if within(400, 270, 1120, 50) {
            // The field where what is typed shows, the last of it.
            let first = self.bars.len().saturating_sub(50);
            let bar = self.bars.get(first + (x - 400) as usize / 22);
            bar.copied().filter(|_| (x - 400) % 22 < 16 && within(400, 280, 1120, 30)).unwrap_or(LINES)
        } else if within(360, 200, 1200, 700) {
            if y > 360 && line % 50 < 16 && x > 400 && x < 800 + (line / 50 * 83) % 600 { LINES } else { PAPER }
        } else {
            DESK
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_that_is_done_shows() {
        let mut desk = Desk::default();
        let at = LookPlace { x: 0.5, y: 0.5 };
        let look = |desk: &Desk| -> Vec<u8> { (0..SIZE.height).step_by(4).flat_map(|y| (0..SIZE.width).step_by(4).map(move |x| (x, y))).map(|(x, y)| desk.dot(x, y)).collect() };
        let press = |button, count| LookAct::Press { x: at.x, y: at.y, button, count, mods: LookMods::NONE };
        let cmd = LookMods { cmd: true, ..LookMods::NONE };
        let all = [
            press(LookButton::Left, 1),
            press(LookButton::Left, 2),
            press(LookButton::Right, 2),
            press(LookButton::Middle, 2),
            LookAct::Drag { from: at, to: LookPlace { x: 0.7, y: 0.2 }, ms: 1 },
            LookAct::Move { x: 0.1, y: 0.1 },
            LookAct::Text("ab".into()),
            LookAct::Key(LookKey::Tab, cmd),
            LookAct::Key(LookKey::Backspace, LookMods::NONE),
            LookAct::Scroll { dx: 0.0, dy: 0.5 },
        ];
        for act in all {
            let before = look(&desk);
            desk.act(act.clone()).unwrap();
            assert_ne!(look(&desk), before, "{act:?}");
        }
        assert!(desk.act(LookAct::Nav(nyx_remote::LookNav::Back)).is_err());
    }
}
