use super::*;

#[test]
fn an_agents_download_is_asked_about_and_told_when_it_is_saved() {
    let mut p = Pane::open();
    p.run(2, Command::Open("https://docs.nyx.test/report.pdf".into()));
    p.sends_file(5);
    assert_eq!(p.said(2), "needs-permission p1  download “report.pdf” from files.test");
    assert!(downloads(&p).is_empty());
    p.answer(Answer::Always);
    assert!(p.prompt().is_some() && p.out.is_empty(), "never for good");
    p.run(3, Command::Wait(Some(1)));
    p.answer(Answer::Once);
    assert_eq!(downloads(&p), [(5, true)]);
    assert!(p.silent());
    // The page is free meanwhile.
    p.run(4, Command::Read(vec![]));
    p.answer_eval(snapshot(1, 4, "Surface"));
    assert!(p.said(4).starts_with("ok"));
    p.run(6, Command::Wait(None));
    p.out = p.page.downloaded(5, Ok(Path::new("/Users/me/Downloads/report.pdf")), p.now);
    for ticket in [3, 6] {
        assert_eq!(p.said(ticket), "ok  saved /Users/me/Downloads/report.pdf");
    }
    assert_eq!(p.log().iter().filter(|l| **l == (Verb::Ask, "download “report.pdf”", "saved")).count(), 1);
    p.run(7, Command::Wait(Some(1)));
    assert_eq!(p.said(7), "ok  saved /Users/me/Downloads/report.pdf", "also later");
}

#[test]
fn a_plain_wait_tells_of_a_prompt_that_is_open_or_opens() {
    let mut p = Pane::open();
    p.run(2, Command::Click(5));
    p.answer_eval(form("https://docs.nyx.test/report"));
    p.answer(Answer::Once);
    // The step it allowed is waited for, until the page asks for more.
    p.run(3, Command::Wait(None));
    p.run(4, Command::Wait(Some(1)));
    assert!(p.silent());
    p.out = p.page.permission(9, "docs.nyx.test".into(), Permission::Camera, p.now);
    assert_eq!(p.said(3), "needs-permission p2  use your camera");
    assert!(p.replies(4).is_empty(), "it waits for p1");
    p.run(6, Command::Status);
    assert_eq!(p.said(6), "needs-permission p2  use your camera");
    p.run(5, Command::Wait(None));
    assert_eq!(p.said(5), "needs-permission p2  use your camera");
    // Its number can be waited for as any other's.
    p.run(7, Command::Wait(Some(2)));
    assert!(p.silent());
    p.answer(Answer::Once);
    assert_eq!(p.said(7), "ok  the page may use your camera");
    p.run(8, Command::Wait(Some(2)));
    assert_eq!(p.said(8), "ok  the page may use your camera", "also later");

    // The page offers a file after the site was allowed.
    let mut p = Pane::open();
    p.sends_file(5);
    p.run(2, Command::Wait(None));
    assert_eq!(p.said(2), "needs-permission p1  download “report.pdf” from files.test");
    assert!(p.prompt().is_some(), "it stays open");
    // One that waits for a file hears of the next.
    p.answer(Answer::Once);
    p.run(3, Command::Wait(None));
    p.run(4, Command::Wait(Some(1)));
    assert!(p.silent());
    p.sends_file(6);
    assert_eq!(p.said(3), "needs-permission p2  download “report.pdf” from files.test");
    assert!(p.replies(4).is_empty(), "it waits for the file");
    // Answered once, never again.
    p.out = p.page.downloaded(5, Ok(Path::new("/tmp/report.pdf")), p.now);
    assert_eq!(p.said(4), "ok  saved /tmp/report.pdf");
    assert!(p.replies(3).is_empty());
}

#[test]
fn a_plain_wait_tells_of_a_dialog_that_opens() {
    let says = "ok  the page shows a dialog that only the person can answer: “Sure?”";
    let mut p = Pane::open();
    p.sends_file(5);
    p.answer(Answer::Once);
    p.run(2, Command::Wait(None));
    p.run(3, Command::Wait(Some(1)));
    p.out = p.page.dialog(Some("Sure?"), p.now);
    assert_eq!(p.said(2), says);
    assert!(p.replies(3).is_empty());
    p.run(4, Command::Wait(None));
    assert_eq!(p.said(4), says);
    // While the person has the page, the hand back is what is waited
    // for: its dialogs and prompts are theirs.
    p.page.dialog(None, p.now);
    p.take_over();
    p.run(5, Command::Wait(None));
    p.out = p.page.dialog(Some("Sure?"), p.now);
    assert!(p.silent());
    p.out = p.page.permission(9, "docs.nyx.test".into(), Permission::Camera, p.now);
    assert!(p.silent());
    p.run(6, Command::Status);
    assert_eq!(p.said(6), "paused  the person has the page");
}

