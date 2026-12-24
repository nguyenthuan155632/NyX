use super::*;

const WIDTHS: [f32; 14] = [0.0, 1.0, 3.0, 20.0, 60.0, 110.0, 180.0, 236.0, 300.0, 343.0, 345.0, 430.0, 744.0, 1600.0];
const HEIGHTS: [f32; 13] = [0.0, 1.0, 3.0, 26.0, 50.0, 90.0, 130.0, 180.0, 240.0, 318.0, 450.0, 800.0, 1400.0];

#[test]
fn bands_fill_the_pane_in_order_at_any_size() {
    for (n, page) in every_state().iter().enumerate() {
        for scale in [1.0, 1.5, 2.0] {
            for (w, h) in WIDTHS.iter().flat_map(|w| HEIGHTS.iter().map(move |h| (*w, *h))) {
                let p = pane(w, h);
                let b = bands_of(page, p, scale);
                let all = [Some(b.address), b.driver, b.prompt, Some(b.page), b.log, Some(b.status)];
                let edge = (2.0 * scale).min(w / 2.0).min(h / 2.0);
                let mut y = p.y + edge;
                for r in all.into_iter().flatten() {
                    assert!(r.w >= 0.0 && r.h >= 0.0, "state {n}, {w}x{h}: {b:?}");
                    assert!((r.y - y).abs() < 0.01, "state {n}, {w}x{h}: no gap and no overlap: {b:?}");
                    assert!(r.x >= p.x && r.x + r.w <= p.x + p.w + 0.01, "state {n}, {w}x{h}: {b:?}");
                    y += r.h;
                }
                assert!((y - (p.y + h - edge)).abs() < 0.05, "state {n}, {w}x{h}: the page has all that is left: {b:?}");
            }
        }
    }
}

#[test]
fn nothing_is_drawn_over_the_page_or_out_of_the_pane() {
    for (n, page) in every_state().iter().enumerate() {
        let failed = matches!(page.shown, Shown::Failed { .. });
        for (w, h) in WIDTHS.iter().flat_map(|w| HEIGHTS.iter().map(move |h| (*w, *h))) {
            let p = pane(w, h);
            let band = bands_of(page, p, 2.0).page;
            let d = drawn(page, p, 2.0, false);
            let inside = |r: &Rect| r.x >= p.x - 0.6 && r.y >= p.y - 0.6 && r.x + r.w <= p.x + w + 0.6 && r.y + r.h <= p.y + h + 0.6;
            let crosses = |r: &Rect| {
                r.x + 0.1 < band.x + band.w && band.x + 0.1 < r.x + r.w && r.y + 0.1 < band.y + band.h && band.y + 0.1 < r.y + r.h
            };
            for q in &d.quads {
                assert!(inside(&q.rect), "state {n}, {w}x{h}: {q:?}");
                assert!(q.rect == p || q.rect == band || failed || !crosses(&q.rect), "state {n}, {w}x{h}: {q:?}");
            }
            for (r, hit) in &d.hits {
                assert!(inside(r), "state {n}, {w}x{h}: {hit:?} {r:?}");
                assert!(failed || !crosses(r), "state {n}, {w}x{h}: {hit:?} {r:?}");
            }
            for l in &d.labels {
                let lw = Fake.text_width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
                let r = Rect::new(l.x, l.y - l.size / 2.0, lw, l.size);
                assert!(inside(&r), "state {n}, {w}x{h}: {l:?}");
                assert!(failed || !crosses(&r), "state {n}, {w}x{h}: {l:?}");
            }
        }
    }
}

