//! Where what is said goes, with two panes that write all they are told to a
//! file, and made-up transcripts. Nothing here has a microphone or a network:
//! the session that would have it is a number. `App` needs a window, so
//! `Room` does with `turn_in`, `heard_in` and `lock_in` what it does with
//! them, and with the rest what `app::voice` does.

use super::*;
use crate::app::pilot_tests::{Two, cell, text, wait};
use crate::pilot::destination::Job;
use crate::pilot::{Agent, AgentKind, Dest, Mic, Next};
use crate::voice::live::{Live, retyped};
use crate::voice::{Here, Outcome, Spoken, To, goes, interpret, one_line};
use nyx_voice::Reason;

/// Windows by their letter, each with a draft or none. The panes are in the
/// first one, A.
struct Room {
    two: Two,
    voice: Voice,
    live: Option<Live>,
    drafts: Vec<(char, Option<Pilot>)>,
    /// The window with the focus.
    front: Option<char>,
    gone: Vec<u64>,
    /// The session that has the microphone, and what became of them all.
    mic: Option<u64>,
    log: Vec<(u64, &'static str)>,
    says: Vec<String>,
    now: Instant,
}

impl Room {
    fn new(name: &str) -> Self {
        Self {
            two: Two::new(&format!("voice-{name}"), "test_login failed"),
            voice: Voice::default(),
            live: None,
            drafts: vec![('A', None), ('B', None)],
            front: Some('A'),
            gone: Vec::new(),
            mic: None,
            log: Vec::new(),
            says: Vec::new(),
            now: Instant::now(),
        }
    }

    /// With Pilot open in the first window.
    fn open(name: &str) -> Self {
        let mut room = Self::new(name);
        room.toggle_pilot('A');
        room
    }

    fn slot(&mut self, key: char) -> &mut Option<Pilot> {
        &mut self.drafts.iter_mut().find(|(k, _)| *k == key).unwrap().1
    }

    fn pilot(&mut self, key: char) -> &mut Pilot {
        self.slot(key).as_mut().expect("Pilot is open")
    }

    fn toggle_pilot(&mut self, key: char) {
        let slot = self.slot(key);
        *slot = if slot.is_some() { None } else { Some(Pilot::new()) };
        self.sync();
    }

    /// The draft that has the keys.
    fn draft_here(&self) -> Option<char> {
        let (key, pilot) = self.drafts.iter().find(|(key, _)| Some(*key) == self.front)?;
        pilot.as_ref()?.has_keys(false).then_some(*key)
    }

    fn here(&self) -> Here {
        let pane = (self.front == Some('A') && self.draft_here().is_none()).then(|| self.two.pane(0).id);
        Here { now: self.now, pane }
    }

    fn sync(&mut self) {
        let here = self.draft_here();
        if here.is_none() {
            self.voice.stands(self.here().pane);
        }
        let (gone, focus) = (&self.gone, self.two.pane(0).id);
        let drafts = self.drafts.iter_mut().filter_map(|(key, pilot)| Some((*key, pilot.as_mut()?, (*key == 'A').then_some(focus))));
        let does = turn_in(drafts, here, &mut self.voice, self.mic.is_some(), |id| !gone.contains(&id), self.now);
        does.into_iter().for_each(|what| self.does(what));
    }

    fn does(&mut self, what: Do) {
        let ends = match what {
            Do::Nothing => return,
            Do::Start(id, _) => {
                assert_eq!(self.mic, None, "one has the microphone at a time");
                self.mic = Some(id);
                self.log.push((id, "starts"));
                return;
            }
            Do::Finish => "finishes",
            Do::Stop => {
                self.retype("");
                self.live = None;
                "stops"
            }
        };
        if let Some(id) = self.mic.take() {
            self.log.push((id, ends));
        }
    }

    /// Fn is held long enough, with the pointer at `pos` of the first pane.
    fn hold(&mut self, pos: (f32, f32)) -> Option<u64> {
        self.sync();
        let what = match self.draft_here() {
            Some(key) => {
                let id = self.voice.number();
                let pilot = self.drafts.iter_mut().find(|(k, _)| *k == key).and_then(|(_, p)| p.as_mut()).unwrap();
                lock_in(pilot, self.two.on(), self.two.place(0), pos);
                pilot.listen(id, Mode::Held)
            }
            None => self.voice.hold(),
        };
        self.does(what);
        self.mic
    }

