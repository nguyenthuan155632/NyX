//! Fonts, shaping and how glyphs sit on their cells.

use super::*;

/// At font sizes where the advance is not a whole number of pixels, the
/// shaper's positions drift away from the cells (by up to a column every
/// two dozen on JetBrains Mono at 24 px). Snapped, every cluster starts at
/// its cell: plain text, a wide character, a mark on a letter, a ligature.
#[test]
fn row_glyphs_start_at_their_cells() {
    let mut fs = FontSystem::new();
    let fam = resolve_family(&fs, "JetBrainsMono Nerd Font").or_else(|| resolve_family(&fs, "Menlo"));
    // Each char and its column: "中" is two cells wide, the acute accent
    // sits on the "e" before it, "->" is a ligature in some fonts.
    let mut cells: Vec<(char, u16)> = "storing snow -> ".chars().zip(0..).collect();
    cells.extend([('中', 16), ('e', 18), ('\u{301}', 18)]);
    cells.extend(" and ice ".chars().zip(19..).chain("y".repeat(150).chars().zip(28..)));
    let mut text = String::new();
    let mut cols = Vec::new();
    for (c, col) in cells {
        text.push(c);
        cols.resize(text.len(), col);
    }
    for px in [20.0f32, 22.0, 24.0, 26.0, 28.0, 30.0, 34.0, 36.0] {
        let (advance, _) = shape_probe(&mut fs, fam.as_deref(), px, (px * 1.25).ceil());
        let m = CellMetrics { font_px: px, cell_w: advance.round(), cell_h: (px * 1.25).ceil() };
        let mut buf = row_buffer(m);
        buf.set_text(&text, &Attrs::new().family(family(fam.as_deref())), Shaping::Advanced, None);
        buf.shape_until_scroll(&mut fs, false);
        let mut snap = CellSnap::default();
        let mut seen = None;
        for run in buf.layout_runs() {
            for g in run.glyphs {
                let x = g.x + snap.shift(&cols, m.cell_w, g.start, g.x);
                if seen != Some(g.start) {
                    seen = Some(g.start);
                    let want = f32::from(cols[g.start]) * m.cell_w;
                    assert!((x - want).abs() < 0.01, "{px} px: {:?} at {x}, want {want}", &text[g.start..g.end]);
                }
            }
        }
    }
}

/// Emoji sequences the terminal keeps in one cell are shaped as one
/// colour glyph at that cell, and the text after them stays on its cells.
#[test]
fn emoji_sequences_draw_as_one_glyph() {
    let mut fs = crate::startup::load_fonts();
    let fam = resolve_family(&fs, "Menlo");
    let cell_h = natural_height(&mut fs, fam.as_deref(), 28.0);
    let (advance, _) = shape_probe(&mut fs, fam.as_deref(), 28.0, cell_h);
    let m = CellMetrics { font_px: 28.0, cell_w: advance.round(), cell_h };
    let seqs = ["👍🏽", "🇻🇳", "👨\u{200D}👩\u{200D}👧", "❤\u{FE0F}"];
    let mut term = Terminal::new(40, 2, nyx_vt::Config::default());
    term.advance(format!("|{}|", seqs.join("|")).as_bytes());
    let theme = crate::config::Colors::default().theme();
    let key = SnapKey { metrics: m, baseline: 20.0, focused: true, link: None };
    let cur = CursorDraw { at: None, shape: CursorShape::Hidden, color: theme.cursor };
    let mut row = RowSnap::default();
    row.copy(&term, 0, &theme, key, &cur, &mut Rects(Vec::new()), &mut None);
    let default = Attrs::new().family(family(fam.as_deref()));
    let buf = shape_row(&mut fs, &row, m, &default);
    let mut glyphs = Vec::new();
    let mut snap = CellSnap::default();
    for run in buf.layout_runs() {
        for g in run.glyphs {
            let x = g.x + snap.shift(&row.cols, m.cell_w, g.start, g.x);
            let face = fs.db().face(g.font_id).map(|f| f.post_script_name.clone()).unwrap_or_default();
            glyphs.push((row.text[g.start..g.end].to_string(), x, g.w, face));
        }
    }
    // Bars at columns 0, 3, 6, 9, 12; each emoji between them is one
    // glyph from the colour font, about two cells wide.
    let bars: Vec<f32> = glyphs.iter().filter(|g| g.0 == "|").map(|g| g.1).collect();
    assert_eq!(bars, [0.0, 3.0, 6.0, 9.0, 12.0].map(|c| c * m.cell_w), "{glyphs:?}");
    for (i, seq) in seqs.iter().enumerate() {
        // Ignore empty glyphs some fonts give a variation selector.
        let hits: Vec<_> =
            glyphs.iter().filter(|g| seq.contains(g.0.as_str()) && g.0 != "|" && g.2 > 0.0).collect();
        assert_eq!(hits.len(), 1, "{seq:?}: {glyphs:?}");
        let g = hits[0];
        assert_eq!(&g.0, seq);
        assert!(g.3.contains("Emoji"), "{seq:?}: {g:?}");
        assert_eq!(g.1, (3 * i + 1) as f32 * m.cell_w, "{seq:?}");
        assert!(g.2 > 1.5 * m.cell_w && g.2 < 2.5 * m.cell_w, "{seq:?}: width {} cell {}", g.2, m.cell_w);
    }
}

