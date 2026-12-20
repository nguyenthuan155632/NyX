//! The tabs in the title bar: terminal sessions in one tray, files in
//! another after a divider, each with its own "+". When both do not fit,
//! the group that does not hold the active tab folds into a chip showing
//! its count and its last tab, and the active group's tabs shrink, then
//! end in "+N" for those left out.
//!
//! What shows is a function of the tabs, the active one and the room
//! alone; the order of giving way, as room runs out:
//! 1. everything at its natural width;
//! 2. the other group folded, the active group's tabs shrunk to their
//!    smallest, then cut to the ones around the active tab and "+N";
//! 3. the chip without its title;
//! 4. the chip as its icon and count, no "+" buttons;
//! 5. the active tray without its header;
//! 6. the active tab alone and "+N" for the rest, the tab without its
//!    close button, then without its type tag.
//!
//! Steps 2 to 5 are tried together: the one showing the most tabs wins,
//! the earliest on a tie, so the chip's title or a header only stays while
//! dropping it would not show another tab, and more room never shows
//! fewer tabs. Only then do the buttons on the right give way (see
//! `title_bar`).

use super::{
    BAR_BORDER, BAR_MINT, BAR_MUTED, BAR_RULE, BAR_TEXT, BRIGHT, DIM, FIELD_MAX, FIELD_MIN, Hit, NONE, ORANGE,
    Prim, Rect, Rgba, TEXT, Ui, UiState, close_icon, ellipsize, framed, label, quad, tab_field, white,
};
use crate::groups::Kind;
use crate::scene::{Font, rgb};

// Design sizes, CSS px; multiplied by the scale at use. The design's
// tray, in a 58px bar, scaled to the 46px one.
const TRAY_H: f32 = 34.0;
const TRAY_R: f32 = 10.0;
const TRAY_PAD: f32 = 3.0;
/// Between the items of a tray.
const TRAY_GAP: f32 = 2.0;
const TAB_H: f32 = 28.0;
const TAB_R: f32 = 7.0;
/// Natural and smallest widths of a session's and a file's tab.
const SESSION_W: f32 = 128.0;
const FILE_W: f32 = 112.0;
const SESSION_MIN: f32 = 84.0;
const FILE_MIN: f32 = 76.0;
const PAD_L: f32 = 8.0;
const PAD_R: f32 = 5.0;
const DOT: f32 = 7.0;
const DOT_GAP: f32 = 7.0;
const TAG_GAP: f32 = 6.0;
const TAG_SIZE: f32 = 9.5;
/// Between the title and the close button.
const TEXT_GAP: f32 = 4.0;
const CLOSE: f32 = 14.0;
const TITLE_SIZE: f32 = 12.0;
const HEAD_PAD: f32 = 8.0;
const ICON: f32 = 14.0;
const HEAD_GAP: f32 = 5.0;
const HEAD_SIZE: f32 = 11.0;
const CHIP_PAD: f32 = 11.0;
/// A chip that is only its icon and count.
const CHIP_PAD_TIGHT: f32 = 7.0;
const CHIP_GAP: f32 = 7.0;
/// Widest a folded group's title gets.
const CHIP_TITLE: f32 = 150.0;
const CHEVRON: f32 = 9.0;
const PLUS: f32 = 28.0;
/// Between a tray, its "+" and the divider.
const BAR_GAP: f32 = 6.0;
/// Space on each side of the divider, beyond `BAR_GAP`.
const RULE_MARGIN: f32 = 2.0;
const RULE_H: f32 = 20.0;
const MORE_PAD: f32 = 6.0;
const MORE_SIZE: f32 = 11.0;
/// Narrowest the active tab gets when alone without its tag.
const ALONE_MIN: f32 = 30.0;

const TRAY_FILL: Rgba = rgb(0x1B1D24, 0.9);
/// The outline of the tray holding the active tab.
const FOCUS_RING: Rgba = rgb(0x3A5F52, 1.0);
const TAB_ACTIVE: Rgba = rgb(0x2C303B, 1.0);
const TAB_ACTIVE_HOVER: Rgba = rgb(0x323643, 1.0);
const TAB_RING: Rgba = rgb(0x3A3F4D, 1.0);
const TAB_TEXT: Rgba = rgb(0xA9AEBB, 1.0);
const TAB_BRIGHT: Rgba = rgb(0xF1F2F5, 1.0);
const FILES: Rgba = rgb(0x8AB4F8, 1.0);
const YELLOW: Rgba = rgb(0xF0C674, 1.0);

