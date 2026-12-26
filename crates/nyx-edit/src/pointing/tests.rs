//! What the editor tells of its screen, held against the screen itself, and
//! what it gives out and follows of its text.

use std::ops::Range;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use nyx_vt::{Config, Flags, Terminal};

use super::*;
use crate::doc::Doc;
use crate::editor::{Options, Sel};
use crate::input::{Code, Event, Key, Mods};
use crate::view::Screen;

const SPACER: Flags = Flags(Flags::WIDE_SPACER.0 | Flags::LEADING_SPACER.0);
const MOST: Most = Most { lines: 60, chars: 6000 };

/// An editor on a screen of a terminal, and what it tells of it. The file is
/// in a directory of its own.
struct Desk {
    ed: Editor,
    screen: Screen,
    term: Terminal,
    teller: Teller,
    file: PathBuf,
}

impl Desk {
    fn new(name: &str, text: &str, wrap: bool) -> Desk {
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("nyx-edit-pointing-{}-{count}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        let mut ed = Editor::new(Doc::open(&file).unwrap(), Options { wrap: Some(wrap), ..Options::default() });
        ed.resize(40, 10);
        let mut term = Terminal::new(40, 10, Config::default());
        term.advance(b"\x1b[?1049h\x1b[?5522h");
        Desk { ed, screen: Screen::new(String::new()), term, teller: Teller::new(), file: std::fs::canonicalize(file).unwrap() }
    }

    /// Draws, and what is told of it.
    fn view(&mut self) -> View {
        let mut out = Vec::new();
        self.screen.draw(&mut self.ed, &mut out);
        self.teller.tell(&self.ed, &mut out);
        self.term.advance(&out);
        View::parse(self.term.editor_view().unwrap()).unwrap()
    }

    fn row(&self, y: usize) -> String {
        self.term.viewport_row(y).cells().iter().filter(|c| !c.flags.intersects(SPACER)).map(|c| c.ch).collect()
    }

    /// What shows on the cells of `part`, row by row.
    fn shown(&self, part: &Part) -> Vec<String> {
        let Some(Cells { start, end }) = part.cells else {
            return Vec::new();
        };
        let rows = start.0..=end.0;
        rows.map(|y| {
            let (from, to) = (if y == start.0 { start.1 } else { self.ed.gutter() }, if y == end.0 { end.1 } else { 40 });
            let cells = self.term.viewport_row(y).cells()[from..to].iter();
            cells.filter(|c| !c.flags.intersects(SPACER)).map(|c| c.ch).collect::<String>().trim_end().to_string()
        })
        .collect()
    }

    fn take(&mut self, what: What) -> Got {
        self.take_most(what, MOST)
    }

    fn take_most(&mut self, what: What, most: Most) -> Got {
        let seq = self.teller.seq + 1;
        let ask = Take { rev: self.ed.version, what, most };
        let got = pins::take(&mut self.ed, &ask, seq);
        self.teller.last = None;
        got
    }

    fn taken(&mut self, what: What) -> Taken {
        match self.take(what) {
            Got::Taken(taken) => taken,
            other => panic!("{other:?}"),
        }
    }

    /// Puts `text` in place of `chars`, as typing over a selection does.
    fn edit(&mut self, chars: Range<usize>, text: &str) {
        self.ed.sel = Sel { anchor: chars.start, head: chars.end };
        let event = if text.is_empty() { Event::Key(Key::plain(Code::Backspace)) } else { Event::Paste(text.into()) };
        self.ed.handle(event, std::time::Instant::now());
    }

    /// The first pin, as it is told now, with the text it is on.
    fn pin(&mut self) -> Option<((usize, usize), String)> {
        let (_, part) = self.view().pins.first()?.clone();
        Some((part.lines, self.ed.rope().slice(part.chars).to_string()))
    }
}



impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.file.parent().unwrap());
    }
}

