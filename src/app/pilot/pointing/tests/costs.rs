//! What Pilot costs: that nothing is due while nothing happens, and how long
//! a move of the pointer and a frame take.

use std::hint::black_box;

use super::super::super::sources::{over, pick, tests::{at, web::{SPOT, spot}}};
use super::*;
use crate::browsing::Profile;
use crate::gitpanel::pointing::tests::{Bench, lines};
use crate::pilot::motion;
use crate::pilot::web::tests::{button, seen};
use crate::render::RealMeasure;
use crate::scene::{Font, Measure};
use crate::ui::pilotbar::tests::built_by;

/// All that a window with `pilot` open waits for. A window without one waits
/// for nothing of Pilot's: each of these goes by the drafts that are open.
fn is_idle(pilot: &mut Pilot, desk: &mut Desk) {
    let (began, shown) = (desk.now, view(pilot, desk, None));
    let pins: Vec<u64> = pilot.pins_in(desk.ids[2]).collect();
    for later in [0, 1, 60, 3600].map(Duration::from_secs) {
        let now = desk.now + later;
        // `App::pilot_due`: the pointer that moves, and the look for an agent
        // that printed something.
        assert_eq!(due_in(pilot, &desk.panes, now), (false, None), "{later:?}");
        // `App::dictation_due`: words that are still to come. `App::pages_due`
        // has what a page was asked and did not answer.
        assert_eq!(pilot.forget_late(now), (false, None), "{later:?}");
        assert!(!pilot.waits(), "{later:?}");
        // Nor is a page asked anything.
        let web = desk.web(2);
        assert_eq!(web.sees.due(web.page.document(), Some(&pins), now), None, "{later:?}");
    }
    // And a frame drawn for something else has nothing new of it, so that the
    // interface is not laid out again.
    desk.now += Duration::from_secs(3600);
    assert_eq!(view(pilot, desk, None), shown);
    desk.now = began;
}

#[test]
fn nothing_is_due_while_nothing_happens() {
    let mut desk = Desk::project("idle", 3);
    print(&desk, 1, "\x1b[2J\x1b[3J\x1b[H$ cargo test\r\ntest_login failed\r\nok");
    desk.browse(2, Profile::Person, None);
    desk.start(0, "claude", "a", MARKED);

    let mut pilot = desk.draft("");
    is_idle(&mut pilot, &mut desk);
    // With a draft, and something pinned in each.
    pilot.edit(crate::pilot::Edit::Insert("why?".into()));
    assert_eq!(desk.click(&mut pilot, 1, 3, 1), Picked::At(Slot::A));
    desk.tap(&mut pilot, 2, button(1, "Sign in"));
    is_idle(&mut pilot, &mut desk);
    // While all of it shows, and once it is given.
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    is_idle(&mut pilot, &mut desk);
    let text = pilot.reviewed().unwrap().text().text().to_string();
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
    is_idle(&mut pilot, &mut desk);

    // The agent points at both: the pointer goes from one to the other, and
    // from then on it rests.
    for reference in text.split_whitespace().filter_map(Ref::parse) {
        let ask = ask(&desk, 0, &["point", reference.as_str(), "here"]);
        assert_eq!(answer_in([(0, &mut pilot, desk.on())].into_iter(), &ask, desk.now, false), (Ok(()), Some(0)));
    }
    assert!(due_in(&mut pilot, &desk.panes, desk.now).1.is_some(), "it is on its way");
    desk.now += LATER;
    assert_eq!(due_in(&mut pilot, &desk.panes, desk.now), (true, None), "and is drawn once more where it stays");
    assert_eq!(view(&pilot, &desk, None).ghosts.len(), 2);
    is_idle(&mut pilot, &mut desk);
    assert_eq!(view(&pilot, &desk, None).ghosts.len(), 2);
}

/// The text as the app measures it, which keeps what it measured (`Gpu`).
struct Kept(RealMeasure, HashMap<(String, Font, u32), f32>);

impl Measure for Kept {
    fn text_width(&mut self, text: &str, font: Font, size: f32) -> f32 {
        *self.1.entry((text.into(), font, size.to_bits())).or_insert_with(|| self.0.text_width(text, font, size))
    }
}

/// The median of 7 runs of `count` calls each, a call in microseconds.
fn median(count: usize, mut call: impl FnMut(usize)) -> f64 {
    let mut runs: Vec<f64> = (0..7)
        .map(|_| {
            let start = Instant::now();
            (0..count).for_each(&mut call);
            start.elapsed().as_secs_f64() * 1e6 / count as f64
        })
        .collect();
    runs.sort_by(f64::total_cmp);
    runs[runs.len() / 2]
}

