//! What a screen pins under its list and beside its filter: a line of
//! words (a legend, or what to know), then a bar for the selected item
//! with its actions, each with its key, or a one-line field (a name to
//! give) with its buttons; and buttons at the right of the `/` field
//! (Fetch, New branch). Buttons hit as `GitAction(action)`, those that
//! are off too, so the screen can say why.

use super::widgets::{self, BORDER, ButtonSize, DIM, MINT, SELECTED_BORDER, SURFACE_2, TEXT, WINDOW, framed, quad, text_cut};
use super::popover::{PopRow, Popover};
use super::{ActionView, ButtonKind, ButtonView, ChipView, Icon, InputView, Span, Tone};
use crate::gitpanel::GAP;
use crate::scene::{Font, Prim, Rect, rgb};
use crate::ui::{Hit, Ui};

/// The line over the bar.
pub const LINE_H: f32 = 18.0;
/// The bar.
pub const BAR_H: f32 = 44.0;

/// Something on the line over the bar.
#[derive(Clone, Debug, PartialEq)]
pub enum LineItem {
    Chip(ChipView),
    Text(Span),
    /// An icon in a tone before the text after it.
    Icon(Icon, Tone),
}

/// What the bar holds.
#[derive(Clone, Debug, PartialEq)]
pub enum BarKind {
    /// The selected item: its icon and name, then its actions.
    Item { icon: Icon, name: String, buttons: Vec<ActionView> },
    /// A one-line field: its text, what a click on it is, and its buttons.
    Field { icon: Icon, input: InputView, action: u8, buttons: Vec<ActionView> },
}

/// The line and the bar under a list.
#[derive(Clone, Debug, PartialEq)]
pub struct BarView {
    pub line: Vec<LineItem>,
    pub kind: BarKind,
}

impl BarView {
    /// Room it takes under the list, the gap over it included, in points.
    pub fn height(&self) -> f32 {
        let line = if self.line.is_empty() { 0.0 } else { LINE_H + GAP };
        GAP + line + BAR_H
    }
}

/// Draw `b` in `r` (its `height`): the line, then the bar at the bottom.
/// The line goes at `line_y` (pixels) when given: right under a list
/// shorter than its room, rather than over the bar.
pub(in crate::ui) fn draw(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, b: &BarView, (hover, more): (Hit, bool), line_y: Option<f32>) {
    let (s, hair) = (ui.s, ui.hair);
    let bar = Rect::new(r.x, r.y + r.h - BAR_H * s, r.w, BAR_H * s);
    if !b.line.is_empty() {
        let below = bar.y - (GAP + LINE_H) * s;
        let y = line_y.map_or(below, |y| y.min(below));
        line(ui, out, Rect::new(r.x, y, r.w, LINE_H * s), &b.line);
    }
    framed(out, bar, 11.0 * s, SURFACE_2, BORDER, hair);
    let cy = bar.y + bar.h / 2.0;
    let x0 = bar.x + 10.0 * s;
    let right = bar.x + bar.w - 10.0 * s;
    match &b.kind {
        BarKind::Item { icon, name, buttons } => {
            widgets::icon(out, *icon, x0, cy - 7.0 * s, 14.0 * s, widgets::TEXT_2);
            let nx = x0 + 20.0 * s;
            // The name keeps at least this much; buttons that do not fit
            // after it are left out from the end (their keys still work).
            let start = row_of_buttons(ui, out, nx + 80.0 * s, right, cy, buttons, (hover, more));
            text_cut(ui, out, nx, cy, name, (Font::MonoBold, 12.5 * s, TEXT), (start - 10.0 * s - nx).max(0.0));
        }
        BarKind::Field { icon, input, action, buttons } => {
            widgets::icon(out, *icon, x0, cy - 7.0 * s, 14.0 * s, widgets::TEXT_2);
            let fx = x0 + 20.0 * s;
            let start = row_of_buttons(ui, out, fx + 120.0 * s, right, cy, buttons, (hover, more));
            let fr = Rect::new(fx, cy - 15.0 * s, (start - 8.0 * s - fx).max(0.0), 30.0 * s);
            field(ui, out, fr, input);
            ui.hits.push((fr, Hit::GitAction(*action)));
        }
    }
}

