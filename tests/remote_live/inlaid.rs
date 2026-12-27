//! The pictures in a terminal: one of each kind that NyX draws, as a phone gets it.

use nyx_remote::{Mime, Picture, TermPicture};

use super::*;

const WAIT: Duration = Duration::from_secs(5);
/// How large the picture is, and the cells it is given.
const SIZE: (u32, u32) = (320, 200);
const BOX: (u32, u32) = (16, 5);
const RED: [u8; 3] = [214, 64, 69];

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let sign = |three: &[u8], at: usize| {
        let all = (0..3).fold(0, |all, at| all << 8 | usize::from(*three.get(at).unwrap_or(&0)));
        if at <= three.len() { char::from(SIGNS[all >> (18 - 6 * at) & 63]) } else { '=' }
    };
    bytes.chunks(3).flat_map(|three| (0..4).map(move |at| sign(three, at))).collect()
}

/// All of one colour.
fn plain() -> Vec<u8> {
    RED.repeat((SIZE.0 * SIZE.1) as usize)
}

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut file = png::Encoder::new(&mut bytes, SIZE.0, SIZE.1);
    file.set_color(png::ColorType::Rgb);
    file.write_header().unwrap().write_image_data(&plain()).unwrap();
    bytes
}

/// The same picture in a file of another kind, which macOS writes.
fn as_a(kind: &str) -> Vec<u8> {
    let (from, to) = (home("inlaid.png"), home(&format!("inlaid.{kind}")));
    std::fs::write(&from, png()).unwrap();
    let made = Command::new("sips").args(["-s", "format", kind]).arg(from).arg("--out").arg(&to).stdout(Stdio::null()).status();
    assert!(made.unwrap().success());
    std::fs::read(to).unwrap()
}

/// A command of kitty's protocol, in pieces of the size that it allows.
fn kitty(keys: &str, bytes: &[u8]) -> String {
    let data = base64(bytes);
    let pieces: Vec<&str> = data.as_bytes().chunks(4096).map(|piece| std::str::from_utf8(piece).unwrap()).collect();
    let piece = |(at, piece): (usize, &&str)| format!("\x1b_G{},m={};{piece}\x1b\\", if at == 0 { keys } else { "q=2" }, u8::from(at + 1 < pieces.len()));
    pieces.iter().enumerate().map(piece).collect()
}

fn iterm(bytes: &[u8]) -> String {
    format!("\x1b]1337;File=inline=1;width={};height={};preserveAspectRatio=0:{}\x07", BOX.0, BOX.1, base64(bytes))
}

/// The cells that show image 9, as Claude Code writes them, with a line around.
fn in_cells() -> String {
    // The first marks of kitty's table.
    const MARKS: [char; 16] = [
        '\u{305}', '\u{30D}', '\u{30E}', '\u{310}', '\u{312}', '\u{33D}', '\u{33E}', '\u{33F}', '\u{346}', '\u{34A}', '\u{34B}', '\u{34C}', '\u{350}', '\u{351}', '\u{352}', '\u{357}',
    ];
    let row = |row: u32| MARKS.iter().map(|col| format!("\u{10EEEE}{}{col}", MARKS[row as usize])).collect::<String>();
    let line = "─".repeat(BOX.0 as usize);
    let rows: String = (0..BOX.1).map(|at| format!("│\x1b[38;5;9m{}\x1b[39m│\r\n", row(at))).collect();
    format!("╭{line}╮\r\n{rows}╰{line}╯")
}

