use super::*;

fn page(rows: Vec<PullRow>) -> PullView {
    let mut y = 0.0;
    let rows = rows
        .into_iter()
        .map(|r| {
            let at = y;
            y += r.height;
            (at, r)
        })
        .collect();
    PullView { rows, dock: None, room: y, pinned: None }
}

fn act(label: &str, action: u8) -> ActionView {
    ActionView { button: ButtonView { label: label.into(), ..ButtonView::default() }, action }
}

fn all_kinds() -> Vec<PullRow> {
    let row = |height: f32, kind: PullKind| PullRow { height, kind, ..PullRow::default() };
    vec![
        row(40.0, PullKind::Top { back: act("Pull requests", 1), buttons: vec![act("Checkout", 2), act("GitHub", 3)] }),
        row(24.0, PullKind::Title { text: "Add fuzzy history palette (⌃R) with per-directory ranking".into(), number: Some("#418".into()) }),
        row(
            28.0,
            PullKind::State {
                chip: ChipView { text: "Open".into(), style: ChipStyle::Word, tone: Tone::Mint, icon: Some(Icon::PullRequest), ..ChipView::default() },
                avatar: "you".into(),
                text: vec![Span::plain("you want to merge 4 commits into "), Span::mono("main")],
            },
        ),
        row(36.0, PullKind::Tabs(vec![("Conversation".into(), None, true, 4), ("Commits".into(), Some(4), false, 5), ("Files".into(), Some(12), false, 6)])),
        row(
            20.0,
            PullKind::Text { spans: vec![Span::plain("Ranks by "), Span::mono("frecency"), Span::plain(" per directory and more words")], size: 13.0, bold: false },
        ),
        PullRow { card: Some(CardPart::Top), ..row(40.0, PullKind::Heading { title: "Checks".into(), note: "1 failing, 1 passed".into() }) },
        PullRow {
            card: Some(CardPart::Middle),
            hit: Some(7),
            ..row(
                32.0,
                PullKind::Check {
                    icon: Icon::Cross,
                    tone: Tone::Danger,
                    name: "Build NyX.app".into(),
                    required: false,
                    word: "failing".into(),
                    note: "after 1m 48s · error[E0308]".into(),
                    details: true,
                    controls: Vec::new(),
                },
            )
        },
        PullRow {
            card: Some(CardPart::Bottom),
            ..row(
                32.0,
                PullKind::Field {
                    label: Some("Reviewers".into()),
                    items: vec![
                        FieldItem::Person { name: "Kenji Mori".into(), icon: Icon::Clock, tone: Tone::Amber, word: "pending".into() },
                        FieldItem::Label { name: "enhancement".into(), tone: Tone::Blue },
                    ],
                    controls: Vec::new(),
                },
            )
        },
        PullRow {
            rail: Rail::Dot(Icon::Commit, Tone::Dim),
            ..row(30.0, PullKind::Event { avatar: Some("you".into()), text: vec![Span::plain("you pushed 2 commits")], age: "2h".into(), controls: Vec::new() })
        },
        PullRow {
            rail: Rail::Line,
            indent: 34.0,
            ..row(24.0, PullKind::Commit { sha: "c41d0aa".into(), subject: "Rank by frecency".into(), age: Some("2h".into()), avatar: Some("Ada".into()), ci: Some(Tone::Mint) })
        },
        row(
            28.0,
            PullKind::Place {
                path: "src/history/rank.rs".into(),
                line: ":18".into(),
                chips: vec![ChipView { text: "Outdated".into(), ..ChipView::default() }],
                folded: false,
                note: String::new(),
                controls: Vec::new(),
            },
        ),
        row(20.0, PullKind::Code { number: "18".into(), numbered: true, text: "let score = hits * decay;".into(), kind: Kind::Context, lit: false, first: true, last: false }),
        row(20.0, PullKind::Code { number: "19".into(), numbered: true, text: "let score = hits / age;".into(), kind: Kind::Removed, lit: false, first: false, last: false }),
        row(20.0, PullKind::Code { number: "19".into(), numbered: true, text: "let score = hits * decay(age);".into(), kind: Kind::Added, lit: false, first: false, last: true }),
        PullRow {
            selected: true,
            ..row(28.0, PullKind::File { letter: "M".into(), tone: Tone::Orange, path: "src/history/palette/rank.rs".into(), added: 38, removed: 6 })
        },
        row(
            28.0,
            PullKind::Note { icon: Icon::Warning, tone: Tone::Danger, text: "Could not read the pull request".into(), buttons: vec![act("Retry", 9)] },
        ),
        row(12.0, PullKind::Space),
    ]
}

