//! That a finding followed into an editor writes to that editor alone, what is
//! known of its marks, and the way back. With real panes: a shell-like program
//! and NyX's own editor.

use nyx_edit::Editor;
use nyx_edit::doc::Doc;
use nyx_edit::input::{Decoder, Event};
use nyx_edit::reviewed::digest;
use nyx_review::{FindingId, anchor};

use super::super::workspace_tests::pane_on;
use super::*;
use crate::gitpanel::Panel;

const LINES: Reviewed = Reviewed { start: 41, end: 45, digest: 0x00ab_12cd_34ef_5678 };

fn review(n: u32) -> ReviewId {
    ReviewId::parse(&format!("r_{n}")).unwrap()
}

fn at(n: u32, finding: &str) -> At {
    At { review: review(n), finding: FindingId::new(0, finding), location: 0 }
}

fn from(window: WindowId, pane: u64, n: u32) -> From {
    From { window, pane: Some(pane), spot: Panel::default().spot(), review: review(n), editor: None }
}

/// A pane running `script`, once it shows `ready`.
fn pane_showing(script: &str, ready: &str) -> Pane {
    let (tx, _events) = mpsc::channel();
    let mut command = nyx_pty::Command::new("/bin/sh");
    command.args(["-c", script]);
    let pty = Pty::spawn(&command, nyx_pty::WindowSize::new(80, 24), Default::default()).unwrap();
    let pane = pane_on(PaneIds::new().fresh(), pty, &tx);
    wait_for(&pane, ready);
    pane
}

fn shown(pane: &Pane) -> String {
    let guard = pane.term.lock();
    guard.term.row(0).map(|r| r.cells().iter().map(|c| c.ch).collect::<String>()).unwrap_or_default().trim_end().to_string()
}

