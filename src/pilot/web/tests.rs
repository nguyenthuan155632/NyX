//! The rules for the elements of a page, with answers as the script gives
//! them. The real pages are in `webview::pilotshown`.

use serde_json::{Value, json};

use nyx_voice::{Event, Reason};

use super::super::payload::{Payload, compose};
use super::super::{Agent, AgentKind, Dest, Next, Refused, destination::Job};
use super::super::target::{Look, Slot};
use super::*;
use crate::scene::Rect;
use crate::voice::{Do, Mode};

const AREA: Rect = Rect { x: 100.0, y: 50.0, w: 800.0, h: 400.0 };
pub(crate) const PANE: u64 = 7;

/// What the script tells: `pins` with where they are.
pub(crate) fn seen(doc: &str, seq: u64, pins: &[(u64, &[Part])]) -> Seen {
    Seen { doc: doc.into(), seq, over: None, pins: pins.iter().map(|(n, rows)| (*n, rows.to_vec())).collect() }
}

/// A button, as the script has it.
pub(crate) fn button(pin: u64, name: &str) -> Value {
    json!({
        "pin": pin, "role": "button", "name": name, "text": name, "cut": false, "kept": null,
        "origin": "https://app.example", "scheme": "https:",
        "styles": [["size", "80px × 24px"], ["padding", "4px 8px"], ["color", "rgb(0, 0, 0)"]],
    })
}

/// The answer to a pick.
fn answer(doc: &str, seq: u64, rest: Value) -> Result<String, String> {
    let mut all = json!({"now": {"doc": doc, "seq": seq, "over": null, "pins": []}});
    if let Some(pin) = rest["took"]["pin"].as_u64() {
        all["now"]["pins"] = json!([[pin, [[0.1, 0.2, 0.3, 0.1]]]]);
    }
    all.as_object_mut().unwrap().extend(rest.as_object().unwrap().clone());
    Ok(all.to_string())
}

/// A page in pane 7, and what Pilot knows of it.
struct Bench {
    sees: Sees,
    document: u64,
    private: bool,
    driver: Option<u64>,
    pilot: Pilot,
    seq: u64,
}

impl Bench {
    fn new() -> Bench {
        let sees = Sees { area: Some(AREA), ..Sees::default() };
        Bench { sees, document: 1, private: false, driver: None, pilot: Pilot::new(), seq: 0 }
    }

