//! The app's side of web panes (see `browsing` for the pages and
//! `webview::browser` for the views): which keys do what, who has the
//! keyboard, the replies kept for `nyx web`, when a page is looked at, and
//! what a tab says of its pages. Plain functions and state, so they can be
//! tested without a window.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::actions::Action;
use crate::browsing::{self, Driver, View};
use crate::scene::Rect;
use crate::sitesettings::Kind;
use crate::swarm::SessionId;
use crate::tabs::Rename;
use crate::ui::Badge;
use crate::ui::webpane::clean;
use crate::webview::Frame;
use crate::webview::browser::Permission;

/// Most characters of a page's title that are kept: it can be of any length,
/// and all of it is measured each time the tab is drawn.
const TITLE: usize = 200;
/// What a tab with an empty page says.
const NEW_TAB: &str = "New tab";
/// The agent's name when the program in its terminal is not known.
const AGENT: &str = "agent";
/// How long a reply is kept after it was first handed over.
const KEPT: Duration = Duration::from_secs(10);
/// How long a command nobody asks about any more is waited for.
const UNASKED: Duration = Duration::from_secs(5);
/// How much later than it is due `Tickets::sweep` may come. NyX stood still when
/// it is more, and nobody could ask meanwhile.
const LATE: Duration = Duration::from_millis(100);
/// How often a page on screen is looked at while it loads.
const LOADING: Duration = Duration::from_millis(100);
/// And how often otherwise, for the titles and addresses that change with
/// no load.
const LOOK: Duration = Duration::from_secs(1);
/// How long after a phone had to do with a page that is looked at as if it was on
/// screen.
const PHONED: Duration = Duration::from_secs(10);
/// Steps the progress line moves in: each rebuilds the window's chrome.
const STEPS: f64 = 25.0;

// Replies -------------------------------------------------------------------

/// The commands `nyx web` sent and the replies to them, by ticket.
#[derive(Debug, Default)]
pub struct Tickets {
    last: u64,
    open: BTreeMap<u64, Ticket>,
}

/// Who sent a command, and so who is given its reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asker {
    /// The terminal pane it was run in.
    pub terminal: u64,
    /// The session it named, if it did. Several can have one terminal.
    pub session: Option<SessionId>,
}

#[derive(Debug)]
struct Ticket {
    /// The web pane the command went to; `None` while it waits for one (see
    /// `hold`).
    page: Option<u64>,
    from: Asker,
    /// When the command line last asked about it.
    asked: Instant,
    reply: Option<Reply>,
}

#[derive(Debug)]
struct Reply {
    text: String,
    /// Dropped then. Counted from the reply, and again from the first time
    /// it is handed over.
    until: Instant,
    given: bool,
}

impl Tickets {
    /// A ticket for a command `from` to the page of pane `page`.
    pub fn open(&mut self, page: u64, from: Asker, now: Instant) -> u64 {
        self.add(Some(page), from, now)
    }

    /// A ticket for a command `from` a session that has no page yet and stands in
    /// line for one: who asks about it is told so.
    pub fn hold(&mut self, from: Asker, now: Instant) -> u64 {
        self.add(None, from, now)
    }

    fn add(&mut self, page: Option<u64>, from: Asker, now: Instant) -> u64 {
        self.last += 1;
        self.open.insert(self.last, Ticket { page, from, asked: now, reply: None });
        self.last
    }

    /// The command with this ticket goes to the page of pane `page` now.
    pub fn goes_to(&mut self, ticket: u64, page: u64) {
        if let Some(t) = self.open.get_mut(&ticket) {
            t.page = Some(page);
        }
    }

    /// Whether a reply to `ticket` is still waited for.
    pub fn waits(&self, ticket: u64) -> bool {
        self.open.get(&ticket).is_some_and(|t| t.reply.is_none())
    }

    /// The reply to `ticket`. Only the first counts, and one for a ticket
    /// that is gone is dropped.
    pub fn reply(&mut self, ticket: u64, text: String, now: Instant) {
        if let Some(t) = self.open.get_mut(&ticket)
            && t.reply.is_none()
        {
            t.reply = Some(Reply { text, until: now + KEPT, given: false });
        }
    }

    /// What a command that was just carried out is answered: its reply, or
    /// the ticket to ask about. A reply given here is not kept: the command
    /// line never learns its ticket.
    pub fn first(&mut self, ticket: u64) -> String {
        match self.open.get(&ticket) {
            Some(Ticket { reply: Some(_), .. }) => {
                self.open.remove(&ticket).and_then(|t| t.reply).map(|r| r.text).unwrap_or_default()
            }
            Some(Ticket { page: None, .. }) => format!("queued {ticket}"),
            _ => format!("pending {ticket}"),
        }
    }

    /// What `result TICKET` is answered when it comes `from` there. Tickets are
    /// numbers that anyone can guess, so one of somebody else is none, and
    /// asking for it does not keep it.
    pub fn ask(&mut self, ticket: &str, from: Asker, now: Instant) -> String {
        let number = Some(ticket).filter(|t| t.bytes().all(|b| b.is_ascii_digit())).and_then(|t| t.parse().ok());
        let Some((number, t)) = number.and_then(|n: u64| self.open.get_mut(&n).filter(|t| t.from == from).map(|t| (n, t))) else {
            return "error  no such ticket".into();
        };
        t.asked = now;
        match &mut t.reply {
            Some(reply) => {
                if !std::mem::replace(&mut reply.given, true) {
                    reply.until = now + KEPT;
                }
                reply.text.clone()
            }
            None if t.page.is_none() => format!("queued {number}"),
            None => format!("pending {number}"),
        }
    }

    /// The commands to page `page` whose reply is there and was not taken yet.
    pub fn unheard(&self, page: u64) -> Vec<u64> {
        let waits = |t: &Ticket| t.page == Some(page) && t.reply.as_ref().is_some_and(|r| !r.given);
        self.open.iter().filter(|(_, t)| waits(t)).map(|(ticket, _)| *ticket).collect()
    }

    /// How many commands to page `page` have no reply yet.
    pub fn waiting(&self, page: u64) -> usize {
        self.open.values().filter(|t| t.page == Some(page) && t.reply.is_none()).count()
    }

    /// Drops what is due: old replies, and commands nobody asks about any
    /// more. Those are given back, each with its web pane if it has one, for the
    /// page or the line to forget too. After NyX stood still nothing is dropped:
    /// the time of each begins anew, for who is still there to ask again.
    pub fn sweep(&mut self, now: Instant) -> Vec<(Option<u64>, u64)> {
        let mut gone = Vec::new();
        if self.due().is_some_and(|due| now > due + LATE) {
            self.open.values_mut().for_each(|t| t.begins_anew(now));
        }
        self.open.retain(|&ticket, t| {
            if t.due() > now {
                return true;
            }
            if t.reply.is_none() {
                gone.push((t.page, ticket));
            }
            false
        });
        gone
    }

    /// When `sweep` next has something to do.
    pub fn due(&self) -> Option<Instant> {
        self.open.values().map(Ticket::due).min()
    }
}

impl Ticket {
    fn due(&self) -> Instant {
        self.reply.as_ref().map_or(self.asked + UNASKED, |r| r.until)
    }

    fn begins_anew(&mut self, now: Instant) {
        self.asked = now;
        if let Some(reply) = self.reply.as_mut().filter(|r| !r.given) {
            reply.until = now + KEPT;
        }
    }
}

// Keys ----------------------------------------------------------------------

/// What NyX takes from the page of a web pane for now, beside its shortcuts
/// (see `takes_key`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Takes {
    /// The pane asks the person something: the keys that answer are NyX's.
    pub asking: bool,
    /// Esc closes something of NyX's: the find band, or the pane over its
    /// whole tab.
    pub closing: bool,
}

