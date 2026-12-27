//! Who has the mouse and the keyboard, and for how long: one phone at a time, with a
//! limit for all of them together, and only while nothing took back its right. Whatever
//! ends it, nothing stays held down.

use std::cell::Cell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant, SystemTime};

use nyx_remote::{LookButton, LookMods};

use super::marker::{self, Marker};
use super::{Step, post};
use crate::remote::control::{AWAY, ENDLESS, Permit};

/// Takes steps, one after the other, and rests where they say so.
pub type Hand<'a> = Box<dyn FnMut(&Step) + 'a>;

/// Where the steps go: to macOS, and in a test to a list.
pub trait Desk: Send + Sync {
    fn hand(&self) -> Result<Hand<'_>, String>;
    /// Whether nobody can be there: see [`super::away`].
    fn away(&self) -> bool;
    /// Whether this button of the mouse is down.
    fn is_down(&self, button: LookButton) -> bool;
}

/// How long a phone waits while another one, or it itself on another connection, does
/// something.
const WAITS: Duration = Duration::from_secs(2);
const LOOKS: Duration = Duration::from_millis(10);
/// How often it is asked whether the Mac was locked.
const ASKS: Duration = Duration::from_millis(50);
/// How long one thing may take, twice what the steps for it say at most. A Mac with too much
/// to do stretches every rest.
pub const OVER: Duration = Duration::from_secs(10);
/// Most that all phones do in a second, on however many connections.
const MOST: usize = 120;

const TAKEN: &str = "Another phone is doing something on this Mac now: try again in a moment";
const TOO_MUCH: &str = "That is too much at once for this Mac";

pub struct Hands {
    desk: Box<dyn Desk>,
    marker: Marker,
    /// When something was done in the last second. Whoever holds this has the hand.
    done: Mutex<VecDeque<Instant>>,
}

impl Default for Hands {
    fn default() -> Self {
        // No test of this crate moves the mouse of whoever runs it.
        if cfg!(test) {
            return Self::on(Nowhere);
        }
        let marker = Marker::at(held());
        #[cfg(debug_assertions)]
        if let Some(paper) = paper::Paper::new() {
            return Self::on(paper).with_marker(marker);
        }
        Self::on(post::Mac).with_marker(marker)
    }
}

fn held() -> Option<PathBuf> {
    Some(crate::instance::state_dir()?.join(crate::remote::HELD))
}

/// Lets go of the button that the NyX before this one held down for a phone as it was
/// killed. Before any phone gets here.
pub fn let_go_of_the_last() {
    if let Some(path) = held().filter(|path| path.exists())
        && marker::let_go(&path, &*Hands::default().desk, post::allowed(), post::pointer, SystemTime::now())
    {
        eprintln!("nyx: let go of the mouse, which a phone held as NyX ended");
    }
}

/// Nothing is done here.
struct Nowhere;

impl Desk for Nowhere {
    fn hand(&self) -> Result<Hand<'_>, String> {
        Err("there is no hand here".into())
    }

    fn away(&self) -> bool {
        false
    }

    fn is_down(&self, _button: LookButton) -> bool {
        false
    }
}

/// The hand of one phone, until this is dropped.
pub struct Turn<'a> {
    desk: &'a dyn Desk,
    marker: &'a Marker,
    _done: MutexGuard<'a, VecDeque<Instant>>,
}

impl Hands {
    pub fn on(desk: impl Desk + 'static) -> Self {
        Self { desk: Box::new(desk), marker: Marker::default(), done: Mutex::default() }
    }

    pub fn with_marker(self, marker: Marker) -> Self {
        Self { marker, ..self }
    }

    /// Waits for the hand. What is to be done is looked at only after that, as another
    /// phone may have changed everything meanwhile.
    pub fn turn(&self) -> Result<Turn<'_>, String> {
        let until = Instant::now() + WAITS;
        let mut done = loop {
            match self.done.try_lock() {
                Ok(done) => break done,
                Err(TryLockError::Poisoned(broken)) => break broken.into_inner(),
                Err(TryLockError::WouldBlock) if Instant::now() >= until => return Err(TAKEN.into()),
                Err(TryLockError::WouldBlock) => std::thread::sleep(LOOKS),
            }
        };
        let now = Instant::now();
        while done.front().is_some_and(|at| now.saturating_duration_since(*at) >= Duration::from_secs(1)) {
            done.pop_front();
        }
        if done.len() >= MOST {
            return Err(TOO_MUCH.into());
        }
        done.push_back(now);
        Ok(Turn { desk: &*self.desk, marker: &self.marker, _done: done })
    }
}

