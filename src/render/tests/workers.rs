//! The browser workers of the title bar and their list, as drawn.

use super::*;
use crate::swarm::{Counts, Outcome, Pauser, RunView, Stands};
use crate::swarmlist::List;
use crate::ui::{self, Hit, WorkersList, WorkersView};
use Stands::{Asking, Over, Queued, Running, Yours};

fn shop() -> RunView {
    let mut run = RunView::sample(
        1,
        "checkout-suite",
        &[("login", Running), ("checkout", Over(Outcome::Failed)), ("search", Asking), ("profile", Yours), ("layout", Queued), ("receipt", Over(Outcome::Passed))],
    );
    let doing = [
        "Checking account name",
        "single-order: expected order_count = 1, found order_count = 2",
        "waits for you: May docs.nyx.test use the camera?",
        "https://docs.nyx.test/profile",
        "4 of 4 at a time are running",
        "Each assertion was reported, and holds",
    ];
    for (worker, doing) in run.workers.iter_mut().zip(doing) {
        worker.doing = doing.into();
    }
    run
}

/// The window `w` by `h` points at `s` with the chip of `runs`, and `list` when
/// it is open.
fn drawn(gpu: &mut Gpu, runs: &[&RunView], list: Option<&List>, (w, h, s): (f32, f32, f32)) -> (ui::Layout, Pixels) {
    let theme = crate::config::Colors::default().theme();
    let status = ui::StatusInfo::default();
    let tabs: Vec<ui::TabInfo> = ["~/shop", "Swarm · checkout-suite"]
        .iter()
        .enumerate()
        .map(|(i, t)| ui::TabInfo { title: t.to_string(), active: i == 0, badge: (i == 1).then_some(ui::Badge::NeedsYou), ..Default::default() })
        .collect();
    let workers = WorkersView {
        counts: runs.iter().fold(Counts::default(), |sum, run| sum.and(run.counts)),
        paused: runs.iter().any(|run| run.paused.is_some()),
        list: list.map(|list| WorkersList { runs, list, back: Some("~/shop") }),
    };
    let st = ui::UiState {
        width: w * s,
        height: h * s,
        scale: s,
        window_focused: true,
        tabs: &tabs,
        status: &status,
        panes: &[],
        finder: None,
        history: None,
        glass: None,
        find: None,
        workers: Some(&workers),
        phone: None,
        controlled: None,
        watermark: true,
        sidebar: None,
        git: None,
        hover: Hit::None,
        tab_scroll: 0,
        reveal_active: true,
        recent: Default::default(),
        web: Some(true),
        review: None,
        popup: None,
        tip: None,
        pilot: None,
        found: None,
    };
    let layout = ui::build(&st, gpu);
    let metrics = CellMetrics::new(gpu, "Menlo", 14.0, s.into());
    let [r, g, b] = theme.bg.map(|v| v as f32 / 255.0);
    let scene = Scene {
        clear: [r, g, b, 1.0],
        watermark: layout.watermark,
        under: &layout.under,
        panes: Vec::new(),
        over: &layout.over,
        theme: &theme,
        font_family: "Menlo",
        ligatures: true,
        metrics,
    };
    let px = Surface::offscreen(gpu, (w * s) as u32, (h * s) as u32).pixels(gpu, &scene);
    (layout, px)
}

fn opened(runs: &[&RunView]) -> List {
    let mut list = List::default();
    list.open(runs);
    list
}

#[test]
fn the_list_of_the_workers_is_drawn_over_the_window_and_the_lit_row_stands_out() {
    let mut gpu = headless_gpu();
    let run = shop();
    let runs = [&run];
    let size = (1000.0, 700.0, 1.0);
    let (_, shut) = drawn(&mut gpu, &runs, None, size);
    let (layout, open) = drawn(&mut gpu, &runs, Some(&opened(&runs)), size);
    let of = |hit| layout.hits.iter().find(|(_, h)| *h == hit).unwrap().0;
    let panel = of(Hit::Swarm);
    // Where nothing is written, and between two rows' texts.
    let empty = |r: Rect| ((r.x + r.w * 0.6) as u32, (r.y + r.h - 3.0) as u32);
    let (x, y) = empty(panel);
    assert_ne!(open.at(x, y), shut.at(x, y), "the panel covers what is under it");
    let (search, layout_row) = (of(Hit::SwarmRow((run.run, Some(2)))), of(Hit::SwarmRow((run.run, Some(4)))));
    let ((lx, ly), (ux, uy)) = (empty(search), empty(layout_row));
    assert_ne!(open.at(lx, ly), open.at(ux, uy), "the one that asks is lit");
    // Outside of it the window is as it was.
    let below = (panel.x as u32 + 40, (panel.y + panel.h) as u32 + 20);
    assert_eq!(open.at(below.0, below.1), shut.at(below.0, below.1));
    // Letters are there: more than one colour in the row's first line.
    let line: std::collections::HashSet<[u8; 4]> = open.area(search.x + 20.0, search.y + 8.0, search.x + 120.0, search.y + 24.0).collect();
    assert!(line.len() > 8, "{} colours", line.len());
}

/// Draws the chip and the list into the folder `NYX_PICTURES`, as PPM files, to
/// be looked at.
#[test]
#[ignore = "draws pictures; run with NYX_PICTURES=folder and --ignored"]
fn pictures_of_the_workers() {
    let dir = std::path::PathBuf::from(std::env::var_os("NYX_PICTURES").expect("NYX_PICTURES"));
    let mut gpu = headless_gpu();
    let one = shop();
    let two = RunView { paused: Some(Pauser::Person), ..RunView::sample(2, "accessibility", &[("menu", Running), ("dialog", Queued), ("table", Queued)]) };
    let long: Vec<(String, Stands)> = (0..24).map(|n| (format!("scenario-{n}"), if n < 4 { Running } else { Queued })).collect();
    let long: Vec<(&str, Stands)> = long.iter().map(|(name, stands)| (name.as_str(), *stands)).collect();
    let many = RunView::sample(3, "everything", &long);
    let calm = RunView::sample(4, "calm", &[("login", Running), ("cart", Running), ("search", Queued)]);
    let both = [&one, &two];
    for (name, runs, open, size) in [
        ("chip", &both[..], false, (1440.0, 200.0, 2.0)),
        ("chip-calm", &[&calm][..], false, (1440.0, 200.0, 2.0)),
        ("chip-narrow", &both[..], false, (560.0, 200.0, 2.0)),
        ("list", &both[..], true, (1440.0, 900.0, 2.0)),
        ("list-1x", &both[..1], true, (1100.0, 700.0, 1.0)),
        ("list-narrow", &both[..], true, (420.0, 520.0, 2.0)),
        ("list-smallest", &both[..], true, (360.0, 240.0, 2.0)),
        ("list-many", &[&many][..], true, (1440.0, 700.0, 2.0)),
        ("list-empty", &[][..], true, (1440.0, 400.0, 2.0)),
    ] {
        let list = opened(runs);
        let (_, px) = drawn(&mut gpu, runs, open.then_some(&list), size);
        let mut out = format!("P6 {} {} 255\n", px.w, px.h).into_bytes();
        out.extend(px.px.iter().flat_map(|p| [p[0], p[1], p[2]]));
        std::fs::write(dir.join(format!("{name}.ppm")), out).expect("the picture is written");
    }
}
