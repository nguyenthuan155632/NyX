//! The panes that the app has open, and the screen the Mac sent last of each.
//!
//! The Mac sends what changed, and this puts it together, so that the app only
//! sees whole screens. All of it goes by the order in which things came, so
//! only the thread that reads from the Mac puts something in.

use std::collections::HashMap;

use serde::Deserialize;

use crate::delta::News;
use crate::term::TermScreen;
use crate::wire::Reply;

#[derive(Default)]
pub(crate) struct Held {
    /// Without a screen until the first one came.
    panes: HashMap<u64, Option<TermScreen>>,
    /// The requests for a whole screen that have no reply yet, and of which
    /// pane.
    asked: HashMap<u64, Asked>,
}

struct Asked {
    pane: u64,
    /// Nobody waits for the reply: a delta did not follow what is here.
    alone: bool,
}

/// What came of something the Mac sent.
#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    /// The pane shows this now.
    Shows(TermScreen),
    /// The whole screen has to be asked for.
    Lost,
    /// There is no more of the pane, and why. Nobody else says so.
    Failed(String),
    Nothing,
}

impl Held {
    /// The app opens `pane` with the request `id`.
    pub(crate) fn open(&mut self, id: u64, pane: u64) {
        self.panes.entry(pane).or_default();
        self.asked.insert(id, Asked { pane, alone: false });
    }

    /// The whole screen of `pane` is asked for with the request `id`, on
    /// nobody's account.
    pub(crate) fn ask(&mut self, id: u64, pane: u64) {
        self.asked.insert(id, Asked { pane, alone: true });
    }

    /// The request `id` was not sent, so there is no reply to it.
    pub(crate) fn unsent(&mut self, id: u64) {
        if let Some(asked) = self.asked.remove(&id) {
            self.forget_empty(asked.pane);
        }
    }

    /// The pane is open no more, and what still comes of it is passed over.
    /// Whether it was.
    pub(crate) fn close(&mut self, pane: u64) -> bool {
        self.panes.remove(&pane).is_some()
    }

    /// The Mac says that `pane` is over. Whether that is so for the app: when
    /// a screen of it is asked for, the reply comes later and says what is.
    pub(crate) fn over(&mut self, pane: u64) -> bool {
        !self.is_asked(pane) && self.close(pane)
    }

    fn is_asked(&self, pane: u64) -> bool {
        self.asked.values().any(|asked| asked.pane == pane)
    }

    /// One that could not be opened is not open.
    fn forget_empty(&mut self, pane: u64) {
        if self.panes.get(&pane).is_some_and(Option::is_none) && !self.is_asked(pane) {
            self.panes.remove(&pane);
        }
    }

    /// The reply to the request `id` came. The pane it opened, if it was for
    /// that, and what came of it.
    pub(crate) fn reply(&mut self, id: u64, reply: &Reply) -> Option<(u64, Outcome)> {
        let Asked { pane, alone } = self.asked.remove(&id)?;
        // Closed in the meantime.
        let held = self.panes.get_mut(&pane)?;
        let screen = match (&reply.result, &reply.error) {
            (Some(result), _) if reply.ok => TermScreen::deserialize(result).map_err(|error| format!("the Mac sent a screen this app does not understand: {error}")),
            (_, Some(error)) => Err(error.clone()),
            _ => Err("the Mac sent no screen".into()),
        };
        let outcome = match screen {
            Ok(screen) => {
                *held = Some(screen.clone());
                Outcome::Shows(screen)
            }
            // It is not open, unless it was asked for again since. Whoever
            // waits for the reply is told by that.
            Err(error) => {
                *held = None;
                self.forget_empty(pane);
                if alone { Outcome::Failed(error) } else { Outcome::Nothing }
            }
        };
        Some((pane, outcome))
    }

    /// The Mac sent `news` of `pane`.
    pub(crate) fn news(&mut self, pane: u64, news: News) -> Outcome {
        let Some(held) = self.panes.get_mut(&pane) else { return Outcome::Nothing };
        match (news, held) {
            (News::Screen(screen), held) => {
                *held = Some(screen.clone());
                return Outcome::Shows(screen);
            }
            (News::Delta(delta), Some(screen)) => {
                if delta.apply(screen) {
                    return Outcome::Shows(screen.clone());
                }
            }
            (News::Delta(_), None) => {}
        }
        // Once is enough: what comes before the reply does not follow either.
        if self.is_asked(pane) { Outcome::Nothing } else { Outcome::Lost }
    }
}