/// The number each row has before its text is the line that is told for it.
fn matches_the_numbers(desk: &mut Desk) {
    let view = desk.view();
    assert_eq!(view.size, (40, 10));
    let mut line = view.top;
    for y in 1..=desk.ed.text_rows() {
        let row = desk.row(y);
        let number = row[..view.gutter].trim().parse::<usize>().ok();
        match (view.line_at(y), number) {
            (Some(at), Some(number)) => {
                assert_eq!(at + 1, number, "row {y}: {row:?}");
                line = at;
            }
            // The rest of a line that wraps, or of one that began above.
            (Some(at), None) => assert_eq!(at, line, "row {y}: {row:?}"),
            (None, _) => assert_eq!(row.trim(), "", "row {y}"),
        }
        if let Some(at) = view.line_at(y) {
            assert!(view.rows_of(at).contains(&y), "row {y}");
        }
    }
    assert_eq!((view.line_at(0), view.line_at(9)), (None, None), "the title and the status are no text");
}

#[test]
fn every_row_is_told_with_the_line_it_shows() {
    let long = "word ".repeat(20);
    let text: String = (0..30).map(|n| if n % 3 == 1 { format!("{n} {long}\n") } else { format!("{n}\n") }).collect();
    for wrap in [false, true] {
        let mut desk = Desk::new("rows.txt", &text, wrap);
        for top in 0..12 {
            desk.ed.top = top;
            matches_the_numbers(&mut desk);
        }
        // In the middle of a line that wraps, and past the last line.
        if wrap {
            (desk.ed.top, desk.ed.top_row) = (4, 2);
            matches_the_numbers(&mut desk);
            assert_eq!(desk.view().above, 2);
        }
        (desk.ed.top, desk.ed.top_row) = (28, 0);
        matches_the_numbers(&mut desk);
    }
}

#[test]
fn what_is_told_is_read_as_it_was() {
    let mut desk = Desk::new("told.txt", &"some words here\n".repeat(20), true);
    desk.taken(What::Line(3));
    desk.taken(What::Line(19));
    desk.ed.sel = Sel { anchor: 5, head: 40 };
    let view = desk.view();
    assert_eq!((view.pins.len(), view.selection.as_ref().map(|s| s.lines)), (2, Some((0, 2))));
    assert_eq!(view.pins[1].1.cells, None, "it is below what is in view");
    let told = view.encode();
    assert_eq!(View::parse(&told), Some(view));
    // The numbers of the lines, and no word of them.
    assert!(!told.contains("some") && !told.contains("words"));
    for wrong in ["", "2 k 1 1 40x10 6 0 0+0:1 -", "1 k 1 1 40x10 6 0 0+0:1*99999999 -", "1 k 1 1 40x10 6 0 0+0:0 -", "1 k 1 1", "1 k 1 1 40x10 6 0 0+0:1 - 1=2"] {
        assert_eq!(View::parse(wrong), None, "{wrong}");
    }
}

#[test]
fn a_view_is_told_in_its_frame_and_only_when_it_is_another() {
    let mut desk = Desk::new("frame.txt", "one\ntwo\n", false);
    let mut out = Vec::new();
    desk.screen.draw(&mut desk.ed, &mut out);
    desk.teller.tell(&desk.ed, &mut out);
    let told = String::from_utf8(out.clone()).unwrap();
    assert!(told.starts_with("\x1b[?2026h") && told.ends_with("\x07\x1b[?2026l"), "{told:?}");
    out.clear();
    desk.screen.draw(&mut desk.ed, &mut out);
    desk.teller.tell(&desk.ed, &mut out);
    assert!(out.is_empty());
}

#[test]
fn a_part_is_where_its_text_shows() {
    let long: String = (0..12).map(|n| format!("word{n} ")).collect();
    // Wrapped: the line is taken whole from any of its rows.
    let mut desk = Desk::new("part.txt", &format!("first\n{long}\nlast\n"), true);
    let taken = desk.taken(What::Line(1));
    assert_eq!((taken.text.as_str(), taken.lines, taken.cut), (long.as_str(), (1, 1), false));
    let view = desk.view();
    let rows = desk.shown(&view.pins[0].1);
    assert!(rows.len() > 1, "{rows:?}");
    assert_eq!(rows.join(" ").split_whitespace().collect::<Vec<_>>(), long.split_whitespace().collect::<Vec<_>>());
    // The first rows of it above the window.
    (desk.ed.top, desk.ed.top_row) = (1, 1);
    let view = desk.view();
    assert_eq!(desk.shown(&view.pins[0].1), rows[1..]);

    // Sideways: what shows of it is outlined, and all of it is taken.
    let mut desk = Desk::new("part.txt", &format!("first\n{long}\nlast\n"), false);
    desk.ed.left = 20;
    assert_eq!(desk.taken(What::Line(1)).text, long);
    let view = desk.view();
    assert_eq!(desk.shown(&view.pins[0].1), [long[20..20 + 34].trim_end()]);
    // A line that ends before what is in view shows nowhere.
    desk.taken(What::Line(0));
    let part = desk.view().pins[1].1.clone();
    assert_eq!(desk.shown(&part).concat(), "");
}

