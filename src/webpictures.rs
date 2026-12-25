//! Pictures of a page for an agent, no larger than they need to be: one
//! element, what is in view reduced, or only what changed. Each comes with
//! the way back from a point of it to the page.
//!
//! The web view gives the whole of what shows, as sharp as it is drawn. All
//! that is made of it is made here, on a thread of its own, and is the same
//! for either engine.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use nyx_sight::coords::{Geometry, Point, Rect, ViewMap};
use nyx_sight::diff::Tolerance;
use nyx_sight::tokens::Anthropic;
use nyx_sight::{Image, ObserveOptions, Rest, Since, View};

use crate::pagescript::Look;
use crate::webmarks::{self, Marks};
use crate::webmoving::Motion;
use crate::webocr::{self, Known};
use crate::webview::browser::{self, NO_PICTURE, Taken};

/// Room around an element, and the least a picture of one shows on a side, in
/// pixels of the page.
const ROOM: f64 = 8.0;
const LEAST: f64 = 64.0;
/// Up to this many pixels of the page an element is shown as sharp as it is
/// drawn: small text gets legible for little.
const SHARP: f64 = 90_000.0;
/// The longest side of what is in view once reduced, and of an element.
const SMALL: f64 = 1280.0;
const LONG: f64 = 1568.0;
/// The colour a field is painted in whose text is not to be told.
const HIDDEN: [u8; 3] = [128; 3];

/// What of the page a picture shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Of {
    /// All that is in view, as it is drawn.
    #[default]
    View,
    /// The same, reduced.
    Small,
    Element(u32),
    /// What changed since the last picture that was given. The agent may say which
    /// one it has.
    Changes(Option<u32>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Order {
    pub of: Of,
    /// With the numbers of the elements.
    pub marks: bool,
}

/// How the page stood when a picture was taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
}

impl Seat {
    /// `None` when the page did not say.
    pub fn of(look: &Look) -> Option<Seat> {
        (look.width > 0.0 && look.height > 0.0).then_some(Seat { width: look.width, height: look.height, x: look.x, y: look.y })
    }

    /// Why a picture taken then says nothing of what changed until `now`.
    fn moved(&self, now: &Seat) -> Option<&'static str> {
        if (self.width, self.height) != (now.width, now.height) {
            Some("the page shows in another size since the last one")
        } else if (self.x, self.y) != (now.x, now.y) {
            Some("the page was scrolled since the last one")
        } else {
            None
        }
    }
}

/// The page as an agent knows it from pictures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Given {
    /// What is in view, as a PNG file: all of it was given, or parts of it
    /// later than others.
    pub view: Option<(Arc<Vec<u8>>, Seat)>,
    /// The same as a wait saw it that ended since, reduced.
    pub waited: Option<(Arc<Image>, Seat)>,
}

impl Given {
    /// All of `png` was given.
    pub fn all(png: Arc<Vec<u8>>, look: &Look) -> Given {
        Given { view: Seat::of(look).map(|seat| (png, seat)), waited: None }
    }

    /// What a wait for a change compares the page with, as it stands now.
    pub fn from(&self, look: &Look) -> Option<From> {
        let now = Seat::of(look)?;
        let waited = self.waited.as_ref().filter(|(_, seat)| *seat == now).map(|(image, _)| From::Seen(image.clone()));
        waited.or_else(|| self.view.as_ref().filter(|(_, seat)| self.waited.is_none() && *seat == now).map(|(png, _)| From::Given(png.clone())))
    }
}

/// See `Given::from`.
#[derive(Clone, Debug, PartialEq)]
pub enum From {
    Given(Arc<Vec<u8>>),
    Seen(Arc<Image>),
    /// It was taken for this.
    Taken(Taken),
}

/// Where something of NyX's own shows over the page, in the page's pixels from
/// the top left of the view: no change of the page. Clones share it, so that a
/// wait under way hears of what moved.
#[derive(Clone, Debug, Default)]
pub struct Cover(Arc<Mutex<Vec<Rect<f64>>>>);