/// Buttons as wide as they are, packed against `right`, after `min_x`.
/// Short of room they give up their keycaps first (the keys still work);
/// then those that do not fit go behind a "⋯" at the end (`Hit::GitMore`),
/// whose popover (`more`: open) lists them. Where they start.
fn row_of_buttons(ui: &mut Ui, out: &mut Vec<Prim>, min_x: f32, right: f32, cy: f32, bs: &[ActionView], (hover, more): (Hit, bool)) -> f32 {
    let s = ui.s;
    let total = |ui: &mut Ui, bs: &[ActionView]| bs.iter().map(|b| widgets::button_width(ui, &b.button, ButtonSize::Toolbar)).sum::<f32>() + 6.0 * s * bs.len().saturating_sub(1) as f32;
    let mut shown: Vec<ActionView> = bs.to_vec();
    if right - total(ui, &shown) < min_x {
        for b in &mut shown {
            b.button.keys = None;
        }
    }
    let dots = ButtonView { label: "⋯".into(), ..ButtonView::default() };
    let dots_w = widgets::button_width(ui, &dots, ButtonSize::Toolbar) + 6.0 * s;
    let mut rest: Vec<ActionView> = Vec::new();
    while !shown.is_empty() && right - total(ui, &shown) - if rest.is_empty() { 0.0 } else { dots_w } < min_x {
        rest.insert(0, shown.pop().unwrap());
    }
    if shown.is_empty() && rest.is_empty() {
        return right;
    }
    let mut x = right - total(ui, &shown) - if rest.is_empty() { 0.0 } else { dots_w };
    let start = x;
    for b in &shown {
        let hit = Hit::GitAction(b.action);
        let r = widgets::button(ui, out, x, cy, &b.button, ButtonSize::Toolbar, hover == hit && !b.button.disabled);
        ui.hits.push((r, hit));
        x += r.w + 6.0 * s;
    }
    if !rest.is_empty() {
        let lit = more || hover == Hit::GitMore;
        let r = widgets::button(ui, out, x, cy, &dots, ButtonSize::Toolbar, lit);
        ui.hits.push((r, Hit::GitMore));
        if more {
            // The buttons left out, with their keys, over the page.
            let rows = bs
                .iter()
                .filter(|b| rest.iter().any(|r| r.action == b.action))
                .map(|b| PopRow::Item { label: b.button.label.clone(), keys: b.button.keys.clone(), note: None, selected: false, off: b.button.disabled, danger: b.button.kind == ButtonKind::Danger, current: false, hit: Hit::GitAction(b.action) })
                .collect();
            let p = Popover { anchor: Hit::GitMore, rows, width: 220.0 };
            let bounds = Rect::new(start.min(right - 240.0 * s), cy - 600.0 * s, right - start.min(right - 240.0 * s) + 10.0 * s, 600.0 * s - 22.0 * s);
            let mut top = Vec::new();
            super::popover::draw(ui, &mut top, bounds, &p);
            ui.over.extend(top);
        }
    }
    start
}

