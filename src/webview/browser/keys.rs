//! The keys and clicks a page is offered, and who gets them.

use super::*;

/// The editing command of a key press with ⌘, as an Edit menu has it. NyX
/// has no such menu, and WebKit leaves these to it.
pub(in crate::webview) fn edit_action(chars: &str, cmd: bool, shift: bool, option: bool, ctrl: bool) -> Option<&'static str> {
    if !cmd || option || ctrl {
        return None;
    }
    match (chars.to_lowercase().as_str(), shift) {
        ("c", false) => Some("copy:"),
        ("x", false) => Some("cut:"),
        ("v", false) => Some("paste:"),
        ("a", false) => Some("selectAll:"),
        ("z", false) => Some("undo:"),
        ("z", true) => Some("redo:"),
        _ => None,
    }
}

/// A key press as the filter asks about it.
pub(in crate::webview) struct Press {
    pub(in crate::webview) chars: String,
    pub(in crate::webview) cmd: bool,
    pub(in crate::webview) shift: bool,
    pub(in crate::webview) option: bool,
    pub(in crate::webview) ctrl: bool,
    /// AppKit's `keyCode`, and whether the key is held down.
    pub(in crate::webview) code: u16,
    pub(in crate::webview) repeat: bool,
    /// When it was, in seconds since the Mac started.
    pub(in crate::webview) at: f64,
}

/// The characters a key press is known by: for a shortcut those NyX finds
/// it by in a terminal too (see `input::shortcut_key_of`), or a layout
/// without Latin letters, and one that is another under ⌘, would have other
/// shortcuts here. `with_all` and `without`: AppKit's `characters` and
/// `charactersIgnoringModifiers`; `code`: its `keyCode`.
pub(super) fn key_chars(with_all: &str, without: String, code: u16, cmd: bool, option: bool) -> String {
    // Return, Delete, the arrows and the like are no character.
    let named = without.chars().any(|c| c.is_control() || matches!(c, '\u{f700}'..='\u{f8ff}'));
    if !cmd || named {
        return without;
    }
    let physical = PhysicalKey::from_scancode(code.into());
    input::shortcut_key_of(Some(with_all), &Key::Character(without.as_str().into()), physical, option).unwrap_or(without)
}

/// `None` for an event that is no key going down: it has no characters.
pub(in crate::webview) unsafe fn press(event: *mut AnyObject) -> Option<Press> {
    // SAFETY: the caller passes the NSEvent AppKit gave it; its characters
    // are read only from a key event, as AppKit demands.
    unsafe {
        let event = event.as_ref()?;
        let kind: usize = msg_send![event, type];
        if kind != KEY_DOWN {
            return None;
        }
        let chars: Option<Retained<AnyObject>> = msg_send_id![event, charactersIgnoringModifiers];
        let chars = chars.and_then(|c| ns_text(&c)).unwrap_or_default();
        let with_all: Option<Retained<AnyObject>> = msg_send_id![event, characters];
        let with_all = with_all.and_then(|c| ns_text(&c)).unwrap_or_default();
        let code: u16 = msg_send![event, keyCode];
        let flags: usize = msg_send![event, modifierFlags];
        let (cmd, option) = (flags & COMMAND != 0, flags & OPTION != 0);
        Some(Press {
            chars: key_chars(&with_all, chars, code, cmd, option),
            cmd,
            shift: flags & SHIFT != 0,
            option,
            ctrl: flags & CONTROL != 0,
            code,
            repeat: msg_send![event, isARepeat],
            at: msg_send![event, timestamp],
        })
    }
}

