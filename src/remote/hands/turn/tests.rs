use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use nyx_remote::{LookAct, LookButton, LookKey, LookPlace};

use super::super::{Frame, keys::Keyboard, steps};
use super::*;
use crate::remote::control::STOPPED;

/// Keeps what would be done. It rests for no longer than the test says.
#[derive(Clone, Default)]
pub struct List {
    pub seen: Arc<Mutex<Vec<Step>>>,
    pub away: Arc<AtomicBool>,
    /// The button is not down.
    pub up: Arc<AtomicBool>,
    pub rests: bool,
    /// Asked after each step, with what it said.
    pub looks: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    pub there: Arc<Mutex<Vec<bool>>>,
}

impl List {
    pub fn steps(&self) -> Vec<Step> {
        self.seen.lock().unwrap().iter().filter(|step| !matches!(step, Step::Rest(_))).cloned().collect()
    }
}

impl Desk for List {
    fn hand(&self) -> Result<Hand<'_>, String> {
        Ok(Box::new(|step| {
            if let (true, Step::Rest(ms)) = (self.rests, step) {
                std::thread::sleep(Duration::from_millis(*ms));
            }
            self.seen.lock().unwrap().push(step.clone());
            self.there.lock().unwrap().extend(self.looks.as_ref().map(|looks| looks()));
        }))
    }

    fn away(&self) -> bool {
        self.away.load(Ordering::SeqCst)
    }

    fn is_down(&self, _button: LookButton) -> bool {
        !self.up.load(Ordering::SeqCst)
    }
}

const FRAME: Frame = Frame { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };

pub fn all(act: &LookAct) -> Vec<Step> {
    steps(act, FRAME, (0.0, 0.0), &Keyboard::default()).unwrap()
}

pub fn drag(ms: u32) -> LookAct {
    LookAct::Drag { from: LookPlace { x: 0.0, y: 0.0 }, to: LookPlace { x: 0.8, y: 0.8 }, ms }
}

fn stop_after(steps: &[Step], n: usize) -> (Result<(), String>, Vec<Step>) {
    let (count, mut seen) = (Cell::new(0), Vec::new());
    let outcome = walk(steps, || (count.get() >= n).then_some(STOPPED), &mut |step| {
        count.set(count.get() + 1);
        seen.push(step.clone());
    });
    (outcome, seen)
}

#[test]
fn what_is_held_down_is_let_go_when_it_is_stopped() {
    let drag = all(&drag(0));
    let (outcome, seen) = stop_after(&drag, 7);
    assert_eq!(outcome, Err(STOPPED.into()));
    let Some(Step::To { at, .. }) = seen.iter().rev().find(|step| matches!(step, Step::To { .. })) else { panic!() };
    assert_eq!(seen.last(), Some(&Step::Up { at: *at, button: LookButton::Left, click: 1, mods: LookMods::NONE }));
    assert_eq!(seen.len(), 8);
    let switch = all(&LookAct::Key(LookKey::Tab, LookMods { cmd: true, ctrl: true, ..LookMods::NONE }));
    let (_, seen) = stop_after(&switch, 3);
    let up: Vec<u16> = seen[3..].iter().map(|step| if let Step::Key { stroke, down: false, .. } = step { stroke.code } else { 0 }).collect();
    assert_eq!(up, [48, 55, 59], "the key, ⌘ and ⌃");
    let (outcome, seen) = stop_after(&drag, usize::MAX);
    assert_eq!((outcome, seen), (Ok(()), drag), "nothing more once it is done");
    assert_eq!(stop_after(&switch, 0), (Err(STOPPED.into()), Vec::new()));
}

