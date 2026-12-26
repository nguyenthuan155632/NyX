//! What is said into a draft, with made-up transcripts: no microphone, no
//! service and no window.

use nyx_vt::{Config, Point, Terminal};
use winit::event::Ime;

use super::*;
use crate::pilot::destination::Job;
use crate::pilot::{Agent, AgentKind, Dest, Edit, Next, Picked, Slot};

const LATER: Duration = Duration::from_secs(2);

/// A draft, and the sessions that are begun for it.
struct Talking {
    pilot: Pilot,
    now: Instant,
    ids: u64,
}

impl Talking {
    fn new(typed: &str) -> Self {
        let mut pilot = Pilot::new();
        pilot.edit(Edit::Insert(typed.into()));
        Self { pilot, now: Instant::now(), ids: 0 }
    }

    /// The service listens, for the session that is begun.
    fn begin(&mut self, mode: Mode) -> u64 {
        self.ids += 1;
        assert_eq!(self.pilot.listen(self.ids, mode), Do::Start(self.ids, mode));
        assert_eq!(self.pilot.mic(), Mic::Starting);
        self.tell(self.ids, Event::Listening);
        assert_eq!((self.pilot.mic(), self.pilot.talks()), (Mic::Listening, true));
        self.ids
    }

    /// Fn is let go.
    fn release(&mut self) {
        assert_eq!(self.pilot.let_go(Talk::Finish, self.now), Do::Finish);
        assert!(!self.pilot.talks());
    }

    fn hold(&mut self) -> u64 {
        self.begin(Mode::Held)
    }

    fn tell(&mut self, id: u64, event: Event) -> Heard {
        self.pilot.hear(id, event, self.now).expect("it is for this draft")
    }

    fn partial(&mut self, id: u64, text: &str) {
        assert_eq!(self.tell(id, Event::Partial(text.into())), Heard { does: Do::Nothing, says: None, next: false });
    }

    fn done(&mut self, id: u64, text: &str) -> Heard {
        self.tell(id, Event::Committed(text.into()))
    }

    fn over(&mut self, id: u64) -> Heard {
        self.tell(id, Event::Stopped(Reason::Asked))
    }

    /// What is final, and what shows.
    fn texts(&self) -> (String, String) {
        (self.pilot.draft().text.clone(), self.pilot.view().text)
    }

    fn typed(&self) -> &str {
        &self.pilot.draft().text
    }

    fn edit(&mut self, edits: &[Edit]) {
        edits.iter().for_each(|edit| self.pilot.edit(edit.clone()));
    }

    fn insert(&mut self, text: &str) {
        self.pilot.edit(Edit::Insert(text.into()));
    }
}

/// The part of the field with a line under it.
fn marked(pilot: &Pilot) -> Option<String> {
    let view = pilot.view();
    view.preedit.map(|(a, b)| view.text[a..b].to_string())
}

#[test]
fn vietnamese_and_english_go_in_the_draft_as_they_were_said() {
    for said in ["Giải thích vì sao test này fail.", "Move this button to the right.", "Gia\u{309}i thi\u{301}ch vi\u{300} sao, đ\u{1b0}\u{1ee3}c kho\u{302}ng?"] {
        let mut t = Talking::new("");
        let id = t.hold();
        t.release();
        assert_eq!(t.pilot.mic(), Mic::Ending);
        assert_eq!(t.done(id, said), Heard { does: Do::Nothing, says: None, next: false });
        assert_eq!(t.typed(), said);
        assert_eq!(t.pilot.mic(), Mic::Off, "nothing more is waited for");
        t.over(id);
        // The caret is after it, and typing goes on there.
        t.insert(" ok");
        assert_eq!(t.typed(), format!("{said} ok"));
    }
}

