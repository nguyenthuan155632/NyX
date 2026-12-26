//! What a reference is and how long it counts, what a label may be, and when
//! the pointer is drawn, with a clock of the test's own.

use super::*;

const SOON: Duration = Duration::from_millis(10);

fn words(text: &str) -> Words {
    Words::parse(text).unwrap_or_else(|why| panic!("{text:?}: {why}"))
}

/// A request with two targets, given at `now`.
fn given(now: Instant) -> (Reply, [Ref; 2]) {
    let refs = [Ref::fresh(), Ref::fresh()];
    (Reply::new(refs.clone().map(Some), now), refs)
}

fn marks(reply: &Reply) -> Vec<(Slot, &str)> {
    reply.marks().collect()
}

#[test]
fn references_are_random_and_say_nothing() {
    let many: Vec<Ref> = (0..2000).map(|_| Ref::fresh()).collect();
    let distinct: std::collections::HashSet<&str> = many.iter().map(Ref::as_str).collect();
    assert_eq!(distinct.len(), many.len());
    for reference in &many {
        assert_eq!(Ref::parse(reference.as_str()).as_ref(), Some(reference));
        assert_eq!(reference.as_str().len(), 18);
        assert_eq!(format!("{reference:?}"), "Ref(p_…)");
    }
    // Every letter is as likely in every place: none of them is the clock's
    // or a counter's.
    for place in 2..18 {
        let seen: std::collections::HashSet<u8> = many.iter().map(|r| r.as_str().as_bytes()[place]).collect();
        assert_eq!(seen.len(), LETTERS.len(), "place {place}");
    }
}

#[test]
fn only_what_has_the_form_of_a_reference_is_one() {
    for bad in ["", "p_", "p_M8d2K7", "0123456789abcdef", "p_0123456789abcde", "p_0123456789abcdefg", "p_0123456789abcdeI", "p_0123456789abcde\n", "P_0123456789abcdef", "p_0123456789abcdé"] {
        assert_eq!(Ref::parse(bad), None, "{bad:?}");
    }
}

#[test]
fn a_label_is_one_line_that_shows_as_it_is() {
    assert_eq!(words("The request was “unauthorized”").text(), "The request was “unauthorized”");
    assert_eq!(words("  xem   dòng này  ").text(), "xem dòng này");
    // Marks that turn the text around, that show nothing, or that hide some
    // more of it.
    assert_eq!(words("safe\u{202e}txt.exe\u{202c}").text(), "safetxt.exe");
    assert_eq!(words("a\u{200b}b\u{2060}c\u{feff}d\u{ad}e\u{3164}f\u{e0041}g").text().replace(' ', ""), "abcdefg");
    assert_eq!(words("\u{061c}\u{2067}a\u{2069}").text().trim(), "a");
    // The same rule as for what is shared: what is written with them keeps them.
    for text in ["می\u{200C}خواهم", "क्\u{200D}ष", "👩🏽‍💻 ❤\u{FE0F}", "👩🏽‍❤\u{FE0F}‍💋‍👨🏻", "🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}"] {
        assert_eq!(words(text).text(), text);
        assert_eq!(super::super::payload::clean(text), text);
    }
    assert_eq!(words("lo\u{200C}\u{200D}g\u{FE00}in\u{E0100}\u{200E}").text(), "login");
    // A tower of accents.
    assert_eq!(words(&format!("e{}!", "\u{301}".repeat(60))).text().chars().count(), 7);
    assert_eq!(words("ệ").text(), "ệ");
    for bad in ["", "   ", "\u{200b}", "\u{202e}\u{2800}\u{3164}", "a\nb", "a\rb", "a\tb", "\u{1b}[31ma", "a\u{9b}b", "a\0", "\u{7f}a"] {
        assert!(Words::parse(bad).is_err(), "{bad:?}");
    }
    assert!(Words::parse(&"é".repeat(MOST_WORDS)).is_ok());
    assert!(Words::parse(&"é".repeat(MOST_WORDS + 1)).unwrap_err().contains("81"));
}

#[test]
fn a_reference_counts_for_its_target_until_its_time_is_over() {
    let now = Instant::now();
    let (mut reply, [a, b]) = given(now);
    let slots = |reply: &Reply, at| [&a, &b, &Ref::fresh()].map(|r| reply.slot(r, at));
    assert_eq!(slots(&reply, now), [Some(Slot::A), Some(Slot::B), None]);
    let last = now + COUNTS - SOON;
    assert_eq!(slots(&reply, last), [Some(Slot::A), Some(Slot::B), None]);
    assert_eq!(reply.point(Slot::A, words("here"), last, false), Ok(true));
    // Nothing is armed for it: it is seen when one is used.
    assert_eq!(reply.due(last), (false, None));
    assert_eq!(slots(&reply, now + COUNTS), [None, None, None]);
    assert_eq!(marks(&reply), [(Slot::A, "here")], "what was said stays to be read");
}

#[test]
fn a_mark_is_replaced_and_cleared_alone() {
    let now = Instant::now();
    let (mut reply, _) = given(now);
    assert_eq!(reply.pointer(now), None);
    assert!(!reply.clear(Slot::A), "there is none yet");
    assert_eq!(reply.point(Slot::A, words("one"), now, false), Ok(true));
    assert_eq!(reply.point(Slot::A, words("two"), now, false), Ok(true));
    assert_eq!(reply.point(Slot::B, words("other"), now, true), Ok(true));
    assert_eq!(marks(&reply), [(Slot::A, "two"), (Slot::B, "other")]);
    assert_eq!(reply.pointer(now), Some((Slot::B, None)));
    // The pointer is at B: it does not go to A instead.
    assert!(reply.clear(Slot::B));
    assert_eq!((marks(&reply), reply.pointer(now)), (vec![(Slot::A, "two")], None));
    assert_eq!(reply.point(Slot::B, words("again"), now, true), Ok(true));
    assert!(reply.clear(Slot::A));
    assert_eq!((marks(&reply), reply.pointer(now)), (vec![(Slot::B, "again")], Some((Slot::B, None))));
}

