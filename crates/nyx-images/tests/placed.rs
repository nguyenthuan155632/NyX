//! Where the images are, for whoever shows the terminal elsewhere: in the screen
//! and in the scrollback, whole or in part, and by a word that stays.

mod common;

use std::ops::Range;

use common::*;
use nyx_images::{Area, PLACEHOLDER, Placed, placeholder};
use nyx_vt::Config;

fn placed(t: &T, lines: Range<u64>) -> Vec<Placed> {
    t.images.placed(&t.term, lines)
}

/// Those on the screen.
fn seen(t: &T) -> Vec<Placed> {
    let top = t.term.abs_line(0);
    placed(t, top..top + t.term.lines() as u64)
}

fn area(line: i64, col: i64, rows: u32, cols: u32) -> Area {
    Area {
        line,
        col,
        rows,
        cols,
    }
}

/// An image of 20 by 40 pixels, which are two cells by two.
fn image(keys: &str) -> Vec<u8> {
    apc(&format!("{keys},f=24,s=20,v=40,q=2"), &[5; 20 * 40 * 3])
}

/// A virtual placement of image 7, `cols` by `rows`.
fn boxed(cols: u32, rows: u32) -> Vec<u8> {
    image(&format!("a=T,U=1,i=7,c={cols},r={rows}"))
}

/// The cells of row `row` of image 7, from column `col` on.
fn cells(row: u32, col: u32, len: u32) -> String {
    let mark = |n| placeholder::diacritic_char(n).unwrap();
    let cells = (col..col + len).map(|col| format!("{PLACEHOLDER}{}{}", mark(row), mark(col)));
    format!("\x1b[38;5;7m{}\x1b[39m", cells.collect::<String>())
}

fn word(p: &Placed) -> String {
    p.held
        .word(|pixels| format!("{}x{}", pixels.width, pixels.height))
        .into()
}

#[test]
fn a_placement_is_a_box_of_cells_that_goes_into_the_history_with_its_text() {
    let mut t = T::with(
        20,
        5,
        Config {
            scrollback: 10,
            ..Config::default()
        },
        1 << 20,
    );
    t.feed(b"one\r\n  ");
    t.feed(&image("a=T,i=3,z=-2"));
    let all = seen(&t);
    let [one] = &all[..] else { panic!("{all:?}") };
    assert_eq!((one.whole, one.shown), (area(1, 2, 2, 2), area(1, 2, 2, 2)));
    assert_eq!((one.part, one.z, one.stretched), (None, -2, false));
    assert_eq!((word(one), one.held.pixels.width), ("20x40".into(), 20));

    // Its upper row left the screen: it is in both, with the same number.
    t.feed(b"\r\n\n\n\n");
    assert_eq!(t.term.abs_line(0), 2);
    assert_eq!(seen(&t)[0].whole, one.whole);
    assert_eq!(placed(&t, 0..2)[0].whole, one.whole);
    assert!(placed(&t, 0..1).is_empty() && placed(&t, 3..7).is_empty());
    assert_eq!(seen(&t)[0].held.known(), Some("20x40"), "it kept its word");

    // And with the last of its lines it goes.
    t.feed(&b"\r\n".repeat(11));
    assert_eq!(placed(&t, 0..u64::MAX).len(), 0);
}

#[test]
fn what_is_cleared_replaced_or_on_the_other_screen_is_not_there() {
    let mut t = T::new(20, 8);
    t.feed(&image("a=T,i=3,p=1"));
    let first = word(&seen(&t)[0]);
    // The same again, somewhere else, and then other pixels under the same id.
    t.feed(b"\x1b[5;1H");
    t.feed(&apc("a=p,i=3,p=1,q=2", &[]));
    let moved = seen(&t);
    assert_eq!(
        (moved.len(), moved[0].whole.line, word(&moved[0])),
        (1, 4, first)
    );
    t.feed(&image("a=T,i=3,p=1"));
    assert!(seen(&t)[0].held.known().is_none(), "another image");

    t.feed(b"\x1b[?1049h");
    assert!(seen(&t).is_empty());
    t.feed(&image("a=T,i=3"));
    assert_eq!((seen(&t).len(), t.images.held(&t.term).len()), (1, 2));
    // The other screen keeps its own until it is entered again.
    t.feed(b"\x1b[?1049l");
    assert_eq!(
        (
            seen(&t).len(),
            seen(&t)[0].held.known(),
            t.images.held(&t.term).len()
        ),
        (1, None, 2)
    );
    // Text takes it away as well, before any other command is read.
    t.term.advance(b"\x1b[2J");
    assert_eq!((seen(&t).len(), t.images.held(&t.term).len()), (0, 1));
}

