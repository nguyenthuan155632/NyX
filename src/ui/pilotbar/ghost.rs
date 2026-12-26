//! What an agent points at, over the panes: a line around the target in the
//! colour of the agent, its pointer, and its words after its name. Nothing
//! here takes a click, and none of it has the look of what NyX asks: it has
//! no button and no key on it, square corners, and it hangs on a target.
//!
//! It is drawn from where the target is now, whatever kind that is, and not
//! at all while that is out of view.

use super::*;
use crate::pilot::AgentKind;
use crate::ui::statusbar::agent_color;

/// What an agent says at a target that is in view.
#[derive(Clone, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub struct Ghost {
    pub slot: Slot,
    pub kind: AgentKind,
    pub words: String,
    /// As in `Outline`.
    pub rows: Vec<Rect>,
    pub pane: Rect,
    pub on: Layer,
}

/// The agent's pointer: at one target, and for a moment on its way there from
/// another one, that much of it done.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub at: Slot,
    pub from: Option<(Slot, f32)>,
}

/// Who says what at which text, however it came to be there.
pub(super) struct Says<'a> {
    pub name: &'a str,
    pub tint: Rgba,
    pub words: &'a str,
    pub rows: &'a [Rect],
    pub pane: Rect,
}

impl Ghost {
    fn says(&self) -> Says<'_> {
        Says { name: self.kind.name(), tint: agent_color(self.kind.program()), words: &self.words, rows: &self.rows, pane: self.pane }
    }
}

/// What came back from the agent, for the strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Told {
    #[default]
    Nothing,
    /// The targets it points at, in view or not.
    Points([bool; 2]),
    /// It has ended.
    Left,
}

/// Size of its words, and height of a line of them.
const SIZE: f32 = 12.5;
const ROW: f32 = 18.0;
const PAD: f32 = 7.0;
/// Most lines of them. What is over ends with "…".
const MOST_ROWS: usize = 3;
/// Widest they get, and what they keep off the edges of the pane.
const WIDEST: f32 = 460.0;
/// Widest a name gets.
const NAME_W: f32 = 140.0;
const EDGE: f32 = 4.0;
/// The arrow of the pointer: down to the end of its slanted side, all of it,
/// and how wide its foot is.
const SLANT: f32 = 12.0;
const TALL: f32 = 17.0;
const FOOT: f32 = 4.6;
/// How far the point of it is in the outline.
const INTO: f32 = 3.0;
const GROUND: Rgba = rgb(0x0B0D13, 0.97);

/// Where a ghost is drawn.
struct Place {
    frame: Rect,
    /// The point of the arrow, when it is at this one.
    tip: (f32, f32),
    /// Over its target: the arrow points down.
    over: bool,
    tag: Rect,
    lines: Vec<String>,
}

/// Draws those on `layer`, but for what `clear` refuses: what is drawn there
/// later would have the words show through. Where the words are.
pub(super) fn draw(ui: &mut Ui, v: &PilotView, layer: Layer, clear: &dyn Fn(Rect) -> bool) -> Vec<Rect> {
    let under = ui.over.len();
    let targets: Vec<Rect> = v.outlines.iter().flat_map(|o| &o.rows).copied().collect();
    // The one the pointer is at has the first choice of a place.
    let mut ghosts: Vec<&Ghost> = v.ghosts.iter().collect();
    ghosts.sort_by_key(|g| v.pointer.is_none_or(|p| p.at != g.slot));
    let mut tags: Vec<Rect> = Vec::new();
    let mut tips = [None; 2];
    for ghost in ghosts {
        let says = ghost.says();
        let Some(place) = place(ui, &says, &targets, &tags) else {
            continue;
        };
        tips[ghost.slot.index()] = Some((place.tip, place.over, says.tint));
        if ghost.on == layer {
            tags.extend(around_with_words(ui, &says, &place, &tags, clear));
        }
    }
    uncover(ui, under, layer, &tags);
    let Some(pointer) = v.pointer.filter(|p| crosses(v, p, layer)) else {
        return tags;
    };
    let Some((mut tip, over, tint)) = tips[pointer.at.index()] else {
        return tags;
    };
    if let Some((from, part)) = pointer.from
        && let Some((start, ..)) = tips[from.index()]
    {
        let between = |a: f32, b: f32| a + (b - a) * part.clamp(0.0, 1.0);
        tip = (between(start.0, tip.0), between(start.1, tip.1));
    }
    point(ui, under, layer, (tip, over, tint), clear);
    tags
}

/// Draws the line, the words and the pointer of `says` alone: the words cover
/// none of `targets`, and none of the `tags` that are there.
pub(super) fn one(ui: &mut Ui, says: &Says, targets: &[Rect], tags: &[Rect], layer: Layer, clear: &dyn Fn(Rect) -> bool) {
    let under = ui.over.len();
    let Some(place) = place(ui, says, targets, tags) else {
        return;
    };
    let tag = around_with_words(ui, says, &place, tags, clear);
    uncover(ui, under, layer, tag.as_slice());
    point(ui, under, layer, (place.tip, place.over, says.tint), clear);
}

