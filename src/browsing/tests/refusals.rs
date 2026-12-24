use super::*;

#[test]
fn a_page_cannot_fill_the_log_with_what_it_is_refused() {
    let mut p = Pane::open();
    for n in 0..50 {
        p.out = p.page.refused("app:x", ["one", "two"][n % 2], p.now);
    }
    assert_eq!(p.log().iter().filter(|l| l.2 == "stopped").count(), 2);
    for n in 0..50 {
        p.out = p.page.refused("app:x", &format!("NyX does not open a{n}: links"), p.now);
        p.out = p.page.kept(&format!("not again {n}"), p.now);
    }
    assert_eq!(p.log().iter().filter(|l| l.2 == "stopped").count(), TOLD);
    p.run(2, Command::Open(URL.into()));
    p.arrive(URL, "Surface");
    p.answer_eval(snapshot(4, 5, "Surface"));
    p.out = p.page.refused("app:x", "one", p.now);
    assert_eq!(p.log().last().unwrap().1, "one");
}

#[test]
fn what_the_web_view_refuses_ends_the_step_that_led_there() {
    for why in ["NyX does not download files", "NyX does not open mailto: links"] {
        let mut p = Pane::open();
        let tag = pressed(&mut p, 2);
        p.answer_tag(tag, done());
        p.out = p.page.refused("app:x", why, p.now);
        assert_eq!(p.said(2), format!("error  {why}"));
    }
    // A list that sends its form when it changes.
    let mut p = Pane::open();
    p.run(2, Command::Type(3, "Vietnam".into()));
    p.answer_eval(field("Country", false));
    p.answer_eval(done());
    p.out = p.page.refused("app:x", "not sent", p.now);
    assert_eq!(p.said(2), "error  not sent");
    // Later, or by itself: in the log, once.
    for _ in 0..3 {
        p.out = p.page.refused("app:x", "not sent", p.now);
        assert!(p.silent());
    }
    assert_eq!(p.log().iter().filter(|l| l.1 == "not sent").count(), 1);
    // A read under way is not to blame.
    p.run(3, Command::Read(vec![]));
    p.out = p.page.refused("app:x", "NyX does not open tel: links", p.now);
    assert!(p.silent());
    // The person's own click is not the agent's business.
    p.take_over();
    let before = p.log().len();
    p.out = p.page.refused("app:x", "NyX does not download files", p.now);
    assert_eq!((p.log().len(), p.out.as_slice()), (before, &[Effect::Redraw][..]));
    assert_eq!(p.page.view().status, "NyX does not download files");
}

#[test]
fn the_person_is_told_what_does_not_open_and_mail_does_on_a_click() {
    let mut p = persons();
    let mail = "mailto:a@b.test?subject=x";
    let refused = |p: &mut Pane, url: &str| p.page.refused(url, "NyX does not open such links", p.now);
    // By itself a page starts no app.
    assert_eq!(refused(&mut p, mail), [Effect::Redraw]);
    assert_eq!(p.page.view().status, "NyX does not open such links");
    assert!(refused(&mut p, mail).is_empty(), "said once");
    for url in [mail, "TEL:+8490"] {
        p.page.touched(p.now);
        assert_eq!(refused(&mut p, url), [Effect::OpenSystem(url.into())]);
        assert!(refused(&mut p, url).is_empty(), "one for a click");
    }
    // Too late, and other apps.
    p.page.touched(p.now);
    p.now += CLICK + Duration::from_millis(1);
    assert!(refused(&mut p, mail).is_empty());
    p.page.touched(p.now);
    assert!(!refused(&mut p, "slack://open").iter().any(|e| matches!(e, Effect::OpenSystem(_))));
    // Going elsewhere is no click in the page, also while that loads.
    type Goes = fn(&mut Page) -> Vec<Effect>;
    for goes in [(|p| p.go("https://b.test/")) as Goes, Page::back, Page::forward, Page::reload] {
        let mut p = persons();
        p.page.touched(p.now);
        goes(&mut p.page);
        let state = State { loading: true, ..p.page.state.clone() };
        p.page.changed(state, p.now);
        assert!(p.page.clicked(p.now), "a file is theirs");
        assert!(!refused(&mut p, mail).iter().any(|e| matches!(e, Effect::OpenSystem(_))));
    }
    // Nor for an agent, whatever was clicked before.
    let mut p = Pane::open();
    p.page.touched(p.now);
    assert!(!refused(&mut p, mail).iter().any(|e| matches!(e, Effect::OpenSystem(_))));
}

