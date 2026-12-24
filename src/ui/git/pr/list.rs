use super::*;

// The list ------------------------------------------------------------------

/// Draw line `l` of the list in `r`.
pub(in crate::ui) fn draw_line(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, l: &Line, selected: bool, hover: bool) {
    match l {
        Line::Head(h) => head(ui, out, r, h),
        Line::Row(row) => pr_row(ui, out, r, row, selected, hover),
        Line::Attention(a) => attention(ui, out, r, a, selected, hover),
        Line::More(t) => {
            let s = ui.s;
            let cy = r.y + r.h / 2.0;
            let x = r.x + PAD * s;
            icon(out, Icon::Clock, x, cy - 7.0 * s, 14.0 * s, DIM);
            text_cut(ui, out, x + 22.0 * s, cy, t, (Font::Ui, 12.5 * s, DIM), r.x + r.w - x - 22.0 * s);
        }
    }
}

const FILTER_H: f32 = 28.0;
const FILTER_SIZE: f32 = 12.5;
const FILTER_GAP: f32 = 6.0;

/// How the filter chips are drawn: with their counts, with their keys
/// (only beside a count, so a lone keycap is not read as one), with
/// their short labels, with less room inside them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ChipFit {
    pub(super) count: bool,
    pub(super) key: bool,
    pub(super) short: bool,
    pub(super) tight: bool,
}

/// From the fullest to the barest: the keys go first, then the long
/// labels ("Review requested" is "Review"), then room inside the chips,
/// and the counts (what a chip is for) only last. The last scrolls to the
/// chosen chip when even it is too wide.
pub(super) const CHIP_FITS: [ChipFit; 5] = [
    ChipFit { count: true, key: true, short: false, tight: false },
    ChipFit { count: true, key: false, short: false, tight: false },
    ChipFit { count: true, key: false, short: true, tight: false },
    ChipFit { count: true, key: false, short: true, tight: true },
    ChipFit { count: false, key: false, short: true, tight: true },
];

impl ChipFit {
    /// Room at each end of a chip, and between its label and its count.
    fn pads(self) -> (f32, f32) {
        if self.tight { (8.0, 4.0) } else { (11.0, 6.0) }
    }
}

impl FilterChip {
    fn label_for(&self, fit: ChipFit) -> &str {
        if fit.short && !self.short.is_empty() { &self.short } else { &self.label }
    }

    fn count_for(&self, fit: ChipFit) -> Option<u32> {
        self.count.filter(|_| fit.count)
    }

    fn key_for(&self, fit: ChipFit) -> Option<&str> {
        (fit.key && self.count_for(fit).is_some() && !self.key.is_empty()).then_some(self.key.as_str())
    }
}

/// Width of a filter chip drawn as `fit` says.
fn filter_width(ui: &mut Ui, c: &FilterChip, fit: ChipFit) -> f32 {
    let s = ui.s;
    let (pad, inner) = fit.pads();
    let mut w = pad * s + ui.width(c.label_for(fit), Font::UiMedium, FILTER_SIZE * s) + pad * s;
    if let Some(n) = c.count_for(fit) {
        w += widgets::counter_width(ui, &n.to_string()) + inner * s;
    }
    if let Some(k) = c.key_for(fit) {
        w += widgets::keycap_width(ui, k) + inner * s;
    }
    w
}

/// The fullest way the chips `chips` fit in `room` (`CHIP_FITS`), with
/// their widths; else the barest.
pub(super) fn chip_fit(ui: &mut Ui, chips: &[FilterChip], room: f32) -> (ChipFit, Vec<f32>) {
    let gap = FILTER_GAP * ui.s;
    let mut out = (CHIP_FITS[CHIP_FITS.len() - 1], Vec::new());
    for f in CHIP_FITS {
        let widths: Vec<f32> = chips.iter().map(|c| filter_width(ui, c, f)).collect();
        let fits = widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32 <= room + 0.01;
        out = (f, widths);
        if fits {
            break;
        }
    }
    out
}