/// The line around what `says` is of, and its words unless something is there;
/// where those are.
fn around_with_words(ui: &mut Ui, says: &Says, place: &Place, tags: &[Rect], clear: &dyn Fn(Rect) -> bool) -> Option<Rect> {
    framed(&mut ui.over, place.frame, 2.0 * ui.s, NONE, says.tint, (2.0 * ui.s).round());
    let free = clear(place.tag) && !tags.iter().any(|t| overlaps(t, &place.tag));
    free.then(|| {
        tag(ui, says, place);
        place.tag
    })
}

/// Every label is drawn after every quad: those before `under` that `tags`
/// cover go.
fn uncover(ui: &mut Ui, under: usize, layer: Layer, tags: &[Rect]) {
    if layer == Layer::Git {
        cut_covered_labels(ui, under, tags);
    } else {
        drop_covered_labels(ui, 0, under, tags);
    }
}

/// The pointer with its point at `tip`, unless something is there.
fn point(ui: &mut Ui, under: usize, layer: Layer, (tip, over, tint): ((f32, f32), bool, Rgba), clear: &dyn Fn(Rect) -> bool) {
    let place = arrow_rect(tip, over, ui.s);
    if clear(place) {
        if layer == Layer::Git {
            cut_covered_labels(ui, under, &[place]);
        }
        arrow(ui, tip, over, tint);
    }
}

/// Whether the pointer is drawn with `layer`. It is drawn once in the window,
/// over all it goes across; and in the view over a page too, which shows only
/// what is over that.
fn crosses(v: &PilotView, pointer: &Pointer, layer: Layer) -> bool {
    let on = between(v, pointer);
    match layer {
        Layer::Panes => !on.contains(&Layer::Git) && on.iter().any(|l| *l == Layer::Panes || *l != on[0]),
        layer => on.contains(&layer),
    }
}

/// What the pointer goes from and to is on.
fn between(v: &PilotView, pointer: &Pointer) -> Vec<Layer> {
    let slots = [Some(pointer.at), pointer.from.map(|(slot, _)| slot)].into_iter().flatten();
    slots.filter_map(|slot| v.ghosts.iter().find(|g| g.slot == slot)).map(|g| g.on).collect()
}

/// Whether the pointer goes between `layer` and another one, so that it is drawn
/// with both.
pub(super) fn goes_on(v: &PilotView, layer: Layer) -> bool {
    let on = v.pointer.map_or(Vec::new(), |pointer| between(v, &pointer));
    on.contains(&layer) && on.iter().any(|l| *l != layer)
}

/// The nearest place for its words that is in the pane and covers none of
/// `targets` and none of `tags`: under it, else over it.
fn place(ui: &mut Ui, says: &Says, targets: &[Rect], tags: &[Rect]) -> Option<Place> {
    let (s, pane) = (ui.s, says.pane);
    let frame = cut(around(says.rows, 6.0 * s, 3.0 * s)?, pane)?;
    let (left, right) = (pane.x + EDGE * s, pane.x + pane.w - EDGE * s);
    let (top, bottom) = (pane.y + EDGE * s, pane.y + pane.h - EDGE * s);
    let (lines, w, h) = words(ui, says, right - left, bottom - top);
    let tip_x = (frame.x + (frame.w / 2.0).min(22.0 * s)).clamp(left, (right - SLANT * s).max(left));
    // Beside the arrow, or past the end of it when there is no room for that.
    let beside = tip_x + (SLANT + 4.0) * s;
    let (x, gap) = if beside + w <= right { (beside, 5.0 * s) } else { ((right - w).max(left), (TALL - INTO + 1.0) * s) };
    let at = |over: bool, step: usize| {
        let far = gap + step as f32 * (h + 2.0 * s);
        Rect::new(x, if over { frame.y - far - h } else { frame.y + frame.h + far }, w, h)
    };
    let fits = |r: &Rect| r.y >= top && r.y + r.h <= bottom && !tags.iter().any(|t| overlaps(t, r));
    let bare = |r: &Rect| !targets.iter().any(|row| overlaps(row, r));
    let places: Vec<(bool, Rect)> = (0..3).flat_map(|step| [false, true].map(|over| (over, at(over, step)))).filter(|(_, r)| fits(r)).collect();
    let found = places.iter().find(|(_, r)| bare(r)).or(places.first()).copied();
    // The target takes all of the pane: they are at the end of it.
    let (over, tag) = found.unwrap_or_else(|| {
        let r = at(false, 0);
        (false, Rect { y: r.y.min(bottom - h).max(top), ..r })
    });
    let tip_y = if over { frame.y + INTO * s } else { frame.y + frame.h - INTO * s };
    let tip_y = if over { tip_y.max(pane.y + TALL * s) } else { tip_y.min(pane.y + pane.h - TALL * s) };
    Some(Place { frame, tip: (tip_x, tip_y), over, tag, lines })
}

