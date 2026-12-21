//! Comment and description bodies as GitHub renders them, line by line:
//! the lines `gitpanel::flow` lays out (runs of text in their style,
//! chips, pills, boxes and bars that span lines) and their drawing. A
//! box over several lines is drawn as each line's slice of it, so a line
//! is whole on its own and the page can show any run of lines.
//!
//! Links and folds take clicks as `Hit::GitLink`, with the index the
//! screen gave them.

use super::widgets::{BORDER, DIM, HOVER, MINT, SELECTED, SELECTED_BORDER, SURFACE_1, SURFACE_2, TEXT, framed, quad, text, tone};
use super::{CardPart, Tone};
use crate::scene::{Font, Prim, Rect, Rgba};
use crate::ui::{Hit, Ui, ellipsize};

/// One line of a body: its height, the slices of boxes behind it, and
/// its cells of runs (one, or a table row's).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RichLine {
    pub height: f32,
    pub frames: Vec<Frame>,
    pub cells: Vec<Cell>,
}

impl RichLine {
    /// Its text, cells a tab apart (for tests).
    #[cfg(test)]
    pub fn text(&self) -> String {
        self.cells.iter().map(|c| c.runs.iter().map(|r| r.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("\t")
    }

    /// The runs of its cells.
    pub fn runs(&self) -> impl Iterator<Item = &Run> {
        self.cells.iter().flat_map(|c| c.runs.iter())
    }

    /// Its stops numbered from `base` on: the screen's numbers.
    pub fn offset(&mut self, base: u32) {
        for c in &mut self.cells {
            for r in &mut c.runs {
                if let Some(s) = r.stop.as_mut() {
                    *s += base;
                }
            }
        }
    }
}

/// A slice of a box that spans lines: from `x`, `w` wide (points from the
/// left of the body), the part of the box this line has.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub w: f32,
    pub part: CardPart,
    pub kind: FrameKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FrameKind {
    /// A code block: surface-1 in a border.
    Code,
    /// A suggested change: an added line's ground in a border.
    Added,
    /// A quote's bar down its left, in a tone (an alert's colour).
    Bar(Tone),
    /// A table's cell: the left border, the right one for the last
    /// column, the top on its first line and the bottom on its last when
    /// it is of the last row; shaded for the header and every other row.
    Cell { right: bool, bottom: bool, shade: bool },
    /// A hairline across, at the line's middle (`---`) or bottom (under
    /// a big heading).
    Rule { bottom: bool },
}

/// Runs flowed from `x` in a column `w` wide, aligned in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub x: f32,
    pub w: f32,
    pub align: crate::gitpanel::rich::Align,
    pub runs: Vec<Run>,
}

/// A run of text in one look. `stop` is the link or fold it is part of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub font: RunFont,
    pub size: f32,
    pub tone: Tone,
    pub underline: bool,
    pub strike: bool,
    pub chip: Chip,
    pub stop: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunFont {
    #[default]
    Ui,
    Medium,
    Bold,
    Mono,
}

impl RunFont {
    pub fn font(self) -> Font {
        match self {
            RunFont::Ui => Font::Ui,
            RunFont::Medium => Font::UiMedium,
            RunFont::Bold => Font::UiBold,
            RunFont::Mono => Font::Mono,
        }
    }
}

/// What a run is drawn on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Chip {
    #[default]
    None,
    /// Inline code: mono on the window's colour in a border.
    Code,
    /// A key: a keycap.
    Kbd,
    /// A badge: an outlined pill in the run's tone.
    Pill,
    /// An image: a bordered chip with its alt text.
    Image,
    /// A task's box, ticked or not (the run has no text).
    Check(bool),
}

/// Room a chip takes around its text, each side, at scale 1.
pub fn chip_pad(c: Chip) -> f32 {
    match c {
        Chip::None => 0.0,
        Chip::Code => super::widgets::CODE_PAD_X,
        Chip::Kbd => 5.0,
        Chip::Pill => 7.0,
        Chip::Image => 7.0,
        Chip::Check(_) => 0.0,
    }
}

/// Width of a task's box, its gap included.
pub const CHECK_W: f32 = 20.0;

