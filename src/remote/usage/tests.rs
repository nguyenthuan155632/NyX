use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use super::*;

const NOW: u64 = 1_798_860_000;
const HOUR: u64 = 3600;

/// A clock that is set by hand, and vendors that answer as they are told to.
#[derive(Default)]
struct Hands {
    now: AtomicU64,
    asked: Mutex<Vec<Agent>>,
    says: Mutex<Option<Result<Reading, No>>>,
}

impl Hands {
    fn later(&self, seconds: u64) {
        self.now.fetch_add(seconds, Ordering::Relaxed);
    }

    fn say(&self, says: Result<Reading, No>) {
        *lock(&self.says) = Some(says);
    }

    /// How often that of Claude Code was asked since the last time.
    fn asked(&self) -> usize {
        std::mem::take(&mut *lock(&self.asked)).into_iter().filter(|agent| *agent == Agent::Claude).count()
    }
}

fn usage() -> (Arc<Hands>, Usage) {
    let hands = Arc::new(Hands { now: AtomicU64::new(NOW), ..Hands::default() });
    let (asks, clock) = (hands.clone(), hands.clone());
    let ask = move |agent, _: &dyn Fn() -> bool| {
        lock(&asks.asked).push(agent);
        lock(&asks.says).clone().unwrap_or(Err(No::SignedOut))
    };
    (hands, Usage::new(ask, move || clock.now.load(Ordering::Relaxed)))
}

fn window(minutes: u32, used_pct: u8, resets_at: u64) -> Window {
    Window { minutes, used_pct, resets_at: Some(resets_at), label: None }
}

fn opus(used_pct: u8) -> Window {
    Window { label: Some("Opus".into()), ..window(10_080, used_pct, NOW + 90 * HOUR) }
}

fn reading(windows: Vec<Window>) -> Result<Reading, No> {
    Ok(Reading { windows, plan: Some("max".into()) })
}

impl Usage {
    fn of(&self, agent: Agent, fresh: bool) -> ProgramUsage {
        self.told(fresh, &|| false).programs.swap_remove(place(agent))
    }

    fn claude(&self) -> ProgramUsage {
        self.of(Agent::Claude, false)
    }
}

fn used(program: &ProgramUsage) -> Vec<(u32, u8)> {
    program.windows.iter().map(|window| (window.minutes, window.used_pct)).collect()
}

#[test]
fn both_agents_are_told_of_also_when_nothing_is_known() {
    let (hands, usage) = usage();
    let told = usage.told(true, &|| false);
    assert_eq!(told.programs.iter().map(|program| &*program.program).collect::<Vec<_>>(), ["claude", "codex"]);
    for program in &told.programs {
        assert_eq!((program.windows.len(), program.from, program.seen_at), (0, None, None));
        assert!(program.error.as_ref().unwrap().contains("has told NyX of its limits lately"), "{program:?}");
    }
    assert_eq!(hands.asked(), 0, "nobody is asked before it is allowed");
}

#[test]
fn what_a_status_line_says_is_told_until_its_window_is_over() {
    let (hands, usage) = usage();
    usage.heard(Agent::Codex, &[window(300, 3, NOW + HOUR), window(10_080, 0, NOW + 90 * HOUR)], false);
    hands.later(60);
    let codex = usage.of(Agent::Codex, false);
    assert_eq!((used(&codex), codex.from, codex.seen_at, codex.error), (vec![(300, 3), (10_080, 0)], Some(UsageFrom::Status), Some(NOW), None));
    assert_eq!(codex.windows[0].resets_at, Some(NOW + HOUR));
    assert!(usage.claude().windows.is_empty(), "it is of the other one");
    hands.later(HOUR);
    assert_eq!(used(&usage.of(Agent::Codex, false)), [(10_080, 0)]);
    hands.later(90 * HOUR);
    let over = usage.of(Agent::Codex, false);
    assert!(over.windows.is_empty() && over.seen_at.is_none() && over.error.is_some());
}

#[test]
fn nothing_is_taken_from_a_pane_that_is_kept() {
    let (_, usage) = usage();
    usage.heard(Agent::Claude, &[window(300, 3, NOW + HOUR)], true);
    assert!(usage.claude().windows.is_empty());
    usage.heard(Agent::Claude, &[window(300, 2, NOW + HOUR)], false);
    usage.heard(Agent::Claude, &[window(300, 50, NOW + HOUR)], true);
    assert_eq!(used(&usage.claude()), [(300, 2)]);
}

/// Each session says what it heard last, and some did nothing for hours.
#[test]
fn a_session_that_rests_does_not_take_it_back() {
    let (hands, usage) = usage();
    usage.heard(Agent::Claude, &[window(300, 40, NOW + HOUR)], false);
    hands.later(60);
    for old in [window(300, 30, NOW + HOUR), window(300, 30, NOW + HOUR + 1), window(300, 99, NOW + HOUR / 2), Window { resets_at: None, ..window(300, 99, 1) }] {
        usage.heard(Agent::Claude, &[old], false);
        assert_eq!(used(&usage.claude()), [(300, 40)]);
    }
    // Nor does it say that this is still so.
    usage.heard(Agent::Claude, &[window(300, 40, NOW + HOUR)], false);
    assert_eq!(usage.claude().seen_at, Some(NOW));
    usage.heard(Agent::Claude, &[window(300, 41, NOW + HOUR - 1)], false);
    assert_eq!((used(&usage.claude()), usage.claude().seen_at), (vec![(300, 41)], Some(NOW + 60)));
    // The next window begins with less.
    usage.heard(Agent::Claude, &[window(300, 1, NOW + 4 * HOUR)], false);
    assert_eq!(used(&usage.claude()), [(300, 1)]);
}

