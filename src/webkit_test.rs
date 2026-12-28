//! A real WKWebView, driven through the app's own rules (`browsing::Page`)
//! as in the app: only its window is left out, and nothing is shown, takes the
//! focus or asks for anything. WebKit needs the main thread, so this is a
//! program of its own: `cargo test -p nyx --test webkit -- --ignored`, with the
//! names of some of it (such as `flow`) for only that.
#![allow(dead_code, unused_imports, unused_macros)]

mod actions;
mod adblock;
mod agents;
mod backdrop;
mod blot;
mod bookmarks;
mod browsing;
mod capture;
mod cli;
mod closing;
mod commands;
mod config;
mod confirm;
mod discards;
mod editors;
mod emoji;
mod files;
mod find;
mod finder;
mod git;
mod gitpanel;
mod groups;
mod history;
mod input;
mod instance;
mod pagescript;
mod panes;
mod paths;
mod picture;
mod pilot;
mod popup;
mod preview;
mod previewing;
mod recent;
mod remote;
mod render;
mod review;
mod scene;
mod search;
mod session;
mod setup;
mod sidebar;
mod sidebar_menu;
mod sitesettings;
mod startup;
mod status;
mod swarm;
mod swarmlist;
mod tabs;
mod terminal;
mod tips;
mod ui;
mod voice;
mod watermark;
mod webbatch;
mod webchanges;
mod webdialogs;
mod webdownloads;
mod webfind;
mod webfit;
mod webflow;
mod webflowrun;
mod webhistory;
mod webmarks;
mod webmoving;
mod webocr;
mod webpanes;
mod webpictures;
mod webreading;
mod webstores;
mod webtools;
mod webtyped;
mod webview;
mod workspace;

#[path = "webkit_test/beside.rs"]
mod beside;

/// What the pictures of the renderer and the list of repositories ask of the app, which is not in this
/// program. None are made here.
mod app {
    pub fn marked_in(_: &crate::gitpanel::Panel, _: (f32, f32), _: f32) -> Option<crate::ui::pilotbar::Found> {
        None
    }

    pub fn tilde(path: &std::path::Path) -> String {
        path.display().to_string()
    }
}

/// As in `main.rs`.
const MIN_WINDOW: (f64, f64) = (360.0, 240.0);

fn main() {
    // Started by one of the scenarios with an agent.
    pilot::stand_in::command();
    pilot::stand_in::agent();
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        return println!("ignored: runs WebKit; pass --ignored");
    }
    real::all();
}

mod real {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use objc2::encode::{Encode, Encoding};
    use objc2::rc::{Allocated, Retained, Weak, autoreleasepool};
    use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
    use objc2::{class, msg_send, msg_send_id, sel};

    use crate::browsing::{Answer, Effect, Page, Profile, Shared, Window as Opens, parse_command};
    use crate::webview::browser::{self, Browser, Dialog, Event};
    use crate::webview::compare::{self, Both};
    use crate::webview::framecosts::{self, Costs};
    use crate::webview::phoneshown;
    use crate::webview::pilotshown;
    use crate::webview::pointshown;
    use crate::webview::testsite::{self, Drives, Folder, Server};
    use crate::webview::{Apart, Frame, Store, accounts, nsstring};

    const COMPLEX: &str = include_str!("../crates/nyx-sight/testdata/complex.html");

    thread_local! {
        /// What happened in the pages of other rigs than the one that looked.
        static OTHERS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    }

    struct Rig {
        /// No other rig has it.
        pane: u64,
        page: Page,
        browser: Browser,
        content: Retained<AnyObject>,
        _window: Retained<AnyObject>,
        ticket: u64,
        replies: HashMap<u64, String>,
        folder: Folder,
        snapshots: Vec<Duration>,
        asked: Option<Instant>,
        /// How long the main thread worked in the turn that took it longest.
        longest: Duration,
        /// The person may be asked something.
        asks: bool,
        /// The dialogs the page waits in, for the person to answer.
        dialogs: Vec<(u64, String)>,
        /// What the comparison asked of the page past NyX's rules.
        own: Option<Result<Vec<u8>, String>>,
        /// What came for Pilot.
        pilot: Vec<Event>,
    }

    /// The tag of that.
    const OWN: u64 = 9_999_999;

    /// The window says that it has the keys, too: only then is a page told
    /// where the mouse moves.
    static KEY: AtomicBool = AtomicBool::new(false);

