//! The view that lies over a page while Pilot is open. It shows what is
//! pointed at there, which nothing drawn in the window could: a page's view is
//! over all of that. And while a click picks it is what the mouse finds, so
//! that no press, release or drag gets to the page; only the wheel is handed
//! on. It is NyX's own and not in the page: no script knows of it, and it is in
//! no picture and no text of the page.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use objc2::encode::{Encode, Encoding};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, msg_send_id, sel};

use super::browser::{self, Event};
use super::{ABOVE, Frame, nsstring};
use crate::scene::{Font, Label, Prim, Quad, Rgba};

/// `NSTrackingArea`: when the pointer comes, moves and goes, in all that shows
/// of the view, while NyX is in front.
const TRACKS: usize = 0x01 | 0x02 | 0x04 | 0x40 | 0x200;
/// `NSCompositingOperationSourceOver`.
const OVER: usize = 2;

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

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Size {
    w: f64,
    h: f64,
}

// SAFETY: laid out as CGSize, two CGFloats.
unsafe impl Encode for Size {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSFontAttributeName: *const AnyObject;
    static NSForegroundColorAttributeName: *const AnyObject;
    fn NSRectFillUsingOperation(rect: Frame, how: usize);
}

/// What it shows: in pixels of the window, whose point `from` is its top left.
#[derive(Clone, Debug, Default, PartialEq)]
struct Drawing {
    prims: Vec<Prim>,
    from: (f32, f32),
    scale: f32,
}

struct Entry {
    pane: u64,
    /// The page's view.
    page: Retained<AnyObject>,
    /// A click picks.
    picks: Cell<bool>,
    drawing: RefCell<Drawing>,
}

thread_local! {
    /// By the address of the view.
    static VIEWS: RefCell<HashMap<usize, Rc<Entry>>> = RefCell::new(HashMap::new());
}

fn entry(view: *const AnyObject) -> Option<Rc<Entry>> {
    VIEWS.with(|v| v.borrow().get(&(view as usize)).cloned())
}

/// One of them, over the page of one pane.
pub struct Over {
    view: Retained<AnyObject>,
    entry: Rc<Entry>,
    tracking: RefCell<Option<Retained<AnyObject>>>,
    frame: Cell<Option<Frame>>,
    hidden: Cell<bool>,
}

impl Over {
    /// Right over `page`, the view of the page of pane `pane`; hidden.
    pub(super) fn new(page: &Retained<AnyObject>, pane: u64) -> Option<Over> {
        // SAFETY: on the main thread; AppKit's view messages, with the types
        // it declares.
        unsafe {
            let around: Option<Retained<AnyObject>> = msg_send_id![page, superview];
            let around = around?;
            let view: Option<Retained<AnyObject>> = msg_send_id![msg_send_id![view_class()?, alloc], initWithFrame: Frame::default()];
            let view = view?;
            let _: () = msg_send![&view, setWantsLayer: Bool::YES];
            let _: () = msg_send![&view, setHidden: Bool::YES];
            let entry = Rc::new(Entry { pane, page: page.clone(), picks: Cell::new(false), drawing: RefCell::default() });
            VIEWS.with(|v| v.borrow_mut().insert(Retained::as_ptr(&view) as usize, entry.clone()));
            let _: () = msg_send![&around, addSubview: &*view, positioned: ABOVE, relativeTo: &**page];
            Some(Over { view, entry, tracking: RefCell::default(), frame: Cell::new(None), hidden: Cell::new(true) })
        }
    }

    /// Puts it where the page is, or hides it (see `Browser::place`).
    pub fn place(&self, content: &AnyObject, frame: Option<Frame>) {
        // SAFETY: on the main thread; AppKit's view messages.
        unsafe {
            if browser::place_view(&self.view, content, frame, &self.frame, &self.hidden) {
                let _: () = msg_send![&self.view, setHidden: Bool::YES];
            }
        }
    }

