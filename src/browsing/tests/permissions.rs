use super::*;

#[test]
fn in_chrome_an_agent_acts_without_a_question() {
    let mut p = in_chrome();
    // A form, a password, files, another site.
    p.run(2, Command::Click(5));
    p.answer_eval(form("https://pay.example/send"));
    assert!(p.ran(pagescript::click(5)) && p.prompt().is_none() && p.silent());
    p.answer_eval(done());
    p.pass(400);
    assert_eq!(p.said(2), "ok  “Surface”, clicked e5 “Send report”");
    p.run(3, Command::Type(7, "correct horse!".into()));
    p.answer_eval(field("Password", true));
    assert!(p.ran(pagescript::fill(7, "correct horse!", true)));
    p.answer_eval(done());
    p.pass(150);
    assert_eq!(p.said(3), "ok");
    assert!(!format!("{:?}", p.log()).contains("horse"), "still never shown");
    p.run(4, with_files(Command::Click(5), &["/w/a.png"]));
    p.answer_eval(button());
    assert!(p.ran(pagescript::click(5)));
    assert_eq!(p.asks_files(HOST, false, false), Some(files(&["/w/a.png"])));
    let tag = p.page.job.as_ref().and_then(|job| if let Stage::Press(tag) = job.stage { Some(tag) } else { None });
    p.answer_tag(tag.unwrap(), done());
    p.pass(400);
    assert_eq!(p.said(4), "ok  “Surface”, clicked e5 “Upload”, gave “a.png” to docs.nyx.test");
    p.run(5, Command::Open("https://new.example/".into()));
    assert_eq!(p.loads(), ["https://new.example/"]);
    p.arrive("https://new.example/", "New");
    p.answer_eval(snapshot(1, 4, "New"));
    assert!(p.said(5).starts_with("ok  “New”"));
    assert!(p.page.view().prompt.is_none() && p.page.prompts == 0);
    // No list of sites goes to the view, which would hold it to nothing.
    assert!(!p.out.iter().any(|e| matches!(e, Effect::Guard(Some(_)))));
    // Only the web, all the same.
    p.run(6, Command::Open("file:///etc/hosts".into()));
    assert!(p.said(6).starts_with("error"), "{}", p.said(6));
}

#[test]
fn in_chrome_only_what_the_agent_does_counts() {
    // A file its click led to.
    let mut p = in_chrome();
    p.run(2, Command::Click(1));
    p.answer_eval(button());
    p.answer_eval(done());
    p.out = p.page.download(7, "a.pdf", HOST, false, p.now, p.now).unwrap();
    assert_eq!(downloads(&p), [(7, true)]);
    assert_eq!(p.said(2), "ok  downloading “a.pdf”; nyx web wait p1 says where it is saved");
    p.run(3, Command::Wait(Some(1)));
    p.out = p.page.downloaded(7, Ok(Path::new("/d/a.pdf")), p.now);
    assert_eq!(p.said(3), "ok  saved /d/a.pdf");
    // One the page sends by itself, and files it wants by itself.
    p.pass(60_000);
    p.out = p.page.download(8, "b.pdf", HOST, false, p.now, p.now).unwrap();
    assert_eq!(downloads(&p), [(8, false)]);
    assert_eq!(p.asks_files(HOST, false, false), None);
    // A permission.
    p.out = p.page.permission(9, HOST.into(), Permission::Location, p.now);
    assert_eq!(permits(&p), [(9, false, false)]);
    assert!(p.prompt().is_none());
    p.run(4, Command::Status);
    let said = p.said(4);
    for what in ["the page sent “b.pdf” by itself, so it was not saved", "the page wanted to know where you are, which no page may here"] {
        assert!(said.contains(&format!("\nnote  {what}")), "{what} in {said}");
    }
    // Told once.
    p.run(5, Command::Status);
    assert_eq!(p.said(5).lines().filter(|l| l.starts_with("note")).count(), 1, "{}", p.said(5));
}

#[test]
fn in_chrome_a_dialog_is_dismissed_and_told_only_while_an_agent_drives() {
    use crate::webview::browser::Dialog;
    let mut p = in_chrome();
    assert!(p.page.dismisses(Dialog::Confirm, "Delete\nit?"));
    assert!(!p.page.dismisses(Dialog::Leave, "x"), "its own page goes on");
    p.run(2, Command::Status);
    assert!(p.said(2).contains("\nnote  the page asked “Delete it?”, and was answered Cancel"), "{}", p.said(2));
    p.take_over();
    assert!(!p.page.dismisses(Dialog::Confirm, "Yours?"), "the person's to answer");
    p.run(3, Command::Read(vec![]));
    assert_eq!(p.said(3), "paused  the person has the page");
    p.run(4, Command::Click(1));
    assert!(p.said(4).starts_with("paused"));
    // In WebKit it is the person's, whoever drives.
    assert!(!Pane::open().page.dismisses(Dialog::Confirm, "Sure?"));
}

