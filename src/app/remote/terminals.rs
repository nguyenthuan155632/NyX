//! The terminals of the panes, for a phone: which there are, that one of them
//! changed, and what the phone types, splits and closes. What they show is read
//! without the app (see `crate::remote::screen`).

use nyx_remote::{CloseAnswer, TermInput, TermKey, TermStatus};

use super::pictures::ON_ITS_WAY;
use super::*;
use crate::agents::KEPT;
use crate::app::keyboard::to_typing;
use crate::remote::host::too_late;
use crate::remote::keys;

fn in_time(asked: Instant) -> Result<(), String> {
    if too_late(asked, instance::ANSWER_WAIT, Instant::now()) { Err(instance::BUSY.into()) } else { Ok(()) }
}

/// Whether `input` stops something. The rest would become a part of a text that
/// is on its way to an agent, and be sent with it.
fn stops(input: &TermInput) -> bool {
    matches!(input, TermInput::Key { key: TermKey::Esc, .. } | TermInput::Key { ctrl: true, .. })
}

impl App {
    /// The server reads the terminals that there are now. A web page and a
    /// preview have none to look at.
    pub(super) fn keep_screens(&self) {
        let Some(running) = &self.remote.running else { return };
        let there = self.panes.iter().filter(|(_, pane)| pane.web.is_none() && pane.preview.is_none());
        for (id, why) in running.link.screens.keep(there.map(|(&id, pane)| (id, &pane.term)), |id| self.agents.is_kept(id)) {
            running.server.term_gone(id, why);
        }
    }

    /// Pane `id` may show something else now. Costs next to nothing, so it is
    /// said for all that a program prints.
    pub(in crate::app) fn screen_changed(&self, id: u64) {
        if let Some(running) = &self.remote.running {
            running.server.term_changed(id);
        }
    }

    /// The program of pane `id` ended, and the pane stays to say so: that is the
    /// last a phone sees of it.
    pub(in crate::app) fn screen_ended(&self, id: u64) {
        if let Some(running) = &self.remote.running {
            running.server.term_gone(id, TermStatus::Closed);
        }
    }

    /// Pane `id` is `kept` on the Mac from now on, or no longer. Its terminal is seen
    /// to with the rest that changed.
    pub(in crate::app) fn kept_changed(&self, id: u64, kept: bool) {
        if let Some(running) = &self.remote.running
            && kept
        {
            running.server.forget_notes(id);
            self.page_looks_different(id);
        }
    }

    pub(super) fn input_from_phone(&mut self, id: u64, input: TermInput, asked: Instant) -> Result<(), String> {
        in_time(asked)?;
        if self.agents.is_kept(id) {
            return Err(KEPT.into());
        }
        if self.is_on_its_way(id) && !stops(&input) {
            return Err(ON_ITS_WAY.into());
        }
        let pane = self.pane_that_reads(id)?;
        let mode = pane.mode();
        let bytes = match input {
            TermInput::Type(text) => text.into_bytes(),
            TermInput::Paste(text) if text.is_empty() => Vec::new(),
            TermInput::Paste(text) => input::paste(&text, mode),
            TermInput::Key { key, ctrl, alt, shift } => keys::bytes(key, (ctrl, alt, shift), mode).ok_or("there is no such key")?,
        };
        if bytes.is_empty() {
            return Ok(());
        }
        pane.pty.write(bytes).map_err(|_| "the program in this pane does not read what is typed")?;
        if to_typing(&mut pane.term.lock().term) {
            self.redraw(pane.window);
        }
        Ok(())
    }

    /// Opens a pane beside pane `id`, or below it. It gets the focus of its
    /// window, as on the Mac, but that window does not come to the front.
    pub(super) fn split_for_phone(&mut self, id: u64, right: bool, asked: Instant) -> Result<(), String> {
        in_time(asked)?;
        let wid = self.panes.get(&id).ok_or("this pane is closed")?.window;
        let before = self.focused_pane(wid);
        let win = self.windows.get_mut(&wid).ok_or("this pane is closed")?;
        let index = win.tabs.iter().position(|tab| tab.tree.contains(id)).ok_or("this pane is closed")?;
        win.active = index;
        win.tabs[index].focus = id;
        // One that fills the tab would hide the new one.
        win.tabs[index].bigger = None;
        self.after_focus(wid, before);
        let count = self.panes.len();
        self.split(wid, if right { Split::Right } else { Split::Down });
        self.redraw(wid);
        if self.panes.len() > count { Ok(()) } else { Err("no pane could be opened".into()) }
    }