/// The filter chips, then the line under them. Keys go first when the
/// chips are too wide, then long labels, then counts (what a chip is
/// for, kept the longest); past that the row starts at a chip that leaves
/// the chosen one in view.
fn head(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, h: &Head) {
    let (s, hair) = (ui.s, ui.hair);
    let cy = r.y + FILTER_H * s / 2.0;
    let right = r.x + r.w;
    let gap = FILTER_GAP * s;
    let (fit, widths) = chip_fit(ui, &h.chips, r.w);
    let (pad, inner) = fit.pads();
    let first = chips_from(&widths, h.chips.iter().position(|c| c.selected), r.w, gap);
    let mut x = r.x;
    for (c, &w) in h.chips.iter().zip(&widths).skip(first) {
        if x + w > right + 0.01 {
            break;
        }
        let hit = Hit::GitAction(c.action);
        let rect = Rect::new(x, cy - FILTER_H * s / 2.0, w, FILTER_H * s);
        let (fill, border, color, nc) = if c.selected {
            (SELECTED, SELECTED_BORDER, MINT, MINT)
        } else {
            (if ui.hover == hit { HOVER } else { NONE }, BORDER, TEXT_2, DIM)
        };
        framed(out, rect, FILTER_H * s / 2.0, fill, border, hair);
        let mut at = x + pad * s;
        let label = c.label_for(fit);
        text(out, at, cy, label, (Font::UiMedium, FILTER_SIZE * s, color), None);
        at += ui.width(label, Font::UiMedium, FILTER_SIZE * s) + inner * s;
        // The count on its own counter pill.
        if let Some(n) = c.count_for(fit) {
            at += widgets::counter(ui, out, at, cy, &n.to_string(), nc) + inner * s;
        }
        if let Some(k) = c.key_for(fit) {
            widgets::keycap(ui, out, at, cy, k, DIM);
        }
        ui.hits.push((rect, hit));
        x += w + gap;
    }
    let my = r.y + (FILTER_H + 8.0 + 9.0) * s;
    let x = r.x + PAD * s;
    let size = 12.0 * s;
    // The sort button at the line's right; the line keeps what is left.
    let mut end = right - PAD * s;
    if let Some(b) = &h.sort {
        let bw = widgets::button_width(ui, &b.button, widgets::ButtonSize::Toolbar);
        if bw < r.w / 2.0 {
            let hit = Hit::GitAction(b.action);
            let on = ui.hover == hit;
            let br = widgets::button(ui, out, right - bw, my, &b.button, widgets::ButtonSize::Toolbar, on);
            ui.hits.push((br, hit));
            end = br.x - 8.0 * s;
        }
    }
    let mut at = x;
    for sp in &h.meta {
        let room = end - at;
        if room <= 4.0 * s {
            break;
        }
        let font = if sp.mono { Font::Mono } else { Font::Ui };
        at += text_cut(ui, out, at, my, &sp.text, (font, size, tone(sp.tone)), room);
    }
}

/// The first of chips `widths` wide to draw in `room` so that the chosen
/// one is whole: 0 when it fits from the start, else the fewest chips
/// left out before it.
pub(super) fn chips_from(widths: &[f32], chosen: Option<usize>, room: f32, gap: f32) -> usize {
    let Some(c) = chosen.filter(|&c| c < widths.len()) else { return 0 };
    let mut first = 0;
    while first < c && widths[first..=c].iter().sum::<f32>() + gap * (c - first) as f32 > room + 0.01 {
        first += 1;
    }
    first
}

/// The dashed "Draft" chip after a draft's title.
fn draft_chip() -> ChipView {
    ChipView { text: "Draft".into(), style: ChipStyle::Dashed, tone: Tone::Dim, ..ChipView::default() }
}

