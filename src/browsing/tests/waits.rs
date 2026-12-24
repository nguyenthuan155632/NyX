use super::*;

fn gone(text: &str) -> Command {
    Command::Until(Until::Gone(text.into()))
}

/// A page where `command` waits as ticket 2, and is not over at once: and
/// the tag of its script.
fn waiting(command: Command) -> (Pane, u64) {
    let mut p = Pane::open();
    p.run(2, command);
    let tag = p.tag_of("wait");
    p.answer_tag(tag, holds(false));
    assert!(p.silent());
    (p, tag)
}

#[test]
fn a_wait_for_the_page_is_parsed() {
    let parse = |list: &[&str]| parse_command(&words(list));
    assert_eq!(parse(&["wait", "--text", "Loaded  result"]), Ok(text("Loaded  result")));
    assert_eq!(parse(&["wait", "--text=a=b"]), Ok(text("a=b")));
    assert_eq!(parse(&["wait", "--text", "--quiet"]), Ok(text("--quiet")));
    assert_eq!(parse(&["wait", "--gone", "Loading…"]), Ok(gone("Loading…")));
    assert_eq!(parse(&["wait", "--quiet"]), Ok(QUIETLY));
    for bad in [&["wait", "--text"][..], &["wait", "--gone"], &["wait", "--text="], &["wait", "--text", " \n"], &["wait", "--text", "\u{200e}"]] {
        assert!(parse(bad).unwrap_err().contains("needs the text to wait for"), "{bad:?}");
    }
    for bad in [&["wait", "--text", "a", "b"][..], &["wait", "--quiet", "a"], &["wait", "--quiet=1"], &["wait", "--quiet", "--text", "a"], &["wait", "--idle"]] {
        assert!(parse(bad).unwrap_err().starts_with("wait takes one of"), "{bad:?}");
    }
    assert!(parse(&["wait", "p2", "--text", "a"]).is_err());
    assert_eq!(waits_for_page(&words(&["wait", "--quiet"]), None), Some(CHANGES));
    assert_eq!(waits_for_page(&words(&["click", "e3", "--read", "--until-text", "a"]), None), Some(PATIENCE));
    assert_eq!(waits_for_page(&words(&["back", "--until-gone", "a"]), Some(REST)), Some(REST));
    for not in [&["wait"][..], &["wait", "p2"], &["wait", "--text"], &["read"], &["click", "e3"]] {
        assert_eq!(waits_for_page(&words(not), None), None, "{not:?}");
    }
}

#[test]
fn text_that_is_there_already_ends_the_wait_at_once() {
    let mut p = Pane::open();
    p.run(2, text("Loaded result"));
    assert!(p.silent());
    assert_eq!(p.page.view().now, "waiting for “Loaded result”");
    // It asks nothing and does nothing to the page.
    let tag = p.tag_of("wait");
    assert!(p.ran(pagescript::wait(tag, "Loaded result", false)));
    assert!(!p.out.contains(&Effect::Acts) && p.prompt().is_none());
    assert_eq!(p.out.iter().filter(|e| matches!(e, Effect::Eval { .. })).count(), 1);
    assert!(p.out.iter().all(|e| !matches!(e, Effect::Eval { gesture: true, .. })));
    p.answer_tag(tag, holds(true));
    assert_eq!(p.said(2), "ok  “Loaded result” is on the page");
    assert!(!p.stops_looking(), "it never began");
    assert_eq!(p.log()[1], (Verb::Wait, "for “Loaded result”", "ok"));
    assert_eq!((p.page.view().last, p.page.view().now), ("saw “Loaded result”", ""));
    assert_eq!(p.page.wake(), None);
}

#[test]
fn text_that_comes_later_or_goes_ends_the_wait() {
    for (command, said) in [
        (text("Loaded result"), "ok  “Loaded result” is on the page"),
        (gone("Loading…"), "ok  “Loading…” is not on the page"),
        (QUIETLY, "ok  the page is quiet"),
    ] {
        let (mut p, tag) = waiting(command);
        p.pass(700);
        assert!(p.out.is_empty());
        // Word of another wait is not for this one.
        p.tells(tag + 1);
        assert!(p.silent());
        p.tells(tag);
        assert_eq!(p.said(2), said);
        assert!(!p.stops_looking(), "it ended itself");
        p.tells(tag);
        assert!(p.silent());
        assert_eq!(p.page.wake(), None);
    }
}

#[test]
fn a_wait_for_the_page_ends_in_time() {
    for (command, why) in [
        (text("x"), "“x” is not on the page yet"),
        (gone("x"), "“x” is still on the page"),
        (QUIETLY, "the page keeps changing"),
    ] {
        let (mut p, tag) = waiting(command);
        assert_eq!(p.page.wake(), Some(p.now + CHANGES));
        p.pass(9_999);
        assert!(p.out.is_empty());
        p.pass(1);
        assert_eq!(p.said(2), format!("timed-out  {why}; see what is there with nyx web read, then go on or wait again"));
        assert!(p.stops_looking());
        p.tells(tag);
        assert!(p.silent());
        // The next command does not stand in line.
        p.run(3, Command::Read(vec![]));
        p.answer_eval(snapshot(4, 5, "Surface"));
        assert!(p.said(3).starts_with("ok"));
    }
    // As long as the command says, but the page is looked at once.
    for (secs, ms) in [(60, 60_000), (2, 2000), (0, 250)] {
        let mut p = Pane::open();
        p.out = p.page.command(2, "claude", text("x"), Some(Duration::from_secs(secs)), p.now);
        p.pass(ms - 1);
        assert!(p.silent());
        p.pass(1);
        assert!(p.said(2).starts_with("timed-out"), "{secs}");
    }
    // A long text is cut.
    let mut p = Pane::open();
    p.run(2, text(&"é".repeat(500)));
    p.pass(10_000);
    assert_eq!(p.said(2).matches('é').count(), AWAITED);
}

