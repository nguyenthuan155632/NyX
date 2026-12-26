use super::*;

/// Pane 1 has the keys, `ms` after the start of the test.
fn at(start: Instant, ms: u64) -> Here {
    Here { now: start + Duration::from_millis(ms), pane: Some(1) }
}

fn here() -> Here {
    at(Instant::now(), 0)
}

fn typed(t: &str) -> Outcome {
    Outcome::Spoken(text(t), Some(1))
}

fn text(t: &str) -> Spoken {
    Spoken::Text(t.into())
}

/// Voice that listens, turned on with ⇧⌘M.
fn listening() -> Voice {
    let mut v = Voice::default();
    assert_eq!(v.toggle(here()), Do::Start(1, Mode::Free));
    assert_eq!(v.heard(1, Event::Listening, here()), [Outcome::Redraw]);
    v
}

/// Voice that listens while Fn is held.
fn held() -> Voice {
    let mut v = Voice::default();
    assert_eq!(v.hold(), Do::Start(1, Mode::Held));
    v.heard(1, Event::Listening, here());
    v
}

#[test]
fn fn_talks_while_it_is_held() {
    let mut v = held();
    v.heard(1, Event::Partial("git".into()), here());
    assert_eq!(v.shown(), Some(Shown { listening: true, partial: "git".into(), bar: false }));
    assert_eq!(v.let_go(Talk::Finish, here()), Do::Finish);
    assert_eq!(v.shown(), Some(Shown::default()));
    assert_eq!(v.heard(1, Event::Committed("git status".into()), here()), [Outcome::Redraw, typed("git status ")]);
    assert_eq!(v.heard(1, Event::Stopped(Reason::Asked), here()), [Outcome::Redraw]);
    assert_eq!(v.shown(), None);
    // Voice that was toggled on is not Fn's to end.
    let mut v = listening();
    assert_eq!((v.hold(), v.let_go(Talk::Finish, here()), v.let_go(Talk::Discard, here())), (Do::Nothing, Do::Nothing, Do::Nothing));
    assert!(v.on());
}

#[test]
fn a_chord_drops_what_was_said() {
    let mut v = held();
    v.heard(1, Event::Partial("noise".into()), here());
    assert_eq!(v.let_go(Talk::Discard, here()), Do::Stop);
    assert_eq!((v.on(), v.shown()), (false, None));
    assert_eq!(v.heard(1, Event::Committed("noise".into()), here()), []);
    assert_eq!(v.hold(), Do::Start(2, Mode::Held));
    assert_eq!(v.heard(1, Event::Committed("noise".into()), here()), []);
    assert_eq!(v.heard(1, Event::Stopped(Reason::Asked), here()), []);
    assert!(v.on());
}

#[test]
fn what_is_shown_follows_the_session() {
    let mut v = Voice::default();
    assert_eq!((v.on(), v.shown()), (false, None));
    v.toggle(here());
    assert_eq!(v.shown(), Some(Shown::default()));
    assert_eq!(v.heard(1, Event::Listening, here()), [Outcome::Redraw]);
    assert_eq!(v.heard(1, Event::Partial("git\nsta".into()), here()), [Outcome::Redraw]);
    assert_eq!(v.shown(), Some(Shown { listening: true, partial: "git sta".into(), bar: false }));
    assert_eq!(v.heard(1, Event::Level(0.5), here()), []);
    assert_eq!(v.heard(1, Event::Committed("git status".into()), here()), [Outcome::Redraw, typed("git status ")]);
    assert_eq!(v.shown().unwrap().partial, "");
    v.heard(1, Event::Partial("x".into()), here());
    assert_eq!(v.heard(1, Event::Partial(String::new()), here()), [Outcome::Redraw]);
    assert_eq!(v.shown().unwrap().partial, "");
}

#[test]
fn the_last_words_are_typed_after_it_is_turned_off() {
    let mut v = listening();
    v.heard(1, Event::Partial("la".into()), here());
    assert_eq!(v.toggle(here()), Do::Finish);
    assert_eq!((v.on(), v.shown()), (false, Some(Shown::default())));
    assert_eq!(v.heard(1, Event::Partial("las".into()), here()), []);
    assert_eq!(v.heard(1, Event::Committed("last".into()), here()), [Outcome::Redraw, typed("last ")]);
    assert_eq!(v.heard(1, Event::Stopped(Reason::Asked), here()), [Outcome::Redraw]);
    assert_eq!(v.shown(), None);
    // Turned off before the service was there.
    v.toggle(here());
    v.finish(here());
    assert_eq!(v.heard(2, Event::Listening, here()), []);
    assert_eq!(v.shown(), Some(Shown::default()));
}