/// A group's colour: its header, its chip, its icon.
fn group_color(kind: Kind) -> Rgba {
    match kind {
        Kind::Session => BAR_MINT,
        Kind::File => FILES,
    }
}

/// The colour of a file type tag.
pub fn tag_color(tag: &str) -> Rgba {
    match tag {
        "RB" | "PY" | "JS" | "TS" | "TSX" | "JSX" => YELLOW,
        "MD" | "TXT" | "RST" => FILES,
        "RS" | "SWIFT" | "GO" => ORANGE,
        _ => BAR_TEXT,
    }
}

/// One thing in the tab bar, left to right.
#[derive(Clone, Debug, PartialEq)]
enum Part {
    /// A group's tray: its header when shown, the tabs shown and their
    /// widths, and "+N" for the ones left out with the tab it selects.
    Tray { kind: Kind, header: bool, tabs: Vec<(usize, f32)>, more: Option<(usize, usize)> },
    /// A folded group: its icon and count, the title of its last tab (and
    /// its width) when shown, a chevron when shown.
    Chip { kind: Kind, title: Option<(usize, f32)>, chevron: bool },
    Plus(Kind),
    Rule,
    /// The active tab alone, outside any tray, with its close button or
    /// not, a file's type tag or not, and "+N" for all the others.
    Alone { tab: usize, w: f32, close: bool, tag: bool, more: Option<(usize, usize)> },
}

/// The tabs that fit in a tray.
struct Fit {
    tabs: Vec<(usize, f32)>,
    more: Option<(usize, usize)>,
    /// The first tab shown when some are left out, counted in the group.
    first: Option<usize>,
}

struct Bar<'a> {
    s: f32,
    hair: f32,
    st: &'a UiState<'a>,
    /// Per tab: natural width, smallest at ease, chrome without the title.
    natural: Vec<f32>,
    least: Vec<f32>,
    chrome: Vec<f32>,
    groups: [Vec<usize>; 2],
}

