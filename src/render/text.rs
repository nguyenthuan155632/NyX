//! Fonts and shaping: families and fallbacks, labels, terminal rows, and
//! shaped text turned into glyph instances.

use super::*;

/// Returns the exact installed family name matching `name`.
pub(super) fn resolve_family(fs: &FontSystem, name: &str) -> Option<String> {
    fs.db().faces().find_map(|face| {
        face.families
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(n, _)| n.clone())
    })
}

pub(super) fn family(name: Option<&str>) -> Family<'_> {
    name.map_or(Family::Monospace, Family::Name)
}

/// Line height the font itself asks for; powerline glyphs are drawn to fill it.
pub(super) fn natural_height(fs: &mut FontSystem, fam: Option<&str>, font_px: f32) -> f32 {
    let fallback = (font_px * 1.2).ceil();
    let mut buf = Buffer::new_empty(Metrics::new(font_px, fallback));
    buf.set_text("M", &Attrs::new().family(family(fam)), Shaping::Advanced, None);
    buf.shape_until_scroll(fs, false);
    let glyph = buf
        .layout_runs()
        .find_map(|run| run.glyphs.first().map(|g| (g.font_id, g.font_weight)));
    let Some(font) = glyph.and_then(|(id, weight)| fs.get_font(id, weight)) else {
        return fallback;
    };
    let m = font.metrics();
    let em = (m.ascent - m.descent + m.leading) / m.units_per_em as f32;
    if em.is_finite() && em > 0.5 { (font_px * em).round() } else { fallback }
}

/// Shapes "M" and returns (advance, baseline offset from the line top).
pub(super) fn shape_probe(fs: &mut FontSystem, fam: Option<&str>, font_px: f32, cell_h: f32) -> (f32, f32) {
    let mut buf = Buffer::new_empty(Metrics::new(font_px, cell_h));
    buf.set_text("M", &Attrs::new().family(family(fam)), Shaping::Advanced, None);
    buf.shape_until_scroll(fs, false);
    buf.layout_runs()
        .find_map(|run| run.glyphs.first().map(|g| (g.w, run.line_y - run.line_top)))
        .unwrap_or((font_px * 0.6, font_px))
}

pub(super) fn text_key(text: &str, font: Font, size: f32) -> u64 {
    let mut h = DefaultHasher::new();
    (text, font, size.to_bits()).hash(&mut h);
    h.finish()
}

pub(super) fn label_line(size: f32) -> f32 {
    (size * 1.3).ceil()
}

pub(super) fn label_buffer(
    fs: &mut FontSystem,
    ui: Option<&str>,
    mono: Option<&str>,
    text: &str,
    font: Font,
    size: f32,
) -> Buffer {
    let ui = Attrs::new().family(ui.map_or(Family::SansSerif, Family::Name));
    let attrs = match font {
        Font::Ui => ui,
        Font::UiMedium => ui.weight(Weight::MEDIUM),
        Font::UiBold => ui.weight(Weight::BOLD),
        Font::Mono => Attrs::new().family(family(mono)),
        Font::MonoBold => Attrs::new().family(family(mono)).weight(Weight::BOLD),
    };
    let mut buf = Buffer::new_empty(Metrics::new(size, label_line(size)));
    buf.set_wrap(Wrap::None);
    let mut spans = Vec::new();
    presentation_spans(fs, text, &attrs, &mut spans);
    shape(fs, &mut buf, spans, &attrs);
    buf
}

/// Shapes `spans` as the text of `buf`.
///
/// cosmic-text finds the words it shaped before by their text and look, not by the
/// way they are read: after a line in Hebrew with a "<", the one in "a < b" would be
/// drawn the other way round. So text with a right-to-left character neither takes
/// words from there nor leaves any, and has a number on each character, which keeps
/// its own words apart.
pub(super) fn shape(fs: &mut FontSystem, buf: &mut Buffer, mut spans: Vec<(&str, Attrs)>, default: &Attrs) {
    let kept = spans.iter().any(|(text, _)| !text.is_ascii() && text.contains(right_to_left)).then(|| {
        let chars = spans.iter().flat_map(|(text, attrs)| {
            text.char_indices().map(move |(i, c)| (&text[i..i + c.len_utf8()], attrs))
        });
        spans = chars.zip(1..).map(|((c, attrs), n)| (c, attrs.clone().metadata(n))).collect();
        std::mem::take(&mut fs.shape_run_cache)
    });
    buf.set_rich_text(spans, default, Shaping::Advanced, None);
    buf.shape_until_scroll(fs, false);
    if let Some(kept) = kept {
        fs.shape_run_cache = kept;
    }
}

