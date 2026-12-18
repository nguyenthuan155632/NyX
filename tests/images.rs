//! Inline images in the vendored engine: kitty graphics protocol and iTerm2
//! `OSC 1337 ; File`, driven through the parser like a PTY would. Headless.

use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::graphics::{self, ImageDraw, base64 as b64, decode, iterm, kitty};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::Processor;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// A small PNG with a gradient, RGB or RGBA.
fn png(width: u32, height: u32, rgba: bool) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(if rgba {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        let bpp = if rgba { 4 } else { 3 };
        let data: Vec<u8> = (0..width * height * bpp).map(|i| (i % 251) as u8).collect();
        w.write_image_data(&data).unwrap();
    }
    out
}

#[derive(Clone, Default)]
struct Replies(Arc<Mutex<Vec<String>>>);

impl EventListener for Replies {
    fn send_event(&self, event: Event) {
        if let Event::PtyWrite(text) = event {
            self.0.lock().unwrap().push(text);
        }
    }
}

impl Replies {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

struct T {
    term: Term<Replies>,
    parser: Processor,
    replies: Replies,
}

impl T {
    fn new(cols: usize, lines: usize) -> Self {
        Self::with(cols, lines, Config::default())
    }

    fn with(cols: usize, lines: usize, config: Config) -> Self {
        let replies = Replies::default();
        let mut term = Term::new(config, &TermSize::new(cols, lines), replies.clone());
        term.set_cell_size(10, 20);
        Self {
            term,
            parser: Processor::new(),
            replies,
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.term, bytes);
    }

    fn draws(&self) -> Vec<ImageDraw> {
        let mut out = Vec::new();
        self.term.image_draws(&mut out);
        out
    }

    fn cursor(&self) -> (i32, usize) {
        let p = self.term.grid().cursor.point;
        (p.line.0, p.column.0)
    }
}

fn apc(control: &str, payload: &[u8]) -> Vec<u8> {
    let mut v = format!("\x1b_G{control};").into_bytes();
    v.extend_from_slice(STANDARD.encode(payload).as_bytes());
    v.extend_from_slice(b"\x1b\\");
    v
}

/// The same transmission split into chunks of `size` base64 bytes.
fn chunked(control: &str, payload: &[u8], size: usize) -> Vec<u8> {
    let encoded = STANDARD.encode(payload);
    let parts: Vec<&[u8]> = encoded.as_bytes().chunks(size).collect();
    let mut v = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let more = if i + 1 < parts.len() { 1 } else { 0 };
        let keys = if i == 0 {
            format!("{control},m={more}")
        } else {
            format!("m={more}")
        };
        v.extend_from_slice(format!("\x1b_G{keys};").as_bytes());
        v.extend_from_slice(part);
        v.extend_from_slice(b"\x1b\\");
    }
    v
}

fn ok(id: u32) -> String {
    format!("\x1b_Gi={id};OK\x1b\\")
}

#[test]
fn query_replies_ok_and_does_not_store() {
    let mut t = T::new(20, 5);
    t.feed(&apc("i=31,s=1,v=1,a=q,t=d,f=24", &[1, 2, 3]));
    assert_eq!(t.replies.take(), [ok(31)]);
    assert_eq!(t.term.graphics().image_count(), 0);
    // Detection as tools do it: query, then primary device attributes.
    t.feed(&apc("i=1,s=1,v=1,a=q,t=d,f=24", &[0, 0, 0]));
    t.feed(b"\x1b[c");
    assert_eq!(t.replies.take(), [ok(1), "\x1b[?6c".to_string()]);
    // Bad data is reported.
    t.feed(&apc("i=2,s=2,v=2,a=q,f=24", &[0, 0, 0]));
    let r = t.replies.take();
    assert!(r[0].starts_with("\x1b_Gi=2;ENODATA"), "{r:?}");
    // No id: no reply.
    t.feed(&apc("s=1,v=1,a=q,f=24", &[0, 0, 0]));
    assert!(t.replies.take().is_empty());
}

#[test]
fn quiet_levels() {
    let mut t = T::new(20, 5);
    t.feed(&apc("i=1,a=t,f=24,s=1,v=1,q=1", &[1, 2, 3]));
    t.feed(&apc("i=2,a=t,f=24,s=9,v=9,q=1", &[1, 2, 3]));
    t.feed(&apc("i=3,a=t,f=24,s=9,v=9,q=2", &[1, 2, 3]));
    let r = t.replies.take();
    assert_eq!(r.len(), 1);
    assert!(r[0].starts_with("\x1b_Gi=2;ENODATA"));
}

#[test]
fn transmit_and_display_png_chunked_at_any_split() {
    let image = png(25, 30, true);
    let seq = chunked("a=T,f=100,i=7", &image, 64);
    let mut whole = T::new(20, 10);
    whole.feed(&seq);
    assert_eq!(whole.replies.take(), [ok(7)]);
    let draws = whole.draws();
    assert_eq!(draws.len(), 1);
    let d = &draws[0];
    assert_eq!((d.pixels.width, d.pixels.height), (25, 30));
    assert_eq!(d.src, [0.0, 0.0, 25.0, 30.0]);
    assert_eq!(d.dst, [0.0, 0.0, 2.5, 1.5]);
    // 3 columns, 2 rows: cursor at the column after, on the last row.
    assert_eq!(whole.cursor(), (1, 3));

    for split in (1..seq.len()).step_by(7) {
        let mut t = T::new(20, 10);
        t.feed(&seq[..split]);
        t.feed(&seq[split..]);
        assert_eq!(t.replies.take(), [ok(7)], "split {split}");
        assert_eq!(t.draws().len(), 1);
        assert_eq!(t.cursor(), (1, 3));
    }
    let mut t = T::new(20, 10);
    for b in &seq {
        t.feed(&[*b]);
    }
    assert_eq!(t.replies.take(), [ok(7)]);
    assert_eq!(t.draws()[0].pixels.rgba, draws[0].pixels.rgba);
}

