//! The panes that one phone has open, and what each still has to be sent.
//!
//! Of every pane there is the screen that was sent last and, at most, the one
//! to send next. What changed is told only as it is sent, from the one to the
//! other. So a phone that falls behind has no line of deltas waiting: it skips
//! what it had no time for, and what it gets follows what it has.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::delta::news;
use crate::term::{TermScreen, TermStatus};
use crate::wire::FromMac;

#[derive(Default)]
pub(crate) struct Views {
    /// The one whose turn it is comes first.
    open: VecDeque<View>,
}

struct View {
    pane: u64,
    /// The revision of the screen it began with, which no other view has. A
    /// word for one that was closed says nothing to the next of the same pane.
    number: u64,
    sent: Arc<TermScreen>,
    next: Option<Arc<TermScreen>>,
    /// Why it ends, once `next` is sent.
    end: Option<TermStatus>,
}

/// Something to send.
pub(crate) enum Due {
    Screen { pane: u64, from: Arc<TermScreen>, to: Arc<TermScreen> },
    End { pane: u64, status: TermStatus },
}

impl Views {
    pub(crate) fn len(&self) -> usize {
        self.open.len()
    }

    pub(crate) fn has(&self, pane: u64) -> bool {
        self.open.iter().any(|view| view.pane == pane)
    }

    /// The phone is sent `screen` of `pane` now, in place of what it had.
    pub(crate) fn begin(&mut self, pane: u64, screen: Arc<TermScreen>) {
        self.close(pane);
        self.open.push_back(View { pane, number: screen.revision, sent: screen, next: None, end: None });
    }

    pub(crate) fn close(&mut self, pane: u64) {
        self.open.retain(|view| view.pane != pane);
    }

    pub(crate) fn clear(&mut self) {
        self.open.clear();
    }

    fn view(&mut self, number: u64) -> Option<&mut View> {
        self.open.iter_mut().find(|view| view.number == number)
    }

    /// Show `screen` in the view `number`, in place of one that still waits.
    /// Nothing is sent when the phone has the same already.
    pub(crate) fn show(&mut self, number: u64, screen: &Arc<TermScreen>) {
        if let Some(view) = self.view(number) {
            view.next = (!view.sent.looks_like(screen)).then(|| screen.clone());
        }
    }

    /// End the view `number`, after what it still has to show.
    pub(crate) fn end(&mut self, number: u64, status: TermStatus) {
        if let Some(view) = self.view(number) {
            view.end = Some(status);
        }
    }

    /// What to send next. It counts as sent.
    pub(crate) fn next(&mut self) -> Option<Due> {
        let turn = self.open.iter().position(|view| view.next.is_some() || view.end.is_some())?;
        let mut view = self.open.remove(turn)?;
        let pane = view.pane;
        if let Some(to) = view.next.take() {
            let from = std::mem::replace(&mut view.sent, to.clone());
            self.open.push_back(view);
            return Some(Due::Screen { pane, from, to });
        }
        view.end.map(|status| Due::End { pane, status })
    }
}

impl Due {
    pub(crate) fn message(self) -> FromMac {
        match self {
            Due::Screen { pane, from, to } => FromMac::Term { pane, news: news(&from, &to) },
            Due::End { pane, status } => FromMac::TermStatus { pane, status },
        }
    }
}