/// Characters that make text run from right to left: the blocks of such scripts and
/// the marks that ask for it.
fn right_to_left(c: char) -> bool {
    matches!(c as u32,
        0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF
        | 0x200F | 0x202B | 0x202E | 0x2067)
}

/// Fonts tried in order for a symbol drawn as text that the main font lacks.
/// Font fallback would otherwise reach the colour emoji font first.
const SYMBOL_FAMILIES: [&str; 5] =
    ["Menlo", "Apple Symbols", "Zapf Dingbats", "STIXGeneral", "Arial Unicode MS"];
const EMOJI_FAMILY: &str = "Apple Color Emoji";

/// Whether the face `family` would use at `weight` has a glyph for `c`.
fn covers(fs: &mut FontSystem, family: Family, weight: Weight, c: char) -> bool {
    let query = Query {
        families: &[family],
        weight,
        stretch: Stretch::Normal,
        style: Style::Normal,
    };
    let Some(id) = fs.db().query(&query) else {
        return false;
    };
    fs.get_font(id, weight)
        .is_some_and(|font| font.as_swash().charmap().map(c) != 0)
}

/// Appends `text` as spans whose fonts draw emoji in colour and emoji-capable
/// symbols (✳, ❤, ☀ …) as monochrome text, as their default presentation asks.
/// Private-use icons the main font lacks come from an installed Nerd Font.
fn presentation_spans<'a>(
    fs: &mut FontSystem,
    text: &'a str,
    attrs: &Attrs<'a>,
    out: &mut Vec<(&'a str, Attrs<'a>)>,
) {
    emoji::runs(text, |range, kind| match kind {
        Presentation::Default if !text[range.clone()].chars().any(private_use) => {
            out.push((&text[range], attrs.clone()))
        }
        Presentation::Default => split_fonts(fs, text, range, attrs, out, |fs, c| {
            if !private_use(c) || covers(fs, attrs.family, attrs.weight, c) {
                return None;
            }
            nerd_family(fs).filter(|f| covers(fs, Family::Name(f), Weight::NORMAL, c))
        }),
        Presentation::Emoji => {
            let emoji = attrs
                .clone()
                .family(Family::Name(EMOJI_FAMILY))
                .weight(Weight::NORMAL)
                .style(Style::Normal);
            out.push((&text[range], emoji));
        }
        // The main font if it has the glyph, else the first symbol font
        // that does.
        Presentation::Text => split_fonts(fs, text, range, attrs, out, |fs, c| {
            if covers(fs, attrs.family, attrs.weight, c) {
                return None;
            }
            SYMBOL_FAMILIES
                .into_iter()
                .find(|f| covers(fs, Family::Name(f), Weight::NORMAL, c))
        }),
    });
}

/// Appends `text[range]` as spans in the family `pick` chooses per character
/// (`None`: the one in `attrs`). Variation selectors follow along.
fn split_fonts<'a>(
    fs: &mut FontSystem,
    text: &'a str,
    range: Range<usize>,
    attrs: &Attrs<'a>,
    out: &mut Vec<(&'a str, Attrs<'a>)>,
    mut pick: impl FnMut(&mut FontSystem, char) -> Option<&'static str>,
) {
    let mut start = range.start;
    let mut current: Option<Option<&'static str>> = None;
    for (i, c) in text[range.clone()].char_indices() {
        let i = range.start + i;
        let family = if c == '\u{FE0E}' || c == '\u{FE0F}' {
            current.flatten()
        } else {
            pick(fs, c)
        };
        if current.is_some_and(|cur| cur != family) {
            out.push((&text[start..i], symbol_attrs(attrs, current.flatten())));
            start = i;
        }
        current = Some(family);
    }
    out.push((&text[start..range.end], symbol_attrs(attrs, current.flatten())));
}