/// The prompts of WebKit's pages go by the page, and by nothing else: there
/// is no setting a page could be made with, or be given later.
#[test]
fn webkit_asks_as_ever_whatever_the_setting_says() {
    let config: crate::config::Browser = toml::from_str("agent_engine = \"chrome\"").unwrap();
    assert_eq!(config.agent_engine, Engine::Chrome);
    let mut p = Pane::open();
    assert_eq!(p.page.view().engine, Engine::WebKit);
    p.run(2, Command::Click(5));
    p.answer_eval(form("https://docs.nyx.test/report"));
    assert_eq!(p.said(2), "needs-permission p1  submit form");
    p.answer(Answer::Deny);
    p.run(3, Command::Type(7, "secret".into()));
    p.answer_eval(field("Password", true));
    assert_eq!(p.said(3), "needs-permission p2  type into a password field");
    p.answer(Answer::Deny);
    p.run(4, with_files(Command::Click(5), &["/w/a.png"]));
    p.answer_eval(button());
    assert_eq!(p.said(4), "needs-permission p3  give “a.png” to docs.nyx.test");
    p.answer(Answer::Deny);
    // Named with the command it changes nothing of the page either.
    p.run(5, Command::In(Box::new(Command::Open("https://other.example/".into())), Engine::Chrome));
    assert_eq!(p.said(5), "needs-permission p4  open other.example");
    assert!(p.loads().is_empty());
    p.answer(Answer::Deny);
    p.out = p.page.download(7, "a.pdf", HOST, false, p.now, p.now).expect("asked");
    assert_eq!(downloads(&p), [], "waits for the person");
    assert!(p.prompt().is_some());
}

#[test]
fn an_open_may_name_its_engine() {
    let parse = |words: &[&str]| parse_command(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>());
    let of = |words: &[&str]| parse(words).unwrap().first();
    assert_eq!(of(&["open", "a.test"]), (Command::Open("a.test".into()), More::default()));
    for (words, engine) in [(&["open", "--chrome", "a.test"][..], Engine::Chrome), (&["open", "a.test", "--webkit", "--read"], Engine::WebKit)] {
        let (command, more) = of(words);
        assert_eq!((command, more.engine), (Command::Open("a.test".into()), Some(engine)));
    }
    assert!(parse(&["open", "--chrome", "--webkit", "a.test"]).is_err());
    assert!(parse(&["click", "e1", "--chrome"]).is_err());
    // Typed text is text.
    assert_eq!(parse(&["type", "e1", "--chrome"]).unwrap(), Command::Type(1, "--chrome".into()));
}

fn permits(p: &Pane) -> Vec<(u64, bool, bool)> {
    p.out.iter().filter_map(|e| if let Effect::Permit { id, allow, keep, .. } = e { Some((*id, *allow, *keep)) } else { None }).collect()
}

#[test]
fn what_a_page_wants_to_use_is_the_persons_to_say_and_stops_no_step() {
    let all = shared();
    let mut p = Pane::open_with(&all);
    p.run(2, Command::Read(vec![]));
    let read = p.tag_of("");
    p.wants(10, Permission::Camera);
    assert!(p.silent());
    p.wants(11, Permission::Location);
    let ask = Ask::Permission { host: "meet.test".into(), what: "use your camera" };
    assert_eq!(p.prompt().map(|p| &p.ask), Some(&ask), "the first");
    p.answer_tag(read, snapshot(1, 4, "Surface"));
    assert!(p.said(2).starts_with("ok"), "the step went on");
    p.answer(Answer::Always);
    assert_eq!(permits(&p), [(10, true, true)]);
    assert!(!all.hosts.contains("meet.test"), "agents may not open it for that");
    // Allowed too soon does nothing.
    let id = p.prompt().unwrap().id;
    p.page.seen(id, p.now);
    assert!(p.page.answer(Answer::Once, id, p.now).is_empty());
    p.answer(Answer::Deny);
    assert_eq!(permits(&p), [(11, false, false)]);
    assert!(p.prompt().is_none());
    assert_eq!(p.log().iter().map(|l| l.2).filter(|n| *n == "always allowed" || *n == "not allowed").count(), 2);
    // Refused: not asked again until another page is there.
    p.wants(12, Permission::Location);
    assert_eq!(permits(&p), [(12, false, false)]);
    p.arrive("https://docs.nyx.test/other", "Other");
    p.wants(13, Permission::Location);
    assert!(p.prompt().is_some() && permits(&p).is_empty());
    p.out = p.page.withdrawn(13);
    assert!(p.prompt().is_none());
    p.wants(14, Permission::Notifications);
    assert_eq!(permits(&p), [(14, false, false)]);
    p.wants(15, Permission::Microphone);
    p.arrive("https://docs.nyx.test/third", "Third");
    assert!(p.prompt().is_none(), "gone with its page");
}

