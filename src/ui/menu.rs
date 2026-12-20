//! The sidebar's right-click menu: a dark panel at the pointer with a
//! header naming what it is for, then its items, each with a stroke icon,
//! a label and its keys. Kept inside the window; in a window too short
//! for all of it, the items scroll under the fixed header, with a dim
//! chevron above or below when there are more that way.

use super::{Hit, NONE, Prim, Rect, Rgba, Ui, UiState, ellipsize, framed, label, quad};
use crate::scene::{Font, rgb};
use crate::sidebar_menu::{self, BORDER, CUE_H, HEADER_H, ITEM_H, Item, Kind, MARGIN, PAD, SEP_H, Tone};

/// The menu as `ui` draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuView {
    pub kind: Kind,
    /// The name in the header, a folder's ending in `/`.
    pub name: String,
    /// After the header; `None` is a separator.
    pub entries: Vec<Option<Item>>,
    /// Index in `entries` of the highlighted item.
    pub highlight: usize,
    /// Where it was opened, in pixels.
    pub at: (f32, f32),
    /// The first entry shown when they scroll.
    pub top: usize,
}

const PANEL: Rgba = rgb(0x1F222B, 1.0);
const LINE: Rgba = rgb(0x343845, 1.0);
const HOVER: Rgba = rgb(0x2F3440, 1.0);
const KIND: Rgba = rgb(0x8D93A3, 1.0);
const NAME: Rgba = rgb(0xC9CDD8, 1.0);
const TEXT: Rgba = rgb(0xD4D7E0, 1.0);
const MINT: Rgba = rgb(0x7FD6B0, 1.0);
const DANGER: Rgba = rgb(0xFF8A7A, 1.0);
/// The chevrons that say more items are above or below.
const CUE: Rgba = rgb(0x8D93A3, 0.6);
const RADIUS: f32 = 11.0;
const ICON: f32 = 15.0;

/// Where the menu goes in a window of `st`'s size: placed at the pointer
/// as `sidebar_menu::place` says, under the title bar and above the
/// status bar (`area`), no taller than that.
pub(super) fn rect(st: &UiState, m: &MenuView, s: f32) -> Rect {
    let bounds = area(st.width, st.height, s);
    let (w, mut h) = sidebar_menu::size(&m.entries);
    if let Some(room) = sidebar_menu::body(&m.entries, bounds.h / s) {
        h = 2.0 * (BORDER + PAD) + HEADER_H + 2.0 * CUE_H + room;
    }
    let (w, h) = (w * s, h * s);
    let (x, y) = sidebar_menu::place(m.at, (w, h), bounds, MARGIN * s);
    Rect::new(x, y, w, h.min(bounds.y + bounds.h - y - MARGIN * s).max(0.0))
}

/// Where the menu may go, in pixels: the window between the title bar and
/// the status bar.
pub fn area(width: f32, height: f32, s: f32) -> Rect {
    super::content_rect(width, height, s)
}

/// The entries shown, `top..end`, and the room for them in points, when
/// they scroll: `None` when all show.
fn scrolled(st: &UiState, m: &MenuView, s: f32) -> Option<(usize, usize, f32)> {
    let room = sidebar_menu::body(&m.entries, area(st.width, st.height, s).h / s)?;
    let top = sidebar_menu::scroll_to(&m.entries, m.top, m.highlight, room);
    Some((top, sidebar_menu::shown_end(&m.entries, top, room), room))
}