    /// Closes pane `id`. Nobody is asked on the Mac: what would be lost is told
    /// to the phone, which can say `force` then.
    pub(super) fn close_for_phone(&mut self, event_loop: &ActiveEventLoop, id: u64, force: bool, asked: Instant) -> Result<CloseAnswer, String> {
        in_time(asked)?;
        let pane = self.panes.get(&id).ok_or("this pane is closed")?;
        // NyX quits with its last pane, and nobody is at the Mac to start it.
        if self.windows.values().flat_map(|win| &win.tabs).map(|tab| tab.tree.len()).sum::<usize>() <= 1 {
            return Err("this is the last pane: closing it would quit NyX on the Mac".into());
        }
        if !force {
            // That something runs, and not what.
            if self.agents.is_kept(id) {
                let runs = !pane.ended && (pane.modified || !self.running([id]).is_empty());
                if runs {
                    return Ok(CloseAnswer::Running { command: None });
                }
            } else if !pane.ended && pane.modified {
                let file = pane.edit_file.as_deref().and_then(|file| Path::new(file).file_name()).map(|name| name.to_string_lossy());
                let command = file.map_or("the editor, with unsaved changes".into(), |name| format!("the editor, with unsaved changes in {name}"));
                return Ok(CloseAnswer::Running { command: Some(command) });
            } else if let Some(command) = self.running([id]).into_iter().next() {
                return Ok(CloseAnswer::Running { command });
            }
        }
        self.close_pane(event_loop, id);
        self.drive_closing(event_loop);
        Ok(CloseAnswer::Closed)
    }
}

#[cfg(test)]
mod tests {
    use nyx_remote::TermGone;

    use super::*;
    use crate::app::teardown_tests::Held;
    use crate::remote::screen::Screens;

    #[test]
    fn only_what_stops_an_agent_goes_before_a_text_on_its_way() {
        let key = |key, ctrl| TermInput::Key { key, ctrl, alt: false, shift: false };
        assert!(stops(&key(TermKey::Esc, false)) && stops(&key(TermKey::Character('c'), true)));
        assert!(!stops(&key(TermKey::Enter, false)) && !stops(&TermInput::Type("y".into())) && !stops(&TermInput::Paste("y".into())));
    }

    /// A program that draws its screen in one go is waited for.
    #[test]
    fn a_pane_that_is_kept_while_it_is_read_is_not_shown() {
        let mut held = Held::new();
        let id = held.terminal();
        held.panes[&id].term.lock().term.advance(b"secret\x1b[?2026h");
        let screens = Screens::default();
        let keep = |kept: bool| screens.keep(held.panes.iter().map(|(&id, pane)| (id, &pane.term)), |_| kept);
        keep(false);
        std::thread::scope(|scope| {
            let reads = scope.spawn(|| screens.screen(id));
            std::thread::sleep(Duration::from_millis(50));
            keep(true);
            assert_eq!(reads.join().unwrap(), Err(TermGone::Failed(KEPT.into())));
        });
    }

    #[test]
    fn a_pane_that_is_kept_shows_nothing_and_ends_for_who_has_it_open() {
        let mut held = Held::new();
        let (one, two) = (held.terminal(), held.terminal());
        let screens = Screens::default();
        let keep = |held: &Held, kept: u64| screens.keep(held.panes.iter().map(|(&id, pane)| (id, &pane.term)), |id| id == kept);
        assert_eq!(keep(&held, 0), []);
        assert!(screens.screen(one).is_ok() && screens.history(one, 9, 9).is_ok());
        assert_eq!(keep(&held, one), [(one, TermStatus::Failed { message: KEPT.into() })]);
        assert_eq!(keep(&held, one), [], "it is said once");
        assert_eq!((screens.screen(one), screens.history(one, 9, 9)), (Err(TermGone::Failed(KEPT.into())), Err(KEPT.into())));
        assert!(screens.screen(two).is_ok());
        assert_eq!(keep(&held, 0), []);
        assert!(screens.screen(one).is_ok());
        held.panes.remove(&one);
        assert_eq!(keep(&held, 0), [(one, TermStatus::Closed)]);
        assert_eq!(screens.screen(one), Err(TermGone::Closed));
    }
}