impl Cover {
    pub fn set(&self, areas: Vec<Rect<f64>>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = areas;
    }

    pub fn areas(&self) -> Vec<Rect<f64>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl PartialEq for Cover {
    fn eq(&self, other: &Cover) -> bool {
        self.areas() == other.areas()
    }
}

/// A wait for what is in view to change.
#[derive(Clone, Debug, PartialEq)]
pub struct Wait {
    pub from: Option<From>,
    /// How wide the page shows, in its pixels.
    pub width: f64,
    pub cover: Cover,
}

impl Wait {
    /// Not on the main thread: it may read a picture. `tolerance`: how much the
    /// frames that follow differ from each other by themselves.
    pub fn begin(&self, tolerance: Tolerance) -> Rest {
        // An exact picture has colours that one of the other kind never shows.
        let exact = |image: Image| if tolerance == Tolerance::EXACT { image } else { image.like_jpeg() };
        let from = match &self.from {
            Some(From::Given(png)) => read(png).ok().map(exact),
            Some(From::Seen(image)) => Some((**image).clone()),
            Some(From::Taken(taken)) => taken.image().ok().map(exact),
            None => None,
        };
        Rest::new(from, self.width, tolerance)
    }
}

/// What is to be made of a picture of the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Task {
    Picture(Order, Option<Marks>),
    /// The text in it is recognised.
    Read(Known),
}

/// The same with all it takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub task: Task,
    pub taken: Taken,
    pub look: Look,
    pub given: Given,
    /// The pictures before this one, for what changed.
    pub motion: Option<Box<Motion>>,
}

/// One picture for the agent.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// The file.
    pub png: Arc<Vec<u8>>,
    pub map: ViewMap,
}

/// A line of text that was recognised, and its middle in the page's pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub at: Point,
    pub text: String,
    pub sure: bool,
}

/// What came of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Made {
    /// `why`: it is all that is in view, though only what changed was asked for.
    /// `moves`: where something keeps moving, in the page's pixels, which is no
    /// change that was told.
    Pictures { list: Vec<Picture>, why: Option<&'static str>, given: Given, moves: Vec<Rect<f64>> },
    /// Nothing changed.
    Nothing { given: Given, moves: Vec<Rect<f64>> },
    /// Another picture is needed after this time, to tell what only moves.
    More(Box<Motion>, Duration),
    Text { lines: Vec<Read>, unknown: Vec<String> },
    Failed(String),
}

fn read(png: &[u8]) -> Result<Image, String> {
    let mut image = Image::default();
    image.decode(png).map_err(|e| e.to_string())?;
    Ok(image)
}

fn file_of(image: &Image) -> Result<Arc<Vec<u8>>, String> {
    image.to_png().map(Arc::new).map_err(|e| e.to_string())
}

/// `marks` drawn over `image`.
fn marked(image: &Image, marks: &Marks) -> Option<Image> {
    let layer = browser::marks_layer(marks, image.width, image.height)?;
    let mut image = image.clone();
    for (to, over) in image.rgb.as_chunks_mut::<3>().0.iter_mut().zip(layer.as_chunks::<4>().0) {
        // Its colours are already less by how much shows through.
        let through = 255 - u16::from(over[3]);
        for (to, over) in to.iter_mut().zip(over) {
            *to = (u16::from(*over) + (u16::from(*to) * through + 127) / 255).min(255) as u8;
        }
    }
    Some(image)
}

/// The size to show `part` in: `sharp`: as it is drawn, else with one dot to a
/// pixel of the page; never so large that whoever looks at it reduces it.
fn size(part: Rect<u32>, scale: Point, sharp: bool, edge: f64) -> (u32, u32) {
    let (w, h) = (f64::from(part.width), f64::from(part.height));
    // A page that is zoomed in is drawn sharper than that.
    let most = if sharp { 2.0 } else { 1.0 };
    let by = (most / scale.x.max(scale.y)).min(1.0).min(edge / w.max(h));
    let side = |v: f64| ((v * by).round() as u32).max(1);
    Anthropic::STANDARD.resized(side(w), side(h))
}

