//! The frame on what changed under an agent's hands: it shuts on it from a
//! larger square, with four bright corners, is swept by a line, and is gone in
//! a third of a second. Layers of CoreAnimation, which runs it by itself.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use objc2::encode::{Encode, Encoding};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send, msg_send_id};

use super::view::Color;
use crate::webview::{Frame, nsstring};

/// When it has shut, been swept, begins to fade and is gone, in seconds.
const SPEED: f64 = 3.0;
const SHUT: f64 = 0.25 / SPEED;
const SWEPT: f64 = 0.6 / SPEED;
const FADES: f64 = 0.8 / SPEED;
const ENDS: f64 = 1.0 / SPEED;
/// It is all there after this. Slower, as is the rest, for who wants less motion.
const COMES: f64 = 0.06 / SPEED;
const COMES_CALMLY: f64 = 0.15;
/// In how many steps it shuts.
const STEPS: usize = 12;
/// The line that sweeps ends this far from the sides.
const INSET: f64 = 3.0;

/// Red, green, blue and how much of it.
type Ink = (u32, f64);

/// The strokes from the lowest to the highest, each with its color on a dark
/// page and on a light one, and its width around something small and not.
struct Stroke {
    inks: [Ink; 2],
    widths: [f64; 2],
}

const fn stroke(dark: Ink, light: Ink, small: f64, large: f64) -> Stroke {
    Stroke { inks: [dark, light], widths: [small, large] }
}

const EDGES: [Stroke; 2] = [stroke((0x071710, 0.5), (0xFFFFFF, 0.35), 3.0, 3.0), stroke((0x4D9762, 1.0), (0x1E8F4B, 1.0), 1.0, 1.0)];
const CORNERS: [Stroke; 4] = [
    stroke((0x071710, 0.35), (0xFFFFFF, 0.245), 9.0, 12.0),
    stroke((0x1D6237, 0.9), (0x1FB35C, 0.3), 7.0, 10.0),
    stroke((0x68FF96, 1.0), (0x0B6B33, 1.0), 3.5, 5.0),
    stroke((0xBDFFD1, 1.0), (0x68FF96, 1.0), 1.5, 2.0),
];
const SWEEP: [Stroke; 2] = [stroke((0x071710, 0.3), (0xFFFFFF, 0.21), 4.0, 4.0), stroke((0x64CC83, 1.0), (0x12994A, 1.0), 2.0, 2.0)];
/// What is thinner than this is small.
const SMALL: f64 = 44.0;

#[repr(C)]
struct CGPath {
    _of_the_system: [u8; 0],
}

#[repr(transparent)]
#[derive(Clone, Copy)]
struct Path(*mut CGPath);

// SAFETY: a CGPathRef.
unsafe impl Encode for Path {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGPath", &[]));
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPathCreateMutable() -> *mut CGPath;
    fn CGPathMoveToPoint(path: *mut CGPath, turned: *const c_void, x: f64, y: f64);
    fn CGPathAddLineToPoint(path: *mut CGPath, turned: *const c_void, x: f64, y: f64);
    fn CGPathRelease(path: *mut CGPath);
}

/// A path of lines, let go of with this.
struct Lines(Path);

impl Lines {
    fn new<const N: usize>(lines: &[[(f64, f64); N]]) -> Lines {
        // SAFETY: a new path, which only this has; no matrix is a null one.
        unsafe {
            let path = CGPathCreateMutable();
            for line in lines {
                for (i, (x, y)) in line.iter().enumerate() {
                    let step = if i == 0 { CGPathMoveToPoint } else { CGPathAddLineToPoint };
                    step(path, std::ptr::null(), *x, *y);
                }
            }
            Lines(Path(path))
        }
    }
}

impl Drop for Lines {
    fn drop(&mut self) {
        // SAFETY: made in `new`; a layer or an animation keeps its own.
        unsafe { CGPathRelease(self.0.0) };
    }
}

