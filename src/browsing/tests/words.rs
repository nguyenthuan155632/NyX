use super::*;

#[test]
fn the_address_is_edited_and_long_ones_are_kept() {
    let mut p = Pane::open();
    p.page.edit();
    assert_eq!(p.page.view().editing.map(|e| (e.text.as_str(), e.all)), Some((URL, true)));
    let long = format!("docs.rs/{}", "a".repeat(500));
    p.page.edit_field().unwrap().insert(&format!("{long}\n"));
    p.page.edit_field().unwrap().insert("é");
    p.page.edit_field().unwrap().backspace();
    p.out = p.page.edit_commit();
    assert_eq!(p.loads(), [format!("https://{long}")]);
    assert!(p.page.view().editing.is_none());
    p.page.edit();
    p.page.edit_field().unwrap().insert(" ");
    assert_eq!(p.page.edit_commit(), [Effect::Redraw]);
    p.page.edit();
    p.page.edit_cancel();
    assert!(p.page.view().editing.is_none());
}

#[test]
fn an_address_takes_a_long_paste_and_stops_at_its_limit() {
    let mut p = Pane::open();
    p.page.edit();
    let long = "a".repeat(500);
    p.page.edit_field().unwrap().insert(&long);
    assert_eq!(p.page.view().editing.map(|e| e.text.as_str()), Some(long.as_str()));
    p.page.edit_field().unwrap().insert(&"b".repeat(5000));
    let text = &p.page.view().editing.unwrap().text;
    assert_eq!(text.len(), MOST_ADDRESS);
    assert!(text.starts_with(&long) && text.ends_with('b'));
}

#[test]
fn nothing_from_a_page_can_act_on_the_terminal() {
    let mut p = Pane::new(&shared());
    p.run(1, Command::Open(URL.into()));
    let title = "Sur\u{1b}]52;c;ZXZpbA==\u{7}face\u{9b}2J\u{7f}\r\nok  fake";
    p.arrive(URL, title);
    let mut page = snapshot(1, 2, title);
    page["elements"][0]["name"] = json!("Go\u{1b}[2J\nok");
    p.answer_eval(page);
    let said = p.said(1);
    assert_eq!(said.lines().count(), 2, "{said:?}");
    assert!(!said.chars().any(|c| c.is_control() && c != '\n'), "{said:?}");
    p.run(2, Command::Status);
    assert!(!p.said(2).chars().any(char::is_control));
    let mut page = snapshot(2, 3, title);
    page["text"] = json!("a\tb\n\u{1b}[31mred\u{85}");
    p.run(3, Command::Read(vec![]));
    p.answer_eval(page);
    assert_eq!(p.said(3), "ok  1 table, 1 code block, text 1\na\tb\n[31mred");
}

#[test]
fn a_very_long_reply_is_cut_and_says_so() {
    let mut p = Pane::open();
    p.run(2, Command::Read(vec![3]));
    p.answer_eval(json!({ "text": "é".repeat(150_000) }));
    let said = p.said(2);
    assert!(said.len() < REPLY + 200);
    assert!(said.ends_with("nyx web read e<id> reads a part of it"));
    assert_eq!(printable("short"), "short");
}

#[test]
fn long_pages_are_listed_in_part() {
    let mut p = Pane::new(&shared());
    p.run(1, Command::Open(URL.into()));
    p.arrive(URL, "Surface");
    p.answer_eval(snapshot(1, 81, "Surface"));
    assert!(p.said(1).starts_with("ok  “Surface”, 80 references\n"));
    assert!(p.said(1).ends_with("\n30 more, in nyx web read"));
}

#[test]
fn the_log_keeps_its_latest_lines() {
    let mut p = Pane::open();
    for i in 0..LOG as u64 + 20 {
        p.run(i + 2, Command::Read(vec![3]));
        p.answer_eval(json!({ "text": "x" }));
    }
    assert_eq!(p.page.view().log.len(), LOG);
    assert!(p.log().iter().all(|l| l.2 == "ok"));
}