#[test]
fn wide_letters_marks_and_tabs_are_where_they_show_and_taken_as_they_are() {
    let text = "Tiếng Việt có dấu\n\t日本語 = 1;\nca\u{301}fe\u{301}\n";
    let mut desk = Desk::new("wide.txt", text, false);
    for (line, whole) in text.lines().enumerate() {
        let taken = desk.taken(What::Line(line));
        assert_eq!(taken.text, whole);
        let view = desk.view();
        let part = &view.pins[line].1;
        // The marks are of the cell before them, and a tab is blank cells.
        let plain = whole.replace('\t', "    ").replace('\u{301}', "");
        assert_eq!(desk.shown(part), [plain]);
    }
    // Some of a line: from the first wide letter to the last.
    let start = text.chars().position(|c| c == '日').unwrap();
    let taken = desk.taken(What::Chars { chars: start..start + 3, near: 1 });
    assert_eq!((taken.text.as_str(), taken.lines), ("日本語", (1, 1)));
    let view = desk.view();
    assert_eq!(desk.shown(&view.pins[3].1), ["日本語"]);
}

#[test]
fn a_selection_is_taken_with_the_lines_it_has_something_of() {
    let mut desk = Desk::new("selected.txt", "one\ntwo\nthree\nfour\n", false);
    // To the start of a line: nothing of that line is in it.
    let taken = desk.taken(What::Chars { chars: 5..14, near: 2 });
    assert_eq!((taken.text.as_str(), taken.lines, taken.cut), ("wo\nthree", (1, 2), false));
    assert_eq!(desk.take(What::Chars { chars: 3..4, near: 0 }), Got::Nothing, "a line break alone is no text");
    assert_eq!(desk.take(What::Chars { chars: 5..500, near: 0 }), Got::Nothing);
    assert_eq!(desk.take(What::Line(4)), Got::Nothing, "the empty line at the end");
    assert_eq!(desk.take(What::Line(5)), Got::Nothing);
}

#[test]
fn of_too_much_the_lines_around_the_pointer_are_given_out() {
    let text: String = (1..=100).map(|n| format!("line {n}\n")).collect();
    let mut desk = Desk::new("much.txt", &text, false);
    let all = 0..text.chars().count();
    let Got::Taken(taken) = desk.take_most(What::Chars { chars: all.clone(), near: 49 }, Most { lines: 5, chars: 6000 }) else {
        panic!("there is text");
    };
    assert_eq!((taken.lines, taken.cut), ((47, 51), true));
    assert_eq!(taken.text, "line 48\nline 49\nline 50\nline 51\nline 52");
    // By characters, whole lines.
    let Got::Taken(taken) = desk.take_most(What::Chars { chars: all, near: 0 }, Most { lines: 60, chars: 19 }) else {
        panic!("there is text");
    };
    assert_eq!((taken.lines, taken.text.as_str()), ((0, 1), "line 1\nline 2"));
    // Of one line that is too long, its start.
    let mut desk = Desk::new("much.txt", &"x".repeat(300), true);
    let Got::Taken(taken) = desk.take_most(What::Line(0), Most { lines: 60, chars: 20 }) else {
        panic!("there is text");
    };
    assert_eq!((taken.text.len(), taken.cut), (20, true));
}

#[test]
fn unsaved_text_is_given_out_as_it_is_in_the_editor() {
    let mut desk = Desk::new("unsaved.txt", "one\ntwo\n", false);
    let view = desk.view();
    assert!(!view.unsaved);
    desk.edit(4..7, "zwei");
    let taken = desk.taken(What::Line(1));
    assert_eq!((taken.text.as_str(), taken.unsaved), ("zwei", true));
    assert_eq!(taken.file, desk.file);
    let now = desk.view();
    assert!(now.unsaved && now.rev > view.rev);
    // What was asked about the text before is not answered with this one.
    let ask = Take { rev: view.rev, what: What::Line(1), most: MOST };
    assert_eq!(pins::take(&mut desk.ed, &ask, 9), Got::Moved);
}

