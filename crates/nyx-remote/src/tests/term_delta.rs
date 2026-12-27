//! What changed from one screen to the next: made on the Mac, put together on
//! the phone, and always the same picture on both.

use std::sync::Arc;

use super::shell::line;
use crate::client::{Events, Held, Outcome};
use crate::delta::{Delta, News, news};
use crate::views::{Due, Views};
use crate::wire::{self, FromMac, Reply};
use crate::{Event, TermClip, TermColor, TermCursor, TermLine, TermPicture, TermRun, TermScreen, TermStatus};

fn screen(revision: u64, top: u64, lines: &[&str]) -> TermScreen {
    TermScreen { cols: 20, rows: 5, top, lines: lines.iter().map(|text| line(text)).collect(), revision, ..TermScreen::default() }.tidy()
}

fn delta(old: &TermScreen, new: &TermScreen) -> Delta {
    match news(old, new) {
        News::Delta(delta) => delta,
        News::Screen(_) => panic!("all of it"),
    }
}

fn rows(delta: &Delta) -> Vec<u32> {
    delta.lines.iter().map(|changed| changed.row).collect()
}

#[test]
fn only_the_rows_that_changed_are_sent() {
    let old = screen(1, 0, &["a", "b", "c", "d"]);
    let new = TermScreen { cursor: TermCursor { row: 4, col: 1, ..TermCursor::default() }, ..screen(2, 0, &["a", "x", "c", "d", "e"]) };
    let changes = delta(&old, &new);
    assert_eq!((changes.base, changes.revision, changes.scroll), (1, 2, 0));
    assert_eq!(rows(&changes), [1, 4]);
    let mut shown = old.clone();
    assert!(changes.apply(&mut shown));
    assert_eq!(shown, new);
    // Only the cursor, and rows that are blank now.
    let moved = TermScreen { cursor: TermCursor { row: 1, ..TermCursor::default() }, revision: 2, ..old.clone() };
    assert_eq!(rows(&delta(&old, &moved)), [0; 0]);
    assert_eq!(rows(&delta(&old, &screen(2, 0, &["a", "b"]))), [2, 3]);
}

#[test]
fn a_screen_that_scrolls_is_not_sent_again() {
    let old = screen(1, 10, &["a", "b", "c", "d", "e"]);
    let new = screen(2, 12, &["c", "d", "e", "f", "g"]);
    let changes = delta(&old, &new);
    assert_eq!((changes.scroll, rows(&changes)), (2, vec![3, 4]));
    let mut shown = old.clone();
    assert!(changes.apply(&mut shown));
    assert_eq!(shown, new);
    // The numbers moved and the picture did not.
    let still = delta(&old, &TermScreen { top: 12, revision: 2, ..old.clone() });
    assert_eq!((still.scroll, rows(&still)), (0, vec![]));
}

#[test]
fn all_of_it_is_sent_when_little_is_left() {
    let old = screen(1, 10, &["a", "b", "c", "d", "e"]);
    let other = [
        TermScreen { cols: 21, revision: 2, ..old.clone() },
        TermScreen { rows: 6, revision: 2, ..old.clone() },
        screen(2, 15, &["f", "a", "b", "c", "d"]),
        screen(2, 9, &["a", "b", "c", "d", "e"]),
        screen(2, 10, &["1", "2", "3", "4", "5"]),
    ];
    for new in other {
        assert_eq!(news(&old, &new), News::Screen(new));
    }
}

#[test]
fn what_does_not_follow_changes_nothing() {
    let old = screen(1, 0, &["a", "b"]);
    let good = delta(&old, &screen(2, 0, &["a", "c"]));
    let mut row = good.clone();
    row.lines[0].row = 5;
    let bad = [Delta { base: 9, ..good.clone() }, Delta { cols: 1, ..good.clone() }, Delta { rows: 1, ..good.clone() }, Delta { scroll: 6, ..good.clone() }, row];
    for delta in bad {
        let mut shown = old.clone();
        assert!(!delta.apply(&mut shown));
        assert_eq!(shown, old);
    }
}

