//! The browser workers: their chip in the title bar and their list.

use super::*;
use crate::swarm::{Counts, Outcome, Pauser, RunView, Stands};
use crate::swarmlist::{Deed, List};
use Stands::{Asking, Over, Queued, Running};

const FAILED: Stands = Over(Outcome::Failed);

fn shop() -> RunView {
    RunView::sample(1, "checkout-suite", &[("login", Running), ("checkout", FAILED), ("search", Asking), ("layout", Queued)])
}

fn all(l: &Layout) -> Vec<Label> {
    l.over.iter().chain(&l.under).filter_map(|p| if let Prim::Label(l) = p { Some(l.clone()) } else { None }).collect()
}

fn texts(l: &Layout) -> Vec<String> {
    l.over.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l.text.to_string()) } else { None }).collect()
}

fn view<'a>(runs: &'a [&'a RunView], list: Option<&'a List>, back: Option<&'a str>) -> WorkersView<'a> {
    let counts = runs.iter().fold(Counts::default(), |sum, run| sum.and(run.counts));
    WorkersView { counts, paused: runs.iter().any(|r| r.paused.is_some()), list: list.map(|list| WorkersList { runs, list, back }) }
}

/// The window `w` by `h` points with the list of `runs` open.
fn drawn(runs: &[&RunView], list: &List, back: Option<&str>, (w, h, s): (f32, f32, f32)) -> Layout {
    let (t, status) = (tabs(2), StatusInfo::default());
    let workers = view(runs, Some(list), back);
    let mut st = state(w * s, h * s, &t, &status);
    (st.scale, st.workers) = (s, Some(&workers));
    build(&st, &mut Fake)
}

fn opened(runs: &[&RunView]) -> List {
    let mut list = List::default();
    list.open(runs);
    list
}

#[test]
fn the_chip_is_there_only_with_workers_and_says_how_many_stand_how() {
    let (t, status, run) = (tabs(2), StatusInfo::default(), shop());
    let mut st = state(3200.0, 1200.0, &t, &status);
    let without = build(&st, &mut Fake);
    assert!(!without.hits.iter().any(|(_, hit)| *hit == Hit::SwarmButton));
    let runs = [&run];
    let workers = view(&runs, None, None);
    st.workers = Some(&workers);
    let l = build(&st, &mut Fake);
    let chip = rect_of(&l, Hit::SwarmButton);
    let inside: Vec<Label> = all(&l).into_iter().filter(|b| chip.contains(b.x, b.y)).collect();
    let said: Vec<&str> = inside.iter().map(|b| &*b.text).collect();
    assert_eq!(said, ["Swarm", "1", "1", "1", "1"], "one asks, one runs, one waits for a slot, one failed");
    assert!(inside.iter().all(|b| b.x + Fake.text_width(&b.text, b.font, b.size) <= chip.x + chip.w));
    let dots: Vec<Rgba> = l
        .under
        .iter()
        .filter_map(|p| if let Prim::Quad(q) = p { Some(q) } else { None })
        .filter(|q| chip.contains(q.rect.x, q.rect.y) && (q.rect.w, q.rect.h) == (14.0, 14.0))
        .map(|q| q.fill)
        .collect();
    assert_eq!(dots, [ORANGE, MINT, MUTED, RED]);
    let (x, y) = center(chip);
    assert_eq!(l.hit(x, y), Hit::SwarmButton);
    // The other buttons stay as they were, left and right of it.
    assert_eq!(rect_of(&l, Hit::WatermarkButton), rect_of(&without, Hit::WatermarkButton));
    assert!(chip.x + chip.w <= rect_of(&l, Hit::WatermarkButton).x && rect_of(&l, Hit::FinderButton).x < chip.x);
}

/// It matters more than the five chips that are always there, and like them
/// never crosses another button.
#[test]
fn the_chip_of_the_workers_outlasts_the_other_chips() {
    let (t, status, run) = (tabs(3), StatusInfo::default(), RunView { paused: Some(Pauser::Person), ..shop() });
    let runs = [&run];
    let workers = view(&runs, None, None);
    let order = [
        Hit::MenuButton,
        Hit::GlassButton,
        Hit::SplitButton,
        Hit::WatermarkButton,
        Hit::SwarmButton,
        Hit::FinderButton,
        Hit::HistoryButton,
        Hit::GitButton,
        Hit::WebButton,
        Hit::PilotToggle,
        Hit::PhoneButton,
    ];
    let mut seen = std::collections::BTreeSet::new();
    for w in 200..1600 {
        let mut st = state(w as f32, 600.0, &t, &status);
        (st.scale, st.workers) = (1.0, Some(&workers));
        let l = build(&st, &mut Fake);
        let has = |hit| l.hits.iter().any(|(_, h)| *h == hit);
        let shown = order.iter().take_while(|&&h| has(h)).count();
        assert_eq!(order.iter().filter(|&&h| has(h)).count(), shown, "{w}: one goes before those after it");
        for pair in order[..shown].windows(2) {
            let (a, b) = (rect_of(&l, pair[1]), rect_of(&l, pair[0]));
            assert!(a.x + a.w <= b.x && b.x + b.w <= st.width, "{w}: {pair:?}");
        }
        seen.insert(shown);
    }
    assert!((4..=11).all(|n| seen.contains(&n)), "each at its own width: {seen:?}");
}

#[test]
fn each_task_has_a_row_with_all_that_is_known_of_it() {
    let run = shop();
    let runs = [&run];
    let l = drawn(&runs, &opened(&runs), None, (1200.0, 800.0, 2.0));
    let texts = texts(&l);
    for text in [
        "BROWSER WORKERS",
        "checkout-suite",
        "1 needs you, 2 active, 1 queued, 1 failed",
        "login",
        "Running",
        "WebKit · claude · w1 · 0/4 checks · 1:05",
        "Chrome · claude · w2 · 1/4 checks · 1:06",
        "Failed",
        "Needs you",
        "Queued",
        "what layout is at",
        // The one that asks is lit: whose buttons these are.
        "checkout-suite · search",
        "Inspect",
        "Take over",
        "Cancel task",
        "Pause queue",
        "Stop run",
    ] {
        assert!(texts.iter().any(|t| t == text), "{text}: {texts:?}");
    }
    let panel = rect_of(&l, Hit::Swarm);
    for (n, worker) in run.workers.iter().enumerate() {
        let row = rect_of(&l, Hit::SwarmRow((run.run, Some(n))));
        let (x, y) = center(row);
        assert_eq!(l.hit(x, y), Hit::SwarmRow((run.run, Some(n))), "{}", worker.task);
    }
    let search = run.workers[2].session;
    for deed in [Deed::Inspect(search), Deed::TakeOver(search), Deed::Cancel(search), Deed::Pause(run.run), Deed::Stop(run.run)] {
        let (x, y) = center(rect_of(&l, Hit::SwarmDo(deed)));
        assert_eq!(l.hit(x, y), Hit::SwarmDo(deed));
    }
    // Anywhere else on it is of the list too: nothing under it is clicked.
    assert_eq!(l.hit(panel.x + 2.0, panel.y + panel.h - 2.0), Hit::Swarm);
}

/// All of it is in the panel, and that in the window, however many there are
/// and however little room.
#[test]
fn nothing_of_the_list_leaves_it_in_any_window() {
    let long = "a task whose name is far too long to be shown whole in any row of the list";
    let many: Vec<(&str, Stands)> = [(long, Running), ("b", FAILED), ("c", Asking), (long, Queued)].into_iter().cycle().take(40).collect();
    let mut big = RunView::sample(1, long, &many);
    big.paused = Some(Pauser::Person);
    for worker in &mut big.workers {
        (worker.doing, worker.attempt) = ("what it does, told in more words than fit. ".repeat(5), 3);
    }
    let small = RunView::sample(2, "small", &[("x", Running)]);
    let both = [&big, &small];
    for s in [1.0, 2.0] {
        for (w, h) in [(360.0, 240.0), (420.0, 300.0), (640.0, 480.0), (1440.0, 900.0), (2560.0, 1440.0)] {
            for lit in [None, Some(0), Some(2), Some(39)] {
                let mut list = opened(&both);
                list.light((big.run, lit));
                let l = drawn(&both, &list, Some("a tab with a long title of its own"), (w, h, s));
                let what = format!("{w}x{h} at {s}, {lit:?}");
                let panel = rect_of(&l, Hit::Swarm);
                assert!(panel.x >= 0.0 && panel.x + panel.w <= w * s && panel.y + panel.h <= h * s, "{what}: {panel:?}");
                let inside = |r: &Rect| r.x >= panel.x && r.y >= panel.y && r.x + r.w <= panel.x + panel.w + 0.5 && r.y + r.h <= panel.y + panel.h + 0.5;
                let mut rows = 0;
                for (r, hit) in &l.hits {
                    if matches!(hit, Hit::SwarmRow(_) | Hit::SwarmDo(_)) {
                        assert!(inside(r), "{what}: {hit:?} at {r:?} in {panel:?}");
                        rows += usize::from(matches!(hit, Hit::SwarmRow(_)));
                    }
                }
                assert!(rows > 0 && l.hits.iter().any(|(_, hit)| *hit == Hit::SwarmRow((big.run, lit))), "{what}: the lit row shows");
                for b in l.over.iter().filter_map(|p| if let Prim::Label(b) = p { Some(b) } else { None }) {
                    let tw = Fake.text_width(&b.text, b.font, b.size).min(b.max_width.unwrap_or(f32::MAX));
                    assert!(inside(&Rect::new(b.x, b.y - b.size / 2.0, tw, b.size)), "{what}: {:?}", b.text);
                }
                // What is not in sight is said.
                assert!(texts(&l).iter().any(|t| t.contains(" more")), "{what}");
            }
        }
    }
}

/// What a row says at its right goes before its name and state do.
#[test]
fn in_a_narrow_window_a_row_keeps_its_name_and_state() {
    let run = shop();
    let runs = [&run];
    let l = drawn(&runs, &opened(&runs), None, (360.0, 600.0, 1.0));
    let texts = texts(&l);
    for text in ["login", "Running", "checkout", "Failed", "search", "Needs you", "layout", "Queued"] {
        assert!(texts.iter().any(|t| t == text), "{text}: {texts:?}");
    }
    assert!(texts.iter().any(|t| t.ends_with("1:05")), "the time goes last: {texts:?}");
    assert!(!texts.iter().any(|t| t.contains("w1")), "{texts:?}");
}

#[test]
fn an_empty_list_says_how_workers_come_to_be() {
    let l = drawn(&[], &opened(&[]), None, (1200.0, 800.0, 1.0));
    assert!(texts(&l).iter().any(|t| t.starts_with("No browser workers.")));
    assert!(!l.hits.iter().any(|(_, hit)| matches!(hit, Hit::SwarmRow(_) | Hit::SwarmDo(_))));
    let l = drawn(&[], &opened(&[]), Some("~/shop"), (1200.0, 800.0, 1.0));
    assert!(texts(&l).iter().any(|t| t == "Back to ~/shop"));
}

#[test]
fn a_queue_that_stands_still_and_a_run_that_is_over_say_so() {
    let told = |run: &RunView| texts(&drawn(&[run], &opened(&[run]), None, (1200.0, 800.0, 1.0)));
    let run = shop();
    for (paused, says) in [(Some(Pauser::Person), "queue paused by you"), (Some(Pauser::Planner), "queue paused")] {
        let texts = told(&RunView { paused, ..run.clone() });
        assert!(texts.iter().any(|t| t == says) && texts.iter().any(|t| t == "Resume queue"), "{texts:?}");
    }
    let texts = told(&RunView { open: false, ..run });
    assert!(texts.iter().any(|t| t == "closed") && !texts.iter().any(|t| t == "Stop run"), "{texts:?}");
}

/// Labels are drawn over every fill, so those under the list are left out.
#[test]
fn no_text_shows_through_the_list() {
    let (t, status, run) = (tabs(2), StatusInfo::default(), shop());
    let runs = [&run];
    let list = opened(&runs);
    let workers = view(&runs, Some(&list), None);
    let find = FindView { pane: Rect::new(0.0, 46.0, 1200.0, 700.0), query: "needle".into(), count: "3/12".into() };
    let mut st = state(1200.0, 800.0, &t, &status);
    (st.scale, st.find) = (1.0, Some(&find));
    let has = |l: &Layout| texts(l).iter().any(|t| t == "3/12");
    assert!(has(&build(&st, &mut Fake)));
    st.workers = Some(&workers);
    assert!(!has(&build(&st, &mut Fake)));
}

/// Nor of the findings of a review, and a press there is the list's: the Git
/// panel stays as it is under it.
#[test]
fn the_list_lies_over_the_reviews() {
    let mut w = crate::gitpanel::findings::tests::World::new("under-workers");
    let (review, _) = w.start("Checkout, before the release");
    w.fill(&review, 12);
    let mut panel = w.panel(1200.0);
    panel.set_window(1200.0, 800.0);
    panel.expand(false);
    let git = panel.view(1.0);
    assert_eq!(git.mode, git::Mode::Full);
    let (t, status, run) = (tabs(2), StatusInfo::default(), shop());
    let runs = [&run];
    let list = opened(&runs);
    let workers = view(&runs, Some(&list), None);
    let mut st = state(1200.0, 800.0, &t, &status);
    (st.scale, st.git, st.review) = (1.0, Some(&git), panel.findings());
    // What is said of the findings where the list is.
    let said = |l: &Layout, r: Rect| {
        let labels = l.over.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l) } else { None });
        let width = |l: &Label| Fake.text_width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
        let under = labels.filter(|l| l.y > r.y && l.y < r.y + r.h && l.x < r.x + r.w && l.x + width(l) > r.x);
        under.filter(|l| l.text == "reproduced").count()
    };
    let without = build(&st, &mut Fake);
    st.workers = Some(&workers);
    let l = build(&st, &mut Fake);
    let r = rect_of(&l, Hit::Swarm);
    assert!(said(&without, r) > 1, "nothing is where the list opens");
    assert_eq!(said(&l, r), 0);
    for (row, _) in without.hits.iter().filter(|(_, hit)| matches!(hit, Hit::GitRow(_))) {
        let (x, y) = center(*row);
        if r.contains(x, y) {
            assert!(matches!(l.hit(x, y), Hit::Swarm | Hit::SwarmRow(_) | Hit::SwarmDo(_)), "{:?}", l.hit(x, y));
        }
    }
    // Both chips are there meanwhile.
    assert!(rect_of(&l, Hit::ReviewButton).x < rect_of(&l, Hit::SwarmButton).x);
}
