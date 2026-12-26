//! What a page is left for, and what comes of it.

use super::*;

/// The URL an NSError is about.
pub(super) unsafe fn error_url(error: &AnyObject) -> Option<String> {
    // SAFETY: the caller passes an NSError; under this key is an NSURL,
    // checked before it is read as one.
    unsafe {
        let info: Option<Retained<AnyObject>> = msg_send_id![error, userInfo];
        let url: Option<Retained<AnyObject>> = msg_send_id![&info?, objectForKey: &*nsstring("NSErrorFailingURLKey")];
        let url = url?;
        let is_url: bool = msg_send![&url, isKindOfClass: class!(NSURL)];
        if !is_url {
            return None;
        }
        url_parts(Retained::as_ptr(&url).cast_mut()).map(|(text, _)| text)
    }
}

/// Another page is there: it runs, and nothing is composed in it yet.
pub(super) fn arrives(entry: &mut Entry) {
    entry.dead = false;
    entry.composing = false;
    entry.stayed = false;
    entry.leaves = false;
    entry.ours = false;
    entry.going = None;
    entry.pages += 1;
    entry.hangs = false;
    entry.freed = None;
    entry.ended = false;
    // WebKit tells no end of what the page before still loaded.
    entry.loads = Loads::default();
}

/// Whether the page's process is to end before a load of the person's: noted,
/// so that its end is not taken for a crash.
pub(super) fn ends(entry: &mut Entry, now: Instant) -> bool {
    let freed = entry.freed.is_some_and(|at| now.saturating_duration_since(at) < CATCHES_UP);
    let ends = entry.hosts.is_none() && !freed && std::mem::take(&mut entry.hangs);
    entry.ended |= ends;
    ends
}

/// Whether a navigation is the one NyX `asked` for last; `None` when WebKit
/// does not tell which it is.
pub(super) fn is_asked(navigation: Option<*const AnyObject>, asked: Option<&Retained<AnyObject>>) -> Option<bool> {
    navigation.map(|n| !n.is_null() && asked.is_some_and(|a| Retained::as_ptr(a) == n))
}

