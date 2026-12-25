use super::*;

mod answers;
mod downloads;
mod forms;
mod keys;
mod loads;
mod navigation;
mod page;
mod policy;
mod snapshot;

fn hosts(list: &[&str]) -> Vec<String> {
    list.iter().map(|h| h.to_string()).collect()
}

/// An object with an entry, as a view of pane 7 has: enough for what
/// only looks the view up.
fn stand_in() -> Retained<AnyObject> {
    // SAFETY: a plain NSObject.
    let view: Retained<AnyObject> = unsafe { msg_send_id![class!(NSObject), new] };
    let entry = Entry {
        pane: 7,
        watched: None,
        host: None,
        url: String::new(),
        started: None,
        going: None,
        pages: 0,
        refreshes: false,
        lost: false,
        form: None,
        hosts: None,
        pass: None,
        deaths: Vec::new(),
        dead: false,
        downloads: true,
        permissions: true,
        dialogs: true,
        rules: false,
        search: 0,
        under: None,
        composing: false,
        stayed: false,
        leaves: false,
        ours: false,
        asked: None,
        hangs: false,
        freed: None,
        ended: false,
        forms: Forms::default(),
        full: Full::default(),
        loads: Loads::default(),
    };
    VIEWS.with(|v| v.borrow_mut().insert(Retained::as_ptr(&view) as usize, entry));
    view
}

type Said<T> = std::rc::Rc<RefCell<Vec<T>>>;

/// Has the delegate ask with a confirm panel; the answers it gets.
fn confirm_panel(view: &AnyObject) -> Said<bool> {
    let said = Said::default();
    let into = said.clone();
    let done = RcBlock::new(move |yes: Bool| into.borrow_mut().push(yes.as_bool()));
    let nil = std::ptr::null::<AnyObject>();
    // SAFETY: the delegate's own method, with its types.
    unsafe {
        let _: () = msg_send![
            &delegate().unwrap(),
            webView: view,
            runJavaScriptConfirmPanelWithMessage: &*nsstring(&"m".repeat(MAX_MESSAGE + 1)),
            initiatedByFrame: nil,
            completionHandler: &*done
        ];
    }
    said
}