/// By web pane, those with nothing to take left out. Each has its own: more
/// than one window can have a page with its keys, in front or not.
static TAKES: Mutex<BTreeMap<u64, Takes>> = Mutex::new(BTreeMap::new());

/// Kept up to date by the app for the focused pane of each window: only its
/// page has keys to take.
pub fn set_takes(pane: u64, takes: Takes) {
    let mut all = TAKES.lock().unwrap_or_else(PoisonError::into_inner);
    if takes == Takes::default() {
        all.remove(&pane);
    } else {
        all.insert(pane, takes);
    }
}

/// Which key presses NyX takes from the page of web pane `pane`, which has
/// the keys: `browsing::takes_key`, those that answer a prompt while one is
/// open, and Esc while it closes something.
pub fn takes_key(pane: u64, chars: &str, cmd: bool, shift: bool, option: bool, ctrl: bool) -> bool {
    let takes = TAKES.lock().unwrap_or_else(PoisonError::into_inner).get(&pane).copied().unwrap_or_default();
    browsing::takes_key(chars, cmd, shift, option, ctrl)
        || (takes.asking && answers(chars, cmd, shift, option, ctrl))
        || (takes.closing && chars == "\u{1b}" && !cmd && !shift && !option && !ctrl)
}

/// ⌘↩, ⇧⌘↩ and ⌘⌫, as AppKit names them (⌅ is the keypad's).
fn answers(chars: &str, cmd: bool, shift: bool, option: bool, ctrl: bool) -> bool {
    cmd && !option && !ctrl && (matches!(chars, "\r" | "\u{3}") || (chars == "\u{7f}" && !shift))
}

/// The answers the open prompt has buttons for, as laid out: a pane too
/// small to show what is asked offers no way to allow it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    /// A prompt is open, whatever it has buttons for.
    pub open: bool,
    pub deny: bool,
    pub once: bool,
    pub always: bool,
}

/// What a key does while a web pane is focused and the page does not have
/// the key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyUse {
    Answer(browsing::Answer),
    Reload,
    /// Stop loading: ⌘. with no agent to take the page from.
    Stop,
    Back,
    Forward,
    /// Edit the address.
    Address,
    /// Open the page in the system's browser.
    System,
    /// Zoom in (1), out (-1), or back to 100% (0).
    Zoom(i8),
    /// Search in the page: open the field, or give it the keys.
    Find,
    /// The next match (`true`), or the one before.
    FindStep(bool),
    /// NyX's own shortcut, run as anywhere.
    Run(Action),
    Nothing,
}

/// Whether what the pane at `pane` asks can be read. `covered`: something
/// NyX draws lies over all panes. `panel`: where the Git panel does.
pub fn readable(pane: Rect, covered: bool, panel: Option<Rect>) -> bool {
    let under = |p: Rect| p.x < pane.x + pane.w && pane.x < p.x + p.w && p.y < pane.y + pane.h && pane.y < p.y + p.h;
    !covered && !panel.is_some_and(under)
}

/// What `key` does. `shortcut` is the key as `input::shortcut_key` finds
/// it, `action` NyX's shortcut for it (see `main::cmd_action`).
pub fn key_use(key: &Key, shortcut: Option<&str>, mods: ModifiersState, action: Option<Action>, offers: Offers) -> KeyUse {
    use browsing::Answer;
    if !mods.super_key() {
        return KeyUse::Nothing;
    }
    let (shift, alt, ctrl) = (mods.shift_key(), mods.alt_key(), mods.control_key());
    if !alt && !ctrl {
        let answer = match key {
            Key::Named(NamedKey::Enter) if shift && !offers.open => return KeyUse::Run(Action::Bigger),
            Key::Named(NamedKey::Enter) if shift => Some((offers.always, Answer::Always)),
            Key::Named(NamedKey::Enter) => Some((offers.once, Answer::Once)),
            Key::Named(NamedKey::Backspace) if !shift => Some((offers.deny, Answer::Deny)),
            _ => None,
        };
        if let Some((offered, answer)) = answer {
            return if offered { KeyUse::Answer(answer) } else { KeyUse::Nothing };
        }
        match (shortcut, shift) {
            (Some("["), false) => return KeyUse::Back,
            (Some("]"), false) => return KeyUse::Forward,
            (Some("."), false) => return KeyUse::Stop,
            _ => {}
        }
    }
    if alt && !shift && !ctrl && shortcut.is_some_and(|k| k.eq_ignore_ascii_case("o")) {
        return KeyUse::System;
    }
    match action {
        Some(Action::WebPage) => KeyUse::Address,
        Some(Action::Reload) => KeyUse::Reload,
        Some(Action::FontBigger) => KeyUse::Zoom(1),
        Some(Action::FontSmaller) => KeyUse::Zoom(-1),
        Some(Action::FontReset) => KeyUse::Zoom(0),
        Some(Action::Find) => KeyUse::Find,
        Some(Action::FindNext) => KeyUse::FindStep(true),
        Some(Action::FindPrev) => KeyUse::FindStep(false),
        Some(action) if !acts_on_text(action) => KeyUse::Run(action),
        _ => KeyUse::Nothing,
    }
}

/// Whether `action` acts on the text of the focused pane's terminal: a web
/// pane shows none.
pub fn acts_on_text(action: Action) -> bool {
    matches!(
        action,
        Action::Copy
            | Action::Paste
            | Action::SelectAll
            | Action::ClearScrollback
            | Action::Find
            | Action::FindNext
            | Action::FindPrev
            | Action::ScrollTop
            | Action::ScrollBottom
            | Action::ScrollPageUp
            | Action::ScrollPageDown
            | Action::PromptPrev
            | Action::PromptNext
    )
}

/// Whether a key held down does `used` again and again: not what a second
/// press undoes, nor what opens something.
pub fn repeats(used: KeyUse) -> bool {
    use Action::*;
    match used {
        KeyUse::Zoom(_) | KeyUse::FindStep(_) => true,
        KeyUse::Run(action) => !matches!(action, Bigger | ToggleWebPanes | Bookmark | Bookmarks | WebHistory | PrivateTab | ChromePage | SwitchEngine | PageSource | Inspect | Print | Downloads | ToggleVoice | TogglePilot | ToggleSwarm | TogglePhone | ToggleCouncil),
        _ => false,
    }
}

/// Whether `action` does something while a page has the keys: a page is
/// searched, but has nothing else of a terminal's text, and no source to go
/// back to as a preview has.
pub fn acts_on_page(action: Action) -> bool {
    action.searches() || (!acts_on_text(action) && action != Action::TogglePreview)
}

/// The keys that work on a page from any pane of its window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageKey {
    TakeOver,
    HandBack,
    /// The focus goes to the page.
    GoTo,
}

/// ⌘. ⇧⌘. and ⌥⌘. (`shortcut` as `input::shortcut_key` finds it: with
/// Shift some layouts give `>`).
pub fn page_key(shortcut: Option<&str>, mods: ModifiersState) -> Option<PageKey> {
    if !mods.super_key() || mods.control_key() || !matches!(shortcut, Some("." | ">")) {
        return None;
    }
    match (mods.shift_key(), mods.alt_key()) {
        (false, false) => Some(PageKey::TakeOver),
        (true, false) => Some(PageKey::HandBack),
        (false, true) => Some(PageKey::GoTo),
        (true, true) => None,
    }
}

/// What `key` does, and to which of `panes` (see `acted_on`). `shifted`: the
/// layout types its period with Shift (see `input::shifted_period`), so ⌘.
/// and ⇧⌘. are one key: it takes over what an agent drives, else hands back.
pub fn page_key_on(key: PageKey, shifted: bool, panes: &[Candidate]) -> Option<(PageKey, u64)> {
    let on = |key| acted_on(key, panes).map(|id| (key, id));
    if shifted && key == PageKey::HandBack {
        return on(PageKey::TakeOver).or_else(|| on(key));
    }
    on(key)
}

