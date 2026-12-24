use super::*;

/// A download the page wants by itself is asked about; then `list` runs.
fn with_an_older_prompt(list: &[&str]) -> String {
    let mut p = Pane::open();
    p.sends_file(9);
    assert!(p.prompt().is_some());
    batch(&mut p, list)
}

#[test]
fn a_step_met_by_an_older_prompt_is_not_taken_for_done() {
    let said = with_an_older_prompt(&["click e3", "read"]);
    assert!(said.starts_with("needs-permission p1  download"), "{said}");
    assert!(said.contains("\nstep 1  click e3: not run\nstep 2  read: not run\n") && said.contains("nyx web batch \"wait p1\" and those steps"), "{said}");
    let said = with_an_older_prompt(&["click e3"]);
    assert!(said.contains("step 1  click e3: not run") && said.contains("and those steps"), "{said}");
    // The step itself is asked about.
    let mut p = Pane::open();
    let said = batch(&mut p, &["click e5", "read"]);
    assert!(said.contains("step 1  click e5: needs-permission\n") && !said.contains(NOT_DONE), "{said}");
    // A dialog that was there before.
    let mut p = Pane::open();
    p.out = p.page.dialog(Some("Sure?"), p.now);
    let said = batch(&mut p, &["click e3"]);
    assert!(said.contains("Sure?") && undone(&said), "{said}");
    // The page asks while a step waits: what it waited for never came.
    let mut p = Pane::open();
    p.run(2, parse_command(&["wait".into(), "--text".into(), "Done".into()]).unwrap());
    p.pass(200);
    p.out = p.page.blocked("https://evil.example/".into(), p.now);
    assert!(p.said(2).starts_with("needs-permission p1  open evil.example\n") && undone(&p.said(2)), "{}", p.said(2));
}

/// Runs a batch in `p` as the command line does, one step after the other,
/// in a page whose e5 submits a form and whose e6 leads to another site.
fn batch(p: &mut Pane, list: &[&str]) -> String {
    let steps: Vec<_> = list
        .iter()
        .map(|line| {
            let words = crate::webbatch::split(line).unwrap();
            crate::webbatch::Step::new(&words, words.clone(), None).unwrap()
        })
        .collect();
    let mut ticket = 100;
    crate::webbatch::run(&steps, None, |step, timeout| {
        ticket += 1;
        p.command(ticket, parse_command(&step.words).unwrap(), timeout);
        for _ in 0..20 {
            if let Some(said) = p.replies(ticket).pop() {
                return Ok(said);
            }
            let asked = p.out.iter().rev().find_map(|e| match e {
                Effect::Eval { tag, script, .. } if ["describe(", "fill(", "click(", "snapshot("].iter().any(|f| script.contains(&format!("__nyx.{f}"))) => Some((*tag, script.clone())),
                _ => None,
            });
            match asked {
                Some((tag, script)) if script.contains("describe(5)") => p.answer_tag(tag, form("https://docs.nyx.test/report")),
                Some((tag, script)) if script.contains("describe(6)") => p.answer_tag(tag, link("Pay", "https://pay.example/")),
                Some((tag, script)) if script.contains("describe(9)") => p.answer_tag(tag, json!({ "stale": true })),
                Some((tag, script)) if script.contains("describe(") => p.answer_tag(tag, field("City", false)),
                Some((tag, script)) if script.contains("snapshot(") => p.answer_tag(tag, holding("[e2 field City: Hà Nội]\n3 results")),
                Some((tag, _)) => p.answer_tag(tag, done()),
                None => p.pass(400),
            }
        }
        panic!("no reply to {step:?}")
    })
    .unwrap()
}

