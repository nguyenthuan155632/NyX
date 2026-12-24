//! The delegates of the views and of their stores: their classes, and what
//! is declined for them.

use super::*;

type Answered = Block<dyn Fn(isize, *mut AnyObject)>;
pub(super) type KeyDone = Block<dyn Fn(*mut AnyObject)>;

/// What is done about a challenge: the system checks a server's certificate
/// itself; anything else (a password, a certificate of the person's) could
/// come from the Keychain, and is declined.
pub(super) fn disposition(method: &str) -> isize {
    if method == "NSURLAuthenticationMethodServerTrust" { DEFAULT_HANDLING } else { REJECT_SPACE }
}

unsafe extern "C" {
    fn objc_msgSend();
}

/// Sends a message that takes nothing and answers an object, without the
/// check of the receiver's class that `msg_send!` makes in a debug build.
///
/// # Safety
/// `to` is a live object that answers `sel` with an object or nil.
pub(super) unsafe fn forwarded(to: *const AnyObject, sel: Sel) -> *const AnyObject {
    // SAFETY: the caller vouches for it.
    unsafe { unchecked(to, sel) }
}

/// The same for a message that answers a number, a BOOL or a pointer.
///
/// # Safety
/// `to` is a live object that answers `sel` with an `R`, which is no struct
/// and no floating point number.
pub(super) unsafe fn unchecked<R>(to: *const AnyObject, sel: Sel) -> R {
    // SAFETY: that is the shape of such a method; the caller vouches for it.
    unsafe {
        let send: unsafe extern "C" fn(*const AnyObject, Sel) -> R = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        send(to, sel)
    }
}

unsafe fn answer_challenge(challenge: *mut AnyObject, done: *mut Answered) {
    // SAFETY: the caller passes what WebKit gave it: an
    // NSURLAuthenticationChallenge, and a handler that must be called once.
    unsafe {
        let method = challenge.as_ref().and_then(|challenge| {
            // WebKit's challenge is a stand-in that forwards what it is
            // asked to the real one, so its class has no such method to be
            // checked against: these two are sent unchecked.
            let space = forwarded(challenge, sel!(protectionSpace)).as_ref()?;
            let method = forwarded(space, sel!(authenticationMethod)).as_ref()?;
            ns_text(method)
        });
        if let Some(done) = done.as_ref() {
            done.call((disposition(&method.unwrap_or_default()), std::ptr::null_mut()));
        }
    }
}

extern "C" fn challenged(_this: &AnyObject, _sel: Sel, _view: *mut AnyObject, challenge: *mut AnyObject, done: *mut Answered) {
    // SAFETY: as WebKit passes them.
    unsafe { answer_challenge(challenge, done) }
}

/// The same for what is asked outside a page, as by a service worker.
extern "C" fn store_challenged(_this: &AnyObject, _sel: Sel, challenge: *mut AnyObject, done: *mut Answered) {
    // SAFETY: as WebKit passes them.
    unsafe { answer_challenge(challenge, done) }
}

/// WebKit wraps the keys a page stores with one it keeps in the login
/// Keychain, unless it is given another. None here.
extern "C" fn page_key(_this: &AnyObject, _sel: Sel, _view: *mut AnyObject) -> *mut AnyObject {
    std::ptr::null_mut()
}

extern "C" fn page_key_later(_this: &AnyObject, _sel: Sel, _view: *mut AnyObject, done: *mut KeyDone) {
    // SAFETY: the handler WebKit passes, called once.
    if let Some(done) = unsafe { done.as_ref() } {
        done.call((std::ptr::null_mut(),));
    }
}

