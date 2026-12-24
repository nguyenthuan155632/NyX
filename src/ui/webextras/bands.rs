use super::*;

// Suggestions ---------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestion {
    /// A bookmark, else a page of the history.
    pub bookmark: bool,
    pub title: String,
    pub url: String,
}

/// What the address being typed could be, under the toolbar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestions {
    pub rows: Vec<Suggestion>,
    pub chosen: Option<usize>,
}

/// The rows that show in `max_h` and the height they take.
fn suggestion_rows(s: f32, w: f32, max_h: f32, v: &Suggestions) -> (usize, f32) {
    if w < LEAST_W * s {
        return (0, 0.0);
    }
    let height = |n: usize| ((2.0 * BAND_PAD + n as f32 * SUGGESTION_ROW) * s).round();
    let most = v.rows.len().min(SUGGESTIONS);
    (1..=most).rev().find(|&n| height(n) <= max_h + 0.5).map_or((0, 0.0), |n| (n, height(n)))
}

pub(in crate::ui) fn suggestions_height(ui: &Ui, w: f32, max_h: f32, v: &Suggestions) -> f32 {
    suggestion_rows(ui.s, w, max_h, v).1
}

pub(in crate::ui) fn draw_suggestions(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &Suggestions, hover: Hit) -> Hits {
    let (s, hair) = (ui.s, ui.hair);
    let mut hits = Hits::new();
    let (shown, h) = suggestion_rows(s, r.w, r.h, v);
    if !fits(ui, r, h) {
        return hits;
    }
    quad(out, r, 0.0, SURFACE_2);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    // The chosen one is always among those that show.
    let first = v.chosen.filter(|&c| c < v.rows.len()).map_or(0, |c| (c + 1).saturating_sub(shown));
    for (k, (i, row)) in v.rows.iter().enumerate().skip(first).take(shown).enumerate() {
        let at = Rect::new(r.x + 6.0 * s, r.y + (BAND_PAD + k as f32 * SUGGESTION_ROW) * s, r.w - 12.0 * s, SUGGESTION_ROW * s);
        let chosen = v.chosen == Some(i);
        let hit = Hit::Suggestion(i);
        row_fill(ui, out, at, chosen, hover == hit);
        let cy = at.y + at.h / 2.0;
        let quiet = if chosen { DIM_SELECTED } else { DIM_RAISED };
        if row.bookmark {
            star(out, at.x + 9.0 * s, cy - 7.0 * s, 14.0 * s, AMBER, true);
        } else {
            glyph(out, Glyph::Git(Icon::Clock), at.x + 9.0 * s, cy - 7.0 * s, 14.0 * s, quiet);
        }
        let x = at.x + 32.0 * s;
        let words = Words { ink: TEXT, quiet, narrow: r.w < NARROW * s, file: false };
        title_and_place(ui, out, (x, cy, at.x + at.w - 10.0 * s - x), &row.title, &Place::Address(row.url.clone()), words);
        hits.push((at, hit));
    }
    hits
}

/// A row's fill: the chosen one mint, the one under the mouse lighter.
pub(super) fn row_fill(ui: &Ui, out: &mut Vec<Prim>, r: Rect, chosen: bool, hover: bool) {
    let radius = (6.0 * ui.s).min(r.h / 2.0);
    if chosen {
        framed(out, r, radius, SELECTED, SELECTED_BORDER, ui.hair);
    } else if hover {
        quad(out, r, radius, HOVER);
    }
}

// Find in page --------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Find {
    pub field: TabEdit,
    /// Which match is shown, from 1 (0: not known), and how many there are;
    /// `None` until the page has said.
    pub count: Option<(usize, usize)>,
}

pub(in crate::ui) fn find_height(ui: &Ui, w: f32, max_h: f32) -> f32 {
    let h = (FIND_H * ui.s).round();
    if w >= LEAST_W * ui.s && h <= max_h + 0.5 { h } else { 0.0 }
}

/// How many matches there are, as far as they are counted.
fn matches(of: usize) -> String {
    let most = MOST_COUNTED as usize;
    if of > most { format!("{most}+") } else { of.to_string() }
}