#[test]
fn raw_formats_and_compression() {
    use std::io::Write;
    let mut t = T::new(20, 10);
    let rgba: Vec<u8> = (0..4 * 3 * 4).map(|i| i as u8).collect();
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&rgba).unwrap();
    let z = z.finish().unwrap();
    t.feed(&apc("a=T,f=32,s=4,v=3,o=z,i=1,C=1", &z));
    assert_eq!(t.replies.take(), [ok(1)]);
    assert_eq!(t.cursor(), (0, 0));
    assert_eq!(t.draws()[0].pixels.width, 4);
    t.feed(&apc("a=t,f=24,s=2,v=1,i=2", &[255, 0, 0, 0, 255, 0]));
    assert_eq!(t.replies.take(), [ok(2)]);
    // Wrong compression data fails cleanly.
    t.feed(&apc("a=t,f=32,s=4,v=3,o=z,i=3", b"garbage"));
    assert!(t.replies.take()[0].starts_with("\x1b_Gi=3;EINVAL"));
    t.feed(&apc("a=t,f=7,i=4", b"x"));
    assert!(t.replies.take()[0].starts_with("\x1b_Gi=4;EINVAL"));
}

#[test]
fn place_by_id_number_and_placement_ids() {
    let mut t = T::new(40, 10);
    let image = png(10, 20, false);
    t.feed(&apc("a=t,f=100,i=5", &image));
    assert_eq!(t.replies.take(), [ok(5)]);
    t.feed(b"\x1b_Ga=p,i=5,p=1,c=4,r=2,C=1\x1b\\");
    t.feed(b"\x1b_Ga=p,i=5,p=1,c=2,r=1,C=1\x1b\\");
    assert_eq!(
        t.replies.take(),
        ["\x1b_Gi=5,p=1;OK\x1b\\", "\x1b_Gi=5,p=1;OK\x1b\\"]
    );
    // Same placement id replaces.
    let d = t.draws();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].dst, [0.0, 0.0, 2.0, 1.0]);
    t.feed(b"\x1b_Ga=p,i=5,p=2,x=2,y=4,w=4,h=8,X=3,Y=5,C=1\x1b\\");
    let d = t.draws();
    assert_eq!(d.len(), 2);
    assert_eq!(d[1].src, [2.0, 4.0, 4.0, 8.0]);
    assert_eq!(d[1].dst, [0.3, 0.25, 0.4, 0.4]);
    t.feed(b"\x1b_Ga=p,i=99\x1b\\");
    assert!(
        t.replies
            .take()
            .last()
            .unwrap()
            .starts_with("\x1b_Gi=99;ENOENT")
    );

    // Image numbers get an id from the terminal.
    t.feed(&apc("a=t,f=100,I=77", &image));
    let r = t.replies.take();
    assert!(
        r[0].starts_with("\x1b_Gi=") && r[0].ends_with(",I=77;OK\x1b\\"),
        "{r:?}"
    );
    t.feed(b"\x1b_Ga=p,I=77,C=1,z=-5\x1b\\");
    let d = t.draws();
    assert_eq!(d.len(), 3);
    assert_eq!(d[0].z, -5, "sorted by z");
    // Only rows given: width follows the aspect ratio.
    t.feed(b"\x1b_Ga=p,i=5,r=4,C=1\x1b\\");
    assert_eq!(t.draws().last().unwrap().dst, [0.0, 0.0, 4.0, 4.0]);
}

#[test]
fn deletes() {
    let mut t = T::new(40, 10);
    let image = png(10, 20, false);
    t.feed(&apc("a=t,f=100,i=1,q=2", &image));
    t.feed(&apc("a=t,f=100,i=2,q=2", &image));
    t.feed(b"\x1b_Ga=p,i=1,p=1,C=1\x1b\\\x1b[1;5H\x1b_Ga=p,i=1,p=2,C=1\x1b\\");
    t.feed(b"\x1b[3;1H\x1b_Ga=p,i=2,C=1,z=3\x1b\\");
    assert_eq!(t.draws().len(), 3);
    // By placement.
    t.feed(b"\x1b_Ga=d,d=i,i=1,p=2\x1b\\");
    assert_eq!(t.draws().len(), 2);
    // At a cell (x=1, y=3 is image 2's first cell).
    t.feed(b"\x1b_Ga=d,d=p,x=1,y=3\x1b\\");
    assert_eq!(t.draws().len(), 1);
    assert_eq!(t.term.graphics().image_count(), 2, "lowercase keeps data");
    // Uppercase frees the data.
    t.feed(b"\x1b_Ga=d,d=I,i=2\x1b\\");
    assert_eq!(t.term.graphics().image_count(), 1);
    // By z-index, column, row and at the cursor.
    for (setup, del) in [
        (
            "\x1b[1;1H\x1b_Ga=p,i=1,C=1,z=9\x1b\\",
            "\x1b_Ga=d,d=z,z=9\x1b\\",
        ),
        (
            "\x1b[1;1H\x1b_Ga=p,i=1,C=1\x1b\\",
            "\x1b_Ga=d,d=x,x=1\x1b\\",
        ),
        (
            "\x1b[2;1H\x1b_Ga=p,i=1,C=1\x1b\\",
            "\x1b_Ga=d,d=y,y=2\x1b\\",
        ),
        ("\x1b[1;1H\x1b_Ga=p,i=1,C=1\x1b\\", "\x1b_Ga=d,d=c\x1b\\"),
    ] {
        t.feed(b"\x1b_Ga=d\x1b\\");
        t.feed(setup.as_bytes());
        assert_eq!(t.draws().len(), 1, "{setup:?}");
        t.feed(del.as_bytes());
        assert_eq!(t.draws().len(), 0, "{del:?}");
    }
    // All, freeing data.
    t.feed(b"\x1b_Ga=p,i=1,C=1\x1b\\\x1b_Ga=d,d=A\x1b\\");
    assert!(t.draws().is_empty());
    assert_eq!(t.term.graphics().image_count(), 0);
    assert_eq!(t.term.graphics().used(), 0);
}

#[test]
fn anonymous_images_go_with_their_placements() {
    let mut t = T::new(40, 10);
    t.feed(&apc("a=T,f=100,C=1", &png(10, 10, false)));
    assert!(t.replies.take().is_empty());
    assert_eq!(t.term.graphics().image_count(), 1);
    t.feed(b"\x1b_Ga=d,d=a\x1b\\");
    assert_eq!(t.term.graphics().image_count(), 0);
}

