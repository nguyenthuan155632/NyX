use super::*;

#[test]
fn a_form_is_sent_only_where_the_person_allowed_it() {
    let to = "https://docs.test/report";
    assert!(sends_unasked(to, FORM_SUBMITTED, true, None));
    assert!(!sends_unasked(to, FORM_SUBMITTED, true, Some(to)));
    assert!(!sends_unasked("https://docs.test/report?a=1", FORM_SUBMITTED, true, Some("https://docs.test/report?old#x")));
    assert!(sends_unasked("https://docs.test/delete", FORM_SUBMITTED, true, Some(to)));
    // A page that asks for https instead (`upgrade-insecure-requests`),
    // but not the other way round, nor another site or port.
    let plain = "http://docs.test:8080/report";
    assert!(!sends_unasked("https://docs.test:8080/report?a=1", FORM_SUBMITTED, true, Some(plain)));
    assert!(!sends_unasked(to, FORM_SUBMITTED, true, Some("http://docs.test/report")));
    assert!(sends_unasked("http://docs.test/report", FORM_SUBMITTED, true, Some(to)));
    assert!(sends_unasked(to, FORM_SUBMITTED, true, Some(plain)));
    assert!(sends_unasked("https://evil.test/report", FORM_SUBMITTED, true, Some("http://docs.test/report")));
    // The person's own, and what is no form.
    assert!(!sends_unasked(to, FORM_SUBMITTED, false, None));
    for kind in [-1, 0, 2, RELOAD] {
        assert!(!sends_unasked(to, kind, true, None), "{kind}");
    }
}

#[test]
fn a_page_sends_itself_one_form_before_an_agent_does_anything_in_it() {
    let page = "https://docs.test/q/1";
    assert!(Forms::default().may_send(page, page));
    assert!(Forms::default().may_send("https://docs.test/check?a=1", page), "its own site");
    // Clicked or typed in by an agent; the person's click is not that.
    assert!(!Forms { acted: true, ..Forms::default() }.may_send(page, page));
    // A frame of the page's site is held once an agent clicked in one.
    let inside = Forms { inside: true, ..Forms::default() };
    assert!(inside.holds_frame("docs.test", Some("docs.test")) && inside.holds_frame("a.docs.test", Some("docs.test")));
    assert!(!inside.holds_frame("ads.test", Some("docs.test")) && !inside.holds_frame("", Some("docs.test")));
    assert!(!Forms { acted: true, ..Forms::default() }.holds_frame("docs.test", Some("docs.test")));
    assert!(Forms { touched: true, ..Forms::default() }.may_send(page, page));
    // The first only, whether or not a page comes of it.
    let mut forms = Forms::default();
    forms.goes(page, page, FORM_SUBMITTED, "GET", true, false);
    assert!(!forms.may_send(page, page));
    // Nor does what comes of it send another.
    forms.arrives(page);
    assert!(!forms.may_send(page, page), "no loop");
    // What an agent did is forgotten with the page.
    forms.acted = true;
    forms.goes("https://docs.test/q/2", page, LINK_ACTIVATED, "GET", false, false);
    forms.arrives("https://docs.test/q/2");
    assert!(forms.may_send(page, page));
}

/// What a page at `page` that `by` was done to comes to by `kind`.
fn after(mut by: Forms, page: &str, to: &str, kind: isize, method: &str, ours: bool) -> Forms {
    by.goes(to, page, kind, method, false, ours);
    by.arrives(to);
    by
}

#[test]
fn a_page_that_came_of_any_form_sends_none_by_itself() {
    let page = "https://docs.test/q";
    // One the person allowed, or sent themselves.
    for by in [Forms { acted: true, ..Forms::default() }, Forms { touched: true, ..Forms::default() }] {
        assert!(!after(by, page, page, FORM_SUBMITTED, "POST", false).may_send(page, page));
    }
    assert!(!after(Forms { acted: true, ..Forms::default() }, page, page, FORM_SUBMITTED, "GET", false).may_send(page, page));
}

