//! The sidebar's drawing: a darker wash on the left of the content area
//! with a hairline at its right edge, the root's name, and the rows of the
//! tree in view. Only the rows in view are given, so a huge directory costs
//! no more than a small one.

use super::{
    BAR_MINT, BRIGHT, DIM, Hit, LABEL, MUTED, NONE, ORANGE, Prim, Rect, Rgba, STATUS, TEXT, Ui, UiState,
    VIOLET, BLUE, MINT, content_rect, ellipsize, framed, label, mint, quad, white,
};
use crate::scene::{Font, rgb};

/// The sidebar as `ui` draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct SidebarView {
    /// Width in physical pixels.
    pub width: f32,
    /// The root's name.
    pub root: String,
    /// The rows in view, the first being row `first` of `total`.
    pub rows: Vec<SidebarRow>,
    pub first: usize,
    pub total: usize,
    /// Keys go to the tree.
    pub focused: bool,
    /// The root is still being read.
    pub loading: bool,
    /// The inline field, drawn on the row marked `edit`.
    pub field: Option<FieldView>,
    /// The right-click menu, drawn over everything.
    pub menu: Option<super::MenuView>,
    /// A short message at the bottom: why something failed.
    pub note: Option<String>,
}

/// The inline field that names a new or renamed entry.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldView {
    /// The text, with any IME composition in it.
    pub text: String,
    /// Byte offset of the caret in `text`.
    pub caret: usize,
    /// Byte ranges in `text` of the selection and of the composition.
    pub selection: Option<(usize, usize)>,
    pub preedit: Option<(usize, usize)>,
    /// Why the name was refused, shown under the field.
    pub error: Option<String>,
    /// It names a folder.
    pub dir: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SidebarRow {
    /// Index in the whole tree.
    pub index: usize,
    pub name: String,
    pub depth: u16,
    pub dir: bool,
    pub expanded: bool,
    pub loading: bool,
    pub selected: bool,
    /// The file open in the focused pane's editor.
    pub current: bool,
    pub tint: Tint,
    /// The inline field is on this row (a new entry's row has no index).
    pub edit: bool,
}

/// Git state of a row's file, or of what is inside a directory.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tint {
    #[default]
    None,
    Modified,
    Added,
}

const HEADER_H: f32 = 38.0;
const ROW_H: f32 = 24.0;
/// Below the last row.
const FOOT: f32 = 8.0;
const INDENT: f32 = 14.0;
/// Between the sidebar's edge and a row's highlight, and inside it.
const INSET: f32 = 8.0;
const NAME_SIZE: f32 = 12.5;
const YELLOW: Rgba = rgb(0xF0C674, 1.0);
/// Refusals and failures, as the menu's Move to Trash.
const ERROR: Rgba = rgb(0xFF8A7A, 1.0);

/// The panes' area: `content` (see `content_rect`) without the sidebar's
/// `sidebar` pixels on the left.
pub fn panes_rect(content: Rect, sidebar: f32) -> Rect {
    let w = sidebar.clamp(0.0, content.w);
    Rect::new(content.x + w, content.y, content.w - w, content.h)
}

/// Rows the sidebar shows in a window of this height (physical pixels).
pub fn sidebar_rows(height: f32, scale: f32) -> usize {
    let s = scale.max(0.1);
    let c = content_rect(0.0, height, s);
    ((c.h - (HEADER_H + FOOT) * s) / (ROW_H * s)).floor().max(0.0) as usize
}

/// Height of one sidebar row in physical pixels.
pub fn sidebar_row_height(scale: f32) -> f32 {
    ROW_H * scale.max(0.1)
}

/// The title bar button's 16px icon: a window frame with a panel on the
/// left, filled while the sidebar shows.
pub(super) fn icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba, open: bool) {
    let (x, y) = (r.x + 7.0 * s, r.y + 7.0 * s);
    let frame = Rect::new(x + 1.3 * s, y + 1.8 * s, 13.4 * s, 12.4 * s);
    if open {
        quad(out, Rect::new(frame.x, frame.y, 5.2 * s, frame.h), 2.7 * s, c);
    }
    framed(out, frame, 2.7 * s, NONE, c, 1.4 * s);
    quad(out, Rect::new(x + 5.8 * s, y + 2.5 * s, 1.4 * s, 11.0 * s), 0.0, c);
}

pub(super) fn draw(ui: &mut Ui, st: &UiState, v: &SidebarView) {
    let (s, hair) = (ui.s, ui.hair);
    let c = content_rect(st.width, st.height, s);
    let area = Rect::new(c.x, c.y, v.width.min(c.w), c.h);
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    // A darker wash than the panes', like the title bar's, and a hairline
    // between it and the panes.
    quad(&mut ui.under, area, 0.0, rgb(0x060912, 0.24));
    quad(&mut ui.under, area, 0.0, white(0.02));
    let edge_hover = ui.hover == Hit::SidebarEdge;
    let line = if edge_hover { mint(0.55) } else { white(0.08) };
    let lw = if edge_hover { 2.0 * hair } else { hair };
    quad(&mut ui.under, Rect::new(area.x + area.w - lw, area.y, lw, area.h), 0.0, line);
    ui.hits.push((area, Hit::Sidebar));

    // Header: the root's name.
    let hcy = area.y + HEADER_H * s / 2.0;
    let x0 = area.x + (INSET + 8.0) * s;
    let room = area.x + area.w - 16.0 * s - x0;
    let size = 11.0 * s;
    let title = ellipsize(ui, &v.root.to_uppercase(), Font::UiBold, size, room);
    let color = if v.focused { TEXT } else { DIM };
    label(&mut ui.under, x0, hcy, title, (Font::UiBold, size, color), Some(room));

    let top = area.y + HEADER_H * s;
    let row_h = ROW_H * s;
    let shown = ((area.h - (HEADER_H + FOOT) * s) / row_h).floor().max(0.0) as usize;
    if v.rows.is_empty() {
        let text = if v.loading { "Reading…" } else if v.root.is_empty() { "No directory" } else { "Empty" };
        label(&mut ui.under, x0, top + row_h / 2.0, text, (Font::Ui, 12.0 * s, MUTED), Some(room));
    }
    let rw = (area.w - 2.0 * INSET * s - hair).max(0.0);
    for (k, row) in v.rows.iter().take(shown).enumerate() {
        let r = Rect::new(area.x + INSET * s, top + k as f32 * row_h, rw, row_h);
        match v.field.as_ref().filter(|_| row.edit) {
            Some(f) => field_row(ui, r, row, f, area),
            None => draw_row(ui, r, row, v.focused),
        }
    }
    if let Some(note) = &v.note {
        draw_note(ui, area, note);
    }

    // A thin scroll thumb when not everything fits.
    if v.total > shown && shown > 0 {
        let track = Rect::new(area.x + area.w - 5.0 * s, top, 3.0 * s, shown as f32 * row_h);
        let h = (track.h * shown as f32 / v.total as f32).max(18.0 * s).min(track.h);
        let room = v.total - shown;
        let y = track.y + (track.h - h) * (v.first.min(room) as f32 / room as f32);
        quad(&mut ui.under, Rect::new(track.x, y, track.w, h), track.w / 2.0, white(0.14));
    }

    // Grabbed a little inside the hairline, on top of the rows; not on the
    // panes' side, where it would take clicks from their first column.
    let grab = 6.0 * s;
    ui.hits.push((Rect::new(area.x + area.w - grab, area.y, grab + 0.5, area.h), Hit::SidebarEdge));
}