pub(super) extern "C" fn decide_action(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, action: *mut AnyObject, handler: *mut Decision) {
    // SAFETY: WebKit passes a WKNavigationAction and a handler that must
    // be called once. `_isRedirect` is WebKit's own and asked for first.
    unsafe {
        let verdict = (|| {
            let request: Retained<AnyObject> = msg_send_id![action, request];
            let url: *mut AnyObject = msg_send![&request, URL];
            let (url, _) = url_parts(url)?;
            let method: Option<Retained<AnyObject>> = msg_send_id![&request, HTTPMethod];
            let method = method.and_then(|m| ns_text(&m)).unwrap_or_default();
            let kind: isize = msg_send![action, navigationType];
            let source: *mut AnyObject = msg_send![action, sourceFrame];
            // A frame of another site sends its own forms, which no agent
            // can reach.
            let from_page = source.is_null() || msg_send![source, isMainFrame];
            let frame_of = if from_page { String::new() } else { frame_host(source) };
            let flags: usize = msg_send![action, modifierFlags];
            let button: isize = msg_send![action, buttonNumber];
            let tab = in_new_tab(flags, button).filter(|_| kind == LINK_ACTIVATED);
            // `<a download>`.
            let download: bool = msg_send![action, shouldPerformDownload];
            let target: *mut AnyObject = msg_send![action, targetFrame];
            let goes = if target.is_null() {
                Goes::Window
            } else {
                let main: bool = msg_send![target, isMainFrame];
                if main { Goes::Page } else { Goes::Frame }
            };
            let known: bool = msg_send![action, respondsToSelector: sel!(_isRedirect)];
            let redirect: bool = known && msg_send![action, _isRedirect];
            // WebKit's own, asked for first: the very object a load answers.
            let known: bool = msg_send![action, respondsToSelector: sel!(_mainFrameNavigation)];
            let navigation = known.then(|| forwarded(action, sel!(_mainFrameNavigation)));
            let to = host_of(&url);
            // The page may have given itself another address since it came.
            let part = kind != RELOAD && kind != FORM_SUBMITTED && view.as_ref().is_some_and(|v| is_part_of(&url, &view_url(v)));
            let (verdict, event) = entry(view, |e| {
                let pane = e.pane;
                let refused = |why: String| Some(Event::Refused { pane, url: url.clone(), why });
                let home = home(redirect, e.host.as_deref(), e.started.as_ref().map(|s| s.host.as_str()));
                // What leaves the page where it is is still held to where the
                // page may go.
                let aside = |then: Verdict, event: Option<Event>| match decide(&url, Goes::Page, false, home, e.hosts.as_deref()) {
                    Verdict::Block => (Verdict::Block, Some(Event::Blocked { pane, url: url.clone() })),
                    Verdict::Cancel => (Verdict::Cancel, refused(not_opened(&url)).filter(|_| from_page)),
                    _ => (then, event),
                };
                if download && !e.downloads {
                    return (Verdict::Cancel, refused("NyX does not download files".into()).filter(|_| from_page));
                }
                if download {
                    return aside(Verdict::Download, None);
                }
                if let Some(front) = tab.filter(|_| !redirect && to.is_some()) {
                    return aside(Verdict::Cancel, Some(Event::NewTab { pane, url: url.clone(), front, asked: true }));
                }
                let asked = is_asked(navigation, e.asked.as_ref());
                let reloads = goes == Goes::Page && !redirect && asked != Some(false) && std::mem::take(&mut e.forms.reloads);
                // A redirect goes on with what was let through.
                if goes == Goes::Page && !redirect && sends_again(kind, &method) {
                    if e.forms.loads_without(&url, &e.url, reloads) {
                        let ours = asked.unwrap_or(true);
                        // A load of a part of the page says nothing of its own
                        // (see below).
                        e.forms.goes(&url, &e.url, kind, &method, false, ours);
                        return (Verdict::Cancel, Some(Event::Again { pane, url: url.clone(), ours }));
                    }
                    return (Verdict::Cancel, Some(not_again(pane, &url, e.dead)));
                }
                if goes == Goes::Page && redirect && e.hosts.is_some() && e.forms.strays(&url, &e.url, &method) {
                    let why = "a form the page sent by itself was to go on to another site, so it was stopped there";
                    return (Verdict::Cancel, refused(why.into()));
                }
                let inside = e.forms.holds_frame(&frame_of, e.host.as_deref());
                let form = !redirect && is_web(&url) && (from_page || inside || goes != Goes::Frame);
                // Not in place of a load NyX asked for.
                let own = goes == Goes::Page && from_page && kind == FORM_SUBMITTED && e.hosts.is_some() && e.pass.is_none() && e.forms.may_send(&url, &e.url);
                if form && !own && sends_unasked(&url, kind, e.hosts.is_some(), e.form.as_deref()) {
                    let why = "the page tried to send a form the person was not asked about, so it was not sent";
                    return (Verdict::Cancel, refused(why.into()));
                }
                // Until the load NyX asked for shows, it is what goes to
                // its host. Without `_isRedirect` a redirect is taken for
                // the page's own doing, and held to the page's host.
                let ours = !redirect && e.pass.as_ref().is_some_and(|p| p.host == to);
                let verdict = decide(&url, goes, ours, home, e.hosts.as_deref());
                if goes == Goes::Page && !redirect && verdict == Verdict::Allow {
                    e.stayed = false;
                    e.leaves = true;
                    e.ours = is_asked(navigation, e.asked.as_ref()).unwrap_or(ours || matches!(kind, BACK_FORWARD | RELOAD));
                    e.started = to.map(|host| Started { host, url: url.clone() });
                    if goes_on(&url, &e.url, kind) {
                        e.forms.goes(&url, &e.url, kind, &method, own, e.ours);
                        if !part {
                            e.going = Some(Going { navigation: navigation.map_or(0, |n| n as usize), since: Instant::now(), begun: false });
                        }
                    }
                }
                if form && kind == FORM_SUBMITTED && verdict == Verdict::Allow {
                    // Allowed once.
                    e.form = None;
                }
                let event = match verdict {
                    Verdict::Block => Some(Event::Blocked { pane, url: url.clone() }),
                    // The load NyX asked for was sent on to it.
                    Verdict::Cancel if goes == Goes::Page && redirect && e.pass.is_some() => {
                        Some(Event::Failed { pane, url: url.clone(), failure: Failure::Other(not_opened(&url)) })
                    }
                    Verdict::Cancel if goes != Goes::Frame => refused(not_opened(&url)),
                    _ => None,
                };
                (verdict, event)
            })?;
            if let Some(event) = event {
                push(event);
            } else if goes == Goes::Page && verdict == Verdict::Allow {
                // The page is being left from now on, not only once WebKit
                // says that the load began.
                changed(view);
            }
            Some(verdict)
        })();
        let answer = match verdict {
            Some(Verdict::Allow) => ALLOW,
            Some(Verdict::Download) => DOWNLOAD,
            _ => CANCEL,
        };
        if let Some(handler) = handler.as_ref() {
            handler.call((answer,));
        }
    }
}

