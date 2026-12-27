//! The strip and the outlines of Pilot, laid out without a window.

use super::*;
use crate::gitpanel::textarea::TextArea;
use crate::pilot::AgentKind;
use crate::scene::FakeMeasure;
use crate::swarm::{RunView, Stands};
use crate::swarmlist::List;

mod over_git;
mod over_page;

pub(super) fn state<'a>(w: f32, status: &'a StatusInfo, pilot: Option<&'a PilotView>, hover: Hit) -> UiState<'a> {
    UiState {
        width: w,
        height: 900.0,
        scale: 1.0,
        window_focused: true,
        tabs: &[],
        status,
        panes: &[],
        finder: None,
        history: None,
        glass: None,
        find: None,
        workers: None,
        phone: None,
        controlled: None,
        watermark: false,
        sidebar: None,
        git: None,
        hover,
        tab_scroll: 0,
        reveal_active: true,
        recent: Default::default(),
        web: Some(false),
        review: None,
        popup: None,
        tip: None,
        pilot,
        found: None,
    }
}

pub(crate) fn built(w: f32, v: &PilotView, hover: Hit) -> Layout {
    build(&state(w, &StatusInfo::default(), Some(v), hover), &mut FakeMeasure)
}

/// The same with the text as `measure` has it, and also without Pilot.
pub(crate) fn built_by(w: f32, v: Option<&PilotView>, measure: &mut dyn Measure) -> Layout {
    build(&state(w, &StatusInfo::default(), v, Hit::None), measure)
}

/// What is drawn over the pages, with `scale` pixels a point.
pub(crate) fn on_pages(v: &PilotView, scale: f32) -> Vec<(u64, Vec<Prim>)> {
    let mut m = FakeMeasure;
    over_pages(&mut Ui { s: scale, hair: 1.0, hover: Hit::None, m: &mut m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None }, v)
}

/// The colour an agent is known by.
pub(crate) fn color_of(kind: AgentKind) -> Rgba {
    crate::ui::statusbar::agent_color(kind.program())
}

fn rect_of(l: &Layout, hit: Hit) -> Option<Rect> {
    l.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r)
}

pub(crate) fn texts(prims: &[Prim]) -> Vec<&str> {
    prims.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l.text.as_str()) } else { None }).collect()
}

fn says(l: &Layout, text: &str) -> bool {
    texts(&l.under).contains(&text)
}

fn chip_of(label: &str) -> Option<Chip> {
    Some(Chip { label: label.into(), lines: 1, around: Some(false), gone: false })
}

/// The chip of a request, which has no lines around it.
fn asked() -> Option<Chip> {
    chip_of("A second click submits twice").map(|chip| Chip { around: None, lines: 31, ..chip })
}

fn both() -> PilotView {
    PilotView { keys: true, chips: [chip_of("test_login … failed"), chip_of("fn login()")], ..PilotView::default() }
}

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[test]
fn the_pilot_strip_has_the_place_of_the_status_bar_and_no_pane_under_it() {
    let status = StatusInfo::default();
    let plain = build(&state(1200.0, &status, None, Hit::None), &mut FakeMeasure);
    assert_eq!(rect_of(&plain, Hit::Pilot), None);
    let l = built(1200.0, &both(), Hit::None);
    let (bar, content) = (rect_of(&l, Hit::Pilot).unwrap(), content_rect(1200.0, 900.0, 1.0));
    assert!(bar.y >= content.y + content.h && bar.y + bar.h <= 900.0, "{bar:?} {content:?}");
    for (r, hit) in &l.hits {
        if matches!(hit, Hit::PilotField | Hit::PilotChip(_) | Hit::PilotAround(_) | Hit::PilotRemove(_) | Hit::PilotCancel) {
            assert!(r.x >= bar.x && r.x + r.w <= bar.x + bar.w && r.y >= bar.y && r.y + r.h <= bar.y + bar.h, "{hit:?} {r:?}");
        }
    }
}

#[test]
fn each_pilot_control_is_where_it_is_drawn() {
    let l = built(1200.0, &both(), Hit::None);
    for hit in Slot::ALL.into_iter().flat_map(|s| [Hit::PilotAround(s), Hit::PilotRemove(s)]).chain([Hit::PilotField, Hit::PilotCancel]) {
        let (x, y) = center(rect_of(&l, hit).unwrap_or_else(|| panic!("no {hit:?}")));
        assert_eq!(l.hit(x, y), hit);
    }
    // The words of a chip are the chip itself.
    let a = rect_of(&l, Hit::PilotChip(Slot::A)).unwrap();
    assert_eq!(l.hit(a.x + 5.0, a.y + a.h / 2.0), Hit::PilotChip(Slot::A));
    assert!(rect_of(&l, Hit::PilotChip(Slot::B)).unwrap().x > a.x + a.w);
    assert!(says(&l, "test_login … failed") && says(&l, "fn login()"));
}

