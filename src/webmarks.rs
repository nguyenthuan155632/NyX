//! Where the numbers go in a picture of a page: an outline around each
//! element with a reference, and a small tag with `e14` beside it. They are
//! drawn in the picture alone, so the page never has them and cannot tell.

use crate::pagescript::{Look, Thing};

/// The size of a tag: a letter of it, what is around them, and its height.
const LETTER: f64 = 7.0;
const PAD: f64 = 3.0;
const HIGH: f64 = 14.0;

/// How many colours there are to tell neighbours apart (see `Mark::colour`).
pub const COLOURS: usize = 6;

/// Left, top, width and height, in pixels of the page from the top left of
/// what shows.
pub type Area = [f64; 4];

/// What is drawn for one element.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// `e14`.
    pub text: String,
    pub outlines: Vec<Area>,
    pub tag: Area,
    /// Of the outline and the tag, below `COLOURS`.
    pub colour: usize,
}

/// All that is drawn in a picture. `width`: of the page as it shows, which the
/// picture's own is compared with.
#[derive(Clone, Debug, PartialEq)]
pub struct Marks {
    pub width: f64,
    pub list: Vec<Mark>,
}

/// How much of `a` is under `b`.
pub fn overlap(a: &Area, b: &Area) -> f64 {
    let side = |i: usize| (a[i] + a[i + 2]).min(b[i] + b[i + 2]) - a[i].max(b[i]);
    side(0).max(0.0) * side(1).max(0.0)
}

/// The marks of what `look` found.
pub fn marks(look: &Look) -> Marks {
    let mut list: Vec<Mark> = Vec::new();
    for (n, thing) in look.things.iter().enumerate() {
        let Some(first) = thing.boxes.first() else { continue };
        let text = format!("e{}", thing.id);
        let size = [text.len() as f64 * LETTER + 2.0 * PAD, HIGH];
        let tag = place(first, size, thing, look, &list);
        list.push(Mark { text, outlines: thing.boxes.clone(), tag, colour: n % COLOURS });
    }
    Marks { width: look.width, list }
}

/// Where the tag of `thing` covers the least: at a corner of its first box,
/// outside of it if there is room, else inside.
fn place(of: &Area, [w, h]: [f64; 2], thing: &Thing, look: &Look, before: &[Mark]) -> Area {
    let [left, top, wide, high] = *of;
    let (right, bottom) = (left + wide, top + high);
    let corners = [
        [left, top - h],
        [right - w, top - h],
        [left - w, top],
        [right, top],
        [left, bottom],
        [right - w, bottom],
        [right - w, top],
        [right - w, bottom - h],
        [left, top],
    ];
    let inside = |at: f64, size: f64, most: f64| at.min(most - size).max(0.0);
    let cost = |tag: &Area| {
        let tags: f64 = before.iter().map(|m| overlap(tag, &m.tag)).sum();
        let own: f64 = thing.texts.iter().map(|t| overlap(tag, t)).sum();
        let others: f64 = look.things.iter().filter(|t| t.id != thing.id).flat_map(|t| &t.texts).map(|t| overlap(tag, t)).sum();
        // A tag nobody can read is worst; a covered word can still be guessed.
        8.0 * tags + 2.0 * own + 1.5 * others
    };
    let mut best = ([left, top, w, h], f64::INFINITY);
    for (n, [x, y]) in corners.into_iter().enumerate() {
        let tag = [inside(x, w, look.width), inside(y, h, look.height), w, h];
        // Of two as good the first.
        let cost = cost(&tag) + n as f64;
        if cost < best.1 {
            best = (tag, cost);
        }
    }
    best.0
}

/// The size of a PNG, in its own dots.
pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    let number = |at: usize| png.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    Some((number(16)?, number(20)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thing(id: u32, area: Area) -> Thing {
        Thing { id, name: String::new(), boxes: vec![area], texts: vec![area] }
    }

    fn look(things: Vec<Thing>) -> Look {
        Look { width: 800.0, height: 600.0, things, ..Look::default() }
    }

    #[test]
    fn a_tag_stands_on_its_element_not_over_it() {
        let all = marks(&look(vec![thing(14, [100.0, 100.0, 80.0, 20.0])]));
        let [mark] = &all.list[..] else { panic!() };
        assert_eq!((mark.text.as_str(), mark.tag), ("e14", [100.0, 86.0, 27.0, HIGH]));
        assert_eq!(overlap(&mark.tag, &mark.outlines[0]), 0.0);
        assert_eq!(all.width, 800.0);
    }

    #[test]
    fn a_tag_stays_in_the_picture() {
        for area in [[0.0, 0.0, 800.0, 600.0], [0.0, 0.0, 30.0, 10.0], [790.0, 590.0, 10.0, 10.0], [0.0, 300.0, 5.0, 5.0]] {
            let tag = marks(&look(vec![thing(1234, area)])).list[0].tag;
            assert!(tag[0] >= 0.0 && tag[1] >= 0.0 && tag[0] + tag[2] <= 800.0 && tag[1] + tag[3] <= 600.0, "{area:?}: {tag:?}");
        }
    }

    #[test]
    fn tags_of_neighbours_do_not_cover_each_other() {
        // A list with lines closer than a tag is high, and a row of icons.
        let lines = (0..20).map(|n| thing(n + 1, [40.0, 40.0 + 12.0 * n as f64, 200.0, 12.0]));
        let icons = (0..12).map(|n| thing(n + 100, [300.0 + 18.0 * n as f64, 40.0, 16.0, 16.0]));
        for things in [lines.collect::<Vec<_>>(), icons.collect()] {
            let all = marks(&look(things)).list;
            for (n, a) in all.iter().enumerate() {
                let hidden: f64 = all[n + 1..].iter().map(|b| overlap(&a.tag, &b.tag)).sum();
                assert!(hidden < a.tag[2] * a.tag[3] * 0.5, "{}: {hidden}", a.text);
            }
        }
    }

    #[test]
    fn a_tag_goes_where_the_element_has_no_words() {
        // Nothing around it is free, but its right end is.
        let mut row = thing(5, [0.0, 0.0, 800.0, 600.0]);
        row.texts = vec![[0.0, 0.0, 300.0, 600.0]];
        let mark = &marks(&look(vec![row.clone()])).list[0];
        assert_eq!(overlap(&mark.tag, &row.texts[0]), 0.0);
    }

    #[test]
    fn the_size_of_a_png_is_read() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 10, 0, 0, 0, 7, 8, 8, 6]);
        assert_eq!(png_size(&png), Some((2560, 1800)));
        assert_eq!(png_size(&png[..20]), None);
        assert_eq!(png_size(b"GIF89a, and what follows it is long enough"), None);
    }
}
