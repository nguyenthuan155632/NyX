//! The marks of an agent over the panes, laid out without a window.

use super::super::tests::{built, texts};
use super::*;

const PANE: Rect = Rect { x: 100.0, y: 60.0, w: 800.0, h: 600.0 };
const CLAUDE: Rgba = rgb(0xF2A184, 1.0);
const CODEX: Rgba = rgb(0x4FD1B0, 1.0);

/// The target in `slot` on row `row` of `pane`, and what `kind` says there.
fn mark(v: &mut PilotView, slot: Slot, kind: AgentKind, words: &str, (pane, row): (Rect, usize)) {
    let rows = vec![Rect::new(pane.x + 20.0, pane.y + 20.0 * row as f32, 180.0, 20.0)];
    v.outlines.push(Outline { slot: Some(slot), rows: rows.clone(), pane, on: Layer::Panes });
    v.ghosts.push(Ghost { slot, kind, words: words.into(), rows, pane, on: Layer::Panes });
}

fn one(words: &str, row: usize) -> PilotView {
    let mut v = PilotView { pointer: Some(Pointer { at: Slot::A, from: None }), ..PilotView::default() };
    mark(&mut v, Slot::A, AgentKind::Claude, words, (PANE, row));
    v
}

fn quads(l: &Layout) -> impl Iterator<Item = &Quad> {
    l.over.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q) } else { None })
}

/// The tags: dark ground in a line of the agent's colour.
fn tags(l: &Layout, tint: Rgba) -> Vec<Rect> {
    quads(l).filter(|q| q.fill == GROUND && q.border == tint).map(|q| q.rect).collect()
}

/// The strips of the arrow in `tint`, from the first that is drawn.
fn arrows(l: &Layout, tint: Rgba) -> Vec<Rect> {
    quads(l).filter(|q| q.fill == tint && q.rect.h == 1.0).map(|q| q.rect).collect()
}

fn inside(r: Rect, pane: Rect) -> bool {
    r.x >= pane.x && r.y >= pane.y && r.x + r.w <= pane.x + pane.w && r.y + r.h <= pane.y + pane.h
}

fn labels(l: &Layout) -> Vec<&Label> {
    l.over.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l) } else { None }).collect()
}

#[test]
fn a_mark_is_around_its_target_with_the_name_and_words_of_the_agent() {
    for (kind, name, tint) in [(AgentKind::Claude, "Claude", CLAUDE), (AgentKind::Codex, "Codex", CODEX)] {
        let mut v = PilotView { pointer: Some(Pointer { at: Slot::B, from: None }), ..PilotView::default() };
        mark(&mut v, Slot::B, kind, "it fails here", (PANE, 5));
        let l = built(1000.0, &v, Hit::None);
        let row = v.ghosts[0].rows[0];
        let frame = quads(&l).find(|q| q.border == tint && q.fill == NONE).expect("a line around it").rect;
        assert!(inside(row, frame) && inside(frame, PANE));
        let [tag] = tags(&l, tint)[..] else { panic!("one tag") };
        assert!(tag.y >= row.y + row.h && tag.y < row.y + row.h + 20.0, "right under it: {tag:?}");
        let all = texts(&l.over);
        assert!(all.contains(&name) && all.contains(&"“it fails here”"), "{all:?}");
        // The name is on the agent's colour, and the words are not in the
        // same label: they cannot run into it.
        let named = labels(&l).into_iter().find(|l| l.text == name).unwrap();
        assert!(quads(&l).any(|q| q.fill == tint && q.rect.contains(named.x, named.y)));
        // The point of the arrow is in the outline.
        let tip = arrows(&l, tint)[0];
        assert!(frame.contains(tip.x, tip.y) && tip.w == 1.0, "{tip:?} {frame:?}");
    }
}

#[test]
fn a_mark_takes_no_click_hover_or_scroll() {
    let v = one("look", 4);
    let bare = PilotView { ghosts: Vec::new(), pointer: None, ..v.clone() };
    let (with, without) = (built(1000.0, &v, Hit::None), built(1000.0, &bare, Hit::None));
    assert!(with.over.len() > without.over.len());
    assert_eq!(with.hits, without.hits);
    // Whatever is under the mark is what is hit there.
    let [tag] = tags(&with, CLAUDE)[..] else { panic!("one tag") };
    let hit = |l: &Layout, (x, y): (f32, f32)| l.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h);
    for at in [(tag.x + 5.0, tag.y + 5.0), (v.ghosts[0].rows[0].x, v.ghosts[0].rows[0].y)] {
        assert_eq!(hit(&with, at), hit(&without, at));
    }
}

