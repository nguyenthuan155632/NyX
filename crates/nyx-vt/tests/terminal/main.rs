//! Terminal-level tests through the public API, with the default (xterm)
//! configuration unless a test says otherwise.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use nyx_vt::{
    ClipboardKind, Config, CursorShape, DeleteTarget, Event, Flags, GraphicsCommand,
    GraphicsContext, GraphicsHandler, GraphicsProtocol, Point, Rgb, Scroll, SelectionKind,
    SemanticMark, Side, TermMode, Terminal, Terminator, UnderlineStyle,
};

mod damage;
mod editing;
mod images;
mod marks;
mod osc;
mod prompts;
mod reflow;
mod replies;
mod selection;
mod wide_chars;
mod xterm;

// ----- helpers ----------------------------------------------------------

fn term(cols: usize, lines: usize) -> Terminal {
    Terminal::new(cols, lines, Config::default())
}

fn term_with(cols: usize, lines: usize, f: impl FnOnce(&mut Config)) -> Terminal {
    let mut c = Config::default();
    f(&mut c);
    Terminal::new(cols, lines, c)
}

fn feed(t: &mut Terminal, s: &str) {
    t.advance(s.as_bytes());
}

/// Feed `s` and return the reply bytes as a string.
fn ask(t: &mut Terminal, s: &str) -> String {
    t.take_replies();
    feed(t, s);
    String::from_utf8(t.take_replies()).unwrap()
}

fn events(t: &mut Terminal) -> Vec<Event> {
    t.drain_events().collect()
}

/// Text of `line` without wide-character spacers, trailing blanks trimmed.
fn text(t: &Terminal, line: i32) -> String {
    let row = t.row(line).expect("row exists");
    let mut s = String::new();
    for (x, c) in row.cells().iter().enumerate() {
        if c.flags
            .intersects(Flags::WIDE_SPACER | Flags::LEADING_SPACER)
        {
            continue;
        }
        s.push(c.ch);
        s.extend(row.zerowidth(x));
    }
    s.trim_end_matches(' ').to_string()
}

fn screen(t: &Terminal) -> Vec<String> {
    (0..t.lines() as i32).map(|y| text(t, y)).collect()
}

fn cursor(t: &Terminal) -> (usize, usize) {
    let c = t.cursor();
    (c.col, c.line)
}

fn cell(t: &Terminal, line: i32, col: usize) -> nyx_vt::Cell {
    *t.cell(Point::new(line, col)).expect("cell exists")
}

/// Every wide character is followed by its spacer and every spacer follows
/// a wide character.
fn assert_wide_consistent(t: &Terminal) {
    let first = -(t.history_len() as i32);
    for line in first..t.lines() as i32 {
        let cells = t.row(line).unwrap().cells();
        for x in 0..cells.len() {
            let f = cells[x].flags;
            if f.contains(Flags::WIDE) {
                assert!(
                    x + 1 < cells.len() && cells[x + 1].flags.contains(Flags::WIDE_SPACER),
                    "wide char without spacer at {line},{x}"
                );
            }
            if f.contains(Flags::WIDE_SPACER) {
                assert!(
                    x > 0 && cells[x - 1].flags.contains(Flags::WIDE),
                    "spacer without wide char at {line},{x}"
                );
            }
        }
    }
}

fn select(
    t: &mut Terminal,
    kind: SelectionKind,
    a: (i32, usize, Side),
    b: (i32, usize, Side),
) -> Option<String> {
    t.start_selection(kind, Point::new(a.0, a.1), a.2);
    t.update_selection(Point::new(b.0, b.1), b.2);
    t.selection_to_string()
}

fn damaged_rows(t: &Terminal) -> Option<Vec<usize>> {
    match t.damage() {
        nyx_vt::Damage::Full => None,
        nyx_vt::Damage::Rows(r) => Some(r.collect()),
    }
}
