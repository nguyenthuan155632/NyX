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