#[test]
fn an_image_stays_with_its_text_when_the_lines_are_wrapped_anew() {
    let mut t = T::new(20, 8);
    t.feed(&[b'a'; 30]);
    t.feed(b"\r\n");
    t.feed(&image("a=T,i=3"));
    assert_eq!(seen(&t)[0].whole.line, 2);
    t.resize(10, 8);
    let top = t.term.abs_line(0) as i64;
    assert_eq!(seen(&t)[0].whole.line - top, 3);
}

#[test]
fn what_a_region_cut_off_is_not_shown() {
    let mut t = T::new(20, 8);
    t.feed(b"\x1b[2;6r\x1b[2;1H");
    t.feed(&image("a=T,i=3"));
    t.feed(b"\x1b[6;1H\n");
    let one = &seen(&t)[0];
    assert_eq!((one.whole, one.shown), (area(0, 0, 2, 2), area(1, 0, 1, 2)));
}

#[test]
fn a_part_of_an_image_and_one_that_is_stretched_say_so() {
    let mut t = T::new(20, 8);
    t.feed(&image("a=T,i=3,x=5,y=10,w=10,h=20"));
    assert_eq!(
        (seen(&t)[0].part, seen(&t)[0].stretched),
        (Some([5, 10, 10, 20]), false)
    );
    t.feed(b"\x1b[4;1H");
    t.feed(&apc("a=p,i=3,c=8,r=1,q=2", &[]));
    let wide = &seen(&t)[1];
    assert_eq!(
        (wide.whole.cols, wide.whole.rows, wide.part, wide.stretched),
        (8, 1, None, true)
    );
}

#[test]
fn placeholder_cells_make_one_box() {
    let mut t = T::new(20, 6);
    t.feed(&boxed(6, 3));
    assert!(seen(&t).is_empty(), "no cell shows it");
    for row in 0..3 {
        t.feed(format!("| {} |\r\n", cells(row, 0, 6)).as_bytes());
    }
    let all = seen(&t);
    let [one] = &all[..] else { panic!("{all:?}") };
    assert_eq!((one.whole, one.shown), (area(0, 2, 3, 6), area(0, 2, 3, 6)));
    assert_eq!(t.images.held(&t.term).len(), 1);

    // Partly in the history: each has its rows of the same box.
    t.feed(b"\r\n\n\n\n");
    assert_eq!(t.term.abs_line(0), 2);
    assert_eq!(
        (seen(&t)[0].whole, seen(&t)[0].shown),
        (one.whole, area(2, 2, 1, 6))
    );
    assert_eq!(placed(&t, 0..2)[0].shown, area(0, 2, 2, 6));

    // Twice on the screen is two boxes.
    let two = cells(0, 0, 6) + &cells(0, 0, 6);
    t.feed(format!("\x1b[H\x1b[2J{two}").as_bytes());
    assert_eq!(
        seen(&t).iter().map(|p| p.whole.col).collect::<Vec<_>>(),
        [0, 6]
    );
}

#[test]
fn what_is_written_over_placeholder_cells_is_left_out() {
    let mut t = T::new(20, 6);
    t.feed(&boxed(6, 3));
    for row in 0..3 {
        t.feed(format!("{}\r\n", cells(row, 0, 6)).as_bytes());
    }
    t.feed(b"\x1b[2;3Hhi");
    let shown: Vec<_> = seen(&t).iter().map(|p| (p.whole, p.shown)).collect();
    let whole = area(0, 0, 3, 6);
    let pieces = [
        area(0, 0, 1, 6),
        area(1, 0, 1, 2),
        area(1, 4, 1, 2),
        area(2, 0, 1, 6),
    ];
    assert_eq!(shown, pieces.map(|piece| (whole, piece)));
    // An app that scrolls it out at the left and at the top has a box that begins there.
    t.feed(b"\x1b[H\x1b[J");
    t.feed(format!("{}\r\n{}", cells(1, 2, 4), cells(2, 2, 4)).as_bytes());
    assert_eq!(
        (seen(&t)[0].whole, seen(&t)[0].shown),
        (area(-1, -2, 3, 6), area(0, 0, 2, 4))
    );
}

#[test]
fn an_image_of_iterm_is_placed_too_and_sixel_is_not() {
    let mut t = T::new(20, 8);
    t.feed(
        format!(
            "\x1b]1337;File=inline=1;width=4:{}\x07",
            b64(&png(40, 40, false))
        )
        .as_bytes(),
    );
    assert_eq!(seen(&t)[0].whole, area(0, 0, 2, 4));
    t.feed(b"\r\n\x1bPq#0;2;0;0;0#0~~@@vv@@~~$-\x1b\\");
    assert_eq!(seen(&t).len(), 1);
}