/// Draw line `l` in `r` (its left the body's text left, its height the
/// line's): `focus` is the stop selected.
pub(in crate::ui) fn draw_line(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, l: &RichLine, focus: Option<u32>) {
    let (s, hair) = (ui.s, ui.hair);
    for f in &l.frames {
        let fx = (r.x + f.x * s).min(r.x + r.w);
        let fw = (f.w * s).min(r.x + r.w - fx).max(0.0);
        let fr = Rect::new(fx, r.y, fw, r.h);
        match f.kind {
            FrameKind::Code => part(out, fr, f.part, 6.0 * s, SURFACE_1, BORDER, hair),
            FrameKind::Added => part(out, fr, f.part, 6.0 * s, super::diff::ADDED, BORDER, hair),
            FrameKind::Bar(t) => {
                let color = if t == Tone::Dim { BORDER } else { tone(t) };
                let w = 3.0 * s;
                let (top, bottom) = match f.part {
                    CardPart::Top => (2.0 * s, 0.0),
                    CardPart::Bottom => (0.0, 2.0 * s),
                    CardPart::Whole => (2.0 * s, 2.0 * s),
                    CardPart::Middle => (0.0, 0.0),
                };
                quad(out, Rect::new(fx, r.y + top, w.min(fw), (r.h - top - bottom).max(0.0)), 0.0, color);
            }
            FrameKind::Cell { right, bottom, shade } => {
                if shade {
                    quad(out, fr, 0.0, [1.0, 1.0, 1.0, 0.035]);
                }
                quad(out, Rect::new(fx, r.y, hair, r.h), 0.0, BORDER);
                if right {
                    quad(out, Rect::new(fx + fw - hair, r.y, hair, r.h), 0.0, BORDER);
                }
                if matches!(f.part, CardPart::Top | CardPart::Whole) {
                    quad(out, Rect::new(fx, r.y, fw, hair), 0.0, BORDER);
                }
                if bottom && matches!(f.part, CardPart::Bottom | CardPart::Whole) {
                    quad(out, Rect::new(fx, r.y + r.h - hair, fw, hair), 0.0, BORDER);
                }
            }
            FrameKind::Rule { bottom } => {
                let y = if bottom { r.y + r.h - hair } else { r.y + ((r.h - hair) / 2.0).round() };
                quad(out, Rect::new(fx, y, fw, hair), 0.0, BORDER);
            }
        }
    }
    let cy = r.y + r.h / 2.0;
    for c in &l.cells {
        let left = r.x + c.x * s;
        let right = (left + c.w * s).min(r.x + r.w);
        if right - left <= 2.0 * s {
            continue;
        }
        // Aligned by what the runs measure.
        let mut x = left;
        if c.align != crate::gitpanel::rich::Align::Left {
            let w: f32 = c.runs.iter().map(|run| run_width(ui, run)).sum();
            let room = (right - left - w).max(0.0);
            x += if c.align == crate::gitpanel::rich::Align::Center { room / 2.0 } else { room };
        }
        for run in &c.runs {
            if right - x <= 2.0 * s {
                break;
            }
            x += draw_run(ui, out, x, cy, right, run, focus);
        }
    }
}

/// Width of `run` as drawn.
fn run_width(ui: &mut Ui, run: &Run) -> f32 {
    let s = ui.s;
    match run.chip {
        Chip::Check(_) => CHECK_W * s,
        c => ui.width(&run.text, run.font.font(), run.size * s) + 2.0 * chip_pad(c) * s,
    }
}

