//! Hostile and random input: nothing panics, hangs or grows without bound,
//! the store and the terminal agree on the placements, and the result does
//! not depend on how the input is split.

mod common;

use common::*;
use nyx_images::{Images, decode};
use nyx_vt::{Config, Terminal};

/// Checks what must hold after any input.
fn check(t: &T, budget: usize) {
    assert!(t.images.used() <= budget, "{} > {budget}", t.images.used());
    assert!(t.images.image_count() <= 2 * 4096);
    assert!(t.images.placement_count() <= 4096);
    assert!(t.images.virtual_count() <= 4096);
    assert_eq!(
        t.images.placement_count(),
        t.term.placements().len(),
        "store and terminal disagree"
    );
    let c = t.term.cursor();
    assert!(c.line < t.term.lines() && c.col < t.term.cols());
    let frame = t.frame();
    for d in &frame.draws {
        assert!(d.src.iter().chain(&d.dst).all(|v| v.is_finite()), "{d:?}");
        assert!(d.dst[2] >= 0.0 && d.dst[3] >= 0.0, "{d:?}");
        assert_eq!(
            d.pixels.rgba.len(),
            d.pixels.width as usize * d.pixels.height as usize * 4
        );
    }
    assert!(frame.placeholders.windows(2).all(|w| w[0] < w[1]));
}

/// Payloads good, damaged and absurd.
fn payloads(rng: &mut Rng) -> Vec<Vec<u8>> {
    let good_png = png(6, 4, true);
    let mut corrupt_png = good_png.clone();
    for _ in 0..4 {
        let at = rng.next() as usize % corrupt_png.len();
        corrupt_png[at] ^= rng.next() as u8 | 1;
    }
    let raw: Vec<u8> = (0..6 * 4 * 4).map(|i| i as u8).collect();
    let mut corrupt_zlib = zlib(&raw);
    let n = corrupt_zlib.len();
    corrupt_zlib[n / 2] ^= 0x5A;
    vec![
        good_png.clone(),
        good_png[..good_png.len() / 2].to_vec(),
        corrupt_png,
        TINY_JPG.to_vec(),
        TINY_GIF.to_vec(),
        TINY_JPG[..TINY_JPG.len() / 3].to_vec(),
        raw.clone(),
        raw[..10].to_vec(),
        zlib(&raw),
        corrupt_zlib,
        // Inflates to far more than any raw image declares.
        zlib(&vec![0; 1 << 20]),
        huge_png_header(),
        Vec::new(),
        (0..rng.next() % 300).map(|_| rng.next() as u8).collect(),
    ]
}

/// A PNG that declares 10000x10000 pixels but carries almost no data.
fn huge_png_header() -> Vec<u8> {
    let mut png = png(1, 1, false);
    // IHDR width and height follow the 8-byte signature, the chunk length
    // and the chunk type.
    png[16..20].copy_from_slice(&10_000u32.to_be_bytes());
    png[20..24].copy_from_slice(&10_000u32.to_be_bytes());
    // The IHDR checksum covers the chunk type and its 13 data bytes.
    let mut crc = flate2::Crc::new();
    crc.update(&png[12..29]);
    png[29..33].copy_from_slice(&crc.sum().to_be_bytes());
    png
}

fn random_value(rng: &mut Rng) -> String {
    match rng.next() % 8 {
        0 => "0".into(),
        1 => "1".into(),
        2 => "4294967295".into(),
        3 => "-2147483648".into(),
        4 => "99999999999".into(),
        5 => "".into(),
        6 => ((rng.next() % 40) as u8 + b'a').to_string(),
        _ => (rng.next() % 30).to_string(),
    }
}

