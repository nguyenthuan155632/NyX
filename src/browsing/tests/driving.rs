use super::*;

/// `claude` is told nothing of the person's page.
fn sees_nothing(p: &mut Pane) {
    let commands = [Command::Read(vec![]), Command::Part(2), Command::Until(Until::Quiet),Command::Press(Key::Return, None), Command::Click(1), Command::Type(1, "x".into()), Command::Shot("/tmp/a.png".into()), Command::Back];
    for (ticket, command) in (30..).zip(commands) {
        p.run(ticket, command);
        assert_eq!(p.said(ticket), NOT_YOURS);
        assert!(!p.out.iter().any(|e| matches!(e, Effect::Shot { .. } | Effect::Back)));
    }
    p.run(40, Command::Status);
    assert_eq!(p.said(40), "ok  no page is open, claude drives");
}

#[test]
fn the_persons_page_under_a_failed_load_is_not_the_agents() {
    let mut p = comes_for(URL);
    p.out = p.page.failed(URL.into(), Failure::Offline, p.now);
    assert!(p.said(20).starts_with("offline"));
    p.run(21, Command::Read(vec![]));
    assert!(p.said(21).starts_with("offline"), "{:?}", p.out);
    p.run(22, Command::Back);
    assert_eq!(p.said(22), NOT_YOURS);
    // Its own page once that is there.
    p.run(23, Command::Open(URL.into()));
    p.arrive(URL, "Surface");
    p.answer_eval(snapshot(4, 6, "Surface"));
    assert!(p.said(23).starts_with("ok  “Surface”"));
    p.run(24, Command::Read(vec![]));
    p.answer_eval(snapshot(6, 8, "Surface"));
    assert!(p.said(24).starts_with("ok"));
}

#[test]
fn the_persons_page_is_not_the_agents_when_a_file_came_instead() {
    let mut p = comes_for(URL);
    p.state("https://bank.test/", "Balance", true);
    p.sends_file(5);
    assert!(p.said(20).starts_with("needs-permission"));
    p.state("https://bank.test/", "Balance", false);
    p.answer(Answer::Deny);
    sees_nothing(&mut p);
}

#[test]
fn the_persons_page_is_not_the_agents_when_the_site_was_refused() {
    let mut p = comes_for("https://evil.example/");
    assert!(p.said(20).starts_with("needs-permission"), "{:?}", p.out);
    p.answer(Answer::Deny);
    sees_nothing(&mut p);
    // Handed over on purpose it is.
    p.take_over();
    p.hand_back();
    p.answer_eval(changes(&[], None));
    p.run(50, Command::Read(vec![]));
    assert!(p.ran(pagescript::snapshot(4)), "{:?}", p.out);
}

#[test]
fn an_agent_does_not_go_back_to_the_persons_page() {
    const NONE: &str = "error  there is no page before this one";
    for theirs in ["https://docs.nyx.test/private", "https://bank.test/"] {
        let mut p = persons();
        p.page.touched(p.now);
        p.arrive_at(theirs, 3);
        p.run(20, Command::Open(URL.into()));
        p.arrive_at(URL, 4);
        p.answer_eval(snapshot(4, 6, "Surface"));
        assert!(p.said(20).starts_with("ok"));
        p.run(21, Command::Back);
        assert_eq!(p.said(21), NONE, "{theirs}");
        assert!(!p.out.contains(&Effect::Back) && p.prompt().is_none());
        // Its own it may.
        p.run(22, Command::Open("https://docs.nyx.test/report".into()));
        p.arrive_at("https://docs.nyx.test/report", 5);
        p.answer_eval(snapshot(6, 8, "Report"));
        p.run(23, Command::Back);
        assert!(p.out.contains(&Effect::Back));
        p.arrive_at(URL, 4);
        assert!(p.said(23).starts_with("ok"));
        p.run(24, Command::Back);
        assert_eq!(p.said(24), NONE);
        // Handed over, all of it is.
        p.take_over();
        p.hand_back();
        p.answer_eval(changes(&[], None));
        p.run(25, Command::Back);
        assert!(p.out.contains(&Effect::Back) && p.silent());
    }
}

