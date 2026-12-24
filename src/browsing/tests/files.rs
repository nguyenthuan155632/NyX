use super::*;

/// Element 5 is clicked with `list`, as the person allowed; ticket 3 waits.
fn clicked_with(list: &[&str]) -> Pane {
    let mut p = Pane::open();
    p.run(2, with_files(Command::Click(5), list));
    p.answer_eval(button());
    p.run(3, Command::Wait(Some(1)));
    p.answer(Answer::Once);
    p.answer_eval(button());
    assert!(p.ran(pagescript::click(5)));
    p
}

#[test]
fn files_are_given_once_the_person_allows_it() {
    let mut p = Pane::open();
    p.run(2, with_files(Command::Click(5), &["/w/a.png"]));
    p.answer_eval(button());
    assert_eq!(p.said(2), "needs-permission p1  give “a.png” to docs.nyx.test");
    assert!(!p.ran(pagescript::click(5)));
    let ask = Ask::Files { id: 5, name: "Upload".into(), at: None, files: files(&["/w/a.png"]), host: HOST.into() };
    assert_eq!(p.prompt().map(|p| &p.ask), Some(&ask));
    assert_eq!(p.log()[1], (Verb::Ask, "give “a.png” to docs.nyx.test", "waiting for you"));
    p.run(3, Command::Wait(Some(1)));
    // Never for good.
    p.answer(Answer::Always);
    assert!(p.out.is_empty() && p.prompt().is_some());
    p.answer(Answer::Once);
    // It is looked at again: it may do something else by now.
    assert!(p.ran(pagescript::describe(5)) && !p.ran(pagescript::click(5)));
    p.answer_eval(button());
    assert!(p.ran(pagescript::click(5)));
    assert_eq!(p.asks_files(HOST, false, false), Some(files(&["/w/a.png"])));
    assert!(p.silent());
    // Only once.
    assert_eq!(p.asks_files(HOST, false, false), None);
    assert!(p.silent());
    let tag = p.page.job.as_ref().and_then(|job| if let Stage::Press(tag) = job.stage { Some(tag) } else { None });
    p.answer_tag(tag.unwrap(), done());
    p.pass(400);
    assert_eq!(p.said(3), "ok  “Surface”, clicked e5 “Upload”, gave “a.png” to docs.nyx.test\nnote  the page asked for files once more, and got none");
    // The next click asks anew.
    p.run(4, with_files(Command::Click(5), &["/w/a.png"]));
    p.answer_eval(button());
    assert_eq!(p.said(4), "needs-permission p2  give “a.png” to docs.nyx.test");
    p.run(5, Command::Wait(Some(2)));
    p.answer(Answer::Deny);
    assert_eq!(p.said(5), DENIED);
    assert!(p.page.job.is_none());
}

#[test]
fn files_the_page_does_not_ask_for_are_dropped_with_the_step() {
    let mut p = clicked_with(&["/w/a.png", "/w/b.png"]);
    p.answer_eval(done());
    p.pass(400);
    assert_eq!(p.said(3), "ok  “Surface”, clicked e5 “Upload”\nnote  the page asked for no file, so “a.png”, “b.png” were not given");
    assert_eq!(p.asks_files(HOST, true, false), None);
    // The next step without files is told how.
    p.run(4, Command::Click(5));
    p.answer_eval(button());
    assert_eq!(p.asks_files(HOST, true, false), None);
    assert_eq!(
        p.said(4),
        "error  the page asked for a file, which only the person can choose, once they take over; or click it again with --file PATH"
    );
}

#[test]
fn files_go_only_to_what_was_allowed() {
    let two = ["/w/a.png", "/w/b.png"];
    for (list, host, many, folders, says) in [
        (&two[..], HOST, false, false, "error  the page takes one file, so it got none of the 2"),
        (&two[..1], HOST, true, true, "error  the page asked for a file, which only the person can choose, once they take over"),
        (&two[..1], "ads.test", false, false, "error  a page of ads.test inside this one asked for the file, which was for docs.nyx.test, so it got none"),
    ] {
        let mut p = clicked_with(list);
        assert_eq!(p.asks_files(host, many, folders), None);
        assert_eq!(p.said(3), says);
        assert_eq!(p.asks_files(HOST, true, false), None, "the step is over");
    }
    assert_eq!(clicked_with(&two).asks_files(HOST, true, false), Some(files(&two)));
    // Gone, or a link to another one by now.
    for (find, says) in [(Err("/w/a.png: there is no such file".to_string()), "no such file"), (Ok("/w/key".into()), "another file now")] {
        let mut p = clicked_with(&two[..1]);
        p.out = p.page.files_asked(9, HOST, false, false, |_| find.clone(), p.now);
        assert_eq!(p.got(), None);
        assert!(p.said(3).starts_with("error  /w/a.png: ") && p.said(3).contains(says), "{:?}", p.out);
    }
}