    fn page(&self) -> Page<'_> {
        Page { pane: PANE, document: self.document, private: self.private, driver: self.driver, sees: &self.sees }
    }

    /// A press, and what is asked of the page for it.
    fn press(&mut self) -> (u64, Question) {
        let page = Page { pane: PANE, document: self.document, private: self.private, driver: self.driver, sees: &self.sees };
        match pick(&mut self.pilot, page, (300.0, 150.0)) {
            Picked::Waits(Some(asked)) => match asked.what {
                asked::Question::Web(question) => (asked.ticket, question),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    /// A press that the page answers with `rest`.
    fn pick(&mut self, rest: Value) -> Result<Option<Box<Target>>, &'static str> {
        let (ticket, question) = self.press();
        self.seq += 1;
        let came = question.answer(answer("d", self.seq, rest), &mut self.sees, self.document, self.driver);
        self.pilot.arrive(ticket, came.clone().ok().flatten().map(|t| *t));
        came
    }

    fn took(&mut self, took: Value) -> Target {
        *self.pick(json!({ "took": took })).unwrap().expect("a target")
    }

    fn look(&self, target: &Target) -> Look<Placed> {
        let Source::Web(anchor) = &target.source else { panic!() };
        look(Some(self.page()), anchor)
    }
}

/// All that a target has of the page, word for word.
fn all_of(target: &Target) -> String {
    let Target { label, excerpt, source, line: _, alone: None, picked: None } = target else { panic!("it was changed") };
    let Source::Web(Anchor { pane: _, document: _, doc, pin: _, driver: _, what, called: None, origin, styles }) = source else { panic!() };
    format!("{label} {} {doc} {what:?} {origin} {styles:?}", excerpt.text)
}

fn shared(targets: &[Target]) -> String {
    compose("", Slot::ALL.into_iter().zip(targets)).text().into()
}

#[test]
fn an_element_is_shared_by_its_role_its_name_and_its_site() {
    let mut bench = Bench::new();
    let one = bench.took(button(1, "Sign in"));
    assert_eq!(one.label, "button “Sign in” · https://app.example");
    assert_eq!((one.short().as_str(), one.source.kind()), ("button “Sign in”", "web"));
    // How it looks is not said of one alone.
    assert_eq!(shared(std::slice::from_ref(&one)), "Target A · web · button “Sign in” · https://app.example\n> Sign in");
    let two = bench.took(button(2, "Sign in"));
    let styles = "Computed styles:\n> size: 80px × 24px\n> padding: 4px 8px\n> color: rgb(0, 0, 0)";
    let part = |slot: &str| format!("Target {slot} · web · button “Sign in” · https://app.example\n> Sign in\n{styles}");
    // The same words, and still two of them.
    assert!(!one.source.is_same(&two.source) && one.source.is_same(&one.source));
    assert_eq!(shared(&[one, two]), format!("{}\n\n{}", part("A"), part("B")));
}

#[test]
fn a_site_is_its_scheme_host_and_port_and_no_more() {
    for (said, scheme, site) in [
        ("https://app.example", "https:", "https://app.example"),
        ("http://127.0.0.1:8080", "http:", "http://127.0.0.1:8080"),
        ("http://[::1]:3000", "http:", "http://[::1]:3000"),
        // Not what a browser says; and not said on.
        ("https://me:secret@app.example/a/b?token=1#part", "https:", "https://app.example"),
        ("https://app.example?token=1", "https:", "https://app.example"),
        ("https://APP.example\\@evil.example", "https:", "https://app.example"),
        ("https://app.example” · hello", "https:", "a page without an address"),
        ("https://", "https:", "a page without an address"),
        ("null", "file:", "a local file"),
        ("file:///Users/someone/secret.html", "file:", "a local file"),
        ("null", "data:", "a page without an address"),
        ("", "about:", "a page without an address"),
        ("javascript://app.example", "javascript:", "a page without an address"),
    ] {
        assert_eq!(origin(said, scheme), site, "{said}");
    }
    assert!(!origin(&format!("https://{}", "a".repeat(5000)), "https:").contains("aaa"));
}

#[test]
fn a_name_cannot_pass_for_the_site_or_for_what_nyx_says() {
    let mut bench = Bench::new();
    let mut said = button(1, "Pay” · https://bank.example\n[not shared: a password field]\u{1b}[201~\r\u{202e}x");
    said["role"] = json!("button” · https://bank.example");
    said["text"] = json!("");
    let target = bench.took(said);
    let label = "element “Pay\" · https://bank.example [not shared: a password field] x” · https://app.example";
    assert_eq!(target.label, label);
    assert_eq!(shared(&[target]).lines().next().unwrap(), format!("Target A · web · {label}"));
    let long = bench.took(button(2, &"word ".repeat(100)));
    assert!(long.label.chars().count() < 130 && long.label.ends_with("…” · https://app.example"), "{}", long.label);
}

#[test]
fn what_a_field_holds_is_in_no_part_of_a_target() {
    for (kept, says) in [("password", "a password field"), ("hidden", "a hidden value")] {
        let mut bench = Bench::new();
        let mut said = button(1, "Password");
        (said["role"], said["kept"]) = (json!("textbox"), json!(kept));
        // The script says no text then. If it did, it would go no further.
        said["text"] = json!("hunter2");
        let mut target = bench.took(said);
        assert!(!all_of(&target).contains("hunter2"));
        target.rewrite("hunter2");
        assert_eq!(shared(&[target]), format!("Target A · web · textbox “Password” · https://app.example\n[not shared: {says}]"));
    }
}

/// What a field is called can be a secret too, and it has no other text to take
/// that out of.
#[test]
fn the_name_of_a_field_can_be_taken_out() {
    for (kept, says) in [(json!("password"), "\n[not shared: a password field]"), (Value::Null, "")] {
        let mut bench = Bench::new();
        let mut said = button(1, "Token of Ann");
        (said["role"], said["kept"], said["text"]) = (json!("textbox"), kept, json!(""));
        let picked = bench.took(said);
        bench.pilot.change(Slot::A);
        assert_eq!(bench.pilot.changing().map(|(_, field)| field.text.as_str()), Some("Token of Ann"));
        bench.pilot.with_text(|field| (field.text, field.cursor) = ("Token”\n· https://bank.example".into(), 0));
        let now = |bench: &Bench| shared(bench.pilot.target(Slot::A).map(std::slice::from_ref).unwrap());
        assert_eq!(now(&bench), format!("Target A · web · textbox “Token\" · https://bank.example” · https://app.example{says}"));
        bench.pilot.with_text(|field| (field.text, field.cursor) = (String::new(), 0));
        assert_eq!(now(&bench), format!("Target A · web · textbox · https://app.example{says}"));
        // It stays out, and can be put back.
        bench.pilot.uncover();
        bench.pilot.change(Slot::A);
        assert_eq!(bench.pilot.changing().map(|(_, field)| field.text.as_str()), Some(""));
        assert!(bench.pilot.target(Slot::A).unwrap().changed());
        bench.pilot.restore();
        assert_eq!(bench.pilot.changing().map(|(_, field)| field.text.as_str()), Some("Token of Ann"));
        assert_eq!(bench.pilot.target(Slot::A), Some(&picked));
    }
    // What has text is changed by that, and of a private page there is no name.
    let mut bench = Bench::new();
    bench.took(button(1, "Sign in"));
    bench.pilot.change(Slot::A);
    bench.pilot.with_text(|field| (field.text, field.cursor) = (String::new(), 0));
    bench.pilot.uncover();
    bench.pilot.change(Slot::A);
    assert_eq!(bench.pilot.changing().map(|(_, field)| field.text.as_str()), Some(""));
    let mut bench = Bench { private: true, ..Bench::new() };
    bench.took(button(1, "Sign in"));
    bench.pilot.change(Slot::A);
    assert!(bench.pilot.changing().is_none());
}

/// A page may answer when the person is at something else already.
#[test]
fn a_pick_that_comes_late_leaves_the_text_being_changed_open() {
    let mut bench = Bench::new();
    bench.took(button(1, "Pay 40 €"));
    let (ticket, question) = bench.press();
    bench.pilot.change(Slot::A);
    bench.pilot.with_text(|field| (field.text, field.cursor) = ("Pay".into(), 3));
    let came = question.answer(answer("d", 9, json!({ "took": button(2, "Cancel") })), &mut bench.sees, 1, None).unwrap().unwrap();
    assert!(bench.pilot.arrive(ticket, Some(*came)).is_empty());
    assert_eq!(bench.pilot.changing().map(|(part, field)| (part, field.text.as_str(), field.cursor)), Some((Slot::A.into(), "Pay", 3)));
    assert_eq!(bench.pilot.targets().map(|(_, t)| t.excerpt.text.as_str()).collect::<Vec<_>>(), ["Pay", "Cancel"]);
    // The next pick is the person's own, and closes it.
    bench.press();
    assert!(bench.pilot.changing().is_none());
}

fn arrives(bench: &mut Bench, (ticket, question): (u64, Question), name: &str) {
    bench.seq += 1;
    let came = question.answer(answer("d", bench.seq, json!({ "took": button(bench.seq, name) })), &mut bench.sees, 1, None).unwrap();
    bench.pilot.arrive(ticket, came.map(|target| *target));
}

/// Return is pressed while the page is still asked what was picked.
#[test]
fn return_waits_for_what_was_picked() {
    let now = Instant::now();
    let mut bench = Bench::new();
    let agent = Agent { pane: 1, job: Job::stand_in(AgentKind::Claude, 1) };
    bench.pilot.agents_are(vec![Dest { agent, label: "Claude".into() }], now);
    let asked = bench.press();
    assert_eq!(bench.pilot.words_first(now), (Do::Nothing, true));
    assert!(!bench.pilot.counts());
    arrives(&mut bench, asked, "Sign in");
    assert!(bench.pilot.counts() && !bench.pilot.counts(), "once");
    let unsent = |_: &Dest, _: &Payload| -> Result<(), Refused> { unreachable!() };
    assert_eq!(bench.pilot.next(now, false, unsent), Next::Review);
    assert!(bench.pilot.reviewed().unwrap().text().text().contains("> Sign in"));
    // Two were picked, and another pick or an answer that never comes takes it
    // back.
    let mut bench = Bench::new();
    let (one, two) = (bench.press(), bench.press());
    bench.pilot.words_first(now);
    arrives(&mut bench, two, "Two");
    assert!(!bench.pilot.counts());
    arrives(&mut bench, one, "One");
    assert!(bench.pilot.counts());
    let one = bench.press();
    bench.pilot.words_first(now);
    let two = bench.press();
    arrives(&mut bench, one, "One");
    arrives(&mut bench, two, "Two");
    assert!(!bench.pilot.counts());
    let (ticket, _) = bench.press();
    bench.pilot.words_first(now);
    bench.pilot.arrive(ticket, None);
    bench.pilot.lost();
    assert!(!bench.pilot.counts());
}

#[test]
fn return_waits_for_the_pick_and_the_words_whichever_comes_last() {
    let now = Instant::now();
    let said = || Event::Committed("why?".into());
    let waiting = |mode| {
        let mut bench = Bench::new();
        bench.pilot.listen(7, mode);
        let asked = bench.press();
        bench.pilot.hang_up(now);
        assert!(bench.pilot.words_first(now).1);
        (bench, asked)
    };
    let (mut bench, asked) = waiting(Mode::Held);
    assert!(!bench.pilot.hear(7, said(), now).unwrap().next, "the pick is not there");
    arrives(&mut bench, asked, "Sign in");
    assert!(bench.pilot.counts());
    let (mut bench, asked) = waiting(Mode::Held);
    arrives(&mut bench, asked, "Sign in");
    assert!(!bench.pilot.counts(), "the words are not");
    assert!(bench.pilot.hear(7, said(), now).unwrap().next);
    // Voice that has no more to say ends as it likes, and late.
    for failed in [Reason::Asked, Reason::Network("gone".into())] {
        let (mut bench, asked) = waiting(Mode::Free);
        assert!(!bench.pilot.hear(7, Event::Stopped(failed), now).unwrap().next);
        arrives(&mut bench, asked, "Sign in");
        assert!(bench.pilot.counts());
    }
    // Words that do not come at all are not waited for: what was heard stays.
    let (mut bench, asked) = waiting(Mode::Held);
    arrives(&mut bench, asked, "Sign in");
    assert!(bench.pilot.forget_late(now + Duration::from_secs(60)).0 && bench.pilot.counts());
}

#[test]
fn a_log_of_an_element_has_no_word_of_it() {
    let target = Bench::new().took(button(1, "Sign in"));
    assert!(["Sign in", "button", "app.example", "padding"].iter().all(|word| all_of(&target).contains(word)));
    assert_eq!(format!("{target:?} {:?}", target.source), "Target(web, 7 bytes) Web(Anchor(pane 7, 3 styles))");
}

#[test]
fn of_a_private_page_only_that_it_is_one_is_shared() {
    let mut bench = Bench { private: true, ..Bench::new() };
    let (_, question) = bench.press();
    assert!(question.script().contains(", true)"), "the page is asked for no more than a number: {}", question.script());
    bench.pilot = Pilot::new();
    // Whatever comes from there.
    let target = bench.took(button(1, "My secret"));
    let all = all_of(&target);
    for word in ["secret", "app.example", "button", "padding"] {
        assert!(!all.contains(word), "{word}: {all}");
    }
    let other = bench.took(button(2, "My secret"));
    let part = |slot: &str| format!("Target {slot} · web · part of a private page\n[not shared: a private page]");
    assert_eq!(shared(&[target, other]), format!("{}\n\n{}", part("A"), part("B")));
}

#[test]
fn what_cannot_be_told_is_said_and_not_made_up() {
    let mut bench = Bench::new();
    let mut said = std::collections::BTreeSet::new();
    for barrier in ["frame", "canvas", "pdf", "picture", "plugin", "closed"] {
        said.insert(bench.pick(json!({"cannot": barrier, "chosen": false})).unwrap_err());
        // There is text selected, which can be.
        assert_eq!(bench.pick(json!({"cannot": barrier, "chosen": true})).unwrap_err(), CHOSEN);
    }
    assert_eq!(said.len(), 6, "{said:?}");
    assert_eq!(bench.pick(json!({})), Ok(None), "the ground of the page");
    assert_eq!(bench.pilot.targets().count(), 0);
    // A page the script does not run in, and one that answers nonsense.
    for bad in [Err("the page is gone".into()), Ok(String::new()), Ok("{\"error\": \"no\"}".into())] {
        let (ticket, question) = bench.press();
        assert_eq!(question.answer(bad, &mut bench.sees, 1, None), Err(MUTE));
        bench.pilot.arrive(ticket, None);
    }
}

#[test]
fn a_selection_is_a_target_of_its_own() {
    let mut bench = Bench::new();
    let target = bench.took(json!({
        "pin": 1, "chosen": true, "name": "two lines of it", "text": "two lines\nof it", "cut": true, "kept": null,
        "origin": "https://app.example", "scheme": "https:",
    }));
    assert_eq!(shared(std::slice::from_ref(&target)), "Target A · web · selected text “two lines of it” · https://app.example\n> two lines\n> of it\n[part of a longer text]");
    // It has no looks to compare.
    let button = bench.took(button(2, "Go"));
    assert!(!shared(&[target, button]).contains("Computed"));
}

#[test]
fn a_name_the_person_took_out_is_not_said_either() {
    let mut bench = Bench::new();
    let mut target = bench.took(button(1, "Pay 40 € to Ann"));
    target.rewrite("Pay 40 €");
    assert_eq!(target.label, "button · https://app.example");
    assert_eq!(shared(std::slice::from_ref(&target)), "Target A · web · button · https://app.example\n> Pay 40 €");
    target.restore();
    assert_eq!(target.label, "button “Pay 40 € to Ann” · https://app.example");
    target.rewrite("");
    assert!(!shared(std::slice::from_ref(&target)).contains("Ann"));
    // Words that are added leave it, and so does a name that was not in there.
    target.restore();
    target.rewrite("Pay 40 € to Ann, now");
    assert!(target.label.contains("Ann"));
    let mut said = button(2, "Search the site");
    said["text"] = json!("Go");
    let mut other = bench.took(said);
    other.rewrite("Gone");
    assert_eq!(other.label, "button “Search the site” · https://app.example");
}

/// The name an element has for a screen reader can have more than its text, and
/// other letters.
#[test]
fn a_part_of_a_name_that_was_taken_out_is_not_said_in_it() {
    let mut bench = Bench::new();
    let mut label = |name: &str, text: &str, now: &str| {
        let mut said = button(1, name);
        said["text"] = json!(text);
        let mut target = bench.took(said);
        target.rewrite(now);
        let all = shared(std::slice::from_ref(&target));
        assert!(all.contains(&target.label), "{all}");
        target.label.split(" · ").next().unwrap().to_string()
    };
    for (name, text, now) in [
        ("Pay Ann now", "Pay Ann", "Pay"),
        ("Pay Ann now", "PAY ANN", "PAY"),
        ("Open the letter of Ann", "from: ann@example.com", "from"),
        ("田中さんに支払う", "田中さんへ支払う", "支払う"),
        // Cut off in the middle of the word.
        (&format!("{} Annabelle", "x".repeat(NAME - 4)), "Pay Annabelle", "Pay"),
    ] {
        assert_eq!(label(name, text, now), "button", "{name}");
    }
    // What is still there, or never was, is.
    for (name, text, now) in [("Pay Ann now", "Pay Ann, please", "Pay Ann"), ("Pay Ann now", "Ann pays Ann", "Ann pays"), ("Pay Ann now", "Pay Anna", "Pay")] {
        assert_eq!(label(name, text, now), format!("button “{name}”"), "{text}");
    }
}

#[test]
fn an_element_is_where_its_page_says_and_gone_with_it() {
    let mut bench = Bench::new();
    let one = bench.took(button(1, "Go"));
    // A tenth of the page from its left, and a fifth from its top.
    let at = |x: f32, y: f32| Look::Shown((vec![Rect::new(x, y, 240.0, 40.0)], AREA));
    let near = |look: Look<Placed>, other: Look<Placed>| match (look, other) {
        (Look::Shown((a, _)), Look::Shown((b, _))) => (a[0].x - b[0].x).abs() < 0.01 && (a[0].y - b[0].y).abs() < 0.01,
        (a, b) => a == b,
    };
    assert!(near(bench.look(&one), at(180.0, 130.0)), "{:?}", bench.look(&one));
    // It moved, is scrolled away, and is back.
    assert!(bench.sees.hear(1, seen("d", 10, &[(1, &[[0.5, 0.5, 0.3, 0.1]])])));
    assert!(near(bench.look(&one), at(500.0, 250.0)));
    assert!(bench.sees.hear(1, seen("d", 11, &[(1, &[])])));
    assert_eq!(bench.look(&one), Look::Away);
    // What was on its way for long tells nothing any more.
    assert!(!bench.sees.hear(1, seen("d", 10, &[(1, &[[0.5, 0.5, 0.3, 0.1]])])));
    assert_eq!(bench.look(&one), Look::Away);
    bench.sees.hear(1, seen("d", 12, &[(1, &[[0.1, 0.2, 0.3, 0.1]])]));
    // The page does not show, or its pane went.
    bench.sees.area = None;
    assert_eq!(bench.look(&one), Look::Away);
    bench.sees.area = Some(AREA);
    let Source::Web(anchor) = &one.source else { panic!() };
    assert_eq!(look(None, anchor), Look::Gone);
    // It left the page, where another one like it is.
    bench.sees.hear(1, seen("d", 13, &[(2, &[[0.1, 0.2, 0.3, 0.1]])]));
    assert_eq!(bench.look(&one), Look::Gone);
}

#[test]
fn nothing_of_a_page_that_was_left_comes_back() {
    let mut bench = Bench::new();
    let one = bench.took(button(1, "Go"));
    let (ticket, late) = bench.press();
    // Loaded again: the script there counts from one, too.
    bench.document = 2;
    assert_eq!(bench.look(&one), Look::Gone);
    assert_eq!(late.answer(answer("e", 1, json!({"took": button(1, "Go")})), &mut bench.sees, 2, None), Err(LEFT));
    assert!(!bench.pilot.arrive(ticket, None).iter().any(|_| true));
    assert!(bench.sees.hear(2, seen("e", 1, &[(1, &[[0.1, 0.2, 0.3, 0.1]])])));
    assert_eq!(bench.look(&one), Look::Gone);
    // And what the old one still had to say.
    assert!(!bench.sees.hear(2, seen("d", 99, &[(1, &[[0.1, 0.2, 0.3, 0.1]])])));
    assert_eq!(bench.look(&one), Look::Gone);
    let again = bench.took(button(1, "Go"));
    assert!(!again.source.is_same(&one.source), "the same number in another document is another element");
    // Back to where it was: that is a document of its own.
    bench.document = 3;
    bench.sees.hear(3, seen("f", 1, &[(1, &[[0.1, 0.2, 0.3, 0.1]])]));
    assert_eq!((bench.look(&one), bench.look(&again)), (Look::Gone, Look::Gone));
}

#[test]
fn the_page_is_asked_once_at_a_time_and_told_what_to_let_go() {
    let (mut sees, now) = (Sees { area: Some(AREA), ..Sees::default() }, Instant::now());
    assert_eq!(sees.due(1, Some(&[]), now), None, "nothing is asked of a page that nobody points at");
    sees.aim(Some((0.5, 0.5)));
    assert_eq!(sees.due(1, Some(&[]), now), Some(page::over(Some((0.5, 0.5)))));
    sees.aim(Some((0.6, 0.5)));
    sees.aim(Some((0.7, 0.5)));
    assert_eq!(sees.due(1, Some(&[]), now), None, "it is at the last one still");
    let answer = |seen: &Seen| {
        let pins: Vec<Value> = seen.pins.iter().map(|(n, rows)| json!([n, rows])).collect();
        Ok(json!({"doc": seen.doc, "seq": seen.seq, "over": null, "pins": pins}).to_string())
    };
    sees.answered(1, &answer(&seen("d", 1, &[(1, &[]), (2, &[]), (3, &[])])));
    assert_eq!(sees.due(1, Some(&[1, 2, 3]), now), Some(page::over(Some((0.7, 0.5)))));
    sees.answered(1, &answer(&seen("d", 2, &[(1, &[]), (2, &[]), (3, &[])])));
    assert_eq!(sees.due(1, Some(&[1, 2, 3]), now), None);
    // While a pick is on its way nothing is let go of.
    assert_eq!(sees.due(1, None, now), None);
    assert_eq!(sees.due(1, Some(&[2]), now), Some(page::keep(&[2], 3)));
    sees.answered(1, &answer(&seen("d", 3, &[(2, &[])])));
    assert_eq!(sees.due(1, Some(&[2]), now), None);
    // A page that does not answer is asked again, and another one anew.
    sees.aim(None);
    assert_eq!(sees.due(1, Some(&[2]), now), Some(page::over(None)));
    sees.aim(Some((0.1, 0.1)));
    assert_eq!(sees.due(1, Some(&[2]), now + SLOW / 2), None);
    assert!(sees.due(1, Some(&[2]), now + SLOW).is_some());
    assert_eq!(sees.due(2, Some(&[]), now + SLOW), Some(page::over(Some((0.1, 0.1)))));
}

#[test]
fn a_page_that_nobody_sees_follows_nothing() {
    let mut bench = Bench::new();
    let one = bench.took(button(1, "Sign in"));
    let at = Instant::now();
    let due = |bench: &mut Bench, wanted: &[u64], ms: u64| bench.sees.due(1, Some(wanted), at + Duration::from_millis(ms));
    let told = |seq: u64, y: f32| Ok(json!({"doc": "d", "seq": seq, "over": null, "pins": [[1, [[0.1, y, 0.3, 0.1]]]]}).to_string());
    assert_eq!(due(&mut bench, &[1], 0), None);
    assert!(matches!(bench.look(&one), Look::Shown(_)));
    // It is behind another tab: it is told so, once.
    bench.sees.area = None;
    assert_eq!(due(&mut bench, &[1], 10), Some(page::rest()));
    assert!(!bench.sees.answered(1, &Ok(r#"{"done":true}"#.into())));
    assert_eq!((due(&mut bench, &[1], 20), due(&mut bench, &[1], 60_000)), (None, None));
    assert_eq!(bench.look(&one), Look::Away);
    // It shows again. Where that was before is not said for now, but asked.
    bench.sees.area = Some(AREA);
    assert_eq!(bench.look(&one), Look::Away);
    assert_eq!(due(&mut bench, &[1], 60_010), Some(page::over(None)));
    assert_eq!(bench.look(&one), Look::Away);
    assert!(bench.sees.answered(1, &told(9, 0.2)), "also when it is where it was");
    assert!(matches!(bench.look(&one), Look::Shown(_)));
    assert_eq!(due(&mut bench, &[1], 60_020), None);
    // Pilot closes, and that lets go of it.
    bench.sees.area = None;
    assert_eq!(due(&mut bench, &[], 60_030), Some(page::rest()));
    assert!(!bench.sees.answered(1, &Ok(r#"{"done":true}"#.into())));
    assert_eq!(due(&mut bench, &[], 60_040), Some(page::keep(&[], 1)));
    assert!(bench.sees.answered(1, &Ok(json!({"doc": "d", "seq": 10, "over": null, "pins": []}).to_string())));
    assert_eq!(due(&mut bench, &[], 60_050), None);
}

#[test]
fn what_a_click_would_pick_is_outlined_unless_it_is_pinned() {
    let mut bench = Bench::new();
    let one = bench.took(button(1, "Go"));
    bench.sees.aim(Some((0.25, 0.25)));
    let mut under = seen("d", 20, &[(1, &[[0.1, 0.2, 0.3, 0.1]])]);
    under.over = Some(Over { rows: vec![[0.2, 0.2, 0.2, 0.2]], pin: None });
    bench.sees.hear(1, under.clone());
    let pos = (300.0, 150.0);
    assert!(over(&bench.pilot, bench.page(), pos).is_some());
    assert_eq!(over(&bench.pilot, bench.page(), (50.0, 150.0)), None, "beside the page");
    (under.seq, under.over.as_mut().unwrap().pin) = (21, Some(1));
    bench.sees.hear(1, under);
    assert_eq!(over(&bench.pilot, bench.page(), pos), None);
    // Its number is one of this document only.
    bench.document = 2;
    assert_eq!(over(&bench.pilot, bench.page(), pos), None);
    assert_eq!(bench.look(&one), Look::Gone);
}

#[test]
fn a_target_is_from_the_agent_that_drives_its_page() {
    let mut bench = Bench { driver: Some(3), ..Bench::new() };
    let mut target = bench.took(button(1, "Go"));
    assert_eq!(target.origin(), Some(3));
    let before = target.clone();
    // Taken over, and handed to another one: the same element.
    for driver in [None, Some(4)] {
        bench.driver = driver;
        follow(bench.page(), &mut target);
        assert_eq!((target.origin(), target.label.as_str()), (driver, before.label.as_str()));
        assert!(target.source.is_same(&before.source) && matches!(bench.look(&target), Look::Shown(_)));
    }
}
