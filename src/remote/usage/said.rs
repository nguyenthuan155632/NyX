//! What the status line in each pane said last of the limits. It says the same again every
//! minute, also for hours after its agent heard it: so what a pane says is as old as the first
//! time that it said so.

use nyx_agents::limits::Window;

use super::SAME;

/// Most windows that are kept of all panes. The one that says the same for the longest is
/// forgotten first.
const MOST: usize = 512;

#[derive(Default)]
pub struct Said(Vec<One>);

struct One {
    pane: u64,
    window: Window,
    since: u64,
}

impl Said {
    /// Each of `windows`, which `pane` says at `now`, with the time since which it says so.
    /// What an agent hears of one kind of limit comes all at once: when one window is
    /// another than before, the others were heard anew with it.
    pub fn since(&mut self, pane: u64, windows: &[Window], now: u64) -> Vec<(Window, u64)> {
        self.0.retain(|one| one.window.resets_at.is_none_or(|at| at > now));
        // The clock may have been set back.
        self.0.iter_mut().for_each(|one| one.since = one.since.min(now));
        let is_new: Vec<bool> = windows.iter().map(|window| !self.0.iter().any(|one| one.pane == pane && is_same(&one.window, window))).collect();
        let heard_anew = |window: &Window| windows.iter().zip(&is_new).any(|(other, new)| *new && other.label == window.label);
        windows.iter().map(|window| (window.clone(), self.keep(pane, window, heard_anew(window), now))).collect()
    }

    fn keep(&mut self, pane: u64, window: &Window, anew: bool, now: u64) -> u64 {
        let known = self.0.iter().position(|one| one.pane == pane && is_of_one(&one.window, window));
        if let Some(i) = known {
            if !anew {
                return self.0[i].since;
            }
            self.0.remove(i);
        } else if self.0.len() >= MOST {
            self.0.remove(0);
        }
        self.0.push(One { pane, window: window.clone(), since: now });
        now
    }
}

/// Whether both are of the same limit.
pub fn is_of_one(a: &Window, b: &Window) -> bool {
    a.minutes == b.minutes && a.label == b.label
}

/// Whether both say the same of it.
fn is_same(a: &Window, b: &Window) -> bool {
    let resets = match (a.resets_at, b.resets_at) {
        (Some(a), Some(b)) => a.abs_diff(b) <= SAME,
        (a, b) => a == b,
    };
    is_of_one(a, b) && resets && a.used_pct == b.used_pct
}
