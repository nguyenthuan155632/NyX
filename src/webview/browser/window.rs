//! A view in its window, and on the whole screen.

use super::*;

/// Left of all there is in a window, however wide, in points.
const ASIDE: f64 = -100_000.0;

/// Runs `f` on what is kept for `view`; `None` for a view let go. No
/// message may be sent from `f`: it could come back here.
pub(super) fn entry<T>(view: *const AnyObject, f: impl FnOnce(&mut Entry) -> T) -> Option<T> {
    VIEWS.with(|v| v.borrow_mut().get_mut(&(view as usize)).map(f))
}

/// The address of the page in a web view, empty when it has none.
pub(super) unsafe fn view_url(view: &AnyObject) -> String {
    // SAFETY: the caller passes a WKWebView, on the main thread.
    unsafe {
        let url: *mut AnyObject = msg_send![view, URL];
        url_parts(url).map(|(text, _)| text).unwrap_or_default()
    }
}

/// The content view of the window `view` is in: NyX's own view.
pub(in crate::webview) unsafe fn content_of(view: &AnyObject) -> Option<Retained<AnyObject>> {
    // SAFETY: the caller passes an NSView, on the main thread.
    unsafe {
        let window: Option<Retained<AnyObject>> = msg_send_id![view, window];
        msg_send_id![&window?, contentView]
    }
}

/// Whether the page has the whole screen, or is on its way there or back:
/// WebKit has its view in a window of its own then, not beside NyX's.
pub(super) fn has_whole_screen(view: &AnyObject) -> bool {
    // SAFETY: on the main thread; `view` is a live object, asked first whether
    // it is a view.
    unsafe {
        let is_view: bool = msg_send![view, isKindOfClass: class!(NSView)];
        if !is_view {
            return false;
        }
        let its: Option<Retained<AnyObject>> = msg_send_id![view, superview];
        let beside: Option<Retained<AnyObject>> = content_of(view).and_then(|content| msg_send_id![&content, superview]);
        its.is_some_and(|its| beside.is_none_or(|beside| Retained::as_ptr(&its) != Retained::as_ptr(&beside)))
    }
}

/// Whether pages in `view` may ask for the whole screen. One that loaded
/// while they may not has no way to ask until it loads again.
pub(super) fn may_be_full(view: &AnyObject, may: bool) {
    // SAFETY: on the main thread; a BOOL of WKPreferences, there from macOS
    // 12.3.
    unsafe {
        let config: Retained<AnyObject> = msg_send_id![view, configuration];
        let prefs: Retained<AnyObject> = msg_send_id![&config, preferences];
        let _: () = msg_send![&prefs, setElementFullscreenEnabled: Bool::new(may)];
    }
}

/// Has the page in `view` give the whole screen back, now or once it has it.
pub(super) fn leave_full(view: *const AnyObject) {
    // SAFETY: a view of ours, alive, on the main thread.
    let Some(view) = (unsafe { view.as_ref() }).filter(|view| has_whole_screen(view)) else {
        return;
    };
    // SAFETY: a WKWebView; an NSInteger, there from macOS 13.
    let state: isize = unsafe { msg_send![view, fullscreenState] };
    match state {
        ENTERS_FULL => {
            entry(view, |e| e.full.ends = true);
        }
        FULL => end_full(view),
        _ => {}
    }
}

/// Ends that at once, whatever the page does. Only for one that is there: on
/// its way WebKit would never come to an end. Its view is then in no window
/// (see `Browser::place`).
pub(super) fn end_full(view: &AnyObject) {
    let done = RcBlock::new(|| {});
    // SAFETY: a WKWebView, on the main thread; WebKit copies the block, which
    // takes nothing.
    unsafe {
        let _: () = msg_send![view, closeAllMediaPresentationsWithCompletionHandler: &*done];
    }
}

/// What of `view` the delegate hears of. The same each time it is asked.
pub(super) fn observed(view: &AnyObject) -> impl Iterator<Item = &'static str> {
    // SAFETY: every object answers it.
    let tells: bool = unsafe { msg_send![view, respondsToSelector: sel!(_networkRequestsInProgress)] };
    [FULLSCREEN].into_iter().chain(tells.then_some(REQUESTS))
}

/// The delegate hears no more of that from `view`.
pub(super) fn stop_observing(view: &AnyObject) {
    if let Some(delegate) = delegate() {
        for key in observed(view) {
            // SAFETY: added in `Browser::make`, and taken off once.
            unsafe {
                let _: () = msg_send![view, removeObserver: &*delegate, forKeyPath: &*nsstring(key)];
            }
        }
    }
}

