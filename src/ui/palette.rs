//! The palettes over the panes: the file finder and the command history.

use super::*;

/// `n` with thousands separators: 40,312.
pub(super) fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `text` from (`x`, `y`), with the bytes at `hits` (sorted) drawn in `hi`, cut at
/// `max` wide. A label has one colour, so each run is a label of its own.
fn highlighted(ui: &mut Ui, (x, y): (f32, f32), text: &str, hits: &[usize], style: Style, hi: Rgba, max: f32) {
    let (font, size, color) = style;
    if hits.is_empty() {
        label(&mut ui.over, x, y, text, style, Some(max));
        return;
    }
    let end = x + max.max(0.0);
    let mut cx = x;
    let mut start = 0;
    let mut on = hits.first() == Some(&0);
    let cut = |ui: &mut Ui, cx: &mut f32, run: &str, on: bool| {
        if run.is_empty() || *cx >= end {
            return;
        }
        let w = ui.width(run, font, size);
        label(&mut ui.over, *cx, y, run, (font, size, if on { hi } else { color }), Some(end - *cx));
        *cx += w;
    };
    for (i, _) in text.char_indices().skip(1) {
        let hit = hits.binary_search(&i).is_ok();
        if hit != on {
            cut(ui, &mut cx, &text[start..i], on);
            start = i;
            on = hit;
        }
    }
    cut(ui, &mut cx, &text[start..], on);
}

/// The frame of a palette over the panes (the finder, the history): where
/// its parts went.
struct Palette {
    panel: Rect,
    /// The right edge of its content.
    right: f32,
    /// The middle of the search row, and where the query starts.
    cy: f32,
    qx: f32,
    /// The esc chip at the right of the search row.
    esc: Rect,
    /// The rule under the search row.
    sep: f32,
    /// Rows the panel has room for (at least one, for a note).
    rows: usize,
}

/// Draws a palette with `shown` rows (fewer than `finder_rows`): the shade
/// over the panes, the panel (`hit`), the magnifier, the esc chip and the
/// rule under the search row.
fn palette(ui: &mut Ui, st: &UiState, shown: usize, hit: Hit) -> Palette {
    let (s, hair) = (ui.s, ui.hair);
    let c = content_rect(st.width, st.height, s);
    quad(&mut ui.over, c, 0.0, rgb(0x04060C, 0.46));
    let fixed = finder_chrome(s, hair);
    let rows = shown.max(1);
    let w = (FINDER_W * s).min(st.width - 32.0 * s).max(0.0);
    let panel = Rect::new((st.width - w) / 2.0, c.y + 56.0 * s, w, fixed + rows as f32 * ROW_H * s);
    framed(&mut ui.over, panel, 14.0 * s, rgb(0x121726, 0.86), white(0.16), hair);
    ui.hits.push((panel, hit));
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
    let sep = panel.y + hair + 58.0 * s;
    quad(&mut ui.over, Rect::new(panel.x, sep, panel.w, hair), 0.0, white(0.09));
    Palette { panel, right, cy, qx: mx + 29.0 * s, esc, sep, rows }
}

/// The query of a palette, or `hint` while it is empty, with the caret,
/// ending at `end`.
fn palette_query(ui: &mut Ui, p: &Palette, end: f32, query: &str, hint: &str) {
    let s = ui.s;
    let (qx, cy) = (p.qx, p.cy);
    let qmax = (end - 12.0 * s - qx).max(0.0);
    let qsize = 15.0 * s;
    let mut caret = qx;
    if query.is_empty() {
        label(&mut ui.over, qx, cy, hint, (Font::Ui, qsize, MUTED), Some(qmax));
    } else {
        caret += ui.width(query, Font::Ui, qsize).min(qmax) + 1.0 * s;
        label(&mut ui.over, qx, cy, query, (Font::Ui, qsize, BRIGHT), Some(qmax));
    }
    quad(&mut ui.over, Rect::new(caret, cy - 9.0 * s, 1.5 * s, 18.0 * s), 0.0, MINT);
}

