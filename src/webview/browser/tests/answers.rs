use super::*;

#[test]
fn a_question_is_answered_once() {
    let view = stand_in();
    let said = confirm_panel(&view);
    let events = take_events();
    let [Event::DialogAsked { pane: 7, id, kind: Dialog::Confirm, message, .. }] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(message.len(), MAX_MESSAGE);
    assert!(said.borrow().is_empty());
    // Not by an answer to something else.
    assert!(!permission_answer(*id, true) && !files_answer(*id, None) && !dialog_answer(id + 1, Answer::Ok));
    assert!(dialog_answer(*id, Answer::Ok) && !dialog_answer(*id, Answer::Cancel));
    withdraw(Retained::as_ptr(&view), true);
    assert_eq!(*said.borrow(), [true]);
    assert_eq!(take_events(), []);
}

#[test]
fn a_page_that_leaves_is_told_no() {
    let (view, other) = (stand_in(), stand_in());
    let (said, others) = (confirm_panel(&view), confirm_panel(&other));
    assert_eq!(take_events().len(), 2);
    withdraw(Retained::as_ptr(&view), true);
    assert_eq!((said.take(), others.take()), (vec![false], vec![]));
    assert!(matches!(take_events()[..], [Event::Withdrawn { pane: 7, .. }]));
    withdraw(Retained::as_ptr(&other), false);
    assert_eq!((others.take(), take_events()), (vec![false], vec![]));
}

#[test]
fn what_the_app_does_not_answer_for_is_refused_at_once() {
    let view = stand_in();
    entry(Retained::as_ptr(&view), |e| (e.dialogs, e.permissions) = (false, false));
    assert_eq!(confirm_panel(&view).take(), [false]);
    let said: Said<isize> = Said::default();
    let into = said.clone();
    let done = RcBlock::new(move |answer: isize| into.borrow_mut().push(answer));
    let ask = |view: &AnyObject| {
        let nil = std::ptr::null::<AnyObject>();
        // SAFETY: the delegate's own method, with its types.
        unsafe {
            let _: () = msg_send![
                &delegate().unwrap(),
                _webView: view,
                requestGeolocationPermissionForOrigin: nil,
                initiatedByFrame: nil,
                decisionHandler: &*done
            ];
        }
    };
    ask(&view);
    assert_eq!((said.take(), take_events()), (vec![DENY], vec![]));
    entry(Retained::as_ptr(&view), |e| e.permissions = true);
    ask(&view);
    let events = take_events();
    let [Event::PermissionAsked { id, kind: Permission::Location, .. }] = events[..] else {
        panic!("{events:?}");
    };
    assert!(permission_answer(id, true));
    assert_eq!(said.take(), [GRANT]);
    // A view that is gone.
    VIEWS.with(|v| v.borrow_mut().clear());
    ask(&view);
    assert_eq!((said.take(), take_events()), (vec![DENY], vec![]));
}

#[test]
fn only_the_persons_click_gets_the_whole_screen() {
    let after = |by_person, ends| Full { by_person, ends };
    assert!(after(false, false).gives_back(false), "nobody's click, or an agent's");
    assert!(!after(true, false).gives_back(false));
    assert!(after(true, false).gives_back(true), "an agent drives");
    // It was to end before it was there: that once.
    let mut full = after(true, true);
    assert!(full.gives_back(false) && !full.gives_back(false));
}

#[test]
fn a_page_that_prints_waits_and_goes_on_once() {
    let view = stand_in();
    let key = Retained::as_ptr(&view);
    let said = std::rc::Rc::new(Cell::new(0));
    let prints = || {
        let into = said.clone();
        let done = RcBlock::new(move || into.set(into.get() + 1));
        // SAFETY: the delegate's own method, with its types.
        unsafe {
            let _: () = msg_send![
                &delegate().unwrap(),
                _webView: &*view,
                printFrame: std::ptr::null::<AnyObject>(),
                pdfFirstPageSize: Size { w: 0.0, h: 0.0 },
                completionHandler: &*done
            ];
        }
    };
    take_events();
    prints();
    let [Event::PrintAsked { pane: 7, id }] = take_events()[..] else { panic!() };
    assert!(said.get() == 0 && !dialog_answer(id, Answer::Ok), "no dialog");
    assert!(print_over(id) && !print_over(id));
    assert_eq!(said.get(), 1);
    // Another page is there: the panel's end is no news then.
    prints();
    let [Event::PrintAsked { id, .. }] = take_events()[..] else { panic!() };
    withdraw(key, true);
    assert!(said.get() == 2 && !print_over(id));
    // Nobody answers for the page's dialogs.
    entry(key, |e| e.dialogs = false);
    take_events();
    prints();
    assert!(said.get() == 3 && take_events().is_empty());
    VIEWS.with(|v| v.borrow_mut().remove(&(key as usize)));
}
