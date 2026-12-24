//! Files on their way from a page.

use super::*;

/// Has download `id` written to `path`: a name nothing has yet, in a folder
/// that is there. False, and the download waits on, when something is at
/// `path`; false too when `id` waits for no place.
pub fn download_to(id: u64, path: &Path) -> bool {
    if path.symlink_metadata().is_ok() {
        return false;
    }
    if super::chrome::download_to(id, path) {
        return true;
    }
    // SAFETY: Foundation's message; `None` for a path with a zero byte.
    let Some(url) = (unsafe { file_url(path, false) }) else {
        return false;
    };
    let decide = DOWNLOADS.with(|d| {
        let mut downloads = d.borrow_mut();
        let download = downloads.get_mut(&id)?;
        let decide = download.decide.take()?;
        download.to = Some((path.to_path_buf(), SystemTime::now()));
        Some(decide)
    });
    let Some(decide) = decide else {
        return false;
    };
    decide.call((Retained::as_ptr(&url).cast_mut(),));
    true
}

/// Stops download `id`, asked about or under way, and removes what of it was
/// written. No event follows. False when there is no such download.
pub fn download_cancel(id: u64) -> bool {
    if super::chrome::download_cancel(id) {
        return true;
    }
    let Some(download) = DOWNLOADS.with(|d| d.borrow_mut().remove(&id)) else {
        return false;
    };
    end_download(download);
    true
}

/// Stops a download that is off the list.
fn end_download(download: Download) {
    if let Some(decide) = download.decide {
        return decide.call((std::ptr::null_mut(),));
    }
    let to = download.to;
    let done = RcBlock::new(move |_resume: *mut AnyObject| {
        if let Some((path, asked)) = &to {
            remove_partial(path, *asked);
        }
    });
    // SAFETY: a WKDownload, on the main thread; WebKit copies the block,
    // which takes an NSData or nil.
    unsafe {
        let _: () = msg_send![&download.object, cancel: &*done];
    }
}

/// How much of download `id` is there, and of how much when that is known,
/// in bytes. `None` once it is over.
pub fn download_progress(id: u64) -> Option<(u64, Option<u64>)> {
    if let Some(done) = super::chrome::download_progress(id) {
        return done;
    }
    let object = DOWNLOADS.with(|d| d.borrow().get(&id).map(|d| d.object.clone()))?;
    // SAFETY: a WKDownload, on the main thread; its progress is an
    // NSProgress.
    unsafe {
        let progress: Option<Retained<AnyObject>> = msg_send_id![&object, progress];
        let progress = progress?;
        let done: i64 = msg_send![&progress, completedUnitCount];
        let total: i64 = msg_send![&progress, totalUnitCount];
        Some((done.max(0) as u64, (total > 0).then_some(total as u64)))
    }
}

/// Removes the piece of a file a download left at `path`: only what was made
/// after the download was sent there, when nothing had that name.
pub(super) fn remove_partial(path: &Path, asked: SystemTime) {
    let ours = path.symlink_metadata().is_ok_and(|m| m.is_file() && m.created().is_ok_and(|at| at >= asked));
    if ours {
        let _ = std::fs::remove_file(path);
    }
}

/// The number of the download `object` is.
fn download_id(object: *const AnyObject) -> Option<u64> {
    DOWNLOADS.with(|d| d.borrow().iter().find(|(_, d)| Retained::as_ptr(&d.object) == object).map(|(&id, _)| id))
}

/// Takes the download `object` is off the list, with its number.
fn take_download(object: *const AnyObject) -> Option<(u64, Download)> {
    let id = download_id(object)?;
    DOWNLOADS.with(|d| d.borrow_mut().remove(&id)).map(|download| (id, download))
}

/// Stops the downloads of a view let go that were not told where to go:
/// nobody is left to say.
pub(super) fn drop_unanswered(view: *const AnyObject) {
    let view = view as usize;
    let gone: Vec<Download> =
        DOWNLOADS.with(|d| d.borrow_mut().extract_if(|_, d| d.view == view && d.to.is_none()).map(|(_, d)| d).collect());
    gone.into_iter().for_each(end_download);
}

/// A navigation, or the answer to one, became a download: it is kept, and
/// asks where to go next (see `download_place`).
pub(super) extern "C" fn became_download(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, from: *mut AnyObject, download: *mut AnyObject) {
    begins(view, from, download, false);
}

/// WebKit's own news, which its public delegate does not have: the person
/// chose to save an image or what a link leads to, in the page's menu.
pub(super) extern "C" fn chosen_download(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, download: *mut AnyObject) {
    begins(view, std::ptr::null_mut(), download, true);
}