fn view(image: &Image, part: Rect<u32>, (width, height): (u32, u32), geometry: Geometry) -> Result<Picture, String> {
    let small = image.crop(part, width, height);
    let map = ViewMap { part, width: small.width, height: small.height, geometry };
    Ok(Picture { png: file_of(&small)?, map })
}

/// `area` of the page in the dots of a picture of it, as far as it goes.
fn dots([x, y, w, h]: [f64; 4], scale: Point, frame: Rect<u32>) -> Rect<u32> {
    let along = |at: f64, long: f64, by: f64, most: u32| {
        let from = ((at * by).floor().max(0.0) as u32).min(most.saturating_sub(1));
        let to = (((at + long) * by).ceil().max(0.0) as u32).clamp(from + 1, most.max(from + 1));
        (from, to - from)
    };
    let (x, width) = along(x, w, scale.x, frame.width);
    let (y, height) = along(y, h, scale.y, frame.height);
    Rect::new(x, y, width, height)
}

/// `area` with a little room around it, inside of what shows.
fn roomy([x, y, w, h]: [f64; 4], look: &Look) -> [f64; 4] {
    let along = |at: f64, long: f64, most: f64| {
        let want = (long + 2.0 * ROOM).max(LEAST).min(most);
        let from = (at + long / 2.0 - want / 2.0).clamp(0.0, most - want);
        (from, want)
    };
    let (x, w) = along(x, w, look.width);
    let (y, h) = along(y, h, look.height);
    [x, y, w, h]
}

impl Work {
    /// Takes a moment, and for `Task::Read` some seconds: not on the main
    /// thread.
    pub fn run(self) -> Made {
        self.make().unwrap_or_else(Made::Failed)
    }

    fn make(mut self) -> Result<Made, String> {
        if matches!(self.task, Task::Picture(order, _) if order == Order::default()) {
            return self.whole();
        }
        let motion = self.motion.take();
        let image = self.taken.image()?;
        let seat = Seat::of(&self.look).ok_or("the page did not say how large it shows")?;
        let scale = Point::new(f64::from(image.width) / seat.width, f64::from(image.height) / seat.height);
        let geometry = Geometry { scale, scroll: Point::new(seat.x, seat.y), zoom: 1.0 };
        match &self.task {
            Task::Picture(order, marks) => self.picture(*order, marks.as_ref(), &image, motion, seat, geometry),
            Task::Read(known) => self.text(known, image, scale),
        }
    }

    /// All that is in view as it is drawn, in the file the engine makes of it:
    /// also of a page that could not say how it stands.
    fn whole(&self) -> Result<Made, String> {
        let png = self.taken.file().ok_or(NO_PICTURE)?;
        let (width, height) = webmarks::png_size(&png).unwrap_or_default();
        let geometry = Geometry { scale: Point::new(1.0, 1.0), scroll: Point::new(self.look.x, self.look.y), zoom: 1.0 };
        let map = ViewMap { part: Rect::new(0, 0, width, height), width, height, geometry };
        let given = Given::all(png.clone(), &self.look);
        Ok(Made::Pictures { list: vec![Picture { png, map }], why: None, given, moves: Vec::new() })
    }

    /// What the agent knows once it was given all of `image`. It is kept as a
    /// file, a small part of the size: each page has one for as long as it is
    /// there. That takes a moment, so only for what is given.
    fn all(&self, image: &Image) -> Result<Given, String> {
        let png = match &self.taken {
            Taken::Png(png) => png.clone(),
            Taken::Snapshot(_) => file_of(image)?,
        };
        Ok(Given::all(png, &self.look))
    }

