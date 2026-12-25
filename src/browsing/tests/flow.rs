use super::*;

// --- Steps of a flow ---

fn sought(names: &[&str], to: Option<&str>) -> serde_json::Value {
    json!({ "found": names.iter().map(|n| traits(n, to)).collect::<Vec<_>>(), "over": false, "near": [], "next": 9 })
}

/// The step of a flow that presses `Send`, as `nyx web flow` asks for it.
fn send_step(to: Option<&str>) -> Command {
    let element = webfit::Element::of(&serde_json::from_value(traits("Send", to)).unwrap()).unwrap();
    let step = webflow::Step { page: Some(URL.into()), element: Some(element), submits: to.map(String::from), ..webflow::Step::new(Does::Click) };
    let order = webflow::Order { step, text: None, files: Vec::new(), looks: false };
    parse_command(&order.words().unwrap()).unwrap()
}

#[test]
fn a_step_of_a_flow_is_done_as_the_step_it_is() {
    let mut p = Pane::open();
    assert_eq!(kept(&mut p), [Does::Open]);
    p.run(2, send_step(None));
    assert!(!p.ran(pagescript::describe(5)), "it is looked for first");
    p.answer_eval(sought(&["Send"], None));
    assert!(p.ran(pagescript::describe(5)));
    p.answer_eval(told("Send", None));
    assert!(p.ran(pagescript::click(5)));
    p.answer_eval(done());
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, clicked e5 “Upload”");
    assert_eq!(kept(&mut p), [Does::Open, Does::Click]);
    assert_eq!(p.log().last().unwrap().0, Verb::Click);
}

#[test]
fn a_step_of_a_flow_leaves_what_is_so_already() {
    let mut p = Pane::open();
    // What it turned it to is kept; not what it left as it was.
    for (was, is, kept) in [(false, true, Some(true)), (true, false, Some(false)), (true, true, None)] {
        p.run(2, Command::Click(5));
        let mut target = told("Send", None);
        target["on"] = json!(was);
        p.answer_eval(target);
        p.answer_eval(json!({ "done": true, "on": is }));
        p.pass(400);
        assert!(p.said(2).starts_with("ok"));
        assert_eq!(p.page.records.back().unwrap().step.on, kept);
    }
    let Command::Flow(mut order) = send_step(None) else { panic!() };
    order.step.on = Some(true);
    for on in [false, true] {
        p.run(3, parse_command(&order.words().unwrap()).unwrap());
        p.answer_eval(sought(&["Send"], None));
        let mut target = told("Send", None);
        target["on"] = json!(on);
        p.answer_eval(target);
        assert_eq!(p.ran(pagescript::click(5)), !on);
        if on {
            assert_eq!(p.said(3), "ok  “Surface”\nnote  e5 “Upload” is on already, so it was not pressed");
        } else {
            p.answer_eval(json!({ "done": true, "on": true }));
            p.pass(400);
        }
        assert_eq!(p.page.records.back().unwrap().step.on, Some(true));
    }
}

#[test]
fn only_a_reply_with_the_page_waits_for_what_typing_asks_for() {
    let mut p = Pane::open();
    let types = |p: &mut Pane, ticket: u64, command: Command| {
        p.run(ticket, command);
        p.answer_eval(field("City", false));
        p.answer_eval(done());
    };
    types(&mut p, 2, Command::Type(3, "Ha".into()));
    p.pass(FRAMES.as_millis() as u64);
    assert_eq!(p.said(2), "ok");
    types(&mut p, 3, and_read(Command::Type(3, "Han".into())));
    p.pass(450);
    assert!(!p.ran(pagescript::snapshot(4)));
    // The page asks after a pause, and its server takes a while.
    let began = p.now;
    p.fetches(&[load(1, began, None)]);
    p.pass(800);
    assert!(!p.ran(pagescript::snapshot(4)));
    p.fetches(&[load(1, began, Some(p.now))]);
    p.pass(400);
    assert!(p.ran(pagescript::snapshot(4)));
}

