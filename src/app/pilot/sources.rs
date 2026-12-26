//! What Pilot points into, for the adapters in `crate::pilot` that know the
//! rules of each kind of source. All that is asked of a source is asked here:
//! what is under the pointer (`over`), to take it (`pick`), where it is now
//! (`look`), what its label is to say of that (`follow`) and to let go of it
//! (`forget`). The first two know the place the pointer is over, the others
//! the source of the target. A new kind has an arm in each of them, and its
//! rules in a module of its own; what it looks at is one more field of
//! `Surfaces`.
//!
//! One that is not in a pane, where NyX has clicks of its own, is told those
//! that pick first (`takes`).
//!
//! A source that has to ask another process for what was picked says so
//! (`Picked::Waits`), and has an arm in `ask` too. A page is asked through its
//! view, which is the app's (see `pages`).

use super::*;
use crate::gitpanel::pointing::InWindow;
use crate::pilot::destination::is_under;
use crate::pilot::diff;
use crate::pilot::editor::{self, Process};
use crate::pilot::terminal::{self, Span};
use crate::pilot::web;
use crate::pilot::Question;
use nyx_edit::pointing::Got;

/// How long another process may take to say what was picked.
const PATIENCE: Duration = Duration::from_secs(1);

/// What came of a question: what was picked, nothing, or why it is not known.
pub(crate) type Came = Result<Option<Box<Target>>, &'static str>;

/// What a window has that can be pointed at, and what is behind it.
#[derive(Clone, Copy)]
pub(in crate::app) struct Surfaces<'a> {
    /// The panes of all windows: a target stays when its tab is moved.
    pub(in crate::app) panes: &'a HashMap<u64, Pane>,
    /// Where those are that the window shows.
    pub(in crate::app) rects: &'a [(u64, Rect)],
    pub(in crate::app) metrics: CellMetrics,
    /// The Git panel of the window.
    pub(in crate::app) git: Option<InWindow<'a>>,
}

impl Surfaces<'_> {
    /// Where `place` shows, while it does: nothing is drawn outside of it.
    fn area(&self, place: Place) -> Option<Rect> {
        match place {
            Place::Pane(id) => self.rects.iter().find(|(at, _)| *at == id).map(|(_, rect)| *rect),
            Place::Git => self.git?.shown().map(|shown| shown.rows),
        }
    }
}

/// What a press at `pos` picks in before it goes to what `hit` says is there:
/// the diff of the Git panel, with its buttons. A pane is what it picks in
/// when there is nothing else (see `crate::pilot::press`).
pub(in crate::app) fn takes(on: Surfaces, hit: Hit, pos: (f32, f32)) -> Option<Place> {
    on.git.filter(|git| git.is_on_diff(hit, pos)).map(|_| Place::Git)
}

impl Win {
    pub(in crate::app) fn surfaces<'a>(&'a self, panes: &'a HashMap<u64, Pane>) -> Surfaces<'a> {
        Surfaces { panes, rects: &self.rects, metrics: self.metrics, git: Some(self.git_shown()) }
    }

    fn git_shown(&self) -> InWindow<'_> {
        InWindow { panel: &self.git, size: (self.size.width as f32, self.size.height as f32), scale: self.scale() }
    }

    /// Whether a click at `pos` picks in the diff of the Git panel, whatever
    /// of the panel is there.
    pub(in crate::app) fn picks_in_diff(&self, hit: Hit, pos: (f32, f32)) -> bool {
        self.picks() && self.git_shown().is_on_diff(hit, pos)
    }

    /// What is under the pointer at `pos`, for the light and the tip it
    /// gets: a button of a diff gets none while a click there picks.
    pub(in crate::app) fn hovered(&self, pos: (f32, f32)) -> Hit {
        let hit = self.hit(pos.0, pos.1);
        if self.picks_in_diff(hit, pos) { Hit::Git } else { hit }
    }

    /// Its draft, and what that points into.
    pub(in crate::app) fn pointing<'a>(&'a mut self, panes: &'a HashMap<u64, Pane>) -> Option<(&'a mut Pilot, Surfaces<'a>)> {
        let (size, scale) = ((self.size.width as f32, self.size.height as f32), self.window.scale_factor() as f32);
        let git = Some(InWindow { panel: &self.git, size, scale });
        Some((self.pilot.as_mut()?, Surfaces { panes, rects: &self.rects, metrics: self.metrics, git }))
    }
}

