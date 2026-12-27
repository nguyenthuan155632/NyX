//! What a phone sees of a terminal: its rows as runs of characters that look
//! the same. Read from the terminal itself, on the thread of the server that
//! asks: the app is not needed for it, and the renderer notices nothing.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use nyx_images::PLACEHOLDER;
use nyx_remote::{Picture, TermColor, TermCursor, TermGone, TermHistory, TermLine, TermRun, TermScreen, TermShape, TermStatus};
use nyx_vt::{Cell, Color, ColorKind, CursorShape, Flags, Palette, Row, Terminal, UnderlineStyle};

use super::inlaid;
use crate::agents::KEPT;
use crate::terminal::{PaneTerm, SharedTerm};

/// The terminals of the panes, by the number of the pane. The thread of the
/// windows keeps it as the panes are. `None` is one that is kept on the Mac.
#[derive(Default)]
pub struct Screens(Mutex<HashMap<u64, Option<Arc<SharedTerm>>>>);

impl Screens {
    /// These are there now, but for those that are `kept`. Which are over for a
    /// phone since, and why.
    pub fn keep<'a>(&self, now: impl Iterator<Item = (u64, &'a Arc<SharedTerm>)>, kept: impl Fn(u64) -> bool) -> Vec<(u64, TermStatus)> {
        let now: HashMap<u64, _> = now.map(|(id, term)| (id, (!kept(id)).then(|| term.clone()))).collect();
        let mut terms = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let over = |(id, had): (&u64, &Option<_>)| match now.get(id) {
            None => Some((*id, TermStatus::Closed)),
            Some(None) if had.is_some() => Some((*id, TermStatus::Failed { message: KEPT.into() })),
            Some(_) => None,
        };
        let over = terms.iter().filter_map(over).collect();
        *terms = now;
        over
    }

    fn of(&self, pane: u64) -> Result<Arc<SharedTerm>, TermGone> {
        let terms = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        terms.get(&pane).ok_or(TermGone::Closed)?.clone().ok_or_else(|| TermGone::Failed(KEPT.into()))
    }

    pub fn screen(&self, pane: u64) -> Result<TermScreen, TermGone> {
        let (mut screen, placed) = whole(&*self.of(pane)?, |held| {
            let screen = screen(&held.term);
            let placed = inlaid::placed(&held.images, &held.term, screen.top..screen.top + u64::from(screen.rows));
            (screen, placed)
        });
        (screen.pictures, screen.pictures_left_out) = inlaid::told(placed, screen.top, screen.rows);
        // It may have been kept or closed meanwhile.
        self.of(pane).map(|_| screen)
    }

    pub fn history(&self, pane: u64, before: u64, count: u32) -> Result<TermHistory, String> {
        let (mut history, placed) = {
            let term = self.there(pane)?;
            let held = term.lock();
            let history = history(&held.term, before, count);
            let placed = inlaid::placed(&held.images, &held.term, history.first..history.first + history.lines.len() as u64);
            (history, placed)
        };
        (history.pictures, history.pictures_left_out) = inlaid::told(placed, history.first, history.lines.len() as u32);
        self.there(pane).map(|_| history)
    }

    /// The picture that one of the two above calls `picture`.
    pub fn picture(&self, pane: u64, picture: &str, max: u32) -> Result<Picture, String> {
        let (has, under) = {
            let term = self.there(pane)?;
            let held = term.lock();
            (held.images.held(&held.term), held.term.palette().background().to_array())
        };
        let made = inlaid::picture(&has, picture, max, under);
        self.there(pane)?;
        made
    }

    fn there(&self, pane: u64) -> Result<Arc<SharedTerm>, String> {
        self.of(pane).map_err(|gone| match gone {
            TermGone::Failed(why) => why,
            _ => "this pane is closed, or has no terminal".into(),
        })
    }
}

/// Longest that a program is waited for which draws its screen in one go. One
/// that begins the next at once would else never be seen.
const DRAWS: Duration = Duration::from_millis(200);

