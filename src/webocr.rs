//! The words in a picture of a page, recognised by the Mac's own Vision
//! framework. Nothing is downloaded and nothing leaves the Mac.
//!
//! The framework is opened with `dlopen` the first time it is asked for, as
//! WebKit is, so launching NyX costs nothing more.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use nyx_sight::Image;
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{class, msg_send, msg_send_id, sel};

use crate::webview::{Frame, ns_text, nsstring};

/// How long a picture is read at the most. The first one after the Mac
/// started takes the longest.
const MOST: Duration = Duration::from_secs(15);
/// Below this Vision says itself that it guessed.
const SURE: f32 = 0.5;
/// How many regions of a page are remembered.
const KEPT: usize = 8;
/// What is looked for besides the page's own language.
const LANGUAGES: [&str; 3] = ["en", "vi", "ja"];

/// A line of text in a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    /// Left, top, width and height, in the picture's own dots.
    pub area: [f64; 4],
    pub sure: bool,
}

/// What was read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text {
    pub lines: Vec<Line>,
    /// The languages looked for that this Mac does not know.
    pub unknown: Vec<String>,
}

/// What was read of a page so far, by the pixels it was read from.
#[derive(Clone, Default)]
pub struct Known(Arc<Mutex<VecDeque<(u64, Text)>>>);

impl std::fmt::Debug for Known {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Known")
    }
}

impl PartialEq for Known {
    fn eq(&self, other: &Known) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Known {
    /// The text in `image`, read only when it was not before. `language`: the
    /// page's own, as it says.
    pub fn read(&self, image: &Image, language: Option<&str>) -> Result<Text, String> {
        self.read_with(image, language, recognise)
    }

    fn read_with(&self, image: &Image, language: Option<&str>, read: impl FnOnce(&Image, &[String]) -> Result<Text, String>) -> Result<Text, String> {
        let wanted = wanted(language);
        let mut hasher = DefaultHasher::new();
        (image.width, image.height, &image.rgb, &wanted).hash(&mut hasher);
        let key = hasher.finish();
        let kept = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, text)) = kept().iter().find(|(k, _)| *k == key) {
            return Ok(text.clone());
        }
        let text = read(image, &wanted)?;
        let mut kept = kept();
        if kept.len() == KEPT {
            kept.pop_front();
        }
        kept.push_back((key, text.clone()));
        Ok(text)
    }
}

/// The languages to look for, the page's own first.
fn wanted(language: Option<&str>) -> Vec<String> {
    let fits = |l: &&str| (2..=12).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let own = language.filter(fits).map(str::to_string);
    let others = LANGUAGES.iter().map(|l| l.to_string());
    let mut all: Vec<String> = Vec::new();
    for language in own.into_iter().chain(others) {
        if !all.iter().any(|l| main_part(l) == main_part(&language)) {
            all.push(language);
        }
    }
    all
}

/// `zh` of `zh-Hant`.
fn main_part(language: &str) -> String {
    language.split('-').next().unwrap_or_default().to_ascii_lowercase()
}

/// Which of the languages `known` to Vision `wanted` stands for: the same one,
/// else one with the same main part.
fn named<'a>(wanted: &str, known: &'a [String]) -> Option<&'a String> {
    // Chinese is told apart by how it is written, not by where.
    let wanted = match wanted.to_ascii_lowercase().as_str() {
        "zh-tw" | "zh-hk" | "zh-mo" => "zh-Hant",
        "zh" | "zh-cn" | "zh-sg" => "zh-Hans",
        _ => wanted,
    };
    let same = known.iter().find(|k| k.eq_ignore_ascii_case(wanted));
    same.or_else(|| known.iter().find(|k| main_part(k) == main_part(wanted)))
}

fn vision() -> bool {
    static LOADED: OnceLock<bool> = OnceLock::new();
    *LOADED.get_or_init(|| {
        let path = c"/System/Library/Frameworks/Vision.framework/Vision";
        // SAFETY: a system framework, opened by its full path.
        let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_LAZY) };
        !handle.is_null() && AnyClass::get("VNRecognizeTextRequest").is_some()
    })
}

/// A request on its way to who may stop it.
struct Asked(Retained<AnyObject>);

// SAFETY: a VNRequest; `cancel`, the one thing done to it from another thread,
// is made for that.
unsafe impl Send for Asked {}

