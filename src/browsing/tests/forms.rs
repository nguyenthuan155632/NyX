use super::*;

#[test]
fn a_form_is_sent_only_when_the_person_allows_it() {
    let mut p = Pane::open();
    asked_to_submit(2, &mut p);
    assert_eq!(p.said(2), "needs-permission p1  submit form");
    assert!(p.ran(pagescript::mark(&[5], "e5 waits for your answer", 0)));
    assert_eq!(p.log()[1], (Verb::Ask, "press e5 “Send report”", "waiting for you"));
    assert_eq!(p.page.view().now, "press e5, if you allow it");
    // Nothing happens by itself, however long it takes.
    assert_eq!(p.page.wake(), None);
    p.pass(600_000);
    assert!(p.out.is_empty());
    p.run(3, Command::Wait(Some(1)));
    assert!(p.silent());
    // `Always` is not for forms.
    p.answer(Answer::Always);
    assert!(p.out.is_empty() && p.prompt().is_some());
    p.answer(Answer::Once);
    // Pressed at once, and not described again: the script compares.
    assert!(p.ran(pagescript::click(5)) && !p.ran(pagescript::describe(5)));
    assert!(p.prompt().is_none());
    p.answer_eval(done());
    p.arrive("https://docs.nyx.test/report", "Thank you");
    assert_eq!(p.said(3), "ok  “Thank you”, clicked e5 “Send report”");
    assert_eq!(p.log()[1].2, "allowed once");
    assert_eq!(p.log()[2], (Verb::Click, "e5 “Send report”", "ok"));
    // Allowed once is once.
    asked_to_submit(4, &mut p);
    assert_eq!(p.said(4), "needs-permission p2  submit form");
    p.run(5, Command::Wait(Some(2)));
    p.answer(Answer::Deny);
    assert_eq!(p.said(5), "denied  the person chose Don’t allow");
    assert!(!p.ran(pagescript::click(5)));
    // An answer to a prompt that is gone.
    for answer in [Answer::Deny, Answer::Once, Answer::Always] {
        p.answer(answer);
        assert!(p.out.is_empty());
    }
    // A wait that comes late learns the same.
    p.run(6, Command::Wait(Some(2)));
    assert_eq!(p.said(6), "denied  the person chose Don’t allow");
    p.run(7, Command::Wait(Some(9)));
    assert_eq!(p.said(7), "error  there is no prompt p9");
}

#[test]
fn a_form_that_changed_while_the_person_looked_is_not_sent() {
    let mut p = Pane::open();
    asked_to_submit(2, &mut p);
    p.answer(Answer::Once);
    p.answer_eval(json!({ "error": "what the form sends has changed, so it was not pressed" }));
    // Nobody waited yet; the wait that comes gets it.
    p.run(3, Command::Wait(Some(1)));
    assert_eq!(p.said(3), "error  what the form sends has changed, so it was not pressed");
    asked_to_submit(4, &mut p);
    assert_eq!(p.said(4), "needs-permission p2  submit form");
}

#[test]
fn a_form_may_go_where_the_person_saw_it_goes_and_no_further() {
    let mut p = Pane::open();
    p.run(2, Command::Click(5));
    p.answer_eval(form("https://pay.example/send"));
    p.run(3, Command::Wait(Some(1)));
    p.answer(Answer::Once);
    let Some(Effect::Guard(Some(hosts))) = p.out.first() else { panic!("{:?}", p.out) };
    assert!(hosts.contains(&"pay.example".to_string()));
    p.answer_eval(done());
    p.out = p.page.blocked("https://evil.example/?all=1".into(), p.now);
    assert_eq!(p.said(3), "needs-permission p2  open evil.example");
    // The step is over, and so is what was allowed for it.
    let Some(Effect::Guard(Some(hosts))) = p.out.first() else { panic!("{:?}", p.out) };
    assert!(!hosts.contains(&"pay.example".to_string()));
}

