use nyx_voice::{Event, Reason};

use super::super::{Do, Here, Mode, Outcome, Spoken};
use super::*;

const KEYS: &str = "⌃⌥Space";

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn at(now: Instant) -> Here {
    // Another app is in front.
    Here { now, pane: None }
}

/// The keys held for a second from `t0` on, to talk to pane 7, and let go.
fn held(t0: Instant) -> (Global, Voice) {
    let (mut g, mut v) = (Global::default(), Voice::default());
    hold(&mut g, &mut v, t0);
    (g, v)
}

fn hold(g: &mut Global, v: &mut Voice, t0: Instant) {
    assert_eq!(g.press(t0), None);
    assert!(g.hold_due(t0 + WAIT).0);
    assert!(matches!(v.hold_global(7), Do::Start(_, Mode::Global)));
    g.begin(v.id, "zsh");
    g.follow(v, t0 + WAIT);
    let up = g.release(t0 + ms(1000), v);
    assert_eq!(up, LetGo { talk: Some(Talk::Finish), tap: None });
    assert_eq!(v.let_go_global(Talk::Finish, at(t0 + ms(1000))), Do::Finish);
    g.follow(v, t0 + ms(1000));
}

/// Session `id` heard `text`, which is typed as the app does.
fn hear(g: &mut Global, v: &mut Voice, id: u64, text: &str, now: Instant) {
    for outcome in v.heard(id, Event::Committed(text.into()), at(now)) {
        match outcome {
            Outcome::Global { id, spoken: Spoken::Text(words), pane } => g.typed((id, pane), &words, v, now),
            Outcome::Global { id, spoken: Spoken::Send, .. } => g.sent(id, now),
            Outcome::Redraw => {}
            other => panic!("{other:?}"),
        }
    }
    v.heard(id, Event::Stopped(Reason::Asked), at(now));
    g.follow(v, now);
}

fn head(g: &Global) -> Option<String> {
    g.view(KEYS).map(|v| v.head)
}

#[test]
fn a_hold_types_and_a_tap_sends() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    assert_eq!(head(&g).as_deref(), Some("Voice…  →  zsh"));
    hear(&mut g, &mut v, 1, "git status", t0 + ms(1500));
    let view = g.view(KEYS).unwrap();
    assert_eq!((view.head.as_str(), view.words.as_str(), view.hint.as_str()), ("Typed  →  zsh", "git status", "Tap ⌃⌥Space to send it"));
    assert_eq!(g.press(t0 + ms(3000)), None);
    assert_eq!(g.release(t0 + ms(3100), &v), LetGo { talk: None, tap: Some(t0 + ms(3000)) });
    assert_eq!(g.tap(t0 + ms(3000), &v), Some(7));
    g.sent(0, t0 + ms(3100));
    assert_eq!(head(&g).as_deref(), Some("Sent  →  zsh"));
    assert_eq!(g.tap(t0 + ms(3200), &v), None, "once");
    assert_eq!(g.follow(&v, t0 + ms(3100) + DONE), None);
    assert_eq!(g.view(KEYS), None);
}

#[test]
fn a_tap_sends_for_six_seconds_only() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    let typed = t0 + ms(1500);
    hear(&mut g, &mut v, 1, "ls", typed);
    assert_eq!(g.follow(&v, typed + ms(5999)), Some(typed + SEND));
    assert_eq!(g.tap(typed + SEND, &v), None);
    assert_eq!(g.follow(&v, typed + SEND), None, "no timer once it is hidden");
    assert_eq!(g.view(KEYS), None);
    // Tapped in time, but told late: it counts, and shows.
    assert_eq!(g.tap(typed + SEND - ms(1), &v), Some(7));
    g.sent(0, typed + SEND);
    assert_eq!(head(&g).as_deref(), Some("Sent  →  zsh"));
}

#[test]
fn a_tap_with_nothing_to_send_does_nothing() {
    let t0 = Instant::now();
    let (mut g, v) = (Global::default(), Voice::default());
    g.press(t0);
    assert_eq!(g.hold_due(t0 + ms(100)), (false, Some(t0 + WAIT)));
    assert_eq!(g.release(t0 + ms(120), &v).tap, Some(t0));
    assert_eq!(g.tap(t0 + ms(120), &v), None);
    assert_eq!((g.view(KEYS), g.follow(&v, t0 + ms(120))), (None, None));
    assert_eq!(g.hold_due(t0 + WAIT), (false, None));
}