#[test]
fn images_scroll_into_history_and_out() {
    let config = Config {
        scrolling_history: 5,
        ..Default::default()
    };
    let mut t = T::with(20, 4, config);
    t.feed(&apc("a=T,f=24,s=10,v=40,i=1,q=2", &[9; 10 * 40 * 3]));
    assert_eq!(t.cursor(), (1, 1));
    assert_eq!(t.draws()[0].dst[1], 0.0);
    t.feed(b"\r\n\r\n\r\n");
    assert_eq!(t.draws()[0].dst[1], -1.0);
    // Scrolled back into view.
    t.term
        .scroll_display(alacritty_terminal::grid::Scroll::Delta(1));
    assert_eq!(t.draws()[0].dst[1], 0.0);
    t.term
        .scroll_display(alacritty_terminal::grid::Scroll::Bottom);
    // Past the history, the placement goes away (pruned lazily).
    t.feed(&b"\r\n".repeat(40));
    assert!(t.draws().is_empty());
    assert_eq!(t.term.graphics().placement_count(), 0);
}

#[test]
fn scroll_regions_move_contained_images() {
    let mut t = T::new(20, 10);
    t.feed(b"\x1b[3;1H");
    t.feed(&apc("a=T,f=24,s=10,v=20,i=1,q=2,C=1", &[0; 600]));
    t.feed(b"\x1b[2;8r\x1b[8;1H\n");
    assert_eq!(t.draws()[0].dst[1], 1.0);
    t.feed(b"\x1b[2;1H\x1bM\x1bM");
    assert_eq!(t.draws()[0].dst[1], 3.0);
    // Bottom margin with the top at line 1: lines below the region stay.
    t.feed(b"\x1b[r\x1b[10;1H");
    t.feed(&apc("a=p,i=1,p=9,q=2,C=1", &[]));
    t.feed(b"\x1b[1;9r\x1b[9;1H\n");
    let d = t.draws();
    assert_eq!(d.iter().map(|d| d.dst[1]).collect::<Vec<_>>(), [2.0, 9.0]);
}

#[test]
fn clears_and_alt_screen() {
    let mut t = T::new(20, 6);
    let img = apc("a=T,f=24,s=1,v=1,i=1,q=2,C=1", &[0; 3]);
    t.feed(b"text\r\n");
    t.feed(&img);
    assert_eq!(t.draws().len(), 1);
    t.feed(b"\x1b[2J");
    assert!(t.draws().is_empty());
    t.feed(&apc("a=p,i=1,q=2,C=1", &[]));
    t.feed(b"\x1b[?1049h");
    assert!(t.draws().is_empty(), "alt screen starts empty");
    t.feed(&apc("a=T,f=24,s=1,v=1,i=1,q=2,C=1", &[0; 3]));
    assert_eq!(t.draws().len(), 1);
    t.feed(b"\x1b[?1049l");
    assert_eq!(t.draws().len(), 1, "main screen image is back");
    assert_eq!(t.term.graphics().image_count(), 2);
    t.feed(b"\x1b[?1049h");
    assert!(t.draws().is_empty(), "alt images cleared on entry");
    t.feed(b"\x1b[?1049l");
    // ED 3 removes placements in history only.
    t.feed(&b"\r\n".repeat(10));
    t.feed(&apc("a=p,i=1,q=2,C=1", &[]));
    t.feed(b"\x1b[3J");
    assert_eq!(t.term.graphics().placement_count(), 1);
    t.feed(b"\x1bc");
    assert_eq!(t.term.graphics().image_count(), 0);
}

#[test]
fn resize_keeps_images_with_the_text() {
    let mut t = T::new(20, 10);
    t.feed(&b"\r\n".repeat(9));
    t.feed(b"\x1b[5;1H");
    t.feed(&apc("a=T,f=24,s=1,v=1,i=1,q=2,C=1", &[0; 3]));
    t.feed(b"\x1b[10;1H");
    t.term.resize(TermSize::new(20, 6));
    // The screen lost four lines at the top; so did the image's row.
    assert_eq!(t.draws()[0].dst[1], 0.0);
    t.term.resize(TermSize::new(20, 10));
    assert_eq!(t.draws()[0].dst[1], 4.0);
}

#[test]
fn budget_evicts_least_recently_used_offscreen_first() {
    let config = Config {
        image_budget: 3 * 400,
        ..Default::default()
    };
    let mut t = T::with(20, 4, config);
    let raw = [7u8; 10 * 10 * 3];
    t.feed(&apc("a=T,f=24,s=10,v=10,i=1,q=2,C=1", &raw));
    t.feed(&apc("a=t,f=24,s=10,v=10,i=2,q=2", &raw));
    t.feed(&apc("a=t,f=24,s=10,v=10,i=3,q=2", &raw));
    assert_eq!(t.term.graphics().image_count(), 3);
    t.feed(&apc("a=t,f=24,s=10,v=10,i=4", &raw));
    assert_eq!(t.replies.take(), [ok(4)]);
    // Image 1 is on screen and older, but image 2 goes first.
    assert_eq!(t.term.graphics().image_count(), 3);
    assert_eq!(t.draws().len(), 1);
    t.feed(b"\x1b_Ga=p,i=2\x1b\\");
    assert!(t.replies.take()[0].contains("ENOENT"));
    // Larger than the whole budget.
    t.feed(&apc("a=t,f=24,s=20,v=20,i=5", &[0; 1200]));
    assert!(t.replies.take()[0].contains("ENOSPC"));
    assert!(t.term.graphics().used() <= 1200);
}

#[test]
fn file_and_temp_file_transmission() {
    let dir = std::env::temp_dir();
    let image = png(3, 3, false);
    let file = dir.join(format!("nyx-test-{}.png", std::process::id()));
    std::fs::write(&file, &image).unwrap();
    let mut t = T::new(20, 5);
    let name = file.to_str().unwrap().as_bytes();
    t.feed(&apc("a=t,t=f,f=100,i=1", name));
    assert_eq!(t.replies.take(), [ok(1)]);
    assert!(file.exists(), "plain files are left alone");
    // Temporary files must be named so, and are deleted after reading.
    t.feed(&apc("a=t,t=t,f=100,i=2", name));
    assert!(t.replies.take()[0].contains("EPERM"));
    let temp = dir.join(format!("tty-graphics-protocol-{}.png", std::process::id()));
    std::fs::rename(&file, &temp).unwrap();
    t.feed(&apc("a=t,t=t,f=100,i=3", temp.to_str().unwrap().as_bytes()));
    assert_eq!(t.replies.take(), [ok(3)]);
    assert!(!temp.exists());
    // Not regular files, missing files.
    t.feed(&apc("a=t,t=f,f=100,i=4", b"/dev/zero"));
    assert!(t.replies.take()[0].contains("EPERM"));
    t.feed(&apc("a=t,t=f,f=100,i=5", b"/nonexistent/x.png"));
    assert!(t.replies.take()[0].contains("EBADF"));
    // Offset and size select part of a file.
    let raw = dir.join(format!("nyx-test-raw-{}", std::process::id()));
    std::fs::write(&raw, [0, 0, 1, 2, 3, 9]).unwrap();
    t.feed(&apc(
        "a=t,t=f,f=24,s=1,v=1,O=2,S=3,i=6",
        raw.to_str().unwrap().as_bytes(),
    ));
    assert_eq!(t.replies.take(), [ok(6)]);
    std::fs::remove_file(&raw).unwrap();
}

