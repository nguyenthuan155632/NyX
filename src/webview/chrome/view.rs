//! The view a page of Chrome's is seen in: its newest picture, with an outline
//! for a moment around what changed under an agent's hands, and everything the
//! person does there sent on to the page. The thin AppKit side.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use nyx_sight::coords::Rect;
use objc2::encode::{Encode, Encoding};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, msg_send_id, sel};

use super::context::Context;
use super::engine::{SCALE, lock};
use super::keys;
use super::live::{Live, Picture};
use super::tab::{self, Button, Handle, Input, List, Mods, Msg, Progress, Told};
use crate::webpictures::Wait;
use crate::webview::browser::{self, Event, Fetching, Span, State, To};
use crate::webview::pilotover::Over;
use crate::webview::{Frame, ns_text, nsstring};

/// `NSEventModifierFlags`.
const SHIFT: usize = 1 << 17;
const CONTROL: usize = 1 << 18;
const OPTION: usize = 1 << 19;
const COMMAND: usize = 1 << 20;
/// `NSNotFound`.
const NOWHERE: Span = Span { at: isize::MAX as usize, len: 0 };
/// How far a notch of a wheel without fine steps goes.
const NOTCH: f64 = 40.0;
/// The outlines of what changed: how many at once, and for how long.
const MOST_OUTLINES: usize = 8;
const OUTLINE: f64 = 0.9;
/// What a key an input method took is to a page.
const COMPOSES: u32 = 229;
/// `NSWindowOcclusionStateVisible`.
const VISIBLE: usize = 1 << 1;
const OCCLUDED: &str = "NSWindowDidChangeOcclusionStateNotification";
const TEXT: &str = "public.utf8-plain-text";

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Point {
    x: f64,
    y: f64,
}

// SAFETY: laid out as CGPoint, two CGFloats.
unsafe impl Encode for Point {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}

#[repr(transparent)]
#[derive(Clone, Copy)]
struct Color(*mut c_void);

// SAFETY: a CGColorRef.
unsafe impl Encode for Color {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGColor", &[]));
}

#[repr(C)]
struct Queue {
    _of_the_system: [u8; 0],
}