impl Turn<'_> {
    /// Takes these steps for as long as all of `permits` hold and the Mac is not locked:
    /// then what is held down is let go, and the rest is left.
    pub fn take(&self, steps: &[Step], permits: &[Permit]) -> Result<(), String> {
        self.take_until(steps, permits, Instant::now() + OVER)
    }

    fn take_until(&self, steps: &[Step], permits: &[Permit], ends: Instant) -> Result<(), String> {
        let asked: Cell<Option<Instant>> = Cell::new(None);
        let over = || {
            let now = Instant::now();
            if asked.get().is_none_or(|at| now.saturating_duration_since(at) >= ASKS) {
                asked.set(Some(now));
                if self.desk.away() {
                    return Some(AWAY);
                }
            }
            if now >= ends {
                return Some(ENDLESS);
            }
            permits.iter().find_map(Permit::over)
        };
        // Before anything is made for it.
        over().map_or(Ok(()), Err)?;
        let mut hand = self.desk.hand()?;
        walk(steps, over, &mut |step| {
            self.marker.before(step);
            hand(step);
            self.marker.after(step);
        })
    }
}

/// What is held down, which is let go when this is dropped, whatever the reason.
struct Held<'a> {
    down: Vec<Step>,
    does: &'a mut dyn FnMut(&Step),
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        for up in std::mem::take(&mut self.down).iter().rev() {
            (self.does)(up);
        }
    }
}

/// Gives each of `steps` to `does` until `over` says why not, and then what lets go of
/// all that is still held down.
fn walk(steps: &[Step], over: impl Fn() -> Option<&'static str>, does: &mut dyn FnMut(&Step)) -> Result<(), String> {
    let mut held = Held { down: Vec::new(), does };
    for step in steps {
        if let Some(why) = over() {
            return Err(why.into());
        }
        // Noted before it is done, and taken off after: one time too many lets go of
        // nothing, and one too few leaves the button down.
        match step {
            Step::Down { at, button, click, mods } => held.down.push(Step::Up { at: *at, button: *button, click: *click, mods: *mods }),
            Step::Key { stroke, down: true, .. } => held.down.push(Step::Key { stroke: *stroke, down: false, mods: LookMods::NONE }),
            _ => {}
        }
        (held.does)(step);
        match step {
            // It is let go where the pointer is by then, not where it went down.
            Step::To { at: now, .. } => held.down.iter_mut().for_each(|up| {
                if let Step::Up { at, .. } = up {
                    *at = *now;
                }
            }),
            Step::Up { .. } => held.down.retain(|up| !matches!(up, Step::Up { .. })),
            Step::Key { stroke, down: false, .. } => held.down.retain(|up| !matches!(up, Step::Key { stroke: of, .. } if of == stroke)),
            _ => {}
        }
    }
    Ok(())
}

/// A build for tests that is started with `NYX_HAND_LOG` writes there what it would do,
/// and does none of it, whatever it is allowed to. No other build has this.
#[cfg(debug_assertions)]
pub mod paper {
    use std::fs::File;
    use std::io::Write;
    use std::sync::Mutex;
    use std::time::Duration;

    use super::super::{Step, away};
    use super::{Desk, Hand};

    pub struct Paper(Mutex<File>);

    fn path() -> Option<std::ffi::OsString> {
        std::env::var_os("NYX_HAND_LOG")
    }

    pub fn is_on() -> bool {
        path().is_some()
    }

    impl Paper {
        pub fn new() -> Option<Self> {
            let file = File::options().create(true).append(true).open(path()?).expect("the file that NYX_HAND_LOG names");
            Some(Self(Mutex::new(file)))
        }
    }

    impl Desk for Paper {
        fn hand(&self) -> Result<Hand<'_>, String> {
            Ok(Box::new(|step| match step {
                Step::Rest(ms) => std::thread::sleep(Duration::from_millis(*ms)),
                step => drop(writeln!(self.0.lock().unwrap(), "{step:?}")),
            }))
        }

        fn away(&self) -> bool {
            away::is_away()
        }

        /// Nothing says otherwise.
        fn is_down(&self, _button: super::LookButton) -> bool {
            true
        }
    }
}

#[cfg(test)]
pub mod tests;