#[test]
fn files_are_dropped_by_another_page_and_by_taking_over() {
    let mut p = clicked_with(&["/w/a.png"]);
    p.answer_eval(done());
    p.comes("https://docs.nyx.test/next", "Next");
    assert_eq!(p.asks_files(HOST, false, false), None);
    assert!(p.said(3).starts_with("error  the page asked for a file"));
    let mut p = clicked_with(&["/w/a.png"]);
    p.take_over();
    assert_eq!(p.said(3), "paused  the person took over, e5 may or may not have been pressed; read the page");
    p.hand_back();
    p.answer_eval(changes(&[], None));
    assert_eq!(p.asks_files(HOST, false, false), None);
    // Given by then: the agent hears of it.
    let mut p = clicked_with(&["/w/a.png"]);
    assert!(p.asks_files(HOST, false, false).is_some());
    p.take_over();
    assert_eq!(p.said(3), "paused  the person took over, e5 may or may not have been pressed; read the page\nnote  gave “a.png” to docs.nyx.test");
    // The prompt goes with its page.
    let mut p = Pane::open();
    p.run(2, with_files(Command::Click(5), &["/w/a.png"]));
    p.answer_eval(button());
    p.run(3, Command::Wait(Some(1)));
    p.comes("https://docs.nyx.test/next", "Next");
    assert!(p.prompt().is_none());
}

#[test]
fn a_file_given_late_in_the_step_is_waited_for() {
    let mut p = clicked_with(&["/w/a.png"]);
    p.changes = true;
    p.answer_eval(done());
    p.pass(100);
    assert!(p.asks_files(HOST, false, false).is_some() && p.silent());
    // What it sends then is the step's doing.
    p.pass(20);
    p.fetches(&[load(1, p.now, None)]);
    p.changes = false;
    p.pass(1000);
    assert!(p.silent());
    p.fetches(&[load(1, p.now - Duration::from_millis(500), Some(p.now))]);
    p.pass(1000);
    assert_eq!(p.said(3), "ok  “Surface”, clicked e5 “Upload”, gave “a.png” to docs.nyx.test");
}

#[test]
fn a_click_with_files_still_asks_all_that_one_without_does() {
    // A button that sends its form: the files first, then the form.
    let mut p = Pane::open();
    p.run(2, with_files(Command::Click(5), &["/w/a.png"]));
    p.answer_eval(form("https://docs.nyx.test/report"));
    assert!(p.said(2).starts_with("needs-permission p1  give") && p.out.contains(&Effect::Acts));
    p.run(3, Command::Wait(Some(1)));
    p.answer(Answer::Once);
    p.answer_eval(form("https://docs.nyx.test/report"));
    assert_eq!(p.said(3), "needs-permission p2  submit form");
    assert!(!p.ran(pagescript::click(5)));
    p.answer(Answer::Once);
    assert!(p.ran(pagescript::click(5)));
    assert!(p.asks_files(HOST, false, false).is_some());
    // A link to a new site takes no file along.
    let mut p = Pane::open();
    p.run(2, with_files(Command::Click(5), &["/w/a.png"]));
    p.answer_eval(link("News", "https://other.test/x"));
    assert_eq!(p.said(2), "error  e5 leads to other.test, which has to be opened without --file");
}

/// Something with no reference is clicked at 1,2 of a page that shows
/// 896x721, and the person allowed it. The page has not its room back.
fn allowed_at_a_point(target: serde_json::Value, list: &[&str]) -> (Pane, u64) {
    let mut p = Pane::open();
    p.run(2, with_files(Command::ClickAt(1.0, 2.0), list));
    let mut target = there(target, Some("canvas"));
    target["size"] = json!([896, 721]);
    p.answer_eval(target);
    assert!(p.said(2).starts_with("needs-permission p1  "));
    p.run(3, Command::Wait(Some(1)));
    p.hindered = true;
    p.answer(Answer::Once);
    let tag = p.tag_of("aimAt");
    assert!(p.ran(pagescript::aim_at(tag, 14, (1.0, 2.0), (896.0, 721.0))));
    // Something else is there until then: nothing is asked of it.
    p.answer_tag(tag, json!({ "holds": false }));
    p.pass(500);
    assert!(p.silent() && !p.ran(pagescript::describe_again(14, 1.0, 2.0)) && !p.ran(pagescript::click_at(14, 1.0, 2.0)));
    (p, tag)
}

