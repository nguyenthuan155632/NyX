//! The pictures: a page of a small site that a phone can tap, scroll and type into,
//! the window that it is in, and what is sent with a note. All are drawn here, a dot
//! at a time, so there is no text in them: a word is a row of bars.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::desk::{self, Desk};

use nyx_remote::{LookAct, LookKey, LookKind, LookNav, LookOffer, LookTarget, Mime, Shot, Size};

/// The pane that shows the page.
pub const PAGE: u64 = 22;
const WINDOW: u64 = 1;
const SCREEN: u64 = 1;
/// Another one, of which no picture may be taken.
const CLOSED: u64 = 2;
/// The page as large as it is on the Mac, and the bar of the window above it.
const SIZE: Size = Size { width: 800, height: 600 };
const BAR: u32 = 40;
/// How long the page is, in heights of it.
const LONG: f64 = 4.0;
/// No picture is larger, whatever a phone asks for.
const LARGEST: u32 = 1200;
/// How often the page changes by itself.
pub const TICK: Duration = Duration::from_secs(3);

const COLORS: [[u8; 3]; 8] = [[250, 250, 247], [40, 44, 52], [214, 64, 69], [66, 133, 90], [58, 110, 190], [206, 210, 214], [150, 110, 190], [226, 168, 60]];
pub const PAPER: u8 = 0;
pub const INK: u8 = 1;
pub const MARKER: u8 = 2;
pub const LINES: u8 = 5;
/// The bands at the top of the pages, one color for each.
const BANDS: [u8; 3] = [3, 4, 6];

/// What the page shows.
#[derive(Default)]
pub struct Sights {
    /// Which page of the site it is.
    at: usize,
    /// How far down it is scrolled, in heights of it.
    down: f64,
    typed: String,
    /// Where it was tapped last, as parts of the picture.
    marker: Option<(f64, f64)>,
    taps: u32,
    ticks: u32,
    desk: Desk,
}

impl Sights {
    pub fn targets(&self) -> Vec<LookOffer> {
        vec![
            LookOffer::Pane { id: PAGE, title: self.title(), kind: "web".into(), url: Some(format!("https://fake.test/page/{}", self.at + 1)) },
            LookOffer::Window { id: WINDOW, title: "web".into(), acts: false },
            LookOffer::Screen { id: SCREEN, name: "Fake Display".into(), width: desk::SIZE.width, height: desk::SIZE.height, acts: true },
            LookOffer::Screen { id: CLOSED, name: "Closed Display".into(), width: 1280, height: 720, acts: false },
        ]
    }

    /// It tells what was done, for a test to read.
    pub fn title(&self) -> String {
        let mut title = format!("Page {}", self.at + 1);
        if self.taps > 0 {
            title += &format!(", tapped {}", self.taps);
        }
        if !self.typed.is_empty() {
            title += &format!(", typed {}", self.typed);
        }
        title
    }

    pub fn tick(&mut self) {
        self.ticks += 1;
    }

    pub fn shot(&self, target: LookTarget, max: u32) -> Result<Shot, String> {
        let (of, top) = match (target.kind, target.id) {
            (LookKind::Pane, PAGE) => (SIZE, 0),
            (LookKind::Window, WINDOW) => (Size { height: SIZE.height + BAR, ..SIZE }, BAR),
            (LookKind::Screen, SCREEN) => (desk::SIZE, 0),
            (LookKind::Screen, CLOSED) => return Err("Let phones see the whole screen in the settings of this Mac first".into()),
            _ => return Err("This is not there any more".into()),
        };
        let (width, height, data) = draw(of, max, |x, y| match y.checked_sub(top) {
            _ if target.kind == LookKind::Screen => self.desk.dot(x, y),
            Some(y) => self.dot(x, y),
            // Three buttons of a window.
            None => if y.abs_diff(BAR / 2) < 6 && x < 80 && x % 24 > 11 { [2, 7, 3][(x / 24 % 3) as usize] } else { LINES },
        });
        let taken = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        Ok(Shot { mime: Mime::Png, data, width, height, taken, of })
    }

    pub fn act(&mut self, target: LookTarget, act: LookAct) -> Result<(), String> {
        if target == LookTarget::screen(SCREEN) {
            return self.desk.act(act);
        }
        if target != LookTarget::pane(PAGE) {
            return Err("View only: open the page itself to tap in it".into());
        }
        match act {
            LookAct::Tap { x, y, .. } => (self.marker, self.taps) = (Some((x, y)), self.taps + 1),
            LookAct::Scroll { dy, .. } => self.down = (self.down + dy).clamp(0.0, LONG - 1.0),
            LookAct::Text(text) => self.typed += &text,
            LookAct::Key(LookKey::Backspace, _) => drop(self.typed.pop()),
            LookAct::Key(LookKey::Enter, _) => self.typed.clear(),
            LookAct::Key(..) => {}
            LookAct::Press { .. } | LookAct::Drag { .. } | LookAct::Move { .. } => return Err("a page takes a tap, and no other click".into()),
            LookAct::Nav(LookNav::Reload) => *self = Self { at: self.at, desk: std::mem::take(&mut self.desk), ..Self::default() },
            LookAct::Nav(nav) => {
                let at = if nav == LookNav::Back { self.at.checked_sub(1) } else { Some(self.at + 1) };
                let at = at.filter(|at| *at < BANDS.len()).ok_or("there is no page to go to")?;
                *self = Self { at, desk: std::mem::take(&mut self.desk), ..Self::default() };
            }
        }
        Ok(())
    }

