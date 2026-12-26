//! Pointing at the lines of NyX's editor: the real one, typed at a shell in a
//! terminal of its own, on files of the test. What it says of its screen and
//! what it gives out go the way they go in the app; no window.
//!
//! The editor is this test binary, started again for the test that is ignored
//! otherwise. It gets no `NYX_*` variable: what it would find there is the
//! app the tests are run in.

use std::io::{Read, Write};

use super::super::delivery::tests::*;
use super::*;
use crate::app::pilot_tests::{text, wait};
use crate::pilot::{Next, payload};
use nyx_edit::pointing::{DOOR_VAR, Door, View};

mod diff;
pub(in crate::app::pilot) mod web;
pub(crate) use diff::pictured as pictured_diff;

const PATIENCE: Duration = Duration::from_secs(20);
const SAVE: &[u8] = b"\x1b[115;9u";
const CLOSE: &[u8] = b"\x1b[119;9u";
const UNDO: &[u8] = b"\x1b[122;9u";
/// Cells before the text: the numbers of the lines.
const GUTTER: usize = 6;

// ----- the editor ----------------------------------------------------------------

/// The editor on the file `EDITS`. With `EDITS_HEARD` it is on a terminal
/// inside this one, and all it is sent goes to that file on its way.
#[test]
#[ignore = "the editor of the tests below, which start it in a terminal"]
fn the_editor() {
    let Some(path) = std::env::var_os("EDITS") else {
        return;
    };
    let args = nyx_edit::tty::Args { path: path.into(), line: None, col: None, reviewed: None, opts: Default::default() };
    let Some(heard) = std::env::var_os("EDITS_HEARD") else {
        std::process::exit(nyx_edit::tty::run(args));
    };
    let (mut outer, mut slave, mut size) = (0, 0, unsafe { std::mem::zeroed::<libc::winsize>() });
    unsafe {
        let mut raw = std::mem::zeroed::<libc::termios>();
        libc::tcgetattr(0, &mut raw);
        libc::cfmakeraw(&mut raw);
        libc::tcsetattr(0, libc::TCSANOW, &raw);
        libc::ioctl(0, libc::TIOCGWINSZ, &mut size);
        assert_eq!(libc::openpty(&mut outer, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &mut size), 0);
    }
    // Files, which hold nothing back as the standard output does.
    let file = |fd: i32| unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(libc::dup(fd)) };
    let (mut to, mut from, mut out, mut heard) = (file(outer), file(outer), file(1), std::fs::File::create(heard).unwrap());
    std::thread::spawn(move || {
        let mut buf = [0; 4096];
        while let Ok(n @ 1..) = std::io::stdin().read(&mut buf) {
            heard.write_all(&buf[..n]).unwrap();
            to.write_all(&buf[..n]).unwrap();
        }
    });
    std::thread::spawn(move || std::io::copy(&mut from, &mut out));
    let status = nyx_edit::tty::run_on(slave, slave, args, false);
    // What it said last is on its way.
    std::thread::sleep(Duration::from_millis(200));
    std::process::exit(status);
}

/// How the editor is started.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::app::pilot) enum How {
    Plain,
    /// All that it is sent goes to the file `heard`.
    Heard,
    /// As one that is older than Pilot: it does not say what it shows.
    Silent,
}

impl Desk {
    /// Shells in a repository of their own.
    pub(in crate::app::pilot) fn project(name: &str, shells: usize) -> Desk {
        let desk = Desk::new(name, shells);
        std::fs::create_dir_all(desk.dir.join(".git")).unwrap();
        std::fs::create_dir_all(desk.dir.join("src")).unwrap();
        desk
    }

    /// Edits `file`, which has `text`, in shell `n`, as typed there.
    pub(in crate::app::pilot) fn edit(&mut self, n: usize, file: &str, text: &str, how: How) {
        std::fs::write(self.dir.join(file), text).unwrap();
        let test = format!("{}::the_editor", module_path!().split_once("::").unwrap().1);
        let exe = std::env::current_exe().unwrap();
        let env = match how {
            How::Plain => "TERM_PROGRAM=nyx",
            How::Heard => "TERM_PROGRAM=nyx EDITS_HEARD=heard",
            How::Silent => "TERM_PROGRAM=none",
        };
        // Its recovery copies stay with the test.
        self.run(n, &format!("{env} EDITS='{file}' {}=\"$PWD/kept\" '{}' --exact {test} --ignored --nocapture", nyx_edit::recover::DIR_VAR, exe.display()));
        wait(|| input::editor_mode(self.pane(n).mode()) && crate::app::pilot_tests::text(self.pane(n)).contains("Ln 1, Col 1"));
        if how != How::Silent {
            wait(|| self.view(n).is_some());
        }
        self.hear(n);
    }

