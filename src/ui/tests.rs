use super::*;

use crate::scene::FakeMeasure as Fake;

mod palette;
mod phone;
mod statusbar;
mod titlebar;
mod workers;

fn tabs(n: usize) -> Vec<TabInfo> {
    (0..n).map(|i| TabInfo { title: format!("tab {i} · zsh"), active: i == 0, ..Default::default() }).collect()
}

fn items(n: usize) -> Vec<FinderItem> {
    (0..n)
        .map(|i| FinderItem {
            name: format!("file{i}.rs"),
            name_hits: if i % 2 == 0 { vec![0, 1, 4] } else { Vec::new() },
            dir: if i % 3 == 0 { String::new() } else { "src/ui".into() },
            dir_hits: vec![0],
            badge: "RS".into(),
            recent: false,
        })
        .collect()
}

/// The finder showing `items` from result `first`.
fn finder_view(query: &str, items: Vec<FinderItem>, first: usize, selected: usize) -> FinderView {
    let matched = first + items.len();
    FinderView {
        query: query.into(),
        root: "~/src/nyx".into(),
        items,
        first,
        selected,
        matched,
        total: 40_312,
        scanning: false,
        capped: false,
        text: false,
        options: [false; 3],
        lines: Vec::new(),
        found: 0,
        files: 0,
        searching: false,
        found_capped: false,
        error: None,
    }
}

/// The finder searching the files for `query`, showing `n` lines from
/// result `first`.
fn text_view(query: &str, n: usize, first: usize, selected: usize) -> FinderView {
    let lines = (0..n)
        .map(|i| FinderLine {
            path: format!("src/file{}.rs", first + i),
            line: 10 * (first + i) + 7,
            text: "let needle = find(needle);".into(),
            hits: (4..10).chain(18..24).collect(),
        })
        .collect();
    let mut f = finder_view(query, Vec::new(), first, selected);
    f.text = true;
    f.lines = lines;
    f.found = 1204;
    f.files = 31;
    f
}

fn state<'a>(w: f32, h: f32, tabs: &'a [TabInfo], status: &'a StatusInfo) -> UiState<'a> {
    UiState {
        width: w,
        height: h,
        scale: 2.0,
        window_focused: true,
        tabs,
        status,
        panes: &[],
        finder: None,
        history: None,
        glass: None,
        find: None,
        workers: None,
        phone: None,
        controlled: None,
        watermark: true,
        sidebar: None,
        git: None,
        hover: Hit::None,
        tab_scroll: 0,
        reveal_active: true,
        recent: Default::default(),
        web: Some(false),
        review: None,
        popup: None,
        tip: None,
        pilot: None,
        found: None,
    }
}

fn rect_of(l: &Layout, hit: Hit) -> Rect {
    l.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r).unwrap_or_else(|| panic!("{hit:?}"))
}

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[test]
fn content_sits_between_bars() {
    let r = content_rect(1600.0, 1000.0, 2.0);
    assert_eq!(r.y, 92.0);
    assert_eq!(r.y + r.h, 1000.0 - STATUS_H * 2.0);
    assert_eq!(r.w, 1600.0);
    assert_eq!(content_rect(10.0, 10.0, 2.0).h, 0.0);
}

/// The docked Git panel takes its width from the panes' area, and the
/// watermark moves to the middle of what is left.
#[test]
fn the_docked_panel_narrows_the_panes() {
    let (t, status) = (tabs(1), StatusInfo::default());
    let mut st = state(2880.0, 1800.0, &t, &status);
    let full = pane_area(&st, 2.0);
    let v = git::GitView { width: 1280.0, docked: 1280.0, ..git::GitView::default() };
    st.git = Some(&v);
    assert_eq!(pane_area(&st, 2.0).w, full.w - 1280.0);
    let over = git::GitView { width: 1040.0, docked: 0.0, mode: git::Mode::Overlay, ..git::GitView::default() };
    st.git = Some(&over);
    assert_eq!(pane_area(&st, 2.0).w, full.w, "overlaid, the panes keep their width");
}

#[test]
fn hits_tabs_and_buttons() {
    let (t, status) = (tabs(3), StatusInfo::default());
    let mut st = state(2000.0, 1200.0, &t, &status);
    let l = build(&st, &mut Fake);
    for i in 0..3 {
        let r = rect_of(&l, Hit::Tab(i));
        assert!(r.x >= TABS_X * 2.0);
        let (x, y) = center(r);
        assert_eq!(l.hit(x, y), Hit::Tab(i));
    }
    for h in [Hit::NewTab, Hit::FinderButton, Hit::SplitButton, Hit::GlassButton] {
        let (x, y) = center(rect_of(&l, h));
        assert_eq!(l.hit(x, y), h);
    }
    assert_eq!(l.hit(1000.0, 4.0), Hit::TitleBar);
    assert_eq!(l.hit(1000.0, 600.0), Hit::None);

    st.hover = Hit::Tab(1);
    let l = build(&st, &mut Fake);
    let (x, y) = center(rect_of(&l, Hit::TabClose(1)));
    assert_eq!(l.hit(x, y), Hit::TabClose(1));
}

