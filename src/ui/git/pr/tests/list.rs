use super::*;

fn row() -> Row {
    Row {
        icon: Icon::PullRequest,
        tone: Tone::Mint,
        title: "Add fuzzy history palette (⌃R) with per-directory ranking".into(),
        number: "#418".into(),
        age: "2h".into(),
        draft: false,
        avatar: "you".into(),
        author: Some("you".into()),
        branches: "feat/history-palette".into(),
        base: "→ main".into(),
        files: Some("43 files".into()),
        checks: Cell { icon: Some(Icon::Cross), tone: Tone::Danger, text: "17".into(), mono: true },
        review: Cell { icon: Some(Icon::Clock), tone: Tone::Dim, text: "Review pending".into(), mono: false },
        comments: Some(Cell { icon: Some(Icon::Comment), tone: Tone::Dim, text: "6".into(), mono: true }),
        comments_column: true,
    }
}

#[test]
fn rows_stay_in_their_rect() {
    let attention = AttentionRow {
        icon: Icon::Cross,
        tone: Tone::Danger,
        title: "Move PTY reads off the main thread".into(),
        number: "#409".into(),
        age: "3h".into(),
        author: "Kenji Mori".into(),
        avatar: "Kenji Mori".into(),
        reason: ChipView { text: "Checks failing".into(), style: ChipStyle::Word, tone: Tone::Danger, ..ChipView::default() },
    };
    let head = Head {
        chips: (0..5).map(|k| FilterChip { label: format!("Filter {k}"), short: String::new(), count: Some(k * 7), key: (k + 1).to_string(), selected: k == 0, action: k as u8 }).collect(),
        meta: vec![Span::plain("Updated 2m ago · 7 open · ").tone(Tone::Dim), Span::mono("nyx-term/nyx on GitHub").tone(Tone::Dim)],
        sort: None,
    };
    let lines = [
        Line::Row(row()),
        Line::Row(Row { draft: true, comments: None, author: None, ..row() }),
        Line::Attention(attention),
        Line::Head(head),
        Line::More("Loading more…".into()),
    ];
    for s in [1.0, 2.0] {
        for w in [120.0, 260.0, 420.0, 900.0] {
            for l in &lines {
                for (sel, hov) in [(false, false), (true, false), (false, true)] {
                    let mut m = Fake;
                    let mut u = ui(&mut m, s);
                    let mut out = Vec::new();
                    let r = Rect::new(30.0, 40.0, w * s, l.height() * s);
                    draw_line(&mut u, &mut out, r, l, sel, hov);
                    assert!(!out.is_empty());
                    let b = bounds(&out);
                    assert!(inside(b, r), "{w} at {s}: {b:?} out of {r:?} for {l:?}");
                }
            }
        }
    }
}

#[test]
fn a_row_leaves_out_what_it_lacks() {
    let mut m = Fake;
    let mut u = ui(&mut m, 1.0);
    let r = Rect::new(0.0, 0.0, 900.0, ROW_H);
    let mut out = Vec::new();
    draw_line(&mut u, &mut out, r, &Line::Row(row()), false, false);
    let all = labels(&out);
    for t in ["6", "17", "Review pending", "43 files", "you", "#418", "2h"] {
        assert!(all.iter().any(|l| l == t), "{t} in {all:?}");
    }
    assert!(!all.iter().any(|l| l == "Draft"));
    let mut out = Vec::new();
    draw_line(&mut u, &mut out, r, &Line::Row(Row { comments: None, author: None, draft: true, ..row() }), false, false);
    let all = labels(&out);
    assert!(!all.iter().any(|l| l == "6"), "no comments column: {all:?}");
    assert!(!all.iter().any(|l| l == "you"), "no author: {all:?}");
    assert!(all.iter().any(|l| l == "Draft"), "a draft says so: {all:?}");
    assert!(all.iter().any(|l| l == "Y"), "the avatar stays");
}

#[test]
fn filter_chips_hit_their_actions() {
    let mut m = Fake;
    let mut u = ui(&mut m, 1.0);
    let head = Head {
        chips: (0..3).map(|k| FilterChip { label: "Open".into(), short: String::new(), count: Some(3), key: (k + 1).to_string(), selected: k == 1, action: 10 + k as u8 }).collect(),
        meta: vec![],
        sort: None,
    };
    let mut out = Vec::new();
    draw_line(&mut u, &mut out, Rect::new(0.0, 0.0, 600.0, HEAD_H), &Line::Head(head.clone()), false, false);
    assert_eq!(actions(&u), [10, 11, 12]);
    // Too narrow for all: counts go, then the last chips.
    let mut u = ui(&mut m, 1.0);
    let mut out = Vec::new();
    draw_line(&mut u, &mut out, Rect::new(0.0, 0.0, 140.0, HEAD_H), &Line::Head(head), false, false);
    assert!(!labels(&out).iter().any(|l| l == "3"));
    assert!(actions(&u).len() < 3);
    assert!(actions(&u).contains(&11), "the chosen chip stays");
}

