//! The one thread that looks at the terminals: for a pane that changed and
//! that a phone has open, it asks the host for the screen, and leaves that for
//! each phone. What is new to a phone is found out on that phone's own thread.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use super::shared::Shared;
use super::terminal::TermGone;
use super::terms::{Job, Viewer};
use crate::limits::MAX_MESSAGE;
use crate::term::{TermLine, TermScreen, TermStatus};
use crate::term_picture::{self, TermPicture};
use crate::wire;

pub(crate) fn run(shared: &Shared) {
    loop {
        match shared.terms.next(shared.timing.frame) {
            Job::Look { pane, viewers } => {
                if let Err(gone) = look(shared, pane, &viewers) {
                    shared.terms.drop_viewers(pane, &viewers);
                    end(&viewers, &gone.into());
                }
            }
            Job::End { pane, viewers, status, changed } => {
                // What it said last is worth seeing. That it may be too late
                // for it is no news.
                if changed {
                    let _ = look(shared, pane, &viewers);
                }
                end(&viewers, &status);
            }
            Job::Stop => return,
        }
    }
}

/// Ask the host once, and show `viewers` what it says.
fn look(shared: &Shared, pane: u64, viewers: &[Viewer]) -> Result<(), TermGone> {
    // This thread is there for all panes and phones, so it outlives a bug of
    // the app that one of them has found.
    let screen = catch_unwind(AssertUnwindSafe(|| screen(shared, pane))).unwrap_or_else(|_| Err(TermGone::Failed("NyX could not read the pane".into())))?;
    viewers.iter().for_each(|viewer| viewer.outbox.show_term(viewer.number, &screen));
    Ok(())
}

fn end(viewers: &[Viewer], status: &TermStatus) {
    viewers.iter().for_each(|viewer| viewer.outbox.end_term(viewer.number, status.clone()));
}

/// The screen of `pane` now, as it is sent.
pub(crate) fn screen(shared: &Shared, pane: u64) -> Result<Arc<TermScreen>, TermGone> {
    let screen = shared.host.term_screen(pane)?.tidy();
    if !fits(&screen.lines, &screen.pictures, &screen) {
        return Err(TermGone::Failed("the screen of this pane is too large to send".into()));
    }
    Ok(Arc::new(TermScreen { revision: shared.terms.revision(), ..screen }))
}

/// Whether `message`, in which are `lines` and `pictures`, can be sent in one piece, with
/// some room for what is around it. It is written out only when it is so long
/// that it may not.
pub(crate) fn fits(lines: &[TermLine], pictures: &[TermPicture], message: &impl serde::Serialize) -> bool {
    /// More than a run has beside its text, and than a line has beside its
    /// runs, also in a delta.
    const RUN: usize = 220;
    const LINE: usize = 64;
    /// The most that a byte of text is written as.
    const ESCAPED: usize = 6;
    const AROUND: usize = 1024;
    let most = MAX_MESSAGE - AROUND;
    let around = AROUND + LINE * lines.len() + term_picture::weight(pictures);
    let text: usize = lines.iter().flat_map(|line| &line.runs).map(|run| RUN + ESCAPED * run.text.len()).sum();
    around + text <= most || around + wire::bytes(message).len() <= most
}