#[test]
fn each_state_has_its_buttons_and_no_others() {
    assert_eq!(answers(&Page::person()), []);
    assert_eq!(answers(&Page { profile: Profile::Agent, ..Page::person() }), [], "nobody to hand it to");
    assert_eq!(answers(&Page::driven()), [Hit::WebTakeOver(3)]);
    assert_eq!(answers(&Page { driver: Driver::Paused("codex".into()), ..Page::driven() }), [Hit::WebHandBack(3)]);
    assert_eq!(
        answers(&Page::asking(site("https://gpu-notes.example/"))),
        [Hit::WebTakeOver(3), Hit::WebDeny(3), Hit::WebOnce(3), Hit::WebAlways(3)]
    );
    let two = [Hit::WebTakeOver(3), Hit::WebDeny(3), Hit::WebOnce(3)];
    assert_eq!(answers(&Page::asking(form(vec![]))), two, "a form is asked about every time");
    assert_eq!(answers(&Page::asking(Ask::Password { id: 7, name: "Password".into(), key: None, chars: 14, host: "a.test".into() })), two);
    assert_eq!(answers(&Page::failed("http://localhost:3000/", Failure::Refused)), [Hit::WebRetry(3)]);
    assert_eq!(answers(&Page::failed("https://a.test/", Failure::Offline)), [Hit::WebRetry(3)]);
    assert_eq!(answers(&Page::failed("https://a.test/", Failure::Certificate(String::new()))), []);
}

#[test]
fn back_and_forward_answer_only_when_they_lead_somewhere() {
    let at = |back, forward| drawn(&Page { back, forward, ..Page::person() }, pane(744.0, 500.0), 2.0, true);
    let d = at(true, false);
    assert!(d.has(Hit::WebBack(3)) && !d.has(Hit::WebForward(3)));
    assert!(d.has(Hit::WebReload(3)) && d.has(Hit::WebAddress(3)) && d.has(Hit::WebSystem(3)));
    let d = at(false, true);
    assert!(!d.has(Hit::WebBack(3)) && d.has(Hit::WebForward(3)));
}

#[test]
fn every_page_can_be_closed_at_any_width() {
    for (n, page) in every_state().iter().enumerate() {
        for w in [180.0, 236.0, 430.0, 744.0] {
            let d = drawn(page, pane(w, 800.0), 1.0, false);
            let at = |hit| d.hits.iter().find(|h| h.1 == hit).map(|h| h.0);
            let close = at(Hit::WebClose(3)).unwrap_or_else(|| panic!("state {n}, {w}: no way to close it"));
            assert_eq!(close.w, 26.0, "state {n}, {w}");
            // The last of its row, and over nothing else in it.
            for (r, hit) in d.hits.iter().filter(|h| h.1 != Hit::WebClose(3) && h.0.y < close.y + close.h) {
                assert!(r.x + r.w <= close.x, "state {n}, {w}: {hit:?} {r:?}");
            }
        }
    }
}

#[test]
fn a_plain_page_has_only_its_address_and_status() {
    let b = bands_of(&Page::person(), pane(744.0, 800.0), 1.0);
    assert_eq!((b.address.h, b.driver, b.prompt, b.log, b.status.h), (40.0, None, None, None, 27.0));
    let b = bands_of(&Page::driven(), pane(744.0, 800.0), 1.0);
    assert_eq!((b.driver.unwrap().h, b.log.unwrap().h), (58.0, 86.0));
    let b = bands_of(&Page { log: Vec::new(), ..Page::driven() }, pane(744.0, 800.0), 1.0);
    assert_eq!(b.log, None);
}

#[test]
fn the_log_shows_the_last_three_steps() {
    let t = drawn(&Page::driven(), pane(744.0, 800.0), 1.0, true).text();
    assert!(!t.contains("docs.nyx.test/surfaceok"), "{t}");
    assert!(t.contains("14:06Clickok") && t.contains("Read") && t.contains("14:06Clicknow"), "{t}");
}

#[test]
fn the_narrowest_pane_keeps_the_domain_the_driver_and_take_over() {
    let d = drawn(&Page::driven(), pane(236.0, 318.0), 1.0, true);
    let t = d.text();
    assert!(t.contains("docs.nyx.test") && t.contains("claude"), "{t}");
    assert!(!t.contains("/surface"), "the path goes: {t}");
    assert!(d.has(Hit::WebTakeOver(3)) && d.has(Hit::WebAddress(3)));
    assert!(!d.has(Hit::WebBack(3)) && !d.has(Hit::WebReload(3)));
    let b = bands_of(&Page::driven(), pane(236.0, 318.0), 1.0);
    assert_eq!((b.driver.unwrap().h, b.log.unwrap().h), (44.0, 28.0));
}

