//! Closing panes that run an editor (?5522, `nyx edit`): rather than kill
//! it, NyX sends it its close key (⌘W) so it asks about unsaved changes
//! itself (save, discard, cancel), and the pane closes once it exits.
//!
//! The editors are asked one at a time. While one shows its question it
//! says so with the user variable `ASKING_VAR`; the close waits as long as
//! the question is up, goes on when the editor exits (or leaves the
//! editor mode) and is dropped when the question goes away without an
//! exit (cancelled, or the save failed). An editor that neither exits nor
//! asks within `ANSWER_WAIT` gets the usual confirmation instead. The same
//! close asked for again while an editor's question is up gets NyX's own
//! confirmation too: a question nobody can answer (the editor was killed
//! at it) cannot hold the close forever.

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
    /// The pane closed, its program ended, or the editor left (see
    /// `editor_gone`).
    pub gone: bool,
    /// The editor shows its question.
    pub asking: bool,
}

/// Whether a pane no longer runs an editor that can answer the close
/// key: its program `ended`, it left the editor mode, or the shell is back
/// in the foreground (`shell_in_front`, only known for a pane that runs a
/// shell: the editor was killed, or a `cat` printed the editor mode).
pub fn editor_gone(ended: bool, editor_mode: bool, shell_in_front: bool) -> bool {
    ended || !editor_mode || shell_in_front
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
    /// The same close was asked for again while this pane's editor asks:
    /// confirm with NyX's own sheet, then close; declined, keep waiting.
    Insisted(u64),
}

/// A close waiting for editors to exit.
#[derive(Debug)]
pub struct Closing<T> {
    /// What closes once they have: a pane, a tab, a window or the app.
    pub target: T,
    queue: VecDeque<u64>,
    /// The editor sent the key and when; `None` once it asks.
    current: Option<(u64, Option<Instant>)>,
    /// Every pane of the target when the close began.
    panes: Vec<u64>,
    /// The panes asked about: the editors, and those whose running
    /// programs were confirmed. Sorted.
    asked: Vec<u64>,
    /// The close was asked for again while an editor asks.
    insisted: bool,
}

impl<T> Closing<T> {
    /// Close `target` once `editors`, asked in this order, have exited.
    pub fn new(target: T, editors: Vec<u64>) -> Self {
        let mut panes = editors.clone();
        panes.sort_unstable();
        panes.dedup();
        let asked = panes.clone();
        Closing { target, queue: editors.into(), current: None, panes, asked, insisted: false }
    }

    /// These panes' running programs were confirmed when the close began.
    pub fn with_asked(mut self, panes: impl IntoIterator<Item = u64>) -> Self {
        self.asked.extend(panes);
        self.asked.sort_unstable();
        self.asked.dedup();
        self
    }

    /// The target had these panes when the close began (the editors are
    /// among them).
    pub fn with_panes(mut self, panes: impl IntoIterator<Item = u64>) -> Self {
        self.panes.extend(panes);
        self.panes.sort_unstable();
        self.panes.dedup();
        self
    }

    /// The panes in `now` that the target did not have when the close
    /// began: opened while it waited, they have not been asked about.
    pub fn opened_since(&self, now: impl IntoIterator<Item = u64>) -> Vec<u64> {
        now.into_iter().filter(|id| self.panes.binary_search(id).is_err()).collect()
    }

    /// The panes asked about.
    pub fn asked(&self) -> &[u64] {
        &self.asked
    }

    /// The panes in `now` not asked about: opened while the close waited,
    /// or idle when it began (a program or an editor may have started in
    /// them since).
    pub fn not_asked(&self, now: impl IntoIterator<Item = u64>) -> Vec<u64> {
        now.into_iter().filter(|id| self.asked.binary_search(id).is_err()).collect()
    }

