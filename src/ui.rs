//! Window chrome: title bar with tabs, status bar, pane dividers, command
//! palette and glass popover. Pure layout: no GPU, no window, no terminal
//! state. The public items below are the contract `main.rs` relies on; keep
//! their signatures.

use crate::scene::{Font, Label, Measure, Prim, Quad, Rect, Rgba, rgb};

pub struct TabInfo {
    pub title: String,
    pub active: bool,
}

#[derive(Default)]
pub struct StatusInfo {
    /// Git branch of the focused pane's directory, if it is in a repository.
    pub branch: Option<String>,
    /// Number of changed files in that repository.
    pub changed: usize,
    /// Foreground job of the focused pane, when it is not the shell itself.
    pub process: Option<String>,
    /// How the last command ended (label, failed), from OSC 133.
    pub command: Option<(String, bool)>,
    /// Segments set by programs in the focused pane, in key order.
    pub segments: Vec<String>,
    pub cols: usize,
    pub lines: usize,
    pub pane_count: usize,
    /// Glass fill (0.0..=1.0) and blur radius, shown only shortly after
    /// they changed.
    pub glass: Option<(f32, f32)>,
    /// Cmd+Q was pressed while shells are open: ask for it once more.
    pub quit: bool,
    pub frame_ms: f32,
}

pub struct PaletteItem {
    /// Two-letter category badge, e.g. "GL", "TH", "PN".
    pub badge: &'static str,
    pub title: String,
    pub subtitle: String,
    /// Shortcut hint, e.g. "⌘D"; empty for none.
    pub shortcut: &'static str,
}

pub struct PaletteView {
    pub query: String,
    /// Already filtered; at most `PALETTE_ROWS` are shown starting at `scroll`.
    pub items: Vec<PaletteItem>,
    pub selected: usize,
    pub scroll: usize,
}

/// The search field of a pane (⌘F).
pub struct FindView {
    /// Area of the pane searched; the field sits at its top right.
    pub pane: Rect,
    /// The query, with any IME composition after it.
    pub query: String,
    /// "3/12", "No matches", or empty while nothing is searched for.
    pub count: String,
}

pub struct GlassView {
    pub fill: f32,
    pub blur: f32,
}

pub struct PaneChrome {
    pub rect: Rect,
    pub focused: bool,
}

pub struct UiState<'a> {
    /// Surface size in physical pixels.
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub window_focused: bool,
    pub tabs: &'a [TabInfo],
    pub status: &'a StatusInfo,
    /// Pane areas inside `content_rect`, as computed by `main.rs`.
    pub panes: &'a [PaneChrome],
    pub palette: Option<&'a PaletteView>,
    pub glass: Option<&'a GlassView>,
    pub find: Option<&'a FindView>,
    /// Element under the mouse, for hover highlights.
    pub hover: Hit,
    /// First tab shown when there are more tabs than fit.
    pub tab_scroll: usize,
    /// Scroll the tab strip so the active tab is in view.
    pub reveal_active: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Hit {
    #[default]
    None,
    /// Empty title bar area: dragging it moves the window.
    TitleBar,
    Tab(usize),
    TabClose(usize),
    /// Arrows at the ends of a tab strip that does not fit.
    TabsLeft,
    TabsRight,
    NewTab,
    PaletteButton,
    SplitButton,
    GlassButton,
    PaletteItem(usize),
    /// Anywhere on the palette that is not an item (swallows the click).
    Palette,
    FillSlider,
    BlurSlider,
    /// Anywhere on the glass popover that is not a slider.
    Glass,
    /// The search field (swallows the click).
    Find,
}

pub struct Layout {
    /// Drawn below terminal text: bars, tabs, dividers, inactive-pane dimming.
    pub under: Vec<Prim>,
    /// Drawn above everything: palette and glass popover.
    pub over: Vec<Prim>,
    /// Hit regions, later entries on top.
    pub hits: Vec<(Rect, Hit)>,
    /// Slider tracks, for converting a mouse x to a value while dragging.
    pub fill_track: Rect,
    pub blur_track: Rect,
    /// First tab shown; differs from `UiState::tab_scroll` after revealing
    /// the active tab or when fewer tabs need scrolling.
    pub tab_scroll: usize,
}

impl Layout {
    pub fn hit(&self, x: f32, y: f32) -> Hit {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map_or(Hit::None, |(_, hit)| *hit)
    }
}

/// Most rows shown in the palette list; short windows show fewer, see
/// `palette_rows`.
pub const PALETTE_ROWS: usize = 6;

// Design sizes below are CSS px; they are multiplied by the scale at use.
const TITLE_H: f32 = 46.0;
const STATUS_H: f32 = 34.0;
/// Left of the tabs stays free for the native traffic lights
/// (14 padding + three 12px lights + two 8px gaps + 14 gap).
const TABS_X: f32 = 80.0;
const ROW_H: f32 = 52.0;
const PALETTE_W: f32 = 660.0;
const GLASS_W: f32 = 330.0;
const GLASS_H: f32 = 196.0;
const FIND_W: f32 = 320.0;
const FIND_H: f32 = 38.0;
const FILL_MIN: f32 = 0.2;
const BLUR_MAX: f32 = 60.0;
/// Narrowest a program's status segment is cut to; past that it is dropped.
const MIN_SEGMENT: f32 = 72.0;
const QUIT_HINT: &str = "Press ⌘Q again to quit all windows";
/// Padding inside a status chip, and the step from one chip's text to the
/// next: twice the padding plus the gap between chips.
const CHIP_PAD: f32 = 9.0;
const STATUS_GAP: f32 = 2.0 * CHIP_PAD + 6.0;

const BRIGHT: Rgba = rgb(0xECEFF8, 1.0);
const TEXT: Rgba = rgb(0xDDE3F0, 1.0);
const LABEL: Rgba = rgb(0xC6CDDD, 1.0);
const ROW_TITLE: Rgba = rgb(0xCBD2E2, 1.0);
const CHIP: Rgba = rgb(0xB6BECF, 1.0);
const ICON: Rgba = rgb(0xAEB6C8, 1.0);
const STATUS: Rgba = rgb(0xA6AEC2, 1.0);
const DIM: Rgba = rgb(0x9AA3B8, 1.0);
const MUTED: Rgba = rgb(0x8A93AB, 1.0);
const MINT: Rgba = rgb(0x6FE3B6, 1.0);
const RED: Rgba = rgb(0xFF7A85, 1.0);
const AMBER: Rgba = rgb(0xF2C36B, 1.0);
const BLUE: Rgba = rgb(0x7FB2FF, 1.0);
const VIOLET: Rgba = rgb(0xB79CFF, 1.0);
const NONE: Rgba = [0.0; 4];

const fn white(a: f32) -> Rgba {
    [1.0, 1.0, 1.0, a]
}

const fn mint(a: f32) -> Rgba {
    rgb(0x6FE3B6, a)
}

/// Area left for terminal panes between the title bar and the status bar.
pub fn content_rect(width: f32, height: f32, scale: f32) -> Rect {
    let top = TITLE_H * scale;
    Rect::new(0.0, top, width.max(0.0), (height - top - STATUS_H * scale).max(0.0))
}

/// Palette search row, list padding, footer and borders.
fn palette_chrome(s: f32, hair: f32) -> f32 {
    4.0 * hair + (58.0 + 16.0 + 34.0) * s
}

/// Rows the palette list can show in a window of this height (physical
/// pixels), at least one.
pub fn palette_rows(height: f32, scale: f32) -> usize {
    let s = scale.max(0.1);
    let c = content_rect(0.0, height, s);
    let fit = (c.h - 72.0 * s - palette_chrome(s, s.round().max(1.0))) / (ROW_H * s);
    (fit.floor().max(1.0) as usize).min(PALETTE_ROWS)
}

/// Height of one palette row in physical pixels.
pub fn palette_row_height(scale: f32) -> f32 {
    ROW_H * scale.max(0.1)
}

pub fn build(state: &UiState, measure: &mut dyn Measure) -> Layout {
    let s = state.scale.max(0.1);
    let mut ui = Ui {
        s,
        hair: s.round().max(1.0),
        hover: state.hover,
        m: measure,
        under: Vec::with_capacity(48 + 4 * state.tabs.len() + 3 * state.panes.len()),
        over: Vec::new(),
        hits: Vec::with_capacity(8 + 2 * state.tabs.len()),
    };
    let tab_scroll = title_bar(&mut ui, state);
    status_bar(&mut ui, state);
    pane_chrome(&mut ui, state);
    if let Some(f) = state.find {
        find_field(&mut ui, f);
    }
    if let Some(p) = state.palette {
        palette(&mut ui, state, p);
    }
    let (fill_track, blur_track) = match state.glass {
        Some(g) => glass(&mut ui, state, g),
        None => (Rect::default(), Rect::default()),
    };
    Layout { under: ui.under, over: ui.over, hits: ui.hits, fill_track, blur_track, tab_scroll }
}

