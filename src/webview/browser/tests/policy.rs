use super::*;

#[test]
fn the_host_of_a_url_is_the_one_it_leads_to() {
    let host = |url| host_of(url).unwrap_or_default();
    assert_eq!(host("https://Docs.NyX.test/surface?x=1#a"), "docs.nyx.test");
    assert_eq!(host("https://www.example.com"), "example.com");
    assert_eq!(host("http://localhost:3000/"), "localhost");
    assert_eq!(host("http://[::1]:8080/a"), "::1");
    assert_eq!(host("https://example.com./"), "example.com");
    // The name before `@` is not the host.
    assert_eq!(host("https://docs.nyx.test@evil.test/"), "evil.test");
    assert_eq!(host("https://docs.nyx.test:pw@evil.test:443/@docs.nyx.test"), "evil.test");
    assert_eq!(host("https://evil.test?@docs.nyx.test"), "evil.test");
    assert_eq!(host("https://evil.test\\@docs.nyx.test"), "evil.test");
    for none in ["about:blank", "https://", "https:///x", "", "about:blank#://evil.test/", "blob:https://a.test/1", "ftp://a.test/"] {
        assert_eq!(host_of(none), None, "{none}");
    }
}

#[test]
fn the_guard_holds_a_page_to_the_hosts_allowed() {
    let allowed = hosts(&["www.Allowed.test", "[::1]"]);
    let go = |url, goes, ours| decide(url, goes, ours, Some("docs.test"), Some(&allowed));
    assert_eq!(go("https://docs.test/b", Goes::Page, false), Verdict::Allow);
    assert_eq!(go("https://www.docs.test/b", Goes::Page, false), Verdict::Allow);
    assert_eq!(go("https://allowed.test/", Goes::Page, false), Verdict::Allow);
    assert_eq!(go("http://[::1]:3000/", Goes::Page, false), Verdict::Allow);
    // Another site, also one whose name only looks alike.
    for url in ["https://evil.test/", "https://sub.docs.test/", "https://docs.test.evil.test/", "https://docs.test@evil.test/", "http:///"] {
        assert_eq!(go(url, Goes::Page, false), Verdict::Block, "{url}");
    }
    // What NyX loads, frames and new windows are not held.
    assert_eq!(go("https://evil.test/", Goes::Page, true), Verdict::Allow);
    assert_eq!(go("https://ads.test/", Goes::Frame, false), Verdict::Allow);
    assert_eq!(go("https://evil.test/", Goes::Window, false), Verdict::Allow);
    // No page yet: only the hosts allowed.
    assert_eq!(decide("https://docs.test/", Goes::Page, false, None, Some(&allowed)), Verdict::Block);
}

#[test]
fn a_redirect_is_held_to_where_the_navigation_started() {
    let allowed = hosts(&["allowed.test"]);
    // A page at `page.test`, and a navigation started for `docs.test`.
    let go = |url, guard| decide(url, Goes::Page, false, home(true, Some("page.test"), Some("docs.test")), guard);
    assert_eq!(go("https://www.docs.test/in", Some(&allowed[..])), Verdict::Allow);
    assert_eq!(go("https://allowed.test/", Some(&allowed[..])), Verdict::Allow);
    assert_eq!(go("https://evil.test/", Some(&allowed[..])), Verdict::Block);
    assert_eq!(go("https://page.test/", Some(&allowed[..])), Verdict::Block);
    assert_eq!(go("https://evil.test/", None), Verdict::Allow);
    // Nothing known to have started: only the hosts allowed.
    assert_eq!(decide("https://docs.test/", Goes::Page, false, home(true, Some("docs.test"), None), Some(&allowed)), Verdict::Block);
    // What is no redirect is held to the page's own host.
    assert_eq!(home(false, Some("page.test"), Some("docs.test")), Some("page.test"));
}

#[test]
fn without_a_guard_every_web_address_is_open() {
    for url in ["https://a.test/", "http://b.test/", "about:blank", "about:srcdoc", "blob:https://a.test/1", "data:text/html,x"] {
        assert_eq!(decide(url, Goes::Page, false, None, None), Verdict::Allow, "{url}");
    }
}

