use super::*;
use crate::pagescript::mouse::{self as script, End, Goal, Held, How, Spot};

fn parse(list: &[&str]) -> Result<Command, String> {
    parse_command(&words(list))
}

fn double() -> How {
    How { double: true, ..How::default() }
}

fn right() -> How {
    How { right: true, ..How::default() }
}

fn with(keys: &[Held]) -> How {
    How { keys: keys.to_vec(), ..How::default() }
}

fn element(id: u32) -> End {
    End { id: Some(id), at: None }
}

/// What `describeDrag` answers for `e5` that goes to `e9`, called so.
fn both(from: &str, to: &str) -> serde_json::Value {
    let of = |id: u32, name: &str| {
        json!({ "id": id, "kind": "other", "name": name, "href": null, "password": false, "submit": null, "what": null, "inside": false,
            "seen": { "ref": id, "kind": "other", "name": name, "sends": null, "others": [], "place": [1, 1] } })
    };
    let mut target = of(5, from);
    (target["to"], target["next"], target["size"]) = (of(9, to), json!(10), json!([1000, 700]));
    target
}

fn drag() -> Command {
    Command::Drag(Spot::Ref(5), Goal::To(Spot::Ref(9)))
}

#[test]
fn what_the_mouse_does_is_parsed() {
    assert_eq!(parse(&["hover", "e14"]), Ok(Command::Hover(Spot::Ref(14))));
    assert_eq!(parse(&["hover", "--at", "300,200"]), Ok(Command::Hover(Spot::At(300.0, 200.0))));
    assert_eq!(parse(&["click", "e3", "--double"]), Ok(Command::ClickAs(Spot::Ref(3), double())));
    assert_eq!(parse(&["click", "--right", "--at", "3,4"]), Ok(Command::ClickAs(Spot::At(3.0, 4.0), right())));
    assert_eq!(parse(&["click", "e3", "--with", "shift,command"]), Ok(Command::ClickAs(Spot::Ref(3), with(&[Held::Shift, Held::Command]))));
    assert_eq!(parse(&["click", "--with=option", "e3"]), Ok(Command::ClickAs(Spot::Ref(3), with(&[Held::Option]))));
    assert_eq!(parse(&["click", "--at", "3,4"]), Ok(Command::ClickAt(3.0, 4.0)));
    assert_eq!(parse(&["drag", "e5", "--to", "e9"]), Ok(drag()));
    assert_eq!(parse(&["drag", "e5", "--to", "3,4"]), Ok(Command::Drag(Spot::Ref(5), Goal::To(Spot::At(3.0, 4.0)))));
    assert_eq!(parse(&["drag", "--at", "3,4", "--by", "-40,0.5"]), Ok(Command::Drag(Spot::At(3.0, 4.0), Goal::By(-40.0, 0.5))));
    assert_eq!(parse(&["drag", "--by=0,-9", "e5"]), Ok(Command::Drag(Spot::Ref(5), Goal::By(0.0, -9.0))));
    // With what goes with any command that acts.
    assert_eq!(parse(&["hover", "e14", "--read"]), Ok(and_read(Command::Hover(Spot::Ref(14)))));
    assert_eq!(parse(&["drag", "e5", "--to", "e9", "--until-text", "--by"]), Ok(Command::AndUntil(Box::new(drag()), Until::Text("--by".into()))));
    assert!(matches!(parse(&["click", "e3", "--double", "--changes"]), Ok(Command::AndShow(..))));
}

#[test]
fn what_the_mouse_cannot_do_is_said() {
    for (bad, why) in [
        (&["hover"][..], "hover needs"),
        (&["hover", "e1", "e2"], "hover needs"),
        (&["hover", "e1", "--double"], "hover needs"),
        (&["hover", "--at", "x"], "--at takes"),
        (&["click", "e1", "--double", "--right"], "one of --double and --right"),
        (&["click", "e1", "--middle"], "click needs"),
        (&["click", "e1", "--with"], "--with takes one or several of shift, command, option, control"),
        (&["click", "e1", "--with", "cmd"], "--with takes"),
        (&["drag", "e1"], "drag needs"),
        (&["drag", "--to", "e2"], "drag needs"),
        (&["drag", "e1", "e2"], "drag needs"),
        (&["drag", "e1", "--to", "e2", "--by", "1,2"], "drag needs"),
        (&["drag", "e1", "--to"], "--to takes"),
        (&["drag", "e1", "--to", "Done"], "--to takes"),
        (&["drag", "e1", "--by", "0,0"], "--by takes"),
        (&["drag", "e1", "--by", "--5,0"], "--by takes"),
        (&["drag", "e1", "--to", "e1"], "a drag goes to another place"),
        (&["hover", "e1", "--file", "/a.png"], "--file goes with click only"),
        (&["click", "e1", "--double", "--file", "/a.png"], "--file goes with a plain click only"),
    ] {
        let said = parse(bad).unwrap_err();
        assert!(said.starts_with(why), "{bad:?}: {said}");
    }
}