    fn picture(&self, order: Order, marks: Option<&Marks>, image: &Image, motion: Option<Box<Motion>>, seat: Seat, geometry: Geometry) -> Result<Made, String> {
        let drawn = match marks.filter(|m| !m.list.is_empty()) {
            Some(marks) => Some(marked(image, marks).ok_or("the numbers could not be drawn")?),
            None => None,
        };
        let shown = drawn.as_ref().unwrap_or(image);
        let all = image.bounds();
        let whole = |edge: f64| view(shown, all, size(all, geometry.scale, false, edge), geometry);
        let given = || self.all(image);
        let one = |picture: Picture, why, given| Ok(Made::Pictures { list: vec![picture], why, given, moves: Vec::new() });
        match order.of {
            Of::View => one(view(shown, all, (image.width, image.height), geometry)?, None, given()?),
            Of::Small => one(whole(SMALL)?, None, given()?),
            Of::Element(_) => {
                let area = self.look.part.as_ref().ok_or("the page did not say where that is")?.area;
                let area = roomy(area, &self.look);
                let part = dots(area, geometry.scale, all);
                let picture = view(shown, part, size(part, geometry.scale, area[2] * area[3] <= SHARP, LONG), geometry)?;
                one(picture, None, self.knows(image, part, seat))
            }
            Of::Changes(_) => {
                let Some((before, stood)) = &self.given.view else {
                    return one(whole(SMALL)?, Some("no picture of this page was given before"), given()?);
                };
                if let Some(why) = stood.moved(&seat) {
                    return one(whole(SMALL)?, Some(why), given()?);
                }
                let motion = match motion {
                    Some(mut motion) => {
                        if !motion.takes(image.clone()) {
                            return one(whole(SMALL)?, Some("the page shows in another size since the last one"), given()?);
                        }
                        motion
                    }
                    None => {
                        let before = read(before)?;
                        match nyx_sight::since(&before, image, geometry, &ObserveOptions::default()) {
                            // What it was compared with stays: small steps add up.
                            Since::Nothing => return Ok(Made::Nothing { given: Given { waited: None, ..self.given.clone() }, moves: Vec::new() }),
                            _ if before.bounds() != image.bounds() => return one(whole(SMALL)?, Some("most of what is in view changed"), given()?),
                            _ => Box::new(Motion::new(before, image.clone())),
                        }
                    }
                };
                if let Some(gap) = motion.next() {
                    return Ok(Made::More(motion, gap));
                }
                let (before, now, moves) = motion.ends();
                let moves = moves.iter().map(|r| geometry.rect_to_viewport(*r)).collect();
                match nyx_sight::since(&before, &now, geometry, &ObserveOptions::default()) {
                    Since::Nothing => Ok(Made::Nothing { given: Given { waited: None, ..self.given.clone() }, moves }),
                    Since::Most => one(whole(SMALL)?, Some("most of what is in view changed"), given()?),
                    Since::Parts(parts) => {
                        let mut known = before;
                        let mut list = Vec::new();
                        for View { map, .. } in parts {
                            known.copy_part(image, map.part);
                            list.push(view(shown, map.part, Anthropic::STANDARD.resized(map.width, map.height), geometry)?);
                        }
                        list.sort_by_key(|p| (p.map.part.y, p.map.part.x));
                        Ok(Made::Pictures { list, why: None, given: Given::all(file_of(&known)?, &self.look), moves })
                    }
                }
            }
        }
    }

    /// What the agent knows once it also was given `part` of `image`: of a page
    /// that stands elsewhere nothing it had is changed.
    fn knows(&self, image: &Image, part: Rect<u32>, seat: Seat) -> Given {
        let mut given = self.given.clone();
        if let Some((png, stood)) = &mut given.view
            && *stood == seat
            && let Ok(mut known) = read(png)
            && known.bounds() == image.bounds()
        {
            known.copy_part(image, part);
            if let Ok(now) = file_of(&known) {
                *png = now;
            }
        }
        if let Some((known, stood)) = &mut given.waited
            && *stood == seat
        {
            let by = (image.width / known.width.max(1)).max(1);
            let small = image.reduced(by);
            // Only what was given whole.
            let (left, top) = (part.x.div_ceil(by), part.y.div_ceil(by));
            let (right, bottom) = ((part.right() / by).min(known.width), (part.bottom() / by).min(known.height));
            if small.bounds() == known.bounds() && left < right && top < bottom {
                Arc::make_mut(known).copy_part(&small, Rect::new(left, top, right - left, bottom - top));
            }
        }
        given
    }