/// What an empty palette says, where its first row would be.
fn palette_note(ui: &mut Ui, p: &Palette, text: &str) {
    let s = ui.s;
    let y = p.sep + ui.hair + 8.0 * s;
    let x = p.panel.x + 21.0 * s;
    label(&mut ui.over, x, y + ROW_H * s / 2.0, text, (Font::Ui, 13.0 * s, MUTED), Some((p.right - x).max(0.0)));
}

/// The background of a palette's row, selected or under the mouse (`hit`).
fn palette_row(ui: &mut Ui, row: Rect, selected: bool, hit: Hit) {
    let s = ui.s;
    if selected {
        framed(&mut ui.over, row, 10.0 * s, mint(0.14), mint(0.34), ui.hair);
    } else if ui.hover == hit {
        quad(&mut ui.over, row, 10.0 * s, white(0.05));
    }
    ui.hits.push((row, hit));
}

/// The rule over a palette's footer; the left of the footer, its middle
/// and its text size.
fn palette_footer(ui: &mut Ui, p: &Palette) -> (f32, f32, f32) {
    let (s, hair) = (ui.s, ui.hair);
    let foot = p.sep + hair + (16.0 + p.rows as f32 * ROW_H) * s;
    quad(&mut ui.over, Rect::new(p.panel.x, foot, p.panel.w, hair), 0.0, white(0.09));
    (p.panel.x + 18.0 * s, foot + hair + 17.0 * s, 11.5 * s)
}

/// The count at the right of a palette's footer, from `x` to `right`; it
/// loses what follows `·`, then is cut, when it does not fit. Returns where
/// it starts.
fn palette_count(ui: &mut Ui, (x, right): (f32, f32), fcy: f32, fsize: f32, count: String) -> f32 {
    let mut count = count;
    if ui.width(&count, Font::Ui, fsize) > right - x
        && let Some((short, _)) = count.split_once(" · ")
    {
        count = short.to_string();
    }
    let cw = ui.width(&count, Font::Ui, fsize).min((right - x).max(0.0));
    let count_x = right - cw;
    label(&mut ui.over, count_x, fcy, count, (Font::Ui, fsize, MINT), Some(cw));
    count_x
}

/// The left of a palette's footer, up to the count at `count_x`: where it
/// looks (`place`), then `hint` when there is room.
fn palette_place(ui: &mut Ui, (x, count_x): (f32, f32), fcy: f32, fsize: f32, place: &str, hint: &str) {
    let s = ui.s;
    let hw = ui.width(hint, Font::Ui, fsize);
    let room = count_x - 16.0 * s - x;
    if room > 0.0 {
        label(&mut ui.over, x, fcy, place, (Font::UiMedium, fsize, DIM), Some(room));
        let hx = if place.is_empty() { x } else { x + ui.width(place, Font::UiMedium, fsize) + 14.0 * s };
        if hx + hw <= count_x - 16.0 * s {
            label(&mut ui.over, hx, fcy, hint, (Font::Ui, fsize, MUTED), None);
        }
    }
}