/// `keys`: its field has the keyboard.
pub(in crate::ui) fn draw_find(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &Find, hover: Hit, keys: bool) -> Hits {
    let (s, hair) = (ui.s, ui.hair);
    let mut hits = Hits::new();
    let h = find_height(ui, r.w, r.h);
    if !fits(ui, r, h) {
        return hits;
    }
    quad(out, r, 0.0, SURFACE_2);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    let cy = r.y + (r.h - hair) / 2.0;
    let (x, mut end) = (r.x + 6.0 * s, r.x + r.w - 6.0 * s);
    let some = !v.field.text.is_empty() && v.count.is_none_or(|(_, of)| of > 0);
    // From the right. Without room the previous goes first, then the next.
    let tools = [
        (Icon::Cross, Hit::FindClose, true, 24.0),
        (Icon::ArrowDown, Hit::FindNext, some, 60.0),
        (Icon::ArrowUp, Hit::FindPrevious, some, 60.0),
    ];
    for (icon, hit, on, least) in tools {
        if end - 30.0 * s - x < least * s {
            break;
        }
        end -= 26.0 * s;
        icon_button(ui, out, &mut hits, (end, cy), Glyph::Git(icon), (hit, hover), on);
        end -= 4.0 * s;
    }
    let (says, c) = match v.count {
        _ if v.field.text.is_empty() => (String::new(), DIM_RAISED),
        None => (String::new(), DIM_RAISED),
        Some((_, 0)) => ("No matches".to_string(), ORANGE),
        Some((0, of)) => (format!("{} found", matches(of)), DIM_RAISED),
        Some((at, of)) => (format!("{at} of {}", matches(of)), DIM_RAISED),
    };
    let style = (Font::Ui, 12.5 * s, c);
    let w = ui.width(&says, style.0, style.1);
    if !says.is_empty() && end - x - w - 18.0 * s >= 60.0 * s {
        text(out, end - 6.0 * s - w, cy, says, style, None);
        end -= w + 16.0 * s;
    }
    let at = Rect::new(x, cy - FIELD_H * s / 2.0, end - x, FIELD_H * s);
    field(ui, out, &mut hits, &v.field, at, (Hit::FindField, keys), "Find in page");
    hits
}

// Downloads -----------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum DownloadState {
    Going { done: u64, total: Option<u64> },
    Done { size: u64 },
    /// Why, in words for the person.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub name: String,
    pub state: DownloadState,
}

/// The pane's downloads, the ones to show first at the front.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Downloads {
    pub rows: Vec<Download>,
}

/// The height of the band beside a page that is to keep `page` of `max_h`:
/// rows go first, but one stays as long as there is room for it at all.
pub(in crate::ui) fn downloads_beside(ui: &Ui, w: f32, max_h: f32, page: f32, v: &Downloads) -> f32 {
    let roomy = downloads_height(ui, w, max_h - page, v);
    if roomy > 0.0 || v.rows.is_empty() {
        return roomy;
    }
    let one = ((2.0 * BAND_PAD + DOWNLOAD_ROW + if v.rows.len() > 1 { MORE_ROW } else { 0.0 }) * ui.s).round();
    downloads_height(ui, w, max_h.min(one), v)
}

/// The rows that show in `max_h` and the height of the band.
fn download_rows(s: f32, w: f32, max_h: f32, v: &Downloads) -> (usize, f32) {
    if w < LEAST_W * s {
        return (0, 0.0);
    }
    let all = v.rows.len();
    let height = |n: usize| {
        let more = if all > n { MORE_ROW } else { 0.0 };
        ((2.0 * BAND_PAD + n as f32 * DOWNLOAD_ROW + more) * s).round()
    };
    (1..=all.min(DOWNLOADS)).rev().find(|&n| height(n) <= max_h + 0.5).map_or((0, 0.0), |n| (n, height(n)))
}

pub(in crate::ui) fn downloads_height(ui: &Ui, w: f32, max_h: f32, v: &Downloads) -> f32 {
    download_rows(ui.s, w, max_h, v).1
}

/// `why` as it is shown.
pub(super) fn reason(why: &str) -> String {
    let why = head(clean(why).trim(), LINE_CHARS);
    if why.is_empty() { "Failed".to_string() } else { why }
}

