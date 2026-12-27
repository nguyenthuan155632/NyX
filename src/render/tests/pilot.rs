//! Pictures of Pilot, to be looked at.

use super::*;
use crate::gitpanel::textarea::TextArea;
use crate::pilot::{AgentKind, Edit, Mic, Part, Pilot, Slot, payload, terminal};
use crate::ui::pilotbar::{Chip, Ghost, Goes, Layer, Outline, Panel, PilotView, Pointer, Share, Told};
use crate::ui::{self, Hit};

const LOG: &str = "$ cargo test\r\n   Compiling nyx\r\n\x1b[31merror[E0308]\x1b[0m: mismatched types in tests/login.rs, expected `Session` \
    but the function gives back `Option<Session>` at line 42, column 9\r\n  left: 1\r\n  right: 2\r\n\r\nlỗi: không tìm thấy tệp 错误 🚨\r\n\
    test test_login ... FAILED\r\n";

/// Draws the strip, the outlines and what is shared into the folder
/// `NYX_PICTURES`, as PPM files.
#[test]
#[ignore = "draws pictures; run with NYX_PICTURES=folder and --ignored"]
fn pictures_of_pilot() {
    let dir = std::path::PathBuf::from(std::env::var_os("NYX_PICTURES").expect("NYX_PICTURES"));
    let mut gpu = headless_gpu();
    let theme = crate::config::Colors::default().theme();
    for (name, w, s, picks, typed, hover) in [
        ("pilot-empty", 1200.0, 2.0, 0, "", Hit::None),
        ("pilot-one", 1200.0, 2.0, 1, "sửa lỗi này", Hit::None),
        ("pilot-both", 1200.0, 2.0, 2, "why does this fail after the change?", Hit::PilotCancel),
        ("pilot-third", 1200.0, 1.0, 3, "compare them", Hit::PilotChip(Slot::A)),
        ("pilot-shared", 1200.0, 2.0, 2, "", Hit::PilotChip(Slot::A)),
        ("pilot-narrow", 420.0, 2.0, 2, "why?", Hit::None),
        ("pilot-review", 1200.0, 2.0, 2, "why does this fail after the change?", Hit::None),
        ("pilot-refused", 1200.0, 1.0, 2, "why?", Hit::None),
        ("pilot-change", 1200.0, 2.0, 2, "why?", Hit::None),
        ("pilot-ask", 760.0, 2.0, 1, "why?", Hit::None),
        ("pilot-given", 1200.0, 2.0, 2, "", Hit::None),
        ("pilot-points", 1200.0, 2.0, 3, "", Hit::None),
        ("pilot-points-on-its-way", 1200.0, 1.0, 3, "", Hit::None),
        ("pilot-points-narrow", 420.0, 2.0, 2, "", Hit::None),
        ("pilot-points-left", 760.0, 1.0, 2, "", Hit::None),
        ("pilot-listens", 1200.0, 2.0, 1, "Giải thích", Hit::None),
        ("pilot-listens-first", 1200.0, 2.0, 0, "", Hit::None),
        ("pilot-listens-ends", 1200.0, 1.0, 2, "Giải thích", Hit::PilotHush),
        ("pilot-listens-narrow", 420.0, 2.0, 1, "Giải thích", Hit::None),
        ("pilot-denied", 1200.0, 2.0, 1, "why?", Hit::None),
    ] {
        let (pw, ph) = (w * s, 420.0 * s);
        let metrics = CellMetrics::new(&mut gpu, "Menlo", 14.0, s.into());
        let area = ui::content_rect(pw, ph, s);
        let rect = Rect::new(area.x + 12.0 * s, area.y + 8.0 * s, area.w - 24.0 * s, area.h - 16.0 * s);
        let (cols, lines) = ((rect.w / metrics.cell_w) as usize, (rect.h / metrics.cell_h) as usize);
        let (_pty, term) = pane_term(cols, lines, &theme, LOG);
        let mut pilot = Pilot::new();
        pilot.edit(Edit::Insert(typed.into()));
        let mut view = PilotView { keys: true, draft: pilot.draft().view(), ..PilotView::default() };
        {
            let mut guard = term.lock();
            let row = |term: &nyx_vt::Terminal, has: &str| (0..lines as i32).find(|l| term.logical_line(*l).is_some_and(|r| term.range_text(&r).contains(has))).unwrap();
            for has in ["E0308", "lỗi", "FAILED"].iter().take(picks) {
                let at = nyx_vt::Point::new(row(&guard.term, has), 0);
                pilot.pick(1, &mut guard.term, at);
            }
            let outline = |slot, spans: Vec<terminal::Span>| Outline {
                slot,
                rows: spans
                    .iter()
                    .map(|c| Rect::new(rect.x + c.from as f32 * metrics.cell_w, rect.y + c.row as f32 * metrics.cell_h, (c.to + 1 - c.from) as f32 * metrics.cell_w, metrics.cell_h))
                    .collect(),
                pane: area,
                on: Layer::Panes,
            };
            for (slot, target) in pilot.targets() {
                if let crate::pilot::Source::Terminal(anchor) = &target.source
                    && let terminal::Look::Shown(spans) = terminal::look(&guard.term, anchor)
                {
                    view.outlines.push(outline(Some(slot), spans));
                }
                view.chips[slot.index()] = Some(Chip { label: target.label.clone(), lines: target.excerpt.lines(), around: target.around(), gone: false });
            }
            if let Some(crate::pilot::Source::Terminal(anchor)) = pilot.third().map(|t| &t.source)
                && let terminal::Look::Shown(spans) = terminal::look(&guard.term, anchor)
            {
                view.waits = Some(outline(None, spans));
            }
            let found = terminal::find(&guard.term, nyx_vt::Point::new(row(&guard.term, "Compiling"), 0)).unwrap();
            view.over = Some(outline(None, terminal::shown(&guard.term, &found)));
        }
        view.asks = pilot.third().is_some();
        if let (Hit::PilotChip(slot), false) = (hover, view.asks) {
            let (text, note) = payload::quoted(&pilot.target(slot).unwrap().excerpt);
            view.share = Some(Share { slot, text, note, around: Some(false), views: Vec::new() });
        }
        let to = String::from("Claude · api");
        (view.full, view.goes) = (picks > 0, if picks > 0 { Goes::To(AgentKind::Claude, to.clone()) } else { Goes::Nobody });
        let review = |refused| Some(Panel::Review { text: pilot.payload().text().into(), kind: AgentKind::Claude, to: to.clone(), refused, part: false, goes: false, top: 0 });
        match name {
            "pilot-review" => view.panel = review(None),
            "pilot-refused" => (view.panel, view.goes) = (review(Some(("has ended", false))), Goes::Gone(to.clone())),
            "pilot-change" => {
                let text = "error[E0308]: mismatched types\n  left: 1".to_string();
                (view.keys, view.over) = (false, None);
                view.panel = Some(Panel::Change { part: Part::Target(Slot::A), field: TextArea { cursor: 13, text, ..TextArea::default() }, changed: true });
            }
            "pilot-ask" => view.goes = Goes::Ask,
            "pilot-given" => (view.keys, view.over, view.goes) = (false, None, Goes::Given(AgentKind::Claude, to.clone())),
            "pilot-points-left" => (view.keys, view.over, view.told, view.goes) = (false, None, Told::Left, Goes::Given(AgentKind::Claude, to.clone())),
            _ if name.starts_with("pilot-points") => {
                let narrow = name.ends_with("narrow");
                let (kind, to) = if narrow { (AgentKind::Codex, "Codex · api".into()) } else { (AgentKind::Claude, to.clone()) };
                let words = if narrow { ["`login` gives back an option, and the test takes a session", "الملف غير موجود"] } else { ["It gives back an option here", "Không có tệp này ở đây"] };
                // The third pick has the place of B: the two are far apart.
                if let Some(mut last) = view.waits.take() {
                    last.slot = Some(Slot::B);
                    view.outlines[1] = last;
                }
                (view.keys, view.over, view.asks) = (false, None, false);
                (view.goes, view.told) = (Goes::Given(kind, to), Told::Points([true, true]));
                view.ghosts = view.outlines.iter().zip(words).map(|(o, words)| Ghost { slot: o.slot.unwrap(), kind, words: words.into(), rows: o.rows.clone(), pane: o.pane, on: o.on }).collect();
                view.pointer = Some(Pointer { at: Slot::B, from: name.ends_with("way").then_some((Slot::A, 0.6)) });
            }
            _ => {}
        }
        // A made-up session: the words are told to the draft as it would.
        if name.starts_with("pilot-listens") {
            let now = std::time::Instant::now();
            pilot.listen(1, crate::voice::Mode::Held);
            let words = if name.ends_with("first") { "" } else { "vì sao test này fail" };
            for event in [nyx_voice::Event::Listening, nyx_voice::Event::Partial(words.into())] {
                pilot.hear(1, event, now);
            }
            if name.ends_with("ends") {
                pilot.hang_up(now);
            }
            (view.draft, view.mic) = (pilot.view(), pilot.mic());
            assert_eq!(view.mic, if name.ends_with("ends") { Mic::Ending } else { Mic::Listening });
        }
        let says = (name == "pilot-denied").then(|| {
            pilot.listen(1, crate::voice::Mode::Held);
            pilot.hear(1, nyx_voice::Event::Stopped(nyx_voice::Reason::MicDenied), std::time::Instant::now()).unwrap().says.unwrap()
        });
        paint(&mut gpu, &dir.join(format!("{name}.ppm")), (pw, ph, s), (&theme, metrics), &term, (rect, area), (&view, None), hover, says);
    }
}