#[test]
fn what_is_heard_otherwise_takes_the_place_of_what_was_heard_before() {
    let mut t = Talking::new("Xem");
    let id = t.hold();
    for heard in ["lam", "làm nút", "Làm nút A", "Làm nút A giống nút", "Làm nút A giống nút B"] {
        t.partial(id, heard);
        // It shows, underlined, and is not in the draft before it is final.
        assert_eq!(t.texts(), ("Xem".into(), format!("Xem {heard}")));
        assert_eq!(marked(&t.pilot).as_deref(), Some(heard));
        assert_eq!(t.pilot.view().caret, t.pilot.view().text.len());
    }
    // Of a letter that comes apart from its accent nothing is left over.
    t.partial(id, "La\u{300}m nu\u{301}t A");
    assert_eq!(t.texts().1, "Xem La\u{300}m nu\u{301}t A");
    t.release();
    // Also once Fn is let go.
    t.partial(id, "Làm nút A giống nút B, giữ");
    t.done(id, "Làm nút A giống nút B, giữ nguyên hành vi.");
    assert_eq!(t.texts(), ("Xem Làm nút A giống nút B, giữ nguyên hành vi.".into(), "Xem Làm nút A giống nút B, giữ nguyên hành vi.".into()));
    assert_eq!(marked(&t.pilot), None);
    // A piece the service has dropped leaves nothing.
    let id = t.hold();
    t.partial(id, "um");
    t.done(id, "");
    assert!(t.texts().1.ends_with("hành vi."));
}

#[test]
fn voice_and_the_keyboard_write_at_one_caret() {
    let mut t = Talking::new("why does fail");
    t.edit(&vec![Edit::Left; 4]);
    // In the middle of the text, with a space on each side and no more.
    let id = t.hold();
    t.partial(id, "this");
    assert_eq!(t.texts().1, "why does this fail");
    t.release();
    // What is typed before the final words come goes after them.
    t.insert("test ");
    assert_eq!(t.texts().1, "why does this test fail");
    t.done(id, "this new");
    assert_eq!(t.typed(), "why does this new test fail");
    t.insert("still ");
    assert_eq!(t.typed(), "why does this new test still fail");
    // The same while the text before the words changes.
    t.edit(&[Edit::End]);
    let id = t.hold();
    t.partial(id, "after");
    t.release();
    t.edit(&[Edit::Home, Edit::Delete, Edit::Delete, Edit::Delete]);
    t.insert("How");
    t.done(id, "after the change?");
    assert_eq!(t.typed(), "How does this new test still fail after the change?");
    // And when all before it goes.
    t.edit(&[Edit::End]);
    let id = t.hold();
    t.release();
    t.edit(&[Edit::DeleteToStart]);
    t.insert("Fix it");
    t.done(id, "Look.");
    assert_eq!(t.typed(), "Look. Fix it");
}

#[test]
fn backspace_leaves_what_it_cannot_show_to_go() {
    let mut t = Talking::new("ab");
    let id = t.begin(Mode::Free);
    t.partial(id, "cd");
    // What is before the caret on screen is "cd", which is not there yet.
    t.edit(&[Edit::Backspace]);
    assert_eq!(t.texts(), ("ab".into(), "ab cd".into()));
    t.done(id, "cd");
    t.edit(&[Edit::Backspace]);
    assert_eq!(t.typed(), "ab c");
}

#[test]
fn words_take_the_place_of_a_selection_only_once_they_are_final() {
    let mut t = Talking::new("old words");
    t.edit(&[Edit::SelectAll]);
    let id = t.hold();
    t.partial(id, "new");
    assert_eq!(t.texts(), ("old words".into(), "new".into()));
    // Cancelled, nothing is lost.
    assert_eq!(t.pilot.hush(t.now), Some(Do::Stop));
    assert_eq!(t.texts().1, "old words");
    let id = t.hold();
    t.done(id, "new ones");
    assert_eq!(t.typed(), "new ones");
    // What is selected after they were said is not theirs to replace.
    let id = t.hold();
    t.release();
    t.edit(&[Edit::SelectAll]);
    t.done(id, "too");
    assert_eq!(t.typed(), "new ones too");
}