/// A glyph of a shaped row: its text, glyph id, the glyph the font maps
/// its first char to, its snapped x, and the x range its ink covers.
#[derive(Debug)]
struct RowGlyph {
    text: String,
    id: u16,
    plain: u16,
    x: f32,
    ink: Option<(f32, f32)>,
}

/// Copies row 0 of a terminal fed `input` (cursor drawn at `cursor` as a
/// block) and shapes it as a frame would, ligatures on or off.
fn ligature_row(
    fs: &mut FontSystem,
    fam: &str,
    m: CellMetrics,
    input: &str,
    cursor: Option<usize>,
    ligatures: bool,
) -> Vec<RowGlyph> {
    let mut term = Terminal::new(40, 2, nyx_vt::Config::default());
    term.advance(input.as_bytes());
    let theme = crate::config::Colors::default().theme();
    let key = SnapKey { metrics: m, baseline: 20.0, focused: true, link: None };
    let at = cursor.map(|x| (0, x));
    let shape = if at.is_some() { CursorShape::Block } else { CursorShape::Hidden };
    let cur = CursorDraw { at, shape, color: theme.cursor };
    let mut row = RowSnap::default();
    row.copy(&term, 0, &theme, key, &cur, &mut Rects(Vec::new()), &mut None);
    let default = Attrs::new().family(Family::Name(fam)).font_features(features(ligatures));
    let buf = shape_row(fs, &row, m, &default);
    let mut swash = SwashCache::new();
    let mut snap = CellSnap::default();
    let mut out = Vec::new();
    for run in buf.layout_runs() {
        for g in run.glyphs {
            let dx = snap.shift(&row.cols, m.cell_w, g.start, g.x);
            let p = g.physical((dx, 0.0), 1.0);
            let ink = swash
                .get_image_uncached(fs, p.cache_key)
                .filter(|i| i.placement.width > 0)
                .map(|i| {
                    let x0 = p.x as f32 + i.placement.left as f32;
                    (x0, x0 + i.placement.width as f32)
                });
            let font = fs.get_font(g.font_id, g.font_weight).unwrap();
            let text = &row.text[g.start..g.end];
            let plain = font.as_swash().charmap().map(text.chars().next().unwrap());
            out.push(RowGlyph { text: text.into(), id: g.glyph_id, plain, x: g.x + dx, ink });
        }
    }
    out
}