#[test]
fn a_page_that_goes_on_by_itself_gets_no_other_form() {
    let page = "https://docs.test/q";
    let on = |by: Forms, ours: bool| after(by, page, page, LINK_ACTIVATED, "GET", ours).may_send(page, page);
    let answer = || Forms { answer: true, ..Forms::default() };
    assert!(on(Forms::default(), false), "none was sent");
    assert!(!on(answer(), false));
    assert!(!on(Forms { sent: true, ..Forms::default() }, false), "no page came of it");
    let twice = after(answer(), page, page, LINK_ACTIVATED, "GET", false);
    assert!(!on(twice, false));
    // Not when NyX asked for the next, or somebody clicked.
    assert!(on(answer(), true));
    assert!(on(Forms { acted: true, ..answer() }, false));
    assert!(on(Forms { touched: true, ..answer() }, false));
}

#[test]
fn a_page_that_loads_itself_again_at_a_part_of_it_does_not_start_anew() {
    let (page, part) = ("https://docs.test/q", "https://docs.test/q#x");
    // As `decide_action` and `did_commit` do.
    let again = |mut by: Forms, ours: bool| {
        if goes_on(part, page, RELOAD) {
            by.goes(part, page, RELOAD, "GET", false, ours);
        }
        by.arrives(part);
        by
    };
    let strict = || Forms { answer: true, from_form: true, ..Forms::default() };
    let twice = again(again(strict(), false), false);
    assert!(twice.answer && twice.from_form && !twice.may_send(page, part));
    assert!(!again(Forms { sent: true, ..Forms::default() }, false).may_send(page, part));
    assert!(again(Forms::default(), false).may_send(page, part), "none was sent");
    assert!(again(strict(), true).may_send(page, part), "NyX asked for it");
    // What may load nothing leaves a form on its way as it is.
    for kind in [LINK_ACTIVATED, BACK_FORWARD] {
        assert!(!goes_on(part, page, kind) && goes_on("https://docs.test/r", page, kind));
    }
    assert!(goes_on(part, page, FORM_SUBMITTED));
}

#[test]
fn a_page_gone_back_to_sends_no_form_by_itself() {
    let page = "https://docs.test/q";
    for ours in [true, false] {
        let back = after(Forms::default(), "https://docs.test/a", page, BACK_FORWARD, "GET", ours);
        assert!(!back.may_send(page, page));
        // Nor is it known whether somebody had clicked in it.
        assert!(!after(back, page, page, FORM_SUBMITTED, "POST", false).loads_without(page, page, true));
    }
}

#[test]
fn a_form_a_page_sent_itself_is_not_sent_on_to_another_site() {
    let page = "https://docs.test/q";
    let sent = |own: bool| {
        let mut forms = Forms::default();
        forms.goes("https://docs.test/r", page, FORM_SUBMITTED, "POST", own, false);
        forms
    };
    for to in ["http://localhost:3000/api", "https://docs.test:8443/", "http://docs.test/", "https://evil.test/"] {
        assert!(sent(true).strays(to, page, "POST"), "{to}");
        // The page is got, without the form.
        assert!(!sent(true).strays(to, page, "GET"), "{to}");
        // One the person allowed, and no form at all.
        assert!(!sent(false).strays(to, page, "POST"), "{to}");
        assert!(!Forms::default().strays(to, page, "POST"), "{to}");
    }
    assert!(!sent(true).strays("https://www.docs.test/b", page, "POST"));
}