/// The colour in the middle of a picture.
fn middle(picture: &Picture) -> [u8; 3] {
    let file = home("inlaid.got");
    std::fs::write(&file, &picture.data).unwrap();
    let to = home("inlaid.got.png");
    assert!(Command::new("sips").args(["-s", "format", "png"]).arg(file).arg("--out").arg(&to).stdout(Stdio::null()).status().unwrap().success());
    let mut reader = png::Decoder::new(BufReader::new(std::fs::File::open(to).unwrap())).read_info().unwrap();
    let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut bytes).unwrap();
    let at = info.line_size * (info.height as usize / 2) + info.color_type.samples() * (info.width as usize / 2);
    bytes[at..at + 3].try_into().unwrap()
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_phone_gets_the_pictures_of_every_kind_that_a_terminal_draws() {
    let (addr, paired) = paired("Picture phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    assert!(session.welcome().features.iter().any(|name| name == feature::TERM_PICTURES));
    session.term_open(id, WAIT).unwrap();
    let show = |what: &str, bytes: &str| {
        std::fs::write(home("inlaid.txt"), bytes).unwrap();
        session.term_type(id, &format!("clear; cat ~/inlaid.txt; echo; echo {what}\r"), WAIT).unwrap();
        // The word is there before a large picture is.
        screen(&session, id, what, |screen| screen.lines.iter().any(|line| text(line) == what) && (what == "sixel" || !screen.pictures.is_empty()))
    };
    let (cells, boxed) = (format!("c={},r={}", BOX.0, BOX.1), format!("s={},v={}", SIZE.0, SIZE.1));
    let clear: Vec<u8> = plain().chunks(3).flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255]).collect();
    std::fs::write(home("inlaid.png"), png()).unwrap();
    let path = home("inlaid.png");
    let kinds = [
        ("kitty-png", kitty(&format!("a=T,q=2,f=100,{cells}"), &png())),
        ("kitty-rgb", kitty(&format!("a=T,q=2,f=24,{boxed},{cells}"), &plain())),
        ("kitty-rgba", kitty(&format!("a=T,q=2,f=32,{boxed},{cells}"), &clear)),
        ("kitty-file", kitty(&format!("a=T,q=2,f=100,t=f,{cells}"), path.to_str().unwrap().as_bytes())),
        ("kitty-cells", kitty(&format!("a=T,U=1,i=9,q=2,f=100,{cells}"), &png()) + &in_cells()),
        ("iterm-png", iterm(&png())),
        ("iterm-jpeg", iterm(&as_a("jpeg"))),
        ("iterm-gif", iterm(&as_a("gif"))),
    ];
    let mut ids = Vec::new();
    for (what, bytes) in &kinds {
        let shown = show(what, bytes);
        println!("{what}: {:?}", shown.pictures);
        let [one] = &shown.pictures[..] else { panic!("{what}: {:?}", shown.pictures) };
        assert_eq!(((one.cols, one.rows), (one.width, one.height), &one.clip), (BOX, SIZE, &None), "{what}");
        // The word is in the line below its box, and the box in its frame.
        let word = shown.lines.iter().position(|line| text(line) == *what).unwrap() as i32;
        let framed = i32::from(*what == "kitty-cells");
        assert_eq!((one.col, one.row + BOX.1 as i32 + framed), (framed, word), "{what}");
        let got = session.term_picture(id, &one.id, 160, WAIT).unwrap();
        assert_eq!((got.width, got.height), (160, 100), "{what}");
        assert!(matches!(got.mime, Mime::Png | Mime::Jpeg));
        let color = middle(&got);
        assert!(color.iter().zip(RED).all(|(is, wanted)| is.abs_diff(wanted) < 12), "{what}: {color:?}");
        ids.push(one.id.clone());
    }
    // The same pixels have the same name, however they came.
    assert!(ids[..6].iter().all(|id| *id == ids[0]), "{ids:?}");
    // NyX draws no sixel, so there is none to tell of.
    assert_eq!(show("sixel", "\x1bPq#0;2;80;0;0#0~~~~~~\x1b\\").pictures, []);

    // It goes up with its line, and is in the history then.
    let before = show("up", &kinds[0].1);
    let line = |first: u64, one: &TermPicture| first as i64 + i64::from(one.row);
    let at = line(before.top, &before.pictures[0]);
    session.term_type(id, "seq 1 200\r", WAIT).unwrap();
    let after = screen(&session, id, "200", |screen| screen.lines.iter().any(|line| text(line) == "200"));
    assert_eq!(after.pictures, []);
    let page = session.term_history(id, at as u64 + 3, 50, WAIT).unwrap();
    assert_eq!(page.pictures.iter().map(|one| line(page.first, one)).collect::<Vec<_>>(), [at]);
    assert_eq!(page.pictures[0].id, ids[0]);
    assert!(session.term_picture(id, &ids[0], 8192, WAIT).is_ok_and(|got| (got.width, got.height) == SIZE));

    // The other screen has none of it, and what is cleared is forgotten: what has
    // cells of its own once the program deletes it by its number.
    session.term_type(id, "printf '\\e[?1049h\\e[Hother'; sleep 1; printf '\\e[?1049l'\r", WAIT).unwrap();
    screen(&session, id, "the other screen", |screen| screen.lines.first().is_some_and(|line| text(line) == "other") && screen.pictures.is_empty());
    session.term_type(id, "printf '\\e[H\\e[2J\\e[3J\\e_Ga=d,d=A,q=2\\e\\\\\\e_Ga=d,d=I,i=9,q=2\\e\\\\'; echo cleared\r", WAIT).unwrap();
    screen(&session, id, "cleared", |screen| screen.lines.iter().any(|line| text(line) == "cleared") && screen.history_size == 0);
    let gone = session.term_picture(id, &ids[0], 160, WAIT).unwrap_err().to_string();
    assert!(gone.contains("not in the terminal any more"), "{gone}");
    session.request(Request::Forget, WAIT).unwrap().outcome().unwrap();
}
