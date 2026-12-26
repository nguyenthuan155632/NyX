//! What an agent's commands are told when it stops them itself.

use super::*;

fn cancel(p: &mut Pane) {
    p.out = p.page.cancel(p.now);
}

#[test]
fn each_command_that_waits_is_answered_once_and_the_agent_goes_on() {
    let mut p = Pane::open();
    p.run(2, Command::Click(3));
    let look = p.tag_of("describe");
    p.run(3, Command::Read(vec![]));
    p.run(4, Command::Type(4, "x".into()));
    cancel(&mut p);
    assert_eq!(p.said(2), "cancelled  before it was sent to the page: e3 was not pressed");
    assert_eq!(p.said(3), "cancelled  the page was not read");
    assert_eq!(p.said(4), "cancelled  before it was sent to the page: nothing was typed into e4");
    assert_eq!(*p.page.view().driver, Driver::Agent("claude".into()));
    assert_eq!(p.log().last(), Some(&(Verb::Click, "e3", "not pressed")));
    // Late, of the click: nothing is pressed and nobody told.
    p.answer_tag(look, link("Modes", URL));
    p.pass(5000);
    assert!(!p.ran(pagescript::click(3)) && p.silent());
    // It takes the next one as ever.
    p.run(5, Command::Read(vec![]));
    p.answer_eval(holding("Modes"));
    assert!(p.said(5).starts_with("ok"));
    cancel(&mut p);
    assert!(p.silent(), "nothing waits");
}

#[test]
fn a_click_that_reached_the_page_is_told_as_that() {
    let mut p = Pane::open();
    p.run(2, Command::Click(3));
    p.answer_eval(link("Modes", URL));
    let tag = p.tag_of("click");
    cancel(&mut p);
    assert_eq!(p.said(2), "cancelled  while it was sent to the page: e3 may or may not have been pressed; read the page");
    assert!(p.out.contains(&Effect::Halt));
    p.answer_tag(tag, done());
    assert!(p.silent());

    // It landed, and what it led to is waited for.
    let mut p = Pane::open();
    p.run(2, Command::Click(3));
    p.answer_eval(link("Modes", URL));
    p.answer_eval(done());
    assert!(p.silent());
    cancel(&mut p);
    assert_eq!(p.said(2), "cancelled  after it was sent to the page: e3 was already pressed");
}

#[test]
fn an_address_that_loads_goes_on_loading_and_another_can_be_opened() {
    let mut p = Pane::new(&shared());
    p.run(1, Command::Open(URL.into()));
    assert_eq!(p.loads(), [URL]);
    cancel(&mut p);
    assert_eq!(p.said(1), "cancelled  after it was sent to the page: docs.nyx.test/surface was loading");
    p.arrive(URL, "Surface");
    assert!(p.silent());
    p.run(2, Command::Open("https://docs.nyx.test/report".into()));
    p.arrive("https://docs.nyx.test/report", "Report");
    p.answer_eval(snapshot(1, 4, "Report"));
    assert!(p.said(2).starts_with("ok  “Report”"));
}

#[test]
fn what_the_person_was_to_allow_is_asked_no_more() {
    let mut p = Pane::open();
    asked_to_submit(2, &mut p);
    p.run(3, Command::Wait(Some(1)));
    cancel(&mut p);
    let told = "cancelled  before it was sent to the page: e5 was not pressed";
    assert_eq!(p.said(3), told);
    assert!(p.prompt().is_none());
    p.answer(Answer::Once);
    assert!(!p.ran(pagescript::click(5)));
    p.run(4, Command::Wait(Some(1)));
    assert_eq!(p.said(4), told, "also for who asks later");
}

#[test]
fn a_page_the_person_has_stays_theirs() {
    let mut p = Pane::open();
    p.take_over();
    p.run(2, Command::Wait(None));
    assert!(p.silent());
    cancel(&mut p);
    assert_eq!(p.said(2), "cancelled  the wait is over");
    assert_eq!(*p.page.view().driver, Driver::Paused("claude".into()));
    // The same while it is handed back, which goes on.
    p.run(3, Command::Wait(None));
    p.hand_back();
    let tag = p.tag_of("changes");
    cancel(&mut p);
    assert_eq!(p.said(3), "cancelled  the wait is over");
    p.answer_tag(tag, changes(&[], Some(4)));
    assert!(p.silent());
    p.run(4, Command::Wait(None));
    assert_eq!(p.said(4).split_whitespace().next(), Some("resumed"));
}

#[test]
fn a_wait_for_the_page_ends() {
    let mut p = Pane::open();
    p.run(2, Command::Until(Until::Quiet));
    assert!(p.silent());
    cancel(&mut p);
    assert_eq!(p.said(2), "cancelled  the wait is over");
}

/// What is noted of an attempt that ends with a step under way.
#[test]
fn a_step_that_is_cut_off_says_whether_it_reached_the_page() {
    let cut = |p: &Pane| p.page.under_way().map(|c| (c.command, c.sent, c.what));
    let mut p = Pane::open();
    assert_eq!(cut(&p), None);
    p.run(2, Command::Read(vec![]));
    assert_eq!(cut(&p), None, "it only looks");
    cancel(&mut p);

    p.run(3, Command::Click(3));
    assert_eq!(cut(&p).unwrap(), ("click e3".into(), Sent::No, "e3 was not pressed".into()));
    p.answer_eval(link("Modes", URL));
    let (command, sent, what) = cut(&p).unwrap();
    assert_eq!((command.as_str(), sent), ("click e3 “Modes”", Sent::Unsure));
    assert!(what.starts_with("e3 may or may not have been pressed"), "{what}");
    p.answer_eval(done());
    let (_, sent, what) = cut(&p).unwrap();
    assert_eq!((sent, what.as_str()), (Sent::Yes, "e3 was already pressed"));

    // What is typed may be a secret.
    let mut p = Pane::open();
    p.run(2, Command::Type(4, "hunter2".into()));
    let told = p.page.under_way().unwrap();
    assert_eq!((told.sent, told.what.as_str()), (Sent::No, "nothing was typed into e4"));
    assert!(!format!("{told:?}").contains("hunter2"));
}