struct Ui<'a> {
    s: f32,
    /// One CSS pixel, rounded to whole physical pixels.
    hair: f32,
    hover: Hit,
    m: &'a mut dyn Measure,
    under: Vec<Prim>,
    over: Vec<Prim>,
    hits: Vec<(Rect, Hit)>,
}

impl Ui<'_> {
    fn width(&mut self, text: &str, font: Font, size: f32) -> f32 {
        self.m.text_width(text, font, size)
    }
}

type Style = (Font, f32, Rgba);

fn quad(out: &mut Vec<Prim>, rect: Rect, radius: f32, fill: Rgba) {
    out.push(Prim::Quad(Quad::fill(rect, radius, fill)));
}

fn framed(out: &mut Vec<Prim>, rect: Rect, radius: f32, fill: Rgba, border: Rgba, width: f32) {
    out.push(Prim::Quad(Quad { rect, radius, fill, border, border_width: width }));
}

fn label(
    out: &mut Vec<Prim>,
    x: f32,
    y: f32,
    text: impl Into<String>,
    style: Style,
    max: Option<f32>,
) {
    let (font, size, color) = style;
    let max_width = max.map(|m| m.max(0.0));
    out.push(Prim::Label(Label { x, y, text: text.into(), font, size, color, max_width }));
}

/// Draws the title bar; returns the first tab shown.
fn title_bar(ui: &mut Ui, st: &UiState) -> usize {
    let s = ui.s;
    let bar = Rect::new(0.0, 0.0, st.width, TITLE_H * s);
    quad(&mut ui.under, bar, 0.0, white(0.045));
    quad(&mut ui.under, Rect::new(0.0, bar.h - ui.hair, st.width, ui.hair), 0.0, white(0.08));
    ui.hits.push((bar, Hit::TitleBar));
    let cy = bar.h / 2.0;

    // Right cluster from the right edge: glass, split, then the ⌘K chip.
    let glass = Rect::new(st.width - 44.0 * s, cy - 15.0 * s, 30.0 * s, 30.0 * s);
    let split = Rect { x: glass.x - 36.0 * s, ..glass };
    let open = st.palette.is_some();
    let text = if open { "⌘K open" } else { "⌘K" };
    let size = 11.5 * s;
    let tw = ui.width(text, Font::UiMedium, size);
    let chip = Rect::new(split.x - 6.0 * s - tw - 20.0 * s, cy - 13.0 * s, tw + 20.0 * s, 26.0 * s);
    let (fill, color) = match (open, ui.hover == Hit::PaletteButton) {
        (true, hov) => (mint(if hov { 0.22 } else { 0.16 }), MINT),
        (false, true) => (white(0.12), BRIGHT),
        (false, false) => (white(0.08), CHIP),
    };
    quad(&mut ui.under, chip, 8.0 * s, fill);
    label(&mut ui.under, chip.x + 10.0 * s, cy, text, (Font::UiMedium, size, color), None);
    ui.hits.push((chip, Hit::PaletteButton));

    let c = icon_button(ui, split, Hit::SplitButton, false);
    split_icon(&mut ui.under, split, s, c);
    let c = icon_button(ui, glass, Hit::GlassButton, st.glass.is_some());
    glass_icon(&mut ui.under, glass, s, c);

    tabs(ui, st, cy, chip.x - 14.0 * s)
}

fn icon_button(ui: &mut Ui, r: Rect, hit: Hit, active: bool) -> Rgba {
    ui.hits.push((r, hit));
    let hov = ui.hover == hit;
    if !active && !hov {
        return ICON;
    }
    quad(&mut ui.under, r, 8.0 * ui.s, white(if hov { 0.12 } else { 0.08 }));
    BRIGHT
}

/// The design's 16px "split right" icon: rounded frame with a vertical bar.
fn split_icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba) {
    let (x, y) = (r.x + 7.0 * s, r.y + 7.0 * s);
    framed(out, Rect::new(x + 1.3 * s, y + 1.8 * s, 13.4 * s, 12.4 * s), 2.7 * s, NONE, c, 1.4 * s);
    quad(out, Rect::new(x + 7.8 * s, y + 2.5 * s, 1.4 * s, 11.0 * s), 0.0, c);
}

/// The design's 16px glass icon: a ring with its right half filled.
fn glass_icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let outer = 6.3 * s;
    framed(
        out,
        Rect::new(cx - outer, cy - outer, 2.0 * outer, 2.0 * outer),
        outer,
        NONE,
        c,
        1.4 * s,
    );
    // Quads cannot draw a half disc, so stack horizontal strips.
    const STRIPS: usize = 8;
    let rad = 5.6 * s;
    let step = 2.0 * rad / STRIPS as f32;
    for k in 0..STRIPS {
        let y0 = -rad + k as f32 * step;
        let mid = y0 + step / 2.0;
        let w = (rad * rad - mid * mid).max(0.0).sqrt();
        quad(out, Rect::new(cx, cy + y0, w, step), 0.0, c);
    }
}

/// Tab pills, then the new-tab button, between `TABS_X` and `limit`.
/// Returns the first tab shown.
///
/// A pill is the design's: 13px padding, the status dot on the active tab
/// only, the title. Every pill also keeps room at its right end for the
/// close button, so showing it on hover moves nothing. Titles shrink (with
/// an ellipsis) until each is `MIN_TITLE` wide; past that the strip scrolls
/// between two arrows.
fn tabs(ui: &mut Ui, st: &UiState, cy: f32, limit: f32) -> usize {
    const MIN_TITLE: f32 = 44.0;
    let s = ui.s;
    let (pad, gap, size, plus) = (13.0 * s, 6.0 * s, 12.0 * s, 28.0 * s);
    let dot = 14.0 * s;
    let (close, close_gap, close_pad) = (16.0 * s, 6.0 * s, 7.0 * s);
    let arrow = 22.0 * s;
    let start = TABS_X * s;
    let n = st.tabs.len();

    let natural: Vec<f32> =
        st.tabs.iter().map(|t| ui.m.text_width(&t.title, Font::UiMedium, size)).collect();
    let chrome = |i: usize| {
        let dot = if st.tabs[i].active { dot } else { 0.0 };
        pad + dot + close_gap + close + close_pad
    };
    let fixed: f32 = (0..n).map(|i| chrome(i) + gap).sum();
    let room = limit - start - plus;
    let mut cap = shrink_cap(&natural, room - fixed);
    let overflow = n > 1 && cap < MIN_TITLE * s;
    let (first, end, strip) = if overflow {
        cap = MIN_TITLE * s;
        let outer = |i: usize| chrome(i) + natural[i].min(cap) + gap;
        let room = room - 2.0 * (arrow + gap);
        let fits = |a: usize, b: usize| (a..b).map(outer).sum::<f32>() <= room;
        let mut first = st.tab_scroll.min(n - 1);
        if let Some(active) = st.tabs.iter().position(|t| t.active).filter(|_| st.reveal_active) {
            if active < first {
                first = active;
            }
            while first < active && !fits(first, active + 1) {
                first += 1;
            }
        }
        // No empty room after the last tab while some are scrolled away.
        while first > 0 && fits(first - 1, n) {
            first -= 1;
        }
        let mut end = first + 1;
        while end < n && fits(first, end + 1) {
            end += 1;
        }
        (first, end, start + arrow + gap)
    } else {
        (0, n, start)
    };
    let active = st.tabs.iter().position(|t| t.active);
    // A pill is worth more than the arrows: when not even the first pill's
    // chrome fits between them, the active tab is shown alone, without
    // arrows, its title as narrow as it has to be.
    let arrows = overflow && strip + chrome(first) <= limit - (arrow + gap);
    let (first, end, strip) = if overflow && !arrows {
        let a = active.unwrap_or(0);
        (a, a + 1, start)
    } else {
        (first, end, strip)
    };

    // An arrow turns mint when the active tab is scrolled away on its side.
    if arrows && start + arrow <= limit {
        let left = Rect::new(start, cy - arrow / 2.0, arrow, arrow);
        let marked = active.is_some_and(|a| a < first);
        tab_arrow(ui, left, "‹", Hit::TabsLeft, first > 0, marked);
    }
    // Nothing crosses `limit`, also in a window too narrow for one pill at
    // its smallest: a pill's title shrinks to what is left before it (and
    // the right arrow), and a pill whose chrome alone does not fit is left
    // out with the ones after it.
    let right_arrow = if arrows { arrow + gap } else { 0.0 };
    let mut x = strip;
    let mut end_shown = first;
    for (i, (tab, &natural)) in st.tabs.iter().zip(&natural).enumerate().take(end).skip(first) {
        let text_w = natural.min(cap).min(limit - right_arrow - x - chrome(i));
        if text_w < 0.0 {
            break;
        }
        end_shown = i + 1;
        let w = chrome(i) + text_w;
        let pill = Rect::new(x, cy - 15.0 * s, w, 30.0 * s);
        let hovered = matches!(ui.hover, Hit::Tab(j) | Hit::TabClose(j) if j == i);
        let mut tx = pill.x + pad;
        if tab.active {
            let fill = white(if hovered { 0.13 } else { 0.10 });
            framed(&mut ui.under, pill, 9.0 * s, fill, white(0.12), ui.hair);
            let a = if st.window_focused { 1.0 } else { 0.45 };
            quad(&mut ui.under, Rect::new(tx, cy - 3.0 * s, 6.0 * s, 6.0 * s), 3.0 * s, mint(a));
            tx += dot;
        } else if hovered {
            quad(&mut ui.under, pill, 9.0 * s, white(0.05));
        }
        let color = match (tab.active, st.window_focused, hovered) {
            (true, true, _) => BRIGHT,
            (true, false, _) => DIM,
            (false, _, true) => TEXT,
            (false, _, false) => DIM,
        };
        let title = ellipsize(ui, &tab.title, Font::UiMedium, size, text_w);
        label(&mut ui.under, tx, cy, title, (Font::UiMedium, size, color), Some(text_w));
        ui.hits.push((pill, Hit::Tab(i)));

        let r = Rect::new(pill.x + pill.w - close_pad - close, cy - close / 2.0, close, close);
        if hovered {
            let on = ui.hover == Hit::TabClose(i);
            if on {
                quad(&mut ui.under, r, 5.0 * s, white(0.12));
            }
            close_icon(&mut ui.under, r, s, if on { BRIGHT } else { MUTED });
        }
        ui.hits.push((r, Hit::TabClose(i)));
        x += w + gap;
    }
    let end = end_shown;
    if arrows && x + arrow <= limit {
        let right = Rect::new(x, cy - arrow / 2.0, arrow, arrow);
        let marked = active.is_some_and(|a| a >= end);
        tab_arrow(ui, right, "›", Hit::TabsRight, end < n, marked);
        x += arrow + gap;
    }

    if x + plus <= limit {
        let r = Rect::new(x, cy - plus / 2.0, plus, plus);
        let hov = ui.hover == Hit::NewTab;
        if hov {
            quad(&mut ui.under, r, 8.0 * s, white(0.08));
        }
        let c = if hov { BRIGHT } else { DIM };
        let (mx, arm) = (r.x + plus / 2.0, 4.5 * s);
        quad(&mut ui.under, Rect::new(mx - arm, cy - 0.75 * s, 2.0 * arm, 1.5 * s), 0.75 * s, c);
        quad(&mut ui.under, Rect::new(mx - 0.75 * s, cy - arm, 1.5 * s, 2.0 * arm), 0.75 * s, c);
        ui.hits.push((r, Hit::NewTab));
    }
    first
}

