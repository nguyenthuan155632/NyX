//! When the host is asked for a shot, with a clock that the test moves.

use std::time::{Duration, Instant};

use crate::LookTarget;
use crate::limits::{MAX_LOOKS, MAX_LOOKS_IN_ALL};
use crate::server::{Due, Plan};

const LEAST: Duration = Duration::from_millis(500);

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn look(id: u64, max: u32, views: &[&'static str]) -> Due<&'static str> {
    Due::Look { target: LookTarget::pane(id), max, views: views.to_vec() }
}

#[test]
fn a_shot_is_taken_at_once_and_then_every_so_often() {
    let (start, mut plan) = (Instant::now(), Plan::default());
    let seven = LookTarget::pane(7);
    assert_eq!(plan.due(start), Due::Nothing);
    plan.keep(1, "a", seven, 800, ms(2000)).unwrap();
    assert_eq!(plan.due(start), Due::Nothing, "the phone has no reply yet");
    plan.begin(1, &seven, start);
    assert_eq!(plan.due(start), look(7, 800, &["a"]));
    assert_eq!(plan.due(start), Due::In(ms(2000)));
    assert_eq!(plan.due(start + ms(1999)), Due::In(ms(1)));
    assert_eq!(plan.due(start + ms(2010)), look(7, 800, &["a"]));
    // It goes by when the last one was taken, so none is made up for.
    assert_eq!(plan.due(start + ms(2010)), Due::In(ms(2000)));
    plan.end(1, &seven);
    assert_eq!(plan.due(start + ms(9000)), Due::Nothing);
}

#[test]
fn what_changed_is_looked_at_sooner_but_not_too_soon() {
    let (start, mut plan) = (Instant::now(), Plan::default());
    let seven = LookTarget::pane(7);
    assert!(!plan.changed(&seven, LEAST), "nobody looks");
    plan.keep(1, "a", seven, 800, ms(2000)).unwrap();
    plan.begin(1, &seven, start);
    plan.due(start);
    assert!(!plan.changed(&LookTarget::window(7), LEAST), "something else with that number");
    (0..100).for_each(|_| assert!(plan.changed(&seven, LEAST)));
    assert_eq!(plan.due(start + ms(100)), Due::In(ms(400)));
    assert_eq!(plan.due(start + ms(500)), look(7, 800, &["a"]));
    assert_eq!(plan.due(start + ms(500)), Due::In(ms(2000)));
    // Later than that, it is at once. And it never puts one off.
    assert!(plan.changed(&seven, LEAST));
    assert_eq!(plan.due(start + ms(1700)), look(7, 800, &["a"]));
    plan.changed(&seven, ms(5000));
    assert_eq!(plan.due(start + ms(1700)), Due::In(ms(2000)));
}

#[test]
fn phones_that_look_at_the_same_share_a_shot() {
    let (start, mut plan) = (Instant::now(), Plan::default());
    let seven = LookTarget::pane(7);
    for (peer, view, max, every) in [(1, "a", 800, 1000), (2, "b", 800, 3000), (3, "c", 400, 1000)] {
        plan.keep(peer, view, seven, max, ms(every)).unwrap();
        plan.begin(peer, &seven, start);
    }
    assert_eq!(plan.due(start), look(7, 800, &["a", "b"]));
    assert_eq!(plan.due(start), look(7, 400, &["c"]));
    let later = start + ms(1000);
    assert_eq!((plan.due(later), plan.due(later), plan.due(later)), (look(7, 800, &["a"]), look(7, 400, &["c"]), Due::In(ms(1000))));
    plan.leave(1);
    plan.leave(3);
    assert_eq!(plan.due(later), Due::In(ms(2000)));
    // Another size, or another pace, takes the place of the one before.
    plan.keep(2, "b", seven, 200, ms(500)).unwrap();
    assert_eq!((plan.len(), plan.due(start + ms(9000))), (1, Due::Nothing));
    plan.begin(2, &seven, later);
    assert_eq!((plan.due(later), plan.due(later)), (look(7, 200, &["b"]), Due::In(ms(500))));
}

#[test]
fn only_so_much_is_looked_at() {
    let mut plan = Plan::default();
    let mut keep = |peer, id| plan.keep(peer, "x", LookTarget::pane(id), 800, LEAST);
    for id in 0..MAX_LOOKS as u64 {
        keep(1, id).unwrap();
    }
    assert!(keep(1, 9).unwrap_err().contains("only 2 things"));
    keep(1, 0).unwrap();
    // What another looks at already counts once.
    keep(2, 0).unwrap();
    keep(2, 2).unwrap();
    keep(3, 3).unwrap();
    assert!(keep(3, 4).unwrap_err().contains(&format!("{MAX_LOOKS_IN_ALL} things already")));
    keep(3, 1).unwrap();
    assert!(keep(4, 4).is_err());
    plan.leave(1);
    plan.leave(3);
    plan.keep(4, "x", LookTarget::pane(4), 800, LEAST).unwrap();
}

#[test]
fn whoever_gets_only_errors_does_not_look() {
    let (start, mut plan) = (Instant::now(), Plan::default());
    let (screen, still) = (LookTarget::screen(1), ms(10_000));
    let looks = |plan: &Plan<&str>, at| plan.watched(at, still).count();
    plan.keep(1, "a", screen, 800, ms(2000)).unwrap();
    plan.begin(1, &screen, start);
    assert_eq!((plan.due(start), looks(&plan, start)), (Due::Look { target: screen, max: 800, views: vec!["a"] }, 1));
    plan.came(&screen, 800, false, start);
    assert_eq!(looks(&plan, start), 0, "it never saw it");
    plan.came(&screen, 800, true, start);
    assert_eq!(looks(&plan, start + ms(60_000)), 1, "nothing went wrong since, however long that is");
    plan.came(&screen, 800, false, start + ms(3000));
    assert_eq!((looks(&plan, start + ms(9000)), looks(&plan, start + ms(10_000))), (1, 0), "one that fails now and then is no reason");
    plan.came(&screen, 1200, true, start + ms(11_000));
    assert_eq!(looks(&plan, start + ms(11_000)), 0, "that was of another size");
}