/// A web pane of the window, for `acted_on`.
#[derive(Clone, Debug)]
pub struct Candidate<'a> {
    pub pane: u64,
    pub driver: &'a Driver,
    /// It asks the person something.
    pub asking: bool,
    /// It has the focus.
    pub focused: bool,
}

/// The web pane a `PageKey` acts on, of those of the window, nearest
/// first: the one waiting for an answer, else one an agent drives; to hand
/// back, one that was taken over. Only what an agent drives is taken over,
/// the focused one before any other: what the person looks at must stop at
/// once.
pub fn acted_on(key: PageKey, panes: &[Candidate]) -> Option<u64> {
    let found = if key == PageKey::HandBack {
        panes.iter().find(|p| matches!(p.driver, Driver::Paused(_)))
    } else {
        let driven = |p: &&Candidate| matches!(p.driver, Driver::Agent(_));
        let take = key == PageKey::TakeOver;
        let focused = panes.iter().find(|p| take && p.focused && driven(p));
        focused.or_else(|| panes.iter().find(|p| p.asking && (!take || driven(p)))).or_else(|| panes.iter().find(driven))
    };
    found.map(|p| p.pane)
}

/// What a key does while a field of a web pane has the keys: its address,
/// the search in the page, or the filter of a list.
#[derive(Clone, Copy, Debug)]
pub enum FieldKey {
    /// Moves the caret, selects or deletes.
    Edit(fn(&mut Rename)),
    /// Types the key's text.
    Type,
    Paste,
    /// Copies what is selected.
    Copy,
    /// Copies it and takes it out.
    Cut,
    Commit,
    Cancel,
    /// Up (-1) or down (1): in what the field goes with, if it has rows,
    /// else to an end of the text (see `ends`).
    Step(isize),
    /// The same a page at a time.
    Page(isize),
    /// Not the field's: what the key does in a web pane.
    Pane(KeyUse),
    Nothing,
}

/// Whether a key held down does `key` again and again: not what ends the
/// field, or it would end what gets the keys next too.
pub fn field_repeats(key: FieldKey) -> bool {
    !matches!(key, FieldKey::Commit | FieldKey::Cancel)
}

/// The same in the search of a page, where Return held down goes on from
/// match to match.
pub fn find_repeats(key: FieldKey) -> bool {
    !matches!(key, FieldKey::Cancel)
}

/// What `Step` and `Page` do in a field with no rows under it, as in a tab's
/// name.
pub fn ends(by: isize) -> fn(&mut Rename) {
    if by < 0 { Rename::home } else { Rename::end }
}

/// The keys of the fields of a web pane: a tab's name has the same.
/// `shortcut` and `action` are as for `key_use`; `asks`: a prompt is open in
/// the pane.
pub fn field_key(key: &Key, shortcut: Option<&str>, mods: ModifiersState, action: Option<Action>, asks: bool) -> FieldKey {
    if mods.super_key() {
        let cut = shortcut.is_some_and(|k| k.eq_ignore_ascii_case("x")) && !mods.shift_key() && !mods.alt_key() && !mods.control_key();
        return match key {
            Key::Named(NamedKey::ArrowLeft) if !mods.alt_key() => FieldKey::Edit(Rename::home),
            Key::Named(NamedKey::ArrowRight) if !mods.alt_key() => FieldKey::Edit(Rename::end),
            Key::Named(NamedKey::Backspace) => FieldKey::Edit(Rename::delete_to_start),
            _ if cut => FieldKey::Cut,
            _ => match action {
                Some(Action::Paste) => FieldKey::Paste,
                Some(Action::Copy) => FieldKey::Copy,
                Some(Action::SelectAll) => FieldKey::Edit(Rename::select_all),
                // A prompt is not answered from here.
                _ => match key_use(key, shortcut, mods, action, Offers { open: asks, ..Offers::default() }) {
                    KeyUse::Nothing => FieldKey::Nothing,
                    used => FieldKey::Pane(used),
                },
            },
        };
    }
    let ctrl = mods.control_key();
    match key {
        Key::Named(NamedKey::Escape) => FieldKey::Cancel,
        Key::Named(NamedKey::Enter) => FieldKey::Commit,
        Key::Named(NamedKey::ArrowLeft) => FieldKey::Edit(Rename::left),
        Key::Named(NamedKey::ArrowRight) => FieldKey::Edit(Rename::right),
        Key::Named(NamedKey::Home) => FieldKey::Edit(Rename::home),
        Key::Named(NamedKey::End) => FieldKey::Edit(Rename::end),
        Key::Named(NamedKey::ArrowUp) => FieldKey::Step(-1),
        Key::Named(NamedKey::ArrowDown) => FieldKey::Step(1),
        Key::Named(NamedKey::PageUp) => FieldKey::Page(-1),
        Key::Named(NamedKey::PageDown) => FieldKey::Page(1),
        Key::Named(NamedKey::Backspace) => FieldKey::Edit(Rename::backspace),
        Key::Named(NamedKey::Delete) => FieldKey::Edit(Rename::delete),
        Key::Character(c) if ctrl => match c.to_lowercase().as_str() {
            "a" => FieldKey::Edit(Rename::home),
            "e" => FieldKey::Edit(Rename::end),
            "u" => FieldKey::Edit(Rename::delete_to_start),
            _ => FieldKey::Nothing,
        },
        _ if ctrl => FieldKey::Nothing,
        _ => FieldKey::Type,
    }
}

/// Whether what a key does leaves the address being edited as it is: the
/// others go to another page, or load this one.
pub fn keeps_address(used: KeyUse) -> bool {
    matches!(used, KeyUse::Zoom(_) | KeyUse::Run(_) | KeyUse::System | KeyUse::Nothing)
}

/// Whether web pane `bigger` fills its tab, whose panes are `panes`: as long
/// as it has the `focus`, and there is another pane to be over.
pub fn fills(bigger: Option<u64>, focus: u64, panes: &[u64]) -> bool {
    bigger == Some(focus) && panes.len() > 1 && panes.contains(&focus)
}

/// Whether pane `filled`, over its whole tab, hides web pane `page` of it.
pub fn covers(filled: Option<u64>, page: u64) -> bool {
    filled.is_some_and(|id| id != page)
}

/// Which web panes of a tab are out of sight, of those that were `hidden`:
/// they are as long as another pane, that shows, has the `focus`. `panes`:
/// those of the tab. The focus is always on one of them, so a tab left with
/// web panes only shows them.
pub fn out_of_sight(hidden: &[u64], focus: u64, panes: &[u64]) -> Vec<u64> {
    if hidden.contains(&focus) {
        return Vec::new();
    }
    hidden.iter().copied().filter(|id| panes.contains(id)).collect()
}

/// What the key that hides the web pages of a tab does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    Hide,
    Show,
    /// There is none: an empty one opens beside the focused pane.
    Open,
    Nothing,
}

/// The same for a tab of `panes` panes, `webs` of them web panes, which are
/// `hidden` or not. Web pages alone in their tab stay: nothing would be left
/// to see.
pub fn toggled(hidden: bool, webs: usize, panes: usize) -> Toggle {
    match (webs, hidden) {
        (0, _) => Toggle::Open,
        _ if webs == panes => Toggle::Nothing,
        (_, true) => Toggle::Show,
        (_, false) => Toggle::Hide,
    }
}

/// The pane that gets the focus, of `candidates`, the best first: the first
/// that is not `hidden`.
pub fn in_sight(candidates: impl IntoIterator<Item = u64>, hidden: &[u64]) -> Option<u64> {
    candidates.into_iter().find(|id| !hidden.contains(id))
}

/// Whether the focused pane's page has the window's keys: its view is on
/// screen (`shown`), no field of the pane is `editing`, and no field, list
/// or overlay of NyX has them (`busy`).
pub fn page_has_keys(shown: bool, editing: bool, busy: bool) -> bool {
    shown && !editing && !busy
}

