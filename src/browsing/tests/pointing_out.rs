use super::*;
use crate::webview::browser::Taken;

fn at(ids: &[u32], text: &str) -> Command {
    Command::Point(Point::At(ids.into(), text.into()))
}

/// The page shows it, beside elements of these names.
fn shown(names: &[&str]) -> serde_json::Value {
    json!({ "names": names, "areas": [[10, 20, 30, 40]] })
}

impl Pane {
    /// Points at element 3 `Email` as `ticket`; what the script calls it.
    fn points(&mut self, ticket: u64, text: &str) -> u64 {
        self.run(ticket, at(&[3], text));
        let n = self.page.tag - 1;
        assert!(self.ran(pagescript::point(n, &[3], None, text)), "{:?}", self.out);
        self.answer_eval(shown(&["Email"]));
        assert_eq!(self.said(ticket), "ok  “Surface”, pointed at e3 “Email”");
        n
    }

    fn status(&mut self) -> String {
        self.run(99, Command::Status);
        self.said(99)
    }

    fn points_at(&self) -> bool {
        self.page.points_note().contains("points at")
    }

    /// Whether a script was sent that has it out of sight, and one that shows it.
    fn veils(&self) -> (bool, bool) {
        let evals = |what: &str| self.out.iter().any(|e| matches!(e, Effect::Eval { script, .. } if script.contains(what)));
        (evals("__nyx.veil(true)"), evals("__nyx.veil(false)"))
    }
}

#[test]
fn what_is_pointed_at_is_parsed() {
    let parse = |list: &[&str]| parse_command(&words(list));
    assert_eq!(parse(&["point", "e5"]), Ok(at(&[5], "")));
    assert_eq!(parse(&["point", "e5", "Sign in here"]), Ok(at(&[5], "Sign in here")));
    assert_eq!(parse(&["point", "e5", "e6", "e5", "Both of\nthese\u{202e}"]), Ok(at(&[5, 6], "Both of these")));
    let area = |sides, text: &str| Ok(Command::Point(Point::Area(sides, text.into())));
    assert_eq!(parse(&["point", "--area", "300,200,120,40"]), area([300.0, 200.0, 120.0, 40.0], ""));
    assert_eq!(parse(&["point", "--area=0,0.5,1,1", "e5"]), area([0.0, 0.5, 1.0, 1.0], "e5"));
    assert_eq!(parse(&["point", "--off"]), Ok(Command::Point(Point::Off)));
    for bad in [&["point"][..], &["point", "Sign in"], &["point", "e5", "Sign", "in"], &["point", "--off", "e5"], &["point", "e5", "--off"], &["point", "e5", "--read"], &["point", "e5", "a", "e6"]] {
        assert!(parse(bad).unwrap_err().starts_with("point takes references like e14"), "{bad:?}");
    }
    for bad in ["", "1,2,3", "1,2,3,4,5", "-1,2,3,4", "1,2,0,4", "1,2,3,x", "1, 2,3,4", "inf,2,3,4"] {
        assert!(parse(&["point", "--area", bad]).unwrap_err().starts_with("--area takes"), "{bad}");
    }
    let long = "ệ".repeat(201);
    assert_eq!(parse(&["point", "e5", &long]).unwrap_err(), "this text has 201 characters, and point shows at most 200");
    assert!(parse(&["point", "e5", &long[..600]]).is_ok());
    let many: Vec<String> = (0..22).map(|n| if n == 0 { "point".into() } else { format!("e{n}") }).collect();
    assert_eq!(parse_command(&many).unwrap_err(), "point takes at most 20 references");
}

#[test]
fn it_stays_over_reads_steps_and_a_take_over() {
    let mut p = Pane::open();
    p.points(2, "Sign in here");
    assert_eq!(p.log().last(), Some(&(Verb::Point, "at e3 “Email”: “Sign in here”", "ok")));
    let note = "\nnote  points at e3 “Email” with “Sign in here”; nyx web point --off takes it away";
    assert_eq!(p.status(), format!("ok  “Surface”, {URL}, claude drives{note}"));
    let taken_away = |p: &Pane| p.ran(pagescript::unpoint());
    p.run(3, Command::Read(vec![]));
    assert!(!taken_away(&p));
    p.answer_eval(snapshot(4, 4, "Surface"));
    let tag = pressed(&mut p, 4);
    assert!(!taken_away(&p));
    p.answer_tag(tag, done());
    p.pass(3000);
    assert!(p.points_at());
    p.take_over();
    assert!(p.ran(pagescript::unmark()) && !taken_away(&p));
    assert_eq!(p.status(), format!("paused  the person has the page{note}"));
    // The page is theirs: nothing is shown in it, nor taken away.
    for (ticket, command) in [(5, at(&[3], "")), (6, Command::Point(Point::Off))] {
        p.run(ticket, command);
        assert_eq!(p.said(ticket), "paused  the person has the page");
    }
    p.hand_back();
    assert!(p.points_at() && !taken_away(&p));
    // It is no step of a flow, and the click is one.
    assert_eq!(kept(&mut p), [Does::Open, Does::Click]);
}

