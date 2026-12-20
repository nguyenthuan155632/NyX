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
        draw_row(ui, r, row, v.focused);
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

    struct Fake;
    impl Measure for Fake {
        fn text_width(&mut self, text: &str, _font: Font, size: f32) -> f32 {
            text.chars().count() as f32 * size * 0.6
        }
    }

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
                })
                .collect(),
            first,
            total,
            focused: true,
            loading: false,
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
            watermark: true,
            sidebar: sb,
            hover: Hit::None,
            tab_scroll: 0,
            reveal_active: true,
            recent: [None; 2],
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
                            width: w as f32 * scale, height: 600.0 * scale, scale, window_focused: true, tabs: &tabs, status: &status,
                            panes: &[], finder: None, history: None, glass: None, find: None, watermark: true, sidebar: None, hover: Hit::None,
                            tab_scroll: 0, reveal_active: true, recent: [None; 2],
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
                        // From the usual minimum window width on, every button shows.
                        if w >= 360 {
                            for h in [Hit::FinderButton, Hit::WatermarkButton, Hit::SplitButton, Hit::GlassButton, Hit::SidebarButton] {
                                assert!(bar.iter().any(|b| b.1 == h), "{w} {scale}: {h:?} left out");
                            }
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "overlapping hits: {:?}", &bad[..bad.len().min(8)]);
    }
}
