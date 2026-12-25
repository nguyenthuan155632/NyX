use super::*;

#[test]
fn what_reads_scrolls_and_points_is_parsed() {
    let parse = |list: &[&str]| parse_command(&words(list));
    let reads = |command: Command| Ok(Command::AndRead(Box::new(command)));
    assert_eq!(parse(&["click", "e3", "--read"]), reads(Command::Click(3)));
    assert_eq!(parse(&["click", "--read", "e3"]), reads(Command::Click(3)));
    assert_eq!(parse(&["back", "--read", "--read"]), reads(Command::Back));
    assert_eq!(parse(&["open", "docs.rs", "--read"]), reads(Command::Open("docs.rs".into())));
    assert_eq!(parse(&["type", "e4", "x", "--read"]), reads(Command::Type(4, "x".into())));
    // What is typed is text.
    assert_eq!(parse(&["type", "e4", "--read"]), Ok(Command::Type(4, "--read".into())));
    assert_eq!(parse(&["type", "e4", "--read", "--read"]), reads(Command::Type(4, "--read".into())));
    assert_eq!(parse(&["type", "--read", "e4", "--read"]), reads(Command::Type(4, "--read".into())));
    for bad in [&["read", "--read"][..], &["status", "--read"], &["wait", "--read"], &["shot", "/tmp/a.png", "--read"], &["click", "--read"]] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
    for (list, way, screens, id) in [
        (&["scroll"][..], Way::Down, 1, None),
        (&["scroll", "up", "3", "e7"], Way::Up, 3, Some(7)),
        (&["scroll", "2"], Way::Down, 2, None),
        (&["scroll", "e7"], Way::Down, 1, Some(7)),
        (&["scroll", "bottom", "e7"], Way::Bottom, 1, Some(7)),
    ] {
        assert_eq!(parse(list), Ok(Command::Scroll(way, screens, id)), "{list:?}");
    }
    for bad in [&["scroll", "left"][..], &["scroll", "0"], &["scroll", "101"], &["scroll", "99999999999"], &["scroll", "top", "2"], &["scroll", "e7", "2"], &["scroll", "-1"], &["scroll", "2", "e7", "e8"]] {
        assert!(parse(bad).unwrap_err().starts_with("scroll "), "{bad:?}");
    }
    assert_eq!(parse(&["click", "--at", "300,200.5"]), Ok(Command::ClickAt(300.0, 200.5)));
    assert_eq!(parse(&["click", "--at=0,0", "--read"]), reads(Command::ClickAt(0.0, 0.0)));
    for bad in ["", "300", "300,", "-1,2", "1,2,3", "1e3,2", "inf,2", "300, 200", "e4", "."] {
        assert!(parse(&["click", "--at", bad]).unwrap_err().starts_with("--at takes"), "{bad}");
    }
    assert!(parse(&["click", "e4", "--at", "1,2"]).is_err() && parse(&["click", "--at"]).is_err());
    for list in [&["shot", "--marks", "/a.png"], &["shot", "/a.png", "--marks"]] {
        assert_eq!(parse(list), Ok(Command::Picture("/a.png".into(), Order { of: Of::View, marks: true })));
    }
    assert!(parse(&["shot", "--marks"]).is_err() && parse(&["shot", "--marks", "a.png"]).is_err());
}

#[test]
fn a_step_can_be_told_with_the_page_after_it() {
    let mut p = Pane::open();
    p.run(2, and_read(Command::Click(3)));
    p.answer_eval(json!({ "kind": "button", "name": "Fold", "href": null, "password": false, "submit": null }));
    // Another command waits until the page was read for the first.
    let out = std::mem::take(&mut p.out);
    p.run(3, Command::Read(vec![]));
    p.out = out;
    p.answer_eval(done());
    p.pass(400);
    assert!(p.ran(pagescript::snapshot(4)) && p.silent());
    p.answer_eval(snapshot(4, 6, "Surface"));
    assert_eq!(p.said(2), "ok  “Surface”, clicked e3 “Fold”, 1 table, 1 code block, text 1\nModes\n[e2 Link 2]");
    assert!(p.replies(3).is_empty());
    let log = p.log();
    assert_eq!(log[1..3], [(Verb::Click, "e3 “Fold”", "ok"), (Verb::Read, "the page, 2 references", "ok")]);
    p.answer_eval(snapshot(6, 6, "Surface"));
    assert_eq!(p.said(3), "ok  1 table, 1 code block, text 1\nModes\n[e2 Link 2]");
    // Typing says nothing of its own; the rest of a long page is there.
    p.run(4, and_read(Command::Type(3, "x".into())));
    p.answer_eval(field("City", false));
    p.answer_eval(done());
    p.pass(700);
    p.answer_eval(long(1450));
    let said = p.said(4);
    assert!(said.starts_with("ok  ") && said.ends_with("\nnote  part 1 of 3; nyx web read --part 2 reads on"), "{said:.80}");
    p.run(5, Command::Part(2));
    assert!(p.replies(5).is_empty());
}

