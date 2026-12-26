//! What the person sees of the runs, and when that is made anew: the counts in
//! the title bar, the list under them and the badge of a run's tab. All of it is
//! one value (see `crate::swarm::overview`), made when something of a run changed
//! and not more often than `Pulse` says; no page is asked for anything.

use super::*;
use crate::swarm::{Counts, Holds, Pulse, RunView};
use crate::swarmlist::List;

/// What was made last.
#[derive(Default)]
pub(crate) struct Showing {
    runs: Vec<RunView>,
    /// How often it was something else, for those who drew it.
    rev: u64,
    /// `Swarm::changes` as it was then.
    seen: u64,
    pulse: Pulse,
    /// The windows that are to be drawn at the next beat: a page behind another
    /// tab changed there.
    behind: Vec<WindowId>,
}

/// What the chrome of a window shows of its runs.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SwarmKey {
    pub(in crate::app) counts: Counts,
    pub(in crate::app) paused: bool,
    /// While the list is open: which runs it shows, how, and the tab to go back
    /// to.
    pub(in crate::app) list: Option<(u64, List, Option<String>)>,
}

impl Showing {
    /// Something of a page of a run changed, which the overview is made of.
    /// `behind`: its window, when no pane that shows did.
    pub(in crate::app) fn page_changed(&mut self, behind: Option<WindowId>) {
        self.pulse.changed();
        if let Some(wid) = behind.filter(|wid| !self.behind.contains(wid)) {
            self.behind.push(wid);
        }
    }

    /// Whether a task of the open run `run` failed.
    pub(in crate::app) fn failed(&self, run: RunId) -> bool {
        self.runs.iter().any(|r| r.run == run && r.open && r.counts.failed > 0)
    }

    /// The runs of window `win`, with `list` as its list: those that its
    /// terminals started, and what the open list has shown of others that are
    /// closed by now.
    pub(in crate::app) fn of<'a>(&'a self, panes: &HashMap<u64, Pane>, win: &Win, list: &List) -> Vec<&'a RunView> {
        shown(&self.runs, &terminals_in(panes, win), &list.seen)
    }
}

/// Of `runs`, those that a window with terminal panes `here` shows, when its
/// list has shown `seen`.
fn shown<'a>(runs: &'a [RunView], here: &[u64], seen: &[RunId]) -> Vec<&'a RunView> {
    runs.iter().filter(|r| r.open && here.contains(&r.parent) || seen.contains(&r.run)).collect()
}

fn terminals_in(panes: &HashMap<u64, Pane>, win: &Win) -> Vec<u64> {
    let wid = win.window.id();
    panes.iter().filter(|(_, p)| p.window == wid && p.web.is_none()).map(|(&id, _)| id).collect()
}

/// How the tasks of the open ones of `runs` stand, and whether a queue is paused.
fn sums(runs: &[&RunView]) -> (Counts, bool, usize) {
    let open = || runs.iter().filter(|r| r.open);
    (open().fold(Counts::default(), |sum, r| sum.and(r.counts)), open().any(|r| r.paused.is_some()), open().count())
}

impl App {
    pub(super) fn runs_in(&self, win: &Win) -> Vec<&RunView> {
        self.showing.of(&self.panes, win, &win.workers)
    }

    /// `None` while the window has nothing to show of any run.
    pub(in crate::app) fn swarm_key(&self, win: &Win) -> Option<SwarmKey> {
        if self.showing.runs.is_empty() && !win.workers.open {
            return None;
        }
        let (counts, paused, open) = sums(&self.runs_in(win));
        let list = win.workers.open.then(|| (self.showing.rev, win.workers.drawn(), self.back_to(win).map(|(_, _, title)| title)));
        (open > 0 || list.is_some()).then_some(SwarmKey { counts, paused, list })
    }

    /// Makes the overview when it is due, and has those windows drawn that show
    /// it otherwise. When it is due next.
    pub(super) fn show_swarm(&mut self, now: Instant) -> Option<Instant> {
        if std::mem::replace(&mut self.showing.seen, self.swarm.changes()) != self.swarm.changes() {
            self.showing.pulse.changed();
        }
        let clock = self.windows.values().any(|w| w.workers.open && self.runs_in(w).iter().any(|r| r.counts.active > 0));
        if self.showing.pulse.beats(clock, now) {
            let also: Vec<RunId> = self.windows.values().flat_map(|w| w.workers.seen.iter().copied()).collect();
            let runs = self.swarm.overview(&also, |pane| self.look_of(pane), now);
            let mut draw = std::mem::take(&mut self.showing.behind);
            if runs != self.showing.runs {
                draw.extend(self.windows.iter().filter(|(_, win)| self.shows_otherwise(win, &runs)).map(|(&wid, _)| wid));
                self.showing.runs = runs;
                self.showing.rev += 1;
                for win in self.windows.values_mut().filter(|w| w.workers.open) {
                    let runs = self.showing.of(&self.panes, win, &win.workers);
                    win.workers.sees(&runs);
                }
            }
            draw.iter().for_each(|&wid| self.redraw(wid));
        }
        self.showing.pulse.due(clock, now)
    }