impl Bar<'_> {
    fn header_w(&self, ui: &mut Ui, kind: Kind) -> f32 {
        let count = self.groups[kind.index()].len().to_string();
        (2.0 * HEAD_PAD + ICON + HEAD_GAP) * self.s + ui.width(&count, Font::MonoBold, HEAD_SIZE * self.s)
    }

    fn more_w(&self, ui: &mut Ui, hidden: usize) -> f32 {
        (TRAY_GAP + 2.0 * MORE_PAD) * self.s + ui.width(&format!("+{hidden}"), Font::Mono, MORE_SIZE * self.s)
    }

    /// The tab a folded group shows: the one active in it last.
    fn recent(&self, kind: Kind) -> Option<usize> {
        let group = &self.groups[kind.index()];
        self.st.recent[kind.index()].filter(|i| group.contains(i)).or_else(|| group.last().copied())
    }

    fn width(&self, ui: &mut Ui, part: &Part) -> f32 {
        let s = self.s;
        match part {
            Part::Tray { kind, header, tabs, more } => {
                let mut items: Vec<f32> = tabs.iter().map(|t| t.1).collect();
                if *header {
                    items.insert(0, self.header_w(ui, *kind));
                }
                let mut w = 2.0 * TRAY_PAD * s + items.iter().sum::<f32>() + TRAY_GAP * s * items.len().saturating_sub(1) as f32;
                if let Some((hidden, _)) = more {
                    w += self.more_w(ui, *hidden);
                }
                w
            }
            Part::Chip { kind, title, chevron } => {
                let count = self.groups[kind.index()].len().to_string();
                let pad = if *chevron { CHIP_PAD } else { CHIP_PAD_TIGHT };
                let mut w = (2.0 * pad + ICON + HEAD_GAP) * s + ui.width(&count, Font::MonoBold, HEAD_SIZE * s);
                if let Some((_, tw)) = title {
                    w += CHIP_GAP * s + tw;
                }
                if *chevron {
                    w += (CHIP_GAP + CHEVRON) * s;
                }
                w
            }
            Part::Plus(_) => PLUS * s,
            Part::Rule => self.hair + 2.0 * RULE_MARGIN * s,
            Part::Alone { w, more, .. } => w + more.map_or(0.0, |(h, _)| self.more_w(ui, h)),
        }
    }

    fn total(&self, ui: &mut Ui, parts: &[Part]) -> f32 {
        let gaps = BAR_GAP * self.s * parts.len().saturating_sub(1) as f32;
        parts.iter().map(|p| self.width(ui, p)).sum::<f32>() + gaps
    }

    /// The tabs of group `idx` in `room` (tabs, gaps and any "+N"): all of
    /// them, shrunk as far as `least` if needed; else those from the
    /// scroll position (around the active tab when revealing it) at their
    /// smallest, and "+N". `None` when not even the active tab fits.
    fn fit(&self, ui: &mut Ui, idx: &[usize], room: f32) -> Option<Fit> {
        let k = idx.len();
        if k == 0 {
            return (room >= -0.5).then_some(Fit { tabs: Vec::new(), more: None, first: None });
        }
        let gap = TRAY_GAP * self.s;
        let natural: Vec<f32> = idx.iter().map(|&i| self.natural[i]).collect();
        let least: Vec<f32> = idx.iter().map(|&i| self.least[i]).collect();
        let gaps = |m: usize| gap * m.saturating_sub(1) as f32;
        let spread = |a: usize, b: usize, budget: f32| -> Vec<(usize, f32)> {
            let cap = width_cap(&natural[a..b], &least[a..b], budget);
            (a..b).map(|j| (idx[j], natural[j].min(cap).max(least[j]))).collect()
        };
        let all = spread(0, k, room - gaps(k));
        if all.iter().map(|t| t.1).sum::<f32>() <= room - gaps(k) + 0.5 {
            return Some(Fit { tabs: all, more: None, first: None });
        }
        let more: Vec<f32> = (0..=k).map(|h| self.more_w(ui, h)).collect();
        let fits = |a: usize, b: usize| least[a..b].iter().sum::<f32>() + gaps(b - a) + more[k - (b - a)] <= room + 0.5;
        let active = idx.iter().position(|&i| self.st.tabs[i].active);
        let scroll = self.st.tab_scroll.min(k - 1);
        // The active tab shows when revealed (or when the scroll position
        // has no room); else the strip starts where it was scrolled to.
        let anchor = match active {
            Some(a) if self.st.reveal_active || !fits(scroll, scroll + 1) => a,
            _ => scroll,
        };
        let mut first = scroll.min(anchor);
        while first < anchor && !fits(first, anchor + 1) {
            first += 1;
        }
        if !fits(anchor, anchor + 1) {
            return None;
        }
        // No empty room at the end while tabs before are left out.
        while first > 0 && fits(first - 1, k) {
            first -= 1;
        }
        let mut end = anchor + 1;
        while end < k && fits(first, end + 1) {
            end += 1;
        }
        let hidden = k - (end - first);
        let tabs = spread(first, end, room - gaps(end - first) - more[hidden]);
        // "+N" brings the next tab left out, after the ones shown or else
        // before them.
        let target = if end < k { idx[end] } else { idx[first - 1] };
        Some(Fit { tabs, more: Some((hidden, target)), first: Some(first) })
    }

    /// The parts at step `level` (1 to 4: steps 2 to 5 of the module's), in `room`; the
    /// first tab shown when some of the active group are left out. `None`
    /// when they do not fit.
    fn folded(&self, ui: &mut Ui, level: u8, room: f32, act: Kind) -> Option<(Vec<Part>, Option<usize>)> {
        let s = self.s;
        let both = !self.groups[Kind::File.index()].is_empty();
        let plus = level <= 2;
        let header = level <= 3;
        let mut side = |kind: Kind| -> Vec<Part> {
            let mut v = Vec::new();
            if kind == act {
                v.push(Part::Tray { kind, header, tabs: Vec::new(), more: None });
            } else if self.groups[kind.index()].is_empty() {
                // An empty group has no chip to fold into: its header.
                v.push(Part::Tray { kind, header: true, tabs: Vec::new(), more: None });
            } else {
                let title = (level == 1).then(|| self.recent(kind)).flatten().map(|i| {
                    let w = ui.width(&self.st.tabs[i].title, Font::Mono, TITLE_SIZE * s);
                    (i, w.min(CHIP_TITLE * s))
                });
                v.push(Part::Chip { kind, title, chevron: level <= 2 });
                return v;
            }
            if plus {
                v.push(Part::Plus(kind));
            }
            v
        };
        let mut parts = side(Kind::Session);
        if both {
            parts.push(Part::Rule);
            parts.extend(side(Kind::File));
        }
        let at = parts.iter().position(|p| matches!(p, Part::Tray { kind, .. } if *kind == act))?;
        let idx = &self.groups[act.index()];
        let mut fixed = self.total(ui, &parts);
        if header && !idx.is_empty() {
            fixed += TRAY_GAP * s;
        }
        let fit = self.fit(ui, idx, room - fixed)?;
        if let Part::Tray { tabs, more, .. } = &mut parts[at] {
            *tabs = fit.tabs;
            *more = fit.more;
        }
        Some((parts, fit.first))
    }

    /// The narrowest bar: the active tab alone in `room`, and "+N" for the
    /// others when that fits too.
    fn alone(&self, ui: &mut Ui, room: f32) -> Vec<Part> {
        let n = self.st.tabs.len();
        let Some(a) = self.st.tabs.iter().position(|t| t.active) else {
            return Vec::new();
        };
        let more = (n > 1).then(|| ((n - 1), (a + 1) % n));
        let with = more.map_or(0.0, |(h, _)| self.more_w(ui, h));
        // Its close button goes before "+N" does (⌘W still closes it), then
        // a file's type tag.
        let bare = self.chrome[a] - (TEXT_GAP + CLOSE) * self.s;
        let file = self.st.tabs[a].kind == Kind::File;
        let untagged = if file { ALONE_MIN * self.s } else { f32::INFINITY };
        for (more, room, close, tag, least) in [
            (more, room - with, true, true, self.chrome[a]),
            (more, room - with, false, true, bare),
            (more, room - with, false, false, untagged),
            (None, room, true, true, self.chrome[a]),
            (None, room, false, true, bare),
            (None, room, false, false, untagged),
        ] {
            if room >= least {
                return vec![Part::Alone { tab: a, w: self.natural[a].min(room), close, tag, more }];
            }
        }
        Vec::new()
    }
}