#[test]
fn an_open_told_with_its_page_lists_nothing_twice() {
    let mut p = Pane::new(&shared());
    p.run(1, and_read(Command::Open(URL.into())));
    p.arrive(URL, "Surface");
    p.answer_eval(snapshot(1, 4, "Surface"));
    assert!(p.silent());
    p.answer_eval(snapshot(4, 4, "Surface"));
    assert_eq!(p.said(1), "ok  “Surface”, 3 references, 1 table, 1 code block, text 1\nModes\n[e2 Link 2]");
    assert_eq!(with_page("ok  “A”, 3 references\ne1  link  A", "ok  3 references\nA"), "ok  “A”, 3 references\nA");
    assert_eq!(with_page("ok  “A”, 3 references\ne1  link  A", "ok  3 references, text 3\nA"), "ok  “A”, 3 references, text 3\nA");
    assert_eq!(with_page("ok", "ok  1 table\nA"), "ok  1 table\nA");
    assert_eq!(with_page("ok", "ok  1 table, text 3\nA"), "ok  1 table, text 3\nA");
    assert_eq!(with_page("ok  “A”", "ok  2 changes since text 3, now text 4\n+ A"), "ok  “A”, 2 changes since text 3, now text 4\n+ A");
    assert_eq!(with_page("ok  “A”\nnote  at the bottom", "ok  1 table\nA"), "ok  “A”, 1 table\nA\nnote  at the bottom");
}

#[test]
fn a_step_that_does_not_end_well_reads_nothing() {
    // It asks first: the wait gives the result alone.
    let mut p = Pane::open();
    p.run(2, and_read(Command::Click(3)));
    p.answer_eval(form("https://docs.nyx.test/report"));
    assert_eq!(p.said(2), "needs-permission p1  submit form");
    p.run(3, Command::Wait(Some(1)));
    p.answer(Answer::Once);
    p.answer_eval(done());
    p.pass(400);
    assert_eq!(p.said(3), "ok  “Surface”, clicked e3 “Send report”");
    // Its element is gone.
    p.run(4, and_read(Command::Click(3)));
    p.answer_eval(json!({ "stale": true }));
    assert_eq!(p.said(4), "stale-ref  e3 has left the page; read it again");
    // The person took over before and after it was done.
    p.run(5, and_read(Command::Click(3)));
    p.take_over();
    assert_eq!(p.said(5), "paused  the person took over, e3 was not pressed");
    p.run(6, and_read(Command::Click(3)));
    assert_eq!(p.said(6), "paused  the person has the page");
    let mut p = Pane::open();
    p.run(2, and_read(Command::Press(Key::Down, None)));
    p.answer_eval(gets_key(None, 4, field("", false)));
    p.answer_eval(done());
    p.pass(400);
    p.take_over();
    assert_eq!(p.said(2), "paused  the person took over, the page was not read\nnote  the step before that was done: ok  “Surface”");
    // The page cannot be read: the step was done all the same.
    let mut p = Pane::open();
    p.run(2, and_read(Command::Press(Key::Down, None)));
    p.answer_eval(gets_key(None, 4, field("", false)));
    p.answer_eval(done());
    p.pass(400);
    p.answer_eval(json!({ "error": "the page is not ready" }));
    assert_eq!(p.said(2), "ok  “Surface”\nnote  the page was not read: error  the page is not ready");
}