/// Private-use code points, where Powerline and Nerd Font icons live.
pub(super) fn private_use(c: char) -> bool {
    matches!(c as u32, 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD)
}

/// An installed Nerd Font family, for icons the main font lacks: the
/// symbols-only font if there is one, else a monospaced build, else any.
pub(super) fn nerd_family(fs: &FontSystem) -> Option<&'static str> {
    static FAMILY: OnceLock<Option<String>> = OnceLock::new();
    FAMILY
        .get_or_init(|| {
            let rank = |name: &str| match name {
                "Symbols Nerd Font Mono" => Some(0),
                "Symbols Nerd Font" => Some(1),
                n if n.ends_with("Nerd Font Mono") => Some(2),
                n if n.contains("Nerd Font") => Some(3),
                _ => None,
            };
            fs.db()
                .faces()
                .flat_map(|face| face.families.iter())
                .filter_map(|(name, _)| Some((rank(name)?, name)))
                .min()
                .map(|(_, name)| name.clone())
        })
        .as_deref()
}

fn symbol_attrs<'a>(attrs: &Attrs<'a>, family: Option<&'static str>) -> Attrs<'a> {
    match family {
        Some(f) => attrs.clone().family(Family::Name(f)).weight(Weight::NORMAL),
        None => attrs.clone(),
    }
}

pub(super) fn line_width(buf: &Buffer) -> f32 {
    buf.layout_runs().map(|r| r.line_w).fold(0.0, f32::max)
}

pub(super) fn row_buffer(m: CellMetrics) -> Buffer {
    let mut buf = Buffer::new_empty(Metrics::new(m.font_px, m.cell_h));
    buf.set_wrap(Wrap::None);
    buf.set_monospace_width(Some(m.cell_w));
    buf.set_size(None, Some(m.cell_h));
    buf
}

/// A terminal row's text shaped in one line, glyphs not yet on their cells.
pub(super) fn shape_row(fs: &mut FontSystem, row: &RowSnap, m: CellMetrics, default: &Attrs) -> Buffer {
    let mut buf = row_buffer(m);
    let mut runs = Vec::with_capacity(row.spans.len());
    for s in &row.spans {
        let attrs = span_attrs(s, default);
        presentation_spans(fs, &row.text[s.start..s.end], &attrs, &mut runs);
    }
    shape(fs, &mut buf, runs, default);
    buf
}

/// A glyph placed relative to its buffer's top-left corner.
struct GlyphQuad {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    u: f32,
    v: f32,
    kind: f32,
    color: Option<Rgba>,
}

/// A shaped buffer and its glyphs in the atlas, valid while `epoch` matches.
pub(super) struct Shaped {
    buf: Buffer,
    pub(super) width: f32,
    glyphs: Vec<GlyphQuad>,
    pub(super) epoch: u64,
    /// For a terminal row: the cell column of each byte of the text, and the
    /// cell width. Glyphs are then placed at their cells instead of where the
    /// shaper's advances put them.
    cells: Option<(Vec<u16>, f32)>,
}

impl Shaped {
    pub(super) fn new(buf: Buffer) -> Self {
        Self {
            width: line_width(&buf),
            buf,
            glyphs: Vec::new(),
            epoch: u64::MAX,
            cells: None,
        }
    }

    /// A terminal row; `cols` holds the column of each byte of its text.
    pub(super) fn row(buf: Buffer, cols: Vec<u16>, cell_w: f32) -> Self {
        Self {
            cells: Some((cols, cell_w)),
            ..Self::new(buf)
        }
    }