pub(super) fn finder(ui: &mut Ui, st: &UiState, f: &FinderView) {
    let s = ui.s;
    // Rows shrink to fit short windows.
    let count = if f.text { f.lines.len() } else { f.items.len() };
    let shown = count.min(finder_rows(st.height, s));
    let p = palette(ui, st, shown, Hit::Finder);
    let (panel, right, cy, sep) = (p.panel, p.right, p.cy, p.sep);
    let end = finder_header(ui, f, cy, p.esc.x - 10.0 * s, p.qx + 120.0 * s);
    let hint = if f.text { "Search in files…" } else { "Open a file…" };
    palette_query(ui, &p, end, &f.query, hint);

    // Rows.
    let mut y = sep + ui.hair + 8.0 * s;
    let row_w = (panel.w - 16.0 * s).max(0.0);
    if shown == 0 {
        let empty = if f.text {
            if f.error.is_some() {
                "The query is not a valid regular expression"
            } else if f.query.chars().count() < 2 {
                "Type two characters or more to search the files"
            } else if f.searching {
                "Searching…"
            } else {
                "No matches"
            }
        } else if f.total > 0 {
            "No matching files"
        } else if f.scanning {
            "Looking for files…"
        } else {
            "No files here"
        };
        palette_note(ui, &p, empty);
    }
    if f.text {
        for (k, line) in f.lines.iter().take(shown).enumerate() {
            let row = Rect::new(panel.x + 8.0 * s, y + k as f32 * ROW_H * s, row_w, ROW_H * s);
            finder_line(ui, row, f.first + k, f.selected, line);
        }
    }
    for (k, item) in f.items.iter().take(if f.text { 0 } else { shown }).enumerate() {
        let i = f.first + k;
        let row = Rect::new(panel.x + 8.0 * s, y, row_w, ROW_H * s);
        y += ROW_H * s;
        let sel = i == f.selected;
        palette_row(ui, row, sel, Hit::FinderItem(i));
        let rcy = row.y + row.h / 2.0;
        let badge = Rect::new(row.x + 11.0 * s, rcy - 14.0 * s, 30.0 * s, 28.0 * s);
        let (bfill, bcolor) = if sel { (mint(0.22), MINT) } else { (white(0.08), STATUS) };
        quad(&mut ui.over, badge, 8.0 * s, bfill);
        let bsize = if item.badge.chars().count() > 3 { 8.5 } else { 10.0 } * s;
        let bw = ui.width(&item.badge, Font::MonoBold, bsize);
        let bx = badge.x + (badge.w - bw) / 2.0;
        label(&mut ui.over, bx, rcy, item.badge.as_str(), (Font::MonoBold, bsize, bcolor), Some(badge.w));

        let tx = badge.x + badge.w + 12.0 * s;
        let mut max = row.x + row.w - 13.0 * s - tx;
        if item.recent {
            let rsize = 10.5 * s;
            let rw = ui.width("recent", Font::Ui, rsize);
            let rx = row.x + row.w - 13.0 * s - rw;
            label(&mut ui.over, rx, rcy, "recent", (Font::Ui, rsize, if sel { mint(0.85) } else { MUTED }), None);
            max = (rx - 10.0 * s - tx).max(0.0);
        }
        let tcolor = if sel { BRIGHT } else { ROW_TITLE };
        let name = (Font::UiMedium, 13.5 * s, tcolor);
        highlighted(ui, (tx, row.y + 15.5 * s), &item.name, &item.name_hits, name, MINT, max);
        let dir = if item.dir.is_empty() { "." } else { item.dir.as_str() };
        let sub = (Font::Ui, 11.5 * s, MUTED);
        highlighted(ui, (tx, row.y + 31.5 * s), dir, &item.dir_hits, sub, mint(0.85), max);
    }

    // Footer: the root on the left, the count on the right.
    let (x, fcy, fsize) = palette_footer(ui, &p);
    if let Some(err) = f.error.as_deref().filter(|_| f.text) {
        label(&mut ui.over, x, fcy, err, (Font::Ui, fsize, RED), Some((right - x).max(0.0)));
        return;
    }
    let count = if f.text {
        finder_text_count(f)
    } else {
        let mut count = format!("{} / {}", thousands(f.matched), thousands(f.total));
        if f.scanning {
            count.push_str(" · scanning…");
        } else if f.capped {
            count.push_str(&format!(" · stopped at {}", thousands(f.total)));
        }
        count
    };
    let count_x = palette_count(ui, (x, right), fcy, fsize, count);
    let hint = if f.text { "↩ opens at the line" } else { "↩ opens in a new tab" };
    palette_place(ui, (x, count_x), fcy, fsize, &f.root, hint);
}