#[test]
fn a_page_that_goes_back_itself_shows_the_agent_nothing_of_the_persons() {
    let mut p = persons();
    p.page.touched(p.now);
    p.arrive_at("https://docs.nyx.test/private", 3);
    p.run(20, Command::Open(URL.into()));
    p.arrive_at(URL, 4);
    p.answer_eval(snapshot(4, 6, "Surface"));
    let tag = pressed(&mut p, 21);
    p.answer_tag(tag, done());
    p.arrive_at("https://docs.nyx.test/private", 3);
    assert_eq!(p.said(21), NOT_YOURS);
    sees_nothing(&mut p);
    // Its next page is its own again.
    p.run(50, Command::Open(URL.into()));
    p.arrive_at(URL, 4);
    p.answer_eval(snapshot(6, 8, "Surface"));
    assert!(p.said(50).starts_with("ok"));
    p.run(51, Command::Read(vec![]));
    assert!(p.silent());
}

#[test]
fn an_answer_that_comes_once_the_page_is_the_persons_again_is_not_told() {
    let went_back = |command: Command| {
        let mut p = persons();
        p.page.touched(p.now);
        p.arrive_at("https://docs.nyx.test/private", 3);
        p.run(20, Command::Open(URL.into()));
        p.arrive_at(URL, 4);
        if !matches!(command, Command::Open(_)) {
            p.answer_eval(snapshot(4, 6, "Surface"));
            p.run(21, command);
        }
        let tag = p.page.tag;
        p.arrive_at("https://docs.nyx.test/private", 3);
        assert!(p.silent());
        (p, tag)
    };
    let (mut p, tag) = went_back(Command::Read(vec![]));
    p.answer_tag(tag, snapshot(6, 9, "Private"));
    assert_eq!(p.said(21), NOT_YOURS);
    assert_eq!(p.page.next, 9, "its numbers are used all the same");
    let (mut p, tag) = went_back(Command::Read(vec![4]));
    p.answer_tag(tag, json!({ "text": "Balance" }));
    assert_eq!(p.said(21), NOT_YOURS);
    let (mut p, tag) = went_back(Command::Open(URL.into()));
    p.answer_tag(tag, snapshot(4, 6, "Private"));
    assert_eq!(p.said(20), NOT_YOURS);
    sees_nothing(&mut p);
}

#[test]
fn a_slow_address_with_a_part_opened_again_is_waited_for() {
    const SLOW: &str = "https://docs.nyx.test/slow#part";
    let mut p = Pane::open();
    p.run(2, Command::Open(SLOW.into()));
    let state = State { url: SLOW.into(), shown: URL.into(), title: "Surface".into(), loading: true, ..State::default() };
    p.out = p.page.changed(state, p.now);
    p.pass(PATIENCE.as_millis() as u64);
    assert!(p.said(2).starts_with("loading"));
    // The page before is still there, and is not what was asked for.
    p.run(3, Command::Open(SLOW.into()));
    assert_eq!(p.loads(), [SLOW]);
    p.pass(400);
    assert!(p.silent() && !p.out.iter().any(|e| matches!(e, Effect::Eval { .. })), "{:?}", p.out);
    p.arrive(SLOW, "Slow");
    p.answer_eval(snapshot(4, 6, "Slow"));
    assert!(p.said(3).starts_with("ok  “Slow”"));
    // A part of the page that is there loads nothing, and is not waited for.
    p.run(4, Command::Open("https://docs.nyx.test/slow#other".into()));
    p.pass(400);
    assert!(p.ran(pagescript::snapshot(6)), "{:?}", p.out);
}

#[test]
fn a_page_allowed_once_that_came_late_is_the_agents() {
    let mut p = comes_for("https://slow.example/");
    p.answer(Answer::Once);
    p.state("https://slow.example/", "", true);
    p.pass(PATIENCE.as_millis() as u64);
    p.arrive("https://slow.example/", "Slow");
    p.run(21, Command::Read(vec![]));
    assert!(p.ran(pagescript::snapshot(4)), "{:?}", p.out);
    // Another page than that one is still the person's.
    let mut p = comes_for("https://slow.example/");
    p.answer(Answer::Once);
    p.pass(PATIENCE.as_millis() as u64);
    p.arrive("https://bank.test/again", "Balance");
    sees_nothing(&mut p);
}

#[test]
fn a_part_of_the_persons_page_loads_anew_for_an_agent() {
    let mut p = persons();
    p.state("https://app.test/#/inbox", "Inbox", false);
    p.run(20, Command::Open(URL.into()));
    // The server sends it on.
    p.out = p.page.blocked("https://app.test/#/".into(), p.now);
    p.answer(Answer::Once);
    assert_eq!(p.loads(), ["https://app.test/"]);
    p.pass(400);
    assert!(!p.out.iter().any(|e| matches!(e, Effect::Eval { .. })), "{:?}", p.out);
    p.arrive("https://app.test/", "App");
    assert!(p.ran(pagescript::snapshot(4)));
}