#[test]
fn a_batch_stops_at_each_prompt_in_webkit_and_runs_through_in_chrome() {
    let list = ["type e2 \"Hà Nội\"", "click e5", "click e6 --find \"3 results\"", "read --changes"];
    let mut p = Pane::open();
    let said = batch(&mut p, &list);
    assert!(said.starts_with("needs-permission p1  submit form\nstep 1  type e2 …: ok\nstep 2  click e5: needs-permission\nstep 3  "), "{said}");
    assert!(said.contains("\nstep 4  read --changes: not run\nnote  the steps not run never run by themselves"));
    // Nothing of the rest is in the page's line, whatever the answer.
    assert!(p.page.queue.is_empty() && p.page.job.is_none());
    p.answer(Answer::Once);
    p.answer_eval(done());
    p.pass(400);
    assert!(p.page.job.is_none() && !p.out.iter().any(|e| matches!(e, Effect::Eval { script, .. } if script.contains("(6"))));
    // The rest is sent, and has a prompt of its own.
    let said = batch(&mut p, &["wait p1", list[2], list[3]]);
    assert!(said.starts_with("needs-permission p2  open pay.example\nstep 1  wait p1: ok  “Surface”, clicked e5 “Send report”\nstep 2  "), "{said}");
    p.answer(Answer::Deny);
    let said = batch(&mut p, &["wait p2", list[3]]);
    assert!(said.starts_with("denied  ") && said.ends_with("step 2  read --changes: not run"), "{said}");

    let mut p = in_chrome();
    let said = batch(&mut p, &list);
    assert!(said.starts_with("ok  "), "{said}");
    assert_eq!(said.matches("\nstep ").count(), 4);
    assert!(said.contains("1 match for “3 results”\n[e2 field City: Hà Nội]\n3 results\nstep 4"), "{said}");
    assert!(p.prompt().is_none() && !said.contains("not run"));
}

#[test]
fn a_batch_ends_with_a_reference_that_left_or_a_take_over() {
    for mut p in [Pane::open(), in_chrome()] {
        let said = batch(&mut p, &["type e2 x", "click e9", "type e3 y"]);
        assert!(said.starts_with("stale-ref  e9 has left the page; read it again\n") && said.ends_with("step 3  type e3 …: not run"), "{said}");
        p.take_over();
        let said = batch(&mut p, &["type e2 x", "read"]);
        assert!(said.starts_with("paused  ") && said.ends_with("step 2  read: not run"), "{said}");
    }
}

#[test]
fn a_key_is_shown_then_lands_like_a_click() {
    let mut p = Pane::open();
    p.run(2, Command::Press(Key::Down, Some(3)));
    assert!(p.ran(pagescript::describe_key(Some(3), Key::Down, 4)));
    p.answer_eval(gets_key(Some(3), 4, field("City", false)));
    // It is marked and lands at once.
    assert!(p.ran(pagescript::mark(&[3], "Press Down in e3", 800)));
    assert_eq!(p.log()[1], (Verb::Press, "Down in e3 “City”", "now"));
    assert_eq!(p.page.view().now, "press Down in e3");
    let at = p.out.iter().position(|e| matches!(e, Effect::Eval { script, gesture: true, .. } if *script == pagescript::press(Some(3), Key::Down, false)));
    assert!(at.is_some_and(|at| at > 0 && p.out[at - 1] == Effect::Acts), "{:?}", p.out);
    p.answer_eval(json!({ "done": true, "focus": { "id": 7, "name": "Paris" }, "next": 8 }));
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, pressed Down in e3 “City”, the focus is on e7 “Paris”");
    assert_eq!(p.page.view().last, "pressed Down in e3");
    // What left the page, before and after it was shown.
    p.run(3, Command::Press(Key::Tab, Some(3)));
    p.answer_eval(json!({ "stale": true }));
    assert_eq!(p.said(3), "stale-ref  e3 has left the page; read it again");
    p.run(4, Command::Press(Key::Tab, Some(3)));
    p.answer_eval(gets_key(Some(3), 4, field("City", false)));
    p.answer_eval(json!({ "stale": true }));
    assert_eq!(p.said(4), "stale-ref  e3 has left the page; read it again");
}

