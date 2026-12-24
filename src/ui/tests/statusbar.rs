//! The status bar.

use super::*;

#[test]
fn agents_get_their_own_colour() {
    assert_ne!(agent_color("claude"), agent_color("codex"));
    assert_ne!(agent_color("claude"), agent_color("vim"));
    assert_eq!(agent_color("vim"), agent_color("cargo"));
}

/// Status bar labels as (x, right edge, text), left to right. The mark
/// is three labels on top of each other; it is listed once.
fn status_labels(l: &Layout, h: f32) -> Vec<(f32, f32, String)> {
    let mut out: Vec<(f32, f32, String)> = labels(&l.under)
        .into_iter()
        .filter(|lb| lb.y > h - STATUS_H * 2.0)
        .map(|lb| (lb.x, lb.x + Fake.text_width(&lb.text, lb.font, lb.size), lb.text.clone()))
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.dedup_by(|a, b| a.2 == LOGO && b.2 == LOGO);
    out
}

fn status_texts(w: f32, status: &StatusInfo) -> Vec<String> {
    let l = build(&state(w, 1000.0, &[], status), &mut Fake);
    status_labels(&l, 1000.0).into_iter().map(|i| i.2).collect()
}

/// Quads of the status bar that are `w` wide, at scale 2.
fn status_quads(l: &Layout, w: f32) -> Vec<&Quad> {
    l.under
        .iter()
        .filter_map(|p| match p {
            Prim::Quad(q) if q.rect.y > 1000.0 - STATUS_H * 2.0 => Some(q),
            _ => None,
        })
        .filter(|q| (q.rect.w - w).abs() < 0.01)
        .collect()
}

#[test]
fn segment_parts_become_texts_and_gauges() {
    assert_eq!(percent("ctx 51%"), Some(51.0));
    assert_eq!(percent("5h 6.5%"), Some(6.5));
    assert_eq!(percent("7d 100%"), Some(100.0));
    assert_eq!(percent("%"), None);
    assert_eq!(percent("Opus"), None);
    let g = |name: &str, value: &str, pct| {
        Some(Item::Gauge { name: name.into(), value: value.into(), pct })
    };
    assert_eq!(gauge("7d 4%"), g("7d", "4%", 4.0));
    assert_eq!(gauge("5h 6.5%"), g("5h", "6.5%", 6.5));
    assert_eq!(gauge("82%"), g("", "82%", 82.0));
    assert_eq!(gauge("ctx 51% used"), g("ctx", "51% used", 51.0));
    assert_eq!(gauge("$16.91"), None);

    // Texts first, then the gauges: name, bar, value.
    let status = StatusInfo {
        segments: vec!["Fable 5.2 · ctx 51% · $16.91 · 7d 85%".into()],
        ..StatusInfo::default()
    };
    let l = build(&state(2400.0, 1000.0, &[], &status), &mut Fake);
    let items = status_labels(&l, 1000.0);
    let texts: Vec<&str> = items.iter().map(|i| i.2.as_str()).collect();
    assert_eq!(texts, [LOGO, "Fable 5.2", "$16.91", "ctx", "51%", "7d", "85%", "0.00 ms"]);
    for pair in items.windows(2) {
        assert!(pair[0].1 <= pair[1].0 + 0.5, "{pair:?}");
    }
    let color = |text: &str| labels(&l.under).into_iter().find(|lb| lb.text == text).unwrap().color;
    assert_eq!(color("Fable 5.2"), SEGMENT_ACCENTS[0]);
    assert_eq!(color("$16.91"), BAR_TEXT);
    assert_eq!(color("51%"), BAR_MINT);
    assert_eq!(color("85%"), ORANGE);
    // Two tracks, and a fill as long as each percentage.
    let track = GAUGE_W * 2.0;
    assert_eq!(status_quads(&l, track).len(), 2);
    assert_eq!(status_quads(&l, track * 0.51).len(), 1);
    assert_eq!(status_quads(&l, track * 0.85).len(), 1);
}

/// A segment with right-to-left text is one label: its parts cannot be
/// placed by the width of the (logical) text before them.
#[test]
fn right_to_left_segments_are_drawn_whole() {
    assert!(has_rtl("שלום"));
    assert!(has_rtl("ctx · مرحبا"));
    assert!(!has_rtl("Fable 5.2 · ctx 51% · 日本"));
    let segment = "עברית · ctx 51% · $1.20";
    let status = StatusInfo {
        segments: vec![segment.into(), "Fable · ctx 5%".into()],
        ..StatusInfo::default()
    };
    let texts = status_texts(2400.0, &status);
    assert_eq!(texts.iter().filter(|t| t.as_str() == segment).count(), 1, "{texts:?}");
    assert!(!texts.iter().any(|t| t == "עברית" || t == "51%"), "{texts:?}");
    // Left-to-right segments still get their parts.
    assert!(texts.iter().any(|t| t == "Fable") && texts.iter().any(|t| t == "5%"), "{texts:?}");
}