/// What a click at `pos` in `place` would pick, unless it is picked already.
pub(in crate::app) fn over(pilot: &Pilot, on: Surfaces, place: Place, pos: (f32, f32)) -> Option<Outline> {
    let area = on.area(place)?;
    match place {
        Place::Pane(id) if let Some(page) = page_in(on, id) => web::over(pilot, page, pos).map(|placed| on_page(id, placed)),
        Place::Pane(id) => {
            let pane = on.panes.get(&id).filter(|p| shows_text(p))?;
            let guard = pane.term.lock();
            let (term, at) = (&guard.term, point_in(pane, &guard.term, on.metrics, pos));
            let (spans, pinned) = if input::editor_mode(term.mode()) {
                let found = editor::find(term, pane.edit_door.as_ref(), at)?;
                let pinned = pilot.pointed().any(|t| editor::is_on(term, id, t, &found));
                (found.spans, pinned)
            } else {
                let found = terminal::find(term, at)?;
                (terminal::shown(term, &found), pilot.pointed().any(|t| terminal::is_on(term, id, t, &found)))
            };
            if pinned { None } else { outline(pane, area, on.metrics, &spans) }
        }
        Place::Git => {
            let found = diff::find(&on.git?.shown()?, pos)?;
            if pilot.pointed().any(|t| found.is(t)) { None } else { in_panel(area, &found.rows()) }
        }
    }
}

/// Picks what is at `pos` in `place`.
pub(in crate::app) fn pick(pilot: &mut Pilot, on: Surfaces, place: Place, pos: (f32, f32)) -> Picked {
    match place {
        Place::Pane(id) if let Some(page) = page_in(on, id) => web::pick(pilot, page, pos),
        Place::Pane(id) => {
            let Some(pane) = on.panes.get(&id).filter(|p| shows_text(p)) else {
                return Picked::Nothing;
            };
            let mut guard = pane.term.lock();
            let at = point_in(pane, &guard.term, on.metrics, pos);
            if input::editor_mode(guard.term.mode()) {
                return editor::pick(pilot, id, &guard.term, pane.edit_door.as_ref(), at);
            }
            pilot.pick(id, &mut guard.term, at)
        }
        Place::Git => {
            let found = on.git.and_then(|git| Some((git, diff::find(&git.shown()?, pos)?)));
            match found {
                None => Picked::Nothing,
                Some((git, found)) if has_left(git, &found.anchor) => Picked::Cannot(diff::CHANGED),
                Some((_, found)) => diff::pick(pilot, found),
            }
        }
    }
}

/// Where `target` is at `now`. It is `Away` too while the window does not
/// show what it is in.
pub(in crate::app) fn look(on: Surfaces, target: &Target, now: Instant) -> Look<Outline> {
    match &target.source {
        Source::Terminal(anchor) => in_pane(on, anchor.pane, |pane| terminal::look_at(&pane.term.lock().term, anchor, now)),
        // One that was killed says nothing of it, and leaves its screen.
        Source::Editor(anchor) if !anchor.runs.lives() => Look::Gone,
        Source::Editor(anchor) => in_pane(on, anchor.pane, |pane| editor::look(&pane.term.lock().term, anchor, now)),
        Source::Diff(anchor) => in_git(on, anchor),
        Source::Web(anchor) => match web::look(page_in(on, anchor.pane), anchor) {
            Look::Shown(placed) if on.area(target.place()).is_some() => Look::Shown(on_page(anchor.pane, placed)),
            Look::Shown(_) | Look::Away => Look::Away,
            Look::Changing => Look::Changing,
            Look::Gone => Look::Gone,
        },
    }
}

