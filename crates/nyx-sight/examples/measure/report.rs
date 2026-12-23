//! A record of what a run saw and sent, as a web page with pictures. It does
//! the work of [`Watch`] on the calling thread, so that every picture is of
//! the very frame a decision was made on.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use nyx_sight::coords::Rect;
use nyx_sight::{
    Capture, CaptureOptions, Cause, Image, Observation, ObserveOptions, Observer, Page, Result,
    Sight, Watch,
};

use crate::MODELS;

/// Where observations come from.
pub trait Source {
    fn next(&mut self, timeout: Duration) -> Result<Option<Sight>>;
}

impl Source for Watch {
    fn next(&mut self, timeout: Duration) -> Result<Option<Sight>> {
        Watch::next(self, timeout)
    }
}

/// The most that is kept of one run.
const ENTRIES: usize = 150;
const BYTES: usize = 60 << 20;
/// Width of the pictures of whole frames.
const WIDTH: u32 = 960;

const SENT: [u8; 3] = [230, 20, 60];
const HELD: [u8; 3] = [255, 150, 0];

struct Expected {
    name: String,
    /// The observation that showed it, and how long after the change.
    shown: Option<(u64, f64)>,
}

pub struct Recorder {
    dir: PathBuf,
    capture: Capture,
    observer: Observer,
    start: Instant,
    file: Vec<u8>,
    image: Image,
    newest: (u64, SystemTime),
    document: u64,
    /// Frames compared since the last observation.
    frames: u32,
    all_frames: u32,
    entries: usize,
    left_out: usize,
    bytes: usize,
    body: String,
    expected: Vec<Expected>,
}

impl Recorder {
    pub fn start(page: &Page, dir: &Path) -> Result<Recorder> {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("{}: {e}", dir.display());
        }
        Ok(Recorder {
            dir: dir.to_path_buf(),
            capture: Capture::start(page, CaptureOptions::default())?,
            observer: Observer::new(ObserveOptions::default()),
            start: Instant::now(),
            file: Vec::new(),
            image: Image::default(),
            newest: (0, SystemTime::UNIX_EPOCH),
            document: 0,
            frames: 0,
            all_frames: 0,
            entries: 0,
            left_out: 0,
            bytes: 0,
            body: String::new(),
            expected: Vec::new(),
        })
    }

    pub fn expect(&mut self, name: &str, shown: Option<(u64, f64)>) {
        let name = name.to_string();
        self.expected.push(Expected { name, shown });
    }

    fn picture(&mut self, name: &str, image: &Image) -> Result<()> {
        let file = image.to_png()?;
        self.bytes += file.len();
        if let Err(e) = std::fs::write(self.dir.join(name), file) {
            eprintln!("{name} was not written: {e}");
        }
        Ok(())
    }

    fn record(&mut self, o: &Observation) -> Result<()> {
        let frames = std::mem::take(&mut self.frames);
        if self.entries == ENTRIES || self.bytes >= BYTES {
            self.left_out += 1;
            return Ok(());
        }
        self.entries += 1;
        let whole = self.observer.look(Rect::new(0, 0, u32::MAX, u32::MAX));
        let part = whole.map.part;
        let (width, height) = (WIDTH, WIDTH * part.height / part.width);
        let mut small = whole.image.crop(whole.image.bounds(), width, height);
        let scale = small.width as f64 / part.width as f64;
        for r in &o.moving {
            outline(&mut small, *r, scale, HELD);
        }
        if !o.overview {
            for v in &o.views {
                outline(&mut small, v.map.part, scale, SENT);
            }
        }
        let name = format!("{:03}-frame.png", o.id);
        self.picture(&name, &small)?;

        let mut html = format!(
            "<article id=\"o{}\"><h3>#{} at {:.2} s, frame {}: {}</h3><p>{:.1}% of the frame changed; \
             {} frame(s) compared since the entry before.",
            o.id,
            o.id,
            (o.taken - self.start).as_secs_f64(),
            self.newest.0,
            reason(o),
            o.changed,
            frames,
        );
        html += " Estimated image tokens: ";
        for (i, m) in MODELS.iter().enumerate() {
            let sep = if i > 0 { "; " } else { "" };
            let _ = write!(html, "{sep}{} {}", escape(m.name()), o.tokens(*m));
        }
        html += ".</p>";
        if !o.moving.is_empty() {
            html += "<p class=\"held\">Held back, still moving: ";
            for (i, r) in o.moving.iter().enumerate() {
                let _ = write!(html, "{}{}", if i > 0 { ", " } else { "" }, describe(r));
            }
            html += "</p>";
        }
        let _ = write!(
            html,
            "<img src=\"{name}\" width=\"{}\" alt=\"\">",
            small.width
        );
        html += "<p>Sent:</p><div class=\"sent\">";
        for (i, v) in o.views.iter().enumerate() {
            let name = format!("{:03}-sent-{i}.png", o.id);
            self.picture(&name, &v.image)?;
            let css = o.geometry.rect_to_viewport(v.map.part);
            let _ = write!(
                html,
                "<figure><a href=\"{name}\"><img src=\"{name}\" alt=\"\"></a><figcaption>{}x{} px, from {} \
                 (viewport {:.0},{:.0} {:.0}x{:.0}; page scrolled to {:.0},{:.0})</figcaption></figure>",
                v.image.width,
                v.image.height,
                describe(&v.map.part),
                css.x,
                css.y,
                css.width,
                css.height,
                o.geometry.scroll.x,
                o.geometry.scroll.y,
            );
        }
        html += "</div></article>\n";
        self.body += &html;
        Ok(())
    }

    /// Writes the page. `numbers` were measured before, without recording.
    pub fn finish(self, title: &str, numbers: &str) -> Result<()> {
        let mut html = format!(
            "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{0}</title><style>{STYLE}</style></head>\
             <body><h1>{0}</h1><h2>Measured, with recording off</h2><pre>{1}</pre>",
            escape(title),
            escape(numbers),
        );
        let _ = write!(
            html,
            "<h2>Recorded, in a run of its own</h2><p>{} frames compared, {} observations. In the pictures, \
             <b class=\"red\">red</b> frames the parts that were sent and <b class=\"held\">orange</b> what \
             differed but was held back because it kept moving. A crop is sent with some surroundings. \
             A whole frame has no red outline.</p>",
            self.all_frames,
            self.entries + self.left_out,
        );
        if self.left_out > 0 {
            let _ = write!(
                html,
                "<p class=\"red\">{} later observations were left out: at most {ENTRIES} entries and {} MB \
                 are kept.</p>",
                self.left_out,
                BYTES >> 20
            );
        }
        if !self.expected.is_empty() {
            html += "<h2>Expected changes</h2><table><tr><th>Change</th><th>Result</th><th>After</th></tr>";
            for e in &self.expected {
                let name = escape(&e.name);
                let _ = match e.shown {
                    Some((id, took)) => write!(
                        html,
                        "<tr><td>{name}</td><td>delivered in <a href=\"#o{id}\">#{id}</a></td><td>{took:.0} ms</td></tr>"
                    ),
                    None => write!(
                        html,
                        "<tr><td>{name}</td><td class=\"red\">MISSED</td><td></td></tr>"
                    ),
                };
            }
            html += "</table>";
        }
        html += "<h2>Timeline</h2>";
        html += &self.body;
        html += "</body></html>\n";
        let path = self.dir.join("report.html");
        match std::fs::write(&path, html) {
            Ok(()) => println!("  recorded in {}", path.display()),
            Err(e) => eprintln!("{}: {e}", path.display()),
        }
        Ok(())
    }
}

