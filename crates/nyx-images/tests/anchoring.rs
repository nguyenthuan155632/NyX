//! Placements are anchored to nyx-vt's rows: they stay with their text when
//! lines are rewrapped on resize, when the screen switches, and when the
//! host clears the scrollback.

mod common;

use common::*;
use nyx_vt::{Config, Scroll};

/// Viewport row whose text starts with `prefix`.
fn line_of(t: &T, prefix: &str) -> i64 {
    (0..t.term.lines())
        .find(|&y| t.view_text(y).starts_with(prefix))
        .unwrap_or_else(|| panic!("no line starting with {prefix:?}")) as i64
}

/// A long line that wraps, a marker line, an image on the line after the
/// marker, and text below it.
fn setup(cols: usize) -> T {
    let mut t = T::new(cols, 12);
    t.feed(b"first line\r\n");
    t.feed(&[b'a'; 45]);
    t.feed(b"\r\nmarker\r\n");
    t.feed(&apc("a=T,f=24,s=20,v=40,i=1,q=2", &[5; 20 * 40 * 3]));
    t.feed(b"\r\nbelow the image\r\n");
    t
}

#[test]
fn reflow_keeps_images_below_their_text() {
    let mut t = setup(20);
    // 45 characters at 20 columns: three rows.
    assert_eq!(line_of(&t, "marker"), 4);
    let image_row = |t: &T| t.draws()[0].dst[1] as i64;
    assert_eq!(image_row(&t), 5);
    assert_eq!(line_of(&t, "below"), 7);

    for cols in [10, 15, 7, 30, 50, 80, 20, 13] {
        t.resize(cols, 12);
        let marker = line_of(&t, "marker");
        assert_eq!(image_row(&t), marker + 1, "at {cols} columns");
        assert_eq!(line_of(&t, "below"), marker + 3, "at {cols} columns");
        assert_eq!(t.draws()[0].dst[0], 0.0);
        assert_eq!(t.images.placement_count(), 1);
    }
}

#[test]
fn reflow_moves_an_image_inside_a_wrapped_line_with_its_row() {
    let mut t = T::new(20, 10);
    t.feed(b"top\r\n");
    // The image sits on the second row of a wrapped line, after 25
    // characters, then the line goes on.
    t.feed(&[b'x'; 25]);
    t.feed(&apc("a=T,f=24,s=10,v=20,i=1,q=2,C=1", &[1; 600]));
    t.feed(&[b'y'; 10]);
    t.feed(b"\r\nend\r\n");
    let d = t.draws();
    assert_eq!((d[0].dst[0], d[0].dst[1]), (5.0, 2.0));
    // Narrower: the second row of the old line now starts on the third row
    // of the new line (characters 20.. land at row 2 of 3 at 10 columns,
    // that is screen line 3).
    t.resize(10, 10);
    let d = t.draws();
    assert_eq!(d[0].dst[1], 3.0);
    assert_eq!(line_of(&t, "end"), 5);
    // Wider: the whole line fits on one row, the image follows it.
    t.resize(40, 10);
    let d = t.draws();
    assert_eq!(d[0].dst[1], 1.0);
    assert_eq!(line_of(&t, "end"), 2);
}

#[test]
fn shrinking_into_the_scrollback_and_back() {
    let config = Config {
        scrollback: 100,
        ..Default::default()
    };
    let mut t = T::with(20, 10, config, nyx_images::DEFAULT_BUDGET);
    t.feed(b"one\r\ntwo\r\n");
    t.feed(&apc("a=T,f=24,s=10,v=20,i=1,q=2", &[1; 600]));
    t.feed(b"\r\nthree\r\nfour\r\nfive\r\nsix\r\nseven");
    assert_eq!(t.draws()[0].dst[1], 2.0);
    // Narrower and shorter: "one" and "two" go into the scrollback.
    t.resize(5, 6);
    let row = t.draws()[0].dst[1];
    assert!(row < 2.0, "{row}");
    t.term.scroll_display(Scroll::Top);
    let d = t.draws();
    let two = line_of(&t, "two") as f32;
    assert_eq!(d[0].dst[1], two + 1.0);
    t.term.scroll_display(Scroll::Bottom);
    t.resize(20, 10);
    assert_eq!(t.draws()[0].dst[1], 2.0);
}