fn draw_row(ui: &mut Ui, r: Rect, row: &SidebarRow, focused: bool) {
    let (s, hair) = (ui.s, ui.hair);
    let hit = Hit::SidebarRow(row.index);
    if row.selected && focused {
        framed(&mut ui.under, r, 6.0 * s, mint(0.14), mint(0.34), hair);
    } else if row.selected {
        quad(&mut ui.under, r, 6.0 * s, white(0.08));
    } else if ui.hover == hit {
        quad(&mut ui.under, r, 6.0 * s, white(0.05));
    }
    ui.hits.push((r, hit));
    let cy = r.y + r.h / 2.0;
    let base = r.x + 8.0 * s;
    // Indent guides, under each ancestor's chevron.
    for d in 0..row.depth {
        let gx = (base + (d as f32 * INDENT + 5.0) * s).round();
        quad(&mut ui.under, Rect::new(gx, r.y, hair, r.h), 0.0, white(0.07));
    }
    let mx = base + (row.depth as f32 * INDENT + 5.0) * s;
    if row.current {
        quad(&mut ui.under, Rect::new(r.x, cy - 7.0 * s, 2.0 * s, 14.0 * s), s, MINT);
    }
    if row.dir {
        let c = if row.selected || ui.hover == hit { LABEL } else { MUTED };
        chevron(&mut ui.under, mx, cy, s, row.expanded, c);
    } else {
        let d = 6.0 * s;
        let (dot, alpha) = file_color(&row.name);
        quad(&mut ui.under, Rect::new(mx - d / 2.0, cy - d / 2.0, d, d), d / 2.0, [dot[0], dot[1], dot[2], alpha]);
    }
    let tx = mx + 11.0 * s;
    let max = r.x + r.w - 6.0 * s - tx;
    if max <= 0.0 {
        return;
    }
    let color = match row.tint {
        Tint::Modified => YELLOW,
        Tint::Added => BAR_MINT,
        Tint::None if row.current || (row.selected && focused) => BRIGHT,
        Tint::None if row.dir => TEXT,
        Tint::None => STATUS,
    };
    let font = if row.current { Font::UiMedium } else { Font::Ui };
    let size = NAME_SIZE * s;
    let name = ellipsize(ui, &row.name, font, size, max);
    label(&mut ui.under, tx, cy, name, (font, size, color), Some(max));
}

/// Where a row's name starts, from the row's left edge `x`.
fn name_x(x: f32, depth: u16, s: f32) -> f32 {
    x + 8.0 * s + (depth as f32 * INDENT + 5.0) * s + 11.0 * s
}

/// The row of the inline field: the row's marks, then the field where
/// the name goes, the reason a name was refused under it.
fn field_row(ui: &mut Ui, r: Rect, row: &SidebarRow, f: &FieldView, area: Rect) {
    let (s, hair) = (ui.s, ui.hair);
    ui.hits.push((r, Hit::SidebarField));
    let cy = r.y + r.h / 2.0;
    let base = r.x + 8.0 * s;
    // The field where the name starts, but never narrower than FIELD_MIN
    // (or the sidebar): on deep rows it slides left over the indent.
    let right = r.x + r.w - 2.0 * s;
    let least = (FIELD_MIN * s).min(right - (r.x + 2.0 * s)).max(0.0);
    let fx = (name_x(r.x, row.depth, s) - 4.0 * s).min(right - least).max(r.x);
    for d in 0..row.depth {
        let gx = (base + (d as f32 * INDENT + 5.0) * s).round();
        if gx + hair <= fx - 2.0 * s {
            quad(&mut ui.under, Rect::new(gx, r.y, hair, r.h), 0.0, white(0.07));
        }
    }
    let mx = base + (row.depth as f32 * INDENT + 5.0) * s;
    if mx + 4.0 * s <= fx {
        if f.dir {
            chevron(&mut ui.under, mx, cy, s, false, LABEL);
        } else {
            let d = 6.0 * s;
            quad(&mut ui.under, Rect::new(mx - d / 2.0, cy - d / 2.0, d, d), d / 2.0, [LABEL[0], LABEL[1], LABEL[2], 0.55]);
        }
    }
    let field = Rect::new(fx, r.y + 2.0 * s, (right - fx).max(0.0), r.h - 4.0 * s);
    framed(&mut ui.under, field, 5.0 * s, rgb(0x0B0F19, 0.7), mint(0.55), hair);
    let size = NAME_SIZE * s;
    let room = (field.w - 8.0 * s).max(0.0);
    let x0 = (field.x + 4.0 * s).min(field.x + field.w);
    let caret = f.caret.min(f.text.len());
    // Whole characters go from the front until the caret fits.
    let start = scroll_start(&f.text, caret, |t| ui.width(t, Font::Ui, size) <= room - 2.0 * s);
    let x_of = |ui: &mut Ui, at: usize| x0 + ui.width(&f.text[start..at.clamp(start, f.text.len())], Font::Ui, size).min(room);
    if let Some((a, b)) = f.selection.filter(|&(a, b)| a < b && b <= f.text.len()) {
        let (xa, xb) = (x_of(ui, a), x_of(ui, b));
        quad(&mut ui.under, Rect::new(xa, cy - 7.5 * s, (xb - xa).max(0.0), 15.0 * s), 2.0 * s, mint(0.32));
    }
    if let Some((a, b)) = f.preedit.filter(|&(a, b)| a <= b && b <= f.text.len()) {
        let (xa, xb) = (x_of(ui, a), x_of(ui, b));
        quad(&mut ui.under, Rect::new(xa, cy + 7.0 * s, (xb - xa).max(0.0), 1.0 * s), 0.0, BRIGHT);
    }
    label(&mut ui.under, x0, cy, &f.text[start..], (Font::Ui, size, BRIGHT), Some(room));
    // The caret, inside the field whatever its width.
    let cx = x_of(ui, caret).min(field.x + field.w - 1.5 * s).max(field.x);
    let c = Rect::new(cx, cy - 7.5 * s, 1.5 * s, 15.0 * s);
    // A selection shows where typing goes; a caret on its end would sit on
    // the next character ("leaf|txt"). The input method still gets it.
    if !f.selection.is_some_and(|(a, b)| a < b) {
        quad(&mut ui.under, c, 0.0, MINT);
    }
    ui.caret = Some(c);
    if let Some(err) = &f.error {
        // Under the field, or over it on the last rows, in as many lines
        // as it takes (over the rows below).
        let bx = (fx - 2.0 * s).max(area.x + 2.0 * s);
        let bw = (area.x + area.w - 6.0 * s - bx).max(0.0);
        let tsize = 11.5 * s;
        let lh = 15.0 * s;
        let room = (bw - 14.0 * s).max(0.0);
        let lines = wrap(ui, err, Font::Ui, tsize, room, REASON_LINES);
        let h = lines.len() as f32 * lh + 7.0 * s;
        let below = field.y + field.h + 2.0 * s;
        let y = if below + h <= area.y + area.h { below } else { (field.y - 2.0 * s - h).max(area.y) };
        let box_ = Rect::new(bx, y, bw, h);
        framed(&mut ui.over, box_, 5.0 * s, rgb(0x1F222B, 0.97), rgb(0xFF8A7A, 0.45), hair);
        for (k, line) in lines.into_iter().enumerate() {
            let ly = y + 3.5 * s + (k as f32 + 0.5) * lh;
            label(&mut ui.over, box_.x + 7.0 * s, ly, line, (Font::Ui, tsize, ERROR), Some(room));
        }
    }
}