/// Scroll arrow of an overflowing tab strip; inert at the end it points to.
fn tab_arrow(ui: &mut Ui, r: Rect, glyph: &str, hit: Hit, enabled: bool, marked: bool) {
    let s = ui.s;
    let hov = enabled && ui.hover == hit;
    if hov {
        quad(&mut ui.under, r, 7.0 * s, white(0.08));
    }
    let color = match (enabled, marked, hov) {
        (false, _, _) => rgb(0x8A93AB, 0.35),
        (true, true, _) => MINT,
        (true, false, true) => BRIGHT,
        (true, false, false) => DIM,
    };
    let size = 16.0 * s;
    let w = ui.width(glyph, Font::UiMedium, size);
    label(&mut ui.under, r.x + (r.w - w) / 2.0, r.y + r.h / 2.0 - 1.0 * s, glyph, (Font::UiMedium, size, color), None);
    if enabled {
        ui.hits.push((r, hit));
    }
}

/// An 8px "×" made of two diagonal strokes, centred in `r`.
fn close_icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba) {
    // Quads are axis-aligned, so step small squares along both diagonals.
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (half, dot) = (3.5 * s, 1.4 * s);
    const STEPS: usize = 9;
    for k in 0..STEPS {
        let t = -half + 2.0 * half * k as f32 / (STEPS - 1) as f32;
        for (x, y) in [(cx + t, cy + t), (cx + t, cy - t)] {
            let d = Rect::new(x - dot / 2.0, y - dot / 2.0, dot, dot);
            quad(out, d, dot / 2.0, c);
        }
    }
}

/// `text`, cut and ended with "…" if it is wider than `max`.
fn ellipsize(ui: &mut Ui, text: &str, font: Font, size: f32, max: f32) -> String {
    if ui.width(text, font, size) <= max + 0.5 {
        return text.to_string();
    }
    // Cut points: char boundaries not followed by a combining mark or joiner,
    // so accents stay on their letters.
    let joins = |c: char| {
        matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x200D | 0xE0020..=0xE007F | 0x1F3FB..=0x1F3FF)
    };
    let cuts: Vec<usize> = text
        .char_indices()
        .filter(|&(i, c)| i > 0 && !joins(c))
        .map(|(i, _)| i)
        .collect();
    let candidate = |k: usize| format!("{}…", text[..cuts[k]].trim_end());
    // Largest prefix that fits, by bisection over the cut points.
    let (mut lo, mut hi) = (0, cuts.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if ui.width(&candidate(mid), font, size) <= max + 0.5 {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo == 0 { "…".to_string() } else { candidate(lo - 1) }
}

/// Largest width cap such that the capped widths sum to at most `budget`.
fn shrink_cap(widths: &[f32], budget: f32) -> f32 {
    if widths.iter().sum::<f32>() <= budget {
        return f32::INFINITY;
    }
    let mut sorted = widths.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = budget.max(0.0);
    for (k, &w) in sorted.iter().enumerate() {
        let share = left / (sorted.len() - k) as f32;
        if w > share {
            return share;
        }
        left -= w;
    }
    f32::INFINITY
}

/// Status bar: facts about the focused pane on the left, then segments set
/// by programs; readouts on the right. The left items share what room the
/// right leaves, the longest cut first, so nothing overlaps.
fn status_bar(ui: &mut Ui, st: &UiState) {
    let s = ui.s;
    let bar = Rect::new(0.0, st.height - STATUS_H * s, st.width, STATUS_H * s);
    quad(&mut ui.under, bar, 0.0, rgb(0x060912, 0.42));
    quad(&mut ui.under, Rect::new(0.0, bar.y, st.width, ui.hair), 0.0, white(0.08));
    let (cy, size, gap, edge) = (bar.y + bar.h / 2.0, 11.5 * s, 18.0 * s, 18.0 * s);
    let font = Font::UiMedium;
    let info = st.status;

    let mut right = Vec::new();
    if let Some((fill, blur)) = info.glass {
        right.push((format!("fill {:.0}%", fill * 100.0), STATUS));
        right.push((format!("blur {blur:.0}px"), STATUS));
    }
    if info.cols > 0 && info.lines > 0 {
        right.push((format!("{}×{}", info.cols, info.lines), STATUS));
    }
    right.push((format!("{:.2} ms", info.frame_ms), MINT));
    // The quit hint answers the first ⌘Q, so it goes left of the readouts
    // but before them in line for room: they make way for it (and the left
    // items for both), and in the narrowest bar it is cut, never dropped.
    let room = (st.width - 2.0 * edge).max(0.0);
    let quit = info.quit.then(|| ellipsize(ui, QUIT_HINT, font, size, room));
    let reserve = quit.as_ref().map_or(0.0, |q| ui.width(q, font, size) + gap);
    let mut rx = st.width - edge + gap;
    for (text, color) in right.into_iter().rev() {
        let w = ui.width(&text, font, size);
        if rx - gap - w - reserve < edge {
            break;
        }
        rx -= gap + w;
        label(&mut ui.under, rx, cy, text, (font, size, color), None);
    }
    if let Some(text) = quit {
        rx -= reserve;
        label(&mut ui.under, rx, cy, text, (font, size, AMBER), None);
    }

    let mut left: Vec<(String, Rgba)> = Vec::new();
    if let Some(b) = &info.branch {
        let text = if info.changed > 0 { format!("{b}  ±{}", info.changed) } else { b.clone() };
        left.push((text, MINT));
    }
    if let Some(p) = &info.process {
        left.push((p.clone(), BLUE));
    }
    if let Some((text, failed)) = &info.command {
        left.push((text.clone(), if *failed { RED } else { MINT }));
    }
    if info.pane_count > 1 {
        left.push((format!("{} panes", info.pane_count), VIOLET));
    }
    // Each item sits in its own chip: text plus padding, a small gap between.
    let (pad, chip_h) = (CHIP_PAD * s, 22.0 * s);
    let step = STATUS_GAP * s;
    let limit = rx - gap;
    let mut x = 12.0 * s;
    for (text, color, w) in fit(ui, left, limit - x - 2.0 * pad, 0.0) {
        let chip = Rect::new(x, cy - chip_h / 2.0, w + 2.0 * pad, chip_h);
        quad(&mut ui.under, chip, 7.0 * s, tint(color, 0.14));
        label(&mut ui.under, x + pad, cy, text, (font, size, color), Some(limit - x - pad));
        x += w + step;
    }
    let segments = info.segments.iter().map(|t| (t.clone(), LABEL)).collect();
    let fitted = fit(ui, segments, limit - x - 2.0 * pad, MIN_SEGMENT * s);
    for (i, (text, _, w)) in fitted.into_iter().enumerate() {
        let accent = SEGMENT_ACCENTS[i % SEGMENT_ACCENTS.len()];
        let chip = Rect::new(x, cy - chip_h / 2.0, w + 2.0 * pad, chip_h);
        quad(&mut ui.under, chip, 7.0 * s, tint(accent, 0.11));
        // Right-to-left text is reordered when it is shaped, so parts placed
        // by the width of the logical text before them would land in the
        // wrong place: draw it whole, in one colour.
        if has_rtl(&text) {
            label(&mut ui.under, x + pad, cy, text, (font, size, LABEL), Some(limit - x - pad));
            x += w + step;
            continue;
        }
        // Parts between " · " get their own colour; each starts where the
        // text before it ends, so the chip is as wide as the whole text.
        let mut at = 0;
        for (n, part) in text.split(SEGMENT_SEP).enumerate() {
            let px = x + pad + ui.width(&text[..at], font, size);
            let color = part_color(n, part, accent);
            label(&mut ui.under, px, cy, part, (font, size, color), Some(limit - px));
            at += part.len();
            if at < text.len() {
                let dx = x + pad + ui.width(&text[..at], font, size);
                label(&mut ui.under, dx, cy, SEGMENT_SEP, (font, size, MUTED), Some(limit - dx));
                at += SEGMENT_SEP.len();
            }
        }
        x += w + step;
    }
}

/// Whether `text` has right-to-left letters (Hebrew, Arabic, Syriac, Thaana,
/// N'Ko and the like) or explicit right-to-left marks.
fn has_rtl(text: &str) -> bool {
    !text.is_ascii()
        && text.chars().any(|c| {
            matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF
                | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF | 0x200F | 0x202B | 0x202E | 0x2067)
        })
}