#[test]
fn a_key_goes_to_what_has_the_focus() {
    let mut p = Pane::open();
    p.run(2, Command::Press(Key::Backspace, None));
    assert!(p.ran(pagescript::describe_key(None, Key::Backspace, 4)));
    // It had no number yet.
    p.answer_eval(gets_key(Some(4), 5, field("City", false)));
    assert!(p.ran(pagescript::press(Some(4), Key::Backspace, false)));
    p.answer_eval(done());
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, pressed Backspace in e4 “City”");
    // Nothing has it: the page itself.
    p.run(3, Command::Press(Key::PageDown, None));
    assert!(p.ran(pagescript::describe_key(None, Key::PageDown, 5)));
    p.answer_eval(gets_key(None, 5, json!({ "kind": "other", "name": "", "href": null, "password": false, "submit": null })));
    assert!(p.ran(pagescript::mark(&[], "Press PageDown", 800)));
    assert_eq!(p.log().last(), Some(&(Verb::Press, "PageDown", "now")));
    assert!(p.ran(pagescript::press(None, Key::PageDown, false)));
    // A number given while the person took over is used up too.
    p.answer_eval(done());
    p.pass(400);
    p.run(4, Command::Press(Key::Tab, None));
    let tag = p.tag_of("describeKey");
    p.take_over();
    assert_eq!(p.said(4), "paused  the person took over, Tab was not pressed");
    p.answer_tag(tag, gets_key(Some(9), 10, field("City", false)));
    assert!(p.silent());
    assert_eq!(p.page.next, 10);
}

#[test]
fn return_in_a_field_asks_before_it_sends_the_form() {
    let mut p = Pane::open();
    let asks = |p: &mut Pane, ticket| {
        p.run(ticket, Command::Press(Key::Return, Some(5)));
        // Also when the field is a password's: one question is enough.
        let mut page = gets_key(Some(5), 6, form("https://docs.nyx.test/report"));
        page["password"] = json!(true);
        p.answer_eval(page);
        assert!(p.out.contains(&Effect::Acts) && !p.ran(pagescript::press(Some(5), Key::Return, true)));
    };
    asks(&mut p, 2);
    assert_eq!(p.said(2), "needs-permission p1  submit form");
    assert!(matches!(p.prompt().map(|p| &p.ask), Some(Ask::Submit { id: 5, key: Some(Key::Return), .. })));
    assert_eq!(p.log()[1], (Verb::Ask, "press Return in e5 “Send report”", "waiting for you"));
    assert_eq!(p.page.view().now, "press Return in e5, if you allow it");
    p.pass(600_000);
    assert!(p.out.is_empty());
    p.run(3, Command::Wait(Some(1)));
    p.answer(Answer::Always);
    assert!(p.out.is_empty());
    p.answer(Answer::Once);
    assert!(p.out.contains(&Effect::Form(Some("https://docs.nyx.test/report".into()))));
    assert!(p.ran(pagescript::press(Some(5), Key::Return, true)) && p.out.contains(&Effect::Acts));
    p.answer_eval(done());
    p.arrive("https://docs.nyx.test/report", "Thank you");
    assert_eq!(p.said(3), "ok  “Thank you”, pressed Return in e5 “Send report”");
    // Refused, and nothing is pressed.
    asks(&mut p, 4);
    p.run(5, Command::Wait(Some(2)));
    p.answer(Answer::Deny);
    assert_eq!(p.said(5), DENIED);
    assert!(!p.out.iter().any(|e| matches!(e, Effect::Form(Some(_)))) && !p.ran(pagescript::press(Some(5), Key::Return, true)));
}

#[test]
fn any_key_in_a_password_field_asks_first() {
    let mut p = Pane::open();
    for (i, key) in Key::ALL.into_iter().enumerate() {
        let (ticket, prompt) = (10 + 2 * i as u64, 1 + i as u32);
        p.run(ticket, Command::Press(key, Some(7)));
        p.answer_eval(gets_key(Some(7), 8, field("Password", true)));
        assert_eq!(p.said(ticket), format!("needs-permission p{prompt}  press {} in a password field", key.name()));
        assert!(!p.out.contains(&Effect::Acts));
        p.run(ticket + 1, Command::Wait(Some(prompt)));
        p.answer(Answer::Once);
        assert!(p.ran(pagescript::press(Some(7), key, true)));
        p.answer_eval(done());
        p.pass(400);
        assert!(p.said(ticket + 1).starts_with("ok"));
    }
}

