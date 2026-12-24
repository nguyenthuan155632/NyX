//! What a page fetches, and when it rests.

use super::*;

/// The loads of a page, the oldest first.
///
/// WebKit does not tell of the end of what a script of the page gave up. It
/// does tell whether anything is on its way, but counts only what began while
/// the page itself loaded, or because of a click or a key.
#[derive(Default)]
pub(in crate::webview) struct Loads {
    pub(super) all: Vec<Load>,
    /// Those of them that it counts.
    pub(super) counted: HashSet<u64>,
    /// Since when some of those are on their way, or none.
    busy: Option<Instant>,
    idle: Option<Instant>,
    /// Those whose answer began, when the last of it came, and for how long
    /// more of it is waited for.
    unread: Vec<(u64, Instant, Duration)>,
}

/// How long a load that ended is remembered: longer than any step waits for
/// what it started.
pub(super) const REMEMBERED: Duration = Duration::from_secs(15);
/// Most loads of one page that are remembered. The oldest go first.
pub(super) const MOST_LOADS: usize = 1024;
/// How far the processes of WebKit are apart at the most in what they tell: of
/// a load, and of whether anything is on its way.
const CAUGHT_UP: Duration = Duration::from_millis(100);

impl Loads {
    /// `loading`: the page itself still loads.
    pub(in crate::webview) fn began(&mut self, id: u64, what: Fetched, name: &str, loading: bool, now: Instant) {
        // One that is sent on to another address is the same.
        if self.all.iter().rev().any(|l| l.id == id && l.ended.is_none()) {
            return;
        }
        if self.all.len() >= MOST_LOADS {
            let oldest = self.all.remove(0);
            self.counted.remove(&oldest.id);
        }
        // It is known to be counted when the count began with it.
        if loading || self.busy.is_some_and(|at| now.saturating_duration_since(at) <= CAUGHT_UP) {
            self.counted.insert(id);
        }
        self.all.push(Load { id, what, began: now, ended: None, name: name.into() });
    }

    pub(in crate::webview) fn ended(&mut self, id: u64, now: Instant) {
        if let Some(load) = self.all.iter_mut().rev().find(|l| l.id == id) {
            load.ended.get_or_insert(now);
        }
        self.unread.retain(|(of, ..)| *of != id);
        self.counted.remove(&id);
        self.all.retain(|l| l.ended.is_none_or(|at| now.saturating_duration_since(at) < REMEMBERED));
    }

    /// Some of its answer came at `now`. When a page does not read that, its
    /// end is not told of: with no more of it for as long as `most` it counts
    /// as over then. `None`: as long as before.
    pub(in crate::webview) fn answered(&mut self, id: u64, most: Option<Duration>, now: Instant) {
        match self.unread.iter_mut().find(|(of, ..)| *of == id) {
            Some((_, at, _)) => *at = now,
            None => self.unread.extend(most.map(|most| (id, now, most))),
        }
    }

    /// When the first of those is over.
    pub(in crate::webview) fn next(&self) -> Option<Instant> {
        self.unread.iter().map(|(_, at, most)| *at + *most).min()
    }

    /// The server sends it for as long as the page listens: nothing waits for
    /// its end.
    pub(in crate::webview) fn streams(&mut self, id: u64) {
        self.all.retain(|l| l.id != id);
        self.counted.remove(&id);
    }

    /// Something of what WebKit counts is on its way from now on, or nothing.
    pub(super) fn counts(&mut self, busy: bool, now: Instant) {
        (self.busy, self.idle) = if busy { (Some(now), None) } else { (None, Some(now)) };
        if busy {
            let just = self.all.iter().rev().take_while(|l| now.saturating_duration_since(l.began) <= CAUGHT_UP);
            self.counted.extend(just.filter(|l| l.ended.is_none()).map(|l| l.id));
        }
    }

    pub(in crate::webview) fn now(&mut self, now: Instant) -> Fetching {
        // Nothing is on its way, and the next load is not only told of late:
        // what has no end by now was given up.
        if let Some(at) = self.idle.take_if(|at| now.saturating_duration_since(*at) >= CAUGHT_UP) {
            for load in self.all.iter_mut().filter(|l| self.counted.contains(&l.id)) {
                load.ended.get_or_insert(at.max(load.began));
            }
            self.counted.clear();
        }
        for (id, at, _) in self.unread.extract_if(.., |(_, at, most)| *at + *most <= now) {
            if let Some(load) = self.all.iter_mut().rev().find(|l| l.id == id) {
                load.ended.get_or_insert(at.max(load.began));
            }
        }
        Fetching { loads: self.all.clone() }
    }
}

/// Most characters of an address in the name of a load.
pub(super) const MOST_NAMED: usize = 60;

