use super::*;

/// Asks whether the page in `view` may be left: the question's number, and
/// what WebKit is told of it.
fn asks_to_leave(view: &AnyObject) -> (Option<u64>, std::rc::Rc<Cell<Option<bool>>>) {
    let told = std::rc::Rc::new(Cell::new(None));
    let to = told.clone();
    let done: Reply<Bool> = RcBlock::new(move |leaves: Bool| to.set(Some(leaves.as_bool())));
    // SAFETY: the delegate's own method, with its types; a page's words and
    // its frame may be nil.
    unsafe {
        let nil = std::ptr::null::<AnyObject>();
        let _: () = msg_send![
            &delegate().unwrap(),
            _webView: view,
            runBeforeUnloadConfirmPanelWithMessage: nil,
            initiatedByFrame: nil,
            completionHandler: &*done
        ];
    }
    let id = take_events().into_iter().find_map(|e| match e {
        Event::DialogAsked { id, kind: Dialog::Leave, message, .. } if message == LEAVES => Some(id),
        _ => None,
    });
    (id, told)
}

#[test]
fn a_page_that_is_not_left_ends_its_load() {
    let view = stand_in();
    let of = |f: fn(&Entry) -> bool| entry(Retained::as_ptr(&view), |e| f(e)).unwrap();
    let load = || {
        entry(Retained::as_ptr(&view), |e| {
            e.pass = Some(Pass { host: Some("b.test".into()), navigation: None });
            e.started = Some(Started { host: "b.test".into(), url: "https://b.test/".into() });
            (e.leaves, e.ours) = (true, true);
        });
    };
    load();
    let (id, told) = asks_to_leave(&view);
    assert_eq!(told.get(), None, "it waits for the person");
    assert!(dialog_answer(id.unwrap(), Answer::Ok));
    assert_eq!(told.get(), Some(true));
    assert!(of(|e| e.pass.is_some() && e.started.is_some() && !e.stayed), "the load goes on");
    assert!(take_events().is_empty());
    let (id, told) = asks_to_leave(&view);
    assert!(dialog_answer(id.unwrap(), Answer::Cancel));
    assert_eq!(told.get(), Some(false));
    assert!(of(|e| e.pass.is_none() && e.started.is_none() && e.stayed));
    assert_eq!(take_events(), [Event::Changed(7)]);
    // Nobody answers for it: the page holds no one back.
    let (id, told) = asks_to_leave(&view);
    withdraw(Retained::as_ptr(&view), false);
    assert_eq!((told.get(), dialog_answer(id.unwrap(), Answer::Cancel)), (Some(true), false));
    entry(Retained::as_ptr(&view), |e| e.dialogs = false);
    let (id, told) = asks_to_leave(&view);
    assert_eq!((id, told.get()), (None, Some(true)));
}

#[test]
fn a_page_that_hangs_is_ended_only_for_the_person() {
    let view = stand_in();
    let at = Retained::as_ptr(&view);
    let ends = || entry(at, |e| ends(e, Instant::now())).unwrap();
    let hang = || hangs(&view, sel!(_webViewWebProcessDidBecomeUnresponsive:), at.cast_mut());
    assert!(!ends(), "it answers");
    hang();
    answers(&view, sel!(_webViewWebProcessDidBecomeResponsive:), at.cast_mut());
    assert!(!ends(), "it answers again");
    hang();
    entry(at, |e| e.hosts = Some(Vec::new()));
    assert!(!ends(), "an agent drives");
    entry(at, |e| e.hosts = None);
    assert!(ends() && !ends(), "once");
    // Its end is no crash: a load here would raise, as this is no view.
    content_died(&view, sel!(webViewWebContentProcessDidTerminate:), at.cast_mut());
    assert_eq!(entry(at, |e| (e.dead, e.ended, e.deaths.len())), Some((true, false, 0)));
    assert!(take_events().is_empty());
    // Nor is the next page's crash taken for it.
    hang();
    assert!(ends());
    entry(at, arrives);
    assert_eq!(entry(at, |e| (e.hangs, e.ended)), Some((false, false)));
}

