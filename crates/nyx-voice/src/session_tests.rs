//! Sessions with a stand-in for the microphone, as far as they get without
//! the network.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use crate::source::{Feed, Source};
use crate::{Event, Key, Options, Reason, Session};

struct Fake {
    allowed: Option<bool>,
    /// `None` while the person has not answered yet.
    answer: Option<bool>,
    rate: Result<u32, String>,
}

const WORKING: Fake = Fake { allowed: Some(true), answer: Some(true), rate: Ok(16000) };

impl Source for Fake {
    fn allowed(&self) -> Option<bool> {
        self.allowed
    }

    fn ask(&self, answer: Box<dyn Fn(bool) + Send>) {
        if let Some(yes) = self.answer {
            answer(yes);
        }
    }

    fn start(&mut self, feed: Feed) -> Result<u32, String> {
        feed.push(vec![0; 1600]);
        self.rate.clone()
    }

    fn stop(&mut self) {}
}

/// A key lookup that takes longer than the test.
fn slow_key() -> Option<Key> {
    std::thread::sleep(Duration::from_secs(30));
    None
}

fn start(fake: Fake, key: fn() -> Option<Key>) -> (Session, Receiver<Event>) {
    let (to, events) = channel();
    let session = Session::start_with(
        Options::default(),
        key,
        move || fake,
        move |event| {
            let _ = to.send(event);
        },
    );
    (session, events)
}