/// The history palette: the commands newest first, each on one line with
/// how long ago it ran at the right.
pub(super) fn history(ui: &mut Ui, st: &UiState, h: &HistoryView) {
    let s = ui.s;
    let shown = h.items.len().min(finder_rows(st.height, s));
    let p = palette(ui, st, shown, Hit::History);
    palette_query(ui, &p, p.esc.x - 10.0 * s, &h.query, "Search the command history…");

    let y = p.sep + ui.hair + 8.0 * s;
    let row_w = (p.panel.w - 16.0 * s).max(0.0);
    if shown == 0 {
        let empty = match &h.note {
            Some(note) => note.as_str(),
            None if h.loading => "Reading the history…",
            None if h.total > 0 => "No matching commands",
            None => "The history is empty",
        };
        palette_note(ui, &p, empty);
    }
    for (k, item) in h.items.iter().take(shown).enumerate() {
        let i = h.first + k;
        let row = Rect::new(p.panel.x + 8.0 * s, y + k as f32 * ROW_H * s, row_w, ROW_H * s);
        let sel = i == h.selected;
        palette_row(ui, row, sel, Hit::HistoryItem(i));
        let rcy = row.y + row.h / 2.0;
        let tx = row.x + 14.0 * s;
        let end = row.x + row.w - 13.0 * s;
        let mut max = (end - tx).max(0.0);
        if !item.age.is_empty() {
            let asize = 11.5 * s;
            let aw = ui.width(&item.age, Font::Ui, asize);
            let ax = end - aw;
            if ax - 12.0 * s > tx {
                let color = if sel { mint(0.85) } else { MUTED };
                label(&mut ui.over, ax, rcy, item.age.as_str(), (Font::Ui, asize, color), Some(aw));
                max = ax - 12.0 * s - tx;
            }
        }
        let size = 13.0 * s;
        let text = ellipsize(ui, &item.command, Font::Mono, size, max);
        // Marks past the cut go with it.
        let kept = if text == item.command { text.len() } else { text.len() - "…".len() };
        let hits: Vec<usize> = item.hits.iter().copied().filter(|&b| b < kept).collect();
        let color = if sel { BRIGHT } else { ROW_TITLE };
        highlighted(ui, (tx, rcy), &text, &hits, (Font::Mono, size, color), MINT, max);
    }

    // Footer: the file on the left, the count on the right.
    let (x, fcy, fsize) = palette_footer(ui, &p);
    let count = history_count(h);
    let count_x = palette_count(ui, (x, p.right), fcy, fsize, count);
    palette_place(ui, (x, count_x), fcy, fsize, &h.source, "↩ puts it at the prompt");
}

/// The count of the history palette: "1,234 commands", "12 of 1,234", or
/// "reading…" before the file is in.
pub(super) fn history_count(h: &HistoryView) -> String {
    let n = |k: usize| format!("{} {}", thousands(k), if k == 1 { "command" } else { "commands" });
    if h.loading {
        "reading…".into()
    } else if h.query.trim().is_empty() {
        n(h.total)
    } else {
        format!("{} of {}", thousands(h.matched), n(h.total))
    }
}

/// The count of the search in files: "1,204 matches in 31 files", "5,000+
/// …" at the limit, "· searching…" while it runs; empty for a short query.
fn finder_text_count(f: &FinderView) -> String {
    if f.query.chars().count() < 2 {
        return String::new();
    }
    let plus = if f.found_capped { "+" } else { "" };
    let mut count = format!(
        "{}{plus} {} in {} {}",
        thousands(f.found),
        if f.found == 1 { "match" } else { "matches" },
        thousands(f.files),
        if f.files == 1 { "file" } else { "files" }
    );
    if f.searching {
        count.push_str(" · searching…");
    } else if f.capped {
        count.push_str(&format!(" · in the first {} files", thousands(f.total)));
    }
    count
}

