use super::*;

#[test]
fn a_step_does_not_wait_for_the_pictures() {
    let mut p = still_loading();
    p.pass(149);
    assert!(p.out.is_empty());
    told_early();
    // Its end is no news, and neither is that of its document again.
    let mut p = told_early();
    p.state(URL, "Surface", false);
    p.out = p.page.finished(p.now);
    assert!(p.silent() && p.page.wake().is_none());
    // A page all there meanwhile may go on by itself as it ends.
    let mut p = still_loading();
    p.pass(100);
    p.state(URL, "Surface", false);
    p.out = p.page.finished(p.now);
    p.pass(149);
    assert!(p.silent() && !p.out.iter().any(|e| matches!(e, Effect::Eval { .. })));
    p.pass(1);
    p.answer_eval(snapshot(1, 4, "Surface"));
    assert!(!p.said(1).contains("note"));
    // The same for loading again, and for a click.
    let mut p = told_early();
    p.run(2, Command::Reload);
    p.is_ready();
    p.out = p.page.finished(p.now);
    assert!(p.silent() && p.page.wake() == Some(p.now + PATIENCE), "that was the page before");
    p.leaves(URL, true);
    p.comes(URL, "Surface");
    p.is_ready();
    p.pass(150);
    assert_eq!(p.said(2), "ok  “Surface”");
    let mut p = Pane::open();
    let tag = pressed(&mut p, 2);
    p.leaves(NEXT, false);
    p.answer_tag(tag, done());
    p.pass(5000);
    assert!(p.silent());
    p.comes(NEXT, "Next");
    p.is_ready();
    p.pass(150);
    assert_eq!(p.said(2), "ok  “Next”, clicked e3 “Go”");
    // Without that news it is the end that counts, as ever.
    let mut p = Pane::new(&shared());
    p.run(1, Command::Open(URL.into()));
    p.comes(URL, "Surface");
    p.pass(5000);
    assert!(p.out.is_empty());
}

#[test]
fn a_page_that_goes_on_while_it_loads_is_not_the_answer() {
    // Before it was looked at.
    let mut p = still_loading();
    p.pass(100);
    p.leaves(NEXT, true);
    p.out = p.page.finished(p.now);
    p.is_ready();
    p.pass(5000);
    assert!(p.silent() && !p.out.iter().any(|e| matches!(e, Effect::Eval { .. })));
    p.arrive(NEXT, "Next");
    p.answer_eval(snapshot(1, 3, "Next"));
    assert!(p.said(1).starts_with("ok  “Next”, 2 references"));
    // While it is looked at, however much it shows.
    let mut p = still_loading();
    p.pass(1500);
    let look = p.tag_of("snapshot");
    p.leaves(NEXT, true);
    p.answer_tag(look, snapshot(1, 4, "Surface"));
    assert!(p.silent());
    p.arrive(NEXT, "Next");
    p.answer_eval(snapshot(4, 6, "Next"));
    assert!(p.said(1).starts_with("ok  “Next”, 2 references"));
    // The next one is there before the look at this one is answered, and
    // nothing told that it was coming.
    let mut p = still_loading();
    p.pass(1500);
    let look = p.tag_of("snapshot");
    p.comes(NEXT, "Next");
    p.answer_tag(look, snapshot(1, 4, "Surface"));
    assert!(p.silent());
    p.is_ready();
    p.pass(1500);
    p.answer_eval(snapshot(4, 6, "Next"));
    assert!(p.said(1).starts_with("ok  “Next”, 2 references"));
    // It stays after all, as when a file came instead.
    for loading in [true, false] {
        let mut p = still_loading();
        p.leaves(NEXT, true);
        p.pass(5000);
        assert!(p.silent());
        p.state(URL, "Surface", loading);
        p.pass(if loading { 1500 } else { 150 });
        p.answer_eval(snapshot(1, 4, "Surface"));
        assert!(p.said(1).starts_with("ok  “Surface”"));
    }
}