#[test]
fn a_hover_leaves_the_mouse_there_and_allows_the_page_nothing() {
    let mut p = Pane::open();
    p.run(2, Command::Hover(Spot::Ref(3)));
    p.answer_eval(link("Products", "https://elsewhere.dev/"));
    assert!(p.ran(pagescript::mark(&[3], "Hover e3", 800)));
    let gestures = |p: &Pane| p.out.iter().any(|e| matches!(e, Effect::Eval { gesture: true, .. }));
    assert!(p.ran(script::hover(3, None)) && !gestures(&p));
    p.answer_eval(done());
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, hovered e3 “Products”");
    assert_eq!(p.log().last().unwrap(), &(Verb::Hover, "e3 “Products”", "ok"));
    assert_eq!(kept(&mut p), [Does::Open, Does::Hover]);
}

#[test]
fn a_hover_at_a_point_says_what_is_there() {
    let mut p = Pane::open();
    p.run(2, Command::Hover(Spot::At(300.0, 200.0)));
    assert!(p.ran(pagescript::describe_at(300.0, 200.0, 4)));
    p.answer_eval(there(button(), Some("canvas")));
    assert!(p.ran(script::hover(14, Some((300.0, 200.0)))));
    p.answer_eval(done());
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, hovered <canvas> at 300,200");
}

#[test]
fn a_click_is_told_by_how_it_was_done() {
    for (how, says, logs) in [
        (double(), "double-clicked e3 “Upload”", "e3 “Upload”, twice"),
        (right(), "right-clicked e3 “Upload”", "e3 “Upload”, right button"),
        (with(&[Held::Shift, Held::Option]), "clicked e3 “Upload” with shift and option", "e3 “Upload” with shift and option"),
    ] {
        let mut p = Pane::open();
        p.run(2, Command::ClickAs(Spot::Ref(3), how.clone()));
        p.answer_eval(button());
        assert!(p.ran(script::click_as(3, None, &how)));
        p.answer_eval(json!({ "done": true, "on": true }));
        p.pass(400);
        assert_eq!(p.said(2), format!("ok  “Surface”, {says}"));
        assert_eq!(p.log().last().unwrap(), &(Verb::Click, logs, "ok"));
        let step = &p.page.records.back().unwrap().step;
        assert_eq!((&step.how, step.on), (&how, None));
    }
}

#[test]
fn a_double_click_that_sends_a_form_is_asked_about() {
    let mut p = Pane::open();
    p.run(2, Command::ClickAs(Spot::Ref(3), double()));
    p.answer_eval(form("https://docs.rs/send"));
    assert!(p.said(2).starts_with("needs-permission p1  submit form"));
    assert!(!p.ran(script::click_as(3, None, &double())));
    p.answer(Answer::Once);
    assert!(p.ran(script::click_as(3, None, &double())), "it stays a double click");
}

#[test]
fn a_double_click_that_leads_to_another_site_is_asked_about() {
    let mut p = Pane::open();
    p.run(2, Command::ClickAs(Spot::Ref(3), double()));
    p.answer_eval(link("Elsewhere", "https://elsewhere.dev/"));
    assert!(p.said(2).starts_with("needs-permission p1  open elsewhere.dev"), "{:?}", p.out);
}

#[test]
fn a_key_held_opens_no_window_and_sends_no_form() {
    for mut p in [Pane::open(), in_chrome()] {
        for (ticket, target, what) in [(2, link("Docs", URL), "is a link"), (3, form(URL), "sends a form")] {
            p.run(ticket, Command::ClickAs(Spot::Ref(3), with(&[Held::Command])));
            p.answer_eval(target);
            let said = p.said(ticket);
            assert!(said.starts_with("error  e3 “") && said.contains(what) && said.contains("without --with"), "{said}");
        }
        assert_eq!(kept(&mut p), [Does::Open]);
    }
}

#[test]
fn a_right_click_follows_no_link_and_asks_nothing() {
    let mut p = Pane::open();
    p.run(2, Command::ClickAs(Spot::Ref(3), right()));
    p.answer_eval(link("Elsewhere", "https://elsewhere.dev/"));
    assert!(p.ran(script::click_as(3, None, &right())));
    p.answer_eval(json!({ "done": true, "note": "the page shows no menu of its own there" }));
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, right-clicked e3 “Elsewhere”\nnote  the page shows no menu of its own there");
}

#[test]
fn a_drag_says_both_its_ends() {
    let mut p = Pane::open();
    p.run(2, drag());
    assert!(p.ran(script::describe_drag(element(5), &Goal::To(element(9)), 4)));
    p.answer_eval(both("Fix login", "Done"));
    let to = Goal::To(element(9));
    assert!(p.ran(script::mark_drag(element(5), &to, "Drag e5 to e9", 800)));
    assert!(p.ran(script::drag(element(5), &to)));
    p.answer_eval(done());
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, dragged e5 “Fix login” to e9 “Done”");
    assert_eq!(p.log().last().unwrap(), &(Verb::Drag, "e5 “Fix login” to e9 “Done”", "ok"));
    let step = &p.page.records.back().unwrap().step;
    assert_eq!(step.to.as_ref().unwrap().name, "Done");
    assert_eq!(p.page.next, 10, "what a point is on got a number");
}