#[test]
fn a_wait_for_what_the_page_asks_ends_with_it() {
    let mut p = Pane::open();
    p.out = p.page.permission(9, "docs.nyx.test".into(), Permission::Camera, p.now);
    p.run(2, Command::Wait(Some(1)));
    p.run(3, Command::Wait(Some(1)));
    p.page.forget(3, p.now);
    p.answer(Answer::Deny);
    assert!(p.said(2).starts_with("denied") && p.replies(3).is_empty());
    p.out = p.page.permission(10, "docs.nyx.test".into(), Permission::Location, p.now);
    p.run(4, Command::Wait(Some(2)));
    p.out = p.page.withdrawn(10);
    assert!(p.said(4).starts_with("stale-ref"));
    p.out = p.page.permission(11, "docs.nyx.test".into(), Permission::Location, p.now);
    p.run(5, Command::Wait(Some(3)));
    p.out = p.page.committed(p.now);
    assert!(p.said(5).starts_with("stale-ref"));
    p.out = p.page.permission(12, "docs.nyx.test".into(), Permission::Location, p.now);
    p.run(6, Command::Wait(Some(4)));
    p.out = p.page.leave("the page was closed", p.now);
    assert_eq!(p.said(6), "error  the page was closed");
}

#[test]
fn a_download_can_be_refused_or_break_off() {
    let mut p = Pane::open();
    p.sends_file(5);
    p.sends_file(6);
    assert_eq!(downloads(&p), [(6, false)], "one question at a time");
    p.run(2, Command::Wait(Some(1)));
    p.answer(Answer::Deny);
    assert!(p.said(2).starts_with("denied"));
    assert_eq!(downloads(&p), [(5, false)]);
    p.sends_file(7);
    assert_eq!(downloads(&p), [(7, false)], "a page that keeps on does not ask");
    assert!(p.prompt().is_none());
    let mut p = Pane::open();
    p.sends_file(5);
    p.run(2, Command::Wait(Some(1)));
    p.out = p.page.downloaded(5, Err("The network went"), p.now);
    assert_eq!(p.said(2), "error  the file was not downloaded: The network went");
    assert!(p.prompt().is_none());
}

#[test]
fn a_download_that_comes_during_a_step_is_asked_after_it() {
    let mut p = Pane::open();
    p.run(2, Command::Read(vec![]));
    let read = p.tag_of("");
    p.sends_file(5);
    assert!(p.prompt().is_none() && p.silent());
    p.answer_tag(read, snapshot(1, 4, "Surface"));
    assert!(p.said(2).starts_with("ok"));
    assert!(matches!(p.prompt().unwrap().ask, Ask::Download { .. }));
    p.run(3, Command::Wait(Some(1)));
    p.take_over();
    assert_eq!(p.said(3), "paused  the person took over, “report.pdf” was not downloaded");
    assert_eq!(downloads(&p), [(5, false)]);
}

#[test]
fn a_dialog_is_told_to_the_agent_and_ends_its_step() {
    let mut p = Pane::open();
    let says = "the page shows a dialog that only the person can answer: “Are you sure?”";
    p.run(2, Command::Click(1));
    p.out = p.page.dialog(Some("Are\nyou sure?"), p.now);
    assert_eq!(p.said(2), format!("error  {says}; e1 was not pressed"));
    assert!(p.page.view().dialog);
    for (ticket, command, note) in [(3, Command::Read(vec![]), String::new()), (4, Command::Click(1), format!("\n{NOT_DONE}"))] {
        p.run(ticket, command);
        assert_eq!(p.said(ticket), format!("error  {says}{note}"));
    }
    p.run(5, Command::Status);
    assert_eq!(p.said(5), format!("ok  {says}, claude drives"));
    // Going somewhere else is always possible.
    p.run(6, Command::Open("https://docs.nyx.test/b".into()));
    assert_eq!(p.loads(), ["https://docs.nyx.test/b"]);
    p.out = p.page.dialog(None, p.now);
    assert!(!p.page.view().dialog && p.silent());
    p.out = p.page.dialog(Some("Hi"), p.now);
    assert!(p.said(6).starts_with("loading  the page shows a dialog"));
    p.page.dialog(None, p.now);
    p.run(7, Command::Click(1));
    p.answer_eval(link("Delete", URL));
    p.out = p.page.dialog(Some("Sure?"), p.now);
    assert!(p.said(7).starts_with("ok  the page shows a dialog"), "it was pressed");
}

#[test]
fn what_a_step_was_to_lead_to_is_not_told_as_there_when_something_else_came() {
    let step = |p: &mut Pane| {
        p.run(2, parse_command(&words(&["click", "e1", "--until-text", "Done"])).unwrap());
        p.answer_eval(link("Delete", URL));
    };
    let mut p = Pane::open();
    step(&mut p);
    p.out = p.page.dialog(Some("Sure?"), p.now);
    assert!(p.said(2).starts_with("error  the page shows a dialog") && p.said(2).ends_with("\nnote  the step itself was done: clicked e1"), "{}", p.said(2));
    // A file: the step still waits for its text, and says both.
    let mut p = in_chrome();
    step(&mut p);
    let tag = p.tag_of("click");
    p.sends_file(9);
    assert!(p.silent() && p.page.saving.len() == 1, "{:?}", p.out);
    p.answer_tag(tag, done());
    for _ in 0..80 {
        if p.page.job.is_none() {
            break;
        }
        p.pass(500);
    }
    assert!(p.said(2).starts_with("timed-out  ") && p.said(2).contains("downloading “report.pdf”"), "{:?}", p.out);
}