#[test]
fn shared_memory_transmission() {
    use std::ffi::CString;
    let name = format!("/nyx-test-{}", std::process::id());
    let cname = CString::new(name.clone()).unwrap();
    let data = [10u8, 20, 30, 40, 50, 60];
    // SAFETY: plain libc calls on a fresh object; every pointer is valid for the
    // length passed.
    unsafe {
        let fd = libc::shm_open(cname.as_ptr(), libc::O_CREAT | libc::O_RDWR, 0o600);
        assert!(fd >= 0);
        assert_eq!(libc::ftruncate(fd, data.len() as libc::off_t), 0);
        let p = libc::mmap(
            std::ptr::null_mut(),
            data.len(),
            libc::PROT_WRITE,
            libc::MAP_SHARED,
            fd,
            0,
        );
        assert_ne!(p, libc::MAP_FAILED);
        std::ptr::copy_nonoverlapping(data.as_ptr(), p as *mut u8, data.len());
        libc::munmap(p, data.len());
        libc::close(fd);
    }
    let mut t = T::new(20, 5);
    t.feed(&apc("a=t,t=s,f=24,s=2,v=1,S=6,i=1", name.as_bytes()));
    assert_eq!(t.replies.take(), [ok(1)]);
    // The object was unlinked.
    t.feed(&apc("a=t,t=s,f=24,s=2,v=1,S=6,i=2", name.as_bytes()));
    assert!(t.replies.take()[0].contains("EBADF"));
}

#[test]
fn async_decode_keeps_replies_in_order() {
    let mut t = T::new(80, 24);
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    t.term.set_image_waker(Some(Arc::new(move || {
        let _ = tx.lock().unwrap().send(());
    })));
    let big = png(1100, 1000, false);
    t.feed(&apc("a=T,f=100,i=9,C=1", &big));
    t.feed(b"\x1b[c");
    t.feed(&apc("i=1,s=1,v=1,a=q,f=24", &[0; 3]));
    // Nothing yet: everything waits behind the decode.
    let early = t.replies.take();
    rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
    let mut changed = t.term.poll_images();
    while !changed {
        rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
        changed = t.term.poll_images();
    }
    let mut all = early;
    all.extend(t.replies.take());
    assert_eq!(all, [ok(9), "\x1b[?6c".to_string(), ok(1)]);
    assert_eq!(t.draws().len(), 1);
    // A broken large image is removed and its error reported in order.
    let mut broken = big.clone();
    let len = broken.len();
    broken.truncate(len / 2);
    t.feed(&apc("a=T,f=100,i=10,C=1", &broken));
    t.feed(b"\x1b[5n");
    rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
    t.term.poll_images();
    let r = t.replies.take();
    assert!(r[0].starts_with("\x1b_Gi=10;EBADF"), "{r:?}");
    assert_eq!(r[1], "\x1b[0n");
    assert_eq!(t.draws().len(), 1);
}

#[test]
fn iterm_inline_images() {
    let mut t = T::new(40, 10);
    let osc = |args: &str, data: &[u8]| {
        let mut v = format!("\x1b]1337;File={args}:").into_bytes();
        v.extend_from_slice(STANDARD.encode(data).as_bytes());
        v.push(0x07);
        v
    };
    let png = png(30, 40, true);
    t.feed(&osc(
        &format!("name=eA==;size={};inline=1", png.len()),
        &png,
    ));
    let d = t.draws();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].dst, [0.0, 0.0, 3.0, 2.0]);
    assert_eq!(t.cursor(), (1, 3));
    // Cells, pixels and percent, with and without the aspect ratio.
    t.feed(b"\x1b[H\x1b_Ga=d,d=A\x1b\\");
    t.feed(&osc("inline=1;width=6;height=2", &png));
    assert_eq!(t.draws()[0].dst, [0.0, 0.0, 3.0, 2.0]);
    t.feed(b"\x1b[H\x1b_Ga=d,d=A\x1b\\");
    t.feed(&osc(
        "inline=1;width=6;height=2;preserveAspectRatio=0",
        &png,
    ));
    assert_eq!(t.draws()[0].dst, [0.0, 0.0, 6.0, 2.0]);
    t.feed(b"\x1b[H\x1b_Ga=d,d=A\x1b\\");
    t.feed(&osc("inline=1;width=50%", &png));
    assert_eq!(t.draws()[0].dst[2], 20.0);
    t.feed(b"\x1b[H\x1b_Ga=d,d=A\x1b\\");
    t.feed(&osc("inline=1;height=20px", &png));
    assert_eq!(t.draws()[0].dst, [0.0, 0.0, 1.5, 1.0]);
    // JPEG and GIF.
    t.feed(b"\x1b[H\x1b_Ga=d,d=A\x1b\\");
    t.feed(&osc(
        "inline=1",
        include_bytes!("../vendor/alacritty_terminal/src/graphics/testdata/tiny.jpg"),
    ));
    t.feed(&osc(
        "inline=1",
        include_bytes!("../vendor/alacritty_terminal/src/graphics/testdata/tiny.gif"),
    ));
    let d = t.draws();
    assert_eq!(d.len(), 2);
    assert_eq!((d[0].pixels.width, d[0].pixels.height), (4, 3));
    let near = |a: u8, b: u8| a.abs_diff(b) <= 3;
    let px = &d[0].pixels.rgba[..4];
    assert!(
        near(px[0], 200) && near(px[1], 30) && near(px[2], 40) && px[3] == 255,
        "{px:?}"
    );
    assert_eq!((d[1].pixels.width, d[1].pixels.height), (5, 2));
    // Downloads and broken data are ignored, and the cursor stays.
    t.feed(b"\x1b[H\x1b_Ga=d,d=A\x1b\\");
    t.feed(&osc("name=eA==;inline=0", &png));
    t.feed(&osc("inline=1", b"not an image"));
    t.feed(&osc("inline=1;size=3", &png));
    assert!(t.draws().is_empty());
    assert_eq!(t.cursor(), (0, 0));
    // Split at every byte.
    let seq = osc("inline=1", &png);
    for split in (1..seq.len()).step_by(11) {
        let mut t = T::new(40, 10);
        t.feed(&seq[..split]);
        t.feed(&seq[split..]);
        assert_eq!(t.draws().len(), 1, "split {split}");
    }
}

