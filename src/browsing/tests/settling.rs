use super::*;

#[test]
fn a_step_is_answered_once_the_page_stops_changing() {
    let steps = || {
        let mut open = Pane::new(&shared());
        open.run(2, Command::Open(URL.into()));
        open.arrive_only(URL, "Surface");
        let mut click = Pane::open();
        let tag = pressed(&mut click, 2);
        click.answer_tag(tag, done());
        let mut back = Pane::open();
        back.run(2, Command::Back);
        let mut chosen = Pane::open();
        chosen.run(2, Command::Type(7, "Hue".into()));
        chosen.answer_eval(json!({ "kind": "select", "name": "City", "href": null, "password": false, "submit": null }));
        chosen.answer_eval(done());
        [open, click, back, chosen]
    };
    let said = |p: &mut Pane| {
        if p.page.job.as_ref().is_some_and(|job| matches!(job.stage, Stage::Number(_))) {
            let look = p.tag_of("snapshot");
            p.answer_tag(look, snapshot(1, 4, "Surface"));
        }
        p.said(2).to_string()
    };
    // Still from the start.
    for mut p in steps() {
        p.pass(149);
        assert!(p.silent() && p.page.job.is_some(), "{:?}", p.page.view().log);
        p.pass(1);
        let text = said(&mut p);
        assert!(text.starts_with("ok") && !text.contains("note"), "{text}");
    }
    // It changes for a while.
    for mut p in steps() {
        p.changes = true;
        p.pass(800);
        assert!(p.silent());
        p.changes = false;
        p.pass(150);
        let text = said(&mut p);
        assert!(text.starts_with("ok") && !text.contains("note"), "{text}");
    }
    // It never stops: the script is taken out of it.
    for mut p in steps() {
        p.changes = true;
        p.pass(2999);
        assert!(p.silent());
        p.pass(1);
        p.changed_ago(Some(40));
        let text = said(&mut p);
        assert!(text.starts_with("ok") && text.contains("\nnote  not settled after 3.0 s: the page changed 40 ms ago"), "{text}");
        p.run(3, Command::Status);
        assert!(p.said(3).contains("\nnote  not settled after 3.0 s: the page was still changing when that was answered"), "{}", p.said(3));
    }
    // Not even that is told: it is answered all the same.
    let [_, mut p, ..] = steps();
    p.changes = true;
    p.pass(3000);
    assert!(p.silent());
    p.pass(300);
    assert_eq!(p.said(2), "ok  “Surface”, clicked e3 “Go”\nnote  not settled after 3.3 s: the page is still changing");
    // What is typed, and a key that starts nothing, has a few frames.
    for (command, target) in [
        (Command::Type(7, "horse".into()), field("Search", false)),
        (Command::Press(Key::Down, Some(7)), gets_key(Some(7), 8, field("Search", false))),
    ] {
        let mut p = Pane::open();
        p.changes = true;
        p.run(2, command);
        p.answer_eval(target);
        p.answer_eval(done());
        p.pass(49);
        assert!(p.silent());
        p.pass(1);
        assert!(p.said(2).starts_with("ok") && !p.said(2).contains("note"));
    }
    // Not past the time the command waits.
    let mut p = Pane::new(&shared());
    p.changes = true;
    p.out = p.page.command(2, "claude", Command::Open(URL.into()), Some(Duration::from_secs(2)), p.now);
    p.arrive_only(URL, "Surface");
    assert_eq!(p.page.wake(), Some(p.page.job.as_ref().unwrap().by));
    // The person takes it.
    for mut p in steps() {
        p.take_over();
        assert!(p.said(2).starts_with("paused") && p.page.watching.is_none());
    }
}