    /// The same close was asked for again. True if it waits on an editor's
    /// question: the next step is `Insisted`. Otherwise nothing changes.
    pub fn insist(&mut self) -> bool {
        self.insisted = matches!(self.current, Some((_, None)));
        self.insisted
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
                self.insisted = false;
                continue;
            }
            return match sent {
                Some(_) if s.asking => {
                    self.current = Some((id, None));
                    Step::Reveal(id)
                }
                Some(at) if now >= at + ANSWER_WAIT => Step::TimedOut,
                Some(at) => Step::Wait(Some(at + ANSWER_WAIT)),
                None if s.asking && std::mem::take(&mut self.insisted) => Step::Insisted(id),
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
    fn asked_again_while_an_editor_asks_falls_back_to_the_sheet() {
        let t = Instant::now();
        let mut c = Closing::new((), vec![1, 2]);
        let mut s = states(&[(1, false, false), (2, false, false)]);
        // Asked again before the first editor answers or asks: nothing
        // changes, the time limit still holds.
        assert_eq!(step(&mut c, t, &s), Step::Send(1));
        assert!(!c.insist());
        assert_eq!(step(&mut c, t, &s), Step::Wait(Some(t + ANSWER_WAIT)));
        s.insert(1, EditorState { gone: false, asking: true });
        assert_eq!(step(&mut c, t, &s), Step::Reveal(1));
        let later = t + ANSWER_WAIT * 100;
        assert_eq!(step(&mut c, later, &s), Step::Wait(None));
        // ⌘Q again while the question is up: NyX asks itself.
        assert!(c.insist());
        assert_eq!(step(&mut c, later, &s), Step::Insisted(1));
        // Declined: wait for the editor as before.
        assert_eq!(step(&mut c, later, &s), Step::Wait(None));
        assert_eq!(c.remaining(), [1, 2]);
        // An editor that exits after being insisted on clears it.
        assert!(c.insist());
        s.insert(1, EditorState { gone: true, asking: true });
        assert_eq!(step(&mut c, later, &s), Step::Send(2));
        assert_eq!(step(&mut c, later, &s), Step::Wait(Some(later + ANSWER_WAIT)));
    }

    #[test]
    fn a_pane_back_at_its_shell_runs_no_editor() {
        // Still in the editor mode, but the shell is in front: the editor
        // was killed at its question, or `cat` printed the mode.
        assert!(editor_gone(false, true, true));
        assert!(editor_gone(false, false, false));
        assert!(editor_gone(true, true, false));
        assert!(!editor_gone(false, true, false));
    }

    #[test]
    fn panes_opened_while_a_close_waits_are_found() {
        let c = Closing::new((), vec![3, 1]).with_panes([1, 2, 3, 2]);
        assert_eq!(c.opened_since([1, 2, 3]), Vec::<u64>::new());
        assert_eq!(c.opened_since([2, 9, 3, 7]), [9, 7]);
        // The editors count among the panes even when not given again.
        let c = Closing::new((), vec![5]);
        assert_eq!(c.opened_since([5, 6]), [6]);
    }

    #[test]
    fn panes_idle_when_the_close_began_are_asked_about_again() {
        // Editor 3, a confirmed build in 2, 1 idle; 9 opened meanwhile.
        let c = Closing::new((), vec![3]).with_panes([1, 2, 3]).with_asked([2]);
        assert_eq!(c.not_asked([1, 2, 3, 9]), [1, 9]);
        assert_eq!(c.opened_since([1, 2, 3, 9]), [9]);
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

    /// How an editor pane behaves once sent the close key, for `run`.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Ed {
        /// Unmodified: exits.
        Clean,
        /// Modified: asks, then the user saves or discards (it exits).
        AsksThenExits,
        /// Modified: asks, then the user presses Esc.
        AsksThenCancels,
        /// Modified: asks, then crashes (its panic hook leaves the mode).
        AsksThenCrashes,
        /// Busy: does nothing with the key.
        Ignores,
        /// Already asking before the close (the user pressed ⌘W in it).
        AlreadyAsking,
        /// Still marked as asking, and nothing in it will ever answer: the
        /// editor was killed at its question where NyX cannot tell (behind
        /// ssh, say).
        StaleAsking,
    }

    #[derive(Debug, PartialEq)]
    enum End {
        Done,
        Cancelled,
        TimedOut,
        /// Closed after the user asked again and confirmed NyX's sheet.
        Insisted,
        /// Still waiting after an hour with nothing left to happen.
        Stuck,
    }

    /// Runs a close of editors behaving as `eds`, to its end. A user who
    /// sees nothing happen for ten minutes asks for the close again.
    fn run(eds: &[Ed]) -> (End, Vec<Step>) {
        let t0 = Instant::now();
        let mut now = t0;
        let ids: Vec<u64> = (1..=eds.len() as u64).collect();
        let mut st: HashMap<u64, EditorState> = ids
            .iter()
            .map(|&id| {
                let asking = matches!(eds[id as usize - 1], Ed::AlreadyAsking | Ed::StaleAsking);
                (id, EditorState { gone: false, asking })
            })
            .collect();
        // Things that will happen: (when, id, new state).
        let mut pending: Vec<(Instant, u64, EditorState)> = Vec::new();
        let mut c = Closing::new((), ids.clone());
        let mut log = Vec::new();
        let answer = Duration::from_secs(5);
        loop {
            let s = st.clone();
            let step = step(&mut c, now, &s);
            log.push(step);
            match step {
                Step::Send(id) => {
                    assert!(!st[&id].gone, "sent to a gone editor");
                    let soon = now + Duration::from_millis(50);
                    match eds[id as usize - 1] {
                        Ed::Clean => pending.push((soon, id, EditorState { gone: true, asking: false })),
                        Ed::AsksThenExits | Ed::AsksThenCancels | Ed::AsksThenCrashes => {
                            pending.push((soon, id, EditorState { gone: false, asking: true }))
                        }
                        Ed::AlreadyAsking | Ed::Ignores | Ed::StaleAsking => {}
                    }
                }
                Step::Reveal(id) => {
                    let after = now + answer;
                    let next = match eds[id as usize - 1] {
                        Ed::AsksThenExits | Ed::AlreadyAsking => EditorState { gone: true, asking: true },
                        Ed::AsksThenCancels => EditorState { gone: false, asking: false },
                        Ed::AsksThenCrashes => EditorState { gone: true, asking: false },
                        // Nothing on screen to answer.
                        Ed::StaleAsking => continue,
                        Ed::Clean | Ed::Ignores => unreachable!(),
                    };
                    pending.push((after, id, next));
                }
                Step::Wait(due) => {
                    pending.sort_by_key(|p| p.0);
                    let to = match (pending.first().map(|p| p.0), due) {
                        (Some(a), Some(b)) => a.min(b),
                        (Some(a), None) | (None, Some(a)) => a,
                        (None, None) => {
                            if now - t0 >= Duration::from_secs(3600) {
                                return (End::Stuck, log);
                            }
                            now += Duration::from_secs(600);
                            c.insist();
                            continue;
                        }
                    };
                    now = to.max(now);
                    while pending.first().is_some_and(|p| p.0 <= now) {
                        let (_, id, s) = pending.remove(0);
                        st.insert(id, s);
                    }
                }
                Step::Done => {
                    assert!(st.values().all(|s| s.gone), "done with an editor still open: {st:?}");
                    return (End::Done, log);
                }
                Step::Cancelled => return (End::Cancelled, log),
                Step::TimedOut => return (End::TimedOut, log),
                Step::Insisted(_) => return (End::Insisted, log),
            }
            assert!(log.len() < 1000, "no progress: {log:?}");
        }
    }

    #[test]
    fn every_mix_of_two_and_three_editors_ends() {
        use Ed::*;
        let all = [Clean, AsksThenExits, AsksThenCancels, AsksThenCrashes, Ignores, AlreadyAsking];
        for a in all {
            for b in all {
                for cc in all {
                    let eds = [a, b, cc];
                    let (end, log) = run(&eds);
                    let expect = match eds.iter().find(|e| !matches!(e, Clean | AsksThenExits | AsksThenCrashes | AlreadyAsking)) {
                        None => End::Done,
                        Some(AsksThenCancels) => End::Cancelled,
                        Some(Ignores) => End::TimedOut,
                        Some(_) => unreachable!(),
                    };
                    assert_eq!(end, expect, "{eds:?}: {log:?}");
                }
            }
        }
    }

    /// An editor killed at its question where NyX cannot see it (the pane
    /// still in the editor mode, the asking flag still set): asking for
    /// the close again gets NyX's own confirmation, so NyX can still quit.
    #[test]
    fn a_stale_asking_flag_does_not_block_closing_forever() {
        let (end, log) = run(&[Ed::StaleAsking]);
        assert_eq!(end, End::Insisted, "{log:?}");
        let (end, log) = run(&[Ed::Clean, Ed::StaleAsking, Ed::Clean]);
        assert_eq!(end, End::Insisted, "{log:?}");
    }
}
