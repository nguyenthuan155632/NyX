//! How much of the limits of their subscription the agents have used, for a phone that asks.
//!
//! There are two sources. The status lines of agents in the panes say it by themselves
//! (`heard`), and the vendor says it when it is asked with the login of the agent
//! (`account`), which the config file can turn off. Of each limit what was heard last counts.
//! Nobody is asked but while a phone wants to know, and then not often.

pub mod account;
mod answers;
mod line;
mod run;
mod said;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use nyx_agents::Agent;
use nyx_agents::limits::Window;
use nyx_remote::{ProgramUsage, Usage as Told, UsageFrom, UsageWindow};

use super::sessions::AGENTS;
use account::{No, Reading};
use line::Line;
use said::{Said, is_of_one};

/// A vendor is asked again after so many seconds, or after so many when the person wants to
/// see it anew.
const EVERY: u64 = 5 * 60;
const EVERY_FRESH: u64 = 30;
/// For so long after a vendor was asked no status line says better than it which window it is:
/// an agent that runs since before may be signed in to another account.
const TRUSTED: u64 = 5 * 60;
/// The longest that a vendor who wants to be asked less is left alone.
const LONGEST: u64 = 60 * 60;
/// Two times at which a window is over are the same one when they are so close: they are
/// worked out anew each time.
const SAME: u64 = 2 * 60;
/// No window is over later than its length from now, but for clocks that differ.
const AHEAD: u64 = 24 * 60 * 60;
/// Most windows that are told of one agent.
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
    /// For each agent, so that two phones do not ask at once.
    lines: [Line; AGENTS.len()],
}

#[derive(Default)]
struct Known {
    plan: Option<String>,
    seen: Vec<Seen>,
    said: Said,
    /// When the vendor last said all there are.
    account: Option<u64>,
}

/// What was said of one limit.
struct Seen {
    window: Window,
    from: UsageFrom,
    /// When it was heard, and not when it was last said.
    at: u64,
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

    /// Whether `new`, which a status line says at `now`, is newer than this. Two sessions that
    /// are heard for the first time may be of any age: within one window the use only grows.
    fn is_older_than(&self, new: &Seen, now: u64) -> bool {
        let asked = self.from == UsageFrom::Account;
        let later = if asked { new.at > self.at } else { new.at >= self.at };
        later
            && match (self.window.resets_at, new.window.resets_at) {
                (Some(_), None) => false,
                (None, Some(_)) => true,
                // The next window, or one of another account.
                (Some(had), Some(has)) if had.abs_diff(has) > SAME => !asked || now - self.at >= TRUSTED,
                _ => new.window.used_pct > self.window.used_pct,
            }
    }
}

/// Whether `window` is said to be over later than it can be.
fn is_far(window: &Window, now: u64) -> bool {
    window.resets_at.is_some_and(|at| at > now + u64::from(window.minutes) * 60 + AHEAD)
}

impl Usage {
    fn new(ask: impl Fn(Agent, &dyn Fn() -> bool) -> Result<Reading, No> + Send + Sync + 'static, clock: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        Self { asks: AtomicBool::new(false), ask: Box::new(ask), clock: Box::new(clock), known: Mutex::default(), lines: Default::default() }
    }

    /// Whether vendors may be asked, as the config file says.
    pub fn allow(&self, asks: bool) {
        self.asks.store(asks, Ordering::Relaxed);
    }

    /// The status line of `agent` in `pane` says this. With `kept` the pane is kept on the
    /// Mac, and nothing of it is taken. Waits for nobody who is asked.
    pub fn heard(&self, pane: u64, agent: Agent, windows: &[Window], kept: bool) {
        if kept {
            return;
        }
        let now = (self.clock)();
        let mut known = lock(&self.known);
        let Known { seen, said, account, .. } = &mut known[place(agent)];
        seen.retain(|seen| !seen.is_over(now));
        // The clock may have been set back since.
        seen.iter_mut().for_each(|seen| seen.at = seen.at.min(now));
        *account = account.map(|at| at.min(now));
        let can_be = |window: &&Window| window.resets_at.is_none_or(|at| at > now) && !is_far(window, now);
        let windows: Vec<Window> = windows.iter().filter(can_be).cloned().collect();
        for (window, at) in said.since(pane, &windows, now) {
            let new = Seen { window, from: UsageFrom::Status, at };
            if new.is_over(now) {
                continue;
            }
            match seen.iter().position(|seen| is_of_one(&seen.window, &new.window)) {
                Some(i) if seen[i].is_older_than(&new, now) => seen[i] = new,
                // The vendor may have said since that there is none.
                None if seen.len() < MOST && account.is_none_or(|account| at > account) => seen.push(new),
                _ => {}
            }
        }
    }

    /// Whether a limit of `agent` is used up, as far as was heard. Asks nobody.
    pub fn is_used_up(&self, agent: Agent) -> bool {
        let now = (self.clock)();
        // One that is for a model only does not stop the others.
        lock(&self.known)[place(agent)].seen.iter().any(|seen| !seen.is_over(now) && seen.window.label.is_none() && seen.window.used_pct >= 100)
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
        Told { now: Some(now), programs: AGENTS.into_iter().zip(nos).map(|(agent, no)| program(agent, &known[place(agent)], no, asks, now)).collect() }
    }

    /// Asks the vendor of `agent`, if it is time to. Why there is nothing of it, if so.
    fn turn(&self, agent: Agent, fresh: bool, gone: &dyn Fn() -> bool) -> Option<No> {
        let line = &self.lines[place(agent)];
        let Some(mut turn) = line.wait(gone) else { return Some(No::Gone) };
        let now = (self.clock)();
        // The clock may have been set back since.
        let recent = turn.asked.is_some_and(|at| at <= now && now - at < if fresh { EVERY_FRESH } else { EVERY });
        let left_alone = turn.after > now && turn.after - now <= LONGEST;
        // macOS would ask the person again each time. Of Codex it is only a file, which may
        // have been half written.
        let shut = turn.no == Some(No::Shut) && agent == Agent::Claude && !fresh;
        if recent || left_alone || shut || gone() {
            return turn.no;
        }
        let before = *turn;
        turn.asked = Some(now);
        let said = (self.ask)(agent, &|| gone() && !line.is_waited_for());
        // That took as long as macOS asked the person: who waited meanwhile is told the same.
        let now = (self.clock)();
        turn.asked = Some(now);
        turn.no = said.map(|reading| self.learn(agent, reading, now)).err();
        match turn.no {
            // It was not answered, and not refused either.
            Some(No::Gone) => *turn = before,
            Some(No::Often(wait)) => turn.after = now + wait.unwrap_or(0).clamp(EVERY, LONGEST),
            _ => {}
        }
        turn.no
    }

    /// The vendor of `agent` says this at `now`.
    fn learn(&self, agent: Agent, reading: Reading, now: u64) {
        let window = |window: Window| Window { resets_at: window.resets_at.filter(|_| !is_far(&window, now)), ..window };
        let seen = reading.windows.into_iter().map(|said| Seen { window: window(said), from: UsageFrom::Account, at: now });
        let seen: Vec<Seen> = seen.filter(|seen| !seen.is_over(now)).take(MOST).collect();
        let known = &mut lock(&self.known)[place(agent)];
        if seen.is_empty() {
            // It may say it in another way by now. What is known otherwise still counts.
            known.plan = reading.plan.or(known.plan.take());
        } else {
            // It says all there are.
            (known.plan, known.seen, known.account) = (reading.plan, seen, Some(now));
        }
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
