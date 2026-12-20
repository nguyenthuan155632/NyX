//! How far one wheel report scrolls: 3 rows (4 columns) by default, as one
//! notch brings in most terminals; 1 row (1 column) with `wheel_rows: 1`,
//! as in NyX, which sends a report per row of trackpad travel and three per
//! notch. With wrap on the rows are rows on screen.

use std::path::PathBuf;
use std::time::Instant;

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Options};
use nyx_edit::input::{Event, Mods, Mouse, MouseKind};

fn editor(text: &str, wrap: bool, wheel_rows: Option<usize>) -> Editor {
    let doc = Doc::from_bytes(PathBuf::from("a.txt"), text.as_bytes().to_vec()).unwrap();
    let mut ed = Editor::new(doc, Options { wrap: Some(wrap), wheel_rows, ..Options::default() });
    ed.resize(40, 12);
    ed
}

fn wheel(ed: &mut Editor, kind: MouseKind) {
    ed.handle(Event::Mouse(Mouse { kind, button: 0, col: 10, row: 3, mods: Mods::NONE }), Instant::now());
}

fn lines(n: usize) -> String {
    (0..n).map(|i| format!("line {i}\n")).collect()
}

#[test]
fn a_report_scrolls_three_rows_by_default_and_the_set_rows_otherwise() {
    for wrap in [false, true] {
        for (opt, rows) in [(None, 3), (Some(3), 3), (Some(1), 1), (Some(5), 5), (Some(0), 1)] {
            let mut ed = editor(&lines(200), wrap, opt);
            wheel(&mut ed, MouseKind::WheelDown);
            assert_eq!((ed.top, ed.top_row), (rows, 0), "wrap {wrap}, {opt:?}");
            wheel(&mut ed, MouseKind::WheelDown);
            assert_eq!(ed.top, 2 * rows, "wrap {wrap}, {opt:?}");
            wheel(&mut ed, MouseKind::WheelUp);
            assert_eq!(ed.top, rows, "wrap {wrap}, {opt:?}");
        }
    }
}

/// A record that wraps to many rows is scrolled through a row on screen at
/// a time, the same distance as unwrapped text, never fewer rows.
#[test]
fn with_wrap_a_report_scrolls_rows_on_screen() {
    // Line 1 takes 10 rows of 40 columns (less the gutter, so more).
    let long = "x".repeat(380);
    let text = format!("a\n{long}\nb\n{}", lines(50));
    for (opt, rows) in [(None, 3), (Some(1), 1)] {
        let mut ed = editor(&text, true, opt);
        let mut seen = vec![(ed.top, ed.top_row)];
        for _ in 0..6 {
            wheel(&mut ed, MouseKind::WheelDown);
            seen.push((ed.top, ed.top_row));
        }
        // Every step moved exactly `rows` rows on screen.
        for w in seen.windows(2) {
            let moved = (0..=40).find(|&n| {
                let mut at = w[0];
                for _ in 0..n {
                    at = ed.next_row(at).unwrap();
                }
                at == w[1]
            });
            assert_eq!(moved, Some(rows), "{opt:?}: {:?} → {:?}", w[0], w[1]);
        }
        assert_eq!(seen[1], if rows == 1 { (1, 0) } else { (1, 2) }, "{opt:?}");
    }
}

#[test]
fn sideways_a_report_scrolls_four_columns_for_three_rows() {
    let wide = format!("{}\n", "y".repeat(400)).repeat(30);
    for (opt, cols) in [(None, 4), (Some(1), 1), (Some(6), 8)] {
        let mut ed = editor(&wide, false, opt);
        wheel(&mut ed, MouseKind::WheelRight);
        assert_eq!(ed.left, cols, "{opt:?}");
        wheel(&mut ed, MouseKind::WheelRight);
        wheel(&mut ed, MouseKind::WheelLeft);
        assert_eq!(ed.left, cols, "{opt:?}");
    }
    // With wrap on there is nothing to the side.
    let mut ed = editor(&wide, true, Some(1));
    wheel(&mut ed, MouseKind::WheelRight);
    assert_eq!(ed.left, 0);
}

#[test]
fn the_wheel_stops_at_the_ends() {
    for wrap in [false, true] {
        let mut ed = editor(&lines(200), wrap, Some(1));
        wheel(&mut ed, MouseKind::WheelUp);
        assert_eq!((ed.top, ed.top_row), (0, 0));
        for _ in 0..500 {
            wheel(&mut ed, MouseKind::WheelDown);
        }
        let end = (ed.top, ed.top_row);
        wheel(&mut ed, MouseKind::WheelDown);
        assert_eq!((ed.top, ed.top_row), end, "wrap {wrap}");
        assert!(ed.top > 150, "wrap {wrap}: stopped at {end:?}");
    }
}