/// Numbers that look random and are the same in each run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % end
    }

    fn line(&mut self) -> TermLine {
        let runs = (0..self.below(4)).map(|_| {
            let fg = [TermColor::Default, TermColor::Ansi { index: 3 }, TermColor::Rgb { value: 0x102030 }][self.below(3) as usize];
            TermRun { text: ["ab", "\"\\", "日", " "][self.below(4) as usize].into(), fg, bold: self.below(2) == 0, ..TermRun::default() }
        });
        let runs = runs.collect();
        TermLine { runs, wrapped: self.below(8) == 0 }
    }

    /// What a program may do to `screen`.
    fn act(&mut self, screen: &mut TermScreen) {
        let rows = screen.rows as usize;
        match self.below(14) {
            0..=3 => {
                screen.lines.resize_with(rows, TermLine::default);
                let row = self.below(rows as u64) as usize;
                screen.lines[row] = self.line();
            }
            4..=7 => {
                screen.lines.resize_with(rows, TermLine::default);
                for _ in 0..=self.below(3) {
                    screen.lines.remove(0);
                    screen.lines.push(self.line());
                    screen.top += 1;
                    screen.pictures.iter_mut().for_each(|one| one.row -= 1);
                    screen.history_size = (screen.history_size + 1).min(30);
                }
            }
            8 => screen.cursor = TermCursor { row: self.below(rows as u64) as u32, col: self.below(9) as u32, visible: self.below(2) == 0, ..TermCursor::default() },
            9 => screen.lines.truncate(self.below(rows as u64 + 1) as usize),
            10 if self.below(4) == 0 => (screen.cols, screen.rows) = (1 + self.below(9) as u32, 1 + self.below(12) as u32),
            // The numbers jump, whatever is on the screen.
            12 if screen.pictures.len() < 4 => {
                let clip = (self.below(3) == 0).then(|| TermClip { row: self.below(6) as i32, col: 1, rows: 1 + self.below(3) as u32, cols: 2 });
                let row = self.below(8) as i32 - 2;
                screen.pictures.push(TermPicture { id: self.below(5).to_string(), row, rows: 3, cols: 4, width: 9, height: 9, clip, ..TermPicture::default() });
            }
            12 => screen.pictures.clear(),
            13 => screen.pictures.retain(|_| self.below(2) == 0),
            10 => screen.top = self.below(screen.top + 10),
            _ => {}
        }
        screen.lines.truncate(screen.rows as usize);
    }
}

fn sent(due: Due) -> FromMac {
    serde_json::from_slice(&wire::bytes(&due.message())).unwrap()
}

/// Whatever happens in the terminal, and however much of it the phone skips.
#[test]
fn the_phone_always_shows_what_the_mac_does() {
    let (mut whole, mut deltas, mut scrolled, mut skipped) = (0, 0, 0, 0);
    for seed in 1..=60 {
        let mut dice = Dice(seed * 0x9e37_79b9);
        let mut host = TermScreen { cols: 8, rows: 6, ..TermScreen::default() };
        let first = Arc::new(TermScreen { revision: 1, ..host.clone() }.tidy());
        let (mut views, mut held) = (Views::default(), Held::default());
        views.begin(7, first.clone());
        held.open(1, 7);
        assert!(matches!(held.reply(1, &Ok(serde_json::to_value(&*first).unwrap()).into()), Some((7, Outcome::Shows(_)))));
        let mut shown = (*first).clone();
        for revision in 2..202 {
            dice.act(&mut host);
            views.show(first.revision, &Arc::new(TermScreen { revision, ..host.clone() }.tidy()));
            if dice.below(3) == 0 {
                skipped += 1;
                continue;
            }
            if let Some(due) = views.next() {
                let FromMac::Term { pane: 7, news } = sent(due) else { panic!("something else") };
                match &news {
                    News::Screen(_) => whole += 1,
                    News::Delta(delta) => {
                        deltas += 1;
                        scrolled += usize::from(delta.scroll > 0);
                    }
                }
                let Outcome::Shows(screen) = held.news(7, news) else { panic!("it does not follow") };
                shown = screen;
            }
            assert!(views.next().is_none());
            assert!(shown.looks_like(&host.clone().tidy()), "{shown:?}\n{host:?}");
        }
    }
    assert!(whole > 500 && deltas > 2000 && scrolled > 500 && skipped > 2000, "{whole} {deltas} {scrolled} {skipped}");
}