#[test]
fn what_a_page_made_comes_back_as_its_site() {
    let blob = "blob:https://www.bank.test:8443/1-2";
    assert_eq!(maker(blob).as_deref(), Some("https://www.bank.test:8443/"));
    for none in ["blob:null/1", "https://bank.test/a", "blob:", ""] {
        assert_eq!(maker(none), None, "{none}");
    }
    let resumes = |url: &str| Page::new(Profile::Person, None, &shared()).resume(url);
    assert_eq!(resumes(blob), [Effect::Load(blob.into()), Effect::Redraw]);
    assert_eq!(resumes("https://a.test/"), [Effect::Load("https://a.test/".into()), Effect::Redraw]);
}

#[test]
fn what_a_page_made_opens_in_its_place() {
    let blob = "blob:https://bank.test/1-2";
    let load = |url: &str| Window::Here(vec![Effect::Made(url.into()), Effect::Redraw]);
    let mut p = persons();
    p.page.touched(p.now);
    let pops = |p: &mut Pane, url: &str| p.page.new_window(url, false, p.now);
    assert_eq!(pops(&mut p, blob), load(blob));
    assert_eq!(pops(&mut p, blob), Window::Here(vec![Effect::Redraw]), "one for a click");
    assert_eq!(p.page.view().status, ONE_WINDOW);
    // From there too.
    p.arrive(blob, "Invoice");
    p.page.touched(p.now);
    assert_eq!(pops(&mut p, "blob:https://bank.test/3"), load("blob:https://bank.test/3"));
    // Another site's, or nobody's.
    for url in ["blob:https://evil.example/1", "blob:null/1"] {
        p.page.touched(p.now);
        p.page.notice = None;
        assert_eq!(pops(&mut p, url), Window::Here(vec![Effect::Redraw]));
        assert_eq!(p.page.view().status, NOT_ITS_OWN);
    }
    // An agent gets those of the page it has, and no other site by them.
    let mut p = Pane::open();
    let site = host(p.page.here()).unwrap();
    let own = format!("blob:https://{site}/1");
    assert_eq!(pops(&mut p, &own), load(&own));
    assert_eq!(pops(&mut p, blob), Window::Here(vec![]));
    assert!(p.prompt().is_none());
    p.page.theirs = true;
    assert_eq!(pops(&mut p, &own), Window::Here(vec![]), "the person's page");
}

#[test]
fn a_page_going_off_by_itself_does_not_take_a_step_with_it() {
    let mut p = Pane::open();
    p.run(2, Command::Click(3));
    let look = p.tag_of("describe");
    // While the element is only looked at.
    for n in 0..3 {
        p.out = p.page.blocked(format!("https://evil.example/{n}"), p.now);
        assert!(p.silent() && p.prompt().is_none());
    }
    p.answer_tag(look, link("Docs", URL));
    p.answer_eval(done());
    p.pass(400);
    assert!(p.said(2).starts_with("ok"));
    // Asked once the step is over, and not as the click's doing.
    let ask = Ask::Site { link: None, from: "docs.nyx.test".into(), url: "https://evil.example/2".into() };
    assert_eq!(p.prompt().map(|p| &p.ask), Some(&ask));
    p.answer(Answer::Deny);
    // Refused once, it may try as many names as it likes.
    for n in 0..3 {
        p.out = p.page.blocked(format!("https://evil{n}.example/"), p.now);
        assert!(p.out.is_empty() && p.prompt().is_none());
    }
    p.run(3, Command::Read(vec![]));
    p.out = p.page.blocked("https://evil.example/".into(), p.now);
    p.out = p.page.blocked("https://evil9.example/".into(), p.now);
    p.answer_tag(p.page.tag, snapshot(4, 5, "Surface"));
    assert!(p.said(3).starts_with("ok"));
    assert!(p.prompt().is_none());
    assert!(p.page.hushed && p.hosts_refused() == 1);
    // The agent goes to another page: that one may ask again.
    p.run(4, Command::Open("docs.nyx.test/b".into()));
    assert!(!p.page.hushed && p.hosts_refused() == 0);
}

