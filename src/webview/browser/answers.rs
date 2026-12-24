//! What pages ask the person: the questions that wait, and their answers.

use super::*;

/// Keeps `handler` for the app to answer and tells it with the event made of
/// the pane and the number; refuses when `asks` says the app does not answer
/// for this, or the view was let go.
pub(super) fn ask(view: *const AnyObject, asks: impl FnOnce(&Entry) -> bool, handler: Handler, event: impl FnOnce(u64, u64) -> Event) {
    let Some(pane) = entry(view, |e| asks(e).then_some(e.pane)).flatten() else {
        return handler.refuse();
    };
    // Asked in NyX's window, which the page may cover with the whole screen.
    // WebKit ends that itself for a dialog.
    let covers = matches!(handler, Handler::Permit(_) | Handler::Notify(_) | Handler::Files { .. });
    let id = next_id();
    WAITING.with(|w| w.borrow_mut().insert(id, Waiting { view: view as usize, pane, asked: Instant::now(), handler }));
    push(event(pane, id));
    if covers {
        leave_full(view);
    }
}

/// Takes the handler of question `id` when it is one `fits` names. Another
/// kind's stays.
fn answered(id: u64, fits: impl FnOnce(&Handler) -> bool) -> Option<Handler> {
    WAITING.with(|w| {
        let mut waiting = w.borrow_mut();
        if !waiting.get(&id).is_some_and(|w| fits(&w.handler)) {
            return None;
        }
        waiting.remove(&id).map(|w| w.handler)
    })
}

/// Says no to all a view's page asked. `tell`: the app hears of each.
pub(super) fn withdraw(view: *const AnyObject, tell: bool) {
    let view = view as usize;
    // Taken out first: a handler may come back here.
    let gone: Vec<(u64, Waiting)> = WAITING.with(|w| w.borrow_mut().extract_if(|_, w| w.view == view).collect());
    for (id, waiting) in gone {
        waiting.handler.refuse();
        if tell {
            push(Event::Withdrawn { pane: waiting.pane, id });
        }
    }
}

/// Answers an `Event::PermissionAsked`, once. False when `id` waits for no
/// such answer (any more).
pub fn permission_answer(id: u64, allow: bool) -> bool {
    match answered(id, |h| matches!(h, Handler::Permit(_) | Handler::Notify(_))) {
        Some(Handler::Permit(done)) => done.call((if allow { GRANT } else { DENY },)),
        Some(Handler::Notify(done)) => done.call((Bool::new(allow),)),
        _ => return false,
    }
    true
}

/// Answers an `Event::DialogAsked`, once. False as in `permission_answer`.
pub fn dialog_answer(id: u64, answer: Answer) -> bool {
    if super::chrome::dialog_answer(id, &answer) {
        return true;
    }
    let now = Instant::now();
    let since = WAITING.with(|w| w.borrow().get(&id).map(|w| (w.view, w.asked)));
    let handler = answered(id, |h| matches!(h, Handler::Alert(_) | Handler::Confirm(_) | Handler::Prompt(_) | Handler::Leave { .. }));
    // One answered at once held nothing up, or a page that asks without end
    // would never count as one that hangs.
    if let Some((view, _)) = since.filter(|(_, asked)| handler.is_some() && now.saturating_duration_since(*asked) >= STOOD) {
        entry(view as *const AnyObject, |e| e.freed = Some(now));
    }
    match handler {
        Some(Handler::Leave { done, view, frame, ours }) => {
            let leaves = answer != Answer::Cancel;
            let view = view as *const AnyObject;
            // The pass is let go only out here: it holds an object.
            let _over = if leaves || frame { None } else { entry(view, |e| stays(e, ours)).flatten() };
            done.call((Bool::new(leaves),));
            if !leaves {
                changed(view);
            }
        }
        Some(Handler::Alert(done)) => done.call(()),
        Some(Handler::Confirm(done)) => done.call((Bool::new(answer != Answer::Cancel),)),
        Some(Handler::Prompt(done)) => {
            let text = match answer {
                Answer::Ok => Some(nsstring("")),
                Answer::Text(text) => Some(nsstring(&text)),
                Answer::Cancel => None,
            };
            done.call((text.as_ref().map_or(std::ptr::null_mut(), |t| Retained::as_ptr(t).cast_mut()),));
        }
        _ => return false,
    }
    true
}