unsafe extern "C" {
    static _dispatch_main_q: Queue;
    fn dispatch_async_f(queue: *const Queue, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: *const c_void;
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGDataProviderCreateWithData(info: *mut c_void, data: *const c_void, size: usize, release: extern "C" fn(*mut c_void, *const c_void, usize)) -> *mut c_void;
    fn CGDataProviderRelease(provider: *mut c_void);
    #[allow(clippy::too_many_arguments)]
    fn CGImageCreate(
        width: usize,
        height: usize,
        bits: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        info: u32,
        provider: *mut c_void,
        decode: *const f64,
        interpolate: bool,
        intent: i32,
    ) -> *mut c_void;
    fn CGImageRelease(image: *mut c_void);
}

/// Has `work` done on the main thread, soon.
pub fn on_main(work: fn()) {
    extern "C" fn run(work: *mut c_void) {
        // SAFETY: the function pointer that was given below.
        let work: fn() = unsafe { std::mem::transmute(work) };
        work();
    }
    // SAFETY: the system's main queue, which is always there; `run` takes back
    // what goes with it.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, work as *mut c_void, run) };
}

/// What an input method made of a key, in order.
enum Typed {
    Text(String, Span),
    Mark(String, Span),
    Command(String),
}

/// What a view on the screen has to do with.
struct Entry {
    pane: u64,
    tx: Sender<Msg>,
    progress: Progress,
    live: Arc<Live>,
    view: *const AnyObject,
    /// The layer with the picture, and those that outline what changed.
    picture: Retained<AnyObject>,
    outlines: Vec<Retained<AnyObject>>,
    next: Cell<usize>,
    /// The picture's size, in its pixels.
    pixels: Cell<(u32, u32)>,
    zoom: Cell<f64>,
    hidden: Cell<bool>,
    /// An agent drives.
    driven: Cell<bool>,
    /// The buttons held down since they went down here: which it was of the
    /// mouse, and what it is to the page. The last is the newest.
    held: RefCell<Vec<(Button, Button)>>,
    /// The keys the page was told are down.
    down: RefCell<Vec<tab::KeyPress>>,
    /// What an input method composes.
    marked: RefCell<String>,
    /// While AppKit makes something of a key.
    typed: RefCell<Option<Vec<Typed>>>,
    /// Where text goes: from the top left.
    caret: Cell<[f64; 4]>,
    /// The name of the NSCursor to show.
    cursor: Cell<Sel>,
    /// The mouse is Pilot's.
    away: Cell<bool>,
    list: RefCell<Option<List>>,
}

thread_local! {
    /// By the address of the view.
    static VIEWS: RefCell<HashMap<usize, Rc<Entry>>> = RefCell::new(HashMap::new());
}

fn entry(view: *const AnyObject) -> Option<Rc<Entry>> {
    VIEWS.with(|v| v.borrow().get(&(view as usize)).cloned())
}

fn of_pane(pane: u64) -> Option<Rc<Entry>> {
    VIEWS.with(|v| v.borrow().values().find(|e| e.pane == pane).cloned())
}

/// The way to the tab of `pane`, for its answers.
pub(super) fn tab_of(pane: u64) -> Option<(Sender<Msg>, Progress)> {
    of_pane(pane).map(|e| (e.tx.clone(), e.progress.clone()))
}

thread_local! {
    static STATES: RefCell<HashMap<u64, Arc<std::sync::Mutex<State>>>> = RefCell::new(HashMap::new());
}

/// The person stays on the page of `pane`: nothing loads any more.
pub(super) fn stays(pane: u64) {
    STATES.with(|s| {
        if let Some(state) = s.borrow().get(&pane) {
            let mut state = lock(state);
            state.loading = false;
            state.leaving = false;
            state.url = state.shown.clone();
        }
    });
}

/// Shows what the tab of `pane` told that is no event.
pub(super) fn shows(pane: u64, told: Told) {
    let Some(e) = of_pane(pane) else {
        return;
    };
    match told {
        Told::Event(_) => {}
        Told::Picture => e.show(),
        Told::Shape(shape) => {
            e.cursor.set(cursor(&shape));
            // SAFETY: on the main thread; `view` lives while it has an entry.
            unsafe {
                if e.under_pointer() && !e.away.get() {
                    e.set_cursor();
                }
            }
        }
        Told::Caret(at) => {
            e.caret.set(at);
            // SAFETY: as above; the input method asks again where it is.
            unsafe {
                let context: Option<Retained<AnyObject>> = msg_send_id![e.view, inputContext];
                if let Some(context) = context {
                    let _: () = msg_send![&context, invalidateCharacterCoordinates];
                }
            }
        }
        Told::List(list) => {
            *e.list.borrow_mut() = Some(list);
            // Not from here: a menu runs the app until it closes, and what
            // comes to the main thread this way would wait for that.
            // SAFETY: as above; the class has this method.
            unsafe {
                let nothing = std::ptr::null::<AnyObject>();
                let _: () = msg_send![e.view, performSelector: sel!(nyxShowList), withObject: nothing, afterDelay: 0.0f64];
            }
        }
        Told::Copied(text) => {
            // SAFETY: AppKit's messages, on the main thread.
            unsafe {
                let board: Retained<AnyObject> = msg_send_id![class!(NSPasteboard), generalPasteboard];
                let _: isize = msg_send![&board, clearContents];
                let _: bool = msg_send![&board, setString: &*nsstring(&text), forType: &*nsstring(TEXT)];
            }
        }
    }
}

/// The NSCursor for what CSS calls `shape`.
fn cursor(shape: &str) -> Sel {
    match shape {
        "pointer" => sel!(pointingHandCursor),
        "text" => sel!(IBeamCursor),
        "vertical-text" => sel!(IBeamCursorForVerticalLayout),
        "crosshair" | "cell" => sel!(crosshairCursor),
        "grab" | "move" | "all-scroll" => sel!(openHandCursor),
        "grabbing" => sel!(closedHandCursor),
        "not-allowed" | "no-drop" => sel!(operationNotAllowedCursor),
        "copy" => sel!(dragCopyCursor),
        "alias" => sel!(dragLinkCursor),
        "col-resize" | "ew-resize" | "e-resize" | "w-resize" => sel!(resizeLeftRightCursor),
        "row-resize" | "ns-resize" | "n-resize" | "s-resize" => sel!(resizeUpDownCursor),
        _ => sel!(arrowCursor),
    }
}

extern "C" fn release_pixels(info: *mut c_void, _data: *const c_void, _size: usize) {
    // SAFETY: the box `image` made, which nothing uses any more.
    let (live, pixels) = *unsafe { Box::from_raw(info.cast::<(Arc<Live>, Vec<u8>)>()) };
    live.give_back(pixels);
}

/// A CGImage of `picture`, which the caller releases. Its pixels go back to
/// `live` once nothing shows them.
unsafe fn image(live: &Arc<Live>, picture: Picture) -> *mut c_void {
    let (w, h) = (picture.width as usize, picture.height as usize);
    if picture.pixels.len() < w * h * 4 {
        return std::ptr::null_mut();
    }
    let kept = Box::new((live.clone(), picture.pixels));
    let (data, size) = (kept.1.as_ptr(), kept.1.len());
    // The first of four bytes that count from the last: blue, green, red.
    const LAYOUT: u32 = 6 | 2 << 12;
    // SAFETY: the bytes stay where they are in the box until the provider lets
    // go of it; CoreGraphics takes a null space for a grey one.
    unsafe {
        let provider = CGDataProviderCreateWithData(Box::into_raw(kept).cast(), data.cast(), size, release_pixels);
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let image = CGImageCreate(w, h, 8, 32, w * 4, space, LAYOUT, provider, std::ptr::null(), false, 0);
        CGColorSpaceRelease(space);
        CGDataProviderRelease(provider);
        image
    }
}

/// Where `part` of a picture is in a view this high, whose points count from
/// the bottom. `point`: how much of a point one pixel is.
fn place_of(part: Rect<u32>, point: f64, height: f64) -> Frame {
    let [x, y, w, h] = [part.x, part.y, part.width, part.height].map(|n| f64::from(n) * point);
    Frame { x, y: height - y - h, w, h }
}

impl Entry {
    fn send(&self, input: Input) {
        let _ = self.tx.send(Msg::Input(input));
    }

    /// Points of the view for a pixel of the picture.
    fn point(&self) -> f64 {
        self.zoom.get() / SCALE
    }

    fn height(&self) -> f64 {
        // SAFETY: on the main thread; the view lives while it has an entry.
        let bounds: Frame = unsafe { msg_send![self.view, bounds] };
        bounds.h
    }

    /// Shows the newest picture, and what changed.
    fn show(&self) {
        let Some(picture) = self.live.take() else { return };
        let (size, changed) = ((picture.width, picture.height), picture.changed.clone());
        // SAFETY: on the main thread, with layers of this view; a CGImage is
        // an object to a layer.
        unsafe {
            let _: () = msg_send![class!(CATransaction), begin];
            let _: () = msg_send![class!(CATransaction), setDisableActions: Bool::YES];
            if size.0 > 0 {
                let image = image(&self.live, picture);
                if !image.is_null() {
                    let _: () = msg_send![&self.picture, setContents: image.cast::<AnyObject>()];
                    CGImageRelease(image);
                    if self.pixels.replace(size) != size {
                        self.lay_out();
                    }
                }
            }
            if self.driven.get() {
                for part in changed.into_iter().take(MOST_OUTLINES) {
                    self.outline(part);
                }
            }
            let _: () = msg_send![class!(CATransaction), commit];
        }
    }

    /// Puts the picture at the top left, as large as it is.
    unsafe fn lay_out(&self) {
        let (width, height) = self.pixels.get();
        let all = Rect { x: 0, y: 0, width, height };
        // SAFETY: as in `show`.
        unsafe {
            let _: () = msg_send![&self.picture, setFrame: place_of(all, self.point(), self.height())];
        }
    }

    unsafe fn outline(&self, part: Rect<u32>) {
        let at = self.next.replace((self.next.get() + 1) % self.outlines.len());
        // SAFETY: as in `show`. The animation ends by itself, and the layer is
        // not seen then.
        unsafe {
            let layer = &self.outlines[at];
            let _: () = msg_send![layer, setFrame: place_of(part, self.point(), self.height())];
            let fades: Retained<AnyObject> = msg_send_id![class!(CABasicAnimation), animationWithKeyPath: &*nsstring("opacity")];
            let from: Retained<AnyObject> = msg_send_id![class!(NSNumber), numberWithDouble: 0.9f64];
            let to: Retained<AnyObject> = msg_send_id![class!(NSNumber), numberWithDouble: 0.0f64];
            let _: () = msg_send![&fades, setFromValue: &*from];
            let _: () = msg_send![&fades, setToValue: &*to];
            let _: () = msg_send![&fades, setDuration: OUTLINE];
            let _: () = msg_send![layer, addAnimation: &*fades, forKey: &*nsstring("nyx")];
        }
    }

    /// Whether the picture is wanted: the view shows, in a window that is not
    /// all covered.
    fn see(&self) {
        // SAFETY: on the main thread; a window answers this from 10.9.
        let seen = !self.hidden.get()
            && unsafe {
                let window: Option<Retained<AnyObject>> = msg_send_id![self.view, window];
                window.is_some_and(|w| {
                    let state: usize = msg_send![&w, occlusionState];
                    state & VISIBLE != 0
                })
            };
        self.live.visible(seen);
    }

    unsafe fn under_pointer(&self) -> bool {
        // SAFETY: on the main thread.
        unsafe {
            let window: Option<Retained<AnyObject>> = msg_send_id![self.view, window];
            let Some(window) = window else { return false };
            let at: Point = msg_send![&window, mouseLocationOutsideOfEventStream];
            let at: Point = msg_send![self.view, convertPoint: at, fromView: std::ptr::null::<AnyObject>()];
            let bounds: Frame = msg_send![self.view, bounds];
            !self.hidden.get() && at.x >= 0.0 && at.y >= 0.0 && at.x < bounds.w && at.y < bounds.h
        }
    }

    unsafe fn set_cursor(&self) {
        // SAFETY: each of `cursor`'s names is a class method of NSCursor.
        unsafe {
            let shape: *mut AnyObject = msg_send![class!(NSCursor), performSelector: self.cursor.get()];
            if !shape.is_null() {
                let _: () = msg_send![shape, set];
            }
        }
    }

    /// Sends what the input method made of a key, or by itself.
    fn compose(&self, typed: Vec<Typed>) {
        for step in typed {
            match step {
                Typed::Text(text, replaces) => {
                    let composed = !std::mem::take(&mut *self.marked.borrow_mut()).is_empty();
                    // What it takes the place of is before the caret.
                    if !composed && replaces.at != NOWHERE.at {
                        for _ in 0..replaces.len.min(64) {
                            self.edit("deleteBackward");
                        }
                    }
                    self.send(Input::Text(text));
                }
                Typed::Mark(text, on) => {
                    let all = text.encode_utf16().count();
                    let from = on.at.min(all);
                    self.marked.borrow_mut().clone_from(&text);
                    self.send(Input::Compose { text, from, to: from.saturating_add(on.len).min(all) });
                }
                Typed::Command(name) => self.edit(&name),
            }
        }
    }

    /// Has the page do an editing command, with no key.
    fn edit(&self, command: &str) {
        self.send(Input::Key(tab::KeyPress { key: "Unidentified".into(), commands: vec![command.into()], ..Default::default() }));
    }

    /// The button the page takes for held.
    fn held(&self) -> Button {
        self.held.borrow().last().map_or(Button::None, |(_, button)| *button)
    }

    /// Lets go of every button, at `x` and `y`: nobody will tell when they go
    /// up.
    fn lets_go(&self, x: f64, y: f64) {
        for (_, button) in self.held.take() {
            self.send(Input::Release { x, y, button, clicks: 1, mods: Mods::default() });
        }
    }

    fn key_goes_down(&self, key: tab::KeyPress) {
        let mut down = self.down.borrow_mut();
        down.retain(|k| k.code != key.code);
        down.push(key.clone());
        self.send(Input::Key(key));
    }

    /// Only for a key the page knows is down.
    fn key_goes_up(&self, key: tab::KeyPress) {
        let known = self.down.borrow().iter().any(|k| k.code == key.code);
        if known {
            self.down.borrow_mut().retain(|k| k.code != key.code);
            self.send(Input::KeyUp(key));
        }
    }

    /// The same for all that `which` picks.
    fn keys_go_up(&self, which: impl Fn(&tab::KeyPress) -> bool) {
        for key in self.down.borrow_mut().extract_if(.., |k| which(k)) {
            self.send(Input::KeyUp(tab::KeyPress { mods: Mods::default(), repeat: false, ..key }));
        }
    }

    /// Ends what is composed, as it is.
    fn commit(&self) {
        let marked = std::mem::take(&mut *self.marked.borrow_mut());
        if !marked.is_empty() {
            self.send(Input::Text(marked));
        }
    }
}

/// A page of Chrome's and its view.
pub struct Chrome {
    pane: u64,
    view: Retained<AnyObject>,
    tab: Handle,
    entry: Rc<Entry>,
    frame: Cell<Option<Frame>>,
}

impl Chrome {
    /// A view for pane `pane`, hidden, in the window with this `content` view.
    /// Chrome starts with the first page that loads. Its cookies and logins are
    /// in `context`, or in the profile when there is none.
    pub fn new(content: &AnyObject, pane: u64, context: Option<Arc<Context>>) -> Option<Chrome> {
        let tab = tab::start(super::engine().clone(), context, pane, move |told| super::tell(pane, told)).inspect_err(|e| eprintln!("nyx: no page of Chrome: {e}")).ok()?;
        let view = Chrome::view_of(content, pane, &tab)?;
        let entry = entry(&*view)?;
        Some(Chrome { pane, view, tab, entry, frame: Cell::new(None) })
    }

    /// The view that `tab` is seen in.
    pub(super) fn view_of(content: &AnyObject, pane: u64, tab: &Handle) -> Option<Retained<AnyObject>> {
        // SAFETY: on the main thread; AppKit's and CoreAnimation's own
        // messages, with the argument types they declare. The layers are the
        // view's own (it hosts them), and count from the bottom, as it does.
        unsafe {
            let zero = Frame::default();
            let view: Option<Retained<AnyObject>> = msg_send_id![msg_send_id![view_class()?, alloc], initWithFrame: zero];
            let view = view?;
            let layer = || -> Retained<AnyObject> { msg_send_id![class!(CALayer), layer] };
            // A CGColor lives as long as the NSColor it is of: that is kept
            // until the layers have theirs.
            let color = |r: f64, g: f64, b: f64| -> Retained<AnyObject> {
                msg_send_id![class!(NSColor), colorWithSRGBRed: r, green: g, blue: b, alpha: 1.0f64]
            };
            let (white, orange) = (color(1.0, 1.0, 1.0), color(1.0, 0.55, 0.0));
            let of = |color: &Retained<AnyObject>| -> Color { msg_send![color, CGColor] };
            let (root, picture) = (layer(), layer());
            let _: () = msg_send![&root, setMasksToBounds: Bool::YES];
            let _: () = msg_send![&root, setBackgroundColor: of(&white)];
            let _: () = msg_send![&root, addSublayer: &*picture];
            let outlines: Vec<_> = (0..MOST_OUTLINES).map(|_| layer()).collect();
            for outline in &outlines {
                let _: () = msg_send![outline, setBorderWidth: 2.0f64];
                let _: () = msg_send![outline, setBorderColor: of(&orange)];
                let _: () = msg_send![outline, setCornerRadius: 3.0f64];
                let _: () = msg_send![outline, setOpacity: 0.0f32];
                let _: () = msg_send![&root, addSublayer: &**outline];
            }
            let _: () = msg_send![&view, setLayer: &*root];
            let _: () = msg_send![&view, setWantsLayer: Bool::YES];
            let _: () = msg_send![&view, setHidden: Bool::YES];
            let entry = Rc::new(Entry {
                pane,
                tx: tab.tx.clone(),
                progress: tab.progress.clone(),
                live: tab.live.clone(),
                view: Retained::as_ptr(&view),
                picture,
                outlines,
                next: Cell::new(0),
                pixels: Cell::new((0, 0)),
                zoom: Cell::new(1.0),
                hidden: Cell::new(true),
                driven: Cell::new(false),
                held: RefCell::default(),
                down: RefCell::default(),
                marked: RefCell::default(),
                typed: RefCell::new(None),
                caret: Cell::new([0.0; 4]),
                cursor: Cell::new(sel!(arrowCursor)),
                away: Cell::new(false),
                list: RefCell::new(None),
            });
            VIEWS.with(|v| v.borrow_mut().insert(entry.view as usize, entry.clone()));
            STATES.with(|s| s.borrow_mut().insert(pane, tab.state.clone()));
            // Where the pointer is, wherever the view goes.
            const TRACKS: usize = 0x01 | 0x02 | 0x04 | 0x40 | 0x200;
            let area: Retained<AnyObject> = msg_send_id![
                msg_send_id![class!(NSTrackingArea), alloc],
                initWithRect: zero,
                options: TRACKS,
                owner: &*view,
                userInfo: std::ptr::null::<AnyObject>()
            ];
            let _: () = msg_send![&view, addTrackingArea: &*area];
            let ours: Option<Retained<AnyObject>> = msg_send_id![content, superview];
            if let Some(ours) = ours {
                let _: () = msg_send![&ours, addSubview: &*view, positioned: 1isize, relativeTo: content];
            }
            Some(view)
        }
    }

    fn send(&self, msg: Msg) {
        let _ = self.tab.tx.send(msg);
    }

    /// Puts the page where `frame` says, or hides it (see `Browser::place`).
    pub fn place(&self, content: &AnyObject, frame: Option<Frame>) {
        // SAFETY: on the main thread; AppKit's view messages.
        unsafe {
            if browser::place_view(&self.view, content, frame, &self.frame, &self.entry.hidden) {
                self.give_keys(content);
                let _: () = msg_send![&self.view, setHidden: Bool::YES];
            }
            let _: () = msg_send![class!(CATransaction), begin];
            let _: () = msg_send![class!(CATransaction), setDisableActions: Bool::YES];
            self.entry.lay_out();
            let _: () = msg_send![class!(CATransaction), commit];
        }
        if let Some(frame) = frame.filter(|f| f.w >= 1.0 && f.h >= 1.0) {
            self.send(Msg::Size { width: frame.w, height: frame.h });
        }
        self.entry.see();
    }

    pub fn size(&self) -> (f64, f64) {
        // SAFETY: on the main thread; `view` is a live NSView.
        let at: Frame = unsafe { msg_send![&self.view, frame] };
        (at.w, at.h)
    }

    pub fn visible(&self) -> bool {
        !self.entry.hidden.get()
    }

    /// Whether an agent drives: what changes is outlined then.
    pub fn driven(&self, on: bool) {
        if self.entry.driven.replace(on) != on {
            self.tab.live.marks(on);
        }
    }

    pub fn load(&self, url: &str) {
        self.send(Msg::Load { url: url.into(), made: false });
    }

    pub fn load_made(&self, url: &str) {
        self.send(Msg::Load { url: url.into(), made: true });
    }

    pub fn back(&self) {
        self.send(Msg::Back);
    }

    pub fn forward(&self) {
        self.send(Msg::Forward);
    }

    pub fn reload(&self) {
        self.send(Msg::Reload);
    }

    pub fn stop(&self) {
        self.send(Msg::Stop);
    }

    pub fn state(&self) -> State {
        lock(&self.tab.state).clone()
    }

    pub fn fetching(&self) -> Fetching {
        lock(&self.tab.state).fetching.clone()
    }

    pub fn rests(&self) -> bool {
        super::stayed(self.pane)
    }

    pub fn eval(&self, tag: u64, script: &str, gesture: bool) {
        self.send(Msg::Eval { tag, script: script.into(), gesture });
    }

    pub fn shot(&self, tag: u64) {
        self.send(Msg::Shot { tag });
    }

    /// See `Browser::watch`: here the frames that come anyway tell.
    pub fn watch(&self, tag: u64, wait: Wait) {
        self.tab.live.watch(Some((tag, wait)));
    }

    pub fn unwatch(&self) {
        self.tab.live.watch(None);
    }

    /// See `View::halt`.
    pub fn halt(&self) {
        self.send(Msg::Halt);
    }

    /// Makes the page take the keys (see `Browser::take_keys`).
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
        browser::keys_move();
    }

    pub fn give_keys(&self, content: &AnyObject) {
        if self.has_keys() {
            browser::release_keys(content);
        }
    }

    pub fn has_keys(&self) -> bool {
        browser::holds_keys(&self.view)
    }

    pub fn set_zoom(&self, zoom: f64) {
        self.entry.zoom.set(zoom);
        self.send(Msg::Zoom(zoom));
    }

    pub fn host(&self) -> Option<String> {
        browser::host_of(&lock(&self.tab.state).shown)
    }

    pub fn find(&self, text: &str, forward: bool) {
        self.send(Msg::Find { text: text.into(), forward });
    }

    pub fn find_clear(&self) {
        self.send(Msg::FindClear);
    }

    pub fn is_dead(&self) -> bool {
        *lock(&self.tab.dead)
    }

    pub fn source(&self, tag: u64) {
        self.send(Msg::Source { tag });
    }

    pub fn rules(&self, on: bool) {
        self.send(Msg::Ads(on));
    }

    pub fn pilot_over(&self) -> Option<Over> {
        Over::new(&self.view, self.pane)
    }

    /// See `View::mouse_away`.
    pub fn mouse_away(&self, on: bool) {
        mouse_away(&self.view, on);
    }
}

