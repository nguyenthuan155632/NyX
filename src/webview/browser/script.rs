//! The scripts NyX runs in a page.

use super::*;

/// Selects nothing any more, in the frames of the page's own site too. A
/// caret stays: a field without it takes no key, though it has the focus.
/// What is selected in a text field is no part of the selection told, and
/// ends in a caret where it began: a search goes on from there.
pub(in crate::webview) const DESELECT: &str = r#"(() => {
  const drop = (d) => {
    const s = d.getSelection();
    if (s && !s.isCollapsed) s.removeAllRanges();
    const a = d.activeElement;
    if (typeof a?.selectionStart === "number" && a.selectionStart !== a.selectionEnd) a.setSelectionRange(a.selectionStart, a.selectionStart);
    for (const f of d.querySelectorAll("iframe, frame")) if (f.contentDocument) drop(f.contentDocument);
  };
  drop(document);
  return "";
})()"#;

/// Notes where the caret is in the field or the editor that has the focus, or
/// what is selected there and from which end.
/// WebKit forgets that of an editor once the page has not the keys, and puts
/// it at the very start when they come back.
pub(super) const KEEP_CARET: &str = r#"(() => {
  let d = document;
  while (d.activeElement?.contentDocument) d = d.activeElement.contentDocument;
  const a = d.activeElement, s = d.getSelection();
  let kept = null;
  if (a?.isContentEditable) kept = s?.rangeCount ? { a, range: s.getRangeAt(0).cloneRange(), back: s.anchorNode !== s.getRangeAt(0).startContainer || s.anchorOffset !== s.getRangeAt(0).startOffset } : null;
  else if (typeof a?.selectionStart === "number") kept = { a, from: a.selectionStart, to: a.selectionEnd, way: a.selectionDirection, long: a.value.length };
  globalThis.__nyxCaret = kept;
  return "";
})()"#;

/// Puts the caret back where `KEEP_CARET` found it, if the focus is still
/// there and the text too.
pub(super) const PUT_CARET: &str = r#"(() => {
  const k = globalThis.__nyxCaret;
  globalThis.__nyxCaret = null;
  let d = document;
  while (d.activeElement?.contentDocument) d = d.activeElement.contentDocument;
  if (!k || d.activeElement !== k.a) return "";
  // A match outside the frame took the keys to where it is.
  if (d !== document) d.defaultView.focus();
  if (!k.range) {
    if (k.a.value.length === k.long) k.a.setSelectionRange(k.from, k.to, k.way);
  } else if (k.a.contains(k.range.startContainer) && k.a.contains(k.range.endContainer)) {
    const { startContainer: from, startOffset: at, endContainer: to, endOffset: end } = k.range;
    if (k.back) d.getSelection().setBaseAndExtent(to, end, from, at);
    else d.getSelection().setBaseAndExtent(from, at, to, end);
  }
  return "";
})()"#;

/// NyX's content world: WebKit gives the same one for the same name.
pub(super) fn world() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get("WKContentWorld")?;
    // SAFETY: on the main thread; there from macOS 11.
    unsafe { msg_send_id![class, worldWithName: &*nsstring(WORLD)] }
}