/// The line: chips and words, 6 points apart; what does not fit is left
/// out from the end, a last text cut instead when it can be.
fn line(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, items: &[LineItem]) {
    let s = ui.s;
    let cy = r.y + r.h / 2.0;
    let mut x = r.x + 10.0 * s;
    let right = r.x + r.w - 10.0 * s;
    let size = 12.0 * s;
    for (k, item) in items.iter().enumerate() {
        if right - x <= 8.0 * s {
            break;
        }
        // A chip or an icon and the words after it (a legend's entry) go
        // whole or not at all, past the first: "merged" with half its
        // meaning cut is worse than an entry left out.
        if k > 0
            && let (LineItem::Chip(_) | LineItem::Icon(..), Some(LineItem::Text(sp))) = (item, items.get(k + 1))
        {
            let lead = match item {
                LineItem::Chip(c) => widgets::chip_width(ui, c) + 6.0 * s,
                _ => 20.0 * s,
            };
            let font = if sp.mono { Font::Mono } else { Font::Ui };
            if x + lead + ui.width(&sp.text, font, size) > right + 0.01 {
                break;
            }
        }
        match item {
            LineItem::Chip(c) => {
                let w = widgets::chip_width(ui, c);
                if x + w > right {
                    break;
                }
                widgets::chip(ui, out, x, cy, c);
                x += w + 6.0 * s;
            }
            LineItem::Text(sp) => {
                let font = if sp.mono { Font::Mono } else { Font::Ui };
                let c = if sp.tone == Tone::Dim { DIM } else { widgets::tone(sp.tone) };
                x += text_cut(ui, out, x, cy, &sp.text, (font, size, c), right - x) + 10.0 * s;
            }
            LineItem::Icon(i, t) => {
                widgets::icon(out, *i, x, cy - 7.0 * s, 14.0 * s, widgets::tone(*t));
                x += 20.0 * s;
            }
        }
    }
}

/// A one-line field for a name in `r`: the window's colour, the text in
/// the mono font with its caret, selection and composition, a mint
/// border while it has the keys (and the input method its caret).
fn field(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &InputView) {
    let (s, hair) = (ui.s, ui.hair);
    framed(out, r, 8.0 * s, WINDOW, if v.focused { SELECTED_BORDER } else { BORDER }, hair);
    let cy = r.y + r.h / 2.0;
    let x0 = r.x + 10.0 * s;
    let room = (r.w - 20.0 * s).max(0.0);
    let size = 12.5 * s;
    if v.text.is_empty() {
        if !v.focused || v.preedit.is_none() {
            text_cut(ui, out, x0, cy, &v.placeholder, (Font::Ui, size, DIM), room);
        }
        if v.focused {
            caret(ui, out, x0, cy);
        }
        return;
    }
    let caret_at = v.caret.min(v.text.len());
    // Whole characters go from the front until the caret fits.
    let mut start = 0;
    while start < caret_at && ui.width(&v.text[start..caret_at], Font::Mono, size) > room - 2.0 * s {
        start = crate::tabs::next_boundary(&v.text, start).unwrap_or(caret_at).min(caret_at);
    }
    let x_of = |ui: &mut Ui, at: usize| x0 + ui.width(&v.text[start..at.clamp(start, v.text.len())], Font::Mono, size).min(room);
    if let Some((a, b)) = v.selection.filter(|&(a, b)| a < b && b <= v.text.len()).filter(|_| v.focused) {
        let (xa, xb) = (x_of(ui, a), x_of(ui, b));
        quad(out, Rect::new(xa, cy - 8.0 * s, (xb - xa).max(0.0), 16.0 * s), 2.0 * s, rgb(0x7FD6B0, 0.32));
    }
    if let Some((a, b)) = v.preedit.filter(|&(a, b)| a <= b && b <= v.text.len()) {
        let (xa, xb) = (x_of(ui, a), x_of(ui, b));
        quad(out, Rect::new(xa, cy + 7.0 * s, (xb - xa).max(0.0), 1.0 * s), 0.0, TEXT);
    }
    text_cut(ui, out, x0, cy, &v.text[start..], (Font::Mono, size, TEXT), room);
    if v.focused {
        let cx = x_of(ui, caret_at);
        caret(ui, out, cx, cy);
    }
}

fn caret(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32) {
    let s = ui.s;
    let c = Rect::new(x, cy - 8.0 * s, 1.5 * s, 16.0 * s);
    quad(out, c, 0.0, MINT);
    ui.caret = Some(c);
}