pub(super) fn mouse_away(view: &AnyObject, on: bool) {
    if let Some(e) = entry(view) {
        e.away.set(on);
    }
}

impl Drop for Chrome {
    fn drop(&mut self) {
        // SAFETY: on the main thread. What AppKit still wants of the view it
        // must not get any more: it has no entry then.
        unsafe {
            let window: Option<Retained<AnyObject>> = msg_send_id![&self.view, window];
            if let Some(content) = window.and_then(|w| -> Option<Retained<AnyObject>> { msg_send_id![&w, contentView] }) {
                self.give_keys(&content);
            }
            VIEWS.with(|v| v.borrow_mut().remove(&(self.entry.view as usize)));
            STATES.with(|s| s.borrow_mut().remove(&self.pane));
            super::forget(self.pane);
            let center: Retained<AnyObject> = msg_send_id![class!(NSNotificationCenter), defaultCenter];
            let _: () = msg_send![&center, removeObserver: &*self.view];
            let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget: &*self.view];
            let _: () = msg_send![&self.view, removeFromSuperview];
        }
    }
}

// The view's class ----------------------------------------------------------

fn mods_of(flags: usize) -> Mods {
    Mods { option: flags & OPTION != 0, ctrl: flags & CONTROL != 0, cmd: flags & COMMAND != 0, shift: flags & SHIFT != 0 }
}