/// A right-hand column of a row, `w` wide from `x`: its icon, then its
/// text cut to the column.
fn cell(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, c: &Cell, (icon_size, w): (f32, f32), dim: Rgba) {
    let s = ui.s;
    let color = if c.tone == Tone::Dim { dim } else { tone(c.tone) };
    let mut at = x;
    if let Some(i) = c.icon {
        icon(out, i, at, cy - icon_size * s / 2.0, icon_size * s, color);
        at += (icon_size + 4.0) * s;
    }
    let font = if c.mono { Font::Mono } else { Font::Ui };
    if x + w - at > 4.0 * s {
        text_cut(ui, out, at, cy, &c.text, (font, 12.0 * s, color), x + w - at);
    }
}

/// A pull request: state icon, title, draft chip, number and age; under
/// the title its author, branches, size, checks, review and comments.
fn pr_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, row: &Row, selected: bool, hover: bool) {
    let s = ui.s;
    row_fill(ui, out, r, selected, hover);
    let dim = dim_on(selected, hover);
    let x = r.x + PAD * s;
    let right = r.x + r.w - PAD * s;
    let (cy1, cy2) = (r.y + r.h / 2.0 - 10.5 * s, r.y + r.h / 2.0 + 10.5 * s);
    icon(out, row.icon, x, cy1 - 8.0 * s, 16.0 * s, tone(row.tone));
    let tx = x + 24.0 * s;
    // The first line: age in its column, then the title and what follows it.
    let mut end = right;
    if !row.age.is_empty() {
        let w = ui.width(&row.age, Font::Ui, 12.0 * s);
        if right - w > tx {
            text(out, right - w, cy1, row.age.clone(), (Font::Ui, 12.0 * s, dim), None);
        }
        end = right - w.max(26.0 * s) - 8.0 * s;
    }
    let chip = draft_chip();
    let draft_w = if row.draft { chip_width(ui, &chip) + 8.0 * s } else { 0.0 };
    let number_w = if row.number.is_empty() { 0.0 } else { ui.width(&row.number, Font::Mono, 12.0 * s) + 8.0 * s };
    let room = (end - tx - draft_w - number_w).max(0.0);
    let mut at = tx + text_cut(ui, out, tx, cy1, &row.title, (Font::UiMedium, 13.5 * s, TEXT), room);
    if row.draft && at + draft_w <= end {
        widgets::chip(ui, out, at + 8.0 * s, cy1, &chip);
        at += draft_w;
    }
    if number_w > 0.0 && at + number_w <= end + 0.01 {
        text(out, at + 8.0 * s, cy1, row.number.clone(), (Font::Mono, 12.0 * s, dim), None);
    }
    // The second line: fixed columns from the right, while they fit.
    let left = tx + 16.0 * s + GAP * s;
    let mut end = right;
    let fits = |w: f32, end: &mut f32| {
        if *end - w < left {
            return None;
        }
        *end -= w;
        let at = *end;
        *end -= GAP * s;
        Some(at)
    };
    // The comments column keeps its place when a row has none, so the
    // columns line up from row to row.
    match &row.comments {
        Some(c) => {
            if let Some(at) = fits(COMMENTS_W * s, &mut end) {
                cell(ui, out, at, cy2, c, (13.0, COMMENTS_W * s), dim);
            }
        }
        None if row.comments_column => {
            fits(COMMENTS_W * s, &mut end);
        }
        None => {}
    }
    let mut columns = true;
    match fits(REVIEW_W * s, &mut end) {
        Some(at) => cell(ui, out, at, cy2, &row.review, (14.0, REVIEW_W * s), dim),
        None => columns = false,
    }
    if columns {
        match fits(CHECKS_W * s, &mut end) {
            Some(at) => cell(ui, out, at, cy2, &row.checks, (14.0, CHECKS_W * s), dim),
            None => columns = false,
        }
    }
    if columns && let Some(f) = &row.files {
        let w = ui.width(f, Font::Mono, 12.0 * s);
        if let Some(at) = fits(w, &mut end) {
            text(out, at, cy2, f.clone(), (Font::Mono, 12.0 * s, dim), None);
        }
    }
    let mut at = tx;
    if end - at >= 16.0 * s {
        at += widgets::avatar(ui, out, at, cy2, &row.avatar) + GAP * s;
    }
    if let Some(a) = &row.author
        && end - at > 8.0 * s
    {
        at += text_cut(ui, out, at, cy2, a, (Font::Ui, 12.0 * s, TEXT_2), (end - at).min(AUTHOR_W * s)) + GAP * s;
    }
    if end - at > 8.0 * s {
        // The head cut in the middle (both ends of a branch name tell it
        // apart), about half of each side kept; "→ base" after it whole.
        let size = 12.0 * s;
        let bw = if row.base.is_empty() { 0.0 } else { ui.width(&row.base, Font::Mono, size) + ui.width(" ", Font::Mono, size) };
        let head_room = if bw > 0.0 && end - at - bw >= 48.0 * s { end - at - bw } else { end - at };
        let b = widgets::cut_middle(ui, &row.branches, Font::Mono, size, head_room);
        let hw = ui.width(&b, Font::Mono, size);
        text(out, at, cy2, b, (Font::Mono, size, dim), None);
        if bw > 0.0 && at + hw + bw <= end + 0.5 {
            text(out, at + hw + ui.width(" ", Font::Mono, size), cy2, row.base.clone(), (Font::Mono, size, dim), None);
        }
    }
}

