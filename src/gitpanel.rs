//! The Git panel (⇧⌘G): a panel docked on the right of the window, under
//! the title bar and above the status bar, for the repository of the
//! focused pane. A rail on its left picks the section (Overview, Pull
//! requests, Commits, Branches); the rest shows that section's list, or an
//! item opened from it, one at a time (↩ pushes, Esc goes back).
//!
//! This module holds the panel's state and decides where every key goes;
//! `ui::git` draws it from the `GitView` made here. What a section shows
//! and the keys of its own come from its `Screen` (see `screen`).
//!
//! The keys are either the panes' or the panel's, never both: opening the
//! panel or clicking in it gives it the keys, Esc at its top level or a
//! click in a pane gives them back.
//!
//! The repository is read off the main thread (`worker`): the panel reads
//! the status every screen shares (`shared`) when it opens, when the
//! focused pane moves to another repository, when the window comes back
//! to the front, when the shell in the focused pane is back at its prompt
//! with files changed, after anything the panel did, and on `r`. Nothing
//! runs while it is hidden.

pub mod branches;
#[cfg(test)]
mod click_tests;
#[cfg(test)]
mod kept_tests;
pub mod commits;
pub mod create;
pub mod dialog;
pub mod diffpane;
pub mod github;
mod input;
pub mod list;
pub mod flow;
mod markdown;
pub mod overview;
pub mod pull;
pub mod pulls;
pub mod review;
pub mod rich;
pub mod screen;
pub mod shared;
pub mod textarea;
pub mod touch;
pub mod worker;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

pub use dialog::{Control, Dialog, Reply as DialogReply};
use input::Input;
pub use list::{ListState, Page, ROW_GAP, Stack, tops};
pub use screen::{BANNER, Command, Ctx, Repo, Reply, Screen};
use shared::{Loaded, Shared};
use worker::{Done, Hub, Job, To};

pub use crate::sidebar_menu::Mods;
use crate::ui::git::{Body, GitView, Hint, Icon, Mode, ScreenView, SheetGroup, SheetView};

/// Width of the panel in points, and below which window width it is
/// narrower.
pub const WIDTH: f32 = 640.0;
pub const NARROW_WIDTH: f32 = 520.0;
pub const NARROW_BELOW: f32 = 1180.0;
/// Below this window width the panel lies over the panes instead of
/// taking width from them.
pub const OVERLAY_BELOW: f32 = 1000.0;
/// The sections' rail on the panel's left.
pub const RAIL_W: f32 = 56.0;
/// The header (name, branch, sync) and its rule; the footer of key
/// hints.
pub const HEADER_H: f32 = 50.0;
pub const FOOTER_H: f32 = 34.0;
/// Around the body, and between its parts (filter, banner, list).
pub const PAD: f32 = 14.0;
pub const GAP: f32 = 12.0;
pub const FILTER_H: f32 = 30.0;
pub const BANNER_H: f32 = 40.0;
/// The line under stale rows saying what still works.
pub const FOOTNOTE_H: f32 = 40.0;
/// The window back to the front reads GitHub again for what was read
/// longer ago than this many seconds.
pub const BACK_AFTER: u64 = 30;
/// The shortcuts sheet: its title, a group's title and one row.
pub const SHEET_HEAD: f32 = 64.0;
pub const SHEET_GROUP: f32 = 45.0;
pub const SHEET_ROW: f32 = 24.0;
pub const SHEET_GAP: f32 = 18.0;
/// Two clicks on a row closer than this open it.
pub const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// A line of the wheel, in points.
pub const WHEEL_LINE: f32 = 40.0;

/// The panel's width in a window `window` points wide (not expanded).
pub fn width(window: f32) -> f32 {
    let w = if window < NARROW_BELOW { NARROW_WIDTH } else { WIDTH };
    w.min(window.max(0.0))
}

/// How the panel sits in a window `window` points wide.
pub fn mode(window: f32, expanded: bool) -> Mode {
    if expanded {
        Mode::Full
    } else if window < OVERLAY_BELOW {
        Mode::Overlay
    } else {
        Mode::Docked
    }
}

/// Points the panes give up to the panel: its width while it is open in a
/// window wide enough to dock it, else 0. Expanding it covers the panes
/// rather than taking more from them, so they keep their size.
pub fn docked(open: bool, window: f32) -> f32 {
    if open && window >= OVERLAY_BELOW { width(window) } else { 0.0 }
}

/// Height of the panel in a window `window` points tall: between the
/// title bar and the status bar.
pub fn panel_height(window: f32) -> f32 {
    crate::ui::content_rect(0.0, window, 1.0).h
}

/// Height of the body (right of the rail, between header and footer).
pub fn body_height(window: f32) -> f32 {
    (panel_height(window) - HEADER_H - FOOTER_H).max(0.0)
}

/// What a screen puts above its list: the filter field and the banner.
pub fn above_list(view: &ScreenView) -> f32 {
    view.filter.as_ref().map_or(0.0, |_| FILTER_H + GAP) + view.banner.as_ref().map_or(0.0, |_| BANNER_H + GAP)
}

/// Height of the list of `view` in a window `window` points tall.
pub fn list_height(window: f32, view: &ScreenView) -> f32 {
    let below = view.footnote.as_ref().map_or(0.0, |_| FOOTNOTE_H) + view.bar.as_ref().map_or(0.0, |b| b.height());
    // The Commits screen's detail is under its list.
    let below = below + if let Body::Commits(c) = &view.body { c.below } else { 0.0 };
    (body_height(window) - 2.0 * PAD - above_list(view) - below).max(0.0)
}

/// The heights of the rows of `view`, in points; none unless it lists rows.
pub fn heights(view: &ScreenView) -> Vec<f32> {
    match &view.body {
        Body::Rows(rows) => rows.iter().map(|r| r.height()).collect(),
        Body::Window(w) => w.heights.clone(),
        Body::Commits(c) => c.heights.clone(),
        _ => Vec::new(),
    }
}

/// Which rows of `view` can be selected (not a group's label, not a card).
pub fn stops(view: &ScreenView) -> Vec<bool> {
    match &view.body {
        Body::Rows(rows) => rows.iter().map(|r| r.selectable()).collect(),
        Body::Window(w) => w.stops.clone(),
        Body::Commits(c) => c.stops.clone(),
        _ => Vec::new(),
    }
}

/// The body is a list the panel moves in (else keys and the wheel go to
/// the screen: a diff scrolls itself).
pub fn has_list(view: &ScreenView) -> bool {
    matches!(view.body, Body::Rows(_) | Body::Window(_)) || matches!(&view.body, Body::Commits(c) if c.list_keys)
}

/// Height of the shortcuts sheet's content.
pub fn sheet_height(groups: &[SheetGroup]) -> f32 {
    let n = groups.len();
    SHEET_HEAD + groups.iter().map(|g| SHEET_GROUP + g.rows.iter().map(|r| sheet_row_height(&r.1)).sum::<f32>()).sum::<f32>() + SHEET_GAP * n.saturating_sub(1) as f32
}

/// A line of a sheet's row past its first.
pub const SHEET_LINE: f32 = 18.0;

/// Height of a sheet's row saying `what` (its lines split by `\n`).
pub fn sheet_row_height(what: &str) -> f32 {
    SHEET_ROW + what.matches('\n').count() as f32 * SHEET_LINE
}

/// The sheet's rows too long for their column (the narrow panel) wrapped
/// onto more lines (`\n`), never cut with "…": the column after the keys
/// in a body `width` points wide, as `ui::git::draw_sheet` lays it out
/// (keys by the mono font's advance `mono`).
fn sheet_wrap(groups: &mut [SheetGroup], width: f32, mono: f32) {
    // A keycap: its keys at 11 pt, 10 pt of room, at least 20 wide; 3
    // between two.
    let keys_w = |keys: &[String]| keys.iter().map(|k| (markdown::width(k, 11.0, Some(mono)) + 10.0).max(20.0)).sum::<f32>() + 3.0 * keys.len().saturating_sub(1) as f32;
    let widest = groups.iter().flat_map(|g| &g.rows).map(|(k, _)| keys_w(k)).fold(0.0, f32::max);
    let col = 84.0f32.max(widest + 12.0).min(width * 0.5);
    let room = width - 32.0 - col;
    if room <= 40.0 {
        return;
    }
    for (_, what) in groups.iter_mut().flat_map(|g| g.rows.iter_mut()) {
        let lines = markdown::wrap_plain(what, 13.0, room);
        if lines.len() > 1 {
            *what = lines.iter().map(|l| l.trim()).collect::<Vec<_>>().join("\n");
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Section {
    #[default]
    Overview,
    PullRequests,
    Commits,
    Branches,
}

impl Section {
    pub const ALL: [Section; 4] = [Section::Overview, Section::PullRequests, Section::Commits, Section::Branches];

    pub fn index(self) -> usize {
        self as usize
    }

    /// The letter after `g` that goes to it.
    pub fn key(self) -> &'static str {
        match self {
            Section::Overview => "o",
            Section::PullRequests => "p",
            Section::Commits => "c",
            Section::Branches => "b",
        }
    }

    pub fn of_key(key: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.key() == key)
    }

    pub fn title(self) -> &'static str {
        match self {
            Section::Overview => "Overview",
            Section::PullRequests => "Pull requests",
            Section::Commits => "Commits",
            Section::Branches => "Branches",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Section::Overview => Icon::Grid,
            Section::PullRequests => Icon::PullRequest,
            Section::Commits => Icon::Commit,
            Section::Branches => Icon::Branch,
        }
    }
}

/// A key as the panel takes it: winit's, without winit, so routing can be
/// tested. Characters are what the key types (with Shift: "G", "?").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Char(String),
    Enter,
    Escape,
    Tab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Backspace,
    Delete,
    Other,
}

impl Key {
    fn is(&self, c: &str) -> bool {
        matches!(self, Key::Char(k) if k == c)
    }
}

/// The text field that has the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// The current screen's `/` filter.
    Filter,
}

/// What the app does after the panel took a key or a click.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Taken; draw again.
    Handled,
    /// Not the panel's: a ⌘ key runs as the shortcut it is.
    Unhandled,
    /// Esc at the top level: the keys go back to the panes.
    ToPanes,
    /// ⌘V in a field: the clipboard's text goes in with `paste`.
    Paste,
    /// Open this web page in the browser.
    OpenUrl(String),
    /// Put this text on the clipboard.
    Copy(String),
    /// Type this at the focused pane's prompt without running it; the
    /// keys go back to the panes.
    TypeAtPrompt(String),
}

/// What the screens are given besides their own state.
struct Env {
    repo: Repo,
    git: Shared,
    /// Jobs screens asked for during a call (`Ctx::run`).
    jobs: RefCell<Vec<Job>>,
    /// The mono font's advance per point of size.
    mono: f32,
    /// GitHub, as every screen shares it.
    github: github::Store,
    /// ⇧ was held for the click being handled (a range of lines).
    shift: bool,
    /// The pointer's distance from the panel's right edge while the wheel
    /// turns.
    wheel: Option<f32>,
}

/// The `Ctx` of a screen call, from the panel's parts.
fn ctx<'a>(env: &'a Env, filter: &'a str, narrow: bool, list: &ListState, size: (f32, f32)) -> Ctx<'a> {
    Ctx {
        repo: &env.repo,
        filter,
        narrow,
        git: &env.git,
        jobs: &env.jobs,
        top: list.top,
        selected: list.selected,
        width: size.0,
        room: size.1,
        mono: env.mono,
        now: SystemTime::now(),
        github: &env.github,
        shift: env.shift,
        wheel: env.wheel,
    }
}

/// The repository `dir` is in, if any.
fn root_of(dir: &Path) -> Option<PathBuf> {
    let root = crate::sidebar::project_root(dir);
    root.join(".git").exists().then_some(root)
}

/// Whether `url` is an `https` page on `host` (a GitHub host, maybe with a
/// port) or a subdomain of it, with no user name, space or control
/// character in it.
fn link_opens(url: &str, host: Option<&str>) -> bool {
    let Some(host) = host.filter(|h| !h.is_empty()) else {
        return false;
    };
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    if url.len() > 8192 || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    if authority.contains(['@', '\\']) {
        return false;
    }
    let (at, host) = (authority.to_ascii_lowercase(), host.to_ascii_lowercase());
    at == host || at.strip_suffix(&host).is_some_and(|sub| sub.len() > 1 && sub.ends_with('.'))
}

/// `text` from a screen made one line of no control characters: what is
/// typed at a prompt, or put on the clipboard, never runs a command or
/// sends an escape sequence when it lands in a terminal.
fn one_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

pub struct Panel {
    pub open: bool,
    /// Over the whole window (⇧⌘\).
    pub expanded: bool,
    /// The panel has the keys, not the panes.
    pub focused: bool,
    section: Section,
    stacks: [Stack; 4],
    screens: Vec<Box<dyn Screen>>,
    filters: [Input; 4],
    /// The filter of the page shown when the page has its own
    /// (`Screen::own_filter`); emptied when another page shows.
    page_filter: Input,
    field: Option<Field>,
    /// `g` was typed: the next key picks a section (or `g` the first row).
    pending: bool,
    /// The shortcuts sheet is open, scrolled this far (points).
    sheet: Option<f32>,
    /// The action bar's "⋯" popover (the buttons it had no room for) is
    /// open.
    bar_more: bool,
    dialog: Option<Dialog>,
    /// The section whose screen asked for the dialog.
    dialog_section: Section,
    /// The key being handled is an auto-repeat of one held down (`held`):
    /// it confirms nothing.
    repeating: bool,
    env: Env,
    hub: Hub,
    /// When the header's "fetched … ago" next says something else.
    tick_at: Option<Instant>,
    /// The tasks of a test's panel, run by hand.
    #[cfg(test)]
    manual: worker::Manual,
    /// The screen ignored the last click on a button (`click_action`).
    #[cfg(test)]
    click_ignored: bool,
    /// The screen ignored the last key the panel gave it.
    #[cfg(test)]
    key_ignored: bool,
    /// The repository root of each directory seen in one.
    roots: HashMap<PathBuf, PathBuf>,
    /// The window's size in points.
    window: (f32, f32),
    /// The last click on a row: when, where, which row.
    last_click: Option<(Instant, Section, usize, usize)>,
    /// A page that wants the whole window shows (`Screen::full`): the
    /// panel's `expanded` from before it, to go back to.
    full_restore: Option<bool>,
    /// A job that changes the repository (a switch, a new branch, a
    /// commit, a pull) ended since `take_changed`: what the window shows
    /// of the panes' branch is read again.
    changed: bool,
    /// A word from the app over the list (`notify`): its strong part and
    /// the rest; it goes at the next key or click, or after `NOTICE_FOR`.
    notice: Option<(String, String)>,
    notice_until: Option<Instant>,
    /// The status kept on disk was asked for, in this repository.
    status_kept: bool,
    /// The status last saved to disk, so an unchanged one is not written
    /// again at every read.
    status_saved: Option<(Arc<nyx_git::Status>, bool)>,
}