// Time ----------------------------------------------------------------------

/// How long after a look at a page the next one is due; `None` when it
/// needs none: out of sight and at rest.
pub fn look_every(shown: bool, loading: bool) -> Option<Duration> {
    match (shown, loading) {
        (true, true) => Some(LOADING),
        (true, false) | (false, true) => Some(LOOK),
        (false, false) => None,
    }
}

/// Whether a phone sees the page, which had to do with it `last`: what the page is
/// called is told to it, also where nothing of it shows on the Mac.
pub fn phone_sees(last: Option<Instant>, now: Instant) -> bool {
    last.is_some_and(|last| now.saturating_duration_since(last) < PHONED)
}

/// Whether what is due in a page `driver` has wakes NyX. While the person
/// has it, only what they edit is looked for: not in a page out of sight,
/// where nobody edits. It is looked at once it shows, or is handed back.
pub fn wakes(driver: &Driver, shown: bool) -> bool {
    shown || !matches!(driver, Driver::Paused(_))
}

/// `progress` as the chrome shows it, in steps.
pub fn step(progress: f64) -> f64 {
    if progress.is_finite() { (progress.clamp(0.0, 1.0) * STEPS).floor() / STEPS } else { 0.0 }
}

// What is shown -------------------------------------------------------------

/// `frame` for a page that is to be `size` large, in its own px at `zoom`:
/// exactly that out of sight, and in sight no more than there is room for.
pub fn sized(frame: Frame, size: (u32, u32), zoom: f64, in_sight: bool) -> Frame {
    let (w, h) = (f64::from(size.0) * zoom, f64::from(size.1) * zoom);
    if in_sight { Frame { w: w.min(frame.w), h: h.min(frame.h), ..frame } } else { Frame { w, h, ..frame } }
}

/// Where the web view goes, in points from the top left of the window's
/// content: the page band `page`, in physical pixels at `scale`. `None`
/// when nothing of it is left (a long prompt can take the whole pane).
pub fn frame(page: Rect, scale: f32) -> Option<Frame> {
    let s = f64::from(scale.max(0.1));
    let frame = Frame { x: f64::from(page.x) / s, y: f64::from(page.y) / s, w: f64::from(page.w) / s, h: f64::from(page.h) / s };
    (frame.w >= 1.0 && frame.h >= 1.0).then_some(frame)
}

/// Where the web view at `frame` is, in physical pixels at `scale`.
pub fn area(frame: Frame, scale: f32) -> Rect {
    let px = |v: f64| (v * f64::from(scale.max(0.1))) as f32;
    Rect::new(px(frame.x), px(frame.y), px(frame.w), px(frame.h))
}

/// What a tab says of a page: its title, else its host. `asked` is the
/// address asked for, for a page that has not begun to load. A title comes
/// without the characters that hide or turn text around: it stands beside
/// what NyX says itself.
pub fn title(title: &str, url: &str, asked: &str) -> String {
    let title = clean(title).replace('\u{FFFD}', "");
    let title = title.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    if !title.is_empty() {
        let end = title.char_indices().nth(TITLE).map(|(i, _)| i);
        return end.map_or_else(|| title.clone(), |end| format!("{}…", &title[..end]));
    }
    let url = if url.is_empty() { asked } else { url };
    browsing::host(url).or_else(|| browsing::host(&browsing::maker(url)?)).unwrap_or_else(|| NEW_TAB.into())
}

/// The badge of a tab that holds these pages. `failed`: they are of a run in
/// which a task failed. That one is private is said last: it does not change,
/// and the pane says it too.
pub fn badge<'a>(pages: impl Iterator<Item = View<'a>>, failed: bool) -> Option<Badge> {
    let (mut paused, mut driving, mut private) = (false, None, false);
    for page in pages {
        private |= page.profile == browsing::Profile::Private;
        if page.prompt.is_some() || page.dialog {
            return Some(Badge::NeedsYou);
        }
        match page.driver {
            Driver::Paused(_) => paused = true,
            Driver::Agent(name) => driving = driving.or(Some(name)),
            Driver::Person => {}
        }
    }
    if failed {
        return Some(Badge::Failed);
    }
    if paused {
        return Some(Badge::You);
    }
    driving.map(|name| Badge::Driving(name.clone())).or(private.then_some(Badge::Private))
}

/// What the person's "always" is stored under for what a page asks to use.
/// Nothing for notifications: they are always refused.
pub fn permitted(kind: Permission) -> &'static [Kind] {
    match kind {
        Permission::Camera => &[Kind::Camera],
        Permission::Microphone => &[Kind::Microphone],
        Permission::CameraAndMicrophone => &[Kind::Camera, Kind::Microphone],
        Permission::Location => &[Kind::Location],
        Permission::Notifications => &[],
    }
}

/// What the panel to choose files says over them: who gets them.
pub fn choose_files(host: &str, many: bool) -> String {
    let what = if many { "files" } else { "a file" };
    if host.is_empty() { format!("Choose {what} to send to this page") } else { format!("Choose {what} to send to {host}") }
}

/// The store a page of `profile` keeps its cookies and logins in, by whose
/// store it is: with `shared`, agents have the person's.
pub fn store_of(profile: browsing::Profile, shared: bool) -> browsing::Profile {
    use browsing::Profile;
    if shared && profile == Profile::Agent { Profile::Person } else { profile }
}

/// The web pane a terminal that drives none takes on, of those of its tab
/// (each with its profile and the terminal that drives it): the first an
/// agent opened that no terminal drives any more.
pub fn adopted(panes: impl IntoIterator<Item = (u64, browsing::Profile, Option<u64>)>) -> Option<u64> {
    panes.into_iter().find(|(_, profile, owner)| *profile == browsing::Profile::Agent && owner.is_none()).map(|(id, ..)| id)
}

