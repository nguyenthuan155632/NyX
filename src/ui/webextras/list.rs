use super::*;

// The lists -----------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListKind {
    #[default]
    History,
    Bookmarks,
    Downloads,
}

/// How what a row names is now; pages are always `Fine`.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum RowState {
    #[default]
    Fine,
    /// The download failed, and why.
    Failed(String),
    /// The file is no longer where it was put.
    Gone,
}

/// A page or a file. What is empty or `None` is left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListRow {
    /// The time of day, "14:06".
    pub time: String,
    /// The page's title or the file's name.
    pub title: String,
    pub place: Place,
    /// Only an agent's page was there.
    pub agent: bool,
    /// The file's size.
    pub size: Option<u64>,
    pub state: RowState,
}

/// Rows under one heading. Without a name they have none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListDay {
    pub name: String,
    pub rows: Vec<ListRow>,
}

/// What a pane shows in place of a page: the history, the bookmarks or the
/// downloads. Only rows in view are looked at when it is drawn, so the app
/// can keep one of these and change it only when the list changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub kind: ListKind,
    pub filter: TabEdit,
    pub days: Vec<ListDay>,
    /// Counted through all days.
    pub chosen: Option<usize>,
    /// How far down the rows are scrolled, in pixels.
    pub scroll: f32,
    /// The sheet that asks what to clear, while it is open.
    pub clear: Option<Clear>,
    /// The sheet that was asked for in a pane too small for it. It is said
    /// until the pane has the room (see `no_room`).
    pub cramped: Option<Clear>,
}

/// What to clear, as ticked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clear {
    pub history: bool,
    pub cookies: bool,
    pub cache: bool,
    /// The agents' store too; `None` when they have none of their own, and
    /// then nothing is said of it.
    pub agents: Option<bool>,
    /// The whole profile of the pages Chrome draws; `None` when there is none.
    pub chrome: Option<bool>,
}

/// The parts of a list, top to bottom. `rows` is what scrolls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ListBands {
    pub header: Rect,
    pub sheet: Option<Rect>,
    pub rows: Rect,
}

