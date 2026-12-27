//! The pictures in a terminal: how they are written, that they stay with the rows,
//! and that one is sent when it is asked for.

use serde_json::json;

use super::mac::{LONG, refused};
use super::pictures::PNG;
use super::shell::{Studio, line};
use crate::delta::{Delta, News, news};
use crate::limits::{MAX_PICTURE, MAX_PICTURE_ID, MAX_TERM_PICTURES};
use crate::wire::{self, Call, FromMac};
use crate::{Event, Mime, Picture, Request, TermClip, TermHistory, TermLeftOut, TermPicture, TermScreen, Welcome, feature};

fn at(id: &str, row: i32, rows: u32) -> TermPicture {
    TermPicture { id: id.into(), row, col: 3, rows, cols: 24, width: 320, height: 200, ..TermPicture::default() }
}

fn screen(revision: u64, top: u64, pictures: Vec<TermPicture>) -> TermScreen {
    let lines = (top..top + 8).map(|n| line(&n.to_string())).collect();
    TermScreen { cols: 40, rows: 8, top, lines, revision, pictures, ..TermScreen::default() }.tidy()
}

fn delta(old: &TermScreen, new: &TermScreen) -> Delta {
    let News::Delta(delta) = news(old, new) else { panic!("all of it") };
    let mut shown = old.clone();
    assert!(delta.clone().apply(&mut shown));
    assert_eq!(&shown, new);
    delta
}

#[test]
fn they_are_written_as_the_document_says() {
    let clip = Some(TermClip { row: 0, col: 3, rows: 5, cols: 24 });
    let all = TermPicture { z: -1, fill: true, clip, ..at("9f3c", -3, 8) };
    let plain = json!({"id": "9f3c", "row": 11, "col": 3, "rows": 8, "cols": 24, "width": 320, "height": 200});
    assert_eq!(json!(at("9f3c", 11, 8)), plain);
    let full = json!({"id": "9f3c", "row": -3, "col": 3, "rows": 8, "cols": 24, "width": 320, "height": 200, "z": -1, "fill": true,
        "clip": {"row": 0, "col": 3, "rows": 5, "cols": 24}});
    assert_eq!(json!(all), full);
    assert_eq!(serde_json::from_value::<TermPicture>(plain.clone()).unwrap(), at("9f3c", 11, 8));

    let left_out = Some(TermLeftOut { count: 104, row: 12, col: 40 });
    let shown = TermScreen { pictures: vec![at("9f3c", 11, 8)], pictures_left_out: left_out, ..TermScreen::default() };
    let written = json!(shown);
    assert_eq!((&written["pictures"], &written["picturesLeftOut"]), (&json!([plain]), &json!({"count": 104, "row": 12, "col": 40})));
    let history = json!(TermHistory { pictures: shown.pictures.clone(), pictures_left_out: left_out, ..TermHistory::default() });
    assert_eq!((&history["pictures"], &history["picturesLeftOut"]), (&written["pictures"], &written["picturesLeftOut"]));
    // A screen without any is what it was before there were some, and one of a Mac
    // from before is read.
    let without = json!(TermScreen::default());
    assert!(without.get("pictures").is_none() && without.get("picturesLeftOut").is_none());
    assert_eq!(serde_json::from_value::<TermScreen>(without).unwrap(), TermScreen::default());

    let request = Request::TermPicture { pane: 7, picture: "9f3c".into(), max: 1200 };
    let written = json!({"t": "term_picture", "id": 4, "pane": 7, "picture": "9f3c", "max": 1200});
    assert_eq!(json!(Call { id: 4, request: &request }), written);
    assert_eq!(wire::read_call(written.to_string().as_bytes()), Some((4, Ok(request))));
    let new: Welcome = serde_json::from_str(r#"{"mac":"Studio","nyx":"0.3.0","proto":1,"features":["term","term_pictures"]}"#).unwrap();
    assert!(new.has(feature::TERM_PICTURES));
}

/// What a phone from before knows of a delta. It passes over the rest.
#[test]
fn a_phone_from_before_reads_what_it_knows() {
    #[derive(serde::Deserialize)]
    struct Before {
        base: u64,
        lines: Vec<serde_json::Value>,
    }
    let delta = delta(&screen(1, 0, vec![]), &screen(2, 0, vec![at("a", 1, 2)]));
    let message = serde_json::to_value(FromMac::Term { pane: 7, news: News::Delta(delta) }).unwrap();
    let before: Before = serde_json::from_value(message["delta"].clone()).unwrap();
    assert_eq!((before.base, before.lines.len()), (1, 0));
}

#[test]
fn what_moves_with_the_rows_is_not_sent_again() {
    let clipped = TermPicture { clip: Some(TermClip { row: 4, col: 3, rows: 1, cols: 24 }), ..at("b", 3, 3) };
    let old = screen(1, 10, vec![at("a", 1, 3), clipped.clone(), at("c", 0, 1)]);
    let moved = TermPicture { row: 1, clip: Some(TermClip { row: 2, col: 3, rows: 1, cols: 24 }), ..clipped };
    let new = screen(2, 12, vec![at("a", -1, 3), moved.clone(), at("c", -2, 1)]);
    assert_eq!(new.pictures.len(), 2, "one is above the screen");
    let changes = delta(&old, &new);
    assert_eq!((changes.scroll, changes.lines.len(), changes.pictures), (2, 2, None));

    // One came, one went, all went, and only one of them moved.
    let same = |pictures| TermScreen { revision: 3, pictures, ..new.clone() }.tidy();
    for pictures in [vec![at("a", -1, 3), moved, at("d", 5, 2)], vec![at("a", -1, 3)], vec![], vec![at("a", 2, 3)]] {
        let changes = delta(&new, &same(pictures.clone()));
        assert_eq!((changes.lines.len(), changes.pictures), (0, Some(pictures)));
    }
    assert!(!new.looks_like(&same(vec![])));
}

#[test]
fn a_clip_that_says_nothing_is_left_out_and_so_is_what_does_not_show() {
    let clip = |row, rows| Some(TermClip { row, col: 3, rows, cols: 24 });
    let with = |row, rows, clip| TermPicture { clip, ..at("a", row, rows) };
    let bad = [TermPicture { id: String::new(), ..at("", 0, 1) }, at(&"x".repeat(MAX_PICTURE_ID + 1), 0, 1), TermPicture { width: 0, ..at("a", 0, 1) }, TermPicture { cols: 0, ..at("a", 0, 1) }];
    let away = [at("a", 8, 1), at("a", -2, 2), with(0, 4, clip(-4, 4)), TermPicture { col: -24, ..at("a", 0, 1) }, at("a", i32::MIN, u32::MAX / 4)];
    assert_eq!(screen(1, 0, [bad.to_vec(), away.to_vec()].concat()).pictures, []);
    let kept = [with(-2, 4, clip(0, 2)), with(6, 4, clip(6, 4)), with(0, 4, clip(1, 2))];
    assert_eq!(screen(1, 0, kept.to_vec()).pictures, [at("a", -2, 4), at("a", 6, 4), with(0, 4, clip(1, 2))]);
}

/// A program that shows a folder of pictures.
#[test]
fn of_too_many_the_first_are_told_and_where_the_others_begin() {
    let many = |rows: i32| (0..rows * 20).rev().map(|n| TermPicture { col: n % 20 * 2, z: n % 3, cols: 2, ..at(&n.to_string(), n / 20, 1) });
    let shown = screen(1, 0, many(8).collect());
    assert_eq!(shown.pictures.len(), MAX_TERM_PICTURES);
    assert!(shown.pictures.iter().all(|one| one.row < 5) && shown.pictures[0].id == "99", "in their order");
    assert_eq!(shown.pictures_left_out, Some(TermLeftOut { count: 60, row: 5, col: 0 }));
    // It can be said by the host, which knows of more.
    let said = Some(TermLeftOut { count: 4000, row: 5, col: 0 });
    assert_eq!(TermScreen { pictures_left_out: said, ..shown.clone() }.tidy().pictures_left_out, said);
    let next = TermScreen { revision: 2, pictures: shown.pictures.clone(), pictures_left_out: None, ..shown.clone() };
    assert_eq!(delta(&shown, &next).pictures.map(|all| all.len()), Some(MAX_TERM_PICTURES));
}

#[test]
fn those_of_the_history_are_counted_from_its_first_line() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    (0..40).for_each(|n| mac.print(7, &n.to_string()));
    *mac.shell.pictures.lock().unwrap() = vec![(12, at("a", 0, 4))];
    let page = |before, count| session.term_history(7, before, count, LONG).unwrap();
    let rows = |page: &TermHistory| page.pictures.iter().map(|one| one.row).collect::<Vec<_>>();
    assert_eq!((page(20, 10).first, rows(&page(20, 10))), (10, vec![2]));
    assert_eq!((rows(&page(14, 4)), rows(&page(30, 16)), rows(&page(12, 5))), (vec![2], vec![-2], vec![]));
    // Lines that are left out for being too long do not move it.
    let long = "x".repeat(2_500_000);
    mac.shell.panes.lock().unwrap().get_mut(&7).unwrap().lines[10] = long.clone();
    mac.shell.panes.lock().unwrap().get_mut(&7).unwrap().lines[11] = long;
    let cut = page(20, 10);
    assert_eq!((cut.first, rows(&cut)), (15, vec![-3]));
}