/// The frame on its way to `end`: `gone` of it, from 0 to 1. It begins as a
/// square around the same middle, larger by less when `end` is large.
fn on_the_way(end: Frame, gone: f64) -> Frame {
    let long = end.w.max(end.h);
    let more = if long <= 160.0 { 2.4 * long } else { (2.4 * long).min((320.0 * (1.0 - long / 1400.0)).max(24.0)) };
    let slower = 1.0 - (1.0 - gone).powi(2);
    let size = |to: f64| long + more + (to - long - more) * slower;
    let (w, h) = (size(end.w), size(end.h));
    Frame { x: end.x + (end.w - w) / 2.0, y: end.y + (end.h - h) / 2.0, w, h }
}

/// The four corners of `f`, and the edges between them.
fn lines(f: Frame) -> ([[(f64, f64); 3]; 4], [[(f64, f64); 2]; 4]) {
    let arm = (0.18 * f.w.max(f.h)).min(36.0).min(0.38 * f.w.min(f.h)).max(6.0).min(f.w.min(f.h) / 2.0);
    let (l, b, r, t) = (f.x, f.y, f.x + f.w, f.y + f.h);
    (
        [
            [(l + arm, t), (l, t), (l, t - arm)],
            [(r - arm, t), (r, t), (r, t - arm)],
            [(r - arm, b), (r, b), (r, b + arm)],
            [(l + arm, b), (l, b), (l, b + arm)],
        ],
        [[(l + arm, t), (r - arm, t)], [(r, t - arm), (r, b + arm)], [(r - arm, b), (l + arm, b)], [(l, b + arm), (l, t - arm)]],
    )
}

fn list() -> Retained<AnyObject> {
    // SAFETY: Foundation's own method.
    unsafe { msg_send_id![class!(NSMutableArray), array] }
}

fn numbers(of: &[f64]) -> Retained<AnyObject> {
    let all = list();
    for n in of {
        // SAFETY: Foundation's own methods.
        unsafe {
            let n: Retained<AnyObject> = msg_send_id![class!(NSNumber), numberWithDouble: *n];
            let _: () = msg_send![&all, addObject: &*n];
        }
    }
    all
}

/// Has `key` of `layer` go through `values` in `takes` seconds: each at its
/// part of the time, or evenly.
unsafe fn goes(layer: &AnyObject, key: &str, values: &AnyObject, at: Option<&[f64]>, takes: f64) {
    // SAFETY: as the caller says; CoreAnimation's own messages.
    unsafe {
        let steps: Retained<AnyObject> = msg_send_id![class!(CAKeyframeAnimation), animationWithKeyPath: &*nsstring(key)];
        let _: () = msg_send![&steps, setValues: values];
        if let Some(at) = at {
            let _: () = msg_send![&steps, setKeyTimes: &*numbers(at)];
        }
        let _: () = msg_send![&steps, setDuration: takes];
        let _: () = msg_send![layer, addAnimation: &*steps, forKey: &*nsstring(key)];
    }
}

/// Whether the person asked macOS for less motion.
fn calm() -> bool {
    // SAFETY: AppKit's own messages, on the main thread.
    unsafe {
        let space: Retained<AnyObject> = msg_send_id![class!(NSWorkspace), sharedWorkspace];
        let calm: Bool = msg_send![&space, accessibilityDisplayShouldReduceMotion];
        calm.as_bool()
    }
}

/// Something that changed, and whether the page is light there.
#[derive(Clone, Copy)]
pub struct Part {
    pub at: Frame,
    pub light: bool,
}

struct Target {
    /// Holds the others, and is seen only while it runs.
    all: Retained<AnyObject>,
    edges: Vec<Retained<AnyObject>>,
    corners: Vec<Retained<AnyObject>>,
    /// Holds the strokes of the line that sweeps.
    line: Retained<AnyObject>,
    sweep: Vec<Retained<AnyObject>>,
    runs: Option<(Frame, Instant)>,
}

/// As many frames as there may be at once, used in turn.
pub struct Targets {
    list: Vec<Target>,
    next: usize,
}