#[test]
fn the_bar_gives_way_in_steps() {
    let status = StatusInfo {
        branch: Some("main".into()),
        process: Some("claude".into()),
        segments: vec!["Fable 5.2 · $0.00 · 7d 4%".into()],
        cols: 100,
        lines: 30,
        frame_ms: 0.41,
        ..StatusInfo::default()
    };
    let has_bar = |w: f32| {
        let l = build(&state(w, 1000.0, &[], &status), &mut Fake);
        !status_quads(&l, GAUGE_W * 2.0).is_empty()
    };
    let full = [LOGO, "main", "claude", "Fable 5.2", "$0.00", "7d", "4%", "100×30", "0.41 ms"];
    // Everything, with the gauge's bar.
    assert_eq!(status_texts(2000.0, &status), full);
    assert!(has_bar(2000.0));
    // The bar goes first.
    assert_eq!(status_texts(1260.0, &status), full);
    assert!(!has_bar(1260.0));
    // Narrow: the program, the cost and the readouts go, and the
    // percentage moves to the right.
    let narrow = status_texts(1100.0, &status);
    assert_eq!(narrow, [LOGO, "main", "Fable 5.2", "7d", "4%"]);
    assert!(!has_bar(1100.0));
    let l = build(&state(1100.0, 1000.0, &[], &status), &mut Fake);
    let last = status_labels(&l, 1000.0).pop().unwrap();
    assert!(last.1 > 1100.0 - 80.0, "{last:?}");
}

/// What NyX says is read in the narrowest window: the rest makes room.
#[test]
fn what_nyx_says_has_the_bar_to_itself() {
    let says = "Agents open new pages in Chrome, where they act without asking you";
    let mut status = StatusInfo {
        branch: Some("feature/a-very-long-branch-name-indeed".into()),
        process: Some("claude".into()),
        segments: vec!["Fable 5.2 · ctx 51% · 7d 85%".into(); 3],
        cols: 120,
        lines: 40,
        says: Some(says.into()),
        ..StatusInfo::default()
    };
    assert_eq!(status_texts(1600.0, &status), [LOGO, says]);
    // 360 points, the narrowest: what is cut is not the engine.
    let narrow = status_texts(720.0, &status);
    assert!(narrow.len() == 2 && narrow[1].starts_with("Agents open new pages in Chrome") && narrow[1].ends_with('…'), "{narrow:?}");
    // Right to left or with a percentage, it is one text all the same.
    status.says = Some("51% · שלום".into());
    assert_eq!(status_texts(1600.0, &status), [LOGO, "51% · שלום"]);
    for w in [120.0, 20.0] {
        assert!(status_labels(&build(&state(w, 1000.0, &[], &status), &mut Fake), 1000.0).iter().all(|i| i.1 <= w + 0.5));
    }
}