#[test]
fn page_rows_stay_in_the_body() {
    for s in [1.0, 2.0] {
        for w in [160.0, 340.0, 800.0] {
            let mut m = Fake;
            let mut u = ui(&mut m, s);
            let mut out = Vec::new();
            let v = page(all_kinds());
            let body = Rect::new(20.0, 50.0, w * s, (v.room + 10.0) * s);
            draw_pull(&mut u, &mut out, body, &v);
            let b = bounds(&out);
            assert!(inside(b, body), "{w} at {s}: {b:?} out of {body:?}");
            for (r, _) in &u.hits {
                assert!(inside(*r, body), "hit {r:?}");
            }
        }
    }
}

/// The rail runs on behind each dot that follows a line or a dot: no
/// break above the icon; the first dot has no line above it.
#[test]
fn the_rail_is_unbroken_above_its_dots() {
    let mut m = Fake;
    let mut u = ui(&mut m, 1.0);
    let mut out = Vec::new();
    let event = || PullKind::Event { avatar: None, text: vec![Span::plain("you pushed 2 commits")], age: "2h".into(), controls: Vec::new() };
    let rows = vec![
        PullRow { rail: Rail::Dot(Icon::Commit, Tone::Dim), ..row_of(28.0, event()) },
        PullRow { rail: Rail::Line, ..row_of(16.0, PullKind::Space) },
        PullRow { rail: Rail::Dot(Icon::Comment, Tone::Dim), ..row_of(28.0, event()) },
    ];
    let v = page(rows);
    draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, 600.0, 200.0), &v);
    let x = RAIL_X;
    // The line's quads at the rail's x, one pixel wide.
    let line: Vec<Rect> = out.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q.rect) } else { None }).filter(|r| r.w <= 1.01 && (r.x - (x - 0.5)).abs() < 0.6).collect();
    let covered = |y: f32| line.iter().any(|r| r.y <= y + 0.01 && y <= r.y + r.h + 0.01);
    // From the first dot's centre down to the second dot: no gap.
    for y in (14..=44 + 14).map(|y| y as f32) {
        assert!(covered(y), "a break in the rail at {y}: {line:?}");
    }
    // Nothing above the first dot.
    assert!(!covered(2.0), "{line:?}");
}

fn row_of(height: f32, kind: PullKind) -> PullRow {
    PullRow { height, kind, ..PullRow::default() }
}

#[test]
fn rows_out_of_the_body_are_not_drawn() {
    let mut m = Fake;
    let mut u = ui(&mut m, 1.0);
    let mut out = Vec::new();
    let v = page(all_kinds());
    let body = Rect::new(0.0, 0.0, 600.0, 100.0);
    draw_pull(&mut u, &mut out, body, &v);
    assert!(inside(bounds(&out), body));
}

#[test]
fn page_buttons_hit_their_actions() {
    let mut m = Fake;
    let mut u = ui(&mut m, 1.0);
    let mut out = Vec::new();
    let v = page(all_kinds());
    draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, 800.0, 600.0), &v);
    let a = actions(&u);
    for want in [1, 2, 3, 4, 5, 6, 7, 9] {
        assert!(a.contains(&want), "{want} in {a:?}");
    }
    // The check's Details button is the row's hit, not one of its own.
    assert_eq!(a.iter().filter(|&&x| x == 7).count(), 1);
    // Buttons on a row come after it, so they take the click.
    assert!(a.iter().position(|&x| x == 1) < a.iter().position(|&x| x == 2));
}