#[test]
fn what_became_another_thing_is_not_acted_on_at_any_moment() {
    let other = || json!({ "became": "e3 was “Delete” in “Order 4” and is “Delete” in “Order 5” now" });
    let said = "stale-ref  e3 was “Delete” in “Order 4” and is “Delete” in “Order 5” now; read it again";
    for command in [Command::Click(3), Command::Type(3, "x".into()), Command::Press(Key::Space, Some(3))] {
        // As it is asked about, and as it lands.
        let mut p = Pane::open();
        p.run(2, command.clone());
        p.answer_eval(other());
        assert_eq!(p.said(2), said);
        assert!(!p.ran(pagescript::click(3)));
        p.run(3, command);
        p.answer_eval(field("City", false));
        p.answer_eval(other());
        assert_eq!(p.said(3), said);
        assert_eq!(kept(&mut p), [Does::Open]);
    }
}

#[test]
fn what_was_told_holds_until_the_agent_is_given_another() {
    let page = |retold: &[u32]| json!({ "title": "S", "url": URL, "next": 9, "elements": [], "new": [], "tables": 0, "code_blocks": 0, "forms": 0, "retold": retold.iter().map(|id| (id, format!("Order {}", id + 1))).collect::<Vec<_>>(),
        "text": "Order 5 | [e4 Delete]\na\nb\nc\nOrder 6 | [e5 Delete]" });
    let find = || Command::Show(Show::Find("order 6".into()));
    let mut p = Pane::open();
    p.run(2, find());
    p.answer_eval(page(&[4, 5]));
    assert!(p.ran(pagescript::untold(&[4])));
    p.run(3, find());
    p.answer_eval(page(&[5]));
    p.run(4, Command::Read(vec![]));
    p.answer_eval(page(&[4, 5]));
    assert!(p.said(4).starts_with("ok") && !p.out.iter().any(|e| matches!(e, Effect::Eval { script, .. } if script.contains("untold"))));
    assert_eq!(given_in("+ a [e4 x]\n- b [e5 y]\n- [e6: 3] [e7x]", true), HashSet::from([4]));
    assert_eq!(given_in("- b [e5 y]\n[e6: 3] [e7x]", false), HashSet::from([5, 6]));
}

#[test]
fn what_was_typed_was_typed_though_the_page_left() {
    // Whether the page answers or is gone by then.
    for answer in [Ok(done()), Err("the page is gone".to_string())] {
        let mut p = Pane::open();
        p.run(2, Command::Type(3, "Vietnam".into()));
        p.answer_eval(field("Country", false));
        let tag = p.tag_of("fill");
        p.leaves("https://docs.nyx.test/vietnam", false);
        p.out = p.page.evaluated(tag, answer.map(|json| json.to_string()), p.now);
        p.pass(200);
        assert!(p.silent());
        p.arrive("https://docs.nyx.test/vietnam", "Vietnam");
        assert!(p.said(2).starts_with("ok"));
        assert!(p.page.records.back().is_some_and(|r| r.step.does == Does::Type && !r.cut));
    }
    // One that stayed and could not say so may lack it.
    let mut p = Pane::open();
    p.run(2, Command::Type(3, "Vietnam".into()));
    p.answer_eval(field("Country", false));
    let tag = p.tag_of("fill");
    p.out = p.page.evaluated(tag, Err("no answer".into()), p.now);
    p.pass(1000);
    assert_eq!(p.said(2), "error  no answer");
}

#[test]
fn what_changed_tells_what_a_button_is_for_now() {
    let page = |question: &str, retold: &[(u32, &str)]| json!({ "title": "S", "url": URL, "next": 9, "elements": [], "new": [], "tables": 0, "code_blocks": 0, "forms": 0, "retold": retold,
        "text": format!("{question}\n\n[e2 Next]\n\nOne\n\nTwo\n\nThree") });
    let untold = |p: &Pane| p.out.iter().any(|e| matches!(e, Effect::Eval { script, .. } if script.contains("untold")));
    let mut p = Pane::open();
    p.run(2, Command::Read(vec![]));
    p.answer_eval(page("Question 1 of 9", &[]));
    // Told by the lines that changed, also when there are none any more.
    for (ticket, retold) in [(3, "Question 2 of 9"), (4, "Question 2 of 9"), (5, "Written otherwise")] {
        p.run(ticket, Command::Show(Show::Changes(None)));
        p.answer_eval(page("Question 2 of 9", &[(2, retold)]));
        assert!(!untold(&p), "{:?}", p.out);
    }
    // Words that were found are not the page around them.
    p.run(6, Command::Show(Show::Find("three".into())));
    p.answer_eval(json!({ "title": "S", "url": URL, "next": 9, "elements": [], "new": [], "tables": 0, "code_blocks": 0, "forms": 0, "retold": [(2, "Question 3 of 9")],
        "text": "Question 3 of 9\n\n[e2 Next]\n\na\n\nb\n\nc\n\nd\n\ne\n\nThree" }));
    assert!(untold(&p));
}