#[test]
fn a_long_host_loses_its_start_and_never_its_end() {
    let url = "https://accounts.bank.test.sign-in.secure.deep.shell.example.test:8443/a/long/path";
    for w in [150.0, 180.0, 236.0, 300.0, 345.0, 400.0, 600.0, 900.0] {
        let d = drawn(&Page { url: url.into(), ..Page::person() }, pane(w, 300.0), 1.0, true);
        let host = d.labels.iter().find(|l| l.font == Font::MonoBold && l.size == 12.5).expect("the host is drawn");
        assert!(host.text.ends_with("test:8443"), "{w}: {}", host.text);
        assert!(Fake.text_width(&host.text, host.font, host.size) <= host.max_width.unwrap() + 0.6, "{w}: the renderer does not cut it");
        let whole = !host.text.starts_with('…');
        assert!(whole || !d.text().contains("/a"), "{w}: the path goes first");
    }
}

#[test]
fn addresses_come_apart_where_a_browser_takes_them_apart() {
    let host = |url| parts(url).host;
    assert_eq!(parts("https://a.test/b?c"), Parts { before: "https://", host: "a.test", path: "/b?c" });
    assert_eq!(host("https://bank.test@evil.test/"), "evil.test", "what is before the @ is no host");
    assert_eq!(host("https://evil.test?@bank.test"), "evil.test");
    assert_eq!(host("https://evil.test\\@bank.test/"), "evil.test");
    assert_eq!(parts("about:blank").host, "");
    assert_eq!(host("HTTPS://a.test/"), "a.test");
    assert_eq!(host("blob:https://a.test/1"), "a.test");
    for none in ["about:blank?://bank.test/", "data:text/html,://bank.test/", "é://bank.test/", "http:/", ""] {
        assert_eq!(parts(none), Parts { path: none, ..Parts::default() }, "names no site");
    }
    assert!(is_local("localhost:3000") && is_local("127.0.0.1") && is_local("[::1]:80") && is_local("app.localhost"));
    assert!(!is_local("localhost.evil.test") && !is_local("127.0.0.1.evil.test") && !is_local("notlocalhost"));
}

#[test]
fn text_from_a_page_cannot_hide_or_turn_around() {
    assert_eq!(clean("a\nb\u{202E}c\u{200B}d"), "a b\u{FFFD}c\u{FFFD}d");
    for c in ['\u{AD}', '\u{34F}', '\u{180E}', '\u{200C}', '\u{2800}', '\u{3164}', '\u{E0000}', '\u{E0041}', '\u{E007F}'] {
        assert_eq!(clean(&format!("a{c}b")), "a\u{FFFD}b", "{:x}", c as u32);
    }
    assert_eq!(clean("tiếng Việt 漢字 👩‍💻"), "tiếng Việt 漢字 👩‍💻");
}