/// Reads `term` when no screen is half drawn.
fn whole<T>(term: &SharedTerm, read: impl Fn(&PaneTerm) -> T) -> T {
    let until = Instant::now() + DRAWS;
    loop {
        let guard = term.lock();
        let now = Instant::now();
        if now >= until || !half_drawn(&guard.term, now) {
            return read(&guard);
        }
        drop(guard);
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn half_drawn(term: &Terminal, now: Instant) -> bool {
    term.sync_deadline().is_some_and(|ends| now < ends)
}

/// The screen, wherever the Mac has scrolled to.
fn screen(term: &Terminal) -> TermScreen {
    let lines = (0..term.lines() as i32).map(|y| term.row(y).map(|row| line(row, term.palette())).unwrap_or_default());
    TermScreen {
        cols: term.cols() as u32,
        rows: term.lines() as u32,
        top: term.abs_line(0),
        lines: lines.collect(),
        cursor: cursor(term),
        history_size: term.history_len() as u32,
        ..TermScreen::default()
    }
}

/// The up to `count` lines above line number `before`, of those that left the
/// screen.
fn history(term: &Terminal, before: u64, count: u32) -> TermHistory {
    let grid = term.grid();
    let range = TermHistory::range(before, count, grid.oldest_abs()..grid.scrolled());
    TermHistory { first: range.start, lines: range.filter_map(|at| grid.row_abs(at)).map(|row| line(row, term.palette())).collect(), ..TermHistory::default() }
}

fn cursor(term: &Terminal) -> TermCursor {
    let cursor = term.cursor();
    let cells = term.row(cursor.line as i32).map_or(&[][..], Row::cells);
    // On the right half of a wide character it is drawn on the left one.
    let half = cells.get(cursor.col).is_some_and(|cell| cell.flags.contains(Flags::WIDE_SPACER));
    TermCursor {
        row: cursor.line as u32,
        col: (cursor.col - usize::from(half && cursor.col > 0)) as u32,
        shape: match cursor.shape {
            CursorShape::Beam => TermShape::Bar,
            CursorShape::Underline => TermShape::Underline,
            CursorShape::Block | CursorShape::HollowBlock | CursorShape::Hidden => TermShape::Block,
        },
        blinking: cursor.blinking,
        visible: cursor.shape != CursorShape::Hidden,
    }
}

fn line(row: &Row, palette: &Palette) -> TermLine {
    let (cells, wrapped) = (row.cells(), row.is_wrapped());
    // What is blank to the end of the line is left out. A line that goes on in
    // the next one has its blanks between two words.
    let blank = |(x, cell): (usize, &Cell)| {
        let drawn = Flags::INVERSE | Flags::STRIKE | Flags::UNDERLINE_MASK | Flags::WIDE_SPACER;
        shown(cell) == ' ' && cell.bg.is_default() && !cell.flags.intersects(drawn) && row.zerowidth(x).is_empty()
    };
    let end = if wrapped { cells.len() } else { cells.iter().enumerate().rposition(|at| !blank(at)).map_or(0, |last| last + 1) };
    let (mut runs, mut last) = (Vec::<TermRun>::new(), None);
    for (x, cell) in cells[..end].iter().enumerate() {
        // Neither is a character: the right half of one, and the room at the end
        // of a line that was too narrow for the next.
        if cell.flags.intersects(Flags::WIDE_SPACER | Flags::LEADING_SPACER) {
            continue;
        }
        let look = look(cell, palette);
        if last.as_ref() != Some(&look) {
            runs.push(look.clone());
            last = Some(look);
        }
        let Some(run) = runs.last_mut() else { continue };
        let ch = shown(cell);
        run.text.push(ch);
        if ch != ' ' {
            run.text.extend(row.zerowidth(x).iter().filter(|mark| !breaks(**mark)));
        }
    }
    TermLine { runs, wrapped }
}

/// How `cell` looks, without its text.
fn look(cell: &Cell, palette: &Palette) -> TermRun {
    let has = |flag| cell.flags.contains(flag);
    TermRun {
        text: String::new(),
        fg: color(cell.fg, palette),
        bg: color(cell.bg, palette),
        bold: has(Flags::BOLD),
        italic: has(Flags::ITALIC),
        underline: cell.flags.underline() != UnderlineStyle::None,
        dim: has(Flags::DIM),
        inverse: has(Flags::INVERSE),
        strike: has(Flags::STRIKE),
        wide: has(Flags::WIDE),
    }
}

/// The phone has a theme of its own, for what the theme decides here. A colour
/// that the program set anew is that one there too.
fn color(color: Color, palette: &Palette) -> TermColor {
    let rgb = |rgb: nyx_vt::Rgb| {
        let [r, g, b] = rgb.to_array().map(u32::from);
        TermColor::Rgb { value: r << 16 | g << 8 | b }
    };
    match color.kind() {
        ColorKind::Default => TermColor::Default,
        ColorKind::Indexed(index @ 0..16) => palette.indexed_override(index).map_or(TermColor::Ansi { index }, rgb),
        ColorKind::Indexed(index) => rgb(palette.indexed(index)),
        ColorKind::Rgb(own) => rgb(own),
    }
}

/// The character of `cell`, or a space for what is none to look at: a hidden
/// one, a tab, and the place of a picture.
fn shown(cell: &Cell) -> char {
    if cell.flags.contains(Flags::HIDDEN) || breaks(cell.ch) || cell.ch == PLACEHOLDER { ' ' } else { cell.ch }
}

/// Whether `c` would do something to the line it is drawn in.
fn breaks(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(cols: usize, lines: usize, text: &str) -> Terminal {
        let mut term = Terminal::new(cols, lines, nyx_vt::Config::default());
        term.advance(text.as_bytes());
        term
    }

    fn run(text: &str) -> TermRun {
        TermRun { text: text.into(), ..TermRun::default() }
    }

    fn texts(lines: &[TermLine]) -> Vec<String> {
        lines.iter().map(|line| line.runs.iter().map(|run| run.text.as_str()).collect()).collect()
    }

    fn first(text: &str) -> Vec<TermRun> {
        screen(&term(40, 3, text)).lines.remove(0).runs
    }

    #[test]
    fn cells_that_look_the_same_are_one_run() {
        let runs = first("ab \x1b[1;31mcd\x1b[0m e\x1b[2;3;4;7;9mf\x1b[0m");
        let red = TermRun { bold: true, fg: TermColor::Ansi { index: 1 }, ..run("cd") };
        let all = TermRun { dim: true, italic: true, underline: true, inverse: true, strike: true, ..run("f") };
        assert_eq!(runs, [run("ab "), red, run(" e"), all]);
    }

    #[test]
    fn the_sixteen_colours_stay_names_and_the_others_are_values() {
        let fg = |sgr: &str| first(&format!("\x1b[{sgr}mx"))[0].fg;
        assert_eq!((fg("37"), fg("94"), fg("38;5;9")), (TermColor::Ansi { index: 7 }, TermColor::Ansi { index: 12 }, TermColor::Ansi { index: 9 }));
        assert_eq!((fg("38;5;16"), fg("38;5;231")), (TermColor::Rgb { value: 0 }, TermColor::Rgb { value: 0xFFFFFF }));
        assert_eq!(fg("38;2;1;2;3"), TermColor::Rgb { value: 0x010203 });
        assert_eq!(first("\x1b[44mx")[0].bg, TermColor::Ansi { index: 4 });
        // The program gave red another value.
        assert_eq!(first("\x1b]4;1;#102030\x07\x1b[31mx")[0].fg, TermColor::Rgb { value: 0x102030 });
    }

    #[test]
    fn a_wide_character_is_said_once() {
        let wide = |text: &str| TermRun { wide: true, ..run(text) };
        assert_eq!(first("a日本b"), [run("a"), wide("日本"), run("b")]);
        assert_eq!(first("e\u{301}x"), [run("e\u{301}x")], "with its marks");
        // No room for its two cells: it goes to the next line, and leaves none.
        let lines = screen(&term(4, 2, "abc日")).lines;
        assert_eq!((lines[0].runs.as_slice(), lines[0].wrapped), (&[run("abc")][..], true));
        assert_eq!(lines[1].runs, [wide("日")]);
        assert_eq!(screen(&term(8, 1, "日本\x1b[D")).cursor.col, 2, "the cursor is on its left half");
    }

    #[test]
    fn blanks_at_the_end_are_left_out_but_for_those_one_sees() {
        assert_eq!(first("ab   "), [run("ab")]);
        assert!(first("   ").is_empty() && first("\x1b[1m  ").is_empty());
        assert_eq!(first("a\x1b[41m  "), [run("a"), TermRun { bg: TermColor::Ansi { index: 1 }, ..run("  ") }]);
        assert_eq!(first("a\x1b[7m \x1b[0m "), [run("a"), TermRun { inverse: true, ..run(" ") }]);
        let lines = screen(&term(4, 2, "ab  cd")).lines;
        assert_eq!((texts(&lines), lines[0].wrapped, lines[1].wrapped), (vec!["ab  ".to_string(), "cd".into()], true, false));
    }

    #[test]
    fn what_is_hidden_is_not_told() {
        assert_eq!(first("a\x1b[8msecret\x1b[0mb").iter().map(|run| run.text.as_str()).collect::<String>(), "a      b");
    }

    #[test]
    fn the_cursor_is_where_it_is_and_as_it_looks() {
        let cursor = |text: &str| screen(&term(10, 3, text)).cursor;
        let at = |row, col, shape, blinking, visible| TermCursor { row, col, shape, blinking, visible };
        assert_eq!(cursor("ab\r\nc\x1b[5 q"), at(1, 1, TermShape::Bar, true, true));
        assert_eq!(cursor("\x1b[4 q"), at(0, 0, TermShape::Underline, false, true));
        assert!(!cursor("\x1b[?25l").visible);
    }

    #[test]
    fn the_screen_is_the_newest_wherever_the_mac_has_scrolled_to() {
        let mut term = term(10, 3, "0\r\n1\r\n2\r\n3\r\n4");
        let before = screen(&term);
        assert_eq!((before.top, before.history_size, texts(&before.lines)), (2, 2, vec!["2".to_string(), "3".into(), "4".into()]));
        term.scroll_display(nyx_vt::Scroll::Top);
        assert_eq!(screen(&term), before);
    }

    #[test]
    fn lines_keep_their_numbers_in_the_history() {
        let mut term = Terminal::new(10, 2, nyx_vt::Config { scrollback: 5, ..Default::default() });
        for i in 0..20 {
            term.advance(format!("{i}\r\n").as_bytes());
        }
        let top = screen(&term).top;
        let told = |before, count| {
            let told = history(&term, before, count);
            (told.first, texts(&told.lines))
        };
        let words = |all: &[u64]| all.iter().map(u64::to_string).collect::<Vec<_>>();
        assert_eq!(told(top, 2), (17, words(&[17, 18])));
        assert_eq!(told(top, 100), (14, words(&[14, 15, 16, 17, 18])), "as far as they are kept");
        assert_eq!(told(16, 1), (15, words(&[15])));
        assert_eq!(told(3, 10), (14, vec![]), "long gone");
        assert_eq!(told(u64::MAX, 1), (18, words(&[18])), "what is on the screen is no history");
    }

    #[test]
    fn a_screen_is_not_read_half_drawn() {
        let half = "old\x1b[?2026h\x1b[2J\x1b[Hnew";
        let mut term = term(10, 2, half);
        assert!(half_drawn(&term, Instant::now()) && !half_drawn(&term, Instant::now() + DRAWS));
        // The rest of it comes, or the time for it is over.
        term.advance(b"er\x1b[?2026l");
        assert!(!half_drawn(&term, Instant::now()));
        assert_eq!(texts(&screen(&term).lines)[0], "newer");
    }
}