impl Source for Recorder {
    fn next(&mut self, timeout: Duration) -> Result<Option<Sight>> {
        let end = Instant::now() + timeout;
        loop {
            let until = self.observer.due().map_or(end, |due| due.min(end));
            let wait = until.saturating_duration_since(Instant::now());
            if let Some(frame) = self.capture.latest(wait)? {
                let now = Instant::now();
                match frame.decode(&mut self.file, &mut self.image) {
                    Ok(geometry) => {
                        self.document = frame.document;
                        self.observer
                            .push(&mut self.image, geometry, self.document, now);
                        self.newest = (frame.id, frame.drawn);
                        self.frames += 1;
                        self.all_frames += 1;
                    }
                    Err(_) => {
                        self.observer.reset(now);
                        self.capture.refresh()?;
                    }
                }
            }
            if let Some(observation) = self.observer.take(Instant::now()) {
                self.record(&observation)?;
                let (frame, drawn) = self.newest;
                return Ok(Some(Sight {
                    observation,
                    frame,
                    drawn,
                }));
            }
            if Instant::now() >= end {
                return Ok(None);
            }
        }
    }
}

fn reason(o: &Observation) -> &'static str {
    match (o.cause, o.overview) {
        (Cause::First, _) => "first look, whole frame",
        (Cause::Navigation, _) => "navigation, whole frame",
        (Cause::Resize, _) => "resize, whole frame",
        (Cause::Lost, _) => "state lost, whole frame",
        (Cause::Resync, _) => "periodic resync, whole frame",
        (Cause::Change, false) => "small change, settled",
        (Cause::Change, true) => "large change, settled, whole frame",
        (Cause::StillMoving, false) => "still moving, shown at the time limit",
        (Cause::StillMoving, true) => "still moving, shown at the time limit, whole frame",
    }
}

fn describe(r: &Rect<u32>) -> String {
    format!("{},{} {}x{}", r.x, r.y, r.width, r.height)
}

/// Draws the border of a frame rectangle, two pixels wide, on a picture that
/// is `scale` times the size of the frame.
fn outline(image: &mut Image, r: Rect<u32>, scale: f64, color: [u8; 3]) {
    let at = |v: u32| (v as f64 * scale).round() as u32;
    let (left, right) = (at(r.x), at(r.right()).min(image.width));
    let (top, bottom) = (at(r.y), at(r.bottom()).min(image.height));
    for y in top..bottom {
        for x in left..right {
            if y < top + 2 || y + 2 >= bottom || x < left + 2 || x + 2 >= right {
                let i = (y * image.width + x) as usize * 3;
                image.rgb[i..i + 3].copy_from_slice(&color);
            }
        }
    }
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&#39;",
            c => out.push(c),
        }
    }
    out
}

const STYLE: &str = "body{font:14px/1.5 -apple-system,Helvetica,sans-serif;margin:24px auto;max-width:1100px;\
padding:0 16px;color:#222;background:#fff}pre{background:#f4f4f6;padding:12px;overflow:auto;font-size:12px}\
article{border-top:1px solid #ccc;padding:8px 0 20px}img{max-width:100%;border:1px solid #ddd}\
.sent{display:flex;flex-wrap:wrap;gap:12px}figure{margin:0;max-width:100%}figcaption{font-size:12px;color:#555}\
table{border-collapse:collapse}td,th{border:1px solid #ccc;padding:4px 10px;text-align:left}\
.red{color:#c8102e}.held{color:#b36200}";