#[test]
fn a_page_that_stood_in_a_dialog_does_not_hang() {
    let view = stand_in();
    let at = Retained::as_ptr(&view);
    let now = Instant::now();
    // WebKit's news comes while the dialog is there.
    let answers = |stood: Duration| {
        let (id, told) = asks_to_leave(&view);
        let id = id.unwrap();
        WAITING.with(|w| w.borrow_mut().get_mut(&id).unwrap().asked = now.checked_sub(stood).unwrap());
        hangs(&view, sel!(_webViewWebProcessDidBecomeUnresponsive:), at.cast_mut());
        assert!(dialog_answer(id, Answer::Cancel) && told.get() == Some(false));
    };
    let after = |wait: Duration| entry(at, |e| ends(e, Instant::now() + wait)).unwrap();
    answers(STOOD * 2);
    assert!(!after(Duration::ZERO), "a load just then asks whether to leave");
    assert!(after(CATCHES_UP), "it hangs after all, and WebKit says so only once");
    // A page that asks without end is answered at once, and may be ended.
    entry(at, arrives);
    answers(Duration::ZERO);
    assert!(after(Duration::ZERO));
}

#[test]
fn a_frame_that_is_not_left_ends_no_load_of_the_page() {
    let view = stand_in();
    let at = Retained::as_ptr(&view);
    let of = |f: fn(&Entry) -> bool| entry(at, |e| f(e)).unwrap();
    entry(at, |e| {
        e.pass = Some(Pass { host: Some("b.test".into()), navigation: None });
        e.leaves = true;
    });
    // The page was asked, and is left: its load begins.
    did_start(&view, sel!(webView:didStartProvisionalNavigation:), at.cast_mut(), std::ptr::null_mut());
    assert_eq!(take_events(), [Event::Changed(7)]);
    let (id, told) = asks_to_leave(&view);
    assert!(dialog_answer(id.unwrap(), Answer::Cancel));
    assert_eq!(told.get(), Some(false), "the frame stays");
    assert!(of(|e| e.pass.is_some() && !e.stayed), "and the page goes on");
    take_events();
    // Nor does staying outlive the page.
    entry(at, |e| (e.stayed, e.leaves) = (true, true));
    entry(at, arrives);
    assert!(of(|e| !e.stayed && !e.leaves));
}

#[test]
fn a_page_is_being_left_until_the_load_comes_or_fails() {
    let view = stand_in();
    let at = Retained::as_ptr(&view);
    let (one, other) = (stand_in(), stand_in());
    let goes = || entry(at, |e| e.going.as_ref().is_some_and(|g| g.is_under_way(Instant::now()))).unwrap();
    let start = |n: &Retained<AnyObject>| did_start(&view, sel!(webView:didStartProvisionalNavigation:), at.cast_mut(), Retained::as_ptr(n).cast_mut());
    assert!(!goes());
    start(&one);
    assert!(goes());
    // The end of another load says nothing of it.
    entry(at, |e| stops_going(e, Retained::as_ptr(&other)));
    assert!(goes());
    entry(at, |e| stops_going(e, Retained::as_ptr(&one)));
    assert!(!goes());
    start(&one);
    let pages = entry(at, |e| e.pages).unwrap();
    entry(at, arrives);
    assert!(!goes() && entry(at, |e| e.pages) == Some(pages + 1));
    // Let through, but WebKit never begins it.
    let now = Instant::now();
    let going = Going { navigation: 1, since: now, begun: false };
    assert!(going.is_under_way(now) && !going.is_under_way(now + BEGINS));
    // The person stays.
    start(&one);
    entry(at, |e| stays(e, true));
    assert!(!goes());
    take_events();
}

#[test]
fn a_load_of_nyxs_is_told_from_the_pages_own() {
    let view = stand_in();
    let at = Retained::as_ptr(&view);
    let (nyxs, pages) = (stand_in(), stand_in());
    let is = |n: &Retained<AnyObject>| is_asked(Some(Retained::as_ptr(n)), Some(&nyxs));
    assert_eq!((is(&nyxs), is(&pages)), (Some(true), Some(false)));
    assert_eq!((is_asked(Some(std::ptr::null()), None), is_asked(None, Some(&nyxs))), (Some(false), None));
    // `leaves`, `ours`: what is let through as the page asks.
    let asks = |leaves, ours| {
        entry(at, |e| {
            (e.leaves, e.ours, e.stayed) = (leaves, ours, false);
            e.pass = Some(Pass { host: Some("b.test".into()), navigation: None });
        });
        asks_to_leave(&view).0.unwrap();
        let id = WAITING.with(|w| w.borrow().keys().max().copied()).unwrap();
        WAITING.with(|w| matches!(w.borrow()[&id].handler, Handler::Leave { frame, ours: true, .. } if !frame))
    };
    assert!(asks(true, true) && !asks(true, false));
    assert!(!asks(false, true), "a frame's is not NyX's, whatever was before");
    // The page's own way out ends no load of NyX's that comes next.
    assert!(!asks(true, false));
    assert!(dialog_answer(WAITING.with(|w| w.borrow().keys().max().copied()).unwrap(), Answer::Cancel));
    assert_eq!(entry(at, |e| (e.pass.is_some(), e.stayed)), Some((true, false)));
    take_events();
}