#[test]
fn a_page_that_commits_by_itself_stays_hushed() {
    let mut p = Pane::open();
    p.out = p.page.blocked("https://evil.example/".into(), p.now);
    p.answer(Answer::Deny);
    p.arrive(URL, "Surface");
    p.out = p.page.blocked("https://evil2.example/".into(), p.now);
    assert!(p.prompt().is_none());
    // A page a click of the agent led to is another matter.
    let tag = pressed(&mut p, 2);
    p.answer_tag(tag, done());
    p.arrive("https://docs.nyx.test/next", "Next");
    p.out = p.page.blocked("https://login.example/".into(), p.now);
    assert!(p.prompt().is_some());
}

#[test]
fn a_prompt_about_a_page_goes_with_it() {
    for password in [false, true] {
        let mut p = Pane::open();
        if password {
            p.run(2, Command::Type(7, "horse".into()));
            p.answer_eval(field("Password", true));
        } else {
            asked_to_submit(2, &mut p);
        }
        p.run(3, Command::Wait(Some(1)));
        p.out = p.page.committed(p.now);
        assert!(p.said(3).starts_with("stale-ref  ") && p.prompt().is_none());
        p.run(4, Command::Wait(Some(1)));
        assert!(p.said(4).starts_with("stale-ref  "));
    }
    // Where to go next is still a question.
    let mut p = Pane::open();
    p.run(2, Command::Open("other.example".into()));
    p.out = p.page.committed(p.now);
    assert!(p.prompt().is_some());
}

#[test]
fn a_prompt_is_answered_by_its_number_and_once_it_could_be_read() {
    let mut p = Pane::open();
    asked_to_submit(2, &mut p);
    // Not on screen yet, as in a tab behind: nobody answers it.
    p.now += Duration::from_secs(9);
    p.page.seen(2, p.now);
    for answer in [Answer::Once, Answer::Deny] {
        assert_eq!(p.page.answer(answer, 1, p.now), []);
    }
    p.page.seen(1, p.now);
    // Drawn again: counted from the first time.
    p.page.seen(1, p.now + Duration::from_millis(300));
    for (id, ms) in [(1, 0), (1, 499), (2, 600)] {
        assert_eq!(p.page.answer(Answer::Once, id, p.now + Duration::from_millis(ms)), [], "p{id} after {ms} ms");
    }
    assert_eq!(p.page.answer(Answer::Deny, 9, p.now), []);
    assert!(p.prompt().is_some());
    // Not allowing it can be done at once.
    assert!(!p.page.answer(Answer::Deny, 1, p.now).is_empty());
    assert!(p.prompt().is_none());
}

#[test]
fn an_open_that_shows_nothing_is_an_error_not_the_page_before() {
    // Stopped, or answered with nothing to show.
    let mut p = Pane::open();
    p.run(2, Command::Open("docs.nyx.test/empty".into()));
    p.state(URL, "Surface", true);
    p.state(URL, "Surface", false);
    p.pass(400);
    assert_eq!(p.said(2), "error  the page did not load");
    // The page before ends its own load meanwhile.
    p.run(3, Command::Open("docs.nyx.test/b".into()));
    p.out = p.page.finished(p.now);
    assert!(p.silent() && !p.out.iter().any(|e| matches!(e, Effect::Eval { .. })));
    p.arrive("https://docs.nyx.test/b", "B");
    p.answer_eval(snapshot(4, 5, "B"));
    assert!(p.said(3).starts_with("ok  “B”"));
    // Stopped with part of it there: that part is told.
    p.run(4, Command::Open("docs.nyx.test/c".into()));
    p.state("https://docs.nyx.test/c", "C", true);
    p.out = p.page.committed(p.now);
    p.state("https://docs.nyx.test/c", "C", false);
    p.pass(400);
    p.answer_eval(snapshot(5, 6, "C"));
    assert!(p.said(4).starts_with("ok  “C”"));
    // A place on the page that is there loads nothing.
    p.run(5, Command::Open("docs.nyx.test/c#x".into()));
    p.pass(400);
    assert!(p.ran(pagescript::snapshot(6)));
}