    fn release(&mut self) {
        let (now, here) = (self.now, self.here());
        let does: Vec<Do> = self.drafts.iter_mut().filter_map(|(_, p)| p.as_mut()).map(|p| p.let_go(Talk::Finish, now)).collect();
        does.into_iter().for_each(|what| self.does(what));
        let what = self.voice.let_go(Talk::Finish, here);
        self.does(what);
    }

    /// ⇧⌘M.
    fn toggle(&mut self) -> Option<u64> {
        self.sync();
        let (now, here) = (self.now, self.here());
        let what = match self.draft_here() {
            Some(key) if self.pilot(key).talks() => self.pilot(key).hang_up(now),
            Some(key) => {
                let id = self.voice.number();
                self.pilot(key).listen(id, Mode::Free)
            }
            None => self.voice.toggle(here),
        };
        self.does(what);
        self.mic
    }

    /// The service tells something, as `App::voice_event` has it.
    fn hear(&mut self, id: u64, event: Event) {
        self.sync();
        let drafts = self.drafts.iter_mut().filter_map(|(key, pilot)| Some((*key, pilot.as_mut()?)));
        let mut event = match heard_in(drafts, id, event, self.now) {
            Ok((_, heard)) => {
                self.does(heard.does);
                self.says.extend(heard.says);
                return self.sync();
            }
            Err(event) => event,
        };
        let here = self.here();
        match &event {
            Event::Partial(text) if self.voice.listens_to(id) => {
                if let (None, Some(pane)) = (&self.live, here.pane) {
                    self.live = Some(Live { id, pane, typed: String::new() });
                }
                self.retype(&one_line(text));
            }
            Event::Committed(text) if self.live.as_ref().is_some_and(|l| l.id == id) => {
                let spoken = interpret(text);
                self.retype(if let Spoken::Text(text) = &spoken { text } else { "" });
                self.live = None;
                if matches!(spoken, Spoken::Text(_)) {
                    event = Event::Committed(String::new());
                }
            }
            _ => {}
        }
        let draft = self.draft_here().is_some();
        for outcome in self.voice.heard(id, event, here) {
            match outcome {
                Outcome::Spoken(spoken, pane) => {
                    let to = match goes(&spoken, pane, here.pane, draft) {
                        To::Keys => here.pane,
                        To::Before(pane) => pane,
                        To::Moved => None,
                    };
                    let Some(pane) = to.filter(|id| !self.gone.contains(id)) else {
                        self.says.push("nowhere".into());
                        continue;
                    };
                    let bytes = match spoken {
                        Spoken::Text(text) => text.into_bytes(),
                        Spoken::Send => b"\r".to_vec(),
                        Spoken::Clear => b"\x15".to_vec(),
                        Spoken::Nothing | Spoken::Off => Vec::new(),
                    };
                    self.two.panes[&pane].write(bytes);
                }
                Outcome::Say(says) => self.says.push(says),
                _ => {}
            }
        }
        if !self.voice.on() && !self.drafts.iter().any(|(_, p)| p.as_ref().is_some_and(Pilot::talks)) {
            self.mic = None;
        }
    }

    fn retype(&mut self, to: &str) {
        if let Some(live) = &mut self.live {
            self.two.panes[&live.pane].write(retyped(&live.typed, to));
            live.typed = to.into();
        }
    }

    fn partial(&mut self, id: u64, text: &str) {
        self.hear(id, Event::Partial(text.into()));
    }

    fn done(&mut self, id: u64, text: &str) {
        self.hear(id, Event::Committed(text.into()));
    }

    fn draft(&mut self, key: char) -> String {
        self.pilot(key).view().text
    }

