use super::*;
use crate::webview::browser::Answer as Says;

const OK: Says = Says::Ok;
const CANCEL: Says = Says::Cancel;

fn parsed(list: &[&str]) -> Result<Command, String> {
    parse_command(&words(list))
}

/// What the command says to a dialog.
fn says(list: &[&str]) -> (bool, Option<String>, Option<String>) {
    let (_, more) = parsed(list).unwrap_or_else(|why| panic!("{list:?}: {why}")).first();
    more.dialogs.map_or((false, None, None), |d| (d.accept, d.only, d.answer))
}

impl Pane {
    /// The page asks, and gets this answer.
    fn asks(&mut self, kind: Dialog, message: &str) -> Option<Says> {
        let (answer, effects) = self.page.answers(kind, message, "as it was", self.now)?;
        self.out = effects;
        Some(answer)
    }

    /// Element 5 is pressed by `list`, and the page is at it.
    fn lands(&mut self, ticket: u64, list: &[&str]) {
        self.run(ticket, parsed(list).unwrap());
        self.answer_eval(if list[0] == "type" { field("Name", false) } else { gets_key(Some(5), 9, button()) });
        assert!(self.page.job.as_ref().is_some_and(|job| matches!(job.stage, Stage::Press(_) | Stage::Fill(_))), "{list:?}");
    }

    /// The page is through with that, and at rest.
    fn rests(&mut self) {
        let tag = match self.page.job.as_ref().map(|job| job.stage) {
            Some(Stage::Press(tag) | Stage::Fill(tag)) => tag,
            stage => panic!("{stage:?}"),
        };
        self.answer_tag(tag, done());
        self.pass(400);
    }
}

/// What is said of a click on which the page asks `asked`, and the answers.
fn clicked(more: &[&str], asked: &[(Dialog, &str)]) -> (String, Vec<Says>) {
    let mut p = in_chrome();
    p.lands(2, &[&["click", "e5"], more].concat());
    let answers = asked.iter().map(|(kind, message)| p.asks(*kind, message).unwrap()).collect();
    p.rests();
    (p.said(2), answers)
}

const CLICKED: &str = "ok  “Surface”, clicked e5 “Upload”";

#[test]
fn a_dialog_is_cancelled_unless_the_step_says_ok() {
    let sure = [(Dialog::Confirm, "Sure?")];
    assert_eq!(clicked(&[], &sure), (format!("{CLICKED}\nnote  the page asked “Sure?”; cancelled"), vec![CANCEL]));
    assert_eq!(clicked(&["--accept-dialog"], &sure), (format!("{CLICKED}\nnote  the page asked “Sure?”; answered OK"), vec![OK]));
    assert_eq!(clicked(&["--accept-dialog", "ure"], &sure), (format!("{CLICKED}\nnote  the page asked “Sure?”; answered OK"), vec![OK]));
    assert_eq!(clicked(&["--accept-dialog=Other"], &sure), ("error  the page asked “Sure?”, which does not have “Other” in it; cancelled".into(), vec![CANCEL]));
    // Written over lines, or with an accent apart, it is the same text.
    assert_eq!(clicked(&["--accept-dialog", "Hủy đơn này"], &[(Dialog::Confirm, "Hu\u{309}y đơn\n này?")]).1, [OK]);
    assert_eq!(clicked(&["--accept-dialog"], &[(Dialog::Alert, "Hi")]).0, format!("{CLICKED}\nnote  the page said “Hi”"));
}

#[test]
fn a_prompt_gets_the_text_that_is_given() {
    let ask = |more: &[&str]| clicked(more, &[(Dialog::Prompt, "Your name?"), (Dialog::Confirm, "Sure?")]);
    let text = |text: &str| Says::Text(text.into());
    assert_eq!(ask(&[]).1, [CANCEL, CANCEL]);
    // It is for prompts only, and is no error of a confirm.
    let (said, answers) = ask(&["--dialog-answer", "a  b"]);
    assert_eq!(answers, [text("a  b"), CANCEL]);
    assert_eq!(said, format!("{CLICKED}\nnote  the page asked “Your name?”; answered OK\nnote  the page asked “Sure?”; cancelled"));
    assert_eq!(ask(&["--dialog-answer", ""]).1, [text(""), CANCEL]);
    // Left as it is it has what the page put there.
    assert_eq!(ask(&["--accept-dialog"]).1, [text("as it was"), OK]);
    assert_eq!(ask(&["--accept-dialog", "--dialog-answer", "abc"]).1, [text("abc"), OK]);
    // The text to look for holds for both.
    let (said, answers) = ask(&["--dialog-answer", "abc", "--accept-dialog", "Sure"]);
    assert_eq!(answers, [CANCEL, OK]);
    assert_eq!(said, "error  the page asked “Your name?”, which does not have “Sure” in it; cancelled\nnote  the page asked “Sure?”; answered OK");
}