    pub(super) fn rasterize(&mut self, gpu: &mut Gpu) -> Result<(), Full> {
        self.glyphs.clear();
        for run in self.buf.layout_runs() {
            let line_y = run.line_y.round();
            let mut snap = CellSnap::default();
            for g in run.glyphs {
                let dx = self
                    .cells
                    .as_ref()
                    .map_or(0.0, |(cols, cell_w)| snap.shift(cols, *cell_w, g.start, g.x));
                // Buffers are always placed at whole pixels, so subpixel bins
                // computed at the origin stay valid.
                let p = g.physical((dx, 0.0), 1.0);
                let slot = gpu
                    .atlas
                    .get(p.cache_key, &mut gpu.font_system, &mut gpu.swash, &gpu.queue)?;
                let Some(s) = slot else { continue };
                self.glyphs.push(GlyphQuad {
                    x: p.x as f32 + s.left,
                    y: line_y + p.y as f32 - s.top,
                    w: s.w,
                    h: s.h,
                    u: s.x,
                    v: s.y,
                    kind: if s.color { 1.0 } else { 0.0 },
                    color: g.color_opt.map(color_unit),
                });
            }
        }
        self.epoch = gpu.atlas.epoch;
        Ok(())
    }

    pub(super) fn emit(&self, out: &mut Vec<u8>, item: &TextItem) {
        let [cx0, cy0, cx1, cy1] = item.clip;
        for g in &self.glyphs {
            let (mut x0, mut y0) = (item.left + g.x, item.top + g.y);
            let (x1, y1) = ((x0 + g.w).min(cx1), (y0 + g.h).min(cy1));
            let (mut u, mut v) = (g.u, g.v);
            if x0 < cx0 {
                u += cx0 - x0;
                x0 = cx0;
            }
            if y0 < cy0 {
                v += cy0 - y0;
                y0 = cy0;
            }
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let c = g.color.unwrap_or(item.color);
            put(out, &[x0, y0, x1 - x0, y1 - y0, u, v, g.kind, 0.0, c[0], c[1], c[2], c[3]]);
        }
    }
}

/// Moves glyphs onto the cell grid. The shaper lays a row out with the font's
/// own advance, which is rarely a whole number of pixels while cells are: at
/// some font sizes the text drifts by a fraction of a pixel per column, several
/// cells over a wide window, and wide or fallback glyphs shift what follows.
/// Each cluster is shifted to start at its cell; glyphs within a cluster (marks)
/// keep their offsets from its first glyph.
#[derive(Default)]
pub(super) struct CellSnap {
    start: Option<usize>,
    shift: f32,
}

impl CellSnap {
    /// Shift for a glyph of the cluster at byte `start`, laid out at `x`.
    pub(super) fn shift(&mut self, cols: &[u16], cell_w: f32, start: usize, x: f32) -> f32 {
        if self.start != Some(start) {
            self.start = Some(start);
            self.shift = cols.get(start).map_or(0.0, |&col| f32::from(col) * cell_w - x);
        }
        self.shift
    }
}

/// Separates differently styled cells in a row's text; see `RowSnap::copy`.
pub(super) const ZWSP: char = '\u{200B}';

/// Font features for terminal text: the font's defaults, or with ligatures
/// (and the contextual alternates most coding fonts build them from) off.
pub(super) fn features(ligatures: bool) -> FontFeatures {
    let mut f = FontFeatures::new();
    if !ligatures {
        f.disable(FeatureTag::STANDARD_LIGATURES)
            .disable(FeatureTag::CONTEXTUAL_LIGATURES)
            .disable(FeatureTag::CONTEXTUAL_ALTERNATES)
            .disable(FeatureTag::DISCRETIONARY_LIGATURES);
    }
    f
}

fn span_attrs<'a>(s: &Span, default: &Attrs<'a>) -> Attrs<'a> {
    let mut attrs = default.clone().color(color(s.fg));
    if s.bold {
        attrs = attrs.weight(Weight::BOLD);
    }
    if s.italic {
        attrs = attrs.style(Style::Italic);
    }
    attrs
}

pub(super) fn color(c: Rgb) -> Color {
    Color::rgb(c[0], c[1], c[2])
}

/// Surface colors are written as-is: the surface is not sRGB-encoded.
pub(super) fn color_unit(c: Color) -> Rgba {
    c.as_rgba().map(|v| v as f32 / 255.0)
}

pub(super) fn dim(c: Rgb) -> Rgb {
    c.map(|v| (v as u16 * 2 / 3) as u8)
}