pub(in crate::ui) fn draw_downloads(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &Downloads, hover: Hit) -> Hits {
    let (s, hair) = (ui.s, ui.hair);
    let mut hits = Hits::new();
    let (shown, h) = download_rows(s, r.w, r.h, v);
    if !fits(ui, r, h) {
        return hits;
    }
    let narrow = r.w < NARROW * s;
    quad(out, r, 0.0, SURFACE_1);
    quad(out, Rect::new(r.x, r.y, r.w, hair), 0.0, BORDER);
    let row_y = |k: usize| r.y + (BAND_PAD + k as f32 * DOWNLOAD_ROW) * s;
    let x = r.x + 34.0 * s;
    // The × is beside the first row; the others keep its room free too.
    let right = r.x + r.w - 6.0 * s - 26.0 * s;
    icon_button(ui, out, &mut hits, (right, row_y(0) + DOWNLOAD_ROW * s / 2.0), Glyph::Git(Icon::Cross), (Hit::DownloadsClear, hover), true);
    for (i, row) in v.rows.iter().take(shown).enumerate() {
        let (top, mid) = (row_y(i), row_y(i) + DOWNLOAD_ROW * s / 2.0);
        let mut end = right - 6.0 * s;
        let (icon, c, action) = match row.state {
            DownloadState::Going { .. } => (Icon::ArrowDown, BLUE, Some(("Cancel", Glyph::Git(Icon::Cross), Hit::DownloadCancel(i)))),
            DownloadState::Done { .. } => (Icon::Check, MINT, Some(("Show in Finder", Glyph::External, Hit::DownloadShow(i)))),
            DownloadState::Failed(_) => (Icon::Warning, DANGER, None),
        };
        // A × that stops this one and a × that clears all would look the
        // same side by side, so Cancel keeps its word where it can.
        if let Some((label, g, hit)) = action {
            let b = word_button(label);
            let w = widgets::button_width(ui, &b, ButtonSize::Toolbar);
            let word = !narrow || matches!(row.state, DownloadState::Going { .. });
            if word && end - w - 8.0 * s - x >= 60.0 * s {
                hits.push((widgets::button(ui, out, end - w, mid, &b, ButtonSize::Toolbar, hover == hit), hit));
                end -= w + 8.0 * s;
            } else if end - 34.0 * s - x >= 24.0 * s {
                icon_button(ui, out, &mut hits, (end - 26.0 * s, mid), g, (hit, hover), true);
                end -= 34.0 * s;
            }
        }
        let share = match row.state {
            DownloadState::Going { done, total: Some(total) } if total > 0 => Some((done as f64 / total as f64).clamp(0.0, 1.0) as f32),
            _ => None,
        };
        let cy = if share.is_some() { mid - 3.0 * s } else { mid };
        glyph(out, Glyph::Git(icon), r.x + 12.0 * s, cy - 7.0 * s, 14.0 * s, c);
        let room = end - x;
        if room <= 0.0 {
            continue;
        }
        if let Some(share) = share {
            let line = Rect::new(x, top + DOWNLOAD_ROW * s - 9.0 * s, room, 3.0 * s);
            quad(out, line, 1.5 * s, BORDER);
            quad(out, Rect { w: line.w * share, ..line }, (1.5 * s).min(line.w * share / 2.0), BLUE);
        }
        let (says, c, must) = match &row.state {
            DownloadState::Going { done, total } => (progress_words(*done, *total), DIM, false),
            DownloadState::Done { size } => (size_words(*size), DIM, false),
            DownloadState::Failed(why) => (reason(why), DANGER, true),
        };
        let name_room = room - trailing(ui, out, (x, cy, room), &says, c, must);
        let name = head(clean(&row.name).trim(), LINE_CHARS);
        let style = (Font::UiMedium, 13.0 * s, TEXT);
        let name = cut_middle(ui, &name, style.0, style.1, name_room);
        text(out, x, cy, name, style, Some(name_room));
    }
    if v.rows.len() > shown {
        let says = format!("+{} more", v.rows.len() - shown);
        let cy = row_y(shown) + MORE_ROW * s / 2.0;
        text_cut(ui, out, x, cy, &says, (Font::Ui, 12.0 * s, DIM), r.x + r.w - 12.0 * s - x);
    }
    hits
}

/// What a row says at its right end, in `room` from `x`, and the width
/// that takes with the gap before it. It is left out when little would be
/// left for the name, unless it `must` be said: then it is cut.
pub(super) fn trailing(ui: &mut Ui, out: &mut Vec<Prim>, (x, cy, room): (f32, f32, f32), says: &str, c: Rgba, must: bool) -> f32 {
    let s = ui.s;
    let style = (Font::Ui, 12.0 * s, c);
    let gap = 10.0 * s;
    let mut w = ui.width(says, style.0, style.1);
    if must {
        w = w.min(room * 0.55);
    }
    let left = room - w - gap;
    if says.is_empty() || left < if must { 24.0 } else { 80.0 } * s {
        return 0.0;
    }
    text_cut(ui, out, x + room - w, cy, says, style, w);
    w + gap
}