pub(super) extern "C" fn decide_response(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, response: *mut AnyObject, handler: *mut Decision) {
    // SAFETY: WebKit passes a WKNavigationResponse and a handler that must
    // be called once. The answer it holds is an NSURLResponse.
    unsafe {
        let shows: bool = msg_send![response, canShowMIMEType];
        let main: bool = msg_send![response, isForMainFrame];
        let answer: Option<Retained<AnyObject>> = msg_send_id![response, response];
        let keeps = entry(view, |e| e.downloads) == Some(true) && (!shows || answer.as_deref().is_some_and(|a| to_keep(a)));
        if keeps && main {
            // It ends here: no page comes of it.
            entry(view, |e| e.started = None);
        } else if main {
            let refreshes = answer.as_deref().is_some_and(|a| says_refresh(a));
            entry(view, |e| e.refreshes = refreshes);
        }
        if !shows && !keeps && main {
            let url: *mut AnyObject = answer.as_ref().map_or(std::ptr::null_mut(), |a| msg_send![a, URL]);
            let url = url_parts(url).map(|(text, _)| text).unwrap_or_default();
            if let Some(pane) = entry(view, |e| e.pane) {
                push(Event::Failed { pane, url, failure: Failure::Other("NyX can\u{2019}t show this kind of file".into()) });
            }
        }
        if let Some(handler) = handler.as_ref() {
            let policy = if keeps { DOWNLOAD } else if shows { ALLOW } else { CANCEL };
            handler.call((policy,));
        }
    }
}

/// Whether a server says that what it answers is to be kept.
unsafe fn to_keep(answer: &AnyObject) -> bool {
    // SAFETY: the caller passes an NSURLResponse.
    unsafe { header(answer, "Content-Disposition") }.is_some_and(|h| is_attachment(&h))
}

/// Whether a server says that its page goes on to another by itself.
unsafe fn says_refresh(answer: &AnyObject) -> bool {
    // SAFETY: the caller passes an NSURLResponse.
    unsafe { header(answer, "Refresh") }.is_some()
}

unsafe fn header(answer: &AnyObject, name: &str) -> Option<String> {
    // SAFETY: the caller passes an NSURLResponse; the header is asked for
    // only of the kind that has any.
    unsafe {
        let http: bool = msg_send![answer, isKindOfClass: class!(NSHTTPURLResponse)];
        if !http {
            return None;
        }
        let header: Option<Retained<AnyObject>> = msg_send_id![answer, valueForHTTPHeaderField: &*nsstring(name)];
        header.and_then(|h| ns_text(&h))
    }
}

pub(super) fn changed(view: *const AnyObject) {
    if let Some(pane) = entry(view, |e| e.pane) {
        push(Event::Changed(pane));
    }
}

/// `didStartProvisionalNavigation:`, and a server's redirect after it.
pub(super) extern "C" fn did_start(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, navigation: *mut AnyObject) {
    entry(view, |e| {
        // The page before was asked by now.
        e.leaves = false;
        e.going = Some(Going { navigation: navigation as usize, since: Instant::now(), begun: true });
    });
    changed(view);
}

/// `navigation` failed: the page is not left for it. That of another, such as
/// the page's own that is cut off, says nothing of the one on its way.
pub(super) fn stops_going(entry: &mut Entry, navigation: *const AnyObject) {
    entry.going.take_if(|g| navigation.is_null() || g.navigation == 0 || g.navigation == navigation as usize);
}

