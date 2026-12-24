use super::*;

#[test]
fn a_new_sites_address_is_shown_whole() {
    let url = "https://gpu-notes.example/adapters?from=docs.nyx.test/surface/modes&show=metal";
    for w in [236.0, 430.0, 744.0] {
        let d = drawn(&Page::asking(site(url)), pane(w, 900.0), 1.0, true);
        assert!(d.text().contains(url), "{w}: {}", d.text());
        assert!(!d.text().contains("not shown"));
    }
    let t = drawn(&Page::asking(site(url)), pane(744.0, 900.0), 1.0, true).text();
    assert!(t.contains("Let claude open a new site?") && t.contains("Follow e21 “Adapter list” on docs.nyx.test"), "{t}");
}

#[test]
fn a_very_long_address_says_how_much_is_left_and_where_it_leads() {
    let long = format!("https://gpu-notes.example/{}", "a".repeat(3000));
    let d = drawn(&Page::asking(site(&long)), pane(744.0, 900.0), 1.0, true);
    let shown: usize = d.labels.iter().filter(|l| l.size == 12.0 && l.font != Font::UiMedium).map(|l| l.text.chars().count()).sum();
    let t = d.text();
    // "ok" and the like are of that size too, so count what is said.
    let left: usize = t.split(" more characters").next().unwrap().rsplit(|c: char| !c.is_ascii_digit()).next().unwrap().parse().unwrap();
    assert!(left > 2000 && left + shown >= long.len(), "{left} {shown}");
    // The real host is named even when a user name pushes it out.
    let trick = format!("https://bank.test.{}@evil.example/", "a".repeat(3000));
    let t = drawn(&Page::asking(site(&trick)), pane(744.0, 900.0), 1.0, true).text();
    assert!(t.contains("The site is evil.example"), "{t}");
}

/// The answers a prompt offers in a pane: refuse, allow once, always.
fn offers(ask: &Ask, w: f32, h: f32) -> (bool, bool, bool) {
    let d = drawn(&Page::asking(ask.clone()), pane(w, h), 1.0, true);
    (d.has(Hit::WebDeny(3)), d.has(Hit::WebOnce(3)), d.has(Hit::WebAlways(3)))
}

#[test]
fn a_new_site_is_allowed_only_when_its_whole_address_shows() {
    let sent: String = (0..300).map(|i| format!("&k{i}=v{i}")).collect();
    for url in [format!("https://gpu-notes.example/{}Z", "a".repeat(3000)), format!("https://gpu-notes.example/?a=1{sent}&end=Z")] {
        let ask = site(&url);
        assert_eq!(offers(&ask, 744.0, 600.0), (true, false, false));
        let t = drawn(&Page::asking(ask.clone()), pane(744.0, 600.0), 1.0, true).text();
        assert!(t.contains("not shown") && t.contains("Make this pane bigger to read the whole address"), "{t}");
        // More room than eight lines is used when the address needs it.
        assert_eq!(offers(&ask, 744.0, 1400.0), (true, true, true));
        for h in (100..1600).step_by(20) {
            for w in [236.0, 430.0, 744.0] {
                let d = drawn(&Page::asking(ask.clone()), pane(w, h as f32), 1.0, true);
                let whole = d.text().contains(&url);
                assert_eq!((d.has(Hit::WebOnce(3)), d.has(Hit::WebAlways(3))), (whole, whole), "{w}x{h}");
            }
        }
    }
}

#[test]
fn a_form_is_allowed_only_when_all_it_sends_shows() {
    let many = form((0..30).map(|i| field(None, &format!("h{i}"), "1", true, false)).collect());
    let long = form(vec![field(Some(1), "Story", &format!("{}end", "word ".repeat(300)), false, false)]);
    let mut far = form(vec![field(Some(1), "Page", "Present modes", false, false)]);
    if let Ask::Submit { submit, .. } = &mut far {
        submit.action = format!("https://docs.nyx.test/report?{}", "x".repeat(2000));
    }
    for (ask, says) in [(many, "read all that is sent"), (long, "read all that is sent"), (far, "read the whole address")] {
        assert_eq!(offers(&ask, 744.0, 450.0), (true, false, false), "{says}");
        let t = drawn(&Page::asking(ask.clone()), pane(744.0, 450.0), 1.0, true).text();
        assert!(t.contains("not shown") && t.contains(says), "{t}");
        assert_eq!(offers(&ask, 744.0, 1200.0), (true, true, false), "{says}");
        assert!(!drawn(&Page::asking(ask), pane(744.0, 1200.0), 1.0, true).text().contains("not shown"));
    }
}