#[test]
fn typing_never_presses_what_sends_a_form() {
    let mut p = Pane::open();
    p.run(2, Command::Type(3, "true".into()));
    let mut switch = form("https://docs.nyx.test/delete");
    switch["kind"] = json!("check");
    p.answer_eval(switch);
    assert_eq!(p.said(2), "error  e3 submits a form; click it instead");
    assert!(!p.out.iter().any(|e| matches!(e, Effect::Eval { .. })));
}

#[test]
fn the_form_allowed_is_the_only_one_and_only_for_its_step() {
    let to = "https://docs.nyx.test/report";
    let mut p = Pane::open();
    asked_to_submit(2, &mut p);
    assert!(!p.out.iter().any(|e| matches!(e, Effect::Form(_))));
    p.answer(Answer::Once);
    // Told before the click.
    assert_eq!(p.out[0], Effect::Form(Some(to.into())));
    p.answer_eval(done());
    p.out = p.page.committed(p.now);
    assert!(p.out.contains(&Effect::Form(None)), "sent, so not once more");
    p.arrive(to, "Thanks");
    // A site allowed is no form allowed.
    p.run(3, Command::Open("other.example".into()));
    p.answer(Answer::Once);
    assert!(!p.out.iter().any(|e| matches!(e, Effect::Form(_))));
}

fn forms(p: &Pane) -> Vec<Option<String>> {
    p.out.iter().filter_map(|e| if let Effect::Form(to) = e { Some(to.clone()) } else { None }).collect()
}

/// A form at `to` that was allowed and pressed, with no load from it when
/// the click counts as over.
fn pressed_form(to: &str) -> Pane {
    let mut p = Pane::open();
    p.run(2, Command::Click(5));
    p.answer_eval(form(to));
    p.answer(Answer::Once);
    p.answer_eval(done());
    p.pass(150);
    assert_eq!(forms(&p), [], "still allowed, and not given twice");
    p.run(3, Command::Wait(Some(1)));
    assert!(p.said(3).starts_with("ok"));
    p
}

#[test]
fn a_form_the_page_checks_first_may_still_be_sent() {
    let to = "https://pay.example/send";
    let mut p = pressed_form(to);
    // Reading meanwhile takes nothing away.
    p.run(4, Command::Read(vec![5]));
    assert_eq!(forms(&p), []);
    assert!(p.page.allowed("pay.example") && p.page.guard.as_ref().unwrap().contains(&"pay.example".to_string()));
    p.out = p.page.evaluated(p.page.tag, Ok(json!({ "text": "x" }).to_string()), p.now);
    // Sent: nothing is left of it.
    p.out = p.page.committed(p.now);
    assert_eq!(forms(&p), [None]);
    assert!(!p.page.allowed("pay.example"));
    // Not sent in time.
    let mut p = pressed_form(to);
    assert_eq!(p.page.wake(), Some(p.now + LATE));
    p.pass(5000);
    assert_eq!(forms(&p), [None]);
    assert!(!p.page.allowed("pay.example") && p.page.wake().is_none());
    // The agent goes on, or the person takes the page.
    let mut p = pressed_form(to);
    p.run(4, Command::Click(3));
    assert_eq!(forms(&p), [None]);
    let mut p = pressed_form(to);
    p.take_over();
    assert_eq!(forms(&p), [None]);
    // Not pressed after all: nothing to wait for.
    let mut p = Pane::open();
    asked_to_submit(2, &mut p);
    p.answer(Answer::Once);
    p.answer_eval(json!({ "error": "changed" }));
    assert_eq!(forms(&p), [None]);
}

#[test]
fn a_form_waits_for_the_persons_answer_to_the_pages_question() {
    let mut p = Pane::open();
    asked_to_submit(2, &mut p);
    p.answer(Answer::Once);
    p.out = p.page.dialog(Some("Really send?"), p.now);
    p.pass(60_000);
    assert_eq!(forms(&p), []);
    p.out = p.page.dialog(None, p.now);
    p.pass(1000);
    assert_eq!(forms(&p), []);
    p.pass(4000);
    assert_eq!(forms(&p), [None]);
}