/// What Pilot adds to a move of the pointer, with it closed and open, and to a
/// frame: the median of 7 runs of many calls each. `App` needs a window, so
/// these are the functions that `App::cursor_moved`, `App::update_chrome` and
/// `App::pilot_view` call for it, over real terminals and a real diff. Run
/// with `cargo test --release --bin nyx pilot_pointer_speed -- --ignored --nocapture`.
#[test]
#[ignore = "prints how long the pointer takes; run with --release and --nocapture"]
fn pilot_pointer_speed() {
    const MOVES: usize = 2_000;
    let mut desk = Desk::project("speed", 4);
    // Shell 1 has all the scrollback there is by default, of lines that take
    // three rows each; shell 2 as much, of one line that never ends.
    let scrollback = Config::default().scrollback;
    print(&desk, 1, "\x1b[2J\x1b[3J\x1b[H");
    for n in 0..scrollback / 3 + 100 {
        print(&desk, 1, &format!("{n:06} {}\r\n", "a word or two of it ".repeat(9)));
    }
    print(&desk, 2, "\x1b[2J\x1b[3J\x1b[H");
    (0..scrollback + 100).for_each(|_| print(&desk, 2, &"0123456789".repeat(8)));
    for n in [1, 2] {
        let kept = desk.pane(n).term.lock().term.history_len();
        assert!(kept >= scrollback - 24, "{kept}");
    }
    // The Git panel has a file with 3,000 new lines.
    let mut bench = Bench::new("speed");
    bench.write("src/other.rs", &lines(3_000).iter().map(|line| format!("{line} // new\n")).collect::<String>());
    bench.read();
    bench.open("src/other.rs", 0);
    let rows = bench.shown().rows;
    desk.git = Some(bench);
    desk.browse(3, Profile::Person, None);
    desk.start(0, "claude", "a", MARKED);

    let cell = |n: usize, i: usize| at(n, i * 7 % 80, i * 5 % 24);
    let on_diff = |i: usize| (rows.x + rows.w * ((i * 7 % 80) as f32 + 0.5) / 80.0, rows.y + rows.h * ((i * 5 % 40) as f32 + 0.5) / 40.0);
    let per = |what: &str, us: f64| println!("{what:<58} {us:>9.3} µs");

    // Closed: what `cursor_moved` asks before it knows that. `aim_at_pages`
    // goes over the panes, and has each page forget the pointer.
    let closed: Option<Pilot> = None;
    let (ids, wid) = (desk.ids.clone(), desk.pane(0).window);
    let took = median(MOVES, |i| {
        let picks = || black_box(&closed).as_ref().is_some_and(Pilot::picks);
        black_box((picks(), picks(), picks(), picks()));
        let pages: Vec<u64> = desk.panes.iter().filter(|(_, p)| p.window == wid && p.web.is_some()).map(|(&id, _)| id).collect();
        for id in pages {
            let web = desk.panes.get_mut(&id).and_then(|p| p.web.as_mut()).unwrap();
            web.sees.aim(None);
            let wanted: Vec<u64> = closed.iter().flat_map(|pilot| pilot.pins_in(id)).collect();
            black_box(web.sees.due(web.page.document(), Some(&wanted), Instant::now()));
        }
        black_box(motion(picks(), Hit::None, Some(ids[i % 4]), None));
    });
    per("closed: a move, with a page among 4 panes", took);

    // Open: what a click would pick, which is looked for at each move.
    let mut pilot = desk.draft("why?");
    for (n, what) in [(1, "open: a move over a terminal, full scrollback"), (2, "open: the same in one line that never ends")] {
        assert!(over(&pilot, desk.on(), Place::Pane(ids[n]), cell(n, 1)).is_some());
        per(what, median(MOVES, |i| drop(black_box(over(&pilot, desk.on(), Place::Pane(ids[n]), cell(n, i))))));
    }
    assert!(over(&pilot, desk.on(), Place::Git, on_diff(1)).is_some());
    per("open: a move over a diff of 3,000 lines", median(MOVES / 10, |i| drop(black_box(over(&pilot, desk.on(), Place::Git, on_diff(i))))));
    // The page's own part, to find the element, is in its process: it said
    // what is under the pointer.
    let page = spot(3);
    let web = desk.web(3);
    web.sees.aim(Some((SPOT[0], SPOT[1])));
    let under = crate::pagescript::pilot::Over { rows: vec![SPOT], pin: None };
    web.sees.hear(web.page.document(), crate::pagescript::pilot::Seen { over: Some(under), ..seen("doc1", 1, &[]) });
    assert!(over(&pilot, desk.on(), Place::Pane(ids[3]), (page.x + 5.0, page.y + 5.0)).is_some());
    per(
        "open: a move over a page, without what the page does",
        median(MOVES, |i| {
            let pos = (page.x + (i % 100) as f32, page.y + 5.0);
            let web = desk.web(3);
            let aim = web.for_pilot(ids[3]).point(pos);
            web.sees.aim(aim);
            black_box(web.sees.due(web.page.document(), Some(&[]), Instant::now()));
            black_box(over(&pilot, desk.on(), Place::Pane(ids[3]), pos));
        }),
    );

    // An agent points at a line of the terminal and at one of the diff, and
    // rests: each frame looks where they are, also one drawn for other output.
    assert_eq!(pick(&mut pilot, desk.on(), Place::Pane(ids[1]), at(1, 3, 10)), Picked::At(Slot::A));
    assert_eq!(pick(&mut pilot, desk.on(), Place::Git, on_diff(20)), Picked::At(Slot::B));
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    let text = pilot.reviewed().unwrap().text().text().to_string();
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
    let mut pilots = [pilot];
    for reference in text.split_whitespace().filter_map(Ref::parse) {
        assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", reference.as_str(), "it is made here"])), (Ok(()), Some(0)));
    }
    let [mut pilot] = pilots;
    let shown = view(&pilot, &desk, None);
    assert_eq!(shown.ghosts.len(), 2);
    let took = median(MOVES / 10, |_| {
        sources::follow_in(&mut pilot, desk.on(), desk.now);
        lose_in(&mut pilot, desk.on(), desk.now);
        assert!(view(&pilot, &desk, Some(&shown)) == shown);
    });
    per("a frame while two marks rest: where they are", took);
    let measure = &mut Kept(RealMeasure::new(), HashMap::new());
    let without = median(MOVES / 10, |_| drop(black_box(built_by(1700.0, None, measure))));
    let with = median(MOVES / 10, |_| drop(black_box(built_by(1700.0, Some(&shown), measure))));
    per("a layout of the interface, when something of it changed", without);
    per("the same with Pilot, its strip and both marks", with);
}