/// A kitty command with random keys and values.
fn random_command(rng: &mut Rng, payloads: &[Vec<u8>]) -> Vec<u8> {
    const KEYS: &[u8] = b"aqftomsvSOiIpxywhXYcrCzUdPQk";
    const ACTIONS: &[&str] = &["t", "T", "p", "d", "q", "f", "a", "c", "x"];
    let mut keys = Vec::new();
    match rng.next() % 3 {
        0 => keys.push(format!(
            "a={}",
            ACTIONS[rng.next() as usize % ACTIONS.len()]
        )),
        1 => keys.push(format!(
            "a=T,f={}",
            ["24", "32", "100"][rng.next() as usize % 3]
        )),
        _ => {}
    }
    for _ in 0..rng.next() % 7 {
        let key = KEYS[rng.next() as usize % KEYS.len()] as char;
        let value = match key {
            'a' => ACTIONS[rng.next() as usize % ACTIONS.len()].to_string(),
            't' => ["d", "f", "t", "s", "x"][rng.next() as usize % 5].to_string(),
            'o' => ["z", "q"][rng.next() as usize % 2].to_string(),
            'd' => "aAiInNcCpPqQxXyYzZrRfF?"
                .chars()
                .nth(rng.next() as usize % 23)
                .unwrap()
                .to_string(),
            'f' => ["24", "32", "100", "7"][rng.next() as usize % 4].to_string(),
            'q' => (rng.next() % 3).to_string(),
            _ => random_value(rng),
        };
        keys.push(format!("{key}={value}"));
    }
    let payload = &payloads[rng.next() as usize % payloads.len()];
    let mut seq = format!("\x1b_G{};", keys.join(",")).into_bytes();
    seq.extend_from_slice(b64(payload).as_bytes());
    if rng.next().is_multiple_of(50) {
        // Cut short, or cancelled.
        seq.truncate(rng.next() as usize % seq.len());
        seq.push(if rng.next().is_multiple_of(2) {
            0x18
        } else {
            b'x'
        });
    }
    seq.extend_from_slice(b"\x1b\\");
    seq
}

/// A well-formed command on a few ids, so that runs build up images and
/// placements to work on.
fn structured_command(rng: &mut Rng, good_png: &[u8]) -> Vec<u8> {
    let id = 1 + rng.next() % 4;
    let small = |rng: &mut Rng| rng.next() % 6;
    let control = match rng.next() % 6 {
        0 | 1 => format!(
            "a=T,f=100,i={id},q={},C={},z={}",
            rng.next() % 3,
            rng.next() % 2,
            small(rng) as i32 - 2
        ),
        2 => format!("a=t,f=100,I={id},q=2"),
        3 => format!(
            "a=p,i={id},p={},c={},r={},C={},U={}",
            small(rng),
            small(rng),
            small(rng),
            rng.next() % 2,
            u32::from(rng.next().is_multiple_of(4))
        ),
        4 => format!(
            "a=d,d={},i={id},x={},y={},z={}",
            "aAiIcCpPqQxXyYzZrR"
                .chars()
                .nth(rng.next() as usize % 18)
                .unwrap(),
            small(rng),
            small(rng),
            small(rng) as i32 - 2
        ),
        _ => format!("a=p,i={id},X={},Y={},w=3,h=2,C=1", small(rng), small(rng)),
    };
    let payload = if control.starts_with("a=T") || control.starts_with("a=t") {
        good_png
    } else {
        &[]
    };
    apc(&control, payload)
}

fn random_text(rng: &mut Rng) -> Vec<u8> {
    const PIECES: &[&[u8]] = &[
        b"hello ",
        b"\r\n",
        b"\n\n\n",
        b"\x1b[H",
        b"\x1b[5;3H",
        b"\x1b[2J",
        b"\x1b[3J",
        b"\x1b[J",
        b"\x1b[1J",
        b"\x1b[2;5r",
        b"\x1b[r",
        b"\x1bM\x1bM",
        b"\x1b[3L",
        b"\x1b[2M",
        b"\x1b[2S",
        b"\x1b[2T",
        b"\x1b[?1049h",
        b"\x1b[?1049l",
        b"\x1b[?47h",
        b"\x1b[?47l",
        b"\x1b[c",
        b"\x1b[6n",
        b"\x1b[38;5;1m\xf4\x8e\xbb\xae\xcc\x85\xcc\x85\xf4\x8e\xbb\xae",
        b"\x1b[38;2;0;0;7m\x1b[58;5;2m\xf4\x8e\xbb\xae\xcc\x8d",
        b"\x1b]1337;File=inline=1;width=3:iVBORw0KGgo\x07",
        b"\x1b]1337;File=inline=1;width=200%;height=0px:AAAA\x07",
        b"\x1b]8;;http://x\x1b\\link\x1b]8;;\x1b\\",
        b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ];
    PIECES[rng.next() as usize % PIECES.len()].to_vec()
}