#[test]
fn a_page_at_rest_may_still_wait_for_its_server() {
    // What the click asked for changes the page.
    let mut p = Pane::open();
    let tag = pressed(&mut p, 2);
    p.answer_tag(tag, done());
    let asked = p.now;
    p.fetches(&[load(1, asked, None)]);
    p.pass(700);
    assert!(p.silent());
    // One the page begins by itself meanwhile is not the click's, however
    // shortly before the end of the click's own.
    let polls = load(2, asked + Duration::from_millis(690), None);
    p.fetches(&[load(1, asked, Some(p.now)), polls.clone()]);
    // It has a moment to show what it got.
    p.pass(60);
    assert!(p.silent());
    p.pass(300);
    assert_eq!(p.said(2), "ok  “Surface”, clicked e3 “Go”");
    // One it asks for because of what it got is.
    let mut p = Pane::open();
    let tag = pressed(&mut p, 2);
    p.answer_tag(tag, done());
    let asked = p.now;
    p.fetches(&[load(1, asked, None)]);
    p.pass(700);
    let got = p.now;
    p.fetches(&[load(1, asked, Some(got)), load(2, got + Duration::from_millis(20), None)]);
    p.pass(4000);
    assert!(p.silent());
    p.fetches(&[load(1, asked, Some(got)), load(2, got + Duration::from_millis(20), Some(p.now))]);
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, clicked e3 “Go”");
    // It takes too long. Asked later the page tells the same.
    let mut p = Pane::open();
    let tag = pressed(&mut p, 2);
    p.answer_tag(tag, done());
    let asked = p.now;
    let all: Vec<Load> = (1..5).map(|id| load(id, asked, None)).collect();
    p.fetches(&all);
    p.pass(4999);
    assert!(p.silent());
    p.pass(1);
    p.changed_ago(Some(4900));
    const FOUR: &str = "4 loads this click started are open (GET /more, GET /more, GET /more, 1 more)";
    assert_eq!(p.said(2), format!("ok  “Surface”, clicked e3 “Go”\nnote  not settled after 5.0 s: {FOUR}; the page changed 4900 ms ago"));
    p.pass(1000);
    p.run(3, Command::Status);
    assert!(p.said(3).ends_with(&format!("\nnote  not settled after 6.0 s: {FOUR}")), "{}", p.said(3));
    p.fetches(&all.iter().map(|l| load(l.id, asked, Some(p.now))).collect::<Vec<_>>());
    p.run(4, Command::Status);
    assert!(!p.said(4).contains("note"));
    // A picture is not waited for, nor what was open before the click.
    for before in [Load { what: Fetched::Picture, ..load(1, Instant::now(), None) }, load(1, Instant::now(), None)] {
        let mut p = Pane::open();
        let picture = before.what == Fetched::Picture;
        p.fetches(&[Load { began: p.now, ..before.clone() }]);
        p.pass(1);
        let tag = pressed(&mut p, 2);
        p.answer_tag(tag, done());
        if picture {
            p.fetches(&[Load { began: p.now, ..before }]);
        }
        p.pass(150);
        assert_eq!(p.said(2), "ok  “Surface”, clicked e3 “Go”");
    }
}

#[test]
fn a_click_that_does_nothing_says_so() {
    let quiet = |command: Command, target: serde_json::Value, idle: bool| {
        let mut p = Pane::open();
        p.run(2, command);
        p.answer_eval(target);
        p.answer_eval(done());
        p.now += SOON;
        let tag = p.page.watching.unwrap().tag;
        p.out = p.page.holds(tag, idle, p.now);
        p.said(2)
    };
    let button = || json!({ "kind": "button", "name": "Go", "href": null, "password": false, "submit": null });
    assert_eq!(quiet(Command::Click(3), button(), true), "ok  “Surface”, clicked e3 “Go”\nnote  nothing on the page changed yet, and this click started no load");
    let key = Command::Press(Key::Return, Some(3));
    assert_eq!(quiet(key, gets_key(Some(3), 4, button()), true), "ok  “Surface”, pressed Return in e3 “Go”\nnote  nothing on the page changed yet, and this key started no load");
    // Something moved; or nothing would show it.
    assert_eq!(quiet(Command::Click(3), button(), false), "ok  “Surface”, clicked e3 “Go”");
    assert_eq!(quiet(Command::Click(3), field("City", false), true), "ok  “Surface”, clicked e3 “City”");
}