#[test]
fn text_is_untouched_by_images() {
    let mut a = T::new(20, 5);
    let mut b = T::new(20, 5);
    a.feed(b"hello\x1b[31mworld\r\nnext");
    b.feed(b"hello");
    b.feed(&apc("a=T,f=24,s=1,v=1,i=1,q=2,C=1", &[0; 3]));
    b.feed(b"\x1b[31mworld\x1b_Gjunk\x1b\\\r\nnext\x1b_Ga=d\x1b\\");
    for line in 0..5 {
        for col in 0..20 {
            let p = alacritty_terminal::index::Point::new(Line(line), Column(col));
            assert_eq!(a.term.grid()[p], b.term.grid()[p]);
        }
    }
    assert_eq!(a.cursor(), b.cursor());
}

#[test]
fn hostile_input_never_panics_or_grows() {
    let mut seed = 0x9E37_79B9u32;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let pieces: [&[u8]; 16] = [
        b"\x1b_G",
        b"a=T,",
        b"a=p,",
        b"a=d,d=A,",
        b"a=q,",
        b"f=100,",
        b"f=24,s=3,v=2,",
        b"f=32,s=4000000000,v=9,",
        b"m=1,",
        b"i=1,",
        b"o=z,",
        b"c=99999,r=99999,",
        b";",
        b"iVBORw0KGgoAAAANSUhEUgAA",
        b"\x1b\\",
        b"\x1b]1337;File=inline=1:iVBORw0KGgo\x07",
    ];
    let mut t = T::new(30, 8);
    for _ in 0..20_000 {
        let n = next() as usize;
        if n.is_multiple_of(7) {
            let junk: Vec<u8> = (0..next() % 64).map(|_| next() as u8).collect();
            t.feed(&junk);
        } else {
            t.feed(pieces[n % pieces.len()]);
        }
        if n.is_multiple_of(13) {
            t.feed(&png(2, 2, n.is_multiple_of(2))[..(n / 13) % 60]);
        }
    }
    t.feed(b"\x1b\\\x1b_Ga=d,d=A\x1b\\");
    t.replies.take();
    assert!(t.term.graphics().used() <= graphics::DEFAULT_BUDGET);
    assert!(t.term.grid().cursor.point.line.0 < t.term.screen_lines() as i32);
    // A huge declared size is refused without allocating it.
    t.feed(&apc("a=t,f=32,s=10000,v=10000,i=1", &[0; 16]));
    assert!(t.replies.take()[0].contains("ENODATA"));
    t.feed(&apc("a=t,f=32,s=10001,v=1,i=1", &[0; 16]));
    assert!(t.replies.take()[0].contains("EINVAL"));
    // Endless payload without a terminator stays within the budget.
    let config = Config {
        image_budget: 1 << 16,
        ..Default::default()
    };
    let mut t = T::with(30, 8, config);
    t.feed(b"\x1b_Ga=t,i=1;");
    for _ in 0..64 {
        t.feed(&[b'A'; 1 << 14]);
    }
    t.feed(b"\x1b\\");
    assert!(t.replies.take()[0].contains("EFBIG"));
}

// Pieces.

#[test]
fn base64_matches_reference_at_every_split() {
    let data: Vec<u8> = (0..=255u8).chain(0..100).collect();
    for len in 0..data.len() {
        let encoded = STANDARD.encode(&data[..len]);
        let bytes = encoded.as_bytes();
        assert_eq!(b64::decode(bytes, usize::MAX).unwrap(), &data[..len]);
        for split in 0..bytes.len() {
            let mut d = b64::Decoder::default();
            let mut out = Vec::new();
            d.feed(&bytes[..split], &mut out, usize::MAX).unwrap();
            d.feed(&bytes[split..], &mut out, usize::MAX).unwrap();
            assert_eq!(out, &data[..len], "len {len} split {split}");
        }
    }
    let joined = format!(
        "{}{}",
        STANDARD.encode(b"hello"),
        STANDARD.encode(b" world!")
    );
    assert_eq!(
        b64::decode(joined.as_bytes(), 100).unwrap(),
        b"hello world!"
    );
    assert_eq!(b64::decode(b"QUJD\nREVG", 100).unwrap(), b"ABCDEF");
    assert_eq!(b64::decode(b"QUJDREVG", 5), Err(b64::Overflow));
    assert!(b64::decode(b"!!@@##", 10).unwrap().is_empty());
}

#[test]
fn decoders() {
    let data = png(3, 2, false);
    assert_eq!(decode::sniff(&data), Some(decode::Format::Png));
    let p = decode::decode(decode::Format::Png, &data).unwrap();
    assert_eq!((p.width, p.height, p.rgba.len()), (3, 2, 24));
    assert_eq!(&p.rgba[..8], &[0, 1, 2, 255, 3, 4, 5, 255]);
    // Premultiplied: (0, 1, 2) at alpha 3.
    let p = decode::decode(decode::Format::Png, &png(2, 2, true)).unwrap();
    assert_eq!(&p.rgba[..4], &[0, 0, 0, 3]);
    let p = decode::raw(&[255, 255, 255, 128], 1, 1, 4).unwrap();
    assert_eq!(p.rgba, [128, 128, 128, 128]);
    assert!(
        decode::raw(&[1, 2, 3], 2, 1, 3)
            .unwrap_err()
            .starts_with("ENODATA")
    );
    assert!(decode::raw(&[], decode::MAX_DIM + 1, 1, 3).is_err());

    use std::io::Write;
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(&[7; 10_000]).unwrap();
    let z = enc.finish().unwrap();
    assert_eq!(decode::inflate(&z, 10_000).unwrap().len(), 10_000);
    assert!(decode::inflate(&z, 9_999).is_err());
    assert!(decode::inflate(b"not zlib", 100).is_err());
}

