//! The badge in the title bar while a phone can control this Mac: who it is, and that
//! a click stops it. It takes the place of the chips, as nothing there is as urgent.

use super::*;
use crate::remote::control::STOP_KEYS;
use crate::remote::panel::Deed;

const HEIGHT: f32 = 26.0;
const SIZE: f32 = 12.0;
/// On red, whatever the theme.
const INK: Rgba = [1.0; 4];

/// The badge, which ends left of `next` and says as much as fits after `start`: all of
/// it, or at least that it stops something.
pub(super) fn badge(ui: &mut Ui, says: &str, next: Rect, start: f32) -> Rect {
    let s = ui.s;
    let end = next.x - 6.0 * s;
    let all = [format!("{says} · Stop {STOP_KEYS}"), format!("{says} · Stop"), "Phone controls this Mac · Stop".into()];
    let width = |ui: &mut Ui, text: &str| 34.0 * s + ui.width(text, Font::UiBold, SIZE * s);
    let text = all.into_iter().find(|text| end - width(ui, text) >= start).unwrap_or("Stop".into());
    let w = width(ui, &text);
    let cy = next.y + next.h / 2.0;
    let r = Rect::new(end - w, cy - HEIGHT * s / 2.0, w, HEIGHT * s);
    let hit = Hit::PhoneDo(Deed::Control(false));
    let red = if ui.hover == hit { rgb(0xFF5A5F, 1.0) } else { rgb(0xD92D34, 1.0) };
    quad(&mut ui.under, r, 8.0 * s, red);
    quad(&mut ui.under, Rect::new(r.x + 10.0 * s, cy - 4.0 * s, 8.0 * s, 8.0 * s), 4.0 * s, INK);
    label(&mut ui.under, r.x + 24.0 * s, cy, text, (Font::UiBold, SIZE * s, INK), None);
    ui.hits.push((r, hit));
    r
}