pub(super) fn draw(ui: &mut Ui, st: &UiState, m: &MenuView) {
    let (s, hair) = (ui.s, ui.hair);
    let panel = rect(st, m, s);
    shadow(&mut ui.over, panel, s);
    framed(&mut ui.over, panel, RADIUS * s, PANEL, LINE, hair);
    ui.hits.push((panel, Hit::Menu));
    let inset = (BORDER + PAD) * s;
    let (x0, w) = (panel.x + inset, (panel.w - 2.0 * inset).max(0.0));
    let mut y = panel.y + inset;
    let pad = 10.0 * s;
    let right = x0 + w - pad;

    // Header: the kind, then the name, cut to the panel.
    let size = 12.0 * s;
    let cy = y + HEADER_H * s / 2.0;
    let word = m.kind.word();
    label(&mut ui.over, x0 + pad, cy, word, (Font::Mono, size, KIND), None);
    let nx = x0 + pad + ui.width(word, Font::Mono, size) + 8.0 * s;
    let room = (right - nx).max(0.0);
    let name = ellipsize(ui, &m.name, Font::Mono, size, room);
    label(&mut ui.over, nx, cy, name, (Font::Mono, size, NAME), Some(room));
    y += HEADER_H * s;

    let (top, end) = match scrolled(st, m, s) {
        Some((top, end, room)) => {
            let mid = x0 + w / 2.0;
            if top > 0 {
                cue(&mut ui.over, mid, y + CUE_H * s / 2.0, s, true);
            }
            if end < m.entries.len() {
                cue(&mut ui.over, mid, y + (CUE_H + room + CUE_H / 2.0) * s, s, false);
            }
            y += CUE_H * s;
            (top, end)
        }
        None => (0, m.entries.len()),
    };
    for (i, entry) in m.entries.iter().enumerate().take(end).skip(top) {
        let Some(item) = entry else {
            let sep = Rect::new(x0 + 8.0 * s, y + 4.0 * s, (w - 16.0 * s).max(0.0), hair);
            quad(&mut ui.over, sep, 0.0, LINE);
            y += SEP_H * s;
            continue;
        };
        let row = Rect::new(x0, y, w, ITEM_H * s);
        y += ITEM_H * s;
        if i == m.highlight {
            quad(&mut ui.over, row, 6.0 * s, HOVER);
        }
        ui.hits.push((row, Hit::MenuItem(i)));
        let (color, icon_color) = match item.tone() {
            Tone::Plain => (TEXT, KIND),
            Tone::Mint => (MINT, MINT),
            Tone::Danger => (DANGER, DANGER),
        };
        let rcy = row.y + row.h / 2.0;
        let ix = row.x + pad;
        icon(&mut ui.over, *item, ix, rcy - ICON * s / 2.0, s, icon_color);
        let tx = ix + (ICON + 10.0) * s;
        let mut end = right;
        if let Some(keys) = item.shortcut() {
            let kw = ui.width(keys, Font::Mono, size);
            let kx = right - kw;
            if kx > tx + 20.0 * s {
                label(&mut ui.over, kx, rcy, keys, (Font::Mono, size, KIND), Some(kw));
                end = kx - 10.0 * s;
            }
        }
        let tsize = 13.0 * s;
        let room = (end - tx).max(0.0);
        let text = ellipsize(ui, item.label(), Font::UiMedium, tsize, room);
        label(&mut ui.over, tx, rcy, text, (Font::UiMedium, tsize, color), Some(room));
    }
}

/// A small chevron centred at (`x`, `y`), pointing up or down.
fn cue(out: &mut Vec<Prim>, x: f32, y: f32, s: f32, up: bool) {
    let size = 10.0;
    let mut pen = Pen { out, x: x - size * s / 2.0, y: y - size * s / 2.0, u: size * s / 24.0, c: CUE };
    if up {
        pen.line(&[(5.0, 15.0), (12.0, 8.0), (19.0, 15.0)]);
    } else {
        pen.line(&[(5.0, 9.0), (12.0, 16.0), (19.0, 9.0)]);
    }
}

/// The panel's shadow: a wide soft one below it and a tight one under
/// its edge, as layers of faint rounded quads that grow outwards (the
/// renderer has no blur).
fn shadow(out: &mut Vec<Prim>, panel: Rect, s: f32) {
    const LAYERS: usize = 6;
    for k in 0..LAYERS {
        let g = (2.0 + 5.0 * k as f32) * s;
        let r = Rect::new(panel.x - g, panel.y + 12.0 * s - g * 0.6, panel.w + 2.0 * g, panel.h + g * 1.6);
        quad(out, r, (RADIUS * s + g).min(r.w / 2.0), [0.0, 0.0, 0.0, 0.075]);
    }
    let tight = Rect::new(panel.x - 1.0 * s, panel.y + 1.0 * s, panel.w + 2.0 * s, panel.h + 2.0 * s);
    quad(out, tight, RADIUS * s + s, [0.0, 0.0, 0.0, 0.3]);
}

/// The item's 15px icon, its top-left corner at (`x`, `y`): the design's
/// stroke icons on a 24 unit grid, made of quads. Straight strokes are
/// one quad each; slanted ones step small round dots along their length.
fn icon(out: &mut Vec<Prim>, item: Item, x: f32, y: f32, s: f32, c: Rgba) {
    let pen = Pen { out, x, y, u: ICON * s / 24.0, c };
    pen.draw(item);
}

struct Pen<'a> {
    out: &'a mut Vec<Prim>,
    x: f32,
    y: f32,
    /// Pixels per grid unit.
    u: f32,
    c: Rgba,
}

