//! Voice typing in the status bar: that it listens, and what it hears.

use unicode_segmentation::UnicodeSegmentation;

use super::*;

/// The most of a small bar's width that the words being said take.
pub(super) const SPOKEN_MOST: f32 = 0.4;
/// From this width on, in points, the bar keeps room for them.
const SLOT_FROM: f32 = 900.0;
/// That room, as a part of the bar's width, and the least of it in characters.
const SLOT: f32 = 0.3;
const SLOT_CHARS: usize = 24;

/// The room a bar `width` wide keeps for the words being said while voice is
/// on. It does not depend on them, so nothing moves as they change.
pub(super) fn spoken_room(ui: &mut Ui, width: f32) -> f32 {
    if width < SLOT_FROM * ui.s {
        return 0.0;
    }
    ui.width(&"0".repeat(SLOT_CHARS), Font::Mono, STATUS_SIZE * ui.s).max(SLOT * width)
}

/// Where the words start after the start of the mark: the same whichever
/// mark it is.
pub(super) fn spoken_x(ui: &mut Ui) -> f32 {
    ui.width(voice_mark(true).0, Font::Mono, STATUS_SIZE * ui.s) + STATUS_GAP * ui.s
}

/// What says that voice listens, or that it starts or ends.
pub(super) fn voice_mark(listening: bool) -> (&'static str, Rgba) {
    if listening { ("● Listening", RED) } else { ("Voice…", BAR_MUTED) }
}

/// Draws the words being said from `x` on, their end in `room`.
pub(super) fn draw_spoken(ui: &mut Ui, partial: &str, (x, cy): (f32, f32), room: f32) {
    let size = STATUS_SIZE * ui.s;
    let text = ellipsize_start(ui, partial, Font::Mono, size, room);
    label(&mut ui.under, x, cy, text, (Font::Mono, size, BAR_TEXT), Some(room));
}

/// Room around the words of the language button, inside the bar's gaps.
const PAD: f32 = 7.0;

/// The language button's words: `short` leaves out "Voice" when room is short.
pub(super) fn language_text(code: &str, short: bool) -> String {
    if short { code.to_string() } else { format!("Voice {code}") }
}

/// Draws the language button, its words from `x` on, `w` wide.
pub(super) fn draw_language(ui: &mut Ui, text: String, (x, cy): (f32, f32), w: f32) {
    let s = ui.s;
    let r = Rect::new(x - PAD * s, cy - 13.0 * s, w + 2.0 * PAD * s, 26.0 * s);
    let hovered = ui.hover == Hit::VoiceLanguage;
    if hovered {
        quad(&mut ui.under, r, 7.0 * s, BAR_RULE);
    }
    let color = if hovered { BRIGHT } else { BAR_MUTED };
    label(&mut ui.under, x, cy, text, (Font::Mono, STATUS_SIZE * s, color), None);
    ui.hits.push((r, Hit::VoiceLanguage));
}

/// `text`, begun with "…" in place of what is too much for `max`: its end is
/// what was said last.
pub(super) fn ellipsize_start(ui: &mut Ui, text: &str, font: Font, size: f32, max: f32) -> String {
    if ui.width(text, font, size) <= max + 0.5 {
        return text.to_string();
    }
    let cuts: Vec<usize> = text.grapheme_indices(true).map(|(i, _)| i).skip(1).collect();
    let cut = |i: usize| format!("…{}", text[i..].trim_start_matches(['…', ' ']));
    let first = cuts.partition_point(|&i| ui.width(&cut(i), font, size) > max + 0.5);
    cuts.get(first).map_or_else(|| "…".to_string(), |&i| cut(i))
}