/// The store is asked for that key first, and for a worker it is the only
/// one asked: without an answer WebKit goes to the Keychain. So it gets one,
/// made for this run and kept nowhere. What a page wrapped with it cannot
/// be read at the next launch.
extern "C" fn store_key(_this: &AnyObject, _sel: Sel, done: *mut KeyDone) {
    thread_local! {
        static KEY: [u8; 16] = {
            let mut key = [0; 16];
            // SAFETY: writes the 16 bytes it is given; it cannot fail.
            unsafe { libc::arc4random_buf(key.as_mut_ptr().cast(), key.len()) };
            key
        };
    }
    KEY.with(|key| {
        // SAFETY: NSData copies the bytes; the handler WebKit passes is
        // called once.
        unsafe {
            let data: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithBytes: key.as_ptr().cast::<c_void>(), length: key.len()];
            if let Some(done) = done.as_ref() {
                done.call((Retained::as_ptr(&data).cast_mut(),));
            }
        }
    });
}

/// The delegate of the stores.
pub(super) fn store_delegate_class() -> Option<&'static AnyClass> {
    if let Some(made) = AnyClass::get("NyXBrowserStoreDelegate") {
        return Some(made);
    }
    let mut builder = ClassBuilder::new("NyXBrowserStoreDelegate", class!(NSObject))?;
    // SAFETY: each function has the signature its selector has in WebKit's
    // _WKWebsiteDataStoreDelegate.
    unsafe {
        builder.add_method(sel!(webCryptoMasterKey:), store_key as extern "C" fn(_, _, _));
        builder.add_method(sel!(didReceiveAuthenticationChallenge:completionHandler:), store_challenged as extern "C" fn(_, _, _, _));
    }
    Some(builder.register())
}

pub(super) type Kept = std::thread::LocalKey<RefCell<Option<Retained<AnyObject>>>>;

/// The one object of `class`, made once and kept in `kept`.
fn only(kept: &'static Kept, class: Option<&'static AnyClass>) -> Option<Retained<AnyObject>> {
    if let Some(d) = kept.with(|d| d.borrow().clone()) {
        return Some(d);
    }
    let class = class?;
    // SAFETY: a plain NSObject subclass.
    let made: Retained<AnyObject> = unsafe { msg_send_id![class, new] };
    kept.with(|d| *d.borrow_mut() = Some(made.clone()));
    Some(made)
}

pub(super) fn delegate() -> Option<Retained<AnyObject>> {
    only(&DELEGATE, delegate_class())
}

pub(super) fn store_delegate() -> Option<Retained<AnyObject>> {
    only(&STORE_DELEGATE, store_delegate_class())
}