#[test]
fn a_new_hold_starts_while_the_last_words_are_still_to_come() {
    let mut v = held();
    v.let_go(Talk::Finish, here());
    assert_eq!(v.hold(), Do::Start(2, Mode::Held));
    assert_eq!(v.heard(2, Event::Listening, here()), [Outcome::Redraw]);
    v.heard(2, Event::Partial("new".into()), here());
    let new = Some(Shown { listening: true, partial: "new".into(), bar: false });
    // The first one is typed, and changes nothing about the second.
    assert_eq!(v.heard(1, Event::Listening, here()), []);
    assert_eq!(v.heard(1, Event::Partial("old".into()), here()), []);
    assert_eq!(v.heard(1, Event::Committed("old".into()), here()), [Outcome::Redraw, typed("old ")]);
    assert_eq!(v.heard(1, Event::Committed("tắt mic".into()), here()), [Outcome::Redraw]);
    assert_eq!(v.shown(), new);
    assert_eq!(v.heard(1, Event::Stopped(Reason::Network("gone".into())), here()), [Outcome::Say("Voice: connection lost: gone".into())]);
    assert_eq!(v.shown(), new);
    assert_eq!(v.let_go(Talk::Finish, here()), Do::Finish);

    // The second may even be let go before the first is over.
    let mut v = held();
    v.finish(here());
    v.hold();
    assert_eq!(v.let_go(Talk::Finish, here()), Do::Finish);
    assert_eq!(v.heard(1, Event::Stopped(Reason::Asked), here()), [Outcome::Redraw]);
    assert_eq!(v.shown(), Some(Shown::default()), "the second still ends");
    assert_eq!(v.heard(2, Event::Committed("two".into()), here()), [Outcome::Redraw, typed("two ")]);
    v.heard(2, Event::Stopped(Reason::Asked), here());
    assert_eq!(v.shown(), None);
    // So may one that is toggled on.
    let mut v = held();
    v.finish(here());
    assert_eq!(v.toggle(here()), Do::Start(2, Mode::Free));
}

#[test]
fn it_says_why_it_stopped_unless_it_was_asked_to() {
    for reason in [Reason::NoKey, Reason::MicDenied, Reason::Network("gone".into()), Reason::Idle] {
        let mut v = listening();
        let why = format!("Voice: {reason}");
        assert_eq!(v.heard(1, Event::Stopped(reason), here()), [Outcome::Say(why)]);
        assert_eq!(v.shown(), None);
    }
    let mut v = listening();
    assert_eq!(v.heard(1, Event::Warning("slow\ndown".into()), here()), [Outcome::Say("Voice: slow down".into())]);
    assert!(v.on(), "a warning ends nothing");
}

#[test]
fn another_language_starts_it_anew_when_hands_free() {
    let mut v = listening();
    assert!(v.hands_free());
    assert_eq!((v.toggle(here()), v.toggle(here())), (Do::Finish, Do::Start(2, Mode::Free)));
    assert_eq!(v.heard(1, Event::Committed("last".into()), here()), [Outcome::Redraw, typed("last ")]);
    v.heard(1, Event::Stopped(Reason::Asked), here());
    assert!(v.hands_free());
    assert!(!held().hands_free() && !Voice::default().hands_free());
}

/// Two holds, both let go, one after the other.
fn two(t0: Instant) -> Voice {
    let mut v = held();
    v.let_go(Talk::Finish, at(t0, 0));
    v.hold();
    v.let_go(Talk::Finish, at(t0, 1000));
    v
}