/// A view goes to the whole screen or comes back, or its page began to load
/// something or has nothing left to.
pub(super) extern "C" fn view_changed(_this: &AnyObject, _sel: Sel, path: *mut AnyObject, view: *mut AnyObject, _change: *mut AnyObject, _context: *mut c_void) {
    // SAFETY: the object observed, a live WKWebView, on the main thread, and
    // the NSString it was observed by.
    let (Some(view), path) = (unsafe { (view.as_ref(), path.as_ref()) }) else {
        return;
    };
    if path.and_then(ns_text).as_deref() == Some(REQUESTS) {
        // SAFETY: observed only when the view has it; it answers a BOOL.
        let busy: bool = unsafe { msg_send![view, _networkRequestsInProgress] };
        entry(view, |e| e.loads.counts(busy, Instant::now()));
        return;
    }
    // SAFETY: as in `leave_full`.
    let state: isize = unsafe { msg_send![view, fullscreenState] };
    // One that is let go has no entry, and gives it back.
    let known = entry(view, |e| (e.pane, state == FULL && e.full.gives_back(e.hosts.is_some())));
    match (state, known) {
        (FULL, None | Some((_, true))) => end_full(view),
        (NOT_FULL, Some((pane, _))) => push(Event::Returned(pane)),
        (NOT_FULL, None) => {
            let at = |l: &Retained<AnyObject>| std::ptr::eq(Retained::as_ptr(l), view);
            let gone = LEAVING.with(|l| {
                let mut leaving = l.borrow_mut();
                leaving.iter().position(at).map(|i| leaving.remove(i))
            });
            if let Some(gone) = gone {
                stop_observing(&gone);
                // After WebKit is done with it here; the message holds it.
                // SAFETY: on the main thread; it takes and answers nothing.
                unsafe {
                    let _: () = msg_send![
                        &gone,
                        performSelectorOnMainThread: sel!(removeFromSuperview),
                        withObject: std::ptr::null::<AnyObject>(),
                        waitUntilDone: Bool::NO
                    ];
                }
            }
        }
        _ => {}
    }
}

/// The view came to another window or to none. In none it is for WebKit's
/// doing (see `Browser::place`).
extern "C" fn moved_to_window(this: &AnyObject, _sel: Sel) {
    // SAFETY: as in `mouse_down`; `window` is an object or nil.
    let window: Option<Retained<AnyObject>> = unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), viewDidMoveToWindow];
        }
        msg_send_id![this, window]
    };
    // Not of a view that is let go.
    if window.is_none()
        && let Some(pane) = entry(this, |e| e.pane)
    {
        push(Event::Returned(pane));
    }
}

/// Puts `view` over `content` where `frame` says, in points from its top left;
/// `at` and `hidden` keep where it is. True when it is to be hidden now, which
/// is left to the caller.
pub(in crate::webview) unsafe fn place_view(view: &AnyObject, content: &AnyObject, frame: Option<Frame>, at: &Cell<Option<Frame>>, hidden: &Cell<bool>) -> bool {
    // SAFETY: the caller passes two live NSViews, on the main thread.
    unsafe {
        // WebKit leaves it in no window when it ends the whole screen in a
        // hurry.
        let its: Option<Retained<AnyObject>> = msg_send_id![view, superview];
        let ours: Option<Retained<AnyObject>> = msg_send_id![content, superview];
        if let (None, Some(ours)) = (its, ours) {
            at.set(None);
            let _: () = msg_send![&ours, addSubview: view, positioned: ABOVE, relativeTo: content];
        }
        let Some(frame) = frame.filter(|f| f.w >= 1.0 && f.h >= 1.0) else {
            return !hidden.replace(true);
        };
        let flipped: bool = msg_send![content, isFlipped];
        let bounds: Frame = msg_send![content, bounds];
        let local = if flipped { frame } else { Frame { y: bounds.h - frame.y - frame.h, ..frame } };
        let superview: Option<Retained<AnyObject>> = msg_send_id![content, superview];
        if let Some(superview) = superview {
            // The superview counts from the bottom: the same `frame` is
            // elsewhere in it once the window's height changed.
            let to: Frame = msg_send![content, convertRect: local, toView: &*superview];
            if at.replace(Some(to)) != Some(to) {
                let _: () = msg_send![view, setFrame: to];
            }
        }
        if hidden.replace(false) {
            let _: () = msg_send![view, setHidden: Bool::NO];
        }
        false
    }
}

/// Puts `view` beside its window, as large as it is: nobody sees it or points
/// at it there, and to WebKit it is a page that shows.
///
/// # Safety
/// On the main thread; `view` is a live NSView.
pub(super) unsafe fn put_aside(view: &AnyObject) {
    unsafe {
        let at: Frame = msg_send![view, frame];
        let _: () = msg_send![view, setFrame: Frame { x: ASIDE, ..at }];
    }
}

