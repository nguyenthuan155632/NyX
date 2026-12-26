//! Voice in Pilot's strip, beside the field: how to talk, and while the
//! microphone is on or words are still to come, that it is so and how to drop
//! them. The words themselves are in the field.

use super::*;
use crate::pilot::Mic;

const SIZE: f32 = 12.0;
const PAD: f32 = 10.0;
/// What the targets and the field keep of the strip before it says how to
/// talk.
const REST: f32 = 340.0;

/// The words of the control and their colour, while voice does something.
fn state(mic: Mic) -> Option<(&'static str, Rgba)> {
    match mic {
        Mic::Off => None,
        mic => Some(voice_mark(mic == Mic::Listening)),
    }
}

/// The room it needs while voice does something: it is never left out then,
/// only cut to its mark where there is less than `most`.
pub(super) fn room(ui: &mut Ui, v: &PilotView, most: f32) -> f32 {
    let Some((words, _)) = state(v.mic) else {
        return 0.0;
    };
    let s = ui.s;
    let w = |ui: &mut Ui, words: &str| ui.width(words, Font::UiMedium, SIZE * s) + (2.0 * PAD + BUTTON) * s + GAP * s;
    let whole = w(ui, words);
    if whole + FIELD_LEAST * s <= most { whole } else { w(ui, mark(words)).min(most) }
}

/// The first sign of `words`.
fn mark(words: &str) -> &str {
    &words[..words.chars().next().map_or(0, char::len_utf8)]
}

/// Draws it before `end`; where the rest of the strip ends. `kept` is what
/// `room` gave.
pub(super) fn draw(ui: &mut Ui, v: &PilotView, (x, end): (f32, f32), cy: f32, kept: f32) -> f32 {
    let s = ui.s;
    let place = |w: f32| Rect::new(end - w, cy - PIECE_H * s / 2.0, w, PIECE_H * s);
    let Some((words, ink)) = state(v.mic) else {
        let writes = v.keys && !v.asks && !matches!(v.goes, Goes::Given(..));
        let words = "Hold Fn";
        let w = ui.width(words, Font::UiMedium, SIZE * s) + 2.0 * PAD * s;
        if !writes || end - x < REST * s + w + GAP * s {
            return end;
        }
        let (r, over) = (place(w), ui.hover == Hit::PilotTalk);
        framed(&mut ui.under, r, 7.0 * s, if over { BAR_RULE } else { NONE }, BAR_RULE, ui.hair);
        label(&mut ui.under, r.x + PAD * s, cy, words, (Font::UiMedium, SIZE * s, if over { BRIGHT } else { BAR_MUTED }), Some(w));
        ui.hits.push((r, Hit::PilotTalk));
        return r.x - GAP * s;
    };
    let w = kept - GAP * s;
    if w < BUTTON * s {
        return end;
    }
    let r = place(w);
    let on = v.mic == Mic::Listening;
    framed(&mut ui.under, r, 7.0 * s, if on { faint(RED, 0.14) } else { NONE }, if on { faint(RED, 0.6) } else { BAR_RULE }, ui.hair);
    ui.hits.push((r, Hit::PilotTalk));
    let most = w - (PAD + BUTTON) * s;
    let words = if ui.width(words, Font::UiMedium, SIZE * s) <= most { words } else { mark(words) };
    if ui.width(words, Font::UiMedium, SIZE * s) <= most {
        label(&mut ui.under, r.x + PAD * s, cy, words, (Font::UiMedium, SIZE * s, ink), Some(most));
    }
    let drop = Rect::new(r.x + r.w - (BUTTON + 3.0) * s, cy - BUTTON * s / 2.0, BUTTON * s, BUTTON * s);
    button(ui, drop, Hit::PilotHush);
    close_icon(&mut ui.under, drop, s, if ui.hover == Hit::PilotHush { BRIGHT } else { BAR_MUTED });
    r.x - GAP * s
}

#[cfg(test)]
mod tests;