#[test]
fn commands_run_one_after_the_other() {
    let mut p = Pane::open();
    p.run(2, Command::Read(vec![]));
    let read = p.tag_of("snapshot");
    p.run(3, Command::Click(5));
    p.run(4, Command::Read(vec![]));
    assert!(p.out.is_empty());
    p.answer_tag(read, snapshot(4, 5, "Surface"));
    assert!(p.said(2).starts_with("ok") && p.ran(pagescript::describe(5)));
    // The one in line meets the prompt.
    p.answer_eval(form("https://docs.nyx.test/report"));
    assert_eq!(p.said(3), "needs-permission p1  submit form");
    assert_eq!(p.said(4), format!("needs-permission p1  submit form\n{NOT_DONE}"));
}

#[test]
fn taking_over_stops_the_agent_and_handing_back_tells_what_changed() {
    let mut p = Pane::open();
    asked_to_submit(2, &mut p);
    p.run(3, Command::Wait(Some(1)));
    p.take_over();
    assert_eq!(p.out[0], Effect::Guard(None));
    assert_eq!(p.said(3), "paused  the person took over, e5 was not pressed");
    assert!(p.ran(pagescript::watch()) && p.ran(pagescript::mark(&[5], "claude wanted to press e5", 0)));
    assert_eq!(*p.page.view().driver, Driver::Paused("claude".into()));
    assert_eq!(p.log()[1..], [(Verb::Ask, "press e5 “Send report”", "not pressed"), (Verb::You, "took over", "")]);
    p.answer(Answer::Once);
    assert!(p.out.is_empty());
    // Nothing runs.
    for command in [Command::Open(URL.into()), Command::Read(vec![]), Command::Click(1), Command::Reload, Command::Status] {
        p.run(4, command);
        assert_eq!(p.said(4), "paused  the person has the page");
        assert_eq!(p.out.len(), 1);
    }
    p.run(5, Command::Wait(None));
    p.run(6, Command::Wait(None));
    assert!(p.silent());
    p.page.forget(5, p.now);
    // The page is asked now and then, and watched on.
    p.pass(1000);
    assert!(p.ran(pagescript::changes()) && p.ran(pagescript::watch()));
    let tag = p.tag_of("changes");
    assert_eq!(p.page.wake(), None);
    p.answer_tag(tag, changes(&[(4, "What is wrong")], Some(9)));
    assert_eq!(p.page.view().now, "you edited e4");
    assert_eq!(p.log().last(), Some(&(Verb::You, "edited e4 What is wrong", "")));
    // Asked again right before the hand back: both answers count.
    p.pass(1000);
    let first = p.tag_of("changes");
    p.hand_back();
    let last = p.tag_of("changes");
    assert!(matches!(&p.out[0], Effect::Guard(Some(_))));
    // A command waits for what changed.
    p.run(7, Command::Read(vec![3]));
    assert!(p.out.is_empty());
    p.answer_tag(first, changes(&[(3, "Page"), (4, "What is wrong")], Some(9)));
    p.answer_tag(last, changes(&[(0, "Notes")], None));
    assert_eq!(p.said(6), "resumed  the person edited e4, e3, “Notes”");
    assert!(p.replies(5).is_empty());
    assert!(p.ran(pagescript::read(&[3])));
    assert_eq!(*p.page.view().driver, Driver::Agent("claude".into()));
    assert_eq!(p.page.view().last, "you handed back");
    let texts: Vec<_> = p.log().iter().map(|l| l.1.to_string()).collect();
    assert_eq!(texts[4..], ["edited e3 Page", "edited “Notes”", "handed back", "e3"]);
    // The prompt it ended says so from now on.
    p.run(8, Command::Wait(Some(1)));
    assert_eq!(p.said(8), "resumed  e5 was not pressed");
}

#[test]
fn a_click_under_way_is_dropped_by_taking_over() {
    let mut p = Pane::open();
    p.run(2, Command::Click(3));
    let look = p.tag_of("describe");
    p.run(3, Command::Read(vec![]));
    p.take_over();
    assert_eq!(p.said(2), "paused  the person took over, e3 was not pressed");
    assert_eq!(p.said(3), "paused  the person took over, the page was not read");
    p.answer_tag(look, link("Modes", URL));
    assert!(!p.ran(pagescript::click(3)));
    p.pass(5000);
    assert!(!p.ran(pagescript::click(3)));
    // One that landed is told as landed.
    let mut p = Pane::open();
    p.run(2, Command::Click(3));
    p.answer_eval(link("Modes", URL));
    let tag = p.tag_of("click");
    p.take_over();
    assert_eq!(p.said(2), "paused  the person took over, e3 may or may not have been pressed; read the page");
    p.answer_tag(tag, done());
    p.arrive(URL, "Modes");
    assert!(p.silent());
}

