//! Protocol details beyond the scenarios of `images.rs`.

mod common;

use common::*;
use nyx_images::Layer;
use nyx_vt::Config;

#[test]
fn unsupported_actions_and_relative_placements_are_refused() {
    let mut t = T::new(20, 5);
    t.feed(&apc("a=t,f=24,s=1,v=1,i=1", &[0; 3]));
    assert_eq!(t.replies(), ok(1));
    for action in ["f", "a", "c"] {
        t.feed(format!("\x1b_Ga={action},i=1\x1b\\").as_bytes());
        assert_eq!(t.replies(), "\x1b_Gi=1;EINVAL:unsupported action\x1b\\");
    }
    t.feed(b"\x1b_Ga=p,i=1,P=1,Q=2\x1b\\");
    let r = t.replies();
    assert!(r.starts_with("\x1b_Gi=1;EINVAL"), "{r:?}");
    assert!(t.draws().is_empty());
    assert_eq!(t.cursor(), (0, 0));
}

#[test]
fn retransmission_replaces_the_image_and_its_placements() {
    let mut t = T::new(20, 5);
    t.feed(&apc("a=T,f=24,s=1,v=1,i=3,q=2,C=1", &[0; 3]));
    let first = t.draws()[0].uid;
    let generation = t.images.removed_generation();
    t.feed(&apc("a=t,f=24,s=2,v=1,i=3,q=2", &[0; 6]));
    assert!(
        t.draws().is_empty(),
        "placements of the old image went with it"
    );
    assert!(!t.images.has_uid(first));
    assert_ne!(t.images.removed_generation(), generation);
    t.feed(b"\x1b_Ga=p,i=3,q=2,C=1\x1b\\");
    let d = t.draws();
    assert_eq!(d[0].pixels.width, 2);
    assert_ne!(d[0].uid, first);
    assert_eq!(t.images.pixels(d[0].uid).unwrap().width, 2);
}

#[test]
fn layers_follow_the_z_index() {
    let mut t = T::new(20, 5);
    t.feed(&apc("a=t,f=24,s=1,v=1,i=1,q=2", &[0; 3]));
    for z in [-1_073_741_825, -1_073_741_824, -1, 0, 5] {
        t.feed(format!("\x1b_Ga=p,i=1,z={z},C=1,q=2\x1b\\").as_bytes());
    }
    let layers: Vec<(i32, Layer)> = t.draws().iter().map(|d| (d.z, d.layer)).collect();
    assert_eq!(
        layers,
        [
            (-1_073_741_825, Layer::BelowBackground),
            (-1_073_741_824, Layer::BelowText),
            (-1, Layer::BelowText),
            (0, Layer::AboveText),
            (5, Layer::AboveText),
        ]
    );
}

#[test]
fn display_offset_moves_draws() {
    let mut t = T::new(20, 4);
    t.feed(&apc("a=T,f=24,s=1,v=1,i=1,q=2,C=1", &[0; 3]));
    t.feed(&b"\r\n".repeat(6));
    assert!(t.draws().is_empty());
    t.term.scroll_display(nyx_vt::Scroll::Top);
    assert_eq!(t.draws()[0].dst[1], 0.0);
}

#[test]
fn aborted_and_interleaved_transmissions() {
    let mut t = T::new(20, 5);
    let image = png(5, 5, false);
    let seq = chunked("a=T,f=100,i=4,C=1", &image, 40);
    // Cancelled by CAN halfway: nothing stored, nothing replied.
    let half = seq.len() / 2;
    t.feed(&seq[..half]);
    t.feed(b"\x18");
    t.feed(b"\x1b_Gm=0;AAAA\x1b\\");
    assert!(t.draws().is_empty());
    // Other sequences between the chunks of a transmission do not end it.
    let mut parts = seq
        .split(|&b| b == 0x1b)
        .filter(|p| !p.is_empty() && *p != b"\\");
    let first = parts.next().unwrap();
    t.feed(&[b"\x1b", first, b"\x1b\\"].concat());
    t.feed(b"\x1b[6n");
    for p in parts {
        t.feed(&[b"\x1b", p, b"\x1b\\"].concat());
    }
    assert_eq!(t.replies(), format!("\x1b[1;1R{}", ok(4)));
    assert_eq!(t.draws().len(), 1);
}