/// Separator between the parts of a program's status segment.
const SEGMENT_SEP: &str = " · ";
/// Accent of the first, second, ... program segment.
const SEGMENT_ACCENTS: [Rgba; 4] = [AMBER, BLUE, VIOLET, MINT];

/// The colour as a faint chip background.
fn tint(color: Rgba, alpha: f32) -> Rgba {
    [color[0], color[1], color[2], alpha]
}

/// Colour of part `n` of a segment: the first part (its name) takes the
/// accent, a percentage goes from green to red as it fills up, money is
/// amber, the rest is plain.
fn part_color(n: usize, part: &str, accent: Rgba) -> Rgba {
    if let Some(pct) = percent(part) {
        return match pct {
            p if p >= 80.0 => RED,
            p if p >= 50.0 => AMBER,
            _ => MINT,
        };
    }
    if n == 0 {
        accent
    } else if part.contains('$') {
        AMBER
    } else {
        LABEL
    }
}

/// The number before a `%` in `part`, as in "ctx 51%" or "5h 6.5%".
fn percent(part: &str) -> Option<f32> {
    let head = &part[..part.find('%')?];
    let start = head
        .rfind(|c: char| !c.is_ascii_digit() && c != '.')
        .map_or(0, |i| i + head[i..].chars().next().map_or(1, char::len_utf8));
    head[start..].parse().ok()
}

/// Status items laid out in `room`, with a gap after each but the last:
/// the widest are cut with an ellipsis until all fit. While that would make
/// any narrower than `min`, the last item is dropped instead. Returns the
/// items with their widths; those that still do not fit are left out.
fn fit(
    ui: &mut Ui,
    mut items: Vec<(String, Rgba)>,
    room: f32,
    min: f32,
) -> Vec<(String, Rgba, f32)> {
    let (font, size, gap) = (Font::UiMedium, 11.5 * ui.s, STATUS_GAP * ui.s);
    let mut widths: Vec<f32> = items.iter().map(|(t, _)| ui.width(t, font, size)).collect();
    let cap = loop {
        if items.is_empty() {
            return Vec::new();
        }
        let budget = room - gap * (items.len() - 1) as f32;
        let cap = shrink_cap(&widths, budget);
        if cap >= min {
            break cap;
        }
        items.pop();
        widths.pop();
    };
    let mut out = Vec::with_capacity(items.len());
    let mut used = 0.0;
    for ((text, color), w) in items.into_iter().zip(widths) {
        let (text, w) = if w > cap {
            let cut = ellipsize(ui, &text, font, size, cap);
            let w = ui.width(&cut, font, size);
            (cut, w)
        } else {
            (text, w)
        };
        if used + w > room + 0.5 {
            break;
        }
        used += w + gap;
        out.push((text, color, w));
    }
    out
}

fn pane_chrome(ui: &mut Ui, st: &UiState) {
    if st.panes.len() < 2 {
        return;
    }
    let c = content_rect(st.width, st.height, ui.s);
    let (right, bottom, line) = (c.x + c.w - 0.5, c.y + c.h - 0.5, white(0.10));
    for p in st.panes {
        let r = p.rect;
        if !p.focused {
            // "Dim inactive panes": 8% darker fill under the text.
            quad(&mut ui.under, r, 0.0, rgb(0x04060C, 0.08));
        }
        if r.x + r.w < right {
            quad(&mut ui.under, Rect::new(r.x + r.w - ui.hair, r.y, ui.hair, r.h), 0.0, line);
        }
        if r.y + r.h < bottom {
            quad(&mut ui.under, Rect::new(r.x, r.y + r.h - ui.hair, r.w, ui.hair), 0.0, line);
        }
    }
}

