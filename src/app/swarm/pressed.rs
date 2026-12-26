//! In debug builds only: `nyx web swarm press TASK BUTTON` presses a button of the
//! list of workers, so that `scripts/swarm-check.sh` can try in the real app what
//! else takes a hand at the keys. A release build has no such command: a program
//! is not to take a page over in the person's name.

use super::*;
use crate::swarmlist::Deed;

impl App {
    /// `None` when `web` is about something else. BUTTON is as it is called in the
    /// list, with `-` for a space, and `look` for none. TASK is `-` for the run.
    pub(super) fn swarm_pressed(&mut self, web: &instance::Web) -> Option<String> {
        let [swarm, press, task, button] = &web.args[..] else { return None };
        if swarm != "swarm" || press != "press" {
            return None;
        }
        let wid = self.panes.get(&web.pane)?.window;
        if !self.windows.get(&wid)?.workers.open {
            self.toggle_workers(wid);
        }
        let row = self.runs_in(self.windows.get(&wid)?).iter().filter(|run| run.open).find_map(|run| {
            let at = run.workers.iter().rposition(|w| w.task == *task);
            (task == "-" || at.is_some()).then_some((run.run, at))
        });
        let Some(row) = row else { return Some(format!("error  no row for {task}")) };
        self.windows.get_mut(&wid)?.workers.light(row);
        let deeds = self.windows.get(&wid).map(|win| win.workers.deeds(&self.runs_in(win), self.back_to(win).is_some()))?;
        let called = |deed: &Deed| deed.says().0.to_lowercase().replace(' ', "-");
        match deeds.iter().find(|deed| called(deed) == *button) {
            // Nobody is there to answer.
            Some(Deed::Stop(run)) => self.stop_run(*run),
            Some(&deed) => self.swarm_deed(wid, deed),
            None if button == "look" => {}
            None => return Some(format!("error  no such button now: {}", deeds.iter().map(called).collect::<Vec<_>>().join(" "))),
        }
        let win = self.windows.get(&wid)?;
        let tab = win.tabs.get(win.active).map(|tab| self.tab_title(tab)).unwrap_or_default();
        let list = if win.workers.open { "open" } else { "closed" };
        Some(format!("ok  the list is {list}\ntab  {tab}\nbuttons  {}", deeds.iter().map(called).collect::<Vec<_>>().join(" ")))
    }
}