#[test]
fn words_that_come_out_of_order_go_where_they_were_said() {
    let mut t = Talking::new("");
    let first = t.hold();
    t.partial(first, "một");
    t.release();
    let second = t.hold();
    t.partial(second, "hai");
    assert_eq!(t.texts().1, "một hai");
    t.release();
    // The second is there before the first.
    t.done(second, "Hai.");
    assert_eq!(t.texts(), ("Hai.".into(), "một Hai.".into()));
    t.over(second);
    // An older partial of the first still changes only the first.
    t.partial(first, "Một");
    assert_eq!(t.texts().1, "Một Hai.");
    t.done(first, "Một,");
    assert_eq!(t.typed(), "Một, Hai.");
    t.over(first);
    t.insert(" Ba.");
    assert_eq!(t.typed(), "Một, Hai. Ba.");
    // Nothing of a session that is over counts.
    for event in [Event::Partial("một".into()), Event::Committed("một".into()), Event::Listening] {
        assert_eq!(t.pilot.hear(first, event, t.now), None);
    }
    assert_eq!(t.texts().1, "Một, Hai. Ba.");
}

#[test]
fn hands_free_each_piece_begins_at_the_caret() {
    let mut t = Talking::new("");
    let id = t.begin(Mode::Free);
    t.done(id, "One.");
    t.partial(id, "tw");
    t.done(id, "Two.");
    assert_eq!(t.typed(), "One. Two.");
    t.edit(&[Edit::Home]);
    t.insert("Zero. ");
    t.partial(id, "Half");
    assert_eq!(t.texts().1, "Zero. Half One. Two.");
    t.done(id, "Half.");
    assert_eq!(t.typed(), "Zero. Half. One. Two.");
    assert!(t.pilot.talks(), "it goes on until it is turned off");
}

#[test]
fn words_that_come_leave_an_input_method_to_its_word() {
    let mut t = Talking::new("");
    let id = t.hold();
    t.release();
    // A word in Telex, begun after Fn was let go.
    t.pilot.ime(&Ime::Preedit("nhe".into(), None));
    t.partial(id, "sửa lỗi");
    assert_eq!(t.texts(), (String::new(), "sửa lỗi nhe".into()));
    assert_eq!(marked(&t.pilot).as_deref(), Some("sửa lỗi nhe"));
    t.done(id, "Sửa lỗi này");
    assert!(t.pilot.composing(), "it is not cut off");
    assert_eq!(marked(&t.pilot).as_deref(), Some("nhe"));
    t.pilot.ime(&Ime::Preedit("nhé".into(), None));
    assert_eq!(t.texts().1, "Sửa lỗi này nhé");
    t.pilot.ime(&Ime::Preedit(String::new(), None));
    t.pilot.ime(&Ime::Commit("nhé".into()));
    assert_eq!(t.typed(), "Sửa lỗi này nhé");
    // One begun before is typed before: the app settles it as voice starts.
    let mut t = Talking::new("");
    t.pilot.ime(&Ime::Preedit("lỗi".into(), None));
    assert!(t.pilot.settle());
    let id = t.hold();
    t.done(id, "này");
    assert_eq!(t.typed(), "lỗi này");
}

#[test]
fn a_spoken_command_is_only_a_word_of_the_draft() {
    for said in ["send", "Gửi.", "gửi đi", "gu\u{31b}\u{309}i", "enter", "clear", "Xoá hết", "xo\u{301}a"] {
        let mut t = Talking::new("fix it");
        t.pilot.agents_are(vec![claude()], t.now);
        let id = t.hold();
        t.release();
        assert_eq!(t.done(id, said), Heard { does: Do::Nothing, says: None, next: false }, "{said}");
        assert_eq!(t.typed(), format!("fix it {said}"));
        // It is not on its way to an agent either.
        assert!(t.pilot.writes() && t.pilot.given().is_none());
    }
    // What is said about the microphone is no word of it.
    for said in ["tắt mic", "Stop listening."] {
        let mut t = Talking::new("fix it");
        let id = t.begin(Mode::Free);
        t.partial(id, said);
        assert_eq!(t.done(id, said).does, Do::Finish);
        assert_eq!((t.texts().1.as_str(), t.pilot.mic()), ("fix it", Mic::Off));
        t.hold();
    }
}