#[test]
fn damaged_images_never_panic() {
    let mut seed = 0x1234_5678_u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let good = [
        png(4, 3, true),
        png(1, 1, false),
        include_bytes!("../vendor/alacritty_terminal/src/graphics/testdata/tiny.jpg").to_vec(),
        include_bytes!("../vendor/alacritty_terminal/src/graphics/testdata/tiny.gif").to_vec(),
    ];
    for i in 0..4000 {
        let mut data = good[i % good.len()].clone();
        for _ in 0..1 + next() % 6 {
            let at = next() as usize % data.len();
            data[at] = next() as u8;
        }
        data.truncate(next() as usize % (data.len() + 1));
        for format in [
            decode::Format::Png,
            decode::Format::Jpeg,
            decode::Format::Gif,
        ] {
            let _ = decode::decode(format, &data);
        }
    }
}

#[test]
fn kitty_control_data() {
    use kitty::Command;
    let c = Command::parse(b"a=T,f=100,i=31,p=7,c=10,r=5,z=-3,C=1,q=2,m=1,k=9").unwrap();
    assert_eq!((c.action, c.format, c.id, c.placement), (b'T', 100, 31, 7));
    assert_eq!(
        (c.cols, c.rows, c.z, c.cursor_movement, c.quiet, c.more),
        (10, 5, -3, 1, 2, true)
    );
    assert!(c.has(b'a') && c.has(b'm') && !c.has(b's'));
    assert_eq!(Command::parse(b"").unwrap(), Command::default());
    for bad in [&b"i=99999999999"[..], b"i=-1", b"a=TT", b"a", b"unknown=1"] {
        assert!(Command::parse(bad).is_err(), "{bad:?}");
    }
    assert_eq!(c.reply_keys(31), "i=31,p=7");
}

#[test]
fn iterm_arguments() {
    use iterm::{Args, Size};
    let a = Args::parse(b"name=Zm9v;size=12;width=50%;height=10px;preserveAspectRatio=0;inline=1");
    assert!(a.inline && !a.preserve_aspect);
    assert_eq!(a.size, Some(12));
    assert_eq!((a.width, a.height), (Size::Percent(50.0), Size::Px(10.0)));
    let a = Args::parse(b"width=3;height=auto");
    assert!(!a.inline);
    assert_eq!((a.width, a.height), (Size::Cells(3.0), Size::Auto));
    assert_eq!(Args::parse(b"width=-4;height=nanpx").width, Size::Auto);
}

// Unicode placeholders.

use alacritty_terminal::graphics::placeholder::{self, PLACEHOLDER};

/// Frames of a full-screen program drawing an image with Unicode placeholders,
/// reduced to graphics commands, cursor movement and colours. Captured at
/// 100x40 cells in the alternate screen, told cells of 14x28 pixels. The
/// image (`a=T,U=1`, i=14551424, 240x160, c=24,r=8) shows at row 25, column
/// 73; the second file deletes it and re-sends it under new ids, drawn
/// elsewhere.
const PLACEHOLDER_FRAME: &[u8] = include_bytes!("data/placeholder_frame.bin");
const AFTER_SUBMIT: &[u8] = include_bytes!("data/after_submit.bin");

fn program_term() -> T {
    let mut t = T::new(100, 40);
    t.term.set_cell_size(14, 28);
    t.feed(b"\x1b[?1049h");
    t
}

/// A placeholder cell with diacritics for these numbers.
fn ph(numbers: &[u32]) -> String {
    let mut s = PLACEHOLDER.to_string();
    s.extend(numbers.iter().map(|&n| placeholder::diacritic_char(n).unwrap()));
    s
}

/// Cells covered by the draws, as (row, column), with duplicates.
fn covered(draws: &[ImageDraw]) -> Vec<(i32, i32)> {
    let mut cells = Vec::new();
    for d in draws {
        let [x, y, w, h] = d.dst;
        for row in y.floor() as i32..(y + h).ceil() as i32 {
            for col in x.floor() as i32..(x + w).ceil() as i32 {
                cells.push((row, col));
            }
        }
    }
    cells.sort();
    cells
}

fn rect(top: i32, left: i32, rows: i32, cols: i32) -> Vec<(i32, i32)> {
    (top..top + rows).flat_map(|r| (left..left + cols).map(move |c| (r, c))).collect()
}

/// Checks that `draws` show a whole `iw`x`ih` image in `rows` horizontal
/// strips, one per row, top to bottom, without gaps or overlaps.
fn assert_tiles(draws: &[ImageDraw], iw: f32, ih: f32, rows: usize) {
    assert_eq!(draws.len(), rows, "{draws:?}");
    let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
    let strip = ih / rows as f32;
    let mut draws = draws.to_vec();
    draws.sort_by(|a, b| a.dst[1].total_cmp(&b.dst[1]));
    for (i, d) in draws.iter().enumerate() {
        let [sx, sy, sw, sh] = d.src;
        assert!(close(sx, 0.0) && close(sw, iw), "{d:?}");
        assert!(close(sy, i as f32 * strip) && close(sh, strip), "{d:?}");
        assert_eq!((d.pixels.width, d.pixels.height), (iw as u32, ih as u32));
    }
}

#[test]
fn program_frame_shows_the_image_in_its_placeholder_cells() {
    let mut t = program_term();
    t.feed(PLACEHOLDER_FRAME);
    assert!(t.replies.take().is_empty());
    // One image with one virtual placement, which is not drawn by itself.
    let g = t.term.graphics();
    assert_eq!((g.image_count(), g.placement_count(), g.virtual_count()), (1, 0, 1));

    // The cells keep their diacritics: row first, then column.
    let grid = t.term.grid();
    let marks = |line: i32, col: usize| grid[Line(line)][Column(col)].zerowidth().map(<[char]>::to_vec);
    assert_eq!(grid[Line(25)][Column(73)].c, PLACEHOLDER);
    assert_eq!(marks(25, 73), Some(vec!['\u{0305}', '\u{0305}']));
    assert_eq!(marks(25, 74), Some(vec!['\u{0305}', '\u{030D}']));
    assert_eq!(marks(26, 77), Some(vec!['\u{030D}', '\u{0312}']));
    assert_eq!(marks(32, 96), Some(vec![placeholder::diacritic_char(7).unwrap(), placeholder::diacritic_char(23).unwrap()]));
    assert_eq!(grid[Line(25)][Column(72)].c, ' ');
    assert_eq!(grid[Line(25)][Column(97)].c, ' ');

    // One draw per row, exactly over the 24x8 cells, slicing the image into
    // strips that tile it.
    let draws = t.draws();
    assert_eq!(covered(&draws), rect(25, 73, 8, 24));
    for d in &draws {
        assert_eq!((d.dst[0], d.dst[2], d.dst[3]), (73.0, 24.0, 1.0), "{d:?}");
    }
    assert_tiles(&draws, 240.0, 160.0, 8);
}

