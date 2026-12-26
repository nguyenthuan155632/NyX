//! A view from its making to its end: loads, and what it is at now.

use super::*;

impl Browser {
    /// A web view for pane `pane` over `content` (the window's content
    /// view), hidden until it has a frame. `None` when WebKit cannot be had
    /// or `content` is in no window.
    pub fn new(content: &AnyObject, pane: u64, store: Store) -> Option<Browser> {
        if !webkit() {
            return None;
        }
        let made = Browser::make(content, pane, store);
        // A private store made for a view that was not.
        sweep_private();
        made
    }

    fn make(content: &AnyObject, pane: u64, store: Store) -> Option<Browser> {
        // SAFETY: on the main thread (only the main thread has a content
        // view to give); the messages are WebKit's and AppKit's, with the
        // argument types they declare.
        unsafe {
            let superview: Option<Retained<AnyObject>> = msg_send_id![content, superview];
            let superview = superview?;
            let view_class = view_class()?;
            let delegate = delegate()?;
            let world = world()?;
            let config: Retained<AnyObject> = msg_send_id![AnyClass::get("WKWebViewConfiguration")?, new];
            let place = data_store(&store)?;
            let _: () = msg_send![&config, setWebsiteDataStore: &*place];
            let name = nsstring(&agent_suffix(safari_version().as_deref()));
            let _: () = msg_send![&config, setApplicationNameForUserAgent: &*name];
            let prefs: Retained<AnyObject> = msg_send_id![&config, preferences];
            // A window only from something the person or NyX did.
            let _: () = msg_send![&prefs, setJavaScriptCanOpenWindowsAutomatically: Bool::NO];
            as_fast_as_the_screen(&prefs, true);
            // Sound waits for a click, as in Safari.
            let _: () = msg_send![&config, setMediaTypesRequiringUserActionForPlayback: AUDIO];
            let controller: Retained<AnyObject> = msg_send_id![&config, userContentController];
            let source = nsstring(crate::pagescript::SOURCE);
            let alloc: Allocated<AnyObject> = msg_send_id![AnyClass::get("WKUserScript")?, alloc];
            let script: Retained<AnyObject> = msg_send_id![
                alloc,
                initWithSource: &*source,
                injectionTime: AT_DOCUMENT_START,
                forMainFrameOnly: Bool::YES,
                inContentWorld: &*world
            ];
            let _: () = msg_send![&controller, addUserScript: &*script];
            let _: () = msg_send![&controller, addScriptMessageHandler: &*delegate, contentWorld: &*world, name: &*nsstring(TELLS)];
            let alloc: Allocated<AnyObject> = msg_send_id![view_class, alloc];
            let view: Retained<AnyObject> = msg_send_id![alloc, initWithFrame: Frame::default(), configuration: &*config];
            let key = Retained::as_ptr(&view) as usize;
            let entry = Entry {
                pane,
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
                downloads: false,
                permissions: false,
                dialogs: false,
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
            VIEWS.with(|v| v.borrow_mut().insert(key, entry));
            may_be_full(&view, true);
            for key in observed(&view) {
                let _: () = msg_send![
                    &view,
                    addObserver: &*delegate,
                    forKeyPath: &*nsstring(key),
                    options: 0usize,
                    context: std::ptr::null_mut::<c_void>()
                ];
            }
            let _: () = msg_send![&view, setNavigationDelegate: &*delegate];
            let _: () = msg_send![&view, setUIDelegate: &*delegate];
            hear_loads(&view, Some(&delegate));
            let _: () = msg_send![&view, setAllowsBackForwardNavigationGestures: Bool::YES];
            let _: () = msg_send![&view, setAllowsMagnification: Bool::YES];
            let _: () = msg_send![&view, setHidden: Bool::YES];
            let _: () = msg_send![&superview, addSubview: &*view, positioned: ABOVE, relativeTo: content];
            if matches!(store, Store::Of(Profile::Private)) {
                PRIVATE_VIEWS.set(PRIVATE_VIEWS.get() + 1);
            }
            Some(Browser { view, pane, store, frame: Cell::new(None), hidden: Cell::new(true), works: Cell::new(false) })
        }
    }

    /// Puts the view at `frame`, in points from the top left of `content`
    /// (the window's content view), and shows or hides it. Hiding it gives
    /// the keys back to `content` if the page had them.
    /// While the page has the whole screen its view is WebKit's, and stays as
    /// it is: `Event::Returned` says when to place it.
    pub fn place(&self, content: &AnyObject, frame: Option<Frame>) {
        // SAFETY: on the main thread; AppKit's view messages.
        unsafe {
            if has_whole_screen(&self.view) {
                self.frame.set(None);
                return;
            }
            let was = self.hidden.get();
            if place_view(&self.view, content, frame, &self.frame, &self.hidden) {
                self.give_keys(content);
                if self.works.get() {
                    self.frame.set(None);
                    put_aside(&self.view);
                } else {
                    let _: () = msg_send![&self.view, setHidden: Bool::YES];
                }
            }
            if self.works.get() && self.hidden.get() != was {
                self.out_of_sight(!was);
            }
        }
    }

    /// What is otherwise for a page that works, as long as nobody sees it (`on`).
    fn out_of_sight(&self, on: bool) {
        self.draws_fast(!on);
        // SAFETY: on the main thread; `view` is a live WKWebView.
        unsafe { leaves_the_keys(&self.view, on) }
    }

    /// Whether the page draws as often as the screen can, or some 60 times a second:
    /// enough for one that works where nobody sees it, and half the work where something
    /// moves in it. WebKit goes by this before the first page loads, and when it is
    /// turned `on` later, but does not slow a page down again.
    fn draws_fast(&self, on: bool) {
        // SAFETY: on the main thread; `view` is a live WKWebView, and its
        // configuration a copy with the preferences it goes by.
        unsafe {
            let config: Retained<AnyObject> = msg_send_id![&self.view, configuration];
            let prefs: Retained<AnyObject> = msg_send_id![&config, preferences];
            as_fast_as_the_screen(&prefs, on);
        }
    }

    /// The page is to go on as if it were seen when it is not: WebKit draws no
    /// frame of one that is hidden or behind another window, and slows its
    /// timers down, so what is tested in it would wait for what never comes.
    /// It costs what a page in sight does, but for the frames beyond 60 a second, until
    /// it is looked at.
    pub fn works_unseen(&self) {
        self.works.set(true);
        if self.hidden.get() {
            self.out_of_sight(true);
        }
        // SAFETY: on the main thread; `view` is a live WKWebView.
        unsafe { sees_itself_covered(&self.view, false) }
    }

    /// The page is only there to be looked at from now on, and need not go on when
    /// it is not.
    pub fn rests_unseen(&self) {
        if !self.works.replace(false) {
            return;
        }
        self.out_of_sight(false);
        // SAFETY: on the main thread; `view` is a live WKWebView.
        unsafe {
            sees_itself_covered(&self.view, true);
            if self.hidden.get() {
                let _: () = msg_send![&self.view, setHidden: Bool::YES];
            }
        }
    }

    pub fn size(&self) -> (f64, f64) {
        // SAFETY: on the main thread; `view` is a live NSView.
        let at: Frame = unsafe { msg_send![&self.view, frame] };
        (at.w, at.h)
    }

    /// Shown now (placed and not hidden).
    pub fn visible(&self) -> bool {
        !self.hidden.get()
    }

    pub(super) fn entry<T>(&self, f: impl FnOnce(&mut Entry) -> T) -> Option<T> {
        entry(Retained::as_ptr(&self.view), f)
    }

    /// Goes to `url`, whatever the guard says of it (see `guard` for where it
    /// redirects). One the browser does not go
    /// to (`mailto:`, `file:`) is an `Event::Failed`.
    pub fn load(&self, url: &str) {
        let refuse = |why: &str| {
            push(Event::Failed { pane: self.pane, url: url.to_string(), failure: Failure::Other(why.to_string()) });
        };
        // SAFETY: on the main thread; Foundation's and WebKit's messages.
        // `URLWithString:` answers nil for what is not a URL.
        unsafe {
            let address: Option<Retained<AnyObject>> = msg_send_id![class!(NSURL), URLWithString: &*nsstring(url)];
            let Some(address) = address else {
                return refuse("This is not an address");
            };
            let text = url_parts(Retained::as_ptr(&address).cast_mut()).map(|(text, _)| text).unwrap_or_default();
            if !is_web(&text) {
                return refuse("Only web pages open here");
            }
            let request: Retained<AnyObject> = msg_send_id![class!(NSURLRequest), requestWithURL: &*address];
            self.end_hung();
            // Nothing would end the pass of a load that is none.
            let pass = (!is_part_of(&text, &self.state().shown)).then(|| Pass { host: host_of(&text), navigation: None });
            // The one before is let go only out here: it holds an object.
            let _before = self.entry(|e| {
                e.deaths.clear();
                e.stayed = false;
                std::mem::replace(&mut e.pass, pass)
            });
            let navigation: Option<Retained<AnyObject>> = msg_send_id![&self.view, loadRequest: &*request];
            if navigation.is_none() {
                self.entry(|e| e.pass = None);
                return refuse("The page did not start to load");
            }
            self.entry(|e| {
                if let Some(pass) = &mut e.pass {
                    pass.navigation.clone_from(&navigation);
                }
            });
            self.asks(navigation);
        }
    }

    /// Notes the load NyX asks for, to tell it from what the page does.
    fn asks(&self, navigation: Option<Retained<AnyObject>>) {
        // The one before is let go only out here: it holds an object.
        let _before = self.entry(|e| std::mem::replace(&mut e.asked, navigation));
    }

    /// Goes to `url`, which the page made and wanted a window for: its own
    /// doing, so it is asked about as such.
    pub fn load_made(&self, url: &str) {
        // SAFETY: as in `load`.
        unsafe {
            let address: Option<Retained<AnyObject>> = msg_send_id![class!(NSURL), URLWithString: &*nsstring(url)];
            if let Some(address) = address {
                let request: Retained<AnyObject> = msg_send_id![class!(NSURLRequest), requestWithURL: &*address];
                let _: Option<Retained<AnyObject>> = msg_send_id![&self.view, loadRequest: &*request];
            }
        }
    }

    /// Ends the process of a page that hangs, before the person goes on from
    /// it. Not while an agent drives: what is typed in the page is lost.
    fn end_hung(&self) {
        // SAFETY: on the main thread; WebKit's own message, asked for first.
        // It takes and answers nothing, and tells `content_died`.
        unsafe {
            let known: bool = msg_send![&self.view, respondsToSelector: sel!(_killWebContentProcessAndResetState)];
            if known && self.entry(|e| ends(e, Instant::now())) == Some(true) {
                let _: () = msg_send![&self.view, _killWebContentProcessAndResetState];
            }
        }
    }

    pub fn back(&self) {
        // SAFETY: on the main thread; nil when there is nowhere to go.
        unsafe {
            self.asks(msg_send_id![&self.view, goBack]);
        }
    }

    pub fn forward(&self) {
        // SAFETY: as in `back`.
        unsafe {
            self.asks(msg_send_id![&self.view, goForward]);
        }
    }

    pub fn reload(&self) {
        self.end_hung();
        self.entry(|e| e.deaths.clear());
        // SAFETY: as in `back`.
        let navigation: Option<Retained<AnyObject>> = unsafe { msg_send_id![&self.view, reload] };
        self.entry(|e| e.forms.reloads = navigation.is_some());
        self.asks(navigation);
    }

    pub fn stop(&self) {
        // SAFETY: on the main thread.
        unsafe {
            let _: () = msg_send![&self.view, stopLoading];
        }
        // WebKit tells nothing of one that had not begun.
        self.entry(|e| e.going = None);
        changed(Retained::as_ptr(&self.view));
    }

    /// What the page is at now, read from the view.
    pub fn state(&self) -> State {
        // SAFETY: on the main thread; properties of WKWebView, with the
        // types it declares.
        unsafe {
            let url = view_url(&self.view);
            let title: Option<Retained<AnyObject>> = msg_send_id![&self.view, title];
            let loading: bool = msg_send![&self.view, isLoading];
            let progress: f64 = msg_send![&self.view, estimatedProgress];
            let can_back: bool = msg_send![&self.view, canGoBack];
            let can_forward: bool = msg_send![&self.view, canGoForward];
            let list: Option<Retained<AnyObject>> = msg_send_id![&self.view, backForwardList];
            let before: Option<Retained<AnyObject>> = list.as_ref().and_then(|l| msg_send_id![l, backList]);
            let behind: usize = before.map_or(0, |b| msg_send![&b, count]);
            let item: Option<Retained<AnyObject>> = list.and_then(|l| msg_send_id![&l, currentItem]);
            let item = item.and_then(|item| {
                let url: *mut AnyObject = msg_send![&item, URL];
                url_parts(url).map(|(text, _)| text)
            });
            let (ours, stayed, at) = self.entry(|e| (e.pass.is_some(), e.stayed, e.url.clone())).unwrap_or_default();
            let shown = shown_url(url.clone(), false, loading, item.clone(), &at);
            let url = shown_url(url, ours, loading, item, &at);
            // The address of the page that is there is already the one shown.
            let (loading, progress) = if stayed { (false, 1.0) } else { (loading, progress) };
            let only_secure: bool = msg_send![&self.view, hasOnlySecureContent];
            let secure = only_secure && url_scheme(&url) == "https";
            let leaving = self.entry(|e| e.going.as_ref().is_some_and(|g| g.is_under_way(Instant::now()))) == Some(true);
            State {
                fetching: self.fetching(),
                url,
                shown,
                title: title.and_then(|t| ns_text(&t)).unwrap_or_default(),
                loading,
                leaving,
                progress: progress.clamp(0.0, 1.0),
                can_back,
                can_forward,
                behind,
                secure,
            }
        }
    }

    /// What the page fetches now.
    pub fn fetching(&self) -> Fetching {
        self.entry(|e| e.loads.now(Instant::now())).unwrap_or_default()
    }

    /// The person chose to stay, and it was the page that was to be left, not
    /// a frame in it: false when not. Not for a view that is to go somewhere
    /// else at once.
    pub fn rests(&self) -> bool {
        if self.entry(|e| e.stayed) != Some(true) {
            return false;
        }
        if self.is_loading() {
            let view = Retained::as_ptr(&self.view);
            run(&self.view, AT_REST, false, move |_| changed(view));
        }
        true
    }

    pub(super) fn is_loading(&self) -> bool {
        // SAFETY: on the main thread; a BOOL.
        unsafe { msg_send![&self.view, isLoading] }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let view = Retained::as_ptr(&self.view);
        let entry = VIEWS.with(|v| v.borrow_mut().remove(&(view as usize)));
        drop(entry);
        withdraw(view, false);
        drop_unanswered(view);
        // SAFETY: on the main thread, where web views are made and kept.
        unsafe {
            // Taken off the window with the keys, it would leave them with
            // no view at all.
            if self.has_keys() {
                let content = content_of(&self.view);
                if let Some(content) = content {
                    release_keys(&content);
                }
            }
            let _: () = msg_send![&self.view, stopLoading];
            let _: () = msg_send![&self.view, setNavigationDelegate: std::ptr::null::<AnyObject>()];
            let _: () = msg_send![&self.view, setUIDelegate: std::ptr::null::<AnyObject>()];
            // What a page tells NyX by holds the controller that holds it, and with
            // that the page's scripts and rules, half a megabyte for each page.
            let config: Retained<AnyObject> = msg_send_id![&self.view, configuration];
            let controller: Retained<AnyObject> = msg_send_id![&config, userContentController];
            let _: () = msg_send![&controller, removeAllScriptMessageHandlers];
            hear_loads(&self.view, None);
            let state: isize = msg_send![&self.view, fullscreenState];
            if state == NOT_FULL {
                stop_observing(&self.view);
                let _: () = msg_send![&self.view, removeFromSuperview];
            } else {
                // Taken away now, it would leave a black screen behind, or
                // WebKit would put it back in NyX's window (see
                // `view_changed`).
                LEAVING.with(|l| l.borrow_mut().push(self.view.clone()));
                if state == FULL {
                    end_full(&self.view);
                }
            }
        }
        if matches!(self.store, Store::Of(Profile::Private)) {
            PRIVATE_VIEWS.set(PRIVATE_VIEWS.get().saturating_sub(1));
            sweep_private();
        }
    }
}