/// The page is not left after all: no load is under way. `ours`: it was to be
/// left for a load of NyX's; else one of those that comes next goes on.
pub(super) fn stays(entry: &mut Entry, ours: bool) -> Option<Pass> {
    if !ours && entry.pass.is_some() {
        return None;
    }
    entry.stayed = true;
    entry.leaves = false;
    entry.started = None;
    entry.going = None;
    entry.pass.take()
}

/// Answers an `Event::FilesAsked`, once: `None` or no files is Cancel. Only
/// the first counts where one was asked for. False as in `permission_answer`.
pub fn files_answer(id: u64, files: Option<Vec<PathBuf>>) -> bool {
    if super::chrome::files_answer(id, files.as_deref()) {
        return true;
    }
    let Some(Handler::Files { done, many }) = answered(id, |h| matches!(h, Handler::Files { .. })) else {
        return false;
    };
    let files = files.unwrap_or_default();
    let most = if many { files.len() } else { 1 };
    // SAFETY: Foundation's messages; the array is held during the call.
    unsafe {
        let urls: Retained<AnyObject> = msg_send_id![class!(NSMutableArray), array];
        for url in files.iter().take(most).filter_map(|f| file_url(f, f.is_dir())) {
            let _: () = msg_send![&urls, addObject: &*url];
        }
        let count: usize = msg_send![&urls, count];
        done.call((if count == 0 { std::ptr::null_mut() } else { Retained::as_ptr(&urls).cast_mut() },));
    }
    true
}

/// The page of an `Event::PrintAsked` goes on: it is printed, or not to be.
/// False as in `permission_answer`.
pub fn print_over(id: u64) -> bool {
    let view = WAITING.with(|w| w.borrow().get(&id).map(|w| w.view));
    let Some(handler) = answered(id, |h| matches!(h, Handler::Print { .. })) else {
        return false;
    };
    // It could not answer WebKit meanwhile, as in a dialog.
    if let Some(view) = view {
        entry(view as *const AnyObject, |e| e.freed = Some(Instant::now()));
    }
    handler.refuse();
    true
}

/// The host of the frame that asks.
pub(super) unsafe fn frame_host(frame: *const AnyObject) -> String {
    // SAFETY: the caller passes a WKFrameInfo or nil; its origin is a
    // WKSecurityOrigin.
    unsafe { if frame.is_null() { String::new() } else { origin_host(forwarded(frame, sel!(securityOrigin))) } }
}

unsafe fn origin_host(origin: *const AnyObject) -> String {
    // SAFETY: the caller passes a WKSecurityOrigin or nil; its host is an
    // NSString.
    unsafe {
        if origin.is_null() {
            return String::new();
        }
        forwarded(origin, sel!(host)).as_ref().and_then(|h| ns_text(h)).map(|h| plain_host(&h)).unwrap_or_default()
    }
}

/// The text of a dialog, as much as is passed on.
unsafe fn message_text(text: *const AnyObject) -> String {
    // SAFETY: the caller passes an NSString or nil.
    let text = unsafe { text.as_ref().and_then(|t| ns_text(t)).unwrap_or_default() };
    text.chars().take(MAX_MESSAGE).collect()
}

pub(super) extern "C" fn alert(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, text: *mut AnyObject, frame: *mut AnyObject, done: *mut Block<dyn Fn()>) {
    // SAFETY: WebKit passes an NSString, a WKFrameInfo and a handler to be
    // called once, which is copied to be kept.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let (host, message) = (frame_host(frame), message_text(text));
        let event = |pane, id| Event::DialogAsked { pane, id, host, kind: Dialog::Alert, message, default: String::new(), ours: false };
        ask(view, |e| e.dialogs, Handler::Alert(done), event);
    }
}

pub(super) extern "C" fn confirm(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, text: *mut AnyObject, frame: *mut AnyObject, done: *mut Block<dyn Fn(Bool)>) {
    // SAFETY: as in `alert`.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let (host, message) = (frame_host(frame), message_text(text));
        let event = |pane, id| Event::DialogAsked { pane, id, host, kind: Dialog::Confirm, message, default: String::new(), ours: false };
        ask(view, |e| e.dialogs, Handler::Confirm(done), event);
    }
}

pub(super) extern "C" fn prompt(
    _this: &AnyObject,
    _sel: Sel,
    view: *mut AnyObject,
    text: *mut AnyObject,
    default: *mut AnyObject,
    frame: *mut AnyObject,
    done: *mut KeyDone,
) {
    // SAFETY: as in `alert`; the default is an NSString or nil.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let (host, message, default) = (frame_host(frame), message_text(text), message_text(default));
        let event = |pane, id| Event::DialogAsked { pane, id, host, kind: Dialog::Prompt, message, default, ours: false };
        ask(view, |e| e.dialogs, Handler::Prompt(done), event);
    }
}