#[test]
fn a_file_whose_text_is_not_there_says_how_it_is_read() {
    let mut p = Pane::open();
    p.run(2, Command::Read(vec![]));
    p.answer_eval(json!({ "title": "", "url": URL, "next": 4, "elements": [], "new": [], "tables": 0, "code_blocks": 0, "forms": 0, "text": "", "pdf": true }));
    assert!(p.said(2).contains("note  this is a PDF file") && p.said(2).contains("read --ocr"), "{:?}", p.out);
}

#[test]
fn a_step_of_a_flow_does_nothing_when_what_it_means_is_not_there() {
    for (names, why) in [(&[][..], "there is no button “Send”"), (&["Send", "Send"], "2 fit button “Send”")] {
        let mut p = Pane::open();
        p.run(2, send_step(None));
        for _ in 0..40 {
            if p.page.job.is_none() {
                break;
            }
            if p.out.iter().any(|e| matches!(e, Effect::Eval { script, .. } if script.contains("__nyx.seek"))) {
                p.answer_eval(sought(names, None));
            }
            assert!(!p.ran(pagescript::click(5)));
            p.pass(150);
        }
        let said = p.said(2);
        assert!(said.starts_with(NOTHING) && said.contains(why), "{said}");
        assert_eq!(kept(&mut p), [Does::Open]);
    }
    // Another page: it is not even looked for.
    let mut p = Pane::open();
    p.state("https://docs.nyx.test/other", "Other", false);
    p.run(2, send_step(None));
    assert!(!p.out.iter().any(|e| matches!(e, Effect::Eval { .. })));
    p.pass(3100);
    assert!(p.said(2).contains("docs.nyx.test/other, and this step is for docs.nyx.test/surface"), "{:?}", p.out);
}

#[test]
fn what_changed_since_it_was_found_is_not_pressed() {
    let shop = Some("https://docs.nyx.test");
    for (then, why) in [
        (told("Delete", shop), "there is no button “Send”"),
        (told("Send", Some("https://evil.example")), "goes to https://evil.example (post) now"),
        (told("Send", None), ""),
        (form("https://docs.nyx.test/send"), "no longer what it was"),
    ] {
        let mut p = Pane::open();
        p.run(2, send_step(shop));
        p.answer_eval(sought(&["Send"], shop));
        p.answer_eval(then);
        assert!(!p.ran(pagescript::click(5)) && p.prompt().is_none());
        assert!(p.said(2).starts_with(NOTHING) && p.said(2).contains(why), "{:?}", p.out);
    }
    // Also while the person looked at the question.
    let mut p = Pane::open();
    p.run(2, send_step(shop));
    p.answer_eval(sought(&["Send"], shop));
    p.answer_eval(told("Send", shop));
    assert!(p.said(2).starts_with("needs-permission p1"), "{:?}", p.out);
    p.run(3, Command::Wait(Some(1)));
    p.answer(Answer::Once);
    // The script compares the form with what the person saw, as ever.
    p.answer_eval(json!({ "error": "what the form sends has changed, so it was not pressed" }));
    assert_eq!(p.said(3), "error  what the form sends has changed, so it was not pressed");
    assert_eq!(kept(&mut p), [Does::Open]);
}