    /// Whether a click picks. If not it only shows what it does, and the page
    /// has the mouse as if nothing was over it.
    pub fn picks(&self, on: bool) {
        if self.entry.picks.replace(on) == on {
            return;
        }
        // SAFETY: on the main thread; AppKit's messages. The area is of this
        // view, which goes after it.
        unsafe {
            if let Some(area) = self.tracking.take() {
                let _: () = msg_send![&self.view, removeTrackingArea: &*area];
            }
            if !on {
                return;
            }
            let area: Retained<AnyObject> = msg_send_id![
                msg_send_id![class!(NSTrackingArea), alloc],
                initWithRect: Frame::default(),
                options: TRACKS,
                owner: &*self.view,
                userInfo: std::ptr::null::<AnyObject>()
            ];
            let _: () = msg_send![&self.view, addTrackingArea: &*area];
            self.tracking.replace(Some(area));
            // It may rest there already, which nobody tells.
            let window: Option<Retained<AnyObject>> = msg_send_id![&self.view, window];
            if let Some(window) = window.filter(|_| !self.hidden.get()) {
                let at: Point = msg_send![&window, mouseLocationOutsideOfEventStream];
                let at: Point = msg_send![&self.view, convertPoint: at, fromView: std::ptr::null::<AnyObject>()];
                let bounds: Frame = msg_send![&self.view, bounds];
                if at.x >= 0.0 && at.y >= 0.0 && at.x < bounds.w && at.y < bounds.h {
                    browser::push(Event::PilotMoved { pane: self.entry.pane, at: Some((at.x, at.y)) });
                }
            }
        }
    }

    /// Shows `prims`, which are in pixels of the window: `scale` of them are a
    /// point, and `from` is where the page starts.
    pub fn show(&self, prims: &[Prim], from: (f32, f32), scale: f32) {
        let same = {
            let now = self.entry.drawing.borrow();
            now.prims == prims && (now.from, now.scale) == (from, scale)
        };
        if !same {
            *self.entry.drawing.borrow_mut() = Drawing { prims: prims.to_vec(), from, scale };
            // SAFETY: on the main thread.
            unsafe {
                let _: () = msg_send![&self.view, setNeedsDisplay: Bool::YES];
            }
        }
    }
}

impl Drop for Over {
    fn drop(&mut self) {
        VIEWS.with(|v| v.borrow_mut().remove(&(Retained::as_ptr(&self.view) as usize)));
        // SAFETY: on the main thread. What AppKit still sends to the view is
        // for nobody: it has no entry any more.
        unsafe {
            if let Some(area) = self.tracking.take() {
                let _: () = msg_send![&self.view, removeTrackingArea: &*area];
            }
            let _: () = msg_send![&self.view, removeFromSuperview];
        }
    }
}

// What it draws --------------------------------------------------------------

impl Drawing {
    /// Every label comes after every quad, as in the window.
    unsafe fn draw(&self) {
        // SAFETY: the caller has a place to draw in.
        unsafe {
            for prim in &self.prims {
                if let Prim::Quad(quad) = prim {
                    self.quad(quad);
                }
            }
            for prim in &self.prims {
                if let Prim::Label(label) = prim {
                    self.label(label);
                }
            }
        }
    }

    /// `x`, `y`, `w` and `h` of the window in points of the view.
    fn frame(&self, x: f32, y: f32, w: f32, h: f32) -> Frame {
        let [x, y, w, h] = [x - self.from.0, y - self.from.1, w, h].map(|n| f64::from(n / self.scale));
        Frame { x, y, w, h }
    }