#[test]
fn each_of_several_dialogs_is_told() {
    let (said, answers) = clicked(&["--accept-dialog"], &[(Dialog::Confirm, "Sure?"), (Dialog::Confirm, "Really?"), (Dialog::Alert, "Gone")]);
    assert_eq!(answers, [OK, OK, CANCEL]);
    assert_eq!(said, format!("{CLICKED}\nnote  the page asked “Sure?”; answered OK\nnote  the page asked “Really?”; answered OK\nnote  the page said “Gone”"));
    // An alert asks nothing, so it lacks nothing either.
    let (said, _) = clicked(&["--accept-dialog", "Sure"], &[(Dialog::Confirm, "Sure?"), (Dialog::Alert, "Gone")]);
    assert!(said.starts_with("ok  "), "{said}");
    // The first that is not the one ends the step, the next is told as well.
    let (said, answers) = clicked(&["--accept-dialog", "Sure"], &[(Dialog::Confirm, "Pay?"), (Dialog::Confirm, "Twice?")]);
    assert_eq!(answers, [CANCEL, CANCEL]);
    assert_eq!(said, "error  the page asked “Pay?”, which does not have “Sure” in it; cancelled\nnote  the page asked “Twice?”; cancelled");
}

#[test]
fn what_the_page_asked_is_told_before_its_text() {
    for more in ["--changes", "--read", "--main"] {
        let mut p = in_chrome();
        p.lands(2, &["click", "e5", more]);
        p.asks(Dialog::Confirm, "Sure?");
        p.rests();
        p.answer_eval(long(40));
        let said = p.said(2);
        assert_eq!(said.lines().nth(1), Some("note  the page asked “Sure?”; cancelled"), "{said}");
        assert!(said.starts_with(CLICKED) && said.lines().count() > 40, "{said}");
        // Once.
        p.run(3, Command::Status);
        assert!(!p.said(3).contains("Sure?"));
    }
    // It is not read after a step that went wrong.
    let (said, _) = clicked(&["--accept-dialog", "Other", "--changes"], &[(Dialog::Confirm, "Sure?")]);
    assert!(said.starts_with("error  the page asked “Sure?”"), "{said}");
}

#[test]
fn only_the_step_itself_is_answered_ok() {
    let mut p = in_chrome();
    // Before it reached the page, what that asks is not its doing.
    p.hindered = true;
    p.run(2, parsed(&["click", "e5", "--accept-dialog"]).unwrap());
    assert_eq!(p.asks(Dialog::Confirm, "Early?"), Some(CANCEL));
    p.hindered = false;
    p.aims();
    p.answer_eval(button());
    assert_eq!(p.asks(Dialog::Confirm, "Sure?"), Some(OK));
    p.rests();
    assert_eq!(p.said(2), format!("{CLICKED}\nnote  the page asked “Early?”; cancelled\nnote  the page asked “Sure?”; answered OK"));
    // After it, and in a step without the option.
    assert_eq!(p.asks(Dialog::Confirm, "Late?"), Some(CANCEL));
    p.lands(3, &["click", "e5"]);
    assert_eq!(p.asks(Dialog::Confirm, "Next?"), Some(CANCEL));
    p.rests();
    assert_eq!(p.said(3), format!("{CLICKED}\nnote  the page asked “Late?”; cancelled\nnote  the page asked “Next?”; cancelled"));
    let asked: Vec<_> = p.log().into_iter().filter(|l| l.0 == Verb::Ask).map(|l| (l.1, l.2)).collect();
    assert_eq!(asked, [("“Early?”", "answered Cancel"), ("“Sure?”", "answered OK"), ("“Late?”", "answered Cancel"), ("“Next?”", "answered Cancel")]);
}