#[test]
fn a_step_to_a_site_that_was_refused_is_told() {
    let mut p = Pane::open();
    for ticket in [2, 3] {
        let tag = pressed(&mut p, ticket);
        p.answer_tag(tag, done());
        p.out = p.page.blocked("https://x.example/".into(), p.now);
        if ticket == 2 {
            assert!(p.said(2).starts_with("needs-permission"));
            p.answer(Answer::Deny);
        }
    }
    assert_eq!(p.said(3), "denied  the person chose Don’t allow for x.example");
    assert!(p.prompt().is_none());
}

#[test]
fn a_page_the_person_went_to_may_ask() {
    let mut p = Pane::open();
    p.out = p.page.blocked("https://evil.example/".into(), p.now);
    p.answer(Answer::Deny);
    p.take_over();
    p.arrive("https://other.example/", "Other");
    assert!(!p.page.hushed && p.hosts_refused() == 0);
    // So may one that a click led to a little later.
    let mut p = Pane::open();
    p.out = p.page.blocked("https://evil.example/".into(), p.now);
    p.answer(Answer::Deny);
    let tag = pressed(&mut p, 2);
    p.answer_tag(tag, done());
    p.pass(400);
    assert!(p.said(2).starts_with("ok") && p.page.hushed);
    p.arrive("https://docs.nyx.test/next", "Next");
    assert!(!p.page.hushed);
}

#[test]
fn a_part_of_the_page_that_is_there_opens_when_allowed() {
    let mut p = Pane::open();
    p.run(2, Command::Open("https://x.example/p".into()));
    p.answer(Answer::Once);
    p.arrive("https://x.example/p", "P");
    p.answer_eval(snapshot(4, 5, "P"));
    p.run(3, Command::Open("https://x.example/p#s2".into()));
    assert!(p.said(3).starts_with("needs-permission p2"));
    p.run(4, Command::Wait(Some(2)));
    p.answer(Answer::Once);
    assert_eq!(p.loads(), ["https://x.example/p#s2"]);
    p.pass(400);
    p.answer_eval(snapshot(5, 5, "P"));
    assert!(p.said(4).starts_with("ok  “P”"));
}

#[test]
fn an_open_is_not_blamed_for_what_its_page_tries() {
    let mut p = Pane::open();
    p.run(2, Command::Open("https://docs.nyx.test/pay".into()));
    p.state("https://docs.nyx.test/pay", "Pay", true);
    p.out = p.page.committed(p.now);
    p.out = p.page.refused("app:x", "the form was not sent", p.now);
    p.out.extend(p.page.download(5, "a.zip", "docs.nyx.test", false, p.now, p.now).unwrap());
    assert!(p.silent() && p.prompt().is_none());
    p.state("https://docs.nyx.test/pay", "Pay", false);
    p.out = p.page.finished(p.now);
    p.settle();
    p.answer_eval(snapshot(4, 6, "Pay"));
    let said = p.said(2);
    assert!(said.starts_with("ok  “Pay”, 2 references\n") && said.ends_with("\nnote  the form was not sent"), "{said}");
    // The file is asked about once the page is listed.
    assert!(matches!(p.prompt().unwrap().ask, Ask::Download { .. }));
}

