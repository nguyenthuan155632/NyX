//! The pictures that a program drew in a terminal, for a phone: where they are in
//! the lines that it is sent, by names that stay, and the one that it asks for.
//!
//! A picture is named by its pixels. So it has the same name on both screens, after
//! it was sent anew and after NyX was started again, and no other ever has it.

use std::fmt::Write;
use std::ops::Range;
use std::sync::Arc;

use nyx_images::{Area, Held, Images, Pixels, Placed};
use nyx_remote::{Picture, TermClip, TermLeftOut, TermPicture};
use nyx_vt::Terminal;
use sha2::{Digest, Sha256};

use crate::picture;

const GONE: &str = "this picture is not in the terminal any more";

/// Some of the pixels of a picture: where they begin, and how many.
type Part = [u32; 4];

/// What a terminal has in its lines `lines`. Its lock is held for this alone: no
/// pixel is looked at.
pub fn placed(images: &Images, term: &Terminal, lines: Range<u64>) -> Vec<Placed> {
    // Nearly no terminal has one, and the lines need not be read to know.
    if images.image_count() == 0 { Vec::new() } else { images.placed(term, lines) }
}

/// The same as a phone is told of it, in the `rows` lines from `first` on. The
/// first time that a picture is told of its pixels are read, to name it.
pub fn told(placed: Vec<Placed>, first: u64, rows: u32) -> (Vec<TermPicture>, Option<TermLeftOut>) {
    let mut all: Vec<_> = placed.into_iter().filter_map(|one| Some((unnamed(&one, first)?, one))).collect();
    let left_out = TermLeftOut::cut(&mut all, rows, |(told, _)| told);
    let named = |(told, one): (TermPicture, Placed)| TermPicture { id: name(&one.held, one.part), ..told };
    (all.into_iter().map(named).collect(), left_out)
}

/// It without its name.
fn unnamed(one: &Placed, first: u64) -> Option<TermPicture> {
    let row = |area: &Area| i32::try_from(area.line - first as i64).ok();
    let (whole, shown) = (&one.whole, &one.shown);
    let [_, _, width, height] = one.part.unwrap_or([0, 0, one.held.pixels.width, one.held.pixels.height]);
    Some(TermPicture {
        id: String::new(),
        row: row(whole)?,
        col: i32::try_from(whole.col).ok()?,
        rows: whole.rows,
        cols: whole.cols,
        width,
        height,
        z: one.z,
        fill: one.stretched,
        clip: Some(TermClip { row: row(shown)?, col: i32::try_from(shown.col).ok()?, rows: shown.rows, cols: shown.cols }),
    })
}

fn name(held: &Held, part: Option<Part>) -> String {
    let mut name = held.word(hash).to_string();
    for number in part.into_iter().flatten() {
        let _ = write!(name, ".{number}");
    }
    name
}

/// Half of a SHA-256: enough that no two pictures have the same.
fn hash(pixels: &Pixels) -> String {
    let mut hash = Sha256::new();
    hash.update(pixels.width.to_le_bytes());
    hash.update(pixels.height.to_le_bytes());
    hash.update(&pixels.rgba);
    hash.finalize()[..16].iter().fold(String::new(), |mut name, byte| {
        let _ = write!(name, "{byte:02x}");
        name
    })
}

/// The picture called `name` among those that a terminal has.
fn find(has: &[Held], name: &str) -> Option<(Arc<Pixels>, Option<Part>)> {
    let (word, part) = name.split_once('.').map_or((name, None), |(word, part)| (word, Some(part)));
    let known = has.iter().find(|held| held.known() == Some(word));
    // The program may have sent it anew since the phone was told of it.
    let held = known.or_else(|| has.iter().filter(|held| held.known().is_none()).find(|held| held.word(hash) == word))?;
    let part = match part {
        None => None,
        Some(part) => {
            let numbers: Vec<u32> = part.split('.').map(str::parse).collect::<Result<_, _>>().ok()?;
            let [x, y, w, h] = Part::try_from(numbers).ok()?;
            let inside = |from: u32, len: u32, all: u32| len > 0 && from.checked_add(len).is_some_and(|end| end <= all);
            if !inside(x, w, held.pixels.width) || !inside(y, h, held.pixels.height) {
                return None;
            }
            Some([x, y, w, h])
        }
    };
    Some((held.pixels.clone(), part))
}