#[test]
fn a_click_does_not_wait_for_what_the_page_before_it_loads() {
    let fold = json!({ "kind": "button", "name": "Fold", "href": null, "password": false, "submit": null });
    let mut p = told_early();
    let tag = pressed(&mut p, 2);
    // The end of what was loading, while the click is on its way.
    p.out = p.page.finished(p.now);
    p.answer_tag(tag, done());
    p.pass(149);
    assert!(p.silent());
    p.pass(1);
    assert_eq!(p.said(2), "ok  “Surface”, clicked e3 “Go”");
    let mut p = told_early();
    let tag = pressed(&mut p, 2);
    p.answer_tag(tag, done());
    p.pass(150);
    assert_eq!(p.said(2), "ok  “Surface”, clicked e3 “Go”");
    // One that leads somewhere does wait for that.
    let mut p = told_early();
    let tag = pressed(&mut p, 2);
    p.leaves(NEXT, true);
    p.answer_tag(tag, done());
    p.pass(5000);
    assert!(p.silent());
    p.arrive(NEXT, "Next");
    assert_eq!(p.said(2), "ok  “Next”, clicked e3 “Go”");
    // It failed: the page was still loading, but not because of it.
    let mut p = told_early();
    let tag = pressed(&mut p, 2);
    p.out = p.page.evaluated(tag, Err("gone".into()), p.now);
    p.pass(150);
    assert_eq!(p.said(2), "error  gone");
    // The next page got here before the click was answered.
    let mut p = told_early();
    let tag = pressed(&mut p, 2);
    p.comes(NEXT, "Next");
    p.is_ready();
    p.out = p.page.evaluated(tag, Err("gone".into()), p.now);
    p.pass(150);
    assert_eq!(p.said(2), "ok  “Next”, clicked e3 “Go”");
    // Nothing is done in a page told of early that is being left since.
    let mut p = told_early();
    p.leaves(NEXT, true);
    for (ticket, command) in [(2, Command::Click(3)), (3, Command::Type(3, "a".into()))] {
        p.run(ticket, command);
        assert_eq!(p.said(ticket), GOES_ON);
    }
    let mut p = told_early();
    p.run(2, Command::Click(3));
    let look = p.tag_of("describe");
    p.leaves(NEXT, true);
    p.answer_tag(look, fold);
    assert!(p.said(2) == GOES_ON && !p.ran(pagescript::click(3)));
    p.comes(NEXT, "Next");
    p.run(3, Command::Click(3));
    assert!(p.ran(pagescript::describe(3)));
}

#[test]
fn a_page_its_script_makes_is_waited_for_while_it_loads() {
    let mut p = still_loading();
    p.pass(1500);
    // As long as it takes: its script may not be there yet.
    for _ in 0..20 {
        p.answer_eval(empty());
        assert!(p.silent());
        p.pass(400);
    }
    // What it shows then may be the start of it.
    p.answer_eval(snapshot(1, 2, "Surface"));
    assert!(p.silent());
    p.pass(1500);
    p.answer_eval(snapshot(1, 3, "Surface"));
    assert!(p.said(1).starts_with("ok  “Surface”, 2 references"));
    // Once all is there it has as long as ever.
    let mut p = still_loading();
    p.pass(1500);
    p.answer_eval(empty());
    p.state(URL, "Surface", false);
    p.out = p.page.finished(p.now);
    p.pass(150);
    let mut looks = 1;
    loop {
        p.answer_eval(empty());
        if !p.silent() {
            break;
        }
        p.pass(400);
        looks += 1;
    }
    assert_eq!(looks, 8);
    assert!(p.said(1).starts_with("ok  “Just a moment”, 0 references\nnote  not settled after ") && p.said(1).ends_with(" s: the page shows no text yet"), "{}", p.said(1));
    // One that still loads when time is up is told as loading.
    let mut p = still_loading();
    p.pass(1500);
    let look = p.tag_of("snapshot");
    p.pass(27_350);
    p.answer_tag(look, empty());
    assert!(p.silent());
    p.pass(30_000);
    assert!(p.said(1).starts_with("loading  still loading"));
}

#[test]
fn a_page_that_checks_the_browser_goes_on_undisturbed() {
    // It shows something, sends itself a form, and loads again.
    let mut p = still_loading();
    p.pass(20);
    p.leaves(URL, true);
    p.comes(URL, "Checked");
    assert!(p.page.wake() == Some(p.now + PATIENCE), "that one's own end is waited for");
    p.is_ready();
    p.pass(100);
    p.leaves(URL, false);
    p.pass(1000);
    assert!(p.silent());
    // Nothing was done in either: no agent acted there.
    assert!(!p.out.contains(&Effect::Acts));
    p.comes(URL, "Surface");
    p.is_ready();
    p.pass(1500);
    p.answer_eval(snapshot(1, 3, "Surface"));
    assert!(p.said(1).starts_with("ok  “Surface”, 2 references"));
}