#[test]
fn the_person_answers_what_is_theirs() {
    let mut p = in_chrome();
    p.lands(2, &["click", "e5", "--accept-dialog"]);
    assert_eq!(p.asks(Dialog::Leave, "x"), None, "that has a rule of its own");
    assert_eq!(p.asks(Dialog::Confirm, "Sure?"), Some(OK));
    p.take_over();
    assert!(p.said(2).starts_with("paused  the person took over") && p.said(2).contains("\nnote  the page asked “Sure?”; answered OK"), "{}", p.said(2));
    assert_eq!(p.asks(Dialog::Confirm, "Yours?"), None);
    // In WebKit it is the person's, whoever drives.
    assert_eq!(Pane::open().asks(Dialog::Confirm, "Sure?"), None);
}

#[test]
fn in_webkit_a_step_that_says_ok_does_nothing() {
    const ENDS: &str = "in a Chrome page only: in WebKit the person answers what the page asks";
    let mut step = webflow::Order { step: webflow::Step { page: Some(URL.into()), key: Some("Return".into()), ..webflow::Step::new(Does::Press) }, text: None, files: Vec::new(), looks: false };
    step.step.dialogs = Some(Dialogs { accept: true, ..Dialogs::default() });
    let flow = step.words().unwrap();
    let flow: Vec<&str> = flow.iter().map(String::as_str).collect();
    for (list, names) in [
        (&["click", "e5", "--accept-dialog"][..], "--accept-dialog works"),
        (&["press", "Return", "e5", "--dialog-answer", "x"], "--dialog-answer works"),
        (&["type", "e5", "x", "--accept-dialog", "Sure?", "--dialog-answer=x", "--read"], "--accept-dialog and --dialog-answer work"),
        (&flow, "--accept-dialog works"),
    ] {
        let mut p = Pane::open();
        p.run(2, parsed(list).unwrap());
        assert_eq!(p.said(2), format!("error  {names} {ENDS}"));
        assert!(p.page.job.is_none() && !p.out.iter().any(|e| matches!(e, Effect::Eval { .. } | Effect::Acts)), "{:?}", p.out);
        assert!(undone(&p.said(2)), "a flow can do it again");
    }
}

#[test]
fn a_key_and_typing_take_it_as_well() {
    for list in [&["press", "Return", "e5", "--accept-dialog"][..], &["type", "e5", "x", "--accept-dialog"]] {
        let mut p = in_chrome();
        p.lands(2, list);
        assert_eq!(p.asks(Dialog::Confirm, "Sure?"), Some(OK));
        p.rests();
        assert!(p.said(2).starts_with("ok") && p.said(2).contains("\nnote  the page asked “Sure?”; answered OK"), "{}", p.said(2));
    }
}

#[test]
fn what_a_cancelled_step_was_to_lead_to_is_not_waited_for() {
    let mut p = in_chrome();
    p.lands(2, &["click", "e5", "--accept-dialog", "Other", "--until-text", "Done"]);
    p.answer_eval(done());
    assert_eq!(p.page.job.as_ref().map(|job| job.stage), Some(Stage::Expect));
    // Asked only once a server answered.
    assert_eq!(p.asks(Dialog::Confirm, "Sure?"), Some(CANCEL));
    p.pass(400);
    assert_eq!(p.said(2), "error  the page asked “Sure?”, which does not have “Other” in it; cancelled");
    assert_eq!(kept(&mut p), [Does::Open], "it is no step that worked");
}

#[test]
fn the_text_of_the_option_may_be_left_out() {
    let text = |text: &str| Some(text.to_string());
    for (list, what) in [
        (&["click", "e5"][..], (false, None, None)),
        (&["click", "e5", "--accept-dialog"], (true, None, None)),
        (&["click", "e5", "--accept-dialog", "Sure?"], (true, text("Sure?"), None)),
        (&["click", "e5", "--accept-dialog", "-5"], (true, text("-5"), None)),
        (&["click", "e5", "--accept-dialog", "--changes"], (true, None, None)),
        (&["click", "e5", "--accept-dialog=--changes"], (true, text("--changes"), None)),
        (&["click", "e5", "--accept-dialog=e5"], (true, text("e5"), None)),
        (&["click", "--at", "3,4", "--accept-dialog", "Sure?"], (true, text("Sure?"), None)),
        (&["click", "--accept-dialog", "Sure?", "e5"], (true, text("Sure?"), None)),
        (&["press", "Return", "--accept-dialog", "Sure?", "e5"], (true, text("Sure?"), None)),
        (&["type", "e5", "x", "--dialog-answer", "a b", "--accept-dialog"], (true, None, text("a b"))),
        // What is typed is typed, whatever it looks like.
        (&["type", "e5", "--accept-dialog"], (false, None, None)),
    ] {
        assert_eq!(says(list), what, "{list:?}");
    }
    let (command, more) = parsed(&["click", "e5", "--accept-dialog", "Sure?", "--changes", "--until-text", "x"]).unwrap().first();
    assert!(command == Command::Click(5) && more.reads() && more.until.is_some());
    assert_eq!(parsed(&["type", "--accept-dialog", "Sure?", "e5", "x"]).unwrap().first().0, Command::Type(5, "x".into()));
}