#[test]
fn a_form_stopped_once_the_open_was_answered_is_told_with_the_next_reply() {
    const NOTE: &str = "\nnote  the form was not sent";
    let stop = |p: &mut Pane| p.out = p.page.refused("https://docs.nyx.test/", "the form was not sent", p.now);
    let read = |p: &mut Pane, ticket| {
        p.run(ticket, Command::Read(vec![]));
        p.answer_eval(snapshot(4, 4, "Surface"));
        p.said(ticket)
    };
    let mut p = Pane::open();
    stop(&mut p);
    assert!(p.silent());
    assert!(read(&mut p, 2).ends_with(NOTE));
    assert!(!read(&mut p, 3).ends_with(NOTE), "once");
    // With any reply that is good, and not with one that is not.
    let mut p = Pane::open();
    stop(&mut p);
    p.run(2, Command::Read(vec![3]));
    p.answer_eval(json!({ "stale": true }));
    assert_eq!(p.said(2), "stale-ref  e3 has left the page; read it again");
    p.run(3, Command::Status);
    assert!(p.said(3).ends_with(NOTE));
    let mut p = Pane::open();
    stop(&mut p);
    p.run(2, Command::Wait(None));
    assert_eq!(p.said(2), format!("ok  nothing to wait for{NOTE}"));
    // Not of a page that is gone, nor once the person had it.
    let mut p = Pane::open();
    stop(&mut p);
    p.arrive(URL, "Surface");
    assert!(!read(&mut p, 2).ends_with(NOTE));
    stop(&mut p);
    p.take_over();
    p.hand_back();
    p.answer_eval(changes(&[], None));
    p.run(3, Command::Status);
    assert!(p.said(3).starts_with("ok") && !p.said(3).ends_with(NOTE));
}

#[test]
fn a_form_stopped_again_on_the_next_page_is_told_though_the_log_has_it() {
    const NOTE: &str = "\nnote  the form was not sent";
    let stop = |p: &mut Pane| p.out = p.page.refused("https://docs.nyx.test/", "the form was not sent", p.now);
    let stopped = |p: &Pane| p.log().iter().filter(|l| l.2 == "stopped").count();
    let mut p = Pane::open();
    stop(&mut p);
    // The page loads itself again before the agent asks anything.
    p.arrive(URL, "Surface");
    stop(&mut p);
    assert_eq!(stopped(&p), 1);
    p.run(2, Command::Status);
    assert!(p.said(2).ends_with(NOTE));
    p.run(3, Command::Status);
    assert!(!p.said(3).ends_with(NOTE), "once");
}

#[test]
fn an_open_tells_nothing_of_the_page_before_it() {
    let to = "https://docs.nyx.test/pay";
    let open = |before: bool| {
        let mut p = Pane::open();
        p.run(2, Command::Open(to.into()));
        p.state(to, "", true);
        if before {
            p.out = p.page.refused(URL, "the form was not sent", p.now);
        }
        p.out = p.page.committed(p.now);
        if !before {
            p.out = p.page.refused(to, "the form was not sent", p.now);
            // It goes on to another by itself: still this `open`.
            p.out = p.page.committed(p.now);
        }
        p.state(to, "Pay", false);
        p.out = p.page.finished(p.now);
        p.settle();
        p.answer_eval(snapshot(4, 6, "Pay"));
        p.said(2)
    };
    assert!(open(true).starts_with("ok  “Pay”") && !open(true).contains("\nnote  "));
    assert!(open(false).ends_with("\nnote  the form was not sent"));
}

#[test]
fn an_open_waits_for_a_page_that_goes_on_by_itself() {
    let mut p = Pane::new(&shared());
    p.run(1, Command::Open(URL.into()));
    p.arrive_only(URL, "Just a moment");
    assert_eq!(p.page.wake(), Some(p.now + CHANGING));
    p.pass(149);
    assert!(p.out.is_empty());
    p.state("https://docs.nyx.test/surface?x=1", "", true);
    p.pass(5000);
    assert!(p.silent() && !p.out.iter().any(|e| matches!(e, Effect::Eval { .. })));
    p.arrive("https://docs.nyx.test/surface?x=1", "Surface");
    p.answer_eval(snapshot(1, 4, "Surface"));
    assert!(p.said(1).starts_with("ok  “Surface”, 3 references"));
}