#[test]
fn program_redraw_replaces_the_image() {
    let mut t = program_term();
    t.feed(PLACEHOLDER_FRAME);
    let old = t.draws()[0].uid;
    t.feed(AFTER_SUBMIT);
    assert!(t.replies.take().is_empty());
    // The first two ids were deleted with their placements; the last one
    // remains, drawn where the program put its placeholders.
    let g = t.term.graphics();
    assert_eq!((g.image_count(), g.placement_count(), g.virtual_count()), (1, 0, 1));
    let draws = t.draws();
    assert!(draws.iter().all(|d| d.uid != old && d.uid == draws[0].uid), "{draws:?}");
    assert_eq!(covered(&draws), rect(9, 3, 8, 24));
    assert_tiles(&draws, 240.0, 160.0, 8);

    // Fed in pieces of every size, the result is the same.
    for size in [1, 2, 3, 7, 64] {
        let mut u = program_term();
        for part in PLACEHOLDER_FRAME.chunks(size).chain(AFTER_SUBMIT.chunks(size)) {
            u.feed(part);
        }
        assert_eq!(covered(&u.draws()), rect(9, 3, 8, 24), "pieces of {size}");
    }
}

#[test]
fn virtual_placement_is_not_drawn_at_the_cursor() {
    let mut t = T::new(20, 5);
    t.feed(b"ab");
    t.feed(&apc("a=T,U=1,i=7,c=4,r=2,f=100", &png(40, 40, false)));
    assert_eq!(t.replies.take(), [ok(7)]);
    assert_eq!(t.cursor(), (0, 2));
    assert!(t.draws().is_empty());
    let g = t.term.graphics();
    assert_eq!((g.placement_count(), g.virtual_count()), (0, 1));
    // `a=p,U=1` makes one too, also with `C=0` and without moving.
    t.feed(&apc("a=p,U=1,i=7,p=3,c=2,r=1", &[]));
    assert_eq!(t.replies.take(), ["\x1b_Gi=7,p=3;OK\x1b\\".to_string()]);
    assert_eq!(t.cursor(), (0, 2));
    assert_eq!(t.term.graphics().virtual_count(), 2);
    // Repeating it replaces the placement instead of adding one.
    t.feed(&apc("a=p,U=1,i=7,p=3,c=2,r=1,q=1", &[]));
    assert_eq!(t.term.graphics().virtual_count(), 2);
    // On an image that does not exist: nothing, and quietly with q=2.
    t.feed(&apc("a=p,U=1,q=2,i=4294967295", &[]));
    assert!(t.replies.take().is_empty());
    assert_eq!(t.term.graphics().virtual_count(), 2);
    assert!(t.draws().is_empty());
}

#[test]
fn placeholders_with_palette_ids_and_inferred_positions() {
    let mut t = T::new(20, 5);
    t.feed(&apc("a=T,U=1,q=2,i=42,c=3,r=2,f=100", &png(30, 40, false)));
    // The protocol's example: only the first column has a row diacritic.
    let text = format!("\x1b[38;5;42m{}{}{}\r\n{}{}{}\x1b[39m", ph(&[0]), ph(&[]), ph(&[]), ph(&[1]), ph(&[]), ph(&[]));
    t.feed(text.as_bytes());
    let draws = t.draws();
    // Cells 10x20: a 30x40 box holds the 30x40 image exactly.
    assert_eq!(covered(&draws), rect(0, 0, 2, 3));
    assert_tiles(&draws, 30.0, 40.0, 2);
}

#[test]
fn image_id_high_byte_comes_from_the_third_diacritic() {
    let mut t = T::new(20, 5);
    let id = 42 + (2 << 24);
    t.feed(&apc(&format!("a=T,U=1,q=2,i={id},c=2,r=1,f=100"), &png(20, 20, false)));
    // Truecolour 0x00002A is 42 too.
    t.feed(format!("\x1b[38;2;0;0;42m{}{}", ph(&[0, 0, 2]), ph(&[0, 1, 2])).as_bytes());
    assert_eq!(covered(&t.draws()), rect(0, 0, 1, 2));
    assert_eq!(t.draws().len(), 1);
    // Without the byte, or with another one, it is some other image.
    t.feed(format!("\r\n{}{}\r\n{}", ph(&[0, 0]), ph(&[0, 1]), ph(&[0, 0, 3])).as_bytes());
    assert_eq!(covered(&t.draws()), rect(0, 0, 1, 2));
    // The byte carries over to the next cell when it is left out there.
    t.feed(format!("\r\n{}{}", ph(&[0, 0, 2]), ph(&[0, 1])).as_bytes());
    let mut want = rect(0, 0, 1, 2);
    want.extend(rect(3, 0, 1, 2));
    assert_eq!(covered(&t.draws()), want);
}

#[test]
fn underline_colour_selects_the_placement() {
    let mut t = T::new(20, 5);
    t.feed(&apc("a=t,q=2,i=5,f=100", &png(20, 20, false)));
    // Placement 1 is 2x1 cells, placement 2 is 4x2 cells.
    t.feed(&apc("a=p,U=1,q=2,i=5,p=1,c=2,r=1", &[]));
    t.feed(&apc("a=p,U=1,q=2,i=5,p=2,c=4,r=2", &[]));
    let row = |n: usize| (0..n).map(|c| ph(&[0, c as u32])).collect::<String>();
    t.feed(format!("\x1b[38;5;5m\x1b[58;5;1m{}", row(4)).as_bytes());
    // Placement 1 fills its two columns; the other two cells are outside it.
    let draws = t.draws();
    assert_eq!(covered(&draws), rect(0, 0, 1, 2));
    assert_eq!(draws[0].src, [0.0, 0.0, 20.0, 20.0]);
    // Placement 2 (truecolour underline 0x000002): the 20x20 image fills
    // its 40x40 pixels, so its first row shows the top half of the image.
    t.feed(format!("\r\n\x1b[58;2;0;0;2m{}", row(4)).as_bytes());
    let draws = t.draws();
    let d = draws.iter().find(|d| d.dst[1] >= 1.0).unwrap();
    assert_eq!(d.dst, [0.0, 1.0, 4.0, 1.0]);
    assert_eq!(d.src, [0.0, 0.0, 20.0, 10.0]);
    // A box wider than the image leaves margins without draws: 4x1 cells
    // (40x20 pixels) hold the image at its own size in the middle two.
    t.feed(&apc("a=p,U=1,q=2,i=5,p=3,c=4,r=1", &[]));
    t.feed(format!("\r\n\x1b[58;5;3m{}", row(4)).as_bytes());
    let draws = t.draws();
    let d = draws.iter().find(|d| d.dst[1] >= 2.0).unwrap();
    assert_eq!(d.dst, [1.0, 2.0, 2.0, 1.0]);
    assert_eq!(d.src, [0.0, 0.0, 20.0, 20.0]);
    // A placement id that does not exist shows nothing.
    t.feed(format!("\r\n\x1b[58;5;9m{}", row(4)).as_bytes());
    assert_eq!(t.draws().len(), 3);
}

