//! How much of the limits of their subscription the agents have used, for a phone that asks.
//!
//! There are two sources. The status lines of agents in the panes say it by themselves
//! (`heard`), and the vendor says it when it is asked with the login of the agent
//! (`account`), which the config file can turn off. Of each limit what was said last counts.
//! Nobody is asked but while a phone wants to know, and then not often.

pub mod account;
mod answers;
mod run;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use nyx_agents::Agent;
use nyx_agents::limits::Window;
use nyx_remote::{ProgramUsage, Usage as Told, UsageFrom, UsageWindow};

use super::sessions::AGENTS;
use account::{No, Reading};

/// A vendor is asked again after so many seconds, or after so many when the person wants to
/// see it anew.
const EVERY: u64 = 5 * 60;
const EVERY_FRESH: u64 = 30;
/// The longest that a vendor who wants to be asked less is left alone.
const LONGEST: u64 = 60 * 60;
/// Two times at which a window is over are the same one when they are so close: they are
/// worked out anew each time.
const SAME: u64 = 2 * 60;
/// No window is over later than its length from now, but for clocks that differ.
const AHEAD: u64 = 24 * 60 * 60;
/// Most windows that are kept of one agent.
const MOST: usize = 32;

/// Asks the vendor of an agent, until the second says that nobody waits any more.
type Ask = dyn Fn(Agent, &dyn Fn() -> bool) -> Result<Reading, No> + Send + Sync;

pub struct Usage {
    /// Vendors may be asked.
    asks: AtomicBool,
    ask: Box<Ask>,
    /// Seconds since 1970.
    clock: Box<dyn Fn() -> u64 + Send + Sync>,
    known: Mutex<[Known; AGENTS.len()]>,
    /// Held while one is asked, so that two phones do not ask at once.
    turns: [Mutex<Turn>; AGENTS.len()],
}

#[derive(Default)]
struct Known {
    plan: Option<String>,
    seen: Vec<Seen>,
}

/// What was said of one limit.
struct Seen {
    window: Window,
    from: UsageFrom,
    at: u64,
}

/// How it went with asking.
#[derive(Default)]
struct Turn {
    asked: Option<u64>,
    /// Not before this, whoever wants it.
    after: u64,
    no: Option<No>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Asks nobody until it is allowed to.
impl Default for Usage {
    fn default() -> Self {
        Self::new(account::ask, || super::unix(SystemTime::now()))
    }
}

impl Seen {
    fn is_over(&self, now: u64) -> bool {
        // Of one that does not say when, nothing is left after its length.
        self.window.resets_at.unwrap_or(self.at + u64::from(self.window.minutes) * 60) <= now
    }

    /// Whether `window`, which a status line says now, is newer than this. An agent says what
    /// it heard last, which can be hours ago. Within one window the use only grows.
    fn is_older_than(&self, window: &Window, now: u64) -> bool {
        self.is_over(now)
            || match (self.window.resets_at, window.resets_at) {
                (Some(_), None) => false,
                (None, Some(_)) => true,
                (Some(had), Some(has)) if had.abs_diff(has) > SAME => has > had,
                _ => window.used_pct > self.window.used_pct,
            }
    }
}

impl Usage {
    fn new(ask: impl Fn(Agent, &dyn Fn() -> bool) -> Result<Reading, No> + Send + Sync + 'static, clock: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        Self { asks: AtomicBool::new(false), ask: Box::new(ask), clock: Box::new(clock), known: Mutex::default(), turns: Default::default() }
    }

    /// Whether vendors may be asked, as the config file says.
    pub fn allow(&self, asks: bool) {
        self.asks.store(asks, Ordering::Relaxed);
    }

    /// The status line of `agent` says this. With `kept` its pane is kept on the Mac, and
    /// nothing of it is taken. Waits for nobody who is asked.
    pub fn heard(&self, agent: Agent, windows: &[Window], kept: bool) {
        if kept {
            return;
        }
        let now = (self.clock)();
        let mut known = lock(&self.known);
        let seen = &mut known[place(agent)].seen;
        seen.retain(|seen| !seen.is_over(now));
        for window in windows {
            let length = u64::from(window.minutes) * 60;
            let new = Seen { window: window.clone(), from: UsageFrom::Status, at: now };
            if new.is_over(now) || window.resets_at.is_some_and(|at| at > now + length + AHEAD) {
                continue;
            }
            match seen.iter().position(|seen| seen.window.minutes == window.minutes && seen.window.label == window.label) {
                Some(i) if seen[i].is_older_than(window, now) => seen[i] = new,
                None if seen.len() < MOST => seen.push(new),
                _ => {}
            }
        }
    }

