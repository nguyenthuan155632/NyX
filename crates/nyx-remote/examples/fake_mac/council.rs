//! Two agents that do not agree on one point. The person decides it, and then
//! approves the plan. It has just enough of the rules to try the app with: an
//! `op` is done once, and what is not in force is refused.
//!
//! The command `council` has the agents change the point, as if they went on
//! talking while the phone looks: what was on its way for the old wording is
//! stale then.

use std::collections::BTreeMap;
use std::sync::Mutex;

use nyx_remote::CouncilAnswer;
use serde_json::{Value, json};

pub const ID: &str = "cn_7k2m9p4x";
const TITLE: &str = "Make the phone edit reviews";
const NONE: &str = "there is no such Council";

pub struct Council(Mutex<State>);

struct State {
    seq: u64,
    /// How often the point was worded.
    worded: u64,
    text: String,
    /// Yes, no, or not yet.
    ruled: Option<bool>,
    approved: bool,
    paused: bool,
    allowed: bool,
    turns: Vec<Value>,
    answers: BTreeMap<String, CouncilAnswer>,
}

impl Default for Council {
    fn default() -> Self {
        let turn = |n: u64, from: &str, kind: &str, text: &str| json!({ "id": format!("d3.{n}"), "about": "d3", "from": from, "kind": kind, "text": text, "at": 1_790_000_000_000 + n * 60_000, "seq": 20 + n });
        let mut turns = vec![
            turn(1, "Claude Code", "claim", "Send each keystroke as an operation. Nothing is lost when both sides type."),
            turn(2, "Codex", "counter", "Two phones have no clock in common. Send the whole text with a count, and refuse what is behind."),
            json!({ "id": "d3.3", "about": "d3", "from": "Codex", "kind": "evidence", "brings": "evidence", "cites": ["e1"], "text": "I replayed 200 edits over a slow link: 14 were lost with times, none with a count.", "at": 1_790_000_180_000_u64, "seq": 23 }),
        ];
        turns.extend((4..30).map(|n| turn(n, if n % 2 == 0 { "Claude Code" } else { "Codex" }, "talk", &format!("Point {n} of the same discussion, to have more than one page of it."))));
        Self(Mutex::new(State { seq: 88, worded: 1, text: "A count for each review".into(), ruled: None, approved: false, paused: false, allowed: true, turns, answers: BTreeMap::new() }))
    }
}

/// Another one for each wording, and for what was decided. It is no hash, but looks like one.
fn hash(of: u64) -> String {
    format!("{:064x}", u128::from(of) * 0x9f2c_41d3_7be2_0011_u128 + 0xabc_def1)
}

impl State {
    fn point(&self) -> String {
        hash(self.worded)
    }

    fn plan(&self) -> String {
        hash(1000 + self.worded * 3 + self.ruled.map_or(0, |yes| 1 + u64::from(yes)))
    }

    fn revision(&self) -> String {
        let hash = self.point();
        format!("d3@{}#{}", self.worded, &hash[..6])
    }

    fn plan_name(&self) -> String {
        format!("plan {} · {}", self.worded + 1, &self.plan()[..4])
    }

    fn need(&self) -> Option<Value> {
        let waits = json!({ "agents": 2, "tasks": 3, "experiments": 1, "points": 0 });
        if self.ruled.is_none() {
            return Some(json!({
                "is": { "decide": "d3" }, "urgent": true, "question": "What is sent between phone and Mac?", "revision": self.revision(),
                "agreed": [{ "id": "d1", "text": "The Mac keeps the review, the phone a copy" }, { "id": "d2", "text": "An edit works without a link" }],
                "positions": [
                    { "who": "Claude Code", "seat": "a", "text": "Each keystroke as an operation", "would_change_if": "Merging takes more than 5 ms", "if_wrong": "More code than we need", "fair": "confirmed" },
                    { "who": "Codex", "seat": "b", "text": "The whole text, with a count for each review", "evidence": "e1", "would_change_if": "An edit is lost with it", "if_wrong": "Two edits at once ask the person", "fair": "confirmed" },
                ],
                "ways": [{ "take_this": "a" }, { "take_this": "b" }, "better_evidence", "another_idea", "later", "own_words"], "waits": waits,
            }));
        }
        (!self.approved).then(|| {
            json!({
                "is": { "approve": { "plan": self.plan(), "changed": ["d3"] } }, "urgent": true, "name": self.plan_name(),
                "changed": [{ "part": "d3", "was": "Times", "now": self.text }], "objections": [{ "decision": "d3", "who": "Claude Code", "why": "Two edits at once ask the person too often" }],
                "commands": ["cargo test -p nyx-remote"], "tally": { "agreed": 2, "with_concern": 0, "by_you": 1, "over_an_objection": 1, "to_confirm": 0, "later": 0, "open": 0 },
            })
        })
    }