#[test]
fn alternate_screen_keeps_its_own_ids_and_main_placements_survive() {
    let mut t = T::new(20, 6);
    t.feed(&apc("a=T,f=24,s=1,v=1,i=1,q=2,C=1", &[0; 3]));
    t.feed(b"\x1b[?1049h");
    // Id 1 does not exist on the alternate screen.
    t.feed(b"\x1b_Ga=p,i=1\x1b\\");
    assert!(t.replies().contains("ENOENT"));
    t.feed(&apc("a=T,f=24,s=2,v=2,i=1,q=2,C=1", &[0; 12]));
    assert_eq!(t.draws()[0].pixels.width, 2);
    // Main screen image unchanged by the alternate one under the same id.
    t.feed(b"\x1b[?1049l");
    let d = t.draws();
    assert_eq!((d.len(), d[0].pixels.width), (1, 1));
    assert_eq!(t.images.image_count(), 2);
}

#[test]
fn clearing_the_scrollback_drops_placements_there() {
    let mut t = T::new(20, 4);
    t.feed(&apc("a=T,f=24,s=1,v=1,q=2,C=1", &[0; 3]));
    t.feed(&b"\r\n".repeat(10));
    assert_eq!(t.images.image_count(), 1);
    t.term.clear_history();
    t.images.sync(&mut t.term);
    assert_eq!(t.images.placement_count(), 0);
    // Anonymous images go with their last placement.
    assert_eq!(t.images.image_count(), 0);
}

#[test]
fn full_width_image_moves_the_cursor_to_the_next_line() {
    let mut t = T::new(10, 5);
    t.feed(b"\x1b[3G");
    // 8 columns from column 2 reach the right edge.
    t.feed(&apc("a=T,f=24,s=80,v=20,i=1,q=2", &[0; 80 * 20 * 3]));
    assert_eq!(t.cursor(), (1, 0));
    assert!(!t.term.cursor().pending_wrap);
    // At the bottom the screen scrolls.
    t.feed(b"\x1b[5;1H");
    t.feed(&apc("a=T,f=24,s=100,v=40,i=2,q=2", &[0; 100 * 40 * 3]));
    assert_eq!(t.cursor(), (4, 0));
    // One row for the image's own height, one for the wrap: the first
    // image (one row tall) is now out of view.
    let d = t.draws();
    let rows: Vec<f32> = d.iter().map(|d| d.dst[1]).collect();
    assert_eq!(rows, [2.0]);
    // Narrower than the edge: right after the image.
    t.feed(&apc("a=T,f=24,s=10,v=20,i=3,q=2", &[0; 600]));
    assert_eq!(t.cursor(), (4, 1));
}

#[test]
fn deferred_work_is_done_before_the_next_command() {
    // The cursor fix-up and the delete by cell and z-index both need the
    // terminal; text right after them must see the result.
    let mut t = T::new(10, 5);
    let mut seq = apc("a=T,f=24,s=100,v=20,i=1,q=2", &[0; 100 * 20 * 3]);
    seq.extend_from_slice(b"X");
    seq.extend_from_slice(&apc("a=p,i=1,z=3,C=1,q=2", &[]));
    seq.extend_from_slice(b"\x1b_Ga=d,d=q,x=2,y=2,z=3\x1b\\");
    seq.extend_from_slice(&apc("a=p,i=1,z=3,C=1,c=1,r=1,q=2", &[]));
    t.feed(&seq);
    assert_eq!(t.text(1), "X");
    let d = t.draws();
    assert_eq!(d.len(), 2, "{d:?}");
    assert_eq!(d[1].dst, [1.0, 1.0, 1.0, 1.0]);
}

/// ED 0 and ED 1 erase text, not images: as in kitty, images are removed
/// only by ED 2 and ED 3, so an image whose last row holds the cursor (where
/// `C=0` leaves it) survives `CSI J`.
#[test]
fn erasing_below_the_cursor_keeps_images() {
    let mut t = T::new(20, 6);
    t.feed(&apc("a=T,f=24,s=20,v=40,i=1,q=2", &[0; 20 * 40 * 3]));
    assert_eq!(t.cursor(), (1, 2));
    t.feed(b"\x1b[J");
    assert_eq!(t.draws().len(), 1);
    t.feed(b"\x1b[1J");
    assert_eq!(t.draws().len(), 1);
}