/// The most lines a refused name's reason takes under the field.
const REASON_LINES: usize = 8;

/// The least width of the field, in points.
const FIELD_MIN: f32 = 80.0;

/// Where the field's text starts so that the text up to `caret` fits:
/// whole characters (grapheme clusters, so never a lone accent) go from
/// the front until it does.
fn scroll_start(text: &str, caret: usize, mut fits: impl FnMut(&str) -> bool) -> usize {
    let mut start = 0;
    while start < caret && !fits(&text[start..caret]) {
        start = crate::tabs::next_boundary(text, start).unwrap_or(caret).min(caret);
    }
    start
}

/// `text` in lines at most `max` wide, at most `lines` of them, the last
/// cut with "…" when there is more.
pub(super) fn wrap(ui: &mut Ui, text: &str, font: Font, size: f32, max: f32, lines: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    // A word wider than a line (a long file name) is broken where it fits.
    let mut words: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let mut rest = word;
        while ui.width(rest, font, size) > max {
            let mut cut = crate::tabs::next_boundary(rest, 0).unwrap_or(rest.len());
            while let Some(next) = crate::tabs::next_boundary(rest, cut).filter(|&n| ui.width(&rest[..n], font, size) <= max) {
                cut = next;
            }
            if cut >= rest.len() {
                break;
            }
            words.push(rest[..cut].to_string());
            rest = &rest[cut..];
        }
        words.push(rest.to_string());
    }
    for word in &words {
        let word = word.as_str();
        let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if line.is_empty() || ui.width(&next, font, size) <= max {
            line = next;
            continue;
        }
        out.push(std::mem::replace(&mut line, word.to_string()));
    }
    if !line.is_empty() {
        out.push(line);
    }
    if out.len() > lines {
        let rest = out[lines - 1..].join(" ");
        out.truncate(lines - 1);
        out.push(rest);
    }
    out.into_iter().map(|l| ellipsize(ui, &l, font, size, max)).collect()
}

/// A note at the bottom of the sidebar, over the last rows.
fn draw_note(ui: &mut Ui, area: Rect, note: &str) {
    let (s, hair) = (ui.s, ui.hair);
    let size = 11.5 * s;
    let lh = 16.0 * s;
    let w = (area.w - 2.0 * INSET * s - hair).max(0.0);
    let room = (w - 16.0 * s).max(0.0);
    let lines = wrap(ui, note, Font::Ui, size, room, 3);
    let h = lines.len() as f32 * lh + 12.0 * s;
    let r = Rect::new(area.x + INSET * s, area.y + area.h - FOOT * s - h, w, h);
    if r.y < area.y + HEADER_H * s {
        return;
    }
    framed(&mut ui.over, r, 6.0 * s, rgb(0x1F222B, 0.97), rgb(0xFF8A7A, 0.45), hair);
    ui.hits.push((r, Hit::SidebarNote));
    for (k, line) in lines.into_iter().enumerate() {
        label(&mut ui.over, r.x + 8.0 * s, r.y + 6.0 * s + (k as f32 + 0.5) * lh, line, (Font::Ui, size, ERROR), Some(room));
    }
}

/// A 7px chevron centred on (`cx`, `cy`): pointing right, or down when
/// `open`. Quads are axis-aligned, so small squares step along its strokes.
fn chevron(out: &mut Vec<Prim>, cx: f32, cy: f32, s: f32, open: bool, c: Rgba) {
    const STEPS: usize = 6;
    let (half, dot) = (3.0 * s, 1.35 * s);
    for k in 0..=STEPS {
        let t = k as f32 / STEPS as f32;
        // Along the stroke from one tip to the point, then mirrored.
        let (a, b) = (-half + t * half, -half / 2.0 + t * half);
        for (u, w) in [(b, a), (b, -a)] {
            let (x, y) = if open { (cx + w, cy + u) } else { (cx + u, cy + w) };
            quad(out, Rect::new(x - dot / 2.0, y - dot / 2.0, dot, dot), dot / 2.0, c);
        }
    }
}