/// The same over the editor: a line that wraps, and a selection in a file
/// that is not saved.
#[test]
#[ignore = "draws pictures; run with NYX_PICTURES=folder and --ignored"]
fn pictures_of_pilot_over_the_editor() {
    let dir = std::path::PathBuf::from(std::env::var_os("NYX_PICTURES").expect("NYX_PICTURES"));
    let mut gpu = headless_gpu();
    let theme = crate::config::Colors::default().theme();
    for (name, w, s, hover) in [("pilot-editor", 1200.0, 2.0, Hit::None), ("pilot-editor-review", 1200.0, 2.0, Hit::None), ("pilot-editor-narrow", 520.0, 1.0, Hit::None)] {
        let (pw, ph) = (w * s, 420.0 * s);
        let metrics = CellMetrics::new(&mut gpu, "Menlo", 14.0, s.into());
        let area = ui::content_rect(pw, ph, s);
        let rect = Rect::new(area.x + 12.0 * s, area.y + 8.0 * s, area.w - 24.0 * s, area.h - 16.0 * s);
        let (_desk, term, mut view, text) = crate::app::pictured((rect, area), metrics);
        view.goes = Goes::To(AgentKind::Claude, "Claude · api".into());
        if name.ends_with("review") {
            view.panel = Some(Panel::Review { text, kind: AgentKind::Claude, to: "Claude · api".into(), refused: None, part: false, goes: false, top: 0 });
        }
        paint(&mut gpu, &dir.join(format!("{name}.ppm")), (pw, ph, s), (&theme, metrics), &term, (rect, area), (&view, None), hover, None);
    }
}