/// Counts the matches of a text in what can be seen of the page, as WebKit
/// finds them, and which one is selected: `[at, count]`. WebKit does not say
/// either. It does not see into frames and shadow trees, and gives up on a
/// page that takes long. One more than `most` stands for all above it.
const COUNT: &str = r####"((want, most) => {
  // Each character in lower case, and the letter under its marks: a plain
  // letter asked for finds one with marks, and not the other way round.
  const bare = new Map([["\u0111", "d"], ["\u00f8", "o"], ["\u0142", "l"], ["\u2018", "'"], ["\u2019", "'"], ["\u201c", '"'], ["\u201d", '"']]);
  const known = new Map();
  const letter = (c) => {
    if (known.has(c)) return known.get(c);
    const low = c.toLowerCase().length === c.length ? c.toLowerCase() : c;
    const base = bare.get(low) || low.normalize("NFD").replace(/[\u0300-\u036f]/g, "");
    const pair = [/['"]/.test(base) ? base : low, base.length === low.length ? base : low];
    known.set(c, pair);
    return pair;
  };
  const fold = (s) => {
    s = s.normalize("NFC").replace(/[\s\u00a0]+/g, " ");
    if (/^[\x00-\x7f]*$/.test(s)) return [s.toLowerCase(), s.toLowerCase()];
    const pairs = Array.from(s, letter);
    return [pairs.map((p) => p[0]).join(""), pairs.map((p) => p[1]).join("")];
  };
  const [exact, plain] = fold(want);
  if (!plain || !document.body) return "[null,0]";
  const until = performance.now() + 300;
  const picked = getSelection();
  const from = picked && picked.rangeCount ? picked.getRangeAt(0) : null;
  const seen = new Map();
  // The block an element's text is in, or null when it cannot be seen.
  const block = (el) => {
    if (seen.has(el)) return seen.get(el);
    const style = getComputedStyle(el);
    const shown = el.checkVisibility ? el.checkVisibility({ visibilityProperty: true }) : style.visibility === "visible" && el.getClientRects().length > 0;
    let at = el;
    while (at.parentElement && /^(inline|contents)$/.test(getComputedStyle(at).display)) at = at.parentElement;
    seen.set(el, shown ? at : null);
    return shown ? at : null;
  };
  let text = "", marked = "", last = null, start = -1, n = 0;
  const add = ([m, t]) => {
    marked += m;
    text += t;
  };
  const all = NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT;
  const walk = document.createTreeWalker(document.body, all, (node) => (node.nodeName === "SELECT" ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT));
  while (walk.nextNode()) {
    if (++n % 512 === 0 && (performance.now() > until || text.length > 2e7)) return "[null,null]";
    const node = walk.currentNode;
    if (node.nodeType === 1) {
      if (node.nodeName === "BR") add(["\n", "\n"]);
      const typed = node.nodeName === "TEXTAREA" || (node.nodeName === "INPUT" && /^(text|search|url|tel|email|number)$/.test(node.type));
      if (typed && node.value && block(node)) {
        add(["\n", "\n"]);
        // What is selected in a field is, to the page, the place it stands in.
        const inside = from && node === document.activeElement && from.startContainer.childNodes[from.startOffset] === node;
        if (inside && node.selectionStart !== null) start = text.length + fold(node.value.slice(0, node.selectionStart))[1].length;
        add(fold(node.value));
        add(["\n", "\n"]);
      }
      continue;
    }
    const parent = node.parentElement;
    if (!parent || parent.nodeName === "TEXTAREA") continue;
    const here = block(parent);
    if (!here) continue;
    if (here !== last) add(["\n", "\n"]);
    last = here;
    if (from && from.startContainer === node) start = text.length + fold(node.data.slice(0, from.startOffset))[1].length;
    add(fold(node.data));
  }
  const fits = (i) => {
    for (let k = 0; k < plain.length; k++) if (exact[k] !== plain[k] && marked[i + k] !== exact[k]) return false;
    return true;
  };
  let count = 0, at = null;
  for (let i = text.indexOf(plain); i >= 0 && count <= most; ) {
    const hit = fits(i);
    if (hit) count++;
    if (hit && i === start && count <= most) at = count;
    i = text.indexOf(plain, i + (hit ? plain.length : 1));
  }
  return JSON.stringify([at, count]);
})"####;

pub(in crate::webview) fn count_script(text: &str) -> String {
    format!("{COUNT}({}, {MOST_COUNTED})", serde_json::Value::from(text))
}

/// What `COUNT` answered, unless WebKit found otherwise: then a match is
/// where the script does not look, and its count is wrong.
pub(in crate::webview) fn matches_of(counted: Result<String, String>, matched: bool) -> (Option<u32>, Option<u32>) {
    let (at, count): (Option<u32>, Option<u32>) =
        counted.ok().and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
    if count.is_some_and(|n| (n > 0) == matched) { (at, count) } else { (None, None) }
}

const SOURCE_OF: &str = r#"((most) => {
  const type = document.doctype ? new XMLSerializer().serializeToString(document.doctype) + "\n" : "";
  const html = (type + (document.documentElement?.outerHTML ?? "")).slice(0, most);
  // Half a character would leave no text at all.
  return html.toWellFormed ? html.toWellFormed() : html.replace(/[\ud800-\udbff]$/, "");
})"#;

pub(in crate::webview) fn source_script() -> String {
    format!("{SOURCE_OF}({MAX_SOURCE})")
}