/// Has the labels of `pilot` say what is so at `now`: called before they are
/// shown, and before they are sent.
pub(in crate::app) fn follow_in(pilot: &mut Pilot, on: Surfaces, now: Instant) {
    pilot.follow(|target| follow(on, target, now));
}

/// Has the label of `target` say what is so at `now`; whether that is news.
fn follow(on: Surfaces, target: &mut Target, now: Instant) -> bool {
    match &target.source {
        // Its words, which are what they were.
        Source::Terminal(_) => false,
        Source::Editor(anchor) => {
            let pane = on.panes.get(&anchor.pane);
            match pane.filter(|_| look(on, target, now) != Look::Gone) {
                Some(pane) => editor::follow(&pane.term.lock().term, target),
                None => editor::lose(target),
            }
        }
        // Its numbers are what they were, or it is gone.
        Source::Diff(_) => look(on, target, now) == Look::Gone && diff::lose(target),
        // What it was called when it was picked.
        Source::Web(anchor) => {
            if let Some(page) = page_in(on, anchor.pane) {
                web::follow(page, target);
            }
            false
        }
    }
}

/// Lets go of `target`: nothing is kept for finding it.
pub(in crate::app) fn forget(on: Surfaces, target: &Target) {
    match &target.source {
        Source::Terminal(anchor) => {
            if let Some(pane) = on.panes.get(&anchor.pane) {
                terminal::forget(&mut pane.term.lock().term, target);
            }
        }
        Source::Editor(anchor) => {
            if let Some(door) = on.panes.get(&anchor.pane).and_then(|pane| pane.edit_door.as_ref()) {
                editor::forget(door, anchor);
            }
        }
        // Nothing is kept for it but in the target.
        Source::Diff(_) => {}
        // The page is told which it is to follow still (see `pages`).
        Source::Web(_) => {}
    }
}

/// Asks what `question` says, on a thread of its own; `tell` gets what came
/// of it. False when it cannot be asked: then `tell` is not called.
pub(in crate::app) fn ask(on: Surfaces, question: Question, tell: impl FnOnce(Came) + Send + 'static) -> bool {
    match question {
        Question::Editor(question) => {
            let Some(pane) = on.panes.get(&question.pane) else {
                return false;
            };
            let (Some(door), Some(shell)) = (pane.edit_door.clone(), pane.pty.live_shell_pid()) else {
                return false;
            };
            let dir = pane.pty.shell_cwd().or_else(|| pane.cwd.clone());
            let asks = move || {
                let (got, pid) = door.take(&question.take, PATIENCE).map_err(|_| editor::MUTE)?;
                let taken = match got {
                    Got::Taken(taken) => taken,
                    Got::Moved => return Err(editor::MOVED),
                    Got::Nothing => return Ok(None),
                };
                // It is what runs in the pane that answered, and NyX's own.
                let own = own_exe().is_some_and(|own| pane::runs_own_exe(&[(pid as u32, nyx_pty::process_path(pid))], own));
                let runs = Process::of(pid).filter(|_| own && is_under(shell, pid)).ok_or(editor::MUTE)?;
                let root = dir.and_then(|dir| gitpanel::root_of(&dir.canonicalize().ok()?));
                let file = editor::called(&taken.file, root.as_deref(), tabs::home());
                Ok(Some(Box::new(question.target(taken, runs, file))))
            };
            std::thread::Builder::new().name("nyx-pilot-ask".into()).spawn(move || tell(asks())).is_ok()
        }
        Question::Web(_) => false,
    }
}

/// What `look` tells of the cells of pane `id`, in pixels.
fn in_pane(on: Surfaces, id: u64, look: impl FnOnce(&Pane) -> Look<Vec<Span>>) -> Look<Outline> {
    let Some(pane) = on.panes.get(&id) else {
        return Look::Gone;
    };
    match look(pane) {
        Look::Shown(spans) => {
            let area = on.area(Place::Pane(id)).filter(|_| shows_text(pane));
            area.and_then(|area| outline(pane, area, on.metrics, &spans)).map_or(Look::Away, Look::Shown)
        }
        Look::Away => Look::Away,
        Look::Changing => Look::Changing,
        Look::Gone => Look::Gone,
    }
}

