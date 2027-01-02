//! What the person did to a Council on the phone, until an answer came.
//!
//! A tap just before the link goes is the worst case: nobody knows whether it
//! arrived. Each is kept here under its `op` before it is sent, and the app
//! keeps this over a restart, as JSON. **Nothing is ever sent again by itself.**
//! The state of the Council comes first; then the person is asked, and only if
//! what the tap names is still in force. Sent again it has the same `op`, so
//! that the Mac does it once, whatever arrived before.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::council::{CouncilAnswer, branch};
use crate::limits::{COUNCIL_TAP_LASTS, MAX_COUNCIL_TAPS};
use crate::request::Request;
use crate::sync::random;

/// What is known of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TapState {
    /// It is on its way.
    Sent,
    /// The link went before an answer came, or the app was ended. What the
    /// Council is now has not been seen since.
    Lost,
    /// It was seen, and what the tap names is in force: the person can send it
    /// again, or let it be.
    Asks,
    /// It names a wording or a plan that is not in force any more. It cannot be
    /// sent again.
    Stale,
    /// It was made more than a day ago. The person can want it still: then it is
    /// another act, made now.
    Old,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CouncilTap {
    pub op: String,
    pub council: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// As `nyx_council::Do` is written.
    #[serde(rename = "do")]
    pub act: Value,
    /// When it was tapped, in milliseconds since 1970.
    pub made: u64,
    pub state: TapState,
}

/// All of them, the oldest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CouncilTaps {
    #[serde(default)]
    taps: Vec<CouncilTap>,
}

/// How what a tap names stands in a Council as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    /// As it was, or it names nothing that could change.
    Still,
    NotAnyMore,
    /// It is so already.
    Done,
}

impl CouncilTaps {
    pub fn all(&self) -> &[CouncilTap] {
        &self.taps
    }

    /// The person did this, now. It is kept, and has to be kept by the app before
    /// the request that this gives is sent.
    pub fn tap(&mut self, council: &str, in_branch: Option<&str>, act: Value, now: u64) -> Result<Request, String> {
        if self.taps.len() >= MAX_COUNCIL_TAPS {
            return Err("too much of what you did here has no answer yet: look at it first".into());
        }
        let tap = CouncilTap { op: op(), council: council.into(), branch: branch(in_branch.map(Into::into)), act, made: now, state: TapState::Sent };
        let request = tap.request();
        self.taps.push(tap);
        Ok(request)
    }

    /// The Mac answered. Done or refused, that is the end of it, unless it was
    /// too old: then the person is asked.
    pub fn answered(&mut self, op: &str, answer: &CouncilAnswer) {
        if answer.error.as_deref() == Some("old") {
            self.turn(op, TapState::Old);
        } else {
            self.forget(op);
        }
    }

    /// No answer came, and none will.
    pub fn lost(&mut self, op: &str) {
        self.turn(op, TapState::Lost);
    }

    /// The app was started: what it waited for then does not come any more.
    pub fn reopened(&mut self) {
        self.taps.iter_mut().filter(|tap| tap.state == TapState::Sent).for_each(|tap| tap.state = TapState::Lost);
    }

    /// This is how `council` stands, as [`Event::Council`](crate::Event::Council)
    /// has it. What was done after all goes, and of the rest it is known now
    /// whether it can be sent again.
    pub fn seen(&mut self, council: &str, in_branch: Option<&str>, view: &Value, now: u64) {
        let in_branch = branch(in_branch.map(Into::into));
        self.taps.retain_mut(|tap| {
            if tap.council != council || tap.branch != in_branch || tap.state == TapState::Sent {
                return true;
            }
            tap.state = match stands(&tap.act, view) {
                Stands::Done => return false,
                Stands::NotAnyMore => TapState::Stale,
                Stands::Still if tap.state == TapState::Old || now.saturating_sub(tap.made) > COUNCIL_TAP_LASTS => TapState::Old,
                Stands::Still => TapState::Asks,
            };
            true
        });
    }