fn iterm_random(rng: &mut Rng, payloads: &[Vec<u8>]) -> Vec<u8> {
    let args = [
        "inline=1",
        "inline=1;width=auto;height=3",
        "inline=1;width=999999;height=999999;preserveAspectRatio=0",
        "inline=1;width=0.0001px",
        "inline=1;size=7",
        "inline=0",
        "inline=1;width=50%;height=50%",
    ];
    osc(
        args[rng.next() as usize % args.len()],
        &payloads[rng.next() as usize % payloads.len()],
    )
}

#[test]
fn random_commands_keep_the_store_consistent() {
    let budget = 1 << 20;
    for seed in [1, 2, 3, 0xDEAD_BEEF] {
        let mut rng = Rng(seed);
        let payloads = payloads(&mut rng);
        let mut t = T::with(
            30,
            10,
            Config {
                scrollback: 50,
                ..Default::default()
            },
            budget,
        );
        // The run must reach the interesting states, not only errors.
        let (mut most_placed, mut most_drawn) = (0, 0);
        for step in 0..3000 {
            match rng.next() % 10 {
                0 | 1 => t.feed(&random_command(&mut rng, &payloads)),
                2 | 3 => t.feed(&structured_command(&mut rng, &payloads[0])),
                4 => t.feed(&iterm_random(&mut rng, &payloads)),
                5 if rng.next().is_multiple_of(40) => t.feed(b"\x1bc"),
                5 if rng.next().is_multiple_of(20) => {
                    let (c, l) = (1 + rng.next() as usize % 60, 1 + rng.next() as usize % 20);
                    t.resize(c, l);
                }
                5 if rng.next().is_multiple_of(20) => {
                    t.term.clear_history();
                    t.images.sync(&mut t.term);
                }
                _ => t.feed(&random_text(&mut rng)),
            }
            t.replies();
            if step % 7 == 0 {
                check(&t, budget);
                most_placed = most_placed.max(t.images.placement_count());
                most_drawn = most_drawn.max(t.draws().len());
            }
        }
        assert!(
            most_placed >= 3 && most_drawn >= 2,
            "{most_placed} {most_drawn}"
        );
        t.feed(b"\x1b_Ga=d,d=A\x1b\\\x1b[?1049l\x1b_Ga=d,d=A\x1b\\");
        check(&t, budget);
    }
}

#[test]
fn giant_declared_sizes_are_refused_without_allocating() {
    let mut t = T::new(30, 10);
    for keys in [
        "a=t,f=32,s=4294967295,v=4294967295,i=1",
        "a=t,f=24,s=10000,v=10000,i=1",
        "a=t,f=32,s=10000,v=10000,o=z,i=1",
        "a=t,f=24,s=0,v=0,i=1",
        "a=t,t=f,O=4294967295,S=4294967295,f=100,i=1",
    ] {
        t.feed(&apc(keys, &[0; 64]));
        let r = t.replies();
        assert!(r.starts_with("\x1b_Gi=1;E"), "{keys}: {r:?}");
    }
    // A PNG header declaring 10000x10000 (400 MB) with the default budget:
    // refused before decoding.
    t.feed(&apc("a=t,f=100,i=1", &huge_png_header()));
    let r = t.replies();
    assert!(r.starts_with("\x1b_Gi=1;ENOSPC"), "{r:?}");
    // Placement sizes, offsets and source rectangles are clamped.
    t.feed(&apc("a=t,f=24,s=2,v=2,i=2,q=2", &[0; 12]));
    t.feed(
        b"\x1b_Ga=p,i=2,c=4294967295,r=4294967295,X=4294967295,Y=4294967295,x=4294967295,w=4294967295,C=1\x1b\\",
    );
    let r = t.replies();
    assert!(r.contains("EINVAL:empty source rectangle"), "{r:?}");
    t.feed(b"\x1b_Ga=p,i=2,c=4294967295,r=4294967295,X=4294967295,Y=4294967295,C=1\x1b\\");
    let d = t.draws();
    assert_eq!(d.len(), 1);
    // 1000 cells each way, less the offsets (9 and 19 pixels).
    assert_eq!((d[0].dst[2], d[0].dst[3]), (9991.0 / 10.0, 19981.0 / 20.0));
    assert!(d[0].dst[0] < 1.0 && d[0].dst[1] < 1.0);
    // The cursor stays on the screen after a 1000-row image.
    t.feed(b"\x1b_Ga=p,i=2,r=1000,q=2\x1b\\");
    assert!(t.term.cursor().line < 10);
    check(&t, nyx_images::DEFAULT_BUDGET);
}