    fn shows_otherwise(&self, win: &Win, runs: &[RunView]) -> bool {
        let here = terminals_in(&self.panes, win);
        let of = |runs| shown(runs, &here, &win.workers.seen);
        let (before, after) = (of(&self.showing.runs), of(runs));
        if win.workers.open { before != after } else { sums(&before) != sums(&after) }
    }

    /// What is in the page of web pane `pane`, as far as it is told of a run.
    pub(super) fn look_of(&self, pane: u64) -> Option<Look> {
        let web = self.web(pane)?;
        let view = web.page.view();
        let (driver, agent) = match view.driver {
            browsing::Driver::Agent(name) => ("agent", Some(name)),
            browsing::Driver::Paused(name) => ("person", Some(name)),
            browsing::Driver::Person => ("person", None),
        };
        let doing = match (view.prompt, web.dialogs.shown()) {
            (Some(prompt), _) => format!("waits for you: {}", browsing::wanted(&prompt.ask)),
            (_, Some(dialog)) if view.dialog => format!("waits for you: “{}”", dialog.message),
            _ => if view.now.is_empty() { view.last } else { view.now }.to_string(),
        };
        // The name of its page has the task too: `claude · login`.
        let agent = agent.map(|name| name.split(" · ").next().unwrap_or_default().to_string());
        Some(Look { url: web.url().to_string(), driver, agent, waiting: self.tickets.waiting(pane), asks: web.asks(), doing })
    }

    /// What is held for `run`, which the program in terminal pane `terminal`
    /// asks about.
    pub(super) fn holds(&self, run: RunId, terminal: u64, now: Instant) -> Holds {
        let of_run = |web: &&Web| web.session.as_ref().is_some_and(|s| s.run == run);
        let pages: Vec<u64> = self.panes.iter().filter(|(_, p)| p.web.as_ref().filter(of_run).is_some()).map(|(&id, _)| id).collect();
        let commands = pages.iter().map(|&page| self.tickets.waiting(page)).sum::<usize>() + self.swarm.going(run).into_iter().filter(|&s| self.line.has(s)).count();
        let due = [self.swarm.due(), self.line.due()].into_iter().flatten().min();
        let win = self.panes.get(&terminal).and_then(|p| self.windows.get(&p.window));
        Holds {
            pages: pages.len(),
            commands,
            logins: self.run_shares.has_logins(run),
            stores: webview::Apart::there(),
            due: due.map(|at| at.saturating_duration_since(now)),
            frames: win.map_or((0, 0), |w| w.frames),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::swarm::{Outcome, Stands};
    use Stands::{Asking, Over, Queued, Running};

    fn run(id: u64, parent: u64, tasks: &[(&str, Stands)]) -> RunView {
        RunView { parent, ..RunView::sample(id, "shop", tasks) }
    }

    #[test]
    fn a_window_shows_the_runs_of_its_terminals_and_what_its_list_still_shows() {
        let closed = RunView { open: false, ..run(3, 1, &[]) };
        let runs = [run(1, 1, &[]), run(2, 7, &[]), closed];
        let ids = |here: &[u64], seen: &[RunId]| shown(&runs, here, seen).iter().map(|r| r.run).collect::<Vec<_>>();
        let [one, two, three] = [0, 1, 2].map(|n: usize| runs[n].run);
        assert_eq!(ids(&[1, 2], &[]), [one]);
        assert_eq!(ids(&[7], &[]), [two]);
        assert!(ids(&[4], &[]).is_empty());
        assert_eq!(ids(&[1], &[three]), [one, three]);
    }

    #[test]
    fn what_is_closed_is_not_counted_any_more() {
        let one = run(1, 1, &[("a", Running), ("b", Queued), ("c", Over(Outcome::Failed))]);
        let two = RunView { paused: Some(Pauser::Planner), ..run(2, 1, &[("a", Asking)]) };
        let (counts, paused, open) = sums(&[&one, &two]);
        assert_eq!((counts.active, counts.asking, counts.queued, counts.failed, paused, open), (2, 1, 1, 1, true, 2));
        let over = RunView { open: false, ..two };
        assert_eq!(sums(&[&one, &over]), (one.counts, false, 1));
        assert_eq!(sums(&[&over]), (Counts::default(), false, 0));
    }

    #[test]
    fn the_tab_of_a_run_is_marked_while_a_task_of_it_has_failed() {
        let failed = run(1, 1, &[("a", Over(Outcome::TimedOut)), ("b", Running)]);
        let showing = Showing { runs: vec![failed.clone(), RunView { open: false, ..run(2, 1, &[("a", Over(Outcome::Failed))]) }, run(3, 1, &[("a", Running)])], ..Showing::default() };
        let marked: Vec<bool> = showing.runs.iter().map(|r| showing.failed(r.run)).collect();
        assert_eq!(marked, [true, false, false]);
    }
}
