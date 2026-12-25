//! What is made of the pictures of a page, and the marks on them.

use super::*;

/// The colours of the marks, dark enough for white letters.
const MARKS: [[f64; 3]; COLOURS] =
    [[0.76, 0.09, 0.36], [0.08, 0.36, 0.75], [0.14, 0.45, 0.17], [0.42, 0.11, 0.60], [0.72, 0.25, 0.0], [0.0, 0.39, 0.42]];

/// `marks` drawn on nothing, for a picture of the page of this size: four bytes
/// for each of its dots, red, green, blue and how much covers, which the
/// colours are already less by. On any thread.
pub fn marks_layer(marks: &Marks, width: u32, height: u32) -> Option<Vec<u8>> {
    if marks.width <= 0.0 {
        return None;
    }
    let (w, h) = (width as usize, height as usize);
    // The page counts from the top, in pixels that the picture has more of.
    let scale = f64::from(width) / marks.width;
    let area = |[x, y, w, h]: Area, more: f64| Frame {
        x: x * scale - more,
        y: f64::from(height) - (y + h) * scale - more,
        w: w * scale + 2.0 * more,
        h: h * scale + 2.0 * more,
    };
    // SAFETY: AppKit's messages with the argument types it declares. What is
    // drawn in is this function's own, and the current context a thread's; it
    // is put back. The bytes are read while the NSBitmapImageRep is held.
    autoreleasepool(|_| unsafe {
        let rep: Option<Retained<AnyObject>> = msg_send_id![
            msg_send_id![class!(NSBitmapImageRep), alloc],
            initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>(),
            pixelsWide: w as isize,
            pixelsHigh: h as isize,
            bitsPerSample: 8isize,
            samplesPerPixel: 4isize,
            hasAlpha: Bool::YES,
            isPlanar: Bool::NO,
            colorSpaceName: &*nsstring("NSDeviceRGBColorSpace"),
            bytesPerRow: (w * 4) as isize,
            bitsPerPixel: 32isize
        ];
        let rep = rep?;
        let context: Option<Retained<AnyObject>> = msg_send_id![class!(NSGraphicsContext), graphicsContextWithBitmapImageRep: &*rep];
        let context = context?;
        let _: () = msg_send![class!(NSGraphicsContext), saveGraphicsState];
        let _: () = msg_send![class!(NSGraphicsContext), setCurrentContext: &*context];
        let color = |[r, g, b]: [f64; 3]| -> Retained<AnyObject> {
            msg_send_id![class!(NSColor), colorWithSRGBRed: r, green: g, blue: b, alpha: 1.0f64]
        };
        let white = color([1.0; 3]);
        let font: Retained<AnyObject> = msg_send_id![class!(NSFont), monospacedSystemFontOfSize: 11.0 * scale, weight: 0.4f64];
        let words: Retained<AnyObject> = msg_send_id![class!(NSMutableDictionary), dictionary];
        let _: () = msg_send![&words, setObject: &*font, forKey: &*nsstring("NSFont")];
        let _: () = msg_send![&words, setObject: &*white, forKey: &*nsstring("NSColor")];
        for mark in &marks.list {
            let own = color(MARKS[mark.colour % COLOURS]);
            for outline in &mark.outlines {
                // The white one makes it stand out from a page of its colour.
                for (color, width) in [(&white, 2.5), (&own, 1.5)] {
                    let path: Retained<AnyObject> = msg_send_id![class!(NSBezierPath), bezierPathWithRect: area(*outline, scale)];
                    let _: () = msg_send![&path, setLineWidth: width * scale];
                    let _: () = msg_send![&**color, set];
                    let _: () = msg_send![&path, stroke];
                }
            }
        }
        // Over all outlines, so that none crosses a number.
        for mark in &marks.list {
            let own = color(MARKS[mark.colour % COLOURS]);
            for (color, more) in [(&white, scale), (&own, 0.0)] {
                let _: () = msg_send![&**color, set];
                let _: () = msg_send![class!(NSBezierPath), fillRect: area(mark.tag, more)];
            }
            let [x, y, w, h] = mark.tag;
            let _: () = msg_send![&*nsstring(&mark.text), drawInRect: area([x + 3.0, y, w, h], 0.0), withAttributes: &*words];
        }
        let _: () = msg_send![&context, flushGraphics];
        let _: () = msg_send![class!(NSGraphicsContext), restoreGraphicsState];
        let bytes: *const u8 = msg_send![&rep, bitmapData];
        (!bytes.is_null()).then(|| std::slice::from_raw_parts(bytes, w * h * 4).to_vec())
    })
}

/// Runs `work` for pane `pane` on a thread of its own: `Event::Made` with
/// `tag`.
pub fn make(pane: u64, tag: u64, work: Box<Work>) {
    let done = move |made| push(Event::Made { pane, tag, made });
    let run = move || {
        let made = work.run();
        on_main(move || done(made));
    };
    if let Err(e) = std::thread::Builder::new().name("nyx-web-picture".into()).spawn(run) {
        done(Made::Failed(e.to_string()));
    }
}

/// What other threads want done on the main thread, in order.
static FOR_MAIN: Mutex<Vec<Box<dyn FnOnce() + Send>>> = Mutex::new(Vec::new());

/// Has `work` done on the main thread, soon.
pub(super) fn on_main(work: impl FnOnce() + Send + 'static) {
    fn all() {
        let waiting = std::mem::take(&mut *FOR_MAIN.lock().unwrap_or_else(PoisonError::into_inner));
        for work in waiting {
            work();
        }
    }
    let first = {
        let mut waiting = FOR_MAIN.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.push(Box::new(work));
        waiting.len() == 1
    };
    if first {
        super::chrome::on_main(all);
    }
}

/// How often a page is looked at that somebody waits for: a third of the time
/// a change has to rest, at little cost (see docs/browser.md).
pub(super) const LOOKS: Duration = Duration::from_millis(120);

/// What its style moves is drawn past the page, and a picture has it as it was
/// when the page was last drawn. An update that changes nothing brings it up to
/// date.
pub(super) const CURRENT: &str = "try { document.getAnimations().slice(0, 200).forEach((a) => { if (a.playState === 'running') a.effect?.updateTiming({}); }); } catch {} ''";