impl Targets {
    /// Puts `most` frames, none seen yet, on top of what `root` has.
    ///
    /// # Safety
    /// On the main thread, with a CALayer.
    pub unsafe fn new(root: &AnyObject, most: usize) -> Targets {
        // SAFETY: as the caller says; CoreAnimation's own messages.
        let target = || unsafe {
            let hidden = |on: &AnyObject| -> Retained<AnyObject> {
                let layer: Retained<AnyObject> = msg_send_id![class!(CALayer), layer];
                let _: () = msg_send![&layer, setOpacity: 0.0f32];
                let _: () = msg_send![on, addSublayer: &*layer];
                layer
            };
            let strokes = |on: &AnyObject, n: usize| -> Vec<Retained<AnyObject>> {
                (0..n)
                    .map(|_| {
                        let layer: Retained<AnyObject> = msg_send_id![class!(CAShapeLayer), layer];
                        let _: () = msg_send![&layer, setFillColor: Color(std::ptr::null_mut())];
                        let _: () = msg_send![on, addSublayer: &*layer];
                        layer
                    })
                    .collect()
            };
            let all = hidden(root);
            let (edges, corners) = (strokes(&all, EDGES.len()), strokes(&all, CORNERS.len()));
            let line = hidden(&all);
            let sweep = strokes(&line, SWEEP.len());
            Target { all, edges, corners, line, sweep, runs: None }
        };
        Targets { list: (0..most).map(|_| target()).collect(), next: 0 }
    }

    /// Shuts a frame on each of `parts`. What still has one keeps that.
    ///
    /// # Safety
    /// On the main thread, in a transaction without actions of its own.
    pub unsafe fn shut_on(&mut self, parts: &[Part]) {
        let (now, calm) = (Instant::now(), calm());
        for part in parts.iter().take(self.list.len()) {
            if self.list.iter().any(|t| t.runs.is_some_and(|(at, since)| at == part.at && now - since < Duration::from_secs_f64(ENDS))) {
                continue;
            }
            let target = &mut self.list[self.next];
            target.runs = Some((part.at, now));
            // SAFETY: as the caller says.
            unsafe { target.run(*part, calm) };
            self.next = (self.next + 1) % self.list.len();
        }
    }
}