#[test]
fn what_would_act_on_a_terminal_is_taken_out_of_the_words() {
    let mut t = Talking::new("");
    let id = t.hold();
    t.partial(id, "ls\r\nrm");
    assert_eq!(t.texts().1, "ls rm");
    t.done(id, "ls\r\n\u{1b}[201~rm\u{202e} x\n");
    assert_eq!(t.typed(), "ls rm x");
}

#[test]
fn cancelled_words_are_gone_and_the_draft_stays() {
    let mut t = Talking::new("why?");
    let id = t.begin(Mode::Free);
    t.done(id, "Because.");
    t.partial(id, "no");
    assert_eq!(t.pilot.hush(t.now), Some(Do::Stop));
    assert_eq!((t.texts().1.as_str(), t.pilot.mic()), ("why? Because.", Mic::Off));
    // However late they come.
    for event in [Event::Partial("no wait".into()), Event::Committed("No, wait.".into()), Event::Stopped(Reason::Network("gone".into()))] {
        assert_eq!(t.pilot.hear(id, event, t.now + LATER), None);
    }
    assert_eq!(t.texts().1, "why? Because.");
    // The microphone is off already, and the last words are still to come.
    let id = t.hold();
    t.release();
    assert_eq!(t.pilot.hush(t.now), Some(Do::Nothing));
    assert_eq!(t.pilot.hear(id, Event::Committed("late".into()), t.now), None);
    // Then Esc is for something else.
    assert_eq!(t.pilot.hush(t.now), None);
}

fn lines() -> Terminal {
    let mut term = Terminal::new(40, 6, Config::default());
    term.advance(b"first error\r\nsecond error\r\nthird error\r\n");
    term
}

#[test]
fn esc_drops_what_is_said_before_the_pick_that_waits() {
    let (mut t, mut term) = (Talking::new("compare"), lines());
    for line in 0..3 {
        t.pilot.pick(7, &mut term, Point::new(line, 0));
    }
    let id = t.hold();
    t.partial(id, "them");
    assert!(t.pilot.hush(t.now).is_some());
    assert!(t.pilot.third().is_some(), "the pick still waits");
    assert_eq!(t.pilot.hush(t.now), None);
    assert_eq!(t.pilot.back().map(|third| third.excerpt.text), Some("third error".into()));
    assert_eq!((t.pilot.back(), t.typed()), (None, "compare"));
}

#[test]
fn esc_with_fn_held_is_one_press_and_keeps_the_draft() {
    let mut t = Talking::new("why?");
    // It is told first that Fn was no hold, then of the key.
    t.hold();
    assert_eq!(t.pilot.let_go(Talk::Discard, t.now), Do::Stop);
    assert_eq!(t.pilot.hush(t.now + Duration::from_millis(5)), Some(Do::Nothing));
    assert_eq!(t.pilot.hush(t.now + Duration::from_millis(5)), None, "the next one counts");
    // Or the other way round.
    t.hold();
    assert_eq!(t.pilot.hush(t.now), Some(Do::Stop));
    assert_eq!(t.pilot.let_go(Talk::Discard, t.now), Do::Nothing);
    assert_eq!(t.pilot.hush(t.now), None);
    // One much later is another one.
    t.hold();
    t.pilot.let_go(Talk::Discard, t.now);
    assert_eq!(t.pilot.hush(t.now + LATER), None);
    // A chord takes back only its own hold.
    let first = t.hold();
    t.release();
    let second = t.hold();
    t.partial(second, "noise");
    t.pilot.let_go(Talk::Discard, t.now);
    assert_eq!(t.pilot.hear(second, Event::Committed("noise".into()), t.now), None);
    t.done(first, "Yes.");
    assert_eq!(t.typed(), "why? Yes.");
    // Fn does not end voice that is on without it.
    t.begin(Mode::Free);
    assert_eq!((t.pilot.let_go(Talk::Finish, t.now), t.pilot.let_go(Talk::Discard, t.now), t.pilot.talks()), (Do::Nothing, Do::Nothing, true));
}