    unsafe fn quad(&self, quad: &Quad) {
        let r = quad.rect;
        // SAFETY: AppKit's drawing messages and function, with the types it
        // declares, where the caller has a place to draw in.
        unsafe {
            if quad.radius == 0.0 && quad.border_width == 0.0 {
                // Strips beside each other leave no line between them.
                let (left, top) = (r.x.round(), r.y.round());
                let frame = self.frame(left, top, (r.x + r.w).round() - left, (r.y + r.h).round() - top);
                let _: () = msg_send![&color(quad.fill), setFill];
                return NSRectFillUsingOperation(frame, OVER);
            }
            let rounded = |by: f32| -> Retained<AnyObject> {
                let frame = self.frame(r.x + by, r.y + by, r.w - 2.0 * by, r.h - 2.0 * by);
                let radius = f64::from((quad.radius - by).max(0.0) / self.scale);
                msg_send_id![class!(NSBezierPath), bezierPathWithRoundedRect: frame, xRadius: radius, yRadius: radius]
            };
            if quad.fill[3] > 0.0 {
                let _: () = msg_send![&color(quad.fill), setFill];
                let _: () = msg_send![&rounded(0.0), fill];
            }
            // Its middle goes along the path: all of it is in the rect.
            if quad.border_width > 0.0 && quad.border[3] > 0.0 {
                let _: () = msg_send![&color(quad.border), setStroke];
                let path = rounded(quad.border_width / 2.0);
                let _: () = msg_send![&path, setLineWidth: f64::from(quad.border_width / self.scale)];
                let _: () = msg_send![&path, stroke];
            }
        }
    }

    unsafe fn label(&self, label: &Label) {
        // SAFETY: as in `quad`; the names of the attributes are AppKit's own.
        unsafe {
            let values: [Retained<AnyObject>; 2] = [font(label.font, f64::from(label.size / self.scale)), color(label.color)];
            let (values, names) = (values.each_ref().map(Retained::as_ptr), [NSFontAttributeName, NSForegroundColorAttributeName]);
            let looks: Retained<AnyObject> = msg_send_id![class!(NSDictionary), dictionaryWithObjects: values.as_ptr(), forKeys: names.as_ptr(), count: 2usize];
            let text: Retained<AnyObject> = msg_send_id![msg_send_id![class!(NSAttributedString), alloc], initWithString: &*nsstring(&label.text), attributes: &*looks];
            let size: Size = msg_send![&text, size];
            let at = self.frame(label.x, label.y, label.max_width.unwrap_or(f32::MAX), 0.0);
            let room = Frame { y: at.y - size.h / 2.0, w: at.w.min(size.w.ceil() + 1.0), h: size.h, ..at };
            let _: () = msg_send![class!(NSGraphicsContext), saveGraphicsState];
            let clip: Retained<AnyObject> = msg_send_id![class!(NSBezierPath), bezierPathWithRect: room];
            let _: () = msg_send![&clip, addClip];
            let _: () = msg_send![&text, drawAtPoint: Point { x: room.x, y: room.y }];
            let _: () = msg_send![class!(NSGraphicsContext), restoreGraphicsState];
        }
    }
}

fn color([r, g, b, a]: Rgba) -> Retained<AnyObject> {
    let [r, g, b, a] = [r, g, b, a].map(f64::from);
    // SAFETY: a class method of NSColor.
    unsafe { msg_send_id![class!(NSColor), colorWithSRGBRed: r, green: g, blue: b, alpha: a] }
}

/// The font the window has for this too: Inter where it is installed.
fn font(font: Font, size: f64) -> Retained<AnyObject> {
    // In the 15 steps of NSFontManager, and as NSFont has it.
    let (step, weight): (isize, f64) = match font {
        Font::Ui | Font::Mono => (5, 0.0),
        Font::UiMedium => (6, 0.23),
        Font::UiBold | Font::MonoBold => (9, 0.4),
    };
    // SAFETY: AppKit's messages; the first answers nil for a font that is not
    // there.
    unsafe {
        let manager: Retained<AnyObject> = msg_send_id![class!(NSFontManager), sharedFontManager];
        let inter: Option<Retained<AnyObject>> = msg_send_id![&manager, fontWithFamily: &*nsstring("Inter"), traits: 0usize, weight: step, size: size];
        inter.unwrap_or_else(|| msg_send_id![class!(NSFont), systemFontOfSize: size, weight: weight])
    }
}