    /// Takes what the editor in shell `n` said beside its screen, as
    /// `App::pane_output` does. Gives what that was about the lines of a
    /// review.
    pub(in crate::app::pilot) fn hear(&mut self, n: usize) -> Vec<String> {
        let mut said = Vec::new();
        let pane = self.panes.get_mut(&self.ids[n]).unwrap();
        let events: Vec<nyx_vt::Event> = pane.term.lock().term.drain_events().collect();
        for event in events {
            match event {
                nyx_vt::Event::UserVar { name, value } if name == DOOR_VAR => pane.edit_door = Door::parse(&value),
                nyx_vt::Event::UserVar { name, value } if name == nyx_edit::reviewed::VAR => said.push(value),
                _ => {}
            }
        }
        if !input::editor_mode(pane.mode()) {
            forget_editor(pane);
        }
        said
    }

    /// What the editor in shell `n` says it shows.
    fn view(&self, n: usize) -> Option<View> {
        self.pane(n).term.lock().term.editor_view().and_then(View::parse)
    }

    /// Sends `keys` to the editor in shell `n`, and waits until it shows
    /// what comes of them.
    pub(in crate::app::pilot) fn keys(&self, n: usize, keys: &[u8], done: impl Fn(&View) -> bool) {
        self.pane(n).write(keys.to_vec());
        wait(|| self.view(n).is_some_and(|view| done(&view)) && self.pane(n).term.lock().term.sync_deadline().is_none());
    }

    pub(in crate::app::pilot) fn over(&self, pilot: &Pilot, n: usize, col: usize, row: usize) -> Option<Vec<Rect>> {
        over(pilot, self.on(), Place::Pane(self.ids[n]), at(n, col, row)).map(|outline| outline.rows)
    }

    /// A click on a cell of shell `n`, and what the app does with it.
    pub(in crate::app::pilot) fn click(&self, pilot: &mut Pilot, n: usize, col: usize, row: usize) -> Picked {
        let picked = pick(pilot, self.on(), Place::Pane(self.ids[n]), at(n, col, row));
        match picked {
            Picked::Waits(Some(asked)) => {
                let (ticket, came) = (asked.ticket, self.answer(asked.what));
                self.arrive(pilot, ticket, came)
            }
            picked => picked,
        }
    }

    fn answer(&self, question: Question) -> Came {
        let (tx, came) = mpsc::channel();
        assert!(ask(self.on(), question, move |came| drop(tx.send(came))));
        came.recv_timeout(PATIENCE).unwrap()
    }

    /// As `App::pilot_answer`; what there is in the end.
    fn arrive(&self, pilot: &mut Pilot, ticket: u64, came: Came) -> Picked {
        let (target, why) = match came {
            Ok(target) => (target, None),
            Err(why) => (None, Some(why)),
        };
        let had = target.is_some();
        pilot.arrive(ticket, target.map(|t| *t)).iter().for_each(|spare| forget(self.on(), spare));
        // It is followed from the next frame on.
        let on = self.on();
        wait(|| pilot.pointed().all(|t| look(on, t, Instant::now()) != Look::Changing));
        match why {
            Some(why) => Picked::Cannot(why),
            None if !had => Picked::Nothing,
            None => pilot.targets().last().map_or(Picked::Nothing, |(slot, _)| Picked::At(slot)),
        }
    }

    /// Where the target in `slot` is.
    pub(in crate::app::pilot) fn look(&self, pilot: &Pilot, slot: Slot) -> Look<Vec<Rect>> {
        match look(self.on(), pilot.target(slot).unwrap(), Instant::now()) {
            Look::Shown(outline) => Look::Shown(outline.rows),
            Look::Away => Look::Away,
            Look::Changing => Look::Changing,
            Look::Gone => Look::Gone,
        }
    }

    /// What the target in `slot` is called now, as before it is drawn.
    fn label(&self, pilot: &mut Pilot, slot: Slot) -> String {
        follow_in(pilot, self.on(), Instant::now());
        pilot.target(slot).unwrap().label.clone()
    }
}

/// The middle of a cell of shell `n`.
pub(in crate::app::pilot) fn at(n: usize, col: usize, row: usize) -> (f32, f32) {
    (area(n).x + (col as f32 + 0.5) * M.cell_w, area(n).y + (row as f32 + 0.5) * M.cell_h)
}

/// The cells `from..to` of row `row` of shell `n`.
pub(in crate::app::pilot) fn cells(n: usize, row: usize, from: usize, to: usize) -> Rect {
    Rect::new(area(n).x + from as f32 * M.cell_w, area(n).y + row as f32 * M.cell_h, (to - from) as f32 * M.cell_w, M.cell_h)
}

fn excerpt(pilot: &Pilot, slot: Slot) -> &str {
    &pilot.target(slot).unwrap().excerpt.text
}

const LOGIN: &str = "use session;\n\nfn login() {\n    let user = ask();\n    open(user)\n}\n";

// ----- what is taken -------------------------------------------------------------

