//! Helpers shared by the integration tests: a terminal with images attached,
//! fed like a PTY would, and builders for image data and escape sequences.

#![allow(dead_code)]

use nyx_images::{Draw, Frame, Images};
use nyx_vt::{Config, Terminal};

pub use nyx_vt::base64::encode as b64;

/// A small PNG with a gradient, RGB or RGBA.
pub fn png(width: u32, height: u32, rgba: bool) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(if rgba {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        let bpp = if rgba { 4 } else { 3 };
        let data: Vec<u8> = (0..width * height * bpp).map(|i| (i % 251) as u8).collect();
        w.write_image_data(&data).unwrap();
    }
    out
}

pub fn zlib(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(data).unwrap();
    z.finish().unwrap()
}

pub const TINY_JPG: &[u8] = include_bytes!("../data/tiny.jpg");
pub const TINY_GIF: &[u8] = include_bytes!("../data/tiny.gif");

/// A terminal with an image store, as a host wires them.
pub struct T {
    pub term: Terminal,
    pub images: Images,
}

impl T {
    pub fn new(cols: usize, lines: usize) -> Self {
        Self::with(cols, lines, Config::default(), nyx_images::DEFAULT_BUDGET)
    }

    pub fn with(cols: usize, lines: usize, config: Config, budget: usize) -> Self {
        let mut term = Terminal::new(cols, lines, config);
        term.set_cell_size_px(10, 20);
        let images = Images::with_budget(budget);
        images.attach(&mut term);
        images.set_cell_size(10, 20);
        Self { term, images }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.images.advance(&mut self.term, bytes);
    }

    /// Replies to the program, in order, as one string.
    pub fn replies(&mut self) -> String {
        String::from_utf8(self.images.take_replies(&mut self.term)).unwrap()
    }

    pub fn frame(&self) -> Frame {
        let mut f = Frame::default();
        self.images.frame(&self.term, &mut f);
        f
    }

    pub fn draws(&self) -> Vec<Draw> {
        self.frame().draws
    }

    /// Cursor as (screen line, column).
    pub fn cursor(&self) -> (usize, usize) {
        let c = self.term.cursor();
        (c.line, c.col)
    }

    pub fn resize(&mut self, cols: usize, lines: usize) {
        self.term.resize(cols, lines);
        self.images.sync(&mut self.term);
    }

    /// Text of a screen line, trailing blanks removed.
    pub fn text(&self, line: i32) -> String {
        row_text(self.term.row(line).unwrap())
    }

    /// Text of a viewport row (honouring the display offset).
    pub fn view_text(&self, y: usize) -> String {
        row_text(self.term.viewport_row(y))
    }
}

fn row_text(row: &nyx_vt::Row) -> String {
    let s: String = row
        .cells()
        .iter()
        .map(|c| if c.ch == '\0' { ' ' } else { c.ch })
        .collect();
    s.trim_end().to_string()
}

pub fn apc(control: &str, payload: &[u8]) -> Vec<u8> {
    let mut v = format!("\x1b_G{control};").into_bytes();
    v.extend_from_slice(b64(payload).as_bytes());
    v.extend_from_slice(b"\x1b\\");
    v
}

/// The same transmission split into chunks of `size` base64 bytes.
pub fn chunked(control: &str, payload: &[u8], size: usize) -> Vec<u8> {
    let encoded = b64(payload);
    let parts: Vec<&[u8]> = encoded.as_bytes().chunks(size).collect();
    let mut v = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let more = if i + 1 < parts.len() { 1 } else { 0 };
        let keys = if i == 0 {
            format!("{control},m={more}")
        } else {
            format!("m={more}")
        };
        v.extend_from_slice(format!("\x1b_G{keys};").as_bytes());
        v.extend_from_slice(part);
        v.extend_from_slice(b"\x1b\\");
    }
    v
}

pub fn osc(args: &str, data: &[u8]) -> Vec<u8> {
    let mut v = format!("\x1b]1337;File={args}:").into_bytes();
    v.extend_from_slice(b64(data).as_bytes());
    v.push(0x07);
    v
}

pub fn ok(id: u32) -> String {
    format!("\x1b_Gi={id};OK\x1b\\")
}

/// Primary device attributes as nyx-vt answers them.
pub const DA1: &str = "\x1b[?62;22;52c";

/// A deterministic xorshift generator.
pub struct Rng(pub u32);

impl Rng {
    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
}
