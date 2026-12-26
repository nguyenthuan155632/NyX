use super::*;
use crate::swarm::{Outcome, Pauser};
use Stands::{Asking, Over, Queued, Running, Yours};

const FAILED: Stands = Over(Outcome::Failed);
const PASSED: Stands = Over(Outcome::Passed);

fn shop() -> RunView {
    RunView::sample(1, "shop", &[("login", Running), ("cart", FAILED), ("pay", Queued), ("search", PASSED), ("mail", Asking), ("chat", Yours)])
}

fn opened(runs: &[&RunView]) -> List {
    let mut list = List::default();
    list.open(runs);
    list
}

fn words(deeds: &[Deed]) -> Vec<&'static str> {
    deeds.iter().map(|deed| deed.says().0).collect()
}

#[test]
fn it_opens_on_who_waits_for_the_person_then_where_it_was_then_on_what_failed() {
    let mut run = shop();
    let id = run.run;
    let mut list = opened(&[&run]);
    assert_eq!(list.chosen(&[&run]).unwrap().1.unwrap().task, "mail");
    run.workers[4].stands = Running;
    assert_eq!(opened(&[&run]).chosen(&[&run]).unwrap().1.unwrap().task, "cart");
    list.light((id, Some(2)));
    list.close();
    assert!(!list.open && list.seen.is_empty());
    list.open(&[&run]);
    assert!(list.is_lit((id, Some(2)), &rows(&[&run])));
    // A run with no task yet, and no run at all.
    let bare = RunView::sample(2, "bare", &[]);
    let list = opened(&[&bare]);
    assert_eq!(list.chosen(&[&bare]).map(|(run, task)| (run.name.as_str(), task.is_some())), Some(("bare", false)));
    assert_eq!(opened(&[]).chosen(&[]), None);
    assert!(opened(&[]).deeds(&[], false).is_empty());
}

#[test]
fn a_row_has_only_what_can_be_done_with_it_now() {
    let run = shop();
    let mut list = opened(&[&run]);
    for (task, can) in [
        (Some(0), &["Inspect", "Take over", "Cancel task", "Pause queue", "Stop run"][..]),
        (Some(1), &["Inspect", "Keep page", "Pause queue", "Stop run"]),
        (Some(2), &["Cancel task", "Pause queue", "Stop run"]),
        (Some(3), &["Pause queue", "Stop run"]),
        (Some(4), &["Inspect", "Take over", "Cancel task", "Pause queue", "Stop run"]),
        (Some(5), &["Inspect", "Hand back", "Cancel task", "Pause queue", "Stop run"]),
        (None, &["Inspect", "Pause queue", "Stop run"]),
    ] {
        list.light((run.run, task));
        assert_eq!(words(&list.deeds(&[&run], false)), can, "{task:?}");
    }
    // The page of a run is of the one that asks.
    assert_eq!(list.deeds(&[&run], false)[0], Deed::Inspect(run.workers[4].session));
    let paused = RunView { paused: Some(Pauser::Planner), ..run.clone() };
    assert_eq!(words(&list.deeds(&[&paused], true)), ["Inspect", "Resume queue", "Stop run", "Back"]);
    let closed = RunView { open: false, workers: Vec::new(), ..run };
    assert!(list.deeds(&[&closed], false).is_empty());
}

/// The run is still open, for its results and the pages of what failed.
#[test]
fn a_run_whose_tasks_have_all_ended_has_no_queue_to_pause() {
    let run = RunView::sample(1, "shop", &[("login", PASSED), ("cart", FAILED), ("pay", Over(Outcome::Blocked))]);
    let mut list = opened(&[&run]);
    for (task, can) in [(Some(0), &["Stop run"][..]), (Some(1), &["Inspect", "Keep page", "Stop run"]), (Some(2), &["Stop run"]), (None, &["Inspect", "Stop run"])] {
        list.light((run.run, task));
        assert_eq!(words(&list.deeds(&[&run], false)), can, "{task:?}");
    }
    assert_eq!(deed(&list.deeds(&[&run], false), Press::Char("p"), Mods::default()), None);
    let paused = RunView { paused: Some(Pauser::Person), ..run.clone() };
    assert_eq!(words(&list.deeds(&[&paused], false)), ["Inspect", "Resume queue", "Stop run"]);
    // One that waits is enough.
    let waits = RunView::sample(2, "shop", &[("login", PASSED), ("pay", Queued)]);
    list.light((waits.run, Some(0)));
    assert_eq!(words(&list.deeds(&[&waits], false)), ["Pause queue", "Stop run"]);
    // Closed, with the page of one still there: nothing is left to stop.
    let closed = RunView { open: false, ..run };
    list.light((closed.run, Some(1)));
    assert_eq!(words(&list.deeds(&[&closed], false)), ["Inspect", "Keep page"]);
}