#[test]
fn an_unsaved_line_of_the_editor_is_shared_as_the_editor_has_it() {
    let mut desk = Desk::project("ed-unsaved", 1);
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    let mut pilot = Pilot::new();
    assert_eq!(desk.click(&mut pilot, 0, 10, 1), Picked::At(Slot::A));
    assert_eq!((desk.label(&mut pilot, Slot::A).as_str(), excerpt(&pilot, Slot::A)), ("src/login.rs:1", "use session;"));
    // A log has neither the text nor the file.
    let target = pilot.target(Slot::A).unwrap();
    assert_eq!(format!("{target:?} {:?}", target.source), format!("Target(editor, 12 bytes) Editor(Anchor(pane {}, lines (0, 0)))", desk.ids[0]));
    // Typed, and not saved: another line.
    desk.keys(0, "\x1b[B\x1b[B// lỗi ".as_bytes(), |view| view.unsaved);
    wait(|| text(desk.pane(0)).contains("// lỗi fn login()"));
    assert_eq!(desk.click(&mut pilot, 0, 10, 3), Picked::At(Slot::B));
    assert_eq!(excerpt(&pilot, Slot::B), "// lỗi fn login() {");
    assert_eq!(std::fs::read_to_string(desk.dir.join("src/login.rs")).unwrap(), LOGIN, "the file has it not");
    follow_in(&mut pilot, desk.on(), Instant::now());
    let shared = pilot.payload().text().to_string();
    assert_eq!(shared, "Target A · editor · src/login.rs:1 · unsaved\n> use session;\n\nTarget B · editor · src/login.rs:3 · unsaved\n> // lỗi fn login() {");
    // Saved, the label says so.
    desk.keys(0, SAVE, |view| !view.unsaved);
    assert_eq!(desk.label(&mut pilot, Slot::B), "src/login.rs:3");
}

#[test]
fn a_wrapped_line_of_the_editor_is_one_line_from_any_of_its_rows() {
    let long = "Tiếng Việt có dấu, 日本語 và chữ thường nối nhau thành một dòng rất dài. ".repeat(4);
    let long = long.trim_end();
    let mut desk = Desk::project("ed-wrapped", 1);
    desk.edit(0, "notes.md", &format!("# One\n{long}\nlast\n"), How::Plain);
    let rows = desk.view(0).unwrap().rows_of(1);
    assert!(rows.len() >= 4, "{rows:?}");
    let mut pilot = Pilot::new();
    // Whichever row the pointer is on, all of it is outlined, and nothing of
    // the numbers before it.
    let all = desk.over(&pilot, 0, 20, rows.start).unwrap();
    assert_eq!((all.len(), desk.over(&pilot, 0, 20, rows.start + 1).unwrap()), (rows.len(), all.clone()));
    assert!(all.iter().all(|r| r.x >= cells(0, 0, GUTTER, 80).x), "{all:?}");
    assert_eq!(desk.click(&mut pilot, 0, 20, rows.start + 1), Picked::At(Slot::A));
    assert_eq!((desk.label(&mut pilot, Slot::A).as_str(), excerpt(&pilot, Slot::A)), ("notes.md:2", long));
    assert_eq!(desk.look(&pilot, Slot::A), Look::Shown(all));
    // From any of them it is the same one.
    assert_eq!(desk.over(&pilot, 0, 20, rows.start), None);
    assert_eq!(desk.click(&mut pilot, 0, 20, rows.start), Picked::Already(Slot::A));
}

#[test]
fn a_line_of_the_editor_that_is_scrolled_sideways_is_shared_whole() {
    let long: String = (0..30).map(|n| format!("item{n}, ")).collect();
    let line = format!("let all = [{long}];");
    let mut desk = Desk::project("ed-sideways", 1);
    desk.edit(0, "src/all.rs", &format!("short\n{line}\n"), How::Plain);
    // To its end.
    desk.keys(0, b"\x1b[B\x1b[F", |_| text(desk.pane(0)).contains("item29, ];"));
    assert!(!text(desk.pane(0)).contains("let all"));
    let mut pilot = Pilot::new();
    assert_eq!(desk.click(&mut pilot, 0, 40, 2), Picked::At(Slot::A));
    assert_eq!(excerpt(&pilot, Slot::A), line);
    let Look::Shown(rows) = desk.look(&pilot, Slot::A) else { panic!("its end shows") };
    assert!(rows.len() == 1 && rows[0].x >= cells(0, 2, GUTTER, 80).x, "{rows:?}");
    // Nothing of the short one shows: there is nothing to point at.
    assert_eq!((desk.over(&pilot, 0, 40, 1), desk.click(&mut pilot, 0, 40, 1)), (None, Picked::Nothing));
}