#[test]
fn placeholders_follow_the_image_and_its_deletion() {
    let mut t = T::new(20, 5);
    // Text first, image later: the draw appears once the image does.
    t.feed(format!("\x1b[38;5;9m{}{}", ph(&[0, 0]), ph(&[0, 1])).as_bytes());
    assert!(t.draws().is_empty());
    t.feed(&apc("a=T,U=1,q=2,i=9,c=2,r=1,f=100", &png(20, 20, false)));
    assert_eq!(covered(&t.draws()), rect(0, 0, 1, 2));
    // Deletes by position never touch virtual placements.
    for d in ["a", "A", "c", "p,x=1,y=1", "x,x=1", "y,y=1", "z,z=0"] {
        t.feed(&apc(&format!("a=d,q=2,d={d}"), &[]));
    }
    assert_eq!(covered(&t.draws()), rect(0, 0, 1, 2));
    // Clearing the screen erases the cells, not the placement.
    t.feed(b"\x1b[2J");
    assert!(t.draws().is_empty());
    assert_eq!(t.term.graphics().virtual_count(), 1);
    t.feed(format!("\x1b[H{}{}", ph(&[0, 0]), ph(&[0, 1])).as_bytes());
    assert_eq!(t.draws().len(), 1);
    // Deleting the image takes the placement: the cells remain, undrawn.
    t.feed(&apc("a=d,q=2,d=I,i=9", &[]));
    assert!(t.draws().is_empty());
    let g = t.term.graphics();
    assert_eq!((g.image_count(), g.virtual_count()), (0, 0));
    assert_eq!(t.term.grid()[Line(0)][Column(0)].c, PLACEHOLDER);
    // So do deletes by placement id, number and id range.
    t.feed(&apc("a=T,U=1,q=2,i=9,p=4,f=100", &png(20, 20, false)));
    t.feed(&apc("a=d,q=2,d=i,i=9,p=5", &[]));
    assert_eq!(t.term.graphics().virtual_count(), 1);
    t.feed(&apc("a=d,q=2,d=i,i=9,p=4", &[]));
    assert_eq!(t.term.graphics().virtual_count(), 0);
    t.feed(&apc("a=T,U=1,q=2,i=9,I=3,f=100", &png(20, 20, false)));
    t.feed(&apc("a=d,q=2,d=N,I=3", &[]));
    assert_eq!(t.term.graphics().image_count(), 0);
    t.feed(&apc("a=T,U=1,q=2,i=9,f=100", &png(20, 20, false)));
    t.feed(&apc("a=d,q=2,d=R,x=1,y=10", &[]));
    assert_eq!(t.term.graphics().image_count(), 0);
}

#[test]
fn placeholders_scroll_with_the_text() {
    let mut t = T::new(10, 4);
    t.feed(&apc("a=T,U=1,q=2,i=3,c=1,r=1,f=100", &png(10, 20, false)));
    t.feed(format!("\x1b[38;5;3m{}\x1b[39m\r\n\n\n\n", ph(&[0, 0])).as_bytes());
    assert!(t.draws().is_empty());
    // Scrolled into history; back in view when the display scrolls up.
    t.term.scroll_display(alacritty_terminal::grid::Scroll::Delta(1));
    assert_eq!(covered(&t.draws()), rect(0, 0, 1, 1));
    t.term.scroll_display(alacritty_terminal::grid::Scroll::Bottom);
    t.feed(b"\x1b[3J\x1b[H\x1b[38;5;3m\r\n");
    t.feed(ph(&[0, 0]).as_bytes());
    assert_eq!(covered(&t.draws()), rect(1, 0, 1, 1));
}

#[test]
fn hostile_placeholders_never_panic() {
    let mut t = T::new(400, 6);
    // Huge boxes are bounded (to 1000x1000 cells, where the 4x4 image is
    // centred, rows 250..750 at these cell sizes).
    t.feed(&apc("a=T,U=1,q=2,i=1,c=4294967295,r=4294967295,f=100", &png(4, 4, false)));
    // Rows and columns past the end of the diacritics table (by inference),
    // and an id byte that does not fit in 32 bits.
    let long: String = std::iter::once(ph(&[296, 296])).chain((0..399).map(|_| ph(&[]))).collect();
    t.feed(format!("\x1b[38;5;1m{long}\r\n{}{}\r\n", ph(&[0, 0, 296]), ph(&[0, 1, 255])).as_bytes());
    // Id 0 (default colours) and ids with no image.
    t.feed(format!("\x1b[39m{}\x1b[38;5;200m{}\r\n", ph(&[0, 0]), ph(&[0, 0])).as_bytes());
    // Marks that are not diacritics of the table, and stray marks.
    t.feed(format!("\x1b[38;5;1m{}\u{0300}\u{0305}\u{0305}{}", PLACEHOLDER, ph(&[0, 1, 0, 0, 0, 0])).as_bytes());
    let draws = t.draws();
    for d in &draws {
        assert!(d.dst.iter().chain(&d.src).all(|v| v.is_finite()), "{d:?}");
        assert!(d.dst[0] >= 0.0 && d.dst[0] + d.dst[2] <= 400.0 + 1e-3, "{d:?}");
    }
    // Only the first row shows anything, all 400 cells of it in one draw;
    // the others are in the margin above the image or name no image.
    assert_eq!(covered(&draws), rect(0, 0, 1, 400));
    assert_eq!(draws.len(), 1);

    // Many virtual placements stay bounded.
    for p in 1..5000 {
        t.feed(&apc(&format!("a=p,U=1,q=2,i=1,p={p}"), &[]));
    }
    assert!(t.term.graphics().virtual_count() <= 4096);
    // Without any virtual placement, nothing is searched or drawn.
    t.feed(&apc("a=d,q=2,d=I,i=1", &[]));
    assert!(!t.term.graphics().has_virtual());
    assert!(t.draws().is_empty());
}
