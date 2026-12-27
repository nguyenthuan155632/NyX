//! The menus: the sidebar's right-click menu, and those NyX's own buttons
//! open (see `popup`). A dark panel with a header, then its items, each with
//! an icon or a tick where the menu has them, a label and its keys. Kept
//! inside the window; in a window too short for all of it, the items scroll
//! under the fixed header, with a dim chevron above or below when there are
//! more that way. The tip of a button is drawn here too.

use super::{Hit, NONE, Prim, Rect, Rgba, Ui, UiState, ellipsize, framed, label, quad};
use crate::popup::{self, Popup};
use crate::scene::{Font, rgb};
use crate::sidebar_menu::{self, BORDER, CUE_H, HEADER_H, Item, Kind, MARGIN, PAD, Row, SEP_H, Tone};

/// The sidebar's menu as `ui` draws it.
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
    /// Scrolled there by hand (see `sidebar_menu::Menu`).
    pub by_hand: bool,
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

/// Text of an item that cannot act now.
const DIM: Rgba = rgb(0x6A7080, 1.0);

/// A menu, whichever: what `rect` and `draw` need of it.
pub(super) struct Menu<'a> {
    /// The word the header starts with, and what follows it.
    head: (&'a str, &'a str),
    /// The header is a field, with its text or nothing typed yet.
    typed: Option<&'a str>,
    /// Its width, in points.
    width: f32,
    lines: Vec<Line<'a>>,
    highlight: usize,
    at: (f32, f32),
    top: usize,
    by_hand: bool,
}

enum Line<'a> {
    Rule,
    /// A group's name, or a note, and how tall it is.
    Words(&'a str, Rgba, f32),
    Item { mark: Mark, name: &'a str, keys: &'a str, ink: Rgba, mark_ink: Rgba, dim: bool },
}

/// Before an item's label.
#[derive(Clone, Copy)]
enum Mark {
    None,
    Icon(Item),
    /// The one that holds of a choice, or the room for the tick.
    Tick(bool),
}

impl Row for Line<'_> {
    fn height(&self) -> f32 {
        match self {
            Line::Rule => SEP_H,
            Line::Words(_, _, h) => *h,
            Line::Item { .. } => sidebar_menu::ITEM_H,
        }
    }

    fn chosen(&self) -> bool {
        matches!(self, Line::Item { dim: false, .. })
    }
}

/// The width of the menu of commands, in points.
const COMMANDS_W: f32 = 330.0;

/// The menu that is open, if one is: the sidebar's or one of `popup`'s.
pub(super) fn open<'a>(st: &UiState<'a>) -> Option<Menu<'a>> {
    st.popup.map(of_popup).or_else(|| st.sidebar.and_then(|v| v.menu.as_ref()).map(of_sidebar))
}

fn of_sidebar(m: &MenuView) -> Menu<'_> {
    let line = |entry: &Option<Item>| match *entry {
        None => Line::Rule,
        Some(item) => {
            let (ink, mark_ink) = match item.tone() {
                Tone::Plain => (TEXT, KIND),
                Tone::Mint => (MINT, MINT),
                Tone::Danger => (DANGER, DANGER),
            };
            Line::Item { mark: Mark::Icon(item), name: item.label(), keys: item.shortcut().unwrap_or(""), ink, mark_ink, dim: false }
        }
    };
    Menu {
        head: (m.kind.word(), &m.name),
        typed: None,
        width: sidebar_menu::WIDTH,
        lines: m.entries.iter().map(line).collect(),
        highlight: m.highlight,
        at: m.at,
        top: m.top,
        by_hand: m.by_hand,
    }
}

fn of_popup(p: &Popup) -> Menu<'_> {
    let lines = p
        .entries
        .iter()
        .map(|row| match row {
            popup::Row::Line => Line::Rule,
            popup::Row::Heading(words) | popup::Row::Note(words) => Line::Words(words, KIND, row.height()),
            popup::Row::Item(item) => Line::Item {
                mark: item.ticked.map_or(Mark::None, Mark::Tick),
                name: &item.name,
                keys: item.keys,
                ink: if item.dim { DIM } else { TEXT },
                mark_ink: MINT,
                dim: item.dim,
            },
        })
        .collect();
    let (head, typed, width) = match &p.target {
        popup::Kind::Commands { filter, .. } => (("menu", "Type to filter"), Some(filter.as_str()), COMMANDS_W),
        popup::Kind::Engines => (("page", "show this one in"), None, sidebar_menu::WIDTH),
        popup::Kind::Languages => (("voice", "language"), None, sidebar_menu::WIDTH),
        popup::Kind::Agents => (("pilot", "insert it for"), None, COMMANDS_W),
    };
    Menu { head, typed, width, lines, highlight: p.highlight, at: p.at, top: p.top, by_hand: p.by_hand }
}