#[test]
fn it_ends_in_each_of_its_ways() {
    let last = |p: &Pane| p.log().iter().filter(|l| l.0 == Verb::Point).map(|l| l.2.to_string()).collect::<Vec<_>>();
    // By word of the agent.
    let mut p = Pane::open();
    p.points(2, "");
    p.run(3, Command::Point(Point::Off));
    assert!(p.ran(pagescript::unpoint()));
    assert_eq!(p.said(3), "ok  “Surface”, no longer points at e3 “Email”");
    assert_eq!(last(&p), ["taken away", "ok"]);
    assert_eq!(p.log().last(), Some(&(Verb::Point, "at nothing", "ok")));
    p.run(4, Command::Point(Point::Off));
    assert_eq!(p.said(4), "ok  nothing was pointed at");
    assert!(!p.status().contains("points at"));
    // The next one takes its place; what the script says of the first is late.
    let first = p.points(5, "a");
    let second = p.points(6, "b");
    assert_eq!(last(&p)[3..], ["taken away", "ok"]);
    p.out = p.page.points_now(first, Points::Gone, p.now);
    assert!(p.points_at());
    // By a click of the person, or as its element leaves.
    p.out = p.page.points_now(second, Points::Clicked, p.now);
    assert!(!p.points_at() && p.out.contains(&Effect::Redraw) && p.silent());
    assert_eq!(last(&p)[4], "you clicked it");
    let n = p.points(7, "c");
    p.out = p.page.points_now(n, Points::Gone, p.now);
    assert!(!p.points_at());
    // With its page.
    p.points(8, "d");
    p.arrive("https://docs.nyx.test/next", "Next");
    assert!(!p.points_at() && !p.ran(pagescript::unpoint()));
    assert_eq!(last(&p)[6], "gone");
    // With the agent, whose words they are.
    p.points_in("Next");
    p.out = p.page.leave("the agent ended", p.now);
    assert!(!p.points_at() && p.ran(pagescript::unpoint()));
}

impl Pane {
    fn points_in(&mut self, title: &str) {
        self.run(50, at(&[3, 4, 5, 6], "x"));
        self.answer_eval(shown(&["A", "", "C", "D"]));
        assert_eq!(self.said(50), format!("ok  “{title}”, pointed at e3 “A”, e4, e5 “C” and 1 more"));
    }
}

#[test]
fn what_cannot_be_pointed_at_leaves_what_is_there() {
    let mut p = Pane::open();
    p.points(2, "First");
    for (ids, answer, said) in [
        (&[4][..], json!({ "stale": true }), "stale-ref  e4 has left the page; read it again"),
        (&[4, 5], json!({ "stale": true }), "stale-ref  one of those has left the page; read it again"),
        (&[4], json!({ "became": "e4 was “A” and is “B” now" }), "stale-ref  e4 was “A” and is “B” now; read it again"),
        (&[4], json!({ "error": "e4 is hidden now" }), "error  e4 is hidden now"),
    ] {
        p.run(3, at(ids, "Second"));
        p.answer_eval(answer);
        assert_eq!(p.said(3), said);
        assert!(p.status().contains("“First”"));
    }
    // An area has no name.
    p.run(4, parse_command(&words(&["point", "--area", "30,20,100,50", "This is wrong"])).unwrap());
    p.answer_eval(shown(&[]));
    assert_eq!(p.said(4), "ok  “Surface”, pointed at 30,20 100x50 px");
    assert_eq!(p.log().last(), Some(&(Verb::Point, "at 30,20 100x50 px: “This is wrong”", "ok")));
    // Nobody sees it in a hidden tab.
    p.page.in_view(false);
    p.run(5, at(&[3], ""));
    p.answer_eval(shown(&["Email"]));
    assert_eq!(p.said(5), "ok  “Surface”, pointed at e3 “Email”\nnote  the person does not see it now: the page is hidden; ask them to go to its tab");
    // No page, and one of the person's.
    let mut p = Pane::new(&shared());
    p.run(1, at(&[3], ""));
    assert_eq!(p.said(1), format!("error  no page is open\n{NOT_DONE}"));
    let mut p = persons();
    p.run(1, at(&[3], ""));
    assert_eq!(p.said(1), NOT_YOURS);
}

#[test]
fn one_the_person_or_the_page_ended_before_it_was_there_does_not_stay() {
    let mut p = Pane::open();
    p.run(2, at(&[3], "x"));
    let tag = p.tag_of("point");
    p.take_over();
    assert_eq!(p.said(2), "paused  the person took over, nothing was pointed at");
    p.answer_tag(tag, shown(&["Email"]));
    assert!(p.ran(pagescript::unpoint()) && !p.points_at());
    // Its page went on to another.
    let mut p = Pane::open();
    p.run(2, at(&[3], "x"));
    let tag = p.tag_of("point");
    p.arrive("https://docs.nyx.test/next", "Next");
    p.answer_tag(tag, json!({ "error": "the page is not ready" }));
    assert_eq!(p.said(2), GOES_ON);
    assert!(!p.points_at());
}