#[test]
fn a_step_lands_only_on_what_can_be_acted_on() {
    let steps = || [(Command::Click(3), true), (Command::Type(3, "x".into()), false), (Command::Press(Key::Tab, Some(3)), false)];
    // It can a little later.
    for (command, press) in steps() {
        let mut p = Pane::open();
        p.hindered = true;
        p.run(2, command);
        let tag = p.tag_of("aim");
        assert!(p.ran(pagescript::aim(tag, 3, press)) && !p.out.contains(&Effect::Acts));
        p.answer_tag(tag, holds(false));
        p.pass(1999);
        assert!(p.out.is_empty() && p.page.wake() == Some(p.now + Duration::from_millis(1)));
        p.tells(tag);
        assert!(p.out.iter().any(|e| matches!(e, Effect::Eval { script, .. } if script.contains("__nyx.describe"))), "{:?}", p.out);
    }
    // It never can: nothing is done, and it is told why.
    for (command, _) in steps() {
        let mut p = Pane::open();
        p.hindered = true;
        p.run(2, command);
        p.answer_eval(holds(false));
        p.pass(2000);
        assert!(p.silent());
        p.answer_tag(p.tag_of("missed"), json!({ "error": "e3 is covered by <div> “Cookies”" }));
        assert_eq!(p.said(2), "error  e3 is covered by <div> “Cookies”");
        assert!(!p.out.contains(&Effect::Acts) && p.page.wake().is_none());
    }
    // It could just as time was up; or it left.
    for (answer, stale) in [(done(), false), (json!({ "stale": true }), true)] {
        let mut p = Pane::open();
        p.hindered = true;
        p.run(2, Command::Click(3));
        p.pass(2000);
        p.answer_tag(p.tag_of("missed"), answer);
        assert_eq!(p.ran(pagescript::describe(3)), !stale);
        assert_eq!(p.replies(2).iter().any(|r| r.starts_with("stale-ref  e3")), stale);
    }
}

#[test]
fn what_the_person_allowed_waits_for_its_element_and_gives_the_page_nothing_before() {
    let to = "https://pay.example/send";
    let mut p = Pane::open();
    p.run(2, Command::Click(5));
    p.answer_eval(form(to));
    p.run(3, Command::Wait(Some(1)));
    p.hindered = true;
    p.answer(Answer::Once);
    let tag = p.tag_of("aim");
    assert!(!p.out.iter().any(|e| matches!(e, Effect::Form(_) | Effect::Guard(_) | Effect::Acts)), "{:?}", p.out);
    p.answer_tag(tag, holds(false));
    p.pass(500);
    assert!(p.silent() && !p.page.allowed("pay.example"));
    p.tells(tag);
    let at = |of: &dyn Fn(&Effect) -> bool| p.out.iter().position(of).unwrap();
    let click = at(&|e| matches!(e, Effect::Eval { script, .. } if *script == pagescript::click(5)));
    assert!(at(&|e| *e == Effect::Form(Some(to.into()))) < click && at(&|e| matches!(e, Effect::Guard(Some(_)))) < click);
    // It never could: what was allowed is over.
    let mut p = Pane::open();
    p.run(2, Command::Click(5));
    p.answer_eval(form(to));
    p.run(3, Command::Wait(Some(1)));
    p.hindered = true;
    p.answer(Answer::Once);
    p.pass(2000);
    p.answer_tag(p.tag_of("missed"), json!({ "error": "e5 is hidden now" }));
    assert_eq!(p.said(3), "error  e5 is hidden now");
    assert!(p.page.form.is_none() && !p.page.allowed("pay.example"));
}

#[test]
fn a_command_is_answered_once_the_page_is_as_it_says() {
    let next = || Until::Text("Saved".into());
    // At once after it landed, whatever else goes on.
    let mut p = Pane::open();
    p.changes = true;
    p.run(2, until(Command::Click(3), next()));
    p.answer_eval(link("Save", URL));
    p.answer_eval(done());
    let tag = p.tag_of("wait");
    assert!(p.ran(pagescript::wait(tag, "Saved", false)));
    p.answer_tag(tag, holds(false));
    p.fetches(&[load(1, p.now, None)]);
    p.pass(4000);
    assert!(p.silent());
    p.tells(tag);
    assert_eq!(p.said(2), "ok  “Surface”, clicked e3 “Save”");
    // In the page it leads to, before that is all there.
    let mut p = Pane::open();
    p.run(2, until(Command::Click(3), next()));
    p.answer_eval(link("Save", NEXT));
    p.answer_eval(done());
    p.leaves(NEXT, false);
    p.pass(LATE.as_millis() as u64 + 1);
    assert!(p.silent());
    p.comes(NEXT, "Next");
    p.answer_tag(p.tag_of("wait"), holds(true));
    assert_eq!(p.said(2), "ok  “Next”, clicked e3 “Save”");
    // A text that is to go may only come first.
    let mut p = Pane::open();
    p.run(2, until(Command::Click(3), Until::Gone("Loading…".into())));
    p.answer_eval(link("Save", URL));
    p.answer_eval(done());
    assert!(!p.ran(pagescript::wait(p.page.tag, "Loading…", true)));
    p.pass(150);
    assert!(p.ran(pagescript::wait(p.page.tag, "Loading…", true)) && p.silent());
    p.answer_eval(holds(true));
    assert_eq!(p.said(2), "ok  “Surface”, clicked e3 “Save”");
    // An address opened, with the page after it.
    let mut p = Pane::new(&shared());
    p.run(1, and_read(until(Command::Open(URL.into()), next())));
    p.comes(URL, "Surface");
    p.answer_tag(p.tag_of("wait"), holds(true));
    p.answer_eval(snapshot(1, 4, "Surface"));
    p.answer_eval(snapshot(4, 4, "Surface"));
    assert!(p.said(1).starts_with("ok  “Surface”, 3 references, 1 table"), "{}", p.said(1));
}