#[test]
fn vietnamese_and_wide_letters_are_outlined_where_they_are() {
    let mut desk = Desk::project("ed-wide", 1);
    desk.edit(0, "src/wide.rs", "\t\"日本語\", // tệp không có\nca\u{301}fe\u{301}\n", How::Plain);
    let mut pilot = Pilot::new();
    desk.click(&mut pilot, 0, 20, 1);
    desk.click(&mut pilot, 0, 7, 2);
    assert_eq!((excerpt(&pilot, Slot::A), excerpt(&pilot, Slot::B)), ("\t\"日本語\", // tệp không có", "ca\u{301}fe\u{301}"));
    // A tab of four cells, and three letters of two.
    assert_eq!(desk.look(&pilot, Slot::A), Look::Shown(vec![cells(0, 1, GUTTER + 4, GUTTER + 4 + 25)]));
    assert_eq!(desk.look(&pilot, Slot::B), Look::Shown(vec![cells(0, 2, GUTTER, GUTTER + 4)]));
}

#[test]
fn a_selection_of_the_editor_is_shared_with_the_lines_it_is_on() {
    let mut desk = Desk::project("ed-selected", 1);
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    // From inside line 3 to inside line 5.
    desk.keys(0, b"\x1b[B\x1b[B\x1b[C\x1b[C\x1b[C\x1b[1;2B\x1b[1;2B", |view| view.selection.as_ref().is_some_and(|s| s.lines == (2, 4)));
    let mut pilot = Pilot::new();
    // All it has of its last row are blanks: they are no text.
    let rows = [cells(0, 3, GUTTER + 3, GUTTER + 12), cells(0, 4, GUTTER + 4, GUTTER + 21)];
    assert_eq!(desk.over(&pilot, 0, 20, 4).unwrap(), rows);
    assert_eq!(desk.click(&mut pilot, 0, 20, 4), Picked::At(Slot::A));
    assert_eq!((desk.label(&mut pilot, Slot::A).as_str(), excerpt(&pilot, Slot::A)), ("src/login.rs:3-5", "login() {\n    let user = ask();\n   "));
    assert_eq!(desk.click(&mut pilot, 0, 20, 4), Picked::Already(Slot::A));
    // Beside it the line is meant, and the selection is not changed.
    assert_eq!(desk.click(&mut pilot, 0, 8, 1), Picked::At(Slot::B));
    assert_eq!(excerpt(&pilot, Slot::B), "use session;");
    assert_eq!(desk.view(0).unwrap().selection.unwrap().lines, (2, 4));
    // With nothing selected any more, its lines are as they were.
    desk.keys(0, b"\x1b[A", |view| view.selection.is_none());
    assert_eq!(desk.label(&mut pilot, Slot::A), "src/login.rs:3-5");
    assert!(matches!(desk.look(&pilot, Slot::A), Look::Shown(_)));
}

#[test]
fn of_a_long_selection_what_is_around_the_pointer_is_shared_and_said() {
    let mut desk = Desk::project("ed-long", 1);
    let lines: String = (1..=200).map(|n| format!("line {n}\n")).collect();
    desk.edit(0, "many.txt", &lines, How::Plain);
    // All of it.
    desk.keys(0, b"\x1b[97;9u", |view| view.selection.is_some());
    let mut pilot = Pilot::new();
    let top = desk.view(0).unwrap().top;
    assert_eq!(desk.click(&mut pilot, 0, 8, 5), Picked::At(Slot::A));
    let (pointed, label) = (top + 5, desk.label(&mut pilot, Slot::A));
    let (first, last) = label.strip_prefix("many.txt:").unwrap().split_once('-').unwrap();
    let (first, last): (usize, usize) = (first.parse().unwrap(), last.parse().unwrap());
    assert!(last - first + 1 == payload::LINES && (first..=last).contains(&pointed), "{label}");
    // The label is of what is shared, and no more is said to be there.
    let shared: Vec<String> = (first..=last).map(|n| format!("line {n}")).collect();
    assert_eq!(excerpt(&pilot, Slot::A), shared.join("\n"));
    assert!(pilot.payload().text().ends_with("\n[part of a longer text]"));
}

#[test]
fn nothing_is_picked_where_the_editor_shows_no_text() {
    let mut desk = Desk::project("ed-blank", 1);
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    let mut pilot = Pilot::new();
    // The title, an empty line, below the last one, and the status.
    for row in [0, 2, 15, 23] {
        assert_eq!((desk.over(&pilot, 0, 10, row), desk.click(&mut pilot, 0, 10, row)), (None, Picked::Nothing), "row {row}");
    }
    // The number of a line is of that line.
    assert_eq!(desk.over(&pilot, 0, 3, 1), Some(vec![cells(0, 1, GUTTER, GUTTER + 12)]));
}

#[test]
fn a_file_outside_of_the_repository_is_called_by_all_of_its_path() {
    let (home, root) = (Some(Path::new("/Users/me")), Some(Path::new("/Users/me/api")));
    let called = |file: &str| editor::called(Path::new(file), root, home);
    assert_eq!(called("/Users/me/api/src/login.rs"), "src/login.rs");
    assert_eq!(called("/Users/me/api-old/login.rs"), "~/api-old/login.rs");
    assert_eq!(called("/etc/hosts"), "/etc/hosts");
    assert_eq!(editor::called(Path::new("/Users/me/api/a.rs"), None, None), "/Users/me/api/a.rs");
    // A name cannot say more than a name.
    assert_eq!(called("/Users/me/api/a\nTarget B\u{202e}\u{1b}[1m.rs"), "a\u{FFFD}Target B\u{FFFD}\u{FFFD}[1m.rs");
}

