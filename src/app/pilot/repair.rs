//! From findings of a review to a draft that asks an agent to repair them. It
//! is a draft as any other: nothing goes to an agent before the person has all
//! of it shown and inserts it, and the agent begins once they press Return in
//! its prompt.

use super::*;
use crate::pilot::Request;

impl App {
    /// The person asks for the repair of `what`: Pilot has `text` in its draft,
    /// beside what is typed and pinned there, and takes the keys.
    pub(in crate::app) fn ask_repair(&mut self, wid: WindowId, what: &str, text: &str) {
        if self.pilot(wid).is_some_and(|p| p.goes()) {
            return self.say("The draft of Pilot is on its way to an agent: ask again once it is there".into());
        }
        self.open_pilot(wid);
        if let Some(pilot) = self.pilot(wid) {
            pilot.ask_for(Request::new(what, text));
            self.redraw(wid);
        }
    }
}

#[cfg(test)]
mod tests;
