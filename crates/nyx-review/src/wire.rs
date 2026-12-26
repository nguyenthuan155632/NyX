//! What `nyx review` and NyX say to each other, over the socket every `nyx`
//! command uses.
//!
//! A message is the line `nyx 1 review <pane> sent=<ms>`, with the pane's
//! `NYX_PANE` and the time it was sent, then a JSON object whose `op` says
//! what it is: a [`Request`]. The time is the one since the Mac started, the
//! same in every process: whoever sent it waits only so long, and what they
//! were told failed must not be done after all. The answer is
//! JSON too ([`Started`], [`Header`], [`Joined`], [`Added`], [`Said`],
//! [`Page`], [`Kept`], [`Tried`], [`Attempts`], [`Finished`], [`Dismissed`]), or why it was refused. A pane is
//! what a message says it is from: that keeps two agents from mixing up their
//! reviews, not a hostile program out. A contributor is told by its token
//! instead, from whichever pane. What only the person does, such as saying
//! where moved lines are now or that a finding is none, has no message.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;

use crate::anchor::Binding;
use crate::attempt::Attempt;
use crate::finding::Finding;
use crate::item::Item;
use crate::limits::{MAX_DOCUMENT, MAX_MESSAGE};
use crate::review::{Header, Pane, ReviewId};
use crate::reviewer::Token;
use crate::standing::Status;
use crate::store::{NewReview, Published};

/// How a message starts.
pub const HEADER: &str = "nyx 1 review ";