/// Buttons at the right of the filter's row `r` (28 points, as the
/// design's toolbar); where they start, for the filter to end before.
pub(in crate::ui) fn tools(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, bs: &[ActionView], hover: Hit) -> f32 {
    let s = ui.s;
    let cy = r.y + r.h / 2.0;
    let mut x = r.x + r.w;
    for b in bs.iter().rev() {
        let w = widgets::button_width(ui, &b.button, ButtonSize::Regular);
        // The filter keeps room to be typed in.
        if x - w < r.x + 140.0 * s {
            break;
        }
        x -= w;
        let hit = Hit::GitAction(b.action);
        let rect = widgets::button(ui, out, x, cy, &b.button, ButtonSize::Regular, hover == hit && !b.button.disabled);
        ui.hits.push((rect, hit));
        x -= 8.0 * s;
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::git::{ButtonKind, ButtonView};

    use crate::scene::FakeMeasure as Fake;

    fn ui(m: &mut Fake) -> Ui<'_> {
        Ui { s: 2.0, hair: 2.0, hover: Hit::None, m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None }
    }

    fn button(label: &str, keys: &str, action: u8, disabled: bool) -> ActionView {
        ActionView { button: ButtonView { label: label.into(), kind: ButtonKind::Ghost, icon: None, keys: Some(keys.into()), disabled }, action }
    }

    fn actions() -> Vec<ActionView> {
        vec![button("Checkout", "↩", 3, true), button("Rename", "r", 4, false), button("Pull", "⇧P", 5, false), button("Push", "p", 6, false), button("Delete", "⌫", 7, true)]
    }

    /// The bar sits at the bottom of its rect, its buttons hit as their
    /// actions (those that are off too), in order.
    #[test]
    fn the_bar_and_its_buttons() {
        let b = BarView { line: vec![LineItem::Text(Span::plain("checked out"))], kind: BarKind::Item { icon: Icon::Branch, name: "perf/glyph-atlas-batching".into(), buttons: actions() } };
        assert_eq!(b.height(), GAP + LINE_H + GAP + BAR_H);
        let mut m = Fake;
        let mut u = ui(&mut m);
        let mut out = Vec::new();
        let r = Rect::new(0.0, 100.0, 1112.0 * 2.0, b.height() * 2.0);
        draw(&mut u, &mut out, r, &b, (Hit::None, false), None);
        let hits: Vec<(Rect, u8)> = u.hits.iter().filter_map(|(r, h)| if let Hit::GitAction(a) = h { Some((*r, *a)) } else { None }).collect();
        assert_eq!(hits.iter().map(|h| h.1).collect::<Vec<_>>(), [3, 4, 5, 6, 7]);
        assert!(hits.windows(2).all(|w| w[0].0.x + w[0].0.w <= w[1].0.x));
        assert!(hits.iter().all(|(h, _)| h.y >= r.y + r.h - BAR_H * 2.0 && h.y + h.h <= r.y + r.h));
        // Narrow: the keycaps go first, then the buttons that do not fit
        // go behind "⋯", never silently.
        let mut u = ui(&mut m);
        let mut out = Vec::new();
        draw(&mut u, &mut out, Rect::new(0.0, 0.0, 600.0, b.height() * 2.0), &b, (Hit::None, false), None);
        let shown: Vec<u8> = u.hits.iter().filter_map(|(_, h)| if let Hit::GitAction(a) = h { Some(*a) } else { None }).collect();
        assert!(shown.len() < 5 && !shown.is_empty(), "{shown:?} in a narrow bar");
        assert_eq!(shown[0], 3, "the first action stays");
        assert!(u.hits.iter().any(|(_, h)| *h == Hit::GitMore), "the rest behind ⋯");
        let labels = |out: &[Prim]| out.iter().filter_map(|p| if let Prim::Label(t) = p { Some(t.text.clone()) } else { None }).collect::<Vec<_>>();
        assert!(!labels(&out).iter().any(|l| l == "r" || l == "↩"), "keycaps dropped first: {:?}", labels(&out));
        // Open: its popover lists the others, each hitting as its button.
        let mut u = ui(&mut m);
        let mut out = Vec::new();
        draw(&mut u, &mut out, Rect::new(0.0, 400.0, 600.0, b.height() * 2.0), &b, (Hit::None, true), None);
        let all: Vec<u8> = u.hits.iter().filter_map(|(_, h)| if let Hit::GitAction(a) = h { Some(*a) } else { None }).collect();
        assert_eq!(all.len(), 5, "every action reachable: {all:?}");
        assert!(u.hits.iter().any(|(_, h)| *h == Hit::GitPopover));
        assert!(labels(&u.over).iter().any(|l| l == "Delete"), "{:?}", labels(&u.over));
        // Wide enough without keycaps: no ⋯.
        let mut u = ui(&mut m);
        let mut out = Vec::new();
        draw(&mut u, &mut out, Rect::new(0.0, 0.0, 900.0, b.height() * 2.0), &b, (Hit::None, false), None);
        if !u.hits.iter().any(|(_, h)| *h == Hit::GitMore) {
            assert_eq!(u.hits.iter().filter(|(_, h)| matches!(h, Hit::GitAction(_))).count(), 5);
        }
    }

    /// The Branches legend in the narrow panel (520 pt), measured with the
    /// app's fonts: no entry is cut ("n…"); one that does not fit is left
    /// out whole, the last (least telling) first.
    #[test]
    fn a_legend_leaves_out_entries_whole() {
        let mut m = crate::render::RealMeasure::new();
        let legend = crate::gitpanel::branches::legend(Some("main"));
        let words: Vec<String> = legend.iter().filter_map(|i| if let LineItem::Text(sp) = i { Some(sp.text.clone()) } else { None }).collect();
        for panel in [crate::gitpanel::NARROW_WIDTH, crate::gitpanel::WIDTH] {
            let w = panel - crate::gitpanel::RAIL_W - 2.0 * crate::gitpanel::PAD;
            let mut u = Ui { s: 2.0, hair: 2.0, hover: Hit::None, m: &mut m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
            let mut out = Vec::new();
            line(&mut u, &mut out, Rect::new(0.0, 0.0, w * 2.0, LINE_H * 2.0), &legend);
            let shown: Vec<String> = out.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l.text.clone()) } else { None }).collect();
            assert!(shown.iter().all(|t| !t.ends_with('…')), "{panel}: {shown:?}");
            let said: Vec<&String> = words.iter().filter(|t| shown.contains(t)).collect();
            assert!(!said.is_empty() && said.iter().zip(&words).all(|(a, b)| *a == b), "{panel}: the first entries, in order: {shown:?}");
        }
    }

    /// A field gives the input method its caret, and a click on it is the
    /// screen's.
    #[test]
    fn the_field_bar() {
        let input = InputView { text: "feat/x".into(), caret: 6, focused: true, ..InputView::default() };
        let b = BarView { line: Vec::new(), kind: BarKind::Field { icon: Icon::Branch, input, action: 8, buttons: vec![button("Create", "↩", 9, false)] } };
        assert_eq!(b.height(), GAP + BAR_H);
        let mut m = Fake;
        let mut u = ui(&mut m);
        let mut out = Vec::new();
        draw(&mut u, &mut out, Rect::new(0.0, 0.0, 1112.0, b.height() * 2.0), &b, (Hit::None, false), None);
        assert!(u.caret.is_some());
        assert!(u.hits.iter().any(|(_, h)| *h == Hit::GitAction(8)) && u.hits.iter().any(|(_, h)| *h == Hit::GitAction(9)));
    }

    #[test]
    fn tools_leave_the_filter_room() {
        let mut m = Fake;
        let mut u = ui(&mut m);
        let mut out = Vec::new();
        let r = Rect::new(0.0, 0.0, 1112.0, 60.0);
        let start = tools(&mut u, &mut out, r, &[button("Fetch", "f", 1, false), button("New branch", "n", 2, false)], Hit::None);
        assert!(start > 280.0 && start < 1112.0);
        assert_eq!(u.hits.len(), 2);
        let mut u = ui(&mut m);
        let start = tools(&mut u, &mut out, Rect::new(0.0, 0.0, 300.0, 60.0), &[button("Fetch", "f", 1, false)], Hit::None);
        assert_eq!((start, u.hits.len()), (300.0, 0), "no room: the filter keeps it");
    }
}