#[test]
fn a_line_that_just_fits_keeps_its_last_word() {
    let mut m = Fake;
    let mut ui =
        Ui { s: 1.0, hair: 1.0, hover: Hit::None, m: &mut m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
    let style = (Font::Ui, 10.0, TEXT);
    // Nine characters go in a line: the space after the second word does not.
    let (lines, left) = wrap(&mut ui, &vec![("four four four four".to_string(), style)], 54.0, 9, false);
    let lines: Vec<String> = lines.into_iter().map(|l| l.into_iter().map(|r| r.0).collect()).collect();
    assert_eq!((lines, left), (vec!["four four".to_string(), "four four".to_string()], 0));
}

#[test]
fn who_is_driving_is_said_in_words_and_colour() {
    let look = |page: &Page, focused| {
        let d = drawn(page, pane(744.0, 800.0), 1.0, focused);
        (d.text(), d.quads[0].border)
    };
    let (t, c) = look(&Page::driven(), false);
    assert!(t.contains("claude is drivingLast read the pageNow click e14") && c == PURPLE, "{t}");
    let paused = Page { driver: Driver::Paused("claude".into()), now: "you edited e4".into(), ..Page::driven() };
    let (t, c) = look(&paused, true);
    assert!(t.contains("You are drivingclaude is paused. It will be told: you edited e4") && c == MINT, "{t}");
    assert!(t.contains("You · claude paused"), "{t}");
    let (t, c) = look(&Page::asking(site("https://a.test/")), false);
    assert!(t.contains("claude is waiting for you") && t.contains("Next ") && t.contains("Needs you") && c == ORANGE, "{t}");
    assert_eq!(look(&Page::person(), true).1, MINT);
    assert_eq!(look(&Page::person(), false).1, BORDER, "no colour without the focus");
}

#[test]
fn what_happens_now_has_the_whole_bar_when_both_steps_do_not_fit() {
    let page = Page { now: "click e1, opens a.test".into(), ..Page::driven() };
    let t = drawn(&page, pane(744.0, 800.0), 1.0, true).text();
    assert!(t.contains("Last read the pageNow click e1, opens a.test"), "{t}");
    let t = drawn(&page, pane(430.0, 800.0), 1.0, true).text();
    assert!(t.contains("Now click e1, opens a.test") && !t.contains("Last "), "{t}");
    // The last step alone still shows.
    let t = drawn(&Page { now: String::new(), ..page }, pane(430.0, 800.0), 1.0, true).text();
    assert!(t.contains("Last read the page"), "{t}");
}

#[test]
fn a_huge_address_is_cut_before_it_is_measured() {
    let page = Page { url: format!("https://docs.nyx.test/{}", "é".repeat(100_000)), ..Page::person() };
    let d = drawn(&page, pane(9000.0, 400.0), 1.0, true);
    let path = d.labels.iter().find(|l| l.text.starts_with("/é")).expect("the path is drawn");
    assert_eq!(path.text.chars().count(), LINE_CHARS + 1);
    assert!(path.text.ends_with('…') && d.text().contains("docs.nyx.test/é"));
}

#[test]
fn error_pages_say_what_is_wrong() {
    let says = |url: &str, failure| {
        let d = drawn(&Page::failed(url, failure), pane(430.0, 320.0), 1.0, true);
        (d.text(), d.hits.last().unwrap().1)
    };
    let (t, hit) = says("http://localhost:3000/", Failure::Refused);
    assert!(t.contains("Nothing on port 3000") && t.contains("Try again⌘R") || t.contains("⌘RTry again"), "{t}");
    assert_eq!(hit, Hit::WebRetry(3));
    assert!(says("http://localhost/", Failure::Refused).0.contains("Nothing on port 80"));
    assert!(says("https://a.test/", Failure::Refused).0.contains("a.test refused the connection"));
    let (t, hit) = says("https://old.nyx.test/", Failure::Certificate("The certificate expired.".into()));
    assert!(t.contains("This site can’t prove who it is") && t.contains("The certificate expired.NyX does not open sites it can’t check."), "{t}");
    assert!(!t.contains("Open anyway"));
    assert_eq!(hit, Hit::WebBack(3));
    let (t, hit) = says("https://docs.nyx.tset/", Failure::HostNotFound);
    assert!(t.contains("Can’t find docs.nyx.tset") && t.contains("Check the spelling of the address."), "{t}");
    assert_eq!(hit, Hit::WebAddress(3));
    assert!(says("https://a.test/", Failure::Offline).0.contains("You’re offline"));
}

#[test]
fn the_address_field_reports_its_caret() {
    let page = Page { editing: Some(Rename::new("docs.nyx.test", true)), ..Page::person() };
    let p = pane(744.0, 400.0);
    let d = drawn(&page, p, 1.0, true);
    let row = bands_of(&page, p, 1.0).address;
    let c = d.caret.expect("the input method needs it");
    assert!(row.contains(c.x, c.y) && row.contains(c.x + c.w, c.y + c.h));
    assert!(d.has(Hit::WebAddress(3)) && !d.has(Hit::Rename));
    assert!(drawn(&Page::person(), p, 1.0, true).caret.is_none());
}

#[test]
fn the_progress_line_runs_along_the_status_line() {
    let page = Page { loading: true, ..Page::person() };
    let p = pane(504.0, 400.0);
    let status = bands_of(&page, p, 1.0).status;
    let line = |page: &Page| drawn(page, p, 1.0, true).quads.into_iter().find(|q| q.fill == BLUE).map(|q| q.rect);
    assert_eq!(line(&page), Some(Rect::new(status.x, status.y, 200.0, 2.0)));
    assert_eq!(line(&Page::person()), None);
}

#[test]
fn the_persons_bands_are_under_the_toolbar() {
    let page = Page::person();
    let row = webextras::Suggestion { bookmark: true, title: "Docs".into(), url: "https://docs.nyx.test/".into() };
    let suggestions = Suggestions { rows: vec![row], chosen: None };
    let find = Find::default();
    let extras = Extras { suggestions: Some(&suggestions), find: Some(&find), ..Extras::default() };
    for scale in [1.0, 2.0] {
        let at = pane(600.0 * scale, 400.0 * scale);
        let b = bands(at, &page.view(), &extras, scale, &mut Fake);
        let (s, f) = (b.suggestions.unwrap(), b.find.unwrap());
        assert_eq!((s.y, f.y, b.page.y), (b.address.y + b.address.h, s.y + s.h, f.y + f.h));
        assert_eq!(b.page.y + b.page.h, b.status.y);
        let d = drawn_with(&page, &extras, at, scale, true);
        assert!(d.has(Hit::WebExtra(3, webextras::Hit::Suggestion(0))) && d.has(Hit::WebExtra(3, webextras::Hit::FindField)));
    }
    // No room for them: the page's band is never less than nothing.
    for h in 0..200 {
        let b = bands(pane(600.0, h as f32), &page.view(), &extras, 1.0, &mut Fake);
        assert!(b.page.h >= 0.0, "{h}");
    }
}

#[test]
fn a_list_takes_the_place_of_the_page() {
    let page = Page::person();
    let rows = vec![webextras::ListRow { title: "Docs".into(), ..Default::default() }];
    let list = List { days: vec![webextras::ListDay { name: "Today".into(), rows }], ..List::default() };
    let extras = Extras { list: Some(&list), ..Extras::default() };
    let d = drawn_with(&page, &extras, pane(600.0, 400.0), 1.0, true);
    assert!(d.has(Hit::WebExtra(3, webextras::Hit::ListRow(0))) && d.text().contains("Today"));
    assert_eq!(bands(pane(600.0, 400.0), &page.view(), &extras, 1.0, &mut Fake), bands_of(&page, pane(600.0, 400.0), 1.0));
}

#[test]
fn the_small_buttons_give_way_to_the_address() {
    let page = Page { profile: Profile::Private, ..Page::person() };
    let extras = Extras { star: Some(false), shield: Some(true), bigger: Some(false), ..Extras::default() };
    let shown = |w: f32| {
        let d = drawn_with(&page, &extras, pane(w, 300.0), 1.0, true);
        let has = |hit| d.has(Hit::WebExtra(3, hit));
        let field = d.hits.iter().find(|(_, h)| *h == Hit::WebAddress(3)).unwrap().0;
        assert!(field.w >= 50.0, "{w}: {field:?}");
        for (i, (a, hit)) in d.hits.iter().enumerate() {
            for (b, other) in &d.hits[i + 1..] {
                assert!(a.x + a.w <= b.x + 0.01 || b.x + b.w <= a.x + 0.01 || a.y + a.h <= b.y || b.y + b.h <= a.y, "{w}: {hit:?} {other:?}");
            }
        }
        [has(webextras::Hit::Bigger), has(webextras::Hit::Star), has(webextras::Hit::Shield)]
    };
    assert_eq!(shown(700.0), [true; 3]);
    assert_eq!(shown(320.0), [true, false, false]);
    assert_eq!(shown(200.0), [false; 3]);
    for w in 200..700 {
        let [bigger, star, shield] = shown(w as f32);
        assert!((bigger || !star) && (star || !shield), "{w}");
    }
    assert!(drawn_with(&page, &extras, pane(700.0, 300.0), 1.0, true).text().contains("Private"));
}

#[test]
fn what_draws_the_page_is_said_until_the_address_needs_the_room() {
    for engine in [Engine::WebKit, Engine::Chrome] {
        for scale in [1.0, 2.0] {
            let mut last = false;
            for w in 180..900 {
                let page = Page { engine, ..Page::person() };
                let extras = Extras { star: Some(false), shield: Some(true), bigger: Some(false), ..Extras::default() };
                let d = drawn_with(&page, &extras, pane(w as f32 * scale, 300.0 * scale), scale, true);
                let at = |hit| d.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r);
                let says = d.labels.iter().any(|l| l.text == engine.name());
                assert_eq!(says, at(Hit::WebEngine(3)).is_some(), "{w}: said and clicked together");
                assert!(says || !last || w < 500, "{w}: gone again in a wider pane");
                last = says;
                let (field, close) = (at(Hit::WebAddress(3)).unwrap(), at(Hit::WebClose(3)).unwrap());
                if let Some(r) = at(Hit::WebEngine(3)) {
                    assert!(r.x + r.w <= field.x && field.x + field.w <= close.x, "{w}");
                    assert!(field.w >= ENGINE_KEEPS * scale, "{w}: {field:?}");
                    assert!(d.labels.iter().any(|l| l.text == "docs.nyx.test"), "{w}: the site is whole");
                }
            }
            assert!(last, "a wide pane says it");
        }
    }
    // A long site has the room to itself.
    let url = format!("https://{}.test/", "long.".repeat(14));
    assert!(!drawn(&Page { url, ..Page::person() }, pane(700.0, 300.0), 1.0, true).has(Hit::WebEngine(3)));
}