fn labels(prims: &[Prim]) -> Vec<&Label> {
    prims
        .iter()
        .filter_map(|p| match p {
            Prim::Label(l) => Some(l),
            Prim::Quad(_) => None,
        })
        .collect()
}

#[test]
fn preview_chip_in_the_pane_corner() {
    let (t, status) = (tabs(1), StatusInfo::default());
    let panes = [
        PaneChrome { rect: Rect::new(0.0, 92.0, 800.0, 500.0), focused: true, chip: Some(false), web: None },
        PaneChrome { rect: Rect::new(800.0, 92.0, 800.0, 500.0), focused: false, chip: None, web: None },
        PaneChrome { rect: Rect::new(0.0, 592.0, 1600.0, 300.0), focused: false, chip: Some(true), web: None },
    ];
    let mut st = state(1600.0, 1000.0, &t, &status);
    st.panes = &panes;
    let l = build(&st, &mut Fake);
    let chip = rect_of(&l, Hit::PreviewChip(0));
    let p = panes[0].rect;
    assert!(chip.x > p.x + p.w / 2.0 && chip.x + chip.w < p.x + p.w && chip.y > p.y && chip.y + chip.h < p.y + p.h / 4.0);
    assert_eq!(l.hit(center(chip).0, center(chip).1), Hit::PreviewChip(0));
    assert!(!l.hits.iter().any(|(_, h)| *h == Hit::PreviewChip(1)));
    assert!(l.hits.iter().any(|(_, h)| *h == Hit::PreviewChip(2)));
    let texts: Vec<&str> = labels(&l.over).into_iter().map(|lb| lb.text.as_str()).collect();
    assert!(texts.contains(&"Preview") && texts.contains(&"Source"), "{texts:?}");
    // A single pane has its chip too.
    st.panes = &panes[..1];
    assert!(build(&st, &mut Fake).hits.iter().any(|(_, h)| *h == Hit::PreviewChip(0)));
}

#[test]
fn find_field_sits_in_its_pane() {
    let (t, status) = (tabs(1), StatusInfo::default());
    let pane = Rect::new(800.0, 92.0, 800.0, 840.0);
    let f = FindView { pane, query: "needle".into(), count: "3/12".into() };
    let mut st = state(1600.0, 1000.0, &t, &status);
    st.find = Some(&f);
    let l = build(&st, &mut Fake);
    let field = rect_of(&l, Hit::Find);
    assert!(field.x >= pane.x && field.x + field.w <= pane.x + pane.w);
    assert!(field.y >= pane.y && field.y + field.h <= pane.y + pane.h);
    let (x, y) = center(field);
    assert_eq!(l.hit(x, y), Hit::Find);
    let texts: Vec<&str> = labels(&l.over).into_iter().map(|lb| lb.text.as_str()).collect();
    assert!(texts.contains(&"needle") && texts.contains(&"3/12"), "{texts:?}");
    // Empty: a hint, no count. The finder is drawn over it.
    let empty = FindView { pane, query: String::new(), count: String::new() };
    let p = finder_view("", items(3), 0, 0);
    st.find = Some(&empty);
    st.finder = Some(&p);
    let l = build(&st, &mut Fake);
    let texts: Vec<&str> = labels(&l.over).into_iter().map(|lb| lb.text.as_str()).collect();
    assert!(texts.contains(&"Find in scrollback"), "{texts:?}");
    let field = rect_of(&l, Hit::Find);
    let panel = rect_of(&l, Hit::Finder);
    let at = |h: Hit| l.hits.iter().position(|(_, x)| *x == h).unwrap();
    assert!(at(Hit::Find) < at(Hit::Finder));
    assert!(field.w > 0.0 && panel.w > 0.0);
    // A pane too narrow for it does not panic or spill out.
    let tiny = FindView { pane: Rect::new(0.0, 92.0, 10.0, 40.0), query: "x".repeat(80), count: "No matches".into() };
    st.find = Some(&tiny);
    let l = build(&st, &mut Fake);
    let field = rect_of(&l, Hit::Find);
    assert!(field.w >= 0.0 && field.x + field.w <= 10.0);
}

#[test]
fn slider_tracks_inside_popover() {
    let (t, status) = (tabs(2), StatusInfo::default());
    let g = GlassView { fill: 0.55, blur: 36.0 };
    let mut st = state(1600.0, 1000.0, &t, &status);
    st.glass = Some(&g);
    let l = build(&st, &mut Fake);
    let pop = rect_of(&l, Hit::Glass);
    for (track, hit) in [(l.fill_track, Hit::FillSlider), (l.blur_track, Hit::BlurSlider)] {
        assert!(track.w > 0.0 && track.h > 0.0);
        assert!(track.x >= pop.x && track.x + track.w <= pop.x + pop.w);
        assert!(track.y >= pop.y && track.y + track.h <= pop.y + pop.h);
        let (x, y) = center(track);
        assert_eq!(l.hit(x, y), hit);
    }
    assert!(pop.x + pop.w <= 1600.0 && pop.y >= TITLE_H * 2.0);
}