/// Ligatures (in fonts that have them) draw across their cells and
/// leave the grid alone: every glyph starts at its cell and the text
/// after them does not drift. They never join cells of different
/// styles, nor the block cursor, and can be turned off.
#[test]
fn ligatures_stay_on_their_cells() {
    let mut fs = crate::startup::load_fonts();
    let Some(fam) = ["JetBrainsMono Nerd Font", "JetBrains Mono", "Fira Code"]
        .into_iter()
        .find_map(|name| resolve_family(&fs, name))
    else {
        eprintln!("skipped: no font with coding ligatures installed");
        return;
    };
    let cell_h = natural_height(&mut fs, Some(&fam), 28.0);
    let (advance, _) = shape_probe(&mut fs, Some(&fam), 28.0, cell_h);
    let m = CellMetrics { font_px: 28.0, cell_w: advance.round(), cell_h };
    let at = |col: usize| col as f32 * m.cell_w;
    // (shaped, plain) glyph ids of the glyphs drawing `text`.
    let cell = |row: &[RowGlyph], text: &str| -> Vec<(u16, u16)> {
        row.iter().filter(|g| g.text == text).map(|g| (g.id, g.plain)).collect()
    };
    let ligated = |row: &[RowGlyph], text: &str| cell(row, text).iter().any(|(id, plain)| id != plain);

    let row = ligature_row(&mut fs, &fam, m, "a -> b != c >= d", None, true);
    // "a -> b != c >= d": every glyph at its cell, "d" at column 15.
    for (i, g) in row.iter().filter(|g| !g.text.trim().is_empty()).enumerate() {
        let col = [0, 2, 3, 5, 7, 8, 10, 12, 13, 15][i];
        assert_eq!(g.x, at(col), "{g:?}");
    }
    assert!(ligated(&row, "-") && ligated(&row, ">"), "{row:?}");
    assert!(ligated(&row, "!") && ligated(&row, "="), "{row:?}");
    // The arrow is drawn over both its cells (columns 2 and 3).
    let ink: Vec<_> = row.iter().filter(|g| g.x == at(3)).filter_map(|g| g.ink).collect();
    let (x0, x1) = ink.iter().fold((f32::MAX, f32::MIN), |(a, b), i| (a.min(i.0), b.max(i.1)));
    assert!(x0 < at(2) + m.cell_w / 2.0 && x1 > at(3) + m.cell_w / 2.0, "{ink:?} {row:?}");
    assert!(x0 >= at(2) - 1.0 && x1 <= at(4) + 1.0, "{ink:?} {row:?}");

    // A colour change between "-" and ">" keeps them apart.
    let row = ligature_row(&mut fs, &fam, m, "a -\x1b[31m> b", None, true);
    assert!(!ligated(&row, "-") && !ligated(&row, ">"), "{row:?}");
    assert_eq!(row.iter().find(|g| g.text == "b").map(|g| g.x), Some(at(5)), "{row:?}");
    // So does a block cursor on the "-"; with it elsewhere they join.
    let row = ligature_row(&mut fs, &fam, m, "a -> b", Some(2), true);
    assert!(!ligated(&row, "-") && !ligated(&row, ">"), "{row:?}");
    let row = ligature_row(&mut fs, &fam, m, "a -> b", Some(6), true);
    assert!(ligated(&row, ">"), "{row:?}");

    // Turned off: the plain glyphs, on the same cells.
    let row = ligature_row(&mut fs, &fam, m, "a -> b != c", None, false);
    assert!(row.iter().all(|g| g.id == g.plain || g.text.trim().is_empty()), "{row:?}");
    assert_eq!(row.iter().find(|g| g.text == "c").map(|g| g.x), Some(at(10)), "{row:?}");
}

/// PostScript name of the face drawing each character of `text`.
fn faces(fs: &mut FontSystem, text: &str, font: Font) -> Vec<(String, String)> {
    let ui = resolve_family(fs, ".SF NS");
    let buf = label_buffer(fs, ui.as_deref(), Some("Menlo"), text, font, 24.0);
    let mut out = Vec::new();
    for run in buf.layout_runs() {
        for g in run.glyphs {
            let face = fs.db().face(g.font_id).map(|f| f.post_script_name.clone());
            out.push((text[g.start..g.end].to_string(), face.unwrap_or_default()));
        }
    }
    out
}