/// The buttons' keys are those of the commands they run.
#[test]
fn buttons_show_the_keys_of_their_commands() {
    for (button, action) in [
        (TAKE_OVER, Action::TakeOver),
        (HAND_BACK, Action::HandBack),
        (TRY_AGAIN, Action::Reload),
        (GO_BACK, Action::WebBack),
        (EDIT_ADDRESS, Action::WebPage),
    ] {
        assert_eq!(button.keys, commands::keys(action), "{}", button.label);
    }
}

#[test]
fn a_dialog_and_the_downloads_have_their_bands() {
    let page = Page::person();
    let says = Dialog { host: "a.test".into(), message: "Are you sure?".into(), kind: webextras::DialogKind::Confirm, stop: None };
    let done = webextras::Download { name: "a.pdf".into(), state: webextras::DownloadState::Done { size: 5 } };
    let downloads = Downloads { rows: vec![done] };
    let extras = Extras { dialog: Some(&says), dialog_keys: true, downloads: Some(&downloads), ..Extras::default() };
    for scale in [1.0, 2.0] {
        let at = pane(600.0 * scale, 500.0 * scale);
        let b = bands(at, &page.view(), &extras, scale, &mut Fake);
        let (dialog, files) = (b.dialog.unwrap(), b.downloads.unwrap());
        assert_eq!((dialog.y, b.page.y), (b.address.y + b.address.h, dialog.y + dialog.h));
        assert_eq!((files.y, b.status.y), (b.page.y + b.page.h, files.y + files.h));
        let d = drawn_with(&page, &extras, at, scale, true);
        assert!(d.has(Hit::WebExtra(3, webextras::Hit::DialogOk)) && d.has(Hit::WebExtra(3, webextras::Hit::DownloadShow(0))));
    }
    for h in 0..300 {
        let b = bands(pane(600.0, h as f32), &page.view(), &extras, 1.0, &mut Fake);
        assert!(b.page.h >= 0.0, "{h}");
    }
}