/// Where the pointer of a mouse event is, from the top left, and what is held
/// with it.
unsafe fn pointer(this: &AnyObject, event: *mut AnyObject) -> (f64, f64, Mods) {
    // SAFETY: the caller passes the NSEvent AppKit gave it.
    unsafe {
        let at: Point = msg_send![event, locationInWindow];
        let at: Point = msg_send![this, convertPoint: at, fromView: std::ptr::null::<AnyObject>()];
        let bounds: Frame = msg_send![this, bounds];
        let flags: usize = msg_send![event, modifierFlags];
        (at.x, bounds.h - at.y, mods_of(flags))
    }
}

unsafe fn goes_down(this: &AnyObject, event: *mut AnyObject, button: Button) {
    let Some(e) = entry(this) else { return };
    browser::push(Event::Clicked(e.pane));
    // SAFETY: as the caller of `pointer`; a mouse event counts its clicks.
    unsafe {
        let (x, y, mods) = pointer(this, event);
        // The click ends what is composed, where it is.
        if !e.marked.borrow().is_empty() {
            e.commit();
            let context: Option<Retained<AnyObject>> = msg_send_id![this, inputContext];
            if let Some(context) = context {
                let _: () = msg_send![&context, discardMarkedText];
            }
        }
        // As everywhere on the Mac, a click with ⌃ is one of the right button.
        let sent = if button == Button::Left && mods.ctrl { Button::Right } else { button };
        let clicks: isize = msg_send![event, clickCount];
        e.send(Input::Move { x, y, held: e.held(), mods });
        e.held.borrow_mut().retain(|(of, _)| *of != button);
        e.held.borrow_mut().push((button, sent));
        let button = sent;
        e.send(Input::Press { x, y, button, clicks: clicks.clamp(1, 3) as u32, mods });
    }
}

unsafe fn goes_up(this: &AnyObject, event: *mut AnyObject, button: Button) {
    let Some(e) = entry(this) else { return };
    let at = e.held.borrow().iter().position(|(of, _)| *of == button);
    let Some(at) = at else { return };
    let (_, button) = e.held.borrow_mut().remove(at);
    // SAFETY: as in `goes_down`.
    unsafe {
        let (x, y, mods) = pointer(this, event);
        let clicks: isize = msg_send![event, clickCount];
        e.send(Input::Release { x, y, button, clicks: clicks.clamp(1, 3) as u32, mods });
    }
}

extern "C" fn mouse_down(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // SAFETY: `event` is the NSEvent AppKit passes, here and below.
    unsafe { goes_down(this, event, Button::Left) }
}

extern "C" fn right_mouse_down(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // SAFETY: as in `mouse_down`.
    unsafe { goes_down(this, event, Button::Right) }
}

extern "C" fn other_mouse_down(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // SAFETY: as in `mouse_down`.
    unsafe {
        let number: isize = msg_send![event, buttonNumber];
        if number == 2 {
            goes_down(this, event, Button::Middle);
        }
    }
}

extern "C" fn mouse_up(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // SAFETY: as in `mouse_down`.
    unsafe { goes_up(this, event, Button::Left) }
}

extern "C" fn right_mouse_up(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // SAFETY: as in `mouse_down`.
    unsafe { goes_up(this, event, Button::Right) }
}

extern "C" fn other_mouse_up(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // SAFETY: as in `mouse_down`.
    unsafe {
        let number: isize = msg_send![event, buttonNumber];
        if number == 2 {
            goes_up(this, event, Button::Middle);
        }
    }
}

extern "C" fn mouse_moved(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // One that began in the page goes on there.
    let Some(e) = entry(this).filter(|e| !e.away.get() || e.held() != Button::None) else { return };
    // SAFETY: as in `mouse_down`.
    unsafe {
        let (x, y, mods) = pointer(this, event);
        e.send(Input::Move { x, y, held: e.held(), mods });
    }
}

extern "C" fn mouse_exited(this: &AnyObject, _sel: Sel, _event: *mut AnyObject) {
    let Some(e) = entry(this) else { return };
    if e.held() == Button::None && !e.away.get() {
        e.send(Input::Move { x: -1.0, y: -1.0, held: Button::None, mods: Mods::default() });
    }
}

extern "C" fn cursor_update(this: &AnyObject, _sel: Sel, _event: *mut AnyObject) {
    if let Some(e) = entry(this).filter(|e| !e.away.get()) {
        // SAFETY: on the main thread.
        unsafe { e.set_cursor() }
    }
}

extern "C" fn scroll_wheel(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    let Some(e) = entry(this) else { return };
    // SAFETY: as in `mouse_down`.
    unsafe {
        let (x, y, mods) = pointer(this, event);
        let (dx, dy): (f64, f64) = (msg_send![event, scrollingDeltaX], msg_send![event, scrollingDeltaY]);
        let fine: bool = msg_send![event, hasPreciseScrollingDeltas];
        let step = if fine { 1.0 } else { NOTCH };
        if dx != 0.0 || dy != 0.0 {
            e.send(Input::Wheel { x, y, dx: dx * step, dy: dy * step, mods });
        }
    }
}