#[test]
fn damaged_data_through_both_protocols() {
    let mut rng = Rng(0xC0FFEE);
    let goods = [
        png(5, 3, true),
        TINY_JPG.to_vec(),
        TINY_GIF.to_vec(),
        zlib(&[9; 5 * 3 * 4]),
    ];
    let mut t = T::new(30, 10);
    for i in 0..1500 {
        let mut data = goods[i % goods.len()].clone();
        for _ in 0..rng.next() % 4 {
            let at = rng.next() as usize % data.len();
            data[at] = rng.next() as u8;
        }
        data.truncate(rng.next() as usize % (data.len() + 1));
        let keys = match i % 4 {
            0 => "a=T,f=100,i=1,C=1",
            3 => "a=T,f=32,s=5,v=3,o=z,i=1,C=1",
            _ => "a=T,f=100,i=1,q=1,C=1",
        };
        t.feed(&apc(keys, &data));
        t.feed(&osc("inline=1", &data));
        t.feed(b"\x1b[H");
        let r = t.replies();
        assert!(r.is_empty() || r.starts_with("\x1b_Gi=1;"), "{r:?}");
        if i % 50 == 0 {
            check(&t, nyx_images::DEFAULT_BUDGET);
        }
    }
    let _ = decode::decode(decode::Format::Png, &huge_png_header());
}

/// What a test can compare between two runs.
fn summary(
    t: &mut T,
) -> (
    String,
    (usize, usize),
    Vec<String>,
    usize,
    usize,
    Vec<String>,
) {
    let replies = t.replies();
    let draws = t
        .draws()
        .iter()
        .map(|d| {
            format!(
                "{:?} {:?} {} {}x{}",
                d.src, d.dst, d.z, d.pixels.width, d.pixels.height
            )
        })
        .collect();
    let text = (0..t.term.lines() as i32).map(|l| t.text(l)).collect();
    (
        replies,
        t.cursor(),
        draws,
        t.images.image_count(),
        t.images.placement_count(),
        text,
    )
}

#[test]
fn input_split_at_every_byte_gives_the_same_result() {
    let image = png(12, 30, true);
    let mut stream = Vec::new();
    stream.extend_from_slice(b"text\r\n\x1b[c");
    stream.extend_from_slice(&chunked("a=T,f=100,i=5,p=2", &image, 48));
    stream.extend_from_slice(b"after\x1b[6n");
    stream.extend_from_slice(&apc("a=q,i=9,f=24,s=1,v=1", &[0; 3]));
    stream.extend_from_slice(&apc("a=T,U=1,i=6,c=2,r=1,f=100,q=2", &png(4, 2, false)));
    stream.extend_from_slice(
        "\x1b[38;5;6m\u{10EEEE}\u{0305}\u{0305}\u{10EEEE}\x1b[39m\r\n".as_bytes(),
    );
    stream.extend_from_slice(&osc("inline=1;width=2", &png(8, 8, false)));
    stream.extend_from_slice(&apc("a=T,f=24,s=80,v=10,i=7", &[3; 80 * 10 * 3]));
    stream
        .extend_from_slice(b"\x1b_Ga=d,d=q,x=1,y=1,z=0\x1b\\\x1b_Ga=p,i=5,C=1,z=-3\x1b\\x\x1b[5n");
    stream.extend_from_slice(b"\x1bc\x1b[6n");
    stream.extend_from_slice(&apc("a=T,f=24,s=1,v=1,i=8", &[0; 3]));

    let want = same_at_every_split(&stream);
    assert!(want.0.contains(&ok(8)), "{:?}", want.0);
    assert_eq!(want.3, 1);
}