fn claude() -> Dest {
    Dest { agent: Agent { pane: 1, job: Job::stand_in(AgentKind::Claude, 1) }, label: "Claude · 1".into() }
}

/// Return, so long after the last one; what goes to the agent.
fn enter(t: &mut Talking, sent: &mut Vec<String>) -> Option<Next> {
    t.now += LATER;
    let (_, waits) = t.pilot.words_first(t.now);
    (!waits).then(|| {
        t.pilot.next(t.now, true, |_, text| {
            sent.push(text.text().into());
            Ok(())
        })
    })
}

#[test]
fn return_waits_for_the_words_that_are_still_to_come() {
    let (mut t, mut sent) = (Talking::new("Why"), Vec::new());
    t.pilot.agents_are(vec![claude()], t.now);
    let id = t.hold();
    t.partial(id, "does this");
    t.release();
    // Twice is no more than once.
    assert_eq!((enter(&mut t, &mut sent), enter(&mut t, &mut sent)), (None, None));
    assert!(t.pilot.reviewed().is_none());
    assert!(t.done(id, "does this fail?").next, "now it counts");
    assert_eq!(enter(&mut t, &mut sent), Some(Next::Review));
    assert_eq!(t.pilot.reviewed().unwrap().text().text(), "Why does this fail?");
    assert!(!t.over(id).next && t.pilot.reviewed().is_some());
    assert!(sent.is_empty(), "only a key or a click inserts it");
    assert_eq!(enter(&mut t, &mut sent), Some(Next::Given));
    assert_eq!(sent, ["Why does this fail?"]);

    // Whatever is done with the draft meanwhile, and words that are lost,
    // take the Return back.
    let mut t = Talking::new("Why");
    let id = t.hold();
    t.release();
    enter(&mut t, &mut sent);
    t.insert(" on");
    assert!(!t.done(id, "earth").next);
    let id = t.hold();
    t.release();
    enter(&mut t, &mut sent);
    assert!(!t.tell(id, Event::Stopped(Reason::Network("gone".into()))).next);
}

#[test]
fn return_does_not_wait_while_nothing_is_being_said() {
    let (mut t, mut sent) = (Talking::new(""), Vec::new());
    t.pilot.agents_are(vec![claude()], t.now);
    let id = t.begin(Mode::Free);
    t.done(id, "Why?");
    assert_eq!(t.pilot.words_first(t.now), (Do::Stop, false));
    assert!(!t.pilot.talks());
    assert_eq!(enter(&mut t, &mut sent), Some(Next::Review));
    // In the middle of a piece it does.
    let id = t.begin(Mode::Free);
    assert!(t.pilot.writes(), "to talk goes back to the draft");
    t.partial(id, "and");
    assert_eq!(t.pilot.words_first(t.now), (Do::Finish, true));
    assert!(t.done(id, "And how?").next);
}

#[test]
fn a_draft_that_was_given_or_closed_gets_no_more_words() {
    let (mut t, mut sent) = (Talking::new("Why?"), Vec::new());
    t.pilot.agents_are(vec![claude()], t.now);
    enter(&mut t, &mut sent);
    // It is inserted while a session that owes nothing has not said that it
    // is over.
    let id = t.begin(Mode::Free);
    t.pilot.hang_up(t.now);
    enter(&mut t, &mut sent);
    assert_eq!(enter(&mut t, &mut sent), Some(Next::Given));
    assert_eq!((t.pilot.talks(), t.pilot.mic()), (false, Mic::Off));
    assert_eq!(t.pilot.hear(id, Event::Committed("More.".into()), t.now), None);
    assert_eq!((t.texts().1.as_str(), sent.as_slice()), ("", &["Why?".to_string()][..]));
    // Closed and opened again.
    let mut t = Talking::new("");
    let id = t.hold();
    t.pilot = Pilot::new();
    assert_eq!(t.pilot.hear(id, Event::Committed("old".into()), t.now), None);
    let id = t.hold();
    t.done(id, "new");
    assert_eq!(t.typed(), "new");
}