/// Where the parts of the list go in `r`, the page's band.
pub fn list_bands(r: Rect, v: &List, scale: f32, measure: &mut dyn Measure) -> ListBands {
    let s = scale.max(0.1);
    let mut ui =
        Ui { s, hair: s.round().max(1.0), hover: UiHit::None, m: measure, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
    list_plan(&mut ui, r, v.clear.as_ref())
}

/// Whether the sheet `v` asks for, open or not, has no room in `r`, the
/// page's band.
pub(in crate::ui) fn no_room(ui: &mut Ui, r: Rect, v: &List) -> bool {
    v.clear.as_ref().or(v.cramped.as_ref()).is_some_and(|clear| list_plan(ui, r, Some(clear)).sheet.is_none())
}

fn list_plan(ui: &mut Ui, r: Rect, clear: Option<&Clear>) -> ListBands {
    let s = ui.s;
    let mut header = (if r.w < NARROW * s { LIST_HEADER_NARROW } else { LIST_HEADER } * s).round();
    if r.w < LEAST_W * s || header > r.h {
        let none = Rect::new(r.x, r.y, r.w.max(0.0), 0.0);
        return ListBands { header: none, sheet: None, rows: none };
    }
    let mut sheet = 0.0;
    if let Some(clear) = clear {
        sheet = clear_height(ui, r.w, r.h - header, clear);
        if sheet == 0.0 {
            // A short pane: the question matters more than the list's name.
            sheet = clear_height(ui, r.w, r.h, clear);
            if sheet > 0.0 {
                header = 0.0;
            }
        }
    }
    let y = r.y + header + sheet;
    ListBands {
        header: Rect::new(r.x, r.y, r.w, header),
        sheet: (sheet > 0.0).then(|| Rect::new(r.x, r.y + header, r.w, sheet)),
        rows: Rect::new(r.x, y, r.w, (r.y + r.h - y).max(0.0)),
    }
}

/// The height of a day's heading, in points.
fn heading(day: &ListDay) -> f32 {
    if day.name.is_empty() { 0.0 } else { DAY_ROW }
}

/// The height of all rows, in pixels: the most `scroll` can be is this less
/// the height of `ListBands::rows`.
pub fn list_content_height(v: &List, scale: f32) -> f32 {
    let rows: f32 = v.days.iter().map(|d| heading(d) + d.rows.len() as f32 * LIST_ROW).sum();
    (LIST_TOP + rows + LIST_BOTTOM) * scale.max(0.1)
}

/// Where row `index` starts in that height, and its own: what to scroll to
/// for the chosen row to show.
pub fn list_row_place(v: &List, index: usize, scale: f32) -> Option<(f32, f32)> {
    let s = scale.max(0.1);
    let (mut y, mut before) = (LIST_TOP, 0);
    for day in &v.days {
        y += heading(day);
        if index < before + day.rows.len() {
            return Some(((y + (index - before) as f32 * LIST_ROW) * s, LIST_ROW * s));
        }
        before += day.rows.len();
        y += day.rows.len() as f32 * LIST_ROW;
    }
    None
}

/// The first row that starts at `y` in that height, or below it; past the
/// last when none does.
pub fn list_row_from(v: &List, y: f32, scale: f32) -> usize {
    let y = y / scale.max(0.1);
    let (mut top, mut before) = (LIST_TOP, 0);
    for day in &v.days {
        top += heading(day);
        let above = ((y - top) / LIST_ROW).ceil().max(0.0) as usize;
        if above < day.rows.len() {
            return before + above;
        }
        before += day.rows.len();
        top += day.rows.len() as f32 * LIST_ROW;
    }
    before
}

/// Draws the list over all of `r`. `focused`: it has the keyboard.
pub(in crate::ui) fn draw_list(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &List, hover: Hit, focused: bool) -> Hits {
    let mut hits = Hits::new();
    if r.w <= 0.0 || r.h <= 0.0 {
        return hits;
    }
    quad(out, r, 0.0, SURFACE_1);
    let bands = list_plan(ui, r, v.clear.as_ref());
    if bands.header.h > 0.0 {
        list_header(ui, out, &mut hits, bands.header, v, (hover, focused));
    }
    if let (Some(at), Some(clear)) = (bands.sheet, &v.clear) {
        hits.extend(draw_clear(ui, out, at, clear, hover, focused));
    }
    if bands.rows.h > 0.0 {
        list_rows(ui, out, &mut hits, bands.rows, v, hover);
    }
    hits
}

fn list_header(ui: &mut Ui, out: &mut Vec<Prim>, hits: &mut Hits, r: Rect, v: &List, (hover, focused): (Hit, bool)) {
    let (s, hair) = (ui.s, ui.hair);
    let narrow = r.w < NARROW * s;
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    let pad = if narrow { 10.0 } else { 14.0 } * s;
    let cy = r.y + if narrow { 24.0 * s } else { (r.h - hair) / 2.0 };
    let (mut x, mut end) = (r.x + pad, r.x + r.w - pad);
    let (title, clear) = match v.kind {
        ListKind::History => ("History", Some("Clear…")),
        ListKind::Bookmarks => ("Bookmarks", None),
        ListKind::Downloads => ("Downloads", v.days.iter().any(|d| !d.rows.is_empty()).then_some("Clear")),
    };
    let style = (Font::UiMedium, 16.0 * s, TEXT);
    let title_w = ui.width(title, style.0, style.1);
    if let Some(label) = clear {
        let b = ButtonView { disabled: v.clear.is_some(), ..word_button(label) };
        let w = widgets::button_width(ui, &b, ButtonSize::Toolbar);
        if end - w - 10.0 * s - x >= title_w.min(60.0 * s) {
            let at = widgets::button(ui, out, end - w, cy, &b, ButtonSize::Toolbar, hover == Hit::ListClear);
            if !b.disabled {
                hits.push((at, Hit::ListClear));
            }
            end -= w + 10.0 * s;
        }
    }
    x += text_cut(ui, out, x, cy, title, style, end - x);
    let at = if narrow {
        Rect::new(r.x + pad, r.y + 44.0 * s, r.w - 2.0 * pad, FIELD_H * s)
    } else {
        x += 16.0 * s;
        Rect::new(x, cy - FIELD_H * s / 2.0, (end - x).max(0.0), FIELD_H * s)
    };
    if v.clear.is_none() {
        field(ui, out, hits, &v.filter, at, (Hit::ListFilter, focused), "Filter");
    } else if at.w >= 24.0 * s {
        // The sheet has the keyboard, and nothing answers behind it.
        still_field(ui, out, &v.filter, at, "Filter");
    }
}

fn list_rows(ui: &mut Ui, out: &mut Vec<Prim>, hits: &mut Hits, r: Rect, v: &List, hover: Hit) {
    let s = ui.s;
    if v.days.iter().all(|d| d.rows.is_empty()) {
        empty_list(ui, out, r, v);
        return;
    }
    let content = list_content_height(v, s);
    let scroll = v.scroll.max(0.0).min((content - r.h).max(0.0));
    let (lo, hi) = (r.y, r.y + r.h);
    let row_h = LIST_ROW * s;
    let mut y = lo - scroll + LIST_TOP * s;
    let mut before = 0;
    for day in &v.days {
        let head_h = heading(day) * s;
        // Lines of text are drawn only whole: nothing cuts them at an edge.
        let cy = y + 18.0 * s;
        if head_h > 0.0 && cy - 8.0 * s >= lo && cy + 8.0 * s <= hi {
            let name = head(&clean(&day.name), LINE_CHARS);
            text_cut(ui, out, r.x + 14.0 * s, cy, &name, (Font::UiMedium, 12.0 * s, DIM_RAISED), r.w - 28.0 * s);
        }
        y += head_h;
        let above = ((lo - y) / row_h).floor().max(0.0) as usize;
        for (k, row) in day.rows.iter().enumerate().skip(above) {
            let top = y + k as f32 * row_h;
            if top >= hi {
                break;
            }
            let (a, b) = (top.max(lo), (top + row_h).min(hi));
            if b - a > 0.5 {
                let seen = Rect::new(r.x + 6.0 * s, a, r.w - 12.0 * s, b - a);
                list_row(ui, out, hits, (seen, top + row_h / 2.0), v, (before + k, row), hover);
            }
        }
        before += day.rows.len();
        y += day.rows.len() as f32 * row_h;
        if y >= hi {
            break;
        }
    }
    if content > r.h {
        let h = (r.h * r.h / content).max(24.0 * s).min(r.h);
        let t = scroll / (content - r.h);
        quad(out, Rect::new(r.x + r.w - 4.5 * s, lo + (r.h - h) * t, 3.0 * s, h), 1.5 * s, BORDER);
    }
}

/// One row: `seen` is the part of it in view, `cy` the middle of all of it.
fn list_row(ui: &mut Ui, out: &mut Vec<Prim>, hits: &mut Hits, (seen, cy): (Rect, f32), v: &List, (i, row): (usize, &ListRow), hover: Hit) {
    let s = ui.s;
    let narrow = seen.w + 12.0 * s < NARROW * s;
    let chosen = v.chosen == Some(i);
    // Nothing answers behind the sheet that asks what to clear.
    let live = v.clear.is_none();
    let pointed = live && (hover == Hit::ListRow(i) || hover == Hit::ListShow(i));
    row_fill(ui, out, seen, chosen, pointed);
    let mut hit = seen;
    let inside = |half: f32| cy - half * s >= seen.y - 0.01 && cy + half * s <= seen.y + seen.h + 0.01;
    let (mut x, mut end) = (seen.x + 8.0 * s, seen.x + seen.w - 10.0 * s);
    let file = v.kind == ListKind::Downloads;
    if live && (chosen || pointed) && file && row.state == RowState::Fine && inside(13.0) {
        let b = word_button("Show in Finder");
        let w = widgets::button_width(ui, &b, ButtonSize::Toolbar);
        let show = Hit::ListShow(i);
        let edge = seen.x + seen.w - 4.0 * s;
        if !narrow {
            hits.push((widgets::button(ui, out, edge - w, cy, &b, ButtonSize::Toolbar, hover == show), show));
            end = edge - w - 8.0 * s;
        } else if edge - 26.0 * s - x >= 40.0 * s {
            icon_button(ui, out, hits, (edge - 26.0 * s, cy), Glyph::External, (show, hover), true);
            end = edge - 34.0 * s;
        }
        // The row answers beside its button, not under it.
        if end < seen.x + seen.w - 10.0 * s {
            hit.w = end + 4.0 * s - seen.x;
        }
    }
    if live {
        hits.push((hit, Hit::ListRow(i)));
    }
    if !inside(9.0) {
        return;
    }
    let quiet = if chosen { DIM_SELECTED } else { DIM };
    if !narrow && !row.time.is_empty() {
        let time = head(&clean(&row.time), 16);
        text_cut(ui, out, x, cy, &time, (Font::Mono, 11.5 * s, quiet), 42.0 * s);
        x += 50.0 * s;
    }
    if row.agent && end - x >= 60.0 * s {
        glyph(out, Glyph::Robot, end - 13.0 * s, cy - 6.5 * s, 13.0 * s, PURPLE);
        end -= 21.0 * s;
    }
    let (says, c, must) = match &row.state {
        RowState::Fine => (row.size.map(size_words).unwrap_or_default(), quiet, false),
        RowState::Failed(why) => (reason(why), DANGER, true),
        RowState::Gone => ("No longer there".to_string(), quiet, true),
    };
    let max = end - x - trailing(ui, out, (x, cy, end - x), &says, c, must);
    let ink = if row.state == RowState::Fine { TEXT } else { quiet };
    title_and_place(ui, out, (x, cy, max), &row.title, &row.place, Words { ink, quiet, narrow, file });
}

fn empty_list(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &List) {
    let s = ui.s;
    let typed = head(clean(&v.filter.text).trim(), 60);
    let (title, body) = match v.kind {
        _ if !typed.is_empty() => (format!("Nothing matches “{typed}”"), ""),
        ListKind::History => ("No history yet".to_string(), "Pages you open show here."),
        ListKind::Bookmarks => ("No bookmarks yet".to_string(), "⌥⌘B keeps the page you are on."),
        ListKind::Downloads => ("No downloads yet".to_string(), "Files you download show here."),
    };
    let max = r.w - 28.0 * s;
    let mut y = r.y + 16.0 * s;
    for (says, style) in [(title, (Font::UiMedium, 14.0 * s, TEXT)), (body.to_string(), (Font::Ui, 13.0 * s, TEXT_2))] {
        for line in wrap(ui, &vec![(says, style)], max, 3, false).0 {
            if y + LINE * s > r.y + r.h {
                return;
            }
            draw_runs(ui, out, r.x + 14.0 * s, y + LINE * s / 2.0, &line, max);
            y += LINE * s;
        }
        y += 4.0 * s;
    }
}

// Clear browsing data -------------------------------------------------------

const CLEAR: Button = Button { glyph: None, label: "Clear", keys: "↩", look: Look::Outline(DANGER), hit: UiHit::WebOnce };

impl Clear {
    /// Each box: its words, whether it is ticked, what it answers to.
    fn boxes(&self) -> Vec<(&'static str, bool, Hit)> {
        let mut out = vec![
            ("History", self.history, Hit::ClearHistory),
            ("Cookies and site data", self.cookies, Hit::ClearCookies),
            ("Cache", self.cache, Hit::ClearCache),
        ];
        if let Some(on) = self.agents {
            out.push(("Also the agents’ store", on, Hit::ClearAgents));
        }
        if let Some(on) = self.chrome {
            out.push(("All of the Chrome profile, logins too", on, Hit::ClearChrome));
        }
        out
    }

    /// Something is ticked to clear; whose store it is in is no such thing.
    pub fn any(&self) -> bool {
        self.history || self.cookies || self.cache || self.chrome == Some(true)
    }
}

/// The top of the buttons, from the sheet's own top.
fn clear_buttons_y(s: f32, v: &Clear) -> f32 {
    (TOP + LINE + 5.0 + v.boxes().len() as f32 * TICK_ROW + 10.0) * s
}

pub(super) fn clear_height(ui: &mut Ui, w: f32, max_h: f32, v: &Clear) -> f32 {
    let s = ui.s;
    if w < LEAST_W * s {
        return 0.0;
    }
    let buttons = answer_rows(ui, w, &[CANCEL, CLEAR]).1;
    let h = (clear_buttons_y(s, v) + buttons + TOP * s).ceil();
    if h <= max_h + 0.5 { h } else { 0.0 }
}

pub(super) fn draw_clear(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &Clear, hover: Hit, focused: bool) -> Hits {
    let (s, hair) = (ui.s, ui.hair);
    let mut hits = Hits::new();
    let h = clear_height(ui, r.w, r.h, v);
    if !fits(ui, r, h) {
        return hits;
    }
    quad(out, r, 0.0, SURFACE_2);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    let (x, max) = (r.x + PAD * s, r.w - 2.0 * PAD * s);
    text_cut(ui, out, x, r.y + (TOP + LINE / 2.0) * s, "Clear browsing data", (Font::UiMedium, 15.0 * s, TEXT), max);
    let mut y = r.y + (TOP + LINE + 5.0) * s;
    for (label, on, hit) in v.boxes() {
        let w = (23.0 * s + ui.width(label, Font::Ui, 13.0 * s)).min(max);
        tick_box(ui, out, &mut hits, Rect::new(x, y, w, TICK_ROW * s), label, on, (hit, hover));
        y += TICK_ROW * s;
    }
    let mut clear = CLEAR;
    if !v.any() {
        clear.look = Look::Outline(DISABLED);
    }
    let buttons = [(CANCEL, Some(Hit::ClearCancel), focused), (clear, v.any().then_some(Hit::ClearGo), focused && v.any())];
    let top = r.y + clear_buttons_y(s, v);
    let rects = answer_rows(ui, r.w, &[CANCEL, CLEAR]).0;
    for (at, (button, hit, keys)) in rects.into_iter().zip(buttons) {
        answer(ui, out, &mut hits, &button, Rect { x: at.x + r.x, y: at.y + top, ..at }, (hit, hover), keys);
    }
    hits
}