#[test]
fn words_come_in_the_order_they_were_said() {
    let t0 = Instant::now();
    let send = Outcome::Spoken(Spoken::Send, Some(1));
    let mut v = two(t0);
    // The second connection is the faster one.
    assert_eq!(v.heard(2, Event::Committed("gửi".into()), at(t0, 1100)), [Outcome::Redraw]);
    assert_eq!(v.heard(2, Event::Stopped(Reason::Asked), at(t0, 1100)), [Outcome::Redraw]);
    assert_eq!(v.heard(1, Event::Committed("git status".into()), at(t0, 1200)), [Outcome::Redraw, typed("git status ")]);
    assert_eq!(v.heard(1, Event::Stopped(Reason::Asked), at(t0, 1200)), [send.clone(), Outcome::Redraw]);
    assert_eq!((v.shown(), v.due(at(t0, 1300).now)), (None, (vec![], None)));

    // The first one ends without a word: the second goes on.
    let mut v = two(t0);
    v.heard(2, Event::Committed("ls".into()), at(t0, 1100));
    let why = Outcome::Say("Voice: connection lost: gone".into());
    assert_eq!(v.heard(1, Event::Stopped(Reason::Network("gone".into())), at(t0, 1200)), [typed("ls "), why]);

    // A chord takes back what was kept of its hold, too.
    let mut v = held();
    v.finish(here());
    v.hold();
    v.heard(2, Event::Committed("noise".into()), here());
    v.let_go(Talk::Discard, here());
    assert_eq!(v.heard(1, Event::Stopped(Reason::Asked), here()), [Outcome::Redraw]);

    // To turn the microphone off waits for nothing.
    let mut v = held();
    v.finish(here());
    v.toggle(here());
    assert_eq!(v.heard(2, Event::Committed("tắt mic".into()), here()), [Outcome::Spoken(Spoken::Off, Some(1))]);
}

#[test]
fn a_session_that_takes_too_long_holds_nothing_back() {
    let t0 = Instant::now();
    let mut v = two(t0);
    v.heard(2, Event::Committed("two".into()), at(t0, 1100));
    v.heard(2, Event::Stopped(Reason::Asked), at(t0, 1100));
    assert_eq!(v.due(at(t0, 4900).now), (vec![], Some(at(t0, 5000).now)));
    assert_eq!(v.due(at(t0, 5000).now), (vec![typed("two ")], Some(at(t0, 20_000).now)));
    // Late words are typed, but a late command is not.
    assert_eq!(v.heard(1, Event::Committed("one".into()), at(t0, 6000)), [Outcome::Redraw, typed("one ")]);
    assert_eq!(v.heard(1, Event::Committed("send".into()), at(t0, 6000)), [Outcome::Say(LATE.into())]);
    // One that never says that it is over is forgotten.
    assert!(v.shown().is_some());
    assert_eq!(v.due(at(t0, 20_000).now), (vec![Outcome::Redraw], None));
    assert_eq!(v.shown(), None);
    assert_eq!(v.heard(1, Event::Committed("ghost".into()), at(t0, 21_000)), []);
}

#[test]
fn a_command_belongs_to_the_pane_it_was_said_to() {
    let on = |pane| Here { now: Instant::now(), pane };
    let send = |pane| Outcome::Spoken(Spoken::Send, pane);
    // Fn: where the keys were as it was let go.
    let mut v = held();
    v.let_go(Talk::Finish, on(Some(1)));
    assert_eq!(v.heard(1, Event::Committed("send".into()), on(Some(2)))[1], send(Some(1)));
    // Hands-free: where they were as the piece began.
    let mut v = listening();
    v.heard(1, Event::Partial("se".into()), on(Some(1)));
    v.heard(1, Event::Partial("send".into()), on(Some(2)));
    assert_eq!(v.heard(1, Event::Committed("send".into()), on(Some(2)))[1], send(Some(1)));
    v.heard(1, Event::Partial("se".into()), on(None));
    v.finish(on(Some(2)));
    assert_eq!(v.heard(1, Event::Committed("send".into()), on(Some(2)))[1], send(None));
}

#[test]
fn a_command_does_not_act_without_the_words_before_it() {
    let t0 = Instant::now();
    let late = || Outcome::Say(LATE.into());
    let commit = |text: &str| Event::Committed(text.into());
    // They still have not come when it has waited long enough, ...
    let mut v = two(t0);
    v.heard(2, commit("gửi"), at(t0, 1100));
    assert_eq!(v.due(at(t0, 5000).now).0, [late()]);
    assert_eq!(v.heard(1, commit("git push"), at(t0, 6000)), [Outcome::Redraw, typed("git push ")]);
    // ... or it is said then.
    let mut v = two(t0);
    assert_eq!(v.heard(2, commit("gửi"), at(t0, 5500)), [Outcome::Redraw, late()]);

    // They are lost, before or after it comes.
    let gone = || Event::Stopped(Reason::Network("gone".into()));
    let mut v = two(t0);
    v.heard(2, commit("clear"), at(t0, 1100));
    let why = "Voice: connection lost: gone; the command after it was dropped";
    assert_eq!(v.heard(1, gone(), at(t0, 1200)), [Outcome::Say(why.into())]);
    let mut v = two(t0);
    assert_eq!(v.heard(1, gone(), at(t0, 1100)), [Outcome::Say("Voice: connection lost: gone".into())]);
    assert_eq!(v.heard(2, commit("gửi"), at(t0, 1200)), [late()]);
    // One begun after that acts.
    v.hold();
    v.let_go(Talk::Finish, at(t0, 2000));
    v.heard(2, Event::Stopped(Reason::Asked), at(t0, 2000));
    assert_eq!(v.heard(3, commit("gửi"), at(t0, 2100)), [Outcome::Redraw, Outcome::Spoken(Spoken::Send, Some(1))]);
}