    /// The color at a place of the page as it is seen.
    fn dot(&self, x: u32, y: u32) -> u8 {
        if let Some((left, top)) = self.marker {
            let far = (f64::from(x) - left * f64::from(SIZE.width)).hypot(f64::from(y) - top * f64::from(SIZE.height));
            if (10.0..18.0).contains(&far) {
                return MARKER;
            }
        }
        let y = y + (self.down * f64::from(SIZE.height)) as u32;
        let within = |left: u32, top: u32, width: u32, height: u32| (left..left + width).contains(&x) && (top..top + height).contains(&y);
        // What is typed is a row of bars in a field, and time goes on in the band.
        let (letters, seconds) = (self.typed.chars().count().min(35) as u32, self.ticks % 20 + 1);
        if within(40, 30, seconds * 36, 20) {
            PAPER
        } else if y < 80 {
            BANDS[self.at]
        } else if within(60, 128, letters * 20, 24) && (x - 60) % 20 < 14 {
            INK
        } else if within(40, 120, 720, 40) {
            LINES
        } else if y > 200 && y % 40 < 14 && x > 40 && x < 440 + (y / 40 * 83) % 320 {
            // Paragraphs, no two lines of the same length.
            if (y / 40).is_multiple_of(5) { BANDS[self.at] } else { LINES }
        } else {
            PAPER
        }
    }
}

/// A picture for a note: how many tests failed of those that ran, another each time.
pub fn chart(n: u32) -> Vec<u8> {
    let bar = |x: u32| 80 + (x / 80 + n) * 97 % 260;
    draw(Size { width: 640, height: 400 }, LARGEST, |x, y| if x % 80 > 20 && 380 - y.min(380) < bar(x) && y < 380 { [3, 2][usize::from((x / 80 + n).is_multiple_of(4))] } else { PAPER }).2
}

/// The picture of something that is `of` large, with at most `max` dots on its
/// longest side: how wide and high it is, and the file.
fn draw(of: Size, max: u32, dot: impl Fn(u32, u32) -> u8) -> (u32, u32, Vec<u8>) {
    let longest = of.width.max(of.height);
    let max = max.min(longest).min(LARGEST);
    let scaled = |side: u32| (side * max / longest).max(1);
    let (width, height) = (scaled(of.width), scaled(of.height));
    let mut rows = Vec::with_capacity(((width + 1) * height) as usize);
    for y in 0..height {
        rows.push(0);
        rows.extend((0..width).map(|x| dot(x * of.width / width, y * of.height / height)));
    }
    (width, height, png(width, height, &rows))
}

/// A PNG of `rows`, each with a zero before it, whose dots are colors of `COLORS`.
/// Nothing of it is made smaller, which needs no more than this.
fn png(width: u32, height: u32, rows: &[u8]) -> Vec<u8> {
    let mut packed = vec![0x78, 0x01];
    let mut blocks = rows.chunks(0xffff).peekable();
    while let Some(block) = blocks.next() {
        let len = block.len() as u16;
        packed.push(u8::from(blocks.peek().is_none()));
        packed.extend(len.to_le_bytes());
        packed.extend((!len).to_le_bytes());
        packed.extend(block);
    }
    let (a, b) = rows.iter().fold((1, 0), |(a, b), byte| {
        let a = (a + u32::from(*byte)) % 65521;
        (a, (b + a) % 65521)
    });
    packed.extend((b << 16 | a).to_be_bytes());

    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |name: &[u8; 4], data: &[u8]| {
        file.extend((data.len() as u32).to_be_bytes());
        let from = file.len();
        file.extend(name);
        file.extend(data);
        file.extend(crc(&file[from..]).to_be_bytes());
    };
    let size = [width.to_be_bytes(), height.to_be_bytes()].concat();
    chunk(b"IHDR", &[&size[..], &[8, 3, 0, 0, 0]].concat());
    chunk(b"PLTE", COLORS.as_flattened());
    chunk(b"IDAT", &packed);
    chunk(b"IEND", &[]);
    file
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |crc, byte| (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { crc >> 1 ^ 0xedb8_8320 } else { crc >> 1 }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_remote::LookMods;

    #[test]
    fn a_picture_has_the_shape_of_the_page_and_shows_what_was_done() {
        let mut sights = Sights::default();
        let page = LookTarget::pane(PAGE);
        let first = sights.shot(page, 400).unwrap();
        assert_eq!((first.width, first.height, first.of), (400, 300, SIZE));
        assert!(first.data.starts_with(b"\x89PNG"));
        for act in [LookAct::Tap { x: 0.5, y: 0.5, mods: LookMods::NONE }, LookAct::Text("ab".into()), LookAct::Scroll { dx: 0.0, dy: 0.5 }, LookAct::Nav(LookNav::Forward)] {
            let before = sights.shot(page, 400).unwrap().data;
            sights.act(page, act).unwrap();
            assert_ne!(sights.shot(page, 400).unwrap().data, before);
        }
        assert_eq!(sights.title(), "Page 2");
        assert!(sights.act(LookTarget::window(WINDOW), LookAct::Key(LookKey::Enter, LookMods::NONE)).is_err());
        assert!(sights.shot(LookTarget::screen(CLOSED), 400).is_err() && sights.shot(LookTarget::pane(1), 400).is_err());
    }

    #[test]
    fn the_sum_of_a_chunk_is_that_of_every_png() {
        assert_eq!(crc(b"IEND"), 0xae42_6082);
    }
}