/// The one called `name`, with at most `max` pixels on its longest side. `under` is
/// what the terminal has behind it.
pub fn picture(has: &[Held], name: &str, max: u32, under: [u8; 3]) -> Result<Picture, String> {
    let (pixels, part) = find(has, name).ok_or(GONE)?;
    picture::pixels(&pixels, part, max, under)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A terminal of 40 by 10 with cells of 10 by 20 pixels, and `text` in it.
    fn term(text: &str) -> (Terminal, Images) {
        let mut term = Terminal::new(40, 10, nyx_vt::Config::default());
        term.set_cell_size_px(10, 20);
        let images = Images::new();
        images.set_cell_size(10, 20);
        images.attach(&mut term);
        term.advance(text.as_bytes());
        (term, images)
    }

    fn base64(pixel: [u8; 3]) -> String {
        const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let all = pixel.iter().fold(0, |all, byte| all << 8 | usize::from(*byte));
        [18, 12, 6, 0].map(|by| char::from(SIGNS[all >> by & 63])).iter().collect()
    }

    /// 20 by 40 pixels, two cells by two, all of them as bright as `shade`.
    fn image(keys: &str, shade: u8) -> String {
        let pixels = base64([shade; 3]).repeat(20 * 40);
        format!("\x1b_G{keys},q=2,f=24,s=20,v=40;{pixels}\x1b\\")
    }

    fn seen((term, images): &(Terminal, Images)) -> (Vec<TermPicture>, Option<TermLeftOut>) {
        told(placed(images, term, term.abs_line(0)..term.abs_line(0) + 10), term.abs_line(0), 10)
    }

    #[test]
    fn a_picture_is_called_by_its_pixels() {
        let one = seen(&term(&image("a=T,i=1", 7))).0.remove(0);
        assert_eq!((one.row, one.col, one.rows, one.cols, one.width, one.height), (0, 0, 2, 2, 20, 40));
        assert_eq!(one.id.len(), 32);
        // In another terminal, under another number and at another place.
        let mut other = term(&format!("a\r\n{}", image("a=T,i=9", 7)));
        assert_eq!((&seen(&other).0[0].id, seen(&other).0[0].row), (&one.id, 1));
        // Other pixels under the same number.
        other.0.advance(image("a=T,i=9", 8).as_bytes());
        assert!(seen(&other).0.iter().all(|now| now.id != one.id));
    }

    #[test]
    fn a_part_of_a_picture_has_a_name_of_its_own() {
        let term = term(&(image("a=T,i=1", 7) + "\r\n\x1b_Ga=p,i=1,q=2,x=5,y=10,w=10,h=20\x1b\\"));
        let told = seen(&term).0;
        assert_eq!((told[1].id.as_str(), told[1].width, told[1].height), (format!("{}.5.10.10.20", told[0].id).as_str(), 10, 20));
        let has = term.1.held(&term.0);
        let got = |name: &str| picture(&has, name, 100, [0; 3]).map(|got| (got.width, got.height));
        assert_eq!((got(&told[0].id), got(&told[1].id)), (Ok((20, 40)), Ok((10, 20))));
        let word = &told[0].id;
        for bad in ["", "x", ".", &word[1..], &format!("{word}."), &format!("{word}.1.2.3"), &format!("{word}.0.0.21.1"), &format!("{word}.0.0.0.1"), &format!("{word}.4294967295.0.1.1"), &format!("{word}.0.0.1.1.1")] {
            assert_eq!(got(bad), Err(GONE.into()), "{bad}");
        }
    }

    #[test]
    fn one_that_was_sent_anew_is_found_before_it_is_told_of_again() {
        let mut term = term(&image("a=T,i=1", 7));
        let id = seen(&term).0.remove(0).id;
        term.0.advance(image("a=T,i=1", 7).as_bytes());
        assert!(find(&term.1.held(&term.0), &id).is_some());
        term.0.advance(b"\x1b_Ga=d,d=A,q=2\x1b\\");
        assert!(find(&term.1.held(&term.0), &id).is_none());
    }

    #[test]
    fn those_that_are_not_told_of_are_not_read() {
        // Each cell has one of its own, and there are 400.
        let one = |n: usize| {
            let pixel = base64([1, (n / 256) as u8, n as u8]);
            format!("\x1b[{};{}H\x1b_Ga=T,i={},q=2,C=1,c=1,r=1,f=24,s=1,v=1;{pixel}\x1b\\", n / 40 + 1, n % 40 + 1, n + 1)
        };
        let term = term(&(0..400).map(one).collect::<String>());
        let (told, left_out) = seen(&term);
        assert_eq!((told.len(), left_out), (100, Some(TermLeftOut { count: 300, row: 2, col: 20 })));
        assert_eq!(term.1.held(&term.0).iter().filter(|held| held.known().is_some()).count(), 100);
    }

    #[test]
    fn a_terminal_without_any_has_none() {
        assert_eq!(seen(&term("text")), (vec![], None));
    }
}