/// Why it stopped, making sure that this was said once and last.
fn end(events: &Receiver<Event>) -> Reason {
    loop {
        match events.recv_timeout(Duration::from_secs(5)).expect("the session ends") {
            Event::Stopped(reason) => {
                assert!(events.recv_timeout(Duration::from_secs(5)).is_err());
                return reason;
            }
            Event::Level(_) => {}
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn no_key() {
    let (_session, events) = start(WORKING, || None);
    assert_eq!(end(&events), Reason::NoKey);
}

#[test]
fn microphone_denied_before() {
    let (_session, events) = start(Fake { allowed: Some(false), ..WORKING }, slow_key);
    assert_eq!(end(&events), Reason::MicDenied);
}

#[test]
fn microphone_denied_when_asked() {
    let fake = Fake { allowed: None, answer: Some(false), ..WORKING };
    let (_session, events) = start(fake, || Key::new("k"));
    assert_eq!(end(&events), Reason::MicDenied);
}

#[test]
fn microphone_broken() {
    let (_session, events) = start(Fake { rate: Err("none".into()), ..WORKING }, slow_key);
    assert_eq!(end(&events), Reason::Mic("none".into()));
}

#[test]
fn stop_does_not_wait_for_the_key() {
    let (session, events) = start(WORKING, slow_key);
    session.stop();
    assert_eq!(end(&events), Reason::Asked);
}

#[test]
fn dropping_stops() {
    let (session, events) = start(WORKING, slow_key);
    drop(session);
    assert_eq!(end(&events), Reason::Asked);
}

/// The next one may start before the last text of this one is here.
#[test]
fn a_finished_session_runs_on_beside_the_next() {
    let late_miss = || {
        std::thread::sleep(Duration::from_millis(300));
        None
    };
    let (first, first_events) = start(WORKING, late_miss);
    first.finish();
    let (second, second_events) = start(WORKING, slow_key);
    // It was still there to hear that there is no key.
    assert_eq!(end(&first_events), Reason::NoKey);
    second.stop();
    assert_eq!(end(&second_events), Reason::Asked);
}

#[test]
fn finished_before_the_microphone_was_allowed() {
    let fake = Fake { allowed: None, answer: None, ..WORKING };
    let (session, events) = start(fake, || Key::new("k"));
    std::thread::sleep(Duration::from_millis(300));
    session.finish();
    assert_eq!(end(&events), Reason::MicUnasked);
}

#[test]
fn finished_before_macos_asked_about_the_microphone() {
    let fake = Fake { allowed: None, answer: None, ..WORKING };
    let (session, events) = start(fake, slow_key);
    session.finish();
    assert_eq!(end(&events), Reason::Asked);
}

/// Gives the test its feed at each start, and says when it is stopped.
struct Talking {
    feeds: Sender<Feed>,
    stops: Sender<()>,
    /// Starts that work; the ones after them fail.
    works: usize,
}

impl Source for Talking {
    fn allowed(&self) -> Option<bool> {
        Some(true)
    }

    fn ask(&self, _answer: Box<dyn Fn(bool) + Send>) {}

    fn start(&mut self, feed: Feed) -> Result<u32, String> {
        let _ = self.feeds.send(feed);
        self.works = self.works.checked_sub(1).ok_or("gone")?;
        Ok(16000)
    }

    fn stop(&mut self) {
        let _ = self.stops.send(());
    }
}

struct Talk {
    session: Session,
    events: Receiver<Event>,
    feeds: Receiver<Feed>,
    stops: Receiver<()>,
}

const WAIT: Duration = Duration::from_secs(5);

fn talk(works: usize) -> Talk {
    let (to, events) = channel();
    let (feed_to, feeds) = channel();
    let (stop_to, stops) = channel();
    let session = Session::start_with(
        Options::default(),
        slow_key,
        move || Talking { feeds: feed_to, stops: stop_to, works },
        move |event| {
            let _ = to.send(event);
        },
    );
    Talk { session, events, feeds, stops }
}

#[test]
fn finish_waits_for_the_block_with_the_end_of_the_last_word() {
    let Talk { session, events, feeds, stops } = talk(1);
    let feed = feeds.recv_timeout(WAIT).unwrap();
    session.finish();
    feed.push(vec![9000; 1600]);
    assert!(matches!(events.recv_timeout(WAIT), Ok(Event::Level(level)) if level > 0.5));
    stops.recv_timeout(WAIT).unwrap();
    feed.push(vec![9000; 1600]);
    assert!(events.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn finish_does_not_wait_long_for_that_block() {
    let Talk { session, feeds, stops, .. } = talk(1);
    feeds.recv_timeout(WAIT).unwrap();
    session.finish();
    stops.recv_timeout(WAIT).unwrap();
    // And the microphone stays off.
    assert!(feeds.recv_timeout(Duration::from_millis(1500)).is_err());
}

#[test]
fn a_restart_that_fails_does_not_end_the_session() {
    let Talk { session, events, feeds, .. } = talk(1);
    feeds.recv_timeout(WAIT).unwrap().push(vec![0; 1600]);
    // A second without sound, and it is started anew.
    feeds.recv_timeout(WAIT).unwrap();
    session.stop();
    assert_eq!(end(&events), Reason::Asked);
}

#[test]
fn a_panic_in_the_key_lookup_is_no_key() {
    let (_session, events) = start(WORKING, || panic!("on purpose"));
    assert_eq!(end(&events), Reason::NoKey);
}

#[test]
fn a_panic_in_the_session_still_ends_it() {
    let (to, events) = channel();
    let source = || -> Fake { panic!("on purpose") };
    let _session = Session::start_with(Options::default(), slow_key, source, move |event| {
        let _ = to.send(event);
    });
    assert!(matches!(end(&events), Reason::Mic(_)));
}

#[test]
fn a_microphone_without_sound_is_told_when_finishing() {
    let Talk { session, events, feeds, .. } = talk(1);
    feeds.recv_timeout(WAIT).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    session.finish();
    assert!(matches!(end(&events), Reason::Mic(_)));
}

#[test]
fn sound_of_another_rate_is_heard() {
    let Talk { session, events, feeds, .. } = talk(1);
    let feed = feeds.recv_timeout(WAIT).unwrap();
    // Half a second, which at the rate of the start would be a second and a
    // half: the level is told once for each part that is a tenth or longer.
    for _ in 0..10 {
        feed.push_at(vec![9000; 2400], 48000);
    }
    std::thread::sleep(Duration::from_millis(300));
    session.stop();
    let levels = events.iter().filter(|event| matches!(event, Event::Level(_))).count();
    assert_eq!(levels, 5);
}
