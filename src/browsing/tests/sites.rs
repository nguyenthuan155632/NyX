use super::*;

#[test]
fn typing_fills_a_field_at_once() {
    let mut p = Pane::open();
    p.run(2, Command::Type(3, "Present modes".into()));
    p.answer_eval(field("Page", false));
    assert!(p.ran(pagescript::fill(3, "Present modes", false)));
    p.answer_eval(done());
    assert!(p.silent());
    p.pass(150);
    assert_eq!(p.said(2), "ok");
    assert_eq!(p.log()[1], (Verb::Type, "“Present modes” into e3 Page", "ok"));
    assert_eq!(p.page.view().last, "typed into e3");
    p.run(3, Command::Type(4, "x".repeat(87)));
    p.answer_eval(field("What is wrong", false));
    assert_eq!(p.log()[2].1, "87 characters into e4 What is wrong");
    p.answer_eval(json!({ "error": "e4 is hidden now" }));
    assert_eq!(p.said(3), "error  e4 is hidden now");
}

#[test]
fn a_new_site_is_asked_about_with_its_whole_address() {
    let to = "https://gpu-notes.example/adapters?from=docs.nyx.test/surface/modes&show=metal#%E2%80%AEx";
    let all = shared();
    let mut p = Pane::open_with(&all);
    p.run(2, Command::Click(21));
    p.answer_eval(link("Adapter\n list", to));
    assert_eq!(p.said(2), "needs-permission p1  open gpu-notes.example");
    let ask = Ask::Site { link: Some((21, "Adapter list".into())), from: "docs.nyx.test".into(), url: to.into() };
    assert_eq!(p.prompt().map(|p| &p.ask), Some(&ask));
    assert!(p.loads().is_empty());
    p.run(3, Command::Wait(Some(1)));
    p.answer(Answer::Once);
    assert_eq!(p.loads(), [to]);
    p.arrive(to, "Adapters");
    assert_eq!(p.said(3), "ok  “Adapters”");
    // Once is once.
    p.run(4, Command::Open("gpu-notes.example".into()));
    assert_eq!(p.said(4), "needs-permission p2  open gpu-notes.example");
    p.answer(Answer::Always);
    assert_eq!(p.loads(), ["https://gpu-notes.example"]);
    assert!(all.hosts.contains("gpu-notes.example"));
    p.arrive("https://gpu-notes.example/", "Notes");
    p.answer_eval(snapshot(30, 31, "Notes"));
    // Every other page knows it too.
    let mut other = Pane::open_with(&all);
    other.run(2, Command::Open("www.gpu-notes.example/a".into()));
    assert_eq!(other.loads(), ["https://www.gpu-notes.example/a"]);
}

#[test]
fn this_mac_and_the_first_site_are_never_asked_about() {
    let mut p = Pane::open();
    for url in ["localhost:3000", "http://127.0.0.1/", "http://[::1]:8080/", "docs.nyx.test/other"] {
        p.run(2, Command::Open(url.into()));
        assert_eq!(p.loads().len(), 1, "{url}");
        p.out = p.page.failed(String::new(), Failure::Other("stop".into()), p.now);
        assert_eq!(p.said(2), "error  stop");
    }
    // Names that only look like them.
    for url in ["https://docs.nyx.test@evil.example/", "https://localhost.evil.example", "https://sub.docs.nyx.test"] {
        p.run(3, Command::Open(url.into()));
        assert!(p.said(3).starts_with("needs-permission"), "{url}");
        p.answer(Answer::Deny);
    }
    for url in ["file:///etc/passwd", "about:blank", "https://evil.example\\@docs.nyx.test/"] {
        p.run(4, Command::Open(url.into()));
        assert_eq!(p.said(4), "error  only http and https addresses open here", "{url}");
        assert!(p.loads().is_empty());
    }
}

#[test]
fn a_blocked_navigation_ends_the_step_with_a_question() {
    let mut p = Pane::new(&shared());
    p.run(1, Command::Open(URL.into()));
    p.state(URL, "", true);
    p.out = p.page.blocked("https://login.example/?next=1".into(), p.now);
    assert_eq!(p.said(1), "needs-permission p1  open login.example");
    // What the view tells of the load that ended gets no second reply.
    p.state(URL, "", false);
    assert!(p.silent());
    p.pass(31_000);
    assert!(p.silent());
    // The page trying again asks nothing more.
    p.out = p.page.blocked("https://other.example/".into(), p.now);
    assert!(p.out.is_empty());
    p.answer(Answer::Always);
    assert!(matches!(&p.out[0], Effect::Guard(Some(h)) if h.contains(&"login.example".to_string())));
    assert_eq!(p.loads(), ["https://login.example/?next=1"]);
    p.arrive("https://login.example/?next=1", "Sign in");
    p.answer_eval(snapshot(1, 2, "Sign in"));
    assert!(p.silent());
    p.run(2, Command::Wait(Some(1)));
    assert!(p.said(2).starts_with("ok  “Sign in”"));
    // By itself, a page asks once, then is refused quietly until the
    // agent goes on.
    p.out = p.page.blocked("https://ads.example/".into(), p.now);
    assert_eq!(p.log().last(), Some(&(Verb::Ask, "open ads.example", "waiting for you")));
    p.answer(Answer::Deny);
    p.out = p.page.blocked("https://ads.example/2".into(), p.now);
    assert!(p.out.is_empty() && p.prompt().is_none());
    // Allowed by another page since: it goes on.
    p.page.shared.hosts.allow("fine.example");
    p.out = p.page.blocked("https://fine.example/".into(), p.now);
    assert_eq!(p.loads(), ["https://fine.example/"]);
}