#[test]
fn a_scroll_is_told_once_it_stands() {
    let mut p = Pane::open();
    p.run(2, Command::Scroll(Way::Down, 2, None));
    // It counts as a key pressed in the page.
    let at = p.out.iter().position(|e| matches!(e, Effect::Eval { script, gesture: false, .. } if *script == pagescript::roll(None, Way::Down, 2)));
    assert!(at.is_some_and(|at| p.out[at - 1] == Effect::Acts), "{:?}", p.out);
    assert_eq!(p.log()[1], (Verb::Scroll, "down, 2 screens", "now"));
    p.answer_eval(json!({ "done": true, "ms": 300, "edge": null }));
    p.pass(299);
    assert!(p.silent() && !p.ran(pagescript::rolled()) && p.page.watching.is_none());
    // It stands, and is to come to rest.
    p.pass(1);
    assert!(p.page.watching.is_some() && !p.ran(pagescript::rolled()));
    p.pass(150);
    assert!(p.ran(pagescript::rolled()));
    p.answer_eval(json!({ "done": true, "ms": 0, "edge": "bottom" }));
    assert_eq!(p.said(2), "ok  “Surface”\nnote  at the bottom");
    assert_eq!(p.page.view().last, "scrolled down, 2 screens");
    // There already; and on the way.
    for (ticket, edge, note) in [(3, json!("top"), "\nnote  at the top"), (4, json!("all"), "\nnote  nothing to scroll: all of it is in view"), (5, json!(null), "")] {
        p.run(ticket, Command::Scroll(Way::Up, 1, Some(3)));
        assert!(p.ran(pagescript::mark(&[3], "Scroll up", 800)));
        p.answer_eval(json!({ "done": true, "ms": 0, "edge": edge }));
        if edge == json!("all") {
            p.pass(150);
            p.answer_eval(json!({ "done": true, "ms": 0, "edge": edge }));
        }
        assert_eq!(p.said(ticket), format!("ok  “Surface”{note}"));
    }
    p.run(6, Command::Scroll(Way::Up, 1, Some(3)));
    p.answer_eval(json!({ "stale": true }));
    assert_eq!(p.said(6), "stale-ref  e3 has left the page; read it again");
    // The person takes a page that stands.
    p.run(7, Command::Scroll(Way::Down, 9, None));
    p.answer_eval(json!({ "done": true, "ms": 700, "edge": null }));
    p.take_over();
    assert!(p.ran(pagescript::stay()));
    assert_eq!(p.said(7), "paused  the person took over, the page was being scrolled");
    p.run(8, Command::Scroll(Way::Down, 1, None));
    assert_eq!(p.said(8), "paused  the person has the page");
}

#[test]
fn a_scroll_waits_for_what_the_page_adds() {
    let stands = |command: Command| {
        let mut p = Pane::open();
        p.changes = true;
        p.run(2, command);
        p.answer_eval(json!({ "done": true, "ms": 300, "edge": null }));
        p.pass(300);
        p
    };
    let bottom = || Command::Scroll(Way::Bottom, 1, None);
    // It adds something for a while, and has grown then.
    let mut p = stands(bottom());
    p.pass(900);
    assert!(p.silent() && !p.ran(pagescript::rolled()));
    p.changes = false;
    p.pass(150);
    assert!(p.ran(pagescript::rolled()));
    p.answer_eval(json!({ "done": true, "ms": 0, "edge": null }));
    assert_eq!(p.said(2), "ok  “Surface”");
    // It never stops; what is read after it does not take the note.
    let mut p = stands(Command::AndRead(Box::new(bottom())));
    p.pass(2999);
    assert!(p.silent() && !p.ran(pagescript::rolled()));
    p.pass(1);
    p.changed_ago(Some(40));
    assert!(p.ran(pagescript::rolled()));
    let tag = p.tag_of("rolled");
    p.answer_tag(tag, json!({ "done": true, "ms": 0, "edge": "bottom" }));
    assert!(p.silent());
    p.answer_eval(snapshot(1, 4, "Surface"));
    assert!(p.said(2).starts_with("ok  “Surface”, 1 table, 1 code block, text 1\n"), "{}", p.said(2));
    assert!(p.said(2).ends_with("\nnote  at the bottom\nnote  not settled after 3.0 s: the page changed 40 ms ago"), "{}", p.said(2));
    // One that cannot be watched has a moment, once.
    let mut p = stands(bottom());
    p.answer_eval(json!({ "error": "the page is not ready" }));
    p.pass(150);
    assert!(p.ran(pagescript::rolled()));
}