#[test]
fn what_cannot_be_is_not_kept() {
    let (hands, usage) = usage();
    usage.heard(Agent::Claude, &[window(300, 9, NOW), window(300, 9, NOW + 300 * HOUR)], false);
    assert!(usage.claude().windows.is_empty());
    // One that does not say when it is over is, after its length.
    usage.heard(Agent::Claude, &[Window { resets_at: None, ..window(300, 9, 1) }], false);
    hands.later(5 * HOUR - 1);
    assert_eq!(used(&usage.claude()), [(300, 9)]);
    hands.later(1);
    assert!(usage.claude().windows.is_empty());
    let many: Vec<Window> = (1..99).map(|n| window(n, 9, NOW + 6 * HOUR)).collect();
    usage.heard(Agent::Claude, &many, false);
    assert!(usage.claude().windows.len() <= MOST);
}

#[test]
fn of_each_window_what_was_said_last_counts() {
    let (hands, usage) = usage();
    usage.allow(true);
    usage.heard(Agent::Claude, &[window(300, 10, NOW + HOUR), window(10_080, 52, NOW + 90 * HOUR)], false);
    hands.say(reading(vec![window(300, 12, NOW + HOUR), window(10_080, 41, NOW + 90 * HOUR), opus(66)]));
    let claude = usage.claude();
    assert_eq!((used(&claude), claude.from, claude.plan.as_deref()), (vec![(300, 12), (10_080, 41), (10_080, 66)], Some(UsageFrom::Account), Some("max")));
    assert_eq!((claude.windows[2].label.as_deref(), claude.windows[2].seen_at), (Some("Opus"), None));
    // Of the same age, what the vendor said stays.
    usage.heard(Agent::Claude, &[window(300, 12, NOW + HOUR)], false);
    assert_eq!(usage.claude().from, Some(UsageFrom::Account));
    hands.later(60);
    usage.heard(Agent::Claude, &[window(300, 14, NOW + HOUR), window(10_080, 41, NOW + 90 * HOUR)], false);
    let claude = usage.claude();
    assert_eq!((used(&claude), claude.from, claude.seen_at), (vec![(300, 14), (10_080, 41), (10_080, 66)], Some(UsageFrom::Status), Some(NOW + 60)));
    assert_eq!(claude.windows.iter().map(|window| window.seen_at).collect::<Vec<_>>(), [None, Some(NOW), Some(NOW)], "older ones say so");
    // The vendor says all there are, and may take something back.
    hands.later(EVERY);
    hands.say(reading(vec![window(10_080, 2, NOW + 200 * HOUR)]));
    assert_eq!(used(&usage.claude()), [(10_080, 2)]);
}

#[test]
fn a_vendor_is_asked_seldom() {
    let (hands, usage) = usage();
    usage.allow(true);
    hands.say(reading(vec![window(300, 12, NOW + 9 * HOUR)]));
    usage.claude();
    assert_eq!(hands.asked(), 1);
    hands.later(EVERY_FRESH - 1);
    usage.of(Agent::Claude, true);
    assert_eq!(hands.asked(), 0);
    hands.later(1);
    usage.claude();
    assert_eq!(hands.asked(), 0, "the person did not ask for it");
    usage.of(Agent::Claude, true);
    assert_eq!(hands.asked(), 1);
    hands.later(EVERY - 1);
    usage.claude();
    assert_eq!(hands.asked(), 0);
    hands.later(1);
    usage.claude();
    assert_eq!(hands.asked(), 1);
    // Also when it did not answer.
    hands.say(Err(No::Unreachable));
    hands.later(EVERY);
    for _ in 0..3 {
        let claude = usage.claude();
        assert_eq!((used(&claude), claude.error.as_deref()), (vec![(300, 12)], Some("the Mac could not reach Anthropic")));
    }
    assert_eq!(hands.asked(), 1);
    usage.allow(false);
    hands.later(EVERY);
    assert_eq!((usage.claude().error, hands.asked()), (None, 0));
}

#[test]
fn two_phones_ask_once() {
    let (hands, usage) = usage();
    usage.allow(true);
    std::thread::scope(|scope| (0..8).for_each(|_| drop(scope.spawn(|| usage.told(true, &|| false)))));
    assert_eq!(hands.asked(), 1);
}

#[test]
fn a_vendor_that_wants_to_be_asked_less_is() {
    let (hands, usage) = usage();
    usage.allow(true);
    hands.say(Err(No::Often(Some(20 * 60))));
    usage.claude();
    hands.later(20 * 60 - 1);
    assert!(usage.of(Agent::Claude, true).error.unwrap().contains("less often"));
    assert_eq!(hands.asked(), 1);
    hands.later(1);
    usage.of(Agent::Claude, true);
    assert_eq!(hands.asked(), 1);
}

#[test]
fn macos_asks_the_person_again_only_when_they_want_it() {
    let (hands, usage) = usage();
    usage.allow(true);
    hands.say(Err(No::Shut));
    usage.claude();
    hands.later(50 * EVERY);
    assert!(usage.claude().error.unwrap().contains("allow it on the Mac"));
    assert_eq!(hands.asked(), 1);
    usage.of(Agent::Claude, true);
    assert_eq!(hands.asked(), 1);
}

#[test]
fn a_phone_that_is_gone_has_nobody_asked() {
    let (hands, usage) = usage();
    usage.allow(true);
    usage.told(true, &|| true);
    assert_eq!(hands.asked(), 0);
}
