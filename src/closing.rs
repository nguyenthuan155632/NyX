//! Closing panes that run an editor (?5522, `nyx edit`): rather than kill
//! it, NyX sends it its close key (⌘W) so it asks about unsaved changes
//! itself (save, discard, cancel), and the pane closes once it exits.
//!
//! The editors are asked one at a time. While one shows its question it
//! says so with the user variable `ASKING_VAR`; the close waits as long as
//! the question is up, goes on when the editor exits (or leaves the
//! editor mode) and is dropped when the question goes away without an
//! exit (cancelled, or the save failed). An editor that neither exits nor
//! asks within `ANSWER_WAIT` gets the usual confirmation instead.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// What NyX sends an editor to close it: ⌘W as `input::editor_key` sends
/// it.
pub const CLOSE_KEY: &[u8] = b"\x1b[119;9u";

/// The user variable (OSC 1337 SetUserVar) an editor sets while it asks
/// whether to save, and clears when it stops asking without exiting.
pub const ASKING_VAR: &str = "nyx_edit_asking";

/// How long an editor sent the close key has to exit or ask.
pub const ANSWER_WAIT: Duration = Duration::from_secs(2);

/// An editor pane as the close sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditorState {
    /// The pane closed, its program ended, or the editor left (the pane
    /// is no longer in the editor mode).
    pub gone: bool,
    /// The editor shows its question.
    pub asking: bool,
}

/// What to do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Send `CLOSE_KEY` to this pane.
    Send(u64),
    /// This pane's editor started asking: show it.
    Reveal(u64),
    /// Wait for the editors, until this time when given.
    Wait(Option<Instant>),
    /// Every editor exited: close the rest.
    Done,
    /// An editor stopped asking without exiting: the close is off.
    Cancelled,
    /// An editor did neither in time: ask the usual way, then close.
    TimedOut,
}

/// A close waiting for editors to exit.
#[derive(Debug)]
pub struct Closing<T> {
    /// What closes once they have: a pane, a tab, a window or the app.
    pub target: T,
    queue: VecDeque<u64>,
    /// The editor sent the key and when; `None` once it asks.
    current: Option<(u64, Option<Instant>)>,
}

impl<T> Closing<T> {
    /// Close `target` once `editors`, asked in this order, have exited.
    pub fn new(target: T, editors: Vec<u64>) -> Self {
        Closing { target, queue: editors.into(), current: None }
    }

    /// The editor asked now.
    pub fn current(&self) -> Option<u64> {
        self.current.map(|(id, _)| id)
    }

    /// The next thing to do at `now`, given each editor's `state`. Call
    /// again after acting on `Send` or `Reveal`.
    pub fn step(&mut self, now: Instant, state: impl Fn(u64) -> EditorState) -> Step {
        loop {
            let Some((id, sent)) = self.current else {
                match self.queue.pop_front() {
                    None => return Step::Done,
                    Some(id) if state(id).gone => continue,
                    Some(id) => {
                        self.current = Some((id, Some(now)));
                        return Step::Send(id);
                    }
                }
            };
            let s = state(id);
            if s.gone {
                self.current = None;
                continue;
            }
            return match sent {
                Some(_) if s.asking => {
                    self.current = Some((id, None));
                    Step::Reveal(id)
                }
                Some(at) if now >= at + ANSWER_WAIT => Step::TimedOut,
                Some(at) => Step::Wait(Some(at + ANSWER_WAIT)),
                None if s.asking => Step::Wait(None),
                None => Step::Cancelled,
            };
        }
    }

    /// The editors not yet done with: the one asked now and those after.
    pub fn remaining(&self) -> Vec<u64> {
        self.current().into_iter().chain(self.queue.iter().copied()).collect()
    }
}

/// The session as it was when a quit began, before its editors were sent
/// the close key: the editor panes that close while the quit waits, and
/// the last window closing once they all have, must not take their tabs
/// out of what the next start brings back. Saved when the quit completes,
/// dropped when it is called off.
#[derive(Debug)]
pub struct QuitSession<S>(Option<S>);

impl<S> Default for QuitSession<S> {
    fn default() -> Self {
        QuitSession(None)
    }
}

impl<S> QuitSession<S> {
    /// A quit begins: keep the session as it is now. A quit asked again
    /// while one waits keeps the first one's.
    pub fn begin(&mut self, now: impl FnOnce() -> S) {
        if self.0.is_none() {
            self.0 = Some(now());
        }
    }

    /// The quit was called off; true if one was under way.
    pub fn abandon(&mut self) -> bool {
        self.0.take().is_some()
    }

    /// A quit is under way: the last window closing saves the session
    /// rather than clearing it.
    pub fn pending(&self) -> bool {
        self.0.is_some()
    }

