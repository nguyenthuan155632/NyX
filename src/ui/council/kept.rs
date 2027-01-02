//! What was laid out is kept until something it was made from changes: a frame
//! in which nothing changed lays out nothing.

use std::cell::RefCell;
use std::rc::Rc;

use super::act::CouncilAct;
use super::view::{Area, CouncilView, Scrolled};
use super::wrap::Wraps;
use crate::scene::{Prim, Rect};

/// A layout of the surface, from its top left.
#[derive(Debug, Default)]
pub struct Sheets {
    pub prims: Vec<Prim>,
    pub hits: Vec<(Rect, usize)>,
    pub acts: Vec<CouncilAct>,
    pub caret: Option<Rect>,
    pub areas: Vec<(Area, Rect, f32)>,
}

/// What a layout was made from, beside the contents, which `revision` is of.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    revision: u64,
    size: (f32, f32),
    scale: f32,
    form: super::view::Form,
    lying: bool,
    light: bool,
    motion: (Option<(usize, f32)>, f32),
    scrolled: Scrolled,
}

#[derive(Debug, Default)]
struct Inner {
    last: Option<(Key, Rc<Sheets>)>,
    wraps: Wraps,
    made: u64,
}

/// Goes along from one view to the next, so that the broken lines are kept as
/// well.
#[derive(Clone, Debug, Default)]
pub struct Kept(Rc<RefCell<Inner>>);

impl Kept {
    /// The layout of `view`, made by `make` if there is none yet.
    pub fn sheets(&self, view: &CouncilView, scale: f32, make: impl FnOnce(&mut Wraps) -> Sheets) -> Rc<Sheets> {
        let key = Key {
            revision: view.revision,
            size: (view.at.w, view.at.h),
            scale,
            form: view.form,
            lying: view.lying,
            light: view.light,
            motion: (view.motion.meets, view.motion.reveal),
            scrolled: view.scrolled,
        };
        let mut inner = self.0.borrow_mut();
        if let Some((_, sheets)) = inner.last.as_ref().filter(|(k, _)| *k == key) {
            return sheets.clone();
        }
        inner.wraps.turn();
        let sheets = Rc::new(make(&mut inner.wraps));
        inner.made += 1;
        inner.last = Some((key, sheets.clone()));
        sheets
    }

    /// How often something was laid out.
    pub fn made(&self) -> u64 {
        self.0.borrow().made
    }

    /// The last layout, if it is of this revision.
    fn of(&self, revision: u64) -> Option<Rc<Sheets>> {
        self.0.borrow().last.as_ref().filter(|(k, _)| k.revision == revision).map(|(_, s)| s.clone())
    }
}

impl CouncilView {
    /// The act of a click. None when the contents changed since the click was
    /// aimed: what was under the pointer may be something else now.
    pub fn act_of(&self, hit: super::CouncilHit) -> Option<CouncilAct> {
        match hit {
            super::CouncilHit::Chip => Some(CouncilAct::Cycle),
            super::CouncilHit::Seam => Some(CouncilAct::Peek),
            super::CouncilHit::Edge | super::CouncilHit::Surface => None,
            super::CouncilHit::Button { revision, n } if revision == self.revision => self.kept.of(revision)?.acts.get(n as usize).cloned(),
            super::CouncilHit::Button { .. } => None,
        }
    }

    /// The part that scrolls at this point of the window, and how far it can,
    /// in points.
    pub fn area_at(&self, x: f32, y: f32) -> Option<(Area, f32)> {
        let sheets = self.kept.of(self.revision)?;
        let at = |r: &Rect| r.contains(x - self.at.x, y - self.at.y);
        sheets.areas.iter().rev().find(|(_, r, _)| at(r)).map(|(area, _, most)| (*area, *most))
    }

    /// If all of this act's button was in view in the last layout: a key that
    /// approves something works only then.
    pub fn shows(&self, act: &CouncilAct) -> bool {
        self.kept.of(self.revision).is_some_and(|s| s.acts.iter().position(|a| a == act).is_some_and(|n| s.hits.iter().any(|(_, h)| *h == n)))
    }
}