/// Tells whether the page sends itself on to another. WebKit does that only
/// once all of the page is there, and says nothing of it before.
const GOES_ON: &str = "document.querySelector('meta[http-equiv=\"refresh\" i]') ? 'yes' : 'no'";

/// WebKit's own news, which its public delegate does not have: the document
/// is all there. Without it a page counts as ready when it is finished.
pub(super) extern "C" fn did_ready(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, _navigation: *mut AnyObject) {
    let Some((page, false)) = entry(view, |e| (e.pages, e.refreshes)) else {
        return;
    };
    // SAFETY: `view` is one of ours, alive while WebKit calls its delegate.
    let Some(live) = (unsafe { view.as_ref() }) else {
        return;
    };
    // A page at work may take long to answer.
    let since = Instant::now();
    run(live, GOES_ON, false, move |said| {
        // Another page may be there by now.
        if said.as_deref() == Ok("no")
            && let Some((pane, true)) = entry(view, |e| (e.pane, e.pages == page))
        {
            changed(view);
            push(Event::Ready { pane, since });
        }
    });
}

/// Word from NyX's own script in a page: the tag of a wait that is over, or
/// what became of what an agent points at.
pub(super) extern "C" fn script_tells(_this: &AnyObject, _sel: Sel, _controller: *mut AnyObject, message: *mut AnyObject) {
    // SAFETY: WebKit passes a WKScriptMessage, whose body is any object and
    // whose view may be gone.
    let (view, body) = unsafe {
        let Some(message) = message.as_ref() else { return };
        let view: *mut AnyObject = msg_send![message, webView];
        let body: *mut AnyObject = msg_send![message, body];
        (view, body.as_ref().and_then(ns_text))
    };
    let (Some(text), Some(pane)) = (body, entry(view, |e| e.pane)) else { return };
    if let Some((tag, idle)) = crate::pagescript::parse_told(&text) {
        push(Event::Holds { pane, tag, idle });
    } else if let Some((n, points)) = crate::pagescript::parse_points(&text) {
        push(Event::Points { pane, n, points });
    } else if let Some(seen) = crate::pagescript::pilot::parse_message(&text) {
        push(Event::PilotSees { pane, seen });
    }
}

/// The load NyX asked for is over, if `navigation` is that one.
fn end_pass(entry: &mut Entry, navigation: *const AnyObject) -> Option<Pass> {
    let over = |p: &Pass| navigation.is_null() || p.navigation.as_ref().is_some_and(|n| Retained::as_ptr(n) == navigation);
    if entry.pass.as_ref().is_some_and(over) { entry.pass.take() } else { None }
}

pub(super) extern "C" fn did_commit(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, navigation: *mut AnyObject) {
    // SAFETY: `view` is one of ours, alive while WebKit calls its delegate.
    let url = unsafe { view.as_ref().map(|v| view_url(v)).unwrap_or_default() };
    // The pass is let go only out here: it holds an object.
    let Some((pane, lost, _over)) = entry(view, |e| {
        arrives(e);
        e.forms.arrives(&url);
        e.host = host_of(&url);
        // An address WebKit will not load (a port it keeps from pages) ends
        // as an empty page, and with no error.
        let lost = if is_lost(&url, e.started.as_ref()) { e.started.take().map(|s| s.url) } else { None };
        e.lost = lost.is_some();
        if e.started.as_ref().is_some_and(|s| Some(&s.host) == e.host.as_ref()) {
            e.started = None;
        }
        e.url = url;
        (e.pane, lost, end_pass(e, navigation))
    }) else {
        return;
    };
    // What the page before asked is moot.
    withdraw(view, true);
    changed(view);
    push(Event::Committed(pane));
    if let Some(url) = lost {
        push(Event::Failed { pane, url, failure: Failure::Other("WebKit does not open this address or port".into()) });
    }
}

pub(super) extern "C" fn did_finish(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, _navigation: *mut AnyObject) {
    changed(view);
    if let Some((pane, false)) = entry(view, |e| (e.pane, std::mem::take(&mut e.lost))) {
        push(Event::Finished(pane));
    }
}