#[test]
fn a_pin_follows_its_lines_until_one_of_them_is_changed() {
    let text = "one\ntwo\nthree\nfour\nfive\n";
    let three = Some(((2, 2), "three".to_string()));
    let moved = |by: usize| Some(((2 + by, 2 + by), "three".to_string()));
    // Chars taken out, what is put there, and where the pin is after it.
    let cases = [
        (0..3, "ONE", three.clone()),
        (0..0, "a\nb\n", moved(2)),
        (4..7, "2\n2\n2", moved(2)),
        (0..4, "", Some(((1, 1), "three".into()))),
        // At its first char: a line before it, or more of it.
        (8..8, "new\n", moved(1)),
        (8..8, "new", None),
        // The break before it: it is a line no more.
        (7..8, "", None),
        // In it, and all of it.
        (10..10, "x", None),
        (8..13, "THREE", None),
        (8..14, "", None),
        // At its end: a line after it, or more of it.
        (13..13, "\nnew", three.clone()),
        (13..13, "!", None),
        (13..14, "", None),
        (14..18, "vier", three.clone()),
        (14..24, "", three.clone()),
    ];
    for (chars, put, after) in cases {
        let mut desk = Desk::new("pins.txt", text, false);
        desk.taken(What::Line(2));
        assert_eq!(desk.pin(), three);
        desk.edit(chars.clone(), put);
        assert_eq!(desk.pin(), after, "{chars:?} -> {put:?}");
        // Taken back, the text is there again. A pin that was gone is not.
        desk.ed.handle(Event::Key(Key::new(Code::Char('z'), Mods::CMD)), std::time::Instant::now());
        assert_eq!(desk.ed.rope().to_string(), text, "{chars:?} -> {put:?}");
        assert_eq!(desk.pin(), after.and(three.clone()), "{chars:?} -> {put:?} and back");
    }
}