/// Runs `script` in NyX's content world of the page in `view`, and hands
/// what `Browser::eval` answers to `then`.
pub(super) fn run(view: &AnyObject, script: &str, gesture: bool, then: impl FnOnce(Result<String, String>) + 'static) {
    let Some(world) = world() else {
        return then(Err("WebKit has no content worlds".into()));
    };
    let then = Cell::new(Some(then));
    let done = RcBlock::new(move |value: *mut AnyObject, error: *mut AnyObject| {
        // SAFETY: WebKit passes the script's value and an NSError, either
        // of them nil, alive during the call.
        let result = unsafe {
            match error.as_ref() {
                Some(error) => Err(error_text(error)),
                None => Ok(value.as_ref().and_then(ns_text).unwrap_or_default()),
            }
        };
        if let Some(then) = then.take() {
            then(result);
        }
    });
    // SAFETY: on the main thread; a nil frame is the main one, and WebKit
    // copies the block, whose two arguments are objects.
    unsafe {
        let quiet = sel!(_evaluateJavaScript:withSourceURL:inFrame:inContentWorld:withUserGesture:completionHandler:);
        let known: bool = !gesture && msg_send![view, respondsToSelector: quiet];
        if known {
            let _: () = msg_send![
                view,
                _evaluateJavaScript: &*nsstring(script),
                withSourceURL: std::ptr::null::<AnyObject>(),
                inFrame: std::ptr::null::<AnyObject>(),
                inContentWorld: &*world,
                withUserGesture: Bool::NO,
                completionHandler: &*done
            ];
            return;
        }
        let _: () = msg_send![
            view,
            evaluateJavaScript: &*nsstring(script),
            inFrame: std::ptr::null::<AnyObject>(),
            inContentWorld: &*world,
            completionHandler: &*done
        ];
    }
}

/// How long the page has between two parts of a step: enough to draw what the
/// first one did, as it has between the moves of a real mouse.
const PARTS: Duration = Duration::from_millis(20);

/// The same for a script that may go on in parts (see `page.js`): `then` hears
/// of the last.
pub(super) fn run_on(view: Retained<AnyObject>, script: &str, gesture: bool, then: Box<dyn FnOnce(Result<String, String>)>) {
    let same = view.clone();
    run(&view, script, gesture, move |result| match result.as_deref().ok().and_then(crate::pagescript::go_on) {
        Some(next) => {
            let did = result.is_ok_and(|json| crate::pagescript::did(&json));
            let then = move |result: Result<String, String>| then(result.or_else(|e| if did { Ok(crate::pagescript::DONE.into()) } else { Err(e) }));
            after(PARTS, move || run_on(same, &next, gesture, Box::new(then)))
        }
        None => then(result),
    });
}

/// Has `work` done on the main thread, where this is called, after `time`.
fn after(time: Duration, work: impl FnOnce() + 'static) {
    #[repr(C)]
    struct Queue([u8; 0]);
    unsafe extern "C" {
        static _dispatch_main_q: Queue;
        fn dispatch_time(from: u64, by: i64) -> u64;
        fn dispatch_after_f(when: u64, queue: *const Queue, context: *mut c_void, work: extern "C" fn(*mut c_void));
    }
    type Work = Box<dyn FnOnce()>;
    extern "C" fn run(context: *mut c_void) {
        // SAFETY: the box made below, given back once.
        let work = unsafe { Box::from_raw(context.cast::<Work>()) };
        work();
    }
    let work: Box<Work> = Box::new(Box::new(work));
    // SAFETY: libdispatch's own functions; the main queue calls `run` once, on
    // the main thread, with the box.
    unsafe { dispatch_after_f(dispatch_time(0, time.as_nanos() as i64), &raw const _dispatch_main_q, Box::into_raw(work).cast(), run) };
}

/// What an NSError says; for a script that threw, what it threw.
pub(super) unsafe fn error_text(error: &AnyObject) -> String {
    // SAFETY: the caller passes an NSError; its user info is a dictionary
    // or nil.
    unsafe {
        let info: Option<Retained<AnyObject>> = msg_send_id![error, userInfo];
        let thrown: Option<Retained<AnyObject>> =
            info.and_then(|info| msg_send_id![&info, objectForKey: &*nsstring("WKJavaScriptExceptionMessage")]);
        if let Some(text) = thrown.and_then(|t| ns_text(&t)) {
            return text;
        }
        let text: Option<Retained<AnyObject>> = msg_send_id![error, localizedDescription];
        text.and_then(|t| ns_text(&t)).unwrap_or_default()
    }
}