#[test]
fn an_input_method_stays_with_the_field_that_has_the_keys() {
    let page = Page::person();
    let find = Find::default();
    let says = Dialog { kind: webextras::DialogKind::Prompt(Default::default()), ..Dialog::default() };
    let caret = |extras: &Extras| drawn_with(&page, extras, pane(600.0, 500.0), 1.0, true).caret.map(|c| c.y);
    let only = caret(&Extras { find: Some(&find), find_keys: true, ..Extras::default() });
    assert!(only.is_some());
    let both = Extras { find: Some(&find), find_keys: true, dialog: Some(&says), ..Extras::default() };
    assert_eq!(caret(&both), only);
    let asks = Extras { find_keys: false, dialog_keys: true, ..both };
    assert!(caret(&asks).is_some_and(|y| Some(y) != only));
    assert_eq!(caret(&Extras { find: Some(&find), ..Extras::default() }), None, "the page has the keys");
    // The address goes before all of them, and another pane before it.
    let editing = Page { editing: Some(Rename::new("docs.nyx.test", true)), ..Page::person() };
    let at = pane(600.0, 500.0);
    let address = drawn(&editing, at, 1.0, true).caret;
    for extras in [both, asks] {
        assert_eq!(drawn_with(&editing, &extras, at, 1.0, true).caret, address);
        assert_eq!(drawn_with(&page, &extras, at, 1.0, false).caret, None);
    }
}

