//! The subagents that the hooks of an agent told of. It is what is known of them
//! first: the transcript says it later, and more of it.

use crate::Millis;
use crate::hook::{HookEvent, Kind, Subagent};
use crate::info::Info;

/// Most that are remembered.
const MOST: usize = 256;

/// One of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sub {
    pub id: String,
    pub agent_type: Option<String>,
    pub name: Option<String>,
    /// The call that started it, which is the id of its step.
    pub item: Option<String>,
    pub model: Option<String>,
    pub running: bool,
    /// Since when it runs, or does not.
    pub since: Millis,
}

/// The one that was heard of last is the last.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Subs(Vec<Sub>);

impl Subs {
    pub fn all(&self) -> &[Sub] {
        &self.0
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Takes in an event of the subagent `of`, or of the agent itself.
    pub fn hear(&mut self, event: &HookEvent, now: Millis) {
        match (&event.subagent, &event.kind) {
            // One without a type is not one that the person knows of.
            (Some(of), kind) if of.agent_type.is_some() => {
                let running = match kind {
                    Kind::SubagentStopped => Some(false),
                    Kind::SubagentStarted | Kind::ToolStarting { .. } | Kind::PermissionAsked { .. } => Some(true),
                    // It may be told of only after it ended.
                    _ => None,
                };
                self.told(of, &event.info, running, now);
            }
            (None, Kind::TurnEnded { background: Some(background), .. }) => {
                // Those are all there are.
                for sub in self.0.iter_mut().filter(|sub| sub.running && background.iter().all(|of| of.id != sub.id)) {
                    (sub.running, sub.since) = (false, now);
                }
                background.iter().for_each(|of| self.told(of, &Info::default(), Some(true), now));
            }
            (None, Kind::SessionEnded { .. }) => self.clear(),
            _ => {}
        }
    }

    fn told(&mut self, of: &Subagent, info: &Info, running: Option<bool>, now: Millis) {
        let place = self.0.iter().position(|sub| sub.id == of.id);
        let mut sub = match (place.map(|place| self.0.remove(place)), running) {
            (Some(sub), _) => sub,
            (None, Some(running)) => Sub { id: of.id.clone(), agent_type: None, name: None, item: None, model: None, running, since: now },
            (None, None) => return,
        };
        for (known, told) in [(&mut sub.agent_type, &of.agent_type), (&mut sub.name, &of.name), (&mut sub.item, &of.item), (&mut sub.model, &info.model)] {
            if told.is_some() {
                known.clone_from(told);
            }
        }
        if let Some(running) = running.filter(|running| *running != sub.running) {
            (sub.running, sub.since) = (running, now);
        }
        self.0.push(sub);
        if self.0.len() > MOST {
            // Rather one that ended.
            let gone = self.0.iter().position(|sub| !sub.running).unwrap_or(0);
            self.0.remove(gone);
        }
    }
}