/// Gives a key press to NyX, its page or nobody (see `LastPress::decide`).
/// True when it is the page's: only then may WebKit see it.
unsafe fn is_the_pages(this: &AnyObject, press: &Press, event: *mut AnyObject) -> bool {
    let Some((pane, composing)) = entry(this, |e| (e.pane, e.composing)) else {
        return true;
    };
    // On the whole screen there is no NyX to take any, and Esc is the way back.
    match goes_to(pane, press, leaves_composition(composing, press.cmd) && !has_whole_screen(this)) {
        To::Nyx => {
            // SAFETY: as the caller promises.
            unsafe { hand_over(this, event) };
            false
        }
        To::Nobody => false,
        To::Page { first } => {
            if first && press.chars == "\u{1b}" {
                // It ends the composition; an input method that goes on
                // composing says so again.
                entry(this, |e| e.composing = false);
            }
            if first && !press.repeat {
                entry(this, |e| e.full.by_person = true);
            }
            if first && !press.repeat && PRESSES.contains(&press.code) {
                entry(this, |e| e.forms.touched = true);
                push(Event::Pressed(pane));
            }
            true
        }
    }
}

/// Who gets `press`, which the page of `pane` is offered. `may`: NyX may take
/// it, if it has a use for it.
pub(in crate::webview) fn goes_to(pane: u64, press: &Press, may: bool) -> To {
    let takes = |takes: KeyFilter| takes(pane, &press.chars, press.cmd, press.shift, press.option, press.ctrl);
    let (last, to) = LAST_PRESS.get().decide(pane, (press.at, press.code), press.repeat, may && KEYS.get().is_some_and(takes));
    LAST_PRESS.set(last);
    to
}

/// The keys go to a page: what is held down went to what had them until now.
pub(in crate::webview) fn keys_move() {
    LAST_PRESS.set(LAST_PRESS.get().let_go());
}

/// Whether NyX may take a press from a page an input method is `composing`
/// in: its keys are the input method's, Esc too, but for shortcuts.
pub(in crate::webview) fn leaves_composition(composing: bool, cmd: bool) -> bool {
    cmd || !composing
}

/// Hands a key press to NyX's own view.
pub(in crate::webview) unsafe fn hand_over(this: &AnyObject, event: *mut AnyObject) {
    // SAFETY: `this` is a live view and `event` the key event AppKit gave
    // it; every NSView answers `keyDown:`.
    unsafe {
        let Some(content) = content_of(this) else {
            return;
        };
        // The key may close this pane: the view must outlive the calls
        // AppKit is still in.
        if let Some(this) = Retained::retain((this as *const AnyObject).cast_mut()) {
            let _ = Retained::autorelease_ptr(this);
        }
        let _: () = msg_send![&content, keyDown: event];
    }
}

pub(super) fn clicked(view: &AnyObject) {
    let pane = entry(view, |e| {
        e.forms.touched = true;
        e.full.by_person = true;
        e.pane
    });
    if let Some(pane) = pane {
        push(Event::Clicked(pane));
    }
}

pub(super) extern "C" fn mouse_down(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    pressed(this);
    // SAFETY: `event` is the NSEvent AppKit passes; the superclass is
    // WKWebView (named, not `this.class()`'s parent, which may be this
    // class again under a subclass the runtime made).
    unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), mouseDown: event];
        }
    }
}

/// AppKit offers a shortcut to every view of the window in turn, whichever
/// has the keys: the page answers only for its own. NyX's keys go to NyX,
/// then the page has its turn; WebKit sends the event round again when the
/// page made nothing of it, and only then is it an editing command.
pub(super) extern "C" fn key_equivalent(this: &AnyObject, _sel: Sel, event: *mut AnyObject) -> Bool {
    if !holds_keys(this) {
        return Bool::NO;
    }
    // SAFETY: `event` is the NSEvent AppKit passes; the superclass is as in
    // `mouse_down`. `sendAction:to:from:` with no target goes along the
    // responder chain, as a menu item's action does.
    unsafe {
        let press = press(event);
        if press.as_ref().is_some_and(|p| !is_the_pages(this, p, event)) {
            return Bool::YES;
        }
        let Some(superclass) = AnyClass::get("WKWebView") else {
            return Bool::NO;
        };
        let used: bool = msg_send![super(this, superclass), performKeyEquivalent: event];
        if used {
            return Bool::YES;
        }
        let Some(action) = press.and_then(|p| edit_action(&p.chars, p.cmd, p.shift, p.option, p.ctrl)) else {
            return Bool::NO;
        };
        let app: Retained<AnyObject> = msg_send_id![class!(NSApplication), sharedApplication];
        let sent: bool = msg_send![&app, sendAction: Sel::register(action), to: std::ptr::null::<AnyObject>(), from: this];
        Bool::new(sent)
    }
}