#[test]
fn a_form_lists_its_hidden_fields_and_never_a_password() {
    let ask = form(vec![
        field(Some(3), "Page", "Present modes", false, false),
        field(None, "csrf", "abc123", true, false),
        field(Some(6), "Secret", "hunter2", false, true),
        field(None, "old", "hunter3", true, true),
    ]);
    for w in [236.0, 744.0] {
        let t = drawn(&Page::asking(ask.clone()), pane(w, 1200.0), 1.0, true).text();
        for says in ["e3 Page: “Present modes”", "hidden csrf: “abc123”", "e6 Secret: a password", "hidden old: a password", "docs.nyx.test/report"] {
            assert!(t.contains(says), "{w}: {says}: {t}");
        }
        assert!(!t.contains("hunter"), "{t}");
    }
}

#[test]
fn a_long_form_says_what_it_leaves_out() {
    let mut fields = vec![field(Some(1), "Story", &"word ".repeat(900), false, false)];
    fields.extend((0..30).map(|i| field(None, &format!("h{i}"), "1", true, false)));
    let t = drawn(&Page::asking(form(fields)), pane(744.0, 700.0), 1.0, true).text();
    assert!(t.contains("more characters not shown"), "a huge value does not push the rest out: {t}");
    assert!(t.contains("hidden h0: “1”"), "{t}");
    assert!(t.contains("more fields not shown, ") && t.contains(" hidden"), "{t}");
}

#[test]
fn a_pane_too_short_to_read_the_prompt_can_only_refuse() {
    let ask = form((0..20).map(|i| field(Some(i), "Name", "value", false, false)).collect());
    for h in (0..900).step_by(10) {
        let d = drawn(&Page::asking(ask.clone()), pane(500.0, h as f32), 1.0, true);
        let whole = d.text().contains("e0 Name: “value”") && d.text().contains("e19 Name: “value”");
        assert!(!d.has(Hit::WebOnce(3)) || (d.has(Hit::WebDeny(3)) && whole), "{h}");
    }
    assert!(drawn(&Page::asking(ask.clone()), pane(500.0, 220.0), 1.0, true).text().contains("Make this pane bigger"));
    assert!(!drawn(&Page::asking(ask.clone()), pane(500.0, 500.0), 1.0, true).has(Hit::WebOnce(3)));
    assert!(drawn(&Page::asking(ask), pane(500.0, 800.0), 1.0, true).has(Hit::WebOnce(3)));
}

#[test]
fn the_password_prompt_counts_and_names() {
    let ask = Ask::Password { id: 7, name: "Password".into(), key: None, chars: 14, host: "docs.nyx.test".into() };
    let t = drawn(&Page::asking(ask), pane(744.0, 800.0), 1.0, true).text();
    assert!(t.contains("Let claude type into a password field?"), "{t}");
    assert!(t.contains("Type 14 hidden characters into e7 “Password”Ondocs.nyx.test"), "{t}");
}

#[test]
fn a_prompt_names_the_key_it_is_about() {
    use crate::pagescript::Key;
    let says = |ask| drawn(&Page::asking(ask), pane(744.0, 800.0), 1.0, true).text();
    let t = says(Ask::Password { id: 7, name: "Password".into(), key: Some(Key::Backspace), chars: 0, host: "docs.nyx.test".into() });
    assert!(t.contains("Let claude press a key in a password field?") && t.contains("Press Backspace in e7 “Password”"), "{t}");
    let Ask::Submit { id, submit, .. } = form(vec![field(Some(4), "Search", "cats", false, false)]) else { panic!() };
    let t = says(Ask::Submit { id, name: "Search".into(), key: Some(Key::Return), submit });
    assert!(t.contains("submit this form?") && t.contains("Press Return in e5 “Search”"), "{t}");
}

#[test]
fn a_download_prompt_shows_the_whole_name_and_is_never_for_good() {
    for w in [236.0, 744.0] {
        let t = drawn(&Page::asking(download("re\u{202E}port.pdf")), pane(w, 800.0), 1.0, true).text();
        assert!(t.contains("download this") && t.contains("Save “re\u{FFFD}port.pdf”") && t.contains("Fromfiles.nyx.test"), "{w}: {t}");
        assert!(w < 300.0 || t.contains("Let claude download this file?"), "{t}");
        assert_eq!(offers(&download("report.pdf"), w, 800.0), (true, true, false), "{w}");
    }
    // The end of a long name is what it is: without it, only refusing.
    let long = download(&format!("{}.app", "report.pdf ".repeat(120)));
    assert_eq!(offers(&long, 744.0, 400.0), (true, false, false));
    assert!(drawn(&Page::asking(long.clone()), pane(744.0, 400.0), 1.0, true).text().contains("read the whole name"));
    assert_eq!(offers(&long, 744.0, 1400.0), (true, true, false));
}