/// The pull requests' chips as `pulls` makes them.
fn filters(counts: bool, chosen: usize) -> Head {
    let names = ["Open", "Mine", "Review requested", "Draft", "Merged"];
    let chips = names
        .iter()
        .enumerate()
        .map(|(k, n)| FilterChip {
            label: n.to_string(),
            short: if k == 2 { "Review".into() } else { String::new() },
            count: counts.then_some(10 + k as u32),
            key: (k + 1).to_string(),
            selected: k == chosen,
            action: 20 + k as u8,
        })
        .collect();
    Head { chips, meta: vec![], sort: None }
}

/// In the narrow (520 pt) and the wide (640 pt) panel, with counts or
/// without (not read yet): every filter has its chip, the
/// chosen one is drawn chosen, and a key is never alone in a chip
/// where it would read as a count.
#[test]
fn every_filter_chip_is_reachable() {
    let (rail, pad) = (crate::gitpanel::RAIL_W, crate::gitpanel::PAD);
    for s in [1.0, 2.0] {
        for panel in [crate::gitpanel::NARROW_WIDTH, crate::gitpanel::WIDTH] {
            for counts in [false, true] {
                for chosen in 0..5 {
                    let mut m = Fake;
                    let mut u = ui(&mut m, s);
                    let mut out = Vec::new();
                    let r = Rect::new(0.0, 0.0, (panel - rail - 2.0 * pad) * s, HEAD_H * s);
                    draw_line(&mut u, &mut out, r, &Line::Head(filters(counts, chosen)), false, false);
                    let what = format!("{panel} pt at {s}×, counts {counts}, chosen {chosen}");
                    assert_eq!(actions(&u), [20, 21, 22, 23, 24], "{what}");
                    let all = labels(&out);
                    for k in 1..=5 {
                        let key = k.to_string();
                        if all.contains(&key) {
                            assert!(all.contains(&format!("{}", 9 + k)), "{what}: key {key} without a count: {all:?}");
                        }
                    }
                    // The chosen chip is the one in the mint frame.
                    let chip = u.hits.iter().find(|(_, h)| *h == Hit::GitAction(20 + chosen as u8)).unwrap().0;
                    assert!(out.iter().any(|p| matches!(p, Prim::Quad(q) if q.rect == chip && q.fill == SELECTED)), "{what}");
                    assert!(inside(bounds(&out), r), "{what}");
                }
            }
        }
    }
}

/// In the narrow panel (520 pt), measured with the app's own fonts,
/// the five chips keep their counts: the keys go first, then the long
/// label, then room inside the chips, and the counts only after that.
#[test]
fn the_narrow_panel_keeps_the_counts() {
    let mut m = crate::render::RealMeasure::new();
    let room = crate::gitpanel::NARROW_WIDTH - crate::gitpanel::RAIL_W - 2.0 * crate::gitpanel::PAD;
    let counts = [70, 0, 0, 9, 2411];
    let mut head = filters(true, 0);
    for (c, n) in head.chips.iter_mut().zip(counts) {
        c.count = Some(n);
    }
    for s in [1.0, 2.0] {
        let mut u = Ui { s, hair: s.round().max(1.0), hover: Hit::None, m: &mut m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
        let (fit, widths) = chip_fit(&mut u, &head.chips, room * s);
        assert!(fit.count, "{s}×: the counts stay ({fit:?}, {} of {})", widths.iter().sum::<f32>(), room * s);
        assert!(!fit.key, "{s}×: the keys go first");
        let mut out = Vec::new();
        draw_line(&mut u, &mut out, Rect::new(0.0, 0.0, room * s, HEAD_H * s), &Line::Head(head.clone()), false, false);
        let all = labels(&out);
        for t in ["70", "0", "9", "2411", "Open", "Mine", "Review", "Draft", "Merged"] {
            assert!(all.iter().any(|l| l == t), "{s}×: {t} in {all:?}");
        }
        assert_eq!(actions(&u), [20, 21, 22, 23, 24], "{s}×: every chip whole");
    }
    // Each step gives up only what it says, in that order.
    assert!(CHIP_FITS.windows(2).all(|w| (w[0].key || !w[1].key) && (!w[0].short || w[1].short) && (!w[0].tight || w[1].tight)));
    assert_eq!(CHIP_FITS.iter().position(|f| !f.count), Some(CHIP_FITS.len() - 1), "the counts go last");
}

/// Too narrow for every chip, the row starts late enough to show the
/// chosen one.
#[test]
fn the_chosen_chip_is_scrolled_into_view() {
    let mut m = Fake;
    for chosen in 0..5 {
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        draw_line(&mut u, &mut out, Rect::new(0.0, 0.0, 200.0, HEAD_H), &Line::Head(filters(false, chosen)), false, false);
        let shown = actions(&u);
        assert!(shown.contains(&(20 + chosen as u8)), "{chosen}: {shown:?}");
        assert!(shown.len() < 5);
    }
    assert_eq!(chips_from(&[50.0, 50.0, 50.0], Some(2), 110.0, 5.0), 1);
    assert_eq!(chips_from(&[50.0, 50.0, 50.0], Some(0), 60.0, 5.0), 0);
    assert_eq!(chips_from(&[50.0, 50.0, 50.0], None, 60.0, 5.0), 0);
}