#[test]
fn new_windows_follow_the_same_rules() {
    let mut p = Pane::open();
    assert!(p.page.may_open("https://docs.nyx.test/x") && !p.page.may_open("https://evil.example/"));
    let here = |p: &mut Pane, url| match p.page.new_window(url, false, p.now) {
        Window::Here(out) => out,
        Window::Tab(_) => panic!("an agent drives"),
    };
    p.out = here(&mut p, "https://docs.nyx.test/x");
    assert_eq!(p.loads(), ["https://docs.nyx.test/x"]);
    p.out = here(&mut p, "https://evil.example/");
    assert!(p.loads().is_empty() && p.prompt().is_some());
    p.take_over();
    assert!(matches!(p.page.new_window("https://evil.example/", false, p.now), Window::Tab(_)));
    assert!(p.page.may_open("https://evil.example/"));
}

#[test]
fn an_inspector_that_does_not_open_is_said() {
    let mut p = persons();
    p.page.inspected(false);
    assert_eq!(p.page.view().status, NO_INSPECTOR);
    p.page.inspected(true);
    assert_eq!(p.page.view().status, "Loaded");
}

#[test]
fn a_click_opens_one_window() {
    let mut p = persons();
    p.page.touched(p.now);
    let pops = |p: &mut Pane, asked| p.page.new_window("https://pop.test/", asked, p.now);
    let Window::Tab(first) = pops(&mut p, false) else { panic!() };
    assert_eq!(first, Opener { clicked: true, sent: 0 });
    assert_eq!(pops(&mut p, false), Window::Here(vec![Effect::Redraw]));
    assert_eq!(p.page.view().status, ONE_WINDOW);
    assert_eq!(pops(&mut p, false), Window::Here(vec![]), "said once");
    // A link the person opens as a tab always is one.
    assert!(matches!(pops(&mut p, true), Window::Tab(_)));
    // The window took the click: the next file is the page's own.
    assert!(sends(&mut p, 1, false) && !sends(&mut p, 2, false));
    p.page.touched(p.now);
    assert_eq!(pops(&mut p, false), Window::Tab(Opener { clicked: true, sent: 2 }));
    assert_eq!(p.page.new_window("about:blank", false, p.now), Window::Here(vec![]));
    p.now += CLICK + Duration::from_millis(1);
    assert_eq!(pops(&mut p, false), Window::Tab(Opener { clicked: false, sent: 2 }));
}

#[test]
fn a_click_prints_once() {
    let mut p = persons();
    p.page.touched(p.now);
    assert!(p.page.prints(p.now) && !p.page.prints(p.now), "one panel");
    p.page.touched(p.now);
    p.now += CLICK + Duration::from_millis(1);
    assert!(!p.page.prints(p.now), "too late");
    // A page a click led to prints as it comes, however slow it is.
    p.page.touched(p.now);
    p.state("https://bank.test/print", "", true);
    p.now += CLICK * 3;
    p.arrive("https://bank.test/print", "Print");
    assert!(p.page.prints(p.now) && !p.page.prints(p.now));
    // One it goes on to by itself does not start anew.
    p.arrive("https://bank.test/again", "Again");
    assert!(!p.page.prints(p.now));
    // Not under an agent, nor for what it clicked before.
    let mut p = Pane::open();
    p.page.touched(p.now);
    assert!(!p.page.prints(p.now));
    p.take_over();
    assert!(!p.page.prints(p.now));
}

#[test]
fn a_file_chosen_in_the_menu_is_the_persons() {
    let mut p = persons();
    assert!(sends(&mut p, 1, false), "the first");
    let began = p.now;
    // The menu can be open for long.
    p.page.touched(p.now);
    p.now += CLICK * 3;
    p.page.chose(2);
    assert_eq!(p.page.download(2, "cat.png", "files.test", true, began, p.now), None);
    // The click was for that one.
    p.page.touched(p.now);
    p.page.chose(3);
    assert!(!sends(&mut p, 4, false));
    // An agent's page asks all the same.
    let mut p = Pane::open();
    p.page.chose(5);
    assert!(p.page.download(5, "cat.png", "files.test", false, p.now, p.now).is_some());
    assert!(p.prompt().is_some());
}