    /// The session to save: the one from the start of the quit while one
    /// is under way, else `now()`.
    pub fn to_save<'a>(&'a self, now: impl FnOnce() -> S) -> std::borrow::Cow<'a, S>
    where
        S: Clone,
    {
        match &self.0 {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(now()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn states(list: &[(u64, bool, bool)]) -> HashMap<u64, EditorState> {
        list.iter().map(|&(id, gone, asking)| (id, EditorState { gone, asking })).collect()
    }

    fn step(c: &mut Closing<()>, now: Instant, s: &HashMap<u64, EditorState>) -> Step {
        c.step(now, |id| s.get(&id).copied().unwrap_or(EditorState { gone: true, asking: false }))
    }

    #[test]
    fn unmodified_editors_exit_and_the_close_goes_on() {
        let t = Instant::now();
        let mut c = Closing::new((), vec![1, 2]);
        let mut s = states(&[(1, false, false), (2, false, false)]);
        assert_eq!(step(&mut c, t, &s), Step::Send(1));
        assert_eq!(step(&mut c, t, &s), Step::Wait(Some(t + ANSWER_WAIT)));
        s.insert(1, EditorState { gone: true, asking: false });
        assert_eq!(step(&mut c, t, &s), Step::Send(2));
        s.remove(&2);
        assert_eq!(step(&mut c, t, &s), Step::Done);
    }

    #[test]
    fn a_modified_editor_is_shown_and_waited_for_as_long_as_it_asks() {
        let t = Instant::now();
        let mut c = Closing::new((), vec![1, 2]);
        let mut s = states(&[(1, false, false), (2, false, false)]);
        assert_eq!(step(&mut c, t, &s), Step::Send(1));
        s.insert(1, EditorState { gone: false, asking: true });
        assert_eq!(step(&mut c, t, &s), Step::Reveal(1));
        // No time limit while the question is up.
        let later = t + ANSWER_WAIT * 100;
        assert_eq!(step(&mut c, later, &s), Step::Wait(None));
        assert_eq!(c.remaining(), [1, 2]);
        // Saved or discarded: it exits, the next one is asked.
        s.insert(1, EditorState { gone: true, asking: true });
        assert_eq!(step(&mut c, later, &s), Step::Send(2));
        s.insert(2, EditorState { gone: false, asking: true });
        assert_eq!(step(&mut c, later, &s), Step::Reveal(2));
        s.insert(2, EditorState { gone: true, asking: false });
        assert_eq!(step(&mut c, later, &s), Step::Done);
    }

    #[test]
    fn cancelling_in_one_editor_drops_the_whole_close() {
        let t = Instant::now();
        let mut c = Closing::new((), vec![1, 2]);
        let mut s = states(&[(1, false, true), (2, false, false)]);
        // Already asking (a close asked before): shown at once.
        assert_eq!(step(&mut c, t, &s), Step::Send(1));
        assert_eq!(step(&mut c, t, &s), Step::Reveal(1));
        s.insert(1, EditorState { gone: false, asking: false });
        assert_eq!(step(&mut c, t, &s), Step::Cancelled);
    }

    #[test]
    fn an_editor_that_neither_exits_nor_asks_times_out() {
        let t = Instant::now();
        let mut c = Closing::new((), vec![7]);
        let s = states(&[(7, false, false)]);
        assert_eq!(step(&mut c, t, &s), Step::Send(7));
        assert_eq!(step(&mut c, t + ANSWER_WAIT / 2, &s), Step::Wait(Some(t + ANSWER_WAIT)));
        assert_eq!(step(&mut c, t + ANSWER_WAIT, &s), Step::TimedOut);
        assert_eq!(c.remaining(), [7]);
    }

    #[test]
    fn editors_already_gone_are_skipped() {
        let t = Instant::now();
        let mut c = Closing::new((), vec![1, 2, 3]);
        let s = states(&[(2, false, false)]);
        assert_eq!(step(&mut c, t, &s), Step::Send(2));
        let mut c = Closing::new((), vec![]);
        assert_eq!(step(&mut c, t, &s), Step::Done);
    }

    #[test]
    fn the_close_key_is_cmd_w_as_editors_get_it() {
        use winit::keyboard::{Key, ModifiersState};
        let mode = nyx_vt::TermMode::EDITOR | nyx_vt::TermMode::ALT_SCREEN;
        let w = Key::Character("w".into());
        assert_eq!(
            crate::input::editor_key(mode, &w, Some("w"), ModifiersState::SUPER).as_deref(),
            Some(CLOSE_KEY)
        );
    }

    #[test]
    fn a_quit_saves_the_session_from_before_its_editors_closed() {
        let mut q: QuitSession<Vec<&str>> = QuitSession::default();
        // No quit: what is open now.
        assert!(!q.pending());
        assert_eq!(*q.to_save(|| vec!["shell"]), ["shell"]);
        // ⌘Q with two editors open: they close one by one, the session
        // saved meanwhile and at the end is the one from the start.
        q.begin(|| vec!["shell", "editor a", "editor b"]);
        assert!(q.pending());
        assert_eq!(*q.to_save(|| vec!["shell", "editor b"]), ["shell", "editor a", "editor b"]);
        // Asked again while it waits: the first one stays.
        q.begin(|| vec!["shell"]);
        assert_eq!(*q.to_save(Vec::new), ["shell", "editor a", "editor b"]);
        // Called off (cancelled in an editor): back to what is open.
        assert!(q.abandon());
        assert!(!q.pending() && !q.abandon());
        assert_eq!(*q.to_save(|| vec!["shell", "editor b"]), ["shell", "editor b"]);
    }
}
