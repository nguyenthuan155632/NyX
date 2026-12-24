//! A session's decisions, with a clock of the test's own.

use std::time::{Duration, Instant};

use crate::flow::{Act, Flow};
use crate::protocol::{self, ServerMessage};
use crate::{Event, Reason, Segments};

const RATE: u32 = 1000;
const IDLE: Duration = Duration::from_secs(60);
const PAUSE: Segments = Segments::Pause(Duration::from_millis(800));

fn started() -> ServerMessage {
    ServerMessage::Started { session_id: "s".into() }
}

fn partial(text: &str) -> ServerMessage {
    ServerMessage::Partial(text.into())
}

fn committed(text: &str) -> ServerMessage {
    ServerMessage::Committed(text.into())
}

fn error(kind: &str) -> ServerMessage {
    ServerMessage::Error { kind: kind.into(), text: "why".into() }
}

fn opening(segments: Segments) -> (Flow, Instant) {
    let now = Instant::now();
    (Flow::new(RATE, segments, IDLE, now), now)
}

fn open(segments: Segments) -> (Flow, Instant) {
    let (mut flow, now) = opening(segments);
    assert_eq!(flow.heard(started(), now), [Act::Tell(Event::Listening)]);
    (flow, now)
}

fn sent(acts: &[Act]) -> Vec<&str> {
    acts.iter()
        .filter_map(|act| match act {
            Act::Send(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn millis(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn end(reason: Reason) -> Vec<Act> {
    vec![Act::End(reason)]
}

/// A message with a tenth of a second of silence.
fn silence() -> String {
    protocol::audio(&[0; 100], RATE)
}

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn sound_before_the_socket_is_open_is_sent_once_it_is() {
    let (mut flow, now) = opening(PAUSE);
    assert!(sent(&flow.sound(&[7; 150])).is_empty());
    let acts = flow.heard(started(), now);
    assert_eq!(acts[0], Act::Tell(Event::Listening));
    assert_eq!(sent(&acts), [protocol::audio(&[7; 150], RATE)]);
}

#[test]
fn sound_goes_out_in_tenths_of_a_second() {
    let (mut flow, _) = open(PAUSE);
    assert!(sent(&flow.sound(&[1; 60])).is_empty());
    assert_eq!(sent(&flow.sound(&[1; 60])), [protocol::audio(&[1; 120], RATE)]);
}

#[test]
fn level_is_told_at_most_ten_times_a_second() {
    let (mut flow, _) = open(PAUSE);
    let levels = (0..100)
        .flat_map(|_| flow.sound(&[100; 10]))
        .filter(|act| matches!(act, Act::Tell(Event::Level(_))))
        .count();
    assert_eq!(levels, 10);
}

#[test]
fn commit_sends_the_rest_first() {
    let (mut flow, now) = open(Segments::Commit);
    flow.sound(&[1; 30]);
    let acts = flow.commit(now);
    assert_eq!(sent(&acts), [protocol::audio(&[1; 30], RATE), protocol::commit(RATE)]);
}

#[test]
fn commit_waits_for_the_socket() {
    let (mut flow, now) = opening(Segments::Commit);
    flow.sound(&[1; 30]);
    assert!(flow.commit(now).is_empty());
    let acts = flow.heard(started(), now);
    assert_eq!(sent(&acts), [protocol::audio(&[1; 30], RATE), protocol::commit(RATE)]);
}

#[test]
fn commit_makes_a_pause_and_keeps_what_is_said_meanwhile() {
    let (mut flow, now) = open(PAUSE);
    flow.sound(&[1; 30]);
    let rest = [vec![1; 30], vec![0; 70]].concat();
    assert_eq!(sent(&flow.commit(now)), [protocol::audio(&rest, RATE)]);
    // In real time, however late it is asked.
    assert!(flow.tick(now + millis(99)).is_empty());
    assert_eq!(sent(&flow.tick(now + millis(100))), [silence()]);
    assert_eq!(sent(&flow.tick(now + millis(350))), [silence(), silence()]);
    assert!(sent(&flow.sound(&[2; 100])).is_empty());
    assert!(flow.commit(now + millis(350)).is_empty());
    let acts = flow.heard(committed("xong"), now + millis(360));
    assert_eq!(acts[0], Act::Tell(Event::Committed("xong".into())));
    assert_eq!(sent(&acts), [protocol::audio(&[2; 100], RATE)]);
    // The sound goes straight out again.
    assert!(flow.tick(now + secs(1)).is_empty());
    assert_eq!(sent(&flow.sound(&[3; 100])).len(), 1);
}

#[test]
fn a_pause_without_an_answer_ends() {
    let (mut flow, now) = open(PAUSE);
    flow.commit(now);
    flow.sound(&[2; 100]);
    let acts = flow.tick(now + millis(2800));
    assert_eq!(sent(&acts).len(), 29);
    assert_eq!(sent(&acts)[28], protocol::audio(&[2; 100], RATE));
    assert!(flow.tick(now + secs(4)).is_empty());
}

#[test]
fn text_is_passed_on() {
    let (mut flow, now) = open(PAUSE);
    let tell = |event| vec![Act::Tell(event)];
    assert_eq!(flow.heard(partial("xin"), now), tell(Event::Partial("xin".into())));
    assert_eq!(flow.heard(committed("xin chào"), now), tell(Event::Committed("xin chào".into())));
}

#[test]
fn an_empty_partial_only_takes_shown_text_away() {
    let (mut flow, now) = open(PAUSE);
    assert!(flow.heard(partial(""), now).is_empty());
    flow.heard(partial("a"), now);
    assert_eq!(flow.heard(partial(""), now), [Act::Tell(Event::Partial(String::new()))]);
    assert!(flow.heard(partial(""), now).is_empty());
}

#[test]
fn an_empty_final_text_is_passed_on() {
    let (mut flow, now) = open(PAUSE);
    assert_eq!(flow.heard(committed(""), now), [Act::Tell(Event::Committed(String::new()))]);
}

#[test]
fn idle_counts_from_the_last_words() {
    let (mut flow, now) = open(PAUSE);
    assert!(flow.tick(now + secs(59)).is_empty());
    flow.heard(partial("một"), now + secs(50));
    // Neither nothing nor punctuation is speech.
    flow.heard(partial(""), now + secs(100));
    flow.heard(committed("..."), now + secs(105));
    assert!(flow.tick(now + secs(109)).is_empty());
    assert_eq!(flow.tick(now + secs(110)), end(Reason::Idle));
}

#[test]
fn a_service_that_does_not_answer() {
    let (mut flow, now) = opening(PAUSE);
    flow.opening(now + secs(5));
    assert!(flow.tick(now + secs(14)).is_empty());
    assert!(matches!(flow.tick(now + secs(15))[..], [Act::End(Reason::Network(_))]));
}

#[test]
fn finish_commits_and_waits_for_the_last_text() {
    let (mut flow, now) = open(Segments::Commit);
    flow.sound(&[1; 30]);
    let acts = flow.finish(now);
    assert_eq!(sent(&acts), [protocol::audio(&[1; 30], RATE), protocol::commit(RATE)]);
    assert!(flow.sound(&[1; 500]).is_empty());
    assert!(flow.tick(now + secs(2)).is_empty());
    assert_eq!(
        flow.heard(committed("xong"), now),
        [Act::Tell(Event::Committed("xong".into())), Act::End(Reason::Asked)]
    );
}

#[test]
fn finish_sends_silence_when_pauses_count() {
    let (mut flow, now) = open(PAUSE);
    flow.sound(&[1; 30]);
    let rest = [vec![1; 30], vec![0; 70]].concat();
    assert_eq!(sent(&flow.finish(now)), [protocol::audio(&rest, RATE)]);
    assert!(flow.sound(&[1; 500]).is_empty());
    assert_eq!(flow.tick(now + millis(200)), [Act::Send(silence()), Act::Send(silence())]);
    let tell = Act::Tell(Event::Committed("xong".into()));
    assert_eq!(flow.heard(committed("xong"), now + secs(1)), [tell]);
    assert!(sent(&flow.tick(now + millis(1499))).len() > 1);
    assert_eq!(flow.tick(now + millis(1500)), end(Reason::Asked));
}

#[test]
fn an_empty_final_text_does_not_end_a_finish_when_pauses_count() {
    let (mut flow, now) = open(PAUSE);
    flow.finish(now);
    let empty = Act::Tell(Event::Committed(String::new()));
    assert_eq!(flow.heard(committed(""), now), [empty]);
    assert!(!flow.tick(now + millis(2799)).contains(&Act::End(Reason::Asked)));
    assert_eq!(flow.tick(now + millis(2800)), end(Reason::Asked));
}

#[test]
fn the_answer_to_its_commit_ends_a_finish() {
    let (mut flow, now) = open(Segments::Commit);
    flow.finish(now);
    let acts = flow.heard(committed(""), now + millis(300));
    assert_eq!(acts, [Act::Tell(Event::Committed(String::new())), Act::End(Reason::Asked)]);

    // Not the answer to a commit before it.
    let (mut flow, now) = open(Segments::Commit);
    flow.commit(now);
    flow.finish(now);
    assert_eq!(flow.heard(committed("một"), now), [Act::Tell(Event::Committed("một".into()))]);
    let acts = flow.heard(committed("hai"), now);
    assert_eq!(acts.last(), Some(&Act::End(Reason::Asked)));
}

#[test]
fn finish_gives_up_after_a_while() {
    let (mut flow, now) = open(Segments::Commit);
    flow.finish(now);
    assert!(flow.tick(now + millis(2999)).is_empty());
    assert_eq!(flow.tick(now + secs(3)), end(Reason::Asked));

    let (mut flow, now) = open(PAUSE);
    flow.finish(now);
    assert_eq!(sent(&flow.tick(now + millis(2799))).len(), 27);
    assert_eq!(flow.tick(now + millis(2800)), end(Reason::Asked));
}

#[test]
fn finish_during_a_commit_sends_what_was_kept() {
    let (mut flow, now) = open(PAUSE);
    flow.commit(now);
    flow.sound(&[2; 100]);
    assert_eq!(sent(&flow.finish(now + millis(50))), [protocol::audio(&[2; 100], RATE)]);
    assert_eq!(sent(&flow.tick(now + millis(150))), [silence()]);
}

#[test]
fn finish_before_the_socket_is_open_keeps_the_words() {
    let (mut flow, now) = opening(Segments::Commit);
    flow.sound(&[1; 30]);
    assert!(flow.finish(now).is_empty());
    assert!(flow.finishing());
    let acts = flow.heard(started(), now + secs(1));
    assert_eq!(sent(&acts), [protocol::audio(&[1; 30], RATE), protocol::commit(RATE)]);
    let lost = Reason::Network("the last words did not come".into());
    assert!(flow.tick(now + secs(4)).is_empty());
    assert_eq!(flow.tick(now + millis(4030)), end(lost));
}

#[test]
fn errors_end_it_except_a_commit_too_soon() {
    let (mut flow, now) = open(PAUSE);
    assert_eq!(
        flow.heard(error("commit_throttled"), now),
        [Act::Tell(Event::Warning("why".into()))]
    );
    assert_eq!(
        flow.heard(error("quota_exceeded"), now),
        [Act::End(Reason::Server { kind: "quota_exceeded".into(), text: "why".into() })]
    );
}

#[test]
fn a_commit_too_soon_ends_a_finish_when_it_was_the_last() {
    let (mut flow, now) = open(Segments::Commit);
    flow.commit(now);
    flow.finish(now);
    let warning = Act::Tell(Event::Warning("why".into()));
    assert_eq!(flow.heard(error("commit_throttled"), now), [warning]);
    assert_eq!(flow.heard(error("commit_throttled"), now), end(Reason::Asked));
}

/// "A", a pause, "B", and then voice goes off before the text of A is here,
/// which can take longer than the pause that ends B.
#[test]
fn finish_does_not_take_an_earlier_text_for_the_last() {
    for (a, b) in [(200, 1200), (1000, 1400), (1000, 1499)] {
        let (mut flow, now) = open(PAUSE);
        flow.finish(now);
        let tell = |text: &str| [Act::Tell(Event::Committed(text.into()))];
        assert_eq!(flow.heard(committed("A"), now + millis(a)), tell("A"));
        assert!(flow.tick(now + millis(b)).iter().all(|act| matches!(act, Act::Send(_))));
        assert_eq!(flow.heard(committed("B"), now + millis(b)), tell("B"));
        assert_eq!(flow.tick(now + millis(b + 500)), end(Reason::Asked));
    }
}

#[test]
fn a_text_shortens_the_wait_unless_more_is_shown() {
    let (mut flow, now) = open(PAUSE);
    flow.finish(now);
    flow.heard(committed("A"), now + millis(200));
    assert!(!flow.tick(now + millis(1299)).contains(&Act::End(Reason::Asked)));
    assert_eq!(flow.tick(now + millis(1300)), end(Reason::Asked));

    let (mut flow, now) = open(PAUSE);
    flow.finish(now);
    flow.heard(committed("A"), now + millis(200));
    flow.heard(partial("B"), now + millis(400));
    assert!(flow.tick(now + millis(2500)).iter().all(|act| matches!(act, Act::Send(_))));
    flow.heard(committed("B"), now + millis(2600));
    // It never gets longer than it was.
    assert_eq!(flow.tick(now + millis(2800)), end(Reason::Asked));
}

#[test]
fn last_words_that_never_come_are_told() {
    let lost = || end(Reason::Network("the last words did not come".into()));
    for (segments, limit) in [(PAUSE, 2800), (Segments::Commit, 3000)] {
        let (mut flow, now) = open(segments);
        flow.heard(partial("một"), now);
        flow.finish(now);
        assert_eq!(flow.tick(now + millis(limit)), lost());
    }
}

#[test]
fn a_commit_without_an_answer_is_told() {
    let (mut flow, now) = open(Segments::Commit);
    flow.sound(&[1; 30]);
    flow.finish(now);
    assert!(flow.tick(now + millis(2999)).is_empty());
    let lost = Reason::Network("the last words did not come".into());
    assert_eq!(flow.tick(now + secs(3)), end(lost));
}

#[test]
fn what_was_kept_until_the_service_opened_takes_longer() {
    let lost = Reason::Network("the last words did not come".into());
    for finish_first in [true, false] {
        let (mut flow, now) = opening(Segments::Commit);
        flow.sound(&[1; 4000]);
        if finish_first {
            flow.finish(now);
        }
        flow.heard(started(), now);
        flow.finish(now + millis(50));
        assert!(flow.tick(now + millis(6999)).is_empty());
        assert_eq!(flow.tick(now + secs(7)), end(lost.clone()));
    }
    // By then it has long gone through that.
    let (mut flow, now) = opening(Segments::Commit);
    flow.sound(&[1; 4000]);
    flow.heard(started(), now);
    flow.finish(now + secs(20));
    assert_eq!(flow.tick(now + secs(23)), end(lost));
}

#[test]
fn a_microphone_that_fails_does_not_take_the_words_along() {
    let broken = || Reason::Mic("gone".into());
    let (mut flow, now) = open(Segments::Commit);
    flow.heard(partial("một"), now);
    let acts = flow.end(broken(), now);
    assert_eq!(acts, [Act::MicOff, Act::Send(protocol::commit(RATE))]);
    let acts = flow.heard(committed("một"), now + millis(300));
    assert_eq!(acts, [Act::Tell(Event::Committed("một".into())), Act::End(broken())]);

    // Nor where a pause ends a piece: the service is sent one.
    let (mut flow, now) = open(PAUSE);
    flow.heard(partial("một"), now);
    let acts = flow.end(broken(), now);
    assert_eq!(acts.first(), Some(&Act::MicOff));
    assert!(!acts.contains(&Act::End(broken())));
    assert!(flow.finishing());
    let acts = flow.heard(committed("một"), now + secs(1));
    assert_eq!(acts.first(), Some(&Act::Tell(Event::Committed("một".into()))));
    let ended = |acts: Vec<Act>| acts.contains(&Act::End(broken()));
    assert!(ended(acts) || ended(flow.tick(now + secs(4))));

    // With nothing shown there is nothing to save.
    let (mut flow, now) = open(PAUSE);
    assert_eq!(flow.end(broken(), now), end(broken()));
}

#[test]
fn the_text_of_an_earlier_piece_kept_before_the_open_is_not_the_last() {
    let (mut flow, now) = opening(PAUSE);
    flow.sound(&[1; 4000]);
    flow.heard(started(), now);
    flow.finish(now + millis(50));
    // The first of two pieces said in those four seconds.
    flow.heard(committed("một"), now + millis(2300));
    let ended = |acts: Vec<Act>| acts.iter().any(|act| matches!(act, Act::End(_)));
    assert!(!ended(flow.tick(now + millis(2900))));
    assert!(!ended(flow.tick(now + millis(4700))));
    let acts = flow.heard(committed("hai"), now + millis(5000));
    assert_eq!(acts.first(), Some(&Act::Tell(Event::Committed("hai".into()))));
}

#[test]
fn a_close_after_the_last_text_is_no_loss() {
    let lost = Reason::Network("why".into());
    let (mut flow, now) = open(PAUSE);
    assert_eq!(flow.closed("why".into()), lost);
    flow.finish(now);
    assert_eq!(flow.closed("why".into()), lost);
    flow.heard(committed("một"), now);
    assert_eq!(flow.closed("why".into()), Reason::Asked);
    flow.heard(partial("hai"), now);
    assert_ne!(flow.closed("why".into()), Reason::Asked);
}

#[test]
fn idle_does_not_throw_away_what_waits_for_a_commit() {
    let (mut flow, now) = open(Segments::Commit);
    flow.heard(partial("một"), now);
    let acts = flow.tick(now + IDLE);
    assert_eq!(acts, [Act::MicOff, Act::Send(protocol::commit(RATE))]);
    assert!(flow.finishing());
    let acts = flow.heard(committed("một"), now + IDLE + millis(300));
    assert_eq!(acts, [Act::Tell(Event::Committed("một".into())), Act::End(Reason::Idle)]);

    // Nothing was said since the last commit.
    let (mut flow, now) = open(Segments::Commit);
    assert_eq!(flow.tick(now + IDLE), end(Reason::Idle));
}