#[test]
fn edge_cases_do_not_panic() {
    let status = StatusInfo {
        branch: Some("main".into()),
        changed: 3,
        process: Some("vim".into()),
        command: Some(("✗ 1 · 2.0s".into(), true)),
        says: None,
        voice: None,
        language: Some("VI".into()),
        segments: vec!["x".repeat(500); 8],
        cols: 80,
        lines: 24,
        pane_count: 3,
        glass: Some((0.5, f32::NAN)),
        frame_ms: f32::NAN,
    };
    let g = GlassView { fill: 0.1, blur: f32::NAN };
    let empty = finder_view("", Vec::new(), 5, 0);
    let mut full = finder_view(&"x".repeat(200), items(3), 0, 9);
    full.items[0].name = "x".repeat(300);
    full.items[0].name_hits = (0..300).step_by(2).collect();
    full.items[1].dir = "é/ü/".repeat(50);
    full.items[1].dir_hits = vec![0, 3, 999];
    full.root = "/".repeat(400);
    let mut text = text_view(&"x".repeat(200), 3, 0, 9);
    text.lines[0].text = "é".repeat(300);
    text.lines[0].hits = vec![0, 2, 999];
    text.lines[1].line = usize::MAX;
    text.lines[2].path = "p/".repeat(300);
    let mut bad = text_view("((", 0, 0, 0);
    bad.error = Some("x".repeat(500));
    let panes = [
        PaneChrome { rect: Rect::new(0.0, 92.0, 800.0, 500.0), focused: true, chip: Some(true), web: None },
        PaneChrome { rect: Rect::new(800.0, 92.0, 800.0, 500.0), focused: false, chip: None, web: None },
    ];
    for n in [0, 1, 30] {
        let t = tabs(n);
        for (w, h) in [(200.0, 100.0), (1600.0, 1000.0), (0.0, 0.0)] {
            for p in [&empty, &full, &text, &bad] {
                let mut st = state(w, h, &t, &status);
                st.panes = &panes;
                st.finder = Some(p);
                st.glass = Some(&g);
                st.hover = Hit::Tab(n.saturating_sub(1));
                let l = build(&st, &mut Fake);
                assert!(!l.under.is_empty() && !l.over.is_empty());
            }
        }
    }
    // 30 tabs on a wide window: the visible ones stay inside the title bar.
    let t = tabs(30);
    let l = build(&state(1600.0, 1000.0, &t, &status), &mut Fake);
    let finder_btn = rect_of(&l, Hit::FinderButton);
    for (r, h) in &l.hits {
        if matches!(h, Hit::Tab(_) | Hit::NewTab) {
            assert!(r.x + r.w <= finder_btn.x);
        }
    }
}

#[test]
fn watermark_sits_in_the_middle_and_can_be_hidden() {
    let status = StatusInfo::default();
    let mut st = state(1600.0, 1000.0, &[], &status);
    let l = build(&st, &mut Fake);
    let mark = l.watermark.expect("watermark");
    assert_eq!(mark.text, LOGO);
    // Centred in the area the panes share, on whole pixels.
    let c = content_rect(1600.0, 1000.0, 2.0);
    assert!((mark.x - (c.x + c.w / 2.0)).abs() <= 0.5);
    assert!((mark.y - (c.y + c.h / 2.0)).abs() <= 0.5);
    assert_eq!((mark.x.fract(), mark.y.fract(), mark.size.fract()), (0.0, 0.0, 0.0));
    // As in the design, 200px letters in a 1098 by 732 area.
    assert_eq!(mark.size, (c.w * 0.182).min(c.h * 0.273).floor());
    assert!(Fake.text_width(LOGO, Font::UiBold, mark.size) < c.w && mark.size < c.h);
    // Its button is among the title bar's, left of the split button.
    let (mark, split) = (rect_of(&l, Hit::WatermarkButton), rect_of(&l, Hit::SplitButton));
    assert!(mark.x + mark.w <= split.x);
    assert!(rect_of(&l, Hit::FinderButton).x + rect_of(&l, Hit::FinderButton).w <= mark.x);
    // Off: nothing behind the panes, and the button stays.
    st.watermark = false;
    let l = build(&st, &mut Fake);
    assert_eq!(l.watermark, None);
    rect_of(&l, Hit::WatermarkButton);
    // Too small an area holds no mark.
    assert_eq!(build(&state(200.0, 260.0, &[], &status), &mut Fake).watermark, None);
}