// The view's class -----------------------------------------------------------

/// Where a mouse event is, from the top left.
unsafe fn at(this: &AnyObject, event: *mut AnyObject) -> (f64, f64) {
    // SAFETY: the caller passes the NSEvent AppKit gave it.
    unsafe {
        let at: Point = msg_send![event, locationInWindow];
        let at: Point = msg_send![this, convertPoint: at, fromView: std::ptr::null::<AnyObject>()];
        (at.x, at.y)
    }
}

/// Only while a click picks is it there for the mouse.
extern "C" fn hit_test(this: &AnyObject, _sel: Sel, at: Point) -> *const AnyObject {
    // SAFETY: AppKit's own getters; `at` counts as the frame does.
    let (frame, hidden): (Frame, bool) = unsafe { (msg_send![this, frame], msg_send![this, isHidden]) };
    let inside = at.x >= frame.x && at.y >= frame.y && at.x < frame.x + frame.w && at.y < frame.y + frame.h;
    let takes = inside && !hidden && entry(this).is_some_and(|e| e.picks.get());
    if takes { this } else { std::ptr::null() }
}

/// The left button picks when it goes down. That is all there is of it: its
/// release and what it is dragged over come here too, as it went down here.
extern "C" fn mouse_down(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    if let Some(e) = entry(this).filter(|e| e.picks.get()) {
        // SAFETY: `event` is the NSEvent AppKit passes, here and below.
        let at = unsafe { at(this, event) };
        browser::push(Event::PilotPressed { pane: e.pane, at });
    }
}

/// Used up: without this they would go on to what is around the view.
extern "C" fn nothing(_this: &AnyObject, _sel: Sel, _event: *mut AnyObject) {}

extern "C" fn no_menu(_this: &AnyObject, _sel: Sel, _event: *mut AnyObject) -> *const AnyObject {
    std::ptr::null()
}

extern "C" fn mouse_moved(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    if let Some(e) = entry(this).filter(|e| e.picks.get()) {
        // SAFETY: as in `mouse_down`.
        let at = unsafe { at(this, event) };
        crosshair();
        browser::push(Event::PilotMoved { pane: e.pane, at: Some(at) });
    }
}

extern "C" fn mouse_exited(this: &AnyObject, _sel: Sel, _event: *mut AnyObject) {
    if let Some(e) = entry(this) {
        browser::push(Event::PilotMoved { pane: e.pane, at: None });
    }
}

extern "C" fn cursor_update(_this: &AnyObject, _sel: Sel, _event: *mut AnyObject) {
    crosshair();
}

fn crosshair() {
    // SAFETY: a class method of NSCursor, on the main thread.
    unsafe {
        let shape: Retained<AnyObject> = msg_send_id![class!(NSCursor), crosshairCursor];
        let _: () = msg_send![&shape, set];
    }
}

/// The page is scrolled as ever.
extern "C" fn scroll_wheel(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    if let Some(e) = entry(this) {
        // SAFETY: a view takes any event of this kind.
        unsafe { msg_send![&e.page, scrollWheel: event] }
    }
}

extern "C" fn magnify(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    if let Some(e) = entry(this) {
        // SAFETY: as in `scroll_wheel`.
        unsafe { msg_send![&e.page, magnifyWithEvent: event] }
    }
}

extern "C" fn yes(_this: &AnyObject, _sel: Sel) -> Bool {
    Bool::YES
}

extern "C" fn first_mouse(_this: &AnyObject, _sel: Sel, _event: *mut AnyObject) -> Bool {
    Bool::YES
}

extern "C" fn no(_this: &AnyObject, _sel: Sel) -> Bool {
    Bool::NO
}