#[test]
fn iterm_image_ended_by_bel_wraps_the_cursor_within_the_same_read() {
    // 400x40 pixels shrink to the 20 columns of the screen: the image
    // reaches the right edge and the cursor goes to the next line, then the
    // CR LF after it moves one line further, however the input is split.
    let mut seq = osc("inline=1", &png(400, 40, false));
    let bel = seq.len();
    seq.extend_from_slice(b"\r\n");
    let mut whole = T::new(20, 5);
    whole.feed(&seq);
    assert_eq!(whole.cursor(), (2, 0));
    let mut split = T::new(20, 5);
    split.feed(&seq[..bel]);
    split.feed(&seq[bel..]);
    assert_eq!(split.cursor(), (2, 0));
}

#[test]
fn full_width_image_with_the_input_split_inside_its_st() {
    // The read stops right after the ESC of the ST closing the command; the
    // `\` comes with the next read. The cursor still wraps once, and the
    // `\` is not printed.
    let mut seq = b"\x1b[2;1H".to_vec();
    seq.extend(apc("a=T,f=24,s=200,v=20,i=1,q=2", &[1; 200 * 20 * 3]));
    seq.extend(b"next");
    let k = seq.len() - 5;
    assert_eq!(&seq[k - 1..=k], b"\x1b\\");
    let mut whole = T::new(20, 10);
    whole.feed(&seq);
    let mut split = T::new(20, 10);
    split.feed(&seq[..k]);
    split.feed(&seq[k..]);
    for t in [&whole, &split] {
        assert_eq!(t.text(1), "");
        assert_eq!(t.text(2), "next");
        assert_eq!(t.cursor(), (2, 4));
    }
    // Also when the read after the ESC is a single byte.
    let mut t = T::new(20, 10);
    t.feed(&seq[..k]);
    t.feed(&seq[k..=k]);
    t.feed(&seq[k + 1..]);
    assert_eq!(t.text(2), "next");
    assert_eq!(t.cursor(), (2, 4));
}

#[test]
fn full_width_image_wraps_the_cursor_at_the_scroll_region_bottom() {
    let mut t = T::new(80, 24);
    // Region on lines 0..=9, cursor on line 8: the five rows of the image
    // stop at the region's bottom, line 9.
    t.feed(b"\x1b[1;10r\x1b[9;1H");
    t.feed(&apc("a=T,f=24,s=1,v=1,c=80,r=5,q=2", &[0; 3]));
    assert_eq!(t.cursor(), (9, 0));
    assert!(!t.term.cursor().pending_wrap);
    // Below the region the screen's bottom limits it.
    t.feed(b"\x1b[22;1H");
    t.feed(&apc("a=T,f=24,s=1,v=1,c=80,r=5,q=2", &[0; 3]));
    assert_eq!(t.cursor(), (23, 0));
    assert!(!t.term.cursor().pending_wrap);
}

#[test]
fn alternate_screen_images_go_only_when_the_screen_is_cleared() {
    let mut t = T::new(20, 6);
    // Mode 47 keeps the alternate screen's contents, images included.
    t.feed(b"\x1b[?47htext");
    t.feed(&apc("a=T,f=24,s=1,v=1,i=1,q=2,C=1", &[0; 3]));
    t.feed(b"\x1b[?47l");
    t.feed(b"\x1b[?47h");
    assert_eq!(t.text(0), "text");
    assert_eq!(t.draws().len(), 1);
    t.feed(b"\x1b_Ga=p,i=1,C=1\x1b\\");
    assert_eq!(t.replies(), ok(1));
    t.feed(b"\x1b[?47l");
    // Mode 1049 clears it on entry, also when leaving and entering again
    // in one read.
    t.feed(b"\x1b[?1049h");
    assert!(t.draws().is_empty());
    assert_eq!(t.images.image_count(), 0);
    t.feed(&apc("a=T,f=24,s=1,v=1,i=2,q=2,C=1", &[0; 3]));
    assert_eq!(t.draws().len(), 1);
    t.feed(b"\x1b[?1049l\x1b[?1049h");
    assert!(t.draws().is_empty());
    assert_eq!(t.images.image_count(), 0);
    t.feed(b"\x1b_Ga=p,i=2\x1b\\");
    assert!(t.replies().contains("ENOENT"));
    // Mode 1047 clears it on leaving.
    t.feed(b"\x1b[?1049l\x1b[?1047h");
    t.feed(&apc("a=T,f=24,s=1,v=1,i=3,q=2,C=1", &[0; 3]));
    t.feed(b"\x1b[?1047l");
    assert_eq!(t.images.image_count(), 0);
}
