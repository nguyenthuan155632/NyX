//! What a page says or asks with `alert`, `confirm` and `prompt`, and
//! whether it may be left when it wants that asked: one at a time, the others in line behind it. The page stands still until it is
//! answered. Plain state, so it can be tested without a window; `ui`'s
//! `webextras` draws it.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::tabs::Rename;
use crate::ui::webextras::{Dialog, DialogKind};
use crate::webview::browser::{self, Answer};

/// Most characters of the text typed as an answer.
const TYPED: usize = 4_000;
/// How long a dialog is shown before OK answers it: ↩ meant for the page
/// must not land on what came up under it.
const READ_FIRST: Duration = Duration::from_millis(500);
/// How long a load the person asked for may take to begin.
const BEGINS: Duration = Duration::from_secs(1);

/// An answer for WebKit: the dialog's number, and what is said.
pub type Told = (u64, Answer);

struct Asked {
    id: u64,
    host: String,
    message: String,
    kind: browser::Dialog,
    field: Rename,
    /// The box that stops further ones is offered.
    more: bool,
    /// When it was first on screen.
    seen: Option<Instant>,
}

/// The dialogs of one pane's page.
#[derive(Default)]
pub struct Dialogs {
    asked: VecDeque<Asked>,
    /// The first of them, as it is drawn.
    shown: Dialog,
    /// How many the page had since it came.
    count: usize,
    /// "Stop this page asking", as ticked in the one shown.
    stop: bool,
    /// The person asked for no more: the rest are answered at once.
    stopped: bool,
    /// They said so as they chose to stay: the page does not leave by itself
    /// either.
    held: bool,
    /// Since when the person is on their way to another page: the same until
    /// it is known what came of that.
    leaving: Option<Instant>,
}

impl Dialogs {
    /// The page asks. The answer, when the person is not to be bothered.
    /// `theirs`: the page is to be left as the person goes elsewhere, and not by
    /// its own doing, which counts as its asking.
    pub fn ask(&mut self, id: u64, host: String, kind: browser::Dialog, message: String, default: &str, theirs: bool) -> Option<Told> {
        // Whether to leave is asked on the way out too: that is when it
        // matters. A page can have it asked again and again too, by going
        // off itself or with a frame in it.
        let leave = kind == browser::Dialog::Leave;
        if self.stopped && self.held && leave && !theirs {
            return Some((id, Answer::Cancel));
        }
        if self.stopped || (self.leaving.is_some() && !leave) {
            return Some((id, unheard(kind)));
        }
        let before = self.count;
        self.count += usize::from(!theirs);
        // Typed in, so that it holds only what a line of text can.
        let mut field = Rename::new("", true).holding(TYPED);
        field.insert(default);
        field.select_all();
        self.asked.push_back(Asked { id, host, message, kind, field, more: before > 0, seen: None });
        self.refresh();
        None
    }

    pub fn is_empty(&self) -> bool {
        self.asked.is_empty()
    }

    /// The one to draw.
    pub fn shown(&self) -> Option<&Dialog> {
        (!self.is_empty()).then_some(&self.shown)
    }

    /// The field of a prompt.
    pub fn field_mut(&mut self) -> Option<&mut Rename> {
        self.asked.front_mut().filter(|a| a.kind == browser::Dialog::Prompt).map(|a| &mut a.field)
    }

    pub fn takes_text(&self) -> bool {
        self.asked.front().is_some_and(|a| a.kind == browser::Dialog::Prompt)
    }

    /// The one shown is on screen.
    pub fn seen(&mut self, now: Instant) {
        if let Some(asked) = self.asked.front_mut() {
            asked.seen.get_or_insert(now);
        }
    }

    /// The box "Stop this page asking" was clicked.
    pub fn tick(&mut self) {
        self.stop ^= self.asked.front().is_some_and(|a| a.more);
        self.refresh();
    }