fn empty() -> serde_json::Value {
    let mut page = snapshot(1, 1, "Just a moment");
    page["text"] = json!("");
    page
}

#[test]
fn an_open_looks_again_at_a_page_that_shows_nothing_yet() {
    let open = |timeout: Option<u64>| {
        let mut p = Pane::new(&shared());
        p.out = p.page.command(1, "claude", Command::Open(URL.into()), timeout.map(Duration::from_secs), p.now);
        p.arrive(URL, "Just a moment");
        p
    };
    // Its script makes it.
    let mut p = open(None);
    p.answer_eval(empty());
    assert!(p.silent());
    p.pass(399);
    assert!(p.out.is_empty());
    p.pass(1);
    p.answer_eval(snapshot(1, 2, "Surface"));
    assert!(p.silent(), "that may be the start of it");
    p.pass(150);
    p.answer_eval(snapshot(1, 3, "Surface"));
    assert!(p.said(1).starts_with("ok  “Surface”, 2 references"));
    // It goes on to another, which has as long again.
    let mut p = open(None);
    p.answer_eval(empty());
    p.pass(300);
    p.arrive(URL, "Surface");
    let looks = |p: &mut Pane| {
        let mut looks = 1;
        loop {
            p.answer_eval(empty());
            if !p.silent() {
                return looks;
            }
            p.pass(400);
            looks += 1;
        }
    };
    assert_eq!(looks(&mut p), 8);
    assert!(p.said(1).starts_with("ok  “Just a moment”, 0 references\nnote  not settled after "), "{}", p.said(1));
    // Not past the time the command waits; the page took 0.4 s.
    for (timeout, most) in [(1, 1), (2, 2), (3, 5)] {
        assert_eq!(looks(&mut open(Some(timeout))), most, "{timeout} s");
    }
    let mut p = Pane::new(&shared());
    p.out = p.page.command(1, "claude", Command::Open(URL.into()), Some(Duration::from_secs(1)), p.now);
    p.arrive_only(URL, "Surface");
    assert_eq!(p.page.wake(), Some(p.now), "at once");
    // A page with only text has something, and a `read` is never put off.
    let mut p = open(None);
    p.answer_eval(snapshot(1, 1, "Surface"));
    assert_eq!(p.said(1), "ok  “Surface”, 0 references");
    p.run(2, Command::Read(vec![]));
    p.answer_eval(empty());
    assert!(p.said(2).starts_with("ok"));
}

#[test]
fn a_click_and_typing_are_told_before_they_reach_the_page() {
    let before = |out: &[Effect], script: String| {
        let at = out.iter().position(|e| matches!(e, Effect::Eval { script: s, .. } if *s == script)).unwrap();
        at > 0 && out[at - 1] == Effect::Acts
    };
    let mut p = Pane::open();
    p.run(2, Command::Read(vec![]));
    assert!(!p.out.contains(&Effect::Acts));
    p.answer_eval(snapshot(4, 4, "Surface"));
    p.run(3, Command::Type(3, "a".into()));
    assert!(!p.out.contains(&Effect::Acts));
    p.answer_eval(field("Name", false));
    assert!(before(&p.out, pagescript::fill(3, "a", false)));
    let mut p = Pane::open();
    p.run(2, Command::Type(3, "a".into()));
    p.answer_eval(field("Password", true));
    assert!(!p.out.contains(&Effect::Acts));
    p.answer(Answer::Once);
    assert!(before(&p.out, pagescript::fill(3, "a", true)));
    let mut p = Pane::open();
    p.run(2, Command::Click(3));
    p.answer_eval(link("Modes", URL));
    assert!(before(&p.out, pagescript::click(3)));
    // A form that is asked about: the page may not send it meanwhile, nor
    // once the person said no.
    let mut p = Pane::open();
    p.run(2, Command::Click(3));
    p.answer_eval(form("https://docs.nyx.test/pay"));
    assert!(p.prompt().is_some() && p.out.contains(&Effect::Acts));
}