/// Who has the key that went down last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    /// NyX took it from a page.
    Nyx,
    /// The page of this pane.
    Page(u64),
    /// The keys have moved since: whatever is held down is not the page's.
    Nobody,
}

/// Where a key press goes. `first`: it was not seen before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::webview) enum To {
    Nyx,
    Page { first: bool },
    Nobody,
}

/// The last key press a page was offered. It says of the next one whether it
/// is new, a key held down, or one sent round again: WebKit sends a press
/// the page made nothing of through the app once more, as the same event,
/// when the page has answered, and by then something else may have the keys.
/// Time tells those: a press is never older than one a page had before it.
#[derive(Clone, Copy, Debug)]
pub(super) struct LastPress {
    /// When it went down (see `Press::at`), and its code.
    at: f64,
    code: u16,
    owner: Owner,
    /// The page that got one last, and when the first of those it got in a
    /// row went down: older ones were another page's.
    page: Option<(u64, f64)>,
    /// When the first press any page got went down. One from before that was
    /// no page's: a program that makes presses can give them any time.
    since: f64,
}

impl LastPress {
    pub(super) const NONE: LastPress = LastPress { at: 0.0, code: 0, owner: Owner::Nobody, page: None, since: f64::INFINITY };

    /// Whether the press of `code` at `at` was here before. Never one
    /// without a time.
    fn again(&self, at: f64, code: u16) -> bool {
        at > 0.0 && at >= self.since && (at < self.at || (at == self.at && code == self.code))
    }

    /// Who gets the press of `code` at `at` that the page of `pane` is
    /// offered, and what is the last one then. `takes`: NyX has a use for
    /// it. That is asked of a new press only; a key held down stays with who
    /// got it: the Return that went to an address would press the page's
    /// button too. One sent round again goes at most to the page that had
    /// it, where WebKit waits for it.
    pub(super) fn decide(self, pane: u64, (at, code): (f64, u16), repeat: bool, takes: bool) -> (LastPress, To) {
        if self.again(at, code) {
            let had = self.page.is_some_and(|(page, from)| page == pane && at >= from);
            return (self, if had { To::Page { first: false } } else { To::Nobody });
        }
        let held = repeat && (self.owner, self.code) == (Owner::Page(pane), code);
        let mut last = LastPress { at: self.at.max(at), code, ..self };
        if takes && !held {
            last.owner = Owner::Nyx;
            return (last, To::Nyx);
        }
        if repeat && !held {
            return (self, To::Nobody);
        }
        last.owner = Owner::Page(pane);
        if self.page.is_none_or(|(page, _)| page != pane) {
            last.page = Some((pane, last.at));
        }
        if at > 0.0 && self.since == f64::INFINITY {
            last.since = at;
        }
        (last, To::Page { first: true })
    }

    /// The keys went to a page: what is held down now went to what had them
    /// until now.
    pub(super) fn let_go(self) -> LastPress {
        LastPress { owner: Owner::Nobody, ..self }
    }

    /// Whether NyX's own view takes a press: not one a page had.
    pub(super) fn is_nyxs(&self, at: f64, code: u16) -> bool {
        !self.again(at, code) || (self.owner == Owner::Nyx && (at, code) == (self.at, self.code))
    }
}

thread_local! {
    pub(super) static LAST_PRESS: Cell<LastPress> = const { Cell::new(LastPress::NONE) };
}

/// Whether NyX's own view takes the press of `code` at `at` (see
/// `LastPress::is_nyxs`). For winit's `set_key_down_filter`.
pub fn is_new_press(at: f64, code: u16) -> bool {
    LAST_PRESS.get().is_nyxs(at, code)
}