    /// The person answers the one shown, with OK or not: what to tell WebKit,
    /// about the others too when they are to stop. Nothing for an OK that
    /// came before it could be read.
    pub fn answer(&mut self, ok: bool, now: Instant) -> Vec<Told> {
        let ready = |a: &Asked| !ok || a.seen.is_some_and(|at| now >= at + READ_FIRST);
        if !self.asked.front().is_some_and(ready) {
            return Vec::new();
        }
        let Some(asked) = self.asked.pop_front() else {
            return Vec::new();
        };
        let answer = match (ok, asked.kind) {
            (true, browser::Dialog::Prompt) => Answer::Text(asked.field.text),
            (true, _) => Answer::Ok,
            // The page stays.
            (false, browser::Dialog::Leave) => Answer::Cancel,
            (false, kind) => unheard(kind),
        };
        let mut told = vec![(asked.id, answer)];
        if std::mem::take(&mut self.stop) {
            self.stopped = true;
            self.held = asked.kind == browser::Dialog::Leave && !ok;
            told.append(&mut self.cancel());
        }
        self.refresh();
        told
    }

    /// Answers all there are with Cancel.
    pub fn cancel(&mut self) -> Vec<Told> {
        self.stop = false;
        let told = self.asked.drain(..).map(|a| (a.id, unheard(a.kind))).collect();
        self.refresh();
        told
    }

    /// The person goes to another page: what this one asks is cancelled, and
    /// it asks no more on its way out, or it could hold them back. If it was
    /// to be left already, that ends: the new way out asks for itself.
    pub fn leave(&mut self, now: Instant) -> Vec<Told> {
        if !self.is_empty() {
            self.leaving = Some(now);
        }
        let on_way: Vec<u64> = self.asked.iter().filter(|a| a.kind == browser::Dialog::Leave).map(|a| a.id).collect();
        let mut told = self.cancel();
        for (_, answer) in told.iter_mut().filter(|(id, _)| on_way.contains(id)) {
            *answer = Answer::Cancel;
        }
        told
    }

    /// The one shown asks whether to leave the page.
    pub fn asks_to_leave(&self) -> bool {
        self.asked.front().is_some_and(|a| a.kind == browser::Dialog::Leave)
    }

    /// WebKit answered `id` by itself: its page is gone. Whether it was here.
    pub fn withdrawn(&mut self, id: u64) -> bool {
        let before = self.asked.len();
        let first = self.asked.front().map(|a| a.id);
        self.asked.retain(|a| a.id != id);
        if first == Some(id) {
            self.stop = false;
        }
        self.refresh();
        self.asked.len() != before
    }

    /// Another page is there: it may ask again.
    pub fn new_page(&mut self) {
        self.count = self.asked.len();
        self.stopped = false;
        self.held = false;
        self.stays();
    }

    /// The page stays after all. What it was told holds: it could have made
    /// the navigation that failed itself, to be allowed to ask again.
    pub fn stays(&mut self) {
        self.leaving = None;
    }

    /// Nothing loads. Not every way out ends with news of it: going back
    /// within a page, a load that was stopped and one that became a file have
    /// none. So the page stays, unless the load has yet to begin.
    pub fn at_rest(&mut self, now: Instant) {
        self.leaving.take_if(|since| now.saturating_duration_since(*since) >= BEGINS);
    }

    /// What is drawn says what the field holds, also what an input method
    /// composes in it.
    pub fn refresh(&mut self) {
        let Some(asked) = self.asked.front() else {
            self.shown = Dialog::default();
            return;
        };
        self.shown.host.clone_from(&asked.host);
        self.shown.message.clone_from(&asked.message);
        self.shown.stop = asked.more.then_some(self.stop);
        self.shown.kind = match asked.kind {
            browser::Dialog::Alert => DialogKind::Alert,
            browser::Dialog::Confirm => DialogKind::Confirm,
            browser::Dialog::Leave => DialogKind::Leave,
            browser::Dialog::Prompt => DialogKind::Prompt(asked.field.view()),
        };
    }
}