fn begins(view: *mut AnyObject, from: *mut AnyObject, download: *mut AnyObject, chosen: bool) {
    // SAFETY: WebKit passes a WKDownload, which does not hold its delegate:
    // that one is kept for good. `from` is the WKNavigationAction or the
    // WKNavigationResponse, or nil.
    unsafe {
        let (Some(object), Some(delegate)) = (Retained::retain(download), delegate()) else {
            return;
        };
        let _: () = msg_send![&object, setDelegate: &*delegate];
        if let Some((pane, page)) = entry(view, |e| (e.pane, e.host.clone().unwrap_or_default())) {
            let (from, foreign) = started_by(&object, from, page);
            let (id, began) = (next_id(), Instant::now());
            let download = Download { view: view as usize, pane, object, from, foreign, began, decide: None, to: None };
            DOWNLOADS.with(|d| d.borrow_mut().insert(id, download));
            push(Event::DownloadBegan { pane, id, began, chosen });
        }
    }
}

/// The host that started `download`, and whether it is a frame's of another
/// site than `page`, the host of the page. Before macOS 15.2 the download does
/// not tell its frame, but what it came `from` does.
pub(super) unsafe fn started_by(download: &AnyObject, from: *const AnyObject, page: String) -> (String, bool) {
    // SAFETY: the caller passes a WKDownload, and a WKNavigationAction, a
    // WKNavigationResponse or nil. Each message is asked for first; each
    // answers a WKFrameInfo or nil.
    unsafe {
        let get = |of: *const AnyObject, sel: Sel| -> Option<*const AnyObject> {
            let known: bool = !of.is_null() && msg_send![of, respondsToSelector: sel];
            known.then(|| forwarded(of, sel)).filter(|frame| !frame.is_null())
        };
        let frame = get(download, sel!(originatingFrame)).or_else(|| get(from, sel!(sourceFrame))).or_else(|| get(from, sel!(_frame)));
        let Some(frame) = frame else {
            return (page, false);
        };
        let main: bool = msg_send![frame, isMainFrame];
        let host = frame_host(frame);
        if main || same_site(&host, &page) {
            return (page, false);
        }
        // One with no host of its own, such as a sandboxed one, is no site's.
        (if host.is_empty() { page } else { host }, true)
    }
}

/// The app says where a download goes, not the page.
pub(super) extern "C" fn download_place(
    _this: &AnyObject,
    _sel: Sel,
    download: *mut AnyObject,
    response: *mut AnyObject,
    name: *mut AnyObject,
    done: *mut KeyDone,
) {
    // SAFETY: WebKit passes a WKDownload, an NSURLResponse, an NSString and a
    // handler to be called once, which is copied to be kept. The response is
    // sent unchecked messages, in case it is a stand-in as a challenge is.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let asked = download_id(download).and_then(|id| {
            DOWNLOADS.with(|d| {
                let mut downloads = d.borrow_mut();
                let download = downloads.get_mut(&id)?;
                download.decide = Some(done.clone());
                Some((download.pane, id, download.from.clone(), download.foreign, download.began))
            })
        });
        let Some((pane, id, from, foreign, began)) = asked else {
            // The view went before it came to this.
            return done.call((std::ptr::null_mut(),));
        };
        let mut host = String::new();
        if !response.is_null() {
            let url = url_parts(forwarded(response, sel!(URL)).cast_mut()).map(|(text, _)| text).unwrap_or_default();
            host = download_host(&url);
        }
        let name = name.as_ref().and_then(|n| ns_text(n)).unwrap_or_default();
        if host.is_empty() {
            // Made by the page itself (`data:`).
            host = from;
        }
        push(Event::DownloadAsked { pane, id, host, name, foreign, began });
    }
}

pub(super) extern "C" fn download_finished(_this: &AnyObject, _sel: Sel, download: *mut AnyObject) {
    if let Some((id, download)) = take_download(download)
        && let Some((path, _)) = download.to
    {
        push(Event::DownloadDone { pane: download.pane, id, path });
    }
}

pub(super) extern "C" fn download_failed(_this: &AnyObject, _sel: Sel, download: *mut AnyObject, error: *mut AnyObject, _resume: *mut AnyObject) {
    // One NyX cancelled is not in the list any more.
    let Some((id, download)) = take_download(download) else {
        return;
    };
    if let Some(decide) = download.decide {
        decide.call((std::ptr::null_mut(),));
    }
    // A piece under the file's own name would be taken for the whole.
    if let Some((path, asked)) = &download.to {
        remove_partial(path, *asked);
    }
    // SAFETY: WebKit passes an NSError.
    let why = unsafe { error.as_ref().map(|e| error_text(e)).unwrap_or_default() };
    push(Event::DownloadFailed { pane: download.pane, id, why });
}
