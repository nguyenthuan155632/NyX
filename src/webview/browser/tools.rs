//! What is done in a page that is there: looks, keys, search, print and the
//! inspector.

use super::*;

impl Browser {
    /// Runs `script` in NyX's content world; the answer comes as
    /// `Event::Evaluated`: its text, or an empty one for a value that is
    /// not a string. `gesture`: the page may do what it may after a click of
    /// the person; WebKit's public call always lets it.
    pub fn eval(&self, tag: u64, script: &str, gesture: bool) {
        let pane = self.pane;
        if gesture {
            // An agent's click: what comes of it is not the person's.
            self.entry(|e| e.full.by_person = false);
        }
        run_on(self.view.clone(), script, gesture, Box::new(move |result| push(Event::Evaluated { pane, tag, result })));
    }

    /// Takes a picture of the visible page: it comes as `Event::Shot`. The
    /// main thread has nothing else to do with it: all of NyX would stand
    /// still meanwhile.
    pub fn shot(&self, tag: u64) {
        let pane = self.pane;
        // The page does this before it draws the picture.
        run(&self.view, CURRENT, false, |_| ());
        // SAFETY: a web view, on the main thread.
        unsafe {
            snapshot(&self.view, move |taken| push(Event::Shot { pane, tag, taken: taken.map(Taken::Snapshot) }));
        }
    }

    /// Watches what is in view until it changed and came to rest, or until
    /// `unwatch`: `Event::Moved` with this tag. WebKit tells of nothing it
    /// draws, so pictures are taken, and only while somebody waits.
    pub fn watch(&self, tag: u64, wait: Wait) {
        let view = Retained::as_ptr(&self.view) as usize;
        let pane = self.pane;
        self.entry(|e| e.watched = Some(tag));
        let looks = move || {
            let mut rest = wait.begin(Tolerance::EXACT);
            let (mut before, mut image) = (None::<Pixels>, Image::default());
            let ticks = [LOOKS - LOOKS / 8, LOOKS + LOOKS / 8];
            // Not at an even pace, or what turns at the same one would stand
            // still.
            for tick in ticks.into_iter().cycle() {
                let began = Instant::now();
                let (tx, rx) = mpsc::channel();
                on_main(move || look(view, tag, tx));
                match rx.recv().map(|taken| taken.and_then(|taken| taken.pixels())) {
                    Ok(Some(frame)) => {
                        let now = Instant::now();
                        let moved = if before.as_ref().is_some_and(|before| before.bytes() == frame.bytes()) {
                            None
                        } else {
                            let read = frame.read(&mut image);
                            before = Some(frame);
                            if read { rest.push(&image, now) } else { None }
                        };
                        if let Some(moved) = moved.or_else(|| rest.take(now)) {
                            return on_main(move || {
                                if entry(view as *const AnyObject, |e| e.watched.take_if(|t| *t == tag)).flatten().is_some() {
                                    push(Event::Moved { pane, tag, moved });
                                }
                            });
                        }
                    }
                    // It could not be taken this once.
                    Ok(None) => {}
                    // Nobody waits any more, or the view is gone.
                    Err(_) => return,
                }
                std::thread::sleep(tick.saturating_sub(began.elapsed()));
            }
        };
        let _ = std::thread::Builder::new().name("nyx-web-looks".into()).spawn(looks);
    }

    pub fn unwatch(&self) {
        self.entry(|e| e.watched = None);
    }

    /// `Some(hosts)`: a main-frame navigation the page starts to a host
    /// that is neither the page's own nor in `hosts` is cancelled and
    /// reported as `Event::Blocked`. So is a server's redirect, also of a
    /// `load`, to a host that is neither the one the navigation started for
    /// nor in `hosts`. The address given to `load` always passes. `None`:
    /// no guard. Under a guard the page does not get the whole screen.
    pub fn guard(&self, hosts: Option<&[String]>) {
        self.entry(|e| e.hosts = hosts.map(<[String]>::to_vec));
        may_be_full(&self.view, hosts.is_none());
        if hosts.is_some() {
            self.leave_full();
        }
    }