#[test]
fn an_open_does_not_answer_with_an_empty_page_that_is_being_left() {
    // The next load starts before the look at the page is answered.
    let leaving = || {
        let mut p = Pane::new(&shared());
        p.run(1, Command::Open(URL.into()));
        p.arrive(URL, "Just a moment");
        let look = p.tag_of("");
        p.leaves(URL, true);
        p.answer_tag(look, empty());
        p
    };
    let mut p = leaving();
    p.pass(5000);
    assert!(p.silent() && !p.out.iter().any(|e| matches!(e, Effect::Eval { .. })));
    p.arrive(URL, "Surface");
    p.answer_eval(snapshot(1, 3, "Surface"));
    assert!(p.said(1).starts_with("ok  “Surface”, 2 references"));
    // One that ends with no page: what is there is looked at again.
    let mut p = leaving();
    p.state(URL, "Just a moment", false);
    p.pass(400);
    p.answer_eval(snapshot(1, 3, "Surface"));
    assert!(p.said(1).starts_with("ok"));
}

#[test]
fn a_step_whose_page_still_loads_lacks_nothing_it_did_not_wait_for() {
    for (until, cut) in [(None, false), (Some(Until::Text("Thanks".into())), true)] {
        let mut p = Pane::new(&shared());
        let open = Command::Open(URL.into());
        p.run(1, until.map_or(open.clone(), |until| Command::AndUntil(Box::new(open), until)));
        p.state(URL, "", true);
        p.pass(30_000);
        if p.silent() {
            p.answer_eval(json!({ "done": true, "ago": null }));
        }
        let kept: Vec<bool> = p.page.records.iter().map(|r| r.cut).collect();
        assert!(kept.is_empty() || kept == [cut], "{:?} {:?}", kept, p.out);
        assert!(cut || kept == [false], "{:?}", p.out);
    }
}

#[test]
fn a_load_that_takes_too_long_is_told() {
    let mut p = Pane::new(&shared());
    p.run(1, Command::Open(URL.into()));
    p.state(URL, "", true);
    assert_eq!(p.page.view().status, "Loading");
    p.pass(29_999);
    assert!(p.silent());
    p.pass(1);
    assert_eq!(p.said(1), "loading  still loading after 30 s");
    // Its end comes later and is no news to the agent.
    p.arrive(URL, "Surface");
    assert!(p.silent());
    // A page that never answers a script holds nobody up either.
    p.run(2, Command::Read(vec![]));
    p.pass(30_000);
    assert_eq!(p.said(2), "error  the page did not answer");
}

#[test]
fn a_command_that_waits_longer_gives_the_page_longer() {
    let secs = Duration::from_secs;
    assert_eq!((patience(None), patience(Some(secs(5)))), (PATIENCE, PATIENCE));
    assert_eq!(patience(Some(secs(90))), secs(91));
    assert_eq!(patience(Some(Duration::MAX)), MOST_PATIENCE + secs(1));
    let mut p = Pane::new(&shared());
    p.out = p.page.command(1, "claude", Command::Open(URL.into()), Some(secs(90)), p.now);
    p.state(URL, "", true);
    p.pass(90_000);
    assert!(p.silent());
    p.pass(1000);
    assert_eq!(p.said(1), "loading  still loading after 91 s");
    // The wait for a prompt does so for what the prompt allows.
    p.run(2, Command::Open("other.example".into()));
    p.out = p.page.command(3, "claude", Command::Wait(Some(1)), Some(secs(60)), p.now);
    p.answer(Answer::Once);
    p.pass(60_000);
    assert!(p.silent());
    // Also when it comes after the answer.
    p.out = p.page.command(4, "claude", Command::Wait(Some(1)), Some(secs(60)), p.now);
    p.pass(60_000);
    assert!(p.silent());
    p.pass(1000);
    assert_eq!((p.said(3), p.said(4)), ("loading  still loading after 61 s".into(), "loading  still loading after 61 s".into()));
}

#[test]
fn a_page_the_person_stays_on_is_at_rest() {
    let mut p = persons();
    p.page.touched(p.now);
    p.out = p.page.go("https://b.test/");
    let mut state = p.page.state.clone();
    state.loading = true;
    p.out = p.page.changed(state, p.now);
    assert!(p.page.going && p.page.view().loading);
    p.out = p.page.stayed(p.now);
    assert!(p.silent() && !p.page.going && !p.page.view().loading);
    assert_eq!((p.page.view().shown, p.page.view().url), (&Shown::Page, "https://bank.test/"));
    // It asks no more: a link that leads nowhere says why, once.
    assert_eq!(p.page.held(p.now), [Effect::Redraw]);
    assert_eq!(p.page.view().status, HELD);
    assert!(p.page.held(p.now).is_empty());
    p.out = p.page.go("https://b.test/");
    assert_ne!(p.page.view().status, HELD);
}