#[test]
fn more_words_end_a_review_and_leave_a_text_that_is_changed_open() {
    let (mut t, mut term, mut sent) = (Talking::new("Why?"), lines(), Vec::new());
    assert_eq!(t.pilot.pick(1, &mut term, Point::new(0, 0)), Picked::At(Slot::A));
    t.pilot.agents_are(vec![claude()], t.now);
    let id = t.begin(Mode::Free);
    t.pilot.hang_up(t.now);
    enter(&mut t, &mut sent);
    assert!(t.pilot.reviewed().is_some());
    // What is shown would not be all of it any more.
    t.done(id, "Now.");
    assert!(t.pilot.reviewed().is_none() && t.pilot.writes());
    let id = t.hold();
    t.release();
    t.pilot.change(Slot::A);
    t.pilot.insert_text("the ");
    t.done(id, "Please.");
    assert_eq!(t.pilot.changing().map(|(_, field)| field.text.as_str()), Some("the first error"));
    assert_eq!(t.typed(), "Why? Now. Please.");
}

#[test]
fn without_voice_typing_goes_on_and_why_is_said_once() {
    let trouble = [
        (Reason::MicDenied, "No microphone access: System Settings > Privacy. You can type"),
        (Reason::NoKey, "No voice key: ELEVENLABS_API_KEY is not set. You can type"),
        (Reason::Network("no\nroute".into()), "Voice: connection lost: no route"),
    ];
    for (reason, says) in trouble {
        let mut t = Talking::new("why");
        t.ids += 1;
        t.pilot.listen(t.ids, Mode::Held);
        t.insert(" does");
        assert_eq!(t.tell(t.ids, Event::Stopped(reason.clone())), Heard { does: Do::Nothing, says: Some(says.into()), next: false });
        assert_eq!((t.pilot.mic(), t.pilot.talks()), (Mic::Off, false));
        // Fn is still down, and let go now.
        assert_eq!(t.pilot.let_go(Talk::Finish, t.now), Do::Nothing);
        assert_eq!(t.pilot.hear(t.ids, Event::Stopped(reason), t.now), None);
        t.insert(" it fail?");
        assert_eq!(t.typed(), "why does it fail?");
        assert_eq!(t.pilot.payload().text(), "why does it fail?");
    }
    // What was heard before the connection was lost stays, as in a terminal.
    let mut t = Talking::new("");
    let id = t.hold();
    t.partial(id, "half a sent");
    t.tell(id, Event::Stopped(Reason::Network("gone".into())));
    assert_eq!(t.typed(), "half a sent");
}

#[test]
fn a_session_that_never_says_it_is_over_is_forgotten() {
    let mut t = Talking::new("");
    assert_eq!(t.pilot.forget_late(t.now), (false, None));
    let id = t.hold();
    assert_eq!(t.pilot.forget_late(t.now + 9 * LATEST), (false, None), "it listens for as long as Fn is held");
    t.partial(id, "so far");
    t.release();
    assert_eq!(t.pilot.forget_late(t.now), (false, Some(t.now + LATEST)));
    assert_eq!(t.pilot.mic(), Mic::Ending);
    assert_eq!(t.pilot.forget_late(t.now + LATEST), (true, None));
    assert_eq!((t.typed(), t.pilot.mic()), ("so far", Mic::Off));
    assert_eq!(t.pilot.hear(id, Event::Committed("So far.".into()), t.now), None);
}

#[test]
fn a_copy_has_what_shows() {
    let mut t = Talking::new("Fix");
    let id = t.hold();
    t.partial(id, "this");
    assert_eq!(t.pilot.payload().text(), "Fix this");
    // It took nothing from what is still to come.
    t.done(id, "this test.");
    assert_eq!(t.typed(), "Fix this test.");
}