extern "C" fn yes(_this: &AnyObject, _sel: Sel) -> Bool {
    Bool::YES
}

/// The characters of a key event; `all`: with what ⌥ makes of them.
unsafe fn chars_of(event: *mut AnyObject, all: bool) -> String {
    // SAFETY: the caller passes a key event.
    unsafe {
        let chars: Option<Retained<AnyObject>> =
            if all { msg_send_id![event, characters] } else { msg_send_id![event, charactersIgnoringModifiers] };
        chars.and_then(|c| ns_text(&c)).unwrap_or_default()
    }
}

/// The key of a key event, with nothing typed.
unsafe fn key_of(event: *mut AnyObject) -> tab::KeyPress {
    // SAFETY: as the caller of `chars_of`.
    unsafe {
        let (code, flags): (u16, usize) = (msg_send![event, keyCode], msg_send![event, modifierFlags]);
        let mods = mods_of(flags);
        let repeat: bool = msg_send![event, isARepeat];
        keys::key(code, &chars_of(event, mods.option && !mods.cmd && !mods.ctrl), mods, repeat)
    }
}

/// What to send of a key, and what the input method made of it beside that.
fn typing(mut key: tab::KeyPress, composed: bool, typed: Vec<Typed>) -> (tab::KeyPress, Vec<Typed>) {
    let plain = match &typed[..] {
        [Typed::Text(text, replaces)] => text.chars().count() == 1 && replaces.at == NOWHERE.at,
        steps => steps.iter().all(|s| matches!(s, Typed::Command(_))),
    };
    if composed || !plain {
        // The key is the input method's: a page hears only that there was one.
        key = tab::KeyPress { key: "Process".into(), number: COMPOSES, text: String::new(), commands: Vec::new(), ..key };
        return (key, typed);
    }
    for step in typed {
        match step {
            Typed::Text(text, _) => key.text = text,
            Typed::Command(selector) => key.commands.push(selector),
            Typed::Mark(..) => {}
        }
    }
    if key.key == "Enter" && !key.mods.cmd && !key.mods.ctrl {
        key.text = "\r".into();
    }
    (key, Vec::new())
}

extern "C" fn key_down(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    let Some(e) = entry(this) else { return };
    // SAFETY: `event` is the key event AppKit passes.
    unsafe {
        let Some(press) = browser::press(event) else { return };
        let composed = !e.marked.borrow().is_empty();
        match browser::goes_to(e.pane, &press, browser::leaves_composition(composed, press.cmd)) {
            To::Nyx => return browser::hand_over(this, event),
            To::Nobody => return,
            To::Page { first } => {
                if first && !press.repeat && browser::PRESSES.contains(&press.code) {
                    browser::push(Event::Pressed(e.pane));
                }
            }
        }
        *e.typed.borrow_mut() = Some(Vec::new());
        let events: Retained<AnyObject> = msg_send_id![class!(NSArray), arrayWithObject: event];
        let _: () = msg_send![this, interpretKeyEvents: &*events];
        let typed = e.typed.borrow_mut().take().unwrap_or_default();
        let (key, rest) = typing(key_of(event), composed, typed);
        e.key_goes_down(key);
        e.compose(rest);
    }
}

extern "C" fn key_up(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    if let Some(e) = entry(this) {
        // SAFETY: as in `key_down`.
        e.key_goes_up(unsafe { key_of(event) });
    }
}

/// A shortcut goes to NyX when it is one of its own, then to the app's menu,
/// then to the page.
extern "C" fn key_equivalent(this: &AnyObject, _sel: Sel, event: *mut AnyObject) -> Bool {
    let Some(e) = entry(this).filter(|_| browser::holds_keys(this)) else {
        return Bool::NO;
    };
    // SAFETY: as in `key_down`.
    unsafe {
        let Some(press) = browser::press(event).filter(|p| p.cmd) else {
            return Bool::NO;
        };
        match browser::goes_to(e.pane, &press, true) {
            To::Nyx => {
                browser::hand_over(this, event);
                return Bool::YES;
            }
            To::Nobody => return Bool::YES,
            To::Page { .. } => {}
        }
        // The arrows and the like come again as keys, and edit then.
        if press.chars.chars().any(|c| c.is_control() || matches!(c, '\u{f700}'..='\u{f8ff}')) {
            return Bool::NO;
        }
        let app: Retained<AnyObject> = msg_send_id![class!(NSApplication), sharedApplication];
        let menu: Option<Retained<AnyObject>> = msg_send_id![&app, mainMenu];
        if menu.is_some_and(|menu| msg_send![&menu, performKeyEquivalent: event]) {
            return Bool::YES;
        }
        let mut key = key_of(event);
        let action = browser::edit_action(&press.chars, press.cmd, press.shift, press.option, press.ctrl);
        // The page edits by itself, unless it is about the clipboard.
        let own = action.filter(|a| matches!(*a, "selectAll:" | "undo:" | "redo:"));
        key.commands.extend(own.and_then(keys::command));
        e.send(Input::Key(key.clone()));
        match action {
            Some("copy:") => copy(this, sel!(copy:), std::ptr::null_mut()),
            Some("cut:") => cut(this, sel!(cut:), std::ptr::null_mut()),
            Some("paste:") => paste(this, sel!(paste:), std::ptr::null_mut()),
            _ => {}
        }
        // AppKit does not tell when it goes up.
        e.send(Input::KeyUp(key));
        Bool::YES
    }
}

extern "C" fn flags_changed(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // SAFETY: as in `key_down`; every NSView answers `flagsChanged:`.
    unsafe {
        if let Some(content) = browser::content_of(this) {
            let _: () = msg_send![&content, flagsChanged: event];
        }
        let Some(e) = entry(this) else { return };
        let (code, flags): (u16, usize) = (msg_send![event, keyCode], msg_send![event, modifierFlags]);
        let mods = mods_of(flags);
        if let Some(down) = keys::modifier(code, mods) {
            let key = keys::key(code, "", mods, false);
            if down {
                return e.key_goes_down(key);
            }
            e.key_goes_up(key);
            // AppKit does not tell of keys that go up while ⌘ is down.
            if !mods.cmd {
                e.keys_go_up(|k| k.mods.cmd);
            }
        }
    }
}

extern "C" fn resign_keys(this: &AnyObject, _sel: Sel) -> Bool {
    if let Some(e) = entry(this) {
        e.commit();
        e.keys_go_up(|_| true);
    }
    Bool::YES
}

extern "C" fn copy(this: &AnyObject, _sel: Sel, _from: *mut AnyObject) {
    if let Some(e) = entry(this) {
        let _ = e.tx.send(Msg::Copy { cut: false });
    }
}

extern "C" fn cut(this: &AnyObject, _sel: Sel, _from: *mut AnyObject) {
    if let Some(e) = entry(this) {
        let _ = e.tx.send(Msg::Copy { cut: true });
    }
}

extern "C" fn paste(this: &AnyObject, _sel: Sel, _from: *mut AnyObject) {
    let Some(e) = entry(this) else { return };
    // SAFETY: AppKit's messages, on the main thread.
    let text = unsafe {
        let board: Retained<AnyObject> = msg_send_id![class!(NSPasteboard), generalPasteboard];
        let text: Option<Retained<AnyObject>> = msg_send_id![&board, stringForType: &*nsstring(TEXT)];
        text.and_then(|t| ns_text(&t))
    };
    if let Some(text) = text.filter(|t| !t.is_empty()) {
        let _ = e.tx.send(Msg::Paste(text));
    }
}

extern "C" fn select_all(this: &AnyObject, _sel: Sel, _from: *mut AnyObject) {
    if let Some(e) = entry(this) {
        e.edit("selectAll");
    }
}

extern "C" fn undo(this: &AnyObject, _sel: Sel, _from: *mut AnyObject) {
    if let Some(e) = entry(this) {
        e.edit("undo");
    }
}

extern "C" fn redo(this: &AnyObject, _sel: Sel, _from: *mut AnyObject) {
    if let Some(e) = entry(this) {
        e.edit("redo");
    }
}