    /// The person was asked, and wants it. The request to send, or why it cannot
    /// be: of one that was not looked at since it was lost, nobody was asked.
    pub fn again(&mut self, name: &str, now: u64) -> Result<Request, TapState> {
        let tap = self.taps.iter_mut().find(|tap| tap.op == name).ok_or(TapState::Stale)?;
        match tap.state {
            TapState::Asks if now.saturating_sub(tap.made) > COUNCIL_TAP_LASTS => {
                tap.state = TapState::Old;
                return Err(TapState::Old);
            }
            TapState::Asks => {}
            // The Mac takes the old one no more, so it cannot be done twice.
            TapState::Old => (tap.op, tap.made) = (op(), now),
            other => return Err(other),
        }
        tap.state = TapState::Sent;
        Ok(tap.request())
    }

    /// The person lets it be, or nothing more can come of it.
    pub fn forget(&mut self, op: &str) {
        self.taps.retain(|tap| tap.op != op);
    }

    fn turn(&mut self, op: &str, state: TapState) {
        self.taps.iter_mut().filter(|tap| tap.op == op).for_each(|tap| tap.state = state);
    }
}

impl CouncilTap {
    fn request(&self) -> Request {
        Request::CouncilAct { council: self.council.clone(), op: self.op.clone(), made: self.made, branch: self.branch.clone(), act: self.act.clone() }
    }
}

/// A name for one intent, in the form that `nyx-council` gives its own.
fn op() -> String {
    const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let drawn = random::<26>();
    format!("op_{}", drawn.iter().map(|byte| LETTERS[usize::from(byte % 32)] as char).collect::<String>())
}

/// Whether `given` means the hash `now`: all of it, or a beginning that is long
/// enough.
fn means(given: Option<&str>, now: Option<&str>) -> bool {
    given.zip(now).is_some_and(|(given, now)| given.len() >= 6 && now.starts_with(given))
}

/// What of `act` is told by a revision is compared with what `view` has in force.
fn stands(act: &Value, view: &Value) -> Stands {
    let is = |path: &str| view.pointer(path).and_then(Value::as_bool).unwrap_or(false);
    let word = |value: &Value, path: &str| value.pointer(path).and_then(Value::as_str).map(str::to_owned);
    let done_if = |done: bool| if done { Stands::Done } else { Stands::Still };
    let (what, with) = match act {
        Value::String(what) => (what.as_str(), &Value::Null),
        Value::Object(map) => match map.iter().next() {
            Some((what, with)) => (what.as_str(), with),
            None => return Stands::NotAnyMore,
        },
        _ => return Stands::NotAnyMore,
    };
    match what {
        "pause" => done_if(is("/paused")),
        "resume" => done_if(!is("/paused")),
        "freeze" if with["decision"].is_null() => done_if(is("/frozen") == with["on"].as_bool().unwrap_or(false)),
        "wakes" => done_if(!is("/wakes/allowed")),
        "approve" if !means(word(with, "/plan").as_deref(), word(view, "/plan/hash").as_deref()) => Stands::NotAnyMore,
        "approve" => done_if(is("/plan/holds")),
        "land" if word(with, "/commit").is_some() && word(with, "/commit") == word(view, "/landed/commit") => Stands::Done,
        "land" if ["/commit", "/target", "/tip"].iter().all(|part| word(with, part) == word(view, &format!("/joined{part}"))) => Stands::Still,
        "land" => Stands::NotAnyMore,
        "rule" | "confirm" | "reword" => {
            let rows = view["rows"].as_array().map(Vec::as_slice).unwrap_or_default();
            let row = rows.iter().find(|row| row["id"] == with["decision"]);
            let Some(row) = row else { return Stands::NotAnyMore };
            // A point without a wording has no revision, and none is named.
            let (given, now) = (word(with, "/revision/hash"), word(row, "/hash"));
            match (given.is_none() && now.is_none()) || means(given.as_deref(), now.as_deref()) {
                false => Stands::NotAnyMore,
                // The sign of what the person decided.
                true => done_if(what == "rule" && with["yes"] == true && row["sign"] == "+"),
            }
        }
        _ => Stands::Still,
    }
}