/// The navigation and UI delegate of every browser view, the delegate of
/// every download and the target of NyX's menu entries.
pub(super) fn delegate_class() -> Option<&'static AnyClass> {
    // One at a time: two threads that both find none would both make it,
    // and the second would fail. The app asks on the main thread only.
    static MAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(made) = AnyClass::get("NyXBrowserDelegate") {
        return Some(made);
    }
    let mut builder = ClassBuilder::new("NyXBrowserDelegate", class!(NSObject))?;
    // SAFETY: each function has the signature its selector has in WebKit's
    // WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate and
    // WKScriptMessageHandler; those that start with an underscore are of
    // WebKit's own versions of the first two, and those of a `resourceLoad`
    // of its `_WKResourceLoadDelegate`.
    unsafe {
        builder.add_method(
            sel!(userContentController:didReceiveScriptMessage:),
            script_tells as extern "C" fn(_, _, _, _),
        );
        builder.add_method(
            sel!(webView:decidePolicyForNavigationAction:decisionHandler:),
            decide_action as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(
            sel!(webView:decidePolicyForNavigationResponse:decisionHandler:),
            decide_response as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(sel!(webView:didStartProvisionalNavigation:), did_start as extern "C" fn(_, _, _, _));
        builder.add_method(
            sel!(webView:didReceiveServerRedirectForProvisionalNavigation:),
            did_start as extern "C" fn(_, _, _, _),
        );
        builder.add_method(sel!(webView:didCommitNavigation:), did_commit as extern "C" fn(_, _, _, _));
        builder.add_method(sel!(_webView:navigationDidFinishDocumentLoad:), did_ready as extern "C" fn(_, _, _, _));
        builder.add_method(sel!(webView:didFinishNavigation:), did_finish as extern "C" fn(_, _, _, _));
        builder.add_method(
            sel!(webView:didFailProvisionalNavigation:withError:),
            did_fail as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(sel!(webView:didFailNavigation:withError:), did_fail as extern "C" fn(_, _, _, _, _));
        builder.add_method(sel!(webView:resourceLoad:didSendRequest:), load_began as extern "C" fn(_, _, _, _, _));
        builder.add_method(sel!(webView:resourceLoad:didReceiveResponse:), load_answers as extern "C" fn(_, _, _, _, _));
        builder.add_method(
            sel!(webView:resourceLoad:didCompleteWithError:response:),
            load_ended as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(sel!(webViewWebContentProcessDidTerminate:), content_died as extern "C" fn(_, _, _));
        builder.add_method(sel!(_webViewWebProcessDidBecomeUnresponsive:), hangs as extern "C" fn(_, _, _));
        builder.add_method(sel!(_webViewWebProcessDidBecomeResponsive:), answers as extern "C" fn(_, _, _));
        builder.add_method(
            sel!(webView:didReceiveAuthenticationChallenge:completionHandler:),
            challenged as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(sel!(_webCryptoMasterKeyForWebView:), page_key as extern "C" fn(_, _, _) -> _);
        builder.add_method(
            sel!(_webCryptoMasterKeyForWebView:completionHandler:),
            page_key_later as extern "C" fn(_, _, _, _),
        );
        builder.add_method(
            sel!(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:),
            new_window as extern "C" fn(_, _, _, _, _, _) -> _,
        );
        builder.add_method(
            sel!(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:),
            alert as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(
            sel!(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:),
            confirm as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(
            sel!(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:),
            prompt as extern "C" fn(_, _, _, _, _, _, _),
        );
        builder.add_method(
            sel!(_webView:runBeforeUnloadConfirmPanelWithMessage:initiatedByFrame:completionHandler:),
            before_leaving as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(
            sel!(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:),
            open_panel as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(
            sel!(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:),
            media as extern "C" fn(_, _, _, _, _, _, _),
        );
        builder.add_method(
            sel!(_webView:requestGeolocationPermissionForOrigin:initiatedByFrame:decisionHandler:),
            location as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(
            sel!(_webView:requestNotificationPermissionForSecurityOrigin:decisionHandler:),
            notifications as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(
            sel!(_webView:getContextMenuFromProposedMenu:forElement:userInfo:completionHandler:),
            menu_for as extern "C" fn(_, _, _, _, _, _, _),
        );
        builder.add_method(sel!(nyxPageMenu:), menu_chosen as extern "C" fn(_, _, _));
        builder.add_method(
            sel!(_webView:printFrame:pdfFirstPageSize:completionHandler:),
            print_wanted as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(sel!(nyxPrinted:success:context:), print_ended as extern "C" fn(_, _, _, _, _));
        builder.add_method(
            sel!(observeValueForKeyPath:ofObject:change:context:),
            view_changed as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(sel!(_webView:contextMenuDidCreateDownload:), chosen_download as extern "C" fn(_, _, _, _));
        builder.add_method(sel!(webView:navigationAction:didBecomeDownload:), became_download as extern "C" fn(_, _, _, _, _));
        builder.add_method(sel!(webView:navigationResponse:didBecomeDownload:), became_download as extern "C" fn(_, _, _, _, _));
        builder.add_method(
            sel!(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:),
            download_place as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(sel!(downloadDidFinish:), download_finished as extern "C" fn(_, _, _));
        builder.add_method(sel!(download:didFailWithError:resumeData:), download_failed as extern "C" fn(_, _, _, _, _));
        // Left out, every challenge of a download is declined.
        builder.add_method(
            sel!(download:didReceiveAuthenticationChallenge:completionHandler:),
            challenged as extern "C" fn(_, _, _, _, _),
        );
    }
    Some(builder.register())
}
