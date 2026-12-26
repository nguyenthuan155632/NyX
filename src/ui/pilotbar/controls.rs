//! The part of Pilot's strip that delivers the draft: the agent it goes to,
//! and the buttons that show, insert and copy it.

use super::*;
use crate::pilot::AgentKind;
use crate::ui::statusbar::agent_color;

/// Where the draft goes, for the strip.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Goes {
    #[default]
    Nobody,
    /// Several agents could be meant.
    Ask,
    To(AgentKind, String),
    /// The chosen one is not there any more.
    Gone(String),
    /// It is in the prompt of this one.
    Given(AgentKind, String),
}

/// A button that delivers the draft, or ends a change of a target's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// The agent it goes to: opens the menu of them.
    To,
    /// Shows all of it, and inserts it once it is shown.
    Insert,
    Copy,
    /// The text of the target is as it is to be.
    Done,
    /// The text that was picked, or the request as made, is shared again.
    Restore,
}

/// What the targets and the field keep of the strip.
const REST: f32 = 340.0;
/// Least of the agent's name.
const NAME_LEAST: f32 = 74.0;
const NAME_W: f32 = 240.0;
const SIZE: f32 = 12.0;
const PAD: f32 = 10.0;

/// Draws them from `end` to the left, as many as there is room for after
/// `x`; where the rest of the strip ends.
pub(super) fn draw(ui: &mut Ui, v: &PilotView, (x, mut end): (f32, f32), cy: f32) -> f32 {
    let s = ui.s;
    // A pick waits for its slot first.
    if v.asks || matches!(v.goes, Goes::Given(..)) {
        return end;
    }
    let mut spare = (end - x - REST * s).max(0.0);
    let mut take = |ui: &mut Ui, words: &str, strong: bool, button: Button, least: f32| {
        let w = ui.width(words, Font::UiMedium, SIZE * s) + 2.0 * PAD * s;
        if w + GAP * s + least > spare {
            return;
        }
        spare -= w + GAP * s;
        let r = Rect::new(end - w, cy - PIECE_H * s / 2.0, w, PIECE_H * s);
        end = r.x - GAP * s;
        let hit = Hit::PilotButton(button);
        let over = ui.hover == hit;
        let (fill, border, ink) = if strong {
            (mint(if over { 1.0 } else { 0.85 }), NONE, BAR_INK)
        } else {
            (if over { BAR_RULE } else { NONE }, BAR_RULE, BAR_TEXT)
        };
        framed(&mut ui.under, r, 7.0 * s, fill, border, ui.hair);
        label(&mut ui.under, r.x + PAD * s, cy, words, (Font::UiMedium, SIZE * s, ink), Some(w));
        ui.hits.push((r, hit));
    };
    if let Some(Panel::Change { changed, .. }) = &v.panel {
        take(ui, "Done", true, Button::Done, 0.0);
        if *changed {
            let was = if matches!(v.panel, Some(Panel::Change { part: Part::Request, .. })) { "As made" } else { "As picked" };
            take(ui, was, false, Button::Restore, 0.0);
        }
        return end;
    }
    if v.full && matches!(v.goes, Goes::Ask | Goes::To(..)) {
        let shown = matches!(v.panel, Some(Panel::Review { .. }));
        take(ui, if shown { "Insert ↩" } else { "Insert…" }, true, Button::Insert, 0.0);
    }
    if v.full {
        take(ui, "Copy", false, Button::Copy, NAME_LEAST * s);
    }
    name(ui, v, end, spare, cy)
}

/// The agent, at most `most` wide; where what is left of it ends.
fn name(ui: &mut Ui, v: &PilotView, end: f32, most: f32, cy: f32) -> f32 {
    let s = ui.s;
    let (words, tint) = match &v.goes {
        Goes::Nobody => ("No agent runs".to_string(), None),
        Goes::Ask => ("→ Which agent?".into(), Some(ORANGE)),
        Goes::To(kind, label) => (format!("→ {label}"), Some(agent_color(kind.program()))),
        Goes::Gone(label) => (format!("→ {label} has ended"), Some(RED)),
        Goes::Given(..) => return end,
    };
    let most = most.min(NAME_W * s) - GAP * s;
    let room = most - 2.0 * PAD * s;
    if most < (NAME_LEAST - GAP) * s {
        return end;
    }
    let size = SIZE * s;
    let words = ellipsize(ui, &words, Font::UiMedium, size, room);
    let w = ui.width(&words, Font::UiMedium, size) + 2.0 * PAD * s;
    let r = Rect::new(end - w, cy - PIECE_H * s / 2.0, w, PIECE_H * s);
    if let Some(tint) = tint {
        let hit = Hit::PilotButton(Button::To);
        let over = ui.hover == hit;
        framed(&mut ui.under, r, 7.0 * s, faint(tint, if over { 0.26 } else { 0.12 }), faint(tint, if over { 0.9 } else { 0.5 }), ui.hair);
        ui.hits.push((r, hit));
    }
    label(&mut ui.under, r.x + PAD * s, cy, words, (Font::UiMedium, size, tint.unwrap_or(BAR_MUTED)), Some(w));
    r.x - GAP * s
}

/// In the place of the field, once the draft is with an agent: the person
/// sends it there, and then what the agent points at.
pub(super) fn given(ui: &mut Ui, (x, end): (f32, f32), cy: f32, (kind, to): (AgentKind, &str), v: &PilotView) {
    let (s, size) = (ui.s, 12.5 * ui.s);
    let words = match v.told {
        Told::Nothing => format!("In the prompt of {to}. Press ↩ there to send it."),
        Told::Left => format!("{to} has ended."),
        Told::Points(at) => {
            let which: Vec<&str> = Slot::ALL.into_iter().filter(|slot| at[slot.index()]).map(Slot::letter).collect();
            let away = if v.ghosts.is_empty() { ", out of view" } else { "" };
            format!("{to} points at {}{away}", which.join(" and "))
        }
    };
    let words = ellipsize(ui, &words, Font::UiMedium, size, (end - x).max(0.0));
    let w = ui.width(&words, Font::UiMedium, size);
    if w <= end - x {
        label(&mut ui.under, x, cy, words, (Font::UiMedium, size, agent_color(kind.program())), Some(w + s));
    }
}
