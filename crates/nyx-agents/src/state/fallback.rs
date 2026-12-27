//! What is seen of an agent from outside, for when its hooks are not set up or
//! say nothing: the file Claude Code keeps of each session that runs, and the
//! status Codex writes to its terminal.
//!
//! Both tell less than a hook, and never what is asked. So a hook goes first:
//! what was seen moves the state only when it is later than the last word of a
//! hook by more than [`HOOK_LEAD`], and then only from one status to another.
//! It never makes a turn that ended one that was stopped, and never takes away
//! what a hook said is asked while the agent still waits.

use serde_json::Value;

use super::{AgentState, Changed, SessionRef, Status};
use crate::Millis;

/// How much later than a hook something has to be seen to count. What an agent
/// writes to its terminal and what its hook sends come two ways, and the older
/// one can arrive last.
pub const HOOK_LEAD: Millis = 250;

/// What was seen.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Seen {
    Idle,
    Working,
    /// With what it waits for, where that is told.
    Waiting(Option<String>),
    Finished,
}

/// The notifications of Claude Code that say it waits for the person.
pub(super) fn asks_the_person(kind: &str) -> bool {
    matches!(kind, "permission_prompt" | "elicitation_dialog" | "elicitation_url_dialog" | "agent_needs_input")
}

impl AgentState {
    /// Takes in the file Claude Code keeps of a session that runs
    /// (`~/.claude/sessions/<pid>.json`), read at `now`: its `status` is
    /// `idle`, `busy` or `waiting`, with what it waits for in `waitingFor`.
    /// The file says when its status changed, and that is the time that
    /// counts. Without a session yet, the one of the file is bound, with no
    /// transcript. A text that is no such file changes nothing.
    pub fn apply_session_file(&mut self, json: &str, now: Millis) -> Changed {
        let Ok(Value::Object(file)) = serde_json::from_str::<Value>(json) else {
            return Changed::default();
        };
        let text = |key: &str| file.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
        let seen = match text("status") {
            Some("idle") => Seen::Idle,
            Some("busy") => Seen::Working,
            Some("waiting") => Seen::Waiting(text("waitingFor").map(String::from)),
            _ => return Changed::default(),
        };
        let time = |key: &str| file.get(key).and_then(Value::as_u64);
        let at = time("statusUpdatedAt").or(time("updatedAt")).unwrap_or(now).min(now);
        let session = text("sessionId").map(|id| SessionRef { session_id: id.to_string(), transcript_path: None });
        self.see(seen, session, at, now)
    }

    /// Takes in a status Codex wrote to its terminal at `now`, in the string
    /// of OSC 7501: `state=working:app=codex`, with or without the `7501;`
    /// before it. `state` is `idle`, `working`, `blocked` (with what for in
    /// `kind`) or `done`. A status of another program than this agent, and one
    /// that is not known, changes nothing.
    pub fn apply_osc7501(&mut self, text: &str, now: Millis) -> Changed {
        let text = text.strip_prefix("7501;").unwrap_or(text);
        let field = |key: &str| text.split(':').filter_map(|part| part.split_once('=')).find(|(name, _)| *name == key).map(|(_, value)| value);
        if field("app").is_some_and(|app| app != self.agent.program()) {
            return Changed::default();
        }
        let seen = match field("state") {
            Some("idle") => Seen::Idle,
            Some("working") => Seen::Working,
            Some("blocked") => Seen::Waiting(field("kind").filter(|kind| !kind.is_empty()).map(String::from)),
            Some("done") => Seen::Finished,
            _ => return Changed::default(),
        };
        self.see(seen, None, now, now)
    }

    fn see(&mut self, seen: Seen, session: Option<SessionRef>, at: Millis, now: Millis) -> Changed {
        if self.hook_at.is_some_and(|hook| at <= hook.saturating_add(HOOK_LEAD)) {
            return Changed::default();
        }
        let before = self.clone();
        if let Some(session) = session
            && self.session.as_ref().is_none_or(|bound| bound.session_id != session.session_id)
        {
            self.session = Some(session);
        }
        match (seen, &self.status) {
            (Seen::Idle, Status::Working { .. } | Status::Waiting | Status::Stopped) => self.rest(Status::Idle),
            (Seen::Working, Status::Idle | Status::Waiting | Status::Finished | Status::Stopped) => self.rest(Status::Working { activity: None }),
            (Seen::Finished, Status::Working { .. } | Status::Waiting | Status::Stopped) => {
                self.rest(Status::Finished);
                self.last_message = None;
            }
            (Seen::Waiting(what), Status::Idle | Status::Working { .. } | Status::Finished | Status::Stopped) => {
                self.rest(Status::Waiting);
                self.waiting_for = what;
            }
            // As it was: what a hook told of this status is more.
            _ => {}
        }
        self.settle(&before, now)
    }
}

#[cfg(test)]
mod tests;