// ----- staying true --------------------------------------------------------------

#[test]
fn lines_of_the_editor_are_followed_through_scrolling_and_hidden_out_of_view() {
    let mut desk = Desk::project("ed-scroll", 1);
    let lines: String = (1..=100).map(|n| format!("line {n}\n")).collect();
    desk.edit(0, "many.txt", &lines, How::Plain);
    let mut pilot = Pilot::new();
    desk.click(&mut pilot, 0, 8, 10);
    assert_eq!((excerpt(&pilot, Slot::A), desk.look(&pilot, Slot::A)), ("line 10", Look::Shown(vec![cells(0, 10, GUTTER, GUTTER + 7)])));
    // The wheel, over the editor.
    let wheel = |n: usize, code: u8| format!("\x1b[<{code};10;10M").repeat(n).into_bytes();
    desk.keys(0, &wheel(4, 65), |view| view.top == 4);
    assert_eq!(desk.look(&pilot, Slot::A), Look::Shown(vec![cells(0, 6, GUTTER, GUTTER + 7)]));
    desk.keys(0, &wheel(30, 65), |view| view.top == 34);
    assert_eq!(desk.look(&pilot, Slot::A), Look::Away);
    assert_eq!(desk.label(&mut pilot, Slot::A), "many.txt:10");
    desk.keys(0, &wheel(40, 64), |view| view.top == 0);
    assert_eq!(desk.look(&pilot, Slot::A), Look::Shown(vec![cells(0, 10, GUTTER, GUTTER + 7)]));
    // Another size: hidden until the editor has drawn for it.
    desk.pane(0).term.lock().term.resize(60, 20);
    assert_eq!(desk.look(&pilot, Slot::A), Look::Away);
    assert_eq!(desk.over(&pilot, 0, 8, 3), None);
    desk.pane(0).pty.resize(WindowSize::new(60, 20));
    wait(|| desk.look(&pilot, Slot::A) == Look::Shown(vec![cells(0, 10, GUTTER, GUTTER + 7)]));
}

#[test]
fn an_edit_above_moves_the_target_and_its_label_and_the_review_shows_again() {
    let mut desk = Desk::project("ed-above", 2);
    desk.start(1, "claude", "a", MARKED);
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    let mut pilot = desk.draft("why?");
    desk.click(&mut pilot, 0, 12, 4);
    desk.click(&mut pilot, 0, 8, 1);
    pilot.choose(super::super::delivery::agent_in(desk.pane(1)).unwrap());
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    let shown = pilot.reviewed().unwrap().text().text().to_string();
    assert!(shown.contains("Target A · editor · src/login.rs:4\n>     let user = ask();\n"), "{shown}");
    // Two lines are put in between them, and one of the lines under A goes.
    desk.keys(0, b"\x1b[B\r\r", |view| view.unsaved && view.pins[0].1.lines == (5, 5));
    // What was shown is not what it would be now: it is not sent, and shows
    // again with what is so.
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    let shown = pilot.reviewed().unwrap().text().text().to_string();
    assert!(shown.contains("Target A · editor · src/login.rs:6 · unsaved\n>     let user = ask();\n"), "{shown}");
    assert!(shown.contains("Target B · editor · src/login.rs:1 · unsaved\n> use session;\n"), "{shown}");
    assert_eq!(desk.look(&pilot, Slot::A), Look::Shown(vec![cells(0, 6, GUTTER + 4, GUTTER + 21)]));
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
    assert!(std::fs::read_to_string(desk.dir.join("src/login.rs")).unwrap() == LOGIN);
}

#[test]
fn an_edit_in_the_lines_ends_the_target_for_good() {
    let mut desk = Desk::project("ed-inside", 1);
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    let mut pilot = Pilot::new();
    desk.keys(0, b"\x1b[B\x1b[B\x1b[1;2B\x1b[1;2B\x1b[1;2B", |view| view.selection.as_ref().is_some_and(|s| s.lines == (2, 4)));
    desk.click(&mut pilot, 0, 10, 4);
    desk.click(&mut pilot, 0, 10, 1);
    desk.keys(0, b"\x1b[A\x1b[A", |view| view.selection.is_none());
    // In the middle of the three.
    desk.keys(0, b"x", |view| view.unsaved);
    assert_eq!(desk.look(&pilot, Slot::A), Look::Gone);
    assert_eq!(desk.label(&mut pilot, Slot::A), "was src/login.rs:3-5");
    // What was picked is still what was picked, and the other one stands.
    assert!(excerpt(&pilot, Slot::A).starts_with("fn login() {\n    let user = ask();\n"));
    assert_eq!(desk.label(&mut pilot, Slot::B), "src/login.rs:1 · unsaved");
    // Taken back, the text is there again, and the target is not.
    desk.keys(0, UNDO, |view| !view.unsaved);
    assert_eq!((desk.look(&pilot, Slot::A), desk.label(&mut pilot, Slot::A).as_str()), (Look::Gone, "was src/login.rs:3-5"));
    // The same lines can be picked again.
    assert_eq!(desk.click(&mut pilot, 0, 10, 4), Picked::At(Slot::B));
}