/// Whether the page of `view` rests while other windows cover its own. Where
/// that cannot be set it does.
///
/// # Safety
/// On the main thread; `view` is a WKWebView.
pub(super) unsafe fn sees_itself_covered(view: &AnyObject, on: bool) {
    unsafe {
        let known: bool = msg_send![view, respondsToSelector: sel!(_setWindowOcclusionDetectionEnabled:)];
        if known {
            let _: () = msg_send![view, _setWindowOcclusionDetectionEnabled: Bool::new(on)];
        }
    }
}

/// Whether the page of `view` leaves its window's keys where they are when it gives a
/// field of its own the focus. Else WebKit takes them at each such field and NyX takes
/// them back, and each time macOS changes the input method, which can hold up the
/// whole app: 3 seconds at a time with the Vietnamese one, when several pages fill
/// in forms at once. Where that cannot be set the page takes them.
///
/// # Safety
/// On the main thread; `view` is a WKWebView.
pub(super) unsafe fn leaves_the_keys(view: &AnyObject, on: bool) {
    unsafe {
        let known: bool = msg_send![view, respondsToSelector: sel!(_setShouldSuppressFirstResponderChanges:)];
        if known {
            let _: () = msg_send![view, _setShouldSuppressFirstResponderChanges: Bool::new(on)];
        }
    }
}

/// Whether `view`, or a view in it, gets its window's keys.
pub(in crate::webview) fn holds_keys(view: &AnyObject) -> bool {
    // SAFETY: on the main thread; `view` is a live NSView. The first
    // responder may be the window itself, which is no view.
    unsafe {
        let window: Option<Retained<AnyObject>> = msg_send_id![view, window];
        let Some(window) = window else {
            return false;
        };
        let responder: Option<Retained<AnyObject>> = msg_send_id![&window, firstResponder];
        let Some(responder) = responder else {
            return false;
        };
        let is_view: bool = msg_send![&responder, isKindOfClass: class!(NSView)];
        is_view && msg_send![&responder, isDescendantOf: view]
    }
}

/// WebKit draws pages about 60 times a second, also where the screen shows 120,
/// but for those where this is `on`. Where it is not known the page is as it was.
///
/// # Safety
/// On the main thread; `prefs` is a WKPreferences.
pub(super) unsafe fn as_fast_as_the_screen(prefs: &AnyObject, on: bool) {
    unsafe {
        let class = class!(WKPreferences);
        let known: bool = msg_send![class, respondsToSelector: sel!(_features)];
        let sets: bool = msg_send![prefs, respondsToSelector: sel!(_setEnabled:forFeature:)];
        if !known || !sets {
            return;
        }
        let features: Retained<AnyObject> = msg_send_id![class, _features];
        let count: usize = msg_send![&features, count];
        for i in 0..count {
            let feature: Retained<AnyObject> = msg_send_id![&features, objectAtIndex: i];
            let key: Option<Retained<AnyObject>> = msg_send_id![&feature, key];
            let is: bool = key.is_some_and(|key| msg_send![&key, isEqualToString: &*nsstring("PreferPageRenderingUpdatesNear60FPSEnabled")]);
            if is {
                let _: () = msg_send![prefs, _setEnabled: Bool::new(!on), forFeature: &*feature];
            }
        }
    }
}

/// A WKWebView that reports clicks and gives NyX its own keys, made once.
pub(super) fn view_class() -> Option<&'static AnyClass> {
    if let Some(made) = AnyClass::get("NyXBrowserWebView") {
        return Some(made);
    }
    let mut builder = ClassBuilder::new("NyXBrowserWebView", AnyClass::get("WKWebView")?)?;
    // SAFETY: each function has the signature its selector has in AppKit.
    unsafe {
        builder.add_method(sel!(mouseDown:), mouse_down as extern "C" fn(_, _, _));
        builder.add_method(sel!(rightMouseDown:), right_mouse_down as extern "C" fn(_, _, _));
        builder.add_method(sel!(performKeyEquivalent:), key_equivalent as extern "C" fn(_, _, _) -> _);
        builder.add_method(sel!(keyDown:), key_down as extern "C" fn(_, _, _));
        builder.add_method(sel!(flagsChanged:), flags_changed as extern "C" fn(_, _, _));
        builder.add_method(sel!(resignFirstResponder), resign_keys as extern "C" fn(_, _) -> _);
        builder.add_method(sel!(setMarkedText:selectedRange:replacementRange:), set_marked_text as extern "C" fn(_, _, _, _, _));
        builder.add_method(sel!(unmarkText), unmark_text as extern "C" fn(_, _));
        builder.add_method(sel!(insertText:replacementRange:), insert_text as extern "C" fn(_, _, _, _));
        builder.add_method(sel!(willOpenMenu:withEvent:), will_open_menu as extern "C" fn(_, _, _, _));
        builder.add_method(sel!(viewDidMoveToWindow), moved_to_window as extern "C" fn(_, _));
    }
    Some(builder.register())
}