/// Largest cap such that the widths, each `natural` cut to the cap but
/// never below its `least`, sum to at most `budget` (as near as a pixel
/// matters).
fn width_cap(natural: &[f32], least: &[f32], budget: f32) -> f32 {
    let total = |cap: f32| natural.iter().zip(least).map(|(&n, &l)| n.min(cap).max(l)).sum::<f32>();
    if total(f32::INFINITY) <= budget {
        return f32::INFINITY;
    }
    let (mut lo, mut hi) = (0.0f32, natural.iter().copied().fold(0.0, f32::max));
    for _ in 0..32 {
        let mid = (lo + hi) / 2.0;
        if total(mid) <= budget {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// The tab bar's tabs, measured once, laid out in any room.
pub(super) struct TabBar<'a> {
    bar: Bar<'a>,
    act: Kind,
}

/// What the tab bar shows in some room.
pub(super) struct Plan {
    parts: Vec<Part>,
    /// The first tab shown, counted in the active group, when it does not
    /// show them all.
    first: Option<usize>,
    /// Every tab shows at its full width, with both trays' headers and "+".
    whole: bool,
}

impl Plan {
    /// Nothing is folded, narrowed or left out.
    pub(super) fn whole(&self) -> bool {
        self.whole
    }


    /// The active tab shows without "+N" while other tabs are left out (or
    /// not even the active tab shows): only the keyboard reaches the rest.
    pub(super) fn crowded(&self, tabs: usize) -> bool {
        match self.parts.as_slice() {
            [] => tabs > 0,
            [Part::Alone { more, .. }] => more.is_none() && tabs > 1,
            _ => false,
        }
    }
}

impl<'a> TabBar<'a> {
    pub(super) fn new(ui: &mut Ui, st: &'a UiState<'a>) -> Self {
        let s = ui.s;
        let mut groups = [Vec::new(), Vec::new()];
        for (i, t) in st.tabs.iter().enumerate() {
            groups[t.kind.index()].push(i);
        }
        let mut natural = Vec::with_capacity(st.tabs.len());
        let mut least = Vec::with_capacity(st.tabs.len());
        let mut chrome = Vec::with_capacity(st.tabs.len());
        for t in st.tabs {
            let c = match t.kind {
                Kind::Session => (PAD_L + DOT + DOT_GAP + TEXT_GAP + CLOSE + PAD_R) * s,
                Kind::File => (PAD_L + TAG_GAP + TEXT_GAP + CLOSE + PAD_R) * s + ui.width(&t.tag, Font::MonoBold, TAG_SIZE * s),
            };
            let (w, min) = match t.kind {
                Kind::Session => (SESSION_W * s, SESSION_MIN * s),
                Kind::File => (FILE_W * s, FILE_MIN * s),
            };
            // A tab being renamed is as wide as its text, but never narrower
            // than `FIELD_MIN` nor wider than `FIELD_MAX`; past that the text
            // scrolls.
            let (w, min) = match &t.edit {
                Some(e) => {
                    let field = (ui.width(&e.text, Font::UiMedium, TITLE_SIZE * s) + 12.0 * s).clamp(FIELD_MIN * s, FIELD_MAX * s);
                    ((c + field).max(w), c + FIELD_MIN * s)
                }
                None => (w.max(c), min.max(c)),
            };
            natural.push(w);
            least.push(min.min(w));
            chrome.push(c);
        }
        let bar = Bar { s, hair: ui.hair, st, natural, least, chrome, groups };
        let act = st.tabs.iter().find(|t| t.active).map_or(Kind::Session, |t| t.kind);
        TabBar { bar, act }
    }

    /// The parts that fit in `room`.
    pub(super) fn plan(&self, ui: &mut Ui, room: f32) -> Plan {
        let bar = &self.bar;
        let both = !bar.groups[Kind::File.index()].is_empty();
        let mut all = vec![Part::Tray {
            kind: Kind::Session,
            header: true,
            tabs: bar.groups[0].iter().map(|&i| (i, bar.natural[i])).collect(),
            more: None,
        }];
        all.push(Part::Plus(Kind::Session));
        if both {
            all.push(Part::Rule);
            all.push(Part::Tray {
                kind: Kind::File,
                header: true,
                tabs: bar.groups[1].iter().map(|&i| (i, bar.natural[i])).collect(),
                more: None,
            });
            all.push(Part::Plus(Kind::File));
        }
        if bar.total(ui, &all) <= room + 0.5 {
            return Plan { parts: all, first: None, whole: true };
        }
        let shown = |parts: &[Part]| -> usize {
            parts.iter().map(|p| if let Part::Tray { tabs, .. } = p { tabs.len() } else { 0 }).sum()
        };
        let mut best: Option<(Vec<Part>, Option<usize>)> = None;
        for level in 1..=4 {
            if let Some(next) = bar.folded(ui, level, room, self.act)
                && best.as_ref().is_none_or(|b| shown(&next.0) > shown(&b.0))
            {
                // Every tab of the group shows: no later step shows more.
                let all = next.1.is_none();
                best = Some(next);
                if all {
                    break;
                }
            }
        }
        let (parts, first) = best.unwrap_or_else(|| (bar.alone(ui, room), None));
        Plan { parts, first, whole: false }
    }

    /// Draws `plan` from `start`, centred on `cy`; returns the first tab
    /// shown, counted in the active group.
    pub(super) fn draw(&self, ui: &mut Ui, plan: &Plan, cy: f32, start: f32) -> usize {
        let mut x = start;
        for part in &plan.parts {
            let w = self.bar.width(ui, part);
            draw_part(ui, &self.bar, part, x, w, cy, self.act);
            x += w + BAR_GAP * ui.s;
        }
        plan.first.unwrap_or(0)
    }
}

fn draw_part(ui: &mut Ui, bar: &Bar, part: &Part, x: f32, w: f32, cy: f32, act: Kind) {
    let s = ui.s;
    let st = bar.st;
    match part {
        Part::Tray { kind, header, tabs, more } => {
            let r = Rect::new(x, cy - TRAY_H * s / 2.0, w, TRAY_H * s);
            let ring = if *kind == act && !st.tabs.is_empty() { FOCUS_RING } else { BAR_BORDER };
            framed(&mut ui.under, r, TRAY_R * s, TRAY_FILL, ring, ui.hair);
            let mut x = x + TRAY_PAD * s;
            if *header {
                let hw = bar.header_w(ui, *kind);
                let h = Rect::new(x, cy - TAB_H * s / 2.0, hw, TAB_H * s);
                if ui.hover == Hit::Group(*kind) {
                    quad(&mut ui.under, h, TAB_R * s, white(0.06));
                }
                group_mark(ui, *kind, h.x + HEAD_PAD * s, cy, bar.groups[kind.index()].len());
                ui.hits.push((h, Hit::Group(*kind)));
                x += hw + TRAY_GAP * s;
            }
            for &(i, tw) in tabs {
                draw_tab(ui, st, i, Rect::new(x, cy - TAB_H * s / 2.0, tw, TAB_H * s), true, true);
                x += tw + TRAY_GAP * s;
            }
            if let Some((hidden, target)) = more {
                more_label(ui, x - TRAY_GAP * s, cy, *hidden, *target);
            }
        }
        Part::Chip { kind, title, chevron } => {
            let r = Rect::new(x, cy - TRAY_H * s / 2.0, w, TRAY_H * s);
            let hov = ui.hover == Hit::Group(*kind);
            framed(&mut ui.under, r, TRAY_R * s, if hov { rgb(0x23262F, 0.95) } else { TRAY_FILL }, BAR_BORDER, ui.hair);
            let pad = if *chevron { CHIP_PAD } else { CHIP_PAD_TIGHT };
            let mut tx = group_mark(ui, *kind, x + pad * s, cy, bar.groups[kind.index()].len());
            if let Some((i, tw)) = title {
                tx += CHIP_GAP * s;
                let color = if hov { TEXT } else { TAB_TEXT };
                let text = ellipsize(ui, &st.tabs[*i].title, Font::Mono, TITLE_SIZE * s, *tw);
                label(&mut ui.under, tx, cy, text, (Font::Mono, TITLE_SIZE * s, color), Some(*tw));
                tx += tw;
            }
            if *chevron {
                let c = if hov { BRIGHT } else { BAR_MUTED };
                chevron_icon(&mut ui.under, tx + CHIP_GAP * s, cy, s, c);
            }
            ui.hits.push((r, Hit::Group(*kind)));
        }
        Part::Plus(kind) => {
            let r = Rect::new(x, cy - w / 2.0, w, w);
            let hit = match kind {
                Kind::Session => Hit::NewTab,
                Kind::File => Hit::NewFile,
            };
            let hov = ui.hover == hit;
            if hov {
                quad(&mut ui.under, r, 8.0 * s, white(0.08));
            }
            let c = if hov { BRIGHT } else { DIM };
            let (mx, arm) = (r.x + w / 2.0, 4.5 * s);
            quad(&mut ui.under, Rect::new(mx - arm, cy - 0.75 * s, 2.0 * arm, 1.5 * s), 0.75 * s, c);
            quad(&mut ui.under, Rect::new(mx - 0.75 * s, cy - arm, 1.5 * s, 2.0 * arm), 0.75 * s, c);
            ui.hits.push((r, hit));
        }
        Part::Rule => {
            let r = Rect::new(x + RULE_MARGIN * s, cy - RULE_H * s / 2.0, ui.hair, RULE_H * s);
            quad(&mut ui.under, r, 0.0, BAR_RULE);
        }
        Part::Alone { tab, w, close, tag, more } => {
            draw_tab(ui, st, *tab, Rect::new(x, cy - TAB_H * s / 2.0, *w, TAB_H * s), *close, *tag);
            if let Some((hidden, target)) = more {
                more_label(ui, x + w, cy, *hidden, *target);
            }
        }
    }
}

/// A group's icon and count from `x`, in its colour; returns where they end.
fn group_mark(ui: &mut Ui, kind: Kind, x: f32, cy: f32, count: usize) -> f32 {
    let s = ui.s;
    let c = group_color(kind);
    match kind {
        Kind::Session => prompt_icon(&mut ui.under, x, cy, s, c),
        Kind::File => file_icon(&mut ui.under, x, cy, s, c),
    }
    let count = count.to_string();
    let size = HEAD_SIZE * s;
    let tx = x + (ICON + HEAD_GAP) * s;
    let w = ui.width(&count, Font::MonoBold, size);
    label(&mut ui.under, tx, cy, count, (Font::MonoBold, size, c), None);
    tx + w
}

/// "+N" from `x` (its gap before it included): N tabs left out.
fn more_label(ui: &mut Ui, x: f32, cy: f32, hidden: usize, target: usize) {
    let s = ui.s;
    let text = format!("+{hidden}");
    let size = MORE_SIZE * s;
    let tw = ui.width(&text, Font::Mono, size);
    let r = Rect::new(x + TRAY_GAP * s, cy - TAB_H * s / 2.0, tw + 2.0 * MORE_PAD * s, TAB_H * s);
    let hit = Hit::TabsMore(target);
    let hov = ui.hover == hit;
    if hov {
        quad(&mut ui.under, r, TAB_R * s, white(0.06));
    }
    label(&mut ui.under, r.x + MORE_PAD * s, cy, text, (Font::Mono, size, if hov { BRIGHT } else { BAR_MUTED }), None);
    ui.hits.push((r, hit));
}

/// One tab in `pill`: a session's status dot or a file's type tag (unless
/// `with_tag` is false), the title, the close button (or a file's unsaved
/// dot in its place) unless `with_close` is false.
fn draw_tab(ui: &mut Ui, st: &UiState, i: usize, pill: Rect, with_close: bool, with_tag: bool) {
    let s = ui.s;
    let tab = &st.tabs[i];
    let cy = pill.y + pill.h / 2.0;
    let hovered = matches!(ui.hover, Hit::Tab(j) | Hit::TabClose(j) if j == i);
    if tab.active {
        let fill = if hovered { TAB_ACTIVE_HOVER } else { TAB_ACTIVE };
        framed(&mut ui.under, pill, TAB_R * s, fill, TAB_RING, ui.hair);
    } else if hovered {
        quad(&mut ui.under, pill, TAB_R * s, white(0.05));
    }
    ui.hits.push((pill, Hit::Tab(i)));
    let mut tx = pill.x + PAD_L * s;
    let font = match tab.kind {
        Kind::Session => {
            let c = if tab.failed { ORANGE } else { BAR_MINT };
            let a = if st.window_focused || !tab.active { 1.0 } else { 0.55 };
            let c = [c[0], c[1], c[2], c[3] * a];
            quad(&mut ui.under, Rect::new(tx, cy - DOT * s / 2.0, DOT * s, DOT * s), DOT * s / 2.0, c);
            tx += (DOT + DOT_GAP) * s;
            Font::Mono
        }
        Kind::File if !with_tag => Font::UiMedium,
        Kind::File => {
            let size = TAG_SIZE * s;
            let w = ui.width(&tab.tag, Font::MonoBold, size);
            let color = tag_color(&tab.tag);
            if tab.previewing {
                // A preview: the tag on a pill of its colour.
                let pill = Rect::new(tx - 3.0 * s, cy - 8.0 * s, w + 6.0 * s, 16.0 * s);
                quad(&mut ui.under, pill, 4.0 * s, [color[0], color[1], color[2], 0.22]);
            }
            label(&mut ui.under, tx, cy, tab.tag.as_str(), (Font::MonoBold, size, color), None);
            tx += w + TAG_GAP * s;
            Font::UiMedium
        }
    };
    let close = Rect::new(pill.x + pill.w - (PAD_R + CLOSE) * s, cy - CLOSE * s / 2.0, CLOSE * s, CLOSE * s);
    let end = if with_close { close.x - TEXT_GAP * s } else { pill.x + pill.w - PAD_R * s };
    let text_w = (end - tx).max(0.0);
    if let Some(edit) = &tab.edit {
        let field = Rect::new(tx - 5.0 * s, cy - 11.0 * s, text_w + 10.0 * s, 22.0 * s);
        tab_field(ui, edit, field, TITLE_SIZE * s);
        return;
    }
    let color = match (tab.active, st.window_focused, hovered) {
        (true, true, _) => TAB_BRIGHT,
        (true, false, _) => DIM,
        (false, _, true) => TEXT,
        (false, _, false) => TAB_TEXT,
    };
    let size = TITLE_SIZE * s;
    let title = ellipsize(ui, &tab.title, font, size, text_w);
    label(&mut ui.under, tx, cy, title, (font, size, color), Some(text_w));
    if !with_close {
        return;
    }
    let on = ui.hover == Hit::TabClose(i);
    if tab.kind == Kind::File && tab.modified && !hovered {
        let d = DOT * s;
        quad(&mut ui.under, Rect::new(close.x + (close.w - d) / 2.0, cy - d / 2.0, d, d), d / 2.0, BAR_TEXT);
    } else if tab.active || hovered {
        if on {
            quad(&mut ui.under, close, 5.0 * s, white(0.12));
        }
        close_icon(&mut ui.under, close, s, if on { BRIGHT } else { BAR_MUTED });
    }
    ui.hits.push((close, Hit::TabClose(i)));
}

/// A stroke from `a` to `b`, `w` thick: one quad when it is level or
/// upright, else small round squares stepped along it.
fn stroke(out: &mut Vec<Prim>, a: (f32, f32), b: (f32, f32), w: f32, c: Rgba) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    if dx.abs() < 0.01 || dy.abs() < 0.01 {
        let r = Rect::new(a.0.min(b.0) - w / 2.0, a.1.min(b.1) - w / 2.0, dx.abs() + w, dy.abs() + w);
        quad(out, r, w / 2.0, c);
        return;
    }
    let steps = ((dx.hypot(dy) / (w * 0.4)).ceil() as usize).max(2);
    for k in 0..=steps {
        let t = k as f32 / steps as f32;
        let (x, y) = (a.0 + dx * t, a.1 + dy * t);
        quad(out, Rect::new(x - w / 2.0, y - w / 2.0, w, w), w / 2.0, c);
    }
}

/// The sessions' icon, a prompt: the design's 24-unit path "M5 7l5 5-5 5
/// M12 18h7" in an `ICON` square from `x`.
fn prompt_icon(out: &mut Vec<Prim>, x: f32, cy: f32, s: f32, c: Rgba) {
    let u = ICON * s / 24.0;
    let p = |px: f32, py: f32| (x + px * u, cy + (py - 12.0) * u);
    let w = 2.2 * u;
    stroke(out, p(5.0, 7.0), p(10.0, 12.0), w, c);
    stroke(out, p(10.0, 12.0), p(5.0, 17.0), w, c);
    stroke(out, p(12.0, 18.0), p(19.0, 18.0), w, c);
}

/// The files' icon, a page with its corner turned: the design's frame
/// with the fold's two edges inside its top right corner (quads cannot cut
/// the corner off).
fn file_icon(out: &mut Vec<Prim>, x: f32, cy: f32, s: f32, c: Rgba) {
    let u = ICON * s / 24.0;
    let p = |px: f32, py: f32| (x + px * u, cy + (py - 12.0) * u);
    let w = 2.0 * u;
    let (a, b) = (p(5.0, 3.0), p(19.0, 21.0));
    framed(out, Rect::new(a.0, a.1, b.0 - a.0, b.1 - a.1), 2.0 * u, NONE, c, w);
    stroke(out, p(14.0, 3.0), p(14.0, 8.0), w, c);
    stroke(out, p(14.0, 8.0), p(19.0, 8.0), w, c);
}

/// A small "›" from `x`: the design's "M9 6l6 6-6 6" in a `CHEVRON` box.
fn chevron_icon(out: &mut Vec<Prim>, x: f32, cy: f32, s: f32, c: Rgba) {
    let u = CHEVRON * s / 12.0;
    let p = |px: f32, py: f32| (x + (px - 9.0) * u, cy + (py - 12.0) * u);
    stroke(out, p(9.0, 6.0), p(15.0, 12.0), 1.4 * s, c);
    stroke(out, p(15.0, 12.0), p(9.0, 18.0), 1.4 * s, c);
}