#[test]
fn images_at_the_right_edge_give_the_same_result_at_every_split() {
    // Images reaching the right edge move the cursor to the next line, also
    // when the input stops between the ESC and the `\` of the ST: one kitty
    // image, one iTerm2 image ended by ST rather than BEL, then a kitty
    // command closed by an ESC that starts a CSI instead of ending an ST.
    let mut stream = b"\x1b[2;1H".to_vec();
    stream.extend_from_slice(&apc("a=T,f=24,s=200,v=1,i=10", &[4; 200 * 3]));
    stream.extend_from_slice(b"wrapped\r");
    stream.extend_from_slice(b"\x1b]1337;File=inline=1;width=20;height=1;preserveAspectRatio=0:");
    stream.extend_from_slice(b64(&png(8, 8, false)).as_bytes());
    stream.extend_from_slice(b"\x1b\\more\r");
    let edge = apc("a=T,f=24,s=200,v=1,i=11,q=2", &[6; 200 * 3]);
    stream.extend_from_slice(&edge[..edge.len() - 1]);
    stream.extend_from_slice(b"[2Cz\r\nlast\x1b[6n");

    let want = same_at_every_split(&stream);
    assert_eq!(want.0, format!("{}\x1b[5;5R", ok(10)));
    assert_eq!(want.2.len(), 3, "{:?}", want.2);
    assert_eq!(want.5[2], "wrapped");
    // The CSI after the last command cancelled its pending wrap before the
    // next split point, where the cursor fix-up would have run: `z` stays
    // on the image's line.
    assert_eq!(want.5[3], format!("more{}z", " ".repeat(15)));
    assert_eq!(want.5[4], "last");
}

/// Feeds `stream` whole, split in two at every byte, byte by byte and in
/// random pieces, and checks that all give the same result, which it
/// returns.
fn same_at_every_split(
    stream: &[u8],
) -> (
    String,
    (usize, usize),
    Vec<String>,
    usize,
    usize,
    Vec<String>,
) {
    let mut whole = T::new(20, 8);
    whole.feed(stream);
    let want = summary(&mut whole);

    for split in 1..stream.len() {
        let mut t = T::new(20, 8);
        t.feed(&stream[..split]);
        t.feed(&stream[split..]);
        assert_eq!(summary(&mut t), want, "split at {split}");
    }
    let mut t = T::new(20, 8);
    for b in stream {
        t.feed(&[*b]);
    }
    assert_eq!(summary(&mut t), want, "byte by byte");
    let mut rng = Rng(77);
    for _ in 0..50 {
        let mut t = T::new(20, 8);
        let mut rest = stream;
        while !rest.is_empty() {
            let n = (1 + rng.next() as usize % 200).min(rest.len());
            t.feed(&rest[..n]);
            rest = &rest[n..];
        }
        assert_eq!(summary(&mut t), want, "random pieces");
    }
    want
}

#[test]
fn a_store_is_freed_with_its_terminal() {
    // The handler inside the terminal and the host's handle share the
    // store; dropping both ends the decoder thread too.
    let mut term = Terminal::new(10, 4, Config::default());
    let images = Images::new();
    images.set_waker(Some(std::sync::Arc::new(|| {})));
    images.attach(&mut term);
    images.advance(
        &mut term,
        &apc("a=T,f=100,i=1,q=2", &png(1200, 1000, false)),
    );
    drop(term);
    drop(images);
}