/// How long a notice shows when no key or click comes.
pub const NOTICE_FOR: Duration = Duration::from_secs(4);

/// The soonest of `deadlines` still ahead of `now`, as the event loop
/// waits for it. One that has passed (a read due while the last is still
/// out) is no deadline: it would wake the loop over and over, and taken as
/// the soonest it hid the later ones (a notice's end), so nothing woke the
/// loop for them.
pub fn soonest(now: Instant, deadlines: impl IntoIterator<Item = Option<Instant>>) -> Option<Instant> {
    deadlines.into_iter().flatten().filter(|&at| at > now).min()
}

#[cfg(test)]
impl Default for Panel {
    /// A panel whose jobs wait until run by hand.
    fn default() -> Self {
        let (hub, manual) = Hub::manual();
        let mut p = Panel::with_hub(hub);
        p.manual = manual;
        // A test's panel reaches GitHub only when the test says how.
        p.env.github = github::Store::idle();
        p
    }
}

impl Panel {
    /// The panel of a window: jobs run on threads, and `wake` is called
    /// from them when answers wait for `poll`.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Panel {
        Panel::with_hub(Hub::threads(wake))
    }

    fn with_hub(hub: Hub) -> Panel {
        let screens = Section::ALL
            .iter()
            .map(|&section| match section {
                Section::Overview => Box::new(overview::Overview::default()) as Box<dyn Screen>,
                Section::Branches => Box::new(branches::Branches::default()) as Box<dyn Screen>,
                Section::Commits => Box::new(commits::Commits::default()) as Box<dyn Screen>,
                Section::PullRequests => Box::new(pulls::Pulls::default()) as Box<dyn Screen>,
            })
            .collect();
        Panel {
            open: false,
            expanded: false,
            focused: false,
            section: Section::Overview,
            stacks: Default::default(),
            screens,
            filters: Default::default(),
            page_filter: Input::default(),
            field: None,
            pending: false,
            sheet: None,
            bar_more: false,
            dialog: None,
            dialog_section: Section::Overview,
            repeating: false,
            env: Env { repo: Repo::default(), git: Shared::default(), jobs: RefCell::default(), mono: 0.6, github: github::Store::default(), shift: false, wheel: None },
            hub,
            tick_at: None,
            #[cfg(test)]
            manual: worker::Manual::default(),
            #[cfg(test)]
            click_ignored: false,
            #[cfg(test)]
            key_ignored: false,
            roots: HashMap::new(),
            window: (WIDTH * 2.0, 900.0),
            last_click: None,
            full_restore: None,
            changed: false,
            notice: None,
            notice_until: None,
            status_kept: false,
            status_saved: None,
        }
    }

    /// Put `screen` in place of the section's current one (tests).
    #[cfg(test)]
    pub fn set_screen(&mut self, section: Section, screen: Box<dyn Screen>) {
        self.screens[section.index()] = screen;
        self.stacks[section.index()] = Stack::default();
    }

    /// The panel is open and has the keys.
    pub fn keys(&self) -> bool {
        self.open && self.focused
    }

    /// A text field of the panel has the keys (and an input method's caret).
    pub fn editing(&self) -> bool {
        self.keys() && (self.field.is_some() || self.screen_editing() || self.dialog.as_ref().is_some_and(Dialog::editing))
    }

    /// A field of the current screen has the keys.
    fn screen_editing(&self) -> bool {
        let i = self.section.index();
        self.screens[i].editing(&self.stacks[i].top().page)
    }

    /// The width of a mono font's character per point of its size, as the
    /// GPU measures it.
    pub fn set_mono(&mut self, advance: f32) {
        if advance.is_finite() && advance > 0.0 {
            self.env.mono = advance;
        }
    }

    /// The interface font's average width per point of its size, as the
    /// GPU measures it on running text: bodies wrap at their real width.
    pub fn set_ui_advance(&mut self, advance: f32) {
        markdown::set_ui_advance(advance);
    }

    /// The interface font's advance for each printable ASCII character
    /// (`markdown::set_ui_advances`): text wraps where it is drawn to.
    pub fn set_ui_advances(&mut self, table: Vec<f32>) {
        markdown::set_ui_advances(table);
    }

    /// The panel's text field that has the keys (tests).
    #[cfg(test)]
    pub fn field(&self) -> Option<Field> {
        self.field.filter(|_| self.open)
    }

    pub fn set_window(&mut self, width: f32, height: f32) {
        self.window = (width, height);
    }

    /// Points the panes give up to the panel in this window.
    pub fn docked(&self) -> f32 {
        docked(self.open, self.window.0)
    }

    pub fn mode(&self) -> Mode {
        mode(self.window.0, self.expanded)
    }

    /// Show or hide; shown, it has the keys and reads the repository.
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.focused = self.open;
        if self.open {
            self.reload();
        } else {
            self.leave_field();
            self.close_menus();
            self.pending = false;
        }
        self.sync_full();
    }

    pub fn toggle_expanded(&mut self) {
        self.expanded = !self.expanded;
        // Narrowed by hand over a review: it stays as chosen after it.
        if self.full_restore.is_some() && !self.expanded {
            self.full_restore = Some(false);
        }
    }

    /// Over the whole width, or back. One that was `hidden` until now comes
    /// over the whole width, whatever it was when it was hidden.
    pub fn expand(&mut self, hidden: bool) {
        if !hidden {
            return self.toggle_expanded();
        }
        self.expanded = true;
        // Also after a review it opened on.
        if self.full_restore.is_some() {
            self.full_restore = Some(true);
        }
    }

    /// The keys go back to the panes; the panel stays as it is. A menu
    /// open closes: none waits out of sight to take keys meant for the
    /// panes later.
    pub fn blur(&mut self) {
        self.focused = false;
        self.pending = false;
        self.leave_field();
        self.close_menus();
    }

    /// Close every screen's menus and pickers.
    pub fn close_menus(&mut self) {
        self.bar_more = false;
        for s in &mut self.screens {
            s.close_menu();
        }
    }

    /// The keys go to what the panel may lie over: they leave it, and it
    /// stops hiding what gets them. Expanded, it narrows (a review it
    /// widened stays narrowed after, as when narrowed by hand); over the
    /// panes in a narrow window (`overlay_too`), it closes. Docked, it
    /// stays as it is. Whether it closed, and whether it narrowed.
    pub fn let_go(&mut self, overlay_too: bool) -> (bool, bool) {
        self.blur();
        if !self.open {
            return (false, false);
        }
        let narrowed = self.expanded;
        if narrowed {
            self.toggle_expanded();
        }
        let closed = overlay_too && self.mode() == Mode::Overlay;
        if closed {
            self.toggle();
        }
        (closed, narrowed)
    }

    /// Say `strong` and `text` over the list until the next key or click,
    /// or for `NOTICE_FOR`.
    pub fn notify(&mut self, strong: &str, text: &str) {
        self.notice = Some((strong.into(), text.into()));
        self.notice_until = Some(Instant::now() + NOTICE_FOR);
    }

    /// A notice shows over the page: the panel's own or the screen's.
    fn notice_shown(&self) -> bool {
        self.notice.is_some() || self.screen_view().notice.is_some()
    }

    /// A key or a click: the notices of the panel and of the screen shown go.
    fn dismiss(&mut self) {
        self.notice = None;
        self.notice_until = None;
        let i = self.section.index();
        self.screens[i].dismiss();
    }

    fn leave_field(&mut self) {
        self.field = None;
        self.page_filter.preedit.clear();
        for f in &mut self.filters {
            f.preedit.clear();
        }
        for s in &mut self.screens {
            s.leave_field();
        }
    }

    /// Drop what an input method is composing; whether there was any.
    pub fn end_composition(&mut self) -> bool {
        let mut had = !self.page_filter.preedit.is_empty() || self.filters.iter().any(|f| !f.preedit.is_empty());
        if let Some((a, _)) = self.dialog.as_mut().and_then(|d| d.field.as_deref_mut()) {
            had |= !a.preedit.is_empty();
            a.preedit.clear();
        }
        self.page_filter.preedit.clear();
        for f in &mut self.filters {
            f.preedit.clear();
        }
        for s in &mut self.screens {
            had |= s.end_composition();
        }
        had
    }

    /// Follow the focused pane's directory `dir`, in a repository whose
    /// branch the status bar shows as `branch`.
    pub fn follow(&mut self, dir: Option<&Path>, branch: Option<&str>) {
        if let Some(dir) = dir
            && self.env.repo.dir.as_deref() != Some(dir)
        {
            // Only a repository is remembered: a directory that is not
            // one is looked at again each time, as `git init` or `git
            // clone` in the shell can make it one.
            let root = match self.roots.get(dir) {
                Some(root) => Some(root.clone()),
                None => {
                    let root = root_of(dir);
                    if let Some(root) = &root {
                        if self.roots.len() > 256 {
                            self.roots.clear();
                        }
                        self.roots.insert(dir.to_path_buf(), root.clone());
                    }
                    root
                }
            };
            self.env.repo.dir = Some(dir.to_path_buf());
            self.env.repo.root = root;
            // Jobs work in the repository, or where one can be started.
            let place = self.env.repo.root.clone().or_else(|| self.env.repo.dir.clone());
            if self.hub.set_place(place) {
                self.env.git = Shared::default();
                self.status_kept = false;
                self.status_saved = None;
                self.stacks = Default::default();
                // A filter typed for one repository's lists is not another's.
                self.filters = Default::default();
                self.field = None;
                self.dialog = None;
                self.last_click = None;
                self.env.github.forget();
                for s in &mut self.screens {
                    s.forget();
                }
                self.sync_full();
                self.sync_running();
                if self.open {
                    self.reload();
                }
            }
        }
        self.env.repo.branch = branch.map(str::to_string);
    }

    /// Read the status again, if the panel shows: the window came back,
    /// the shell is back at its prompt, `r`, Retry. Outside a repository
    /// the directory is looked at again: it may have become one.
    pub fn refresh(&mut self) {
        if self.open
            && self.env.repo.root.is_none()
            && let Some(dir) = self.env.repo.dir.clone()
            && root_of(&dir).is_some()
        {
            // Seen again from the start, as after the panel's own init.
            self.hub.set_place(None);
            self.env.repo.dir = None;
            let branch = self.env.repo.branch.clone();
            self.follow(Some(&dir), branch.as_deref());
            return;
        }
        if self.open && self.env.repo.root.is_some() {
            self.hub.submit(shared::status_job(), To::Panel);
            // The status as it was last time shows while it is read: asked
            // after the read, never in its place.
            if self.env.git.first_load()
                && !std::mem::replace(&mut self.status_kept, true)
                && let Some(job) = shared::load_local::<Loaded>(self.env.repo.root.as_deref(), self.env.github.local(), "status-kept", "status".into())
            {
                self.hub.submit(job, To::Panel);
            }
            self.sync_running();
        }
    }

    /// Read the status and what each screen shows (the panel opened, the
    /// repository is another).
    fn reload(&mut self) {
        self.refresh();
        if self.open {
            self.env.github.refresh();
            for s in Section::ALL {
                self.with_section(s, |sc, page, _, ctx| sc.reload(page, ctx));
            }
            self.with_section(self.section, |sc, page, _, ctx| sc.shown(page, ctx));
        }
    }

    /// Start a repository in the directory that is not in one.
    fn init_repo(&mut self) {
        if self.env.repo.root.is_some() || self.env.repo.dir.is_none() {
            return;
        }
        self.hub.submit(Job::new(worker::INDEX, "init", |at| nyx_git::Repo::init(at.place()).map(drop)).changing(), To::Panel);
        self.sync_running();
    }

    /// What runs, copied for the screens.
    fn sync_running(&mut self) {
        self.env.git.running = self.hub.busy().into_iter().collect();
    }

    /// Submit the jobs the screen of `section` asked for in its last call.
    fn drain(&mut self, section: Section) {
        let jobs = std::mem::take(&mut *self.env.jobs.borrow_mut());
        for j in jobs {
            self.hub.submit(j, To::Screen(section));
        }
        self.github_jobs();
        self.sync_running();
    }

    /// Start what the GitHub store asks for, while the panel shows; how
    /// many jobs that was.
    fn github_jobs(&mut self) -> usize {
        if !self.open || self.env.repo.root.is_none() {
            return 0;
        }
        let jobs = self.env.github.jobs();
        let n = jobs.len();
        for j in jobs {
            self.hub.submit(j, To::Panel);
        }
        n
    }

    /// The GitHub store's next read, every few minutes while the panel
    /// shows in a window that has the focus (`focused`): when it is due,
    /// as a deadline for the event loop. The app calls it through
    /// `Watched::github_due` (tests).
    #[cfg(test)]
    pub fn github_due(&mut self, now: Instant, focused: bool) -> Option<Instant> {
        self.github_due_started(now, focused).0
    }

    /// `github_due`, and whether a read was started (the view changes).
    fn github_due_started(&mut self, now: Instant, focused: bool) -> (Option<Instant>, bool) {
        let live = focused && self.open && self.env.repo.root.is_some();
        let mut at = soonest(now, [self.env.github.due(now, live)]);
        let mut started = false;
        if live {
            started = self.github_jobs() > 0;
            // The screens' own reads to ask again (a merge state GitHub is
            // still working out, a list just changed, the rechecks after a
            // write).
            for sec in Section::ALL {
                let (asked, next) = self.with_section(sec, |s, _, _, c| s.due(now, c));
                started |= asked;
                at = soonest(now, [at, next]);
            }
            self.sync_running();
        }
        (at, started)
    }

    /// Whether a link from the panel opens in the browser: an `https`
    /// page on the repository's GitHub host or one of its subdomains. The
    /// links come from GitHub, some from whoever posted a check; anything
    /// else (another scheme, a file, an option for `open`) could start
    /// another program.
    pub fn may_open(&self, url: &str) -> bool {
        link_opens(url, self.env.github.offline_handle().map(|gh| gh.host()))
    }

    /// Take the answers that came; true when any did (draw again).
    pub fn poll(&mut self) -> bool {
        let answers = self.hub.poll();
        let any = !answers.is_empty();
        for d in answers {
            self.deliver(d);
        }
        any
    }

    /// Run the jobs a test's panel has waiting, and take their answers.
    #[cfg(test)]
    fn run_jobs(&mut self) -> usize {
        let mut n = 0;
        loop {
            let answers = self.manual.run_all();
            if answers.is_empty() {
                return n;
            }
            for d in answers {
                n += 1;
                if let Some(d) = self.hub.receive(d) {
                    self.deliver(d);
                }
            }
        }
    }

    /// A fresh answer, to whom it is for.
    fn deliver(&mut self, d: Done) {
        self.sync_running();
        let reread = d.changes || d.lane == worker::REMOTE;
        self.changed |= d.changes;
        match d.to {
            To::Panel if d.tag == "status" => {
                let kept = self.remember();
                let files = |g: &shared::Shared| g.status.as_ref().map(|st| (st.staged.len() + st.unstaged.len() + st.untracked.len(), st.head.clone()));
                let before = files(&self.env.git);
                let read = d.take::<Loaded>();
                self.keep_status(read.as_ref().ok());
                self.env.git.loaded(read);
                // The files changed outside the shell (an editor, another
                // app; seen by the panel's watch): the status bar's "±n" of
                // the panes in this repository is read again too.
                if before.is_some() && files(&self.env.git) != before {
                    self.changed = true;
                }
                self.restore(kept);
                for s in Section::ALL {
                    self.with_section(s, |sc, page, _, ctx| sc.changed(page, ctx));
                }
            }
            To::Panel if d.tag == "status-kept" => {
                // Shown as it is (faded) until the read answers; the
                // screens follow the status when that one comes.
                if let Ok(Some(c)) = d.take::<Option<nyx_git::github::Cached<Loaded>>>() {
                    self.env.git.show_kept(c.value);
                }
            }
            To::Panel if d.tag == "init" => match d.result {
                Ok(_) => {
                    // Seen again from the start: the directory is a
                    // repository now.
                    self.roots.clear();
                    self.hub.set_place(None);
                    let (dir, branch) = (self.env.repo.dir.take(), self.env.repo.branch.clone());
                    self.follow(dir.as_deref(), branch.as_deref());
                    return;
                }
                Err(e) => self.env.git.error = Some(e),
            },
            To::Panel if d.lane == github::LANE => {
                self.env.github.done(d, Instant::now());
                for s in Section::ALL {
                    self.with_section(s, |sc, page, _, ctx| sc.changed(page, ctx));
                }
                self.github_jobs();
            }
            To::Panel => {}
            To::Screen(s) => {
                // An answer can change the rows: the selections stay on
                // their items, as across a status read.
                let kept = self.remember();
                let touches = touch::of(d.tag);
                let reply = self.with_section(s, |sc, _, _, ctx| sc.done(d, ctx));
                if let Some(t) = touches {
                    self.touched(t);
                }
                self.restore(kept);
                self.apply_in(s, reply);
                self.sync_full();
                if touches.is_some_and(|t| t.status) && !reread {
                    self.refresh();
                }
            }
        }
        if reread {
            self.refresh();
        }
        self.ensure_selection();
    }

    /// Keep `read`, a status just read, on disk for the next time the
    /// repository shows, unless it is the one saved last.
    fn keep_status(&mut self, read: Option<&Loaded>) {
        let Some(l) = read else {
            return;
        };
        if self.status_saved.as_ref().is_some_and(|(st, remote)| **st == l.status && *remote == l.has_remote) {
            return;
        }
        if let Some(job) = shared::save_local(self.env.repo.root.as_deref(), self.env.github.local(), "status".into(), l.clone()) {
            self.status_saved = Some((Arc::new(l.status.clone()), l.has_remote));
            self.hub.submit(job, To::Panel);
        }
    }

    /// A write answered (`touch`): the GitHub store reads again now and
    /// after a moment, and every screen, shown or not, follows what it
    /// holds of what the write changed. The status is read again by the
    /// caller.
    fn touched(&mut self, t: touch::Touches) {
        if t.hub {
            self.env.github.refresh();
            self.env.github.recheck(Instant::now());
        }
        for s in Section::ALL {
            self.with_section(s, |sc, page, _, ctx| sc.touched(&t, page, ctx));
        }
        self.env.github.settle(Instant::now());
    }

    /// The window got (`true`) or lost the focus. Back in front, what
    /// shows is read again (`came_back`). Neither way closes a popover,
    /// changes the selection or moves the keys: a click on a window at
    /// the back can come with the focus going to it and away again
    /// (macOS may not let the app come forward), and a sort, ⋯ or ☺
    /// menu that click opened closed behind the user's back, so the next
    /// Esc found nothing to close and gave the keys to the terminal.
    pub fn window_focus(&mut self, focused: bool) {
        if focused {
            self.came_back();
        }
    }

    /// The window came back to the front: the status, and what the
    /// section shown reads from GitHub when it was read a while ago
    /// (changed on github.com meanwhile).
    pub fn came_back(&mut self) {
        self.refresh();
        if self.open && self.env.repo.root.is_some() {
            self.env.github.refresh_if_older(Duration::from_secs(BACK_AFTER));
            self.with_section(self.section, |sc, page, _, ctx| sc.back(page, ctx));
        }
    }

    /// Whether a job of the panel changed the repository since the last
    /// call, so HEAD may have moved under the window's branch chip; the
    /// repository's root with it.
    pub fn take_changed(&mut self) -> Option<PathBuf> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        self.env.repo.root.clone()
    }

    /// The id of each selected row of every page, before the rows change;
    /// and whether the current list's selection is in view.
    fn remember(&self) -> (Vec<(usize, usize, String)>, bool) {
        let size = self.body_size();
        let mut kept = Vec::new();
        for s in Section::ALL {
            let i = s.index();
            for (k, f) in self.stacks[i].frames().iter().enumerate() {
                let Some(row) = f.list.selected else {
                    continue;
                };
                let c = ctx(&self.env, self.filter_of(i, &f.page), self.narrow(), &f.list, size);
                if let Some(id) = self.screens[i].row_id(&f.page, row, &c) {
                    kept.push((i, k, id));
                }
            }
        }
        (kept, self.selection_in_view())
    }

    /// The current list's selected row shows (some of it), or nothing is
    /// selected.
    fn selection_in_view(&self) -> bool {
        let view = self.screen_view();
        let (h, room) = (heights(&view), list_height(self.window.1, &view));
        let list = &self.stacks[self.section.index()].top().list;
        list.selected.filter(|&i| i < h.len()).is_none_or(|i| {
            let t = tops(&h)[i];
            t + h[i] > list.top && t < list.top + room
        })
    }

    /// The selections back on the rows of `remember`, where they are now;
    /// a row gone leaves the selection where it was (the next row). The
    /// scroll stays where it was (inside the rows), and follows the
    /// selection only when the selection was in view: a list scrolled away
    /// from it (to the branch card, above an open commit message) does not
    /// jump back to it at every read.
    fn restore(&mut self, (kept, shown): (Vec<(usize, usize, String)>, bool)) {
        let size = self.body_size();
        let narrow = self.narrow();
        for (i, k, id) in kept {
            let Some(f) = self.stacks[i].frames().get(k) else {
                continue;
            };
            let c = ctx(&self.env, self.filter_of(i, &f.page), narrow, &f.list, size);
            let at = self.screens[i].row_of(&f.page, &id, &c);
            if let Some(row) = at {
                self.stacks[i].frames_mut()[k].list.selected = Some(row);
            }
        }
        self.on_list(1, |l, h, v| if shown { l.reveal(h, v) } else { l.clamp(h, v) });
    }

    /// Whether the header's "fetched … ago" changes: when it next does,
    /// as a deadline for the event loop, and whether that time has come
    /// (draw again).
    pub fn due(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let fire = self.tick_at.is_some_and(|at| at <= now);
        if fire || self.tick_at.is_none() {
            let fetched = self.env.git.status.as_ref().filter(|_| self.open).and_then(|st| st.last_fetch);
            // A little after the change, so the text has changed by then.
            self.tick_at = fetched.map(|t| now + shared::ago_changes_in(shared::age(t, SystemTime::now())) + Duration::from_millis(250));
        }
        // The app's notice goes by itself after a while.
        let mut gone = self.notice_until.is_some_and(|at| at <= now);
        if gone {
            self.notice = None;
            self.notice_until = None;
        }
        // So do the screens' (a refusal of a key): whether the window has
        // the focus or not, as nothing is read for them.
        let mut next = soonest(now, [self.tick_at, self.notice_until]);
        for s in self.screens.iter_mut() {
            let (went, at) = s.expire(now);
            gone |= went;
            next = soonest(now, [next, at]);
        }
        (fire || gone, next)
    }

    /// The panel is at its narrow width.
    fn narrow(&self) -> bool {
        self.window.0 < NARROW_BELOW && !self.expanded
    }

    /// The body's room inside its padding, in points.
    fn body_size(&self) -> (f32, f32) {
        let w = match self.mode() {
            Mode::Full => self.window.0,
            _ => width(self.window.0),
        };
        ((w - RAIL_W - 2.0 * PAD).max(0.0), (body_height(self.window.1) - 2.0 * PAD).max(0.0))
    }

    fn screen_view(&self) -> ScreenView {
        let i = self.section.index();
        let frame = self.stacks[i].top();
        let c = ctx(&self.env, self.filter_of(i, &frame.page), self.narrow(), &frame.list, self.body_size());
        let mut view = self.screens[i].view(&frame.page, &c);
        // The app's word goes over the screen's own notice while it shows.
        if let Some((strong, text)) = &self.notice {
            view.notice = Some(crate::ui::git::BannerView { strong: strong.clone(), text: text.clone(), action: None });
        }
        view
    }

    /// Run `f` on the current list with its rows' heights and the room
    /// it has; the selection then moves on, in direction `dir`, past rows
    /// that cannot be selected.
    /// A list with a row of its own to open on (`Screen::first_row`: the
    /// current branch, HEAD) opens with it selected, so the action bar is
    /// for what shows selected.
    fn ensure_selection(&mut self) {
        if !self.open || self.dialog.is_some() {
            return;
        }
        let i = self.section.index();
        if self.stacks[i].top().list.selected.is_some() {
            return;
        }
        let view = self.screen_view();
        if !has_list(&view) {
            return;
        }
        let st = stops(&view);
        let want = self.with_screen(|s, page, _, ctx| s.first_row(page, ctx));
        if let Some(row) = want.filter(|&r| st.get(r).copied().unwrap_or(false)) {
            self.on_list(1, |l, h, v| l.select(row, h, v));
        }
    }

    fn on_list(&mut self, dir: isize, f: impl FnOnce(&mut ListState, &[f32], f32)) {
        let view = self.screen_view();
        let (h, room, stops) = (heights(&view), list_height(self.window.1, &view), stops(&view));
        let list = &mut self.stacks[self.section.index()].top_mut().list;
        f(list, &h, room);
        list.settle(dir, &stops, &h, room);
        self.with_screen(|s, page, row, ctx| s.moved(page, row, ctx));
    }

    /// The current screen with its page, selected row and context.
    fn with_screen<R>(&mut self, f: impl FnOnce(&mut dyn Screen, &Page, Option<usize>, &Ctx) -> R) -> R {
        self.with_section(self.section, f)
    }

    /// The screen of `section` with its page, selected row and context;
    /// the jobs it asks for are submitted after.
    fn with_section<R>(&mut self, section: Section, f: impl FnOnce(&mut dyn Screen, &Page, Option<usize>, &Ctx) -> R) -> R {
        let (narrow, size) = (self.narrow(), self.body_size());
        let i = section.index();
        let frame = self.stacks[i].top();
        let r = {
            let filter = if self.screens[i].own_filter(&frame.page) { &self.page_filter.text } else { &self.filters[i].text };
            let c = ctx(&self.env, filter, narrow, &frame.list, size);
            f(self.screens[i].as_mut(), &frame.page, frame.list.selected, &c)
        };
        self.drain(section);
        r
    }

    fn apply(&mut self, reply: Reply) -> Outcome {
        self.apply_in(self.section, reply)
    }

    /// Do what the screen of `section` replied.
    fn apply_in(&mut self, section: Section, reply: Reply) -> Outcome {
        match reply {
            Reply::Ignored | Reply::Handled => {}
            Reply::Push(page) => {
                self.screens[section.index()].close_menu();
                // A picker (a page with its own filter) opens typing into
                // its filter: letters filter, ↑ ↓ move, ↩ picks.
                let picker = self.screens[section.index()].own_filter(&page);
                self.stacks[section.index()].push(page);
                if picker && section == self.section {
                    self.page_filter = Input::default();
                    self.field = Some(Field::Filter);
                }
            }
            Reply::Confirm(d) => {
                self.leave_field();
                self.dialog = Some(d);
                self.dialog_section = section;
            }
            Reply::Command(Command::InitRepo) => self.init_repo(),
            Reply::Command(Command::Retry) => {
                // `r`: GitHub too (the attention rows, the branch chips),
                // not only the status.
                self.env.github.refresh();
                self.refresh();
                self.github_jobs();
                self.sync_running();
            }
            Reply::Command(Command::OpenUrl(url)) => return Outcome::OpenUrl(url),
            // A SHA or a link, some read from GitHub: one line.
            Reply::Command(Command::Copy(text)) => return Outcome::Copy(one_line(&text)),
            Reply::Command(Command::TypeAtPrompt(text)) => {
                self.blur();
                return Outcome::TypeAtPrompt(one_line(&text));
            }
            Reply::Command(Command::Back) => {
                self.screens[section.index()].close_menu();
                self.stacks[section.index()].pop();
            }
            Reply::Command(Command::Show(to, page)) => {
                self.go(to);
                if self.stacks[to.index()].top().page != page {
                    self.stacks[to.index()] = Stack::default();
                    self.stacks[to.index()].push(page);
                    self.with_section(to, |sc, page, _, ctx| sc.shown(page, ctx));
                }
            }
            Reply::Paste => return Outcome::Paste,
            Reply::Select(row) => {
                let i = section.index();
                self.stacks[i].frames_mut()[0].list.selected = Some(row);
                if section == self.section && self.stacks[i].depth() == 1 {
                    self.on_list(1, |l, h, v| l.reveal(h, v));
                }
            }
        }
        Outcome::Handled
    }

    /// The dialog was confirmed: its screen is told. Not by a key held
    /// down: its first press may have opened the dialog (or a job's
    /// answer did while it was held), so only a fresh press or a click
    /// confirms; the dialog stays open.
    fn confirm(&mut self, tag: String, check: bool, radio: usize, text: String) -> Outcome {
        if self.repeating {
            return Outcome::Handled;
        }
        self.dialog = None;
        let s = self.dialog_section;
        let reply = self.with_section(s, |sc, _, _, ctx| sc.confirmed(&tag, check, radio, &text, ctx));
        self.apply_in(s, reply)
    }

    /// The page shown wants the whole window (a pull request's review):
    /// the panel spreads over it while that page shows, and goes back to
    /// the width it had when it is left (Esc, another section, another
    /// repository).
    fn sync_full(&mut self) {
        self.page_changed();
        let i = self.section.index();
        let want = self.open && self.screens[i].full(&self.stacks[i].top().page);
        match (want, self.full_restore) {
            (true, None) => {
                self.full_restore = Some(self.expanded);
                self.expanded = true;
            }
            (false, Some(before)) => {
                self.full_restore = None;
                self.expanded = before;
            }
            _ => {}
        }
    }

    /// The section shown.
    pub fn section(&self) -> Section {
        self.section
    }

    /// Go to `section`, as `g` and its letter or a click on the rail do.
    pub fn go(&mut self, section: Section) {
        let other = self.section != section;
        if other {
            self.close_menus();
        }
        self.section = section;
        self.pending = false;
        self.leave_field();
        if other && self.open {
            self.with_section(section, |sc, page, _, ctx| sc.shown(page, ctx));
        }
        self.sync_full();
        self.ensure_selection();
    }

    /// Open the selected row (↩).
    fn open_selected(&mut self) -> Outcome {
        // A page that is not a list of pages to open takes ↩ itself.
        let reply = self.with_screen(|s, page, row, ctx| s.enter(page, row, ctx));
        if reply != Reply::Ignored {
            return self.apply(reply);
        }
        let Some(row) = self.stacks[self.section.index()].top().list.selected else {
            return Outcome::Handled;
        };
        self.open_row(row)
    }

    fn open_row(&mut self, row: usize) -> Outcome {
        if let Some(page) = self.with_screen(|s, page, _, ctx| s.open(page, row, ctx)) {
            self.screens[self.section.index()].close_menu();
            self.stacks[self.section.index()].push(page);
        }
        Outcome::Handled
    }

    fn input(&mut self, field: Field) -> &mut Input {
        match field {
            Field::Filter if self.own_filter() => &mut self.page_filter,
            Field::Filter => &mut self.filters[self.section.index()],
        }
    }

    /// A key while the panel has them.
    pub fn key(&mut self, key: &Key, m: Mods) -> Outcome {
        // Esc over a notice only puts it away: the keys stay in the panel
        // (it does not also go back a page, or give them to the terminal).
        let noticed = *key == Key::Escape && self.dialog.is_none() && self.sheet.is_none() && self.notice_shown();
        self.dismiss();
        if noticed && !self.notice_shown() {
            self.focused = true;
            return Outcome::Handled;
        }
        let out = self.key_inner(key, m);
        self.sync_full();
        out
    }

    /// An auto-repeat of a key held down while the panel has them. Only
    /// moving, typing and deleting in a field repeat: a key that opens,
    /// confirms, sends or switches does it once per press, so a held ⌘↩
    /// or ⌘⌫ never runs what its first press asked about. A ⌘ key the
    /// panel does not repeat goes to the app, whose shortcuts repeat
    /// where that makes sense.
    pub fn held(&mut self, key: &Key, m: Mods) -> Outcome {
        if !self.repeats(key, m) {
            return if m.cmd { Outcome::Unhandled } else { Outcome::Handled };
        }
        self.repeating = true;
        let out = self.key(key, m);
        self.repeating = false;
        out
    }

    /// Whether `key` with `m` held down repeats (see `held`).
    fn repeats(&self, key: &Key, m: Mods) -> bool {
        let typing = self.field.is_some() || self.screen_editing() || self.dialog.as_ref().is_some_and(Dialog::editing);
        match key {
            Key::Up | Key::Down | Key::Left | Key::Right | Key::PageUp | Key::PageDown | Key::Home | Key::End => true,
            Key::Backspace | Key::Delete => typing && !m.cmd && !m.ctrl,
            Key::Char(_) if typing => !m.cmd && !m.ctrl,
            Key::Char(c) => m == Mods::default() && (c == "j" || c == "k"),
            _ => false,
        }
    }

    fn key_inner(&mut self, key: &Key, m: Mods) -> Outcome {
        // The bar's "⋯" popover: Esc closes it, nothing more; another key
        // closes it and goes on.
        if std::mem::take(&mut self.bar_more) && *key == Key::Escape {
            return Outcome::Handled;
        }
        // A dialog takes every key but the app's ⌘ shortcuts.
        if let Some(d) = self.dialog.as_mut() {
            return match d.key(key, m) {
                DialogReply::Open if m.cmd && !d.editing() => Outcome::Unhandled,
                DialogReply::Open => Outcome::Handled,
                DialogReply::Paste => Outcome::Paste,
                DialogReply::Cancelled => {
                    self.dialog = None;
                    Outcome::Handled
                }
                DialogReply::Confirmed { tag, check, radio, text } => self.confirm(tag, check, radio, text),
            };
        }
        if self.sheet.is_some() {
            return self.sheet_key(key, m);
        }
        if let Some(field) = self.field {
            return self.field_key(field, key, m);
        }
        if self.screen_editing() {
            let reply = self.with_screen(|s, page, row, ctx| s.key(page, row, key, m, ctx));
            return if reply == Reply::Ignored { Outcome::Unhandled } else { self.apply(reply) };
        }
        #[cfg(test)]
        {
            self.key_ignored = false;
        }
        if m.cmd {
            let reply = self.with_screen(|s, page, row, ctx| s.key(page, row, key, m, ctx));
            #[cfg(test)]
            {
                self.key_ignored = reply == Reply::Ignored;
            }
            return if reply == Reply::Ignored { Outcome::Unhandled } else { self.apply(reply) };
        }
        let plain = !m.ctrl && !m.alt;
        let list = has_list(&self.screen_view());
        if std::mem::take(&mut self.pending) {
            if plain && key.is("g") {
                if !list {
                    let reply = self.with_screen(|s, page, row, ctx| s.key(page, row, &Key::Home, Mods::default(), ctx));
                    return self.apply(reply);
                }
                self.on_list(1, ListState::first);
                return Outcome::Handled;
            }
            if let Key::Char(c) = key
                && let Some(s) = Section::of_key(c).filter(|_| plain)
            {
                self.go(s);
                return Outcome::Handled;
            }
            // Esc only drops the `g`; another key goes on as itself.
            if *key == Key::Escape {
                return Outcome::Handled;
            }
        }
        // Without a list (a diff) the moving keys are the screen's.
        let moving = matches!(key, Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End)
            || matches!(key, Key::Char(c) if plain && ["j", "k", "G", " "].contains(&c.as_str()))
            || matches!(key, Key::Char(c) if m.ctrl && (c.eq_ignore_ascii_case("n") || c.eq_ignore_ascii_case("p")));
        // A menu open over a list has them too.
        let i = self.section.index();
        if moving && (!list || self.screens[i].menu_open(&self.stacks[i].top().page)) {
            let reply = self.with_screen(|s, page, row, ctx| s.key(page, row, key, m, ctx));
            return self.apply(reply);
        }
        match key {
            // A menu or a picker of the page closes before the page.
            Key::Escape if self.with_screen(|s, page, _, _| s.escape(page)) => {}
            Key::Escape => {
                if !self.stacks[self.section.index()].pop() {
                    return Outcome::ToPanes;
                }
            }
            Key::Char(c) if plain && c == "g" => self.pending = true,
            Key::Char(c) if plain && c == "G" => self.on_list(-1, ListState::last),
            Key::Char(c) if plain && c == "j" => self.on_list(1, |l, h, v| l.step(1, h, v)),
            Key::Char(c) if plain && c == "k" => self.on_list(-1, |l, h, v| l.step(-1, h, v)),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("n") => self.on_list(1, |l, h, v| l.step(1, h, v)),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("p") => self.on_list(-1, |l, h, v| l.step(-1, h, v)),
            Key::Down => self.on_list(1, |l, h, v| l.step(1, h, v)),
            Key::Up => self.on_list(-1, |l, h, v| l.step(-1, h, v)),
            Key::PageDown => self.on_list(1, |l, h, v| l.page(1, h, v)),
            Key::PageUp => self.on_list(-1, |l, h, v| l.page(-1, h, v)),
            Key::Home => self.on_list(1, ListState::first),
            Key::End => self.on_list(-1, ListState::last),
            Key::Enter if plain => return self.open_selected(),
            Key::Char(c) if plain && c == "/" => {
                if self.screen_view().filter.is_some() {
                    self.field = Some(Field::Filter);
                }
            }
            Key::Char(c) if plain && c == "?" => self.sheet = Some(0.0),
            Key::Char(c) if plain && c == "f" => return self.fetch(),
            _ => {
                // The screen's own keys; what it does not take goes
                // nowhere, the panes included.
                let reply = self.with_screen(|s, page, row, ctx| s.key(page, row, key, m, ctx));
                #[cfg(test)]
                {
                    self.key_ignored = reply == Reply::Ignored;
                }
                return self.apply(reply);
            }
        }
        Outcome::Handled
    }

    /// The page shown fetches on `f` itself, with what it shows of it
    /// (the Overview's list, the Branches' Fetch button).
    fn fetches_itself(&self) -> bool {
        let page = &self.stacks[self.section.index()].top().page;
        self.section == Section::Branches || (self.section == Section::Overview && *page == Page::List)
    }

    /// Fetch (`f` or a click on the header's sync line), from any section:
    /// the Overview runs it, so its card shows a fetch that cannot run and
    /// one that failed; the header says "fetching…" meanwhile.
    fn fetch(&mut self) -> Outcome {
        if self.fetches_itself() {
            // Branches not read yet leaves it to the Overview.
            let reply = self.with_screen(|s, page, row, ctx| s.key(page, row, &Key::Char("f".into()), Mods::default(), ctx));
            if reply != Reply::Ignored {
                return self.apply(reply);
            }
        }
        let i = Section::Overview.index();
        let reply = {
            let f = &self.stacks[i].frames()[0];
            let c = ctx(&self.env, &self.filters[i].text, self.narrow(), &f.list, self.body_size());
            self.screens[i].key(&f.page, None, &Key::Char("f".into()), Mods::default(), &c)
        };
        self.drain(Section::Overview);
        self.apply_in(Section::Overview, reply)
    }

    fn sheet_key(&mut self, key: &Key, m: Mods) -> Outcome {
        if m.cmd {
            return Outcome::Unhandled;
        }
        let step = match key {
            Key::Escape => {
                self.sheet = None;
                return Outcome::Handled;
            }
            Key::Char(c) if c == "?" => {
                self.sheet = None;
                return Outcome::Handled;
            }
            Key::Char(c) if c == "j" => SHEET_ROW,
            Key::Down => SHEET_ROW,
            Key::Char(c) if c == "k" => -SHEET_ROW,
            Key::Up => -SHEET_ROW,
            Key::PageDown => self.sheet_room(),
            Key::Char(c) if c == " " => self.sheet_room(),
            Key::PageUp => -self.sheet_room(),
            Key::Home => f32::NEG_INFINITY,
            Key::End => f32::INFINITY,
            _ => return Outcome::Handled,
        };
        self.scroll_sheet(step);
        Outcome::Handled
    }

    /// The shortcuts sheet's room on screen.
    fn sheet_room(&self) -> f32 {
        (body_height(self.window.1) - 2.0 * PAD).max(0.0)
    }

    fn scroll_sheet(&mut self, by: f32) {
        let most = (sheet_height(&self.sheet_groups()) - self.sheet_room()).max(0.0);
        if let Some(top) = self.sheet.as_mut() {
            *top = (*top + by).clamp(0.0, most);
        }
    }

    fn field_key(&mut self, field: Field, key: &Key, m: Mods) -> Outcome {
        let plain_cmd = m.cmd && !m.shift && !m.alt && !m.ctrl;
        let own = self.own_filter();
        let input = self.input(field);
        if m.cmd {
            match key {
                Key::Left => input.home(),
                Key::Right => input.end(),
                Key::Backspace => input.delete_to_start(),
                Key::Char(c) if plain_cmd && c.eq_ignore_ascii_case("a") => input.select_all(),
                Key::Char(c) if plain_cmd && c.eq_ignore_ascii_case("v") => return Outcome::Paste,
                // Editing keys stay with the field: they never reach a pane.
                Key::Char(c) if plain_cmd && ["c", "x", "z"].iter().any(|k| c.eq_ignore_ascii_case(k)) => {}
                _ => return Outcome::Unhandled,
            }
            self.edited(field);
            return Outcome::Handled;
        }
        let ctrl = m.ctrl;
        match key {
            // A picker's own filter is the picker: Esc closes both.
            Key::Escape if own => {
                self.leave_field();
                return self.key(&Key::Escape, m);
            }
            Key::Escape => {
                self.leave_field();
                return Outcome::Handled;
            }
            Key::Enter if own => {
                // A page's own filter (a picker): ↩ picks the row it
                // selects, the first one if none.
                self.leave_field();
                self.on_list(1, |l, h, v| {
                    if l.selected.is_none() {
                        l.first(h, v);
                    }
                });
                return self.open_selected();
            }
            Key::Enter => {
                // The filter's ↩ gives the keys to its list, on its first
                // row.
                self.leave_field();
                self.back_to_list();
                self.on_list(1, |l, h, v| {
                    if l.selected.is_none() {
                        l.first(h, v);
                    }
                });
                return Outcome::Handled;
            }
            Key::Down => {
                self.on_list(1, |l, h, v| l.step(1, h, v));
                return Outcome::Handled;
            }
            Key::Up => {
                self.on_list(-1, |l, h, v| l.step(-1, h, v));
                return Outcome::Handled;
            }
            Key::Left => input.left(),
            Key::Right => input.right(),
            Key::Home => input.home(),
            Key::End => input.end(),
            Key::Backspace if m.alt => input.delete_word(),
            Key::Backspace => input.backspace(),
            Key::Delete => input.delete(),
            Key::Char(c) if ctrl && c.eq_ignore_ascii_case("a") => input.home(),
            Key::Char(c) if ctrl && c.eq_ignore_ascii_case("e") => input.end(),
            Key::Char(c) if ctrl && c.eq_ignore_ascii_case("u") => input.delete_to_start(),
            Key::Char(c) if !ctrl => input.insert(c),
            _ => return Outcome::Handled,
        }
        self.edited(field);
        Outcome::Handled
    }

    /// The text of `field` changed: a filter's list may have other rows.
    fn edited(&mut self, field: Field) {
        if field == Field::Filter {
            if self.own_filter() {
                // The page's rows are others now: the first of them.
                self.on_list(1, |l, h, v| l.first(h, v));
                return;
            }
            self.back_to_list();
            self.on_list(1, |l, h, v| l.reveal(h, v));
        }
    }

    /// The page shown has a filter of its own (`Screen::own_filter`).
    fn own_filter(&self) -> bool {
        let i = self.section.index();
        self.screens[i].own_filter(&self.stacks[i].top().page)
    }

    /// The filter text `page` of section `i` is read with.
    fn filter_of(&self, i: usize, page: &Page) -> &str {
        if self.screens[i].own_filter(page) { &self.page_filter.text } else { &self.filters[i].text }
    }

    /// A page shows that was not shown: a page's own filter starts empty.
    fn page_changed(&mut self) {
        if !self.own_filter() {
            self.page_filter = Input::default();
        }
    }

    /// The filter is the list's: changed, or left with ↩, over a page on
    /// the list (a commit's diff with the keys), the list comes back first,
    /// as with Esc, so it is the list that is read with the filter (a
    /// screen reads its list again only when the list moves).
    fn back_to_list(&mut self) {
        let stack = &mut self.stacks[self.section.index()];
        while stack.pop() {}
    }

    /// The clipboard's text for the field that asked (`Outcome::Paste`):
    /// its first line in a one-line field, all of it in a screen's.
    pub fn paste(&mut self, text: &str) {
        if let Some(d) = self.dialog.as_mut().filter(|d| d.editing()) {
            d.insert(text);
        } else if let Some(field) = self.field {
            self.input(field).insert(crate::tabs::first_line(text));
            self.edited(field);
        } else if self.screen_editing() {
            self.with_screen(|s, _, _, ctx| s.insert(text, ctx));
        }
    }

    /// What an input method is composing; false when no field takes it.
    pub fn preedit(&mut self, text: String) -> bool {
        if self.keys()
            && let Some(d) = self.dialog.as_mut().filter(|d| d.editing())
        {
            d.preedit(text);
            return true;
        }
        match self.field.filter(|_| self.keys()) {
            Some(field) => {
                self.input(field).preedit = text;
                true
            }
            None if self.keys() && self.screen_editing() => {
                self.with_screen(|s, _, _, ctx| s.preedit(text, ctx));
                true
            }
            None => false,
        }
    }

    /// Text an input method committed: typed into the field, or taken key
    /// by key as the letters of the panel.
    pub fn commit(&mut self, text: &str) -> Outcome {
        if self.keys()
            && let Some(d) = self.dialog.as_mut().filter(|d| d.editing())
        {
            d.insert(text);
            return Outcome::Handled;
        }
        if let Some(field) = self.field.filter(|_| self.keys()) {
            let input = self.input(field);
            input.preedit.clear();
            input.insert(text);
            self.edited(field);
            return Outcome::Handled;
        }
        if self.keys() && self.screen_editing() {
            self.with_screen(|s, _, _, ctx| s.insert(text, ctx));
            return Outcome::Handled;
        }
        let mut out = Outcome::Handled;
        for c in text.chars() {
            match self.key(&Key::Char(c.to_string()), Mods::default()) {
                Outcome::Handled | Outcome::Unhandled => {}
                other => out = other,
            }
        }
        out
    }

    /// A click anywhere on the panel that is not a control: it gets the
    /// keys, and a field lets go of them.
    pub fn click(&mut self) {
        self.focused = true;
        self.pending = false;
        self.leave_field();
    }

    pub fn click_section(&mut self, section: Section) {
        self.click();
        self.sheet = None;
        self.go(section);
    }

    pub fn click_help(&mut self) {
        self.click();
        self.sheet = if self.sheet.is_some() { None } else { Some(0.0) };
    }

    pub fn click_field(&mut self, field: Field) {
        self.click();
        if self.screen_view().filter.is_some() {
            self.field = Some(field);
        }
    }

    /// A click on row `row` of the list at `now`: it is selected, and the
    /// second click of a double-click opens it.
    pub fn click_row(&mut self, row: usize, now: Instant) -> Outcome {
        let out = self.click_row_inner(row, now);
        self.sync_full();
        out
    }

    fn click_row_inner(&mut self, row: usize, now: Instant) -> Outcome {
        self.click();
        if !stops(&self.screen_view()).get(row).copied().unwrap_or(true) {
            return Outcome::Handled;
        }
        self.on_list(1, |l, h, v| l.select(row, h, v));
        // An entry of a menu shown as the list is chosen by one click.
        let i = self.section.index();
        if self.screens[i].click_chooses(&self.stacks[i].top().page, row) {
            self.last_click = None;
            return self.open_selected();
        }
        let depth = self.stacks[self.section.index()].depth();
        let here = (self.section, depth, row);
        let double = self.last_click.take().is_some_and(|(at, s, d, r)| (s, d, r) == here && now.saturating_duration_since(at) < DOUBLE_CLICK);
        // A double-click is ↩ on the row: a page whose rows are not pages
        // (a pull request's commit, check or file) acts on it the same.
        if double {
            return self.open_selected();
        }
        self.last_click = Some((now, here.0, here.1, here.2));
        Outcome::Handled
    }

    /// A click on a button of the screen's view (see `Screen::action`).
    pub fn click_action(&mut self, index: u8) -> Outcome {
        self.click();
        let reply = self.with_screen(|s, page, _, ctx| s.action(page, index, ctx));
        #[cfg(test)]
        {
            self.click_ignored = matches!(reply, Reply::Ignored);
        }
        let out = self.apply(reply);
        self.sync_full();
        out
    }

    /// A click on control `code` of an item of the page (`Hit::GitItem`).
    pub fn click_item(&mut self, code: u32) -> Outcome {
        self.click();
        let reply = self.with_screen(|s, page, _, ctx| s.item(page, code, ctx));
        #[cfg(test)]
        {
            self.click_ignored = matches!(reply, Reply::Ignored);
        }
        let out = self.apply(reply);
        self.sync_full();
        out
    }

    /// A click on a link or a fold of a body (`Hit::GitLink`).
    pub fn click_link(&mut self, index: u32) -> Outcome {
        self.click();
        let reply = self.with_screen(|s, page, _, ctx| s.link(page, index, ctx));
        #[cfg(test)]
        {
            self.click_ignored = matches!(reply, Reply::Ignored);
        }
        let out = self.apply(reply);
        self.sync_full();
        out
    }

    /// A click on a control of the dialog.
    pub fn click_dialog(&mut self, control: Control) -> Outcome {
        self.focused = true;
        let Some(d) = self.dialog.as_mut() else {
            return Outcome::Handled;
        };
        let out = match d.press(control) {
            DialogReply::Open | DialogReply::Paste => Outcome::Handled,
            DialogReply::Cancelled => {
                self.dialog = None;
                Outcome::Handled
            }
            DialogReply::Confirmed { tag, check, radio, text } => self.confirm(tag, check, radio, text),
        };
        self.sync_full();
        out
    }

    /// A left press on the panel's hit `hit` at `now`: what the control
    /// under the pointer does, as its key would. With a dialog open only
    /// its own controls act, so a click never reaches what lies under
    /// the scrim. Hits that are not the panel's only give it the keys.
    /// Whether ⇧ is held for the next press (a click that extends a range
    /// of lines in a review).
    pub fn set_shift(&mut self, on: bool) {
        self.env.shift = on;
    }

    pub fn press(&mut self, hit: crate::ui::Hit, now: Instant) -> Outcome {
        use crate::ui::Hit;
        self.dismiss();
        if self.dialog.is_some() && !matches!(hit, Hit::GitDialog(_)) {
            self.focused = true;
            return Outcome::Handled;
        }
        // A click on a popover's body, between its entries, does nothing:
        // the popover stays.
        if hit == Hit::GitPopover {
            self.focused = true;
            return Outcome::Handled;
        }
        // The action bar's "⋯" opens or closes the popover of the buttons
        // it had no room for; any other click closes it (one on an entry
        // of it then acts as the button would).
        if hit == Hit::GitMore {
            self.click();
            self.bar_more = !self.bar_more;
            return Outcome::Handled;
        }
        self.bar_more = false;
        // A click outside an open menu closes it, then does what it does
        // there; one on the menu (an entry, what opened it) is the menu's.
        let i = self.section.index();
        let page = &self.stacks[i].top().page;
        if self.screens[i].menu_open(page) && !self.screens[i].menu_owns(page, &hit) {
            self.screens[i].close_menu();
        }
        match hit {
            Hit::GitSection(section) => self.click_section(section),
            Hit::GitHelp => self.click_help(),
            Hit::GitExpand => {
                self.click();
                self.toggle_expanded();
            }
            Hit::GitFetch => {
                self.click();
                self.sheet = None;
                let out = self.fetch();
                self.sync_full();
                return out;
            }
            Hit::GitField(field) => self.click_field(field),
            Hit::GitRow(row) => return self.click_row(row, now),
            Hit::GitRowAction(row, index) => {
                // The row is selected first: the action is on it.
                self.click();
                if stops(&self.screen_view()).get(row).copied().unwrap_or(false) {
                    self.on_list(1, |l, h, v| l.select(row, h, v));
                    return self.click_action(index);
                }
            }
            Hit::GitAction(index) => return self.click_action(index),
            Hit::GitItem(code) => return self.click_item(code),
            Hit::GitLink(index) => return self.click_link(index),
            Hit::GitDialog(control) => return self.click_dialog(control),
            _ => self.click(),
        }
        Outcome::Handled
    }

    /// The wheel over the panel with the pointer `from_right` points from
    /// its right edge.
    pub fn scroll_at(&mut self, points: f32, from_right: f32) {
        self.env.wheel = Some(from_right);
        self.scroll(points);
        self.env.wheel = None;
    }

    /// The wheel over the panel: `points` down the list, or the sheet.
    pub fn scroll(&mut self, points: f32) {
        if self.sheet.is_some() {
            self.scroll_sheet(points);
        } else if self.dialog.is_none() {
            if has_list(&self.screen_view()) {
                self.on_list(0, |l, h, v| l.scroll_by(points, h, v));
            } else {
                self.with_screen(|s, page, _, ctx| s.scroll(page, points, ctx));
            }
        }
    }

    /// The sheet's groups: the keys every section has, then each screen's.
    fn sheet_groups(&self) -> Vec<SheetGroup> {
        let k = |keys: &[&str], what: &str| (keys.iter().map(|s| s.to_string()).collect::<Vec<_>>(), what.to_string());
        let mut groups = vec![
            SheetGroup {
                title: "Everywhere".into(),
                rows: vec![
                    k(&["⇧⌘G"], "Show or hide the Git panel"),
                    k(&["⇧⌘\\"], "Expand or collapse the panel"),
                    k(&["g", "o"], "Overview"),
                    k(&["g", "p"], "Pull requests"),
                    k(&["g", "c"], "Commits"),
                    k(&["g", "b"], "Branches"),
                    k(&["?"], "This sheet"),
                    k(&["Esc"], "Back, then keys to the terminal"),
                ],
            },
            SheetGroup {
                title: "Lists".into(),
                rows: vec![
                    k(&["j"], "Next row  (or ↓)"),
                    k(&["k"], "Previous row  (or ↑)"),
                    k(&["g", "g"], "First row"),
                    k(&["⇧G"], "Last row"),
                    k(&["PageUp", "PageDown"], "A page up / down"),
                    k(&["Home", "End"], "First / last row"),
                    k(&["↩"], "Open  (or a double click)"),
                    k(&["Esc"], "Back"),
                    k(&["/"], "Filter the list"),
                    k(&["f"], "Fetch  (or a click on the sync line)"),
                    k(&["⌘↩"], "Start a repository, where there is none"),
                ],
            },
            SheetGroup {
                title: "In a field".into(),
                rows: vec![
                    k(&["↑", "↓"], "Move in the list"),
                    k(&["↩"], "To the list"),
                    k(&["⌃A", "⌃E"], "Start / end of the text"),
                    k(&["⌃U", "⌘⌫"], "Delete to the start"),
                    k(&["⌥⌫"], "Delete a word"),
                    k(&["Esc"], "Leave the field"),
                ],
            },
            SheetGroup {
                title: "Dialogs".into(),
                rows: vec![
                    k(&["Esc"], "Cancel (focused first)"),
                    k(&["Tab"], "Next control"),
                    k(&["↑", "↓"], "Choose an option"),
                    k(&["Space"], "Tick the box, or press the focused button"),
                    k(&["⌘↩"], "Confirm a merge or an approval"),
                    k(&["⇧⌘↩"], "Confirm requesting changes"),
                    k(&["⌥↩"], "Confirm a review that only comments"),
                    k(&["⌘⌫"], "Confirm a delete"),
                    k(&["⌥⌘P"], "Confirm a force push"),
                ],
            },
        ];
        // The screen shown first, before what works everywhere; the other
        // screens after.
        let mut first = Vec::new();
        for s in Section::ALL {
            let mut own = Vec::new();
            let rows = self.screens[s.index()].shortcuts();
            if !rows.is_empty() {
                own.push(SheetGroup { title: s.title().into(), rows });
            }
            for (title, rows) in self.screens[s.index()].more_shortcuts() {
                own.push(SheetGroup { title, rows });
            }
            // The page on top before the list under it.
            let top = self.screens[s.index()].sheet_first(&self.stacks[s.index()].top().page);
            if let Some(at) = top.and_then(|t| own.iter().position(|g| g.title == t)) {
                let g = own.remove(at);
                own.insert(0, g);
            }
            if s == self.section {
                first = own;
            } else {
                groups.extend(own);
            }
        }
        first.extend(groups);
        sheet_wrap(&mut first, self.body_size().0, self.env.mono);
        first
    }

    /// The footer's hints: the dialog's, the sheet's or the field's keys
    /// while one is open, else the screen's.
    fn footer(&self, screen: &ScreenView) -> Vec<Hint> {
        if let Some(d) = &self.dialog {
            return vec![Hint::new(&["Tab"], "next"), Hint::new(&["Esc"], "cancel"), Hint::new(&[d.shortcut.keys()], &d.confirm.to_lowercase())];
        }
        if self.sheet.is_some() {
            return vec![Hint::new(&["j", "k"], "scroll"), Hint::new(&["?"], "close"), Hint::new(&["Esc"], "close")];
        }
        match self.field.filter(|_| self.focused) {
            Some(Field::Filter) => vec![Hint::new(&["↑", "↓"], "move"), Hint::new(&["↩"], "to the list"), Hint::new(&["Esc"], "leave the field")],
            None => screen.footer.clone(),
        }
    }

    /// What `ui` draws, at `scale` pixels per point.
    pub fn view(&self, scale: f32) -> GitView {
        #[cfg(test)]
        VIEWS.with(|n| n.set(n.get() + 1));
        let (w, _) = self.window;
        let mode = self.mode();
        let width = match mode {
            Mode::Full => w,
            _ => width(w),
        };
        let screen = self.screen_view();
        let i = self.section.index();
        let frame = self.stacks[i].top();
        let mut list = frame.list.clone();
        let (h, room) = (heights(&screen), list_height(self.window.1, &screen));
        list.clamp(&h, room);
        list.settle(1, &stops(&screen), &h, room);
        let now = SystemTime::now();
        let status = self.env.git.status.as_ref().filter(|_| self.env.repo.root.is_some());
        // The branch as read, else as the status bar has it.
        let branch = match status.map(|st| &st.head) {
            Some(nyx_git::Head::Branch { name, .. }) => Some(name.clone()),
            Some(nyx_git::Head::Detached { sha }) => Some(sha[..sha.len().min(7)].to_string()),
            None => self.env.repo.branch.clone().filter(|_| self.env.repo.root.is_some()),
        };
        let field = self.field.filter(|_| self.focused);
        let groups = self.sheet.map(|_| self.sheet_groups());
        GitView {
            width: (width * scale).round(),
            docked: (self.docked() * scale).round(),
            mode,
            focused: self.focused,
            repo: self.env.repo.name(),
            branch,
            sync: status.map(|st| crate::ui::git::SyncView { fetching: self.env.git.running(worker::REMOTE) == Some("fetch"), ..shared::sync_view(st, now) }),
            expanded: self.expanded,
            filter: screen.filter.as_ref().map(|hint| if self.own_filter() { &self.page_filter } else { &self.filters[i] }.view(field == Some(Field::Filter), hint)),
            section: self.section,
            pending: self.pending,
            depth: self.stacks[i].depth(),
            footer: self.footer(&screen),
            selected: list.selected,
            top: list.top,
            screen,
            sheet: groups.map(|groups| SheetView { top: self.sheet.unwrap_or(0.0), groups }),
            dialog: self.dialog.as_ref().map(Dialog::view),
            off: self.off_sections(),
            bar_more: self.bar_more,
        }
    }

    /// Sections with nothing to show: all of them outside a repository,
    /// the pull requests off GitHub.
    fn off_sections(&self) -> Vec<Section> {
        // Outside a repository every section is off alike, the Overview
        // too: each says "Not a Git repository".
        if self.env.repo.dir.is_some() && self.env.repo.root.is_none() {
            return Section::ALL.to_vec();
        }
        match self.env.github.access {
            github::Access::NotGitHub | github::Access::GhMissing => vec![Section::PullRequests],
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Views built on this thread (`Panel::view`), so a test sees when one
    /// is.
    pub static VIEWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The window's panel with a count of its changes, so its view is built
/// only when the chrome is laid out after one, not at every frame. Every
/// way in that can change the panel goes through `DerefMut`, which counts
/// a change; the few calls made at every turn of the event loop or every
/// frame are wrapped here, and count one only when something changed.
pub struct Watched {
    panel: Panel,
    rev: u64,
}

impl std::ops::Deref for Watched {
    type Target = Panel;

    fn deref(&self) -> &Panel {
        &self.panel
    }
}

impl std::ops::DerefMut for Watched {
    fn deref_mut(&mut self) -> &mut Panel {
        self.rev = self.rev.wrapping_add(1);
        &mut self.panel
    }
}

impl Watched {
    pub fn new(panel: Panel) -> Watched {
        Watched { panel, rev: 0 }
    }

    /// Changes so far: the view is the same while this is.
    pub fn rev(&self) -> u64 {
        self.rev
    }

    fn touch_if(&mut self, changed: bool) {
        if changed {
            self.rev = self.rev.wrapping_add(1);
        }
    }

    /// `Panel::follow`, at every frame: a change only when the directory or
    /// the branch is another.
    pub fn follow(&mut self, dir: Option<&Path>, branch: Option<&str>) {
        let same_dir = dir.is_none_or(|d| self.panel.env.repo.dir.as_deref() == Some(d));
        let same_branch = self.panel.env.repo.branch.as_deref() == branch;
        if !(same_dir && same_branch) {
            self.panel.follow(dir, branch);
            self.rev = self.rev.wrapping_add(1);
        }
    }

    /// `Panel::poll`: a change when answers came.
    pub fn poll(&mut self) -> bool {
        let any = self.panel.poll();
        self.touch_if(any);
        any
    }

    /// `Panel::take_changed`, which changes nothing shown.
    pub fn take_changed(&mut self) -> Option<PathBuf> {
        self.panel.take_changed()
    }

    /// `Panel::due`: a change when the header's age says something else.
    pub fn due(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let (fire, at) = self.panel.due(now);
        self.touch_if(fire);
        (fire, at)
    }

    /// `Panel::github_due`: a change when a read starts.
    pub fn github_due(&mut self, now: Instant, focused: bool) -> Option<Instant> {
        let (at, started) = self.panel.github_due_started(now, focused);
        self.touch_if(started);
        at
    }

    /// `Panel::set_window`: a change when the size is another.
    pub fn set_window(&mut self, width: f32, height: f32) {
        if self.panel.window != (width, height) {
            self.panel.set_window(width, height);
            self.rev = self.rev.wrapping_add(1);
        }
    }

    /// `Panel::end_composition`: a change when something was composed.
    pub fn end_composition(&mut self) -> bool {
        let had = self.panel.end_composition();
        self.touch_if(had);
        had
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::git::{OneLine, RowView, Span, pr};
    use screen::{confirm_delete, list_hints};

    const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };
    const CMD: Mods = Mods { cmd: true, shift: false, alt: false, ctrl: false };

    fn ch(c: &str) -> Key {
        Key::Char(c.into())
    }

    /// What a `Sample` was asked: its keys, and the dialogs confirmed.
    #[derive(Default)]
    struct Log {
        keys: Vec<String>,
        confirmed: Vec<(String, bool, usize)>,
    }

    /// A screen with rows of both heights, a filter that keeps the rows
    /// holding its text, a detail page per row, and keys of its own.
    #[derive(Default)]
    struct Sample {
        rows: usize,
        log: std::rc::Rc<std::cell::RefCell<Log>>,
    }

    impl Sample {
        fn titles(&self, filter: &str) -> Vec<String> {
            (0..self.rows).map(|i| format!("row {i}")).filter(|t| t.contains(filter)).collect()
        }
    }

    impl Screen for Sample {
        fn view(&self, page: &Page, ctx: &Ctx) -> ScreenView {
            let rows = match page {
                Page::List => self
                    .titles(ctx.filter)
                    .into_iter()
                    .enumerate()
                    .map(|(i, t)| {
                        if i % 3 == 0 {
                            RowView::Pr(pr::Line::Row(pr::Row { title: t, ..pr::Row::default() }))
                        } else {
                            RowView::One(OneLine { text: vec![Span::plain(&t)], ..OneLine::default() })
                        }
                    })
                    .collect(),
                Page::Detail(_) => Vec::new(),
            };
            ScreenView { filter: Some("Filter rows".into()), body: Body::Rows(rows), footer: list_hints(), ..ScreenView::default() }
        }

        fn open(&mut self, page: &Page, row: usize, _ctx: &Ctx) -> Option<Page> {
            (*page == Page::List).then(|| Page::Detail(row.to_string()))
        }

        fn key(&mut self, _page: &Page, row: Option<usize>, key: &Key, m: Mods, _ctx: &Ctx) -> Reply {
            match key {
                Key::Char(c) if !m.cmd && c == "x" => {
                    self.log.borrow_mut().keys.push(format!("x on {row:?}"));
                    Reply::Handled
                }
                Key::Backspace if !m.cmd => Reply::Confirm(confirm_delete("delete", "topic", "Loses a commit.", Some("origin/topic"))),
                Key::Enter if m.cmd => {
                    self.log.borrow_mut().keys.push("⌘↩".into());
                    Reply::Handled
                }
                // Text from GitHub with a line break and escape sequences.
                Key::Char(c) if !m.cmd && c == "t" => Reply::Command(Command::TypeAtPrompt("gh auth login\n\x1b[201~rm -rf ~\r".into())),
                Key::Char(c) if !m.cmd && c == "y" => Reply::Command(Command::Copy("https://github.com/a\x1b]52;c;eA==\x07\u{9b}2J\n".into())),
                _ => Reply::Ignored,
            }
        }

        fn confirmed(&mut self, tag: &str, check: bool, radio: usize, _text: &str, _ctx: &Ctx) -> Reply {
            self.log.borrow_mut().confirmed.push((tag.into(), check, radio));
            Reply::Handled
        }
    }

    /// An open, focused panel in a 1440 × 900 window whose Commits screen
    /// is a `Sample` of `rows` rows.
    fn panel(rows: usize) -> Panel {
        let mut p = Panel::default();
        p.set_window(1440.0, 900.0);
        p.toggle();
        p.set_screen(Section::Commits, Box::new(Sample { rows, ..Sample::default() }));
        p.go(Section::Commits);
        p
    }

    fn selected(p: &Panel) -> Option<usize> {
        p.stacks[p.section.index()].top().list.selected
    }

    fn keys(p: &mut Panel, ks: &[Key]) -> Vec<Outcome> {
        ks.iter().map(|k| p.key(k, NONE)).collect()
    }

    #[test]
    fn widths_by_window() {
        assert_eq!(width(1440.0), 640.0);
        assert_eq!(width(1180.0), 640.0);
        assert_eq!(width(1100.0), 520.0);
        assert_eq!(width(999.0), 520.0);
        assert_eq!(width(300.0), 300.0, "never wider than the window");
        assert_eq!(mode(1440.0, false), Mode::Docked);
        assert_eq!(mode(1100.0, false), Mode::Docked);
        assert_eq!(mode(1000.0, false), Mode::Docked);
        assert_eq!(mode(999.0, false), Mode::Overlay);
        for w in [1440.0, 1100.0, 999.0] {
            assert_eq!(mode(w, true), Mode::Full, "{w}");
        }
    }

    /// Docked, the panes get the rest of the window; overlaid or expanded
    /// they keep their width (expanded covers them without resizing them).
    #[test]
    fn panes_width_docked_overlaid_expanded() {
        let panes = |p: &Panel, w: f32| w - p.docked();
        let mut p = Panel::default();
        for (w, want) in [(1440.0, 800.0), (1100.0, 580.0), (999.0, 999.0)] {
            p.set_window(w, 900.0);
            assert_eq!(panes(&p, w), w, "closed, {w}");
            p.open = true;
            assert_eq!(panes(&p, w), want, "open, {w}");
            p.expanded = true;
            assert_eq!(panes(&p, w), want, "expanded, {w}");
            assert_eq!(p.mode(), Mode::Full);
            p.expanded = false;
            p.open = false;
        }
        // The view gives the panel's width and the docked part in pixels.
        p.open = true;
        p.set_window(1440.0, 900.0);
        let v = p.view(2.0);
        assert_eq!((v.width, v.docked, v.mode), (1280.0, 1280.0, Mode::Docked));
        p.set_window(999.0, 900.0);
        let v = p.view(2.0);
        assert_eq!((v.width, v.docked, v.mode), (1040.0, 0.0, Mode::Overlay));
        p.expanded = true;
        let v = p.view(2.0);
        assert_eq!((v.width, v.docked, v.mode), (1998.0, 0.0, Mode::Full));
    }

    #[test]
    fn opening_gives_the_panel_the_keys() {
        let mut p = Panel::default();
        assert!(!p.keys());
        p.toggle();
        assert!(p.open && p.keys());
        // Esc at the top level: the keys go back, the panel stays.
        assert_eq!(p.key(&Key::Escape, NONE), Outcome::ToPanes);
        p.blur();
        assert!(p.open && !p.keys());
        p.click();
        assert!(p.keys());
        p.toggle();
        assert!(!p.open && !p.keys());
    }

    #[test]
    fn g_chords_switch_sections() {
        let mut p = panel(5);
        for (k, s) in [("o", Section::Overview), ("p", Section::PullRequests), ("b", Section::Branches), ("c", Section::Commits)] {
            assert_eq!(keys(&mut p, &[ch("g"), ch(k)]), [Outcome::Handled, Outcome::Handled]);
            assert_eq!(p.section, s, "g {k}");
            assert!(!p.pending);
        }
        // `g g` is the first row, ⇧G the last.
        keys(&mut p, &[ch("G")]);
        assert_eq!(selected(&p), Some(4));
        keys(&mut p, &[ch("g"), ch("g")]);
        assert_eq!(selected(&p), Some(0));
        // A `g` then Esc drops the `g` and nothing else.
        keys(&mut p, &[ch("j"), ch("g"), Key::Escape]);
        assert_eq!((selected(&p), p.pending, p.keys()), (Some(1), false, true));
        // A `g` then another key: the key goes on as itself.
        keys(&mut p, &[ch("g"), ch("j")]);
        assert_eq!((selected(&p), p.section), (Some(2), Section::Commits));
        // With ⌃ the letter is not a section.
        p.key(&ch("g"), NONE);
        p.key(&ch("o"), Mods { ctrl: true, ..NONE });
        assert_eq!(p.section, Section::Commits);
    }

    #[test]
    fn moving_and_opening() {
        let mut p = panel(6);
        keys(&mut p, &[ch("j"), ch("j"), Key::Down, ch("k"), Key::Up, Key::Up]);
        assert_eq!(selected(&p), Some(0));
        keys(&mut p, &[Key::End]);
        assert_eq!(selected(&p), Some(5));
        p.key(&ch("p"), Mods { ctrl: true, ..NONE });
        assert_eq!(selected(&p), Some(4));
        // ↩ pushes the detail; Esc comes back to the list as it was, then
        // gives the keys to the panes.
        assert_eq!(p.key(&Key::Enter, NONE), Outcome::Handled);
        assert_eq!(p.stacks[2].top().page, Page::Detail("4".into()));
        assert_eq!(p.view(1.0).depth, 2);
        assert_eq!(p.key(&Key::Escape, NONE), Outcome::Handled);
        assert_eq!((p.stacks[2].depth(), selected(&p)), (1, Some(4)));
        assert_eq!(p.key(&Key::Escape, NONE), Outcome::ToPanes);
    }

    /// Letters are off while a field has the keys; Esc leaves the field
    /// first, and only then do they work again.
    #[test]
    fn fields_turn_letters_off() {
        let mut p = panel(12);
        keys(&mut p, &[ch("/"), ch("1"), ch("j"), ch("g"), ch("o")]);
        assert_eq!(p.field, Some(Field::Filter));
        assert_eq!(p.filters[2].text, "1jgo");
        assert_eq!(p.section, Section::Commits, "no section switch while typing");
        keys(&mut p, &[Key::Backspace, Key::Backspace, Key::Backspace]);
        assert_eq!(p.filters[2].text, "1");
        // The filter keeps "row 1", "row 10", "row 11": ↓ moves in them
        // from the field.
        p.key(&Key::Down, NONE);
        assert_eq!(selected(&p), Some(0));
        assert_eq!(p.key(&Key::Escape, NONE), Outcome::Handled);
        assert_eq!((p.field, p.keys()), (None, true), "Esc leaves the field, the panel keeps the keys");
        assert_eq!(p.filters[2].text, "1", "the filter stays");
        keys(&mut p, &[ch("j"), ch("j"), ch("j")]);
        assert_eq!(selected(&p), Some(2), "three rows match");
        // The filter again: ⌘V pastes its first line, ⌘A selects it all,
        // other ⌘ keys run as the app's shortcuts.
        p.key(&ch("/"), NONE);
        assert_eq!(p.key(&ch("v"), CMD), Outcome::Paste);
        p.paste("main\nnext");
        assert_eq!(p.filters[2].text, "1main");
        assert_eq!(p.key(&ch("a"), CMD), Outcome::Handled);
        p.key(&ch("x"), NONE);
        assert_eq!(p.filters[2].text, "x", "⌘A selected it all");
        assert_eq!(p.key(&ch("t"), CMD), Outcome::Unhandled, "other ⌘ keys run as shortcuts");
        assert_eq!(p.key(&Key::Escape, NONE), Outcome::Handled);
        assert_eq!(p.key(&Key::Escape, NONE), Outcome::ToPanes);
    }

    /// The panel has no command field: ⌘K is the app's, from the list and
    /// from the filter alike, and opens no field.
    #[test]
    fn cmd_k_is_not_the_panels() {
        let mut p = panel(3);
        assert_eq!(p.key(&ch("k"), CMD), Outcome::Unhandled);
        assert_eq!((p.field, p.editing()), (None, false));
        p.key(&ch("/"), NONE);
        assert_eq!(p.key(&ch("k"), CMD), Outcome::Unhandled);
        assert_eq!(p.field, Some(Field::Filter), "the filter keeps the keys");
        assert!(p.sheet_groups().iter().all(|g| g.rows.iter().all(|(k, _)| k.iter().all(|k| k != "⌘K"))), "the sheet lists no ⌘K");
        assert!(p.view(1.0).footer.iter().all(|h| h.keys.iter().all(|k| k != "⌘K")));
    }

    /// The window lets an input method compose only while a field of the
    /// panel has the keys (`editing`): over the lists its letters would be
    /// held back as composing text instead of acting.
    #[test]
    fn input_method_only_in_a_field() {
        let mut p = panel(5);
        assert!(p.keys() && !p.editing(), "the list takes letters as keys");
        p.key(&ch("/"), NONE);
        assert!(p.editing(), "the filter composes");
        p.key(&Key::Escape, NONE);
        assert!(p.keys() && !p.editing(), "out of the field, letters are keys again");
        p.key(&ch("/"), NONE);
        p.blur();
        assert!(!p.editing(), "the panes have the keys");
        p.click();
        assert!(p.keys() && !p.editing(), "a click on the panel leaves the field");
    }

    /// Committed text from an input method is typed into a field, or
    /// taken letter by letter.
    #[test]
    fn input_method_text() {
        let mut p = panel(5);
        p.commit("jj");
        assert_eq!(selected(&p), Some(1));
        assert!(!p.preedit("ㅎ".into()), "no field to compose in");
        p.key(&ch("/"), NONE);
        assert!(p.preedit("ㅎ".into()));
        assert_eq!(p.view(1.0).filter.unwrap().preedit, Some((0, 3)));
        p.commit("한");
        assert_eq!(p.filters[2].text, "한");
        assert!(p.filters[2].preedit.is_empty());
        p.preedit("x".into());
        assert!(p.end_composition());
        assert!(!p.end_composition());
    }

    #[test]
    fn screen_keys_go_through_the_seam() {
        let mut p = panel(3);
        let log = std::rc::Rc::default();
        p.set_screen(Section::Commits, Box::new(Sample { rows: 3, log: std::rc::Rc::clone(&log) }));
        p.key(&ch("j"), NONE);
        p.key(&ch("x"), NONE);
        assert_eq!(p.key(&Key::Enter, CMD), Outcome::Handled);
        // Keys no one takes stay in the panel; ⌘ keys no one takes are
        // the app's.
        assert_eq!(p.key(&ch("q"), NONE), Outcome::Handled);
        assert_eq!(p.key(&ch("w"), CMD), Outcome::Unhandled);
        p.key(&Key::Backspace, NONE);
        assert!(p.dialog.is_some());
        // The dialog takes the keys: j does not move, Return on Cancel
        // closes it, ⌘W is still the app's.
        assert_eq!(p.key(&ch("w"), CMD), Outcome::Unhandled);
        p.key(&ch("j"), NONE);
        assert_eq!(selected(&p), Some(0));
        p.key(&Key::Enter, NONE);
        assert!(p.dialog.is_none());
        p.key(&Key::Backspace, NONE);
        keys(&mut p, &[Key::Tab, Key::Tab, ch(" ")]);
        assert_eq!(p.dialog.as_ref().unwrap().focused(), Control::Check);
        p.key(&Key::Tab, NONE);
        p.key(&Key::Tab, NONE);
        assert_eq!(p.dialog.as_ref().unwrap().focused(), Control::Confirm);
        assert_eq!(p.key(&Key::Enter, NONE), Outcome::Handled);
        assert!(p.dialog.is_some(), "a plain Return does not delete");
        assert_eq!(p.key(&Key::Backspace, CMD), Outcome::Handled);
        assert!(p.dialog.is_none());
        let log: std::cell::Ref<Log> = log.borrow();
        assert_eq!(log.keys, ["x on Some(0)", "⌘↩"]);
        assert_eq!(log.confirmed, [("delete".to_string(), true, 0)]);
    }

    #[test]
    fn the_sheet_opens_scrolls_and_closes() {
        let mut p = panel(3);
        p.set_window(1440.0, 400.0);
        p.key(&ch("?"), NONE);
        assert_eq!(p.sheet, Some(0.0));
        p.key(&ch("j"), NONE);
        assert_eq!(p.sheet, Some(SHEET_ROW));
        p.key(&Key::End, NONE);
        let most = sheet_height(&p.sheet_groups()) - p.sheet_room();
        assert!(most > 0.0);
        assert_eq!(p.sheet, Some(most), "it does not fit in a short window");
        p.scroll(-10_000.0);
        assert_eq!(p.sheet, Some(0.0));
        assert_eq!(selected(&p), None, "the list did not move under it");
        assert_eq!(p.key(&ch("?"), NONE), Outcome::Handled);
        assert_eq!(p.sheet, None);
        p.key(&ch("?"), NONE);
        p.key(&Key::Escape, NONE);
        assert_eq!((p.sheet, p.keys()), (None, true), "Esc closes the sheet first");
    }

    /// In the narrow panel a row too long for its column is wrapped onto
    /// a second line, not cut with "…": each line fits, the words are all
    /// there, and the sheet is that much taller (it scrolls to its end).
    #[test]
    fn long_sheet_rows_wrap_in_the_narrow_panel() {
        let mut p = panel(3);
        let wide = p.sheet_groups();
        p.set_window(900.0, 700.0);
        let narrow = p.sheet_groups();
        let rows = |gs: &[SheetGroup]| gs.iter().flat_map(|g| g.rows.iter().map(|r| r.1.clone())).collect::<Vec<_>>();
        let (wide_rows, narrow_rows) = (rows(&wide), rows(&narrow));
        assert_eq!(wide_rows.len(), narrow_rows.len());
        let wrapped: Vec<_> = wide_rows.iter().zip(&narrow_rows).filter(|(_, n)| n.contains('\n')).collect();
        assert!(!wrapped.is_empty(), "some row is too long at 520: {narrow_rows:?}");
        for (one, two) in wrapped {
            assert_eq!(two.split_whitespace().collect::<Vec<_>>(), one.split_whitespace().collect::<Vec<_>>(), "nothing left out");
        }
        let room = p.body_size().0 - 32.0 - 84.0;
        for l in narrow.iter().flat_map(|g| &g.rows).flat_map(|(_, w)| w.split('\n')) {
            assert!(markdown::ui_width(l, 13.0) <= room + 0.01, "{l:?} wider than {room}");
        }
        assert!(sheet_height(&narrow) > sheet_height(&wide));
    }

    #[test]
    fn clicks_select_and_open() {
        let mut p = panel(4);
        p.blur();
        let t = Instant::now();
        p.click_row(2, t);
        assert_eq!((selected(&p), p.keys(), p.stacks[2].depth()), (Some(2), true, 1));
        // A slow second click selects again; a quick one opens.
        p.click_row(2, t + DOUBLE_CLICK);
        assert_eq!(p.stacks[2].depth(), 1);
        p.click_row(2, t + DOUBLE_CLICK + Duration::from_millis(100));
        assert_eq!(p.stacks[2].top().page, Page::Detail("2".into()));
        // Another row in between is no double-click.
        p.key(&Key::Escape, NONE);
        p.click_row(1, t);
        p.click_row(3, t);
        p.click_row(1, t);
        assert_eq!(p.stacks[2].depth(), 1);
        p.click_section(Section::Branches);
        assert_eq!(p.section, Section::Branches);
        // The placeholder has no filter to click into.
        p.click_field(Field::Filter);
        assert_eq!(p.field, None);
    }

    #[test]
    fn the_wheel_scrolls_the_list() {
        let mut p = panel(40);
        p.scroll(100.0);
        let top = p.stacks[2].top().list.top;
        assert_eq!(top, 100.0);
        p.scroll(1e6);
        let v = p.screen_view();
        let most = list::total(&heights(&v)) - list_height(900.0, &v);
        assert_eq!(p.stacks[2].top().list.top, most);
        assert_eq!(selected(&p), None);
    }

    /// Until data is wired a section waits, or says the directory is no
    /// repository, and offers what to do about it.
    #[test]
    fn placeholders_wait_or_say_not_a_repository() {
        let mut p = Panel::default();
        p.toggle();
        for s in Section::ALL {
            p.go(s);
            assert!(matches!(p.view(1.0).screen.body, Body::Loading { .. }), "{s:?} before a directory is known");
        }
        let dir = std::env::temp_dir().join(format!("nyx-gitpanel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        p.follow(Some(&dir), None);
        let v = p.view(1.0);
        let Body::Notice(n) = &v.screen.body else { panic!("{:?}", v.screen.body) };
        assert_eq!(n.title, "Not a Git repository");
        assert_eq!(n.actions.len(), 1, "git init; NyX has no open-folder action");
        assert_eq!(p.click_action(0), Outcome::Handled);
        assert_eq!(p.manual.waiting(), [("index", "init")]);
        assert_eq!(p.key(&Key::Enter, CMD), Outcome::Handled);
        assert_eq!(v.branch, None);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        p.roots.clear();
        p.env.repo.dir = None;
        p.follow(Some(&dir.join("")), Some("main"));
        let v = p.view(1.0);
        assert!(matches!(v.screen.body, Body::Loading { .. }));
        assert_eq!((v.repo.as_str(), v.branch.as_deref()), (dir.file_name().unwrap().to_str().unwrap(), Some("main")));
        assert_eq!(p.key(&Key::Enter, CMD), Outcome::Unhandled, "in a repository ⌘↩ is not git init");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ⌘↩ is `git init` in every section that says "Not a Git
    /// repository", the pull requests' included.
    #[test]
    fn cmd_return_starts_a_repository_in_every_section() {
        let dir = std::env::temp_dir().join(format!("nyx-gitpanel-init-all-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for s in Section::ALL {
            let mut p = Panel::default();
            p.toggle();
            p.follow(Some(&dir), None);
            p.go(s);
            assert!(matches!(&p.view(1.0).screen.body, Body::Notice(v) if v.title == "Not a Git repository"), "{s:?}");
            assert_eq!(p.key(&Key::Enter, CMD), Outcome::Handled, "{s:?}");
            assert_eq!(p.manual.waiting(), [("index", "init")], "{s:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_footer_follows_what_has_the_keys() {
        let mut p = panel(3);
        let words = |p: &Panel| p.view(1.0).footer.iter().map(|h| h.word.clone()).collect::<Vec<_>>();
        assert_eq!(words(&p), ["move", "open", "filter", "shortcuts"]);
        p.key(&ch("/"), NONE);
        assert_eq!(words(&p).last().map(String::as_str), Some("leave the field"));
        p.key(&Key::Escape, NONE);
        p.key(&ch("?"), NONE);
        assert_eq!(words(&p)[0], "scroll");
        p.key(&Key::Escape, NONE);
        p.key(&Key::Backspace, NONE);
        assert_eq!(words(&p), ["next", "cancel", "delete"]);
    }

    /// A key held down repeats; the repeats confirm no dialog, whether its
    /// first press opened it or a job's answer did while it was held, and
    /// run no screen's ⌘ key (a merge, a commit, a comment sent). Only a
    /// fresh press or a click confirms.
    #[test]
    fn a_held_key_never_confirms() {
        let mut p = panel(3);
        let log = std::rc::Rc::default();
        p.set_screen(Section::Commits, Box::new(Sample { rows: 3, log: std::rc::Rc::clone(&log) }));
        // The screen's own ⌘↩, held: once.
        assert_eq!(p.key(&Key::Enter, CMD), Outcome::Handled);
        assert_eq!(p.held(&Key::Enter, CMD), Outcome::Unhandled, "the app's, whose ⌘↩ does not repeat");
        assert_eq!(log.borrow().keys, ["⌘↩"]);
        // ⌫ opens the delete dialog; ⌘⌫ held over it deletes nothing.
        p.key(&Key::Backspace, NONE);
        for _ in 0..5 {
            p.held(&Key::Backspace, CMD);
            p.held(&Key::Enter, CMD);
            p.held(&Key::Enter, NONE);
            p.held(&ch(" "), NONE);
        }
        assert!(p.dialog.is_some());
        assert!(log.borrow().confirmed.is_empty());
        // The seam itself: whatever key a dialog takes, a repeat of it
        // confirms nothing.
        p.repeating = true;
        assert_eq!(p.key(&Key::Backspace, CMD), Outcome::Handled);
        p.repeating = false;
        assert!(p.dialog.is_some() && log.borrow().confirmed.is_empty());
        // A fresh press does.
        assert_eq!(p.key(&Key::Backspace, CMD), Outcome::Handled);
        assert!(p.dialog.is_none());
        assert_eq!(log.borrow().confirmed.len(), 1);
        // A dialog a job's answer opens while ⌘⌫ is held: the same.
        p.apply_in(Section::Commits, Reply::Confirm(confirm_delete("delete", "topic", "Loses a commit.", None)));
        p.held(&Key::Backspace, CMD);
        assert!(p.dialog.is_some());
        assert_eq!(p.click_dialog(Control::Confirm), Outcome::Handled);
        assert!(p.dialog.is_none());
        assert_eq!(log.borrow().confirmed.len(), 2);
    }

    /// Held down, moving, typing and deleting in a field repeat; keys that
    /// open, close or switch do not.
    #[test]
    fn held_keys_move_and_type() {
        let mut p = panel(6);
        p.held(&ch("j"), NONE);
        p.held(&ch("j"), NONE);
        p.held(&Key::Down, NONE);
        assert_eq!(selected(&p), Some(2));
        p.held(&Key::Enter, NONE);
        assert_eq!(p.stacks[2].depth(), 1, "↩ held opens nothing");
        p.held(&ch("/"), NONE);
        p.held(&ch("?"), NONE);
        assert_eq!((p.field, p.sheet), (None, None));
        assert_eq!(p.held(&Key::Escape, NONE), Outcome::Handled, "Esc held gives nothing back");
        assert!(p.keys());
        p.key(&ch("/"), NONE);
        for k in ["r", "o", "o", "w"] {
            p.held(&ch(k), NONE);
        }
        p.held(&Key::Backspace, NONE);
        assert_eq!(p.filters[2].text, "roo");
        p.held(&Key::Backspace, CMD);
        assert_eq!(p.filters[2].text, "roo", "⌘⌫ deletes the line once");
        assert_eq!(p.held(&ch("v"), CMD), Outcome::Unhandled, "⌘V held pastes once");
    }

    /// A directory that is not a repository is looked at again: after
    /// `git init` in the shell the panel shows the repository at its next
    /// read (back at the prompt, the window back), and after a `cd` away
    /// and back.
    #[test]
    fn a_directory_becomes_a_repository() {
        let base = std::env::temp_dir().join(format!("nyx-gitpanel-init-{}", std::process::id()));
        let (dir, other) = (base.join("x"), base.join("y"));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let mut p = Panel::default();
        p.toggle();
        let not_one = |p: &Panel| matches!(&p.view(1.0).screen.body, Body::Notice(n) if n.title == "Not a Git repository");
        p.follow(Some(&dir), None);
        assert!(not_one(&p));
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        p.refresh();
        assert_eq!(p.env.repo.root.as_deref(), Some(dir.as_path()));
        assert!(!not_one(&p));
        assert!(p.manual.waiting().contains(&("index", "status")), "{:?}", p.manual.waiting());
        // `cd ../y`, `git init`, `cd ../x`, `cd ../y`.
        p.follow(Some(&other), None);
        assert!(not_one(&p));
        std::fs::create_dir_all(other.join(".git")).unwrap();
        p.follow(Some(&dir), None);
        p.follow(Some(&other), None);
        assert_eq!(p.env.repo.root.as_deref(), Some(other.as_path()));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A job that changes the repository (a switch, a commit, a pull) is
    /// told once, with the root, so the window reads the panes' branch
    /// again; reading the status is no change.
    #[test]
    fn a_change_to_the_repository_is_told_once() {
        let dir = std::env::temp_dir().join(format!("nyx-gitpanel-changed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let mut p = Panel::default();
        p.toggle();
        p.follow(Some(&dir), Some("main"));
        p.run_jobs();
        assert_eq!(p.take_changed(), None, "a status read changes nothing");
        assert!(p.hub.submit(Job::new(worker::INDEX, "switch", |_| Ok(())).changing(), To::Panel));
        p.run_jobs();
        assert_eq!(p.take_changed(), Some(dir.clone()));
        assert_eq!(p.take_changed(), None, "told once");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A GitHub read still out when the next is due gives the event loop
    /// no deadline that has passed (it would wake over and over).
    #[test]
    fn a_late_github_read_gives_no_past_deadline() {
        let mut p = Panel::default();
        p.toggle();
        p.env.repo.root = Some(std::env::temp_dir());
        p.env.github = github::Store::new(None);
        p.env.github.set_ready(nyx_git::github::GitHub::new("github.com", "nyx-term", "nyx").unwrap(), "you-dev");
        let now = Instant::now();
        assert!(p.github_due(now, true).is_some_and(|at| at > now));
        assert!(p.env.github.busy(), "a read is out");
        let later = now + github::EVERY * 2;
        let at = p.github_due(later, true);
        assert!(at.is_none_or(|at| at > later), "{at:?} is past");
    }

    /// Only an https page on the repository's GitHub host or a subdomain
    /// of it opens; a check's link to anything else does not.
    #[test]
    fn links_open_only_on_the_github_host() {
        let host = Some("github.com");
        for url in ["https://github.com/nyx-term/nyx/pull/412", "https://GitHub.com/x?y=1#z", "https://api.github.com/x", "https://github.com"] {
            assert!(link_opens(url, host), "{url}");
        }
        for url in [
            "http://github.com/x",
            "file:///Users/me/x.command",
            "-aCalculator",
            "x-man-page://ls",
            "https://evil.com/github.com",
            "https://github.com.evil.com/x",
            "https://evilgithub.com/x",
            "https://github.com@evil.com/x",
            "https://evil.com\\@github.com/",
            "https://.github.com/x",
            "https://github.com/x y",
            "https://github.com/x\n",
            "HTTPS://github.com/x",
        ] {
            assert!(!link_opens(url, host), "{url}");
        }
        assert!(link_opens("https://ghe.corp.example/o/r/pull/1", Some("ghe.corp.example")));
        assert!(!link_opens("https://github.com/o/r", Some("ghe.corp.example")));
        assert!(!link_opens("https://github.com/o/r", None), "no repository on GitHub, no link");
        // The panel's own host.
        let mut p = Panel::default();
        assert!(!p.may_open("https://github.com/nyx-term/nyx"));
        p.env.github = github::Store::new(None);
        p.env.github.set_ready(nyx_git::github::GitHub::new("github.com", "nyx-term", "nyx").unwrap(), "you-dev");
        assert!(p.may_open("https://github.com/nyx-term/nyx"));
        assert!(!p.may_open("https://ci.example.com/build/1"));
    }

    /// Text a screen types at a prompt or copies is one line without
    /// control characters: no Return runs it, no escape sequence ends a
    /// bracketed paste or reaches the terminal.
    #[test]
    fn prompt_and_clipboard_text_is_one_line() {
        let mut p = panel(3);
        assert_eq!(p.key(&ch("y"), NONE), Outcome::Copy("https://github.com/a]52;c;eA==2J".into()));
        assert_eq!(p.key(&ch("t"), NONE), Outcome::TypeAtPrompt("gh auth login[201~rm -rf ~".into()));
        assert!(!p.keys());
    }

    /// The Commits filter reads the log again whichever way its text
    /// changes: keys, text an input method commits (with what it was
    /// composing shown meanwhile), a paste; ↩ then gives the keys to the
    /// narrowed list.
    #[test]
    fn the_commits_filter_narrows_the_real_log() {
        let dir = std::env::temp_dir().join(format!("nyx-gitpanel-filter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git").arg("-C").arg(&dir).args(["-c", "user.name=T", "-c", "user.email=t@x", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
            assert!(ok.status.success(), "{args:?}: {}", String::from_utf8_lossy(&ok.stderr));
        };
        git(&["init", "-q", "-b", "main"]);
        for i in 0..10 {
            let subject = if i == 4 { "Tune the f3 key".to_string() } else { format!("Change {i}") };
            git(&["commit", "-q", "--allow-empty", "-m", &subject]);
        }
        let rows = |p: &Panel| match &p.view(1.0).screen.body {
            Body::Commits(c) => (c.heights.len(), c.lanes > 0),
            _ => (0, false),
        };
        let mut p = Panel::default();
        p.set_window(1440.0, 900.0);
        p.toggle();
        p.follow(Some(&dir), Some("main"));
        p.run_jobs();
        p.go(Section::Commits);
        p.run_jobs();
        assert_eq!(rows(&p), (10, true), "with the graph");
        // A commit's diff has the keys (its page is over the list's), as
        // after ↩ on a row: the filter still reads the list.
        keys(&mut p, &[ch("j"), Key::Enter]);
        p.run_jobs();
        assert!(matches!(p.stacks[2].top().page, Page::Detail(_)), "{:?}", p.stacks[2].top().page);
        // Typed as keys.
        p.click_field(Field::Filter);
        keys(&mut p, &[ch("f"), ch("3")]);
        p.run_jobs();
        assert_eq!(rows(&p), (1, false), "keys, without the graph");
        assert_eq!(p.key(&Key::Enter, NONE), Outcome::Handled);
        p.run_jobs();
        assert_eq!((rows(&p), p.field), ((1, false), None));
        // Emptied, then through an input method: composing, then committed
        // text, then ↩.
        p.click_field(Field::Filter);
        p.key(&Key::Backspace, CMD);
        p.run_jobs();
        assert_eq!(rows(&p), (10, true));
        assert!(p.preedit("f".into()));
        assert!(p.preedit("f3".into()));
        p.run_jobs();
        assert_eq!(p.commit("f3"), Outcome::Handled);
        p.run_jobs();
        assert_eq!(rows(&p).0, 1, "committed text");
        p.key(&Key::Enter, NONE);
        p.run_jobs();
        assert_eq!(rows(&p).0, 1);
        // Pasted.
        p.click_field(Field::Filter);
        p.key(&Key::Backspace, CMD);
        p.run_jobs();
        assert_eq!(p.key(&ch("v"), CMD), Outcome::Paste);
        p.paste("f3");
        p.run_jobs();
        assert_eq!(rows(&p).0, 1, "pasted");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A watched panel as `panel` makes it.
    fn watched(rows: usize) -> Watched {
        Watched::new(panel(rows))
    }

    /// What the app does with the panel at every frame and every turn of
    /// the event loop while a pane is typed in: none of it is a change,
    /// so the chrome builds no view for the panel.
    #[test]
    fn a_frame_with_nothing_new_is_no_change() {
        let mut w = watched(30);
        let dir = std::env::temp_dir();
        w.follow(Some(&dir), Some("main"));
        let (rev, views) = (w.rev(), VIEWS.with(std::cell::Cell::get));
        let now = Instant::now();
        for _ in 0..50 {
            w.follow(Some(&dir), Some("main"));
            w.follow(None, Some("main"));
            assert!(!w.poll());
            assert!(w.take_changed().is_none());
            let _ = w.due(now);
            let _ = w.github_due(now, true);
            w.set_window(1440.0, 900.0);
            assert!(!w.end_composition());
            // Reading it is no change either.
            let _ = (w.keys(), w.editing(), w.open, w.expanded, w.section(), w.may_open("https://github.com/a"));
        }
        assert_eq!(w.rev(), rev);
        assert_eq!(VIEWS.with(std::cell::Cell::get), views, "no view was built");
    }

    /// Every kind of change counts, so the panel is never drawn stale.
    #[test]
    fn every_change_counts() {
        let mut w = watched(30);
        let dir = std::env::temp_dir();
        w.follow(Some(&dir), Some("main"));
        let mut last = w.rev();
        let mut changed = |w: &Watched, what: &str| {
            assert_ne!(w.rev(), last, "{what}");
            last = w.rev();
        };
        w.key(&Key::Down, NONE);
        changed(&w, "a key");
        let _ = w.held(&Key::Down, NONE);
        changed(&w, "a key held");
        w.press(crate::ui::Hit::GitHelp, Instant::now());
        changed(&w, "a click");
        w.scroll(WHEEL_LINE);
        changed(&w, "the wheel");
        w.set_window(1200.0, 800.0);
        changed(&w, "a resize");
        w.follow(Some(&dir), Some("topic"));
        changed(&w, "another branch");
        w.follow(Some(&dir.join("nyx-watched-other")), Some("topic"));
        changed(&w, "another directory");
        w.blur();
        changed(&w, "the keys gone");
        w.focused = true;
        changed(&w, "the keys back");
        w.toggle_expanded();
        changed(&w, "expanded");
        w.notify("Copied", "why");
        changed(&w, "a notice");
        w.paste("text");
        changed(&w, "a paste");
        let _ = w.preedit("a".into());
        changed(&w, "composing");
        let _ = w.commit("a");
        changed(&w, "committed text");
        w.go(Section::Branches);
        changed(&w, "another section");
        w.refresh();
        changed(&w, "a status read asked");
        let _ = w.let_go(true);
        changed(&w, "the keys to the panes");
        w.toggle();
        changed(&w, "shown or hidden");
    }

    /// The header's age ticking over, and an answer coming, are changes.
    #[test]
    fn ticks_and_answers_count() {
        let mut w = watched(3);
        // The clock's tick fires only once a fetch time is known: as
        // `due` keeps it, a tick in the past.
        w.panel.tick_at = Some(Instant::now() - Duration::from_secs(1));
        let rev = w.rev();
        let (fire, _) = w.due(Instant::now());
        assert!(fire);
        assert_ne!(w.rev(), rev, "the tick");
        // A real answer, from a thread: the status of this repository.
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let mut p = Panel::new(move || {
            let _ = tx.lock().unwrap().send(());
        });
        p.env.github = github::Store::idle();
        p.set_window(1440.0, 900.0);
        let mut w = Watched::new(p);
        w.follow(Some(Path::new(env!("CARGO_MANIFEST_DIR"))), None);
        w.toggle();
        let rev = w.rev();
        rx.recv_timeout(Duration::from_secs(30)).expect("an answer");
        let mut came = false;
        for _ in 0..300 {
            if w.poll() {
                came = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(came);
        assert_ne!(w.rev(), rev, "the answer");
    }

    #[test]
    fn hidden_while_expanded_it_expands_again() {
        let mut p = panel(3);
        p.expand(false);
        assert_eq!(p.mode(), Mode::Full);
        p.toggle();
        p.toggle();
        p.expand(true);
        assert_eq!(p.mode(), Mode::Full);
        p.expand(false);
        assert_eq!(p.mode(), Mode::Docked);
        p.toggle();
        p.toggle();
        p.expand(true);
        assert_eq!(p.mode(), Mode::Full, "hidden while docked");
    }

    /// Esc to the panes: docked, the panel stays as it is; expanded, it
    /// narrows; over the panes of a narrow window it closes, unless the
    /// sidebar, which it leaves in sight, gets the keys.
    #[test]
    fn letting_go_uncovers_what_gets_the_keys() {
        let mut p = panel(3);
        assert_eq!(p.let_go(true), (false, false));
        assert!(p.open && !p.focused && p.mode() == Mode::Docked);

        let mut p = panel(3);
        p.toggle_expanded();
        assert_eq!(p.mode(), Mode::Full);
        assert_eq!(p.let_go(true), (false, true));
        assert!(p.open && !p.focused && p.mode() == Mode::Docked);

        let mut p = panel(3);
        p.set_window(900.0, 700.0);
        assert_eq!(p.mode(), Mode::Overlay);
        assert_eq!(p.let_go(false), (false, false), "for the sidebar");
        assert!(p.open);
        p.focused = true;
        assert_eq!(p.let_go(true), (true, false));
        assert!(!p.open && !p.focused);

        // Expanded in a narrow window: it narrows, then closes.
        let mut p = panel(3);
        p.set_window(900.0, 700.0);
        p.toggle_expanded();
        assert_eq!(p.let_go(true), (true, true));
        assert!(!p.open && !p.expanded);

        // Hidden, nothing changes.
        let mut p = panel(3);
        p.toggle();
        assert_eq!(p.let_go(true), (false, false));
    }

    /// The app's notice shows over the list (taking no room: the list
    /// does not move) until the next key or click, or for `NOTICE_FOR`.
    #[test]
    fn a_notice_shows_until_the_next_key() {
        let mut p = panel(3);
        let before = p.view(1.0).screen.body.clone();
        p.notify("Copied: gh auth login", "Paste it at a shell prompt.");
        let v = p.view(1.0).screen;
        let b = v.notice.expect("the notice");
        assert_eq!((b.strong.as_str(), b.text.as_str(), b.action.is_none()), ("Copied: gh auth login", "Paste it at a shell prompt.", true));
        assert!(v.banner.is_none(), "an overlay, not a banner: nothing moves");
        assert_eq!(v.body, before);
        p.key(&Key::Down, NONE);
        assert!(p.view(1.0).screen.notice.is_none());
        p.notify("a", "b");
        p.press(crate::ui::Hit::GitHelp, Instant::now());
        assert!(p.view(1.0).screen.notice.is_none());
        // Nothing comes: it goes by itself.
        p.notify("a", "b");
        let (fired, next) = p.due(Instant::now());
        assert!(!fired && next.is_some_and(|t| t <= Instant::now() + NOTICE_FOR));
        let (fired, _) = p.due(Instant::now() + NOTICE_FOR + Duration::from_millis(10));
        assert!(fired);
        assert!(p.view(1.0).screen.notice.is_none());
    }
}