#[test]
fn a_command_whose_text_does_not_come_says_so_in_time() {
    let mut p = Pane::open();
    p.command(2, until(Command::Click(3), Until::Text("Saved".into())), Some(Duration::from_secs(8)));
    p.answer_eval(link("Save", URL));
    p.answer_eval(done());
    p.answer_eval(holds(false));
    p.fetches(&[load(1, p.now, None)]);
    p.pass(7999);
    assert!(p.silent());
    p.pass(1);
    p.changed_ago(None);
    assert_eq!(
        p.said(2),
        "timed-out  “Saved” is not on the page yet; see what is there with nyx web read, then go on or wait again\n\
         note  the step itself was done: clicked e3\n\
         note  not settled after 8.0 s: 1 load this click started is open (GET /more)"
    );
    // Without `--timeout` it is half a minute. It asks first, and waits
    // after that all the same.
    let mut p = Pane::open();
    p.run(2, until(Command::Click(5), Until::Text("Saved".into())));
    p.answer_eval(form("https://docs.nyx.test/report"));
    p.run(3, Command::Wait(Some(1)));
    p.answer(Answer::Once);
    p.answer_eval(done());
    p.answer_eval(holds(false));
    // The form may be sent for as long as after any click.
    assert!(p.page.form.is_some());
    p.pass(5000);
    assert!(p.page.form.is_none() && p.silent());
    p.pass(25_000);
    p.changed_ago(None);
    assert!(p.said(3).starts_with("timed-out  “Saved” is not on the page yet"));
    // A page that never comes.
    let mut p = Pane::new(&shared());
    p.command(1, until(Command::Open(URL.into()), Until::Text("Saved".into())), Some(Duration::from_secs(4)));
    p.pass(4000);
    p.pass(250);
    assert!(!p.said(1).contains("the step itself was done"), "{}", p.said(1));
}