    fn text(&self, known: &Known, mut image: Image, scale: Point) -> Result<Made, String> {
        let all = image.bounds();
        for field in &self.look.hidden {
            image.blank(dots(*field, scale, all), HIDDEN);
        }
        let part = self.look.part.as_ref().map_or(all, |part| dots(part.area, scale, all));
        let found = known.read(&image.crop(part, part.width, part.height), self.look.language.as_deref())?;
        let line = |webocr::Line { text, area: [x, y, w, h], sure }| Read {
            at: Point::new((f64::from(part.x) + x + w / 2.0) / scale.x, (f64::from(part.y) + y + h / 2.0) / scale.y),
            text,
            sure,
        };
        Ok(Made::Text { lines: found.lines.into_iter().map(line).collect(), unknown: found.unknown })
    }
}

/// `v` with at most `most` digits after the point.
fn digits(v: f64, most: usize) -> String {
    let text = format!("{v:.most$}");
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    if text == "-0" { "0".into() } else { text.into() }
}

/// How a point measured in the picture becomes one for `click --at`.
pub fn way(map: &ViewMap) -> String {
    let scale = map.geometry.scale;
    let axis = |name: &str, from: u32, part: u32, size: u32, scale: f64| {
        let start = digits(f64::from(from) / scale, 2);
        let by = digits(f64::from(part) / f64::from(size.max(1)) / scale, 4);
        let along = if by == "1" { name.to_string() } else { format!("{name}*{by}") };
        if start == "0" { along } else { format!("{start}+{along}") }
    };
    let x = axis("X", map.part.x, map.part.width, map.width, scale.x);
    let y = axis("Y", map.part.y, map.part.height, map.height, scale.y);
    if (x.as_str(), y.as_str()) == ("X", "Y") { "a point X,Y of the picture is X,Y for click --at".into() } else { format!("a point X,Y of the picture is {x},{y} for click --at") }
}

/// How much of the page the picture shows, in its pixels.
pub fn shows(map: &ViewMap) -> String {
    let scale = map.geometry.scale;
    format!("{}x{} px", (f64::from(map.part.width) / scale.x).round(), (f64::from(map.part.height) / scale.y).round())
}

/// The file of picture `n`, from 0 on: `page.png`, `page-2.png`.
pub fn file(first: &Path, n: usize) -> PathBuf {
    if n == 0 {
        return first.to_path_buf();
    }
    let mut name = first.file_stem().unwrap_or_default().to_os_string();
    name.push(format!("-{}", n + 1));
    if let Some(end) = first.extension() {
        name.push(".");
        name.push(end);
    }
    first.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_pictures_are_named_after_the_first() {
        assert_eq!(file(Path::new("/a/page.png"), 0), Path::new("/a/page.png"));
        assert_eq!(file(Path::new("/a/page.png"), 1), Path::new("/a/page-2.png"));
        assert_eq!(file(Path::new("/a/page"), 2), Path::new("/a/page-3"));
        assert_eq!(file(Path::new("/a/v1.2/a.b.png"), 1), Path::new("/a/v1.2/a.b-2.png"));
    }

    #[test]
    fn numbers_are_as_short_as_they_can_be() {
        assert_eq!([digits(3.0, 2), digits(9.5, 2), digits(-0.001, 2), digits(1.0 / 3.0, 4), digits(100.0, 0)], ["3", "9.5", "0", "0.3333", "100"]);
    }
}