/// A reviewer's control is drawn, and takes clicks, only while its row
/// is selected; it stays on the row and in the body.
#[test]
fn a_reviewers_control_shows_on_its_row_when_selected() {
    let reviewer = |selected: bool| PullRow {
        height: 26.0,
        hit: Some(3),
        selected,
        kind: PullKind::Field {
            label: Some("Reviewers".into()),
            items: vec![FieldItem::Person { name: "copilot-pull-request-reviewer".into(), icon: Icon::Comment, tone: Tone::Text2, word: "Commented".into() }],
            controls: vec![ItemControl::Button { button: ButtonView { label: "Re-request review".into(), kind: ButtonKind::Ghost, ..ButtonView::default() }, hit: 0x0C0C }],
        },
        ..PullRow::default()
    };
    for w in [340.0, 800.0] {
        let item_hits = |selected: bool| {
            let mut m = Fake;
            let mut u = ui(&mut m, 1.0);
            let mut out = Vec::new();
            let body = Rect::new(0.0, 0.0, w, 100.0);
            draw_pull(&mut u, &mut out, body, &page(vec![reviewer(selected)]));
            assert!(inside(bounds(&out), body));
            u.hits.iter().filter(|(r, h)| *h == Hit::GitItem(0x0C0C) && r.y >= 0.0 && r.y + r.h <= 26.0 + 0.5).count()
        };
        assert_eq!(item_hits(false), 0, "hidden at {w}");
        assert_eq!(item_hits(true), 1, "shown at {w}");
    }
}

#[test]
fn code_rows_fill_by_kind() {
    let fills = |kind: Kind| {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        let code = PullKind::Code { number: "1".into(), numbered: true, text: "x".into(), kind, lit: false, first: false, last: false };
        let v = page(vec![PullRow { height: 20.0, kind: code, ..PullRow::default() }]);
        draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, 400.0, 100.0), &v);
        out.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q.fill) } else { None }).collect::<Vec<_>>()
    };
    assert!(fills(Kind::Added).contains(&ADDED));
    assert!(fills(Kind::Removed).contains(&REMOVED));
    let context = fills(Kind::Context);
    assert!(!context.contains(&ADDED) && !context.contains(&REMOVED));
}

fn merge_view(focused: bool) -> MergeView {
    let method = |label: &str, selected: bool, available: bool, action: u8| MethodView {
        label: label.into(),
        selected,
        available,
        reason: (!available).then(|| "Off: branch has a merge commit".into()),
        action,
    };
    MergeView {
        methods: vec![
            method("Merge commit", false, true, 20),
            method("Squash and merge", true, true, 21),
            method("Rebase and merge", false, false, 22),
        ],
        blocked: true,
        ready: false,
        message: vec!["Build NyX.app is failing, and".into(), "Kenji Mori’s review is still pending.".into()],
        button: ActionView {
            button: ButtonView { label: "Squash and merge".into(), keys: Some("⌘↩".into()), disabled: true, ..ButtonView::default() },
            action: 23,
        },
        focused,
        live: true,
        height: MergeView::height_for(2, true, false),
        open: true,
        expand: 24,
        ..MergeView::default()
    }
}

/// The methods take clicks while one can be chosen; blocked with
/// nothing to choose for they are alike and dim, and take none. The
/// chosen one is never filled mint, and no ring says it has the keys:
/// mint fills only the primary button.
#[test]
fn the_merge_box_hits_its_methods_and_button() {
    for (focused, live) in [(false, true), (true, true), (true, false)] {
        let mut m = Fake;
        let mut u = ui(&mut m, 2.0);
        let mut out = Vec::new();
        let v = PullView { rows: vec![], dock: Some(Dock::Merge(MergeView { live, ..merge_view(focused) })), room: 100.0, pinned: None };
        let body = Rect::new(0.0, 0.0, 1200.0, 900.0);
        draw_pull(&mut u, &mut out, body, &v);
        // The button is disabled (blocked): it takes no click.
        assert_eq!(actions(&u), if live { vec![20, 21, 22] } else { vec![] });
        let all = labels(&out);
        assert!(all.iter().any(|l| l == "Blocked."));
        assert_eq!(all.iter().any(|l| l.starts_with("Off:")), live, "{all:?}");
        // The dock sits at the bottom of the body.
        let h = MergeView::height_for(2, true, false) * 2.0;
        let top = out.iter().filter_map(|p| if let Prim::Quad(q) = p { (q.border == BORDER || q.border == SELECTED_BORDER).then_some(q.rect.y) } else { None }).fold(f32::MAX, f32::min);
        assert!(top >= 900.0 - h - 0.5, "{top} {h}");
        let mint_rings = out.iter().filter(|p| matches!(p, Prim::Quad(q) if q.border == MINT && q.border_width == 4.0)).count();
        assert_eq!(mint_rings, 0);
        assert!(!out.iter().any(|p| matches!(p, Prim::Quad(q) if q.fill == SELECTED)), "a mint fill");
        // The message has the whole width: the button is under it.
        let msg = out.iter().find_map(|p| if let Prim::Label(t) = p { t.text.starts_with("Build NyX").then_some(t.y) } else { None }).unwrap();
        let btn = out.iter().find_map(|p| if let Prim::Label(t) = p { (t.text == "Squash and merge" && t.x > 600.0).then_some(t.y) } else { None }).unwrap();
        assert!(btn > msg + 30.0, "the button {btn} under the message {msg}");
    }
}