/// Another program writes `text` in the file, and the editor sees it: once
/// the file is as it was for a while.
fn written(desk: &mut Desk, text: &str) {
    std::fs::write(&desk.file, text).unwrap();
    let start = std::time::Instant::now();
    while desk.ed.rope() != text {
        assert!(start.elapsed() < PATIENCE, "it was not read again");
        desk.ed.check_disk();
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_file_read_again_keeps_the_pins_of_what_is_the_same() {
    let mut desk = Desk::new("again.txt", "one\ntwo\nthree\n", false);
    desk.taken(What::Line(2));
    written(&mut desk, "zero\none\n2\nthree\n");
    assert_eq!(desk.pin(), Some(((3, 3), "three".into())));
    written(&mut desk, "something else entirely\n");
    assert_eq!(desk.pin(), None);
}

#[test]
fn the_lines_of_a_review_are_told_while_they_are_marked() {
    use crate::reviewed::{Reviewed, Show, digest};
    let mut desk = Desk::new("reviewed.txt", "one\ntwo\nthree\nfour\n", false);
    let taken = desk.taken(What::Line(0));
    assert_eq!(desk.view().mark(), None);
    let asked = |start, end, text: &str| Show::Lines(Reviewed { start, end, digest: digest(text.lines()) });
    desk.ed.show(asked(2, 3, "two\nthree"));
    let view = desk.view();
    let mark = view.mark().unwrap();
    assert_eq!((mark.lines, desk.shown(mark)), ((1, 2), vec!["two".into(), "three".into()]));
    assert_eq!(view.pins.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [MARK, taken.pin], "what was given out has its number still");
    // Unsaved text over it moves it, and a change of it ends it.
    desk.edit(0..0, "new\n");
    assert_eq!(desk.view().mark().map(|mark| mark.lines), Some((2, 3)));
    desk.edit(9..9, "!");
    assert_eq!(desk.view().mark(), None);
    // Lines that say something else are not marked at all.
    desk.ed.show(asked(2, 2, "two"));
    assert_eq!(desk.view().mark(), None);
}

#[test]
fn only_so_many_pins_are_followed() {
    let mut desk = Desk::new("many.txt", "one\n", false);
    let pins: Vec<u64> = (0..20).map(|_| desk.taken(What::Line(0)).pin).collect();
    assert_eq!(desk.view().pins.iter().map(|(id, _)| *id).collect::<Vec<_>>(), pins[4..]);
    // All that can be told of them goes in what a terminal takes.
    assert!(desk.view().encode().len() < nyx_vt::USER_VAR_VALUE_MAX);
}

/// Asks at the door on another thread, as NyX does, while the editor serves.
fn ask<T: Send + 'static>(desk: &mut Desk, ask: impl FnOnce(Door) -> T + Send + 'static) -> T {
    let door = Door::parse(&desk.teller.door().unwrap()).unwrap();
    let asking = std::thread::spawn(move || ask(door));
    while !asking.is_finished() {
        desk.teller.serve(&mut desk.ed);
        std::thread::sleep(Duration::from_millis(1));
    }
    desk.teller.serve(&mut desk.ed);
    asking.join().unwrap()
}

/// The door of `door`, for who does not know the key.
fn stranger(mut door: Door) -> Door {
    door.key = "0".repeat(16);
    door
}

const PATIENCE: Duration = Duration::from_secs(5);

#[test]
fn the_door_answers_who_knows_the_key() {
    let text = "Tiếng Việt\n\"two\"\n";
    let mut desk = Desk::new("door.txt", text, false);
    let view = desk.view();
    let line = |rev, line| Take { rev, what: What::Line(line), most: MOST };
    let first = line(view.rev, 0);
    let (got, pid) = ask(&mut desk, move |door| door.take(&first, PATIENCE)).unwrap();
    let Got::Taken(taken) = got else { panic!("{got:?}") };
    assert_eq!((taken.text.as_str(), taken.file.as_path(), pid), ("Tiếng Việt", desk.file.as_path(), std::process::id() as i32));
    assert!(!format!("{taken:?}").contains("Việt"), "its text is in no log");
    // It is told of in the frame that was promised.
    let view = desk.view();
    assert_eq!((view.seq, view.pins[0].0), (taken.seq, taken.pin));
    // An older state, and what is not there.
    let (old, none) = (line(view.rev + 1, 0), line(view.rev, 7));
    assert_eq!(ask(&mut desk, move |door| door.take(&old, PATIENCE)).unwrap().0, Got::Moved);
    assert_eq!(ask(&mut desk, move |door| door.take(&none, PATIENCE)).unwrap().0, Got::Nothing);
    // Without the key there is no answer at all.
    let wrong = line(view.rev, 0);
    assert!(ask(&mut desk, move |door| stranger(door).take(&wrong, PATIENCE)).is_err());
    assert!(ask(&mut desk, move |door| stranger(door).drop_pin(1, PATIENCE)).is_ok());
    assert_eq!(desk.view().pins.len(), 1);
    ask(&mut desk, move |door| door.drop_pin(1, PATIENCE)).unwrap();
    assert_eq!(desk.view().pins, []);
}

#[test]
fn nobody_else_can_come_to_the_door_and_it_goes_with_the_editor() {
    let desk = Desk::new("private.txt", "one\n", false);
    let told = desk.teller.door().unwrap();
    let socket = PathBuf::from(told.split_once(' ').unwrap().1);
    let dir = socket.parent().unwrap().to_path_buf();
    assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(socket.exists());
    drop(desk);
    assert!(!dir.exists());
    // Where the path would be too long for a socket, no door is made.
    let deep = std::env::temp_dir().join(format!("nyx-edit-{}-{}", std::process::id(), "x".repeat(90)));
    std::fs::create_dir_all(&deep).unwrap();
    assert!(door::Listener::open_in(&deep, "k").is_err());
    assert_eq!(std::fs::read_dir(&deep).unwrap().count(), 0);
    std::fs::remove_dir(&deep).unwrap();
}

#[test]
fn a_door_is_read_only_as_it_is_told() {
    for wrong in ["", "0123456789abcdef", "0123456789abcdef relative/ask", "short /tmp/ask", "0123456789abcdeg /tmp/ask"] {
        assert_eq!(Door::parse(wrong), None, "{wrong}");
    }
    assert!(Door::parse("0123456789abcdef /tmp/ask").is_some());
}