/// The same with a line of a diff in the Git panel: a failure in the terminal
/// and the change beside it, while they are picked and once the agent points
/// at them; with the panel over the terminal; and both halves of a review.
#[test]
#[ignore = "draws pictures; run with NYX_PICTURES=folder and --ignored"]
fn pictures_of_pilot_over_a_diff() {
    let dir = std::path::PathBuf::from(std::env::var_os("NYX_PICTURES").expect("NYX_PICTURES"));
    let mut gpu = headless_gpu();
    let theme = crate::config::Colors::default().theme();
    let mono = crate::scene::Measure::text_width(&mut gpu, "0", crate::scene::Font::Mono, 100.0) / 100.0;
    for (name, w, alone, points) in [
        ("pilot-diff", 1440.0, false, false),
        ("pilot-diff-points", 1440.0, false, true),
        ("pilot-diff-narrow", 760.0, false, true),
        ("pilot-diff-review", 1440.0, true, true),
    ] {
        let (s, h) = (2.0, 620.0);
        let metrics = CellMetrics::new(&mut gpu, "Menlo", 14.0, s.into());
        let shown = crate::app::pictured_diff((w, h), metrics, mono, alone);
        let mut view = shown.view.clone();
        let to = String::from("Claude · api");
        view.goes = Goes::To(AgentKind::Claude, to.clone());
        if points {
            (view.keys, view.over, view.full) = (false, None, false);
            (view.goes, view.told) = (Goes::Given(AgentKind::Claude, to), Told::Points([true, true]));
            let words = if alone { ["This gave back 0 or 1", "Now a wide letter takes two"] } else { ["It still wants `line_42`", "It was renamed to `long` here"] };
            view.ghosts = view.outlines.iter().zip(words).map(|(o, words)| Ghost { slot: o.slot.unwrap(), kind: AgentKind::Claude, words: words.into(), rows: o.rows.clone(), pane: o.pane, on: o.on }).collect();
            view.pointer = Some(Pointer { at: Slot::B, from: None });
        }
        paint(&mut gpu, &dir.join(format!("{name}.ppm")), (w * s, h * s, s), (&theme, metrics), &shown.term, shown.places, (&view, Some(&shown.git)), Hit::None, None);
    }
}