    /// A window that says it shows, though it never does: a page that is hidden
    /// stops its animations, and those are to be seen through.
    fn window_class() -> &'static AnyClass {
        if let Some(class) = AnyClass::get("NyXTestWindow") {
            return class;
        }
        extern "C" fn yes(_: &AnyObject, _: Sel) -> Bool {
            Bool::YES
        }
        extern "C" fn seen(_: &AnyObject, _: Sel) -> usize {
            1 << 1
        }
        extern "C" fn key(_: &AnyObject, _: Sel) -> Bool {
            Bool::new(KEY.load(Ordering::Relaxed))
        }
        let mut class = ClassBuilder::new("NyXTestWindow", class!(NSWindow)).expect("one class");
        // SAFETY: the types of the two getters, as AppKit declares them.
        unsafe {
            class.add_method(sel!(isVisible), yes as extern "C" fn(_, _) -> _);
            class.add_method(sel!(occlusionState), seen as extern "C" fn(_, _) -> _);
            class.add_method(sel!(isKeyWindow), key as extern "C" fn(_, _) -> _);
        }
        class.register()
    }

    impl Rig {
        fn new() -> Rig {
            Rig::with(Store::Of(Profile::Private))
        }

        /// One beside the others there are, that keeps what sites give it in
        /// `store`.
        fn with(store: Store) -> Rig {
            static LAST: AtomicU64 = AtomicU64::new(0);
            let pane = LAST.fetch_add(1, Ordering::Relaxed) + 1;
            // SAFETY: AppKit's messages on the main thread. The window is never
            // ordered in, and the app may not become active.
            let (window, content) = unsafe {
                let app: Retained<AnyObject> = msg_send_id![class!(NSApplication), sharedApplication];
                let _: bool = msg_send![&app, setActivationPolicy: 2isize];
                let alloc: Allocated<AnyObject> = msg_send_id![window_class(), alloc];
                let frame = Frame { x: 0.0, y: 0.0, w: 1600.0, h: 1000.0 };
                let window: Retained<AnyObject> = msg_send_id![alloc, initWithContentRect: frame, styleMask: 0usize, backing: 2usize, defer: Bool::YES];
                let _: () = msg_send![&window, setReleasedWhenClosed: Bool::NO];
                let content: Retained<AnyObject> = msg_send_id![&window, contentView];
                (window, content)
            };
            let browser = Browser::new(&content, pane, store).expect("a web view");
            browser.downloads(true);
            browser.dialogs(false);
            let page = Page::new(Profile::Private, Some("claude".into()), &Shared::default());
            let rig = Rig {
                pane,
                page,
                browser,
                content,
                _window: window,
                ticket: 0,
                replies: HashMap::new(),
                folder: Folder::new(),
                snapshots: Vec::new(),
                asked: None,
                longest: Duration::ZERO,
                asks: false,
                dialogs: Vec::new(),
                own: None,
                pilot: Vec::new(),
            };
            rig.size(1000.0, 700.0);
            rig
        }

        fn size(&self, w: f64, h: f64) {
            self.browser.place(&self.content, Some(Frame { x: 0.0, y: 0.0, w, h }));
        }

        fn effects(&mut self, effects: Vec<Effect>) {
            let b = &self.browser;
            for effect in effects {
                match effect {
                    Effect::Reply { ticket, text } => drop(self.replies.insert(ticket, text)),
                    Effect::Load(url) => b.load(&url),
                    Effect::Back => b.back(),
                    Effect::Forward => b.forward(),
                    Effect::Reload => b.reload(),
                    Effect::Stop => b.stop(),
                    Effect::Acts => b.acts(),
                    Effect::ActsInside => b.acts_inside(),
                    // The page does that by itself (see `page.js`).
                    Effect::Halt => {}
                    Effect::Eval { tag, script, gesture } => b.eval(tag, &script, gesture),
                    Effect::Shot { tag } => {
                        self.asked = Some(Instant::now());
                        b.shot(tag);
                    }
                    Effect::Make { tag, work } => browser::make(self.pane, tag, work),
                    Effect::Watch { tag, wait } => b.watch(tag, wait),
                    Effect::Unwatch => b.unwatch(),
                    Effect::Guard(hosts) => b.guard(hosts.as_deref()),
                    Effect::Form(to) => b.allow_form(to.as_deref()),
                    Effect::Files { id, files } => drop(browser::files_answer(id, files)),
                    Effect::Download { id, go: true } => drop(browser::download_to(id, &self.folder.0.join(format!("saved-{id}")))),
                    Effect::Download { id, go: false } => drop(browser::download_cancel(id)),
                    Effect::Made(url) => b.load_made(&url),
                    Effect::Redraw => {}
                    other => panic!("{other:?}"),
                }
            }
            assert!(self.asks || self.page.view().prompt.is_none(), "nobody is asked anything");
        }

        fn look(&mut self) {
            let effects = self.page.changed(self.browser.state(), Instant::now());
            self.effects(effects);
        }

        fn event(&mut self, event: Event) {
            let now = Instant::now();
            let write = |file: &std::path::Path, png: &[u8]| std::fs::write(file, png).is_ok();
            let effects = match event {
                Event::Changed(_) => return self.look(),
                Event::Committed(_) => {
                    self.look();
                    self.page.committed(now)
                }
                Event::Ready { since, .. } => {
                    self.look();
                    self.page.ready(since, now)
                }
                Event::Finished(_) => {
                    self.look();
                    self.page.finished(now)
                }
                Event::Failed { url, failure, .. } => self.page.failed(url, failure, now),
                Event::Evaluated { tag: OWN, result, .. } => return self.own = Some(result.map(String::into_bytes)),
                Event::Shot { tag: OWN, taken, .. } => return self.own = Some(taken.and_then(|taken| taken.file()).map(Arc::unwrap_or_clone).ok_or("no picture".into())),
                Event::PilotMoved { .. } | Event::PilotPressed { .. } | Event::PilotSees { .. } => return self.pilot.push(event),
                Event::Evaluated { tag, .. } if tag >= pilotshown::TAG => return self.pilot.push(event),
                Event::Evaluated { tag, result, .. } => {
                    self.page.fetches(self.browser.fetching());
                    self.page.evaluated(tag, result, now)
                }
                Event::Points { n, points, .. } => self.page.points_now(n, points, now),
                Event::Holds { tag, idle, .. } => {
                    self.look();
                    self.page.holds(tag, idle, now)
                }
                Event::Shot { tag, taken, .. } => self.page.shot(tag, taken, now),
                Event::Made { tag, made, .. } => {
                    self.snapshots.extend(self.asked.take().map(|at| at.elapsed()));
                    self.page.made(tag, made, write, now)
                }
                Event::Moved { tag, moved, .. } => self.page.moved(tag, moved, now),
                Event::Refused { url, why, .. } => self.page.refused(&url, &why, now),
                Event::Blocked { url, .. } => self.page.blocked(url, now),
                Event::Kept { why, .. } | Event::Unsent { why, .. } => {
                    self.look();
                    self.page.kept(&why, now)
                }
                Event::Again { url, ours, .. } => return if ours { self.browser.load(&url) } else { self.browser.load_made(&url) },
                Event::NewTab { url, asked, .. } => match self.page.new_window(&url, asked, now) {
                    Opens::Here(effects) => effects,
                    Opens::Tab(_) => panic!("a tab for an agent's page"),
                },
                Event::DownloadBegan { id, began, .. } => return self.page.began(id, began),
                Event::DownloadAsked { id, host, name, foreign, began, .. } => {
                    self.page.download(id, &name, &host, foreign, began, now).unwrap_or_else(|| vec![Effect::Download { id, go: true }])
                }
                Event::DownloadDone { id, path, .. } => self.page.downloaded(id, Ok(&path), now),
                Event::DownloadFailed { id, why, .. } => self.page.downloaded(id, Err(&why), now),
                Event::FilesAsked { id, host, many, folders, .. } => self.page.files_asked(id, &host, many, folders, crate::browsing::sendable, now),
                Event::DialogAsked { id, kind, message, .. } => {
                    self.look();
                    if kind == Dialog::Leave {
                        browser::dialog_answer(id, browser::Answer::Ok);
                        return;
                    }
                    self.dialogs.push((id, message));
                    let says = self.dialogs[0].1.clone();
                    self.page.dialog(Some(&says), now)
                }
                Event::Withdrawn { id, .. } => {
                    self.dialogs.retain(|d| d.0 != id);
                    let mut effects = self.page.withdrawn(id);
                    let says = self.dialogs.first().map(|d| d.1.clone());
                    effects.extend(self.page.dialog(says.as_deref(), now));
                    effects
                }
                // The person pressed the mouse in it: the app gives its pane the keys.
                Event::Clicked(_) => vec![],
                other => panic!("{other:?}"),
            };
            self.effects(effects);
        }

        /// Lets things happen for a moment.
        fn pass(&mut self) {
            let before = worked();
            self.turn();
            self.longest = self.longest.max(worked() - before);
        }

        fn turn(&mut self) {
            // SAFETY: Foundation's messages, on the main thread.
            autoreleasepool(|_| unsafe {
                let turns: Retained<AnyObject> = msg_send_id![class!(NSRunLoop), currentRunLoop];
                let until: Retained<AnyObject> = msg_send_id![class!(NSDate), dateWithTimeIntervalSinceNow: 0.005f64];
                let _: bool = msg_send![&turns, runMode: &*nsstring("kCFRunLoopDefaultMode"), beforeDate: &*until];
            });
            let mut events = OTHERS.take();
            events.extend(browser::take_events());
            for event in events {
                if pane_of(&event).is_none_or(|pane| pane == self.pane) {
                    self.event(event);
                } else {
                    OTHERS.with_borrow_mut(|o| o.push(event));
                }
            }
            let now = Instant::now();
            if self.page.wake().is_some_and(|at| at <= now) {
                self.look();
                let effects = self.page.tick(now);
                self.effects(effects);
            }
        }
    }

    impl Drives for Rig {
        fn web(&mut self, words: &[&str], timeout: Option<Duration>) -> String {
            let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
            self.look();
            self.ticket += 1;
            let (ticket, by) = (self.ticket, Instant::now() + Duration::from_secs(30));
            let effects = self.page.command(ticket, "claude", parse_command(&words).unwrap(), timeout, Instant::now());
            self.effects(effects);
            loop {
                if let Some(said) = self.replies.remove(&ticket) {
                    println!("{words:?}\n    {}", said.replace('\n', "\n    "));
                    return said;
                }
                assert!(Instant::now() < by, "no reply to {words:?}");
                self.pass();
            }
        }

        fn taken_over(&mut self, words: &[&str], then: &dyn Fn() -> bool) -> String {
            let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
            self.ticket += 1;
            let effects = self.page.command(self.ticket, "claude", parse_command(&words).unwrap(), None, Instant::now());
            self.effects(effects);
            let by = Instant::now() + Duration::from_secs(10);
            while !then() {
                assert!(Instant::now() < by, "{words:?} did not begin");
                self.pass();
            }
            self.by_hand(true);
            self.rest(Duration::from_secs(1));
            self.replies.remove(&self.ticket).unwrap()
        }

        fn hands_back(&mut self) {
            self.by_hand(false);
        }

        fn file(&self, name: &str) -> PathBuf {
            self.folder.0.join(name)
        }

        fn log(&self) -> String {
            format!("{:?}", self.page.view().log)
        }

        fn allows(&mut self) -> bool {
            let Some(id) = self.page.view().prompt.map(|p| p.id) else { return false };
            self.page.seen(id, Instant::now());
            std::thread::sleep(Duration::from_millis(510));
            let effects = self.page.answer(Answer::Once, id, Instant::now());
            self.effects(effects);
            true
        }
    }

    impl Rig {
        fn owned(&mut self) -> Result<Vec<u8>, String> {
            // Only a page that is gone gives none.
            let by = Instant::now() + Duration::from_secs(90);
            while Instant::now() < by {
                if let Some(own) = self.own.take() {
                    return own;
                }
                self.pass();
            }
            Err("no answer of the page".into())
        }
    }

    impl Costs for Rig {
        fn main_thread(&mut self) -> Option<[Duration; 2]> {
            Some([worked(), std::mem::take(&mut self.longest)])
        }
    }

    /// AppKit's CGPoint.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Point {
        x: f64,
        y: f64,
    }

    // SAFETY: laid out as CGPoint, two CGFloats.
    unsafe impl Encode for Point {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }

    impl pointshown::Person for Rig {
        /// The events AppKit would send: by them alone is a page told that it
        /// was a person.
        fn presses(&mut self, x: f64, y: f64) {
            // SAFETY: AppKit's messages on the main thread, with the types it
            // declares. The page is over the window's content, beside it.
            let (view, at, window) = unsafe {
                let around: Retained<AnyObject> = msg_send_id![&self.content, superview];
                let views: Retained<AnyObject> = msg_send_id![&around, subviews];
                let view: Retained<AnyObject> = msg_send_id![&views, lastObject];
                let at: Point = msg_send![&view, convertPoint: Point { x, y }, toView: std::ptr::null::<AnyObject>()];
                let window: isize = msg_send![&self._window, windowNumber];
                (view, at, window)
            };
            for down in [true, false] {
                // SAFETY: as above.
                unsafe {
                    let event: Retained<AnyObject> = msg_send_id![
                        class!(NSEvent),
                        mouseEventWithType: if down { 1usize } else { 2 },
                        location: at,
                        modifierFlags: 0usize,
                        timestamp: 0.0f64,
                        windowNumber: window,
                        context: std::ptr::null::<AnyObject>(),
                        eventNumber: 0isize,
                        clickCount: 1isize,
                        pressure: 1.0f32
                    ];
                    if down {
                        let _: () = msg_send![&view, mouseDown: &*event];
                    } else {
                        let _: () = msg_send![&view, mouseUp: &*event];
                    }
                }
                self.rest(Duration::from_millis(100));
            }
        }
    }

    impl pilotshown::Picks for Rig {
        fn stage(&mut self) -> pilotshown::Stage {
            // SAFETY: as in `presses`.
            unsafe {
                let around: Retained<AnyObject> = msg_send_id![&self.content, superview];
                let page: Retained<AnyObject> = msg_send_id![&msg_send_id![&around, subviews] as &Retained<AnyObject>, lastObject];
                KEY.store(true, Ordering::Relaxed);
                let center: Retained<AnyObject> = msg_send_id![class!(NSNotificationCenter), defaultCenter];
                let _: () = msg_send![&center, postNotificationName: &*nsstring("NSWindowDidBecomeKeyNotification"), object: &*self._window];
                let _: bool = msg_send![&self._window, makeFirstResponder: &*page];
                pilotshown::Stage { page, around, content: self.content.clone(), window: msg_send![&self._window, windowNumber] }
            }
        }

        fn ask(&mut self, tag: u64, script: &str) {
            self.browser.eval(tag, script, false);
        }

        fn document(&self) -> u64 {
            self.page.document()
        }

        fn told(&mut self) -> Vec<Event> {
            std::mem::take(&mut self.pilot)
        }

        fn mouse_away(&mut self, on: bool) {
            self.browser.mouse_away(on);
        }

        fn zoom(&mut self, to: f64) {
            self.browser.set_zoom(to);
        }
    }

    impl Both for Rig {
        fn pids(&self) -> compare::Pids {
            compare::Pids::These(engine_pids(self))
        }

        fn place(&mut self, width: f64, height: f64) {
            self.size(width, height);
        }

        fn by_hand(&mut self, on: bool) {
            let now = Instant::now();
            let effects = if on { self.page.take_over(now) } else { self.page.hand_back(now) };
            let back = !on && !effects.is_empty();
            self.effects(effects);
            if back {
                self.web(&["wait"], None);
            }
        }

        fn rest(&mut self, time: Duration) {
            let by = Instant::now() + time;
            while Instant::now() < by {
                self.pass();
            }
        }

        fn js(&mut self, script: &str) -> Result<String, String> {
            self.own = None;
            self.browser.eval(OWN, script, false);
            self.owned().map(|text| String::from_utf8_lossy(&text).into_owned())
        }

        fn go(&mut self, url: &str) {
            self.browser.load(url);
        }

        /// A window that is not on screen gets no real mouse: this is what one
        /// makes in the page, and NyX's own clicks in WebKit are made so too.
        fn click_at(&mut self, x: f64, y: f64) {
            let script = format!(
                "(() => {{ const e = document.elementFromPoint({x}, {y}); if (!e) return ''; const o = {{ bubbles: true, cancelable: true, composed: true, view: window, clientX: {x}, clientY: {y}, detail: 1 }};
                e.dispatchEvent(new PointerEvent('pointerdown', o)); e.dispatchEvent(new MouseEvent('mousedown', o)); e.focus(); e.dispatchEvent(new PointerEvent('pointerup', o));
                e.dispatchEvent(new MouseEvent('mouseup', o)); e.dispatchEvent(new MouseEvent('click', o)); return ''; }})()"
            );
            self.own = None;
            self.browser.eval(OWN, &script, true);
            let _ = self.owned();
        }

        fn write(&mut self, text: &str) {
            let text = serde_json::to_string(text).unwrap();
            let _ = self.js(&format!("String(document.execCommand('insertText', false, {text}))"));
        }

        fn wheel(&mut self, down: f64) {
            let _ = self.js(&format!("scrollBy({{ top: {down}, behavior: 'instant' }}); ''"));
        }

        fn picture(&mut self) -> Result<Vec<u8>, String> {
            self.own = None;
            self.browser.shot(OWN);
            self.owned()
        }
    }

    /// Runs what is named, or all of it, each in a page of its own.
    pub fn all() {
        type Test = fn(&mut Rig);
        let flows = testsite::FLOWS.map(|(name, _)| name);
        let tests: [(&str, Test); 16] =
            [("apart", apart), ("apart-shared", apart_shared), ("apart-profile", apart_profile), ("apart-crash", apart_crash), ("apart-person", apart_person), ("apart-gone", apart_gone), ("draws", draws), ("unseen", unseen), ("keys-stay", keys_stay), ("let-go", let_go), ("many-controls", many_controls), ("reads", reads), ("sees-little", |rig| testsite::sees_little(rig)), ("still", |rig| testsite::tells_of_a_still_page(rig)), ("costs", costs), ("frames", |rig| framecosts::frames(rig))];
        let named: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with("--")).collect();
        let wanted = |name: &str| named.is_empty() || named.iter().any(|n| name.contains(n.as_str()));
        let mut ran = 0;
        let mut run = |name: &str, test: &dyn Fn(&mut Rig)| {
            if wanted(name) {
                let began = Instant::now();
                test(&mut Rig::new());
                KEY.store(false, Ordering::Relaxed);
                println!("{name}: good, {:?}", began.elapsed());
                ran += 1;
            }
        };
        for (name, test) in tests {
            run(name, &|rig| test(rig));
        }
        for (name, (_, test)) in flows.into_iter().zip(testsite::FLOWS) {
            run(name, &|rig| {
                rig.asks = true;
                test(rig);
            });
        }
        for (name, test) in crate::webview::asagent::SCENARIOS {
            run(name, &|rig| {
                rig.asks = true;
                test(rig);
            });
        }
        for (name, test) in pointshown::SCENARIOS {
            run(name, &|rig| {
                rig.asks = true;
                test(rig);
            });
        }
        for (name, test) in phoneshown::SCENARIOS {
            run(name, &|rig| test(rig));
        }
        for (name, test) in pilotshown::SCENARIOS {
            run(name, &|rig| {
                rig.asks = true;
                test(rig);
            });
        }
        for (name, test, says) in pilotshown::JOINED {
            run(name, &|rig| {
                rig.asks = true;
                test(rig, &mut crate::beside::Beside::new(name.trim_start_matches("pilot-"), says));
            });
        }
        // Only when it is named: it takes minutes.
        for (name, ..) in compare::TASKS {
            let full = format!("compare-{name}");
            if named.contains(&full) {
                let rig = &mut Rig::new();
                rig.asks = true;
                compare::part(rig, "webkit", name);
                ran += 1;
            }
        }
        assert!(ran > 0, "nothing is called {named:?}");
        println!("all good, {ran} run");
    }

    /// Whose page an event is of.
    fn pane_of(event: &Event) -> Option<u64> {
        match event {
            Event::Clicked(pane) | Event::Pressed(pane) | Event::Changed(pane) | Event::Committed(pane) | Event::Finished(pane) | Event::Returned(pane) => Some(*pane),
            Event::RulesReady { .. } => None,
            // The view that `pilotshown::Desk` puts over a page has a number of its
            // own, and only the rig with a desk has one.
            Event::PilotMoved { .. } | Event::PilotPressed { .. } => None,
            Event::Ready { pane, .. }
            | Event::Failed { pane, .. }
            | Event::Kept { pane, .. }
            | Event::Again { pane, .. }
            | Event::Unsent { pane, .. }
            | Event::Blocked { pane, .. }
            | Event::Refused { pane, .. }
            | Event::Evaluated { pane, .. }
            | Event::Holds { pane, .. }
            | Event::Points { pane, .. }
            | Event::PilotSees { pane, .. }
            | Event::Shot { pane, .. }
            | Event::Made { pane, .. }
            | Event::Moved { pane, .. }
            | Event::NewTab { pane, .. }
            | Event::Found { pane, .. }
            | Event::DownloadBegan { pane, .. }
            | Event::DownloadAsked { pane, .. }
            | Event::DownloadDone { pane, .. }
            | Event::DownloadFailed { pane, .. }
            | Event::Menu { pane, .. }
            | Event::PermissionAsked { pane, .. }
            | Event::DialogAsked { pane, .. }
            | Event::FilesAsked { pane, .. }
            | Event::PrintAsked { pane, .. }
            | Event::Withdrawn { pane, .. } => Some(*pane),
        }
    }

    /// One whose page keeps what sites give it in `apart`.
    fn of(apart: &Apart) -> Rig {
        let mut rig = Rig::with(Store::Apart(apart.clone()));
        rig.asks = true;
        rig
    }

    /// The store of its view.
    fn store_of(rig: &Rig) -> Retained<AnyObject> {
        // SAFETY: a WKWebViewConfiguration, on the main thread.
        unsafe { msg_send_id![&config_of(rig), websiteDataStore] }
    }

    /// What its view was made with.
    fn config_of(rig: &Rig) -> Retained<AnyObject> {
        // SAFETY: on the main thread; the page is over the window's content,
        // beside it, and is a WKWebView.
        unsafe {
            let around: Retained<AnyObject> = msg_send_id![&rig.content, superview];
            let views: Retained<AnyObject> = msg_send_id![&around, subviews];
            let view: Retained<AnyObject> = msg_send_id![&views, lastObject];
            msg_send_id![&view, configuration]
        }
    }

    /// Two pages signed in to one site as two people at once, and a third, with
    /// the store the tests share, as nobody.
    fn apart(other: &mut Rig) {
        let server = Server::start(accounts::site);
        let (mut anna, mut ben) = (of(&Apart::default()), of(&Apart::default()));
        accounts::sign_in(&mut anna, &server, "anna");
        accounts::sign_in(&mut ben, &server, "ben");
        assert_eq!([accounts::account(&mut anna, &server), accounts::account(&mut ben, &server)], ["Signed in as anna", "Signed in as ben"]);
        assert_eq!(accounts::account(other, &server), "Nobody is signed in");

        let kept = accounts::places(&mut anna, &server, Some("anna"));
        assert!(!kept.contains("nothing") && !kept.contains("failed"), "{kept}");
        assert_eq!(accounts::places(&mut anna, &server, None), kept, "it is there the next time");
        // WebKit has no cache on disk for such a store: it asked twice for a file
        // it may keep.
        let asked = server.times("GET", "/cached.js");
        println!("  asked for a file that may be kept: {asked} times for 2 loads");
        let bare = accounts::places(&mut ben, &server, None);
        assert!(accounts::is_bare(&bare), "{bare}");
        assert_eq!(server.times("GET", "/cached.js"), asked + 1, "another page asks for it itself");
        assert_eq!(accounts::places(&mut ben, &server, Some("ben")), kept.replace("anna", "ben"));
        assert_eq!(accounts::places(&mut anna, &server, None), kept);
        let bare = accounts::places(other, &server, None);
        assert!(accounts::is_bare(&bare), "{bare}");

        // A name and password in the address open it for this page at most.
        let locked = server.url("/locked").replace("://", "://anna:secret@");
        println!("  with a password in the address: {}", anna.web(&["open", &locked], None));
        ben.web(&["open", &server.url("/locked")], None);
        assert!(ben.web(&["read"], None).contains("Locked"));
    }

    fn apart_shared(_: &mut Rig) {
        let server = Server::start(accounts::site);
        let (one, two) = (Apart::default(), Apart::default());
        let mut signs_in = of(&one);
        accounts::sign_in(&mut signs_in, &server, "anna");
        let kept = accounts::places(&mut signs_in, &server, Some("anna"));
        let (mut pays, mut elsewhere) = (of(&one), of(&two));
        assert_eq!(accounts::account(&mut pays, &server), "Signed in as anna");
        // What a tab has for itself is not shared.
        assert_eq!(accounts::places(&mut pays, &server, None), kept.replace("session=anna", "session=nothing"));
        assert_eq!(accounts::account(&mut elsewhere, &server), "Nobody is signed in");
        assert!(accounts::is_bare(&accounts::places(&mut elsewhere, &server, None)));
        // The page that signed in is gone.
        drop(signs_in);
        assert_eq!(accounts::account(&mut pays, &server), "Signed in as anna");
        drop(pays);
        assert_eq!(accounts::account(&mut of(&one), &server), "Signed in as anna", "the place was held on to");
    }

    /// A session that asks for nothing has the store of a profile (`Store::Of`), and
    /// an isolated one has not. The profile is the one of the tests, in memory.
    fn apart_profile(person: &mut Rig) {
        let server = Server::start(accounts::site);
        person.asks = true;
        accounts::sign_in(person, &server, "anna");
        let kept = accounts::places(person, &server, Some("anna"));
        let mut session = Rig::with(Store::Of(Profile::Private));
        session.asks = true;
        let mut isolated = of(&Apart::default());
        assert_eq!(accounts::account(&mut session, &server), "Signed in as anna");
        assert_eq!(accounts::places(&mut session, &server, None), kept.replace("session=anna", "session=nothing"));
        assert_eq!(accounts::account(&mut isolated, &server), "Nobody is signed in");
        assert!(accounts::is_bare(&accounts::places(&mut isolated, &server, None)));
        // What each signs in to stays where it is: in the profile, or with it alone.
        accounts::sign_in(&mut isolated, &server, "grace");
        assert_eq!(accounts::account(person, &server), "Signed in as anna");
        accounts::sign_in(&mut session, &server, "ben");
        drop((session, isolated));
        assert_eq!(accounts::account(person, &server), "Signed in as ben");
    }

    /// What the person denies, takes over or is asked is of one page.
    fn apart_person(_: &mut Rig) {
        let server = Server::start(accounts::site);
        let mut both = ["anna", "ben"].map(|name| {
            let mut rig = of(&Apart::default());
            rig.web(&["open", &server.url("/login")], None);
            let read = rig.web(&["read"], None);
            rig.web(&["type", &accounts::control(&read, "User"), name], None);
            assert!(rig.web(&["click", &accounts::control(&read, "Sign in")], None).starts_with("needs-permission p1"));
            rig
        });
        let [anna, ben] = &mut both;
        anna.page.seen(1, Instant::now());
        anna.rest(Duration::from_millis(510));
        let effects = anna.page.answer(Answer::Deny, 1, Instant::now());
        anna.effects(effects);
        assert!(anna.web(&["wait", "p1"], None).starts_with("denied"));
        assert!(ben.page.view().prompt.is_some(), "it still waits for its own answer");
        assert_eq!(server.times("POST", "/login"), 0);
        assert!(ben.allows());
        ben.web(&["wait"], None);
        assert_eq!([accounts::account(anna, &server), accounts::account(ben, &server)], ["Nobody is signed in", "Signed in as ben"]);

        anna.by_hand(true);
        assert!(anna.web(&["read"], None).starts_with("paused"));
        assert!(ben.web(&["read"], None).contains("Signed in as ben"));
        anna.by_hand(false);
        assert!(anna.web(&["read"], None).contains("Nobody is signed in"));

        // The page stands still in its dialog until the person answers.
        anna.web(&["open", &server.url("/pays")], None);
        let read = anna.web(&["read"], None);
        anna.web(&["click", &accounts::control(&read, "Pay")], None);
        assert!(anna.web(&["read"], None).contains("Pay now?"));
        assert_eq!(accounts::account(ben, &server), "Signed in as ben");
        let (id, _) = anna.dialogs.remove(0);
        browser::dialog_answer(id, browser::Answer::Cancel);
        let effects = anna.page.dialog(None, Instant::now());
        anna.effects(effects);
        anna.rest(Duration::from_millis(300));
        assert!(anna.web(&["read"], None).contains("Not paid"));
    }

    /// The process that draws one page is killed.
    fn apart_crash(_: &mut Rig) {
        let server = Server::start(accounts::site);
        let shared = Apart::default();
        let (mut anna, mut pays, mut ben) = (of(&shared), of(&shared), of(&Apart::default()));
        accounts::sign_in(&mut anna, &server, "anna");
        accounts::sign_in(&mut ben, &server, "ben");
        assert_eq!(accounts::account(&mut pays, &server), "Signed in as anna");
        let (dies, stays) = (engine_pids(&anna)[0], engine_pids(&ben)[0]);
        assert!(dies != stays && dies != engine_pids(&pays)[0], "also with a login in common");
        // SAFETY: a process WebKit started for this program's page.
        unsafe { libc::kill(dies, libc::SIGKILL) };
        assert!(ben.web(&["read"], None).contains("Signed in as ben"), "the page is there as it was");
        assert_eq!(accounts::account(&mut ben, &server), "Signed in as ben");
        assert!(pays.web(&["read"], None).contains("Signed in as anna"));
        assert_eq!(engine_pids(&ben)[0], stays);
        anna.rest(Duration::from_secs(1));
        assert_ne!(engine_pids(&anna)[0], dies);
        assert!(anna.web(&["read"], None).contains("Signed in as anna"), "it was loaded again, with its login");
    }

    /// The store goes with the last who has it, and writes nothing meanwhile.
    fn apart_gone(rig: &mut Rig) {
        let server = Server::start(accounts::site);
        // What is let go is so at the end of a pool, as at that of a turn of the app.
        let (store, two) = autoreleasepool(|_| {
            let apart = Apart::default();
            let (mut one, two) = (of(&apart), of(&apart));
            accounts::sign_in(&mut one, &server, "anna");
            let store = store_of(&one);
            assert_eq!(Retained::as_ptr(&store), Retained::as_ptr(&store_of(&two)));
            // SAFETY: a WKWebsiteDataStore, on the main thread.
            assert!(!unsafe { msg_send![&store, isPersistent] });
            (Weak::from_retained(&store), two)
        });
        let there = || autoreleasepool(|_| store.load().is_some());
        rig.rest(Duration::from_secs(1));
        assert!(there(), "the other page has it");
        autoreleasepool(|_| drop(two));
        let since = Instant::now();
        while there() {
            assert!(since.elapsed() < Duration::from_secs(20), "the store is still there");
            rig.pass();
        }
        println!("  the store went {:?} after its last page", since.elapsed());
    }

    /// What there was before, which only ran in Chrome so far.
    fn reads(rig: &mut Rig) {
        let server = Server::start(|_, _| {
            testsite::html(
                "<title>Plain</title><nav><a href=/a>Menu</a></nav><main><h1>Orders</h1><p id=n>Three open</p>\
                 <button onclick=\"n.textContent='Four open'\">Add</button><button disabled>Off</button>\
                 <label><input type=checkbox checked> Mail me</label><label>Pin <input type=password value=1234></label></main><footer>Imprint</footer>",
            )
        });
        rig.web(&["open", &server.url("/")], None);
        let all = rig.web(&["read"], None);
        for want in ["# Orders", "Three open", "Menu", "Imprint", "Off", "(disabled)", "check Mail me: true", "(not shown)"] {
            assert!(all.contains(want), "{want}: {all}");
        }
        assert!(!all.contains("1234"));
        let main = rig.web(&["read", "--main"], None);
        assert!(main.contains("Three open") && !main.contains("Imprint") && !main.contains("Menu"), "{main}");
        assert!(rig.web(&["read", "--changes"], None).starts_with("ok  no changes"));
        let add = all.split('[').find_map(|m| m.split_once(" Add]").map(|(id, _)| id.to_string())).expect("a button");
        rig.web(&["click", &add], None);
        let changes = rig.web(&["read", "--changes"], None);
        assert!(changes.starts_with("ok  1 change since text ") && changes.contains("Four open") && !changes.contains("# Orders\n\nThree"), "{changes}");
        assert!(rig.web(&["read", "--find", "four"], None).starts_with("ok  1 match"));
    }

    /// The processor time spent so far: by this program, and by WebKit's
    /// processes that draw the page.
    #[allow(deprecated)]
    fn used(rig: &Rig) -> [Duration; 2] {
        let of = |pid: i32| {
            // SAFETY: fills the struct it is given, of the kind it is told.
            let (failed, of) = unsafe {
                let mut of: libc::rusage_info_v2 = std::mem::zeroed();
                (libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&raw mut of).cast()), of)
            };
            let mut base = libc::mach_timebase_info { numer: 0, denom: 0 };
            // SAFETY: as above; it cannot fail.
            unsafe {
                libc::mach_timebase_info(&mut base);
            }
            let ticks = if failed == 0 { of.ri_user_time + of.ri_system_time } else { 0 };
            Duration::from_nanos(ticks * u64::from(base.numer) / u64::from(base.denom.max(1)))
        };
        let pids = engine_pids(rig);
        assert!(pids.len() == 2, "WebKit's processes");
        [of(std::process::id() as i32), pids.into_iter().map(of).sum()]
    }

    /// The processor time this thread, the main one, spent so far.
    fn worked() -> Duration {
        let mut at = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: fills the struct it is given.
        unsafe {
            libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut at);
        }
        Duration::new(at.tv_sec as u64, at.tv_nsec as u32)
    }

    /// WebKit's processes that draw the page.
    fn engine_pids(rig: &Rig) -> Vec<i32> {
        // SAFETY: on the main thread; both are asked for before they are used.
        unsafe {
            let views: Retained<AnyObject> = msg_send_id![&msg_send_id![&rig.content, superview] as &Retained<AnyObject>, subviews];
            let view: Retained<AnyObject> = msg_send_id![&views, lastObject];
            let mut pids = Vec::new();
            if msg_send![&view, respondsToSelector: sel!(_webProcessIdentifier)] {
                pids.push(msg_send![&view, _webProcessIdentifier]);
            }
            if msg_send![&view, respondsToSelector: sel!(_gpuProcessIdentifier)] {
                pids.push(msg_send![&view, _gpuProcessIdentifier]);
            }
            pids
        }
    }

    /// How long what is done at each step takes in a page of thousands of
    /// controls, by the script alone.
    fn many_controls(rig: &mut Rig) {
        let server = Server::start(|r, _| {
            let one = |i: usize| match r.path.as_str() {
                "/table" => format!("<tr><td>Order {i}<td>Anna<td>Paid<td><a href=/o/{i}>Open {i}</a><td><button>Delete</button>"),
                "/cards" => format!("<div><h3>Item {i}</h3><p>Text {i}</p><div><button>Add</button></div></div>"),
                _ => format!("<article><h3>Post {i}</h3><button>Like</button></article>"),
            };
            let all: String = (0..4000).map(one).collect();
            let body = if r.path == "/table" { format!("<main><table>{all}</table></main>") } else { all };
            (String::new(), format!("<!doctype html><title>Many</title><body>{body}"))
        });
        for name in ["table", "cards", "articles"] {
            rig.web(&["open", &server.url(&format!("/{name}"))], None);
            rig.js(&format!("{}; ''", crate::pagescript::SOURCE)).unwrap();
            let said = rig.js(
                "(() => { const time = (f) => { let best = 1e9, out; for (let i = 0; i < 3; i++) { const t = performance.now(); out = f(); best = Math.min(best, performance.now() - t); } return [Math.round(best), out]; };
                  const n = globalThis.__nyx; const [text] = time(() => n.snapshot(1)); const [main] = time(() => n.snapshot(1, true));
                  const all = [...document.querySelectorAll('button')]; const id = Number(/\\[e(\\d+) (?:Delete|Add|Like)\\]/.exec(JSON.parse(n.snapshot(1)).text)[1]);
                  const [click, told] = time(() => n.describe(id));
                  const { others, place, ...it } = JSON.parse(told).seen;
                  const row = it.rows[0]; const want = { ...it, row: row && { text: row.text, column: row.column } };
                  const [seek] = time(() => n.seek(1, want));
                  return `read ${text} ms, main ${main}, describe ${click}, seek ${seek}, of ${all.length}`; })()",
            );
            println!("  {name}: {said:?}");
        }
    }

    /// A page that says how often it draws in a second.
    fn drawing() -> Server {
        Server::start(|_, _| (String::new(), "<h1>0</h1><script>let n = 0; const h = document.querySelector('h1'); const f = () => { n++; requestAnimationFrame(f); }; f(); setInterval(() => { h.textContent = `drew ${n}`; n = 0; }, 1000);</script>".into()))
    }

    /// How often it did in the last of `seconds`.
    fn drew(rig: &mut Rig, seconds: u32) -> u32 {
        rig.rest(Duration::from_millis(1050) * seconds);
        let read = rig.web(&["read"], None);
        read.split("drew ").nth(1).and_then(|n| n.split_whitespace().next()?.parse().ok()).unwrap_or_else(|| panic!("{read}"))
    }

    /// How often a page may draw.
    fn draws(rig: &mut Rig) {
        let server = drawing();
        rig.web(&["open", &server.url("/")], None);
        for _ in 0..3 {
            println!("  drew {}", drew(rig, 1));
        }
    }

    /// A page that works where nobody sees it draws some 60 times a second, and once it
    /// is looked at as often as the screen can.
    fn unseen(rig: &mut Rig) {
        let server = drawing();
        let frame = Frame { x: 0.0, y: 0.0, w: 600.0, h: 700.0 };
        rig.browser.works_unseen();
        rig.browser.place(&rig.content, None);
        rig.web(&["open", &server.url("/")], None);
        let aside = drew(rig, 3);
        rig.browser.place(&rig.content, Some(frame));
        let seen = drew(rig, 3);
        rig.browser.rests_unseen();
        // SAFETY: AppKit's messages on the main thread.
        let screen: isize = unsafe {
            let screen: Option<Retained<AnyObject>> = msg_send_id![class!(NSScreen), mainScreen];
            screen.map_or(0, |screen| msg_send![&screen, maximumFramesPerSecond])
        };
        println!("  out of sight {aside}, then in sight {seen}, on a screen of {screen}");
        assert!((40..=75).contains(&aside), "{aside}");
        assert!(screen < 100 || seen > 75, "{seen} on a screen of {screen}");
    }

    /// A page that works where nobody sees it leaves the window's keys alone when a field
    /// of it gets the focus, and takes them once it is looked at.
    fn keys_stay(rig: &mut Rig) {
        let server = Server::start(|_, _| (String::new(), "<input aria-label=Name><p>none</p><script>document.querySelector('input').onfocus = () => { document.querySelector('p').textContent = 'in the field'; };</script>".into()));
        rig.browser.works_unseen();
        rig.browser.place(&rig.content, None);
        rig.web(&["open", &server.url("/")], None);
        let focus = |rig: &mut Rig| {
            rig.js("document.activeElement.blur(); document.querySelector('p').textContent = 'none'; document.querySelector('input').focus(); ''").unwrap();
            rig.rest(Duration::from_millis(500));
            let read = rig.web(&["read"], None);
            assert!(read.contains("in the field"), "{read}");
            rig.browser.has_keys()
        };
        assert!(!focus(rig), "it took the keys where nobody sees it");
        rig.browser.place(&rig.content, Some(Frame { x: 0.0, y: 0.0, w: 600.0, h: 700.0 }));
        assert!(focus(rig), "it did not take them in sight");
        rig.browser.place(&rig.content, None);
        assert!(!rig.browser.has_keys());
        assert!(!focus(rig), "it took them out of sight again");
        rig.browser.rests_unseen();
    }

    /// Nothing of a page is kept once it is closed.
    fn let_go(rig: &mut Rig) {
        let server = Server::start(accounts::site);
        let (controller, two) = autoreleasepool(|_| {
            let mut two = of(&Apart::default());
            two.web(&["open", &server.url("/login")], None);
            // SAFETY: a WKWebViewConfiguration, on the main thread.
            let controller: Retained<AnyObject> = unsafe { msg_send_id![&config_of(&two), userContentController] };
            (Weak::from_retained(&controller), two)
        });
        let there = || autoreleasepool(|_| controller.load().is_some());
        assert!(there());
        autoreleasepool(|_| drop(two));
        let since = Instant::now();
        while there() {
            assert!(since.elapsed() < Duration::from_secs(20), "what the page was made with is still there");
            rig.pass();
        }
    }

    /// How long a snapshot takes, and what a wait costs.
    fn costs(rig: &mut Rig) {
        let server = Server::start(|_, _| (String::new(), COMPLEX.into()));
        rig.web(&["open", &server.url("/")], None);
        let file = rig.file("cost.png");
        let file = file.to_str().unwrap();
        for (w, h) in [(600.0, 700.0), (1000.0, 700.0), (1600.0, 1000.0)] {
            rig.size(w, h);
            rig.web(&["wait", "--quiet"], Some(Duration::from_secs(3)));
            rig.snapshots.clear();
            for _ in 0..7 {
                rig.web(&["shot", file], None);
            }
            rig.snapshots.sort();
            let mut share = |act: &mut dyn FnMut(&mut Rig)| {
                let (before, since) = (used(rig), Instant::now());
                act(rig);
                let (after, took) = (used(rig), since.elapsed().as_secs_f64());
                [0, 1].map(|i| format!("{:.1} %", (after[i] - before[i]).as_secs_f64() / took * 100.0)).join(" and ")
            };
            let idle = share(&mut |rig| {
                let since = Instant::now();
                while since.elapsed() < Duration::from_secs(3) {
                    rig.pass();
                }
            });
            // The page has a spinner, so no two snapshots are the same.
            let waits = share(&mut |rig| drop(rig.web(&["wait", "--changed"], Some(Duration::from_secs(5)))));
            println!("  {w}x{h}: a picture as PNG in {:?}; of a core for this program and WebKit's: idle {idle}, waiting {waits}", rig.snapshots[3]);
        }
    }
}
