//! Colours: the packed cell colour, RGB values, the 256-colour palette and
//! the parsing/formatting of X11-style colour specifications used by OSC 4,
//! 10, 11 and 12.

use std::fmt;

/// A 24-bit RGB colour.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// From `0xRRGGBB`.
    pub const fn from_u32(v: u32) -> Self {
        Self {
            r: (v >> 16) as u8,
            g: (v >> 8) as u8,
            b: v as u8,
        }
    }

    pub const fn to_array(self) -> [u8; 3] {
        [self.r, self.g, self.b]
    }
}

/// What a [`Color`] refers to, unpacked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorKind {
    /// The default foreground (in a foreground slot) or background (in a
    /// background slot) or the default underline colour (the foreground).
    Default,
    /// One of the 256 palette entries. 0–7 are the normal ANSI colours,
    /// 8–15 the bright ones.
    Indexed(u8),
    /// A direct colour.
    Rgb(Rgb),
}

/// A cell colour packed into 32 bits so that cells stay small and can be
/// copied verbatim into GPU buffers.
///
/// Layout (little-endian `u32`): bits 0–23 hold the payload (palette index in
/// bits 0–7, or `0xRRGGBB`), bits 24–31 the tag: 0 default, 1 indexed, 2 RGB.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(transparent)]
pub struct Color(u32);

const TAG_INDEXED: u32 = 1 << 24;
const TAG_RGB: u32 = 2 << 24;

impl Color {
    /// The default colour of whatever slot it is stored in.
    pub const DEFAULT: Color = Color(0);

    pub const fn indexed(i: u8) -> Self {
        Color(TAG_INDEXED | i as u32)
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Color(TAG_RGB | (r as u32) << 16 | (g as u32) << 8 | b as u32)
    }

    pub const fn from_rgb(c: Rgb) -> Self {
        Self::rgb(c.r, c.g, c.b)
    }

    /// The raw packed value, as stored in GPU buffers.
    pub const fn to_bits(self) -> u32 {
        self.0
    }

    /// Rebuild a colour from [`Color::to_bits`]. Unknown tags read as default.
    pub const fn from_bits(bits: u32) -> Self {
        match bits >> 24 {
            1 => Color(bits & 0x0100_00FF),
            2 => Color(bits),
            _ => Color(0),
        }
    }

    pub const fn is_default(self) -> bool {
        self.0 == 0
    }

    pub const fn kind(self) -> ColorKind {
        match self.0 >> 24 {
            1 => ColorKind::Indexed(self.0 as u8),
            2 => ColorKind::Rgb(Rgb::from_u32(self.0)),
            _ => ColorKind::Default,
        }
    }
}

impl fmt::Debug for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind() {
            ColorKind::Default => write!(f, "Default"),
            ColorKind::Indexed(i) => write!(f, "Indexed({i})"),
            ColorKind::Rgb(c) => write!(f, "Rgb(#{:02x}{:02x}{:02x})", c.r, c.g, c.b),
        }
    }
}

/// Slots of the dynamic colours that OSC 10/11/12 address.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DynamicColor {
    Foreground,
    Background,
    Cursor,
}

/// The terminal palette: 256 indexed colours plus the default foreground,
/// background and cursor colours.
///
/// The host sets the theme with [`Palette::set_theme`]; programs override
/// entries with OSC 4/10/11/12 and restore them with OSC 104/110/111/112.
/// Each slot keeps both values so a reset is exact.
#[derive(Clone, Debug)]
pub struct Palette {
    theme: [Rgb; 256],
    theme_fg: Rgb,
    theme_bg: Rgb,
    theme_cursor: Option<Rgb>,
    over: Box<[Option<Rgb>; 256]>,
    over_fg: Option<Rgb>,
    over_bg: Option<Rgb>,
    over_cursor: Option<Rgb>,
    /// Bumped on every change so renderers can cache resolved colours.
    generation: u64,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            theme: default_table(),
            theme_fg: Rgb::new(0xd8, 0xd8, 0xd8),
            theme_bg: Rgb::new(0x18, 0x18, 0x18),
            theme_cursor: None,
            over: Box::new([None; 256]),
            over_fg: None,
            over_bg: None,
            over_cursor: None,
            generation: 0,
        }
    }
}