#[test]
fn a_removed_pilot_target_leaves_the_other_with_its_letter() {
    let v = PilotView { chips: [None, chip_of("fn login()")], keys: true, ..PilotView::default() };
    let l = built(1200.0, &v, Hit::None);
    assert_eq!(rect_of(&l, Hit::PilotChip(Slot::A)), None);
    assert!(rect_of(&l, Hit::PilotChip(Slot::B)).is_some());
    assert!(says(&l, "A") && says(&l, "B") && says(&l, "Click some text"));
}

#[test]
fn while_a_third_pick_waits_the_pilot_chips_are_the_answer() {
    let waits = Some(outline_of(None, 40.0, 300.0));
    let l = built(1200.0, &PilotView { asks: true, waits, ..both() }, Hit::None);
    assert!(says(&l, "Replace which?"));
    // It is outlined, and has no letter.
    let orange = |p: &Prim| matches!(p, Prim::Quad(q) if q.fill[..3] == ORANGE[..3]);
    assert!(l.over.iter().any(orange) && texts(&l.over).is_empty());
    for slot in Slot::ALL {
        assert_eq!(rect_of(&l, Hit::PilotRemove(slot)), None);
        let r = rect_of(&l, Hit::PilotChip(slot)).unwrap();
        // All of it, to its end.
        assert_eq!(l.hit(r.x + r.w - 2.0, r.y + r.h / 2.0), Hit::PilotChip(slot));
    }
}

#[test]
fn the_pilot_strip_keeps_its_pieces_apart_at_any_width() {
    let mut v = both();
    v.chips[0] = Some(Chip { label: "a long label of a test … that failed".into(), lines: 7, around: Some(true), gone: true });
    for w in 60..1600 {
        let l = built(w as f32, &v, Hit::None);
        let bar = rect_of(&l, Hit::Pilot).unwrap();
        let mut pieces: Vec<Rect> =
            l.hits.iter().filter(|(_, h)| matches!(h, Hit::PilotField | Hit::PilotChip(_) | Hit::PilotCancel)).map(|(r, _)| *r).collect();
        pieces.sort_by(|a, b| a.x.total_cmp(&b.x));
        for pair in pieces.windows(2) {
            assert!(pair[0].x + pair[0].w <= pair[1].x + 0.01, "{w}: {pair:?}");
        }
        assert!(pieces.iter().all(|r| r.w > 0.0 && r.x >= bar.x && r.x + r.w <= bar.x + bar.w), "{w}: {pieces:?}");
        // Closing it and writing in it go last.
        if w >= 240 {
            assert!(rect_of(&l, Hit::PilotCancel).is_some() && rect_of(&l, Hit::PilotField).is_some(), "{w}");
        }
        if w >= 420 {
            assert!(Slot::ALL.iter().all(|s| rect_of(&l, Hit::PilotChip(*s)).is_some()), "{w}");
        }
    }
}

#[test]
fn the_pilot_field_has_a_caret_only_with_the_keys() {
    let draft = TabEdit { text: "sửa lỗi".into(), caret: "sửa".len(), ..TabEdit::default() };
    let mut v = PilotView { draft, keys: true, ..PilotView::default() };
    let l = built(1200.0, &v, Hit::None);
    let (field, caret) = (rect_of(&l, Hit::PilotField).unwrap(), l.caret.expect("a caret"));
    assert!(caret.x > field.x && caret.x < field.x + field.w && caret.y >= field.y, "{caret:?} {field:?}");
    v.keys = false;
    let l = built(1200.0, &v, Hit::None);
    assert_eq!(l.caret, None);
    assert!(says(&l, "sửa lỗi"));
    v.draft = TabEdit::default();
    assert!(says(&built(1200.0, &v, Hit::None), "⇧⌘P to type here"));
}