#[test]
fn mail_files_and_other_apps_are_never_opened() {
    for url in ["mailto:a@b.test", "file:///etc/passwd", "tel:1", "itms-apps://x", "nyx-file:x", "javascript:1", ""] {
        for goes in [Goes::Page, Goes::Frame, Goes::Window] {
            assert_eq!(decide(url, goes, true, None, None), Verdict::Cancel, "{url}");
        }
    }
}

#[test]
fn going_to_a_part_of_the_page_is_no_load() {
    let page = "https://a.test/p?x=1#one";
    assert!(is_part_of("https://a.test/p?x=1#two", page) && is_part_of("https://a.test/p?x=1#", page));
    for load in ["https://a.test/p?x=1", "https://a.test/p#two", "https://b.test/p?x=1#two"] {
        assert!(!is_part_of(load, page), "{load}");
    }
    assert!(!is_part_of("https://a.test/#a", ""));
}

#[test]
fn what_is_not_opened_says_so() {
    assert_eq!(not_opened("mailto:a@b.test"), "NyX does not open mailto: links");
    assert_eq!(not_opened("TEL:1"), "NyX does not open tel: links");
    assert_eq!(not_opened("file:///etc/passwd"), "NyX does not open files as web pages");
}

#[test]
fn an_address_gets_its_host_in_ascii() {
    assert_eq!(plain_url("https://docs.nyx.test/a?b=c#d").as_deref(), Some("https://docs.nyx.test/a?b=c#d"));
    // A Cyrillic а: another site than apple.com.
    for url in ["https://\u{430}pple.com/x", "https://b\u{fc}cher.test/"] {
        let plain = plain_url(url);
        assert!(plain.as_ref().is_none_or(|u| u.is_ascii() && u.starts_with("https://xn--")), "{plain:?}");
    }
    assert_eq!(plain_url("https://b\u{fc}cher.test/").as_deref(), Some("https://xn--bcher-kva.test/"));
    for bad in ["https://", "https:///x", "http://a.test:port/", "https://a%2etest/", ""] {
        assert_eq!(plain_url(bad), None, "{bad}");
    }
}

#[test]
fn a_click_opens_a_tab_with_command_or_the_middle_button() {
    assert_eq!(in_new_tab(0, 1), None);
    assert_eq!(in_new_tab(SHIFT | OPTION | CONTROL, 1), None);
    assert_eq!(in_new_tab(COMMAND, 1), Some(false));
    assert_eq!(in_new_tab(COMMAND | SHIFT, 1), Some(true));
    assert_eq!((in_new_tab(0, MIDDLE), in_new_tab(SHIFT, MIDDLE)), (Some(false), Some(true)));
    // The right one.
    assert_eq!(in_new_tab(0, 2), None);
}

#[test]
fn a_file_to_keep_says_so() {
    assert!(is_attachment("attachment") && is_attachment(" Attachment ; filename=\"a;b\""));
    assert!(!is_attachment("inline; filename=attachment") && !is_attachment("") && !is_attachment("attachments"));
    assert_eq!(download_host("https://www.a.test/x.zip"), "a.test");
    assert_eq!(download_host("blob:https://a.test/1-2"), "a.test");
    assert_eq!(download_host("data:text/plain,x"), "");
}

#[test]
fn a_part_of_a_site_is_that_site() {
    assert!(same_site("a.test", "a.test") && same_site("files.a.test", "a.test") && same_site("a.test", "files.a.test"));
    assert!(!same_site("bada.test", "a.test") && !same_site("b.test", "a.test") && !same_site("", "a.test") && !same_site("", ""));
}

#[test]
fn a_text_is_cut_between_characters() {
    assert_eq!(cut("a\u{e9}b".into(), 2), "a");
    assert_eq!(cut("a\u{e9}b".into(), 3), "a\u{e9}");
    assert_eq!(cut("ab".into(), 9), "ab");
}