impl Palette {
    /// Replace the theme colours. Program overrides stay in effect.
    pub fn set_theme(&mut self, table: &[Rgb; 256], fg: Rgb, bg: Rgb, cursor: Option<Rgb>) {
        self.theme = *table;
        self.theme_fg = fg;
        self.theme_bg = bg;
        self.theme_cursor = cursor;
        self.generation += 1;
    }

    /// Change counter; changes whenever any resolved colour may have changed.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Effective palette entry `i`.
    pub fn indexed(&self, i: u8) -> Rgb {
        self.over[i as usize].unwrap_or(self.theme[i as usize])
    }

    /// Program override of entry `i`, if any (what OSC 4 set).
    pub fn indexed_override(&self, i: u8) -> Option<Rgb> {
        self.over[i as usize]
    }

    pub fn foreground(&self) -> Rgb {
        self.over_fg.unwrap_or(self.theme_fg)
    }

    pub fn background(&self) -> Rgb {
        self.over_bg.unwrap_or(self.theme_bg)
    }

    /// Cursor colour; `None` means "use the cell's colours" (the default).
    pub fn cursor(&self) -> Option<Rgb> {
        self.over_cursor.or(self.theme_cursor)
    }

    pub fn dynamic(&self, which: DynamicColor) -> Rgb {
        match which {
            DynamicColor::Foreground => self.foreground(),
            DynamicColor::Background => self.background(),
            DynamicColor::Cursor => self.cursor().unwrap_or(self.foreground()),
        }
    }

    pub fn dynamic_override(&self, which: DynamicColor) -> Option<Rgb> {
        match which {
            DynamicColor::Foreground => self.over_fg,
            DynamicColor::Background => self.over_bg,
            DynamicColor::Cursor => self.over_cursor,
        }
    }

    pub(crate) fn set_indexed(&mut self, i: u8, c: Option<Rgb>) {
        self.over[i as usize] = c;
        self.generation += 1;
    }

    pub(crate) fn reset_all_indexed(&mut self) {
        *self.over = [None; 256];
        self.generation += 1;
    }

    pub(crate) fn set_dynamic(&mut self, which: DynamicColor, c: Option<Rgb>) {
        match which {
            DynamicColor::Foreground => self.over_fg = c,
            DynamicColor::Background => self.over_bg = c,
            DynamicColor::Cursor => self.over_cursor = c,
        }
        self.generation += 1;
    }

    /// Resolve a cell colour to RGB. `fg` selects which default applies.
    #[inline]
    pub fn resolve(&self, c: Color, fg: bool) -> Rgb {
        match c.kind() {
            ColorKind::Default => {
                if fg {
                    self.foreground()
                } else {
                    self.background()
                }
            }
            ColorKind::Indexed(i) => self.indexed(i),
            ColorKind::Rgb(rgb) => rgb,
        }
    }
}

/// The conventional xterm-compatible table: 16 ANSI colours, the 6x6x6
/// colour cube and the 24-step grey ramp.
pub fn default_table() -> [Rgb; 256] {
    const ANSI: [u32; 16] = [
        0x000000, 0xcd0000, 0x00cd00, 0xcdcd00, 0x0000ee, 0xcd00cd, 0x00cdcd, 0xe5e5e5, 0x7f7f7f,
        0xff0000, 0x00ff00, 0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff,
    ];
    let mut t = [Rgb::default(); 256];
    for (i, v) in ANSI.iter().enumerate() {
        t[i] = Rgb::from_u32(*v);
    }
    let level = |n: usize| if n == 0 { 0 } else { (55 + 40 * n) as u8 };
    for i in 0..216 {
        t[16 + i] = Rgb::new(level(i / 36), level(i / 6 % 6), level(i % 6));
    }
    for i in 0..24 {
        let v = (8 + 10 * i) as u8;
        t[232 + i] = Rgb::new(v, v, v);
    }
    t
}