/// Nothing piles up for a phone that takes nothing.
#[test]
fn a_phone_that_falls_behind_is_sent_only_the_newest() {
    let mut views = Views::default();
    let show = |views: &mut Views, number, top, revision| views.show(number, &Arc::new(screen(revision, top, &["a", "b", "c", "d", &top.to_string()])));
    views.begin(1, Arc::new(screen(1, 0, &["0"])));
    views.begin(2, Arc::new(screen(2, 0, &["0"])));
    for top in 1..1000 {
        show(&mut views, 1, top, 2 * top + 1);
        show(&mut views, 2, top, 2 * top + 2);
    }
    // Each pane in its turn, all of it as nothing of the old is left.
    for (of, revision) in [(1, 1999), (2, 2000)] {
        let Some(FromMac::Term { pane, news: News::Screen(screen) }) = views.next().map(Due::message) else { panic!("no screen") };
        assert_eq!((pane, screen.top, screen.revision), (of, 999, revision));
    }
    assert!(views.next().is_none());
    // The same again is nothing to send, also in place of another.
    show(&mut views, 1, 1000, 2001);
    show(&mut views, 1, 999, 2002);
    assert!(views.next().is_none());
}

#[test]
fn a_view_that_ended_says_so_last_and_one_that_was_closed_says_nothing() {
    let mut views = Views::default();
    views.begin(7, Arc::new(screen(1, 0, &[])));
    views.show(1, &Arc::new(screen(2, 0, &["bye"])));
    views.end(1, TermStatus::Closed);
    assert!(matches!(views.next(), Some(Due::Screen { pane: 7, .. })));
    assert!(matches!(views.next(), Some(Due::End { pane: 7, status: TermStatus::Closed })));
    assert!(views.next().is_none() && !views.has(7));

    // Opened again, it hears nothing of what was meant for the one before.
    views.begin(7, Arc::new(screen(3, 0, &[])));
    views.begin(7, Arc::new(screen(4, 0, &["new"])));
    views.show(3, &Arc::new(screen(5, 0, &["old"])));
    views.end(3, TermStatus::Closed);
    assert!(views.next().is_none());
    assert_eq!(views.len(), 1);
}

#[test]
fn a_gap_is_noticed_once_and_closed_by_the_whole_screen() {
    let screens: Vec<_> = (1..=5).map(|n| screen(n, 0, &["a", &n.to_string()])).collect();
    let step = |from: usize| News::Delta(delta(&screens[from - 1], &screens[from]));
    let reply = |screen: &TermScreen| Reply::from(Ok(serde_json::to_value(screen).unwrap()));
    let mut held = Held::default();
    assert_eq!(held.news(7, step(1)), Outcome::Nothing, "nobody opened it");
    held.open(1, 7);
    assert_eq!(held.news(7, step(1)), Outcome::Nothing, "its first is on its way");
    held.reply(1, &reply(&screens[0]));
    assert_eq!(held.news(7, step(1)), Outcome::Shows(screens[1].clone()));
    assert_eq!(held.news(7, step(3)), Outcome::Lost);
    held.ask(2, 7);
    assert_eq!(held.news(7, step(4)), Outcome::Nothing);
    assert_eq!(held.reply(2, &reply(&screens[2])), Some((7, Outcome::Shows(screens[2].clone()))));
    assert_eq!(held.news(7, step(3)), Outcome::Shows(screens[3].clone()));

    // When there is none to be had, the app is told, as nobody else is.
    assert_eq!(held.news(7, step(1)), Outcome::Lost);
    held.ask(3, 7);
    assert!(!held.over(7), "the reply says how it is");
    assert_eq!(held.reply(3, &Err("gone".into()).into()), Some((7, Outcome::Failed("gone".into()))));
    assert!(!held.over(7) && !held.close(7));
    // A pane that was closed stays closed, whatever is still on its way.
    held.open(4, 7);
    assert!(held.close(7));
    assert_eq!(held.reply(4, &reply(&screens[0])), None);
    held.open(5, 7);
    held.unsent(5);
    assert!(!held.close(7));
}

#[test]
fn an_app_that_is_slow_gets_the_newest_of_each_pane() {
    let events = Events::default();
    let now = std::time::Duration::ZERO;
    for n in 1..=50 {
        events.show_term(1, screen(n, 0, &["one"]));
        events.show_term(2, screen(n, 0, &["two"]));
    }
    events.end_term(1, TermStatus::Closed);
    events.show_term(1, screen(51, 0, &["again"]));
    let term = |pane, n, text| Some(Event::Term { pane, screen: screen(n, 0, &[text]) });
    assert_eq!(events.next(now), term(1, 50, "one"));
    assert_eq!(events.next(now), term(2, 50, "two"));
    assert_eq!(events.next(now), Some(Event::TermStatus { pane: 1, status: TermStatus::Closed }));
    assert_eq!(events.next(now), term(1, 51, "again"));
    events.show_term(1, screen(52, 0, &[]));
    events.forget_term(1);
    assert_eq!(events.next(now), None);
}
