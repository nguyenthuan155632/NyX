//! The list of browser workers: which row is lit, which rows show, and what can
//! be done with the lit one. Plain state, so it can be tested without a window:
//! `ui::swarm` draws it, and `app::swarm::shown` does what is chosen in it.

use crate::sidebar_menu::{self as rows, Mods};
use crate::swarm::{RunId, RunView, SessionId, Stands, WorkerView};

/// A row: a run, or one of its tasks by its place in it. A run never loses a
/// task, so it stays the same row while the list changes under it.
pub type Lit = (RunId, Option<usize>);

/// What can be done from the list. It says to whom, so that a click on what was
/// drawn before a change does not do it to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    /// Its page comes in sight.
    Inspect(SessionId),
    TakeOver(SessionId),
    HandBack(SessionId),
    /// The page of an attempt that ended becomes the person's.
    Keep(SessionId),
    Cancel(SessionId),
    Pause(RunId),
    Resume(RunId),
    Stop(RunId),
    /// To where the person was before `Inspect`.
    Back,
}

impl Deed {
    /// The words on its button, and its keys.
    pub fn says(self) -> (&'static str, &'static str) {
        match self {
            Deed::Inspect(_) => ("Inspect", "↩"),
            Deed::TakeOver(_) => ("Take over", "T"),
            Deed::HandBack(_) => ("Hand back", "T"),
            Deed::Keep(_) => ("Keep page", "T"),
            Deed::Cancel(_) => ("Cancel task", "⌘⌫"),
            Deed::Pause(_) => ("Pause queue", "P"),
            Deed::Resume(_) => ("Resume queue", "P"),
            Deed::Stop(_) => ("Stop run", "⇧⌘⌫"),
            Deed::Back => ("Back", "B"),
        }
    }
}

/// A key as the list sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press<'a> {
    Enter,
    Backspace,
    Char(&'a str),
}

/// Which of `deeds` a key does. What ends something takes ⌘: a word typed for
/// the terminal by mistake ends nothing.
pub fn deed(deeds: &[Deed], press: Press, mods: Mods) -> Option<Deed> {
    let Mods { cmd, shift, alt, ctrl } = mods;
    let keys = match press {
        _ if alt || ctrl => return None,
        Press::Enter if !cmd && !shift => "↩".into(),
        Press::Backspace if cmd => if shift { "⇧⌘⌫" } else { "⌘⌫" }.into(),
        Press::Char(c) if !cmd => c.to_uppercase(),
        _ => return None,
    };
    deeds.iter().copied().find(|deed| deed.says().1 == keys)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub lit: Lit,
}

pub const RUN_H: f32 = 34.0;
pub const TASK_H: f32 = 48.0;

impl rows::Row for Row {
    fn height(&self) -> f32 {
        if self.lit.1.is_none() { RUN_H } else { TASK_H }
    }

    fn chosen(&self) -> bool {
        true
    }
}

/// Each run, and under it its tasks.
pub fn rows(runs: &[&RunView]) -> Vec<Row> {
    let of = |run: &&RunView| {
        let id = run.run;
        std::iter::once(None).chain((0..run.workers.len()).map(Some)).map(move |task| Row { lit: (id, task) })
    };
    runs.iter().flat_map(of).collect()
}

/// The list of one window. What it remembers while it is closed is where it was.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub open: bool,
    lit: Option<Lit>,
    top: usize,
    by_hand: bool,
    /// Trackpad scrolling not yet worth a whole row, in pixels.
    pub scroll_px: f64,
    /// The runs it has shown since it was opened: those that are closed by now
    /// stay in it, with what became of their tasks.
    pub seen: Vec<RunId>,
}

impl List {
    /// Opens on what waits for the person; else where it was; else on what
    /// failed.
    pub fn open(&mut self, runs: &[&RunView]) {
        let which = |is: fn(&WorkerView) -> bool| {
            runs.iter().find_map(|run| Some((run.run, Some(run.workers.iter().position(is)?))))
        };
        let before = self.lit.filter(|lit| rows(runs).iter().any(|row| row.lit == *lit));
        let failed = |w: &WorkerView| matches!(w.stands, Stands::Over(how) if how.failed());
        let lit = which(|w| w.stands == Stands::Asking).or(before).or_else(|| which(failed)).or_else(|| which(|_| true));
        *self = List { open: true, lit, ..List::default() };
        self.sees(runs);
    }