/// A row of "Needs your attention": icon, title and number, age; under
/// them the author and the reason's chip.
fn attention(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, a: &AttentionRow, selected: bool, hover: bool) {
    let s = ui.s;
    row_fill(ui, out, r, selected, hover);
    let x = r.x + PAD * s;
    let right = r.x + r.w - PAD * s;
    let (cy1, cy2) = (r.y + r.h / 2.0 - 10.0 * s, r.y + r.h / 2.0 + 10.0 * s);
    icon(out, a.icon, x, cy1 - 8.0 * s, 16.0 * s, tone(a.tone));
    let tx = x + 24.0 * s;
    let dim = if selected { DIM_SELECTED } else { DIM };
    let mut end = right;
    if !a.age.is_empty() {
        let w = ui.width(&a.age, Font::Ui, 12.0 * s);
        if right - w > tx {
            text(out, right - w, cy1, a.age.clone(), (Font::Ui, 12.0 * s, dim), None);
        }
        end = right - w.max(26.0 * s) - 8.0 * s;
    }
    let number_w = if a.number.is_empty() { 0.0 } else { ui.width(&a.number, Font::Mono, 12.0 * s) + 8.0 * s };
    let tw = text_cut(ui, out, tx, cy1, &a.title, (Font::UiMedium, 13.0 * s, TEXT), (end - tx - number_w).max(0.0));
    if number_w > 0.0 && tx + tw + number_w <= end + 0.01 {
        let c = if selected { DIM_SELECTED } else { DIM_RAISED };
        text(out, tx + tw + 8.0 * s, cy1, a.number.clone(), (Font::Mono, 12.0 * s, c), None);
    }
    let mut at = tx;
    if right - at >= 16.0 * s {
        at += widgets::avatar(ui, out, at, cy2, &a.avatar) + 8.0 * s;
    }
    let cw = if a.reason.text.is_empty() { 0.0 } else { chip_width(ui, &a.reason) };
    let room = right - at - if cw > 0.0 { cw + 8.0 * s } else { 0.0 };
    if room > 8.0 * s {
        at += text_cut(ui, out, at, cy2, &a.author, (Font::Ui, 12.0 * s, TEXT_2), room.min(AUTHOR_W * s)) + 8.0 * s;
    }
    if cw > 0.0 && at + cw <= right + 0.01 {
        chip(ui, out, at, cy2, &a.reason);
    }
}