/// How a load of `url` by `method` is told of in a page at `page`: `GET
/// /api/search…`, with the host when that is another.
pub(in crate::webview) fn load_name(method: &str, url: &str, page: &str) -> String {
    let place = |url: &str| {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        (rest[..end].to_string(), rest[end..].to_string())
    };
    let ((host, path), (own, _)) = (place(url), place(page));
    let (path, more) = path.split_once(['?', '#']).map_or((path.as_str(), false), |(path, _)| (path, true));
    let path = if path.is_empty() { "/" } else { path };
    let named = if host == own { path.to_string() } else { format!("{host}{path}") };
    let cut: String = named.chars().take(MOST_NAMED).collect();
    let more = if more || cut.len() < named.len() { "…" } else { "" };
    format!("{method} {cut}{more}")
}

/// The type of what a server sends for as long as the page listens.
pub(in crate::webview) fn is_stream(kind: &str) -> bool {
    let kind = kind.trim_start().to_ascii_lowercase();
    ["text/event-stream", "multipart/x-mixed-replace"].iter().any(|s| kind.starts_with(s))
}

/// What a load of WebKit's type `kind` (`_WKResourceLoadInfoResourceType`) is
/// waited for as. Left out: what tells a server something (1 beacon, 2 report,
/// 9 ping), sound and video (7), the page itself (3), whose load NyX knows of,
/// and what has no type (-1), as event streams and the scripts of workers.
pub(super) fn fetched(kind: isize) -> Option<Fetched> {
    match kind {
        4 | 6 => Some(Fetched::Picture),
        // `fetch`, a script, a style sheet, XMLHttpRequest.
        5 | 10 | 11 | 12 => Some(Fetched::Data),
        _ => None,
    }
}

/// Has WebKit tell `delegate`, or nobody any more, of each load of the page in
/// `view`. This is WebKit's own, so it is asked for first: without it only
/// what changes in a page tells that it is at work.
///
/// # Safety
/// `view` is a WKWebView, on the main thread.
pub(super) unsafe fn hear_loads(view: &AnyObject, delegate: Option<&AnyObject>) {
    // SAFETY: the caller vouches for the view, which keeps the delegate weakly.
    unsafe {
        let known: bool = msg_send![view, respondsToSelector: sel!(_setResourceLoadDelegate:)];
        if known {
            let _: () = msg_send![view, _setResourceLoadDelegate: delegate.map_or(std::ptr::null(), std::ptr::from_ref)];
        }
    }
}

/// A load began: of the page itself or of a frame in it, which is not read and
/// so not waited for.
pub(super) extern "C" fn load_began(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, load: *mut AnyObject, request: *mut AnyObject) {
    // SAFETY: WebKit passes a `_WKResourceLoadInfo`, whose properties these
    // are, and an NSURLRequest.
    let (id, kind, inside) = unsafe {
        let Some(load) = load.as_ref() else { return };
        let id: u64 = msg_send![load, resourceLoadID];
        let kind: isize = msg_send![load, resourceType];
        let parent: *mut AnyObject = msg_send![load, parentFrame];
        (id, kind, !parent.is_null())
    };
    let Some(what) = fetched(kind).filter(|_| !inside) else { return };
    let now = Instant::now();
    // SAFETY: as above.
    let (method, url) = unsafe {
        let Some(request) = request.as_ref() else { return };
        let accepts: Option<Retained<AnyObject>> = msg_send_id![request, valueForHTTPHeaderField: &*nsstring("Accept")];
        if accepts.and_then(|a| ns_text(&a)).is_some_and(|a| is_stream(&a)) {
            return;
        }
        let method: Option<Retained<AnyObject>> = msg_send_id![request, HTTPMethod];
        let url: *mut AnyObject = msg_send![request, URL];
        (method.and_then(|m| ns_text(&m)).unwrap_or_default(), url_parts(url).map(|(text, _)| text).unwrap_or_default())
    };
    // SAFETY: a live WKWebView; it answers a BOOL.
    let loading: bool = unsafe { msg_send![view, isLoading] };
    entry(view, |e| {
        let name = load_name(&method, &url, &e.url);
        e.loads.began(id, what, &name, loading, now);
    });
}

/// The server began to answer it.
pub(super) extern "C" fn load_answers(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, load: *mut AnyObject, response: *mut AnyObject) {
    // SAFETY: as in `load_began`, with an NSURLResponse.
    let (id, kind) = unsafe {
        let (Some(load), Some(response)) = (load.as_ref(), response.as_ref()) else { return };
        let id: u64 = msg_send![load, resourceLoadID];
        let kind: Option<Retained<AnyObject>> = msg_send_id![response, MIMEType];
        (id, kind.and_then(|k| ns_text(&k)).unwrap_or_default())
    };
    if is_stream(&kind) {
        entry(view, |e| e.loads.streams(id));
    }
}

/// It ended, well or not.
pub(super) extern "C" fn load_ended(
    _this: &AnyObject,
    _sel: Sel,
    view: *mut AnyObject,
    load: *mut AnyObject,
    _error: *mut AnyObject,
    _response: *mut AnyObject,
) {
    // SAFETY: as in `load_began`.
    let id: u64 = unsafe {
        let Some(load) = load.as_ref() else { return };
        msg_send![load, resourceLoadID]
    };
    entry(view, |e| e.loads.ended(id, Instant::now()));
}