/// Folded, the merge box is one 44pt bar: its state, the reason on one
/// line, and the method once, on its button: blocked, dim and without
/// ▾ (it cannot merge); the bar opens the box.
#[test]
fn the_folded_merge_box_is_one_bar() {
    let mut m = Fake;
    let mut u = ui(&mut m, 1.0);
    let mut out = Vec::new();
    let mv = MergeView { open: false, height: BAR_H, ..merge_view(false) };
    let v = PullView { rows: vec![], dock: Some(Dock::Merge(mv)), room: 100.0, pinned: None };
    draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, 800.0, 600.0), &v);
    let all = labels(&out);
    assert_eq!(all.iter().filter(|l| l.contains("Squash and merge")).count(), 1, "{all:?}");
    assert!(all.iter().any(|l| l == "Squash and merge"), "{all:?}");
    assert!(!all.iter().any(|l| l.contains('▾')), "blocked: no ▾ {all:?}");
    assert!(!all.iter().any(|l| l.starts_with("Off:") || l == "Merge commit"), "no methods: {all:?}");
    assert!(actions(&u).iter().all(|&a| a == 24), "only opening: {:?}", actions(&u));
    assert!(inside(bounds(&out), Rect::new(0.0, 600.0 - BAR_H - 0.5, 800.0, BAR_H + 1.0)) || bounds(&out).h <= BAR_H + 24.0);
}

/// The header gives up its keycaps, then GitHub's label, then
/// Checkout, and keeps Review and ⋯.
#[test]
fn a_narrow_header_keeps_review() {
    let top = |w: f32| {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        let buttons = vec![
            ActionView { button: ButtonView { label: "Review".into(), keys: Some("⇧R".into()), ..ButtonView::default() }, action: 1 },
            ActionView { button: ButtonView { label: "Checkout".into(), keys: Some("c".into()), ..ButtonView::default() }, action: 2 },
            ActionView { button: ButtonView { label: "GitHub".into(), icon: Some(Icon::Repo), keys: Some("o".into()), ..ButtonView::default() }, action: 3 },
            act("↻", 4),
            act("⋯", 5),
        ];
        let back = ActionView { button: ButtonView { label: "← Pull requests".into(), keys: Some("Esc".into()), ..ButtonView::default() }, action: 0 };
        let row = PullRow { height: 40.0, kind: PullKind::Top { back, buttons }, ..PullRow::default() };
        draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, w, 200.0), &page(vec![row]));
        (labels(&out), actions(&u))
    };
    let (wide, mut acts) = top(1200.0);
    assert!(wide.iter().any(|l| l == "GitHub") && wide.iter().any(|l| l == "⇧R"), "{wide:?}");
    acts.sort_unstable();
    assert_eq!(acts, [0, 1, 2, 3, 4, 5]);
    let (narrow, acts) = top(520.0);
    assert!(narrow.iter().any(|l| l == "Review"), "{narrow:?}");
    assert!(acts.contains(&1) && acts.contains(&5), "Review and ⋯ stay: {acts:?}");
    assert!(!narrow.iter().any(|l| l == "⇧R" || l == "Esc"), "keycaps go first: {narrow:?}");
}