#[test]
fn taking_over_ends_the_step_of_a_flow_that_is_looked_for() {
    let mut p = Pane::open();
    p.run(2, send_step(None));
    let tag = p.tag_of("seek");
    p.take_over();
    assert!(p.said(2).starts_with("paused  "), "{:?}", p.out);
    p.answer_tag(tag, sought(&["Send"], None));
    assert!(!p.ran(pagescript::describe(5)) && p.page.job.is_none());
    // What is asked meanwhile stays the person's.
    p.run(3, Command::Recorded(None, None));
    assert!(p.said(3).starts_with("paused  "));
    p.hand_back();
    assert!(p.page.handled);
}

#[test]
fn a_step_that_asked_to_save_a_file_keeps_no_wait_that_was_not_met() {
    let mut p = Pane::open();
    p.run(2, parse_command(&words(&["click", "e5", "--until-text", "Done"])).unwrap());
    p.answer_eval(told("Send", None));
    p.answer_eval(done());
    p.out = p.page.download(7, "a.pdf", HOST, false, p.now, p.now).unwrap();
    assert!(p.said(2).starts_with("needs-permission p1  download"), "{:?}", p.out);
    p.run(3, Command::Wait(Some(1)));
    p.answer(Answer::Once);
    let last = p.page.records.back().unwrap();
    assert_eq!((last.step.does, last.step.until.is_none(), last.cut), (Does::Click, true, true));
}

#[test]
fn what_was_typed_stays_out_of_a_flow_though_no_step_tells_of_it() {
    let mut p = Pane::open();
    p.run(2, Command::Type(3, "Hanoi".into()));
    p.answer_eval(field("City", false));
    p.answer_eval(json!({ "error": "e3 is read-only" }));
    assert!(p.said(2).starts_with("error"), "{:?}", p.out);
    assert_eq!(kept(&mut p), [Does::Open]);
    p.run(3, send_step(None));
    p.answer_eval(sought(&["Send"], None));
    let mut there = told("Send", None);
    there["seen"]["heading"] = "HANOI".into();
    p.answer_eval(there);
    p.answer_eval(done());
    p.pass(400);
    p.run(4, Command::Recorded(None, None));
    assert!(p.said(4).starts_with("ok\n") && !p.said(4).contains("HANOI"), "{}", p.said(4));
}

#[test]
fn what_was_seen_before_the_page_was_the_agents_is_not_kept() {
    let mut p = Pane::open();
    p.page.leave("gone", p.now);
    assert!(p.page.records.is_empty());
}

/// The step of a flow that presses Return where the page has the focus.
fn press_step() -> Command {
    let step = webflow::Step { page: Some(URL.into()), key: Some("Return".into()), ..webflow::Step::new(Does::Press) };
    parse_command(&webflow::Order { step, text: None, files: Vec::new(), looks: false }.words().unwrap()).unwrap()
}

#[test]
fn a_key_for_the_page_is_not_pressed_in_an_element_that_has_the_focus() {
    for mut p in [Pane::open(), in_chrome()] {
        p.run(2, press_step());
        let mut there = form("https://docs.nyx.test/pay");
        there["id"] = 5.into();
        p.answer_eval(there);
        assert!(p.said(2).starts_with(NOTHING) && p.said(2).contains("“Send report”"), "{:?}", p.out);
        assert!(p.prompt().is_none());
    }
    // The page itself has it, as when this was saved.
    let mut p = Pane::open();
    p.run(2, press_step());
    p.answer_eval(json!({ "kind": "other", "name": "", "href": null, "password": false, "submit": null }));
    assert!(!p.out.iter().any(|e| matches!(e, Effect::Reply { text, .. } if text.starts_with(NOTHING))), "{:?}", p.out);
}

#[test]
fn a_long_timeout_does_not_make_a_step_impossible_to_save() {
    let mut p = Pane::open();
    p.command(2, parse_command(&words(&["click", "e5", "--until-text", "Done"])).unwrap(), Some(Duration::from_secs(900)));
    let mut step = p.page.job.as_ref().unwrap().record.as_ref().unwrap().step.clone();
    step.element = Some(webfit::Element::of(&serde_json::from_value(traits("Send", None)).unwrap()).unwrap());
    assert_eq!(step.check(None), Ok(()));
}