/// The agent's name: the program in front in its terminal. `nyx` itself is
/// only the command that was typed at a prompt.
pub fn agent_name(program: Option<&str>) -> String {
    let name = crate::status::clean(program.unwrap_or_default());
    if name.is_empty() || name == "nyx" { AGENT.into() } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browsing::{Answer, Page, Profile, Shared};
    use crate::panes::Dir;

    const CMD: ModifiersState = ModifiersState::SUPER;
    const ALL: Offers = Offers { open: true, deny: true, once: true, always: true };
    const ME: Asker = Asker { terminal: 3, session: None };

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    fn named(key: NamedKey) -> Key {
        Key::Named(key)
    }

    fn char_key(c: &str) -> Key {
        Key::Character(c.into())
    }

    #[test]
    fn what_lies_under_something_is_not_read() {
        let pane = Rect::new(0.0, 0.0, 500.0, 600.0);
        assert!(readable(pane, false, None) && !readable(pane, true, None));
        assert!(!readable(pane, false, Some(Rect::new(400.0, 0.0, 500.0, 600.0))));
        assert!(readable(pane, false, Some(Rect::new(500.0, 0.0, 500.0, 600.0))), "beside it");
    }

    #[test]
    fn a_reply_that_is_there_at_once_is_given_at_once() {
        let (mut t, now) = (Tickets::default(), Instant::now());
        let a = t.open(7, ME, now);
        t.reply(a, "ok".into(), now);
        assert_eq!(t.first(a), "ok");
        assert_eq!(t.ask(&a.to_string(), ME, now), "error  no such ticket");
        assert_eq!(t.due(), None);
    }

    #[test]
    fn a_late_reply_is_kept_for_a_while_after_it_was_handed_over() {
        let (mut t, now) = (Tickets::default(), Instant::now());
        let a = t.open(7, ME, now);
        let word = a.to_string();
        assert_eq!(t.first(a), format!("pending {a}"));
        assert_eq!(t.ask(&word, ME, now + secs(4)), format!("pending {a}"));
        assert!(t.sweep(now + secs(8)).is_empty(), "asked about four seconds ago");
        t.reply(a, "ok  one".into(), now + secs(8));
        t.reply(a, "ok  two".into(), now + secs(8));
        assert_eq!(t.ask(&word, ME, now + secs(9)), "ok  one", "only the first reply counts");
        assert_eq!(t.ask(&word, ME, now + secs(18)), "ok  one");
        assert!(t.sweep(now + secs(18)).is_empty());
        assert_eq!(t.due(), Some(now + secs(19)), "asking again does not keep it longer");
        assert!(t.sweep(now + secs(19)).is_empty(), "answered: the page need not forget it");
        assert_eq!(t.ask(&word, ME, now + secs(19)), "error  no such ticket");
    }

    #[test]
    fn a_command_nobody_asks_about_is_forgotten() {
        let (mut t, now) = (Tickets::default(), Instant::now());
        let (a, b) = (t.open(7, ME, now), t.open(8, ME, now));
        t.ask(&b.to_string(), ME, now + secs(3));
        assert_eq!(t.due(), Some(now + secs(5)));
        assert_eq!(t.sweep(now + secs(5)), [(Some(7), a)]);
        // Its reply comes after all: dropped, not kept.
        t.reply(a, "ok".into(), now + secs(6));
        assert_eq!(t.ask(&a.to_string(), ME, now + secs(6)), "error  no such ticket");
        assert_eq!(t.sweep(now + secs(8)), [(Some(8), b)]);
        assert_eq!(t.due(), None);
    }

    /// As behind a question of NyX's own: nobody could ask while that was open.
    #[test]
    fn a_command_outlives_a_time_in_which_nyx_stood_still() {
        let (mut t, now) = (Tickets::default(), Instant::now());
        let [waits, gone, given, unheard] = [3; 4].map(|page| t.open(page, ME, now));
        for ticket in [given, unheard] {
            t.reply(ticket, "ok".into(), now);
        }
        t.ask(&given.to_string(), ME, now);
        let back = now + secs(60);
        assert_eq!(t.sweep(back), []);
        // Who has its reply needs it no more.
        assert_eq!(t.ask(&given.to_string(), ME, back), "error  no such ticket");
        assert_eq!(t.ask(&waits.to_string(), ME, back + secs(1)), format!("pending {waits}"));
        assert_eq!(t.ask(&unheard.to_string(), ME, back + secs(1)), "ok");
        // Who does not ask now is gone, and that is seen on time.
        assert_eq!(t.due(), Some(back + secs(5)));
        assert_eq!(t.sweep(back + secs(5)), [(Some(3), gone)]);
        assert!(t.waits(waits));
    }

    /// The task it is for has no slot yet.
    #[test]
    fn a_command_that_stands_in_line_says_so_until_it_goes_to_a_page() {
        let (mut t, now) = (Tickets::default(), Instant::now());
        let (a, b) = (t.hold(ME, now), t.hold(ME, now));
        assert_eq!((t.first(a), t.ask(&a.to_string(), ME, now)), (format!("queued {a}"), format!("queued {a}")));
        assert_eq!(t.ask(&a.to_string(), ME, now + secs(4)), format!("queued {a}"));
        assert_eq!(t.sweep(now + secs(5)), [(None, b)], "who sent it is gone");
        assert_eq!((t.waiting(7), t.waits(a), t.waits(b)), (0, true, false));
        t.goes_to(a, 7);
        t.goes_to(b, 7);
        assert_eq!((t.ask(&a.to_string(), ME, now + secs(6)), t.waiting(7)), (format!("pending {a}"), 1));
        t.reply(a, "ok".into(), now + secs(7));
        assert_eq!((t.ask(&a.to_string(), ME, now + secs(7)), t.waits(a)), ("ok".into(), false));
    }

    #[test]
    fn a_page_of_a_size_has_that_size_out_of_sight_and_what_fits_in_sight() {
        let pane = Frame { x: 10.0, y: 20.0, w: 600.0, h: 500.0 };
        let size = |zoom, in_sight| {
            let frame = sized(pane, (390, 844), zoom, in_sight);
            assert_eq!((frame.x, frame.y), (10.0, 20.0));
            (frame.w, frame.h)
        };
        assert_eq!((size(1.0, false), size(1.0, true)), ((390.0, 844.0), (390.0, 500.0)));
        assert_eq!((size(2.0, false), size(2.0, true)), ((780.0, 1688.0), (600.0, 500.0)));
        // What is drawn over it knows where it ends.
        let shown = sized(pane, (390, 844), 1.0, true);
        assert_eq!(area(shown, 2.0), Rect::new(20.0, 40.0, 780.0, 1000.0));
        assert_eq!(super::frame(area(shown, 2.0), 2.0), Some(shown));
    }

    #[test]
    fn a_reply_nobody_took_is_known() {
        let (mut t, now) = (Tickets::default(), Instant::now());
        let (taken, left, waits, other) = (t.open(3, ME, now), t.open(3, ME, now), t.open(3, ME, now), t.open(4, ME, now));
        for ticket in [taken, left, other] {
            t.reply(ticket, "ok".into(), now);
        }
        t.ask(&taken.to_string(), ME, now);
        assert_eq!(t.unheard(3), [left]);
        assert!(!t.unheard(3).contains(&waits));
    }

    #[test]
    fn only_a_ticket_number_is_asked_about() {
        let (mut t, now) = (Tickets::default(), Instant::now());
        t.open(7, ME, now);
        for word in ["", "x", "+1", "-1", " 1", "2", "99999999999999999999999"] {
            assert_eq!(t.ask(word, ME, now), "error  no such ticket", "{word:?}");
        }
        assert_eq!(t.ask("1", ME, now), "pending 1");
    }

    /// Each of those that share a terminal is told only its own.
    #[test]
    fn a_reply_is_given_only_to_who_sent_the_command() {
        let mut swarm = crate::swarm::Swarm::default();
        let now = Instant::now();
        let (run, _) = swarm.start(3, "suite", Default::default(), now).unwrap();
        let [login, search] = ["login", "search"].map(|name| swarm.create(run, name, Default::default(), Ok(()), now).unwrap().0.session);
        let by = |terminal, session| Asker { terminal, session };
        let askers = [by(3, None), by(3, Some(login)), by(3, Some(search)), by(4, None)];
        let (mut t, now) = (Tickets::default(), Instant::now());
        // The pages answer in another order than they were asked.
        let tickets = [0, 1, 2, 3].map(|n| t.open(7 + n as u64, askers[n], now).to_string());
        for n in [2, 0, 3, 1] {
            t.reply(tickets[n].parse().unwrap(), format!("ok  {n}"), now);
        }
        for (n, ticket) in tickets.iter().enumerate() {
            for (m, asker) in askers.iter().enumerate() {
                let own = if n == m { format!("ok  {n}") } else { "error  no such ticket".into() };
                assert_eq!(t.ask(ticket, *asker, now), own, "{n} asked by {m}");
            }
        }
    }

    #[test]
    fn asking_for_what_is_another_s_does_not_keep_it() {
        let (mut t, now) = (Tickets::default(), Instant::now());
        let a = t.open(7, ME, now);
        assert_eq!(t.waiting(7), 1);
        assert_eq!(t.ask(&a.to_string(), Asker { terminal: 4, session: None }, now + secs(3)), "error  no such ticket");
        assert_eq!(t.sweep(now + secs(5)), [(Some(7), a)]);
        assert_eq!(t.waiting(7), 0);
    }

    #[test]
    fn a_prompt_is_answered_only_by_the_buttons_it_has() {
        let shift = CMD | ModifiersState::SHIFT;
        let enter = named(NamedKey::Enter);
        let delete = named(NamedKey::Backspace);
        let small = Offers { open: true, deny: true, ..Offers::default() };
        assert_eq!(key_use(&enter, None, CMD, None, ALL), KeyUse::Answer(Answer::Once));
        assert_eq!(key_use(&enter, None, shift, None, ALL), KeyUse::Answer(Answer::Always));
        assert_eq!(key_use(&delete, None, CMD, None, ALL), KeyUse::Answer(Answer::Deny));
        assert_eq!(key_use(&enter, None, CMD, None, small), KeyUse::Nothing);
        assert_eq!(key_use(&enter, None, shift, None, small), KeyUse::Nothing);
        assert_eq!(key_use(&delete, None, CMD, None, small), KeyUse::Answer(Answer::Deny));
        assert_eq!(key_use(&delete, None, CMD, None, Offers::default()), KeyUse::Nothing);
        assert_eq!(key_use(&enter, None, ModifiersState::empty(), None, ALL), KeyUse::Nothing);
        assert_eq!(key_use(&enter, None, CMD | ModifiersState::ALT, None, ALL), KeyUse::Nothing);
    }

    #[test]
    fn a_web_panes_own_keys() {
        let use_of = |c: &str, mods, action| key_use(&char_key(c), Some(c), mods, action, Offers::default());
        assert_eq!(use_of("[", CMD, None), KeyUse::Back);
        assert_eq!(use_of("]", CMD, None), KeyUse::Forward);
        assert_eq!(use_of(".", CMD, None), KeyUse::Stop);
        let shift = CMD | ModifiersState::SHIFT;
        assert_eq!(use_of("[", shift, Some(Action::PrevTab)), KeyUse::Run(Action::PrevTab));
        assert_eq!(use_of("l", CMD, Some(Action::WebPage)), KeyUse::Address);
        assert_eq!(use_of("l", shift, Some(Action::ToggleWebPanes)), KeyUse::Run(Action::ToggleWebPanes));
        assert_eq!(use_of("r", CMD, Some(Action::Reload)), KeyUse::Reload);
        assert_eq!(use_of("=", CMD, Some(Action::FontBigger)), KeyUse::Zoom(1));
        assert_eq!(use_of("o", CMD | ModifiersState::ALT, None), KeyUse::System);
        assert_eq!(use_of("o", shift, Some(Action::ToggleGlass)), KeyUse::Run(Action::ToggleGlass));
        assert_eq!(use_of("w", CMD, Some(Action::ClosePane)), KeyUse::Run(Action::ClosePane));
        let left = Action::Focus(Dir::Left);
        assert_eq!(key_use(&named(NamedKey::ArrowLeft), None, CMD | ModifiersState::ALT, Some(left), ALL), KeyUse::Run(left));
        // What acts on a terminal's text does nothing, nor do plain keys.
        assert_eq!(use_of("v", CMD, Some(Action::Paste)), KeyUse::Nothing);
        assert_eq!(use_of("a", CMD, Some(Action::SelectAll)), KeyUse::Nothing);
        assert_eq!(use_of("f", CMD, Some(Action::Find)), KeyUse::Find);
        assert_eq!(use_of("g", CMD, Some(Action::FindNext)), KeyUse::FindStep(true));
        // ⇧⌘G is the Git panel's until a search is open (`in_search`).
        assert_eq!(use_of("g", shift, Some(Action::ToggleGit)), KeyUse::Run(Action::ToggleGit));
        assert_eq!(use_of("g", shift, Some(crate::actions::in_search(Action::ToggleGit))), KeyUse::FindStep(false));
        // ⇧⌘↩ makes the pane bigger, unless a prompt could take it.
        assert_eq!(key_use(&named(NamedKey::Enter), None, shift, None, Offers::default()), KeyUse::Run(Action::Bigger));
        assert_eq!(key_use(&named(NamedKey::Enter), None, CMD, None, Offers::default()), KeyUse::Nothing);
        assert_eq!(use_of("a", ModifiersState::empty(), None), KeyUse::Nothing);
    }

    #[test]
    fn the_prompts_keys_are_the_pages_unless_it_asks() {
        assert!(answers("\r", true, true, false, false));
        for (chars, shift) in [("\r", false), ("\u{7f}", false)] {
            assert!(answers(chars, true, shift, false, false));
            assert!(!answers(chars, false, shift, false, false));
            assert!(!answers(chars, true, shift, true, false));
            assert!(!browsing::takes_key(chars, true, shift, false, false));
        }
        assert!(!answers("\u{7f}", true, true, false, false));
        assert!(!answers("a", true, false, false, false));
        // Numbers no other test uses: what is taken is kept for the app.
        let (pane, other) = (9001, 9002);
        set_takes(pane, Takes { asking: true, closing: false });
        assert!(takes_key(pane, "\r", true, false, false, false));
        assert!(!takes_key(pane, "\r", false, false, false, false), "a plain Return is always the page's");
        assert!(!takes_key(other, "\r", true, false, false, false), "another page asks nothing");
        set_takes(pane, Takes::default());
        assert!(!takes_key(pane, "\r", true, false, false, false));
        assert!(takes_key(pane, "t", true, false, false, false));
    }

    #[test]
    fn esc_is_the_pages_unless_it_closes_something_of_nyx() {
        let (pane, other) = (9003, 9004);
        let esc = |pane, cmd, shift| takes_key(pane, "\u{1b}", cmd, shift, false, false);
        assert!(!esc(pane, false, false), "the page's own");
        set_takes(pane, Takes { asking: false, closing: true });
        assert!(esc(pane, false, false) && !esc(pane, true, false) && !esc(pane, false, true));
        // A page in another window, in front or not, changes nothing here.
        set_takes(other, Takes::default());
        assert!(esc(pane, false, false) && !esc(other, false, false));
        set_takes(pane, Takes::default());
        assert!(!esc(pane, false, false));
    }

    #[test]
    fn a_page_that_opens_is_not_left_behind_one_that_fills_the_tab() {
        assert!(covers(Some(2), 3));
        assert!(!covers(Some(3), 3), "it is the one to be seen");
        assert!(!covers(None, 3));
    }

    #[test]
    fn a_held_key_toggles_once() {
        assert!(repeats(KeyUse::Zoom(1)) && repeats(KeyUse::FindStep(true)) && repeats(KeyUse::Run(Action::NextTab)));
        assert!(!repeats(KeyUse::Run(Action::Bigger)) && !repeats(KeyUse::Run(Action::Bookmark)) && !repeats(KeyUse::Reload));
        assert!(!repeats(KeyUse::Run(Action::ToggleWebPanes)) && !repeats(KeyUse::Run(Action::ToggleSwarm)));
    }

    #[test]
    fn a_pane_fills_its_tab_while_it_has_the_focus() {
        assert!(fills(Some(2), 2, &[1, 2]));
        assert!(!fills(None, 2, &[1, 2]));
        assert!(!fills(Some(2), 1, &[1, 2]), "the focus went to another");
        assert!(!fills(Some(2), 2, &[2]), "alone it fills it anyway");
        assert!(!fills(Some(3), 3, &[1, 2]), "it is gone");
    }

    #[test]
    fn hidden_pages_come_back_with_the_focus() {
        assert_eq!(out_of_sight(&[2, 3], 1, &[1, 2, 3]), [2, 3]);
        assert!(out_of_sight(&[2, 3], 3, &[1, 2, 3]).is_empty(), "all of them, not only the focused one");
        assert!(out_of_sight(&[], 1, &[1, 2]).is_empty());
        assert_eq!(out_of_sight(&[2, 3], 1, &[1, 3]), [3], "the other was closed");
        assert!(out_of_sight(&[2], 2, &[2]).is_empty(), "the terminal beside it was closed");
    }

    #[test]
    fn the_key_hides_shows_or_opens_a_page() {
        assert_eq!(toggled(false, 1, 2), Toggle::Hide);
        assert_eq!(toggled(true, 1, 2), Toggle::Show);
        assert_eq!(toggled(false, 2, 3), Toggle::Hide);
        assert_eq!(toggled(false, 0, 1), Toggle::Open);
        assert_eq!(toggled(false, 0, 3), Toggle::Open);
        assert_eq!(toggled(false, 1, 1), Toggle::Nothing);
        assert_eq!(toggled(false, 2, 2), Toggle::Nothing);
    }

    #[test]
    fn the_focus_goes_to_a_pane_that_shows() {
        assert_eq!(in_sight([2, 3, 1], &[2]), Some(3));
        assert_eq!(in_sight([1, 2], &[2]), Some(1));
        assert_eq!(in_sight([2], &[2]), None);
    }

    #[test]
    fn the_keys_for_a_page_from_any_pane() {
        let (shift, alt) = (ModifiersState::SHIFT, ModifiersState::ALT);
        assert_eq!(page_key(Some("."), CMD), Some(PageKey::TakeOver));
        assert_eq!(page_key(Some("."), CMD | shift), Some(PageKey::HandBack));
        assert_eq!(page_key(Some(">"), CMD | shift), Some(PageKey::HandBack));
        assert_eq!(page_key(Some("."), CMD | alt), Some(PageKey::GoTo));
        assert_eq!(page_key(Some("."), CMD | alt | shift), None);
        assert_eq!(page_key(Some("."), CMD | ModifiersState::CONTROL), None);
        assert_eq!(page_key(Some("."), ModifiersState::empty()), None);
        assert_eq!(page_key(Some(","), CMD), None);
        assert_eq!(page_key(None, CMD), None);
    }

    #[test]
    fn the_page_that_waits_comes_first() {
        let (me, agent, paused) = (Driver::Person, Driver::Agent("claude".into()), Driver::Paused("codex".into()));
        let at = |pane, driver, asking| Candidate { pane, driver, asking, focused: false };
        let all = [at(1, &me, false), at(2, &agent, false), at(3, &agent, true), at(4, &paused, false)];
        assert_eq!(acted_on(PageKey::GoTo, &all), Some(3));
        assert_eq!(acted_on(PageKey::TakeOver, &all), Some(3));
        assert_eq!(acted_on(PageKey::HandBack, &all), Some(4));
        assert_eq!(acted_on(PageKey::TakeOver, &all[..2]), Some(2));
        assert_eq!(acted_on(PageKey::HandBack, &all[..3]), None);
        assert_eq!(acted_on(PageKey::GoTo, &all[..1]), None);
        assert_eq!(acted_on(PageKey::TakeOver, &all[3..]), None);
        // The focused one is taken over first, if there is something to take.
        let focus = |i: usize| {
            let mut all = all.clone();
            all[i].focused = true;
            all
        };
        assert_eq!(acted_on(PageKey::TakeOver, &focus(1)), Some(2));
        assert_eq!(acted_on(PageKey::GoTo, &focus(1)), Some(3));
        assert_eq!(acted_on(PageKey::TakeOver, &focus(0)), Some(3));
        assert_eq!(acted_on(PageKey::TakeOver, &focus(3)), Some(3));
        // The person's own page asks to use the camera.
        let own = [at(1, &agent, false), at(2, &me, true)];
        assert_eq!(acted_on(PageKey::GoTo, &own), Some(2));
        assert_eq!(acted_on(PageKey::TakeOver, &own), Some(1));
        assert_eq!(acted_on(PageKey::TakeOver, &own[1..]), None);
        // A period typed with Shift is both keys: an agent is stopped first.
        assert_eq!(page_key_on(PageKey::HandBack, true, &all), Some((PageKey::TakeOver, 3)));
        assert_eq!(page_key_on(PageKey::HandBack, true, &all[3..]), Some((PageKey::HandBack, 4)));
        assert_eq!(page_key_on(PageKey::HandBack, false, &all), Some((PageKey::HandBack, 4)));
        assert_eq!(page_key_on(PageKey::HandBack, true, &all[..1]), None);
        assert_eq!(page_key_on(PageKey::GoTo, true, &all), Some((PageKey::GoTo, 3)));
    }

    #[test]
    fn a_key_held_down_ends_one_field_only() {
        let key = |k| field_key(&named(k), None, ModifiersState::empty(), None, false);
        assert!(!field_repeats(key(NamedKey::Escape)) && !field_repeats(key(NamedKey::Enter)));
        assert!(field_repeats(key(NamedKey::Backspace)) && field_repeats(key(NamedKey::ArrowDown)));
        assert!(!find_repeats(key(NamedKey::Escape)) && find_repeats(key(NamedKey::Enter)), "from match to match");
    }

    /// `text|` with the caret at the bar, after `key`.
    fn typed(key: Key, mods: ModifiersState, action: Option<Action>) -> String {
        let mut field = Rename::new("a.test", true);
        field.end();
        field.left();
        let shortcut = if let Key::Character(c) = &key { Some(c.as_str()) } else { None };
        match field_key(&key, shortcut, mods, action, false) {
            FieldKey::Edit(edit) => edit(&mut field),
            other => return format!("{other:?}"),
        }
        let all = if field.all { "*" } else { "" };
        format!("{all}{}|{}", &field.text[..field.cursor], &field.text[field.cursor..])
    }

    #[test]
    fn the_address_has_the_keys_of_a_text_field() {
        let none = ModifiersState::empty();
        assert_eq!(typed(named(NamedKey::ArrowLeft), none, None), "a.te|st");
        assert_eq!(typed(named(NamedKey::ArrowRight), none, None), "a.test|");
        assert_eq!(typed(named(NamedKey::ArrowLeft), CMD, None), "|a.test");
        assert_eq!(typed(named(NamedKey::End), none, None), "a.test|");
        assert_eq!(typed(named(NamedKey::Backspace), none, None), "a.te|t");
        assert_eq!(typed(named(NamedKey::Delete), none, None), "a.tes|");
        assert_eq!(typed(named(NamedKey::Backspace), CMD, None), "|t", "not the prompt's answer");
        assert_eq!(typed(char_key("a"), ModifiersState::CONTROL, None), "|a.test");
        assert_eq!(typed(char_key("a"), CMD, Some(Action::SelectAll)), "*a.test|");
        assert_eq!(typed(char_key("l"), CMD, Some(Action::WebPage)), "Pane(Address)", "from the search and the lists too");
        let shift = CMD | ModifiersState::SHIFT;
        assert_eq!(typed(char_key("L"), shift, Some(Action::ToggleWebPanes)), "Pane(Run(ToggleWebPanes))");
        assert_eq!(typed(named(NamedKey::Escape), none, None), "Cancel");
        assert_eq!(typed(named(NamedKey::Enter), none, None), "Commit");
        assert_eq!(typed(named(NamedKey::Enter), CMD, None), "Nothing");
        assert_eq!(typed(char_key("x"), none, None), "Type");
        assert_eq!(typed(named(NamedKey::Space), none, None), "Type");
        assert_eq!(typed(char_key("x"), ModifiersState::CONTROL, None), "Nothing");
        assert_eq!(typed(char_key("v"), CMD, Some(Action::Paste)), "Paste");
        assert_eq!(typed(char_key("w"), CMD, Some(Action::ClosePane)), "Pane(Run(ClosePane))");
        assert_eq!(typed(char_key("c"), CMD, Some(Action::Copy)), "Copy");
        assert_eq!(typed(char_key("x"), CMD, None), "Cut");
        assert_eq!(typed(char_key("x"), CMD | ModifiersState::SHIFT, None), "Nothing");
        assert_eq!(typed(char_key("z"), CMD, None), "Nothing");
        assert_eq!(typed(char_key("f"), CMD, Some(Action::Find)), "Pane(Find)");
        assert_eq!(typed(named(NamedKey::ArrowDown), none, None), "Step(1)");
        assert_eq!(typed(named(NamedKey::PageUp), none, None), "Page(-1)");
        let mut field = Rename::new("a.test", true);
        ends(-1)(&mut field);
        assert_eq!((field.cursor, field.all), (0, false));
        ends(1)(&mut field);
        assert_eq!(field.cursor, 6);
        let bigger = |asks| format!("{:?}", field_key(&named(NamedKey::Enter), None, CMD | ModifiersState::SHIFT, None, asks));
        assert_eq!((bigger(false).as_str(), bigger(true).as_str()), ("Pane(Run(Bigger))", "Nothing"));
        // The pane's own keys act on its page, not on the terminals.
        assert_eq!(typed(char_key("="), CMD, Some(Action::FontBigger)), "Pane(Zoom(1))");
        assert_eq!(typed(char_key("0"), CMD, Some(Action::FontReset)), "Pane(Zoom(0))");
        assert_eq!(typed(char_key("r"), CMD, Some(Action::Reload)), "Pane(Reload)");
        assert_eq!(typed(char_key("["), CMD, None), "Pane(Back)");
        assert_eq!(typed(char_key("."), CMD, None), "Pane(Stop)");
        assert_eq!(typed(char_key("o"), CMD | ModifiersState::ALT, None), "Pane(System)");
        assert!(keeps_address(KeyUse::Zoom(1)) && !keeps_address(KeyUse::Reload) && !keeps_address(KeyUse::Back));
        assert_eq!(typed(named(NamedKey::ArrowLeft), CMD | ModifiersState::ALT, Some(Action::Focus(Dir::Left))), "Pane(Run(Focus(Left)))");
    }

    #[test]
    fn the_page_has_the_keys_only_when_nothing_of_nyx_does() {
        assert!(page_has_keys(true, false, false));
        assert!(!page_has_keys(false, false, false));
        assert!(!page_has_keys(true, true, false));
        assert!(!page_has_keys(true, false, true));
    }

    #[test]
    fn a_page_at_rest_out_of_sight_wakes_nothing() {
        assert_eq!(look_every(true, true), Some(LOADING));
        assert_eq!(look_every(true, false), Some(LOOK));
        assert_eq!(look_every(false, true), Some(LOOK));
        assert_eq!(look_every(false, false), None);
        let now = Instant::now();
        assert!(!phone_sees(None, now) && phone_sees(Some(now), now) && !phone_sees(Some(now), now + PHONED));
    }

    #[test]
    fn a_page_the_person_took_wakes_nothing_out_of_sight() {
        let paused = Driver::Paused("claude".into());
        assert!(wakes(&paused, true) && !wakes(&paused, false));
        assert!(wakes(&Driver::Agent("claude".into()), false), "its clicks and loads go on");
        assert!(wakes(&Driver::Person, false));
    }

    #[test]
    fn a_terminal_takes_on_only_an_agents_page_nobody_drives() {
        let (me, agent) = (Profile::Person, Profile::Agent);
        assert_eq!(adopted([(1, me, None), (2, agent, Some(9)), (3, agent, None), (4, agent, None)]), Some(3));
        assert_eq!(adopted([(1, me, None), (2, agent, Some(9))]), None);
        assert_eq!(adopted([]), None);
    }

    #[test]
    fn agents_share_the_persons_store_unless_told_not_to() {
        assert_eq!(store_of(Profile::Agent, true), Profile::Person);
        assert_eq!(store_of(Profile::Agent, false), Profile::Agent);
        for shared in [true, false] {
            assert_eq!(store_of(Profile::Person, shared), Profile::Person);
            assert_eq!(store_of(Profile::Private, shared), Profile::Private, "never the person's");
        }
    }

    #[test]
    fn the_progress_line_moves_in_steps() {
        assert_eq!(step(0.401), step(0.42));
        assert!(step(0.401) < step(0.45));
        assert_eq!((step(0.0), step(1.0), step(7.0), step(f64::NAN)), (0.0, 1.0, 1.0, 0.0));
    }

    #[test]
    fn the_view_covers_the_page_band_in_points() {
        let at = frame(Rect::new(200.0, 100.0, 800.0, 600.0), 2.0);
        assert_eq!(at, Some(Frame { x: 100.0, y: 50.0, w: 400.0, h: 300.0 }));
        assert_eq!(frame(Rect::new(0.0, 0.0, 800.0, 1.0), 2.0), None);
        assert_eq!(frame(Rect::new(0.0, 0.0, 0.0, 600.0), 2.0), None);
        assert_eq!(frame(Rect::default(), 2.0), None);
    }

    #[test]
    fn a_tab_is_named_after_its_page() {
        assert_eq!(title(" Present\n modes ", "https://docs.nyx.test/a", ""), "Present modes");
        assert_eq!(title("", "https://www.nyx.test/a", ""), "nyx.test");
        assert_eq!(title("", "", "http://later.test/"), "later.test");
        assert_eq!(title(" \u{7}", "", ""), "New tab");
        assert_eq!(title("", "about:blank", ""), "New tab");
        assert_eq!(title("", "", "blob:https://a.test/1"), "a.test");
        assert_eq!(title("\u{202e}knab\u{200b} My\u{2066} bank\u{feff}", "", ""), "knab My bank");
        assert_eq!(title("\u{200b}\u{202e}", "https://a.test/", ""), "a.test", "nothing to be seen is no title");
        assert_eq!(title("👩\u{200d}💻", "", ""), "👩\u{200d}💻");
        // A very long one is cut, between characters.
        assert_eq!(title(&"ệ".repeat(TITLE), "", ""), "ệ".repeat(TITLE));
        assert_eq!(title(&"ệ".repeat(100_000), "", ""), format!("{}…", "ệ".repeat(TITLE)));
    }

    #[test]
    fn a_tabs_badge_is_what_matters_most() {
        let shared = Shared::default();
        let me = Page::new(Profile::Person, None, &shared);
        let agent = Page::new(Profile::Agent, Some("claude".into()), &shared);
        let mut paused = Page::new(Profile::Agent, Some("codex".into()), &shared);
        paused.take_over(Instant::now());
        let of = |pages: &[&Page]| badge(pages.iter().map(|p| p.view()), false);
        assert_eq!(of(&[]), None);
        assert_eq!(of(&[&me]), None);
        assert_eq!(of(&[&me, &agent]), Some(Badge::Driving("claude".into())));
        assert_eq!(of(&[&agent, &paused]), Some(Badge::You));
        let private = Page::new(Profile::Private, None, &shared);
        assert_eq!(of(&[&me, &private]), Some(Badge::Private));
        assert_eq!(of(&[&private, &agent]), Some(Badge::Driving("claude".into())));
        let mut waits = Page::new(Profile::Person, None, &shared);
        waits.dialog(Some("Sure?"), Instant::now());
        assert_eq!(of(&[&agent, &waits]), Some(Badge::NeedsYou));
        // The tab of a run in which a task failed.
        let of = |pages: &[&Page]| badge(pages.iter().map(|p| p.view()), true);
        assert_eq!(of(&[&agent, &waits]), Some(Badge::NeedsYou), "a worker that waits comes first");
        assert_eq!((of(&[&agent, &paused]), of(&[&agent])), (Some(Badge::Failed), Some(Badge::Failed)));
    }

    #[test]
    fn an_always_counts_for_all_a_page_asked_for() {
        assert_eq!(permitted(Permission::CameraAndMicrophone), [Kind::Camera, Kind::Microphone]);
        assert_eq!(permitted(Permission::Location), [Kind::Location]);
        assert!(permitted(Permission::Notifications).is_empty());
    }

    #[test]
    fn the_file_panel_names_the_site() {
        assert_eq!(choose_files("a.test", false), "Choose a file to send to a.test");
        assert_eq!(choose_files("", true), "Choose files to send to this page");
    }

    #[test]
    fn the_agent_is_named_after_its_program() {
        assert_eq!(agent_name(Some("claude")), "claude");
        assert_eq!(agent_name(Some(" ")), "agent");
        assert_eq!(agent_name(Some("nyx")), "agent");
        assert_eq!(agent_name(None), "agent");
    }
}