#[test]
fn the_pilot_strip_says_what_the_status_bar_would() {
    let status = StatusInfo { says: Some("No microphone".into()), ..StatusInfo::default() };
    let v = both();
    let l = build(&state(1200.0, &status, Some(&v), Hit::None), &mut FakeMeasure);
    assert!(says(&l, "No microphone"));
    assert!(rect_of(&l, Hit::PilotField).is_some() && rect_of(&l, Hit::PilotCancel).is_some());
}

// ----- over the panes -------------------------------------------------------

const PANE: Rect = Rect { x: 0.0, y: 46.0, w: 1200.0, h: 700.0 };

fn outline_of(slot: Option<Slot>, x: f32, w: f32) -> Outline {
    Outline { slot, rows: vec![Rect::new(x, 200.0, w, 20.0), Rect::new(0.0, 220.0, 90.0, 20.0)], pane: PANE, on: Layer::Panes }
}

#[test]
fn pilot_outlines_take_no_clicks_and_say_their_letter() {
    let v = PilotView { outlines: vec![outline_of(Some(Slot::B), 40.0, 300.0)], over: Some(outline_of(None, 40.0, 300.0)), ..both() };
    let l = built(1200.0, &v, Hit::None);
    assert_eq!(l.hit(100.0, 210.0), Hit::None);
    assert_eq!(texts(&l.over), ["B"]);
    // The letter is beside the text, not on it.
    let (letter, rows) = (texts_at(&l.over, "B"), &v.outlines[0].rows);
    assert!(rows.iter().all(|r| !r.contains(letter.0, letter.1)), "{letter:?}");
}

fn texts_at(prims: &[Prim], text: &str) -> (f32, f32) {
    prims.iter().find_map(|p| if let Prim::Label(l) = p { (l.text == text).then_some((l.x, l.y)) } else { None }).unwrap()
}

#[test]
fn a_pilot_letter_stays_in_its_pane_and_off_its_text() {
    for (x, w) in [(0.0, 100.0), (40.0, 1160.0), (0.0, 1200.0), (1190.0, 10.0)] {
        for top in [46.0, 300.0] {
            let row = Rect::new(x, top, w, 20.0);
            let frame = around(&[row], 4.0, 1.0).unwrap();
            let tag = tag_place(frame, PANE, 1.0);
            assert!(tag.x >= PANE.x && tag.x + tag.w <= PANE.x + PANE.w && tag.y >= PANE.y, "{tag:?}");
            assert!(!overlaps(&tag, &row), "{tag:?} {row:?}");
        }
    }
}

#[test]
fn a_pilot_letter_does_not_show_through_a_palette() {
    let v = PilotView { outlines: vec![outline_of(Some(Slot::A), 40.0, 300.0)], ..both() };
    let status = StatusInfo::default();
    let st = UiState { glass: Some(&GlassView { fill: 0.5, blur: 0.5 }), ..state(1200.0, &status, Some(&v), Hit::None) };
    assert!(!texts(&build(&st, &mut FakeMeasure).over).contains(&"A"));
}

/// The list of browser workers has the keys and the clicks while it is open, and
/// Pilot both again after it.
#[test]
fn the_list_of_workers_lies_over_all_of_pilot_but_its_strip() {
    let run = RunView::sample(1, "shop", &[("login", Stands::Running)]);
    let (runs, mut list, status) = ([&run], List::default(), StatusInfo::default());
    list.open(&runs);
    let outlines = vec![outline_of(Some(Slot::A), 40.0, 300.0)];
    for v in [PilotView { outlines, ..both() }, PilotView { panel: review("Why?", None, 0), ..full(to_claude()) }] {
        let drawn = |open: bool| {
            let workers = WorkersView { counts: run.counts, paused: false, list: open.then_some(WorkersList { runs: &runs, list: &list, back: None }) };
            build(&UiState { workers: Some(&workers), ..state(1200.0, &status, Some(&v), Hit::None) }, &mut FakeMeasure)
        };
        let (with, without) = (drawn(true), drawn(false));
        assert!(texts(&with.over).contains(&"BROWSER WORKERS") && !texts(&without.over).contains(&"BROWSER WORKERS"));
        let of_pilot = |l: &Layout| texts(&l.over).iter().any(|t| *t == "A" || t.contains("Claude · api"));
        assert!(of_pilot(&without) && !of_pilot(&with));
        assert!(rect_of(&with, Hit::PilotField).is_some(), "its strip stays");
    }
}