impl Target {
    unsafe fn run(&self, Part { at: end, light }: Part, calm: bool) {
        let large = usize::from(end.w.min(end.h) >= SMALL);
        // SAFETY: as the caller says; CoreAnimation's own messages. The
        // animations end by themselves, and nothing is seen then.
        unsafe {
            for (layers, strokes) in [(&self.edges, &EDGES[..]), (&self.corners, &CORNERS[..]), (&self.sweep, &SWEEP[..])] {
                for (layer, stroke) in layers.iter().zip(strokes) {
                    let (rgb, alpha) = stroke.inks[usize::from(light)];
                    let part = |shift: u32| f64::from(rgb >> shift & 0xFF) / 255.0;
                    let ink: Retained<AnyObject> =
                        msg_send_id![class!(NSColor), colorWithSRGBRed: part(16), green: part(8), blue: part(0), alpha: alpha];
                    // The layer keeps the CGColor.
                    let of: Color = msg_send![&ink, CGColor];
                    let _: () = msg_send![layer, setStrokeColor: of];
                    let _: () = msg_send![layer, setLineWidth: stroke.widths[large]];
                }
            }
            let steps: Vec<_> = (0..=STEPS).map(|n| lines(on_the_way(end, n as f64 / STEPS as f64))).collect();
            let corners: Vec<_> = steps.iter().map(|(corners, _)| Lines::new(corners)).collect();
            let edges: Vec<_> = steps.iter().map(|(_, edges)| Lines::new(edges)).collect();
            for (layers, paths) in [(&self.edges, &edges), (&self.corners, &corners)] {
                let values = list();
                for path in paths {
                    // A CGPath is an object to a list, which keeps it.
                    let _: () = msg_send![&values, addObject: path.0.0.cast::<AnyObject>()];
                }
                for layer in layers {
                    let _: () = msg_send![layer, setPath: paths[STEPS].0];
                    let _: () = msg_send![layer, removeAllAnimations];
                    if !calm {
                        goes(layer, "path", &values, None, SHUT);
                    }
                }
            }
            let _: () = msg_send![&self.line, removeAllAnimations];
            if calm {
                let fades = numbers(&[0.0, 1.0, 1.0, 0.0]);
                return goes(&self.all, "opacity", &fades, Some(&[0.0, COMES_CALMLY, 0.8, 1.0]), 1.0);
            }
            let across = Lines::new(&[[(end.x + INSET, 0.0), ((end.x + end.w - INSET).max(end.x + INSET), 0.0)]]);
            for layer in &self.sweep {
                let _: () = msg_send![layer, setPath: across.0];
            }
            let [from, to] = [SHUT, SWEPT].map(|t| t / ENDS);
            let (top, bottom) = (end.y + end.h, end.y);
            goes(&self.line, "position.y", &numbers(&[top, top, bottom, bottom]), Some(&[0.0, from, to, 1.0]), ENDS);
            let seen = numbers(&[0.0, 0.0, 1.0, 1.0, 0.0, 0.0]);
            goes(&self.line, "opacity", &seen, Some(&[0.0, from, from + 0.001, to, to + 0.001, 1.0]), ENDS);
            let fade = FADES / ENDS;
            let half = (1.0 + fade) / 2.0;
            goes(&self.all, "opacity", &numbers(&[0.0, 1.0, 1.0, 0.75, 0.0]), Some(&[0.0, COMES / ENDS, fade, half, 1.0]), ENDS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64, w: f64, h: f64) -> Frame {
        Frame { x, y, w, h }
    }

    #[test]
    fn it_ends_on_just_what_changed_and_begins_as_a_square_around_it() {
        for end in [at(200.0, 300.0, 100.0, 40.0), at(0.0, 0.0, 1300.0, 700.0), at(9.0, 9.0, 4.0, 4.0)] {
            assert_eq!(on_the_way(end, 1.0), end);
            let first = on_the_way(end, 0.0);
            assert!(first.w == first.h && first.w > end.w, "{first:?}");
            assert_eq!((first.x + first.w / 2.0, first.y + first.h / 2.0), (end.x + end.w / 2.0, end.y + end.h / 2.0));
        }
        assert_eq!(on_the_way(at(0.0, 0.0, 100.0, 40.0), 0.0).w, 340.0);
        assert_eq!(on_the_way(at(0.0, 0.0, 1400.0, 40.0), 0.0).w, 1424.0);
    }

    #[test]
    fn corners_do_not_cross() {
        for f in [at(0.0, 0.0, 4.0, 4.0), at(0.0, 0.0, 34.0, 20.0), at(0.0, 0.0, 900.0, 40.0), at(0.0, 0.0, 900.0, 600.0)] {
            let (c, _) = lines(f);
            assert!(c[0][0].0 <= c[1][0].0 && c[3][2].1 <= c[0][2].1, "{f:?}");
        }
    }

    #[test]
    fn what_still_has_a_frame_gets_no_other() {
        // SAFETY: layers in no window.
        unsafe {
            let root: Retained<AnyObject> = msg_send_id![class!(CALayer), layer];
            let mut targets = Targets::new(&root, 2);
            let part = |x| Part { at: at(x, 100.0, 50.0, 50.0), light: true };
            targets.shut_on(&[part(100.0)]);
            targets.shut_on(&[part(100.0)]);
            assert_eq!(targets.next, 1);
            targets.shut_on(&[part(100.0), part(300.0)]);
            assert_eq!(targets.next, 0);
            let animated: Option<Retained<AnyObject>> = msg_send_id![&targets.list[0].all, animationForKey: &*nsstring("opacity")];
            assert!(animated.is_some());
        }
    }
}