#[test]
fn lines_the_person_changed_for_sharing_keep_the_name_of_their_place() {
    let mut desk = Desk::project("ed-rewrite", 1);
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    let mut pilot = Pilot::new();
    desk.click(&mut pilot, 0, 12, 4);
    pilot.target_mut(Slot::A).unwrap().rewrite("let user = …;");
    desk.keys(0, b"\r", |view| view.unsaved);
    assert_eq!((desk.label(&mut pilot, Slot::A).as_str(), excerpt(&pilot, Slot::A)), ("src/login.rs:5 · unsaved", "let user = …;"));
    pilot.target_mut(Slot::A).unwrap().restore();
    let target = pilot.target(Slot::A).unwrap();
    assert_eq!((target.label.as_str(), target.excerpt.text.as_str()), ("src/login.rs:5 · unsaved", "    let user = ask();"));
}

// ----- when the editor is not there ---------------------------------------------------

#[test]
fn when_the_editor_leaves_its_target_is_gone_and_the_shell_is_sent_nothing() {
    let mut desk = Desk::project("ed-exit", 1);
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    let mut pilot = Pilot::new();
    desk.click(&mut pilot, 0, 12, 4);
    // Picked, and not answered yet: the answer comes to a pane that is a
    // shell again.
    let Picked::Waits(Some(late)) = pick(&mut pilot, desk.on(), Place::Pane(desk.ids[0]), at(0, 8, 1)) else {
        panic!("it is asked");
    };
    desk.pane(0).write(CLOSE);
    wait(|| desk.pane(0).pty.shell_in_foreground() && !input::editor_mode(desk.pane(0).mode()));
    assert_eq!(desk.look(&pilot, Slot::A), Look::Gone, "before the app has heard of it");
    assert_eq!(desk.answer(late.what), Err(editor::MUTE));
    pilot.arrive(late.ticket, None);
    desk.hear(0);
    assert_eq!(desk.label(&mut pilot, Slot::A), "was src/login.rs:4");
    assert_eq!(desk.look(&pilot, Slot::A), Look::Gone);
    // All of it, at the shell now.
    desk.over(&pilot, 0, 12, 4);
    for target in pilot.into_targets() {
        forget(desk.on(), &target);
    }
    assert_eq!(desk.pane(0).pty.writer().pending(), 0);
    desk.run(0, "echo so far");
    wait(|| text(desk.pane(0)).contains("\nso far"));
    let screen = text(desk.pane(0));
    let typed: Vec<&str> = screen.lines().filter(|l| l.contains("so far")).map(str::trim_end).collect();
    assert_eq!(typed, ["$ echo so far", "so far"], "nothing was typed before it");
    // Another one on the same file is another editor.
    let mut pilot = Pilot::new();
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    desk.click(&mut pilot, 0, 12, 4);
    desk.pane(0).write(CLOSE);
    wait(|| desk.pane(0).pty.shell_in_foreground());
    desk.hear(0);
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    assert_eq!(desk.look(&pilot, Slot::A), Look::Gone);
}

#[test]
fn an_editor_that_was_killed_leaves_no_target_on_its_screen() {
    let mut desk = Desk::project("ed-killed", 1);
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    let mut pilot = Pilot::new();
    desk.click(&mut pilot, 0, 12, 4);
    let Source::Editor(anchor) = &pilot.target(Slot::A).unwrap().source else { panic!("it is of the editor") };
    let pid = anchor.runs.pid();
    assert!(std::process::Command::new("/bin/kill").args(["-9", &pid.to_string()]).status().unwrap().success());
    wait(|| desk.pane(0).pty.shell_in_foreground());
    // This shell does not say that a command ended: its screen is all there.
    assert!(input::editor_mode(desk.pane(0).mode()) && desk.view(0).is_some());
    wait(|| desk.look(&pilot, Slot::A) == Look::Gone);
    assert_eq!(desk.click(&mut pilot, 0, 8, 1), Picked::Cannot(editor::MUTE));
}

#[test]
fn of_an_editor_that_does_not_say_what_it_shows_nothing_is_made_up() {
    let mut desk = Desk::project("ed-silent", 1);
    desk.edit(0, "src/login.rs", LOGIN, How::Silent);
    assert!(text(desk.pane(0)).contains("fn login()"));
    let mut pilot = Pilot::new();
    assert_eq!(desk.over(&pilot, 0, 10, 3), None);
    assert_eq!(desk.click(&mut pilot, 0, 10, 3), Picked::Cannot(editor::SILENT));
    assert!(pilot.targets().next().is_none() && !pilot.waits());
    // Nor of one that says it, and not where it can be asked.
    desk.pane(0).write(CLOSE);
    wait(|| desk.pane(0).pty.shell_in_foreground());
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    let door = desk.panes.get_mut(&desk.ids[0]).unwrap().edit_door.take();
    assert!(door.is_some() && desk.over(&pilot, 0, 10, 3).is_none());
    assert_eq!(desk.click(&mut pilot, 0, 10, 3), Picked::Cannot(editor::SILENT));
}