#[test]
fn a_target_that_is_lost_takes_its_reference_and_mark_along() {
    let now = Instant::now();
    let (mut reply, [a, b]) = given(now);
    reply.point(Slot::A, words("a"), now, true).unwrap();
    reply.point(Slot::B, words("b"), now, true).unwrap();
    reply.lose(Slot::A);
    assert_eq!((reply.slot(&a, now), reply.slot(&b, now)), (None, Some(Slot::B)));
    assert_eq!(marks(&reply), [(Slot::B, "b")]);
    assert!(!reply.has(Slot::A) && reply.has(Slot::B));
}

#[test]
fn an_agent_that_ended_leaves_nothing() {
    let now = Instant::now();
    let (mut reply, [a, b]) = given(now);
    reply.point(Slot::A, words("a"), now, false).unwrap();
    reply.point(Slot::B, words("b"), now, false).unwrap();
    reply.spoke(now);
    assert!(reply.leave() && !reply.leave(), "it is news once");
    assert!(reply.left() && marks(&reply).is_empty() && reply.pointer(now).is_none());
    assert_eq!((reply.slot(&a, now), reply.slot(&b, now)), (None, None));
    // Its shell prints, and nobody looks for the agent again.
    reply.spoke(now);
    assert_eq!(reply.due(now + LOOK), (false, None));
}

#[test]
fn the_pointer_moves_for_a_moment_and_then_nothing_is_due() {
    let start = Instant::now();
    let (mut reply, _) = given(start);
    // To the first target it does not come from anywhere.
    reply.point(Slot::A, words("a"), start, false).unwrap();
    assert_eq!((reply.pointer(start), reply.due(start)), (Some((Slot::A, None)), (false, None)));
    // New words at the same target do not move it.
    reply.point(Slot::A, words("a, still"), start, false).unwrap();
    assert_eq!(reply.due(start), (false, None));
    reply.point(Slot::B, words("b"), start, false).unwrap();
    let (mut now, mut frames, mut last) = (start, 0, 0.0);
    loop {
        let (draw, next) = reply.due(now);
        frames += usize::from(draw);
        let Some(next) = next else { break };
        assert!(next > now && next <= now + FRAME, "it is not drawn all the time");
        let Some((Slot::B, Some((Slot::A, part)))) = reply.pointer(now) else { panic!("it is on its way") };
        assert!(part >= last && part < 1.0);
        (now, last) = (next, part);
    }
    // The last one draws it where it stays.
    assert!((20..=30).contains(&frames), "{frames}");
    assert!(now >= start + GLIDE && now < start + GLIDE + 2 * FRAME && last > 0.9);
    assert_eq!(reply.pointer(now), Some((Slot::B, None)));
    for later in [SOON, GLIDE, Duration::from_secs(3600)] {
        assert_eq!(reply.due(now + later), (false, None));
    }
}

#[test]
fn with_less_motion_the_pointer_is_there_at_once() {
    let now = Instant::now();
    let (mut reply, _) = given(now);
    for (slot, text) in [(Slot::A, "a"), (Slot::B, "b"), (Slot::A, "c")] {
        assert_eq!(reply.point(slot, words(text), now, true), Ok(true));
        assert_eq!((reply.pointer(now), reply.due(now)), (Some((slot, None)), (false, None)));
    }
}

#[test]
fn a_mark_that_goes_stops_the_pointer() {
    for gone in Slot::ALL {
        let now = Instant::now();
        let (mut reply, _) = given(now);
        reply.point(Slot::A, words("a"), now, false).unwrap();
        reply.point(Slot::B, words("b"), now, false).unwrap();
        reply.clear(gone);
        assert_eq!(reply.due(now + SOON), (false, None), "{gone:?}");
    }
}

#[test]
fn an_agent_that_points_all_the_time_is_told_to_wait() {
    let now = Instant::now();
    let (mut reply, _) = given(now);
    let mut point = |n: u32, at: Instant| reply.point(Slot::A, words(&format!("label {n}")), at, true);
    assert!((0..IN_A_ROW).all(|n| point(n, now) == Ok(true)));
    assert_eq!(point(99, now + SOON), Err(TooOften));
    // Said again it is no change, and it is a question all the same.
    assert_eq!(point(IN_A_ROW - 1, now + SOON), Err(TooOften));
    assert_eq!((point(100, now + AGAIN), point(101, now + AGAIN + SOON)), (Ok(true), Err(TooOften)));
    // However long it was quiet, no more than at first.
    let later = now + Duration::from_secs(600);
    assert!((200..200 + IN_A_ROW).all(|n| point(n, later) == Ok(true)));
    assert_eq!(point(300, later), Err(TooOften));
}

#[test]
fn an_agent_is_looked_for_once_after_it_printed_much() {
    let now = Instant::now();
    let (mut reply, _) = given(now);
    assert!(!reply.looks(now));
    (0..100).for_each(|n| reply.spoke(now + n * Duration::from_millis(1)));
    assert_eq!(reply.due(now), (false, Some(now + LOOK)));
    assert!(!reply.looks(now + LOOK - SOON) && reply.looks(now + LOOK) && !reply.looks(now + LOOK));
    assert_eq!(reply.due(now + LOOK), (false, None));
}