/// The part of `r` that is in `pane`.
fn cut(r: Rect, pane: Rect) -> Option<Rect> {
    let (x, y) = (r.x.max(pane.x), r.y.max(pane.y));
    let (w, h) = ((r.x + r.w).min(pane.x + pane.w) - x, (r.y + r.h).min(pane.y + pane.h) - y);
    (w > 0.0 && h > 0.0).then_some(Rect::new(x, y, w, h))
}

fn name_width(ui: &mut Ui, name: &str) -> f32 {
    let size = SIZE * ui.s;
    ui.width(name, Font::UiBold, size).min(NAME_W * ui.s) + 2.0 * PAD * ui.s
}

/// Its words in lines, and the size of the tag they make with the name: at
/// most `most` wide and `tall` high, or of one line.
fn words(ui: &mut Ui, says: &Says, most: f32, tall: f32) -> (Vec<String>, f32, f32) {
    let (s, size) = (ui.s, SIZE * ui.s);
    let rows = (((tall / s - 4.0) / ROW) as usize).clamp(1, MOST_ROWS);
    let name = name_width(ui, says.name);
    let room = (most - name - 2.0 * PAD * s).min(WIDEST * s).max(0.0);
    // Quoted: they are the agent's.
    let text = format!("“{}”", says.words);
    let mut lines: Vec<String> = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let last = lines.len() + 1 == rows;
        let ends = rest.match_indices(' ').map(|(i, _)| i).chain([rest.len()]);
        let fits: Vec<usize> = ends.take_while(|&i| ui.width(&rest[..i], Font::UiMedium, size) <= room + 0.5).collect();
        let Some(&end) = fits.last().filter(|&&end| !last || end == rest.len()) else {
            // One long word, or more than there is room for.
            lines.push(ellipsize(ui, rest, Font::UiMedium, size, room));
            break;
        };
        lines.push(rest[..end].into());
        rest = rest[end..].trim_start();
    }
    let widest = lines.iter().map(|line| ui.width(line, Font::UiMedium, size)).fold(0.0, f32::max).min(room);
    let h = (ROW * lines.len() as f32 + 4.0) * s;
    (lines, (name + widest + 2.0 * PAD * s).min(most.max(0.0)), h)
}

/// The name on the colour of the agent, and what it says on dark ground.
fn tag(ui: &mut Ui, says: &Says, place: &Place) {
    let (s, size, r) = (ui.s, SIZE * ui.s, place.tag);
    let name = name_width(ui, says.name);
    if name > r.w {
        return;
    }
    framed(&mut ui.over, r, 2.0 * s, GROUND, says.tint, ui.hair);
    quad(&mut ui.over, Rect::new(r.x, r.y, name, r.h), 2.0 * s, says.tint);
    let called = ellipsize(ui, says.name, Font::UiBold, size, name - 2.0 * PAD * s + 0.5);
    let line = |i: usize| r.y + (2.0 + ROW * (i as f32 + 0.5)) * s;
    label(&mut ui.over, r.x + PAD * s, line(0), called, (Font::UiBold, size, BAR_INK), Some(name));
    let (x, most) = (r.x + name + PAD * s, r.w - name - PAD * s);
    for (i, text) in place.lines.iter().enumerate() {
        label(&mut ui.over, x, line(i), text.as_str(), (Font::UiMedium, size, BRIGHT), Some(most));
    }
}

fn arrow_rect((x, y): (f32, f32), over: bool, s: f32) -> Rect {
    Rect::new(x, if over { y - TALL * s } else { y }, SLANT * s, TALL * s)
}

/// An arrow with its point at `tip`, a strip for each pixel of its height;
/// dark around it, so that it shows on any ground.
fn arrow(ui: &mut Ui, (x, y): (f32, f32), over: bool, tint: Rgba) {
    let s = ui.s;
    let wide = |at: f32| if at <= SLANT * s { at } else { FOOT * s * (TALL * s - at) / ((TALL - SLANT) * s) };
    let rows = (TALL * s).ceil() as usize;
    for (more, ink) in [((1.5 * s).round(), GROUND), (0.0, tint)] {
        for row in 0..rows {
            let w = wide(row as f32 + 0.5).max(1.0);
            let top = if over { y - row as f32 - 1.0 } else { y + row as f32 };
            quad(&mut ui.over, Rect::new(x - more, top - more, w + 2.0 * more, 1.0 + 2.0 * more), 0.0, ink);
        }
    }
}

#[cfg(test)]
mod tests;