#[test]
fn a_picture_shows_the_page_without_it() {
    // Without one, nothing is asked of the page for that.
    let mut p = Pane::open();
    p.run(2, Command::Shot("/tmp/a.png".into()));
    assert_eq!(p.veils(), (false, false));
    p.answer_eval(stands(0));
    let picture = |p: &Pane| p.out.iter().any(|e| matches!(e, Effect::Shot { .. }));
    assert!(picture(&p));

    let mut p = Pane::open();
    p.points(2, "x");
    for list in [&["shot", "/tmp/a.png"][..], &["shot", "e3", "/tmp/a.png"], &["shot", "--marks", "/tmp/a.png"], &["read", "--ocr"]] {
        p.run(3, parse_command(&words(list)).unwrap());
        assert_eq!(p.veils(), (true, false), "{list:?}");
        p.answer_eval(stands(0));
        assert!(picture(&p) && p.veils() == (false, false));
        p.out = p.page.shot(p.page.tag, Some(blank()), p.now);
        assert_eq!(p.veils(), (false, true), "as soon as it is taken");
        p.out = p.page.made(p.page.tag - 1, Made::Failed("no".into()), |_, _| false, p.now);
        assert_eq!(p.veils(), (false, false));
        assert_eq!(p.said(3), "error  no");
    }
    // One for what changed may need some: it goes once for all.
    p.run(4, parse_command(&words(&["shot", "--changes", "/tmp/a.png"])).unwrap());
    assert_eq!(p.veils(), (true, false));
    p.answer_eval(stands(0));
    p.out = p.page.shot(p.page.tag, Some(blank()), p.now);
    assert_eq!(p.veils(), (false, false));
    p.out = p.page.made(p.page.tag, Made::Failed("no".into()), |_, _| false, p.now);
    assert_eq!(p.veils(), (false, true));
    // Nor does it stay out of sight when the person takes the page meanwhile.
    p.run(5, Command::Shot("/tmp/a.png".into()));
    p.take_over();
    assert_eq!(p.veils(), (false, true));
}

fn blank() -> Taken {
    Taken::Png(nyx_sight::Image { width: 500, height: 400, rgb: vec![9; 500 * 400 * 3] }.to_png().unwrap().into())
}

fn watched(p: &Pane) -> Option<(u64, Wait)> {
    p.out.iter().find_map(|e| if let Effect::Watch { tag, wait } = e { Some((*tag, wait.clone())) } else { None })
}

#[test]
fn a_wait_for_a_change_knows_where_it_is() {
    let area = |x: f64| vec![Rect::new(x, 20.0, 30.0, 40.0)];
    let mut p = Pane::open();
    let n = p.points(2, "x");
    // There is no picture yet: one is taken first of what is under it, and it
    // stays in sight from then on.
    p.run(3, Command::Until(Until::Changed));
    assert_eq!(p.veils(), (false, false));
    p.answer_eval(stands(0));
    assert_eq!(p.veils(), (true, false));
    assert!(watched(&p).is_none());
    p.answer_eval(stands(0));
    p.out = p.page.shot(p.page.tag, Some(blank()), p.now);
    assert_eq!(p.veils(), (false, true));
    let (tag, wait) = watched(&p).expect("a watch");
    assert_eq!(wait.from, Some(webpictures::From::Taken(blank())));
    assert_eq!(wait.cover.areas(), area(10.0));
    // It moves while that waits, and goes.
    p.out = p.page.points_now(n, Points::At(area(70.0)), p.now);
    assert_eq!(wait.cover.areas(), area(70.0));
    p.out = p.page.points_now(n, Points::Clicked, p.now);
    assert!(wait.cover.areas().is_empty() && p.silent());
    p.out = p.page.moved(tag, Moved { parts: vec![], most: true, known: nyx_sight::Image::default() }, p.now);
    p.answer_eval(stands(0));
    assert_eq!(p.said(3), "ok  what is in view changed, most of it, and is at rest");
    // What an earlier wait saw does as well.
    p.points(4, "y");
    p.run(5, Command::Until(Until::Changed));
    p.answer_eval(stands(0));
    let (_, wait) = watched(&p).expect("a watch");
    assert!(matches!(wait.from, Some(webpictures::From::Seen(_))));
    assert_eq!(wait.cover.areas(), area(10.0));
}

#[test]
fn a_page_that_comes_while_a_wait_begins_is_the_change() {
    let mut p = Pane::open();
    p.points(2, "x");
    p.run(3, Command::Until(Until::Changed));
    p.answer_eval(stands(0));
    p.answer_eval(stands(0));
    let tag = p.page.tag;
    p.arrive("https://docs.nyx.test/next", "Next");
    p.out = p.page.shot(tag, Some(blank()), p.now);
    p.answer_eval(stands(0));
    assert_eq!(p.said(3), "ok  what is in view changed, most of it, and is at rest");
}
