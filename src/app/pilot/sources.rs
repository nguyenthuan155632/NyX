//! What Pilot points into, for the adapters in `crate::pilot` that know the
//! rules of each kind of source. All that is asked of a source is asked here,
//! by the four functions below: what is under the pointer (`over`), to take
//! it (`pick`), where it is now (`look`) and to let go of it (`forget`). The
//! first two know the place the pointer is over, the others the source of the
//! target. A new kind has an arm in each of them, and its rules in a module
//! of its own; what it looks at is one more field of `Surfaces`.

use super::*;
use crate::pilot::terminal::{self, Span};

/// What a window has that can be pointed at, and what is behind it.
#[derive(Clone, Copy)]
pub(in crate::app) struct Surfaces<'a> {
    /// The panes of all windows: a target stays when its tab is moved.
    pub(in crate::app) panes: &'a HashMap<u64, Pane>,
    /// Where those are that the window shows.
    pub(in crate::app) rects: &'a [(u64, Rect)],
    pub(in crate::app) metrics: CellMetrics,
}

impl Surfaces<'_> {
    /// Where `place` shows, while it does: nothing is drawn outside of it.
    fn area(&self, place: Place) -> Option<Rect> {
        match place {
            Place::Pane(id) => self.rects.iter().find(|(at, _)| *at == id).map(|(_, rect)| *rect),
        }
    }
}

impl Win {
    pub(in crate::app) fn surfaces<'a>(&'a self, panes: &'a HashMap<u64, Pane>) -> Surfaces<'a> {
        Surfaces { panes, rects: &self.rects, metrics: self.metrics }
    }

    /// Its draft, and what that points into.
    pub(in crate::app) fn pointing<'a>(&'a mut self, panes: &'a HashMap<u64, Pane>) -> Option<(&'a mut Pilot, Surfaces<'a>)> {
        Some((self.pilot.as_mut()?, Surfaces { panes, rects: &self.rects, metrics: self.metrics }))
    }
}

/// What a click at `pos` in `place` would pick, unless it is picked already.
pub(in crate::app) fn over(pilot: &Pilot, on: Surfaces, place: Place, pos: (f32, f32)) -> Option<Outline> {
    let area = on.area(place)?;
    match place {
        Place::Pane(id) => {
            let pane = on.panes.get(&id).filter(|p| shows_text(p))?;
            let guard = pane.term.lock();
            let found = terminal::find(&guard.term, point_in(pane, &guard.term, on.metrics, pos))?;
            if pilot.pointed().any(|t| terminal::is_on(&guard.term, id, t, &found)) {
                return None;
            }
            outline(pane, area, on.metrics, &terminal::shown(&guard.term, &found))
        }
    }
}

/// Picks what is at `pos` in `place`.
pub(in crate::app) fn pick(pilot: &mut Pilot, on: Surfaces, place: Place, pos: (f32, f32)) -> Picked {
    match place {
        Place::Pane(id) => {
            let Some(pane) = on.panes.get(&id).filter(|p| shows_text(p)) else {
                return Picked::Nothing;
            };
            let mut guard = pane.term.lock();
            let at = point_in(pane, &guard.term, on.metrics, pos);
            pilot.pick(id, &mut guard.term, at)
        }
    }
}

/// Where `target` is at `now`. It is `Away` too while the window does not
/// show what it is in.
pub(in crate::app) fn look(on: Surfaces, target: &Target, now: Instant) -> Look<Outline> {
    match &target.source {
        Source::Terminal(anchor) => in_pane(on, anchor.pane, |pane| terminal::look_at(&pane.term.lock().term, anchor, now)),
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
    (!spans.is_empty()).then(|| Outline { slot: None, rows: spans.iter().map(cells).collect(), pane: area })
}