    /// The page has the whole screen, or is on its way there or back.
    pub fn is_full(&self) -> bool {
        has_whole_screen(&self.view)
    }

    /// The page gives the whole screen back, if it has it: `Event::Returned`
    /// follows.
    pub fn leave_full(&self) {
        leave_full(Retained::as_ptr(&self.view));
    }

    /// The one form the page may send while there is a guard: where it goes.
    /// A page also sends one to itself before anything is done in it (see
    /// `Forms::may_send`).
    pub fn allow_form(&self, to: Option<&str>) {
        self.entry(|e| e.form = to.map(str::to_string));
    }

    /// An agent clicks, types or presses a key in the page next, or the person
    /// is asked about a form of it: one it sends from then on may come of that.
    pub fn acts(&self) {
        self.entry(|e| e.forms.acted = true);
    }

    /// The same for a click in a frame of the page's site.
    pub fn acts_inside(&self) {
        self.entry(|e| e.forms.inside = true);
    }

    /// Makes the page take the keys. Does nothing while it is hidden: keys
    /// must not go where nobody sees them.
    pub fn take_keys(&self) {
        if !self.visible() {
            return;
        }
        // SAFETY: on the main thread; a view may be made its own window's
        // first responder.
        unsafe {
            let window: Option<Retained<AnyObject>> = msg_send_id![&self.view, window];
            if let Some(window) = window {
                let _: bool = msg_send![&window, makeFirstResponder: &*self.view];
            }
        }
        run(&self.view, PUT_CARET, false, |_| {});
        keys_move();
    }

    /// Gives the keys back to `content` (the window's content view) if the
    /// page has them; `take_keys` finds the caret where it was (see
    /// `resign_keys`).
    pub fn give_keys(&self, content: &AnyObject) {
        if self.has_keys() {
            release_keys(content);
        }
    }

    pub fn has_keys(&self) -> bool {
        holds_keys(&self.view)
    }

    /// Zooms the page; 1 is its own size.
    pub fn set_zoom(&self, zoom: f64) {
        // SAFETY: on the main thread; `pageZoom` is there from macOS 11.
        unsafe {
            let _: () = msg_send![&self.view, setPageZoom: zoom];
        }
    }

    /// Undoes what two fingers on the trackpad zoomed, which `set_zoom` does
    /// not know of.
    pub fn unpinch(&self) {
        // SAFETY: on the main thread; a CGFloat.
        unsafe {
            let _: () = msg_send![&self.view, setMagnification: 1.0f64];
        }
    }

    /// The host of the page that is there, as hosts are compared: without
    /// `www.`. Already the new page's at its `Event::Committed`.
    pub fn host(&self) -> Option<String> {
        self.entry(|e| e.host.clone()).flatten()
    }

    /// Opens the system's print panel for the page, as a sheet of its window.
    /// False, and nothing happens, when the page is not to be seen.
    pub fn print(&self) -> bool {
        self.print_frame(None, None)
    }

    /// The same for the page, or the part of it, that asked with
    /// `Event::PrintAsked`: it goes on once the panel is gone. False, and it
    /// waits on, also when the window has such a panel already.
    pub fn print_asked(&self, id: u64) -> bool {
        let frame = WAITING.with(|w| match w.borrow().get(&id).map(|w| &w.handler) {
            Some(Handler::Print { frame, .. }) => Some(frame.clone()),
            _ => None,
        });
        // SAFETY: on the main thread; both answer an object or nil.
        let sheet: Option<Retained<AnyObject>> = unsafe {
            let window: Option<Retained<AnyObject>> = msg_send_id![&self.view, window];
            window.and_then(|w| msg_send_id![&w, attachedSheet])
        };
        match frame {
            Some(frame) if sheet.is_none() => self.print_frame(frame.as_deref(), Some(id)),
            _ => false,
        }
    }