#[test]
fn a_key_that_follows_a_link_asks_for_its_site() {
    let mut p = Pane::open();
    p.run(2, Command::Press(Key::Return, Some(21)));
    p.answer_eval(gets_key(Some(21), 22, link("Adapter list", "https://gpu-notes.example/adapters")));
    assert_eq!(p.said(2), "needs-permission p1  open gpu-notes.example");
    assert!(matches!(p.prompt().map(|p| &p.ask), Some(Ask::Site { link: Some((21, _)), .. })));
    p.answer(Answer::Deny);
    // Its own site: shown where it leads, as for a click. A script that
    // goes elsewhere is asked about too.
    p.run(3, Command::Press(Key::Return, Some(3)));
    p.answer_eval(gets_key(Some(3), 22, link("Modes", URL)));
    assert_eq!(p.page.view().status, URL);
    p.pass(800);
    p.out = p.page.blocked("https://other.example/".into(), p.now);
    assert_eq!(p.said(3), "needs-permission p2  open other.example");
    assert!(matches!(p.prompt().map(|p| &p.ask), Some(Ask::Site { link: Some((3, _)), .. })));
}

#[test]
fn a_file_a_key_leads_to_is_asked_about() {
    let mut p = Pane::open();
    p.run(2, Command::Press(Key::Return, Some(3)));
    p.answer_eval(gets_key(Some(3), 4, link("Report", URL)));
    p.pass(800);
    p.sends_file(5);
    assert_eq!(p.said(2), "needs-permission p1  download “report.pdf” from files.test");
}

#[test]
fn whoever_ends_it_a_step_under_way_is_stopped() {
    let ends: [fn(&mut Pane); 2] = [Pane::take_over, |p| p.out = p.page.leave("the agent ended", p.now)];
    for end in ends {
        let mut p = Pane::open();
        p.run(2, Command::Click(3));
        end(&mut p);
        assert!(!p.out.contains(&Effect::Halt), "it has not begun");
        let mut p = Pane::open();
        p.run(2, Command::Click(3));
        p.answer_eval(link("Modes", URL));
        end(&mut p);
        assert!(p.out.contains(&Effect::Halt) && p.ran(pagescript::halt()), "{:?}", p.out);
    }
    // Nor is it said to be done.
    let mut p = Pane::open();
    p.run(2, Command::Click(3));
    p.answer_eval(link("Modes", URL));
    p.take_over();
    assert_eq!(p.log().iter().rev().find(|l| l.0 == Verb::Click).unwrap().2, UNSURE);
}

#[test]
fn a_take_over_drops_a_key_that_has_not_landed() {
    let mut p = Pane::open();
    p.run(2, Command::Press(Key::Space, Some(3)));
    let look = p.tag_of("describeKey");
    p.take_over();
    assert_eq!(p.said(2), "paused  the person took over, Space was not pressed");
    p.answer_tag(look, gets_key(Some(3), 4, field("City", false)));
    p.pass(1000);
    assert!(!p.ran(pagescript::press(Some(3), Key::Space, false)));
    // One that landed is told as landed.
    let mut p = Pane::open();
    p.run(2, Command::Press(Key::Space, Some(3)));
    p.answer_eval(gets_key(Some(3), 4, field("City", false)));
    p.take_over();
    assert_eq!(p.said(2), "paused  the person took over, Space may or may not have been pressed; read the page");
    p.run(3, Command::Press(Key::Space, None));
    assert_eq!(p.said(3), "paused  the person has the page");
    p.hand_back();
    p.answer_eval(changes(&[], None));
    // The person's own page gets none, and a dialog holds the rest.
    let mut p = comes_for(URL);
    p.out = p.page.failed(URL.into(), Failure::Offline, p.now);
    p.run(4, Command::Press(Key::Return, None));
    assert!(p.said(4).starts_with("offline") && !p.out.iter().any(|e| matches!(e, Effect::Eval { .. })));
    let mut p = Pane::open();
    p.out = p.page.dialog(Some("Sure?"), p.now);
    p.run(5, Command::Press(Key::Return, None));
    assert!(p.said(5).starts_with("error  the page shows a dialog") && !p.out.iter().any(|e| matches!(e, Effect::Eval { .. })));
}
