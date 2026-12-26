//! The mark on the place of a finding that the person has before them: the
//! one an agent makes at a target of Pilot, with the name of the reviewer and
//! the title of the finding. It is there with Pilot closed too, and takes
//! nothing from a draft: it has no letter, and its words keep off what is
//! pinned and off what an agent says there.

use super::*;
use super::ghost::Says;
use crate::gitpanel::findings::{At, Lit};
use crate::ui::statusbar::agent_color;

/// A finding whose place is in view.
#[derive(Clone, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub struct Found {
    pub at: At,
    /// The reviewer.
    pub who: String,
    pub words: String,
    /// As in `Outline`.
    pub rows: Vec<Rect>,
    pub pane: Rect,
    pub on: Layer,
}

impl Found {
    /// The mark in the diff of a finding's page, while its lines are in view.
    pub fn on_page(lit: &Lit) -> Option<Found> {
        let Outline { rows, pane, on, .. } = Outline::in_panel(lit.area, &lit.rows)?;
        Some(Found { at: lit.at.clone(), who: lit.who.clone(), words: lit.words.clone(), rows, pane, on })
    }
}

/// The colour of a reviewer: one that has the name of an agent has its own.
fn tint(who: &str) -> Rgba {
    let first = who.split(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()).unwrap_or_default();
    agent_color(&first.to_lowercase())
}

/// Draws `found` when it is on `layer`, after what Pilot has there: `tags` are
/// the words of its agent. Where `clear` refuses them its own are left out.
pub(in crate::ui) fn mark(ui: &mut Ui, found: &Found, pilot: Option<&PilotView>, layer: Layer, tags: &[Rect], clear: &dyn Fn(Rect) -> bool) {
    if found.on != layer {
        return;
    }
    let says = Says { name: &found.who, tint: tint(&found.who), words: &found.words, rows: &found.rows, pane: found.pane };
    let mut targets = found.rows.clone();
    targets.extend(pilot.into_iter().flat_map(|v| &v.outlines).flat_map(|o| &o.rows).copied());
    ghost::one(ui, &says, &targets, tags, layer, clear);
}

#[cfg(test)]
mod tests;