#[test]
fn what_a_command_expects_is_parsed() {
    let parse = |list: &[&str]| parse_command(&words(list));
    let click = |text: Until| Ok(until(Command::Click(3), text));
    assert_eq!(parse(&["click", "e3", "--until-text", "Saved it"]), click(Until::Text("Saved it".into())));
    assert_eq!(parse(&["click", "--until-gone=Loading", "e3"]), click(Until::Gone("Loading".into())));
    assert_eq!(parse(&["click", "e3", "--until-text", "--read"]), click(Until::Text("--read".into())));
    let both = Ok(and_read(until(Command::Click(3), Until::Text("a".into()))));
    assert_eq!(parse(&["click", "e3", "--read", "--until-text", "a"]), both);
    assert_eq!(parse(&["click", "e3", "--until-text", "a", "--read"]), both);
    // What is typed is text.
    let typed = |text: &str| Command::Type(4, text.into());
    assert_eq!(parse(&["type", "e4", "--until-text"]), Ok(typed("--until-text")));
    assert_eq!(parse(&["type", "--until-text", "a", "e4", "--until-gone"]), Ok(until(typed("--until-gone"), Until::Text("a".into()))));
    assert_eq!(parse(&["type", "e4", "--until-text=x", "--until-text=y"]), Ok(until(typed("--until-text=x"), Until::Text("y".into()))));
    for bad in [&["click", "e3", "--until-text"][..], &["click", "e3", "--until-gone", " "], &["open", "a.test", "--until-text="]] {
        assert!(parse(bad).unwrap_err().contains("needs the text to wait for"), "{bad:?}");
    }
    assert!(parse(&["click", "e3", "--until-text", "a", "--until-gone", "b"]).unwrap_err().starts_with("one of"));
    for bad in [&["read", "--until-text", "a"][..], &["status", "--until-text", "a"], &["wait", "--until-text", "a"]] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_page_opened_is_there_once_its_own_loads_are() {
    let mut p = Pane::new(&shared());
    p.run(1, Command::Open(URL.into()));
    p.arrive_only(URL, "Surface");
    let there = p.now;
    // Also one from before its document was there.
    let first = there.checked_sub(Duration::from_millis(80)).unwrap();
    p.fetches(&[load(1, first, None)]);
    p.pass(4000);
    assert!(p.silent());
    // What it asks for long after is not waited for.
    let news = load(2, there + Duration::from_millis(3000), None);
    p.fetches(&[load(1, first, Some(p.now)), news]);
    p.pass(300);
    p.answer_eval(snapshot(1, 4, "Surface"));
    assert!(!p.said(1).contains("note"), "{}", p.said(1));
    // One that does not come.
    let mut p = Pane::new(&shared());
    p.run(1, Command::Open(URL.into()));
    p.arrive_only(URL, "Surface");
    p.fetches(&[load(1, p.now, None)]);
    p.pass(5000);
    p.changed_ago(None);
    p.answer_eval(snapshot(1, 4, "Surface"));
    assert!(p.said(1).ends_with("\nnote  not settled after 5.0 s: 1 load this page started is open (GET /more)"), "{}", p.said(1));
    // One after the other, there is an end to it.
    let mut p = Pane::new(&shared());
    p.run(1, Command::Open(URL.into()));
    p.arrive_only(URL, "Surface");
    let there = p.now;
    let mut all = Vec::new();
    for i in 0..5 {
        assert!(p.silent());
        all.push(load(i, p.now, None));
        p.fetches(&all);
        p.pass(1990);
        all[i as usize].ended = Some(p.now);
    }
    all.push(load(9, p.now, None));
    p.fetches(&all);
    p.pass(50);
    assert_eq!(p.now - there, IN_ALL);
    p.changed_ago(None);
    p.answer_eval(snapshot(1, 4, "Surface"));
    assert!(p.said(1).contains("\nnote  not settled after 10.0 s: 1 load"), "{}", p.said(1));
}

#[test]
fn quiet_means_the_whole_page() {
    let mut p = Pane::open();
    let looks = |p: &mut Pane| {
        let tag = p.page.watching.unwrap().tag;
        p.out = p.page.holds(tag, false, p.now);
    };
    let began = p.now;
    p.fetches(&[load(1, began, None)]);
    p.run(2, QUIETLY);
    for _ in 0..10 {
        p.now += REST;
        looks(&mut p);
        assert!(p.silent());
    }
    // Pictures too, and it has a moment to show them.
    p.fetches(&[Load { what: Fetched::Picture, ..load(1, began, Some(p.now)) }]);
    looks(&mut p);
    assert!(p.silent());
    p.now += REST;
    looks(&mut p);
    assert_eq!(p.said(2), "ok  the page is quiet");
    // One it keeps open is told.
    p.fetches(&[load(1, began, None)]);
    p.run(3, QUIETLY);
    p.pass(10_000);
    let said = p.said(3);
    assert!(said.starts_with("timed-out  the page still loads;") && said.ends_with("\nnote  1 load of the page is open (GET /more)"), "{said}");
}

#[test]
fn a_page_has_one_time_to_come_to_rest() {
    // It said late that its document was there.
    let mut p = Pane::new(&shared());
    p.changes = true;
    p.run(1, Command::Open(URL.into()));
    p.comes(URL, "Surface");
    let there = p.now;
    p.now += Duration::from_millis(1000);
    p.out = p.page.ready(there, p.now);
    assert_eq!(p.page.wake(), Some(there + CHANGING));
    // It is not given anew at the end of a load, nor by one that came to
    // nothing.
    p.pass(300);
    p.state(URL, "Surface", false);
    p.out = p.page.finished(p.now);
    p.leaves(NEXT, true);
    p.state(URL, "Surface", false);
    p.pass(1699);
    assert!(p.silent() && matches!(p.page.job.as_ref().unwrap().stage, Stage::Settle { .. }));
    p.pass(1);
    p.changed_ago(Some(5));
    p.answer_eval(snapshot(1, 4, "Surface"));
    assert!(p.said(1).ends_with("\nnote  not settled after 3.0 s: the page changed 5 ms ago"), "{}", p.said(1));
}

#[test]
fn the_end_of_a_list_is_told_once_nothing_more_comes() {
    let bottom = || json!({ "done": true, "ms": 0, "edge": "bottom" });
    let down = || Command::Scroll(Way::Down, 3, None);
    // The scroll makes the page fetch more, which is not there in time.
    let mut p = Pane::open();
    p.run(2, down());
    p.answer_eval(json!({ "done": true, "ms": 300, "edge": null }));
    p.pass(300);
    let asked = p.now;
    p.fetches(&[load(1, asked, None)]);
    p.pass(4999);
    assert!(p.silent());
    p.pass(1);
    p.changed_ago(None);
    p.answer_tag(p.tag_of("rolled"), bottom());
    assert_eq!(p.said(2), "ok  “Surface”\nnote  not settled after 5.0 s: 1 load this scroll started is open (GET /more)");
    // The next one has nowhere to go: it is not the end either, and waits
    // for the same.
    p.run(3, down());
    p.answer_eval(bottom());
    p.pass(1000);
    assert!(p.silent());
    let got = p.now;
    p.fetches(&[load(1, asked, Some(got))]);
    p.pass(400);
    p.answer_tag(p.tag_of("rolled"), json!({ "done": true, "ms": 0, "edge": "bottom", "other": true }));
    assert_eq!(p.said(3), "ok  “Surface”");
    // What a page keeps open by itself does not hide the end.
    p.fetches(&[load(1, asked, Some(got)), load(2, p.now, None)]);
    p.pass(1);
    p.run(4, down());
    p.answer_eval(bottom());
    p.pass(150);
    p.answer_tag(p.tag_of("rolled"), bottom());
    assert_eq!(p.said(4), "ok  “Surface”\nnote  at the bottom");
    // More came while the page stood at its end.
    p.run(5, down());
    p.answer_eval(bottom());
    p.pass(150);
    p.answer_tag(p.tag_of("rolled"), json!({ "done": true, "ms": 0, "edge": null }));
    assert_eq!(p.said(5), "ok  “Surface”");
    // A list as long as before may still have got more. What was got
    // without any text of it is something else.
    for (ticket, other, note) in [(7, true, ""), (8, false, "\nnote  at the bottom")] {
        p.run(ticket, down());
        p.answer_eval(bottom());
        p.fetches(&[load(ticket, p.now, Some(p.now + Duration::from_millis(1)))]);
        p.pass(400);
        p.answer_tag(p.tag_of("rolled"), json!({ "done": true, "ms": 0, "edge": "bottom", "other": other }));
        assert_eq!(p.said(ticket), format!("ok  “Surface”{note}"));
    }
    // Pictures are no more of it.
    p.run(6, down());
    p.fetches(&[Load { what: Fetched::Picture, ..load(6, p.now, None) }]);
    p.answer_eval(bottom());
    p.pass(150);
    p.answer_tag(p.tag_of("rolled"), bottom());
    assert_eq!(p.said(6), "ok  “Surface”\nnote  at the bottom");
    // It asks for more the moment it is looked at.
    p.run(9, down());
    p.answer_eval(bottom());
    p.pass(150);
    let asked = p.now;
    p.fetches(&[load(9, asked, None)]);
    p.answer_tag(p.tag_of("rolled"), bottom());
    assert!(p.silent());
    p.fetches(&[load(9, asked, Some(asked))]);
    p.pass(300);
    p.answer_tag(p.tag_of("rolled"), json!({ "done": true, "ms": 0, "edge": null }));
    assert_eq!(p.said(9), "ok  “Surface”");
}

#[test]
fn a_page_that_cannot_be_watched_has_a_moment() {
    let mut p = Pane::open();
    let tag = pressed(&mut p, 2);
    p.answer_tag(tag, done());
    p.answer_eval(json!({ "error": "the page is not ready" }));
    p.changes = true;
    p.pass(149);
    assert!(p.silent());
    p.pass(1);
    assert_eq!(p.said(2), "ok  “Surface”, clicked e3 “Go”");
}