fn palette(ui: &mut Ui, st: &UiState, p: &PaletteView) {
    let (s, hair) = (ui.s, ui.hair);
    let c = content_rect(st.width, st.height, s);
    quad(&mut ui.over, c, 0.0, rgb(0x04060C, 0.46));

    let scroll = p.scroll.min(p.items.len());
    // Rows shrink to fit short windows.
    let shown = (p.items.len() - scroll).min(palette_rows(st.height, s));
    let fixed = palette_chrome(s, hair);
    let rows = shown.max(1);
    let w = (PALETTE_W * s).min(st.width - 32.0 * s).max(0.0);
    let panel = Rect::new((st.width - w) / 2.0, c.y + 56.0 * s, w, fixed + rows as f32 * ROW_H * s);
    framed(&mut ui.over, panel, 14.0 * s, rgb(0x121726, 0.86), white(0.16), hair);
    ui.hits.push((panel, Hit::Palette));
    let right = panel.x + panel.w - 18.0 * s;

    // Search row: magnifier, query with caret, esc chip.
    let cy = panel.y + hair + 29.0 * s;
    let (mx, my) = (panel.x + 18.0 * s, cy - 8.5 * s);
    magnifier(&mut ui.over, mx, my, s);
    let esc_size = 11.0 * s;
    let esc_w = ui.width("esc", Font::UiMedium, esc_size) + 16.0 * s;
    let esc = Rect::new(right - esc_w, cy - 10.5 * s, esc_w, 21.0 * s);
    quad(&mut ui.over, esc, 6.0 * s, white(0.08));
    label(&mut ui.over, esc.x + 8.0 * s, cy, "esc", (Font::UiMedium, esc_size, MUTED), None);
    let qx = mx + 29.0 * s;
    let qmax = (esc.x - 12.0 * s - qx).max(0.0);
    let qsize = 15.0 * s;
    let mut caret = qx;
    if p.query.is_empty() {
        let hint = "Run a command…";
        label(&mut ui.over, qx, cy, hint, (Font::Ui, qsize, MUTED), Some(qmax));
    } else {
        caret += ui.width(&p.query, Font::Ui, qsize).min(qmax) + 1.0 * s;
        label(&mut ui.over, qx, cy, p.query.as_str(), (Font::Ui, qsize, BRIGHT), Some(qmax));
    }
    quad(&mut ui.over, Rect::new(caret, cy - 9.0 * s, 1.5 * s, 18.0 * s), 0.0, MINT);
    let sep = panel.y + hair + 58.0 * s;
    quad(&mut ui.over, Rect::new(panel.x, sep, panel.w, hair), 0.0, white(0.09));

    // Rows.
    let mut y = sep + hair + 8.0 * s;
    let row_w = (panel.w - 16.0 * s).max(0.0);
    if shown == 0 {
        let style = (Font::Ui, 13.0 * s, MUTED);
        label(
            &mut ui.over,
            panel.x + 21.0 * s,
            y + ROW_H * s / 2.0,
            "No matching commands",
            style,
            None,
        );
    }
    for (i, item) in p.items.iter().enumerate().skip(scroll).take(rows) {
        let row = Rect::new(panel.x + 8.0 * s, y, row_w, ROW_H * s);
        y += ROW_H * s;
        let sel = i == p.selected;
        if sel {
            framed(&mut ui.over, row, 10.0 * s, mint(0.14), mint(0.34), hair);
        } else if ui.hover == Hit::PaletteItem(i) {
            quad(&mut ui.over, row, 10.0 * s, white(0.05));
        }
        ui.hits.push((row, Hit::PaletteItem(i)));
        let rcy = row.y + row.h / 2.0;
        let badge = Rect::new(row.x + 13.0 * s, rcy - 15.0 * s, 30.0 * s, 30.0 * s);
        let (bfill, bcolor) = if sel { (mint(0.22), MINT) } else { (white(0.08), STATUS) };
        quad(&mut ui.over, badge, 8.0 * s, bfill);
        let bsize = 10.5 * s;
        let bw = ui.width(item.badge, Font::MonoBold, bsize);
        let bx = badge.x + (badge.w - bw) / 2.0;
        label(&mut ui.over, bx, rcy, item.badge, (Font::MonoBold, bsize, bcolor), None);

        let tx = badge.x + badge.w + 13.0 * s;
        let mut text_end = row.x + row.w - 13.0 * s;
        if !item.shortcut.is_empty() {
            let ksize = 11.5 * s;
            let kw = ui.width(item.shortcut, Font::Mono, ksize);
            text_end -= kw;
            label(&mut ui.over, text_end, rcy, item.shortcut, (Font::Mono, ksize, STATUS), None);
            text_end -= 13.0 * s;
        }
        let max = Some(text_end - tx);
        let tcolor = if sel { BRIGHT } else { ROW_TITLE };
        label(
            &mut ui.over,
            tx,
            row.y + 18.0 * s,
            item.title.as_str(),
            (Font::UiMedium, 13.5 * s, tcolor),
            max,
        );
        let sub = (Font::Ui, 11.5 * s, MUTED);
        label(&mut ui.over, tx, row.y + 35.0 * s, item.subtitle.as_str(), sub, max);
    }

    // Footer: key hints on the left, match count on the right.
    let foot = sep + hair + (16.0 + rows as f32 * ROW_H) * s;
    quad(&mut ui.over, Rect::new(panel.x, foot, panel.w, hair), 0.0, white(0.09));
    let (fcy, fsize) = (foot + hair + 17.0 * s, 11.5 * s);
    let n = p.items.len();
    let count = if n == 1 { "1 match".to_string() } else { format!("{n} matches") };
    let cw = ui.width(&count, Font::Ui, fsize);
    let count_x = right - cw;
    label(&mut ui.over, count_x, fcy, count, (Font::Ui, fsize, MINT), None);
    let mut x = panel.x + 18.0 * s;
    for hint in ["↑↓ move", "↩ run"] {
        let room = count_x - 16.0 * s - x;
        if room <= 0.0 {
            break;
        }
        let w = ui.width(hint, Font::Ui, fsize);
        label(&mut ui.over, x, fcy, hint, (Font::Ui, fsize, MUTED), Some(room));
        x += w + 16.0 * s;
    }
}

/// The design's 17px magnifier, its top-left corner at (`x`, `y`).
fn magnifier(out: &mut Vec<Prim>, x: f32, y: f32, s: f32) {
    framed(out, Rect::new(x + 1.9 * s, y + 1.9 * s, 12.2 * s, 12.2 * s), 6.1 * s, NONE, MUTED, 1.5 * s);
    for t in [12.4, 13.5, 14.6, 15.4] {
        let d = Rect::new(x + (t - 0.8) * s, y + (t - 0.8) * s, 1.6 * s, 1.6 * s);
        quad(out, d, 0.8 * s, MUTED);
    }
}

/// Where the search field sits over a pane whose outer rect is `pane`, at
/// scale `s`.
pub fn find_field_rect(pane: Rect, s: f32) -> Rect {
    let w = (FIND_W * s).min(pane.w - 20.0 * s).max(0.0);
    Rect::new(pane.x + pane.w - 10.0 * s - w, pane.y + 10.0 * s, w, FIND_H * s)
}

/// The search field at the top right of the searched pane: magnifier, the
/// query with its caret, and the match count.
fn find_field(ui: &mut Ui, f: &FindView) {
    let (s, hair) = (ui.s, ui.hair);
    let panel = find_field_rect(f.pane, s);
    framed(&mut ui.over, panel, 10.0 * s, rgb(0x121726, 0.88), white(0.16), hair);
    ui.hits.push((panel, Hit::Find));
    let cy = panel.y + panel.h / 2.0;
    magnifier(&mut ui.over, panel.x + 12.0 * s, cy - 8.5 * s, s);
    let mut end = panel.x + panel.w - 12.0 * s;
    if !f.count.is_empty() {
        let size = 11.5 * s;
        let cw = ui.width(&f.count, Font::UiMedium, size);
        let found = f.count.starts_with(|c: char| c.is_ascii_digit());
        let x = (end - cw).max(panel.x + 38.0 * s);
        label(&mut ui.over, x, cy, f.count.as_str(), (Font::UiMedium, size, if found { MINT } else { RED }), Some(end - x));
        end = x - 10.0 * s;
    }
    let qx = panel.x + 38.0 * s;
    let qmax = (end - qx).max(0.0);
    let qsize = 13.5 * s;
    let mut caret = qx;
    if f.query.is_empty() {
        label(&mut ui.over, qx, cy, "Find in scrollback", (Font::Ui, qsize, MUTED), Some(qmax));
    } else {
        caret += ui.width(&f.query, Font::Ui, qsize).min(qmax) + 1.0 * s;
        label(&mut ui.over, qx, cy, f.query.as_str(), (Font::Ui, qsize, BRIGHT), Some(qmax));
    }
    quad(&mut ui.over, Rect::new(caret, cy - 8.0 * s, 1.5 * s, 16.0 * s), 0.0, MINT);
}

/// Glass popover under the glass button; returns the fill and blur tracks.
fn glass(ui: &mut Ui, st: &UiState, g: &GlassView) -> (Rect, Rect) {
    let s = ui.s;
    let w = (GLASS_W * s).min(st.width - 16.0 * s).max(0.0);
    let x = (st.width - 14.0 * s - w).max(0.0);
    let panel = Rect::new(x, TITLE_H * s + 6.0 * s, w, GLASS_H * s);
    framed(&mut ui.over, panel, 14.0 * s, rgb(0x121726, 0.88), white(0.16), ui.hair);
    ui.hits.push((panel, Hit::Glass));

    let (ix, iw) = (x + 18.0 * s, (w - 36.0 * s).max(0.0));
    let mut y = panel.y + ui.hair + 16.0 * s;
    let hsize = 12.0 * s;
    let hw = ui.width("GLASS", Font::UiMedium, hsize);
    label(&mut ui.over, ix, y + 7.5 * s, "GLASS", (Font::UiMedium, hsize, BRIGHT), None);
    let sub = (Font::Ui, 11.5 * s, MUTED);
    label(&mut ui.over, ix + hw + 8.0 * s, y + 7.5 * s, "⌘⇧O · live", sub, Some(iw - hw - 8.0 * s));
    y += 29.0 * s;

    let fill_t = (g.fill - FILL_MIN) / (1.0 - FILL_MIN);
    let fill_value = format!("{:.0}%", g.fill * 100.0);
    let fill = slider(ui, ix, iw, y, ("Fill", fill_value), fill_t, Hit::FillSlider);
    y += 47.0 * s;
    let blur_value = format!("{:.0}px", g.blur);
    let blur = slider(ui, ix, iw, y, ("Blur", blur_value), g.blur / BLUR_MAX, Hit::BlurSlider);
    y += 49.0 * s + 8.6 * s;
    let lh = 17.25 * s;
    let lines = ["Changes apply to every window right away.", "Presets live in the palette: ⌘K, then “theme”."];
    for (k, line) in lines.into_iter().enumerate() {
        label(&mut ui.over, ix, y + k as f32 * lh, line, sub, Some(iw));
    }
    (fill, blur)
}