#[test]
fn a_form_sent_on_after_one_of_the_persons_is_not_sent_again() {
    let (shop, pay) = ("https://docs.test/shop", "https://docs.test/pay");
    let itself = |by: Forms| after(by, pay, pay, FORM_SUBMITTED, "POST", false);
    // Buy leads to a page that sends itself a form: the receipt.
    let bought = || after(Forms { touched: true, ..Forms::default() }, shop, pay, FORM_SUBMITTED, "POST", false);
    assert!(!itself(bought()).loads_without(pay, pay, true));
    // Also with a page in between that goes on by itself, or sends one.
    assert!(!itself(after(bought(), pay, pay, LINK_ACTIVATED, "GET", false)).loads_without(pay, pay, true));
    assert!(!itself(itself(bought())).loads_without(pay, pay, true));
    // A check of the browser may take several, and a click starts anew.
    assert!(itself(itself(Forms::default())).loads_without(pay, pay, true));
    let link = after(Forms { touched: true, ..bought() }, pay, pay, LINK_ACTIVATED, "GET", false);
    assert!(itself(link).loads_without(pay, pay, true));
}

#[test]
fn a_form_a_page_sends_itself_stays_on_its_site() {
    let page = "https://www.docs.test/q";
    for to in ["https://docs.test/a", "https://www.docs.test:x/", "https://www.docs.test/"] {
        assert!(same_origin(to, page), "{to}");
    }
    for to in ["https://evil.test/q", "https://a.docs.test/q", "http://www.docs.test/q", "https://docs.test:8443/q", "https://docs.test@evil.test/", "about:blank", ""] {
        assert!(!same_origin(to, page), "{to}");
    }
    assert!(same_origin("https://docs.test/", "http://docs.test/"), "to https it may go");
    assert!(same_origin("http://localhost:3000/a", "http://localhost:3000/b"));
    assert!(!same_origin("http://localhost:3001/a", "http://localhost:3000/b"));
    assert!(!same_origin("", ""));
}

#[test]
fn a_page_that_came_of_its_own_form_loads_again_without_it() {
    let page = "https://docs.test/q/1";
    let sends = |by: Forms, to: &str| after(by, page, to, FORM_SUBMITTED, "POST", false);
    let mut forms = sends(Forms::default(), page);
    assert!(forms.loads_without("https://docs.test/q/1#a", page, false));
    // Not another page of the history, which going back may ask for. But
    // the page itself, when it gave itself another address.
    let paid = "https://docs.test/pay";
    assert!(!forms.loads_without(paid, page, false));
    assert!(forms.loads_without(paid, page, true));
    // Still so when it is gone back to, until a form of the person's
    // leads to that address.
    let next = "https://docs.test/q/2";
    forms = after(forms, page, next, LINK_ACTIVATED, "GET", false);
    assert!(!forms.loads_without(page, next, true), "it is another page");
    forms = after(forms, next, page, BACK_FORWARD, "POST", true);
    assert!(forms.loads_without(page, page, false));
    forms.touched = true;
    assert!(!sends(forms, page).loads_without(page, page, true));
    // One that somebody may have sent, or that went elsewhere.
    assert!(!sends(Forms { touched: true, ..Forms::default() }, page).loads_without(page, page, true));
    assert!(!sends(Forms { acted: true, ..Forms::default() }, page).loads_without(page, page, true));
    assert!(!sends(Forms::default(), paid).loads_without(paid, paid, true));
    assert!(!Forms::default().loads_without(page, page, true));
    // Only so many are kept.
    let mut forms = Forms::default();
    for n in 0..=MOST_UNASKED {
        let page = format!("https://docs.test/{n}");
        forms = after(forms, &page, &page, FORM_SUBMITTED, "POST", false);
    }
    assert_eq!(forms.unasked.len(), MOST_UNASKED);
}

#[test]
fn a_form_for_a_new_window_is_not_sent_without_what_it_holds() {
    let url = || "https://a.test/pay".to_string();
    assert_eq!(window_wanted(3, url(), "GET", true), Event::NewTab { pane: 3, url: url(), front: true, asked: false });
    assert!(matches!(window_wanted(3, url(), "POST", true), Event::Unsent { pane: 3, .. }));
}