#[test]
fn how_long_the_keys_were_down_decides_not_when_it_was_told() {
    let t0 = Instant::now();
    // NyX was busy: the session began before the release was told.
    let (mut g, v) = (Global::default(), Voice::default());
    g.press(t0);
    assert!(g.hold_due(t0 + ms(300)).0);
    assert_eq!(g.release(t0 + ms(100), &v), LetGo { talk: Some(Talk::Discard), tap: Some(t0) });
    // Held long, but both were told at once, as after a question.
    g.press(t0);
    assert_eq!(g.release(t0 + ms(900), &v), LetGo::default());
    // A release that was missed, and one that comes twice.
    g.press(t0);
    g.hold_due(t0 + WAIT);
    assert_eq!(g.press(t0 + ms(5000)), Some(Talk::Finish));
    g.release(t0 + ms(5100), &v);
    assert_eq!(g.release(t0 + ms(5100), &v), LetGo::default());
}

#[test]
fn a_tap_waits_for_words_said_later() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    hold(&mut g, &mut v, t0 + ms(1100));
    hear(&mut g, &mut v, 1, "git", t0 + ms(2200));
    assert_eq!(head(&g).as_deref(), Some("Voice…  →  zsh"));
    assert_eq!(g.tap(t0 + ms(2300), &v), None);
    hear(&mut g, &mut v, 2, "status", t0 + ms(2400));
    assert_eq!(g.view(KEYS).unwrap().words, "status");
    assert_eq!(g.tap(t0 + ms(2500), &v), Some(7));
}

#[test]
fn words_said_otherwise_do_not_hide_that_these_were_typed() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    v.toggle(at(t0 + ms(1100)));
    hear(&mut g, &mut v, 1, "git", t0 + ms(1200));
    assert_eq!(head(&g).as_deref(), Some("Typed  →  zsh"));
    // But they may be for the same line.
    assert_eq!(g.tap(t0 + ms(1300), &v), None);
}

#[test]
fn words_that_were_lost_are_not_sent_without() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    hear(&mut g, &mut v, 1, "git", t0 + ms(1200));
    g.note("Voice: connection lost: gone", t0 + ms(1300));
    let view = g.view(KEYS).unwrap();
    assert_eq!((view.head.as_str(), view.words.as_str()), ("Voice", "connection lost: gone"));
    assert_eq!(g.tap(t0 + ms(1400), &v), None);
    assert_eq!(g.follow(&v, t0 + ms(1300) + NOTE), None);
}

#[test]
fn the_panel_follows_what_is_heard() {
    let t0 = Instant::now();
    let (mut g, mut v) = (Global::default(), Voice::default());
    v.hold_global(7);
    g.begin(1, "zsh\n— nyx");
    assert_eq!(g.follow(&v, t0), None, "no timer of its own while it listens");
    assert_eq!(head(&g).as_deref(), Some("Voice…  →  zsh — nyx"));
    v.heard(1, Event::Listening, at(t0));
    v.heard(1, Event::Partial("git sta".into()), at(t0));
    g.follow(&v, t0);
    let view = g.view(KEYS).unwrap();
    assert!(view.live && view.head.starts_with("● Listening") && view.words == "git sta", "{view:?}");
    // Its words stay while the final ones come; and there may be none.
    v.let_go_global(Talk::Finish, at(t0));
    assert_eq!(g.follow(&v, t0), Some(t0 + WORDS));
    assert_eq!(g.view(KEYS).unwrap().words, "git sta");
    hear(&mut g, &mut v, 1, "", t0 + ms(500));
    assert_eq!(g.view(KEYS).unwrap().words, "Nothing was typed");
    assert_eq!(g.follow(&v, t0 + ms(500) + DONE), None);
    assert_eq!(g.view(KEYS), None);
}

#[test]
fn it_says_why_it_does_not_listen() {
    let t0 = Instant::now();
    let mut g = Global::default();
    let v = Voice::default();
    g.press(t0);
    assert!(g.hold_due(t0 + WAIT).0);
    g.refuse(NO_TERMINAL, t0 + WAIT);
    assert_eq!(g.view(KEYS).unwrap().words, NO_TERMINAL);
    assert_eq!(g.release(t0 + ms(900), &v), LetGo::default());
    assert_eq!(g.follow(&v, t0 + WAIT + NOTE), None);
    assert!(g.is_up());
}

#[test]
fn once_ended_it_stays_hidden() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    g.end();
    hear(&mut g, &mut v, 1, "late", t0 + ms(1200));
    g.note("Voice: gone", t0 + ms(1200));
    assert_eq!((g.view(KEYS), g.tap(t0 + ms(1300), &v)), (None, None));
}