#[test]
fn an_answer_about_another_text_or_from_another_process_is_not_taken() {
    let mut desk = Desk::project("ed-stale", 2);
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    let mut pilot = Pilot::new();
    let pick = |desk: &Desk, pilot: &mut Pilot| match super::pick(pilot, desk.on(), Place::Pane(desk.ids[0]), at(0, 12, 4)) {
        Picked::Waits(Some(asked)) => asked,
        other => panic!("{other:?}"),
    };
    // The text changes between the click and the question.
    let asked = pick(&desk, &mut pilot);
    desk.keys(0, b"x", |view| view.unsaved);
    let came = desk.answer(asked.what);
    assert_eq!(came, Err(editor::MOVED));
    assert_eq!(desk.arrive(&mut pilot, asked.ticket, came), Picked::Cannot(editor::MOVED));
    assert!(pilot.targets().next().is_none() && !pilot.waits());
    // The editor of one pane answers for no other.
    let asked = pick(&desk, &mut pilot);
    let door = desk.pane(0).edit_door.clone();
    desk.panes.get_mut(&desk.ids[1]).unwrap().edit_door = door;
    let Question::Editor(question) = asked.what else { panic!("the editor is asked") };
    let elsewhere = editor::Question { pane: desk.ids[1], ..question };
    assert_eq!(desk.answer(Question::Editor(elsewhere)), Err(editor::MUTE));
}

// ----- the pick --------------------------------------------------------------------------

#[test]
fn picking_in_the_editor_sends_it_zero_bytes() {
    let mut desk = Desk::project("ed-zero", 1);
    desk.edit(0, "src/login.rs", LOGIN, How::Heard);
    let mode = desk.pane(0).mode();
    assert!(mode.contains(TermMode::MOUSE_DRAG | TermMode::FOCUS_IN_OUT), "it asked for the mouse");
    let before = desk.view(0).unwrap();
    let mut pilot = Some(Pilot::new());
    let on = desk.on();
    // Two lines and a third, each pressed, dragged and let go.
    for (row, picked) in [(1, true), (3, true), (4, true), (2, false)] {
        let did = crate::app::pilot_tests::drag_in(on, &mut pilot, 0, at(0, 9, row), at(0, 30, row + 1));
        assert_eq!(matches!(did, Some(Picked::Waits(Some(_)))), picked);
        if let Some(Picked::Waits(Some(asked))) = did {
            let came = desk.answer(asked.what);
            assert!(matches!(came, Ok(Some(_))), "{came:?}");
            desk.arrive(pilot.as_mut().unwrap(), asked.ticket, came);
        }
    }
    let open = pilot.as_mut().unwrap();
    assert!(open.third().is_some());
    desk.over(open, 0, 9, 5);
    follow_in(open, on, Instant::now());
    let after = desk.view(0).unwrap();
    assert_eq!((after.rev, &after.selection, after.top, after.pins.len()), (before.rev, &before.selection, before.top, 3));
    // Let go of, it follows them no more.
    pilot.take().unwrap().into_targets().for_each(|target| forget(on, &target));
    wait(|| desk.view(0).unwrap().pins.is_empty());
    assert!(text(desk.pane(0)).contains("Ln 1, Col 1"), "the caret is where it was");
    let heard = || std::fs::read_to_string(desk.dir.join("heard")).unwrap();
    assert_eq!(heard(), "");
    // Without Pilot the same press is a click of the editor's.
    crate::app::pilot_tests::drag_in(on, &mut pilot, 0, at(0, 9, 3), at(0, 9, 3));
    wait(|| heard().ends_with('m') && text(desk.pane(0)).contains("Ln 3, Col 4"));
}