/// Where the lines of a review are that the editor `key` in pane `id` marks.
pub(in crate::app) fn marked(on: Surfaces, id: u64, key: &str, now: Instant) -> Look<Outline> {
    in_pane(on, id, |pane| editor::marked(&pane.term.lock().term, key, now))
}

/// What the Git panel tells of the lines of `anchor`, in pixels.
fn in_git(on: Surfaces, anchor: &diff::Anchor) -> Look<Outline> {
    let Some(git) = on.git else {
        return Look::Away;
    };
    if has_left(git, anchor) {
        return Look::Gone;
    }
    let shown = git.shown();
    match diff::look(shown.as_deref(), anchor) {
        Look::Shown(rows) => shown.and_then(|shown| in_panel(shown.rows, &rows)).map_or(Look::Away, Look::Shown),
        Look::Away => Look::Away,
        Look::Changing => Look::Changing,
        Look::Gone => Look::Gone,
    }
}

/// Whether the file of `anchor` is known to be in no such diff any more.
fn has_left(git: InWindow, anchor: &diff::Anchor) -> bool {
    git.has_left(anchor.root(), anchor.of(), anchor.path())
}

/// Lines of the diff that shows in `area`: the text of each piece, and the
/// room of its row, which is half of it where two are side by side.
pub(in crate::app) fn in_panel(area: Rect, rows: &[(Rect, Rect)]) -> Option<Outline> {
    let (left, right) = rows.iter().fold((f32::MAX, f32::MIN), |(left, right), (_, row)| (left.min(row.x), right.max(row.x + row.w)));
    let pane = Rect::new(left, area.y, right - left, area.h);
    (!rows.is_empty()).then(|| Outline { slot: None, rows: rows.iter().map(|(text, _)| *text).collect(), pane, on: Layer::Git })
}

/// The page in pane `id`, if there is one.
fn page_in(on: Surfaces<'_>, id: u64) -> Option<web::Page<'_>> {
    on.panes.get(&id)?.web.as_ref().map(|web| web.for_pilot(id))
}

/// An element of the page in pane `id`, where that says it is.
fn on_page(id: u64, (rows, pane): web::Placed) -> Outline {
    Outline { slot: None, rows, pane, on: Layer::Page(id) }
}

/// Whether the text of the terminal in `pane` is what the pane shows.
fn shows_text(pane: &Pane) -> bool {
    pane.web.is_none() && pane.preview.is_none()
}

/// The cell of `term`, which `pane` shows, at `pos` in pixels. As
/// `Pane::grid_point`, but with the terminal held from here to the pick: no
/// output comes between them and moves the lines.
fn point_in(pane: &Pane, term: &nyx_vt::Terminal, metrics: CellMetrics, (x, y): (f32, f32)) -> Point {
    let (col, row, _) = pane.mouse_cell(metrics, x, y);
    let (col, row) = (col.min(term.cols().saturating_sub(1)), row.min(term.lines().saturating_sub(1)));
    Point::new(row as i32 - term.display_offset() as i32, col)
}

/// `spans` of the terminal in `pane`, which `area` shows.
fn outline(pane: &Pane, area: Rect, m: CellMetrics, spans: &[Span]) -> Option<Outline> {
    let cells = |s: &Span| {
        Rect::new(pane.rect.x + s.from as f32 * m.cell_w, pane.rect.y + s.row as f32 * m.cell_h, (s.to + 1 - s.from) as f32 * m.cell_w, m.cell_h)
    };
    (!spans.is_empty()).then(|| Outline { slot: None, rows: spans.iter().map(cells).collect(), pane: area, on: Layer::Panes })
}

#[cfg(test)]
pub(in crate::app) mod tests;
