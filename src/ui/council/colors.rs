//! The colours of a Council, dark and light. NyX has dark glass only today; the
//! light ones are for a light theme.

use crate::scene::{Rgba, rgb};

/// What a piece of text or a line is, which says its colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ink {
    #[default]
    Text,
    Dim,
    /// A participant, by the number of its colour.
    Seat(u8),
    /// The person.
    You,
    /// It needs the person.
    Need,
    Bad,
    Link,
    Branch,
    /// Text on a filled button.
    OnFill,
    /// A line that only parts things.
    Line,
}

/// How many participants have a colour of their own.
pub const SEATS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub surface: Rgba,
    /// The ground of the topic and the talk.
    pub window: Rgba,
    pub sealed: Rgba,
    /// A chosen row, a button.
    pub lift: Rgba,
    /// The view that is shown.
    pub on: Rgba,
    pub line: Rgba,
    pub hair: Rgba,
    pub need_fill: Rgba,
    pub you_fill: Rgba,
    pub add: Rgba,
    pub del: Rgba,
    pub text: Rgba,
    pub dim: Rgba,
    pub seats: [Rgba; SEATS],
    pub you: Rgba,
    pub need: Rgba,
    pub bad: Rgba,
    pub link: Rgba,
    pub branch: Rgba,
    pub on_fill: Rgba,
}

const fn c(hex: u32) -> Rgba {
    rgb(hex, 1.0)
}

pub const DARK: Palette = Palette {
    // Nearly solid: a terminal is under it while it slides.
    surface: rgb(0x121726, 0.98),
    window: c(0x0B0F1C),
    sealed: c(0x05070D),
    lift: c(0x1A2033),
    on: c(0x2C303B),
    line: c(0x343845),
    hair: rgb(0xFFFFFF, 0.10),
    need_fill: c(0x33241B),
    you_fill: c(0x21392F),
    add: c(0x16302A),
    del: c(0x3A2029),
    text: c(0xDDE3F0),
    dim: c(0x9AA3B8),
    seats: [c(0xF2A184), c(0x4FD1B0), c(0x7FB2FF), c(0xB79CFF), c(0xE3C26B)],
    you: c(0x6FE3B6),
    need: c(0xFF9E64),
    bad: c(0xFF7A85),
    link: c(0x7FB2FF),
    branch: c(0xB79CFF),
    on_fill: c(0x0D1712),
};

pub const LIGHT: Palette = Palette {
    surface: rgb(0xF3F1EB, 0.98),
    window: c(0xFBFAF7),
    sealed: c(0xE8E5DD),
    lift: c(0xFFFFFF),
    on: c(0xFFFFFF),
    line: c(0xC9C5BB),
    hair: rgb(0x000000, 0.13),
    need_fill: c(0xF7E7D6),
    you_fill: c(0xE9F4EE),
    add: c(0xDDEFE5),
    del: c(0xF6DEDC),
    text: c(0x1D2129),
    dim: c(0x565D6C),
    seats: [c(0xA8472A), c(0x0B6B58), c(0x2A5DB0), c(0x6A48B8), c(0x765600)],
    you: c(0x1B7356),
    need: c(0x9A4B00),
    bad: c(0xB3261E),
    link: c(0x2A5DB0),
    branch: c(0x6A48B8),
    on_fill: c(0xFFFFFF),
};

impl Palette {
    pub fn of(light: bool) -> &'static Self {
        if light { &LIGHT } else { &DARK }
    }

    pub fn ink(&self, ink: Ink) -> Rgba {
        match ink {
            Ink::Text => self.text,
            Ink::Dim => self.dim,
            Ink::Seat(n) => self.seats[n as usize % SEATS],
            Ink::You => self.you,
            Ink::Need => self.need,
            Ink::Bad => self.bad,
            Ink::Link => self.link,
            Ink::Branch => self.branch,
            Ink::OnFill => self.on_fill,
            Ink::Line => self.line,
        }
    }
}

/// `a` with `t` of `b` in it, without transparency: lines that overlap keep
/// one colour.
pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    std::array::from_fn(|i| if i == 3 { a[3] } else { a[i] + (b[i] - a[i]) * t })
}

/// If a theme with this background is a light one.
pub fn is_light(background: Rgba) -> bool {
    luminance(background) > 0.4
}

/// As WCAG 2 defines it.
fn luminance(color: Rgba) -> f32 {
    let part = |v: f32| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * part(color[0]) + 0.7152 * part(color[1]) + 0.0722 * part(color[2])
}

#[cfg(test)]
pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