// What an input method asks and says (NSTextInputClient).

/// The text of an NSString or an NSAttributedString.
unsafe fn text_of(text: *mut AnyObject) -> String {
    // SAFETY: the caller passes one of the two, or nil.
    unsafe {
        let Some(object) = text.as_ref() else { return String::new() };
        if let Some(text) = ns_text(object) {
            return text;
        }
        let plain: Option<Retained<AnyObject>> = msg_send_id![object, string];
        plain.and_then(|t| ns_text(&t)).unwrap_or_default()
    }
}

fn types(this: &AnyObject, step: Typed) {
    let Some(e) = entry(this) else { return };
    if let Some(typed) = &mut *e.typed.borrow_mut() {
        // The key it comes of is sent before it.
        match &step {
            Typed::Mark(text, _) => e.marked.borrow_mut().clone_from(text),
            Typed::Text(..) => e.marked.borrow_mut().clear(),
            Typed::Command(_) => {}
        }
        typed.push(step);
        return;
    }
    e.compose(vec![step]);
}

extern "C" fn insert_text(this: &AnyObject, _sel: Sel, text: *mut AnyObject, replaces: Span) {
    // SAFETY: AppKit passes an NSString or an NSAttributedString.
    types(this, Typed::Text(unsafe { text_of(text) }, replaces));
}

extern "C" fn set_marked_text(this: &AnyObject, _sel: Sel, text: *mut AnyObject, on: Span, _replaces: Span) {
    // SAFETY: as in `insert_text`.
    types(this, Typed::Mark(unsafe { text_of(text) }, on));
}

extern "C" fn unmark_text(this: &AnyObject, _sel: Sel) {
    let Some(e) = entry(this) else { return };
    let marked = e.marked.borrow().clone();
    if !marked.is_empty() {
        types(this, Typed::Text(marked, NOWHERE));
    }
}

extern "C" fn do_command(this: &AnyObject, _sel: Sel, command: Sel) {
    if let Some(name) = keys::command(command.name()) {
        types(this, Typed::Command(name));
    }
}

extern "C" fn has_marked_text(this: &AnyObject, _sel: Sel) -> Bool {
    Bool::new(entry(this).is_some_and(|e| !e.marked.borrow().is_empty()))
}

extern "C" fn marked_range(this: &AnyObject, _sel: Sel) -> Span {
    match entry(this).map_or(0, |e| e.marked.borrow().encode_utf16().count()) {
        0 => NOWHERE,
        len => Span { at: 0, len },
    }
}

/// The page's text is not known here, so neither is a place in it.
extern "C" fn selected_range(this: &AnyObject, _sel: Sel) -> Span {
    Span { at: entry(this).map_or(0, |e| e.marked.borrow().encode_utf16().count()), len: 0 }
}

extern "C" fn substring(_this: &AnyObject, _sel: Sel, _range: Span, _actual: *mut Span) -> *mut AnyObject {
    std::ptr::null_mut()
}

extern "C" fn attributes(_this: &AnyObject, _sel: Sel) -> *mut AnyObject {
    // SAFETY: an empty array, let go by AppKit's pool.
    unsafe {
        let none: Retained<AnyObject> = msg_send_id![class!(NSArray), array];
        Retained::autorelease_ptr(none)
    }
}

extern "C" fn first_rect(this: &AnyObject, _sel: Sel, _range: Span, _actual: *mut Span) -> Frame {
    let Some(e) = entry(this) else { return Frame::default() };
    let [x, y, w, h] = e.caret.get();
    let at = Frame { x, y: e.height() - y - h, w, h };
    // SAFETY: on the main thread; both answer an NSRect.
    unsafe {
        let window: Option<Retained<AnyObject>> = msg_send_id![this, window];
        let Some(window) = window else { return at };
        let at: Frame = msg_send![this, convertRect: at, toView: std::ptr::null::<AnyObject>()];
        msg_send![&window, convertRectToScreen: at]
    }
}

extern "C" fn index_at(_this: &AnyObject, _sel: Sel, _point: Point) -> usize {
    NOWHERE.at
}

// A list to choose from

extern "C" fn show_list(this: &AnyObject, _sel: Sel) {
    let Some(e) = entry(this) else { return };
    let Some(list) = e.list.borrow_mut().take() else { return };
    // The menu takes the mouse: the view does not hear of the button that
    // opened it any more.
    e.lets_go(list.at[0], list.at[1]);
    if e.hidden.get() {
        return;
    }
    // SAFETY: AppKit's messages, on the main thread; the menu holds its items,
    // and the view stays for as long as it is up.
    unsafe {
        let this = Retained::retain((this as *const AnyObject).cast_mut());
        let Some(this) = this else { return };
        let menu: Retained<AnyObject> = msg_send_id![class!(NSMenu), new];
        let _: () = msg_send![&menu, setAutoenablesItems: Bool::NO];
        let (mut group, mut chosen) = (String::new(), None);
        let none = nsstring("");
        let add = |name: &str, action: Option<Sel>, tag: isize, on: bool| -> Retained<AnyObject> {
            let item: Retained<AnyObject> =
                msg_send_id![msg_send_id![class!(NSMenuItem), alloc], initWithTitle: &*nsstring(name), action: action, keyEquivalent: &*none];
            let _: () = msg_send![&item, setTarget: &*this];
            let _: () = msg_send![&item, setTag: tag];
            let _: () = msg_send![&item, setEnabled: Bool::new(on)];
            let _: () = msg_send![&menu, addItem: &*item];
            item
        };
        for (at, row) in list.rows.iter().enumerate() {
            if row.group != group {
                group.clone_from(&row.group);
                add(&group, None, -1, false);
            }
            let item = add(&row.name, Some(sel!(nyxChose:)), at as isize, !row.off);
            if at as i64 == list.on {
                let _: () = msg_send![&item, setState: 1isize];
                chosen = Some(item);
            }
        }
        let at = Point { x: list.at[0], y: e.height() - list.at[1] };
        let first = chosen.as_ref().map_or(std::ptr::null(), Retained::as_ptr);
        let _: bool = msg_send![&menu, popUpMenuPositioningItem: first, atLocation: at, inView: &*this];
    }
}

extern "C" fn chose(this: &AnyObject, _sel: Sel, item: *mut AnyObject) {
    if let Some(e) = entry(this) {
        // SAFETY: the menu item that was chosen.
        let row: isize = unsafe { msg_send![item, tag] };
        let _ = e.tx.send(Msg::Choose(row as i64));
    }
}

// The window

extern "C" fn moved_to_window(this: &AnyObject, _sel: Sel) {
    let Some(e) = entry(this) else { return };
    // SAFETY: on the main thread; a view may watch its window.
    unsafe {
        let center: Retained<AnyObject> = msg_send_id![class!(NSNotificationCenter), defaultCenter];
        let name = nsstring(OCCLUDED);
        let _: () = msg_send![&center, removeObserver: this, name: &*name, object: std::ptr::null::<AnyObject>()];
        let window: Option<Retained<AnyObject>> = msg_send_id![this, window];
        if let Some(window) = window {
            let _: () = msg_send![&center, addObserver: this, selector: sel!(nyxSeen:), name: &*name, object: &*window];
        }
    }
    e.see();
}

extern "C" fn seen(this: &AnyObject, _sel: Sel, _note: *mut AnyObject) {
    if let Some(e) = entry(this) {
        e.see();
    }
}