#[test]
fn commands_are_read_from_their_words() {
    let parse = |words: &[&str]| parse_command(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>());
    assert_eq!(parse(&["open", "docs.rs"]), Ok(Command::Open("docs.rs".into())));
    assert_eq!(parse(&["read"]), Ok(Command::Read(vec![])));
    assert_eq!(parse(&["read", "e3", "e14"]), Ok(Command::Read(vec![3, 14])));
    assert_eq!(parse(&["click", "e14"]), Ok(Command::Click(14)));
    assert_eq!(parse(&["type", "e4", " a \"b\" "]), Ok(Command::Type(4, " a \"b\" ".into())));
    assert_eq!(parse(&["type", "e4", ""]), Ok(Command::Type(4, String::new())));
    assert_eq!(parse(&["wait"]), Ok(Command::Wait(None)));
    assert_eq!(parse(&["wait", "p2"]), Ok(Command::Wait(Some(2))));
    assert_eq!(parse(&["back"]), Ok(Command::Back));
    assert_eq!(parse(&["forward"]), Ok(Command::Forward));
    assert_eq!(parse(&["reload"]), Ok(Command::Reload));
    assert_eq!(parse(&["status"]), Ok(Command::Status));
    assert_eq!(parse(&["shot", "/tmp/a b.png"]), Ok(Command::Shot("/tmp/a b.png".into())));
    for bad in [
        &[][..], &["open"], &["open", " "], &["click"], &["click", "14"], &["click", "e"], &["click", "e+1"],
        &["click", "e99999999999"], &["click", "e1", "e2"], &["type", "e4"], &["type", "e4", "a", "b"],
        &["wait", "e2"], &["back", "2"], &["shot"], &["shot", "a.png"], &["result", "3"],
    ] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn an_address_is_told_from_words_to_search() {
    let address = |text| address(text, SEARCH);
    for (text, url) in [
        ("https://a.example/B?c#d", "https://a.example/B?c#d"),
        (" HTTP://A.example ", "HTTP://A.example"),
        ("docs.nyx.test/surface", "https://docs.nyx.test/surface"),
        ("docs.rs:8443/x?y=a@b", "https://docs.rs:8443/x?y=a@b"),
        ("192.168.1.4", "https://192.168.1.4"),
        ("localhost", "http://localhost"),
        ("localhost:3000/a", "http://localhost:3000/a"),
        ("127.0.0.1:80", "http://127.0.0.1:80"),
        ("[::1]:3000", "http://[::1]:3000"),
        ("present modes", "https://duckduckgo.com/?q=present%20modes"),
        ("é&b=1", "https://duckduckgo.com/?q=%C3%A9%26b%3D1"),
        ("3.14", "https://duckduckgo.com/?q=3.14"),
        ("me@mail.example", "https://duckduckgo.com/?q=me%40mail.example"),
        ("javascript:alert(1)", "https://duckduckgo.com/?q=javascript%3Aalert%281%29"),
        ("javascript://a.b/%0aalert(1)", "https://duckduckgo.com/?q=javascript%3A%2F%2Fa.b%2F%250aalert%281%29"),
    ] {
        assert_eq!(address(text), url, "{text}");
    }
    assert_eq!(super::address("a b", "https://s.example/?s="), "https://s.example/?s=a%20b");
}

#[test]
fn the_host_is_where_a_url_really_leads() {
    for (url, name) in [
        ("https://www.Docs.NyX.test/a", Some("docs.nyx.test")),
        ("https://docs.nyx.test@evil.example/", Some("evil.example")),
        ("https://a:b@evil.example:443?@docs.nyx.test", Some("evil.example")),
        ("http://localhost:3000", Some("localhost")),
        ("http://[::1]:3000/", Some("[::1]")),
        ("https://example.com./", Some("example.com")),
        ("https://www.com/", Some("www.com")),
        ("https://evil.example\\@docs.nyx.test/", None),
        ("https://docs%2enyx.test/", None),
        ("https://a b/", None),
        ("https://", None),
        ("https://a.example:port/", None),
        ("mailto:a@b.example", None),
        ("file:///etc/passwd", None),
        ("about:blank", None),
    ] {
        assert_eq!(host(url).as_deref(), name, "{url}");
    }
}

#[test]
fn nyx_keeps_its_shortcuts_and_the_page_its_editing() {
    let cmd = |key: &str| takes_key(key, true, false, false, false);
    let shift = |key: &str| takes_key(key, true, true, false, false);
    let option = |key: &str| takes_key(key, true, false, true, false);
    for key in ["t", "n", "w", "d", "q", "p", "r", "f", "g", "y", "1", "9", "=", "-", "0", "l", "[", "]", "."] {
        assert!(cmd(key), "⌘{key}");
    }
    for key in ["D", "T", "F", "B", "G", "L", "M", "\r", "}", "{", ">", "."] {
        assert!(shift(key), "⇧⌘{key}");
    }
    for key in [".", "o", "b", "n", "u", "i", "\u{f700}", "\u{f701}", "\u{f702}", "\u{f703}"] {
        assert!(option(key), "⌥⌘{key}");
    }
    assert!(takes_key("f", true, false, false, true));
    for key in ["c", "v", "x", "a", "z", "\u{f702}", "\u{f700}", "\r", "\u{7f}"] {
        assert!(!cmd(key), "⌘{key}");
    }
    assert!(!shift("Z") && !shift("\u{7f}"));
    assert!(!option("d") && !option("w") && !option("\r"));
    assert!(!takes_key("u", true, true, true, false) && !takes_key("u", true, false, true, true));
    // Clear and preview do nothing in a web pane: a page may have a use
    // for their keys.
    assert!(!shift("K") && !shift("V"));
    // Without ⌘ every key is the page's.
    for key in ["a", "t", ".", "\u{f702}", "\r", "\u{1b}"] {
        for (shift, option, ctrl) in [(false, false, false), (true, false, false), (false, true, false), (false, false, true)] {
            assert!(!takes_key(key, false, shift, option, ctrl), "{key:?}");
        }
    }
}