    /// What is known of each agent. Asks their vendors first where that is allowed and it is
    /// time to, and with `fresh` sooner. Not for the thread of the windows.
    pub fn told(&self, fresh: bool, gone: &(dyn Fn() -> bool + Sync)) -> Told {
        let asks = self.asks.load(Ordering::Relaxed);
        let nos: Vec<Option<No>> = if asks {
            std::thread::scope(|scope| {
                let turns = AGENTS.map(|agent| scope.spawn(move || self.turn(agent, fresh, gone)));
                turns.into_iter().map(|turn| turn.join().unwrap_or(Some(No::Unclear))).collect()
            })
        } else {
            vec![None; AGENTS.len()]
        };
        let (now, known) = ((self.clock)(), lock(&self.known));
        Told { programs: AGENTS.into_iter().zip(nos).map(|(agent, no)| program(agent, &known[place(agent)], no, asks, now)).collect() }
    }

    /// Asks the vendor of `agent`, if it is time to. Why there is nothing of it, if so.
    fn turn(&self, agent: Agent, fresh: bool, gone: &dyn Fn() -> bool) -> Option<No> {
        let mut turn = lock(&self.turns[place(agent)]);
        let now = (self.clock)();
        // The clock may have been set back since.
        let recent = turn.asked.is_some_and(|at| at <= now && now - at < if fresh { EVERY_FRESH } else { EVERY });
        let left_alone = turn.after > now && turn.after - now <= LONGEST;
        // macOS would ask the person again each time.
        let shut = turn.no == Some(No::Shut) && !fresh;
        if recent || left_alone || shut || gone() {
            return turn.no;
        }
        turn.asked = Some(now);
        turn.no = match (self.ask)(agent, gone) {
            Ok(reading) => {
                let at = (self.clock)();
                let seen = reading.windows.into_iter().take(MOST).map(|window| Seen { window, from: UsageFrom::Account, at }).collect();
                // It says all there are.
                lock(&self.known)[place(agent)] = Known { plan: reading.plan, seen };
                None
            }
            Err(no) => {
                if let No::Often(wait) = no {
                    turn.after = now + wait.unwrap_or(0).clamp(EVERY, LONGEST);
                }
                Some(no)
            }
        };
        turn.no
    }
}

fn place(agent: Agent) -> usize {
    AGENTS.iter().position(|one| *one == agent).unwrap_or(0)
}

fn program(agent: Agent, known: &Known, no: Option<No>, asks: bool, now: u64) -> ProgramUsage {
    let mut seen: Vec<&Seen> = known.seen.iter().filter(|seen| !seen.is_over(now)).collect();
    seen.sort_by(|a, b| (&a.window.label, a.window.minutes).cmp(&(&b.window.label, b.window.minutes)));
    let newest = seen.iter().max_by_key(|seen| (seen.at, seen.from == UsageFrom::Account));
    let (from, at) = newest.map(|seen| (seen.from, seen.at)).unzip();
    let window = |seen: &&Seen| {
        let Window { minutes, used_pct, resets_at, label } = seen.window.clone();
        UsageWindow { minutes, used_pct, resets_at, label, seen_at: Some(seen.at).filter(|_| Some(seen.at) < at) }
    };
    let (name, vendor) = account::names(agent);
    let error = match no {
        Some(no) => Some(no.words(agent)),
        None if !seen.is_empty() => None,
        None if asks => Some(format!("{vendor} names no limit that counts now for the login of {name} on the Mac")),
        None => Some(format!("no {name} on the Mac has told NyX of its limits lately: use it in a pane, with the status line of nyx setup")),
    };
    ProgramUsage { program: agent.program().into(), from, seen_at: at, plan: known.plan.clone(), windows: seen.iter().map(window).collect(), error }
}

#[cfg(test)]
mod tests;