#[test]
fn what_was_said_before_something_else_took_the_words_still_comes() {
    let elsewhere = |start: Instant, ms: u64| Here { pane: None, ..at(start, ms) };
    let commit = |t: &str| Event::Committed(t.into());
    let t0 = Instant::now();
    // Hands-free, with the last words of a hold still to come.
    let mut v = held();
    v.let_go(Talk::Finish, at(t0, 0));
    v.toggle(at(t0, 0));
    v.stands(Some(1));
    assert_eq!(v.leave(t0), Some(Mode::Free));
    assert_eq!((v.on(), v.leave(t0)), (false, None));
    let other = v.number();
    assert_eq!(v.heard(other, commit("send"), elsewhere(t0, 10)), [], "that is not for here");
    // Each comes with the pane it was said to, in the order it was said.
    assert_eq!(v.heard(2, commit("send"), elsewhere(t0, 10)), [Outcome::Redraw]);
    assert_eq!(v.heard(1, commit("ls"), elsewhere(t0, 20)), [Outcome::Redraw, typed("ls ")]);
    assert_eq!(v.heard(1, Event::Stopped(Reason::Asked), elsewhere(t0, 30)), [Outcome::Spoken(Spoken::Send, Some(1)), Outcome::Redraw]);
    v.heard(2, Event::Stopped(Reason::Asked), elsewhere(t0, 40));
    assert_eq!((v.shown(), v.due(t0)), (None, (vec![], None)));
    // No number is given twice.
    assert_eq!(v.hold(), Do::Start(other + 1, Mode::Held));
    assert_eq!(v.leave(t0), Some(Mode::Held));
}

#[test]
fn a_hold_that_was_none_is_dropped_also_after_something_else_took_the_words() {
    let mut v = held();
    v.stands(Some(1));
    v.leave(Instant::now());
    assert_eq!(v.let_go(Talk::Discard, here()), Do::Stop);
    assert_eq!(v.heard(1, Event::Committed("noise".into()), here()), []);
    // One that was let go in time, or that is over, is no chord's to drop.
    let mut v = held();
    v.stands(Some(1));
    v.leave(Instant::now());
    assert_eq!((v.let_go(Talk::Finish, here()), v.let_go(Talk::Discard, here())), (Do::Nothing, Do::Nothing));
    assert_eq!(v.heard(1, Event::Committed("ls".into()), here()), [Outcome::Redraw, typed("ls ")]);
}

#[test]
fn nothing_said_before_is_added_to_a_draft_in_a_prompt() {
    let mut v = held();
    let to = |pane| Here { pane: Some(pane), ..here() };
    assert!(v.talks_to(1, Some(1)) && !v.talks_to(2, Some(1)));
    v.let_go(Talk::Finish, to(2));
    v.hold();
    v.let_go(Talk::Finish, to(1));
    v.hold();
    v.let_go(Talk::Finish, to(1));
    // The last one waits for the two before it.
    assert_eq!(v.heard(3, Event::Committed("send".into()), here()), [Outcome::Redraw]);
    v.forget(1);
    assert_eq!(v.heard(2, Event::Committed("ls".into()), here()), []);
    assert_eq!(v.heard(3, Event::Committed("send".into()), here()), []);
    // What was said to another pane comes there.
    assert_eq!(v.heard(1, Event::Committed("ls".into()), here()), [Outcome::Redraw, Outcome::Spoken(text("ls "), Some(2))]);
}

#[test]
fn words_go_to_what_has_the_keys_but_never_to_a_draft_that_took_them_since() {
    let (words, send) = (text("ls "), Spoken::Send);
    assert_eq!((goes(&words, Some(1), Some(2), false), goes(&send, Some(1), Some(1), false)), (To::Keys, To::Keys));
    assert_eq!((goes(&send, Some(1), Some(2), false), goes(&send, Some(1), None, false)), (To::Moved, To::Keys));
    for spoken in [words, send] {
        assert_eq!(goes(&spoken, Some(1), None, true), To::Before(Some(1)));
        assert_eq!(goes(&spoken, None, None, true), To::Before(None));
    }
}