/// Where the menu goes in a window of `st`'s size: placed at the pointer
/// as `sidebar_menu::place` says, under the title bar and above the
/// status bar (`area`), no taller than that.
pub(super) fn rect(st: &UiState, m: &Menu, s: f32) -> Rect {
    let bounds = area(st.width, st.height, s);
    let (_, mut h) = sidebar_menu::size(&m.lines);
    if let Some(room) = sidebar_menu::body(&m.lines, bounds.h / s) {
        h = 2.0 * (BORDER + PAD) + HEADER_H + 2.0 * CUE_H + room;
    }
    let (w, h) = (m.width * s, h * s);
    let (x, y) = sidebar_menu::place(m.at, (w, h), bounds, MARGIN * s);
    Rect::new(x, y, w, h.min(bounds.y + bounds.h - y - MARGIN * s).max(0.0))
}

/// Where the menu of the button `r` opens, in a window as wide as `width`:
/// under it, its right edge at the button's where it does not fit to its
/// right.
pub fn popup_at(r: Rect, width: f32, popup_width: f32, s: f32) -> (f32, f32) {
    let w = popup_width * s;
    let x = if r.x + w + MARGIN * s <= width { r.x } else { (r.x + r.w - w).max(0.0) };
    (x, r.y + r.h + 2.0 * s)
}

/// The widths of `popup`'s menus, in points.
pub fn popup_width(kind: &popup::Kind) -> f32 {
    if matches!(kind, popup::Kind::Commands { .. } | popup::Kind::Agents) { COMMANDS_W } else { sidebar_menu::WIDTH }
}

/// Where the menu may go, in pixels: the window between the title bar and
/// the status bar.
pub fn area(width: f32, height: f32, s: f32) -> Rect {
    super::content_rect(width, height, s)
}

/// The entries shown, `top..end`, and the room for them in points, when
/// they scroll: `None` when all show.
fn scrolled(st: &UiState, m: &Menu, s: f32) -> Option<(usize, usize, f32)> {
    let room = sidebar_menu::body(&m.lines, area(st.width, st.height, s).h / s)?;
    let top = sidebar_menu::shown_top(&m.lines, m.top, m.highlight, m.by_hand, room);
    Some((top, sidebar_menu::shown_end(&m.lines, top, room), room))
}