#[test]
fn a_click_at_a_point_is_one_on_what_is_there() {
    let mut p = Pane::open();
    p.run(2, Command::ClickAt(300.0, 200.0));
    assert!(p.ran(pagescript::describe_at(300.0, 200.0, 4)));
    p.answer_eval(there(json!({ "kind": "button", "name": "Save", "href": null, "password": false, "submit": null }), None));
    assert!(p.ran(pagescript::mark(&[14], "Click e14", 800)));
    let at = p.out.iter().position(|e| matches!(e, Effect::Eval { script, gesture: true, .. } if *script == pagescript::click_at(14, 300.0, 200.0)));
    assert!(at.is_some_and(|at| p.out[at - 1] == Effect::Acts), "{:?}", p.out);
    assert!(!p.out.contains(&Effect::ActsInside));
    assert_eq!(p.log()[1], (Verb::Click, "e14 “Save”", "now"));
    p.answer_eval(done());
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, clicked e14 “Save”");
    // Nothing with a reference; its number is not told.
    p.run(3, Command::ClickAt(300.0, 200.0));
    assert!(p.ran(pagescript::describe_at(300.0, 200.0, 15)));
    let mut canvas = there(json!({ "kind": "other", "name": "", "href": null, "password": false, "submit": null }), Some("canvas"));
    canvas["inside"] = json!(true);
    p.answer_eval(canvas);
    assert!(p.out.contains(&Effect::ActsInside));
    assert!(p.ran(pagescript::mark(&[14], "Click <canvas> at 300,200", 800)));
    p.answer_eval(done());
    p.pass(400);
    assert_eq!(p.said(3), "ok  “Surface”, clicked <canvas> at 300,200");
    p.run(4, Command::ClickAt(3000.0, 200.0));
    p.answer_eval(json!({ "error": "3000,200 is outside the page as it shows" }));
    assert_eq!(p.said(4), "error  3000,200 is outside the page as it shows");
    p.run(5, Command::ClickAt(3.0, 2.0));
    p.take_over();
    assert_eq!(p.said(5), "paused  the person took over, nothing was pressed at 3,2");
    p.run(6, Command::ClickAt(3.0, 2.0));
    assert_eq!(p.said(6), "paused  the person has the page");
}

#[test]
fn a_click_at_a_point_asks_all_that_one_on_a_reference_does() {
    // The same prompt, mark, log and state, but for the script that lands.
    let run = |command: Command, target: serde_json::Value| {
        let mut p = Pane::open();
        p.run(2, command);
        p.answer_eval(target);
        let asked = (p.said(2), p.prompt().cloned(), p.log().last().map(|l| (l.0, l.1.to_string(), l.2.to_string())));
        let acts = p.out.contains(&Effect::Acts);
        let landed = p.ran(pagescript::click(14)) || p.ran(pagescript::click_at(14, 1.0, 2.0));
        (p, asked, acts, landed)
    };
    for target in [form("https://docs.nyx.test/report"), link("News", "https://other.test/x")] {
        let (_, by_reference, acts, _) = run(Command::Click(14), target.clone());
        let (mut p, by_point, acts_too, landed) = run(Command::ClickAt(1.0, 2.0), there(target.clone(), None));
        assert!(by_point.0.starts_with("needs-permission p1  ") && by_point.1.is_some() && !landed);
        assert_eq!((&by_point, acts_too), (&by_reference, acts));
        p.answer(Answer::Deny);
        assert!(!p.ran(pagescript::click_at(14, 1.0, 2.0)) && p.loads().is_empty());
    }
    // Allowed, only the form that was shown may go.
    let (mut p, ..) = run(Command::ClickAt(1.0, 2.0), there(form("https://docs.nyx.test/report"), None));
    p.answer(Answer::Once);
    assert!(p.ran(pagescript::click_at(14, 1.0, 2.0)));
    assert!(p.out.contains(&Effect::Form(Some("https://docs.nyx.test/report".into()))));
    // Where the click leads by script is asked about as well.
    let (mut p, ..) = {
        let mut p = Pane::open();
        p.run(2, Command::ClickAt(1.0, 2.0));
        p.answer_eval(there(field("", false), Some("canvas")));
        p.answer_eval(done());
        (p, ())
    };
    p.out = p.page.blocked("https://other.test/x".into(), p.now);
    assert_eq!(p.said(2), "needs-permission p1  open other.test");
}