#[test]
fn a_tab_a_page_opened_goes_on_with_its_files() {
    let tab = |clicked| {
        let mut p = Pane::new(&shared());
        p.page = Page::new(Profile::Person, None, &shared());
        p.out = p.page.go_from("https://pop.test/", Opener { clicked, sent: 3 });
        assert_eq!(p.loads(), ["https://pop.test/"]);
        p.now = Instant::now();
        p.arrive("https://pop.test/", "Pop");
        p
    };
    assert!(!sends(&mut tab(false), 1, false));
    assert!(sends(&mut tab(true), 1, false));
}

#[test]
fn a_click_counts_for_a_while_only() {
    let mut p = persons();
    p.page.touched(p.now);
    p.now += CLICK;
    assert!(sends(&mut p, 1, true), "in time");
    p.page.touched(p.now);
    p.now += CLICK + Duration::from_millis(1);
    assert!(!sends(&mut p, 2, true), "too late");
    // The server took its time, not the page.
    let mut p = persons();
    p.page.touched(p.now);
    let began = p.now;
    p.page.began(3, began);
    p.now += CLICK * 3;
    assert_eq!(p.page.download(3, "report.pdf", "files.test", true, began, p.now), None);
    // A page that is slow to come is still where the click led.
    assert!(!sends(&mut p, 4, false));
    p.page.touched(p.now);
    p.state("https://slow.test/", "", true);
    p.now += CLICK * 3;
    p.arrive("https://slow.test/", "Slow");
    assert!(sends(&mut p, 5, false));
}

#[test]
fn a_file_an_agent_clicked_for_is_not_the_persons() {
    let ends: [fn(&mut Pane); 2] = [Pane::take_over, |p| p.out = p.page.leave("the agent ended", p.now)];
    for end in ends {
        let mut p = Pane::open();
        let began = p.now;
        p.pass(100);
        end(&mut p);
        assert!(!sends(&mut p, 1, false) && downloads(&p).is_empty());
        assert!(p.prompt().is_some(), "asked about");
        // Nor by a click that came after it began.
        p.page.touched(p.now);
        p.page.began(2, began);
        assert!(p.page.download(2, "report.pdf", "files.test", false, began, p.now).is_some());
        assert!(sends(&mut p, 3, false), "but one they clicked for");
    }
}

#[test]
fn each_click_is_for_the_file_that_began_with_it() {
    let mut p = persons();
    assert!(sends(&mut p, 1, false), "the free one");
    let first = p.now;
    p.page.touched(p.now);
    p.page.began(2, p.now);
    p.now += Duration::from_secs(1);
    let second = p.now;
    p.page.touched(p.now);
    p.page.began(3, p.now);
    // One the page sends meanwhile, and answers at once.
    assert!(!sends(&mut p, 4, false));
    p.now += CLICK * 2;
    assert!(arrives(&mut p, 3, false, second) && arrives(&mut p, 2, false, first));
    assert!(!sends(&mut p, 5, false));
    // It broke off with no question asked.
    p.page.touched(p.now);
    p.page.began(6, p.now);
    p.out = p.page.downloaded(6, Err("The network went"), p.now);
    assert!(p.page.clicks.is_empty());
}

#[test]
fn a_file_the_person_clicked_for_stays_theirs_when_an_agent_drives() {
    // Handed back meanwhile.
    let mut p = Pane::open();
    p.take_over();
    p.pass(100);
    let began = p.now;
    p.page.touched(began);
    p.page.began(5, began);
    p.page.began(6, began);
    p.pass(100);
    p.hand_back();
    p.answer_eval(changes(&[], None));
    assert!(arrives(&mut p, 5, false, began));
    assert!(!arrives(&mut p, 6, false, began), "no click was for it");
    // An agent came for the pane: its step goes on, and it hears nothing.
    let mut p = persons();
    let began = p.now;
    p.page.touched(began);
    p.page.began(5, began);
    p.page.began(6, began);
    p.pass(100);
    p.run(20, Command::Open(URL.into()));
    assert!(arrives(&mut p, 5, false, began));
    assert!(!arrives(&mut p, 6, false, began) && p.silent());
    p.run(21, Command::Status);
    assert!(p.said(21).ends_with("the person’s page asks them something"), "{:?}", p.out);
    p.arrive(URL, "Surface");
    p.answer_eval(snapshot(4, 6, "Surface"));
    assert!(p.said(20).starts_with("ok  “Surface”"));
}
