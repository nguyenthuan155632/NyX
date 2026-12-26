//! The Git panel (⇧⌘G): a panel docked on the right of the window, under
//! the title bar and above the status bar, for the repository of the
//! focused pane. A rail on its left picks the section (Overview, Pull
//! requests, Commits, Branches, Review); the rest shows that section's
//! list, or an item opened from it, one at a time (↩ pushes, Esc goes
//! back).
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

mod arrivals;
pub mod branches;
#[cfg(test)]
mod click_tests;
#[cfg(test)]
mod kept_tests;
pub mod commits;
pub mod create;
pub mod dialog;
pub mod diffpane;
pub mod findings;
pub mod github;
mod input;
pub mod list;
pub mod flow;
mod keys;
mod layout;
mod markdown;
pub mod overview;
mod pages;
mod pointer;
pub mod pointing;
pub mod pull;
pub mod pulls;
mod reads;
pub mod review;
pub mod rich;
pub mod screen;
pub mod shared;
mod spots;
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
pub use layout::*;
pub use list::{ListState, Page, ROW_GAP, Stack, tops};
pub use screen::{BANNER, Command, Ctx, Repo, Reply, Screen};
pub use spots::Spot;
use shared::{Loaded, Shared};
use worker::{Done, Hub, Job, To};

pub use crate::sidebar_menu::Mods;
use crate::ui::git::{Body, GitView, Hint, Icon, Mode, ScreenView, SheetGroup, SheetView};

/// The window back to the front reads GitHub again for what was read
/// longer ago than this many seconds.
pub const BACK_AFTER: u64 = 30;
/// Two clicks on a row closer than this open it.
pub const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// A line of the wheel, in points.
pub const WHEEL_LINE: f32 = 40.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Section {
    #[default]
    Overview,
    PullRequests,
    Commits,
    Branches,
    /// What agents found (`nyx review`).
    Review,
}

impl Section {
    pub const ALL: [Section; 5] = [Section::Overview, Section::PullRequests, Section::Commits, Section::Branches, Section::Review];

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
            Section::Review => "r",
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
            Section::Review => "Review",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Section::Overview => Icon::Grid,
            Section::PullRequests => Icon::PullRequest,
            Section::Commits => Icon::Commit,
            Section::Branches => Icon::Branch,
            Section::Review => Icon::Search,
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
    /// Do this about a review of an agent's (`app::following`).
    Review(findings::Ask),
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
    /// The reviews of the repository, the newest first (`arrivals`).
    reviews: Vec<Arc<nyx_review::Review>>,
    /// The screen called shows: the panel is open, on its section.
    here: bool,
    /// What the editors said of findings (`spots`).
    in_editor: Vec<findings::InEditor>,
    /// Where the reviews were started (`spots`).
    terminals: Vec<findings::Terminal>,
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
        reviews: &env.reviews,
        here: env.here,
        in_editor: &env.in_editor,
        terminals: &env.terminals,
    }
}

/// The repository `dir` is in, if any.
pub(crate) fn root_of(dir: &Path) -> Option<PathBuf> {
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
    stacks: [Stack; 5],
    screens: Vec<Box<dyn Screen>>,
    filters: [Input; 5],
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
    /// The reviews of every repository, as the app has them.
    reviews: nyx_review::Reviews,
    near: arrivals::Near,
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
    /// Nothing the person did brought the notice (`mention`): Esc is not for
    /// it, but does what it would without.
    notice_mild: bool,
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
                Section::Review => Box::new(findings::Findings::default()) as Box<dyn Screen>,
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
            env: Env { repo: Repo::default(), git: Shared::default(), jobs: RefCell::default(), mono: 0.6, github: github::Store::default(), shift: false, wheel: None, reviews: Vec::new(), here: false, in_editor: Vec::new(), terminals: Vec::new() },
            reviews: nyx_review::Reviews::default(),
            near: arrivals::Near::default(),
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
            notice_mild: false,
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
        self.notice_mild = false;
    }

    /// The same of something that came by itself, which the person may not
    /// even look at: not over a notice that is being read, and no key is
    /// needed to put it away.
    pub(super) fn mention(&mut self, strong: &str, text: &str) {
        if !self.notice_shown() {
            self.notify(strong, text);
            self.notice_mild = true;
        }
    }

    fn drop_notice(&mut self) {
        self.notice = None;
        self.notice_until = None;
        self.notice_mild = false;
    }

    /// A notice shows over the page: the panel's own or the screen's.
    fn notice_shown(&self) -> bool {
        self.notice.is_some() || self.screen_view().notice.is_some()
    }

    /// A key or a click: the notices of the panel and of the screen shown go.
    fn dismiss(&mut self) {
        self.drop_notice();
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
    /// The diff to point at, as last told (see `pointing`).
    shown: pointing::Kept<pointing::Shown>,
    /// The place of a finding that shows, the same.
    lit: pointing::Kept<findings::Lit>,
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
        Watched { panel, rev: 0, shown: Default::default(), lit: Default::default() }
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

    /// `Panel::show_reviews`: a change when they are of this repository.
    pub fn show_reviews(&mut self, all: &nyx_review::Reviews, change: Option<&nyx_review::Change>) {
        let any = self.panel.show_reviews(all, change);
        self.touch_if(any);
    }

    /// `Panel::show_in_editor`: a change when it is anything else.
    pub fn show_in_editor(&mut self, all: &[findings::InEditor]) {
        let any = self.panel.show_in_editor(all);
        self.touch_if(any);
    }

    /// `Panel::show_terminals`: a change when it is anything else.
    pub fn show_terminals(&mut self, all: Vec<findings::Terminal>) {
        let any = self.panel.show_terminals(all);
        self.touch_if(any);
    }

    /// `Panel::ask_again`, which changes nothing shown.
    pub fn ask_again(&self, of: &findings::Repairs) -> Option<(String, String)> {
        self.panel.ask_again(of)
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
mod tests;