#[test]
fn the_end_of_long_words_is_shown() {
    assert_eq!(end_of("git status", 10), "git status");
    assert_eq!(end_of("git status now", 10), "…tatus now");
    assert_eq!(end_of("日本語日本語", 7), "…日本語");
    assert_eq!(end_of("a word and", 5), "…and");
}

/// The error that ends session `id`, told as the app does.
fn fail(g: &mut Global, v: &mut Voice, id: u64, now: Instant) {
    for outcome in v.heard(id, Event::Stopped(Reason::Network("gone".into())), at(now)) {
        match outcome {
            Outcome::Global { id, spoken: Spoken::Text(words), pane } => g.typed((id, pane), &words, v, now),
            Outcome::Say(why) => g.note(&why, now),
            other => panic!("{other:?}"),
        }
    }
    g.follow(v, now);
}

/// Has the keys down, and voice listen, from `t0` on.
fn talk(g: &mut Global, v: &mut Voice, t0: Instant, place: &str) {
    g.press(t0);
    assert!(g.hold_due(t0 + WAIT).0);
    v.hold_global(7);
    g.begin(v.id, place);
    g.follow(v, t0 + WAIT);
}

fn let_go(g: &mut Global, v: &mut Voice, now: Instant) {
    assert_eq!(g.release(now, v).talk, Some(Talk::Finish));
    v.let_go_global(Talk::Finish, at(now));
    g.follow(v, now);
}

fn hint(g: &Global) -> String {
    g.view(KEYS).unwrap().hint
}

#[test]
fn a_line_the_person_touched_is_not_sent() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    hear(&mut g, &mut v, 1, "ls", t0 + ms(1200));
    g.touched(8);
    assert_eq!((g.unsent(), hint(&g).is_empty()), (Some(7), false), "another pane");
    g.touched(7);
    assert_eq!((head(&g).as_deref(), hint(&g).as_str()), (Some("Typed  →  zsh"), ""));
    assert_eq!((g.unsent(), g.tap(t0 + ms(1500), &v)), (None, None));
}

#[test]
fn a_line_that_lacks_the_words_of_an_earlier_hold_is_not_sent() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    talk(&mut g, &mut v, t0 + ms(1100), "zsh");
    fail(&mut g, &mut v, 1, t0 + ms(1500));
    assert_eq!(head(&g).as_deref(), Some("Voice…  →  zsh"), "it goes on listening");
    let_go(&mut g, &mut v, t0 + ms(2000));
    assert_eq!(g.view(KEYS).unwrap().words, "connection lost: gone");
    hear(&mut g, &mut v, 2, "--force", t0 + ms(2200));
    assert_eq!(g.view(KEYS).unwrap().words, "connection lost: gone");
    assert_eq!(g.tap(t0 + ms(2500), &v), None);
    // One begun after that can be sent.
    hold(&mut g, &mut v, t0 + ms(3000));
    hear(&mut g, &mut v, 3, "ls", t0 + ms(4200));
    assert_eq!(g.tap(t0 + ms(4300), &v), Some(7));
}

#[test]
fn a_tap_waits_for_words_said_before() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    hold(&mut g, &mut v, t0 + ms(1100));
    v.heard(2, Event::Committed("two".into()), at(t0 + ms(2200)));
    v.heard(2, Event::Stopped(Reason::Asked), at(t0 + ms(2200)));
    // The first takes too long: the second is typed without it.
    let late = t0 + ms(6000);
    let (out, _) = v.due(late);
    assert_eq!(out, [Outcome::Global { id: 2, spoken: Spoken::Text("two ".into()), pane: 7 }]);
    g.typed((2, 7), "two ", &v, late);
    g.follow(&v, late);
    assert_eq!((head(&g).as_deref(), hint(&g).as_str()), (Some("Typed  →  zsh"), ""));
    assert_eq!(g.tap(late + ms(100), &v), None);
    hear(&mut g, &mut v, 1, "one", late + ms(200));
    assert!(!hint(&g).is_empty());
    assert_eq!(g.tap(late + ms(300), &v), Some(7));
}

#[test]
fn a_tap_from_before_the_words_were_typed_does_not_send_them() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    g.press(t0 + ms(1400));
    hear(&mut g, &mut v, 1, "ls", t0 + ms(1500));
    let from = g.release(t0 + ms(1600), &v).tap.unwrap();
    assert_eq!(g.tap(from, &v), None);
    assert_eq!(g.tap(t0 + ms(1500), &v), Some(7), "but the next one does");
}