#[test]
fn an_option_in_the_wrong_place_does_nothing() {
    for (list, why) in [
        (&["click", "--accept-dialog", "e5"][..], "--accept-dialog comes after the element it is for; when e5 is its text, write --accept-dialog=e5"),
        // Else the key would go where the focus is.
        (&["press", "Return", "--accept-dialog", "e5"], "--accept-dialog comes after the element"),
        (&["press", "Return", "--dialog-answer", "e5"], "--dialog-answer comes after the element"),
        (&["press", "--accept-dialog", "Return", "e5"], "is not a key"),
        (&["press", "--accept-dialog", "Return"], "press needs a key"),
        (&["type", "--accept-dialog", "e5", "x"], "comes after the element"),
        (&["type", "e5", "--accept-dialog", "x"], "type needs a reference and one text"),
        (&["type", "e5", "--accept-dialog=Sure?", "x"], "type needs a reference and one text"),
        (&["click", "e5", "--accept-dialog", "Are", "you", "sure"], ""),
        // A variable that is not set.
        (&["click", "e5", "--accept-dialog", ""], "the text of --accept-dialog is empty"),
        (&["click", "e5", "--accept-dialog="], "the text of --accept-dialog is empty"),
        (&["click", "e5", "--accept-dialog", "--accept-dialog"], "goes with a command once"),
        (&["click", "e5", "--dialog-answer"], "--dialog-answer needs the text to enter, in quotes"),
        (&["click", "e5", "--dialog-answer", "--accept-dialog"], "--dialog-answer needs its text, in quotes; when --accept-dialog is that, write --dialog-answer=--accept-dialog"),
        (&["click", "e5", "--dialog-answer", "a\nb"], "--dialog-answer takes up to 500 characters in one line"),
        (&["open", "a.test", "--accept-dialog"], "--accept-dialog and --dialog-answer go with click, press and type only"),
        (&["hover", "e5", "--accept-dialog", "Sure?"], "go with click, press and type only"),
        (&["read", "--accept-dialog"], ""),
        (&["status", "--accept-dialog"], ""),
        (&["wait", "--accept-dialog"], ""),
    ] {
        let e = parsed(list).expect_err(&format!("{list:?}"));
        assert!(e.contains(why), "{list:?}: {e}");
    }
}

#[test]
fn a_step_of_a_flow_keeps_what_it_says() {
    let mut p = in_chrome();
    p.run(2, parsed(&["click", "e5", "--accept-dialog", "Sure?", "--dialog-answer", "abc"]).unwrap());
    p.answer_eval(told("Send", None));
    assert_eq!(p.asks(Dialog::Confirm, "Sure?"), Some(OK));
    p.rests();
    p.run(3, Command::Recorded(None, None));
    let json = p.said(3).strip_prefix("ok\n").unwrap().to_string();
    let draft: webflow::Draft = serde_json::from_str(&json).unwrap();
    let says = Dialogs { accept: true, only: Some("Sure?".into()), answer: Some("abc".into()) };
    assert_eq!(draft.flow.steps[1].dialogs, Some(says));
    assert_eq!(draft.notes, ["step 2 enters “abc” when the page asks for a text; that is kept in the flow as it is"]);
    // And says it when it is run.
    let order = webflow::Order { step: draft.flow.steps[1].clone(), text: None, files: Vec::new(), looks: false };
    p.run(4, parse_command(&order.words().unwrap()).unwrap());
    p.answer_eval(json!({ "found": [traits("Send", None)], "over": false, "near": [], "next": 9 }));
    p.answer_eval(told("Send", None));
    assert_eq!(p.asks(Dialog::Confirm, "Sure?"), Some(OK));
    p.rests();
    assert!(p.said(4).contains("\nnote  the page asked “Sure?”; answered OK"), "{}", p.said(4));
}