#[test]
fn a_page_not_loaded_again_stays_as_it_was() {
    let why = "Loading it again would send the form again";
    let mut p = Pane::open();
    p.run(2, Command::Reload);
    assert!(p.out.contains(&Effect::Reload) && p.silent());
    p.out = p.page.kept(why, p.now);
    assert_eq!(p.said(2), format!("error  {why}"));
    assert_eq!(p.log().last(), Some(&(Verb::Ask, why, "stopped")));
    assert_eq!((p.page.view().shown, p.page.view().status), (&Shown::Page, why));
    p.run(3, Command::Status);
    assert!(p.said(3).starts_with("ok  “Surface”, "), "{}", p.said(3));
    p.run(4, Command::Read(vec![]));
    assert!(p.ran(pagescript::snapshot(4)));
    p.answer_eval(snapshot(4, 5, "Surface"));
    assert_eq!(p.page.view().status, "Loaded");
    // The person's own: nothing is answered, and the page is theirs.
    for _ in 0..2 {
        p.out = p.page.reload();
        assert!(p.out.contains(&Effect::Reload));
        p.out = p.page.kept(why, p.now);
        assert!(p.silent());
        assert_eq!((p.page.view().shown, p.page.view().status), (&Shown::Page, why));
        assert_eq!(p.log().last(), Some(&(Verb::Ask, why, "stopped")));
    }
    p.arrive(URL, "Surface");
    assert_eq!(p.page.view().status, "Loaded");
}

#[test]
fn failures_have_their_words_and_none_can_be_passed() {
    let why = Failure::Certificate("it expired on 2 November".into());
    let cases = [
        ("docs.nyx.tset", Failure::HostNotFound, "host-not-found  no site is named docs.nyx.tset", "Host not found"),
        ("docs.nyx.test", Failure::Offline, "offline  this Mac has no network", "Offline"),
        ("localhost:3000", Failure::Refused, "port-closed  nothing answers on port 3000 of this Mac", "Nothing on port 3000"),
        ("docs.nyx.test", Failure::Refused, "error  docs.nyx.test refused the connection", "Connection refused"),
        ("old.nyx.test", why, "bad-certificate  old.nyx.test can’t prove who it is: it expired on 2 November", "Certificate error"),
        ("docs.nyx.test", Failure::Other("NyX can’t show this kind of file".into()), "error  NyX can’t show this kind of file", "Not loaded"),
    ];
    for (site, failure, text, status) in cases {
        let mut p = Pane::new(&shared());
        p.run(1, Command::Open(site.into()));
        let url = p.loads()[0].to_string();
        p.out = p.page.failed(url.clone(), failure, p.now);
        assert_eq!(p.said(1), text);
        assert_eq!(p.page.view().status, status);
        assert_eq!(p.page.view().url, url);
        // Reading or acting gets the same again, and reaches no page.
        for command in [Command::Read(vec![]), Command::Read(vec![1]), Command::Click(1), Command::Type(1, "x".into()), Command::Status] {
            p.run(2, command);
            assert_eq!(p.said(2).lines().next(), Some(text));
            assert!(!p.out.iter().any(|e| matches!(e, Effect::Eval { .. } | Effect::Load(_))));
        }
        // Trying again loads it again, checks and all.
        p.run(3, Command::Reload);
        assert_eq!(p.loads(), [url.as_str()]);
    }
}

#[test]
fn going_back_waits_for_a_load_or_a_moment() {
    let mut p = Pane::open();
    p.run(2, Command::Back);
    assert!(p.out.contains(&Effect::Back));
    p.arrive("https://docs.nyx.test/", "Docs");
    assert_eq!(p.said(2), "ok  “Docs”");
    assert_eq!(p.log()[1], (Verb::Back, "docs.nyx.test", "ok"));
    p.run(3, Command::Back);
    p.pass(400);
    assert_eq!(p.said(3), "ok  “Docs”");
    p.run(4, Command::Forward);
    assert_eq!(p.said(4), "error  there is no page after this one");
    // Over an error page, back is the page under it.
    p.run(5, Command::Open("docs.nyx.test/x".into()));
    p.out = p.page.failed("https://docs.nyx.test/x".into(), Failure::Offline, p.now);
    p.run(6, Command::Back);
    assert!(!p.out.contains(&Effect::Back));
    assert_eq!(p.said(6), "ok  “Docs”");
    assert_eq!(*p.page.view().shown, Shown::Page);
}