    /// The person or an agent goes elsewhere: a page that waits to be printed
    /// would not go.
    pub fn end_prints(&self) {
        let view = Retained::as_ptr(&self.view) as usize;
        let is_one = |w: &Waiting| w.view == view && matches!(w.handler, Handler::Print { .. });
        let ids: Vec<u64> = WAITING.with(|w| w.borrow().iter().filter(|(_, w)| is_one(w)).map(|(&id, _)| id).collect());
        for id in ids {
            print_over(id);
        }
    }

    /// `frame`: the part to print, else all of it. `id`: who waits for the end
    /// (see `print_ended`).
    fn print_frame(&self, frame: Option<&AnyObject>, id: Option<u64>) -> bool {
        if !self.visible() || has_whole_screen(&self.view) {
            return false;
        }
        let delegate = delegate().filter(|_| id.is_some());
        // SAFETY: on the main thread; `printOperationWithPrintInfo:` is there
        // from macOS 11, WebKit's own for a frame is asked for first. When
        // nobody waits for the end, the selector and the context are nil;
        // AppKit holds the operation while it runs.
        unsafe {
            let window: Option<Retained<AnyObject>> = msg_send_id![&self.view, window];
            let Some(window) = window else {
                return false;
            };
            let info: Retained<AnyObject> = msg_send_id![class!(NSPrintInfo), sharedPrintInfo];
            let known: bool = msg_send![&self.view, respondsToSelector: sel!(_printOperationWithPrintInfo:forFrame:)];
            let operation: Option<Retained<AnyObject>> = match frame.filter(|_| known) {
                Some(frame) => msg_send_id![&self.view, _printOperationWithPrintInfo: &*info, forFrame: frame],
                None => msg_send_id![&self.view, printOperationWithPrintInfo: &*info],
            };
            let Some(operation) = operation else {
                return false;
            };
            // WebKit's printing view starts with no size, and AppKit draws
            // nothing of such a one.
            let printed: Option<Retained<AnyObject>> = msg_send_id![&operation, view];
            if let Some(printed) = printed {
                let bounds: Frame = msg_send![&self.view, bounds];
                let _: () = msg_send![&printed, setFrame: bounds];
            }
            let _: () = msg_send![
                &operation,
                runOperationModalForWindow: &*window,
                delegate: delegate.as_ref().map_or(std::ptr::null(), Retained::as_ptr),
                didRunSelector: delegate.as_ref().map(|_| sel!(nyxPrinted:success:context:)),
                contextInfo: id.map_or(std::ptr::null_mut(), |id| id as usize as *mut c_void)
            ];
        }
        true
    }

    /// Selects the next match of `text` after what is selected, or the one
    /// before it, and scrolls to it: letters of either case, from the other
    /// end once there is none left. `Event::Found` follows, but not for a
    /// search that another took the place of.
    pub fn find(&self, text: &str, forward: bool) {
        let pane = self.pane;
        if text.is_empty() {
            self.find_clear();
            return push(Event::Found { pane, text: String::new(), matched: false, at: None, count: Some(0) });
        }
        let search = next_id();
        self.entry(|e| e.search = search);
        let view = Retained::as_ptr(&self.view);
        let sought = text.to_string();
        let done = RcBlock::new(move |result: *mut AnyObject| {
            // SAFETY: WebKit passes a WKFindResult; `matchFound` is a BOOL.
            let matched = !result.is_null() && unsafe { unchecked::<Bool>(result, sel!(matchFound)) }.as_bool();
            if entry(view, |e| e.search) != Some(search) {
                return;
            }
            // SAFETY: a view that has an entry is alive.
            let Some(page) = (unsafe { view.as_ref() }) else {
                return;
            };
            let sought = sought.clone();
            run(page, &count_script(&sought), false, move |counted| {
                if entry(view, |e| e.search) == Some(search) {
                    let (at, count) = matches_of(counted, matched);
                    push(Event::Found { pane, text: sought, matched, at, count });
                }
            });
        });
        // SAFETY: on the main thread; WebKit's messages, there from macOS 11.
        // It copies the block, whose argument is an object.
        unsafe {
            let Some(class) = AnyClass::get("WKFindConfiguration") else {
                return push(Event::Found { pane, text: text.to_string(), matched: false, at: None, count: None });
            };
            let how: Retained<AnyObject> = msg_send_id![class, new];
            let _: () = msg_send![&how, setBackwards: Bool::new(!forward)];
            let _: () = msg_send![&how, setCaseSensitive: Bool::NO];
            let _: () = msg_send![&how, setWraps: Bool::YES];
            let _: () = msg_send![&self.view, findString: &*nsstring(text), withConfiguration: &*how, completionHandler: &*done];
        }
    }