#[test]
fn the_pilot_shows_exactly_what_would_be_shared() {
    let text = format!("FAILED here\n  left: 1\n{}", "x".repeat(300));
    let share = Share { slot: Slot::A, text: text.clone(), note: None, around: Some(false), views: Vec::new() };
    let mut v = PilotView { share: Some(share), ..both() };
    let l = built(1200.0, &v, Hit::PilotChip(Slot::A));
    let shown = texts(&l.over);
    assert!(shown[0].starts_with("A · shared exactly like this"), "{shown:?}");
    // Every character of it, a long line in several rows.
    assert_eq!(shown[1..].concat(), text.replace('\n', ""));
    assert!(shown.len() > 5);
    // A page would hide it: it keeps off it, over the other pane.
    let half = |x: f32| PaneChrome { rect: Rect::new(x, 46.0, 600.0, 802.0), focused: false, chip: None, web: None };
    let (panes, status) = ([half(0.0), half(600.0)], StatusInfo::default());
    let mut head = |views: Vec<Rect>| {
        v.share.as_mut().unwrap().views = views;
        let st = UiState { panes: &panes, ..state(1200.0, &status, Some(&v), Hit::PilotChip(Slot::A)) };
        let l = build(&st, &mut FakeMeasure);
        l.over.iter().find_map(|p| if let Prim::Label(l) = p { l.text.starts_with("A · ").then_some(l.x) } else { None })
    };
    assert!(head(Vec::new()).unwrap() < 500.0);
    assert!(head(vec![Rect::new(0.0, 46.0, 500.0, 802.0)]).unwrap() > 500.0);
    // Where a page is everywhere it is not shown at all.
    assert_eq!(head(vec![Rect::new(0.0, 46.0, 1200.0, 802.0)]), None);
}

// ----- what delivers it -----------------------------------------------------

const TO: Hit = Hit::PilotButton(Button::To);
const INSERT: Hit = Hit::PilotButton(Button::Insert);
const COPY: Hit = Hit::PilotButton(Button::Copy);

fn to_claude() -> Goes {
    Goes::To(AgentKind::Claude, "Claude · api".into())
}

fn full(goes: Goes) -> PilotView {
    PilotView { goes, full: true, ..both() }
}

