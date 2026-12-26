//! What is pointed at in the Git panel. It is drawn after the panel, which
//! lies over the panes in a narrow window and when it is expanded.

use super::*;
use crate::gitpanel::pointing::tests::Bench;
use crate::scene::Quad;

/// Two lines of the diff that shows pointed at, the agent at the first of
/// them, and a line of a pane under or beside it.
fn view(bench: &Bench) -> PilotView {
    let shown = bench.shown();
    let outline = |slot, row: usize| {
        let p = shown.pieces[row];
        Outline { slot, rows: vec![p.text], pane: Rect::new(p.row.x, shown.rows.y, p.row.w, shown.rows.h), on: Layer::Git }
    };
    let (a, b) = (outline(Some(Slot::A), 4), outline(Some(Slot::B), 6));
    let ghost = Ghost { slot: Slot::A, kind: AgentKind::Claude, words: "this one is new".into(), rows: a.rows.clone(), pane: a.pane, on: Layer::Git };
    let in_pane = Outline { slot: None, rows: vec![Rect::new(60.0, 400.0, 300.0, 40.0)], pane: Rect::new(0.0, 92.0, 2000.0, 1000.0), on: Layer::Panes };
    PilotView { outlines: vec![a, b], over: Some(in_pane), ghosts: vec![ghost], pointer: Some(Pointer { at: Slot::A, from: None }), ..PilotView::default() }
}

fn labels(l: &Layout) -> Vec<(usize, &Label)> {
    l.over.iter().enumerate().filter_map(|(i, p)| if let Prim::Label(l) = p { Some((i, l)) } else { None }).collect()
}

fn quads(l: &Layout) -> Vec<(usize, &Quad)> {
    l.over.iter().enumerate().filter_map(|(i, p)| if let Prim::Quad(q) = p { Some((i, q)) } else { None }).collect()
}

/// Where a label is seen.
fn seen(l: &Label) -> Rect {
    let w = (l.text.chars().count() as f32 * l.size * 0.6).min(l.max_width.unwrap_or(f32::MAX));
    Rect::new(l.x, l.y - l.size / 2.0, w, l.size)
}

#[test]
fn what_is_pointed_at_in_the_git_panel_is_drawn_over_it() {
    let mut bench = Bench::new("over-git");
    for (window, expanded) in [(1440.0, false), (760.0, false), (1440.0, true)] {
        let what = format!("{window} {expanded}");
        bench.panel.set_window(window, 900.0);
        if bench.panel.expanded != expanded {
            bench.panel.toggle_expanded();
        }
        bench.open("src/login.rs", 0);
        let v = view(&bench);
        let l = bench.layout_under(&v);
        // The panel is what was drawn last before what is on it.
        let line = |rows: &[Rect]| {
            let of = |q: &Quad| q.fill[3] < 0.5 && q.rect.x <= rows[0].x && q.rect.y <= rows[0].y && q.rect.x + q.rect.w >= rows[0].x + rows[0].w && q.rect.h < 90.0 && q.border[3] > 0.2;
            quads(&l).iter().find(|(_, q)| of(q)).map(|(i, _)| *i)
        };
        let docked = window > 1000.0 && !expanded;
        let of_panel: Vec<usize> = labels(&l).iter().filter(|(_, t)| t.text.contains("let line_39")).map(|(i, _)| *i).collect();
        assert_eq!(of_panel.is_empty(), docked, "{what}: over the panes only when it has no room beside them");
        for o in &v.outlines {
            let at = line(&o.rows).unwrap_or_else(|| panic!("{what}: a line around {:?}", o.rows));
            assert!(of_panel.iter().all(|&i| i < at), "{what}");
        }
        if let (Some(at), Some(first)) = (line(&v.over.as_ref().unwrap().rows), of_panel.first()) {
            assert!(at < *first, "{what}: that in the pane is under the panel");
        }
        // The letters, the words and the arrow are read once, on nothing.
        let on_top = ["A", "B", "Claude", "“this one is new”"];
        let mut tops = Vec::new();
        for words in on_top {
            let of: Vec<&Label> = labels(&l).into_iter().map(|(_, t)| t).filter(|t| t.text == words).collect();
            assert_eq!(of.len(), 1, "{what}: {words}");
            tops.push(seen(of[0]));
        }
        for (_, t) in labels(&l).iter().filter(|(_, t)| !on_top.contains(&t.text.as_str())) {
            assert!(!tops.iter().any(|top| overlaps(top, &seen(t))), "{what}: {:?} is under the words", t.text);
        }
        // It takes no clicks.
        assert_eq!(l.hits, bench.layout_under(&PilotView::default()).hits, "{what}");
    }
}

#[test]
fn of_a_label_under_the_words_the_rest_is_still_read() {
    let mut m = FakeMeasure;
    let mut ui = Ui { s: 1.0, hair: 1.0, hover: Hit::None, m: &mut m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
    let text = "let tên = \"mật khẩu\"; // 👩‍💻 xong rồi";
    let style = (Font::Mono, 10.0, BRIGHT);
    label(&mut ui.over, 100.0, 50.0, text, style, Some(1_000.0));
    label(&mut ui.over, 100.0, 90.0, "elsewhere", style, None);
    let whole = ui.width(text, Font::Mono, 10.0);
    let top = Rect::new(130.0, 40.0, 63.0, 20.0);
    let to = ui.over.len();
    cut_covered_labels(&mut ui, to, &[top]);
    let of: Vec<&Label> = ui.over.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l) } else { None }).collect();
    assert_eq!(of.len(), 3);
    assert_eq!((of[0].text.as_str(), of[0].max_width), (text, Some(30.0)));
    assert_eq!((of[1].text.as_str(), of[1].max_width), ("elsewhere", None));
    // It goes on at a letter, where it was.
    assert!(text.ends_with(&of[2].text) && of[2].x >= top.x + top.w && of[2].x < top.x + top.w + 6.1, "{:?}", of[2]);
    assert!((of[2].x + ui.m.text_width(&of[2].text, Font::Mono, 10.0) - 100.0 - whole).abs() < 0.1);
    // All of one that is under it goes.
    let mut ui = Ui { s: 1.0, hair: 1.0, hover: Hit::None, m: &mut FakeMeasure, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
    label(&mut ui.over, 140.0, 50.0, "ok", style, None);
    cut_covered_labels(&mut ui, 1, &[top]);
    assert!(matches!(&ui.over[..], [Prim::Label(l)] if l.max_width == Some(0.0)));
}