#[test]
fn the_keys_on_the_buttons_do_what_those_say_and_no_letter_ends_anything() {
    let run = shop();
    let mut list = opened(&[&run]);
    list.light((run.run, Some(0)));
    let deeds = list.deeds(&[&run], true);
    let login = run.workers[0].session;
    let (none, cmd) = (Mods::default(), Mods { cmd: true, ..Mods::default() });
    let shift = Mods { shift: true, ..cmd };
    for (press, mods, does) in [
        (Press::Enter, none, Some(Deed::Inspect(login))),
        (Press::Char("t"), none, Some(Deed::TakeOver(login))),
        (Press::Char("T"), Mods { shift: true, ..none }, Some(Deed::TakeOver(login))),
        (Press::Char("p"), none, Some(Deed::Pause(run.run))),
        (Press::Char("b"), none, Some(Deed::Back)),
        (Press::Backspace, cmd, Some(Deed::Cancel(login))),
        (Press::Backspace, shift, Some(Deed::Stop(run.run))),
        (Press::Backspace, none, None),
        (Press::Char("t"), cmd, None),
        (Press::Char("p"), Mods { ctrl: true, ..none }, None),
        (Press::Enter, cmd, None),
    ] {
        assert_eq!(deed(&deeds, press, mods), does, "{press:?} {mods:?}");
    }
    for letter in ('a'..='z').chain('0'..='9') {
        let does = deed(&deeds, Press::Char(&letter.to_string()), none);
        assert!(!matches!(does, Some(Deed::Cancel(_) | Deed::Stop(_))), "{letter}");
    }
    assert_eq!(deed(&[], Press::Enter, none), None);
}

#[test]
fn the_lit_row_comes_in_sight_and_stays_lit_while_the_wheel_moves_on() {
    let many: Vec<(String, Stands)> = (0..12).map(|n| (format!("task-{n}"), Running)).collect();
    let many: Vec<(&str, Stands)> = many.iter().map(|(name, stands)| (name.as_str(), *stands)).collect();
    let (one, two) = (RunView::sample(1, "one", &many), RunView::sample(2, "two", &many[..2]));
    let runs = [&one, &two];
    let rows = rows(&runs);
    assert_eq!(rows.len(), 13 + 3);
    let room = RUN_H + 4.0 * TASK_H;
    let mut list = opened(&runs);
    assert_eq!((list.at(&rows), list.shown(&rows, room)), (1, (0, 5)));
    for _ in 0..6 {
        list.step(&rows, 1, room);
    }
    let (top, end) = list.shown(&rows, room);
    assert!((top..end).contains(&7) && list.at(&rows) == 7, "{top}..{end}");
    // Up from the first is the last.
    list.light((one.run, None));
    list.step(&rows, -1, room);
    assert_eq!((list.at(&rows), list.shown(&rows, room).1), (15, 16));
    // The wheel shows other rows and lights none of them.
    assert!(list.scroll(&rows, -20, room));
    assert!(!list.scroll(&rows, -1, room), "it is at the top");
    assert_eq!((list.at(&rows), list.shown(&rows, room)), (15, (0, 5)));
    list.step(&rows, -1, room);
    let (top, end) = list.shown(&rows, room);
    assert!((top..end).contains(&14), "{top}..{end}");
}

/// A change moves no other row under the pointer or the keys.
#[test]
fn a_row_stays_lit_while_runs_and_tasks_come_and_go() {
    let (one, two) = (shop(), RunView::sample(2, "two", &[("a", Running)]));
    let mut list = opened(&[&one, &two]);
    list.light((two.run, Some(0)));
    assert_eq!(list.at(&rows(&[&one, &two])), 8);
    assert_eq!(list.at(&rows(&[&two])), 1);
    let three = RunView::sample(3, "three", &[]);
    list.sees(&[&two, &three]);
    assert_eq!(list.seen, [one.run, two.run, three.run]);
    assert_eq!(list.at(&rows(&[&one, &three])), 0, "it is gone: the first");
}