/// Label row plus a 20px slider; returns the track rect.
fn slider(ui: &mut Ui, ix: f32, iw: f32, y: f32, text: (&str, String), t: f32, hit: Hit) -> Rect {
    let s = ui.s;
    let (name, value) = text;
    let cy = y + 7.5 * s;
    label(&mut ui.over, ix, cy, name, (Font::UiMedium, 12.0 * s, LABEL), None);
    let vsize = 12.0 * s;
    let vw = ui.width(&value, Font::Mono, vsize);
    label(&mut ui.over, ix + iw - vw, cy, value, (Font::Mono, vsize, MINT), None);

    let track = Rect::new(ix, y + 17.0 * s, iw, 20.0 * s);
    let tcy = track.y + track.h / 2.0;
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    let knob_x = ix + t * iw;
    quad(&mut ui.over, Rect::new(ix, tcy - 2.0 * s, iw, 4.0 * s), 2.0 * s, white(0.14));
    quad(&mut ui.over, Rect::new(ix, tcy - 2.0 * s, knob_x - ix, 4.0 * s), 2.0 * s, MINT);
    let r = if ui.hover == hit { 8.0 * s } else { 7.0 * s };
    quad(&mut ui.over, Rect::new(knob_x - r, tcy - r, 2.0 * r, 2.0 * r), r, MINT);
    ui.hits.push((track, hit));
    track
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;
    impl Measure for Fake {
        fn text_width(&mut self, text: &str, _font: Font, size: f32) -> f32 {
            text.chars().count() as f32 * size * 0.6
        }
    }

    fn tabs(n: usize) -> Vec<TabInfo> {
        (0..n).map(|i| TabInfo { title: format!("tab {i} · zsh"), active: i == 0 }).collect()
    }

    fn items(n: usize) -> Vec<PaletteItem> {
        (0..n)
            .map(|i| PaletteItem {
                badge: "GL",
                title: format!("Glass: item {i}"),
                subtitle: "subtitle".into(),
                shortcut: if i % 2 == 0 { "⌘D" } else { "" },
            })
            .collect()
    }

    fn state<'a>(w: f32, h: f32, tabs: &'a [TabInfo], status: &'a StatusInfo) -> UiState<'a> {
        UiState {
            width: w,
            height: h,
            scale: 2.0,
            window_focused: true,
            tabs,
            status,
            panes: &[],
            palette: None,
            glass: None,
            find: None,
            hover: Hit::None,
            tab_scroll: 0,
            reveal_active: true,
        }
    }

    fn rect_of(l: &Layout, hit: Hit) -> Rect {
        l.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r).unwrap_or_else(|| panic!("{hit:?}"))
    }

    fn center(r: Rect) -> (f32, f32) {
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    #[test]
    fn content_sits_between_bars() {
        let r = content_rect(1600.0, 1000.0, 2.0);
        assert_eq!(r.y, 92.0);
        assert_eq!(r.y + r.h, 1000.0 - 68.0);
        assert_eq!(r.w, 1600.0);
        assert_eq!(content_rect(10.0, 10.0, 2.0).h, 0.0);
    }

    #[test]
    fn hits_tabs_and_buttons() {
        let (t, status) = (tabs(3), StatusInfo::default());
        let mut st = state(2000.0, 1200.0, &t, &status);
        let l = build(&st, &mut Fake);
        for i in 0..3 {
            let r = rect_of(&l, Hit::Tab(i));
            assert!(r.x >= TABS_X * 2.0);
            let (x, y) = center(r);
            assert_eq!(l.hit(x, y), Hit::Tab(i));
        }
        for h in [Hit::NewTab, Hit::PaletteButton, Hit::SplitButton, Hit::GlassButton] {
            let (x, y) = center(rect_of(&l, h));
            assert_eq!(l.hit(x, y), h);
        }
        assert_eq!(l.hit(1000.0, 4.0), Hit::TitleBar);
        assert_eq!(l.hit(1000.0, 600.0), Hit::None);

        st.hover = Hit::Tab(1);
        let l = build(&st, &mut Fake);
        let (x, y) = center(rect_of(&l, Hit::TabClose(1)));
        assert_eq!(l.hit(x, y), Hit::TabClose(1));
    }

    fn labels(prims: &[Prim]) -> Vec<&Label> {
        prims
            .iter()
            .filter_map(|p| match p {
                Prim::Label(l) => Some(l),
                Prim::Quad(_) => None,
            })
            .collect()
    }

    #[test]
    fn hover_moves_nothing_and_close_does_not_touch_title() {
        let mut t = tabs(3);
        t[1].title = "✳ Build log".into();
        let status = StatusInfo::default();
        let mut st = state(2000.0, 1200.0, &t, &status);
        let plain = build(&st, &mut Fake);
        for hover in [Hit::Tab(0), Hit::Tab(1), Hit::TabClose(1)] {
            st.hover = hover;
            let l = build(&st, &mut Fake);
            for i in 0..3 {
                assert_eq!(rect_of(&l, Hit::Tab(i)), rect_of(&plain, Hit::Tab(i)));
            }
            let i = match hover {
                Hit::Tab(i) | Hit::TabClose(i) => i,
                _ => unreachable!(),
            };
            let pill = rect_of(&l, Hit::Tab(i));
            let close = rect_of(&l, Hit::TabClose(i));
            assert!(close.x + close.w < pill.x + pill.w && close.x > pill.x);
            // The title ends at least 4px (scale 2) before the close button.
            let title = labels(&l.under)
                .into_iter()
                .find(|lb| lb.text == st.tabs[i].title)
                .unwrap();
            let end = title.x + Fake.text_width(&title.text, title.font, title.size);
            assert!(end + 8.0 <= close.x, "{end} vs {}", close.x);
            assert!(title.x >= pill.x + 26.0);
        }
    }

    #[test]
    fn long_titles_get_an_ellipsis() {
        let mut t = tabs(4);
        t[2].title = "a very long title that cannot possibly fit in a narrow window".into();
        let status = StatusInfo::default();
        let l = build(&state(1400.0, 800.0, &t, &status), &mut Fake);
        let cut = labels(&l.under).into_iter().find(|lb| lb.text.starts_with("a very")).unwrap();
        assert!(cut.text.ends_with('…'));
        assert!(Fake.text_width(&cut.text, cut.font, cut.size) <= cut.max_width.unwrap() + 0.5);
        // Combining marks stay with their letter.
        let mut ui = Ui {
            s: 1.0,
            hair: 1.0,
            hover: Hit::None,
            m: &mut Fake,
            under: Vec::new(),
            over: Vec::new(),
            hits: Vec::new(),
        };
        let text = "e\u{301}e\u{301}e\u{301}e\u{301}";
        let out = ellipsize(&mut ui, text, Font::Ui, 10.0, 6.0 * 3.0);
        assert_eq!(out, "e\u{301}…");
        assert_eq!(ellipsize(&mut ui, "abc", Font::Ui, 10.0, 18.0), "abc");
        assert_eq!(ellipsize(&mut ui, "abcdef", Font::Ui, 10.0, 1.0), "…");
    }

    /// In narrow windows the tab strip stops before the ⌘K chip: pills,
    /// arrows and the new-tab button, as drawn and as hit.
    #[test]
    fn tab_strip_stays_left_of_the_buttons() {
        let status = StatusInfo::default();
        let long = |n: usize| -> Vec<TabInfo> {
            (0..n)
                .map(|i| TabInfo { title: format!("~/workspaces/project-{i}/a/long/path · nvim"), active: i == n - 1 })
                .collect()
        };
        for (n, t) in [1, 2, 5].into_iter().flat_map(|n| [(n, tabs(n)), (n, long(n))]) {
            for w in (100..=800).step_by(10) {
                for (hover, reveal) in [(Hit::None, true), (Hit::None, false), (Hit::Tab(0), true), (Hit::TabClose(0), false)] {
                    let mut st = state(w as f32, 800.0, &t, &status);
                    st.hover = hover;
                    st.reveal_active = reveal;
                    let l = build(&st, &mut Fake);
                    let chip = rect_of(&l, Hit::PaletteButton);
                    let what = format!("{n} tabs, width {w}, hover {hover:?}, reveal {reveal}");
                    // The active tab shows whenever its chrome alone fits
                    // between the strip's start and the gap before the chip
                    // (scale 2: padding, dot, close button and their gaps).
                    let active = t.iter().position(|t| t.active).unwrap();
                    let chrome = (13.0 + 14.0 + 6.0 + 16.0 + 7.0) * 2.0;
                    let shown = l.hits.iter().any(|(_, h)| *h == Hit::Tab(active));
                    if TABS_X * 2.0 + chrome <= chip.x - 14.0 * 2.0 {
                        let pills = l.hits.iter().filter(|(_, h)| matches!(h, Hit::Tab(_))).count();
                        assert!(shown || (!reveal && pills > 0), "{what}: no active tab, {pills} pills");
                    }
                    for (r, h) in &l.hits {
                        if matches!(
                            h,
                            Hit::Tab(_) | Hit::TabClose(_) | Hit::NewTab | Hit::TabsLeft | Hit::TabsRight
                        ) {
                            assert!(r.x + r.w <= chip.x, "{what}: {h:?} at {r:?}, chip at {}", chip.x);
                        }
                    }
                    // Everything drawn in the strip, from its start up to the chip.
                    let strip = TABS_X * 2.0;
                    for p in &l.under {
                        let (x, right) = match p {
                            Prim::Quad(q) => (q.rect.x, q.rect.x + q.rect.w),
                            Prim::Label(lb) => {
                                let w = Fake.text_width(&lb.text, lb.font, lb.size);
                                (lb.x, lb.x + lb.max_width.map_or(w, |m| m.min(w)))
                            }
                        };
                        if x >= strip && x < chip.x {
                            assert!(right <= chip.x + 0.01, "{what}: drawn to {right}, chip at {}", chip.x);
                        }
                    }
                }
            }
        }
        // A wide window still shows the whole title.
        let t = tabs(1);
        let l = build(&state(1600.0, 800.0, &t, &status), &mut Fake);
        assert!(labels(&l.under).iter().any(|lb| lb.text == t[0].title));
    }

    #[test]
    fn every_tab_is_reachable() {
        let status = StatusInfo::default();
        let t: Vec<TabInfo> = (0..12)
            .map(|i| TabInfo { title: format!("server {i} · pnpm dev"), active: i == 9 })
            .collect();
        let mut st = state(1300.0, 800.0, &t, &status);
        st.tab_scroll = 0;
        st.reveal_active = true;
        let l = build(&st, &mut Fake);
        let shown: Vec<usize> = l
            .hits
            .iter()
            .filter_map(|(_, h)| if let Hit::Tab(i) = h { Some(*i) } else { None })
            .collect();
        assert!(shown.len() < 12 && shown.contains(&9), "{shown:?}");
        assert_eq!(l.tab_scroll, shown[0]);
        // Arrows lead to the rest; everything stays left of the ⌘K chip.
        let left = rect_of(&l, Hit::TabsLeft);
        let palette_btn = rect_of(&l, Hit::PaletteButton);
        for (r, h) in &l.hits {
            if matches!(h, Hit::Tab(_) | Hit::TabClose(_) | Hit::NewTab | Hit::TabsRight) {
                assert!(r.x > left.x + left.w && r.x + r.w <= palette_btn.x, "{h:?}");
            }
        }
        // Scrolled to the start without revealing: tab 0 shows, right arrow too.
        st.reveal_active = false;
        st.tab_scroll = 0;
        let l = build(&st, &mut Fake);
        assert!(l.hits.iter().any(|(_, h)| *h == Hit::Tab(0)));
        assert!(l.hits.iter().any(|(_, h)| *h == Hit::TabsRight));
        assert!(!l.hits.iter().any(|(_, h)| *h == Hit::TabsLeft));
        // Scrolled too far: clamped so the last tab ends the strip.
        st.tab_scroll = 11;
        let l = build(&st, &mut Fake);
        assert!(l.tab_scroll < 11 && l.hits.iter().any(|(_, h)| *h == Hit::Tab(11)));
        assert!(!l.hits.iter().any(|(_, h)| *h == Hit::TabsRight));
        // A few tabs fit without arrows.
        let t = tabs(3);
        let l = build(&state(1300.0, 800.0, &t, &status), &mut Fake);
        assert!(!l.hits.iter().any(|(_, h)| matches!(h, Hit::TabsLeft | Hit::TabsRight)));
    }

    #[test]
    fn palette_rows_fit_short_windows() {
        assert_eq!(palette_rows(1400.0, 2.0), PALETTE_ROWS);
        let short = palette_rows(700.0, 2.0);
        assert!((1..PALETTE_ROWS).contains(&short));
        assert_eq!(palette_rows(10.0, 2.0), 1);
        // The panel shows exactly that many rows.
        let (t, status) = (tabs(1), StatusInfo::default());
        let p = PaletteView { query: String::new(), items: items(10), selected: 0, scroll: 0 };
        let mut st = state(1600.0, 700.0, &t, &status);
        st.palette = Some(&p);
        let l = build(&st, &mut Fake);
        let n = l.hits.iter().filter(|(_, h)| matches!(h, Hit::PaletteItem(_))).count();
        assert_eq!(n, short);
        let panel = rect_of(&l, Hit::Palette);
        assert!(panel.y + panel.h <= content_rect(1600.0, 700.0, 2.0).y + content_rect(1600.0, 700.0, 2.0).h);
    }

    #[test]
    fn hits_palette_items() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let p = PaletteView { query: "gl".into(), items: items(10), selected: 3, scroll: 2 };
        let mut st = state(2000.0, 1400.0, &t, &status);
        st.palette = Some(&p);
        let l = build(&st, &mut Fake);
        for i in 2..2 + PALETTE_ROWS {
            let (x, y) = center(rect_of(&l, Hit::PaletteItem(i)));
            assert_eq!(l.hit(x, y), Hit::PaletteItem(i));
        }
        assert!(
            !l.hits.iter().any(|(_, h)| *h == Hit::PaletteItem(1) || *h == Hit::PaletteItem(8))
        );
        let panel = rect_of(&l, Hit::Palette);
        assert_eq!(l.hit(panel.x + 4.0, panel.y + 4.0), Hit::Palette);
    }

    #[test]
    fn find_field_sits_in_its_pane() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let pane = Rect::new(800.0, 92.0, 800.0, 840.0);
        let f = FindView { pane, query: "needle".into(), count: "3/12".into() };
        let mut st = state(1600.0, 1000.0, &t, &status);
        st.find = Some(&f);
        let l = build(&st, &mut Fake);
        let field = rect_of(&l, Hit::Find);
        assert!(field.x >= pane.x && field.x + field.w <= pane.x + pane.w);
        assert!(field.y >= pane.y && field.y + field.h <= pane.y + pane.h);
        let (x, y) = center(field);
        assert_eq!(l.hit(x, y), Hit::Find);
        let texts: Vec<&str> = labels(&l.over).into_iter().map(|lb| lb.text.as_str()).collect();
        assert!(texts.contains(&"needle") && texts.contains(&"3/12"), "{texts:?}");
        // Empty: a hint, no count. The palette is drawn over it.
        let empty = FindView { pane, query: String::new(), count: String::new() };
        let p = PaletteView { query: String::new(), items: items(3), selected: 0, scroll: 0 };
        st.find = Some(&empty);
        st.palette = Some(&p);
        let l = build(&st, &mut Fake);
        let texts: Vec<&str> = labels(&l.over).into_iter().map(|lb| lb.text.as_str()).collect();
        assert!(texts.contains(&"Find in scrollback"), "{texts:?}");
        let field = rect_of(&l, Hit::Find);
        let panel = rect_of(&l, Hit::Palette);
        let at = |h: Hit| l.hits.iter().position(|(_, x)| *x == h).unwrap();
        assert!(at(Hit::Find) < at(Hit::Palette));
        assert!(field.w > 0.0 && panel.w > 0.0);
        // A pane too narrow for it does not panic or spill out.
        let tiny = FindView { pane: Rect::new(0.0, 92.0, 10.0, 40.0), query: "x".repeat(80), count: "No matches".into() };
        st.find = Some(&tiny);
        let l = build(&st, &mut Fake);
        let field = rect_of(&l, Hit::Find);
        assert!(field.w >= 0.0 && field.x + field.w <= 10.0);
    }

    #[test]
    fn slider_tracks_inside_popover() {
        let (t, status) = (tabs(2), StatusInfo::default());
        let g = GlassView { fill: 0.55, blur: 36.0 };
        let mut st = state(1600.0, 1000.0, &t, &status);
        st.glass = Some(&g);
        let l = build(&st, &mut Fake);
        let pop = rect_of(&l, Hit::Glass);
        for (track, hit) in [(l.fill_track, Hit::FillSlider), (l.blur_track, Hit::BlurSlider)] {
            assert!(track.w > 0.0 && track.h > 0.0);
            assert!(track.x >= pop.x && track.x + track.w <= pop.x + pop.w);
            assert!(track.y >= pop.y && track.y + track.h <= pop.y + pop.h);
            let (x, y) = center(track);
            assert_eq!(l.hit(x, y), hit);
        }
        assert!(pop.x + pop.w <= 1600.0 && pop.y >= TITLE_H * 2.0);
    }

    #[test]
    fn edge_cases_do_not_panic() {
        let status = StatusInfo {
            branch: Some("main".into()),
            changed: 3,
            process: Some("vim".into()),
            command: Some(("✗ 1 · 2.0s".into(), true)),
            segments: vec!["x".repeat(500); 8],
            cols: 80,
            lines: 24,
            pane_count: 3,
            glass: Some((0.5, f32::NAN)),
            quit: true,
            frame_ms: f32::NAN,
        };
        let g = GlassView { fill: 0.1, blur: f32::NAN };
        let empty = PaletteView { query: String::new(), items: Vec::new(), selected: 0, scroll: 5 };
        let full = PaletteView { query: "x".repeat(200), items: items(3), selected: 9, scroll: 0 };
        let panes = [
            PaneChrome { rect: Rect::new(0.0, 92.0, 800.0, 500.0), focused: true },
            PaneChrome { rect: Rect::new(800.0, 92.0, 800.0, 500.0), focused: false },
        ];
        for n in [0, 1, 30] {
            let t = tabs(n);
            for (w, h) in [(200.0, 100.0), (1600.0, 1000.0), (0.0, 0.0)] {
                for p in [&empty, &full] {
                    let mut st = state(w, h, &t, &status);
                    st.panes = &panes;
                    st.palette = Some(p);
                    st.glass = Some(&g);
                    st.hover = Hit::Tab(n.saturating_sub(1));
                    let l = build(&st, &mut Fake);
                    assert!(!l.under.is_empty() && !l.over.is_empty());
                }
            }
        }
        // 30 tabs on a wide window: the visible ones stay inside the title bar.
        let t = tabs(30);
        let l = build(&state(1600.0, 1000.0, &t, &status), &mut Fake);
        let palette_btn = rect_of(&l, Hit::PaletteButton);
        for (r, h) in &l.hits {
            if matches!(h, Hit::Tab(_) | Hit::NewTab) {
                assert!(r.x + r.w <= palette_btn.x);
            }
        }
    }

    /// Status bar labels as (x, right edge, text), left to right.
    fn status_labels(l: &Layout, h: f32) -> Vec<(f32, f32, String)> {
        let mut out: Vec<(f32, f32, String)> = labels(&l.under)
            .into_iter()
            .filter(|lb| lb.y > h - STATUS_H * 2.0)
            .map(|lb| (lb.x, lb.x + Fake.text_width(&lb.text, lb.font, lb.size), lb.text.clone()))
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    #[test]
    fn segment_parts_are_coloured() {
        assert_eq!(percent("ctx 51%"), Some(51.0));
        assert_eq!(percent("5h 6.5%"), Some(6.5));
        assert_eq!(percent("7d 100%"), Some(100.0));
        assert_eq!(percent("%"), None);
        assert_eq!(percent("Opus"), None);
        assert_eq!(part_color(0, "Fable 5.2", AMBER), AMBER);
        assert_eq!(part_color(1, "ctx 12%", AMBER), MINT);
        assert_eq!(part_color(1, "ctx 51%", AMBER), AMBER);
        assert_eq!(part_color(3, "7d 93%", BLUE), RED);
        assert_eq!(part_color(2, "$16.91", BLUE), AMBER);
        assert_eq!(part_color(2, "medium", BLUE), LABEL);

        // The parts and their separators are separate labels, in order,
        // and together read as the segment's text.
        let status = StatusInfo {
            segments: vec!["Fable 5.2 · ctx 51% · $16.91 · 7d 85%".into()],
            ..StatusInfo::default()
        };
        let l = build(&state(1600.0, 1000.0, &[], &status), &mut Fake);
        let items = status_labels(&l, 1000.0);
        let text: String = items.iter().take(7).map(|i| i.2.as_str()).collect();
        assert_eq!(text, "Fable 5.2 · ctx 51% · $16.91 · 7d 85%");
        for pair in items.windows(2) {
            assert!(pair[0].1 <= pair[1].0 + 0.5, "{pair:?}");
        }
    }

    /// A segment with right-to-left text is one label: its parts cannot be
    /// placed by the width of the (logical) text before them.
    #[test]
    fn right_to_left_segments_are_drawn_whole() {
        assert!(has_rtl("שלום"));
        assert!(has_rtl("ctx · مرحبا"));
        assert!(!has_rtl("Fable 5.2 · ctx 51% · 日本"));
        let segment = "עברית · ctx 51% · $1.20";
        let status = StatusInfo {
            segments: vec![segment.into(), "Fable · ctx 5%".into()],
            ..StatusInfo::default()
        };
        let l = build(&state(1600.0, 1000.0, &[], &status), &mut Fake);
        let texts: Vec<String> = status_labels(&l, 1000.0).into_iter().map(|i| i.2).collect();
        assert_eq!(texts.iter().filter(|t| t.as_str() == segment).count(), 1, "{texts:?}");
        assert!(!texts.iter().any(|t| t == "עברית" || t == "ctx 51%"), "{texts:?}");
        // Left-to-right segments still get their coloured parts.
        assert!(texts.iter().any(|t| t == "Fable") && texts.iter().any(|t| t == "ctx 5%"), "{texts:?}");
    }

    /// While it shows, the quit hint keeps its place in a narrow status bar:
    /// the readouts and the left items make way for it.
    #[test]
    fn quit_hint_has_priority_in_a_narrow_bar() {
        let status = StatusInfo {
            branch: Some("main".into()),
            process: Some("zsh".into()),
            segments: vec!["Fable · ctx 5%".into()],
            cols: 120,
            lines: 40,
            glass: Some((0.8, 24.0)),
            quit: true,
            frame_ms: 1.25,
            ..StatusInfo::default()
        };
        for w in [3000.0, 1200.0, 800.0, 560.0] {
            let l = build(&state(w, 1000.0, &[], &status), &mut Fake);
            let items = status_labels(&l, 1000.0);
            assert!(items.iter().any(|i| i.2 == QUIT_HINT), "{w}: {items:?}");
            for pair in items.windows(2) {
                assert!(pair[0].1 <= pair[1].0 + 0.5, "{w}: {pair:?}");
            }
            assert!(items.iter().all(|i| i.0 >= 0.0 && i.1 <= w + 0.5), "{w}: {items:?}");
        }
        // Too narrow for all of it: cut, still there.
        let l = build(&state(300.0, 1000.0, &[], &status), &mut Fake);
        let items = status_labels(&l, 1000.0);
        let hint = items.iter().find(|i| i.2.starts_with("Press") && i.2.ends_with('…'));
        assert!(hint.is_some_and(|h| h.0 >= 0.0 && h.1 <= 300.0 + 0.5), "{items:?}");
        // Wide: everything shows, the hint left of the readouts.
        let l = build(&state(3000.0, 1000.0, &[], &status), &mut Fake);
        let texts: Vec<String> = status_labels(&l, 1000.0).into_iter().map(|i| i.2).collect();
        let at = |t: &str| texts.iter().position(|x| x == t);
        assert!(at(QUIT_HINT) < at("fill 80%") && at("1.25 ms").is_some(), "{texts:?}");
        assert!(at("main").is_some() && at("zsh").is_some(), "{texts:?}");
    }

    #[test]
    fn status_items_never_overlap() {
        let mut status = StatusInfo {
            branch: Some("feature/a-very-long-branch-name-indeed".into()),
            changed: 12,
            process: Some("cargo".into()),
            command: Some(("✓ 3.1s".into(), false)),
            segments: (0..8).map(|i| format!("segment {i} {}", "word ".repeat(15))).collect(),
            cols: 120,
            lines: 40,
            pane_count: 2,
            glass: Some((0.8, 24.0)),
            quit: false,
            frame_ms: 1.25,
        };
        for w in [3000.0, 1600.0, 900.0, 400.0, 120.0] {
            for glass in [Some((0.8, 24.0)), None] {
                status.glass = glass;
                let l = build(&state(w, 1000.0, &[], &status), &mut Fake);
                let items = status_labels(&l, 1000.0);
                for pair in items.windows(2) {
                    assert!(pair[0].1 <= pair[1].0 + 0.5, "{w}: {pair:?}");
                }
                assert!(items.iter().all(|i| i.0 >= 0.0 && i.1 <= w + 0.5));
                let has_fill = items.iter().any(|i| i.2.starts_with("fill "));
                assert!(!has_fill || glass.is_some());
            }
        }
        // Nyx's own items stay whole; long segments are cut, and those
        // that would get too narrow are dropped from the last key.
        status.glass = Some((0.8, 24.0));
        let l = build(&state(3000.0, 1000.0, &[], &status), &mut Fake);
        let texts: Vec<String> = status_labels(&l, 1000.0).into_iter().map(|i| i.2).collect();
        for t in ["cargo", "✓ 3.1s", "2 panes", "fill 80%", "blur 24px", "120×40", "1.25 ms"] {
            assert!(texts.iter().any(|x| x == t), "{t} in {texts:?}");
        }
        assert!(texts.iter().any(|t| t.starts_with("segment 0") && t.ends_with('…')));
        assert!(!texts.iter().any(|t| t.starts_with("segment 7")));
        // Room comes back when the glass readouts hide.
        status.glass = None;
        let l = build(&state(1600.0, 1000.0, &[], &status), &mut Fake);
        let texts: Vec<String> = status_labels(&l, 1000.0).into_iter().map(|i| i.2).collect();
        assert!(texts.iter().any(|t| t == "2 panes"), "{texts:?}");
        assert!(texts.iter().any(|t| t.starts_with("segment 0")), "{texts:?}");
        // Nothing to say: no placeholders.
        let bare = StatusInfo::default();
        let l = build(&state(1600.0, 1000.0, &[], &bare), &mut Fake);
        let texts: Vec<String> = status_labels(&l, 1000.0).into_iter().map(|i| i.2).collect();
        assert_eq!(texts, ["0.00 ms"]);
    }
}