/// The right of the finder's search row, ending at `end`: the toggles of
/// text mode, then the Files and Text tabs. Returns where they start; they
/// are left out when that would be left of `min`.
fn finder_header(ui: &mut Ui, f: &FinderView, cy: f32, end: f32, min: f32) -> f32 {
    let s = ui.s;
    let size = 11.5 * s;
    let h = 22.0 * s;
    let pad = 9.0 * s;
    let tabs = [("Files", false), ("Text", true)];
    let tab_w: Vec<f32> = tabs.iter().map(|(t, _)| ui.width(t, Font::UiMedium, size) + 2.0 * pad).collect();
    let opts = [("Aa", "⌥C"), ("ab", "⌥W"), (".*", "⌥R")];
    let opt_w = 26.0 * s;
    let mut need = tab_w.iter().sum::<f32>() + 4.0 * s;
    if f.text {
        need += 3.0 * (opt_w + 4.0 * s) + 8.0 * s;
    }
    let start = end - need;
    if start < min {
        return end + 10.0 * s;
    }
    let mut x = start;
    if f.text {
        for (k, (t, _)) in opts.iter().enumerate() {
            let r = Rect::new(x, cy - h / 2.0, opt_w, h);
            let on = f.options[k];
            let hover = ui.hover == Hit::FinderOption(k as u8);
            match (on, hover) {
                (true, _) => framed(&mut ui.over, r, 6.0 * s, mint(0.18), mint(0.5), ui.hair),
                (false, true) => quad(&mut ui.over, r, 6.0 * s, white(0.08)),
                (false, false) => {}
            }
            let tw = ui.width(t, Font::MonoBold, size);
            let color = if on { MINT } else { DIM };
            label(&mut ui.over, r.x + (r.w - tw) / 2.0, cy, *t, (Font::MonoBold, size, color), None);
            ui.hits.push((r, Hit::FinderOption(k as u8)));
            x += opt_w + 4.0 * s;
        }
        x += 8.0 * s;
    }
    // The two tabs in one rounded track.
    let track = Rect::new(x, cy - h / 2.0 - 2.0 * s, tab_w.iter().sum::<f32>() + 4.0 * s, h + 4.0 * s);
    quad(&mut ui.over, track, 8.0 * s, white(0.06));
    let mut tx = x + 2.0 * s;
    for ((t, text), w) in tabs.iter().zip(&tab_w) {
        let r = Rect::new(tx, cy - h / 2.0, *w, h);
        let on = f.text == *text;
        if on {
            quad(&mut ui.over, r, 6.0 * s, white(0.14));
        } else if ui.hover == Hit::FinderMode(*text) {
            quad(&mut ui.over, r, 6.0 * s, white(0.07));
        }
        let color = if on { BRIGHT } else { MUTED };
        label(&mut ui.over, r.x + pad, cy, *t, (Font::UiMedium, size, color), None);
        ui.hits.push((r, Hit::FinderMode(*text)));
        tx += w;
    }
    start
}

/// Row `i` of the search in files: the line number in the badge, the line
/// with its matches lit, the file under it.
fn finder_line(ui: &mut Ui, row: Rect, i: usize, selected: usize, line: &FinderLine) {
    let s = ui.s;
    let sel = i == selected;
    palette_row(ui, row, sel, Hit::FinderItem(i));
    let rcy = row.y + row.h / 2.0;
    let number = line.line.to_string();
    let bsize = 10.0 * s;
    let bw = ui.width(&number, Font::MonoBold, bsize);
    let badge_w = (bw + 12.0 * s).max(30.0 * s);
    let badge = Rect::new(row.x + 11.0 * s, rcy - 14.0 * s, badge_w, 28.0 * s);
    let (bfill, bcolor) = if sel { (mint(0.22), MINT) } else { (white(0.08), STATUS) };
    quad(&mut ui.over, badge, 8.0 * s, bfill);
    label(&mut ui.over, badge.x + (badge.w - bw) / 2.0, rcy, number, (Font::MonoBold, bsize, bcolor), Some(badge.w));
    let tx = badge.x + badge.w + 12.0 * s;
    let max = (row.x + row.w - 13.0 * s - tx).max(0.0);
    let tcolor = if sel { BRIGHT } else { ROW_TITLE };
    highlighted(ui, (tx, row.y + 15.5 * s), &line.text, &line.hits, (Font::Mono, 12.5 * s, tcolor), MINT, max);
    label(&mut ui.over, tx, row.y + 31.5 * s, line.path.as_str(), (Font::Ui, 11.5 * s, MUTED), Some(max));
}

/// The design's 17px magnifier, its top-left corner at (`x`, `y`).
pub(super) fn magnifier(out: &mut Vec<Prim>, x: f32, y: f32, s: f32) {
    framed(out, Rect::new(x + 1.9 * s, y + 1.9 * s, 12.2 * s, 12.2 * s), 6.1 * s, NONE, MUTED, 1.5 * s);
    for t in [12.4, 13.5, 14.6, 15.4] {
        let d = Rect::new(x + (t - 0.8) * s, y + (t - 0.8) * s, 1.6 * s, 1.6 * s);
        quad(out, d, 0.8 * s, MUTED);
    }
}
