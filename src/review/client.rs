//! The NyX that `nyx review` talks to, and the exit status that says how it
//! went: an agent acts on that number, so each has one meaning.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::PathBuf;

use nyx_review::wire::{self, Page, Request};
use nyx_review::{Pane, Review, ReviewId};
use serde::de::DeserializeOwned;

use crate::instance;

/// Why a command did not do what it says. Its number is the exit status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Git, or a file.
    Failed = 1,
    /// The command or its JSON.
    Invalid = 2,
    /// No NyX to talk to.
    Unreachable = 3,
    /// NyX said no.
    Refused = 4,
}

pub type Outcome<T> = Result<T, (Status, String)>;

pub fn failed(why: impl ToString) -> (Status, String) {
    (Status::Failed, why.to_string())
}

pub fn invalid(why: impl ToString) -> (Status, String) {
    (Status::Invalid, why.to_string())
}

/// The NyX whose pane this runs in.
pub struct Client {
    pane: Pane,
    socket: PathBuf,
}

impl Client {
    pub fn new(env: impl Fn(&str) -> Option<OsString>) -> Outcome<Client> {
        let pane = env("NYX_PANE").and_then(|p| Pane::parse(p.to_str()?));
        match (pane, env("NYX_SOCKET")) {
            (Some(pane), Some(socket)) => Ok(Client { pane, socket: socket.into() }),
            _ => Err((Status::Unreachable, "run it in a NyX pane".into())),
        }
    }

    pub fn ask<T: DeserializeOwned>(&self, request: &Request) -> Outcome<T> {
        let bytes = wire::encode(self.pane, request).map_err(invalid)?;
        let gone = |why: &str| (Status::Unreachable, why.to_string());
        match instance::ask(&self.socket, &bytes) {
            // Another app has the socket now: this shell outlived its own.
            Ok(answer) if answer.is_empty() => Err(gone("the NyX this shell was started in is no longer running")),
            Ok(answer) => wire::answer(&answer).map_err(|why| gone(&why)),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Err(gone(instance::BUSY)),
            // Only a reason the app gave has this kind.
            Err(e) if e.kind() == ErrorKind::Other => {
                let why = e.to_string();
                let status = if [instance::BUSY, instance::QUITTING].contains(&why.as_str()) { Status::Unreachable } else { Status::Refused };
                Err((status, why))
            }
            Err(e) => Err(gone(&e.to_string())),
        }
    }

    /// All of a review, page after page.
    pub fn read(&self, review: &ReviewId) -> Outcome<Review> {
        let mut all: Page = self.ask(&Request::Read { review: review.clone(), from: 0 })?;
        while let Some(from) = all.next {
            let page: Page = self.ask(&Request::Read { review: review.clone(), from })?;
            // Never the same page again, whatever is answered.
            all.next = page.next.filter(|&next| next > from);
            all.findings.extend(page.findings);
        }
        Ok(Review::new(all.review, all.findings))
    }
}