#[test]
fn a_wait_goes_on_in_the_page_that_comes() {
    for command in [text("Next"), gone("Loading…"), QUIETLY] {
        let (mut p, old) = waiting(command.clone());
        // A page that is being left is not what is waited for.
        p.leaves(NEXT, false);
        assert!(p.stops_looking());
        p.tells(old);
        assert!(p.silent());
        p.comes(NEXT, "Next");
        if matches!(command, Command::Until(Until::Text(_))) {
            // Its script may not be there so early: that is no error.
            let early = p.tag_of("wait");
            p.answer_tag(early, json!({ "error": "the page is not ready" }));
            assert!(p.silent());
            p.is_ready();
            assert_ne!(p.tag_of("wait"), early);
        } else {
            // Nothing is missed in a page that is not there yet.
            assert!(p.page.watching.is_none());
            p.is_ready();
            assert_eq!(p.page.watching.is_some(), command != QUIETLY, "pictures still load");
        }
        p.state(NEXT, "Next", false);
        p.out = p.page.finished(p.now);
        let tag = p.page.watching.expect("it looks").tag;
        p.answer_tag(tag, holds(false));
        assert!(p.silent());
        p.pass(3000);
        p.tells(tag);
        assert!(p.said(2).starts_with("ok"), "{command:?}");
    }
    // The time is that of the whole wait.
    let (mut p, _) = waiting(text("Next"));
    p.pass(6000);
    p.leaves(NEXT, false);
    p.pass(4000);
    assert!(p.said(2).starts_with("timed-out  the page still loads;"));
    // A navigation that came to nothing: the page is looked at again.
    let (mut p, old) = waiting(text("Next"));
    p.leaves(NEXT, false);
    p.state(URL, "Surface", false);
    assert_ne!(p.tag_of("wait"), old);
    // A page that did not come is told.
    let (mut p, _) = waiting(text("Next"));
    p.out = p.page.failed(NEXT.into(), Failure::HostNotFound, p.now);
    assert!(p.said(2).starts_with("host-not-found"));
}

#[test]
fn taking_over_ends_a_wait_for_the_page() {
    let (mut p, tag) = waiting(text("x"));
    p.take_over();
    assert_eq!(p.said(2), "paused  the person took over, the wait is over");
    assert!(p.stops_looking());
    p.tells(tag);
    assert!(p.silent());
    p.run(3, text("x"));
    assert_eq!(p.said(3), "paused  the person has the page");
    assert!(p.page.watching.is_none());
}

#[test]
fn a_wait_nobody_asks_about_leaves_the_page() {
    let (mut p, _) = waiting(QUIETLY);
    p.run(3, Command::Read(vec![]));
    assert!(p.page.forget(9, p.now).is_empty());
    p.out = p.page.forget(2, p.now);
    assert!(p.silent() && p.stops_looking());
    assert_eq!(p.log()[1], (Verb::Wait, "for the page to be quiet", "stopped"));
    // What stood in line goes on.
    p.answer_eval(snapshot(4, 5, "Surface"));
    assert!(p.said(3).starts_with("ok"));
    // Another wait in line gets a script of its own.
    let (mut p, old) = waiting(QUIETLY);
    p.run(3, text("x"));
    p.pass(10_000);
    assert!(p.said(2).starts_with("timed-out") && p.stops_looking());
    let tag = p.tag_of("wait");
    assert_ne!(tag, old);
    p.answer_tag(tag, holds(true));
    assert_eq!(p.said(3), "ok  “x” is on the page");
    // The same when the program ends.
    let (mut p, _) = waiting(QUIETLY);
    p.out = p.page.leave("gone", p.now);
    assert!(p.said(2).starts_with("error") && p.stops_looking());
}

#[test]
fn a_wait_for_the_page_ends_when_the_person_is_needed() {
    // A question the page leads to is asked at once, not after the wait.
    let (mut p, _) = waiting(text("x"));
    p.out = p.page.blocked("https://evil.example/".into(), p.now);
    assert_eq!(p.said(2), format!("needs-permission p1  open evil.example\n{NOT_DONE}"));
    assert!(p.stops_looking() && p.prompt().is_some());
    p.run(3, text("x"));
    assert_eq!(p.said(3), format!("needs-permission p1  open evil.example\n{NOT_DONE}"));
    let (mut p, _) = waiting(text("x"));
    p.out = p.page.download(7, "a.pdf", "docs.nyx.test", false, p.now, p.now).expect("asked");
    assert!(p.said(2).starts_with("needs-permission p1  download “a.pdf”"));
    // A dialog, before or during it.
    let (mut p, _) = waiting(text("x"));
    p.out = p.page.dialog(Some("Sure?"), p.now);
    assert!(p.said(2).starts_with("error  the page shows a dialog"));
    p.run(3, QUIETLY);
    assert!(p.said(3).starts_with("error  the page shows a dialog"));
    // No page.
    let mut p = Pane::new(&shared());
    p.run(1, QUIETLY);
    assert_eq!(p.said(1), "error  no page is open");
    // Who acts is told that it did not.
    p.run(2, Command::Click(1));
    assert_eq!(p.said(2), format!("error  no page is open\n{NOT_DONE}"));
}

#[test]
fn a_wait_the_script_cannot_do_says_so() {
    let mut p = Pane::open();
    p.run(2, text("x"));
    p.answer_eval(json!({ "error": "the page is not ready" }));
    assert_eq!(p.said(2), "error  the page is not ready");
}