    pub fn close(&mut self) {
        *self = List { lit: self.lit, ..List::default() };
    }

    /// What of it shows: a wheel that is not yet worth a row changes nothing.
    pub fn drawn(&self) -> List {
        List { scroll_px: 0.0, ..self.clone() }
    }

    /// It shows `runs` now.
    pub fn sees(&mut self, runs: &[&RunView]) {
        for run in runs {
            if !self.seen.contains(&run.run) {
                self.seen.push(run.run);
            }
        }
    }

    /// The row that is lit: the first while the one that was is not there.
    pub fn at(&self, rows: &[Row]) -> usize {
        self.lit.and_then(|lit| rows.iter().position(|row| row.lit == lit)).unwrap_or(0)
    }

    pub fn light(&mut self, lit: Lit) {
        self.lit = Some(lit);
    }

    pub fn is_lit(&self, lit: Lit, rows: &[Row]) -> bool {
        rows.get(self.at(rows)).is_some_and(|row| row.lit == lit)
    }

    /// The rows in sight, from one to the other, in `room` points.
    pub fn shown(&self, rows: &[Row], room: f32) -> (usize, usize) {
        let top = rows::shown_top(rows, self.top.min(rows.len().saturating_sub(1)), self.at(rows), self.by_hand, room);
        (top, rows::shown_end(rows, top, room))
    }

    /// To the row `by` further, round at the ends.
    pub fn step(&mut self, rows: &[Row], by: isize, room: f32) {
        let (top, _) = self.shown(rows, room);
        let to = rows::step(rows, self.at(rows), by);
        self.lit = rows.get(to).map(|row| row.lit);
        (self.top, self.by_hand) = (rows::scroll_to(rows, top, to, room), false);
    }

    /// Scrolls by so many rows. The lit one stays lit, out of sight or not: what
    /// can be done with it is said with its name. Whether they moved.
    pub fn scroll(&mut self, rows: &[Row], by: isize, room: f32) -> bool {
        let (top, _) = self.shown(rows, room);
        let to = (top as isize + by).clamp(0, rows::last_top(rows, room) as isize) as usize;
        (self.top, self.by_hand) = (to, true);
        to != top
    }

    /// The lit row: its run, and its task when it is one.
    pub fn chosen<'a>(&self, runs: &[&'a RunView]) -> Option<(&'a RunView, Option<&'a WorkerView>)> {
        let rows = rows(runs);
        let (id, task) = rows.get(self.at(&rows))?.lit;
        let run = runs.iter().find(|run| run.run == id)?;
        Some((run, task.and_then(|task| run.workers.get(task))))
    }

    /// What can be done with the lit row now. `back`: there is where to go back
    /// to.
    pub fn deeds(&self, runs: &[&RunView], back: bool) -> Vec<Deed> {
        let mut deeds = Vec::new();
        if let Some((run, task)) = self.chosen(runs) {
            match task {
                Some(task) => of_task(task, &mut deeds),
                None => deeds.extend(first_page(run).map(Deed::Inspect)),
            }
            if run.open {
                // Once all have ended there is nothing to hold up. A pause can
                // still be ended: else no task that is tried again would begin.
                let goes_on = run.counts.active + run.counts.queued > 0;
                match run.paused {
                    Some(_) => deeds.push(Deed::Resume(run.run)),
                    None => deeds.extend(goes_on.then_some(Deed::Pause(run.run))),
                }
                deeds.push(Deed::Stop(run.run));
            }
        }
        deeds.extend(back.then_some(Deed::Back));
        deeds
    }
}

fn of_task(task: &WorkerView, deeds: &mut Vec<Deed>) {
    let id = task.session;
    let page = task.page.is_some();
    deeds.extend(page.then_some(Deed::Inspect(id)));
    match task.stands {
        Stands::Yours => deeds.push(Deed::HandBack(id)),
        Stands::Running | Stands::Asking if page => deeds.push(Deed::TakeOver(id)),
        Stands::Over(_) if page => deeds.push(Deed::Keep(id)),
        _ => {}
    }
    if !matches!(task.stands, Stands::Over(_)) {
        deeds.push(Deed::Cancel(id));
    }
}

/// Of the pages of `run`, the one to look at first.
fn first_page(run: &RunView) -> Option<SessionId> {
    let with = || run.workers.iter().filter(|w| w.page.is_some());
    with().find(|w| w.stands == Stands::Asking).or_else(|| with().next()).map(|w| w.session)
}

#[cfg(test)]
mod tests;