#[test]
fn status_items_never_overlap() {
    let mut status = StatusInfo {
        branch: Some("feature/a-very-long-branch-name-indeed".into()),
        changed: 12,
        process: Some("cargo".into()),
        command: Some(("✓ 3.1s".into(), false)),
        says: None,
        voice: None,
        language: Some("VI".into()),
        segments: (0..8).map(|i| format!("segment {i} {}", "word ".repeat(15))).collect(),
        cols: 120,
        lines: 40,
        pane_count: 2,
        glass: Some((0.8, 24.0)),
        frame_ms: 1.25,
    };
    for w in [6000.0, 3000.0, 1600.0, 900.0, 400.0, 120.0, 20.0] {
        for glass in [Some((0.8, 24.0)), None] {
            status.glass = glass;
            let l = build(&state(w, 1000.0, &[], &status), &mut Fake);
            let items = status_labels(&l, 1000.0);
            for pair in items.windows(2) {
                assert!(pair[0].1 <= pair[1].0 + 0.5, "{w}: {pair:?}");
            }
            assert!(items.iter().all(|i| i.0 >= 0.0 && i.1 <= w + 0.5), "{w}: {items:?}");
            let has_fill = items.iter().any(|i| i.2.starts_with("fill "));
            assert!(!has_fill || glass.is_some());
        }
    }
    // NyX's own items stay whole; long segments are cut, and those
    // that would get too narrow are dropped from the last key.
    status.glass = Some((0.8, 24.0));
    let texts = status_texts(3000.0, &status);
    for t in ["cargo", "✓ 3.1s", "2 panes", "fill 80%", "blur 24px", "120×40", "1.25 ms"] {
        assert!(texts.iter().any(|x| x == t), "{t} in {texts:?}");
    }
    assert!(texts.iter().any(|t| t.starts_with("feature/") && t.ends_with("±12")), "{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with("segment 0") && t.ends_with('…')));
    assert!(!texts.iter().any(|t| t.starts_with("segment 7")));
    // Narrow: the branch and the segments' names, cut to share the room.
    let texts = status_texts(1600.0, &status);
    assert!(texts.iter().any(|t| t.starts_with("feature/") && t.ends_with('…')), "{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with("segment 0")), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "cargo" || t == "1.25 ms"), "{texts:?}");
    // Nothing to say: no placeholders.
    assert_eq!(status_texts(1600.0, &StatusInfo::default()), [LOGO, "0.00 ms"]);
}

#[test]
fn voice_shows_what_it_hears() {
    use crate::voice::Shown;
    let status = |listening, partial: &str| StatusInfo {
        voice: Some(Shown { listening, partial: partial.into(), bar: true }),
        branch: Some("main".into()),
        ..StatusInfo::default()
    };
    assert_eq!(status_texts(2400.0, &status(false, "")), [LOGO, "Voice…", "main", "0.00 ms"]);
    assert_eq!(status_texts(2400.0, &status(true, "")), [LOGO, "● Listening", "main", "0.00 ms"]);
    assert_eq!(status_texts(2400.0, &status(true, "git status")), [LOGO, "● Listening", "git status", "main", "0.00 ms"]);
    // Long, it keeps its newest words, as many as there is room for.
    let long = format!("{}và chạy lại test", "một câu rất dài ".repeat(30));
    for w in [2400.0, 1400.0, 1100.0] {
        let texts = status_texts(w, &status(true, &long));
        assert_eq!(texts[1], "● Listening", "{w}: {texts:?}");
        let said = texts.iter().find(|t| t.starts_with('…')).unwrap_or_else(|| panic!("{w}: {texts:?}"));
        assert!(said.ends_with("test"), "{w}: {said}");
    }
    // NyX's own words go over it, but not over a microphone that is on.
    let says = StatusInfo { says: Some("Voice: gone".into()), ..status(true, "git") };
    assert_eq!(status_texts(2400.0, &says), [LOGO, "● Listening", "Voice: gone"]);
    let off = StatusInfo { voice: None, ..says };
    assert_eq!(status_texts(2400.0, &off), [LOGO, "Voice: gone"]);
}

#[test]
fn words_typed_in_the_terminal_as_they_are_said_take_no_room_in_the_bar() {
    use crate::voice::Shown;
    let status = |partial: &str, bar| StatusInfo {
        voice: Some(Shown { listening: true, partial: partial.into(), bar }),
        branch: Some("main".into()),
        ..StatusInfo::default()
    };
    let branch = |status: &StatusInfo| {
        let l = build(&state(2400.0, 1000.0, &[], status), &mut Fake);
        status_labels(&l, 1000.0).into_iter().find(|i| i.2 == "main").unwrap().0
    };
    for w in [2400.0, 1400.0, 1100.0] {
        assert_eq!(status_texts(w, &status("git status", false)), [LOGO, "● Listening", "main", "0.00 ms"], "{w}");
    }
    // The branch is right after the mark, wherever the words are shown it
    // is further on.
    assert_eq!(branch(&status("git status", false)), branch(&status("", false)));
    assert!(branch(&status("", false)) < branch(&status("", true)));
}

#[test]
fn a_cut_at_the_start_keeps_accents_on_their_letters() {
    let partial = "e\u{301}".repeat(400);
    let status = StatusInfo { voice: Some(crate::voice::Shown { listening: true, partial, bar: true }), ..StatusInfo::default() };
    let texts = status_texts(1400.0, &status);
    let said = texts.iter().find(|t| t.starts_with('…')).unwrap();
    assert_eq!(said.chars().nth(1), Some('e'), "{said}");
}

#[test]
fn the_language_of_voice_is_a_button_that_gives_way_early() {
    let mut status = StatusInfo {
        branch: Some("main".into()),
        language: Some("VI".into()),
        segments: vec!["Fable 5.2 · $0.00 · 7d 4%".into()],
        ..StatusInfo::default()
    };
    let button = |w: f32, status: &StatusInfo| {
        let l = build(&state(w, 1000.0, &[], status), &mut Fake);
        let rect = l.hits.iter().find(|(_, h)| *h == Hit::VoiceLanguage).map(|(r, _)| *r);
        let text = status_labels(&l, 1000.0).into_iter().find(|i| rect.is_some_and(|r| r.x < i.0 && i.1 < r.x + r.w));
        assert_eq!(rect.is_some(), text.is_some(), "{w}: shown and clicked together");
        assert!(rect.is_none_or(|r| r.x > 0.0 && r.x + r.w < w - BAR_MARGIN * 2.0), "{w}: {rect:?}");
        text.map(|t| t.2)
    };
    // Last on the right, so that nothing there moves it.
    assert_eq!(status_texts(2400.0, &status).last().unwrap(), "Voice VI");
    // First its code alone, then nothing.
    let mut seen = Vec::new();
    for w in (20..2400).rev().step_by(20) {
        let now = match button(w as f32, &status).as_deref() {
            Some("Voice VI") => 2,
            Some("VI") => 1,
            None => 0,
            other => panic!("{other:?}"),
        };
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        if now == 0 {
            // What was there before it is not cut for it.
            let texts = status_texts(w as f32, &status);
            status.language = None;
            assert_eq!(texts, status_texts(w as f32, &status), "{w}");
            status.language = Some("VI".into());
        }
    }
    assert!(seen.starts_with(&[2, 1]) && seen.last() == Some(&0), "{seen:?}");
    // What NyX says has the bar to itself.
    status.says = Some("Voice: gone".into());
    assert_eq!(button(2400.0, &status), None);
}

#[test]
fn what_is_being_said_shows_and_nothing_moves_or_goes_for_it() {
    use crate::voice::Shown;
    for segments in [1, 2, 3] {
        let mut status = StatusInfo {
            branch: Some("feature/voice".into()),
            process: Some("claude".into()),
            segments: vec!["Fable 5.2 · ctx 51% · $16.91 · 5h 12% · 7d 85%".into(); segments],
            language: Some("VI".into()),
            cols: 120,
            lines: 40,
            pane_count: 2,
            ..StatusInfo::default()
        };
        for w in [1280.0, 1440.0, 1600.0] {
            let mut bar = |partial: &str| {
                status.voice = Some(Shown { listening: true, partial: partial.into(), bar: true });
                status_labels(&build(&state(w * 2.0, 1000.0, &[], &status), &mut Fake), 1000.0)
            };
            let empty = bar("");
            assert!(segments == 3 || empty.iter().any(|i| i.2 == "feature/voice"), "{w}, {segments}: {empty:?}");
            for long in ["git", &"một câu rất dài ".repeat(30)] {
                let mut said = bar(long);
                let words = said.iter().find(|i| i.2 == "git" || i.2.starts_with('…') && i.2.chars().count() >= 24);
                assert!(words.is_some_and(|i| i.0 < 400.0 * 2.0), "{w}, {segments}: {said:?}");
                said.retain(|i| !(long.starts_with(&i.2) || i.2.starts_with('…')));
                assert_eq!(said, empty, "{w}, {segments}");
            }
        }
    }
}

#[test]
fn a_microphone_that_is_on_shows_in_the_smallest_window() {
    let voice = crate::voice::Shown { listening: true, partial: "xin chào".into(), bar: true };
    let mut status = StatusInfo {
        branch: Some("feature/a-very-long-branch-name-indeed".into()),
        process: Some("claude".into()),
        segments: vec!["Fable 5.2 · ctx 51% · $16.91 · 5h 12% · 7d 85%".into(); 4],
        language: Some("VI".into()),
        voice: Some(voice),
        ..StatusInfo::default()
    };
    for says in [None, Some("Voice types into a terminal: click one, then speak".to_string())] {
        status.says = says;
        for w in (360..1600).step_by(20) {
            let texts = status_texts(w as f32 * 2.0, &status);
            assert!(texts.iter().any(|t| t == "● Listening"), "{w}: {texts:?}");
        }
    }
}

/// Starting, listening and ending take the same room.
#[test]
fn the_bar_changes_once_as_voice_turns_on() {
    let mut status = StatusInfo { branch: Some("main".into()), segments: vec!["Fable 5.2 · 7d 4%".into()], ..StatusInfo::default() };
    let mut bar = |listening| {
        status.voice = Some(crate::voice::Shown { listening, partial: String::new(), bar: true });
        let mut items = status_labels(&build(&state(2560.0, 1000.0, &[], &status), &mut Fake), 1000.0);
        items.retain(|i| i.2 != "Voice…" && i.2 != "● Listening");
        items
    };
    assert_eq!(bar(false), bar(true));
}