/// Reads `image` on a thread of its own, for `MOST` at the most. Not to be
/// called on the main thread.
fn recognise(image: &Image, wanted: &[String]) -> Result<Text, String> {
    let png = image.to_png().map_err(|e| e.to_string())?;
    let (width, height, wanted) = (f64::from(image.width), f64::from(image.height), wanted.to_vec());
    let (tx, rx) = mpsc::channel();
    let (asks, asked) = mpsc::channel();
    let work = move || {
        let read = autoreleasepool(|_| read_png(&png, (width, height), &wanted, |request| drop(asks.send(request))));
        let _ = tx.send(read);
    };
    std::thread::Builder::new().name("nyx-web-ocr".into()).spawn(work).map_err(|e| e.to_string())?;
    rx.recv_timeout(MOST).unwrap_or_else(|_| {
        if let Ok(Asked(request)) = asked.try_recv() {
            // SAFETY: a message every VNRequest answers, from any thread.
            unsafe {
                let _: () = msg_send![&request, cancel];
            }
        }
        Err(format!("the picture was not read within {} s", MOST.as_secs()))
    })
}

fn array(of: &[Retained<AnyObject>]) -> Retained<AnyObject> {
    // SAFETY: Foundation's messages; the array holds what is added.
    unsafe {
        let all: Retained<AnyObject> = msg_send_id![class!(NSMutableArray), array];
        for one in of {
            let _: () = msg_send![&all, addObject: &**one];
        }
        all
    }
}

fn read_png(png: &[u8], (width, height): (f64, f64), wanted: &[String], asks: impl FnOnce(Asked)) -> Result<Text, String> {
    const NONE: &str = "this Mac cannot recognise text in pictures";
    if !vision() {
        return Err(NONE.into());
    }
    let (Some(handlers), Some(requests)) = (AnyClass::get("VNImageRequestHandler"), AnyClass::get("VNRecognizeTextRequest")) else {
        return Err(NONE.into());
    };
    // SAFETY: Vision's and Foundation's messages with the argument types they
    // declare; those not in every macOS are asked for first. All objects stay
    // on this thread but the request (see `Asked`).
    unsafe {
        let request: Retained<AnyObject> = msg_send_id![requests, new];
        let known: Vec<String> = {
            let tells: bool = msg_send![&request, respondsToSelector: sel!(supportedRecognitionLanguagesAndReturnError:)];
            let list: Option<Retained<AnyObject>> =
                if tells { msg_send_id![&request, supportedRecognitionLanguagesAndReturnError: std::ptr::null_mut::<*mut AnyObject>()] } else { None };
            list.map(|list| texts(&list)).unwrap_or_default()
        };
        let mut unknown = Vec::new();
        let mut use_these: Vec<&String> = Vec::new();
        for language in wanted {
            match named(language, &known) {
                Some(name) if !use_these.contains(&name) => use_these.push(name),
                Some(_) => {}
                None => unknown.push(language.clone()),
            }
        }
        if !use_these.is_empty() {
            let names: Vec<Retained<AnyObject>> = use_these.iter().map(|name| nsstring(name)).collect();
            let _: () = msg_send![&request, setRecognitionLanguages: &*array(&names)];
        }
        // The accurate one.
        let _: () = msg_send![&request, setRecognitionLevel: 0isize];
        let _: () = msg_send![&request, setUsesLanguageCorrection: Bool::YES];
        let detects: bool = msg_send![&request, respondsToSelector: sel!(setAutomaticallyDetectsLanguage:)];
        if detects {
            let _: () = msg_send![&request, setAutomaticallyDetectsLanguage: Bool::YES];
        }
        asks(Asked(request.clone()));
        let data: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithBytes: png.as_ptr().cast::<c_void>(), length: png.len()];
        let options: Retained<AnyObject> = msg_send_id![class!(NSDictionary), dictionary];
        let alloc: Allocated<AnyObject> = msg_send_id![handlers, alloc];
        let handler: Retained<AnyObject> = msg_send_id![alloc, initWithData: &*data, options: &*options];
        let done: bool = msg_send![&handler, performRequests: &*array(std::slice::from_ref(&request)), error: std::ptr::null_mut::<*mut AnyObject>()];
        let results: Option<Retained<AnyObject>> = msg_send_id![&request, results];
        let Some(results) = results.filter(|_| done) else { return Err("this Mac could not read the picture".into()) };
        let count: usize = msg_send![&results, count];
        let mut lines = Vec::new();
        for i in 0..count {
            let found: Retained<AnyObject> = msg_send_id![&results, objectAtIndex: i];
            let best: Retained<AnyObject> = msg_send_id![&found, topCandidates: 1usize];
            let best: Option<Retained<AnyObject>> = msg_send_id![&best, firstObject];
            let Some(best) = best else { continue };
            let text: Retained<AnyObject> = msg_send_id![&best, string];
            let sure: f32 = msg_send![&best, confidence];
            // Shares of the picture, counted from the bottom left.
            let at: Frame = msg_send![&found, boundingBox];
            let area = [at.x * width, (1.0 - at.y - at.h) * height, at.w * width, at.h * height];
            lines.extend(ns_text(&text).map(|text| Line { text, area, sure: sure >= SURE }));
        }
        Ok(Text { lines: in_order(lines), unknown })
    }
}