/// The rail is one column, whatever a row's indent: its segments line
/// up with the dots.
#[test]
fn the_rail_is_one_column() {
    let mut m = Fake;
    let mut u = ui(&mut m, 1.0);
    let mut out = Vec::new();
    let row = |height: f32, kind: PullKind| PullRow { height, kind, ..PullRow::default() };
    let rows = vec![
        PullRow { rail: Rail::Dot(Icon::Commit, Tone::Dim), ..row(30.0, PullKind::Event { avatar: None, text: vec![Span::plain("you pushed 2 commits")], age: "2h".into(), controls: Vec::new() }) },
        PullRow { rail: Rail::Line, indent: 34.0, ..row(24.0, PullKind::Commit { sha: "c41d0aa".into(), subject: "Rank".into(), age: None, avatar: None, ci: None }) },
        PullRow { rail: Rail::Line, indent: 0.0, ..row(24.0, PullKind::Commit { sha: "c41d0ab".into(), subject: "Rank".into(), age: None, avatar: None, ci: None }) },
    ];
    draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, 600.0, 200.0), &page(rows));
    // The thin rail quads: all centred on one x.
    let xs: Vec<f32> = out.iter().filter_map(|p| match p { Prim::Quad(q) if q.rect.w <= 2.5 && q.rect.h >= 10.0 && q.fill == BORDER => Some(q.rect.x + q.rect.w / 2.0), _ => None }).collect();
    assert!(xs.len() >= 2, "{xs:?}");
    assert!(xs.iter().all(|x| (x - xs[0]).abs() < 0.01), "{xs:?}");
}

/// Inline code: a chip no taller than the line, filled, with no border.
#[test]
fn inline_code_is_a_flat_chip() {
    let mut m = Fake;
    let mut u = ui(&mut m, 1.0);
    let mut out = Vec::new();
    text_line(&mut u, &mut out, 0.0, 10.0, 400.0, &[Span::plain("run "), Span::mono("cargo test"), Span::plain(" then")], (13.0, false));
    let chips: Vec<&crate::scene::Quad> = out.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q) } else { None }).collect();
    assert_eq!(chips.len(), 1);
    assert!(chips[0].rect.h <= 13.0 * 1.4 && chips[0].border_width == 0.0, "{:?}", chips[0]);
    assert_eq!(chips[0].fill, SURFACE_2);
}

/// A check's controls show on its row only while it is selected.
#[test]
fn a_checks_controls_show_when_selected() {
    let check = |selected: bool| PullRow {
        height: 28.0,
        hit: Some(3),
        selected,
        kind: PullKind::Check {
            icon: Icon::Cross,
            tone: Tone::Danger,
            name: "CI / Build".into(),
            required: true,
            word: "Failed".into(),
            note: "after 1m".into(),
            details: true,
            controls: vec![ItemControl::Button { button: ButtonView { label: "Re-run failed".into(), ..ButtonView::default() }, hit: 0x0D0D }],
        },
        ..PullRow::default()
    };
    for selected in [false, true] {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, 800.0, 100.0), &page(vec![check(selected)]));
        let all = labels(&out);
        assert_eq!(all.iter().any(|l| l == "Re-run failed"), selected, "{all:?}");
        assert!(all.iter().any(|l| l == "Required"), "the pill: {all:?}");
    }
}

#[test]
fn the_reply_dock_draws_its_field() {
    let mut m = Fake;
    let mut u = ui(&mut m, 1.0);
    let mut out = Vec::new();
    let field = FieldView { rows: 3, action: 30, button: Some(act("Comment", 31)), placeholder: "Leave a comment".into(), ..FieldView::default() };
    let rv = ReplyView { title: "Comment on #418".into(), field, cancel: Some(act("Cancel", 32)) };
    let h = rv.height();
    let v = PullView { rows: vec![], dock: Some(Dock::Reply(rv)), room: 100.0, pinned: None };
    let body = Rect::new(0.0, 0.0, 500.0, 400.0);
    draw_pull(&mut u, &mut out, body, &v);
    let a = actions(&u);
    assert!(a.contains(&30) && a.contains(&31) && a.contains(&32), "{a:?}");
    assert!(labels(&out).iter().any(|l| l == "Comment on #418"));
    let field = u.hits.iter().find(|(_, h)| *h == Hit::GitAction(30)).unwrap().0;
    assert!(field.y >= 400.0 - h && field.y + field.h <= 400.0);
}