fn review(text: &str, refused: Option<(&'static str, bool)>, top: usize) -> Option<Panel> {
    Some(Panel::Review { text: text.into(), kind: AgentKind::Claude, to: "Claude · api".into(), refused, part: false, goes: false, top })
}

#[test]
fn the_pilot_strip_says_where_the_draft_goes() {
    let l = built(1200.0, &full(to_claude()), Hit::None);
    assert!(says(&l, "→ Claude · api") && says(&l, "Insert…"));
    for hit in [TO, INSERT, COPY] {
        let (x, y) = center(rect_of(&l, hit).unwrap_or_else(|| panic!("no {hit:?}")));
        assert_eq!(l.hit(x, y), hit);
    }
    // Several: the person is asked. None, or gone: it can only be copied.
    let l = built(1200.0, &full(Goes::Ask), Hit::None);
    assert!(says(&l, "→ Which agent?") && rect_of(&l, TO).is_some());
    let l = built(1200.0, &full(Goes::Nobody), Hit::None);
    assert!(says(&l, "No agent runs") && rect_of(&l, TO).is_none() && rect_of(&l, INSERT).is_none() && rect_of(&l, COPY).is_some());
    let l = built(1200.0, &full(Goes::Gone("Claude · api".into())), Hit::None);
    assert!(says(&l, "→ Claude · api has ended") && rect_of(&l, TO).is_some() && rect_of(&l, INSERT).is_none() && rect_of(&l, COPY).is_some());
    // With nothing to share there is nothing to do with it.
    let l = built(1200.0, &PilotView { goes: to_claude(), ..PilotView::default() }, Hit::None);
    assert!(rect_of(&l, INSERT).is_none() && rect_of(&l, COPY).is_none());
}

/// The request to repair findings has a chip of its own before A and B: one
/// click reads it, one takes it out, and none does once an agent has it.
#[test]
fn a_request_to_repair_has_a_chip_beside_both_targets() {
    let v = PilotView { request: asked(), ..full(to_claude()) };
    for w in [450.0, 700.0, 900.0, 1200.0] {
        let l = built(w, &v, Hit::None);
        let at = |hit| rect_of(&l, hit).unwrap_or_else(|| panic!("{w}: no {hit:?}"));
        let (chip, out) = (at(Hit::PilotRequest), center(at(Hit::PilotDropRequest)));
        assert!(says(&l, "Fix") && chip.x + chip.w <= at(Hit::PilotChip(Slot::A)).x && at(Hit::PilotChip(Slot::B)).w > 0.0, "{w}");
        assert_eq!((l.hit(chip.x + 5.0, chip.y + chip.h / 2.0), l.hit(out.0, out.1)), (Hit::PilotRequest, Hit::PilotDropRequest), "{w}");
    }
    let given = PilotView { goes: Goes::Given(AgentKind::Claude, "Claude · api".into()), ..v.clone() };
    assert_eq!(rect_of(&built(1200.0, &given, Hit::None), Hit::PilotDropRequest), None);
    // Open to be changed, its text can be had back as the review made it.
    let change = |changed| PilotView { keys: false, panel: Some(Panel::Change { part: Part::Request, field: Default::default(), changed }), ..v.clone() };
    let l = built(1200.0, &change(true), Hit::None);
    assert!(says(&l, "As made") && !says(&l, "As picked") && rect_of(&l, Hit::PilotButton(Button::Restore)).is_some());
    assert!(!says(&built(1200.0, &change(false), Hit::None), "As made"));
}

#[test]
fn what_delivers_a_pilot_draft_leaves_room_for_the_rest() {
    let changing = Panel::Change { part: Part::Target(Slot::A), field: Default::default(), changed: true };
    let views = [
        full(to_claude()),
        full(Goes::Ask),
        full(Goes::Gone("Claude · a project with a long name".into())),
        PilotView { panel: Some(changing), ..full(to_claude()) },
        full(Goes::Given(AgentKind::Codex, "Codex · api".into())),
        PilotView { request: asked(), ..full(to_claude()) },
    ];
    for (n, v) in views.iter().enumerate() {
        for w in (60..1600).step_by(3) {
            let l = built(w as f32, v, Hit::None);
            let bar = rect_of(&l, Hit::Pilot).unwrap();
            let on_strip = |h: &Hit| matches!(h, Hit::PilotField | Hit::PilotChip(_) | Hit::PilotRequest | Hit::PilotCancel | Hit::PilotButton(_));
            let mut pieces: Vec<Rect> = l.hits.iter().filter(|(_, h)| on_strip(h)).map(|(r, _)| *r).collect();
            pieces.sort_by(|a, b| a.x.total_cmp(&b.x));
            for pair in pieces.windows(2) {
                assert!(pair[0].x + pair[0].w <= pair[1].x + 0.01, "{n} {w}: {pair:?}");
            }
            assert!(pieces.iter().all(|r| r.w > 0.0 && r.x >= bar.x && r.x + r.w <= bar.x + bar.w), "{n} {w}: {pieces:?}");
            assert!(w < 240 || rect_of(&l, Hit::PilotCancel).is_some(), "{n} {w}");
            assert!(w < 420 || Slot::ALL.iter().all(|s| rect_of(&l, Hit::PilotChip(*s)).is_some()), "{n} {w}");
        }
    }
}

#[test]
fn the_pilot_review_shows_all_that_goes_and_to_whom() {
    let text = format!("Why?\n\nTarget A · terminal · x\n> {}\n>\n> end", "long ".repeat(60));
    let v = PilotView { panel: review(&text, None, 0), ..full(to_claude()) };
    let l = built(1200.0, &v, Hit::None);
    let shown = texts(&l.over);
    assert!(shown[0].contains("Claude · api") && shown[1].contains('↩'), "{shown:?}");
    assert_eq!(shown[2..].concat(), text.replace('\n', ""));
    assert!(says(&l, "Insert ↩"));
    let (all, fit) = l.pilot_rows.expect("it is on screen");
    assert!(all == fit && all > 6);
    // A click on it picks nothing under it.
    let r = l.hits.iter().rev().find(|(_, h)| *h == Hit::Pilot).unwrap().0;
    assert_eq!(l.hit(r.x + 20.0, r.y + 20.0), Hit::Pilot);
    // What was refused says why, and can still be copied.
    let v = PilotView { panel: review(&text, Some(("has ended", false)), 0), ..full(Goes::Gone("Claude · api".into())) };
    let l = built(1200.0, &v, Hit::None);
    assert!(texts(&l.over)[0].contains("Not inserted: Claude · api has ended") && texts(&l.over)[1].contains("Copy it"));
    assert!(rect_of(&l, COPY).is_some());
    // And that the agent has a part of it all the same, in full.
    let Some(Panel::Review { text, kind, to, goes, top, .. }) = review(&text, None, 0) else { unreachable!() };
    let panel = Some(Panel::Review { text, kind, to, refused: Some(("is not reading what is typed", true)), part: true, goes, top });
    let l = built(1200.0, &PilotView { panel, ..full(to_claude()) }, Hit::None);
    let shown = texts(&l.over);
    assert!(shown[0].ends_with("is not reading what is typed"), "{shown:?}");
    assert!(shown[1].contains("the part that is in the prompt already") && shown[1].ends_with("try again"), "{shown:?}");
}

#[test]
fn a_pilot_review_that_does_not_fit_says_so_and_scrolls() {
    let text = (1..=200).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
    let at = |top| {
        let v = PilotView { panel: review(&text, None, top), ..full(to_claude()) };
        let l = built(1200.0, &v, Hit::None);
        let r = l.hits.iter().rev().find(|(_, h)| *h == Hit::Pilot).unwrap().0;
        assert!(r.y >= 0.0 && r.y + r.h <= 900.0, "{r:?}");
        (texts(&l.over).into_iter().map(String::from).collect::<Vec<_>>(), l.pilot_rows.unwrap())
    };
    let (shown, (all, fit)) = at(0);
    assert!(all == 200 && fit < 60 && shown[2] == "line 1", "{fit} {shown:?}");
    assert_eq!(shown.last().unwrap(), &format!("Lines 1 to {fit} of 200: scroll to read the rest"));
    let (shown, _) = at(200 - fit);
    assert_eq!(shown[shown.len() - 2], "line 200");
    // Past its end there is nothing more.
    assert_eq!(at(9999).0, shown);
}

#[test]
fn a_pilot_review_under_a_palette_is_not_on_screen() {
    let (status, v) = (StatusInfo::default(), PilotView { panel: review("why?", None, 0), ..full(to_claude()) });
    let st = UiState { glass: Some(&GlassView { fill: 0.5, blur: 0.5 }), ..state(1200.0, &status, Some(&v), Hit::None) };
    assert_eq!(build(&st, &mut FakeMeasure).pilot_rows, None);
    assert!(built(1200.0, &v, Hit::None).pilot_rows.is_some());
}

#[test]
fn the_text_of_a_pilot_target_is_changed_where_it_shows() {
    let field = TextArea { text: "token=abc\nretry".into(), cursor: 5, ..TextArea::default() };
    let v = PilotView { keys: false, panel: Some(Panel::Change { part: Part::Target(Slot::A), field, changed: true }), ..full(to_claude()) };
    let l = built(1200.0, &v, Hit::None);
    let shown = texts(&l.over);
    assert_eq!(shown[2..], ["token=abc", "retry"]);
    let line = |end: usize| rect_of(&l, Hit::PilotLine(end)).unwrap_or_else(|| panic!("no row to {end}"));
    let (first, caret) = (line("token=abc".len()), l.caret.expect("a caret"));
    assert!(caret.x > first.x && caret.y >= first.y - 1.0 && caret.y + caret.h <= first.y + first.h + 1.0, "{caret:?} {first:?}");
    let (x, y) = center(line("token=abc\nretry".len()));
    assert_eq!(l.hit(x, y), Hit::PilotLine("token=abc\nretry".len()));
    // Instead of what delivers it: it is not done yet.
    assert!(rect_of(&l, Hit::PilotButton(Button::Done)).is_some() && rect_of(&l, Hit::PilotButton(Button::Restore)).is_some());
    assert!(rect_of(&l, INSERT).is_none() && l.pilot_rows.is_none());
}

#[test]
fn after_the_draft_went_the_pilot_strip_only_says_so() {
    let v = PilotView { keys: false, ..full(Goes::Given(AgentKind::Claude, "Claude · api".into())) };
    let l = built(1200.0, &v, Hit::None);
    assert!(texts(&l.under).iter().any(|t| t.starts_with("In the prompt of Claude · api")), "{:?}", texts(&l.under));
    let left: Vec<Hit> = l.hits.iter().map(|(_, h)| *h).filter(|h| matches!(h, Hit::PilotButton(_) | Hit::PilotField | Hit::PilotRemove(_) | Hit::PilotAround(_) | Hit::PilotCancel)).collect();
    assert_eq!((left, l.caret), (vec![Hit::PilotCancel], None));
    assert!(says(&l, "test_login … failed"), "the targets stay");
}