/// The base64 of `payload` cut into `n` pieces.
fn pieces(payload: &[u8], n: usize) -> Vec<String> {
    let encoded = b64(payload);
    let size = encoded.len().div_ceil(n).next_multiple_of(4);
    encoded
        .as_bytes()
        .chunks(size)
        .map(|c| String::from_utf8(c.to_vec()).unwrap())
        .collect()
}

#[test]
fn later_chunks_ignore_keys_other_than_m_and_q() {
    let mut t = T::new(20, 5);
    let p = pieces(&png(5, 5, false), 3);
    assert_eq!(p.len(), 3);
    t.feed(format!("\x1b_Ga=T,f=100,i=4,C=1,m=1;{}\x1b\\", p[0]).as_bytes());
    // Repeating the first chunk's keys, or giving another id, does not
    // start a new transmission.
    t.feed(format!("\x1b_Ga=T,f=100,t=d,i=4,m=1;{}\x1b\\", p[1]).as_bytes());
    t.feed(format!("\x1b_Gi=9,f=24,m=0;{}\x1b\\", p[2]).as_bytes());
    assert_eq!(t.replies(), ok(4));
    assert_eq!(t.draws().len(), 1);
    assert_eq!(t.draws()[0].pixels.width, 5);
}

#[test]
fn a_query_between_chunks_keeps_the_transmission() {
    let mut t = T::new(20, 5);
    let p = pieces(&png(5, 5, false), 2);
    t.feed(format!("\x1b_Ga=T,f=100,i=4,C=1,m=1;{}\x1b\\", p[0]).as_bytes());
    t.feed(&apc("a=q,i=31,s=1,v=1,f=24", &[0; 3]));
    assert_eq!(t.replies(), ok(31));
    t.feed(format!("\x1b_Gm=0;{}\x1b\\", p[1]).as_bytes());
    assert_eq!(t.replies(), ok(4));
    assert_eq!(t.draws().len(), 1);
    // A chunked query works the same way, and a cancelled one too.
    t.feed(b"\x1b_Ga=d,d=A\x1b\\");
    t.feed(format!("\x1b_Ga=T,f=100,i=5,C=1,m=1;{}\x1b\\", p[0]).as_bytes());
    t.feed(b"\x1b_Ga=q,i=32,s=1,v=1,f=24,m=1;AA\x1b\\\x1b_Gm=0;AA\x1b\\");
    t.feed(b"\x1b_Ga=q,i=33,m=1;AA\x18");
    assert_eq!(t.replies(), ok(32));
    t.feed(format!("\x1b_Gm=0;{}\x1b\\", p[1]).as_bytes());
    assert_eq!(t.replies(), ok(5));
    assert_eq!(t.draws().len(), 1);
}

#[test]
fn iterm_auto_height_is_capped() {
    let mut t = T::new(40, 5);
    // 2 cells wide makes 400 rows; iTerm2 stops at 255 and narrows the image.
    t.feed(&osc("inline=1;width=2", &png(10, 4000, false)));
    t.term.scroll_display(nyx_vt::Scroll::Top);
    let d = t.draws();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].dst[3], 255.0);
    assert!((d[0].dst[2] - 2.0 * 255.0 / 400.0).abs() < 1e-3, "{:?}", d[0].dst);
    // An explicit height is kept.
    let mut t = T::new(40, 5);
    t.feed(&osc("inline=1;width=2;height=300", &png(10, 4000, false)));
    t.term.scroll_display(nyx_vt::Scroll::Top);
    assert_eq!(t.draws()[0].dst[3], 300.0);
}

#[test]
fn sixel_is_ignored() {
    let mut t = T::new(20, 5);
    t.feed(b"\x1bPq#0;2;0;0;0#1;2;100;100;0#1~~@@vv@@~~@@~~$\x1b\\ok");
    assert!(t.draws().is_empty());
    assert_eq!(t.text(0), "ok");
}

#[test]
fn iterm_downloads_and_oversized_files_are_dropped() {
    let mut t = T::with(20, 5, Config::default(), 1 << 16);
    // inline=0 is never decoded or stored, however large.
    let big = vec![0x55u8; 200_000];
    t.feed(&osc("name=eA==;inline=0", &big));
    // A file over the limit is dropped while it streams.
    t.feed(&osc("inline=1", &big));
    assert_eq!(t.images.used(), 0);
    assert_eq!(t.images.image_count(), 0);
    // Arguments that never end are bounded too.
    let mut endless = b"\x1b]1337;File=".to_vec();
    endless.extend(std::iter::repeat_n(b'a', 100_000));
    endless.push(0x07);
    t.feed(&endless);
    assert_eq!(t.images.image_count(), 0);
    // Multipart transfers are not supported, and do no harm.
    t.feed(b"\x1b]1337;MultipartFile=inline=1\x07\x1b]1337;FilePart=AAAA\x07\x1b]1337;FileEnd\x07");
    assert_eq!(t.images.image_count(), 0);
    // A normal image still works afterwards.
    t.feed(&osc("inline=1", &png(4, 4, false)));
    assert_eq!(t.draws().len(), 1);
}