#[test]
fn symbols_draw_as_text_and_emoji_in_colour() {
    let mut fs = FontSystem::new();
    let emoji = |faces: &[(String, String)], ch: &str| {
        faces.iter().find(|(t, _)| t == ch).unwrap().1.contains("Emoji")
    };
    for font in [Font::UiMedium, Font::UiBold, Font::Ui, Font::Mono, Font::MonoBold] {
        let f = faces(&mut fs, "✳ Text ❤ ☀ 😀 ✳\u{FE0F}", font);
        assert!(!emoji(&f, "✳"), "{font:?} {f:?}");
        assert!(!emoji(&f, "❤"), "{font:?} {f:?}");
        assert!(!emoji(&f, "☀"), "{font:?} {f:?}");
        assert!(emoji(&f, "😀"), "{font:?} {f:?}");
        assert!(f.last().unwrap().1.contains("Emoji"), "{font:?} {f:?}");
    }
}

/// A row whose wide characters fall back from the generic monospace
/// family (what a configured font that is not installed resolves to)
/// is laid out at a finite position, so it is drawn. macOS's bitmap-only
/// "GB18030 Bitmap" face used to be picked for Han characters there, and
/// its missing metrics put the whole row at NaN.
#[test]
fn rows_with_cjk_fallback_are_laid_out() {
    let mut fs = crate::startup::load_fonts();
    for fam in [None, resolve_family(&fs, "Menlo")] {
        let cell_h = natural_height(&mut fs, fam.as_deref(), 28.0);
        let (advance, _) = shape_probe(&mut fs, fam.as_deref(), 28.0, cell_h);
        let m = CellMetrics { font_px: 28.0, cell_w: advance.round(), cell_h };
        for text in ["Wide: 中文字符ABC中", "Tiếng Việt: xin chào thế giới — 日本語 한국어"] {
            let mut buf = row_buffer(m);
            buf.set_text(text, &Attrs::new().family(family(fam.as_deref())), Shaping::Advanced, None);
            buf.shape_until_scroll(&mut fs, false);
            let runs: Vec<_> = buf.layout_runs().collect();
            assert_eq!(runs.len(), 1, "{fam:?} {text}");
            assert!(runs[0].line_y.is_finite(), "{fam:?} {text}: line at {}", runs[0].line_y);
            assert!(runs[0].glyphs.iter().all(|g| g.y.is_finite()), "{fam:?} {text}");
        }
    }
}

/// With the default font (Menlo), powerline separators in a prompt are
/// drawn as shapes filling the cell, not as glyphs from whatever
/// private-use font fallback finds.
#[test]
fn powerline_separators_with_the_default_font() {
    let mut fs = crate::startup::load_fonts();
    let fam = resolve_family(&fs, "Menlo");
    let cell_h = natural_height(&mut fs, fam.as_deref(), 26.0);
    let (advance, _) = shape_probe(&mut fs, fam.as_deref(), 26.0, cell_h);
    let m = CellMetrics { font_px: 26.0, cell_w: advance.round(), cell_h };
    let mut term = Terminal::new(20, 2, nyx_vt::Config::default());
    term.advance("\x1b[44m ~ \x1b[34;49m\u{E0B0}\x1b[0m \u{E0B1}\u{E0B2}\u{E0B3}\u{E0B4}\u{E0B5}\u{E0B6}\u{E0B7}".as_bytes());
    let theme = crate::config::Colors::default().theme();
    let key = SnapKey { metrics: m, baseline: 20.0, focused: true, link: None };
    let cur = CursorDraw { at: None, shape: CursorShape::Hidden, color: theme.cursor };
    let mut row = RowSnap::default();
    let mut rects = Rects(Vec::new());
    row.copy(&term, 0, &theme, key, &cur, &mut rects, &mut None);
    assert!(!row.text.chars().any(private_use), "{:?}", row.text);
    let shapes: Vec<_> = row.fore.iter().filter(|r| r.shape != Shape::Rect).collect();
    assert_eq!(shapes.len(), 8);
    for (r, col) in shapes.iter().zip([3, 5, 6, 7, 8, 9, 10, 11]) {
        let x = col as f32 * m.cell_w;
        assert_eq!((r.x0, r.y0, r.x1, r.y1), (x, 0.0, x + m.cell_w, m.cell_h.round()));
    }
}