#[test]
fn a_hand_back_without_changes_or_without_anyone_waiting() {
    let mut p = Pane::open();
    p.run(2, Command::Wait(None));
    assert_eq!(p.said(2), "ok  nothing to wait for");
    p.take_over();
    p.run(3, Command::Wait(None));
    p.hand_back();
    p.answer_eval(changes(&[], Some(4)));
    assert_eq!(p.said(3), "resumed  the person edited no field and opened no page; what else they did is not known: read the page again");
    // The person went elsewhere, and the page is watched again there.
    p.take_over();
    p.arrive("https://other.example/a", "Other");
    assert!(p.ran(pagescript::watch()));
    p.hand_back();
    // The page never answers: that is no reason to wait.
    p.pass(2000);
    assert!(p.silent());
    p.run(4, Command::Wait(None));
    assert_eq!(p.said(4), "resumed  the person opened other.example/a");
    p.run(5, Command::Wait(None));
    assert_eq!(p.said(5), "ok  nothing to wait for");
    // Taken again before the hand back ended: the waiter waits on.
    p.take_over();
    p.run(6, Command::Wait(None));
    p.hand_back();
    let tag = p.tag_of("changes");
    p.take_over();
    assert!(p.silent());
    p.answer_tag(tag, changes(&[(2, "Page")], Some(4)));
    p.hand_back();
    p.answer_eval(changes(&[], Some(4)));
    assert_eq!(p.said(6), "resumed  the person edited e2");
}

#[test]
fn a_hand_back_is_told_again_once_after_a_wait_that_gave_up() {
    let mut p = Pane::open();
    let edited = "resumed  the person edited e4";
    let hand_back = |p: &mut Pane, ticket| {
        p.take_over();
        p.run(ticket, Command::Wait(None));
        p.hand_back();
        p.answer_eval(changes(&[(4, "What is wrong")], Some(9)));
        assert_eq!(p.said(ticket), edited);
    };
    // Its command ended before that: the next `wait` is told, one time.
    hand_back(&mut p, 2);
    p.run(3, Command::Wait(None));
    assert_eq!(p.said(3), edited);
    p.run(4, Command::Wait(None));
    assert_eq!(p.said(4), "ok  nothing to wait for");
    // The agent went on: it is old news by then.
    hand_back(&mut p, 5);
    p.run(6, Command::Read(vec![3]));
    p.answer_eval(r#"{"text":"Page"}"#.into());
    p.run(7, Command::Wait(None));
    assert_eq!(p.said(7), "ok  nothing to wait for");
}

#[test]
fn the_person_navigating_takes_the_page() {
    let mut p = Pane::open();
    p.run(2, Command::Click(3));
    p.out = p.page.go("other.example");
    assert_eq!(p.said(2), "paused  the person took over, e3 was not pressed");
    assert_eq!(p.loads(), ["https://other.example"]);
    assert_eq!(*p.page.view().driver, Driver::Paused("claude".into()));
    // With nobody else driving it is only a load.
    let mut page = Page::new(Profile::Person, None, &shared());
    assert_eq!(page.go("docs.rs"), [Effect::Load("https://docs.rs".into()), Effect::Redraw]);
    assert_eq!(*page.view().driver, Driver::Person);
    assert_eq!(page.take_over(p.now), []);
    assert_eq!(page.hand_back(p.now), []);
    assert_eq!(page.command(1, "codex", Command::Status, None, p.now), [Effect::Reply { ticket: 1, text: "ok  no page is open, the person drives\nnote  this page is in WebKit".into() }]);
}

#[test]
fn an_agent_that_leaves_is_answered_and_the_page_is_the_persons() {
    let mut p = Pane::open();
    asked_to_submit(2, &mut p);
    p.run(3, Command::Wait(Some(1)));
    p.out = p.page.leave("the pane was closed", p.now);
    assert_eq!(p.said(3), "error  the pane was closed");
    assert_eq!(p.out[0], Effect::Guard(None));
    assert_eq!(*p.page.view().driver, Driver::Person);
    assert!(p.prompt().is_none());
}