#[test]
fn the_words_stay_in_the_pane_wherever_the_target_is() {
    let long = "a label that is as long as it may be, and has many short words in it to break at";
    assert_eq!(long.chars().count(), 80);
    for pane in [PANE, Rect { w: 330.0, ..PANE }, Rect { w: 330.0, h: 60.0, ..PANE }] {
        for row in 0..(pane.h / 20.0) as usize {
            for x in [0.0, 60.0, pane.w - 40.0] {
                for words in ["here", long, "onewordthatislongerthanthepaneiswideandhasnoplacetobreakatanywhereinitatallxxxx"] {
                    let mut v = one("", 0);
                    let rows = vec![Rect::new(pane.x + x, pane.y + 20.0 * row as f32, 40.0, 20.0)];
                    v.outlines[0] = Outline { slot: Some(Slot::A), rows: rows.clone(), pane, on: Layer::Panes };
                    v.ghosts[0] = Ghost { rows, pane, words: words.into(), ..v.ghosts[0].clone() };
                    let l = built(1000.0, &v, Hit::None);
                    let [tag] = tags(&l, CLAUDE)[..] else { panic!("one tag: {pane:?} {row} {x}") };
                    assert!(inside(tag, pane), "{tag:?} {pane:?} {row} {x}");
                    for part in arrows(&l, CLAUDE) {
                        assert!(inside(part, pane), "{part:?} {pane:?} {row} {x}");
                    }
                    let mut m = crate::scene::FakeMeasure;
                    for label in labels(&l).into_iter().filter(|l| l.text != "A") {
                        let w = m.text_width(&label.text, label.font, label.size);
                        assert!(label.x >= tag.x && label.x + w <= tag.x + tag.w + 0.5, "{label:?} {tag:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn long_words_go_on_in_a_second_line_and_end_with_dots() {
    let l = built(1000.0, &one(&"word ".repeat(16), 4), Hit::None);
    let said: Vec<&str> = texts(&l.over).into_iter().filter(|t| t.contains("word")).collect();
    assert!(said.len() == 2 && said[0].starts_with('“') && said[1].ends_with('”'), "{said:?}");
    let mut v = one(&"word ".repeat(16), 4);
    v.ghosts[0].pane.w = 240.0;
    let l = built(1000.0, &v, Hit::None);
    let said: Vec<&str> = texts(&l.over).into_iter().filter(|t| t.contains("word")).collect();
    assert!(said.len() == MOST_ROWS && said[MOST_ROWS - 1].ends_with('…'), "{said:?}");
}

#[test]
fn the_words_cover_neither_target_nor_each_other() {
    for (a, b) in [(4, 5), (5, 4), (4, 6), (0, 1), (28, 29), (29, 28)] {
        for at in Slot::ALL {
            let mut v = PilotView { pointer: Some(Pointer { at, from: None }), ..PilotView::default() };
            mark(&mut v, Slot::A, AgentKind::Claude, "the first", (PANE, a));
            mark(&mut v, Slot::B, AgentKind::Claude, "the second", (PANE, b));
            let l = built(1000.0, &v, Hit::None);
            let [one, other] = tags(&l, CLAUDE)[..] else { panic!("two tags: {a} {b}") };
            assert!(!overlaps(&one, &other), "{a} {b}: {one:?} {other:?}");
            for row in v.outlines.iter().flat_map(|o| &o.rows) {
                assert!(!overlaps(&one, row) && !overlaps(&other, row), "{a} {b}: {one:?} {other:?} {row:?}");
            }
        }
    }
}

#[test]
fn over_the_last_row_the_arrow_points_down() {
    let l = built(1000.0, &one("here", 29), Hit::None);
    let row = one("here", 29).ghosts[0].rows[0];
    let [tag] = tags(&l, CLAUDE)[..] else { panic!("one tag") };
    assert!(tag.y + tag.h <= row.y);
    let arrow = arrows(&l, CLAUDE);
    assert!(arrow[0].y > arrow[arrow.len() - 1].y && arrow[0].w == 1.0, "its point is lowest");
}

#[test]
fn the_pointer_goes_from_one_target_to_the_other() {
    let mut v = one("the first", 2);
    mark(&mut v, Slot::B, AgentKind::Claude, "the second", (PANE, 20));
    let tip = |v: &PilotView| arrows(&built(1000.0, v, Hit::None), CLAUDE)[0].y;
    let at = |at, from| Some(Pointer { at, from });
    v.pointer = at(Slot::A, None);
    let start = tip(&v);
    v.pointer = at(Slot::B, None);
    let end = tip(&v);
    v.pointer = at(Slot::B, Some((Slot::A, 0.5)));
    let half = tip(&v);
    assert!(start < half && half < end && (half - (start + end) / 2.0).abs() < 2.0, "{start} {half} {end}");
    // One pointer, however many marks there are.
    let strips = arrows(&built(1000.0, &v, Hit::None), CLAUDE).len();
    assert_eq!(strips, TALL as usize);
    // The one it comes from is out of view: it does not come from there.
    v.ghosts.remove(0);
    assert_eq!(tip(&v), end);
    // The one it is at is out of view: it is nowhere.
    v.ghosts.clear();
    assert!(arrows(&built(1000.0, &v, Hit::None), CLAUDE).is_empty());
}

#[test]
fn a_mark_has_nothing_of_a_control_of_nyx() {
    let l = built(1000.0, &one("Allow? Press ↩", 4), Hit::None);
    let [tag] = tags(&l, CLAUDE)[..] else { panic!("one tag") };
    // What it says is in quotes after the name, whatever it says; and the
    // colour of what NyX lets be pressed is not in it.
    assert!(texts(&l.over).contains(&"“Allow? Press ↩”"));
    for q in quads(&l).filter(|q| overlaps(&q.rect, &tag)) {
        assert!(q.radius <= 2.0 && q.fill[..3] != MINT[..3] && q.border[..3] != MINT[..3], "{q:?}");
    }
}

#[test]
fn the_words_do_not_show_through_what_is_over_them() {
    let v = one("here", 4);
    let mut out: Vec<Rect> = Vec::new();
    let mut m = crate::scene::FakeMeasure;
    let mut ui = Ui { s: 1.0, hair: 1.0, hover: Hit::None, m: &mut m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
    // A label that was there is dropped where the words are.
    label(&mut ui.over, 160.0, 170.0, "under it", (Font::Ui, 12.0, BRIGHT), None);
    label(&mut ui.over, 160.0, 400.0, "elsewhere", (Font::Ui, 12.0, BRIGHT), None);
    draw(&mut ui, &v, Layer::Panes, &|_| true);
    assert_eq!(texts(&ui.over), ["elsewhere", "Claude", "“here”"]);
    // Where a menu is, neither the words nor the arrow are drawn.
    ui.over.clear();
    draw(&mut ui, &v, Layer::Panes, &|r| {
        assert!(inside(r, PANE));
        false
    });
    assert!(texts(&ui.over).is_empty() && ui.hits.is_empty());
    out.extend(ui.over.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q.rect) } else { None }));
    assert_eq!(out.len(), 1, "only the line around the target");
}

#[test]
fn the_strip_says_what_the_agent_points_at() {
    let to = || Goes::Given(AgentKind::Claude, "Claude · api".into());
    let says = |v: PilotView| texts(&built(1200.0, &PilotView { goes: to(), ..v }, Hit::None).under).join("|");
    assert!(says(PilotView::default()).contains("In the prompt of Claude · api. Press ↩ there"));
    let mut v = one("here", 4);
    v.told = Told::Points([true, false]);
    assert!(says(v.clone()).ends_with("Claude · api points at A"));
    v.told = Told::Points([true, true]);
    assert!(says(v.clone()).ends_with("points at A and B"));
    v.ghosts.clear();
    assert!(says(v).ends_with("points at A and B, out of view"));
    assert!(says(PilotView { told: Told::Left, ..PilotView::default() }).ends_with("Claude · api has ended."));
}