#[test]
fn a_pane_without_the_keys_shows_no_caret_while_a_tab_gets_its_name() {
    let editing = Page { editing: Some(Rename::new("docs.nyx.test", true)), ..Page::person() };
    let find = Find::default();
    let extras = Extras { find: Some(&find), find_keys: true, ..Extras::default() };
    let at = pane(744.0, 500.0);
    for (page, extras) in [(&editing, &Extras::default()), (&Page::person(), &extras)] {
        let with = drawn_as(page, extras, at, 1.0, (true, true));
        let without = drawn_as(page, extras, at, 1.0, (true, false));
        assert_eq!((with.caret.is_some(), without.caret), (true, None));
        // It still looks like the focused pane, and a click works.
        assert_eq!(without.quads[0], with.quads[0]);
        assert!(without.has(Hit::WebAddress(3)));
    }
    let still = drawn_as(&editing, &Extras::default(), at, 1.0, (true, false));
    assert!(still.labels.iter().any(|l| l.text.contains("docs.nyx.test")), "what was typed stays");
}

#[test]
fn a_sheet_without_room_is_said_in_the_status_line() {
    let page = Page::person();
    let all = webextras::Clear { history: true, ..Default::default() };
    let says = |list: &List, h: f32| drawn_with(&page, &Extras { list: Some(list), ..Extras::default() }, pane(600.0, h), 1.0, true).text();
    let cramped = List { cramped: Some(all), ..List::default() };
    assert!(says(&cramped, 180.0).contains(CRAMPED));
    assert!(!says(&cramped, 500.0).contains(CRAMPED), "there is room now");
    assert!(says(&List { clear: Some(all), ..List::default() }, 180.0).contains(CRAMPED), "open when the pane got smaller");
    assert!(!says(&List::default(), 180.0).contains(CRAMPED));
}

#[test]
fn the_downloads_leave_the_page_some_room() {
    let page = Page::person();
    let done = |i: usize| webextras::Download { name: format!("{i}.pdf"), state: webextras::DownloadState::Done { size: 5 } };
    let downloads = Downloads { rows: (0..5).map(done).collect() };
    let extras = Extras { downloads: Some(&downloads), ..Extras::default() };
    let of = |h: f32| bands(pane(600.0, h), &page.view(), &extras, 1.0, &mut Fake);
    let one = (0..400).find_map(|h| of(h as f32).downloads).unwrap().h;
    for h in 0..500 {
        let b = of(h as f32);
        if let Some(d) = b.downloads {
            assert!(d.h == one || b.page.h >= PAGE_FOR_LOG_LINE, "{h}: {b:?}");
        }
    }
    assert!(of(499.0).downloads.unwrap().h > one);
}