/// Draws a window with `view` over `term` into `file`.
#[expect(clippy::too_many_arguments, reason = "all that a window shows")]
fn paint(
    gpu: &mut Gpu,
    file: &std::path::Path,
    (pw, ph, s): (f32, f32, f32),
    (theme, metrics): (&Theme, CellMetrics),
    term: &SharedTerm,
    (rect, area): (Rect, Rect),
    (view, git): (&PilotView, Option<&ui::git::GitView>),
    hover: Hit,
    says: Option<String>,
) {
    let (status, tabs) = (ui::StatusInfo { says, ..Default::default() }, [ui::TabInfo { title: "~/workspaces/nyx".into(), active: true, ..Default::default() }]);
    let panes = [ui::PaneChrome { rect: area, focused: true, chip: None, web: None }];
    let layout = ui::build(
        &ui::UiState {
            width: pw,
            height: ph,
            scale: s,
            window_focused: true,
            tabs: &tabs,
            status: &status,
            panes: &panes,
            finder: None,
            history: None,
            glass: None,
            find: None,
            workers: None,
            phone: None,
            controlled: None,
            watermark: false,
            sidebar: None,
            git,
            hover,
            tab_scroll: 0,
            reveal_active: true,
            recent: Default::default(),
            web: Some(false),
            review: None,
            popup: None,
            tip: None,
            pilot: Some(view),
            found: None,
        },
        gpu,
    );
    let mut scene = scene(theme, metrics, term, (rect, area), "");
    scene.clear[3] = 1.0;
    (scene.under, scene.over) = (&layout.under, &layout.over);
    let px = Surface::offscreen(gpu, pw as u32, ph as u32).pixels(gpu, &scene);
    let mut out = format!("P6 {} {} 255\n", px.w, px.h).into_bytes();
    out.extend(px.px.iter().flat_map(|p| [p[0], p[1], p[2]]));
    std::fs::write(file, out).expect("the picture is written");
}