    /// Ends the search: nothing is selected any more, and what is still
    /// looked for is not reported.
    pub fn find_clear(&self) {
        self.entry(|e| e.search = 0);
        run(&self.view, DESELECT, false, |_| {});
    }

    /// Whether the app answers for this page's downloads: each is then an
    /// `Event::DownloadAsked`. Off at first: a link that downloads is an
    /// `Event::Refused`, a file that cannot be shown an `Event::Failed`.
    pub fn downloads(&self, on: bool) {
        self.entry(|e| e.downloads = on);
    }

    /// Whether the app answers for the camera and the like: each is then an
    /// `Event::PermissionAsked`. Off at first: refused, and nobody is told.
    pub fn permissions(&self, ask: bool) {
        self.entry(|e| e.permissions = ask);
    }

    /// `auto`, as it is at first: dialogs are answered at once (an alert is
    /// done with, the others are cancelled) and no files are chosen, as for a
    /// page an agent drives. Otherwise each is an `Event::DialogAsked` or an
    /// `Event::FilesAsked`. What is already asked still waits.
    pub fn dialogs(&self, auto: bool) {
        self.entry(|e| e.dialogs = !auto);
    }

    /// Where the page is, for `restore_state` at another launch: the history,
    /// how far it is scrolled, what is typed in it. `None` for a private
    /// page, a view with no page, a WebKit that does not tell, or one that
    /// would tell the address the page was not left for.
    pub fn state_bytes(&self) -> Option<Vec<u8>> {
        if self.profile == Profile::Private || (self.entry(|e| e.stayed) == Some(true) && self.is_loading()) {
            return None;
        }
        // SAFETY: on the main thread; `interactionState` (macOS 12) is asked
        // for first, and may be any object: `archive` takes only an NSData.
        unsafe {
            let known: bool = msg_send![&self.view, respondsToSelector: sel!(interactionState)];
            if !known || view_url(&self.view).is_empty() {
                return None;
            }
            let state: Option<Retained<AnyObject>> = msg_send_id![&self.view, interactionState];
            archive(&*state?)
        }
    }

    /// The page's process ended, and no page came after it.
    pub fn is_dead(&self) -> bool {
        self.entry(|e| e.dead).unwrap_or(false)
    }

    /// Puts back what `state_bytes` gave and loads the page it was at, under
    /// the guard there is. False when it is not such, or has no page: the
    /// view is then as it was.
    pub fn restore_state(&self, bytes: &[u8]) -> bool {
        // SAFETY: on the main thread; the setter is asked for first. WebKit
        // checks the data itself, and leaves the view alone when it is none
        // of its own.
        unsafe {
            let known: bool = msg_send![&self.view, respondsToSelector: sel!(setInteractionState:)];
            let Some(state) = unarchive(bytes).filter(|_| known) else {
                return false;
            };
            self.entry(|e| e.deaths.clear());
            let _: () = msg_send![&self.view, setInteractionState: &*state];
            let list: Option<Retained<AnyObject>> = msg_send_id![&self.view, backForwardList];
            let item: Option<Retained<AnyObject>> = list.and_then(|l| msg_send_id![&l, currentItem]);
            item.is_some()
        }
    }