/// The answer to a dialog nobody says yes to. An alert has only one. A page
/// that cannot ask whether to leave it is left, as the person wanted: else
/// they would be held there and not know why.
fn unheard(kind: browser::Dialog) -> Answer {
    if matches!(kind, browser::Dialog::Alert | browser::Dialog::Leave) { Answer::Ok } else { Answer::Cancel }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser::Dialog::{Alert, Confirm, Leave, Prompt};

    fn ask(d: &mut Dialogs, id: u64, kind: browser::Dialog, default: &str) -> Option<Told> {
        d.ask(id, "a.test".into(), kind, format!("Message {id}"), default, false)
    }

    /// Whether to leave the page for where the person goes.
    fn goes(d: &mut Dialogs, id: u64) -> Option<Told> {
        d.ask(id, "a.test".into(), Leave, String::new(), "", true)
    }

    /// Shown, and read before it is answered.
    fn answer(d: &mut Dialogs, ok: bool) -> Vec<Told> {
        let now = Instant::now();
        d.seen(now);
        d.answer(ok, now + READ_FIRST)
    }

    #[test]
    fn one_shows_at_a_time_in_order() {
        let mut d = Dialogs::default();
        assert!(d.is_empty() && d.shown().is_none() && !d.takes_text());
        assert_eq!(ask(&mut d, 1, Alert, ""), None);
        assert_eq!(ask(&mut d, 2, Confirm, ""), None);
        assert_eq!(ask(&mut d, 3, Prompt, "red"), None);
        let shown = d.shown().unwrap();
        assert_eq!((shown.message.as_str(), shown.stop), ("Message 1", None), "the first is no nuisance");
        assert_eq!(answer(&mut d, false), [(1, Answer::Ok)], "an alert has only OK");
        assert_eq!(d.shown().unwrap().stop, Some(false));
        assert_eq!(answer(&mut d, false), [(2, Answer::Cancel)]);
        assert!(d.takes_text());
        assert_eq!(answer(&mut d, true), [(3, Answer::Text("red".into()))]);
        assert!(d.is_empty() && answer(&mut d, true).is_empty());
    }

    #[test]
    fn ok_waits_until_it_could_be_read() {
        let (mut d, now) = (Dialogs::default(), Instant::now());
        ask(&mut d, 1, Confirm, "");
        assert!(d.answer(true, now).is_empty(), "not on screen yet");
        d.seen(now);
        assert!(d.answer(true, now + READ_FIRST / 2).is_empty());
        d.seen(now + READ_FIRST / 2);
        assert_eq!(d.answer(true, now + READ_FIRST), [(1, Answer::Ok)]);
        ask(&mut d, 2, Confirm, "");
        assert_eq!(d.answer(false, now), [(2, Answer::Cancel)], "no is always safe");
    }

    #[test]
    fn a_prompt_is_typed_in() {
        let mut d = Dialogs::default();
        ask(&mut d, 1, Prompt, "one\ntwo");
        let field = d.field_mut().unwrap();
        assert_eq!((field.text.as_str(), field.all), ("onetwo", true), "one line, selected");
        field.insert("blue");
        field.preedit = "x".into();
        d.refresh();
        let Some(Dialog { kind: DialogKind::Prompt(edit), .. }) = d.shown() else { panic!() };
        assert_eq!(edit.text, "bluex");
        d.field_mut().unwrap().preedit.clear();
        assert_eq!(answer(&mut d, true), [(1, Answer::Text("blue".into()))]);
        ask(&mut d, 2, Confirm, "");
        assert!(d.field_mut().is_none());
    }

    #[test]
    fn a_page_told_to_stop_asks_no_more_until_the_next() {
        let mut d = Dialogs::default();
        ask(&mut d, 1, Alert, "");
        d.tick();
        assert_eq!(d.shown().unwrap().stop, None, "not offered yet");
        answer(&mut d, true);
        for id in 2..5 {
            ask(&mut d, id, Confirm, "");
        }
        d.tick();
        assert_eq!(d.shown().unwrap().stop, Some(true));
        assert_eq!(answer(&mut d, true), [(2, Answer::Ok), (3, Answer::Cancel), (4, Answer::Cancel)]);
        assert_eq!(ask(&mut d, 5, Alert, ""), Some((5, Answer::Ok)));
        assert_eq!(ask(&mut d, 6, Prompt, "x"), Some((6, Answer::Cancel)));
        // A navigation that failed is not another page.
        d.stays();
        assert_eq!(ask(&mut d, 8, Alert, ""), Some((8, Answer::Ok)));
        d.new_page();
        assert_eq!(ask(&mut d, 7, Confirm, ""), None);
        assert_eq!(d.shown().unwrap().stop, None);
    }

    #[test]
    fn whether_to_leave_a_page_is_asked_each_time() {
        let (mut d, now) = (Dialogs::default(), Instant::now());
        ask(&mut d, 1, Leave, "");
        assert!(d.asks_to_leave() && !d.takes_text());
        assert_eq!((d.shown().unwrap().kind.clone(), d.shown().unwrap().stop), (DialogKind::Leave, None));
        assert_eq!(answer(&mut d, false), [(1, Answer::Cancel)], "it stays");
        d.new_page();
        // The person goes elsewhere, twice: that is not the page's asking.
        for id in [1, 2] {
            assert!(d.leave(now).is_empty());
            goes(&mut d, id);
            assert_eq!(d.shown().unwrap().stop, None);
            assert_eq!(answer(&mut d, false), [(id, Answer::Cancel)]);
            d.stays();
        }
        ask(&mut d, 3, Confirm, "");
        assert_eq!(d.shown().unwrap().stop, None, "the page's first");
        // Another address while the page asks something: whether to leave is
        // still asked, the rest is not.
        assert_eq!(d.leave(now), [(3, Answer::Cancel)]);
        assert_eq!(ask(&mut d, 4, Confirm, ""), Some((4, Answer::Cancel)));
        assert_eq!(goes(&mut d, 5), None);
        // And another while that is open: the first way out ends.
        assert_eq!(d.leave(now), [(5, Answer::Cancel)]);
        assert_eq!(goes(&mut d, 6), None);
        // No room to ask in: it is left.
        assert_eq!(d.cancel(), [(6, Answer::Ok)]);
        d.stays();
        ask(&mut d, 7, Alert, "");
        d.tick();
        answer(&mut d, true);
        assert_eq!(ask(&mut d, 8, Leave, ""), Some((8, Answer::Ok)), "it is to ask no more");
    }

    #[test]
    fn a_page_that_keeps_wanting_to_go_can_be_stopped() {
        let (mut d, now) = (Dialogs::default(), Instant::now());
        for stay in [true, false] {
            d.new_page();
            ask(&mut d, 1, Leave, "");
            assert_eq!(d.shown().unwrap().stop, None);
            answer(&mut d, !stay);
            ask(&mut d, 2, Leave, "");
            assert_eq!(d.shown().unwrap().stop, Some(false), "the page's second");
            d.tick();
            let said = if stay { Answer::Cancel } else { Answer::Ok };
            assert_eq!(answer(&mut d, !stay), [(2, said.clone())]);
            // The answer holds for what the page does by itself.
            assert_eq!(ask(&mut d, 3, Leave, ""), Some((3, said.clone())));
            assert_eq!(ask(&mut d, 4, Confirm, ""), Some((4, Answer::Cancel)));
            // Where the person goes themselves it holds nobody back.
            // What the page or a frame asked just before is still its own.
            d.leave(now);
            assert_eq!(ask(&mut d, 5, Leave, ""), Some((5, said.clone())));
            assert_eq!(goes(&mut d, 6), Some((6, Answer::Ok)));
            assert_eq!(ask(&mut d, 7, Leave, ""), Some((7, said)));
        }
        // They went, and nothing was asked then: what comes later is the page's.
        d.new_page();
        d.leave(now);
        ask(&mut d, 8, Leave, "");
        answer(&mut d, false);
        ask(&mut d, 9, Leave, "");
        assert_eq!(d.shown().unwrap().stop, Some(false));
    }

    #[test]
    fn leaving_a_page_ends_its_dialogs() {
        let mut d = Dialogs::default();
        let now = Instant::now();
        assert!(d.leave(now).is_empty());
        assert_eq!(ask(&mut d, 1, Confirm, ""), None, "a page that asked nothing may still ask");
        ask(&mut d, 2, Alert, "");
        assert_eq!(d.leave(now), [(1, Answer::Cancel), (2, Answer::Ok)]);
        assert_eq!(ask(&mut d, 3, Confirm, ""), Some((3, Answer::Cancel)));
        // Nothing told what came of it, as after going back within a page.
        d.at_rest(now);
        assert!(ask(&mut d, 8, Confirm, "").is_some(), "the load has yet to begin");
        d.at_rest(now + BEGINS);
        assert_eq!(ask(&mut d, 9, Confirm, ""), None);
        d.leave(now);
        d.stays();
        assert_eq!(ask(&mut d, 7, Confirm, ""), None, "it is still there");
        assert_eq!(d.shown().unwrap().stop, Some(false), "and asked before");
        d.new_page();
        d.cancel();
        ask(&mut d, 4, Confirm, "");
        ask(&mut d, 5, Confirm, "");
        assert!(d.withdrawn(4) && !d.withdrawn(4));
        assert_eq!(d.shown().unwrap().message, "Message 5");
        // The room is gone: cancelled, but the page may ask again.
        assert_eq!(d.cancel(), [(5, Answer::Cancel)]);
        assert_eq!(ask(&mut d, 6, Confirm, ""), None);
    }
}