/// `didFailProvisionalNavigation:` (nothing shown yet) and
/// `didFailNavigation:` (part of the page is).
pub(super) extern "C" fn did_fail(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, navigation: *mut AnyObject, error: *mut AnyObject) {
    entry(view, |e| stops_going(e, navigation));
    let Some((pane, _over)) = entry(view, |e| (e.pane, end_pass(e, navigation))) else {
        return;
    };
    changed(view);
    // SAFETY: WebKit passes a live view of ours and an NSError.
    unsafe {
        let (Some(view), Some(error)) = (view.as_ref(), error.as_ref()) else {
            return;
        };
        let domain: Option<Retained<AnyObject>> = msg_send_id![error, domain];
        let domain = domain.and_then(|d| ns_text(&d)).unwrap_or_default();
        let code: isize = msg_send![error, code];
        if let Some(failure) = failure(&domain, code, &error_text(error)) {
            let url = error_url(error).unwrap_or_else(|| view_url(view));
            push(Event::Failed { pane, url, failure });
        }
    }
}

/// The pass of a load that went with the page's process: WebKit tells of no
/// end of it. Not when NyX `ended` that process, for a load that comes next.
pub(super) fn lost_pass(entry: &mut Entry, ended: bool) -> Option<Pass> {
    if ended { None } else { entry.pass.take() }
}

pub(super) extern "C" fn content_died(_this: &AnyObject, _sel: Sel, view: *mut AnyObject) {
    // Loaded again, unless it keeps dying. A page that came from a form is
    // not: `decide_action` stops that, and says why.
    // The pass is let go only out here: it holds an object.
    let Some((pane, ended, revive, _over)) = entry(view, |e| {
        e.dead = true;
        e.loads = Loads::default();
        e.going = None;
        e.hangs = false;
        let ended = std::mem::take(&mut e.ended);
        (e.pane, ended, !ended && may_revive(&mut e.deaths, Instant::now()), lost_pass(e, ended))
    }) else {
        return;
    };
    withdraw(view, true);
    if ended {
        // NyX ended it, and loads something next.
        return;
    }
    // SAFETY: `view` is one of ours, alive while WebKit calls its delegate.
    unsafe {
        if revive {
            let _: Option<Retained<AnyObject>> = msg_send_id![view, reload];
            changed(view);
        } else if let Some(view) = view.as_ref() {
            let url = view_url(view);
            push(Event::Failed { pane, url, failure: Failure::Other("The page keeps crashing".into()) });
        }
    }
}

/// WebKit's own news, which its public delegate does not have: the page has
/// not answered for some seconds.
pub(super) extern "C" fn hangs(_this: &AnyObject, _sel: Sel, view: *mut AnyObject) {
    entry(view, |e| e.hangs = true);
}

/// It answers again.
pub(super) extern "C" fn answers(_this: &AnyObject, _sel: Sel, view: *mut AnyObject) {
    entry(view, |e| e.hangs = false);
}

/// A page's new window: no view is made, NyX hears where it leads.
pub(super) extern "C" fn new_window(
    _this: &AnyObject,
    _sel: Sel,
    view: *mut AnyObject,
    _config: *mut AnyObject,
    action: *mut AnyObject,
    _features: *mut AnyObject,
) -> *mut AnyObject {
    // SAFETY: WebKit passes a WKNavigationAction.
    unsafe {
        let request: Retained<AnyObject> = msg_send_id![action, request];
        let url: *mut AnyObject = msg_send![&request, URL];
        let parts = url_parts(url);
        // One for a script to fill.
        if parts.as_ref().is_none_or(|(url, _)| url.is_empty() || url == "about:blank")
            && let Some(pane) = entry(view, |e| e.pane)
        {
            push(Event::Refused { pane, url: String::new(), why: EMPTY_WINDOW.into() });
        }
        if let Some((url, _)) = parts.filter(|(url, _)| matches!(url_scheme(url).as_str(), "http" | "https" | "blob"))
            && let Some(pane) = entry(view, |e| e.pane)
        {
            let flags: usize = msg_send![action, modifierFlags];
            let button: isize = msg_send![action, buttonNumber];
            let method: Option<Retained<AnyObject>> = msg_send_id![&request, HTTPMethod];
            let method = method.and_then(|m| ns_text(&m)).unwrap_or_default();
            push(window_wanted(pane, url, &method, in_new_tab(flags, button).unwrap_or(true)));
        }
    }
    std::ptr::null_mut()
}
