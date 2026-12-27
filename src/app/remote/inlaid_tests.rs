//! The pictures in the terminal of a pane, as a phone is told of them: they stay
//! with their text, whatever becomes of it, and with their pane.

use nyx_remote::{Mime, TermHistory, TermPicture, TermScreen};

use crate::agents::KEPT;
use crate::app::teardown_tests::Held;
use crate::remote::screen::Screens;

/// A pane of 80 by 24 whose program prints what it is told to.
struct Shows {
    held: Held,
    screens: Screens,
    id: u64,
}

/// A picture of three pixels, `cols` by `rows` cells. Those of `shade` are all alike.
fn picture(number: u32, shade: char, cols: u32, rows: u32) -> String {
    format!("\x1b_Ga=T,i={number},q=2,f=24,s=3,v=1,c={cols},r={rows};{}\x1b\\", shade.to_string().repeat(12))
}

impl Shows {
    fn new() -> Self {
        let mut held = Held::new();
        let id = held.terminal();
        let shows = Self { held, screens: Screens::default(), id };
        shows.keep(false);
        shows
    }

    fn keep(&self, kept: bool) {
        self.screens.keep(self.held.panes.iter().map(|(&id, pane)| (id, &pane.term)), |_| kept);
    }

    fn print(&self, text: &str) {
        self.held.panes[&self.id].term.lock().term.advance(text.as_bytes());
    }

    fn screen(&self) -> TermScreen {
        self.screens.screen(self.id).unwrap()
    }

    fn history(&self, before: u64, count: u32) -> TermHistory {
        self.screens.history(self.id, before, count).unwrap()
    }
}

/// The line that each begins in, by its number.
fn lines(top: u64, pictures: &[TermPicture]) -> Vec<i64> {
    pictures.iter().map(|one| top as i64 + i64::from(one.row)).collect()
}

#[test]
fn a_picture_stays_with_its_line_from_the_screen_into_the_history() {
    let shows = Shows::new();
    shows.print(&format!("one\r\n{}\r\n", picture(1, 'A', 6, 4)));
    let first = shows.screen();
    assert_eq!((first.pictures.len(), lines(first.top, &first.pictures)), (1, vec![1]));
    let one = first.pictures[0].clone();
    assert_eq!((one.rows, one.cols, one.width, one.height, one.fill), (4, 6, 3, 1, true));

    // Half of it is above the screen, and then all of it.
    shows.print(&"\r\n".repeat(21));
    let half = shows.screen();
    assert!(half.top > 1 && half.top < 5, "{}", half.top);
    assert_eq!(lines(half.top, &half.pictures), [1]);
    let above = shows.history(half.top, 100);
    assert_eq!((above.first, lines(above.first, &above.pictures)), (0, vec![1]));
    shows.print(&"\r\n".repeat(200));
    let gone = shows.screen();
    assert_eq!(gone.pictures, []);
    // It is in each page that has a line of it, and in no other.
    let page = |before, count| {
        let page = shows.history(before, count);
        (page.lines.len(), lines(page.first, &page.pictures))
    };
    assert_eq!((page(5, 5), page(3, 1), page(200, 50)), ((5, vec![1]), (1, vec![1]), (50, vec![])));
    assert_eq!(shows.history(5, 5).pictures[0].id, one.id);
    assert!(shows.screens.picture(shows.id, &one.id, 100).is_ok());
}

#[test]
fn what_is_cleared_is_forgotten() {
    let shows = Shows::new();
    shows.print(&picture(1, 'A', 6, 4));
    let id = shows.screen().pictures[0].id.clone();
    shows.print("\x1b[2J\x1b[3J\x1b[H\x1b_Ga=d,d=A,q=2\x1b\\");
    let screen = shows.screen();
    assert!(screen.pictures.is_empty() && shows.history(screen.top, 100).pictures.is_empty());
    assert!(shows.screens.picture(shows.id, &id, 100).unwrap_err().contains("not in the terminal any more"));
}

#[test]
fn each_screen_has_its_own() {
    let shows = Shows::new();
    shows.print(&picture(1, 'A', 6, 4));
    let main = shows.screen().pictures;
    shows.print("\x1b[?1049h\x1b[H");
    assert_eq!(shows.screen().pictures, []);
    shows.print(&picture(1, 'B', 6, 4));
    let other = shows.screen().pictures;
    assert_ne!(other[0].id, main[0].id);
    // A phone may still ask for what it was told of before the program began.
    assert!(shows.screens.picture(shows.id, &main[0].id, 100).is_ok());
    shows.print("\x1b[?1049l");
    assert_eq!(shows.screen().pictures, main);
}

#[test]
fn a_picture_goes_with_its_text_when_the_window_gets_narrow() {
    let shows = Shows::new();
    shows.print(&format!("{}\r\n{}", "x".repeat(100), picture(1, 'A', 6, 4)));
    let wide = shows.screen();
    assert_eq!(lines(wide.top, &wide.pictures), [2]);
    {
        let mut held = shows.held.panes[&shows.id].term.lock();
        let held = &mut *held;
        held.term.resize(40, 24);
        held.images.sync(&mut held.term);
    }
    let narrow = shows.screen();
    assert_eq!((narrow.cols, lines(narrow.top, &narrow.pictures), &narrow.pictures[0].id), (40, vec![3], &wide.pictures[0].id));
}

#[test]
fn a_pane_that_is_kept_sends_no_picture() {
    let shows = Shows::new();
    shows.print(&picture(1, 'A', 6, 4));
    let id = shows.screen().pictures[0].id.clone();
    let got = shows.screens.picture(shows.id, &id, 100).unwrap();
    assert_eq!((got.mime, got.width, got.height), (Mime::Png, 3, 1));
    shows.keep(true);
    assert!(shows.screens.screen(shows.id).is_err());
    assert_eq!(shows.screens.history(shows.id, 9, 9), Err(KEPT.into()));
    assert_eq!(shows.screens.picture(shows.id, &id, 100), Err(KEPT.into()));
    shows.keep(false);
    assert!(shows.screens.picture(shows.id, &id, 100).is_ok());
    // Nor does another pane answer for it.
    assert!(shows.screens.picture(shows.id + 1, &id, 100).unwrap_err().contains("closed"));
}