#[test]
fn errors_are_told_apart() {
    let url = |code| failure("NSURLErrorDomain", code, "why");
    assert_eq!(url(-1003), Some(Failure::HostNotFound));
    assert_eq!(url(-1009), Some(Failure::Offline));
    assert_eq!(url(-1004), Some(Failure::Refused));
    for code in -1204..=-1201 {
        assert_eq!(url(code), Some(Failure::Certificate("why".into())), "{code}");
    }
    assert_eq!(failure("WebKitBlobResource", 1, "why"), Some(Failure::Other("What the page had made is gone".into())));
    // A connection that broke, or a certificate asked of the person.
    for code in [-1200, -1205, -1206] {
        assert_eq!(url(code), Some(Failure::Other("why".into())), "{code}");
    }
    assert_eq!(url(-1001), Some(Failure::Other("why".into())));
    assert_eq!(url(-1199), Some(Failure::Other("why".into())));
    // The same number elsewhere means something else.
    assert_eq!(failure("NSPOSIXErrorDomain", -1003, "why"), Some(Failure::Other("why".into())));
}

#[test]
fn a_load_ends_with_the_process_of_its_page() {
    let view = stand_in();
    let at = Retained::as_ptr(&view);
    entry(at, |e| e.pass = Some(Pass { host: Some("b.test".into()), navigation: None }));
    // NyX ended the process for the load that comes next.
    assert!(entry(at, |e| lost_pass(e, true)).unwrap().is_none());
    assert_eq!(entry(at, |e| e.pass.is_some()), Some(true));
    assert!(entry(at, |e| lost_pass(e, false)).unwrap().is_some());
    assert_eq!(entry(at, |e| e.pass.is_none()), Some(true));
}

#[test]
fn a_form_is_never_sent_again_by_a_reload() {
    assert!(sends_again(FORM_RESUBMITTED, "GET") && sends_again(RELOAD, "POST"));
    // Going back to such a page may show it from the cache.
    assert!(!sends_again(RELOAD, "GET") && !sends_again(2, "POST") && !sends_again(FORM_SUBMITTED, "POST"));
}

#[test]
fn a_page_not_loaded_again_stays_unless_nothing_is_left_of_it() {
    assert!(matches!(not_again(3, "https://a.test/", false), Event::Kept { pane: 3, .. }));
    assert!(matches!(not_again(3, "https://a.test/", true), Event::Failed { pane: 3, url, .. } if url == "https://a.test/"));
}

#[test]
fn an_empty_page_in_place_of_an_address_is_a_failure() {
    let started = Started { host: "127.0.0.1".into(), url: "http://127.0.0.1:1/".into() };
    assert!(is_lost("about:blank", Some(&started)) && is_lost("", Some(&started)));
    assert!(!is_lost("http://127.0.0.1:1/", Some(&started)));
    // A page may go to an empty one.
    assert!(!is_lost("about:blank", None));
}

#[test]
fn a_page_does_not_name_a_site_before_it_is_there() {
    let (bank, evil, evil2) = ("https://bank.test/", "https://evil.test/", "https://evil.test/#2");
    let show = |ours, loading, item: Option<&str>| shown_url(bank.into(), ours, loading, item.map(Into::into), evil);
    assert_eq!(show(false, true, Some(evil2)), evil2);
    assert_eq!(show(false, true, None), evil);
    // Going back moves the history before the page.
    assert_eq!(show(false, true, Some(bank)), evil);
    assert_eq!(show(true, true, Some(evil)), bank);
    assert_eq!(show(false, false, Some(evil)), bank);
    assert_eq!(shown_url(bank.into(), false, true, None, ""), bank);
}

#[test]
fn a_load_that_was_stopped_did_not_fail() {
    assert_eq!(failure("NSURLErrorDomain", -999, "cancelled"), None);
    assert_eq!(failure("WebKitErrorDomain", 102, "Frame load interrupted"), None);
}