#[test]
fn a_prompt_of_the_agent_goes_before_what_the_page_wants() {
    let mut p = Pane::open();
    p.wants(10, Permission::Camera);
    let camera = p.prompt().unwrap().id;
    p.page.seen(camera, p.now);
    asked_to_submit(2, &mut p);
    assert_ne!(p.prompt().unwrap().id, camera);
    p.answer(Answer::Deny);
    assert_eq!(p.prompt().unwrap().id, camera);
    assert!(p.page.answer(Answer::Once, camera, p.now).is_empty(), "it was hidden: to be read again");
    p.answer(Answer::Once);
    assert_eq!(permits(&p), [(10, true, false)]);
}

#[test]
fn a_person_is_asked_only_about_files_they_did_not_click_for() {
    let mut p = persons();
    assert!(sends(&mut p, 1, false), "the first");
    for id in 2..60 {
        p.page.touched(p.now);
        assert!(sends(&mut p, id, true), "clicked for");
    }
    assert!(!sends(&mut p, 60, false) && downloads(&p).is_empty());
    let ask = Ask::Download { name: "report.pdf".into(), host: "files.test".into(), by_page: true };
    assert_eq!(p.prompt().map(|p| &p.ask), Some(&ask));
    p.answer(Answer::Always);
    assert!(p.out.is_empty() && p.prompt().is_some(), "never for good");
    p.run(70, Command::Wait(Some(p.prompt().unwrap().id)));
    p.answer(Answer::Once);
    assert_eq!(downloads(&p), [(60, true)]);
    assert!(p.silent(), "the file is what is waited for");
    p.out = p.page.downloaded(60, Ok(Path::new("/tmp/report.pdf")), p.now);
    assert_eq!(p.said(70), "ok  saved /tmp/report.pdf");
    // Going on to another page by itself is no way round.
    p.arrive("https://docs.nyx.test/again", "Again");
    assert!(!sends(&mut p, 61, false));
    p.out = p.page.committed(p.now);
    assert_eq!((downloads(&p), p.prompt()), (vec![(61, false)], None), "gone with its page");
    // The person going there is.
    p.page.touched(p.now);
    p.arrive("https://docs.nyx.test/other", "Other");
    assert!(sends(&mut p, 62, false) && !sends(&mut p, 63, false));
    // It broke off before the answer.
    p.out = p.page.downloaded(63, Err("The network went"), p.now);
    assert!(p.prompt().is_none());
}

#[test]
fn a_frame_of_another_site_always_asks_for_its_files() {
    let mut p = persons();
    assert!(!sends(&mut p, 1, true));
    assert!(p.prompt().is_some());
    // Refused, with all in line and all to come.
    assert!(!sends(&mut p, 2, false) && !sends(&mut p, 3, false));
    p.answer(Answer::Deny);
    assert_eq!(downloads(&p), [(1, false), (2, false), (3, false)]);
    assert!(!sends(&mut p, 4, false));
    assert_eq!((downloads(&p), p.prompt()), (vec![(4, false)], None));
    p.page.touched(p.now);
    assert!(sends(&mut p, 5, false), "but one clicked for");
}

#[test]
fn a_page_sends_only_so_many_files_by_itself() {
    let mut p = persons();
    assert!(sends(&mut p, 0, false));
    for id in 1..MOST_FILES as u64 {
        assert!(!sends(&mut p, id, false) && downloads(&p).is_empty());
    }
    assert!(!sends(&mut p, 100, false));
    assert_eq!(downloads(&p), [(100, false)]);
    assert!(p.out.contains(&Effect::Redraw));
    assert_eq!(p.page.view().status, NO_MORE_FILES);
    assert!(!sends(&mut p, 101, false));
    assert_eq!(p.out, [Effect::Download { id: 101, go: false }], "said once");
}

#[test]
fn an_answer_is_for_all_that_ask_the_same() {
    let mut p = Pane::open();
    for id in 10..13 {
        p.wants(id, Permission::Location);
    }
    p.wants(13, Permission::Camera);
    p.out = p.page.permission(14, "other.test".into(), Permission::Location, p.now);
    p.answer(Answer::Deny);
    assert_eq!(permits(&p), [(10, false, false), (11, false, false), (12, false, false)]);
    p.answer(Answer::Once);
    assert_eq!(permits(&p), [(13, true, false)]);
    p.out = p.page.permission(15, "other.test".into(), Permission::Location, p.now);
    p.answer(Answer::Always);
    assert_eq!(permits(&p), [(14, true, true), (15, true, true)]);
    assert!(p.prompt().is_none());
    for id in 100..100 + MOST_WANTS as u64 {
        p.wants(id, Permission::Camera);
        assert!(permits(&p).is_empty());
    }
    p.wants(200, Permission::Camera);
    assert_eq!(permits(&p), [(200, false, false)], "too many in line");
}