pub(super) fn draw(ui: &mut Ui, st: &UiState, m: &Menu) {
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

    // Header: the kind, then the name or what is typed, cut to the panel.
    let size = 12.0 * s;
    let cy = y + HEADER_H * s / 2.0;
    let (word, rest) = m.head;
    label(&mut ui.over, x0 + pad, cy, word, (Font::Mono, size, KIND), None);
    let nx = x0 + pad + ui.width(word, Font::Mono, size) + 8.0 * s;
    let room = (right - nx).max(0.0);
    match m.typed {
        Some(typed) => {
            let typed = ellipsize(ui, typed, Font::Mono, size, room - 4.0 * s);
            let tw = ui.width(&typed, Font::Mono, size);
            quad(&mut ui.over, Rect::new(nx + tw + s, cy - 7.0 * s, 1.5 * s, 14.0 * s), 0.0, MINT);
            if typed.is_empty() {
                label(&mut ui.over, nx + 6.0 * s, cy, rest, (Font::Mono, size, DIM), Some(room - 6.0 * s));
            } else {
                label(&mut ui.over, nx, cy, typed, (Font::Mono, size, NAME), Some(room));
            }
        }
        None => {
            let name = ellipsize(ui, rest, Font::Mono, size, room);
            label(&mut ui.over, nx, cy, name, (Font::Mono, size, NAME), Some(room));
        }
    }
    y += HEADER_H * s;

    let (top, end) = match scrolled(st, m, s) {
        Some((top, end, room)) => {
            let mid = x0 + w / 2.0;
            if top > 0 {
                cue(&mut ui.over, mid, y + CUE_H * s / 2.0, s, true);
            }
            if end < m.lines.len() {
                cue(&mut ui.over, mid, y + (CUE_H + room + CUE_H / 2.0) * s, s, false);
            }
            y += CUE_H * s;
            (top, end)
        }
        None => (0, m.lines.len()),
    };
    for (i, line) in m.lines.iter().enumerate().take(end).skip(top) {
        let row = Rect::new(x0, y, w, line.height() * s);
        y += row.h;
        let rcy = row.y + row.h / 2.0;
        let ix = row.x + pad;
        let (mark, name, keys, ink, mark_ink) = match *line {
            Line::Rule => {
                let sep = Rect::new(x0 + 8.0 * s, row.y + 4.0 * s, (w - 16.0 * s).max(0.0), hair);
                quad(&mut ui.over, sep, 0.0, LINE);
                continue;
            }
            Line::Words(words, ink, _) => {
                let room = (right - ix).max(0.0);
                let words = ellipsize(ui, words, Font::UiMedium, 11.5 * s, room);
                label(&mut ui.over, ix, rcy + 2.0 * s, words, (Font::UiMedium, 11.5 * s, ink), Some(room));
                continue;
            }
            Line::Item { mark, name, keys, ink, mark_ink, .. } => (mark, name, keys, ink, mark_ink),
        };
        if line.chosen() {
            if i == m.highlight {
                quad(&mut ui.over, row, 6.0 * s, HOVER);
            }
            ui.hits.push((row, Hit::MenuItem(i)));
        }
        let tx = match mark {
            Mark::None => ix,
            Mark::Icon(item) => {
                icon(&mut ui.over, item, ix, rcy - ICON * s / 2.0, s, mark_ink);
                ix + (ICON + 10.0) * s
            }
            Mark::Tick(on) => {
                if on {
                    let mut pen = Pen { out: &mut ui.over, x: ix, y: rcy - ICON * s / 2.0, u: ICON * s / 24.0, c: mark_ink };
                    pen.line(&[(5.0, 12.5), (10.0, 17.5), (19.0, 7.0)]);
                }
                ix + (ICON + 10.0) * s
            }
        };
        let mut end = right;
        if !keys.is_empty() {
            let kw = ui.width(keys, Font::Mono, size);
            let kx = right - kw;
            if kx > tx + 20.0 * s {
                let ink = if line.chosen() { KIND } else { DIM };
                label(&mut ui.over, kx, rcy, keys, (Font::Mono, size, ink), Some(kw));
                end = kx - 10.0 * s;
            }
        }
        let tsize = 13.0 * s;
        let room = (end - tx).max(0.0);
        let text = ellipsize(ui, name, Font::UiMedium, tsize, room);
        label(&mut ui.over, tx, rcy, text, (Font::UiMedium, tsize, ink), Some(room));
    }
}

/// The tip of a button, once the pointer has rested on it.
#[derive(Clone, Debug, PartialEq)]
pub struct TipView {
    pub hit: Hit,
    pub name: String,
    pub keys: &'static str,
    /// Where native views lie, in pixels: they would hide it.
    pub views: Vec<Rect>,
}

const TIP_H: f32 = 24.0;
/// Between the button and its tip.
const TIP_GAP: f32 = 5.0;

/// Where a tip `w` by `h` for the button `r` goes: under a button of the
/// title bar and over one below it, else on the other side, else beside it.
/// In the window, clear of the button, so of the pointer, and of `views`:
/// what lies beside a page (its address row, the bar above it) has the
/// room. `None` when nothing does.
fn tip_place((w, h): (f32, f32), r: Rect, (width, height): (f32, f32), views: &[Rect], s: f32) -> Option<Rect> {
    let (gap, edge) = (TIP_GAP * s, MARGIN * s);
    let x = (r.x + (r.w - w) / 2.0).min(width - edge - w).max(edge);
    let y = r.y + (r.h - h) / 2.0;
    let below = Rect::new(x, r.y + r.h + gap, w, h);
    let above = Rect::new(x, r.y - gap - h, w, h);
    let beside = [Rect::new(r.x - gap - w, y, w, h), Rect::new(r.x + r.w + gap, y, w, h)];
    let first = if r.y < super::TITLE_H * s { [below, above] } else { [above, below] };
    let inside = |t: &Rect| t.x >= 0.0 && t.y >= 0.0 && t.x + t.w <= width && t.y + t.h <= height;
    first.into_iter().chain(beside).find(|t| inside(t) && !views.iter().any(|v| super::overlaps(v, t)))
}