    /// What the two programs were told.
    fn told(&self) -> [String; 2] {
        self.two.told().map(|told| told.strip_suffix("<end>").unwrap().into())
    }
}

/// Where there is no text.
const NOTHING: (usize, usize, usize) = (0, 2, 12);

fn nothing() -> (f32, f32) {
    cell(NOTHING.0, NOTHING.1, NOTHING.2)
}

/// The same words, with Pilot closed and with it open.
fn say_all(room: &mut Room) {
    for (partial, last) in [("git st", "git status"), ("Giải thich", "Giải thích"), ("send", "send"), ("gửi", "Gửi."), ("enter", "enter"), ("clear", "clear")] {
        let id = room.hold(nothing()).unwrap();
        room.hear(id, Event::Listening);
        room.partial(id, partial);
        room.release();
        room.done(id, last);
        room.hear(id, Event::Stopped(Reason::Asked));
        assert_eq!(room.mic, None);
    }
}

#[test]
fn voice_types_in_the_pane_while_pilot_is_closed() {
    let mut room = Room::new("closed");
    say_all(&mut room);
    let deletes = |n: usize| "\u{7f}".repeat(n);
    let command = |said: &str, does: &str| format!("{said}{}{does}", deletes(said.chars().count()));
    let commands = [command("send", "\r"), command("gửi", "\r"), command("enter", "\r"), command("clear", "\u{15}")].concat();
    assert_eq!(room.told(), [format!("git status Giải thich{}ích {commands}", deletes(3)), String::new()]);
}

#[test]
fn no_pane_gets_any_of_what_is_said_to_pilot() {
    let mut room = Room::open("open");
    say_all(&mut room);
    // Nor of what is said hands-free, with a pause around each.
    let id = room.toggle().unwrap();
    for said in ["and", "gửi đi", "xoá hết", "tắt mic"] {
        room.partial(id, said);
        room.done(id, said);
    }
    assert_eq!(room.mic, None, "the last one is about the microphone");
    assert_eq!(room.draft('A'), "git status Giải thích send Gửi. enter clear and gửi đi xoá hết");
    // And nothing of it is on its way to an agent.
    assert!(room.pilot('A').writes());
    assert_eq!(room.told(), ["", ""]);
}

#[test]
fn what_is_pointed_at_is_locked_as_voice_starts_in_pilot() {
    let mut room = Room::open("lock");
    // Over nothing it only listens.
    let id = room.hold(nothing()).unwrap();
    room.release();
    room.done(id, "Why does");
    assert_eq!(room.pilot('A').targets().count(), 0);
    // Over a line that is A, without a click.
    let id = room.hold(cell(0, 2, 0)).unwrap();
    let labels = |room: &mut Room| room.pilot('A').targets().map(|(slot, t)| (slot, t.excerpt.text.clone())).collect::<Vec<_>>();
    let a = [(Slot::A, "test_login failed".to_string())];
    assert_eq!(labels(&mut room), a);
    room.release();
    room.done(id, "this fail?");
    // What is pinned stays as it is, over another line.
    room.hold(cell(0, 2, 1)).unwrap();
    room.release();
    assert_eq!(labels(&mut room), a);
    // Also when that is B alone.
    let (two, pilot) = (&room.two, room.drafts[0].1.as_mut().unwrap());
    sources::pick(pilot, two.on(), two.place(1), cell(1, 2, 1));
    pilot.remove(Slot::A);
    assert_eq!(lock_in(pilot, two.on(), two.place(0), cell(0, 2, 0)), None);
    assert_eq!(labels(&mut room), [(Slot::B, "ready".to_string())]);
    assert_eq!(room.draft('A'), "Why does this fail?");
    assert_eq!(room.told(), ["", ""]);
}

#[test]
fn voice_that_is_on_hands_free_goes_over_to_pilot() {
    let mut room = Room::new("hands-free");
    let old = room.toggle().unwrap();
    room.hear(old, Event::Listening);
    room.partial(old, "git sta");
    wait(|| !text(room.two.pane(0)).is_empty());
    room.toggle_pilot('A');
    // It is on for the draft now.
    let new = room.mic.expect("it still listens");
    assert_eq!(room.log, [(old, "starts"), (old, "finishes"), (new, "starts")]);
    assert_eq!(room.pilot('A').mic(), Mic::Starting);
    room.hear(new, Event::Listening);
    assert_eq!(room.pilot('A').mic(), Mic::Listening);
    room.partial(new, "What");
    // What was being said was for the pane, which gets the last of it.
    for event in [Event::Partial("git stat".into()), Event::Committed("git status".into()), Event::Stopped(Reason::Asked)] {
        room.hear(old, event);
    }
    assert_eq!(room.mic, Some(new), "and that ends nothing else");
    room.done(new, "What is this?");
    assert_eq!((room.draft('A').as_str(), room.says.len(), room.mic), ("What is this?", 0, Some(new)));
    // Nothing was pinned for it: nobody pointed.
    assert_eq!(room.pilot('A').targets().count(), 0);
    room.toggle_pilot('A');
    assert_eq!((room.mic, room.log.last()), (None, Some(&(new, "stops"))));
    assert_eq!(room.told(), ["git status ", ""]);
}

#[test]
fn what_was_said_before_pilot_took_the_keys_arrives_where_it_was_going() {
    let mut room = Room::new("before");
    // Words, and then a command, both still on their way as it opens.
    let words = room.hold(nothing()).unwrap();
    room.release();
    let send = room.hold(nothing()).unwrap();
    room.release();
    // And one that turned out to be no hold.
    let chord = room.hold(nothing()).unwrap();
    room.partial(chord, "no");
    room.toggle_pilot('A');
    let here = room.here();
    let what = room.voice.let_go(Talk::Discard, here);
    room.does(what);
    let new = room.hold(nothing()).unwrap();
    room.partial(new, "send");
    room.done(chord, "noise");
    // The one said last came first: it waits for what it is to send.
    room.done(send, "send");
    room.done(words, "git log");
    room.hear(words, Event::Stopped(Reason::Asked));
    room.release();
    room.done(new, "send");
    assert_eq!((room.draft('A').as_str(), room.says.len()), ("send", 0));
    // What was typed of that is taken back.
    assert_eq!(room.told(), ["no\u{7f}\u{7f}git log \r", ""]);
}

#[test]
fn words_for_a_pane_that_closed_since_go_to_no_other() {
    let mut room = Room::new("closed-since");
    let id = room.hold(nothing()).unwrap();
    room.release();
    room.toggle_pilot('A');
    room.gone.push(room.two.pane(0).id);
    room.done(id, "git log");
    assert_eq!((room.draft('A').as_str(), room.says.as_slice()), ("", ["nowhere".to_string()].as_slice()));
    assert_eq!(room.told(), ["", ""]);
}

#[test]
fn hands_free_is_turned_on_and_off_in_pilot() {
    let mut room = Room::open("toggle");
    let id = room.toggle().unwrap();
    room.hear(id, Event::Listening);
    room.partial(id, "one");
    // Fn does nothing special meanwhile.
    room.release();
    assert_eq!(room.mic, Some(id));
    assert_eq!(room.toggle(), None);
    assert_eq!(room.log, [(id, "starts"), (id, "finishes")]);
    room.done(id, "One.");
    assert_eq!(room.draft('A'), "One.");
    // Closed, voice is as it was: for the pane.
    room.toggle_pilot('A');
    let id = room.toggle().unwrap();
    room.partial(id, "two");
    room.done(id, "two");
    assert_eq!(room.told(), ["two ", ""]);
}

#[test]
fn the_microphone_goes_off_with_the_focus_of_the_window() {
    let mut room = Room::open("focus");
    for free in [true, false] {
        room.front = Some('A');
        let id = if free { room.toggle() } else { room.hold(nothing()) }.unwrap();
        room.partial(id, "why");
        room.front = None;
        if !free {
            room.release();
        }
        room.sync();
        assert_eq!((room.mic, room.log.last()), (None, Some(&(id, "finishes"))));
        // What was said until then is the draft's.
        room.done(id, "Why?");
    }
    assert_eq!(room.draft('A'), "Why? Why?");
    // Another window has a draft of its own.
    room.front = Some('A');
    let id = room.toggle().unwrap();
    room.partial(id, "for A");
    room.front = Some('B');
    room.toggle_pilot('B');
    assert_eq!(room.mic, None);
    room.done(id, "For A.");
    assert_eq!((room.draft('A').as_str(), room.draft('B').as_str()), ("Why? Why? For A.", ""));
    assert_eq!(room.told(), ["", ""]);
}

#[test]
fn nothing_listens_once_the_draft_or_a_pane_is_gone() {
    // Pilot is closed.
    let mut room = Room::open("gone");
    let id = room.hold(cell(0, 2, 0)).unwrap();
    room.partial(id, "why");
    room.toggle_pilot('A');
    assert_eq!((room.mic, room.log.last()), (None, Some(&(id, "stops"))));
    // It is opened again: what comes late is not for this draft.
    room.toggle_pilot('A');
    for event in [Event::Partial("why does".into()), Event::Committed("Why does it?".into()), Event::Stopped(Reason::Asked)] {
        room.hear(id, event);
    }
    assert_eq!((room.draft('A'), room.mic), (String::new(), None));
    // The draft is given to an agent.
    let agent = Dest { agent: Agent { pane: 1, job: Job::stand_in(AgentKind::Claude, 1) }, label: "Claude".into() };
    let now = room.now;
    room.pilot('A').edit(Edit::Insert("Fix it".into()));
    room.pilot('A').agents_are(vec![agent], now);
    assert_eq!(room.pilot('A').next(now, true, |_, _| Ok(())), Next::Review);
    let id = room.voice.number();
    // As nothing in the app does: Return ends voice first.
    let what = room.pilot('A').listen(id, Mode::Free);
    room.does(what);
    assert_eq!(room.pilot('A').next(now, true, |_, _| Ok(())), Next::Review);
    assert_eq!(room.pilot('A').next(now + Duration::from_secs(2), true, |_, _| Ok(())), Next::Given);
    room.sync();
    assert_eq!((room.mic, room.log.last()), (None, Some(&(id, "stops"))));
    room.done(id, "Late.");
    // Voice is for the pane again.
    let id = room.hold(nothing()).unwrap();
    room.partial(id, "ls");
    room.release();
    room.done(id, "ls");
    assert_eq!(room.told(), ["ls ", ""]);
}

#[test]
fn a_pane_that_closes_under_pilot_ends_what_is_being_said() {
    for n in [0, 1] {
        let mut room = Room::open(&format!("pane-{n}"));
        let (two, pilot) = (&room.two, room.drafts[0].1.as_mut().unwrap());
        // It points at the second pane, and the first one has the focus.
        sources::pick(pilot, two.on(), two.place(1), cell(1, 2, 0));
        let id = room.toggle().unwrap();
        room.partial(id, "why");
        room.sync();
        assert_eq!(room.mic, Some(id));
        room.gone.push(room.two.pane(n).id);
        room.sync();
        assert_eq!((room.mic, room.log.last()), (None, Some(&(id, "finishes"))));
        room.done(id, "Why?");
        assert_eq!(room.draft('A'), "Why?");
        // It is no bar to speaking again.
        let id = room.toggle().unwrap();
        room.sync();
        assert_eq!(room.mic, Some(id));
    }
}

#[test]
fn while_pilot_lends_the_keys_voice_is_as_without_it() {
    let mut room = Room::open("lent");
    let id = room.toggle().unwrap();
    room.partial(id, "why");
    room.pilot('A').set_keys(Keys::Pane);
    room.sync();
    assert_eq!((room.mic, room.log.last()), (None, Some(&(id, "finishes"))));
    // The pane has them, and what is said now.
    let next = room.hold(cell(0, 2, 0)).unwrap();
    room.partial(next, "ls");
    // The draft still gets what was said to it.
    room.done(id, "Why?");
    assert_eq!(room.mic, Some(next), "and that ends nothing else");
    room.release();
    room.done(next, "ls");
    room.hear(next, Event::Stopped(Reason::Asked));
    assert_eq!(room.draft('A'), "Why?");
    assert_eq!(room.pilot('A').targets().count(), 0, "nothing is locked for a pane");
    // It takes them back while the last words for the pane are on their way.
    let id = room.hold(nothing()).unwrap();
    room.partial(id, "pw");
    room.release();
    room.pilot('A').set_keys(Keys::Held);
    room.done(id, "pwd");
    assert_eq!((room.draft('A').as_str(), room.told()), ("Why?", ["ls pwd ".to_string(), String::new()]));
}

#[test]
fn pilot_says_why_it_cannot_listen_and_goes_on_without() {
    let mut room = Room::open("denied");
    for reason in [Reason::MicDenied, Reason::NoKey] {
        let id = room.hold(cell(0, 2, 0)).unwrap();
        room.hear(id, Event::Stopped(reason.clone()));
        assert_eq!(room.mic, None);
        room.release();
        room.hear(id, Event::Stopped(reason));
        room.pilot('A').edit(Edit::Insert("why? ".into()));
    }
    assert_eq!(room.says.len(), 2, "each is said once: {:?}", room.says);
    assert!(room.says[0].contains("microphone") && room.says[1].contains("ELEVENLABS_API_KEY"), "{:?}", room.says);
    assert_eq!((room.draft('A').as_str(), room.told()), ("why? why? ", [String::new(), String::new()]));
}