/// A file's dot: its kind's colour, and how strongly.
fn file_color(name: &str) -> (Rgba, f32) {
    let ext = name.rsplit_once('.').map_or("", |(stem, ext)| if stem.is_empty() { "" } else { ext });
    match ext.to_ascii_lowercase().as_str() {
        "rs" | "c" | "h" | "cc" | "cpp" | "hpp" | "go" | "swift" | "zig" | "m" => (ORANGE, 0.85),
        "js" | "mjs" | "ts" | "tsx" | "jsx" | "py" | "rb" | "php" | "java" | "kt" | "lua" | "ex" | "exs" => (BLUE, 0.85),
        "toml" | "json" | "yaml" | "yml" | "lock" | "xml" | "ini" | "cfg" | "conf" | "plist" => (VIOLET, 0.8),
        "sh" | "zsh" | "bash" | "fish" => (MINT, 0.8),
        "md" | "txt" | "rst" | "adoc" => (LABEL, 0.55),
        _ => (MUTED, 0.5),
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    use crate::scene::FakeMeasure as Fake;

    fn view(width: f32, total: usize, first: usize, rows: usize) -> SidebarView {
        SidebarView {
            width,
            root: "nyx".into(),
            rows: (first..(first + rows).min(total))
                .map(|i| SidebarRow {
                    index: i,
                    name: format!("a-rather-long-file-name-number-{i}.rs"),
                    depth: (i % 4) as u16,
                    dir: i % 3 == 0,
                    expanded: i % 6 == 0,
                    loading: false,
                    selected: i == first + 1,
                    current: i == first + 2,
                    tint: if i % 5 == 0 { Tint::Modified } else { Tint::None },
                    edit: false,
                })
                .collect(),
            first,
            total,
            focused: true,
            loading: false,
            field: None,
            menu: None,
            note: None,
        }
    }

    fn state<'a>(w: f32, h: f32, scale: f32, tabs: &'a [TabInfo], status: &'a StatusInfo, sb: Option<&'a SidebarView>) -> UiState<'a> {
        UiState {
            width: w,
            height: h,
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
            sidebar: sb,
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

    fn tabs(n: usize) -> Vec<TabInfo> {
        (0..n).map(|i| TabInfo { title: format!("tab {i} · zsh"), active: i == 0, ..Default::default() }).collect()
    }

    fn right(p: &Prim) -> (f32, f32, f32, f32) {
        match p {
            Prim::Quad(q) => (q.rect.x, q.rect.y, q.rect.x + q.rect.w, q.rect.y + q.rect.h),
            Prim::Label(l) => {
                let w = Fake.text_width(&l.text, l.font, l.size);
                (l.x, l.y, l.x + l.max_width.map_or(w, |m| m.min(w)), l.y)
            }
        }
    }

    #[test]
    fn panes_shrink_by_the_sidebar() {
        let c = content_rect(1600.0, 1000.0, 2.0);
        assert_eq!(panes_rect(c, 0.0), c);
        let p = panes_rect(c, 480.0);
        assert_eq!((p.x, p.y, p.w, p.h), (480.0, c.y, 1120.0, c.h));
        assert_eq!(panes_rect(c, 5000.0).w, 0.0);
        assert_eq!(sidebar_row_height(2.0), 48.0);
        assert_eq!(sidebar_rows(1000.0, 2.0), ((c.h - 92.0) / 48.0).floor() as usize);
        assert_eq!(sidebar_rows(50.0, 2.0), 0);
    }

    /// Without the sidebar the layout is what it was, apart from the
    /// button; with it, everything it draws stays in its rect, between the
    /// title bar and the status bar.
    #[test]
    fn sidebar_stays_in_its_place() {
        let status = StatusInfo::default();
        for scale in [1.0, 2.0] {
            for w in [700.0, 1000.0, 1600.0] {
                for n in [1, 3, 12] {
                    let t = tabs(n);
                    let (w, h) = (w * scale, 800.0 * scale);
                    let plain = build(&state(w, h, scale, &t, &status, None), &mut Fake);
                    let rows = sidebar_rows(h, scale);
                    let v = view(240.0 * scale, 500, 40, rows);
                    let l = build(&state(w, h, scale, &t, &status, Some(&v)), &mut Fake);
                    let what = format!("scale {scale}, width {w}, {n} tabs");
                    // The title bar and status bar draw the same.
                    let c = content_rect(w, h, scale);
                    let bars = |l: &Layout| -> Vec<Prim> {
                        l.under.iter().filter(|p| { let (_, y0, _, y1) = right(p); y1 <= c.y + 0.5 || y0 >= c.y + c.h - 0.5 }).cloned().collect()
                    };
                    let (a, b) = (bars(&plain), bars(&l));
                    // Only the button's look differs (it is lit).
                    let button = |p: &&Prim| { let (x0, y0, x1, _) = right(p); !(x0 >= SIDEBAR_X * scale - 0.5 && x1 <= (SIDEBAR_X + 30.0) * scale + 0.5 && y0 < c.y) };
                    let a: Vec<_> = a.iter().filter(button).collect();
                    let b: Vec<_> = b.iter().filter(button).collect();
                    assert_eq!(a, b, "{what}");
                    let area = Rect::new(0.0, c.y, v.width, c.h);
                    let extra = &l.under[..];
                    for p in extra.iter().filter(|p| !plain.under.contains(p)) {
                        let (x0, y0, x1, y1) = right(p);
                        if y1 <= c.y + 0.5 {
                            continue; // the lit button
                        }
                        assert!(x0 >= area.x - 0.5 && x1 <= area.x + area.w + 0.5, "{what}: {p:?}");
                        assert!(y0 >= area.y - 0.5 && y1 <= area.y + area.h + 0.5, "{what}: {p:?}");
                    }
                    // Hits: rows inside, the edge at the right, the button in the title bar.
                    let mut rows_hit = 0;
                    for (r, hit) in &l.hits {
                        match hit {
                            Hit::SidebarRow(i) => {
                                rows_hit += 1;
                                assert!(*i >= 40 && *i < 40 + rows, "{what}");
                                assert!(r.x >= 0.0 && r.x + r.w <= v.width && r.y >= c.y + 30.0 * scale && r.y + r.h <= c.y + c.h, "{what}: {r:?}");
                                assert_eq!(l.hit(r.x + r.w / 2.0, r.y + r.h / 2.0), *hit);
                            }
                            Hit::SidebarEdge => assert!(r.x + r.w <= v.width + 0.5 && r.x >= v.width - 6.0 * scale - 0.5, "{what}"),
                            Hit::SidebarButton => {
                                assert!(r.y + r.h <= c.y && r.x >= 66.0 * scale);
                                let tab = l.hits.iter().find(|(_, h)| matches!(h, Hit::Tab(_))).map(|(r, _)| r.x);
                                assert!(tab.is_none_or(|x| x >= r.x + r.w), "{what}");
                            }
                            _ => {}
                        }
                    }
                    assert_eq!(rows_hit, rows, "{what}");
                    let (ex, ey) = (v.width, c.y + c.h / 2.0);
                    assert_eq!(l.hit(ex, ey), Hit::SidebarEdge, "{what}");
                    assert_eq!(l.hit(v.width + 20.0, ey), Hit::None, "{what}");
                    // The panes' first column is theirs, however small the padding.
                    assert_ne!(l.hit(v.width + 1.0, ey), Hit::SidebarEdge, "{what}");
                    // The watermark is centred in the panes' area.
                    let p = panes_rect(c, v.width);
                    if let Some(m) = l.watermark {
                        assert!((m.x - (p.x + p.w / 2.0)).abs() <= 1.0, "{what}");
                    }
                }
            }
        }
    }

    #[test]
    fn button_hits_and_lights_up() {
        let (t, status) = (tabs(2), StatusInfo::default());
        let plain = build(&state(1600.0, 1000.0, 2.0, &t, &status, None), &mut Fake);
        let r = plain.hits.iter().find(|(_, h)| *h == Hit::SidebarButton).unwrap().0;
        assert_eq!(plain.hit(r.x + r.w / 2.0, r.y + r.h / 2.0), Hit::SidebarButton);
        let v = view(480.0, 3, 0, 3);
        let open = build(&state(1600.0, 1000.0, 2.0, &t, &status, Some(&v)), &mut Fake);
        assert!(open.under.len() > plain.under.len());
        // Finder and popover hits stay above the sidebar's.
        let f = FinderView { query: String::new(), root: "~".into(), items: Vec::new(), first: 0, selected: 0, matched: 0, total: 0, scanning: false, capped: false,
            text: false, options: [false; 3], lines: Vec::new(), found: 0, files: 0, searching: false, found_capped: false, error: None,
        };
        let mut st = state(1600.0, 1000.0, 2.0, &t, &status, Some(&v));
        st.finder = Some(&f);
        let l = build(&st, &mut Fake);
        let panel = l.hits.iter().find(|(_, h)| *h == Hit::Finder).unwrap().0;
        assert_eq!(l.hit(panel.x + 2.0, panel.y + panel.h / 2.0), Hit::Finder);
    }

    #[test]
    fn long_names_are_cut() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let v = view(320.0, 20, 0, 10);
        let l = build(&state(1600.0, 1000.0, 2.0, &t, &status, Some(&v)), &mut Fake);
        let cut: Vec<_> = l
            .under
            .iter()
            .filter_map(|p| match p {
                Prim::Label(lb) if lb.text.starts_with("a-rather") => Some(lb),
                _ => None,
            })
            .collect();
        assert_eq!(cut.len(), 10);
        for lb in cut {
            assert!(lb.text.ends_with('…'));
            assert!(lb.x + Fake.text_width(&lb.text, lb.font, lb.size) <= 320.0 + 0.5);
        }
    }

    /// `cargo test --release sidebar_layout_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn sidebar_layout_cost() {
        let (t, status) = (tabs(4), StatusInfo::default());
        let rows = sidebar_rows(1800.0, 2.0);
        let v = view(480.0, 50_000, 100, rows);
        for (name, sb) in [("without", None), ("with", Some(&v))] {
            let st = state(2800.0, 1800.0, 2.0, &t, &status, sb);
            let start = std::time::Instant::now();
            const N: u32 = 2000;
            for _ in 0..N {
                std::hint::black_box(build(&st, &mut Fake));
            }
            println!("ui::build {name} sidebar ({rows} rows): {:.1} µs", start.elapsed().as_secs_f64() * 1e6 / N as f64);
        }
    }

    fn label_box(lb: &Label) -> (f32, f32) {
        let w = Fake.text_width(&lb.text, lb.font, lb.size).min(lb.max_width.unwrap_or(f32::INFINITY));
        (lb.x, lb.x + w)
    }

    /// The menu, its items and every label in it stay inside the window,
    /// at any size, scale and pointer place, the corners included; in a
    /// window tall enough every item shows and is hit where it is drawn.
    #[test]
    fn menu_stays_in_the_window() {
        use crate::sidebar_menu::{Kind, entries, first, size};
        let (t, status) = (tabs(2), StatusInfo::default());
        let mut bad = Vec::new();
        for scale in [1.0f32, 2.0, 3.0] {
            for (pw, ph) in [(360.0, 240.0), (360.0, 420.0), (800.0, 600.0), (1600.0, 1000.0)] {
                let (w, h) = (pw * scale, ph * scale);
                for (fx, fy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5), (0.1, 0.9), (0.97, 0.3)] {
                    for kind in [Kind::File, Kind::Folder, Kind::Root] {
                        let mut v = view(240.0 * scale, 20, 0, 10);
                        let e = entries(kind);
                        let items = e.iter().filter(|x| x.is_some()).count();
                        v.menu = Some(MenuView {
                            kind,
                            name: "a-rather-long-name-for-a-file-that-goes-on-and-on.rs".into(),
                            highlight: first(&e),
                            entries: e.clone(),
                            at: (fx * w, fy * h),
                            top: 0,
                            by_hand: false,
                        });
                        let l = build(&state(w, h, scale, &t, &status, Some(&v)), &mut Fake);
                        let what = format!("scale {scale}, {pw}x{ph}, at ({fx}, {fy}), {kind:?}");
                        let panel = l.hits.iter().find(|(_, h)| *h == Hit::Menu).map(|(r, _)| *r).expect("menu hit");
                        // Under the title bar and above the status bar.
                        let a = menu_area(w, h, scale);
                        if panel.x < -0.5 || panel.y < a.y - 0.5 || panel.x + panel.w > w + 0.5 || panel.y + panel.h > a.y + a.h + 0.5 {
                            bad.push(format!("{what}: panel {panel:?}"));
                        }
                        let rows: Vec<(Rect, usize)> = l.hits.iter().filter_map(|(r, h)| match h { Hit::MenuItem(i) => Some((*r, *i)), _ => None }).collect();
                        for (r, i) in &rows {
                            assert!(e[*i].is_some(), "{what}");
                            if r.x < panel.x || r.y < panel.y - 0.5 || r.x + r.w > panel.x + panel.w + 0.5 || r.y + r.h > panel.y + panel.h + 0.5 {
                                bad.push(format!("{what}: item {i} {r:?}"));
                            }
                            assert_eq!(l.hit(r.x + r.w / 2.0, r.y + r.h / 2.0), Hit::MenuItem(*i), "{what}");
                        }
                        if a.h / scale >= size(&e).1 + 8.0 {
                            assert_eq!(rows.len(), items, "{what}: every item shows");
                        } else {
                            assert!(rows.iter().any(|(_, i)| *i == first(&e)), "{what}: the highlight shows");
                        }
                        for p in &l.over {
                            if let Prim::Label(lb) = p {
                                let (x0, x1) = label_box(lb);
                                if x0 < panel.x - 0.5 || x1 > panel.x + panel.w + 0.5 || lb.y < panel.y || lb.y > panel.y + panel.h || x1 > w + 0.5 {
                                    bad.push(format!("{what}: {:?} at {x0:.0}..{x1:.0}, {:.0}", lb.text, lb.y));
                                }
                            }
                        }
                        // The header names it, cut to the panel.
                        assert!(l.over.iter().any(|p| matches!(p, Prim::Label(lb) if lb.text == kind.word())), "{what}");
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} outside, e.g.\n{}", bad.len(), bad[..bad.len().min(8)].join("\n"));
    }

    /// In the smallest window the menu scrolls: stepping reaches every
    /// item, the highlighted one is always drawn with its hit, and nothing
    /// goes past the window.
    #[test]
    fn menu_scrolls_in_a_short_window() {
        use crate::sidebar_menu::{Kind, Menu, Target};
        let (t, status) = (tabs(1), StatusInfo::default());
        for scale in [1.0f32, 2.0] {
            let (w, h) = (360.0 * scale, 240.0 * scale);
            for kind in [Kind::File, Kind::Folder, Kind::Root] {
                for at in [(0.0, 0.0), (w * 0.5, h * 0.5), (w, h)] {
                    let target = Target { root: "/p".into(), rel: "a".into(), kind, lossy: false };
                    let a = menu_area(w, h, scale);
                    let height = a.h / scale;
                    let draw = |m: &Menu| {
                        let mut v = view(240.0 * scale, 20, 0, 10);
                        v.menu = Some(MenuView { kind, name: "a".into(), entries: m.entries.clone(), highlight: m.highlight, at, top: m.top, by_hand: false });
                        build(&state(w, h, scale, &t, &status, Some(&v)), &mut Fake)
                    };
                    let fresh = Menu::new(target.clone(), at);
                    let mut m = fresh.clone();
                    let items = m.entries.iter().flatten().count();
                    // Down all the way round: as it opened, no cue above.
                    for _ in 0..items {
                        m.step(1, height);
                    }
                    assert_eq!((m.highlight, m.top), (fresh.highlight, 0), "scale {scale}, {kind:?}");
                    assert_eq!(draw(&m).over, draw(&fresh).over, "scale {scale}, {kind:?}: round to the first item");
                    // Up from the first: the end, as if scrolled there.
                    let mut end = fresh.clone();
                    end.step(-1, height);
                    let mut scrolled = fresh.clone();
                    scrolled.scroll(100, height);
                    scrolled.highlight = end.highlight;
                    assert_eq!(end.top, scrolled.top, "scale {scale}, {kind:?}");
                    assert_eq!(draw(&end).over, draw(&scrolled).over, "scale {scale}, {kind:?}: round to the last item");
                    let mut seen = std::collections::HashSet::new();
                    let mut cues = 0;
                    for delta in std::iter::repeat_n(1isize, items + 1).chain(std::iter::repeat_n(-1, items + 1)) {
                        m.step(delta, height);
                        let l = draw(&m);
                        let what = format!("scale {scale}, {kind:?}, at {at:?}, highlight {}", m.highlight);
                        let hit = l.hits.iter().find(|(_, x)| *x == Hit::MenuItem(m.highlight)).map(|(r, _)| *r);
                        let r = hit.unwrap_or_else(|| panic!("{what}: highlight not drawn"));
                        assert_eq!(l.hit(r.x + r.w / 2.0, r.y + r.h / 2.0), Hit::MenuItem(m.highlight), "{what}");
                        for p in &l.over {
                            let (x0, y0, x1, y1) = right(p);
                            if matches!(p, Prim::Quad(q) if q.fill[3] < 0.5 && q.border_width == 0.0) {
                                continue; // the shadow
                            }
                            assert!(x0 >= -0.5 && y0 >= a.y - 0.5 && x1 <= w + 0.5 && y1 <= a.y + a.h + 0.5, "{what}: {p:?}");
                        }
                        let panel = l.hits.iter().find(|(_, x)| *x == Hit::Menu).map(|(r, _)| *r).unwrap();
                        for (r, x) in &l.hits {
                            if matches!(x, Hit::MenuItem(_)) {
                                assert!(r.y >= panel.y && r.y + r.h <= panel.y + panel.h + 0.5, "{what}: {x:?} {r:?}");
                            }
                        }
                        cues += l.over.iter().filter(|p| matches!(p, Prim::Quad(q) if q.fill == crate::scene::rgb(0x8D93A3, 0.6))).count().min(1);
                        seen.insert(m.highlight);
                    }
                    assert_eq!(seen.len(), items, "scale {scale}, {kind:?}: every item reached");
                    assert!(cues > 0, "scale {scale}, {kind:?}: a cue shows there are more");
                }
            }
        }
    }

    /// What the menu covers of a preview chip or the search field is left
    /// out, so their text does not show through the panel.
    #[test]
    fn menu_covers_what_is_under_it() {
        use crate::sidebar_menu::{Kind, entries};
        let (t, status) = (tabs(1), StatusInfo::default());
        let (w, h) = (1600.0, 1000.0);
        let pane = Rect::new(480.0, 92.0, 1120.0, 800.0);
        let panes = [PaneChrome { rect: pane, focused: true, chip: Some(false), web: None }];
        let find = FindView { pane, query: "needle".into(), count: "1/2".into() };
        let mut v = view(480.0, 20, 0, 10);
        let chip_text = |l: &Layout| l.over.iter().any(|p| matches!(p, Prim::Label(lb) if lb.text == "Preview"));
        let mut st = state(w, h, 2.0, &t, &status, Some(&v));
        st.panes = &panes;
        st.find = Some(&find);
        let plain = build(&st, &mut Fake);
        assert!(chip_text(&plain) && plain.hits.iter().any(|(_, h)| *h == Hit::Find));
        // Opened at the top right, over both.
        v.menu = Some(MenuView { kind: Kind::File, name: "a.rs".into(), entries: entries(Kind::File), highlight: 1, at: (w, 100.0), top: 0, by_hand: false });
        let mut st = state(w, h, 2.0, &t, &status, Some(&v));
        st.panes = &panes;
        st.find = Some(&find);
        let l = build(&st, &mut Fake);
        assert!(!chip_text(&l));
        assert!(!l.hits.iter().any(|(_, h)| *h == Hit::Find));
    }

    /// The inline field, its text, the reason under it and a note stay
    /// inside the sidebar at any width, on a deep row and on a new row.
    #[test]
    fn field_stays_in_the_sidebar() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let mut bad = Vec::new();
        for scale in [1.0f32, 2.0, 3.0] {
            for width in (160..=640).step_by(40).map(|w| w as f32) {
              for depth in 0..=20u16 {
                for (k, last) in [(2usize, false), (9, true)] {
                    let h = 800.0 * scale;
                    let rows = sidebar_rows(h, scale);
                    let mut v = view(width * scale, 40, 0, rows);
                    let k = if last { rows - 1 } else { k };
                    v.rows[k].edit = true;
                    v.rows[k].depth = depth;
                    let text = "a-very-long-new-name-that-will-not-fit-in-the-field.txt".to_string();
                    v.field = Some(FieldView {
                        caret: text.len(),
                        selection: Some((0, 10)),
                        preedit: Some((text.len() - 4, text.len())),
                        error: Some("“a-very-long-new-name-that-will-not-fit.txt” already exists here".into()),
                        dir: false,
                        text,
                    });
                    // The note goes over the last rows, so not with the field there.
                    if !last {
                        v.note = Some("Could not move “something.rs” to the Trash: The volume is read only and cannot be changed now".into());
                    }
                    let l = build(&state(1600.0 * scale, h, scale, &t, &status, Some(&v)), &mut Fake);
                    let c = content_rect(1600.0 * scale, h, scale);
                    let area = Rect::new(0.0, c.y, v.width, c.h);
                    let what = format!("scale {scale}, width {width}, depth {depth}, row {k}");
                    let field = l.hits.iter().find(|(_, h)| *h == Hit::SidebarField).map(|(r, _)| *r).expect("field hit");
                    assert!(field.x >= area.x && field.x + field.w <= area.x + area.w + 0.5, "{what}: {field:?}");
                    assert_eq!(l.hit(field.x + field.w / 2.0, field.y + field.h / 2.0), Hit::SidebarField, "{what}");
                    let caret = l.caret.expect("caret");
                    assert!(caret.x >= field.x && caret.x + caret.w <= field.x + field.w + 0.5, "{what}: caret {caret:?}");
                    // The text has room however deep the row.
                    let least = (80.0f32.min(width - 4.0) - 8.0 - 1.0) * scale;
                    let room = l.under.iter().find_map(|p| match p { Prim::Label(lb) if lb.text.ends_with("field.txt") => lb.max_width, _ => None });
                    assert!(room.is_some_and(|r| r >= least), "{what}: text room {room:?}");
                    for p in l.under.iter().chain(&l.over) {
                        let (x0, y0, x1, y1) = right(p);
                        if y1 <= c.y + 0.5 || y0 >= c.y + c.h - 0.5 || x0 >= v.width {
                            continue; // the bars, and the panes' side
                        }
                        if x0 < area.x - 0.5 || x1 > area.x + area.w + 0.5 || y0 < area.y - 0.5 || y1 > area.y + area.h + 0.5 {
                            bad.push(format!("{what}: {p:?}"));
                        }
                    }
                    assert!(width > 240.0 || labels_with(&l, '…') >= 1, "{what}: long texts are cut");
                }
              }
            }
        }
        assert!(bad.is_empty(), "{} outside, e.g.\n{}", bad.len(), bad[..bad.len().min(6)].join("\n"));
    }

    /// The field's text scrolls by whole characters: never from a lone
    /// accent.
    #[test]
    fn field_text_scrolls_by_whole_characters() {
        let text = "e\u{301}e\u{301}e\u{301}x";
        // Room for two bytes at most.
        let start = scroll_start(text, text.len(), |t| t.len() <= 4);
        assert!(text.is_char_boundary(start));
        assert!(!text[start..].starts_with('\u{301}'), "starts at {start}");
        assert_eq!(scroll_start(text, text.len(), |_| true), 0);
        assert_eq!(scroll_start(text, 3, |_| false), 3, "never past the caret");
    }

    /// Every reason a name is refused for shows whole under the field, at
    /// the sidebar's least width: it wraps rather than being cut.
    #[test]
    fn reasons_wrap_at_the_least_width() {
        use crate::sidebar_menu::check_name;
        let (t, status) = (tabs(1), StatusInfo::default());
        let mut reasons: Vec<String> = ["", "a/b", "a\0b", "..", &"x".repeat(256)].iter().filter_map(|n| check_name(n).err()).collect();
        assert_eq!(reasons.len(), 5);
        reasons.push("“a-rather-long-file-name-for-a-sidebar.txt” already exists here".into());
        reasons.push("That is the sidebar's root, or a folder it is in".into());
        reasons.push(crate::sidebar_menu::reason(&std::io::Error::from_raw_os_error(libc::EACCES)));
        for scale in [1.0f32, 2.0] {
            for err in &reasons {
                for (k, depth) in [(2usize, 0u16), (2, 6), (25, 3)] {
                    let h = 800.0 * scale;
                    let rows = sidebar_rows(h, scale);
                    let mut v = view(crate::sidebar::MIN_WIDTH * scale, 40, 0, rows);
                    let k = k.min(rows - 1);
                    v.rows[k].edit = true;
                    v.rows[k].depth = depth;
                    v.field = Some(FieldView { text: "x".into(), caret: 1, selection: None, preedit: None, error: Some(err.clone()), dir: false });
                    let l = build(&state(1600.0 * scale, h, scale, &t, &status, Some(&v)), &mut Fake);
                    let what = format!("scale {scale}, row {k}, depth {depth}: {err}");
                    let shown: Vec<&Label> = l.over.iter().filter_map(|p| match p { Prim::Label(lb) if lb.color == ERROR => Some(lb), _ => None }).collect();
                    assert!(!shown.is_empty(), "{what}");
                    let joined: String = shown.iter().map(|lb| lb.text.as_str()).collect::<Vec<_>>().join(" ");
                    assert!(!joined.contains('…'), "{what}: cut as {joined:?}");
                    assert_eq!(joined.replace(' ', ""), err.replace(' ', ""), "{what}");
                    let c = content_rect(1600.0 * scale, h, scale);
                    for lb in shown {
                        let (x0, x1) = label_box(lb);
                        assert!(x0 >= 0.0 && x1 <= v.width + 0.5 && lb.y > c.y && lb.y < c.y + c.h, "{what}: {lb:?}");
                    }
                }
            }
        }
    }

    /// With the name's stem selected the caret is not drawn on its end
    /// (it would cover the dot), though the input method still gets it.
    #[test]
    fn a_selection_hides_the_caret() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let caret_quads = |l: &Layout| l.under.iter().filter(|p| matches!(p, Prim::Quad(q) if q.fill == MINT)).count();
        let mut v = view(240.0, 40, 0, 30);
        v.rows[2].edit = true;
        v.field = Some(FieldView { text: "leaf.txt".into(), caret: 4, selection: Some((0, 4)), preedit: None, error: None, dir: false });
        let l = build(&state(1600.0, 800.0, 1.0, &t, &status, Some(&v)), &mut Fake);
        assert_eq!(caret_quads(&l), 0);
        assert!(l.caret.is_some());
        v.field.as_mut().unwrap().selection = None;
        let l = build(&state(1600.0, 800.0, 1.0, &t, &status, Some(&v)), &mut Fake);
        assert_eq!(caret_quads(&l), 1);
    }

    /// While the menu is open, only its items light up under the pointer.
    #[test]
    fn the_menu_takes_the_hover() {
        use crate::sidebar_menu::{Kind, entries};
        let (t, status) = (tabs(2), StatusInfo::default());
        let mut v = view(240.0, 40, 0, 30);
        let plain = build(&state(1600.0, 800.0, 1.0, &t, &status, Some(&v)), &mut Fake);
        let mut st = state(1600.0, 800.0, 1.0, &t, &status, Some(&v));
        st.hover = Hit::SidebarRow(3);
        assert_ne!(build(&st, &mut Fake).under, plain.under, "a row lights up");
        v.menu = Some(MenuView { kind: Kind::File, name: "a".into(), entries: entries(Kind::File), highlight: 1, at: (900.0, 300.0), top: 0, by_hand: false });
        let open = build(&state(1600.0, 800.0, 1.0, &t, &status, Some(&v)), &mut Fake);
        for hover in [Hit::SidebarRow(3), Hit::Tab(1), Hit::SidebarButton, Hit::FinderButton] {
            let mut st = state(1600.0, 800.0, 1.0, &t, &status, Some(&v));
            st.hover = hover;
            let l = build(&st, &mut Fake);
            assert_eq!((l.under, l.over), (open.under.clone(), open.over.clone()), "{hover:?}");
        }
        let mut st = state(1600.0, 800.0, 1.0, &t, &status, Some(&v));
        st.hover = Hit::MenuItem(2);
        assert_eq!(build(&st, &mut Fake).hits, open.hits);
    }

    /// The note at the bottom takes a click, so the row under it does not.
    #[test]
    fn the_note_takes_a_click() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let mut v = view(240.0, 40, 0, 30);
        v.note = Some("“x” is hidden by .gitignore".into());
        let l = build(&state(1600.0, 800.0, 1.0, &t, &status, Some(&v)), &mut Fake);
        let note = l.hits.iter().find(|(_, h)| *h == Hit::SidebarNote).map(|(r, _)| *r).expect("note hit");
        assert_eq!(l.hit(note.x + note.w / 2.0, note.y + note.h / 2.0), Hit::SidebarNote);
    }

    fn labels_with(l: &Layout, c: char) -> usize {
        l.over.iter().chain(&l.under).filter(|p| matches!(p, Prim::Label(lb) if lb.text.contains(c))).count()
    }

    fn overlap(a: &Rect, b: &Rect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    /// Title bar buttons and tabs never share pixels nor cross the right
    /// edge, at any window width, with or without a rename: buttons that
    /// would collide are left out.
    #[test]
    fn title_bar_hits_do_not_overlap() {
        let status = StatusInfo::default();
        let mut bad = Vec::new();
        for scale in [1.0f32, 2.0] {
            for w in (200..=900).step_by(10) {
                for n in [1usize, 2, 5, 30] {
                    for rename in [false, true] {
                        let mut tabs: Vec<TabInfo> = (0..n).map(|i| TabInfo { title: format!("tab {i} · a rather long title"), active: i == n - 1, ..Default::default() }).collect();
                        if rename {
                            tabs[n - 1].edit = Some(TabEdit { text: "x".repeat(60), caret: 60, selected: false, preedit: None });
                        }
                        let st = UiState {
                            workers: None,
                            phone: None,
                            controlled: None,
                            width: w as f32 * scale, height: 600.0 * scale, scale, window_focused: true, tabs: &tabs, status: &status,
                            panes: &[], finder: None, history: None, glass: None, find: None, watermark: true, sidebar: None, git: None, hover: Hit::None,
                            tab_scroll: 0, reveal_active: true, recent: Default::default(), web: Some(false), review: None, popup: None, tip: None, pilot: None, found: None,
                        };
                        let l = build(&st, &mut Fake);
                        let bar: Vec<&(Rect, Hit)> = l.hits.iter().filter(|(r, h)| *h != Hit::TitleBar && r.y + r.h <= 38.0 * scale + 0.5 && !matches!(h, Hit::Tab(_) | Hit::TabClose(_))).collect();
                        for (i, a) in bar.iter().enumerate() {
                            for b in &bar[i + 1..] {
                                if overlap(&a.0, &b.0) {
                                    bad.push((w, scale, n, rename, a.1, b.1));
                                }
                            }
                            assert!(a.0.x + a.0.w <= st.width + 0.5, "{w} {scale}: {:?} past the right edge", a.1);
                        }
                        // In the smallest window every icon shows but that of the
                        // watermark, which is there in one a little wider, as ⌘P is.
                        if w >= 360 {
                            for h in [Hit::SplitButton, Hit::GlassButton, Hit::PhoneButton, Hit::MenuButton, Hit::SidebarButton] {
                                assert!(bar.iter().any(|b| b.1 == h), "{w} {scale}: {h:?} left out");
                            }
                        }
                        assert!(w < 400 || bar.iter().any(|b| b.1 == Hit::WatermarkButton), "{w} {scale}: the watermark left out");
                        assert!(w < 440 || bar.iter().any(|b| b.1 == Hit::FinderButton), "{w} {scale}: ⌘P left out");
                    }
                }
            }
        }
        assert!(bad.is_empty(), "overlapping hits: {:?}", &bad[..bad.len().min(8)]);
    }
}