extern "C" fn draw_rect(this: &AnyObject, _sel: Sel, _part: Frame) {
    if let Some(e) = entry(this) {
        // SAFETY: AppKit made ready where to draw.
        unsafe { e.drawing.borrow().draw() }
    }
}

fn view_class() -> Option<&'static AnyClass> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new("NyXPilotView", AnyClass::get("NSView")?)?;
        // SAFETY: each function has the signature its selector has in AppKit.
        unsafe {
            builder.add_method(sel!(hitTest:), hit_test as extern "C" fn(_, _, _) -> _);
            builder.add_method(sel!(isFlipped), yes as extern "C" fn(_, _) -> _);
            // The keys stay where they are.
            builder.add_method(sel!(acceptsFirstResponder), no as extern "C" fn(_, _) -> _);
            builder.add_method(sel!(acceptsFirstMouse:), first_mouse as extern "C" fn(_, _, _) -> _);
            builder.add_method(sel!(mouseDown:), mouse_down as extern "C" fn(_, _, _));
            for used_up in [
                sel!(mouseUp:),
                sel!(mouseDragged:),
                sel!(rightMouseDown:),
                sel!(rightMouseUp:),
                sel!(rightMouseDragged:),
                sel!(otherMouseDown:),
                sel!(otherMouseUp:),
                sel!(otherMouseDragged:),
                sel!(pressureChangeWithEvent:),
                sel!(quickLookWithEvent:),
            ] {
                builder.add_method(used_up, nothing as extern "C" fn(_, _, _));
            }
            builder.add_method(sel!(menuForEvent:), no_menu as extern "C" fn(_, _, _) -> _);
            builder.add_method(sel!(mouseEntered:), mouse_moved as extern "C" fn(_, _, _));
            builder.add_method(sel!(mouseMoved:), mouse_moved as extern "C" fn(_, _, _));
            builder.add_method(sel!(mouseExited:), mouse_exited as extern "C" fn(_, _, _));
            builder.add_method(sel!(cursorUpdate:), cursor_update as extern "C" fn(_, _, _));
            builder.add_method(sel!(scrollWheel:), scroll_wheel as extern "C" fn(_, _, _));
            builder.add_method(sel!(magnifyWithEvent:), magnify as extern "C" fn(_, _, _));
            builder.add_method(sel!(drawRect:), draw_rect as extern "C" fn(_, _, _));
        }
        Some(builder.register())
    })
}

#[cfg(test)]
impl Over {
    pub fn native(&self) -> &AnyObject {
        &self.view
    }

    /// What it shows with two pixels a point, as wide and high as `size` says:
    /// red, green, blue and alpha, with the colours taken times the alpha.
    pub fn picture(&self, size: (f64, f64)) -> (usize, usize, Vec<u8>) {
        let (width, height) = ((size.0 * 2.0) as isize, (size.1 * 2.0) as isize);
        // SAFETY: AppKit's messages with the types it declares; the bitmap has
        // its bytes as long as it lives, `bytesPerRow` for each row.
        unsafe {
            let map: Retained<AnyObject> = msg_send_id![
                msg_send_id![class!(NSBitmapImageRep), alloc],
                initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>(),
                pixelsWide: width,
                pixelsHigh: height,
                bitsPerSample: 8isize,
                samplesPerPixel: 4isize,
                hasAlpha: Bool::YES,
                isPlanar: Bool::NO,
                colorSpaceName: &*nsstring("NSCalibratedRGBColorSpace"),
                bytesPerRow: width * 4,
                bitsPerPixel: 32isize
            ];
            let _: () = msg_send![&map, setSize: Size { w: size.0, h: size.1 }];
            let bounds: Frame = msg_send![&self.view, bounds];
            let _: () = msg_send![&self.view, cacheDisplayInRect: bounds, toBitmapImageRep: &*map];
            let bytes: *const u8 = msg_send![&map, bitmapData];
            (width as usize, height as usize, std::slice::from_raw_parts(bytes, (width * height * 4) as usize).to_vec())
        }
    }
}