/// Draw `run` from `x` on centre line `cy`, cut at `right`; its width.
fn draw_run(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, right: f32, run: &Run, focus: Option<u32>) -> f32 {
    let (s, hair) = (ui.s, ui.hair);
    let font = run.font.font();
    let size = run.size * s;
    let room = right - x;
    let hit = run.stop.map(Hit::GitLink);
    let hov = hit.is_some_and(|h| ui.hover == h);
    let focused = run.stop.is_some() && run.stop == focus;
    let color = tone(run.tone);
    let pad = chip_pad(run.chip) * s;
    let (w, ink) = match run.chip {
        Chip::Check(done) => {
            let side = 14.0 * s;
            let b = Rect::new(x + 1.0 * s, cy - side / 2.0, side, side);
            // Ticked: a mint box with a dark ✓; not: a grey outline.
            if done {
                quad(out, b, 4.0 * s, MINT);
                super::widgets::icon(out, super::Icon::Check, b.x + 1.5 * s, b.y + 1.5 * s, side - 3.0 * s, super::widgets::WINDOW);
            } else {
                framed(out, b, 4.0 * s, [0.0; 4], DIM, 1.5 * s);
            }
            ((CHECK_W * s).min(room), b)
        }
        Chip::None => {
            let shown = ellipsize(ui, &run.text, font, size, room.max(0.0));
            let w = ui.width(&shown, font, size).min(room);
            let ink = Rect::new(x, cy - size * 0.62, w, size * 1.24);
            if hov || focused {
                let bg = Rect::new(x - 2.0 * s, cy - size * 0.75, w + 4.0 * s, size * 1.5);
                if focused {
                    framed(out, bg, 4.0 * s, SELECTED, SELECTED_BORDER, hair);
                } else {
                    quad(out, bg, 4.0 * s, HOVER);
                }
            }
            let color = if hov && run.stop.is_some() { TEXT } else { color };
            text(out, x, cy, shown, (font, size, color), Some(room));
            if run.underline {
                quad(out, Rect::new(x, cy + size * 0.55, w, hair), 0.0, color);
            }
            if run.strike {
                quad(out, Rect::new(x, cy - hair / 2.0, w, hair), 0.0, color);
            }
            (w, ink)
        }
        chip => {
            if room <= 2.0 * pad + 4.0 * s {
                return room.max(0.0);
            }
            let shown = ellipsize(ui, &run.text, font, size, room - 2.0 * pad);
            let tw = ui.width(&shown, font, size).min(room - 2.0 * pad);
            let w = tw + 2.0 * pad;
            let h = if chip == Chip::Code { super::widgets::code_chip_h(size, s) } else { size + 6.0 * s };
            let b = Rect::new(x, cy - h / 2.0, w, h);
            let (fill, border, ink_color) = match chip {
                Chip::Code => (SURFACE_2, [0.0; 4], color),
                Chip::Kbd => (SURFACE_1, BORDER, color),
                Chip::Pill => {
                    let mut b = color;
                    b[3] *= 0.7;
                    ([0.0; 4], b, color)
                }
                _ => (SURFACE_1, BORDER, color),
            };
            let fill: Rgba = if focused {
                SELECTED
            } else if hov {
                HOVER
            } else {
                fill
            };
            let border = if focused { SELECTED_BORDER } else { border };
            let radius = match chip {
                Chip::Pill => h / 2.0,
                Chip::Code => super::widgets::CODE_RADIUS * s,
                _ => 5.0 * s,
            };
            framed(out, b, radius, fill, border, if border[3] > 0.0 { hair } else { 0.0 });
            if chip == Chip::Kbd {
                // The keycap's lip.
                quad(out, Rect::new(b.x + hair, b.y + b.h - 2.0 * hair, (b.w - 2.0 * hair).max(0.0), hair), 0.0, BORDER);
            }
            text(out, x + pad, cy, shown, (font, size, ink_color), Some(room - 2.0 * pad));
            if run.underline {
                quad(out, Rect::new(x + pad, cy + size * 0.55, tw, hair), 0.0, ink_color);
            }
            (w, b)
        }
    };
    if let Some(h) = hit {
        ui.hits.push((Rect::new(ink.x - 2.0 * s, ink.y.min(cy - 9.0 * s), ink.w.max(w) + 4.0 * s, ink.h.max(18.0 * s)), h));
    }
    w
}

/// A slice of a rounded box over lines: part `p` of it in `r`.
fn part(out: &mut Vec<Prim>, r: Rect, p: CardPart, radius: f32, fill: Rgba, border: Rgba, hair: f32) {
    if p == CardPart::Whole {
        framed(out, r, radius, fill, border, hair);
        return;
    }
    let rad = radius.min(r.h / 2.0).min(r.w / 2.0);
    let inner = Rect::new(r.x + hair, r.y, (r.w - 2.0 * hair).max(0.0), r.h);
    match p {
        CardPart::Top => {
            quad(out, r, rad, border);
            quad(out, Rect::new(r.x, r.y + rad, r.w, (r.h - rad).max(0.0)), 0.0, border);
            let i = Rect::new(inner.x, r.y + hair, inner.w, (r.h - hair).max(0.0));
            quad(out, i, (rad - hair).max(0.0), fill);
            quad(out, Rect::new(i.x, r.y + rad, i.w, (r.h - rad).max(0.0)), 0.0, fill);
        }
        CardPart::Bottom => {
            quad(out, r, rad, border);
            quad(out, Rect::new(r.x, r.y, r.w, (r.h - rad).max(0.0)), 0.0, border);
            let i = Rect::new(inner.x, r.y, inner.w, (r.h - hair).max(0.0));
            quad(out, i, (rad - hair).max(0.0), fill);
            quad(out, Rect::new(i.x, r.y, i.w, (r.h - rad).max(0.0)), 0.0, fill);
        }
        _ => {
            quad(out, r, 0.0, border);
            quad(out, inner, 0.0, fill);
        }
    }
}