/// Wherever it ends, as many buttons and keys went up as down.
#[test]
fn nothing_stays_down_wherever_it_is_stopped() {
    let mods = LookMods { cmd: true, opt: true, ctrl: true, shift: true };
    let press = LookAct::Press { x: 0.5, y: 0.5, button: LookButton::Right, count: 3, mods };
    for act in [drag(200), press, LookAct::Key(LookKey::Left, mods), LookAct::Text("a\nb\tc".into())] {
        let steps = all(&act);
        for n in 0..=steps.len() {
            let mut down = Vec::new();
            for step in stop_after(&steps, n).1 {
                match step {
                    Step::Down { button, .. } => down.push(format!("{button:?}")),
                    Step::Up { button, .. } => down.retain(|held| *held != format!("{button:?}")),
                    Step::Key { stroke, down: true, .. } => down.push(stroke.code.to_string()),
                    Step::Key { stroke, down: false, .. } => down.retain(|held| *held != stroke.code.to_string()),
                    _ => {}
                }
            }
            assert!(down.is_empty(), "{act:?} after {n}: {down:?}");
        }
    }
}

#[test]
fn a_bug_on_the_way_leaves_nothing_down() {
    let mut seen = Vec::new();
    let broken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        walk(&all(&drag(0)), || None, &mut |step| {
            seen.push(step.clone());
            assert!(seen.len() != 5, "a bug");
        })
    }));
    assert!(broken.is_err() && matches!(seen.last(), Some(Step::Up { .. })));
}

#[test]
fn a_mac_that_is_locked_gets_nothing_more() {
    let list = List { rests: true, ..List::default() };
    let hands = Hands::on(list.clone());
    list.away.store(true, Ordering::SeqCst);
    assert_eq!(hands.turn().unwrap().take(&all(&drag(0)), &[]), Err(AWAY.into()));
    assert!(list.steps().is_empty());
    // It is locked in the middle.
    list.away.store(false, Ordering::SeqCst);
    let (away, began) = (list.away.clone(), Instant::now());
    let locks = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        away.store(true, Ordering::SeqCst);
    });
    assert_eq!(hands.turn().unwrap().take(&all(&drag(5000)), &[]), Err(AWAY.into()));
    assert!(began.elapsed() < Duration::from_secs(2) && matches!(list.steps().last(), Some(Step::Up { .. })));
    locks.join().unwrap();
}

#[test]
fn what_takes_too_long_ends_and_lets_go() {
    let list = List { rests: true, ..List::default() };
    let hands = Hands::on(list.clone());
    let (turn, began) = (hands.turn().unwrap(), Instant::now());
    let ends = began + Duration::from_millis(200);
    assert_eq!(turn.take_until(&all(&drag(5000)), &[Permit::default()], ends), Err(ENDLESS.into()));
    assert!(began.elapsed() < Duration::from_secs(2) && matches!(list.steps().last(), Some(Step::Up { .. })));
}

#[test]
fn any_of_its_permits_ends_it() {
    let list = List::default();
    let hands = Hands::on(list.clone());
    let (phone, act) = (Permit::default(), Permit::default());
    assert_eq!(hands.turn().unwrap().take(&all(&drag(0)), &[phone.clone(), act.clone()]), Ok(()));
    let done = list.steps().len();
    act.end(STOPPED);
    assert_eq!(hands.turn().unwrap().take(&all(&drag(0)), &[phone, act]), Err(STOPPED.into()));
    assert_eq!(list.steps().len(), done);
}

#[test]
fn all_phones_together_do_no_more_than_so_much_and_one_at_a_time() {
    let hands = Hands::on(List::default());
    let done = (0..MOST + 5).filter(|_| hands.turn().is_ok()).count();
    assert_eq!(done, MOST);
    assert_eq!(hands.turn().err().as_deref(), Some(TOO_MUCH));
    let hands = Hands::on(List::default());
    let (mine, began) = (hands.turn().unwrap(), Instant::now());
    assert_eq!(hands.turn().err().as_deref(), Some(TAKEN));
    assert!(began.elapsed() >= WAITS && began.elapsed() < WAITS * 2);
    drop(mine);
    assert!(hands.turn().is_ok());
}