#[test]
fn an_empty_page_left_by_a_failure_is_no_page_to_go_back_to() {
    let mut p = Pane::new(&shared());
    p.run(1, Command::Open("http://127.0.0.1:1/".into()));
    p.out = p.page.committed(p.now);
    let state = State { url: "about:blank".into(), ..State::default() };
    p.out = p.page.changed(state, p.now);
    p.out = p.page.failed("http://127.0.0.1:1/".into(), Failure::Other("WebKit does not open this address or port".into()), p.now);
    assert_eq!(p.said(1), "error  WebKit does not open this address or port");
    assert!(!p.page.view().can_back);
    assert_eq!(p.page.view().status, "Not loaded");
}

#[test]
fn a_command_given_up_in_line_is_not_carried_out() {
    let mut p = Pane::open();
    p.run(2, Command::Read(vec![]));
    p.run(3, Command::Click(5));
    assert!(p.page.forget(3, p.now).is_empty());
    p.answer_tag(p.page.tag, snapshot(4, 5, "Surface"));
    assert!(p.said(2).starts_with("ok") && p.replies(3).is_empty());
    assert!(!p.ran(pagescript::describe(5)));
}

#[test]
fn a_click_refused_is_told_though_a_load_ended_first() {
    for (answer, said) in [
        (json!({ "error": "what the form sends has changed, so it was not pressed" }), "error  what the form sends has changed, so it was not pressed"),
        (json!({ "stale": true }), "stale-ref  e3 has left the page; read it again"),
    ] {
        let mut p = Pane::open();
        let tag = pressed(&mut p, 2);
        p.out = p.page.finished(p.now);
        p.answer_tag(tag, answer);
        assert_eq!(p.said(2), said);
    }
    let mut p = Pane::open();
    let tag = pressed(&mut p, 2);
    p.out = p.page.finished(p.now);
    p.answer_tag(tag, done());
    assert!(p.silent());
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, clicked e3 “Go”");
}

#[test]
fn only_a_click_counts_as_the_persons_gesture() {
    let gestures = |p: &Pane| -> Vec<bool> {
        p.out.iter().filter_map(|e| if let Effect::Eval { gesture, .. } = e { Some(*gesture) } else { None }).collect()
    };
    let mut p = Pane::open();
    p.run(2, Command::Read(vec![]));
    assert_eq!(gestures(&p), [false, false]);
    p.answer_eval(snapshot(4, 5, "Surface"));
    pressed(&mut p, 3);
    // The mark first, then the click.
    assert_eq!(gestures(&p), [false, true]);
    p.take_over();
    assert!(!gestures(&p).contains(&true));
}

#[test]
fn a_password_prompt_names_the_page_that_is_there() {
    let mut p = Pane::open();
    // Another load is under way that has not shown yet.
    let state = State { url: "https://bank.example/".into(), shown: URL.into(), loading: true, ..State::default() };
    p.out = p.page.changed(state, p.now);
    p.run(2, Command::Type(7, "horse".into()));
    p.answer_eval(field("Password", true));
    let ask = Ask::Password { id: 7, name: "Password".into(), key: None, chars: 5, host: "docs.nyx.test".into() };
    assert_eq!(p.prompt().map(|p| &p.ask), Some(&ask));
    assert!(!p.page.may_open("https://bank.example/x"));
}

#[test]
fn while_a_prompt_is_open_nothing_else_runs() {
    let mut p = Pane::open();
    asked_to_submit(2, &mut p);
    for command in [Command::Open(URL.into()), Command::Read(vec![]), Command::Click(1), Command::Back, Command::Shot("/tmp/a.png".into()), Command::Status] {
        let note = if command == Command::Status { String::new() } else { format!("\n{NOT_DONE}") };
        p.run(3, command);
        assert_eq!(p.said(3), format!("needs-permission p1  submit form{note}"));
        assert_eq!(p.out.len(), 1);
    }
}