#[test]
fn files_are_given_only_when_all_of_their_paths_show() {
    let ask = give(&["/Users/me/a\u{202E}b.png", "/Users/me/.ssh/id"]);
    let t = drawn(&Page::asking(ask.clone()), pane(744.0, 800.0), 1.0, true).text();
    assert!(t.contains("Let claude give these files to the site?") && t.contains("Click e5 “Upload”"), "{t}");
    assert!(t.contains("/Users/me/a\u{FFFD}b.png") && t.contains("/Users/me/.ssh/id") && t.contains("Todocs.nyx.test"), "{t}");
    assert_eq!(offers(&ask, 744.0, 800.0), (true, true, false));
    let t = drawn(&Page::asking(give(&["/Users/me/a.png"])), pane(744.0, 800.0), 1.0, true).text();
    assert!(t.contains("give this file to the site?"), "{t}");
    let many: Vec<String> = (0..30).map(|i| format!("/Users/me/{i}.png")).collect();
    let long = format!("/Users/me/{}/end.png", "folder ".repeat(200));
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    for ask in [give(&many), give(&[&long])] {
        assert_eq!(offers(&ask, 744.0, 450.0), (true, false, false));
        assert!(drawn(&Page::asking(ask.clone()), pane(744.0, 450.0), 1.0, true).text().contains("Make this pane bigger to read where"));
        assert_eq!(offers(&ask, 744.0, 1400.0), (true, true, false));
    }
}

#[test]
fn a_permission_prompt_is_the_sites_own_and_may_be_for_good() {
    let asking = |host: &str| Page { prompt: Some(Prompt { id: 2, ask: camera(host) }), ..Page::person() };
    for w in [236.0, 744.0] {
        let d = drawn(&asking("maps.nyx.test"), pane(w, 800.0), 1.0, true);
        let t = d.text();
        assert!(t.contains("maps.nyx.test wants to") && t.contains("Onmaps.nyx.test"), "{w}: {t}");
        assert!(!t.contains("the agent"), "no agent asks: {t}");
        assert!(d.has(Hit::WebDeny(3)) && d.has(Hit::WebOnce(3)) && d.has(Hit::WebAlways(3)), "{w}");
        let long = drawn(&asking("accounts.bank.test.sign-in.secure.deep.shell.example.test"), pane(w, 800.0), 1.0, true).text();
        assert!(long.matches("shell.example.test").count() >= 2, "{w}: {long}");
    }
    assert!(drawn(&asking("maps.nyx.test"), pane(744.0, 800.0), 1.0, true).text().contains("Let this site use your camera"));
}

#[test]
fn the_keyboard_hint_shows_from_another_pane() {
    let page = Page::asking(Ask::Password { id: 7, name: "Password".into(), key: None, chars: 1, host: "a.test".into() });
    let says = |focused| drawn(&page, pane(744.0, 800.0), 1.0, focused).text().contains("⌥⌘.Answer from the keyboard");
    assert!(says(false) && !says(true));
}

#[test]
fn a_file_the_page_sends_by_itself_is_the_pages_question() {
    let page = Page { prompt: Some(Prompt { id: 2, ask: sent("report.pdf") }), ..Page::person() };
    let d = drawn(&page, pane(744.0, 600.0), 1.0, true);
    let text = d.text();
    assert!(text.contains("wants to download this file") && text.contains("report.pdf") && !text.contains("agent"), "{text}");
    assert!(d.has(Hit::WebOnce(3)) && d.has(Hit::WebDeny(3)) && !d.has(Hit::WebAlways(3)));
}

#[test]
fn a_prompts_keys_are_dimmed_while_the_address_is_edited() {
    let asks = Page::asking(camera("a.test"));
    let editing = Page { editing: Some(Rename::new("a.test", true)), ..Page::asking(camera("a.test")) };
    let hint = |page: &Page, focused| drawn(page, pane(744.0, 600.0), 1.0, focused).text().contains("⌥⌘.");
    assert!(!hint(&asks, true) && hint(&asks, false));
    assert!(hint(&editing, true), "how to get to the prompt");
    assert!(drawn(&editing, pane(744.0, 600.0), 1.0, true).has(Hit::WebOnce(3)), "the buttons can be clicked");
}

#[test]
fn a_private_tab_is_not_allowed_for_good() {
    let private = |ask| Page { profile: Profile::Private, driver: Driver::Person, ..Page::asking(ask) };
    let has = |page: &Page, hit| drawn(page, pane(744.0, 600.0), 1.0, true).has(hit);
    assert!(has(&private(camera("a.test")), Hit::WebOnce(3)));
    assert!(!has(&private(camera("a.test")), Hit::WebAlways(3)));
    assert!(has(&Page::asking(camera("a.test")), Hit::WebAlways(3)));
}