#[test]
fn a_click_at_a_point_lands_once_the_page_has_its_room_back() {
    let (mut p, tag) = allowed_at_a_point(button(), &["/w/a.png"]);
    p.out = p.page.holds(tag, false, p.now);
    assert!(p.ran(pagescript::describe_again(14, 1.0, 2.0)));
    p.answer_eval(there(button(), Some("canvas")));
    assert!(p.ran(pagescript::click_at(14, 1.0, 2.0)));
    let click = p.tag_of("click");
    assert_eq!(p.asks_files(HOST, false, false), Some(files(&["/w/a.png"])));
    p.answer_tag(click, done());
    p.pass(400);
    assert_eq!(p.said(3), "ok  “Surface”, clicked <canvas> at 1,2, gave “a.png” to docs.nyx.test");
    // The same for a form, which is not described again.
    let (mut p, tag) = allowed_at_a_point(form("https://docs.nyx.test/report"), &[]);
    p.out = p.page.holds(tag, false, p.now);
    assert!(p.ran(pagescript::click_at(14, 1.0, 2.0)) && !p.ran(pagescript::describe_again(14, 1.0, 2.0)));
    // It never means the same again.
    let (mut p, _) = allowed_at_a_point(button(), &["/w/a.png"]);
    p.pass(AIMS.as_millis() as u64);
    let why = "something else is at 1,2 now, so nothing was clicked; look at it again";
    p.answer_tag(p.tag_of("missed"), json!({ "error": why }));
    assert_eq!(p.said(3), format!("error  {why}"));
    assert_eq!(p.asks_files(HOST, false, false), None);
}

#[test]
fn files_of_a_click_are_parsed() {
    let parse = |list: &[&str]| parse_command(&words(list));
    let one = with_files(Command::Click(5), &["/w/a.png"]);
    assert_eq!(parse(&["click", "e5", "--file", "/w/a.png"]), Ok(one.clone()));
    assert_eq!(parse(&["click", "--file=/w/a.png", "e5"]), Ok(one.clone()));
    assert_eq!(parse(&["click", "--at", "1,2", "--file", "/w/a", "--file", "/w/b"]), Ok(with_files(Command::ClickAt(1.0, 2.0), &["/w/a", "/w/b"])));
    let all = parse(&["click", "e5", "--read", "--file", "/w/a.png", "--until-text", "--file"]);
    assert_eq!(all, Ok(and_read(until(one, Until::Text("--file".into())))));
    for bad in [&["click", "e5", "--file"][..], &["click", "e5", "--file", ""], &["click", "e5", "--file", "a.png"], &["click", "--file", "/w/a"]] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
    assert_eq!(parse(&["press", "Return", "--file", "/w/a"]), Err("--file goes with click only".into()));
    assert_eq!(parse(&["type", "e4", "--file"]), Ok(Command::Type(4, "--file".into())));
}

#[test]
fn only_a_file_that_can_be_read_is_given() {
    let dir = std::env::temp_dir().join(format!("nyx-sendable-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let real = dir.canonicalize().unwrap().join("a.png");
    std::fs::write(&real, "x").unwrap();
    let link = dir.join("link.png");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&real, &link).unwrap();
    // The person is to see the file that is sent, not a link to it.
    assert_eq!(sendable(&link), Ok(real.clone()));
    assert!(sendable(&dir).unwrap_err().contains("is a folder"));
    assert!(sendable(&dir.join("none")).unwrap_err().ends_with("none: there is no such file"));
    assert!(sendable(Path::new("/dev/null")).unwrap_err().contains("no regular file"));
    let more = |file: &Path| More { files: vec![file.into()], ..More::default() }.found();
    assert_eq!(more(&link).map(|m| m.files), Ok(vec![real]));
    assert!(more(&dir).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_password_is_asked_for_every_time_and_never_shown() {
    let mut p = Pane::open();
    for (ticket, prompt) in [(2, 1), (4, 2)] {
        p.run(ticket, Command::Type(7, "correct horse!".into()));
        assert!(!format!("{:?}", p.log()).contains("horse"));
        p.answer_eval(field("Password", true));
        assert_eq!(p.said(ticket), format!("needs-permission p{prompt}  type into a password field"));
        let ask = Ask::Password { id: 7, name: "Password".into(), key: None, chars: 14, host: "docs.nyx.test".into() };
        assert_eq!(p.prompt().map(|p| &p.ask), Some(&ask));
        p.answer(Answer::Always);
        assert!(p.out.is_empty());
        p.run(ticket + 1, Command::Wait(Some(prompt)));
        p.answer(Answer::Once);
        assert!(p.ran(pagescript::fill(7, "correct horse!", true)));
        p.answer_eval(done());
        p.pass(150);
        assert_eq!(p.said(ticket + 1), "ok");
        assert_eq!(p.log().last(), Some(&(Verb::Type, "14 hidden characters into e7 Password", "ok")));
    }
    assert!(!format!("{:?}", p.log()).contains("horse"));
}