#[test]
fn what_is_clicked_first_is_a_whichever_is_there_first() {
    let mut desk = Desk::project("ed-order", 2);
    desk.edit(0, "src/login.rs", LOGIN, How::Plain);
    desk.pane(1).term.lock().term.advance(b"\x1b[2J\x1b[Htest_login failed\r\nmore");
    let mut pilot = Pilot::new();
    pilot.edit(Edit::Insert("why?".into()));
    let press = |pilot: &mut Pilot, n: usize, row: usize| pick(pilot, desk.on(), Place::Pane(desk.ids[n]), at(n, 8, row));
    let asked = |picked: Picked| match picked {
        Picked::Waits(Some(asked)) => asked,
        other => panic!("{other:?}"),
    };
    // In the editor, twice as a double-click does, and then in the terminal,
    // before the editor has answered.
    let (first, again) = (asked(press(&mut pilot, 0, 1)), asked(press(&mut pilot, 0, 1)));
    assert_eq!((press(&mut pilot, 1, 0), press(&mut pilot, 1, 0)), (Picked::Waits(None), Picked::Waits(None)));
    assert!(pilot.targets().next().is_none() && pilot.waits());
    assert_eq!(lock_in_waits(&mut pilot, &desk), None);
    assert_eq!(pilot.next(desk.now, true, |_, _| -> Result<(), crate::pilot::Refused> { panic!("nothing goes") }), Next::Nothing, "it is not all there");
    let (one, two) = (desk.answer(first.what), desk.answer(again.what));
    // The second answer is there first.
    assert_eq!(pilot.arrive(again.ticket, two.unwrap().map(|t| *t)), []);
    assert!(pilot.targets().next().is_none());
    let spare = pilot.arrive(first.ticket, one.unwrap().map(|t| *t));
    assert_eq!(spare.len(), 1, "one of the two that are the same");
    let kinds: Vec<(Slot, &str)> = pilot.targets().map(|(slot, t)| (slot, t.source.kind())).collect();
    assert_eq!(kinds, [(Slot::A, "editor"), (Slot::B, "terminal")]);
    assert!(!pilot.waits() && pilot.third().is_none());
    // The draft was closed meanwhile: what comes is not for the next one.
    let late = asked(press(&mut pilot, 0, 3));
    let came = desk.answer(late.what);
    let mut other = Pilot::new();
    assert_eq!(other.arrive(late.ticket, came.unwrap().map(|t| *t)).len(), 1);
    assert!(other.targets().next().is_none());
}

/// Holding Fn over a line, while a pick is still asked for.
fn lock_in_waits(pilot: &mut Pilot, desk: &Desk) -> Option<Picked> {
    super::super::voice::lock_in(pilot, desk.on(), Place::Pane(desk.ids[0]), at(0, 8, 3))
}

/// The editor in a pane at `rect`, which `area` shows, with two places in it
/// pointed at and the pointer over a third: for a picture. What it runs in,
/// its terminal, what the window shows of it and what would be shared.
pub(crate) fn pictured((rect, area): (Rect, Rect), metrics: CellMetrics) -> (Box<dyn std::any::Any>, Arc<SharedTerm>, PilotView, String) {
    let mut desk = Desk::project("ed-picture", 1);
    let (id, cols, lines) = (desk.ids[0], (rect.w / metrics.cell_w) as usize, (rect.h / metrics.cell_h) as usize);
    desk.panes.get_mut(&id).unwrap().rect = rect;
    desk.pane(0).term.lock().term.resize(cols, lines);
    desk.pane(0).pty.resize(WindowSize::new(cols as u16, lines as u16));
    let long = "// Mở phiên làm việc cho người dùng: gives back nothing when 日本語 or any other name is not known, and then the caller asks again, up to three times, before it gives up.";
    desk.edit(0, "src/login.rs", &format!("use session;\n\n{long}\nfn login(name: &str) -> Option<Session> {{\n    let user = find(name)?;\n    let key = ask(\"mật khẩu\");\n    open(user, key)\n}}\n\nfn logout() {{}}\n"), How::Plain);
    // Long lines wrap, a word is typed, and three lines are selected.
    desk.keys(0, b"\x1bz", |view| view.rows_of(2).len() > 1);
    desk.keys(0, b"pub \x1b[H", |view| view.unsaved);
    let line = |n: usize| desk.view(0).unwrap().rows_of(n);
    desk.pane(0).write(format!("\x1b[<0;{0};{1}M\x1b[<32;22;{2}M\x1b[<0;22;{2}m", GUTTER + 5, line(4).start + 1, line(6).start + 1).into_bytes());
    wait(|| desk.view(0).unwrap().selection.is_some_and(|s| s.lines == (4, 6)));
    let rects = [(id, area)];
    let on = Surfaces { rects: &rects, metrics, ..desk.on() };
    let pos = |row: usize, col: usize| (rect.x + (col as f32 + 0.5) * metrics.cell_w, rect.y + (row as f32 + 0.5) * metrics.cell_h);
    let mut pilot = Pilot::new();
    pilot.edit(Edit::Insert("sửa lỗi này".into()));
    for (row, col) in [(line(2).start + 1, 12), (line(5).start, 12)] {
        let Picked::Waits(Some(asked)) = pick(&mut pilot, on, Place::Pane(id), pos(row, col)) else { panic!("there is text") };
        let came = desk.answer(asked.what);
        desk.arrive(&mut pilot, asked.ticket, came);
    }
    follow_in(&mut pilot, on, Instant::now());
    let mut view = PilotView { draft: pilot.view(), keys: true, full: true, over: over(&pilot, on, Place::Pane(id), pos(line(9).start, 9)), ..PilotView::default() };
    place_targets(&mut view, &pilot, on, None, Instant::now());
    let (term, text) = (desk.pane(0).term.clone(), pilot.payload().text().into());
    (Box::new(desk), term, view, text)
}
