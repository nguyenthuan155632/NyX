//! From findings of a review to a draft that asks an agent to repair them. It
//! is a draft as any other: nothing goes to an agent before the person has all
//! of it shown and inserts it, and the agent begins once they press Return in
//! its prompt.

use super::*;
use crate::gitpanel::Watched;
use crate::gitpanel::findings::Repairs;
use crate::pilot::Request;

impl App {
    /// The person asks for the repair of `what`: Pilot has `text` in its draft,
    /// beside what is typed and pinned there, and takes the keys.
    pub(in crate::app) fn ask_repair(&mut self, wid: WindowId, what: &str, text: &str, of: Repairs) {
        if self.windows.get(&wid).is_some_and(|w| w.pilot.iter().chain(&w.pilot_apart).any(Pilot::goes)) {
            return self.say("The draft of Pilot is on its way to an agent: ask again once it is there".into());
        }
        self.open_pilot(wid);
        if let Some(pilot) = self.pilot(wid) {
            pilot.ask_for(Request::new(what, text).about(of));
            self.redraw(wid);
        }
    }
}

/// The findings may be others than when the draft `pilot` was to ask for their
/// repair: its request says how `git`, the panel of its window, has them now.
/// Whether that is another text. One that the person changed stays.
pub(in crate::app) fn make_again(pilot: &mut Option<Pilot>, git: &Watched) -> bool {
    pilot.as_mut().is_some_and(|pilot| bring_up(pilot, git))
}

/// The same for a draft that is there.
pub(super) fn bring_up(pilot: &mut Pilot, git: &Watched) -> bool {
    let made = pilot.repairs().and_then(|of| git.ask_again(of));
    made.is_some_and(|(what, text)| pilot.make_again(&what, &text))
}

#[cfg(test)]
mod tests;
