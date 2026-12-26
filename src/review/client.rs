//! The NyX that `nyx review` talks to, and the exit status that says how it
//! went: an agent acts on that number, so each has one meaning.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::PathBuf;

use nyx_review::wire::{self, Page, Request};
use nyx_review::{Pane, Review, ReviewId, Token};
use serde::de::DeserializeOwned;

use crate::instance;

/// Why a command did not do what it says. Its number is the exit status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Git, GitHub's `gh`, or a file.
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

    /// The message with `request`, or that it is too long to send.
    fn message(&self, request: &Request) -> Outcome<Vec<u8>> {
        wire::encode(self.pane, instance::uptime(), request).map_err(invalid)
    }

    /// Whether `request` could be sent.
    pub fn fits(&self, request: &Request) -> Outcome<()> {
        self.message(request).map(drop)
    }

    pub fn ask<T: DeserializeOwned>(&self, request: &Request) -> Outcome<T> {
        let bytes = self.message(request)?;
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

    /// All of a review, and which of its reviewers has `token`: the first
    /// without one.
    pub fn read(&self, review: &ReviewId, token: Option<&Token>) -> Outcome<(Review, usize)> {
        let mut attempts = 0;
        let (all, you) = pages(|from| {
            let page: Page = self.ask(&Request::Read { review: review.clone(), token: token.cloned(), from })?;
            attempts = page.review.attempts;
            Ok(page)
        })?;
        let tried = if attempts > 0 { super::browser::attempts(self, review)? } else { Vec::new() };
        Ok((all.with(tried), you))
    }
}

/// The review that `page` gives page after page, each from the number of a
/// finding on.
fn pages(mut page: impl FnMut(usize) -> Outcome<Page>) -> Outcome<(Review, usize)> {
    let mut all = page(0)?;
    while let Some(from) = all.next {
        let more = page(from)?;
        // Never the same page again, whatever is answered.
        all.next = more.next.filter(|&next| next > from);
        all.findings.extend(more.findings);
        // Who came in meanwhile can have found something on this page.
        all.review = more.review;
    }
    Ok((Review::new(all.review, all.findings), all.you))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_review::{Comparison, Finding, Item, NewReview, Origin, Service, Snapshot};

    #[test]
    fn who_comes_in_between_two_pages_is_among_the_reviewers() {
        let me = Pane { pid: 1, pane: 2 };
        let mut service = Service::default();
        let mut ask = |request: Request| service.handle(me, request).answer.unwrap();
        let new = NewReview { root: "/work".into(), title: "Shop".into(), agent: None, comparison: Comparison::Working, snapshot: Snapshot::default(), origin: Origin::Agent };
        ask(Request::Start { new });
        let review = ReviewId::parse("r_1").unwrap();
        let finding = |id: &str| -> Finding {
            let json = serde_json::json!({
                "version": 1, "id": id, "sequence": 1, "severity": "low", "category": "correctness", "confidence": "likely",
                "title": "A", "impact": "B", "evidence": "e".repeat(16 << 10),
            });
            Finding::parse(json.to_string().as_bytes()).unwrap()
        };
        for i in 0..20 {
            ask(Request::Add { review: review.clone(), token: None, finding: finding(&format!("f{i}")), bindings: Vec::new() });
        }
        let mut asked = 0;
        let (all, you) = pages(|from| {
            asked += 1;
            if asked == 2 {
                let joined: wire::Joined = wire::answer(&ask(Request::Contributor { review: review.clone(), name: "perf".into(), role: None })).unwrap();
                ask(Request::Add { review: review.clone(), token: Some(joined.token), finding: finding("late"), bindings: Vec::new() });
            }
            Ok(wire::answer(&ask(Request::Read { review: review.clone(), token: None, from })).unwrap())
        })
        .unwrap();
        assert!(asked > 1);
        let last: &Item = all.items.last().unwrap();
        assert_eq!((you, all.items.len(), all.reviewers.len(), all.reference(last).as_str()), (0, 21, 2, "perf/late"));
    }
}