    fn phase(&self) -> &'static str {
        match (self.ruled, self.approved) {
            (None, _) => "discussion",
            (_, false) => "approval",
            _ => "building",
        }
    }

    fn entry(&self) -> Value {
        let mut entry = json!({ "id": ID, "seq": self.seq, "title": TITLE, "phase": self.phase(), "paused": self.paused });
        if self.ruled.is_none() {
            entry["need"] = json!({ "is": "decide", "on": "d3", "waits": 6, "of": 1 });
        } else if !self.approved {
            entry["need"] = json!({ "is": "approve", "waits": 0, "of": 1 });
        }
        entry
    }

    fn whole(&self) -> Value {
        let (sign, word) = match self.ruled {
            None => ("<>", "disputed"),
            Some(true) => ("+", "yours, Claude Code objects"),
            Some(false) => ("x", "rejected"),
        };
        let row = |id: &str, title: &str, text: &str, of: u64| json!({ "id": id, "revision": format!("{id}@1#{}", &hash(of)[..6]), "hash": hash(of), "title": title, "text": text, "sign": "=", "word": "agreed", "settled": true, "approved": self.approved, "turns": 4 });
        json!({
            "id": ID, "seq": self.seq, "branch": "main", "title": TITLE, "objective": 1, "mode": "explore_and_converge", "phase": self.phase(), "policy": "automatic",
            "paused": self.paused, "of": 3,
            "seats": [
                { "id": "a", "name": "Claude Code", "state": "present", "task": "t1", "does": "Reads src/reviews.rs" },
                { "id": "b", "name": "Codex", "state": "present" },
            ],
            "rows": [
                row("d1", "Who keeps the review?", "The Mac keeps it, the phone a copy", 501),
                row("d2", "Does it work offline?", "An edit works without a link", 502),
                { "id": "d3", "revision": self.revision(), "hash": self.point(), "title": "What is sent between phone and Mac?", "text": self.text, "sign": sign, "word": word, "settled": self.ruled.is_some(), "approved": self.approved, "turns": self.turns.len() },
            ],
            "needs": self.need().into_iter().collect::<Vec<_>>(),
            "tasks": [
                { "id": "t1", "title": "Keep a count for each review", "owner": "a", "state": "ready", "held": !self.approved },
                { "id": "t2", "title": "Edit on the phone", "owner": "b", "state": "ready", "held": !self.approved },
            ],
            "plan": { "name": self.plan_name(), "n": self.worded + 1, "hash": self.plan(), "holds": self.approved },
            "tally": { "agreed": 2, "with_concern": 0, "by_you": u8::from(self.ruled.is_some()), "over_an_objection": 0, "to_confirm": 0, "later": 0, "open": u8::from(self.ruled.is_none()) },
            "budget": { "minutes_used": 42, "minutes": 120, "turns_each": 4, "rounds": 2, "wakes_left": 17 },
            "wakes": { "allowed": self.allowed, "left": 17, "limit": 20 },
        })
    }

    fn thing(&self, id: &str) -> Option<Value> {
        let whole = self.whole();
        let row = whole["rows"].as_array()?.iter().find(|row| row["id"] == id);
        match id {
            "e1" => Some(json!({
                "id": "e1", "title": "200 edits over a slow link", "shows": "Times lose edits, a count does not", "from": "Codex", "about": ["d3"], "seen": "only_told",
                "command": ["cargo", "bench", "edits"], "head": "edits   200\nlost with times   14\nlost with a count   0", "bytes": 1204, "cut": true,
            })),
            _ => row.map(|row| {
                json!({
                    "id": id, "revision": row["revision"], "title": row["title"], "text": row["text"], "stands": row["word"], "sign": row["sign"],
                    "stances": [
                        { "who": "Claude Code", "say": if id == "d3" { "object" } else { "agree" }, "why": "Two edits at once ask the person too often", "confidence": "moderate" },
                        { "who": "Codex", "say": "agree", "why": "Nothing was lost in the run", "because": ["e1"], "confidence": "high" },
                    ],
                })
            }),
        }
    }

    /// What an act comes to, as the rules of NyX would have it in short.
    fn act(&mut self, body: &Value) -> CouncilAnswer {
        let refused = |code: &str, say: &str, now: Value| CouncilAnswer::refused(&json!({ "ok": false, "error": code, "say": say, "now": now, "retry": false }));
        let act = &body["do"];
        let on_this = |with: &Value| with["decision"] == "d3" && with["revision"]["hash"].as_str().is_some_and(|hash| hash.len() >= 6 && self.point().starts_with(hash));
        let other = || refused("stale_revision", "It has another wording now, so nothing was decided.", json!({ "revision": self.revision(), "text": self.text }));
        if act == "pause" || act == "resume" {
            self.paused = act == "pause";
        } else if act.get("wakes").is_some_and(|wakes| wakes["allowed"] == false) {
            self.allowed = false;
        } else if let Some(with) = act.get("rule") {
            if !on_this(with) {
                return other();
            }
            self.ruled = Some(with["yes"] == true);
        } else if let Some(with) = act.get("reword") {
            if !on_this(with) {
                return other();
            }
            self.worded += 1;
            (self.text, self.ruled, self.approved) = (with["wording"]["text"].as_str().unwrap_or_default().into(), None, false);
        } else if let Some(with) = act.get("approve") {
            if with["plan"] != self.plan().as_str() {
                return refused("stale", "The plan is another one now, so nothing was approved. Look at what changed.", json!({ "plan": self.plan(), "n": self.worded + 1, "changed": ["d3"] }));
            }
            self.approved = true;
        } else if let Some(said) = act.get("say") {
            let n = self.turns.len() + 1;
            self.turns.push(json!({ "id": format!("d3.{n}"), "about": said["about"], "from": "person", "kind": "talk", "text": said["text"], "at": body["made"], "seq": self.seq + 1 }));
        } else if act.get("whisper").is_none() && act.get("want_evidence").is_none() && act.get("third_idea").is_none() {
            return refused("not_allowed", "That is done on the Mac.", Value::Null);
        }
        self.seq += 1;
        let revision = (act.get("reword").is_some()).then(|| self.revision());
        CouncilAnswer { revision, ..CouncilAnswer::done(self.seq) }
    }
}