#[test]
fn placement_and_image_limits() {
    let mut t = T::new(40, 10);
    t.feed(&apc("a=t,f=24,s=1,v=1,i=1,q=2", &[0; 3]));
    for _ in 0..5000 {
        t.feed(b"\x1b_Ga=p,i=1,C=1,q=2\x1b\\");
    }
    assert_eq!(t.images.placement_count(), 4096);
    assert_eq!(t.term.placements().len(), 4096);
    for i in 0..5000 {
        t.feed(&apc(&format!("a=t,f=24,s=1,v=1,i={},q=2", i + 2), &[0; 3]));
    }
    assert!(t.images.image_count() <= 4096);
    assert_eq!(t.images.used(), t.images.image_count() * 4);
}

#[test]
fn replies_pass_straight_through_without_decodes() {
    // With nothing waiting, the terminal's replies are untouched.
    let mut t = T::new(20, 5);
    t.feed(b"\x1b[6n");
    assert!(t.images.has_replies(&t.term));
    assert_eq!(t.replies(), "\x1b[1;1R");
    assert!(!t.images.has_replies(&t.term));
}

#[test]
fn feeding_the_terminal_directly_and_syncing_later() {
    // A host that calls `Terminal::advance` itself still gets correct state
    // after `sync`.
    let mut t = T::new(20, 5);
    t.term.advance(&apc("a=T,f=24,s=1,v=1,q=2,C=1", &[0; 3]));
    t.term.advance(b"\x1b_Ga=d,d=A\x1b\\");
    t.images.sync(&mut t.term);
    assert_eq!(t.images.image_count(), 0);
    t.term.advance(&apc("a=T,f=24,s=1,v=1,i=1", &[0; 3]));
    assert_eq!(t.replies(), ok(1));
}

#[test]
fn pixel_offsets_stay_inside_the_cells_given() {
    // As in kitty: with `c` or `r` the image ends at the edge of the cells
    // given, and the offset into the first cell comes out of its size.
    let mut t = T::new(20, 5);
    t.feed(&apc("a=t,f=24,s=2,v=1,i=1,q=2", &[0; 6]));
    t.feed(b"\x1b_Ga=p,i=1,c=2,r=1,X=5,C=1,q=2\x1b\\");
    assert_eq!(t.draws()[0].dst, [0.5, 0.0, 1.5, 1.0]);
    t.feed(b"\x1b_Ga=d,d=a,q=2\x1b\\");
    t.feed(b"\x1b_Ga=p,i=1,c=2,r=2,X=5,Y=10,C=1,q=2\x1b\\");
    assert_eq!(t.draws()[0].dst, [0.5, 0.5, 1.5, 1.5]);
    t.feed(b"\x1b_Ga=d,d=a,q=2\x1b\\");
    // One of them given: the other follows the aspect ratio of what is left.
    t.feed(b"\x1b_Ga=p,i=1,c=3,X=6,C=1,q=2\x1b\\");
    // 30 - 6 = 24 pixels wide, so 12 high.
    assert_eq!(t.draws()[0].dst, [0.6, 0.0, 2.4, 0.6]);
    t.feed(b"\x1b_Ga=d,d=a,q=2\x1b\\");
    t.feed(b"\x1b_Ga=p,i=1,r=1,Y=4,C=1,q=2\x1b\\");
    // 20 - 4 = 16 pixels high, so 32 wide.
    assert_eq!(t.draws()[0].dst, [0.0, 0.2, 3.2, 0.8]);
    t.feed(b"\x1b_Ga=d,d=a,q=2\x1b\\");
    // Neither: the image keeps its size and the offset adds to it.
    t.feed(b"\x1b_Ga=p,i=1,X=5,C=1,q=2\x1b\\");
    assert_eq!(t.draws()[0].dst, [0.5, 0.0, 0.2, 0.05]);
}
