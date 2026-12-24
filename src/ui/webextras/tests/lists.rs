use super::*;

fn listed(v: &List, w: f32, h: f32) -> Drawn {
    drawn(1.0, |ui, out| draw_list(ui, out, Rect::new(10.0, 20.0, w, h), v, Hit::None, true))
}

#[test]
fn lists_keep_to_their_pane_and_their_rows_to_their_band() {
    for (n, v) in every_list().iter().enumerate() {
        for scale in [1.0, 2.0] {
            for (w, h) in WIDTHS.iter().flat_map(|w| [30.0, 90.0, 131.0, 260.0, 318.0, 447.0, 900.0].map(|h| (*w, h))) {
                let what = format!("list {n}, {w}x{h} at {scale}");
                let r = Rect::new(10.0, 20.0, w * scale, h * scale);
                let d = drawn(scale, |ui, out| draw_list(ui, out, r, v, Hit::ListRow(1), false));
                d.check(r, &what);
                let b = list_bands(r, v, scale, &mut Fake);
                let sheet = b.sheet.map_or(0.0, |s| s.h);
                if b.header.h + sheet > 0.0 {
                    assert!((b.header.h + sheet + b.rows.h - r.h).abs() < 0.01, "{what}: {b:?}");
                }
                for (at, hit) in &d.hits {
                    if matches!(hit, Hit::ListRow(_) | Hit::ListShow(_)) {
                        assert!(at.y >= b.rows.y - 0.01 && at.y + at.h <= b.rows.y + b.rows.h + 0.01, "{what}: {hit:?} {at:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_list_draws_only_the_rows_in_view() {
    let v = history(5000);
    let content = list_content_height(&v, 1.0);
    assert_eq!(content, 6.0 + 2.0 * 30.0 + 5000.0 * 32.0 + 8.0);
    for scroll in [0.0, 1000.0, 90_000.0, content] {
        let d = listed(&List { scroll, ..v.clone() }, 744.0, 500.0);
        let rows = d.hits.iter().filter(|h| matches!(h.1, Hit::ListRow(_))).count();
        assert!((11..=16).contains(&rows), "{scroll}: {rows}");
    }
    assert!(listed(&List { scroll: content, ..v.clone() }, 744.0, 500.0).has(Hit::ListRow(4999)), "the end can be reached");
    assert!(listed(&v, 744.0, 500.0).has(Hit::ListRow(0)));
}

#[test]
fn a_rows_place_is_where_it_is_drawn() {
    let v = history(60);
    let r = Rect::new(10.0, 20.0, 744.0, 900.0);
    let rows = list_bands(r, &v, 1.0, &mut Fake).rows;
    let d = listed(&v, r.w, r.h);
    for i in [0, 2, 3, 9] {
        let (y, h) = list_row_place(&v, i, 1.0).unwrap();
        let at = d.hits.iter().find(|x| x.1 == Hit::ListRow(i)).unwrap().0;
        assert_eq!((at.y, at.h), (rows.y + y, h), "row {i}");
    }
    assert_eq!(list_row_place(&v, 60, 1.0), None);
    for scale in [1.0, 2.0] {
        for i in [0, 1, 2, 3, 59] {
            let y = list_row_place(&v, i, scale).unwrap().0;
            assert_eq!((list_row_from(&v, y, scale), list_row_from(&v, y + 1.0, scale)), (i, i + 1), "row {i} at {scale}");
        }
        assert_eq!(list_row_from(&v, 0.0, scale), 0);
    }
    let (y, h) = list_row_place(&v, 59, 1.0).unwrap();
    assert_eq!(y + h + 8.0, list_content_height(&v, 1.0));
}

#[test]
fn the_history_has_days_times_and_marks() {
    let d = listed(&history(10), 744.0, 900.0);
    let t = d.text();
    for says in ["History", "Clear…", "Filter", "Today", "Yesterday", "14:06Present modesdocs.nyx.test/surface/modes"] {
        assert!(t.contains(says), "{says}: {t}");
    }
    assert!(d.has(Hit::ListFilter) && d.has(Hit::ListClear) && !d.has(Hit::ListShow(0)));
    assert!(d.quads.iter().any(|q| q.border == PURPLE), "an agent was there");
    let mine = List { days: vec![ListDay { name: "Today".into(), rows: vec![page("1:00", "A", "https://a.test/", false)] }], ..List::default() };
    assert!(!listed(&mine, 744.0, 900.0).quads.iter().any(|q| q.border == PURPLE || q.fill == PURPLE));
}

#[test]
fn bookmarks_have_no_headings_and_nothing_to_clear() {
    let d = listed(&bookmarks(), 744.0, 900.0);
    assert!(d.text().contains("Bookmarks") && d.text().contains("about:blank"), "{}", d.text());
    assert!(!d.has(Hit::ListClear) && d.has(Hit::ListRow(1)));
    assert_eq!(list_row_place(&bookmarks(), 0, 1.0), Some((6.0, 32.0)));
}

#[test]
fn the_downloads_say_their_state_and_show_the_chosen_file() {
    let d = listed(&files(), 744.0, 900.0);
    let t = d.text();
    for says in ["Downloads", "Clear", "report.pdf", "files.nyx.test", "8.4 MB", "The disk is full", "No longer there"] {
        assert!(t.contains(says), "{says}: {t}");
    }
    assert!(!t.contains("Clear…"));
    assert!(d.has(Hit::ListShow(0)) && d.has(Hit::ListRow(0)) && d.has(Hit::ListClear));
    assert_eq!(d.hits.iter().filter(|h| matches!(h.1, Hit::ListShow(_))).count(), 1, "only the chosen one");
    // And the one under the pointer, also when it is on the button.
    for hover in [Hit::ListRow(0), Hit::ListShow(0)] {
        let v = List { chosen: Some(1), ..files() };
        let d = drawn(1.0, |ui, out| draw_list(ui, out, Rect::new(10.0, 20.0, 744.0, 900.0), &v, hover, true));
        assert!(d.has(Hit::ListShow(0)) && d.has(Hit::ListRow(0)), "{hover:?}");
    }
    // There is no file to show.
    for chosen in [1, 2] {
        assert!(!listed(&List { chosen: Some(chosen), ..files() }, 744.0, 900.0).has(Hit::ListShow(chosen)));
    }
    let d = listed(&files(), 220.0, 900.0);
    assert!(d.has(Hit::ListShow(0)) && d.text().contains("…") && d.labels.iter().any(|l| l.color == DANGER), "{}", d.text());
    assert!(!listed(&List { kind: ListKind::Downloads, ..List::default() }, 744.0, 900.0).has(Hit::ListClear));
}

#[test]
fn an_empty_list_says_so() {
    let says = |kind, filter: &str| listed(&List { kind, filter: typed(filter), ..List::default() }, 430.0, 400.0).text();
    assert!(says(ListKind::History, "").contains("No history yet"));
    assert!(says(ListKind::Bookmarks, "").contains("No bookmarks yet"));
    assert!(says(ListKind::Downloads, "").contains("No downloads yet"));
    assert!(says(ListKind::History, "metal").contains("Nothing matches “metal”"));
}

#[test]
fn the_sheet_that_clears_asks_and_the_list_behind_it_waits() {
    let v = List { clear: Some(ALL), ..history(60) };
    for w in [220.0, 744.0] {
        let d = listed(&v, w, 600.0);
        let hits: Vec<Hit> = d.hits.iter().map(|h| h.1).collect();
        let all = [Hit::ClearHistory, Hit::ClearCookies, Hit::ClearCache, Hit::ClearAgents, Hit::ClearCancel, Hit::ClearGo];
        assert_eq!(hits, all, "{w}");
        assert!(d.caret.is_none(), "the filter has no keyboard");
    }
    // Nothing ticked: nothing to do. One store: nothing said of two.
    let d = shown(&Band::Clear(Clear { agents: None, ..Clear::default() }), 430.0, 1.0);
    assert!(!d.has(Hit::ClearGo) && d.has(Hit::ClearCancel) && !d.has(Hit::ClearAgents));
    assert!(!Clear { agents: Some(true), ..Clear::default() }.any());
    // Chrome's profile is cleared by itself, once it is ticked.
    assert!(!Clear { chrome: Some(false), ..Clear::default() }.any());
    assert!(Clear { chrome: Some(true), ..Clear::default() }.any());
    // In a short pane the question takes the header's place.
    let r = Rect::new(0.0, 0.0, 744.0, 230.0);
    let b = list_bands(r, &v, 1.0, &mut Fake);
    assert!(b.header.h == 0.0 && b.sheet.is_some(), "{b:?}");
    // In a shorter one it has no room, asked for or open already.
    let cramped = List { cramped: v.clear, clear: None, ..v.clone() };
    for (h, none) in [(230.0, false), (120.0, true)] {
        for v in [&v, &cramped] {
            assert_eq!(no_room(&mut ui(&mut Fake, 1.0), Rect { h, ..r }, v), none, "{h}");
        }
    }
    assert!(!no_room(&mut ui(&mut Fake, 1.0), Rect::default(), &history(3)), "nothing asked for");
}