fn here<'a>(council: &str, branch: Option<&str>, state: &'a Mutex<State>) -> Result<std::sync::MutexGuard<'a, State>, String> {
    if council == ID && branch.is_none() { Ok(state.lock().unwrap()) } else { Err(NONE.into()) }
}

impl Council {
    pub fn entries(&self) -> Vec<Value> {
        vec![self.0.lock().unwrap().entry()]
    }

    pub fn whole(&self, council: &str, branch: Option<&str>) -> Result<Value, String> {
        here(council, branch, &self.0).map(|state| state.whole())
    }

    pub fn turns(&self, council: &str, branch: Option<&str>, decision: &str, before: Option<u64>, count: u32) -> Result<Value, String> {
        let state = here(council, branch, &self.0)?;
        let all: Vec<_> = state.turns.iter().filter(|turn| turn["about"].as_str().unwrap_or_default() == decision && before.is_none_or(|before| turn["seq"].as_u64() < Some(before))).collect();
        let from = all.len().saturating_sub(count as usize);
        Ok(json!({ "decision": decision, "turns": all[from..], "more": from > 0 }))
    }

    pub fn thing(&self, council: &str, branch: Option<&str>, id: &str, from: u64, max: u32) -> Result<Value, String> {
        let text = here(council, branch, &self.0)?.thing(id).ok_or("there is nothing with this name")?.to_string();
        let from = text.floor_char_boundary(from as usize);
        let to = text.floor_char_boundary(from + max as usize);
        Ok(json!({ "id": id, "from": from, "bytes": text.len(), "part": text[from..to] }))
    }

    pub fn act(&self, council: &str, body: &Value) -> Result<CouncilAnswer, String> {
        let mut state = here(council, None, &self.0)?;
        let op = body["op"].as_str().unwrap_or_default().to_owned();
        if let Some(before) = state.answers.get(&op) {
            return Ok(CouncilAnswer { again: true, ..before.clone() });
        }
        let answer = state.act(body);
        state.answers.insert(op, answer.clone());
        Ok(answer)
    }

    /// The agents word it anew.
    pub fn go_on(&self) -> String {
        let mut state = self.0.lock().unwrap();
        state.worded += 1;
        state.seq += 1;
        state.text = format!("A count for each review, in {} bytes", 4 << (state.worded % 3));
        (state.ruled, state.approved) = (None, false);
        state.revision()
    }
}