/// The keys leave the page: by NyX's doing, or by AppKit's, which gives them
/// to what is clicked before NyX hears of the click. The caret is noted while
/// it is still there.
pub(super) extern "C" fn resign_keys(this: &AnyObject, _sel: Sel) -> Bool {
    // Not of a view that is let go.
    if let Some(composing) = entry(this, |e| e.composing) {
        if composing {
            // WebKit ends it anyway, but only after the note, and a place in
            // an editor would then be the one before the word.
            // SAFETY: on the main thread; it takes and answers nothing.
            let _: () = unsafe { msg_send![this, unmarkText] };
        }
        run(this, KEEP_CARET, false, |_| {});
    }
    // SAFETY: as in `mouse_down`; it takes nothing and answers a BOOL.
    unsafe {
        let Some(superclass) = AnyClass::get("WKWebView") else {
            return Bool::YES;
        };
        let gives: bool = msg_send![super(this, superclass), resignFirstResponder];
        Bool::new(gives)
    }
}

/// Keys AppKit does not offer as shortcuts (Escape, plain letters).
pub(super) extern "C" fn key_down(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // SAFETY: as in `key_equivalent`.
    unsafe {
        if press(event).is_some_and(|p| !is_the_pages(this, &p, event)) {
            return;
        }
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), keyDown: event];
        }
    }
}

/// An NSRange.
#[repr(C)]
#[derive(Clone, Copy)]
pub(in crate::webview) struct Span {
    pub(in crate::webview) at: usize,
    pub(in crate::webview) len: usize,
}

// SAFETY: laid out as NSRange, two NSUIntegers.
unsafe impl Encode for Span {
    const ENCODING: Encoding = Encoding::Struct("_NSRange", &[usize::ENCODING, usize::ENCODING]);
}

// SAFETY: a pointer to one is a pointer to an NSRange.
unsafe impl RefEncode for Span {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Span::ENCODING);
}

/// The person pressed the button in the page: WebKit ends what an input
/// method composes there itself, and tells the view nothing of it.
pub(super) fn pressed(view: &AnyObject) {
    clicked(view);
    composes(view, false);
}

/// Notes whether an input method composes in the page in `view`. WebKit
/// itself says it only to who waits for the answer.
pub(super) fn composes(view: &AnyObject, on: bool) {
    entry(view, |e| e.composing = on);
}

/// An input method shows what it composes; nothing ends it.
pub(super) extern "C" fn set_marked_text(this: &AnyObject, _sel: Sel, text: *mut AnyObject, selected: Span, replaces: Span) {
    // SAFETY: AppKit passes an NSString or an NSAttributedString: both have
    // a length. The superclass is as in `mouse_down`.
    unsafe {
        let length: usize = text.as_ref().map_or(0, |text| msg_send![text, length]);
        composes(this, length > 0);
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), setMarkedText: text, selectedRange: selected, replacementRange: replaces];
        }
    }
}

pub(super) extern "C" fn unmark_text(this: &AnyObject, _sel: Sel) {
    composes(this, false);
    // SAFETY: as in `mouse_down`.
    unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), unmarkText];
        }
    }
}

pub(super) extern "C" fn insert_text(this: &AnyObject, _sel: Sel, text: *mut AnyObject, replaces: Span) {
    composes(this, false);
    // SAFETY: as in `set_marked_text`.
    unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), insertText: text, replacementRange: replaces];
        }
    }
}

/// A modifier went down or up: NyX's view hears of it too, or it would
/// think ⌘ still held after a shortcut it was handed.
pub(super) extern "C" fn flags_changed(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // SAFETY: as in `key_equivalent`; every NSView answers `flagsChanged:`.
    unsafe {
        if let Some(content) = content_of(this) {
            let _: () = msg_send![&content, flagsChanged: event];
        }
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), flagsChanged: event];
        }
    }
}