#[test]
fn a_drag_of_which_nothing_came_is_told_so() {
    let mut p = Pane::open();
    p.run(2, drag());
    p.answer_eval(both("Fix login", "Done"));
    p.answer_eval(done());
    let tag = p.page.watching.unwrap().tag;
    p.now += Duration::from_millis(400);
    p.out = p.page.holds(tag, true, p.now);
    assert_eq!(p.said(2), "ok  “Surface”, dragged e5 “Fix login” to e9 “Done”\nnote  nothing on the page changed yet, and this drag started no load");
}

#[test]
fn a_drag_the_person_ends_is_called_off() {
    let mut p = Pane::open();
    p.run(2, drag());
    p.answer_eval(both("Fix login", "Done"));
    p.take_over();
    assert!(p.out.contains(&Effect::Halt) && p.ran(pagescript::halt()));
    assert_eq!(p.said(2), "paused  the person took over, the drag of e5 was called off, unless it had just ended; read the page");
    assert_eq!(kept(&mut p), [Does::Open]);
    // Before it began nothing is to be called off.
    let mut p = Pane::open();
    p.hindered = true;
    p.run(2, drag());
    p.take_over();
    assert!(!p.out.contains(&Effect::Halt));
    assert_eq!(p.said(2), "paused  the person took over, e5 was not dragged");
}

#[test]
fn a_drag_nobody_answers_for_is_called_off() {
    let mut p = Pane::open();
    p.run(2, drag());
    p.answer_eval(both("Fix login", "Done"));
    p.pass(PATIENCE.as_millis() as u64 + 2000);
    assert!(p.out.contains(&Effect::Halt) && p.ran(pagescript::halt()));
    assert_eq!(p.said(2), "error  the page did not answer");
}

/// The step of a flow that drags one card onto another.
fn drag_step() -> Command {
    let element = |name: &str| Some(webfit::Element::of(&serde_json::from_value(traits(name, None)).unwrap()).unwrap());
    let step = webflow::Step { page: Some(URL.into()), element: element("Fix login"), to: element("Done"), ..webflow::Step::new(Does::Drag) };
    parse_command(&webflow::Order { step, text: None, files: Vec::new(), looks: false }.words().unwrap()).unwrap()
}

fn seeks(p: &Pane, name: &str) -> bool {
    p.out.iter().any(|e| matches!(e, Effect::Eval { script, .. } if script.contains("__nyx.seek") && script.contains(name)))
}

fn found(name: &str, id: u32) -> serde_json::Value {
    let mut one = traits(name, None);
    one["ref"] = json!(id);
    json!({ "found": [one], "over": false, "near": [], "next": 10 })
}

#[test]
fn a_flow_finds_both_ends_of_a_drag_again() {
    let mut p = Pane::open();
    p.run(2, drag_step());
    assert!(seeks(&p, "Fix login"));
    p.answer_eval(found("Fix login", 5));
    p.pass(10);
    assert!(seeks(&p, "Done"));
    p.answer_eval(found("Done", 9));
    let of = |name: &str, id: u32| json!({ "id": id, "kind": "button", "name": name, "href": null, "password": false, "submit": null, "seen": found(name, id)["found"][0] });
    let target = |to: &str| {
        let mut target = of("Fix login", 5);
        target["to"] = of(to, 9);
        target
    };
    p.answer_eval(target("Done"));
    assert!(p.ran(script::drag(element(5), &Goal::To(element(9)))));
    p.answer_eval(done());
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, dragged e5 “Fix login” to e9 “Done”");
    // The second is another one by the time it is dragged.
    p.run(3, drag_step());
    p.answer_eval(found("Fix login", 5));
    p.pass(10);
    p.answer_eval(found("Done", 9));
    p.answer_eval(target("Closed"));
    assert!(p.said(3).starts_with(NOTHING) && !p.ran(script::drag(element(5), &Goal::To(element(9)))), "{}", p.said(3));
}

#[test]
fn a_drag_to_a_bare_point_is_no_step_of_a_flow() {
    let mut p = Pane::open();
    p.run(2, Command::Drag(Spot::Ref(5), Goal::To(Spot::At(300.0, 200.0))));
    let mut target = both("Fix login", "");
    (target["to"]["seen"], target["to"]["what"]) = (json!(null), json!("div"));
    p.answer_eval(target);
    p.answer_eval(done());
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, dragged e5 “Fix login” to <div> at 300,200");
    let draft = webflow::draft(&p.page.records.iter().cloned().collect::<Vec<_>>(), &[], None, None).unwrap_err();
    assert_eq!(draft, "step 2, drag element “Fix login” to a point, cannot be found again: of what it is dragged to: it is no element with a reference; --last N leaves out what is before the last N steps");
}
