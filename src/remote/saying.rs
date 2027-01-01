//! What a phone says to an agent, as it comes in: made clean once, so that what is looked
//! at here is what is typed later, and not sent when an agent would run another command
//! for it than the one that was meant.

use super::host::{Event, Link};
use crate::agents::commands::{At, Place};
use crate::instance;
use crate::pilot::payload::Payload;

impl Link {
    /// `text` for the agent in `pane`, without what nobody sees in it, or why it is not
    /// sent. Whether there is an agent is for the thread of the windows to say.
    pub(super) fn said(&self, pane: u64, text: &str) -> Result<String, String> {
        let text = clean(text);
        if is_command(&text) {
            let at = self.ask(instance::ANSWER_WAIT, |reply| Event::AgentAt { pane, reply })?;
            if let Some(place) = at.ok().filter(|at| !at.asks).and_then(At::place) {
                self.is_whole_there(place, &text)?;
            }
        }
        Ok(text)
    }

    /// Says no to `text` for an agent at `place` when that is a part of the name of a
    /// command, or of a skill of Codex.
    pub(super) fn is_whole_there(&self, place: Place, text: &str) -> Result<(), String> {
        if !is_command(text) {
            return Ok(());
        }
        self.commands.of(place).refuses(text).map_or(Ok(()), Err)
    }
}

/// `text` without control characters and without those that are not seen: one before a `/`
/// or a `$` would hide the command from whoever looks for it.
pub fn clean(text: &str) -> String {
    Payload::plain(text).text().into()
}

fn is_command(text: &str) -> bool {
    text.trim_start().starts_with(['/', '$'])
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use nyx_remote::Host;

    use super::*;

    #[test]
    fn every_way_to_an_agent_looks_whether_a_command_is_whole() {
        let asked = Arc::new(Mutex::new(0));
        let seen = asked.clone();
        let link = Link::new(move |event| {
            if let Event::AgentAt { reply, .. } = event {
                *seen.lock().unwrap() += 1;
                let _ = reply.try_send(Err("nobody".into()));
            }
            true
        });
        // Nothing else is answered.
        let ways: [&dyn Fn(&str) -> bool; 3] = [&|text| link.answer(3, text).is_err(), &|text| link.agent_reply(3, text).is_err(), &|text| link.agent_reply_with(3, text, &["none".into()]).is_err()];
        let hidden = ["/ex", " /ex", "\u{1}/ex", "\u{200b}/ex", "\u{feff}/ex", "\n\u{200b} /ex", "$ex", "\u{200b}$ex"];
        for (at, way) in ways.iter().enumerate() {
            assert!(hidden.iter().all(|text| way(text)) && way("yes"));
            assert_eq!(*asked.lock().unwrap(), (at + 1) * hidden.len());
        }
    }

    #[test]
    fn what_is_typed_is_what_was_looked_at() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let seen = got.clone();
        let link = Link::new(move |event| {
            if let Event::Answer { text, reply, .. } | Event::AgentReply { text, reply, .. } = event {
                seen.lock().unwrap().push(text);
                let _ = reply.try_send(Ok(()));
            }
            true
        });
        link.answer(3, "\u{feff}yes\u{1}, do").unwrap();
        link.agent_reply(3, "\u{200b}Look\naround").unwrap();
        assert_eq!(*got.lock().unwrap(), ["yes, do", "Look\naround"]);
    }
}