fn wait_for(pane: &Pane, text: &str) {
    let until = Instant::now() + Duration::from_secs(20);
    while !shown(pane).ends_with(text) {
        assert!(Instant::now() < until, "{:?} never ended with {text:?}", shown(pane));
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// No pane but NyX's own editor gets a byte: not a shell at its prompt, nor
/// another program that takes an editor's keys. What is typed in them shows,
/// as their terminal echoes it.
#[test]
fn only_nyx_own_editor_is_written_to() {
    let all = [Show::Lines(LINES), Show::At(3, 1), Show::Nothing];
    let editor = "\\033[?1049h\\033[?5522h$ ";
    // The mode alone is not enough, as a file shown with `cat` can set it.
    for (starts, own) in [("$ ", false), ("$ ", true), ("\\033[?5522h$ ", true), ("\\033[?1049h$ ", true), (editor, false)] {
        let pane = pane_showing(&format!("printf '{starts}'; exec cat"), "$");
        for show in &all {
            assert!(!tell(&pane, own, show), "{starts:?} {own}");
        }
        pane.write(b"end".to_vec());
        wait_for(&pane, "end");
        assert_eq!(shown(&pane), "$ end", "it is the first that came");
    }
    // And that one gets the sequence, whole and nothing more.
    let pane = pane_showing(&format!("printf '{editor}'; exec cat"), "$");
    assert!(tell(&pane, true, &all[1]));
    pane.write(b"end".to_vec());
    wait_for(&pane, "end");
    assert_eq!(shown(&pane), "$ ^[[>5522;2;3;1zend");
    for show in all {
        assert_eq!(Decoder::new().feed(show.sequence().as_bytes()), [Event::Show(show)]);
    }
}

/// NyX's own editor is known by what the pane was opened on, or by the program
/// in front, for a moment and as long as that is the same one.
#[test]
fn an_editor_is_taken_for_nyx_own_only_while_it_is_known_to_be() {
    use super::super::close::known_own;
    use super::super::pane::TRUST_FOR;
    let now = Instant::now();
    let found = |own| Some(crate::Trust { own, pgrp: Some(7), at: now });
    assert_eq!(known_own(Some(startup::Editor::Builtin), None, None, now), Some(true));
    assert_eq!(known_own(Some(startup::Editor::External), None, Some(7), now), None, "then it is looked up");
    assert_eq!([known_own(None, found(true), Some(7), now), known_own(None, found(false), Some(7), now)], [Some(true), Some(false)]);
    assert_eq!([known_own(None, found(true), Some(8), now), known_own(None, found(true), None, now), known_own(None, found(true), Some(7), now + TRUST_FOR)], [None; 3]);
}

/// The lines go to an editor that can mark them, and to any other where they
/// are.
#[test]
fn an_editor_is_asked_for_the_lines_it_can_mark() {
    let to = |lines| Edit { at: at(1, "a"), root: "/work".into(), path: "a.ts".into(), line: 41, lines };
    assert_eq!([show_of(&to(Some(LINES))), show_of(&to(None))], [Show::Lines(LINES), Show::At(41, 1)]);
    let opened = |editor| opens_at(&to(Some(LINES)), editor);
    let (own, other) = (opened(startup::Editor::Builtin), opened(startup::Editor::External));
    assert_eq!([(own.line, own.reviewed), (other.line, other.reviewed)], [(41, Some(LINES)), (41, None)]);
}

/// Two windows with the same review: the mark of an editor goes when the panel
/// that read last says that its lines are gone, and not for what the other
/// read before.
#[test]
fn a_mark_goes_only_for_what_was_just_read() {
    use crate::gitpanel::branches::tests::commit;
    use crate::gitpanel::findings::tests::World;
    let mut w = World::new("two-windows");
    let (review, _) = w.start("Checkout");
    w.add(&review, "a", (200, 201));
    let file = w.work.join("src/checkout.ts");
    let was = std::fs::read_to_string(&file).unwrap();
    let place = At { review, finding: FindingId::new(0, "a"), location: 0 };
    let mut f = Following::default();
    f.asked(1, place, Some(LINES));
    // One window reads while the lines are elsewhere, the other once they are
    // back.
    commit(&w.work, "src/checkout.ts", &format!("first();\n{was}"), "Above");
    let mut before = w.panel(1440.0);
    commit(&w.work, "src/checkout.ts", &was, "Back");
    let after = w.panel(1440.0);
    assert!(f.take(|at| after.lost(at)).is_empty() && f.shown.len() == 1);
    // That one is told that the files are others: it knows nothing until it
    // has read them.
    before.refresh();
    before.run_jobs();
    assert!(f.take(|at| before.lost(at)).is_empty());
    commit(&w.work, "src/checkout.ts", &format!("first();\n{was}"), "Above again");
    before.refresh();
    before.run_jobs();
    assert_eq!(f.take(|at| before.lost(at)), [1]);
}

/// The caret goes back only in the file it was in: another one can be open in
/// the same editor by now, and its lines are others.
#[test]
fn a_place_is_gone_back_to_only_in_its_own_file() {
    let mut pane = pane_showing("printf '$ '; exec cat", "$");
    assert!(!Was::new(&pane).is_in(&pane), "no editor runs there");
    (pane.editing, pane.edit_file, pane.edit_pos) = (true, Some("/work/a.ts".into()), Some((7, 3)));
    let was = Was::new(&pane);
    assert_eq!((was.pane, was.caret, was.preview, was.is_in(&pane)), (pane.id, Some((7, 3)), false, true));
    pane.edit_file = Some("/work/b.ts".into());
    assert!(!was.is_in(&pane));
    pane.edit_file = Some("/work/a.ts".into());
    assert!(was.is_in(&pane), "back again");
    pane.editing = false;
    assert!(!was.is_in(&pane), "it was closed");
}

/// The digest of a review's lines and that of an editor's are the same.
#[test]
fn the_editor_and_the_review_agree_on_what_lines_are_the_same() {
    for lines in [&["submit();"][..], &["submit();", "submit();"], &["", "  tab\t", "é 😀"], &["windows\r", "ends\r"]] {
        assert_eq!(anchor::digest(lines), format!("{:016x}", digest(lines)), "{lines:?}");
    }
    let dir = std::env::temp_dir().join(format!("nyx-following-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.ts");
    std::fs::write(&file, "one\r\ntwo\r\ntwo\r\nthree\r\n").unwrap();
    let mut editor = Editor::new(Doc::open(&file).unwrap(), Default::default());
    let text = std::fs::read_to_string(&file).unwrap();
    let lines = anchor::lines_of(&text, (3, 3)).unwrap();
    let asked = Reviewed { start: 3, end: 3, digest: u64::from_str_radix(&anchor::digest(&lines), 16).unwrap() };
    editor.show(Show::Lines(asked));
    assert_eq!((editor.marked(), editor.said()), (Some(2..3), Some(Said { asked, same: true })), "the second of the two");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_the_editors_say_is_kept_by_pane() {
    let mut f = Following::default();
    f.asked(1, at(1, "a"), Some(LINES));
    f.asked(2, at(2, "b"), Some(LINES));
    assert!(f.in_editor().is_empty(), "none has answered");
    let (said, by) = (|same| Said { asked: LINES, same }.to_string(), Some("e1"));
    assert!(f.said(1, by, &said(true)) && !f.said(1, by, &said(true)), "only what is new");
    assert!(f.said(2, by, &said(false)));
    assert_eq!(f.in_editor(), [InEditor { at: at(1, "a"), same: true }, InEditor { at: at(2, "b"), same: false }]);
    // About other lines, asked for before; from a pane that was asked nothing;
    // and what is no answer.
    let late = Said { asked: Reviewed { start: 1, ..LINES }, same: false }.to_string();
    assert!(!f.said(1, by, &late) && !f.said(3, by, &said(true)) && !f.said(1, by, "41-45"));
    // Its lines were edited, then Esc.
    assert!(f.said(1, by, &said(false)) && f.said(1, by, "") && !f.said(1, by, ""));
    assert_eq!(f.in_editor().len(), 1);
    // A place without lines to mark takes the place of one that had some.
    f.asked(2, at(2, "c"), None);
    assert!(f.in_editor().is_empty() && f.shown.is_empty());
}

/// A finding that says something else, one that moved, and a review that is
/// gone, dismissed or by its age: nothing is kept of what they were.
#[test]
fn nothing_is_kept_of_what_is_over() {
    let mut f = Following::default();
    for (pane, n, finding) in [(1, 1, "a"), (2, 1, "b"), (3, 2, "a"), (4, 3, "a")] {
        f.asked(pane, at(n, finding), Some(LINES));
        f.leave(from(WindowId::dummy(), pane, n));
    }
    let named = |n, finding: &str| (review(n), FindingId::new(0, finding));
    assert!(f.keep(|_| true, &Change::Said(review(1))).is_empty(), "a status moves no line");
    let (review_1, finding) = named(1, "b");
    assert_eq!(f.keep(|_| true, &Change::Moved { review: review_1, finding }), [2]);
    let (review_2, finding) = named(2, "a");
    assert_eq!(f.keep(|_| true, &Change::Published { review: review_2, finding, first: false }), [3]);
    assert_eq!(f.trail.len(), 4, "their pages are still there to go back to");
    assert_eq!(f.keep(|id| *id != review(1), &Change::Dismissed(review(1))), [1]);
    assert_eq!(f.keep(|id| *id == review(2), &Change::Started(review(4))), [4]);
    assert!(f.shown.is_empty());
    assert_eq!(f.trail.iter().map(|f| f.pane).collect::<Vec<_>>(), [Some(3)]);
}

/// ⌘[ goes back one place at a time, in its own window, and only so far.
#[test]
fn the_way_back_is_the_windows_own() {
    let (a, b) = (WindowId::dummy(), WindowId::from(7));
    let mut f = Following::default();
    assert!(f.back(a).is_none());
    for (window, pane) in [(a, 1), (b, 2), (a, 3)] {
        f.leave(from(window, pane, 1));
    }
    let mut back = |window| f.back(window).and_then(|p| p.pane);
    assert_eq!([back(a), back(a), back(a), back(b)], [Some(3), Some(1), None, Some(2)]);
    for pane in 0..100 {
        f.leave(from(a, pane, 1));
    }
    assert_eq!((f.trail.len(), f.back(a).and_then(|p| p.pane)), (TRAIL, Some(99)));
}