    /// The page's HTML as it is now, scripts' changes and all, as an
    /// `Event::Evaluated` with this tag: at most 5 MB of it.
    pub fn source(&self, tag: u64) {
        let pane = self.pane;
        run(&self.view, &source_script(), false, move |html| {
            push(Event::Evaluated { pane, tag, result: html.map(|html| cut(html, MAX_SOURCE)) });
        });
    }

    /// Lets WebKit's inspector look at the page, which adds Inspect Element
    /// to its menu, or not, which closes an open one. False when WebKit
    /// cannot be told.
    pub fn set_inspectable(&self, on: bool) -> bool {
        // SAFETY: on the main thread; both setters take a BOOL and all
        // messages are asked for first. The first setter alone lets only
        // Safari look: an inspector in the app needs WebKit's own.
        unsafe {
            if !on
                && let Some(inspector) = self.inspector()
                && msg_send![&inspector, respondsToSelector: sel!(close)]
            {
                let _: () = msg_send![&inspector, close];
            }
            let known: bool = msg_send![&self.view, respondsToSelector: sel!(setInspectable:)];
            if known {
                let _: () = msg_send![&self.view, setInspectable: Bool::new(on)];
            }
            let config: Retained<AnyObject> = msg_send_id![&self.view, configuration];
            let prefs: Retained<AnyObject> = msg_send_id![&config, preferences];
            let known: bool = msg_send![&prefs, respondsToSelector: sel!(_setDeveloperExtrasEnabled:)];
            if known {
                let _: () = msg_send![&prefs, _setDeveloperExtrasEnabled: Bool::new(on)];
            }
            known
        }
    }

    /// WebKit's own object for the page's inspector, open or not.
    fn inspector(&self) -> Option<Retained<AnyObject>> {
        // SAFETY: on the main thread; the message is asked for first and
        // answers an object or nil.
        unsafe {
            let known: bool = msg_send![&self.view, respondsToSelector: sel!(_inspector)];
            if known { msg_send_id![&self.view, _inspector] } else { None }
        }
    }

    /// Opens WebKit's inspector on the page, after `set_inspectable(true)`,
    /// in a window of its own, or brings it to the front. The window comes a
    /// moment later. False when WebKit does not open one.
    pub fn inspect(&self) -> bool {
        let Some(inspector) = self.inspector() else {
            return false;
        };
        // SAFETY: on the main thread; WebKit's own messages, each asked for
        // first. `show` takes and answers nothing, `isConnected` is a BOOL.
        // The defaults registered are not written anywhere.
        unsafe {
            let known: bool = msg_send![&inspector, respondsToSelector: sel!(show)];
            if !known {
                return false;
            }
            // Else the first one opens in NyX's window (see `undock`).
            let defaults: Retained<AnyObject> = msg_send_id![class!(NSUserDefaults), standardUserDefaults];
            let no: Retained<AnyObject> = msg_send_id![class!(NSNumber), numberWithBool: Bool::NO];
            let start: Retained<AnyObject> =
                msg_send_id![class!(NSDictionary), dictionaryWithObject: &*no, forKey: &*nsstring(STARTS_DOCKED)];
            let _: () = msg_send![&defaults, registerDefaults: &*start];
            let _: () = msg_send![&inspector, show];
            // `show` does nothing, and says nothing, when WebKit refuses.
            let known: bool = msg_send![&inspector, respondsToSelector: sel!(isConnected)];
            !known || msg_send![&inspector, isConnected]
        }
    }