#[test]
fn one_is_sent_when_it_is_asked_for() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    session.term_open(7, LONG).unwrap();
    mac.follow(&session, 7);
    *mac.shell.pictures.lock().unwrap() = vec![(0, at("a", 0, 4))];
    mac.print(7, "here");
    let Some(Event::Term { screen, .. }) = session.next_event(LONG) else { panic!("no screen") };
    assert_eq!(screen.pictures, [at("a", 0, 4)]);
    let got = session.term_picture(7, "a", 1200, LONG).unwrap();
    assert_eq!(got, Picture { mime: Mime::Png, data: PNG.into(), width: 3, height: 2 });
    assert_eq!(mac.host.done.lock().unwrap().last().unwrap(), "a in 7 at 1200");

    let done = mac.host.done.lock().unwrap().len();
    assert!(refused(session.term_picture(7, &"x".repeat(MAX_PICTURE_ID + 1), 1200, LONG)).contains("too long"));
    assert!(refused(session.term_picture(7, "a", 0, LONG)).contains("from 1 to 8192 pixels"));
    assert_eq!(mac.host.done.lock().unwrap().len(), done, "neither reached the app");
    *mac.shell.picture.lock().unwrap() = vec![7; MAX_PICTURE + 1];
    assert!(refused(session.term_picture(7, "a", 1200, LONG)).contains("too large to send"));
    *mac.host.refusal.lock().unwrap() = Some("it is gone".into());
    assert_eq!(refused(session.term_picture(7, "a", 1200, LONG)), "it is gone");
}

#[test]
fn an_app_without_them_says_so() {
    let mac = super::mac::Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    assert_eq!(refused(session.term_picture(7, "a", 1200, LONG)), "this NyX does not show the pictures in a terminal");
}