/// The strings of an NSArray.
fn texts(list: &AnyObject) -> Vec<String> {
    // SAFETY: the caller passes an NSArray; what is no string is left out.
    unsafe {
        let count: usize = msg_send![list, count];
        (0..count)
            .filter_map(|i| {
                let one: Retained<AnyObject> = msg_send_id![list, objectAtIndex: i];
                ns_text(&one)
            })
            .collect()
    }
}

/// From the top down, and those beside each other from the left.
fn in_order(mut lines: Vec<Line>) -> Vec<Line> {
    let middle = |l: &Line| l.area[1] + l.area[3] / 2.0;
    lines.sort_by(|a, b| middle(a).total_cmp(&middle(b)));
    let mut out: Vec<Line> = Vec::with_capacity(lines.len());
    let mut row = 0;
    // Where the one stood that was found first, wherever it went in its row.
    let mut first: Option<(f64, f64)> = None;
    for line in lines {
        let beside = first.is_some_and(|(at, height)| middle(&line) - at < height.min(line.area[3]) / 2.0);
        if !beside {
            row = out.len();
            first = Some((middle(&line), line.area[3]));
        }
        let at = out[row..].iter().position(|l| l.area[0] > line.area[0]).map_or(out.len(), |n| row + n);
        out.insert(at, line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, area: [f64; 4]) -> Line {
        Line { text: text.into(), area, sure: true }
    }

    #[test]
    fn the_same_pixels_are_read_once() {
        let known = Known::default();
        let image = |colour: u8| Image { width: 2, height: 1, rgb: vec![colour; 6] };
        let mut runs = 0;
        let mut read = |known: &Known, colour: u8, language: Option<&str>| {
            let text = known.read_with(&image(colour), language, |_, _| {
                runs += 1;
                Ok(Text { lines: vec![line(&colour.to_string(), [0.0; 4])], unknown: Vec::new() })
            });
            (text.unwrap().lines[0].text.clone(), runs)
        };
        assert_eq!(read(&known, 1, None), ("1".into(), 1));
        assert_eq!(read(&known, 1, None), ("1".into(), 1));
        assert_eq!(read(&known.clone(), 1, None), ("1".into(), 1));
        assert_eq!(read(&known, 2, None), ("2".into(), 2));
        // Looked at for another language it may say something else.
        assert_eq!(read(&known, 1, Some("fr")), ("1".into(), 3));
        // Only the last few are kept.
        for colour in 10..10 + KEPT as u8 {
            read(&known, colour, None);
        }
        assert_eq!(read(&known, 1, None).1, 4 + KEPT);
    }

    #[test]
    fn what_failed_is_tried_again() {
        let (known, image) = (Known::default(), Image { width: 1, height: 1, rgb: vec![0; 3] });
        assert!(known.read_with(&image, None, |_, _| Err("no".into())).is_err());
        assert!(known.read_with(&image, None, |_, _| Ok(Text::default())).is_ok());
    }

    #[test]
    fn the_language_of_the_page_comes_first() {
        assert_eq!(wanted(None), ["en", "vi", "ja"]);
        assert_eq!(wanted(Some("vi-VN")), ["vi-VN", "en", "ja"]);
        assert_eq!(wanted(Some("fr")), ["fr", "en", "vi", "ja"]);
        assert_eq!(wanted(Some("a page's own words")), ["en", "vi", "ja"]);
    }

    #[test]
    fn a_language_is_the_one_the_mac_has_for_it() {
        let known: Vec<String> = ["en-US", "en-GB", "zh-Hans", "zh-Hant", "ja-JP", "vi-VT"].map(String::from).to_vec();
        let named = |l: &str| named(l, &known).map(String::as_str);
        assert_eq!(named("en-gb"), Some("en-GB"));
        assert_eq!(named("en"), Some("en-US"));
        assert_eq!(named("vi-VN"), Some("vi-VT"));
        assert_eq!(named("zh-TW"), Some("zh-Hant"));
        assert_eq!(named("zh"), Some("zh-Hans"));
        assert_eq!(named("el"), None);
    }

    #[test]
    fn lines_come_from_the_top_and_from_the_left() {
        let lines = vec![line("d", [0.0, 40.0, 50.0, 20.0]), line("b", [60.0, 2.0, 50.0, 20.0]), line("c", [120.0, 0.0, 50.0, 20.0]), line("a", [0.0, 4.0, 50.0, 20.0])];
        assert_eq!(in_order(lines).iter().map(|l| l.text.as_str()).collect::<String>(), "abcd");
    }

    #[test]
    fn a_row_is_known_by_the_line_that_was_there_first() {
        // Each stands a bit lower than the one before, and further left.
        let lines = vec![line("c", [40.0, 0.0, 10.0, 20.0]), line("b", [20.0, 8.0, 10.0, 20.0]), line("a", [0.0, 16.0, 10.0, 20.0])];
        assert_eq!(in_order(lines).iter().map(|l| l.text.as_str()).collect::<String>(), "bca");
    }
}