fn view_class() -> Option<&'static AnyClass> {
    if let Some(made) = AnyClass::get("NyXChromeView") {
        return Some(made);
    }
    let mut builder = ClassBuilder::new("NyXChromeView", AnyClass::get("NSView")?)?;
    if let Some(protocol) = AnyProtocol::get("NSTextInputClient") {
        builder.add_protocol(protocol);
    }
    // SAFETY: each function has the signature its selector has in AppKit.
    unsafe {
        builder.add_method(sel!(mouseDown:), mouse_down as extern "C" fn(_, _, _));
        builder.add_method(sel!(rightMouseDown:), right_mouse_down as extern "C" fn(_, _, _));
        builder.add_method(sel!(otherMouseDown:), other_mouse_down as extern "C" fn(_, _, _));
        builder.add_method(sel!(mouseUp:), mouse_up as extern "C" fn(_, _, _));
        builder.add_method(sel!(rightMouseUp:), right_mouse_up as extern "C" fn(_, _, _));
        builder.add_method(sel!(otherMouseUp:), other_mouse_up as extern "C" fn(_, _, _));
        builder.add_method(sel!(mouseMoved:), mouse_moved as extern "C" fn(_, _, _));
        builder.add_method(sel!(mouseDragged:), mouse_moved as extern "C" fn(_, _, _));
        builder.add_method(sel!(rightMouseDragged:), mouse_moved as extern "C" fn(_, _, _));
        builder.add_method(sel!(otherMouseDragged:), mouse_moved as extern "C" fn(_, _, _));
        builder.add_method(sel!(mouseExited:), mouse_exited as extern "C" fn(_, _, _));
        builder.add_method(sel!(cursorUpdate:), cursor_update as extern "C" fn(_, _, _));
        builder.add_method(sel!(scrollWheel:), scroll_wheel as extern "C" fn(_, _, _));
        builder.add_method(sel!(acceptsFirstResponder), yes as extern "C" fn(_, _) -> _);
        builder.add_method(sel!(isOpaque), yes as extern "C" fn(_, _) -> _);
        builder.add_method(sel!(resignFirstResponder), resign_keys as extern "C" fn(_, _) -> _);
        builder.add_method(sel!(performKeyEquivalent:), key_equivalent as extern "C" fn(_, _, _) -> _);
        builder.add_method(sel!(keyDown:), key_down as extern "C" fn(_, _, _));
        builder.add_method(sel!(keyUp:), key_up as extern "C" fn(_, _, _));
        builder.add_method(sel!(flagsChanged:), flags_changed as extern "C" fn(_, _, _));
        builder.add_method(sel!(copy:), copy as extern "C" fn(_, _, _));
        builder.add_method(sel!(cut:), cut as extern "C" fn(_, _, _));
        builder.add_method(sel!(paste:), paste as extern "C" fn(_, _, _));
        builder.add_method(sel!(selectAll:), select_all as extern "C" fn(_, _, _));
        builder.add_method(sel!(undo:), undo as extern "C" fn(_, _, _));
        builder.add_method(sel!(redo:), redo as extern "C" fn(_, _, _));
        builder.add_method(sel!(insertText:replacementRange:), insert_text as extern "C" fn(_, _, _, _));
        builder.add_method(sel!(setMarkedText:selectedRange:replacementRange:), set_marked_text as extern "C" fn(_, _, _, _, _));
        builder.add_method(sel!(unmarkText), unmark_text as extern "C" fn(_, _));
        builder.add_method(sel!(doCommandBySelector:), do_command as extern "C" fn(_, _, _));
        builder.add_method(sel!(hasMarkedText), has_marked_text as extern "C" fn(_, _) -> _);
        builder.add_method(sel!(markedRange), marked_range as extern "C" fn(_, _) -> _);
        builder.add_method(sel!(selectedRange), selected_range as extern "C" fn(_, _) -> _);
        builder.add_method(sel!(attributedSubstringForProposedRange:actualRange:), substring as extern "C" fn(_, _, _, _) -> _);
        builder.add_method(sel!(validAttributesForMarkedText), attributes as extern "C" fn(_, _) -> _);
        builder.add_method(sel!(firstRectForCharacterRange:actualRange:), first_rect as extern "C" fn(_, _, _, _) -> _);
        builder.add_method(sel!(characterIndexForPoint:), index_at as extern "C" fn(_, _, _) -> _);
        builder.add_method(sel!(nyxShowList), show_list as extern "C" fn(_, _));
        builder.add_method(sel!(nyxChose:), chose as extern "C" fn(_, _, _));
        builder.add_method(sel!(nyxSeen:), seen as extern "C" fn(_, _, _));
        builder.add_method(sel!(viewDidMoveToWindow), moved_to_window as extern "C" fn(_, _));
    }
    Some(builder.register())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_types_or_edits_or_is_the_input_methods() {
        let key = |code, chars| keys::key(code, chars, Mods::default(), false);
        let (k, rest) = typing(key(0, "a"), false, vec![Typed::Text("a".into(), NOWHERE)]);
        assert_eq!((k.text.as_str(), k.number, rest.len()), ("a", 65, 0));
        let (k, _) = typing(key(36, "\r"), false, vec![]);
        assert_eq!(k.text, "\r");
        let (k, rest) = typing(key(123, "\u{f702}"), false, vec![Typed::Command("moveLeft".into())]);
        assert_eq!((k.text.as_str(), &k.commands[..], rest.len()), ("", &["moveLeft".to_string()][..], 0));
        // Composed: the page is told of a key, and gets the text by itself.
        let (k, rest) = typing(key(14, "e"), false, vec![Typed::Mark("ê".into(), Span { at: 1, len: 0 })]);
        assert_eq!((k.number, k.text.as_str(), rest.len()), (COMPOSES, "", 1));
        let (k, rest) = typing(key(49, " "), true, vec![Typed::Text("tiếng ".into(), NOWHERE)]);
        assert_eq!((k.number, k.text.as_str(), rest.len()), (COMPOSES, "", 1));
        // An input method that puts another letter in the place of one.
        let (k, rest) = typing(key(14, "e"), false, vec![Typed::Text("ê".into(), Span { at: 3, len: 1 })]);
        assert_eq!((k.number, rest.len()), (COMPOSES, 1));
    }

    /// A view in no window, and what it sends to its page.
    fn listened(pane: u64) -> (Chrome, Rc<Entry>, std::sync::mpsc::Receiver<Msg>) {
        // SAFETY: a plain view, in no window.
        let content: Retained<AnyObject> = unsafe { msg_send_id![class!(NSView), new] };
        let mut chrome = Chrome::new(&content, pane, None).unwrap();
        VIEWS.with(|v| v.borrow_mut().clear());
        let (tx, sent) = std::sync::mpsc::channel();
        Rc::get_mut(&mut chrome.entry).unwrap().tx = tx;
        VIEWS.with(|v| v.borrow_mut().insert(chrome.entry.view as usize, chrome.entry.clone()));
        let entry = chrome.entry.clone();
        (chrome, entry, sent)
    }

    #[test]
    fn a_pane_that_is_gone_is_asked_nothing_more() {
        use super::super::{files_answer, keep};
        let asks = |id| Event::FilesAsked { pane: 77, id, host: "a.test".into(), many: false, folders: false };
        let (chrome, entry, _sent) = listened(77);
        keep(77, &asks(901));
        assert!(files_answer(901, None) && !files_answer(901, None), "once");
        keep(77, &asks(902));
        drop((chrome, entry));
        assert!(!files_answer(902, None));
    }

    fn sent(from: &std::sync::mpsc::Receiver<Msg>) -> Vec<Input> {
        from.try_iter().filter_map(|m| if let Msg::Input(input) = m { Some(input) } else { None }).collect()
    }

    /// A mouse event of AppKit's own making, 10 points from each side.
    fn mouse(kind: usize, flags: usize) -> Retained<AnyObject> {
        // SAFETY: the types AppKit declares; an event of no window.
        unsafe {
            msg_send_id![
                class!(NSEvent),
                mouseEventWithType: kind,
                location: Point { x: 10.0, y: 10.0 },
                modifierFlags: flags,
                timestamp: 0.0f64,
                windowNumber: 0isize,
                context: std::ptr::null::<AnyObject>(),
                eventNumber: 0isize,
                clickCount: 1isize,
                pressure: 1.0f32
            ]
        }
    }

    fn buttons(from: &std::sync::mpsc::Receiver<Msg>) -> Vec<(bool, Button)> {
        let of = |i: Input| match i {
            Input::Press { button, .. } => Some((true, button)),
            Input::Release { button, .. } => Some((false, button)),
            _ => None,
        };
        sent(from).into_iter().filter_map(of).collect()
    }

    /// `NSEventType`: the left button and the right one, down and up.
    const DOWN: usize = 1;
    const UP: usize = 2;
    const RIGHT_DOWN: usize = 3;
    const RIGHT_UP: usize = 4;

    #[test]
    fn each_button_goes_up_as_what_it_went_down_as() {
        let (chrome, entry, told) = listened(78);
        let send = |kind, flags| {
            let event = mouse(kind, flags);
            let event = Retained::as_ptr(&event).cast_mut();
            match kind {
                DOWN => mouse_down(&chrome.view, sel!(mouseDown:), event),
                UP => mouse_up(&chrome.view, sel!(mouseUp:), event),
                RIGHT_DOWN => right_mouse_down(&chrome.view, sel!(rightMouseDown:), event),
                // The class says which of its functions this one goes to.
                // SAFETY: a mouse event, as AppKit sends it.
                _ => unsafe { msg_send![&chrome.view, rightMouseUp: event] },
            }
        };
        // Both at once, let go in the order they went down.
        [(DOWN, 0), (RIGHT_DOWN, 0), (UP, 0)].into_iter().for_each(|(kind, flags)| send(kind, flags));
        assert_eq!(buttons(&told), [(true, Button::Left), (true, Button::Right), (false, Button::Left)]);
        assert_eq!(entry.held(), Button::Right);
        send(RIGHT_UP, 0);
        // With ⌃ the left one is the right one, until it is up.
        send(DOWN, CONTROL);
        send(UP, 0);
        send(UP, 0);
        assert_eq!(buttons(&told), [(false, Button::Right), (true, Button::Right), (false, Button::Right)]);
        assert_eq!(entry.held(), Button::None);
    }

    #[test]
    fn a_list_lets_go_of_the_button_that_opened_it() {
        let (chrome, entry, told) = listened(79);
        let event = mouse(DOWN, 0);
        mouse_down(&chrome.view, sel!(mouseDown:), Retained::as_ptr(&event).cast_mut());
        *entry.list.borrow_mut() = Some(List { at: [5.0, 6.0], rows: Vec::new(), on: -1 });
        // Hidden: no menu opens in a test.
        show_list(&chrome.view, sel!(nyxShowList));
        assert_eq!(buttons(&told), [(true, Button::Left), (false, Button::Left)]);
        assert_eq!(entry.held(), Button::None, "a move after it drags nothing");
    }

    #[test]
    fn a_page_is_told_of_every_key_it_knows_is_down_that_it_is_up() {
        let (chrome, entry, told) = listened(80);
        let key = |code: u16, cmd: bool| keys::key(code, "a", Mods { cmd, ..Mods::default() }, false);
        // One NyX took: the page never heard that it is down.
        entry.key_goes_up(key(0, false));
        assert_eq!(sent(&told), []);
        entry.key_goes_down(key(0, false));
        entry.key_goes_down(key(0, false));
        entry.key_goes_down(key(123, true));
        let codes = |inputs: Vec<Input>| inputs.into_iter().map(|i| match i { Input::Key(k) => (true, k.code), Input::KeyUp(k) => (false, k.code), _ => panic!() }).collect::<Vec<_>>();
        assert_eq!(codes(sent(&told)).len(), 3);
        entry.keys_go_up(|k| k.mods.cmd);
        assert_eq!(codes(sent(&told)), [(false, "ArrowLeft")]);
        // The view loses the keys.
        resign_keys(&chrome.view, sel!(resignFirstResponder));
        assert_eq!(codes(sent(&told)), [(false, "KeyA")]);
        entry.key_goes_up(key(0, false));
        assert_eq!(sent(&told), []);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bits: usize, row: usize, space: *mut c_void, info: u32) -> *mut c_void;
        fn CGContextRelease(context: *mut c_void);
    }

    #[repr(transparent)]
    struct Context(*mut c_void);

    // SAFETY: a CGContextRef.
    unsafe impl Encode for Context {
        const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGContext", &[]));
    }

    /// Draws the view's layers as the screen would show them, 100 by 80
    /// points, and gives the colour of a point from the top left.
    fn drawn(view: &AnyObject) -> impl Fn(usize, usize) -> [u8; 3] {
        let mut bytes = vec![0u8; 100 * 80 * 4];
        // SAFETY: a bitmap of that size; the layer draws in it.
        unsafe {
            let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
            let context = CGBitmapContextCreate(bytes.as_mut_ptr().cast(), 100, 80, 8, 400, space, 6 | 2 << 12);
            assert!(!context.is_null());
            let layer: Retained<AnyObject> = msg_send_id![view, layer];
            // AppKit does this once the view is in a window.
            let _: () = msg_send![&layer, setFrame: Frame { x: 0.0, y: 0.0, w: 100.0, h: 80.0 }];
            let _: () = msg_send![&layer, setHidden: Bool::NO];
            let _: () = msg_send![&layer, renderInContext: Context(context)];
            CGContextRelease(context);
            CGColorSpaceRelease(space);
        }
        move |x, y| {
            let at = (y * 100 + x) * 4;
            [bytes[at + 2], bytes[at + 1], bytes[at]]
        }
    }

    /// A page that is red at its top left corner, 20 by 10 points, and blue.
    fn page(w: u32, h: u32) -> Picture {
        let mut pixels = Vec::new();
        for y in 0..h {
            for x in 0..w {
                pixels.extend(if x < 40 && y < 20 { [0, 0, 255, 255] } else { [255, 0, 0, 255] });
            }
        }
        Picture { width: w, height: h, pixels, changed: Vec::new() }
    }

    #[test]
    fn the_picture_shows_upright_from_the_top_left() {
        // SAFETY: a plain view, in no window.
        let content: Retained<AnyObject> = unsafe { msg_send_id![class!(NSView), new] };
        let chrome = Chrome::new(&content, 77, None).unwrap();
        // SAFETY: as above.
        let _: () = unsafe { msg_send![&chrome.view, setFrame: Frame { x: 0.0, y: 0.0, w: 100.0, h: 80.0 }] };
        chrome.tab.live.hand(page(200, 160));
        chrome.entry.show();
        let at = drawn(&chrome.view);
        assert_eq!([at(2, 2), at(18, 8), at(22, 8), at(2, 12), at(98, 78)], [[255, 0, 0], [255, 0, 0], [0, 0, 255], [0, 0, 255], [0, 0, 255]]);
        // The pane grew: until there is a new picture the old one stays at the
        // top left, as large as it was.
        chrome.tab.live.hand(page(160, 100));
        chrome.entry.show();
        let at = drawn(&chrome.view);
        assert_eq!([at(2, 2), at(78, 48), at(82, 48), at(2, 52)], [[255, 0, 0], [0, 0, 255], [255; 3], [255; 3]]);
        // The pixels are used again once the layer has let go of them.
        assert_eq!(chrome.entry.pixels.get(), (160, 100));
        assert!(chrome.state().url.is_empty() && !chrome.is_dead() && !chrome.visible());
    }

    #[test]
    fn the_class_answers_what_appkit_asks_of_a_field() {
        let class = view_class().unwrap();
        for sel in [sel!(insertText:replacementRange:), sel!(firstRectForCharacterRange:actualRange:), sel!(performKeyEquivalent:), sel!(nyxShowList)] {
            assert!(class.responds_to(sel), "{sel:?}");
        }
        assert!(AnyProtocol::get("NSTextInputClient").is_some_and(|p| class.conforms_to(p)));
        for shape in ["pointer", "text", "grab", "grabbing", "not-allowed", "col-resize", "row-resize", "copy", "alias", "crosshair", "vertical-text", "default"] {
            assert!(class!(NSCursor).metaclass().responds_to(cursor(shape)), "{shape}");
        }
    }

    #[test]
    fn a_part_of_the_picture_is_where_it_is_seen() {
        let part = Rect { x: 200, y: 100, width: 40, height: 20 };
        assert_eq!(place_of(part, 0.5, 700.0), Frame { x: 100.0, y: 640.0, w: 20.0, h: 10.0 });
        // Zoomed to twice its size there are half as many pixels.
        assert_eq!(place_of(part, 1.0, 700.0), Frame { x: 200.0, y: 580.0, w: 40.0, h: 20.0 });
    }
}