/// Other Powerline and Nerd Font icons the main font lacks come from an
/// installed Nerd Font, never from Al Bayan's private-use face.
#[test]
fn nerd_font_icons_never_use_al_bayan() {
    let mut fs = crate::startup::load_fonts();
    let nerd = nerd_family(&fs).map(str::to_owned);
    // Branch, lock, folder, terminal, a Material Design icon.
    for text in ["\u{E0A0}", "\u{E0A2}", "\u{F07B}", "\u{F120}", "\u{F0A0B}"] {
        for (_, face) in faces(&mut fs, text, Font::Mono) {
            assert!(!face.starts_with(".AlBayan"), "{text:?} drawn from {face}");
            if let Some(nerd) = &nerd {
                let family = fs
                    .db()
                    .faces()
                    .find(|f| f.post_script_name == face)
                    .map(|f| f.families.iter().any(|(n, _)| n == nerd));
                assert_eq!(family, Some(true), "{text:?} drawn from {face}, not {nerd}");
            }
        }
    }
}

/// Words shaped before are kept, whatever way they were read: a bracket in
/// right-to-left text is the other way round from the same one in English.
#[test]
fn kept_words_do_not_change_what_a_row_shows() {
    let rows = [
        "fn add(a: u32) -> u32 { ( a ) + ( 1 ) } => <= != ... [ x ]",
        "שלום ( עולם ) [ 12 ] <= abc ( שלום ) ...",
        "abc ( def ) שלום ( עולם ) [ x ] ( ghi )",
        "مرحبا ( بالعالم ) { 34 } ( abc )",
        "a <= b < c -> d",
        "שלום <= עולם < שלום -> עולם",
        "abc <= def שלום <= עולם < abc < def",
        "日本語 ( かな ) => 中文 [ 5 ]",
        "naïve ( e\u{301} ) 👍🏽 🇻🇳 ❤\u{FE0F} \u{E0B0} \u{F418} ( ✓ )",
    ];
    let theme = crate::config::Colors::default().theme();
    let mut fs = crate::startup::load_fonts();
    let fam = resolve_family(&fs, "Menlo");
    let m = CellMetrics { font_px: 28.0, cell_w: 17.0, cell_h: 34.0 };
    let default = Attrs::new().family(family(fam.as_deref())).font_features(features(true));
    let glyphs = |fs: &mut FontSystem, text: &str| {
        let mut term = Terminal::new(80, 2, nyx_vt::Config::default());
        term.advance(text.as_bytes());
        let key = SnapKey { metrics: m, baseline: 20.0, focused: true, link: None };
        let cur = CursorDraw { at: None, shape: CursorShape::Hidden, color: theme.cursor };
        let mut row = RowSnap::default();
        row.copy(&term, 0, &theme, key, &cur, &mut Rects(Vec::new()), &mut None);
        let buf = shape_row(fs, &row, m, &default);
        let run = |r: cosmic_text::LayoutRun| {
            r.glyphs.iter().map(|g| (g.start, g.end, g.font_id, g.glyph_id, g.x, g.y, g.w, g.color_opt)).collect::<Vec<_>>()
        };
        buf.layout_runs().flat_map(run).collect::<Vec<_>>()
    };
    let alone = rows.map(|text| {
        fs.shape_run_cache = Default::default();
        glyphs(&mut fs, text)
    });
    for first in 0..rows.len() {
        fs.shape_run_cache = Default::default();
        for i in (first..rows.len()).chain(0..first) {
            assert!(glyphs(&mut fs, rows[i]) == alone[i], "{:?} after {:?}", rows[i], rows[first]);
        }
    }
}