impl Pen<'_> {
    fn draw(mut self, item: Item) {
        match item {
            Item::Open => {
                self.line(&[(5.0, 12.0), (19.0, 12.0)]);
                self.line(&[(13.0, 6.0), (19.0, 12.0), (13.0, 18.0)]);
            }
            Item::OpenWith => {
                self.rect(4.0, 4.0, 16.0, 16.0, 3.0);
                self.line(&[(10.0, 14.0), (14.0, 10.0)]);
                self.line(&[(10.0, 10.0), (14.0, 10.0), (14.0, 14.0)]);
            }
            Item::Reveal => {
                self.folder();
                self.rect(9.5, 10.5, 5.0, 5.0, 2.5);
            }
            Item::NewFolder => {
                self.folder();
                self.line(&[(12.0, 10.0), (12.0, 16.0)]);
                self.line(&[(9.0, 13.0), (15.0, 13.0)]);
            }
            Item::CopyPath | Item::CopyRelative | Item::CopyName => {
                self.rect(8.0, 8.0, 12.0, 12.0, 2.0);
                self.line(&[(16.0, 8.0), (16.0, 6.0), (14.0, 4.0), (6.0, 4.0), (4.0, 6.0), (4.0, 14.0), (6.0, 16.0), (8.0, 16.0)]);
            }
            Item::Rename => self.line(&[(4.0, 20.0), (8.0, 20.0), (19.0, 9.0), (15.0, 5.0), (4.0, 16.0), (4.0, 20.0)]),
            Item::Trash => {
                self.line(&[(4.0, 7.0), (20.0, 7.0)]);
                self.line(&[(10.0, 7.0), (10.0, 4.0), (14.0, 4.0), (14.0, 7.0)]);
                self.line(&[(6.0, 7.0), (7.0, 20.0), (17.0, 20.0), (18.0, 7.0)]);
            }
            Item::NewTerminal => {
                self.line(&[(5.0, 7.0), (10.0, 12.0), (5.0, 17.0)]);
                self.line(&[(12.0, 18.0), (19.0, 18.0)]);
            }
            Item::NewFile => {
                self.line(&[(14.0, 3.0), (7.0, 3.0), (5.0, 5.0), (5.0, 19.0), (7.0, 21.0), (17.0, 21.0), (19.0, 19.0), (19.0, 8.0), (14.0, 3.0)]);
                self.line(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
                self.line(&[(12.0, 12.0), (12.0, 18.0)]);
                self.line(&[(9.0, 15.0), (15.0, 15.0)]);
            }
        }
    }

    /// The folder outline of Reveal and New Folder: a body with a tab.
    fn folder(&mut self) {
        self.line(&[(3.0, 7.0), (3.0, 6.5), (4.5, 5.0), (9.0, 5.0), (11.0, 7.0), (19.0, 7.0), (21.0, 9.0), (21.0, 17.0), (19.0, 19.0), (5.0, 19.0), (3.0, 17.0), (3.0, 7.0)]);
    }

    fn at(&self, (gx, gy): (f32, f32)) -> (f32, f32) {
        (self.x + gx * self.u, self.y + gy * self.u)
    }

    /// The stroke's width: 2 units, as in the design.
    fn width(&self) -> f32 {
        2.0 * self.u
    }

    /// A rounded rect stroked along its edge.
    fn rect(&mut self, gx: f32, gy: f32, gw: f32, gh: f32, gr: f32) {
        let w = self.width();
        let (x, y) = self.at((gx, gy));
        let r = Rect::new(x - w / 2.0, y - w / 2.0, gw * self.u + w, gh * self.u + w);
        framed(self.out, r, gr * self.u + w / 2.0, NONE, self.c, w);
    }

    /// Strokes through `points`, with round ends and joins.
    fn line(&mut self, points: &[(f32, f32)]) {
        let w = self.width();
        for pair in points.windows(2) {
            let (a, b) = (self.at(pair[0]), self.at(pair[1]));
            if (a.0 - b.0).abs() < 0.01 || (a.1 - b.1).abs() < 0.01 {
                let r = Rect::new(a.0.min(b.0) - w / 2.0, a.1.min(b.1) - w / 2.0, (a.0 - b.0).abs() + w, (a.1 - b.1).abs() + w);
                quad(self.out, r, w / 2.0, self.c);
                continue;
            }
            let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            let steps = (len / (w * 0.3)).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let t = k as f32 / steps as f32;
                let (px, py) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                quad(self.out, Rect::new(px - w / 2.0, py - w / 2.0, w, w), w / 2.0, self.c);
            }
        }
    }
}