    /// Puts an inspector that is docked in the page's window (its own button
    /// does that) in a window of its own: WebKit would share the whole NyX
    /// window out between it and the page. True when it stays and has the
    /// window's keys.
    pub fn undock(&self) -> bool {
        // It gets no other frame while it has the whole screen.
        if has_whole_screen(&self.view) {
            return false;
        }
        let Some(inspector) = self.inspector() else {
            return false;
        };
        // SAFETY: on the main thread; WebKit's own messages, each asked for
        // first. `inspectorWebView` is a view or nil.
        unsafe {
            let known: bool = msg_send![&inspector, respondsToSelector: sel!(inspectorWebView)];
            if !known {
                return false;
            }
            let view: Option<Retained<AnyObject>> = msg_send_id![&inspector, inspectorWebView];
            let Some(view) = view else {
                return false;
            };
            let its: Option<Retained<AnyObject>> = msg_send_id![&view, window];
            let ours: Option<Retained<AnyObject>> = msg_send_id![&self.view, window];
            if its.is_none() || its.map(|w| Retained::as_ptr(&w)) != ours.map(|w| Retained::as_ptr(&w)) {
                return false;
            }
            let known: bool = msg_send![&inspector, respondsToSelector: sel!(detach)];
            if !known {
                return holds_keys(&view);
            }
            let _: () = msg_send![&inspector, detach];
            // WebKit gave the page all of the window.
            if let Some(frame) = self.frame.get() {
                let _: () = msg_send![&self.view, setFrame: frame];
            }
            false
        }
    }

    /// Whether the page is held to the rules of `rules_compile`: at once, or
    /// as soon as they are ready. What is already loaded stays.
    pub fn rules(&self, on: bool) {
        let was = self.entry(|e| std::mem::replace(&mut e.rules, on));
        let list = RULES.with(|r| r.borrow().clone());
        if let Some(list) = list.filter(|_| was == Some(!on)) {
            give_rules(&self.view, &list, on);
        }
    }
}

/// An NSData as the bytes of an archive; `None` for another object.
pub(super) unsafe fn archive(state: &AnyObject) -> Option<Vec<u8>> {
    // SAFETY: the caller passes a live object. WebKit's is an NSData of a
    // class of its own, so a plain copy is what goes in the archive.
    unsafe {
        let is_data: bool = msg_send![state, isKindOfClass: class!(NSData)];
        if !is_data {
            return None;
        }
        let plain: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithData: state];
        let archive: Option<Retained<AnyObject>> = msg_send_id![
            class!(NSKeyedArchiver),
            archivedDataWithRootObject: &*plain,
            requiringSecureCoding: Bool::YES,
            error: std::ptr::null_mut::<*mut AnyObject>()
        ];
        data_bytes(&*archive?)
    }
}

/// The NSData in an archive `archive` made. Anything else, also bytes that
/// are no archive, is `None`: this message answers nil and does not raise.
pub(super) fn unarchive(bytes: &[u8]) -> Option<Retained<AnyObject>> {
    // SAFETY: NSData copies the bytes. A string gets past the class asked
    // for, so what comes out is looked at before it is let out.
    unsafe {
        let data: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithBytes: bytes.as_ptr().cast::<c_void>(), length: bytes.len()];
        let kept: Option<Retained<AnyObject>> = msg_send_id![
            class!(NSKeyedUnarchiver),
            unarchivedObjectOfClass: class!(NSData),
            fromData: &*data,
            error: std::ptr::null_mut::<*mut AnyObject>()
        ];
        kept.filter(|kept| msg_send![kept, isKindOfClass: class!(NSData)])
    }
}

/// The bytes of an NSData; `None` when it has none.
pub(super) unsafe fn data_bytes(data: &AnyObject) -> Option<Vec<u8>> {
    // SAFETY: the caller passes an NSData, held while they are copied.
    unsafe {
        let len: usize = msg_send![data, length];
        let bytes: *const c_void = msg_send![data, bytes];
        (!bytes.is_null() && len > 0).then(|| std::slice::from_raw_parts(bytes.cast::<u8>(), len).to_vec())
    }
}

/// Has WebKit give up the address a page was not left for: a change of the
/// page's own address, to the same. It would be loaded at the next launch
/// otherwise (see `Browser::state_bytes`).
pub(super) const AT_REST: &str = "try { history.replaceState(history.state, ''); } catch {} ''";

/// WebKit's setting, in the app's defaults, for where an inspector opens.
const STARTS_DOCKED: &str = "__WebInspectorPageGroupLevel1__.WebKit2InspectorStartsAttached";