/// Draws the tip and says where; it takes no clicks.
pub(super) fn draw_tip(ui: &mut Ui, st: &UiState, tip: &TipView) -> Option<Rect> {
    let s = ui.s;
    let button = ui.hits.iter().rev().find(|(_, hit)| *hit == tip.hit)?.0;
    let (pad, gap, size) = (9.0 * s, 8.0 * s, 12.0 * s);
    let kw = ui.width(tip.keys, Font::Mono, size);
    let keys = if tip.keys.is_empty() { 0.0 } else { gap + kw };
    let most = (st.width - 2.0 * (MARGIN * s + pad) - keys).max(0.0);
    let name = ellipsize(ui, &tip.name, Font::UiMedium, size, most);
    let nw = ui.width(&name, Font::UiMedium, size).min(most);
    let r = tip_place((nw + keys + 2.0 * pad, TIP_H * s), button, (st.width, st.height), &tip.views, s)?;
    let cy = r.y + r.h / 2.0;
    framed(&mut ui.over, r, 6.0 * s, PANEL, LINE, ui.hair);
    label(&mut ui.over, r.x + pad, cy, name, (Font::UiMedium, size, TEXT), Some(nw + s));
    if !tip.keys.is_empty() {
        label(&mut ui.over, r.x + pad + nw + gap, cy, tip.keys, (Font::Mono, size, KIND), None);
    }
    Some(r)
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

#[cfg(test)]
mod tests {
    use super::super::{PaneChrome, StatusInfo, TabInfo, WebChrome, build, git, webpane};
    use super::*;
    use crate::browsing::{Driver, Engine, Page, Profile, Shared};
    use crate::commands::{self, Now};
    use crate::scene::{FakeMeasure as Fake, Measure};

    const SIZES: [(f32, f32); 5] = [(360.0, 240.0), (360.0, 700.0), (640.0, 420.0), (1100.0, 700.0), (2200.0, 1300.0)];

    fn state<'a>((w, h): (f32, f32), scale: f32, tabs: &'a [TabInfo], status: &'a StatusInfo) -> UiState<'a> {
        UiState {
            width: w * scale,
            height: h * scale,
            scale,
            window_focused: true,
            tabs,
            status,
            panes: &[],
            finder: None,
            history: None,
            glass: None,
            find: None,
            workers: None,
            phone: None,
            controlled: None,
            watermark: true,
            sidebar: None,
            git: None,
            hover: Hit::None,
            tab_scroll: 0,
            reveal_active: true,
            recent: Default::default(),
            web: Some(false),
            review: None,
            popup: None,
            tip: None,
            pilot: None,
            found: None,
        }
    }

    fn at(l: &super::super::Layout, hit: Hit) -> Option<Rect> {
        l.hits.iter().rev().find(|(_, h)| *h == hit).map(|(r, _)| *r)
    }

    fn tab() -> Vec<TabInfo> {
        vec![TabInfo { title: "~/một thư mục có tên rất dài".into(), active: true, ..TabInfo::default() }]
    }

    /// What `prims` draws reaches: (left, right) of each, with its text.
    fn spans(prims: &[Prim]) -> Vec<(f32, f32, f32, String)> {
        prims
            .iter()
            .filter_map(|p| match p {
                Prim::Label(l) => {
                    let w = Fake.text_width(&l.text, l.font, l.size);
                    Some((l.x, l.x + l.max_width.map_or(w, |m| m.min(w)), l.y, l.text.clone()))
                }
                Prim::Quad(_) => None,
            })
            .collect()
    }

    #[test]
    fn the_menu_opens_under_its_button_inside_the_window() {
        let (t, status) = (tab(), StatusInfo::default());
        let docked = git::GitView { width: 300.0, docked: 300.0, ..git::GitView::default() };
        for scale in [1.0, 2.0] {
            for size in SIZES {
                for git in [None, Some(&docked)] {
                    let mut st = state(size, scale, &t, &status);
                    st.git = git;
                    let what = format!("{size:?} at {scale}");
                    let button = at(&build(&st, &mut Fake), Hit::MenuButton).unwrap_or_else(|| panic!("{what}: no button"));
                    let mut popup = Popup::commands(Now::default(), (0.0, 0.0));
                    popup.at = popup_at(button, st.width, popup_width(&popup.target), scale);
                    for typed in ["", "xyz", "ộ một chuỗi tìm kiếm dài hơn chỗ của nó"] {
                        let mut popup = popup.clone();
                        popup.typed(typed);
                        let st = UiState { popup: Some(&popup), ..st };
                        let l = build(&st, &mut Fake);
                        let panel = at(&l, Hit::Menu).unwrap();
                        let room = area(st.width, st.height, scale);
                        assert!(panel.x >= 0.0 && panel.x + panel.w <= st.width, "{what}: {panel:?}");
                        assert!(panel.y >= room.y && panel.y + panel.h <= room.y + room.h, "{what}: {panel:?}");
                        assert!(!super::super::overlaps(&panel, &button), "{what}");
                        for (x, right, y, text) in spans(&l.over).into_iter().filter(|s| panel.contains(s.0, s.2)) {
                            assert!(x >= panel.x && right <= panel.x + panel.w && y <= panel.y + panel.h, "{what}: {text:?}");
                        }
                        for (r, i) in l.hits.iter().filter_map(|(r, h)| if let Hit::MenuItem(i) = h { Some((r, *i)) } else { None }) {
                            assert!(popup.does(i).is_some(), "{what}: a dim item answers");
                            assert!(r.y >= panel.y && r.y + r.h <= panel.y + panel.h, "{what}: {i}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_dim_item_neither_lights_nor_answers_and_no_name_is_cut() {
        let (t, status) = (tab(), StatusInfo::default());
        let popup = Popup::commands(Now::default(), (700.0, 48.0));
        let mut st = state((1100.0, 2200.0), 1.0, &t, &status);
        st.popup = Some(&popup);
        let l = build(&st, &mut Fake);
        let texts: Vec<String> = spans(&l.over).into_iter().map(|s| s.3).collect();
        for (i, row) in popup.entries.iter().enumerate() {
            let popup::Row::Item(item) = row else { continue };
            assert!(texts.contains(&item.name) && (item.keys.is_empty() || texts.iter().any(|t| t == item.keys)), "{item:?}: {texts:?}");
            assert_eq!(at(&l, Hit::MenuItem(i)).is_some(), row.chosen(), "{item:?}");
        }
        // The same hover changes nothing else.
        st.hover = Hit::GlassButton;
        assert_eq!(build(&st, &mut Fake).under, l.under);
    }

    #[test]
    fn the_choice_of_engine_ticks_one_and_says_what_it_does() {
        let (t, status) = (tab(), StatusInfo::default());
        for engine in [Engine::WebKit, Engine::Chrome] {
            let popup = Popup::engines(1, engine, None, (300.0, 90.0));
            let mut st = state((800.0, 600.0), 2.0, &t, &status);
            st.popup = Some(&popup);
            let l = build(&st, &mut Fake);
            let texts: Vec<String> = spans(&l.over).into_iter().map(|s| s.3).collect();
            for words in ["show this one in", "WebKit", "Chrome", "It loads again with other logins"] {
                assert!(texts.iter().any(|t| t == words), "{words}: {texts:?}");
            }
        }
    }

    #[test]
    fn the_languages_open_over_the_status_bar() {
        let t = tab();
        let status = StatusInfo { language: Some("VI".into()), ..StatusInfo::default() };
        for scale in [1.0, 2.0] {
            for size in SIZES {
                let mut st = state(size, scale, &t, &status);
                let button = at(&build(&st, &mut Fake), Hit::VoiceLanguage).unwrap();
                let mut popup = Popup::languages(Some("ru"), (0.0, 0.0));
                popup.at = popup_at(button, st.width, popup_width(&popup.target), scale);
                st.popup = Some(&popup);
                let l = build(&st, &mut Fake);
                let (panel, room) = (at(&l, Hit::Menu).unwrap(), area(st.width, st.height, scale));
                assert!(panel.x >= 0.0 && panel.x + panel.w <= st.width, "{size:?}: {panel:?}");
                assert!(panel.y >= room.y && panel.y + panel.h <= room.y + room.h, "{size:?}: {panel:?}");
                assert!(!super::super::overlaps(&panel, &button), "{size:?}");
                assert!(at(&l, Hit::MenuItem(popup.highlight)).is_some(), "{size:?}: what is set is in sight");
            }
        }
    }

    #[test]
    fn tips_keep_off_the_pointer_the_edges_and_the_pages() {
        let (t, status) = (tab(), StatusInfo { language: Some("VI".into()), ..StatusInfo::default() });
        let page = Page::new(Profile::Person, None, &Shared::default());
        let driven = Page::new(Profile::Agent, Some("claude".into()), &Shared::default());
        assert!(matches!(driven.view().driver, Driver::Agent(_)));
        let extras = webpane::Extras { star: Some(false), shield: Some(true), bigger: Some(false), ..Default::default() };
        for scale in [1.0, 2.0] {
            for size in SIZES {
                let mut st = state(size, scale, &t, &status);
                let c = area(st.width, st.height, scale);
                // Pages all over: beside each other, and one under them.
                let (w, h) = (c.w / 2.0, c.h / 2.0);
                let rects = [Rect::new(0.0, c.y, w, h), Rect::new(w, c.y, w, h), Rect::new(0.0, c.y + h, c.w, h)];
                let panes: Vec<PaneChrome> = rects
                    .iter()
                    .zip([&page, &driven, &page])
                    .map(|(&rect, page)| PaneChrome { rect, focused: true, chip: None, web: Some(WebChrome { view: page.view(), extras, focused: true, keys: true }) })
                    .collect();
                st.panes = &panes;
                let views: Vec<Rect> = panes.iter().map(|p| webpane::bands(p.rect, &p.web.as_ref().unwrap().view, &extras, scale, &mut Fake).page).filter(|v| v.w > 0.0 && v.h > 0.0).collect();
                let plain = build(&st, &mut Fake);
                for (button, hit) in plain.hits.iter().filter(|(_, h)| commands::has_tip(*h)) {
                    let (name, keys) = commands::tip(*hit, &Now::default()).unwrap();
                    let tip = TipView { hit: *hit, name: name.into_owned(), keys, views: views.clone() };
                    let st = UiState { tip: Some(&tip), ..st };
                    let l = build(&st, &mut Fake);
                    let what = format!("{hit:?}, {size:?} at {scale}");
                    assert_eq!(l.hits, plain.hits, "{what}: a tip takes no clicks");
                    let r = l
                        .over
                        .iter()
                        .find_map(|p| if let Prim::Quad(q) = p && q.fill == PANEL { Some(q.rect) } else { None })
                        .unwrap_or_else(|| panic!("{what}: no tip"));
                    assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= st.width && r.y + r.h <= st.height, "{what}: {r:?}");
                    assert!(!super::super::overlaps(&r, button), "{what}: over the pointer");
                    assert!(!views.iter().any(|v| super::super::overlaps(v, &r)), "{what}: behind a page");
                    for (x, right, _, text) in spans(&l.over).into_iter().filter(|s| r.contains(s.0, s.2)) {
                        assert!(x > r.x && right < r.x + r.w, "{what}: {text:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_long_tip_is_cut_and_one_of_a_button_not_there_is_none() {
        let (t, status) = (tab(), StatusInfo::default());
        let mut st = state((360.0, 240.0), 1.0, &t, &status);
        let tip = |hit| TipView { hit, name: "Một cái tên dài đến mức không thể vừa ".repeat(5), keys: "⇧⌘L", views: Vec::new() };
        let long = tip(Hit::MenuButton);
        st.tip = Some(&long);
        let l = build(&st, &mut Fake);
        let spans = spans(&l.over);
        assert!(spans.iter().any(|s| s.3.ends_with('…')) && spans.iter().all(|s| s.0 >= 0.0 && s.1 <= 360.0), "{spans:?}");
        let gone = tip(Hit::WebBack(4));
        st.tip = Some(&gone);
        assert!(build(&st, &mut Fake).over.is_empty());
    }
}
