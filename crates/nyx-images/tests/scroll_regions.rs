//! Images in a scrolling region and on the alternate screen: scrolled past
//! the region's edge they lose the rows that went out and keep showing the
//! rest, as in kitty, and go once no row is left.

mod common;

use common::*;

/// A 10x80 pixel image: one column, four rows of 20 pixels.
fn four_rows(id: u32) -> Vec<u8> {
    apc(&format!("a=T,f=24,s=10,v=80,i={id},q=2"), &[5; 10 * 80 * 3])
}

/// (src, dst) of every draw.
fn rects(t: &T) -> Vec<([f32; 4], [f32; 4])> {
    t.draws().iter().map(|d| (d.src, d.dst)).collect()
}

#[test]
fn alternate_screen_scroll_keeps_the_rows_left() {
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[?1049h\x1b[3;1H");
    t.feed(&four_rows(1));
    assert_eq!(rects(&t), [([0.0, 0.0, 10.0, 80.0], [0.0, 2.0, 1.0, 4.0])]);
    // Three scrolls: the top row goes above the screen.
    t.feed(b"\x1b[10;1H\n\n\n");
    assert_eq!(rects(&t), [([0.0, 20.0, 10.0, 60.0], [0.0, 0.0, 1.0, 3.0])]);
    assert_eq!(t.images.placement_count(), 1);
    // Two more leave one row.
    t.feed(b"\n\n");
    assert_eq!(rects(&t), [([0.0, 60.0, 10.0, 20.0], [0.0, 0.0, 1.0, 1.0])]);
    // Gone with the last one, image and all once it has no placement left.
    t.feed(b"\n");
    assert!(t.draws().is_empty());
    assert_eq!(t.images.placement_count(), 0);
    assert!(t.term.placements().is_empty());
}

#[test]
fn main_screen_region_scroll_keeps_the_rows_left() {
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[3;9r\x1b[4;1H");
    t.feed(&four_rows(1));
    assert_eq!(rects(&t), [([0.0, 0.0, 10.0, 80.0], [0.0, 3.0, 1.0, 4.0])]);
    // Two scrolls of lines 2..=8: one row goes above the region's top.
    t.feed(b"\x1b[9;1H\n\n");
    assert_eq!(rects(&t), [([0.0, 20.0, 10.0, 60.0], [0.0, 2.0, 1.0, 3.0])]);
    let p = t.term.placements()[0];
    assert_eq!((p.rows, p.clip_top, p.clip_bottom), (3, 1, 0));
    // Nothing went to the scrollback.
    assert_eq!(t.term.history_len(), 0);
}

#[test]
fn image_taller_than_the_alternate_screen_keeps_its_bottom_rows() {
    // 20 rows on a 10-line screen: placing it scrolls the screen up to the
    // image's last row, which holds the cursor.
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[?1049h\x1b[3;1H");
    t.feed(&apc("a=T,f=24,s=10,v=400,i=1,q=2", &[5; 10 * 400 * 3]));
    assert_eq!(t.cursor(), (9, 1));
    assert_eq!(
        rects(&t),
        [([0.0, 200.0, 10.0, 200.0], [0.0, 0.0, 1.0, 10.0])]
    );
    assert_eq!(t.images.placement_count(), 1);
}

#[test]
fn image_taller_than_the_screen_scrolls_into_view() {
    // Placed without moving the cursor, the rows below the screen come
    // into view as the screen scrolls.
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[?1049h\x1b[8;1H");
    t.feed(&apc("a=T,f=24,s=10,v=160,i=1,q=2,C=1", &[5; 10 * 160 * 3]));
    assert_eq!(rects(&t), [([0.0, 0.0, 10.0, 160.0], [0.0, 7.0, 1.0, 8.0])]);
    t.feed(b"\x1b[10;1H\n\n\n\n");
    assert_eq!(rects(&t), [([0.0, 0.0, 10.0, 160.0], [0.0, 3.0, 1.0, 8.0])]);
}

#[test]
fn image_straddling_the_region_does_not_move() {
    // Rows outside the region do not move, so neither does an image that
    // covers some (as in kitty): one starting above the region, one running
    // past its bottom.
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[2;1H");
    t.feed(&four_rows(1));
    t.feed(b"\x1b[7;1H");
    t.feed(&four_rows(2));
    let before = rects(&t);
    assert_eq!(before.len(), 2);
    t.feed(b"\x1b[3;8r\x1b[8;1H\n\n\x1b[3;1H\x1bM");
    assert_eq!(rects(&t), before);

    // Taller than the region it is placed in: it stays where it was put.
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[3;6r\x1b[3;1H");
    t.feed(&apc("a=T,f=24,s=10,v=160,i=1,q=2", &[5; 10 * 160 * 3]));
    assert_eq!(t.cursor(), (5, 1));
    assert_eq!(rects(&t), [([0.0, 0.0, 10.0, 160.0], [0.0, 2.0, 1.0, 8.0])]);
}

#[test]
fn scrolling_down_cuts_the_rows_pushed_past_the_bottom() {
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[3;9r\x1b[6;1H");
    t.feed(&four_rows(1));
    // SD 1: the last row goes below line 8, the region's bottom.
    t.feed(b"\x1b[T");
    assert_eq!(rects(&t), [([0.0, 0.0, 10.0, 60.0], [0.0, 6.0, 1.0, 3.0])]);
    let p = t.term.placements()[0];
    assert_eq!((p.rows, p.clip_top, p.clip_bottom), (3, 0, 1));
    // Reverse index at the top margin, twice.
    t.feed(b"\x1b[3;1H\x1bM\x1bM");
    assert_eq!(rects(&t), [([0.0, 0.0, 10.0, 20.0], [0.0, 8.0, 1.0, 1.0])]);
    t.feed(b"\x1bM");
    assert!(t.draws().is_empty());
    assert_eq!(t.images.placement_count(), 0);

    // On the alternate screen the screen's bottom cuts it the same way.
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[?1049h\x1b[7;1H");
    t.feed(&four_rows(1));
    t.feed(b"\x1b[H\x1bM\x1bM");
    assert_eq!(rects(&t), [([0.0, 0.0, 10.0, 40.0], [0.0, 8.0, 1.0, 2.0])]);
}

#[test]
fn rows_cut_off_do_not_come_back() {
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[?1049h\x1b[2;1H");
    t.feed(&four_rows(1));
    t.feed(b"\x1b[10;1H\n\n");
    assert_eq!(rects(&t), [([0.0, 20.0, 10.0, 60.0], [0.0, 0.0, 1.0, 3.0])]);
    // Scrolled back down, the image keeps its three rows; the top one
    // stays cut.
    t.feed(b"\x1b[H\x1bM\x1bM");
    assert_eq!(rects(&t), [([0.0, 20.0, 10.0, 60.0], [0.0, 2.0, 1.0, 3.0])]);
    // And up again past the top: cut further.
    t.feed(b"\x1b[10;1H\n\n\n");
    assert_eq!(rects(&t), [([0.0, 40.0, 10.0, 40.0], [0.0, 0.0, 1.0, 2.0])]);
}

#[test]
fn offsets_and_sizes_follow_the_cut() {
    // 10x30 pixels with a 5 pixel offset into the first cell: 35 pixels
    // over two rows. Cutting the first row leaves the image's last 15
    // pixels, at the top of the row left.
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[?1049h\x1b[5;1H");
    t.feed(&apc("a=T,f=24,s=10,v=30,i=1,Y=5,q=2", &[5; 10 * 30 * 3]));
    assert_eq!(rects(&t), [([0.0, 0.0, 10.0, 30.0], [0.0, 4.25, 1.0, 1.5])]);
    t.feed(b"\x1b[10;1H\n\n\n\n\n");
    assert_eq!(
        rects(&t),
        [([0.0, 15.0, 10.0, 15.0], [0.0, 0.0, 1.0, 0.75])]
    );
}

#[test]
fn deleting_clipped_placements() {
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[?1049h\x1b[2;1H");
    t.feed(&four_rows(1));
    t.feed(b"\x1b[2;3H");
    t.feed(&four_rows(2));
    t.feed(b"\x1b[2;5H");
    t.feed(&four_rows(3));
    t.feed(b"\x1b[10;1H\n\n");
    // Each shows lines 0..=2 now.
    assert_eq!(t.draws().len(), 3);
    // By position: only rows still shown count.
    t.feed(b"\x1b_Ga=d,d=p,x=3,y=4\x1b\\");
    assert_eq!(t.draws().len(), 3, "line 3 is below what is left");
    t.feed(b"\x1b_Ga=d,d=p,x=3,y=3\x1b\\");
    assert_eq!(t.draws().len(), 2);
    t.feed(b"\x1b_Ga=d,d=Y,y=4\x1b\\");
    assert_eq!(t.draws().len(), 2, "line 3 is below what is left");
    t.feed(b"\x1b_Ga=d,d=y,y=1\x1b\\");
    assert_eq!(t.draws().len(), 0);
    assert_eq!(t.images.placement_count(), 0);
    // Deleted with a lowercase letter: the image data stays.
    t.feed(b"\x1b_Ga=p,i=1,C=1\x1b\\");
    assert_eq!(t.replies(), ok(1));
    t.feed(b"\x1b_Ga=d,d=i,i=1\x1b\\");

    // By id.
    t.feed(b"\x1b[3;1H");
    t.feed(&four_rows(4));
    t.feed(b"\x1b[10;1H\n\n\n");
    assert_eq!(rects(&t), [([0.0, 20.0, 10.0, 60.0], [0.0, 0.0, 1.0, 3.0])]);
    t.feed(b"\x1b_Ga=d,d=I,i=4\x1b\\");
    assert!(t.draws().is_empty());
    t.feed(b"\x1b_Ga=p,i=4\x1b\\");
    assert!(t.replies().contains("ENOENT"));
}

#[test]
fn placeholder_cells_scroll_with_their_text() {
    // A virtual placement has no position; its placeholder cells are text
    // and scroll like it, next to a clipped ordinary placement of the same
    // image.
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[?1049h");
    t.feed(&apc(
        "a=T,f=24,s=10,v=80,i=6,U=1,c=1,r=4,q=2",
        &[5; 10 * 80 * 3],
    ));
    t.feed(b"\x1b[3;1H\x1b[38;5;6m");
    for row in ["\u{0305}", "\u{030D}", "\u{030E}", "\u{0310}"] {
        t.feed(format!("\u{10EEEE}{row}\r\n").as_bytes());
    }
    t.feed(b"\x1b[39m\x1b[3;5H\x1b_Ga=p,i=6,C=1,q=2\x1b\\");
    assert_eq!(t.draws().len(), 5);
    t.feed(b"\x1b[10;1H\n\n\n");
    // Placeholder rows 1..=3 and the clipped placement are left.
    let d = rects(&t);
    assert_eq!(d.len(), 4, "{d:?}");
    assert!(
        d.contains(&([0.0, 20.0, 10.0, 60.0], [4.0, 0.0, 1.0, 3.0])),
        "{d:?}"
    );
    assert_eq!(t.frame().placeholders, [(0, 0), (1, 0), (2, 0)]);
    // Deleting the image's placements by id takes both kinds.
    t.feed(b"\x1b_Ga=d,d=i,i=6\x1b\\");
    assert!(t.draws().is_empty());
    assert_eq!(t.images.virtual_count(), 0);
}

#[test]
fn clipped_placement_survives_a_reflow() {
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[3;9r\x1b[4;1H");
    t.feed(&four_rows(1));
    t.feed(b"\x1b[9;1H\n\n");
    assert_eq!(rects(&t), [([0.0, 20.0, 10.0, 60.0], [0.0, 2.0, 1.0, 3.0])]);
    t.resize(30, 10);
    let d = rects(&t);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].0, [0.0, 20.0, 10.0, 60.0]);
    assert_eq!(d[0].1[3], 3.0);
    t.resize(12, 6);
    let d = rects(&t);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].0, [0.0, 20.0, 10.0, 60.0]);
}

#[test]
fn main_screen_scrolls_whole_images_into_the_scrollback() {
    // Without a region the main screen's rows go to the scrollback and the
    // image goes with them, uncut.
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[7;1H");
    t.feed(&four_rows(1));
    t.feed(b"\x1b[10;1H\n\n\n\n\n\n\n\n");
    assert_eq!(rects(&t), [([0.0, 0.0, 10.0, 80.0], [0.0, -2.0, 1.0, 4.0])]);
    let p = t.term.placements()[0];
    assert_eq!((p.rows, p.clip_top, p.clip_bottom), (4, 0, 0));
    t.term.scroll_display(nyx_vt::Scroll::Delta(3));
    assert_eq!(rects(&t), [([0.0, 0.0, 10.0, 80.0], [0.0, 1.0, 1.0, 4.0])]);
}