/// Parse an X11 colour specification as accepted by xterm's OSC colour
/// commands: `rgb:R/G/B` with 1–4 hex digits per component, `#RGB`,
/// `#RRGGBB`, `#RRRGGGBBB`, `#RRRRGGGGBBBB`, and `rgbi:R/G/B` with floats in
/// 0..=1. Named X11 colours are not supported.
pub fn parse_color_spec(s: &[u8]) -> Option<Rgb> {
    let s = std::str::from_utf8(s).ok()?.trim();
    if let Some(rest) = s.strip_prefix("rgb:") {
        let mut parts = rest.split('/');
        let r = scale_hex(parts.next()?)?;
        let g = scale_hex(parts.next()?)?;
        let b = scale_hex(parts.next()?)?;
        if parts.next().is_some() {
            return None;
        }
        return Some(Rgb::new(r, g, b));
    }
    if let Some(rest) = s.strip_prefix("rgbi:") {
        let mut parts = rest.split('/');
        let mut comp = || -> Option<u8> {
            let v: f32 = parts.next()?.parse().ok()?;
            (0.0..=1.0).contains(&v).then(|| (v * 255.0).round() as u8)
        };
        let (r, g, b) = (comp()?, comp()?, comp()?);
        return Some(Rgb::new(r, g, b));
    }
    if let Some(hex) = s.strip_prefix('#') {
        let n = hex.len();
        if n == 0 || n % 3 != 0 || n > 12 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let w = n / 3;
        // In the `#` form the digits are the most significant bits, unlike
        // `rgb:` where they are scaled.
        let comp = |i: usize| -> Option<u8> {
            let v = u32::from_str_radix(&hex[i * w..(i + 1) * w], 16).ok()?;
            Some(match w {
                1 => (v << 4) as u8,
                2 => v as u8,
                3 => (v >> 4) as u8,
                _ => (v >> 8) as u8,
            })
        };
        return Some(Rgb::new(comp(0)?, comp(1)?, comp(2)?));
    }
    None
}

/// Scale a 1–4 digit hex component to 8 bits, as X11 does for `rgb:`.
fn scale_hex(s: &str) -> Option<u8> {
    if s.is_empty() || s.len() > 4 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    let max = (1u32 << (4 * s.len())) - 1;
    Some(((v * 255 + max / 2) / max) as u8)
}

/// Format a colour the way xterm answers colour queries: `rgb:RRRR/GGGG/BBBB`.
pub fn format_color_spec(c: Rgb) -> String {
    format!(
        "rgb:{:04x}/{:04x}/{:04x}",
        c.r as u16 * 257,
        c.g as u16 * 257,
        c.b as u16 * 257
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_roundtrip() {
        for c in [
            Color::DEFAULT,
            Color::indexed(0),
            Color::indexed(255),
            Color::rgb(1, 2, 3),
        ] {
            assert_eq!(Color::from_bits(c.to_bits()), c);
        }
        assert_eq!(Color::indexed(9).kind(), ColorKind::Indexed(9));
        assert_eq!(
            Color::rgb(0xff, 0, 0x10).kind(),
            ColorKind::Rgb(Rgb::new(0xff, 0, 0x10))
        );
        assert_eq!(std::mem::size_of::<Color>(), 4);
    }

    #[test]
    fn specs() {
        assert_eq!(
            parse_color_spec(b"rgb:ff/80/00"),
            Some(Rgb::new(255, 128, 0))
        );
        assert_eq!(parse_color_spec(b"rgb:f/8/0"), Some(Rgb::new(255, 136, 0)));
        assert_eq!(
            parse_color_spec(b"rgb:ffff/0000/8080"),
            Some(Rgb::new(255, 0, 128))
        );
        assert_eq!(parse_color_spec(b"#ff8000"), Some(Rgb::new(255, 128, 0)));
        assert_eq!(parse_color_spec(b"#f80"), Some(Rgb::new(0xf0, 0x80, 0)));
        assert_eq!(parse_color_spec(b"#fff000000"), Some(Rgb::new(0xff, 0, 0)));
        assert_eq!(
            parse_color_spec(b"rgbi:1/0/0.5"),
            Some(Rgb::new(255, 0, 128))
        );
        assert_eq!(parse_color_spec(b"rgb:ff/80"), None);
        assert_eq!(parse_color_spec(b"#ff80"), None);
        assert_eq!(parse_color_spec(b"red"), None);
        assert_eq!(format_color_spec(Rgb::new(255, 0, 1)), "rgb:ffff/0000/0101");
    }

    #[test]
    fn table() {
        let t = default_table();
        assert_eq!(t[16], Rgb::new(0, 0, 0));
        assert_eq!(t[231], Rgb::new(255, 255, 255));
        assert_eq!(t[232], Rgb::new(8, 8, 8));
        assert_eq!(t[196], Rgb::new(255, 0, 0));
    }
}