#[test]
fn a_release_macos_did_not_tell_of_is_noticed() {
    let t0 = Instant::now();
    let mut g = Global::default();
    g.press(t0);
    assert!(!g.lost(false, false), "neither was seen down");
    assert!(!g.lost(true, false), "an F-key alone");
    assert!(g.lost(false, false));
    g.press(t0);
    assert!(!g.lost(false, true));
    assert!(g.lost(false, false), "the key is kept from NyX");
    g.press(t0);
    assert!(!g.lost(true, true));
    assert!(g.lost(false, true) && g.lost(true, false));
}

#[test]
fn the_panel_names_the_tab_of_the_words_it_shows() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    talk(&mut g, &mut v, t0 + ms(1100), "vim");
    let_go(&mut g, &mut v, t0 + ms(2000));
    assert_eq!(head(&g).as_deref(), Some("Voice…  →  vim"));
    // The second says nothing, and the first comes after it.
    v.heard(2, Event::Stopped(Reason::Asked), at(t0 + ms(2100)));
    hear(&mut g, &mut v, 1, "ls", t0 + ms(2200));
    assert_eq!(head(&g).as_deref(), Some("Typed  →  zsh"));
    g.refuse(NO_TERMINAL, t0 + ms(2300));
    assert_eq!(g.tap(t0 + ms(2400), &v), Some(7));
    g.sent(0, t0 + ms(2400));
    assert_eq!(head(&g).as_deref(), Some("Sent  →  zsh"));
    assert!(g.places.is_empty());
}

#[test]
fn a_tap_told_late_leaves_the_panel_to_the_hold_before() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    talk(&mut g, &mut v, t0 + ms(1100), "vim");
    assert_eq!(g.release(t0 + ms(1200), &v).talk, Some(Talk::Discard));
    v.let_go_global(Talk::Discard, at(t0 + ms(1400)));
    g.follow(&v, t0 + ms(1400));
    assert_eq!(head(&g).as_deref(), Some("Voice…  →  zsh"));
    hear(&mut g, &mut v, 1, "ls", t0 + ms(1500));
    assert_eq!(g.tap(t0 + ms(1600), &v), Some(7));
}

#[test]
fn a_note_gives_way_to_words_still_to_come() {
    let t0 = Instant::now();
    let (mut g, v) = held(t0);
    let said = t0 + ms(1100);
    g.refuse(NO_TERMINAL, said);
    assert_eq!(g.follow(&v, said + NOTE), Some(said + NOTE + WORDS));
    assert_eq!(head(&g).as_deref(), Some("Voice…  →  zsh"));
}

#[test]
fn a_hold_that_types_nothing_takes_back_the_tap_for_the_words_before() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    hear(&mut g, &mut v, 1, "git commit", t0 + ms(1200));
    assert_eq!(g.unsent(), Some(7));
    // More is said, and the service gives no words for it.
    hold(&mut g, &mut v, t0 + ms(2000));
    assert_eq!((g.unsent(), hint(&g).as_str()), (None, ""));
    assert_eq!(g.tap(t0 + ms(3500), &v), None);
}

#[test]
fn words_that_come_after_a_later_hold_without_words_are_not_sent_by_a_tap() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    hold(&mut g, &mut v, t0 + ms(1100));
    // The first hold's words come only now, and the second gives none.
    hear(&mut g, &mut v, 1, "git commit", t0 + ms(2300));
    assert_eq!((head(&g).as_deref(), hint(&g).as_str()), (Some("Voice…  →  zsh"), ""));
    hear(&mut g, &mut v, 2, "", t0 + ms(2500));
    assert_eq!(g.view(KEYS).unwrap().words, "Nothing was typed");
    assert_eq!((g.unsent(), g.tap(t0 + ms(2700), &v)), (None, None));
}

#[test]
fn a_release_told_twice_leaves_the_tap() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    hear(&mut g, &mut v, 1, "ls", t0 + ms(1200));
    assert_eq!(g.release(t0 + ms(1300), &v).tap, None);
    assert_eq!(g.tap(t0 + ms(1400), &v), Some(7));
}

#[test]
fn a_note_does_not_keep_the_tap_for_words_before_a_hold_without_words() {
    let t0 = Instant::now();
    let (mut g, mut v) = held(t0);
    talk(&mut g, &mut v, t0 + ms(1100), "zsh");
    g.note("the connection is slow", t0 + ms(1500));
    let_go(&mut g, &mut v, t0 + ms(2000));
    assert_eq!(g.view(KEYS).unwrap().words, "the connection is slow");
    hear(&mut g, &mut v, 1, "git commit", t0 + ms(2300));
    assert_eq!(g.unsent(), None, "more was said after it");
    hear(&mut g, &mut v, 2, "", t0 + ms(2500));
    assert_eq!(g.tap(t0 + ms(2700), &v), None);
}