/// WebKit's own question, which its public delegate does not have: the page
/// has something the person typed, and is to be left.
pub(super) extern "C" fn before_leaving(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, _text: *mut AnyObject, frame: *mut AnyObject, done: *mut Block<dyn Fn(Bool)>) {
    // SAFETY: as in `alert`.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let host = frame_host(frame);
        // The frame WebKit names is the one that has the guard, also when the
        // whole page is to be left.
        let (leaves, ours) = entry(view, |e| (e.leaves, e.leaves && e.ours)).unwrap_or_default();
        let event = |pane, id| Event::DialogAsked { pane, id, host, kind: Dialog::Leave, message: LEAVES.into(), default: String::new(), ours };
        ask(view, |e| e.dialogs, Handler::Leave { done, view: view as usize, frame: !leaves, ours }, event);
    }
}

pub(super) extern "C" fn open_panel(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, params: *mut AnyObject, frame: *mut AnyObject, done: *mut KeyDone) {
    // SAFETY: as in `alert`; the parameters are a WKOpenPanelParameters, with
    // two BOOLs.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let host = frame_host(frame);
        let is = |sel: Sel| !params.is_null() && unchecked::<Bool>(params, sel).as_bool();
        let (many, folders) = (is(sel!(allowsMultipleSelection)), is(sel!(allowsDirectories)));
        ask(view, |e| e.dialogs, Handler::Files { done, many }, |pane, id| Event::FilesAsked { pane, id, host, many, folders });
    }
}

/// A CGSize.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Size {
    pub(super) w: f64,
    pub(super) h: f64,
}

// SAFETY: laid out as CGSize, two doubles.
unsafe impl Encode for Size {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}

/// WebKit's own question, which its public delegate does not have: the page
/// called `print()`, and stands still until the handler is called. A frame
/// taken away right after that call would come out empty otherwise.
pub(super) extern "C" fn print_wanted(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, frame: *mut AnyObject, _first: Size, done: *mut Block<dyn Fn()>) {
    // SAFETY: as in `alert`; the frame is a _WKFrameHandle.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let frame = Retained::retain(frame);
        ask(view, |e| e.dialogs, Handler::Print { done, frame }, |pane, id| Event::PrintAsked { pane, id });
    }
}

/// The print panel of `Browser::print_asked` is gone. `context`: the number.
pub(super) extern "C" fn print_ended(_this: &AnyObject, _sel: Sel, _operation: *mut AnyObject, _printed: Bool, context: *mut c_void) {
    print_over(context as usize as u64);
}

/// The devices of a `WKMediaCaptureType`.
fn capture(kind: isize) -> Permission {
    match kind {
        0 => Permission::Camera,
        1 => Permission::Microphone,
        // Of a kind not known, the most is said.
        _ => Permission::CameraAndMicrophone,
    }
}

pub(super) extern "C" fn media(
    _this: &AnyObject,
    _sel: Sel,
    view: *mut AnyObject,
    origin: *mut AnyObject,
    _frame: *mut AnyObject,
    kind: isize,
    done: *mut Decision,
) {
    // SAFETY: WebKit passes a WKSecurityOrigin and a handler to be called
    // once with a WKPermissionDecision, which is copied to be kept.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let host = origin_host(origin);
        ask(view, |e| e.permissions, Handler::Permit(done), |pane, id| Event::PermissionAsked { pane, id, host, kind: capture(kind) });
    }
}

/// WebKit's own question, which its public delegate does not have.
pub(super) extern "C" fn location(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, origin: *mut AnyObject, _frame: *mut AnyObject, done: *mut Decision) {
    // SAFETY: as in `media`.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let host = origin_host(origin);
        let event = |pane, id| Event::PermissionAsked { pane, id, host, kind: Permission::Location };
        ask(view, |e| e.permissions, Handler::Permit(done), event);
    }
}

/// As `location`; this handler takes a BOOL.
pub(super) extern "C" fn notifications(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, origin: *mut AnyObject, done: *mut Block<dyn Fn(Bool)>) {
    // SAFETY: as in `media`.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let host = origin_host(origin);
        let event = |pane, id| Event::PermissionAsked { pane, id, host, kind: Permission::Notifications };
        ask(view, |e| e.permissions, Handler::Notify(done), event);
    }
}