/// A request, and the pane it is from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub pane: Pane,
    /// When it was sent, on the clock of the module's words. Without it, it is
    /// as if it was sent when it was read.
    pub sent: Option<Duration>,
    pub request: Request,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Request {
    /// Answered with [`Started`].
    Start { new: NewReview },
    /// What the review is, to bind locations as it says. Answered with
    /// [`Header`].
    Describe { review: ReviewId },
    /// Let another reviewer in. Answered with [`Joined`].
    Contributor {
        review: ReviewId,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role: Option<String>,
    },
    /// Answered with [`Added`]. `token` is a contributor's.
    Add {
        review: ReviewId,
        #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
        token: Option<Token>,
        finding: Finding,
        bindings: Vec<Binding>,
    },
    /// A finding of a file, with all that was said of it. Only for a review
    /// that is imported. Answered with [`Added`].
    Import { review: ReviewId, item: Box<Item> },
    /// Say how a finding stands. Answered with [`Said`].
    Status {
        review: ReviewId,
        #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
        token: Option<Token>,
        /// Its id, or `NAME/ID` for one of the contributor `NAME`.
        finding: String,
        status: Status,
        /// Whom it is assigned to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Say what came of looking at a finding again. Answered with [`Said`].
    Verify {
        review: ReviewId,
        #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
        token: Option<Token>,
        finding: String,
        passed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Which review has the attempts of this suite, or of this run when it has
    /// none, and is one this pane can add to. Answered with [`Kept`].
    Kept {
        /// The top folder of the repository.
        root: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        suite: Option<String>,
        run: String,
    },
    /// Keep an attempt of a run of browser tests. Answered with [`Tried`].
    Attempt { review: ReviewId, attempt: Box<Attempt> },
    /// Its attempts from number `from` on. Answered with [`Attempts`].
    Attempts { review: ReviewId, from: usize },
    /// Say whether a finding is gone on `build` by its attempts alone.
    /// Answered with [`Said`], or refused with why they do not say.
    Prove {
        review: ReviewId,
        #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
        token: Option<Token>,
        finding: String,
        build: String,
    },
    /// Its findings from number `from` on, as many as fit an answer. Answered
    /// with [`Page`]. `token` only says who asks: anybody may read.
    Read {
        review: ReviewId,
        #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
        token: Option<Token>,
        from: usize,
    },
    /// Answered with [`Finished`].
    Finish { review: ReviewId },
    /// Forget it and all that is in it. Answered with [`Dismissed`].
    Dismiss { review: ReviewId },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    pub review: ReviewId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    pub result: Published,
}

/// The answer that has a token: the only one, and only once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Joined {
    pub review: ReviewId,
    pub name: String,
    pub token: Token,
}

/// How a finding stands after somebody said so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    /// As [`Review::reference`](crate::Review::reference) has it.
    pub finding: String,
    pub status: Status,
    /// `unverified`, `verified` or `failed`.
    pub verification: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub review: Header,
    /// Which of its reviewers asked: the contributor whose token came with the
    /// request, or else the first.
    pub you: usize,
    pub findings: Vec<Item>,
    /// Where the next page starts; none after the last one.
    pub next: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub review: Option<ReviewId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tried {
    pub result: Published,
    /// The findings that were taken for gone, and failed again in it.
    pub undone: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempts {
    pub attempts: Vec<Attempt>,
    /// As in [`Page`].
    pub next: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finished {
    pub findings: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dismissed {
    pub review: ReviewId,
}

/// The message with `request` from `pane`, `sent` now. An error when it is
/// longer than NyX takes.
pub fn encode(pane: Pane, sent: Duration, request: &Request) -> Result<Vec<u8>, String> {
    let mut out = format!("{HEADER}{pane} sent={}\n", sent.as_millis()).into_bytes();
    serde_json::to_writer(&mut out, request).map_err(|e| e.to_string())?;
    if out.len() > MAX_MESSAGE {
        return Err(format!(
            "with the text of its locations the finding has {} bytes to send; at most {MAX_MESSAGE} are taken, and at most {MAX_DOCUMENT} of the finding itself",
            out.len()
        ));
    }
    Ok(out)
}

/// The message in `bytes`, header included.
pub fn decode(bytes: &[u8]) -> Result<Message, String> {
    let newline = bytes.iter().position(|&b| b == b'\n').ok_or("no request line")?;
    let line = bytes.get(HEADER.len()..newline).and_then(|b| std::str::from_utf8(b).ok()).ok_or("bad pane")?;
    let (pane, field) = line.split_once(' ').map_or((line, None), |(pane, field)| (pane, Some(field)));
    let pane = Pane::parse(pane).ok_or("bad pane")?;
    let sent = field.map(|f| f.strip_prefix("sent=").ok_or("bad request line").and_then(|ms| time(ms).ok_or("bad time"))).transpose()?;
    let request = serde_json::from_slice(&bytes[newline + 1..]).map_err(|e| format!("bad review request: {e}"))?;
    Ok(Message { pane, sent, request })
}

fn time(ms: &str) -> Option<Duration> {
    let digits = ms.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| ms.parse().ok()).flatten().map(Duration::from_millis)
}

/// The answer in `text`.
pub fn answer<T: DeserializeOwned>(text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|e| format!("NyX answered something else: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attempt::{Outcome, tests::attempt};
    use crate::store::tests::{ME, finding, new};

    const SENT: Duration = Duration::from_millis(86_400_123);

    #[test]
    fn messages_are_read_as_they_were_written() {
        let review = ReviewId::parse("r_3").unwrap();
        let (f, bindings) = finding("a", 1, "Zwölf \"quoted\"\\");
        let requests = [
            Request::Start { new: new() },
            Request::Describe { review: review.clone() },
            Request::Contributor { review: review.clone(), name: "perf".into(), role: Some("speed".into()) },
            Request::Add { review: review.clone(), token: None, finding: f.clone(), bindings: bindings.clone() },
            Request::Add { review: review.clone(), token: Some(Token::given("c_1")), finding: f.clone(), bindings: bindings.clone() },
            Request::Import { review: review.clone(), item: Item::new(f, bindings, 1).into() },
            Request::Status { review: review.clone(), token: None, finding: "perf/a".into(), status: Status::Assigned, to: Some("Kim".into()), note: None },
            Request::Verify { review: review.clone(), token: Some(Token::given("c_1")), finding: "a".into(), passed: false, note: Some("still".into()) },
            Request::Kept { root: "/work/shop".into(), suite: Some("shop-demo".into()), run: "run_1.ab".into() },
            Request::Attempt { review: review.clone(), attempt: attempt(("run_1.ab", 5), "checkout", 1, "shop-1", Outcome::Failed, &[("single-order", false)]).into() },
            Request::Attempts { review: review.clone(), from: 3 },
            Request::Prove { review: review.clone(), token: None, finding: "checkout.single-order".into(), build: "shop-2".into() },
            Request::Read { review: review.clone(), token: None, from: 20 },
            Request::Read { review: review.clone(), token: Some(Token::given("c_1")), from: 0 },
            Request::Finish { review: review.clone() },
            Request::Dismiss { review },
        ];
        for request in requests {
            let bytes = encode(ME, SENT, &request).unwrap();
            assert!(bytes.starts_with(b"nyx 1 review 7:1 sent=86400123\n{\"op\":\""));
            assert_eq!(decode(&bytes), Ok(Message { pane: ME, sent: Some(SENT), request }));
        }
        let finish = Request::Finish { review: ReviewId::parse("r_1").unwrap() };
        assert_eq!(decode(b"nyx 1 review 7:1\n{\"op\":\"finish\",\"review\":\"r_1\"}"), Ok(Message { pane: ME, sent: None, request: finish }));
    }

    #[test]
    fn a_token_goes_as_the_command_has_it() {
        let request = Request::Verify { review: ReviewId::parse("r_1").unwrap(), token: Some(Token::given("c_1")), finding: "a".into(), passed: true, note: None };
        assert_eq!(serde_json::to_string(&request).unwrap(), r#"{"op":"verify","review":"r_1","as":"c_1","finding":"a","passed":true}"#);
        assert!(!format!("{request:?}").contains("c_1"));
    }

    #[test]
    fn anything_else_is_refused() {
        for (bytes, want) in [
            (&b"nyx 1 review 7:1"[..], "no request line"),
            (b"nyx 1 review 7\n{}", "bad pane"),
            (b"nyx 1 review 7:1 x\n{}", "bad request line"),
            (b"nyx 1 review 7:1 sent=\n{}", "bad time"),
            (b"nyx 1 review 7:1 sent=-1\n{}", "bad time"),
            (b"nyx 1 review 7:1 sent=99999999999999999999999\n{}", "bad time"),
            (b"nyx 1 review 7:1 sent=1 sent=2\n{}", "bad time"),
            (b"nyx 1 review  sent=1\n{}", "bad pane"),
            (b"nyx 1 review -7:1\n{}", "bad pane"),
            (b"nyx 1 review 7:1\n", "bad review request"),
            (b"nyx 1 review 7:1\n{\"op\":\"drop\",\"review\":\"r_1\"}", "unknown variant `drop`"),
            (b"nyx 1 review 7:1\n{\"op\":\"status\",\"review\":\"r_1\",\"finding\":\"a\",\"status\":\"closed\"}", "unknown variant `closed`"),
            (b"nyx 1 review 7:1\n{\"op\":\"finish\",\"review\":\"1\"}", "is not a review"),
            (b"nyx 1 review 7:1\n{\"op\":\"finish\",\"review\":\"r_1\",\"force\":true}", "unknown field `force`"),
        ] {
            let err = decode(bytes).unwrap_err();
            assert!(err.contains(want), "{:?}: {err}", String::from_utf8_lossy(bytes));
        }
        let (mut f, bindings) = finding("a", 1, "A");
        f.evidence = "\"".repeat(MAX_MESSAGE / 2);
        let err = encode(ME, SENT, &Request::Add { review: ReviewId::parse("r_1").unwrap(), token: None, finding: f, bindings }).unwrap_err();
        assert!(err.contains("at most 65536 are taken, and at most 32768"), "{err}");
    }
}
