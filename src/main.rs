mod actions;
mod adblock;
mod backdrop;
mod bookmarks;
mod browsing;
mod cli;
mod closing;
mod commands;
mod config;
mod confirm;
mod emoji;
mod find;
mod finder;
mod git;
mod gitpanel;
mod groups;
mod held;
mod history;
mod input;
mod instance;
mod pagescript;
mod panes;
mod paths;
mod popup;
mod preview;
mod previewing;
mod recent;
mod render;
mod scene;
mod search;
mod session;
mod setup;
mod sidebar;
mod sidebar_menu;
mod sitesettings;
mod startup;
mod status;
mod tabs;
mod terminal;
mod tips;
mod ui;
mod watermark;
mod webbatch;
mod webchanges;
mod webdialogs;
mod webdownloads;
mod webfind;
mod webfit;
mod webflow;
mod webflowrun;
mod webhistory;
mod webmarks;
mod webmoving;
mod webocr;
mod webpanes;
mod webpictures;
mod webreading;
mod webstores;
mod webtools;
mod webtyped;
mod webview;

use std::borrow::Cow;
use std::collections::HashMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

use nyx_pty::{Pty, TermLock, WindowSize};
use nyx_vt::{Point, Scroll, SelectionKind, Side, TermMode};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::platform::macos::{ActiveEventLoopExtMacOS, OptionAsAlt, WindowAttributesExtMacOS};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{CursorIcon, Fullscreen, UserAttentionType, Window, WindowId};

use git::{GitInfo, GitRequest};
use config::{BLUR_RANGE, Config, FILL_RANGE, Glass, Theme};
use actions::Action;
use panes::{Dir, Divider, Split, Tree};
use render::{CellMetrics, Gpu, Surface};
use scene::{PaneView, Rect, Scene};
use session::{Frame, Placement, Session, TabState, WindowState};
use terminal::{PaneTerm, SharedTerm};
use ui::{Hit, Layout};

const TITLE: &str = tabs::DEFAULT_TITLE;
const MULTI_CLICK: Duration = Duration::from_millis(400);
/// Space between split panes. None: ui.rs draws the divider line inside the
/// edge of the pane before it.
const PANE_GAP: f32 = 0.0;
/// How long after a change to windows, tabs or panes the session is saved.
const SESSION_DELAY: Duration = Duration::from_secs(1);

enum UserEvent {
    /// Output was parsed, or the child exited, in this pane.
    Pty(u64, nyx_pty::Event),
    Git(u64, GitInfo),
    /// Images finished decoding in the background for this pane.
    Images(u64),
    /// The finder's scan in this window found files, or finished.
    Finder(WindowId),
    /// The history palette of this window read the history file.
    History(WindowId),
    /// The sidebar of this window read directories.
    Sidebar(WindowId),
    /// The Git panel of this window has answers from the repository.
    GitPanel(WindowId),
    /// `nyx DIR` asked this app to open a window or tab.
    Open(instance::Open),
    /// `nyx segment` set a status segment of one of this app's panes.
    Segment(instance::Segment),
    /// A `tabs` request over the socket: send the list back.
    Tabs(mpsc::SyncSender<instance::Answer>),
    /// A `tab` request over the socket: select the tab, send the outcome
    /// back.
    SelectTab(instance::SelectTab, mpsc::SyncSender<instance::Answer>),
    /// Quit from the menu, the Dock or the system (logout, restart).
    Quit,
    /// Whether file paths under the pointer exist is known.
    Paths,
    /// Something happened in a preview's web view (see `webview::Event`).
    Preview,
    /// The Chrome profile was deleted, or why not.
    ChromeCleared(Result<(), String>),
    /// Something happened in a web pane's view (see `browser::Event`).
    Browser,
    /// `nyx web` was run in one of this app's panes: send the reply back.
    /// `.2`: when it was asked (see `instance::too_late`).
    Web(instance::Web, mpsc::SyncSender<instance::Answer>, Instant),
    /// The page for pane `.0`'s preview, made for its render `.1`.
    PreviewPage(u64, u64, String),
    /// What the sidebar's menu asked of AppKit in this window is done.
    Files(WindowId, sidebar_menu::Job, Result<(), String>),
}

/// Protocol code of a mouse button: 0 left, 1 middle, 2 right.
fn button_code(button: MouseButton) -> Option<u8> {
    match button {
        MouseButton::Left => Some(0),
        MouseButton::Middle => Some(1),
        MouseButton::Right => Some(2),
        _ => None,
    }
}

/// A set of mouse buttons, by protocol code (see `button_code`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Buttons(u8);

impl Buttons {
    fn insert(&mut self, code: u8) {
        self.0 |= 1 << code;
    }

    /// Removes `code`; whether it was in the set.
    fn remove(&mut self, code: u8) -> bool {
        let had = self.contains(code);
        self.0 &= !(1 << code);
        had
    }

    fn contains(self, code: u8) -> bool {
        self.0 & (1 << code) != 0
    }

    fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The lowest code in the set: the button a drag report names.
    fn first(self) -> Option<u8> {
        (self.0 != 0).then(|| self.0.trailing_zeros() as u8)
    }
}

/// The pane that gets the motion and releases of the buttons pressed over
/// it, until all of them are released, even when the pointer leaves it.
/// A press the chrome took is never in `held`, so its release reaches no
/// pane.
#[derive(Debug, Default)]
struct Capture {
    pane: Option<u64>,
    held: Buttons,
}

impl Capture {
    /// A press of `code` over pane `under` (or over no pane); returns the
    /// pane it goes to. While other buttons are held it goes to the pane
    /// that has them, so each release finds its press.
    fn press(&mut self, code: u8, under: Option<u64>) -> Option<u64> {
        // A press of a button already held means its release never came
        // (it was let go outside the app): start over.
        if self.pane.is_none() || self.held.is_empty() || self.held.contains(code) {
            self.pane = under;
            self.held = Buttons::default();
        }
        if self.pane.is_some() {
            self.held.insert(code);
        }
        self.pane
    }

    /// A press of `code` is coming. When `code` is already held its release
    /// never came (it was let go outside the app, or while a system gesture
    /// had the pointer): the capture starts over, and the pane that had it
    /// is returned so its drag can be ended. Called before `press`, and
    /// also for a press the chrome takes.
    fn start_over(&mut self, code: u8) -> Option<u64> {
        if self.held.contains(code) {
            std::mem::take(self).pane
        } else {
            None
        }
    }

    /// The releases of every held button will not come (the window lost
    /// focus): drop the capture, returning the pane that had it.
    fn drop_all(&mut self) -> Option<u64> {
        std::mem::take(self).pane
    }

    /// A release of `code`; the pane its press went to, if one did.
    fn release(&mut self, code: u8) -> Option<u64> {
        if !self.held.remove(code) {
            return None;
        }
        let pane = self.pane;
        if self.held.is_empty() {
            self.pane = None;
        }
        pane
    }

    /// The pane `id` is gone: releases meant for it go nowhere.
    fn forget(&mut self, id: u64) {
        if self.pane == Some(id) {
            *self = Capture::default();
        }
    }
}

/// The status-bar lookups of a pane: at most one in flight, and at most one
/// more wanted while it is.
#[derive(Debug, Default, PartialEq, Eq)]
struct GitRequests {
    in_flight: bool,
    again: bool,
}

impl GitRequests {
    /// A lookup is wanted; true when it is to be sent now. While one is in
    /// flight, remember to send another when it returns.
    fn want(&mut self) -> bool {
        if self.in_flight {
            self.again = true;
            false
        } else {
            self.in_flight = true;
            true
        }
    }

    /// The lookup in flight returned; true when another is to be sent now
    /// (and is then in flight).
    fn done(&mut self) -> bool {
        self.in_flight = std::mem::take(&mut self.again);
        self.in_flight
    }
}

struct Pane {
    id: u64,
    window: WindowId,
    term: Arc<SharedTerm>,
    /// The child and its I/O threads; dropping it hangs up.
    pty: Pty,
    /// Set by the shell; `None` until it sets one.
    title: Option<String>,
    /// `title` was set by a job the shell ran rather than by the shell at
    /// its prompt; cleared when the job ends.
    title_by_job: bool,
    /// The shell's directory as last seen, for the tab title: from the
    /// status bar lookups, and read at once after a prompt.
    cwd: Option<PathBuf>,
    /// An editor that announced itself (?5522) runs in the pane.
    editing: bool,
    /// That editor asks whether to save (see `closing::ASKING_VAR`).
    asking: bool,
    /// Grid size (columns, lines), kept in sync with the terminal.
    grid: (usize, usize),
    /// Cell size in pixels last given to the PTY, with `grid`.
    cell_px: (u16, u16),
    /// Area of the cell grid in physical pixels: the pane rect minus padding.
    rect: Rect,
    preedit: String,
    /// Time, cell and count of the last left click, for double/triple clicks.
    last_click: Option<(Instant, Point, u8)>,
    selecting: bool,
    /// Buttons held whose press was reported to the program (in a mouse
    /// mode); only their releases are reported.
    mouse_buttons: Buttons,
    last_report_cell: Option<(usize, usize)>,
    /// The last left press opened a link; its release is not reported.
    link_click: bool,
    /// When and where (absolute row, column) a ⌘-click last opened a
    /// link: the second press of a double-click opens nothing more.
    link_opened: Option<(Instant, (u64, usize))>,
    /// The directory each command ran in, for the paths in its output.
    blocks: paths::Blocks,
    /// Cells of the link under the pointer while Cmd is held (first and
    /// last, inclusive), drawn underlined.
    hover_link: Option<(Point, Point)>,
    scroll_px: f64,
    git: GitInfo,
    git_requests: GitRequests,
    /// Command timing from OSC 133, for the status bar.
    commands: status::Commands,
    /// Status segments set by programs in this pane.
    segments: status::Segments,
    /// When the program started.
    started: Instant,
    /// The program could not start, or ended right after starting: the pane
    /// stays to show why, and any key closes it.
    ended: bool,
    /// The editor it runs, for a file opened from the finder, rather than
    /// a shell.
    editor: Option<startup::Editor>,
    /// The name of the file that editor opened.
    file: Option<String>,
    /// And where it is.
    path: Option<PathBuf>,
    /// The file `nyx edit` in the pane reported it has open, and the
    /// cursor in it (`session::FILE_VAR`, `POS_VAR`), to save in the
    /// session.
    edit_file: Option<PathBuf>,
    edit_pos: Option<(usize, usize)>,
    /// NyX's own editor in the pane reported unsaved changes
    /// (`session::MODIFIED_VAR`), for the dot on a file's tab.
    modified: bool,
    /// Whether the editor in the pane is NyX's own (see `App::own_editor`),
    /// as last looked up; forgotten when the editor mode changes.
    own_editor: Option<Trust>,
    /// The pane shows its file as a preview (see `App::start_preview`).
    preview: Option<Shown>,
    /// The pane shows a web page; its program only waits (`nyx web-pane`).
    web: Option<Web>,
}

/// What a page the person opens is, unless they choose another kind.
const PERSONS: (browsing::Profile, browsing::Engine) = (browsing::Profile::Person, browsing::Engine::WebKit);

/// A web pane's page, and what the app keeps beside it. Its view is in
/// `App::browsers`.
struct Web {
    page: browsing::Page,
    profile: browsing::Profile,
    /// What draws the page, for as long as the pane is there.
    engine: browsing::Engine,
    /// The terminal pane whose `nyx web` commands the page takes.
    owner: Option<u64>,
    zoom: f64,
    /// The address asked for last, for a page that has not begun to load.
    asked: String,
    /// What the view is to do once there is one, in order.
    waiting: Vec<browsing::Effect>,
    /// Opened from the session: loads when it is first shown.
    later: bool,
    /// Counts the changes of what the pane's chrome shows.
    rev: u64,
    /// The prompt in the last frame shown: the one the person answers.
    drawn: Option<u32>,
    /// When the view was last read (see `webpanes::look_every`).
    looked: Instant,
    /// What the pane shows for the person beside the page.
    tools: webtools::Tools,
    /// What the page says or asks with its own dialogs.
    dialogs: webdialogs::Dialogs,
    keeps: Keeps,
    /// WebKit's inspector may look at the page.
    inspectable: bool,
}

/// What is remembered of a web pane's page, in the history and between runs.
#[derive(Default)]
struct Keeps {
    /// The name its history and scroll are saved under (see `webstores`);
    /// empty for a private page, of which nothing is saved.
    state: String,
    /// What was saved last under it, by its hash.
    saved: Option<u64>,
    /// Opened from the session: goes on where it was when it first loads.
    restores: bool,
    /// The first page from the session was visited in an earlier run.
    revisits: bool,
    /// The page last put in the history, and its title there.
    visited: Option<(String, String)>,
    /// What was set for a site on a private page: whether its ads are let
    /// through, and its zoom. It counts for this tab and is not stored.
    ads: HashMap<String, bool>,
    zooms: HashMap<String, f64>,
}

impl Web {
    fn new((profile, engine): (browsing::Profile, browsing::Engine), agent: Option<(u64, String)>, shared: &browsing::Shared) -> Web {
        let (owner, name) = agent.unzip();
        Web {
            page: browsing::Page::new(profile, name, shared).on(engine),
            profile,
            engine,
            owner,
            zoom: 1.0,
            asked: String::new(),
            waiting: Vec::new(),
            later: false,
            rev: 0,
            drawn: None,
            looked: Instant::now(),
            tools: Default::default(),
            dialogs: Default::default(),
            keeps: Keeps {
                state: if profile == browsing::Profile::Private { String::new() } else { webstores::new_key() },
                ..Keeps::default()
            },
            inspectable: false,
        }
    }

    /// The page's address, or the one it is to load.
    fn url(&self) -> &str {
        let url = self.page.view().url;
        if url.is_empty() { &self.asked } else { url }
    }

    fn title(&self) -> String {
        let view = self.page.view();
        webpanes::title(view.title, view.url, &self.asked)
    }

    fn editing(&self) -> bool {
        self.page.view().editing.is_some()
    }

    fn private(&self) -> bool {
        self.profile == browsing::Profile::Private
    }

    /// The page waits for an answer of the person's.
    fn asks(&self) -> bool {
        let view = self.page.view();
        view.prompt.is_some() || view.dialog
    }

    /// The pane has the keys, and not its page: a field of it or a list.
    fn has_keys(&self) -> bool {
        self.editing() || self.tools.has_keys() || self.dialog_keys()
    }

    /// The page's dialog has them: the pane's own fields go first, so one
    /// that comes up takes no letter from what is typed there.
    fn dialog_keys(&self) -> bool {
        !self.editing() && !self.tools.has_keys() && !self.dialogs.is_empty()
    }

    /// Letters typed go to a field of the pane.
    fn takes_text(&self) -> bool {
        self.editing() || self.tools.takes_text() || (self.dialog_keys() && self.dialogs.takes_text())
    }

    /// The field they go to.
    fn field_mut(&mut self) -> Option<&mut tabs::Rename> {
        if self.editing() {
            self.page.edit_field()
        } else if self.dialog_keys() {
            self.dialogs.field_mut()
        } else {
            self.tools.field_mut()
        }
    }

    /// What is drawn says what the fields hold.
    fn refresh(&mut self) {
        self.tools.refresh();
        self.dialogs.refresh();
    }

    /// Whether the ads of `host` are let through on this page.
    fn ads_off(&self, sites: &sitesettings::Sites, host: &str) -> bool {
        self.keeps.ads.get(host).copied().unwrap_or_else(|| sites.ads_off(host))
    }

    /// How far the pages of `host` are zoomed here.
    fn zoom_of(&self, sites: &sitesettings::Sites, host: &str) -> f64 {
        self.keeps.zooms.get(host).copied().unwrap_or_else(|| sites.zoom(host))
    }

    /// What the chrome shows beside the page. `bigger`: whether the pane
    /// fills its tab, `None` when it is alone there; `downloads`: those shown
    /// here (see `downloads_band`).
    fn extras<'a>(
        &'a self,
        stores: &webstores::WebStores,
        block_ads: bool,
        bigger: Option<bool>,
        downloads: Option<&'a ui::webextras::Downloads>,
    ) -> ui::webpane::Extras<'a> {
        let host = browsing::host(self.url());
        let suggestions = Some(&self.tools.suggest.shown).filter(|s| self.editing() && !s.rows.is_empty());
        ui::webpane::Extras {
            suggestions,
            find: self.tools.find.as_ref().map(|f| &f.shown),
            find_keys: self.tools.has_keys() && !self.editing(),
            dialog: self.dialogs.shown(),
            dialog_keys: self.dialog_keys(),
            downloads,
            list: self.tools.list.as_ref().map(|l| &l.shown),
            star: host.as_ref().map(|_| stores.bookmarks.has(self.url())),
            shield: host.filter(|_| block_ads).map(|host| !self.ads_off(&stores.sites, &host)),
            bigger,
        }
    }
}

/// The downloads, if web pane `id` is the one of its tab `tab` to show them:
/// the focused one, else the first. They are no pane's own.
fn downloads_band<'a>(downloads: &'a webdownloads::Tray, panes: &HashMap<u64, Pane>, tab: &Tab, id: u64) -> Option<&'a ui::webextras::Downloads> {
    let ids = tab.showing();
    let web = |id: &u64| panes.get(id).is_some_and(|p| p.web.is_some());
    let shows = Some(tab.focus).filter(web).or_else(|| ids.into_iter().find(web));
    downloads.band().filter(|_| shows == Some(id))
}

/// A pane's file shown as a preview.
struct Shown {
    kind: preview::Kind,
    /// The file, as NyX opened it (`Pane::path`), never as a program in
    /// the pane named it.
    path: PathBuf,
    /// The render asked for last; a page made for an older one is dropped.
    render: u64,
    /// The file as it was when it was last rendered.
    stamp: Option<previewing::Stamp>,
    /// The last page made, to load into a view made again.
    page: Option<String>,
    zoom: f64,
    /// The page being made, and whether to make it again once it is.
    renders: previewing::Renders,
}

impl Pane {
    /// The kind of tab this pane makes when it is the tab's first (see
    /// `groups::kind`).
    fn kind(&self) -> groups::Kind {
        if self.web.is_some() {
            groups::Kind::Web
        } else if groups::opens_file(self.editor) {
            groups::Kind::File
        } else {
            groups::Kind::Session
        }
    }

    /// What the pane's file is, when NyX opened the pane on a file it can
    /// preview: in its editor, or `nyx view` on an image.
    fn previewable(&self) -> Option<(preview::Kind, &Path)> {
        let path = self.path.as_deref().filter(|_| self.editor.is_some() && !self.ended)?;
        Some((preview::Kind::of(path)?, path))
    }

    /// The file this pane's editor has open: what NyX's own editor reported
    /// (`nyx edit` typed at a prompt, or a restored editor), else the file
    /// NyX started an editor on. `None` when no editor runs in it.
    fn editor_file(&self) -> Option<&Path> {
        editor_file(!self.ended && self.editing, !self.ended && self.editor.is_some(), self.edit_file.as_deref(), self.path.as_deref())
    }
}

/// The file open in a pane's editor: `reported` by NyX's own editor while
/// it runs (`editing`), else `path`, the file NyX started an `editor` on.
fn editor_file<'a>(editing: bool, editor: bool, reported: Option<&'a Path>, path: Option<&'a Path>) -> Option<&'a Path> {
    if !(editing || editor) {
        return None;
    }
    reported.filter(|_| editing).or(path)
}

/// ⌘ actions that edit text, which do nothing while the sidebar has the
/// keys rather than reach the pane behind it.
fn sidebar_ignores(action: Action) -> bool {
    matches!(action, Action::Paste | Action::SelectAll | Action::Copy)
}

/// Whether `a` and `b` name the same file: the same path, or, on disk,
/// the same file (device and inode) through a symlink, a different case or
/// Unicode spelling the volume ignores, or another hard link.
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    if a == b {
        return true;
    }
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

/// Smallest a window gets, in points: room for the title bar's buttons
/// and a few lines.
const MIN_WINDOW: (f64, f64) = (360.0, 240.0);

/// A program that ends sooner than this after starting keeps its pane open,
/// so that a broken `shell` setting shows its error instead of the window
/// (and, with one window, the app) vanishing.
const EARLY_EXIT: Duration = Duration::from_secs(1);

/// What a pane whose program ended early shows.
fn exit_notice(status: Option<std::process::ExitStatus>) -> String {
    use std::os::unix::process::ExitStatusExt;
    match status {
        Some(s) if s.code().is_some() => format!("[process exited: code {}]", s.code().unwrap_or(0)),
        Some(s) if s.signal().is_some() => format!("[process exited: signal {}]", s.signal().unwrap_or(0)),
        _ => "[process exited]".into(),
    }
}

/// Pixel offset of `p` from `origin` for the pixel reports of mode 1016,
/// kept inside a grid of `cells` cells of `cell` pixels: the size the PTY
/// reports. The pane rect can be up to a cell wider, as the grid is floored.
fn report_pixel(p: f32, origin: f32, cells: usize, cell: u16) -> usize {
    let last = (cells * usize::from(cell)).saturating_sub(1);
    ((p - origin).max(0.0) as usize).min(last)
}

/// Shows `text` at the end of the pane, marks it ended and hides the
/// cursor; any key closes it from then on.
fn end_pane(pane: &mut Pane, text: &str) {
    pane.ended = true;
    let text = format!("\r\n\x1b[0;1m{text}\x1b[0m\r\n[press any key to close this pane]\x1b[?25l");
    pane.term.lock().term.advance(text.replace('\n', "\r\n").replace("\r\r", "\r").as_bytes());
}

/// The editor the pane knew of is not there any more (the editor mode
/// went on or off, or a command started or finished): drop what it said,
/// and whether it was NyX's own.
fn forget_editor(pane: &mut Pane) {
    pane.asking = false;
    pane.edit_file = None;
    pane.edit_pos = None;
    pane.modified = false;
    pane.own_editor = None;
}

/// This program's executable, resolved, to tell `nyx edit` run in a pane.
/// Looked up again while it cannot be resolved.
fn own_exe() -> Option<&'static Path> {
    static EXE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    if let Some(exe) = EXE.get() {
        return Some(exe);
    }
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    Some(EXE.get_or_init(|| exe))
}

/// How long an answer of `App::own_editor` holds while the foreground
/// process group stays the same.
const TRUST_FOR: Duration = Duration::from_secs(1);

/// An answer of `App::own_editor`: whether NyX's own executable was in
/// front, in which foreground group, and when it was looked up.
#[derive(Clone, Copy, Debug)]
struct Trust {
    own: bool,
    pgrp: Option<u32>,
    at: Instant,
}

/// Whether one of the foreground group's `members` (as
/// `Pty::foreground_members` gives them) runs the executable `own`: the
/// group's leader or not, so `nyx edit` run by git (`$GIT_EDITOR`), a
/// wrapper script, a subshell, `caffeinate` or `sudo` counts. Under `sudo`
/// it runs as root, but it is still this program reporting about the file
/// it edits.
fn runs_own_exe(members: &[(u32, Option<PathBuf>)], own: &Path) -> bool {
    members.iter().filter_map(|(_, exe)| exe.as_deref()).any(|exe| exe == own || exe.canonicalize().is_ok_and(|e| e == own))
}

/// The problems in the config file, as shown in the first pane.
fn config_notice(warnings: &[String]) -> String {
    let mut text = String::from("\x1b[33mnyx: some settings in ~/.config/nyx/config.toml were skipped:\r\n");
    for warning in warnings {
        // The warnings escape what they quote from the file; anything left
        // that a terminal would act on is dropped.
        let warning: String = warning.chars().filter(|c| !c.is_control()).collect();
        text.push_str(&format!("  - {warning}\r\n"));
    }
    text.push_str("\x1b[0m\r\n");
    text
}

impl Pane {
    fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let _ = self.pty.write(bytes);
    }

    fn mode(&self) -> TermMode {
        self.term.lock().term.mode()
    }

    /// Resize the PTY, only if the grid or the cell's pixel size really
    /// changes. A pixel-only change (moving to a display of another scale)
    /// still goes to the PTY, so TIOCGWINSZ reports the new pixel size.
    ///
    /// The terminal's grid follows from the PTY consumer
    /// (`PaneTerm::resize`), after the output already read has been parsed:
    /// the program wrote that for the old size. Resizing the grid here at
    /// once would parse it at the new size, and a full-screen redraw caught
    /// that way (easy with a few quick font size changes) lands scattered
    /// over the screen and stays so in the scrollback.
    fn resize(&mut self, grid: (usize, usize), metrics: CellMetrics) {
        let cell_px = (metrics.cell_w as u16, metrics.cell_h as u16);
        self.term.lock().set_cell_size(cell_px.0, cell_px.1);
        if grid == self.grid && cell_px == self.cell_px {
            return;
        }
        self.grid = grid;
        self.cell_px = cell_px;
        self.pty.resize(window_size(grid, metrics));
    }

    /// Resize even when the grid looks unchanged: the PTY may still have a
    /// provisional size from before the window existed.
    fn force_resize(&mut self, grid: (usize, usize), metrics: CellMetrics) {
        self.grid = (0, 0);
        self.resize(grid, metrics);
    }

    /// Cell under window position (x, y): (column, row, side), clamped to the grid.
    fn mouse_cell(&self, m: CellMetrics, x: f32, y: f32) -> (usize, usize, Side) {
        let cx = ((x - self.rect.x) / m.cell_w).max(0.0);
        let cy = ((y - self.rect.y) / m.cell_h).max(0.0);
        let (cols, lines) = self.grid;
        let col = cx as usize;
        let side = if col >= cols || cx.fract() >= 0.5 {
            Side::Right
        } else {
            Side::Left
        };
        (col.min(cols - 1), (cy as usize).min(lines - 1), side)
    }

    /// Grid point of a visible cell. The terminal may still have its old size
    /// for a moment after a resize, so the cell is clamped to it.
    fn grid_point(&self, col: usize, row: usize) -> Point {
        let guard = self.term.lock();
        let term = &guard.term;
        let col = col.min(term.cols().saturating_sub(1));
        let row = row.min(term.lines().saturating_sub(1));
        Point::new(row as i32 - term.display_offset() as i32, col)
    }

    /// Report a mouse event at `cell`; `pos` is the pointer in window
    /// pixels, for the pixel reports of mode 1016.
    fn report(&self, button: u8, pressed: bool, cell: (usize, usize), pos: (f32, f32), mods: ModifiersState) {
        self.report_n(button, pressed, 1, cell, pos, mods);
    }

    /// The same report `count` times, in one write: the program reads the
    /// wheel reports of one event together and draws once for them.
    fn report_n(&self, button: u8, pressed: bool, count: usize, cell: (usize, usize), pos: (f32, f32), mods: ModifiersState) {
        let mode = self.mode();
        let pixel = (
            report_pixel(pos.0, self.rect.x, self.grid.0, self.cell_px.0),
            report_pixel(pos.1, self.rect.y, self.grid.1, self.cell_px.1),
        );
        if let Some(bytes) = input::mouse_reports(button, pressed, count, cell, pixel, mods, mode) {
            self.write(bytes);
        }
    }

    fn focus_report(&self, focused: bool) {
        if self.mode().contains(TermMode::FOCUS_IN_OUT) {
            self.write(if focused {
                &b"\x1b[I"[..]
            } else {
                &b"\x1b[O"[..]
            });
        }
    }
}

struct Tab {
    /// Unique in the app, to know the tab again after tabs move.
    id: u64,
    tree: Tree,
    focus: u64,
    /// The name it was given; `None` names it after its focused pane.
    name: Option<String>,
    /// The tab is being renamed (only ever the active tab).
    rename: Option<tabs::Rename>,
    /// The web pane that fills the tab, over its other panes, for as long as
    /// it has the focus (see `webpanes::fills`).
    bigger: Option<u64>,
    /// The web panes the person put out of sight, for as long as another
    /// pane has the focus (see `webpanes::out_of_sight`). Their pages go on
    /// running, and their places in `tree` stay theirs.
    hidden: Vec<u64>,
}

impl Tab {
    fn new(tree: Tree, focus: u64) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Tab {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            tree,
            focus,
            name: None,
            rename: None,
            bigger: None,
            hidden: Vec::new(),
        }
    }

    /// The pane that fills the tab now.
    fn filled(&self) -> Option<u64> {
        self.bigger.filter(|_| webpanes::fills(self.bigger, self.focus, &self.tree.ids()))
    }

    /// Whether pane `id` fills the tab; `None` when there is no other.
    fn bigger(&self, id: u64) -> Option<bool> {
        (self.tree.len() > 1).then(|| self.filled() == Some(id))
    }

    /// The web panes that are out of sight now.
    fn hidden(&self) -> Vec<u64> {
        webpanes::out_of_sight(&self.hidden, self.focus, &self.tree.ids())
    }

    /// The panes that show.
    fn showing(&self) -> Vec<u64> {
        if let Some(id) = self.filled() {
            return vec![id];
        }
        let hidden = self.hidden();
        self.tree.ids().into_iter().filter(|id| !hidden.contains(id)).collect()
    }

    /// The panes that show, and where, in `content`.
    fn layout(&self, content: Rect) -> Vec<(u64, Rect)> {
        match self.filled() {
            Some(id) => vec![(id, content)],
            None => self.tree.layout_without(content, PANE_GAP, &self.hidden()),
        }
    }
}

enum Drag {
    Fill,
    Blur,
    /// A split's divider, in the tab at index `tab`, which showed the panes
    /// `panes` when the drag began; the drag ends when that no longer holds.
    Divider {
        tab: usize,
        panes: Vec<u64>,
        divider: Divider,
    },
    /// The sidebar's right edge.
    Sidebar,
}

/// Everything the chrome layout depends on. The layout is rebuilt only when
/// this changes.
#[derive(PartialEq)]
struct ChromeKey {
    width: f32,
    height: f32,
    scale: f32,
    focused: bool,
    tabs: Vec<ui::TabInfo>,
    status: StatusKey,
    panes: Vec<(Rect, bool, Option<bool>, Option<WebKey>)>,
    /// The finder: what its list shows (`Finder::rev`), selected, scroll.
    finder: Option<(u64, usize, usize)>,
    /// The history palette: the same.
    history: Option<(u64, usize, usize)>,
    glass: Option<(f32, f32)>,
    watermark: bool,
    /// Search field: the searched pane's area, the displayed query, the count.
    find: Option<(Rect, String, String)>,
    sidebar: Option<ui::SidebarView>,
    /// The Git panel, while it shows (`git_key`): its view is built only
    /// when the layout is.
    git: Option<GitKey>,
    hover: Hit,
    tab_scroll: usize,
    reveal_active: bool,
    recent: [Option<usize>; groups::Kind::COUNT],
    /// The chip of the web pages (`commands::Now::web_chip`).
    web: Option<bool>,
    popup: Option<popup::Popup>,
    /// The tip shown: its button, the name and the keys.
    tip: Option<(Hit, String, &'static str)>,
    /// The native views it keeps off: they would hide it.
    tip_clear: Vec<Rect>,
}

/// What a web pane's chrome depends on: the pane, its changes (`Web::rev`),
/// whether it has the focus, and whether it has the keys too.
type WebKey = (u64, u64, bool, bool);

/// When to draw again a frame that was not shown, the `missed`th in a row:
/// 8 ms after the first, then backing off to a second. Said to be out of
/// sight, every second, for the first `OCCLUDED_TRIES` misses: macOS can
/// say a window at the back is occluded while it is still in view (or
/// captured), and its `Occluded(false)` may never come, so an answer or a
/// timer that asked for a frame would otherwise show only at the next
/// input. After that it waits for the next request.
fn retry_at(missed: u32, occluded: bool, now: Instant) -> Option<Instant> {
    if missed == 0 || (occluded && missed > OCCLUDED_TRIES) {
        return None;
    }
    if occluded {
        return Some(now + Duration::from_millis(1000));
    }
    let ms = 8u64 << missed.min(8).saturating_sub(1);
    Some(now + Duration::from_millis(ms.min(1000)))
}

/// Frames tried again, a second apart, for a window said to be occluded.
const OCCLUDED_TRIES: u32 = 16;

/// What the Git panel's view depends on beyond the window's size: its
/// changes (`gitpanel::Watched::rev`), and the minute, as the ages it shows
/// ("3 minutes ago") are of the time it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GitKey {
    rev: u64,
    minute: u64,
}

/// The Git panel's part of the chrome's key: none while it is hidden. No
/// view is built for it.
fn git_key(git: &gitpanel::Watched, now: SystemTime) -> Option<GitKey> {
    let minute = now.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 60);
    git.open.then(|| GitKey { rev: git.rev(), minute })
}

#[derive(PartialEq)]
struct StatusKey {
    branch: Option<String>,
    changed: usize,
    process: Option<String>,
    command: Option<(String, bool)>,
    says: Option<String>,
    segments: Vec<String>,
    cols: usize,
    lines: usize,
    pane_count: usize,
    glass: Option<(f32, f32)>,
    frame_ms: f32,
}

struct Win {
    // Declared before `window` so the GPU surface is dropped first.
    surface: Surface,
    window: Arc<Window>,
    size: PhysicalSize<u32>,
    metrics: CellMetrics,
    /// Sessions first, then files, then web pages (see `groups`).
    tabs: Vec<Tab>,
    active: usize,
    /// The tab of each group that was active last.
    recent: groups::Recent,
    /// Per group (by `Kind::index`), the first of its tabs shown when they
    /// do not all fit, counted in the group.
    tab_scroll: [usize; groups::Kind::COUNT],
    /// Bring the active tab into view at the next layout: set when the
    /// active tab, the size or a rename changes, cleared by scrolling.
    reveal_active: bool,
    /// Trackpad scrolling over the tabs not yet worth a whole tab, in pixels.
    tab_scroll_px: f64,
    /// Outer rects of the active tab's panes.
    rects: Vec<(u64, Rect)>,
    chrome: Option<(ChromeKey, Layout)>,
    title: String,
    mods: ModifiersState,
    cursor: PhysicalPosition<f64>,
    /// The mouse is over the window, so `cursor` is current.
    cursor_in: bool,
    focused: bool,
    hover: Hit,
    icon: CursorIcon,
    finder: Option<finder::Finder>,
    /// The command history palette (⌘⇧H); open only while the finder is not.
    history: Option<history::History>,
    glass_open: bool,
    /// The open search field (⌘F) and its matches. Keys go to it while it
    /// is open and the finder is not.
    find: Option<find::FindState>,
    /// The file tree on the left (⌘B).
    sidebar: sidebar::Sidebar,
    /// The open menu of the title bar, or of a page's address row.
    popup: Option<popup::Popup>,
    /// The tip of the button the pointer rests on.
    tips: tips::Tips,
    /// The Git panel on the right (⇧⌘G), with a count of its changes.
    git: gitpanel::Watched,
    drag: Option<Drag>,
    /// Pane that got the presses of the buttons held: it keeps receiving
    /// motion and their releases even when the mouse leaves it.
    captured: Capture,
    /// The frame from the last time the window was not fullscreen: what
    /// the session saves while it is, so it reopens as an ordinary window.
    windowed_frame: Option<Frame>,
    last_title_click: Option<Instant>,
    /// When and which tab was last clicked: a second click renames it.
    last_tab_click: Option<(Instant, usize)>,
    /// Frame CPU time, smoothed; `frame_shown` is what the status bar shows,
    /// updated at most twice a second so it can be read (and so the chrome
    /// is not rebuilt for it every frame).
    frame_ms: f32,
    frame_shown: f32,
    frame_shown_at: Instant,
    /// A pane is holding its last frame for a synchronized update; redraw
    /// when it times out, if its end has not caused a redraw by then.
    sync_redraw: Option<Instant>,
    /// Frames in a row the surface gave no drawable for (it timed out or
    /// was out of date): the frame is drawn again a little later, as
    /// nothing else may ask for it (an answer of the Git panel that came
    /// while the window was in the back would show only at the next event).
    missed: u32,
    /// When the window last got the focus (or opened). The front window is
    /// the one focused most recently, and the session keeps windows in
    /// that order, so they reopen stacked as they were.
    focused_at: Instant,
    /// The window is out of sight (another covers it, minimized).
    occluded: bool,
}

impl Win {
    /// Orders windows from back to front: the focused one, else the one
    /// focused last, is in front.
    fn recency(&self) -> (bool, Instant) {
        (self.focused, self.focused_at)
    }

    /// Remember the window's frame, unless it is fullscreen now.
    fn note_windowed_frame(&mut self) {
        if self.window.fullscreen().is_none()
            && let Some(frame) = window_frame(&self.window)
        {
            self.windowed_frame = Some(frame);
        }
    }

    /// The frame the session saves for this window.
    fn saved_frame(&self) -> Option<Frame> {
        frame_to_save(
            window_frame(&self.window),
            self.window.fullscreen().is_some(),
            self.windowed_frame,
        )
    }

    fn scale(&self) -> f32 {
        self.window.scale_factor() as f32
    }

    /// The area the panes share: beside the sidebar and the docked Git
    /// panel, between the bars.
    fn content(&self) -> Rect {
        let mut content = ui::content_rect(
            self.size.width as f32,
            self.size.height as f32,
            self.scale(),
        );
        content.w = (content.w - self.git_px()).max(0.0);
        ui::panes_rect(content, self.sidebar_px())
    }

    /// Width the sidebar takes, in pixels; 0 when it is not shown. It
    /// shares with the panes what the Git panel leaves.
    fn sidebar_px(&self) -> f32 {
        let s = self.scale();
        let room = (self.size.width as f32 - self.git_px()) / s;
        (sidebar::shown_width(self.sidebar.open, self.sidebar.width, room) * s).round()
    }

    /// Width the Git panel takes from the panes, in pixels: 0 when it is
    /// hidden or lies over them.
    fn git_px(&self) -> f32 {
        let s = self.scale();
        (gitpanel::docked(self.git.open, self.size.width as f32 / s) * s).round()
    }

    /// The Git panel is shown and has the keys.
    fn git_keys(&self) -> bool {
        self.git.keys()
    }

    /// The sidebar is shown and has the keys.
    fn sidebar_keys(&self) -> bool {
        self.sidebar.focused && self.sidebar_px() > 0.0
    }

    /// Whether an input method may compose what is typed in this window,
    /// `preview` telling whether the focused pane shows a preview (or a web
    /// page whose address is not being edited). Not
    /// while chrome that takes letters as keys has them with no text field
    /// open in it (the Git panel's lists, the sidebar's tree and menu, a
    /// preview): an input method such as Vietnamese Telex would hold those
    /// letters back as composing text, so they would act late, or be
    /// typed into the shell once the pane has the keys again. The order is
    /// the one `App::key` hands keys out in.
    fn ime_wanted(&self, preview: bool) -> bool {
        if self.tabs.iter().any(|t| t.rename.is_some()) {
            return true;
        }
        if self.menu_open() {
            return false;
        }
        if self.sidebar.edit.is_some() || self.finder.is_some() || self.history.is_some() {
            return true;
        }
        if self.git_keys() {
            return self.git.editing();
        }
        if self.sidebar_keys() {
            return false;
        }
        self.find.is_some() || !preview
    }

    /// What of NyX gets a key, `escape` or another, in the order of
    /// `App::key`.
    fn taker(&self, escape: bool) -> held::Taker {
        use held::Taker;
        if self.tabs.iter().any(|t| t.rename.is_some()) {
            Taker::Rename
        } else if self.popup.is_some() {
            Taker::Popup
        } else if self.sidebar.menu.is_some() {
            Taker::SidebarMenu
        } else if self.sidebar.edit.is_some() {
            Taker::SidebarField
        } else if self.finder.is_some() {
            Taker::Finder
        } else if self.history.is_some() {
            Taker::History
        } else if self.glass_open && escape {
            Taker::Glass
        } else if self.git_keys() {
            Taker::Git
        } else if self.sidebar_keys() {
            Taker::Tree
        } else if self.find.as_ref().is_some_and(|find| self.tabs.get(self.active).is_some_and(|t| t.focus == find.pane)) {
            Taker::Find
        } else {
            Taker::Below
        }
    }

    /// A menu is open: the sidebar's, or one of the title bar or a page's
    /// address row.
    fn menu_open(&self) -> bool {
        self.sidebar.menu.is_some() || self.popup.is_some()
    }

    /// The pointer is over `hit`: its tip shows once it rests there.
    fn tip_over(&mut self, hit: Hit) {
        if self.tips.over(Some(hit).filter(|&hit| commands::has_tip(hit)), Instant::now()) {
            self.window.request_redraw();
        }
    }

    /// The tip goes until the pointer comes to a button again.
    fn drop_tip(&mut self) {
        if self.tips.put_away() {
            self.window.request_redraw();
        }
    }

    /// Whether something of NyX other than the focused pane has the keys,
    /// or hides its page: a field, a list or an overlay.
    fn busy(&self) -> bool {
        self.keys_elsewhere() || self.glass_open
    }

    /// Whether what is typed goes to something of NyX other than the focused
    /// pane. The glass controls take only Esc.
    fn keys_elsewhere(&self) -> bool {
        self.tabs.iter().any(|t| t.rename.is_some())
            || self.menu_open()
            || self.sidebar.edit.is_some()
            || self.finder.is_some()
            || self.history.is_some()
            || self.find.is_some()
            || self.git_keys()
            || self.sidebar_keys()
    }

    /// Whether something NyX draws lies over the panes, or the window is
    /// out of sight: a web view would hide it, so none shows.
    fn panes_covered(&self) -> bool {
        self.all_covered() || (self.git.open && self.git.mode() == ui::git::Mode::Overlay)
    }

    /// The same, but for the Git panel over the panes' right side only.
    fn all_covered(&self) -> bool {
        let over = self.finder.is_some() || self.history.is_some() || self.menu_open();
        let git = self.git.open && self.git.mode() == ui::git::Mode::Full;
        !previewing::shown(true, over || git, self.glass_open, self.occluded)
    }

    /// Where the Git panel lies over the panes, when it does.
    fn git_over(&self) -> Option<Rect> {
        let (_, layout) = self.chrome.as_ref().filter(|_| self.git.open && self.git.mode() == ui::git::Mode::Overlay)?;
        layout.hits.iter().find(|(_, hit)| *hit == Hit::Git).map(|(rect, _)| *rect)
    }

    fn pos(&self) -> (f32, f32) {
        (self.cursor.x as f32, self.cursor.y as f32)
    }

    fn hit(&self, x: f32, y: f32) -> Hit {
        self.chrome
            .as_ref()
            .map_or(Hit::None, |(_, layout)| layout.hit(x, y))
    }

    /// Put the hover on what the chrome as laid out last has under the
    /// pointer (nothing while it is outside the window, or dragging);
    /// a redraw is asked for when it changed. The chrome moves under a
    /// still mouse (a tab closed, the list scrolled, the panel laid out
    /// anew), and a drag ends where the hover was not followed.
    fn refresh_hover(&mut self) {
        let hit = if self.cursor_in && self.drag.is_none() {
            let (x, y) = self.pos();
            self.hit(x, y)
        } else if self.cursor_in {
            self.hover
        } else {
            Hit::None
        };
        if hit != self.hover {
            self.hover = hit;
            self.tip_over(hit);
            self.window.request_redraw();
            // The panel's link moved from under the pointer: the hand goes
            // with it (while ⌘ is held a pane's link has it, which
            // `update_link_hover` keeps).
            if self.icon == CursorIcon::Pointer && !matches!(hit, Hit::GitLink(_)) && !self.mods.super_key() {
                let (x, y) = self.pos();
                let text = self.cursor_in && hit == Hit::None && self.pane_at(x, y).is_some() && self.divider_at(x, y).is_none();
                set_icon(self, if text { CursorIcon::Text } else { CursorIcon::Default });
            }
        }
    }

    fn pane_at(&self, x: f32, y: f32) -> Option<u64> {
        self.rects
            .iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(id, _)| *id)
    }

    fn divider_at(&self, x: f32, y: f32) -> Option<Divider> {
        let tab = self.tabs.get(self.active).filter(|t| t.filled().is_none())?;
        let grab = 3.0 * self.scale();
        tab.tree
            .dividers(self.content(), PANE_GAP, &tab.hidden())
            .into_iter()
            .find(|d| {
                let r = d.rect;
                Rect::new(r.x - grab, r.y - grab, r.w + 2.0 * grab, r.h + 2.0 * grab).contains(x, y)
            })
    }
}

struct App {
    config: Config,
    theme: Theme,
    glass: Glass,
    /// Glass settings as last read from or written to the config file.
    saved_glass: Glass,
    gpu: Option<Gpu>,
    font_size: f32,
    windows: HashMap<WindowId, Win>,
    panes: HashMap<u64, Pane>,
    next_pane: u64,
    clipboard: Option<arboard::Clipboard>,
    proxy: EventLoopProxy<UserEvent>,
    git: mpsc::Sender<GitRequest>,
    /// Glass values show in the status bar for a moment after a change.
    glass_flash: status::Flash,
    /// What the status bar says for a moment.
    says: (String, status::Flash),
    /// What took the key that is down, in any window.
    held: held::Held,
    /// Startup work begun before the event loop.
    early: Option<startup::Early>,
    /// The first shell, started before the first window; it joins that window.
    prespawned: Option<Pane>,
    /// The directory `prespawned` was started in (`None`: the default one).
    prespawned_cwd: Option<PathBuf>,
    /// Saved session to reopen when the app starts.
    restore: Option<Session>,
    /// When the session is due to be saved, after a change.
    session_due: Option<Instant>,
    /// The session as last written, to skip writing it unchanged.
    session_text: Option<String>,
    /// Requests from the command line that wait for the GPU.
    pending_open: Vec<instance::Open>,
    /// Makes this the one running NyX and takes `nyx DIR` requests; the
    /// socket goes when the app does. The server comes first: tuple fields
    /// drop in order, so its socket file is removed while the lock is still
    /// held, and a NyX started meanwhile cannot bind a socket this one then
    /// deletes.
    _instance: Option<(Option<instance::Server>, instance::Lock)>,
    /// What shells are told about reaching this app.
    reach: startup::Reach,
    /// The finder's last full listing, for opening it again on the same
    /// directory at once.
    finder_cache: Option<(PathBuf, Arc<finder::Index>, bool)>,
    /// Files opened from the finder, loaded when it first opens.
    recent: Option<recent::Recent>,
    /// A close waiting for editors to answer (see `closing`), and when it
    /// is due to be looked at again.
    closing: Option<closing::Closing<CloseTarget>>,
    closing_due: Option<Instant>,
    /// The session from the start of a quit under way (see `closing`).
    quit_session: closing::QuitSession<Session>,
    /// Which file paths under the pointer exist (see `paths`).
    paths: paths::Prober,
    /// A ⌘-click on a path whose lookup had not answered yet.
    link_wait: Option<LinkWait>,
    /// The web views of the panes that show previews, made when first
    /// shown (see `previewing::MAX_VIEWS`).
    views: HashMap<u64, View>,
    /// When the shown previews' files were last looked at.
    preview_looked: Option<Instant>,
    /// Counts renders, so a page made for an older one is dropped.
    renders: u64,
    /// The views of the web panes. Never let go before their panes: they
    /// hold live pages.
    browsers: HashMap<u64, webview::view::View>,
    /// What all pages are given.
    browsing: browsing::Shared,
    /// The commands of `nyx web` and the replies to them.
    tickets: webpanes::Tickets,
    /// What is remembered of web pages between runs.
    stores: webstores::WebStores,
    /// The downloads of all pages.
    downloads: webdownloads::Tray,
    /// The rules that block ads were asked for: once, with the first page.
    ads_asked: bool,
}

/// A preview's web view.
struct View {
    web: webview::WebView,
    window: WindowId,
    /// When it was last on screen.
    shown_at: Instant,
    /// A page has been loaded into it.
    loaded: bool,
}

/// What a close that waits for editors closes in the end.
#[derive(Debug, PartialEq)]
enum CloseTarget {
    Pane(u64),
    /// A tab, known by the panes it had (its index may change meanwhile).
    Tab(WindowId, Vec<u64>),
    Window(WindowId),
    App,
}

impl CloseTarget {
    /// Whether `other` asks for the same close: the same pane, window or
    /// app, or the same tab, known by any of its panes (the lists change as
    /// panes close and open while the close waits).
    fn same_close(&self, other: &CloseTarget) -> bool {
        match (self, other) {
            (CloseTarget::Tab(a, x), CloseTarget::Tab(b, y)) => a == b && x.iter().any(|id| y.contains(id)),
            _ => self == other,
        }
    }
}

/// Opening windows, tabs and panes, and closing them.
impl App {
    fn open_window(&mut self, event_loop: &ActiveEventLoop, cwd: Option<PathBuf>) {
        if let Err(err) = self.try_open_window(event_loop, cwd) {
            eprintln!("nyx: cannot open window: {err}");
        }
        if self.windows.is_empty() {
            event_loop.exit();
        }
    }

    fn try_open_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        cwd: Option<PathBuf>,
    ) -> Result<(), Box<dyn Error>> {
        let Some(id) = self.create_window(event_loop, None)? else {
            return Ok(());
        };
        if let Err(err) = self.add_tab(id, cwd) {
            self.windows.remove(&id);
            return Err(err);
        }
        self.show_window(id);
        Ok(())
    }

    /// Open what `nyx DIR` asked for, and bring it to the front: a tab in
    /// the front window, or a new window when asked or when there is none.
    fn open_request(&mut self, event_loop: &ActiveEventLoop, open: instance::Open) {
        if open.preview
            && let Some(file) = open.dir.clone()
        {
            return self.open_preview(event_loop, &file);
        }
        let front = self
            .windows
            .iter()
            .max_by_key(|(_, w)| w.recency())
            .map(|(&id, _)| id);
        let wid = match front {
            Some(wid) if open.tab => match self.add_tab(wid, open.dir) {
                Ok(()) => Some(wid),
                Err(err) => {
                    eprintln!("nyx: cannot open tab: {err}");
                    None
                }
            },
            _ => {
                let before: Vec<WindowId> = self.windows.keys().copied().collect();
                self.open_window(event_loop, open.dir);
                self.windows.keys().copied().find(|id| !before.contains(id))
            }
        };
        if let Some(win) = wid.and_then(|id| self.windows.get(&id)) {
            win.window.focus_window();
        }
        self.mark_session();
    }

    /// `nyx preview FILE`: the file in a new tab of the front window, as a
    /// preview. With no window open, one opens in the file's directory
    /// first.
    fn open_preview(&mut self, event_loop: &ActiveEventLoop, file: &Path) {
        let root = file.parent().map(Path::to_path_buf);
        if self.front_window().is_none() {
            self.open_window(event_loop, root.clone());
        }
        let Some(wid) = self.front_window() else {
            return;
        };
        if !self.select_open_file(wid, file) {
            let Some(text) = file.to_str() else {
                return;
            };
            if let Err(err) = self.open_file(wid, root, text, None, true) {
                eprintln!("nyx: cannot open {}: {err}", file.display());
            }
        }
        // Open in its source already: shown as a preview.
        if let Some(id) = self.focused_pane(wid)
            && self.panes.get(&id).and_then(Pane::editor_file).is_some_and(|f| same_file(f, file))
        {
            self.start_preview(id);
        }
        if let Some(win) = self.windows.get(&wid) {
            win.window.focus_window();
        }
        self.mark_session();
    }

    /// A hidden window without tabs. `place` is a restored position (if
    /// any) and size in points; otherwise the window fits the configured
    /// grid. `None` before the GPU is ready.
    fn create_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        place: Option<Placement>,
    ) -> Result<Option<WindowId>, Box<dyn Error>> {
        let Some(gpu) = self.gpu.as_mut() else {
            return Ok(None);
        };
        let cfg = &self.config;
        // Size the window in points for the configured grid: cell size at
        // scale 1, plus the chrome around the content area of a probe size.
        let points = CellMetrics::new(gpu, &cfg.font_family, self.font_size, 1.0);
        // The Git panel lays text out by columns of its mono font.
        let mono = {
            use scene::Measure as _;
            gpu.text_width("0000000000", scene::Font::Mono, 100.0) / 1000.0
        };
        // And its interface font by running text, so bodies wrap at their
        // real width.
        let ui_advance = {
            use scene::Measure as _;
            let sample = "The quick brown fox jumps over the lazy dog, then reads CHANGELOG.md (v2.4).";
            gpu.text_width(sample, scene::Font::Ui, 100.0) / (sample.chars().count() as f32 * 100.0)
        };
        // And each of its ASCII characters, so a line is measured as drawn.
        let ui_advances: Vec<f32> = {
            use scene::Measure as _;
            (0x20u8..=0x7E).map(|b| gpu.text_width(&char::from(b).to_string(), scene::Font::Ui, 100.0) / 100.0).collect()
        };
        let probe = ui::content_rect(1000.0, 1000.0, 1.0);
        let pad = 2.0 * cfg.padding;
        let width = cfg.cols as f32 * points.cell_w + pad + (1000.0 - probe.w);
        let height = cfg.rows as f32 * points.cell_h + pad + (1000.0 - probe.h);
        let size: LogicalSize<f64> = match place {
            Some(Placement { size: (w, h), .. }) => LogicalSize::new(w, h),
            None => LogicalSize::new(width.into(), height.into()),
        };
        let size = LogicalSize::new(size.width.max(MIN_WINDOW.0), size.height.max(MIN_WINDOW.1));
        let mut attrs = Window::default_attributes()
            .with_title(TITLE)
            .with_theme(Some(winit::window::Theme::Dark))
            .with_transparent(true)
            .with_titlebar_transparent(true)
            .with_fullsize_content_view(true)
            .with_title_hidden(true)
            .with_inner_size(size)
            .with_min_inner_size(LogicalSize::new(MIN_WINDOW.0, MIN_WINDOW.1))
            // Shown once its first frame is drawn, so it never appears empty.
            .with_visible(false);
        if cfg.option_as_alt {
            attrs = attrs.with_option_as_alt(OptionAsAlt::Both);
        }
        if let Some(Placement {
            position: Some((x, y)),
            ..
        }) = place
        {
            attrs = attrs.with_position(LogicalPosition::new(x, y));
        }
        startup::mark_once("cell metrics (points) ready");
        let window = Arc::new(event_loop.create_window(attrs)?);
        startup::mark_once("window created");
        window.set_ime_allowed(true);
        set_blur_radius(&window, self.glass.blur);

        let metrics =
            CellMetrics::new(gpu, &cfg.font_family, self.font_size, window.scale_factor());
        startup::mark_once("cell metrics ready");
        // Cells at the real scale are not exactly the points-sized ones
        // scaled up (each is rounded to whole pixels), so the size chosen
        // above can be a few columns off the configured grid: fix it while
        // the window is still hidden.
        let scale = window.scale_factor() as f32;
        let (want_w, want_h) = window_px_for_grid(cfg, metrics, scale);
        let want_w = want_w.max((MIN_WINDOW.0 * scale as f64).ceil() as u32);
        let want_h = want_h.max((MIN_WINDOW.1 * scale as f64).ceil() as u32);
        let current = window.inner_size();
        if place.is_none() && (current.width, current.height) != (want_w, want_h) {
            let _ = window.request_inner_size(PhysicalSize::new(want_w, want_h));
        }
        let size = window.inner_size();
        let mut surface = Surface::new(gpu, window.clone());
        surface.resize(gpu, size.width, size.height);
        startup::mark_once("surface configured");
        let id = window.id();
        self.windows.insert(
            id,
            Win {
                surface,
                window,
                size,
                metrics,
                tabs: Vec::new(),
                active: 0,
                recent: groups::Recent::default(),
                tab_scroll: [0; groups::Kind::COUNT],
                reveal_active: true,
                tab_scroll_px: 0.0,
                rects: Vec::new(),
                chrome: None,
                title: TITLE.into(),
                mods: ModifiersState::empty(),
                cursor: PhysicalPosition::new(0.0, 0.0),
                cursor_in: false,
                focused: true,
                hover: Hit::None,
                icon: CursorIcon::Default,
                finder: None,
                history: None,
                glass_open: false,
                find: None,
                popup: None,
                tips: Default::default(),
                git: {
                    let proxy = self.proxy.clone();
                    let mut git = gitpanel::Panel::new(move || {
                        let _ = proxy.send_event(UserEvent::GitPanel(id));
                    });
                    git.set_mono(mono);
                    git.set_ui_advance(ui_advance);
                    git.set_ui_advances(ui_advances.clone());
                    gitpanel::Watched::new(git)
                },
                sidebar: sidebar::Sidebar::new({
                    let proxy = self.proxy.clone();
                    move || {
                        let _ = proxy.send_event(UserEvent::Sidebar(id));
                    }
                }),
                drag: None,
                captured: Capture::default(),
                windowed_frame: None,
                last_title_click: None,
                last_tab_click: None,
                frame_ms: 0.0,
                frame_shown: 0.0,
                frame_shown_at: Instant::now(),
                sync_redraw: None,
                missed: 0,
                focused_at: Instant::now(),
                occluded: false,
            },
        );
        Ok(Some(id))
    }

    fn show_window(&mut self, id: WindowId) {
        // Draw now rather than at the first redraw event, which would come a
        // display cycle after the window is shown.
        self.draw(id);
        if let Some(win) = self.windows.get(&id) {
            win.window.set_visible(true);
            startup::mark_once("window shown");
        }
    }

    fn add_tab(&mut self, wid: WindowId, cwd: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
        self.add_tab_running(wid, cwd, None)
    }

    /// A tab in `cwd` that runs the editor on `edit` (a path relative to
    /// `cwd`) when given, else the shell. The editor is NyX's own unless
    /// `[finder] editor` names another (see `startup::edit_command`).
    fn add_tab_running(&mut self, wid: WindowId, cwd: Option<PathBuf>, edit: Option<&str>) -> Result<(), Box<dyn Error>> {
        let edit = edit.map(|file| (file, startup::editor(&self.config)));
        self.add_tab_at(wid, cwd, edit, None)
    }

    /// A tab in `root` for the file `file` (relative to `root`, or
    /// absolute), opened from the finder, the sidebar, a ⌘-click or `nyx
    /// preview`: an image shows as a preview (`nyx view` under it); another
    /// file goes to the editor, at its line when given, and shows as a
    /// preview when it can be and `preview` (or `[preview] open`) says so,
    /// unless a line was asked for.
    fn open_file(
        &mut self,
        wid: WindowId,
        root: Option<PathBuf>,
        file: &str,
        at: Option<(usize, Option<usize>)>,
        preview: bool,
    ) -> Result<(), Box<dyn Error>> {
        let kind = preview::Kind::of(Path::new(file));
        let editor = if kind == Some(preview::Kind::Image) { startup::Editor::View } else { startup::editor(&self.config) };
        let show = kind == Some(preview::Kind::Image)
            || kind.is_some() && at.is_none() && (preview || self.config.preview.open == config::PreviewOpen::Preview);
        self.add_tab_at(wid, root, Some((file, editor)), at)?;
        if show && let Some(id) = self.focused_pane(wid) {
            self.start_preview(id);
        }
        Ok(())
    }

    /// `add_tab_running`, the editor given and starting at a line (and
    /// column).
    fn add_tab_at(
        &mut self,
        wid: WindowId,
        cwd: Option<PathBuf>,
        edit: Option<(&str, startup::Editor)>,
        at: Option<(usize, Option<usize>)>,
    ) -> Result<(), Box<dyn Error>> {
        let before = self.focused_pane(wid);
        let Some(win) = self.windows.get(&wid) else {
            return Ok(());
        };
        let rect = win.content().inset(self.config.padding * win.scale());
        // The early shell only fits a tab for the directory it started in
        // (a `nyx DIR` that arrived during startup wants another one).
        let early = if edit.is_none() { self.prespawned.take() } else { None };
        let early = early.filter(|_| self.prespawned_cwd == cwd);
        let pane = match early {
            Some(mut pane) => {
                pane.window = wid;
                pane.rect = rect;
                pane.force_resize(grid_of(win.metrics, rect), win.metrics);
                pane
            }
            None => {
                let id = self.next_pane;
                self.next_pane += 1;
                self.spawn_pane_at(wid, id, win.metrics, rect, cwd, edit, at)?
            }
        };
        let id = pane.id;
        self.panes.insert(id, pane);
        let Some(win) = self.windows.get_mut(&wid) else {
            return Ok(());
        };
        win.tabs.push(Tab::new(Tree::new(id), id));
        win.active = win.tabs.len() - 1;
        // A session goes after the other sessions, a file at the end.
        self.regroup(wid);
        self.after_focus(wid, before);
        Ok(())
    }

    fn split(&mut self, wid: WindowId, split: Split) {
        let Some(focus) = self.focused_pane(wid) else {
            return;
        };
        let cwd = self.pane_cwd(focus);
        let id = self.next_pane;
        self.next_pane += 1;
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let (content, pad) = (win.content(), self.config.padding * win.scale());
        let metrics = win.metrics;
        let tab = &mut win.tabs[win.active];
        tab.tree.split(focus, id, split);
        let Some(&(_, rect)) = tab
            .tree
            .layout_without(content, PANE_GAP, &tab.hidden())
            .iter()
            .find(|(p, _)| *p == id)
        else {
            return;
        };
        match self.spawn_pane(wid, id, metrics, rect.inset(pad), cwd, None) {
            Ok(pane) => {
                self.panes.insert(id, pane);
                if let Some(win) = self.windows.get_mut(&wid) {
                    win.tabs[win.active].focus = id;
                }
                self.after_focus(wid, Some(focus));
            }
            Err(err) => {
                eprintln!("nyx: cannot open pane: {err}");
                if let Some(win) = self.windows.get_mut(&wid) {
                    win.tabs[win.active].tree.remove(id);
                }
            }
        }
    }

    /// A pane running pane `id`'s shell in `cwd`, or, with `edit` (a path
    /// relative to `cwd`), the editor on that file: NyX's own `nyx edit`
    /// unless `[finder] editor` names another.
    fn spawn_pane(
        &self,
        window: WindowId,
        id: u64,
        metrics: CellMetrics,
        rect: Rect,
        cwd: Option<PathBuf>,
        edit: Option<&str>,
    ) -> Result<Pane, Box<dyn Error>> {
        let edit = edit.map(|file| (file, startup::editor(&self.config)));
        self.spawn_pane_at(window, id, metrics, rect, cwd, edit, None)
    }

    /// `spawn_pane`, the editor given and starting at a line (and column).
    #[allow(clippy::too_many_arguments)]
    fn spawn_pane_at(
        &self,
        window: WindowId,
        id: u64,
        metrics: CellMetrics,
        rect: Rect,
        cwd: Option<PathBuf>,
        edit: Option<(&str, startup::Editor)>,
        at: Option<(usize, Option<usize>)>,
    ) -> Result<Pane, Box<dyn Error>> {
        let grid = grid_of(metrics, rect);
        let editor = edit.filter(|_| cwd.is_some()).map(|(_, editor)| editor);
        let edit = edit.map(|(file, _)| file);
        let cwd_for_title = cwd.clone();
        let command = match (edit, &cwd, editor) {
            (Some(file), Some(root), Some(startup::Editor::View)) => {
                startup::view_command(&self.config, root.clone(), file, &self.reach, id)
            }
            (Some(file), Some(root), Some(editor)) => {
                startup::edit_command(&self.config, editor, root.clone(), file, at, &self.reach, id)
            }
            _ => startup::command(&self.config, cwd, &self.reach, id),
        };
        let size = window_size(grid, metrics);
        let mut pane = match Pty::spawn(&command, size, nyx_pty::Options::default()) {
            Ok(pty) => self.start_pane(window, id, grid, rect, pty)?,
            Err(err) => {
                // Keep a pane to say so, held open by a program that waits.
                let what = match editor {
                    Some(startup::Editor::View) => "preview",
                    Some(_) => "editor",
                    None => "shell",
                };
                eprintln!("nyx: cannot start {what}: {err}");
                let mut hold = nyx_pty::Command::new("/bin/sleep");
                hold.arg("2147483647");
                let pty = Pty::spawn(&hold, size, nyx_pty::Options::default()).map_err(|_| err.to_string())?;
                let mut pane = self.start_pane(window, id, grid, rect, pty)?;
                let hint = match editor {
                    Some(startup::Editor::External) => "\nCheck `editor` under [finder] in ~/.config/nyx/config.toml.",
                    Some(startup::Editor::Builtin | startup::Editor::View) => {
                        "\nNyX's own program was not found where it was started from; restart NyX."
                    }
                    None if self.config.shell.is_some() => "\nCheck `shell` in ~/.config/nyx/config.toml.",
                    None => "",
                };
                end_pane(&mut pane, &format!("nyx: cannot start the {what}: {err}{hint}"));
                pane
            }
        };
        pane.started = Instant::now();
        pane.editor = editor;
        pane.file = edit.filter(|_| editor.is_some()).and_then(|f| {
            Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned())
        });
        pane.path = edit.filter(|_| editor.is_some()).zip(cwd_for_title.as_ref()).map(|(f, root)| root.join(f));
        pane.cwd = cwd_for_title;
        pane.term
            .lock()
            .set_cell_size(metrics.cell_w as u16, metrics.cell_h as u16);
        Ok(pane)
    }

    /// Terminal and PTY reader for a shell that is already running.
    fn start_pane(
        &self,
        window: WindowId,
        id: u64,
        grid: (usize, usize),
        rect: Rect,
        pty: Pty,
    ) -> Result<Pane, Box<dyn Error>> {
        let config = nyx_vt::Config {
            scrollback: self.config.scrollback,
            version_string: self.config.version_report(),
            ..Default::default()
        };
        let proxy = self.proxy.clone();
        let wake: nyx_images::Waker = Arc::new(move || {
            let _ = proxy.send_event(UserEvent::Images(id));
        });
        let term = PaneTerm::new(
            grid.0,
            grid.1,
            config,
            &self.theme,
            (self.config.image_memory as usize) << 20,
            wake,
            pty.writer(),
        );
        let mut term = term;
        if id == startup::FIRST_PANE && !self.config.warnings.is_empty() {
            // Before the shell's first output, which waits until attached.
            term.term.advance(config_notice(&self.config.warnings).as_bytes());
        }
        let term = Arc::new(TermLock::new(term));
        let proxy = self.proxy.clone();
        pty.attach(term.clone(), move |event| {
            let _ = proxy.send_event(UserEvent::Pty(id, event));
        })?;
        startup::mark_once("pty spawned");
        Ok(Pane {
            id,
            window,
            term,
            pty,
            title: None,
            title_by_job: false,
            cwd: None,
            editing: false,
            asking: false,
            grid,
            cell_px: (0, 0),
            rect,
            preedit: String::new(),
            last_click: None,
            selecting: false,
            mouse_buttons: Buttons::default(),
            last_report_cell: None,
            link_click: false,
            link_opened: None,
            blocks: paths::Blocks::default(),
            hover_link: None,
            scroll_px: 0.0,
            git: GitInfo::default(),
            git_requests: GitRequests::default(),
            commands: status::Commands::default(),
            segments: status::Segments::default(),
            started: Instant::now(),
            ended: false,
            editor: None,
            file: None,
            path: None,
            edit_file: None,
            edit_pos: None,
            modified: false,
            own_editor: None,
            preview: None,
            web: None,
        })
    }

    /// What runs in these panes, one entry per busy pane: the name of its
    /// program when known. Each terminal is asked now: the job the status
    /// bar last saw can be stale for a quiet one (`sleep 600`, an idle ssh).
    /// A pane whose program has ended runs nothing, and its pid may name
    /// another process by now.
    fn running(&self, ids: impl IntoIterator<Item = u64>) -> Vec<Option<String>> {
        ids.into_iter()
            .filter_map(|id| self.panes.get(&id))
            // `nyx view` and a web pane's program hold nothing to lose.
            .filter(|p| !p.ended && p.web.is_none() && p.editor != Some(startup::Editor::View))
            .filter_map(|p| match p.pty.live_shell_pid().and_then(git::foreground_job) {
                Some(name) => Some(Some(name).filter(|n| !n.is_empty())),
                // A pane whose own program is an editor (from the finder)
                // rather than a shell: that program is the session leader,
                // so it looks like a shell at its prompt above.
                None if p.editor.is_some() => Some(p.pty.foreground_name().filter(|n| !n.is_empty())),
                None => p.commands.running().then_some(None),
            })
            .collect()
    }

    /// Whether closing `ids` (all of `scope`) may go ahead: asks in a sheet
    /// on `wid` when something still runs there.
    fn may_close(&self, scope: confirm::Scope, ids: Vec<u64>, wid: Option<WindowId>) -> bool {
        let Some(prompt) = confirm::prompt(scope, &self.running(ids)) else {
            return true;
        };
        let window = wid.and_then(|w| self.windows.get(&w)).map(|w| &*w.window);
        confirm::ask(&prompt, window)
    }

    fn window_panes(&self, wid: WindowId) -> Vec<u64> {
        self.windows
            .get(&wid)
            .map(|w| w.tabs.iter().flat_map(|t| t.tree.ids()).collect())
            .unwrap_or_default()
    }

    /// ⌘W: close the pane, asking first if something runs in it.
    fn ask_close_pane(&mut self, event_loop: &ActiveEventLoop, id: u64) {
        let wid = self.panes.get(&id).map(|p| p.window);
        self.begin_close(event_loop, confirm::Scope::Pane, CloseTarget::Pane(id), vec![id], wid);
    }

    /// The tab's close button: asks first if something runs in the tab.
    fn ask_close_tab(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, index: usize) {
        let ids = self
            .windows
            .get(&wid)
            .and_then(|w| w.tabs.get(index))
            .map(|t| t.tree.ids())
            .unwrap_or_default();
        let target = CloseTarget::Tab(wid, ids.clone());
        self.begin_close(event_loop, confirm::Scope::Tab, target, ids, Some(wid));
    }

    /// The window's close button: asks first if something runs in it.
    fn ask_close_window(&mut self, event_loop: &ActiveEventLoop, wid: WindowId) {
        let ids = self.window_panes(wid);
        self.begin_close(event_loop, confirm::Scope::Window, CloseTarget::Window(wid), ids, Some(wid));
    }

    /// ⌘Q, and Quit from the menu, the Dock or the system: quits, asking
    /// first if something runs in any pane. Panes that only hold a shell at
    /// its prompt close without asking; the session brings them back.
    fn quit(&mut self, event_loop: &ActiveEventLoop) {
        let front = self.front_window();
        // Front window first, each window's tabs in order.
        let mut wins: Vec<(&WindowId, &Win)> = self.windows.iter().collect();
        wins.sort_by_key(|(_, w)| std::cmp::Reverse(w.recency()));
        let ids = wins.iter().flat_map(|(wid, _)| self.window_panes(**wid)).collect();
        // The session to come back to is the one before the editors close.
        if self.config.restore_session && !self.quit_session.pending() {
            let now = self.snapshot();
            self.quit_session.begin(|| now);
        }
        self.begin_close(event_loop, confirm::Scope::App, CloseTarget::App, ids, front);
    }

    fn front_window(&self) -> Option<WindowId> {
        self.windows.iter().max_by_key(|(_, w)| w.recency()).map(|(&id, _)| id)
    }

    /// Whether the editor in pane `id` is NyX's own: the pane was opened
    /// on it, or the program in front is this executable (`nyx edit` typed
    /// at a prompt). A program on the other side of ssh is not.
    fn own_editor(&mut self, id: u64) -> bool {
        let Some(pane) = self.panes.get_mut(&id) else {
            return false;
        };
        if pane.editor == Some(startup::Editor::Builtin) {
            return true;
        }
        // Looked up again when the foreground group changes, and after a
        // while: a shell without job control keeps one group throughout.
        let pgrp = pane.pty.foreground_pgrp();
        let now = Instant::now();
        if let Some(t) = pane.own_editor
            && t.pgrp == pgrp
            && now.duration_since(t.at) < TRUST_FOR
        {
            return t.own;
        }
        let own = own_exe().is_some_and(|own| runs_own_exe(&pane.pty.foreground_members(), own));
        pane.own_editor = Some(Trust { own, pgrp, at: now });
        own
    }

    /// Whether pane `id` runs an editor that can be sent its close key.
    fn in_editor(&self, id: u64) -> bool {
        self.panes.get(&id).is_some_and(|p| !p.ended && input::editor_mode(p.mode()))
    }

    /// Close `target` (the panes `ids`, all of `scope`). Programs other than
    /// editors are asked about first, in one confirmation; then each editor
    /// gets its close key and asks about its unsaved changes itself, and
    /// the close goes on once all have exited (see `closing`).
    fn begin_close(
        &mut self,
        event_loop: &ActiveEventLoop,
        scope: confirm::Scope,
        target: CloseTarget,
        ids: Vec<u64>,
        wid: Option<WindowId>,
    ) {
        self.begin_close_after(event_loop, scope, target, ids, wid, Vec::new());
    }

    /// `begin_close`, after an earlier round of the same close asked about
    /// the panes `asked` (see `close_waited`).
    fn begin_close_after(
        &mut self,
        event_loop: &ActiveEventLoop,
        scope: confirm::Scope,
        target: CloseTarget,
        ids: Vec<u64>,
        wid: Option<WindowId>,
        asked: Vec<u64>,
    ) {
        // Asked again while an editor's question is up: NyX asks itself, so
        // a question nobody can answer does not hold the close. Asked again
        // before that, the close goes on as it was.
        if let Some(pending) = self.closing.as_mut()
            && pending.target.same_close(&target)
        {
            pending.insist();
            return self.drive_closing(event_loop);
        }
        // A new close replaces one still waiting.
        self.closing = None;
        self.closing_due = None;
        if !matches!(target, CloseTarget::App) {
            self.abandon_quit();
        }
        let (mut editors, others): (Vec<u64>, Vec<u64>) = ids.into_iter().partition(|&id| self.in_editor(id));
        let busy: Vec<u64> = others.iter().copied().filter(|&id| !self.running([id]).is_empty()).collect();
        if !self.may_close(scope, others, wid) {
            self.abandon_quit();
            return;
        }
        if editors.is_empty() {
            self.finish_close(event_loop, target);
            return;
        }
        // The editor in view goes first.
        let shown = wid.and_then(|w| self.focused_pane(w));
        editors.sort_by_key(|&id| Some(id) != shown);
        let panes = self.target_panes(&target);
        let asked = asked.into_iter().chain(busy);
        self.closing = Some(closing::Closing::new(target, editors).with_panes(panes).with_asked(asked));
        self.drive_closing(event_loop);
    }

    /// The panes `target` closes, as it is now.
    fn target_panes(&self, target: &CloseTarget) -> Vec<u64> {
        match target {
            CloseTarget::Pane(id) => self.panes.contains_key(id).then_some(*id).into_iter().collect(),
            CloseTarget::Tab(wid, ids) => self
                .windows
                .get(wid)
                .and_then(|w| w.tabs.iter().find(|t| ids.iter().any(|&id| t.tree.contains(id))))
                .map(|t| t.tree.ids())
                .unwrap_or_default(),
            CloseTarget::Window(wid) => self.window_panes(*wid),
            CloseTarget::App => self.windows.keys().flat_map(|&wid| self.window_panes(wid)).collect(),
        }
    }

    /// What a close of `target` asks about, and the window it asks on.
    fn close_scope(&self, target: &CloseTarget) -> (confirm::Scope, Option<WindowId>) {
        match target {
            CloseTarget::Pane(id) => (confirm::Scope::Pane, self.panes.get(id).map(|p| p.window)),
            CloseTarget::Tab(wid, _) => (confirm::Scope::Tab, Some(*wid)),
            CloseTarget::Window(wid) => (confirm::Scope::Window, Some(*wid)),
            CloseTarget::App => (confirm::Scope::App, self.front_window()),
        }
    }

    /// A close waiting for editors may go ahead. Panes opened in its target
    /// meanwhile, and those that were idle when it began, have not been
    /// asked about: they are, the same way, before it closes (those still
    /// idle close without a question).
    fn close_waited(&mut self, event_loop: &ActiveEventLoop, pending: closing::Closing<CloseTarget>) {
        let now = self.target_panes(&pending.target);
        let mut fresh = pending.opened_since(now.iter().copied());
        let busy = |id: &u64| self.in_editor(*id) || !self.running([*id]).is_empty();
        let again: Vec<u64> = pending.not_asked(now).into_iter().filter(|id| !fresh.contains(id) && busy(id)).collect();
        fresh.extend(again);
        let asked = pending.asked().to_vec();
        let mut target = pending.target;
        if fresh.is_empty() {
            return self.finish_close(event_loop, target);
        }
        // Know the tab by its new panes too: the old ones may all be gone.
        if let CloseTarget::Tab(_, ids) = &mut target {
            ids.extend(&fresh);
        }
        let (scope, wid) = self.close_scope(&target);
        self.begin_close_after(event_loop, scope, target, fresh, wid, asked);
    }

    /// Move a close waiting for editors on, after something changed in one
    /// of them or its time ran out.
    fn drive_closing(&mut self, event_loop: &ActiveEventLoop) {
        let Some(mut pending) = self.closing.take() else {
            return;
        };
        self.closing_due = None;
        let now = Instant::now();
        loop {
            let step = pending.step(now, |id| match self.panes.get(&id) {
                Some(p) => closing::EditorState {
                    // A pane NyX opened on an editor has no shell to come
                    // back to.
                    gone: closing::editor_gone(
                        p.ended,
                        input::editor_mode(p.mode()),
                        p.editor.is_none() && p.pty.shell_in_foreground(),
                    ),
                    asking: p.asking,
                },
                None => closing::EditorState { gone: true, asking: false },
            });
            match step {
                closing::Step::Send(id) => {
                    // The editor's question about unsaved changes shows in
                    // its pane, not under a preview.
                    self.stop_preview(id);
                    if let Some(wid) = self.panes.get(&id).map(|p| p.window)
                        && self.focused_pane(wid) == Some(id)
                    {
                        self.give_keys_to_pane(wid);
                    }
                    if let Some(pane) = self.panes.get(&id) {
                        pane.term.lock().term.scroll_display(Scroll::Bottom);
                        pane.write(closing::CLOSE_KEY);
                    }
                }
                closing::Step::Reveal(id) => {
                    self.stop_preview(id);
                    self.reveal_pane(id);
                }
                closing::Step::Wait(due) => {
                    self.closing_due = due;
                    self.closing = Some(pending);
                    return;
                }
                closing::Step::Done => return self.close_waited(event_loop, pending),
                closing::Step::Cancelled => return self.abandon_quit(),
                closing::Step::TimedOut => {
                    // Ask the usual way about it and the editors after it.
                    let (scope, wid) = self.close_scope(&pending.target);
                    if self.may_close(scope, pending.remaining(), wid) {
                        self.close_waited(event_loop, pending);
                    } else {
                        self.abandon_quit();
                    }
                    return;
                }
                closing::Step::Insisted(id) => {
                    // Declined: go on waiting for the editor.
                    let (scope, _) = self.close_scope(&pending.target);
                    let window = self.panes.get(&id).and_then(|p| self.windows.get(&p.window)).map(|w| &*w.window);
                    if confirm::ask(&confirm::still_asking(scope), window) {
                        return self.close_waited(event_loop, pending);
                    }
                }
            }
        }
    }

    /// A quit was called off: the session saves what is open again.
    fn abandon_quit(&mut self) {
        if self.quit_session.abandon() {
            self.mark_session();
        }
    }

    /// Bring pane `id` into view: its window in front, its tab selected,
    /// the pane focused, so its editor's question is seen and answered.
    fn reveal_pane(&mut self, id: u64) {
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        let before = self.focused_pane(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(index) = win.tabs.iter().position(|t| t.tree.contains(id)) else {
            return;
        };
        win.tabs[index].focus = id;
        win.active = index;
        win.window.focus_window();
        self.after_focus(wid, before);
        self.give_keys_to_pane(wid);
        self.redraw(wid);
    }

    /// The focused pane of `wid` gets the keys: the sidebar lets go of them
    /// and the fields over the panes (search, finder, history, a tab's
    /// name) close, so an editor's question there can be answered; nor
    /// does the Git panel hide the pane (`git_lets_go`).
    fn give_keys_to_pane(&mut self, wid: WindowId) {
        self.drop_menus(wid);
        self.git_lets_go(wid, true);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.sidebar.focused = false;
            let rename = win.tabs.iter().any(|t| t.rename.is_some());
            let (find, finder, history) = (win.find.is_some(), win.finder.is_some(), win.history.is_some());
            // The name typed is kept, as when clicking elsewhere.
            if rename {
                self.end_rename(wid, true);
            }
            if finder {
                self.close_finder(wid);
            }
            if history {
                self.close_history(wid);
            }
            if find {
                self.close_find(wid);
            }
        }
    }

    /// Close what a close was for, without asking again; what has gone
    /// meanwhile is skipped.
    fn finish_close(&mut self, event_loop: &ActiveEventLoop, target: CloseTarget) {
        match target {
            CloseTarget::Pane(id) => self.close_pane(event_loop, id),
            CloseTarget::Tab(wid, ids) => {
                let index = self
                    .windows
                    .get(&wid)
                    .and_then(|w| w.tabs.iter().position(|t| ids.iter().any(|&id| t.tree.contains(id))));
                if let Some(index) = index {
                    self.close_tab(event_loop, wid, index);
                }
            }
            CloseTarget::Window(wid) => {
                if self.windows.contains_key(&wid) {
                    self.close_window(event_loop, wid);
                }
            }
            CloseTarget::App => event_loop.exit(),
        }
    }

    /// Close one pane; its tab goes with its last pane, and so on upwards.
    fn close_pane(&mut self, event_loop: &ActiveEventLoop, id: u64) {
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        let before = self.focused_pane(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(index) = win.tabs.iter().position(|t| t.tree.contains(id)) else {
            return;
        };
        let tab = &mut win.tabs[index];
        if tab.tree.len() == 1 {
            self.close_tab(event_loop, wid, index);
            return;
        }
        if let Some(next) = tab.tree.remove(id)
            && tab.focus == id
        {
            // Not to a page that is hidden, while another pane shows.
            tab.focus = webpanes::in_sight([next].into_iter().chain(tab.tree.ids()), &tab.hidden).unwrap_or(next);
        }
        self.drop_panes(wid, &[id]);
        // The editor's pane of a file's tab gone: a session now.
        self.regroup(wid);
        self.after_focus(wid, before);
    }

    fn close_tab(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, index: usize) {
        let before = self.focused_pane(wid);
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        if index >= win.tabs.len() {
            return;
        }
        let kinds: Vec<groups::Kind> = win.tabs.iter().map(|t| self.tab_kind(t)).collect();
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let tab = win.tabs.remove(index);
        // Closing the active tab stays in its group when it can.
        win.active = groups::after_close(&kinds, win.active, index).unwrap_or(0);
        // Indices of the tabs after it mean nothing now.
        win.last_tab_click = None;
        let empty = win.tabs.is_empty();
        self.drop_panes(wid, &tab.tree.ids());
        if empty {
            self.close_window(event_loop, wid);
        } else {
            self.after_focus(wid, before);
        }
    }

    fn close_window(&mut self, event_loop: &ActiveEventLoop, wid: WindowId) {
        let ids = self.window_panes(wid);
        self.leave_pages(&ids);
        self.end_questions(&ids);
        if let Some(win) = self.windows.remove(&wid) {
            for tab in &win.tabs {
                for id in tab.tree.ids() {
                    self.panes.remove(&id);
                    self.views.remove(&id);
                    self.browsers.remove(&id);
                }
            }
        }
        self.forget_private_downloads();
        if self.windows.is_empty() {
            // The editors of a quit closed every window: keep the session.
            if self.quit_session.pending() {
                self.save_session();
            } else {
                self.clear_session();
            }
            event_loop.exit();
        } else {
            self.mark_session();
        }
    }

    /// The panes `ids` close: what their pages asked goes with them.
    fn end_questions(&mut self, ids: &[u64]) {
        for &id in ids {
            self.downloads.pane_gone(id);
            webview::filepanel::close_for(id);
        }
    }

    fn drop_panes(&mut self, wid: WindowId, ids: &[u64]) {
        self.leave_pages(ids);
        self.end_questions(ids);
        let mut win = self.windows.get_mut(&wid);
        for &id in ids {
            self.panes.remove(&id);
            self.views.remove(&id);
            self.browsers.remove(&id);
            if let Some(win) = win.as_mut() {
                win.surface.forget_pane(id);
                win.captured.forget(id);
            }
        }
        self.forget_private_downloads();
    }
}

/// Saving the session and opening it again.
impl App {
    /// Something worth saving changed; save a little later, once.
    fn mark_session(&mut self) {
        if self.config.restore_session && self.session_due.is_none() {
            self.session_due = Some(Instant::now() + SESSION_DELAY);
        }
    }

    /// The windows open now, the focused one last so it opens on top.
    fn snapshot(&self) -> Session {
        let mut wins: Vec<&Win> = self.windows.values().collect();
        wins.sort_by_key(|w| w.recency());
        // Nothing is kept of a private page.
        let private = |id: u64| self.web(id).is_some_and(Web::private);
        let kept = |tab: &Tab| session::saved_panes(&tab.tree, tab.focus, private);
        let windows = wins
            .iter()
            .map(|win| WindowState {
                frame: win.saved_frame(),
                sidebar: Some(session::SidebarState { open: win.sidebar.open, width: win.sidebar.width }),
                git: {
                    let g = session::GitState { open: win.git.open, section: Some(win.git.section()).filter(|&s| s != gitpanel::Section::Overview).and_then(|s| s.key().chars().next()), expanded: win.git.expanded };
                    (g != session::GitState::default()).then_some(g)
                },
                active: session::saved_active(&win.tabs.iter().map(|t| kept(t).is_some()).collect::<Vec<_>>(), win.active),
                tabs: win
                    .tabs
                    .iter()
                    .filter_map(|tab| Some((kept(tab)?, tab)))
                    .map(|((tree, focus), tab)| {
                        TabState::capture(&tree, focus, tab.name.as_deref(), |id| {
                            match self.panes.get(&id).and_then(|p| p.web.as_ref()) {
                                Some(web) => {
                                    let agent = web.profile == browsing::Profile::Agent;
                                    session::Saved::Web(self.pane_cwd(id), session::WebPage { url: web.url().to_string(), agent, chrome: web.engine == browsing::Engine::Chrome, state: web.keeps.state.clone() })
                                }
                                None => (self.pane_cwd(id), self.pane_edit(id)).into(),
                            }
                        })
                    })
                    .collect(),
            })
            .collect();
        Session::new(windows)
    }

    fn save_session(&mut self) {
        self.session_due = None;
        // With no window left there is nothing to keep; closing the last one
        // has already cleared the file (unless a quit's editors closed it).
        if !self.config.restore_session || (self.windows.is_empty() && !self.quit_session.pending()) {
            return;
        }
        let session = self.quit_session.to_save(|| self.snapshot()).into_owned();
        let Some(text) = session.to_text() else {
            return;
        };
        let states: std::collections::HashSet<&str> = session.web_states().collect();
        self.keep_states(&states);
        if self.session_text.as_ref() == Some(&text) {
            return;
        }
        match session::store(Some(&text)) {
            Ok(()) => {
                self.session_text = Some(text);
                self.stores.sweep_states(&states);
            }
            Err(err) => eprintln!("nyx: cannot save session: {err}"),
        }
    }

    /// Saves where the web panes named in `states` are, those that have a
    /// view: one not shown since the start is still where its file says.
    fn keep_states(&mut self, states: &std::collections::HashSet<&str>) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        for (id, browser) in &self.browsers {
            let Some(web) = self.panes.get_mut(id).and_then(|p| p.web.as_mut()) else {
                continue;
            };
            if web.private() || !states.contains(web.keeps.state.as_str()) {
                continue;
            }
            let Some(bytes) = browser.state_bytes() else {
                // What was saved is where the page no longer is, unless it
                // only crashed there.
                if !browser.is_dead() && web.keeps.saved.take().is_some() {
                    self.stores.drop_state(&web.keeps.state);
                }
                continue;
            };
            let mut hash = DefaultHasher::new();
            bytes.hash(&mut hash);
            let hash = Some(hash.finish());
            if web.keeps.saved != hash {
                self.stores.keep_state(&web.keeps.state, &bytes);
                web.keeps.saved = hash;
            }
        }
    }

    /// The file pane `id`'s editor (`nyx edit`) has open, and where, while
    /// it runs in a pane NyX opened on the file (`nyx edit` typed in a
    /// shell gives none: the shell comes back).
    fn pane_edit(&self, id: u64) -> Option<session::Edit> {
        let pane = self.panes.get(&id).filter(|p| !p.ended)?;
        if pane.editor == Some(startup::Editor::View) {
            return session::Edit::view(pane.path.as_deref()?);
        }
        let edit = session::Edit::of(pane.editing, pane.editor.is_some(), pane.edit_file.as_deref(), pane.edit_pos)?;
        Some(session::Edit { preview: pane.preview.is_some(), ..edit })
    }

    /// Every window was closed by hand: the next start opens a fresh window.
    fn clear_session(&mut self) {
        self.session_due = None;
        self.session_text = None;
        if self.config.restore_session
            && let Err(err) = session::store(None)
        {
            eprintln!("nyx: cannot clear session: {err}");
        }
        self.stores.sweep_states(&Default::default());
    }

    /// Open the windows of a saved session. False if none could be opened.
    fn restore_session(&mut self, event_loop: &ActiveEventLoop, saved: Session) -> bool {
        let screens: Vec<Frame> = event_loop
            .available_monitors()
            .map(|m| {
                let scale = m.scale_factor();
                let pos = m.position().to_logical::<f64>(scale);
                let size = m.size().to_logical::<f64>(scale);
                Frame {
                    x: pos.x,
                    y: pos.y,
                    width: size.width,
                    height: size.height,
                }
            })
            .collect();
        for state in saved.windows {
            let place = state.frame.map(|f| session::place(f, &screens));
            let wid = match self.create_window(event_loop, place) {
                Ok(Some(wid)) => wid,
                Ok(None) => break,
                Err(err) => {
                    eprintln!("nyx: cannot open window: {err}");
                    continue;
                }
            };
            if let (Some(saved), Some(win)) = (state.sidebar, self.windows.get_mut(&wid)) {
                win.sidebar.open = saved.open;
                win.sidebar.width = saved.width;
            }
            // Reopened, the panel shows; the keys stay with the panes,
            // unless it was expanded over them.
            if let (Some(saved), Some(win)) = (state.git, self.windows.get_mut(&wid)) {
                win.git.open = saved.open;
                win.git.expanded = saved.expanded;
                win.git.focused = saved.open && saved.expanded;
                if let Some(s) = saved.section.and_then(|c| gitpanel::Section::of_key(&c.to_string())) {
                    win.git.go(s);
                }
            }
            let mut active = 0;
            for (index, tab) in state.tabs.iter().enumerate() {
                if self.restore_tab(wid, tab) && index <= state.active {
                    active = self.windows.get(&wid).map_or(0, |w| w.tabs.len() - 1);
                }
            }
            let Some(win) = self.windows.get_mut(&wid) else {
                continue;
            };
            if win.tabs.is_empty() {
                self.windows.remove(&wid);
                continue;
            }
            win.active = active;
            // A session saved before the groups may mix them.
            self.regroup(wid);
            self.after_focus(wid, None);
            self.show_window(wid);
        }
        // Not used if the first window could not be restored.
        self.prespawned = None;
        !self.windows.is_empty()
    }

    /// Add a saved tab to window `wid`, starting a shell in each pane's
    /// directory. Panes that fail to start are left out. False if none
    /// started.
    fn restore_tab(&mut self, wid: WindowId, saved: &TabState) -> bool {
        let Some(win) = self.windows.get(&wid) else {
            return false;
        };
        let (content, pad, metrics) = (win.content(), self.config.padding * win.scale(), win.metrics);
        // The shell started early becomes the first pane.
        let mut early = self.prespawned.as_ref().map(|p| p.id);
        let mut next = self.next_pane;
        let Some(restored) = saved.build(|editor| {
            early.take_if(|_| !editor).unwrap_or_else(|| {
                next += 1;
                next - 1
            })
        }) else {
            return false;
        };
        // It is only for the first tab's first shell (`Session::first_cwd`).
        if early.is_some() {
            self.prespawned = None;
        }
        self.next_pane = next;
        let mut tree = restored.tree;
        let rects = tree.layout(content, PANE_GAP);
        let mut started = 0;
        let mut previews = Vec::new();
        for (id, cwd, edit) in restored.panes {
            let (view, preview) = edit.as_ref().map_or((false, false), |e| (e.view, e.preview));
            let (cwd, edit) = session::plan(cwd, edit);
            let rect = rects
                .iter()
                .find(|(p, _)| *p == id)
                .map_or(Rect::default(), |(_, r)| r.inset(pad));
            let page = restored.pages.iter().find(|(p, _)| *p == id).map(|(_, page)| page);
            let pane = match self.prespawned.take_if(|p| p.id == id) {
                Some(mut pane) => {
                    pane.window = wid;
                    pane.rect = rect;
                    pane.force_resize(grid_of(metrics, rect), metrics);
                    Ok(pane)
                }
                None if let Some(page) = page => self.restore_web_pane(wid, id, metrics, rect, cwd, page),
                None => match &edit {
                    // Saved from NyX's own editor: back in it, whatever
                    // `[finder] editor` says now.
                    Some((file, _, _)) if view && preview::Kind::of(Path::new(file)) == Some(preview::Kind::Image) => {
                        self.spawn_pane_at(wid, id, metrics, rect, cwd, Some((file.as_str(), startup::Editor::View)), None)
                    }
                    Some((file, line, col)) => {
                        let edit = Some((file.as_str(), startup::Editor::Builtin));
                        self.spawn_pane_at(wid, id, metrics, rect, cwd, edit, Some((*line, Some(*col))))
                    }
                    None => self.spawn_pane(wid, id, metrics, rect, cwd, None),
                },
            };
            match pane {
                Ok(pane) => {
                    self.panes.insert(id, pane);
                    started += 1;
                    if preview || view {
                        previews.push(id);
                    }
                }
                Err(err) => {
                    eprintln!("nyx: cannot open pane: {err}");
                    tree.remove(id);
                }
            }
        }
        if started == 0 {
            return false;
        }
        for id in previews {
            self.start_preview(id);
        }
        let ids = tree.ids();
        let focus = if ids.contains(&restored.focus) { restored.focus } else { ids[0] };
        if let Some(win) = self.windows.get_mut(&wid) {
            win.tabs.push(Tab {
                name: saved.name.as_deref().and_then(tabs::clean_name),
                ..Tab::new(tree, focus)
            });
        }
        true
    }
}

/// Outer position and inner size of a window, in points.
fn window_frame(window: &Window) -> Option<Frame> {
    let scale = window.scale_factor();
    let pos = window.outer_position().ok()?.to_logical::<f64>(scale);
    let size = window.inner_size().to_logical::<f64>(scale);
    Some(Frame {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
    })
}

/// The frame to save for a window whose frame is `current`: while it is
/// fullscreen, its last frame from before (a screen-sized frame would
/// reopen as an ordinary window filling the screen); `None` lets the
/// system place it when no such frame is known.
fn frame_to_save(current: Option<Frame>, fullscreen: bool, windowed: Option<Frame>) -> Option<Frame> {
    if fullscreen { windowed } else { current }
}

/// Focus, layout and chrome.
impl App {
    fn focused_pane(&self, wid: WindowId) -> Option<u64> {
        let win = self.windows.get(&wid)?;
        win.tabs.get(win.active).map(|t| t.focus)
    }

    fn focused(&self, wid: WindowId) -> Option<&Pane> {
        self.panes.get(&self.focused_pane(wid)?)
    }

    fn redraw(&self, wid: WindowId) {
        if let Some(win) = self.windows.get(&wid) {
            win.window.request_redraw();
        }
    }

    /// Lay out the active tab's panes and resize those whose grid changed.
    fn relayout(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // A sidebar hidden for want of room lets go of the keys, and its
        // menu and field go.
        if win.sidebar_px() == 0.0 {
            win.sidebar.focused = false;
            win.sidebar.menu = None;
            drop_field(win);
        }
        let s = win.scale();
        win.git.set_window(win.size.width as f32 / s, win.size.height as f32 / s);
        let content = win.content();
        let Some(tab) = win.tabs.get_mut(win.active) else {
            win.rects.clear();
            return;
        };
        // Once another pane has the focus all of them show again, also when
        // the focus comes back.
        if tab.filled().is_none() {
            tab.bigger = None;
        }
        // So do the hidden pages once one of them has it.
        tab.hidden = tab.hidden();
        let pad = self.config.padding * s;
        win.rects = tab.layout(content);
        for &(id, rect) in &win.rects {
            if let Some(pane) = self.panes.get_mut(&id) {
                pane.rect = rect.inset(pad);
                pane.resize(grid_of(win.metrics, pane.rect), win.metrics);
            }
        }
    }

    /// Call after anything that may change the active tab or focused pane;
    /// `before` is the focused pane from before the change.
    fn after_focus(&mut self, wid: WindowId, before: Option<u64>) {
        // Another tab was chosen: a rename in progress is kept.
        if self
            .windows
            .get(&wid)
            .is_some_and(|w| w.tabs.iter().enumerate().any(|(i, t)| t.rename.is_some() && i != w.active))
        {
            self.end_rename(wid, true);
        }
        let active = self.windows.get(&wid).and_then(|w| w.tabs.get(w.active)).map(|t| (t.id, self.tab_kind(t)));
        if let Some(win) = self.windows.get_mut(&wid) {
            // A divider drag is left alone: `drag_to` ends it once its tab
            // or that tab's panes are no longer the ones it was grabbed in.
            if let Some((id, kind)) = active {
                win.recent.note(kind, id);
            }
            win.reveal_active = true;
        }
        self.mark_session();
        self.relayout(wid);
        let now = self.focused_pane(wid);
        if now != before {
            self.drop_menus(wid);
            // An address left half edited stays as it was.
            if let Some(id) = before {
                self.leave_web_fields(id);
            }
            self.end_composition(wid, before);
            // Another pane has the focus: the keys are the pane's again.
            if let Some(win) = self.windows.get_mut(&wid) {
                win.sidebar.focused = false;
            }
            self.git_lets_go(wid, true);
        }
        // The search belongs to the pane it searches.
        if let Some(win) = self.windows.get_mut(&wid)
            && win.find.as_ref().is_some_and(|f| Some(f.pane) != now)
        {
            win.find = None;
        }
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        if now != before {
            if win.focused {
                if let Some(pane) = before.and_then(|id| self.panes.get(&id)) {
                    pane.focus_report(false);
                }
                if let Some(pane) = now.and_then(|id| self.panes.get(&id)) {
                    pane.focus_report(true);
                }
            }
            if let Some(id) = now {
                self.request_git(id);
            }
        }
        self.update_ime_area(wid);
        self.sync_title(wid);
        self.redraw(wid);
    }

    /// The title `nyx tabs` tells for a tab: any program can ask, so of a
    /// private page only that it is one.
    fn listed_title(&self, tab: &Tab) -> String {
        if self.title_page(tab).is_some_and(Web::private) { "Private".into() } else { self.tab_title(tab) }
    }

    /// The page a tab is called after, if it is.
    fn title_page(&self, tab: &Tab) -> Option<&Web> {
        let id = match self.tab_kind(tab) {
            groups::Kind::Web => tab.tree.ids().first().copied()?,
            _ => tab.focus,
        };
        self.web(id)
    }

    /// The title the tab strip and the window show for a tab (see
    /// `tabs::title`), and `nyx tabs` unless it is private.
    fn tab_title(&self, tab: &Tab) -> String {
        // A file's tab: its name, or the file's.
        if self.tab_kind(tab) == groups::Kind::File
            && let Some(file) = tab.tree.ids().first().and_then(|id| self.panes.get(id)).and_then(|p| p.file.as_deref())
        {
            return tabs::title(&tabs::TitleParts { name: tab.name.as_deref(), editing: true, file: Some(file), ..Default::default() });
        }
        // A page's tab: its name, or the page's title.
        if let Some(web) = self.title_page(tab) {
            return tab.name.clone().unwrap_or_else(|| web.title());
        }
        let pane = self.panes.get(&tab.focus);
        tabs::title(&tabs::TitleParts {
            name: tab.name.as_deref(),
            editing: pane.is_some_and(|p| p.editing || p.editor.is_some()),
            file: pane.and_then(|p| p.file.as_deref()),
            program: pane.and_then(|p| p.title.as_deref()),
            job_title: pane.is_some_and(|p| p.title_by_job && p.git.process.is_some()),
            cwd: pane.and_then(|p| p.cwd.as_deref()),
            home: tabs::home(),
        })
    }

    /// A tab's group: its first pane's kind (see `groups::kind`).
    fn tab_kind(&self, tab: &Tab) -> groups::Kind {
        groups::kind(tab.tree.ids().iter().map(|id| self.panes.get(id).map_or(groups::Kind::Session, Pane::kind)))
    }

    /// Put the window's groups of tabs in order again, after a tab was
    /// added or one changed group; the active tab stays active.
    fn regroup(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let kinds: HashMap<u64, groups::Kind> = win.tabs.iter().map(|t| (t.id, self.tab_kind(t))).collect();
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let mut active = win.active;
        if groups::regroup(&mut win.tabs, &mut active, |t| kinds[&t.id]) {
            win.active = active;
            // Indices of the tabs before the move mean nothing now.
            win.last_tab_click = None;
            win.hover = Hit::None;
            if matches!(win.drag, Some(Drag::Divider { .. })) {
                win.drag = None;
            }
        }
    }

    /// The tab of group `kind` that was active last, by index.
    fn recent_tab(&self, win: &Win, kind: groups::Kind) -> Option<usize> {
        let tabs: Vec<(u64, groups::Kind)> = win.tabs.iter().map(|t| (t.id, self.tab_kind(t))).collect();
        win.recent.pick(kind, &tabs)
    }

    /// Native window title (Mission Control, Window menu) follows the active tab.
    fn sync_title(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let Some(tab) = win.tabs.get(win.active) else {
            return;
        };
        let title = self.tab_title(tab);
        if let Some(win) = self.windows.get_mut(&wid)
            && win.title != title
        {
            win.window.set_title(&title);
            win.title = title;
        }
    }

    /// Drop the text an input method is composing in pane `id` and the
    /// finder, history and search field of window `wid`, and end the composition in the input method,
    /// so it does not go on in whatever gets the keys next.
    fn end_composition(&mut self, wid: WindowId, id: Option<u64>) {
        let mut composing = false;
        if let Some(pane) = id.and_then(|id| self.panes.get_mut(&id)) {
            composing |= !std::mem::take(&mut pane.preedit).is_empty();
            if let Some(web) = pane.web.as_mut()
                && let Some(field) = web.field_mut()
                && !std::mem::take(&mut field.preedit).is_empty()
            {
                web.refresh();
                web.rev += 1;
                composing = true;
            }
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if let Some(finder) = win.finder.as_mut()
            && !finder.preedit.is_empty()
        {
            finder.preedit.clear();
            finder.refilter();
            composing = true;
        }
        if let Some(history) = win.history.as_mut()
            && !history.preedit.is_empty()
        {
            history.preedit.clear();
            history.refilter();
            composing = true;
        }
        if let Some(find) = win.find.as_mut() {
            composing |= !std::mem::take(&mut find.preedit).is_empty();
        }
        for rename in win.tabs.iter_mut().filter_map(|t| t.rename.as_mut()) {
            composing |= !std::mem::take(&mut rename.preedit).is_empty();
        }
        if let Some(field) = win.sidebar.edit.as_mut() {
            composing |= !std::mem::take(&mut field.preedit).is_empty();
        }
        composing |= win.git.end_composition();
        if composing {
            // winit asks the input method to discard its composition when
            // input is turned off.
            win.window.set_ime_allowed(false);
            win.window.set_ime_allowed(true);
            win.window.request_redraw();
        }
    }

    /// Turn the input method of window `wid` on or off for what has its
    /// keys now (see `Win::ime_wanted`). Turned off, winit discards what
    /// it was composing, so nothing held back is typed later. Called after
    /// every event of the window, so the next key press finds it right;
    /// winit does nothing when it does not change.
    fn sync_ime(&mut self, wid: WindowId) {
        self.sync_keys(wid);
        let preview = self.focused(wid).is_some_and(|p| p.preview.is_some() || p.web.as_ref().is_some_and(|w| !w.takes_text()));
        if let Some(win) = self.windows.get(&wid) {
            win.window.set_ime_allowed(win.ime_wanted(preview));
        }
    }

    fn update_ime_area(&self, wid: WindowId) {
        // A tab being renamed, the sidebar's field or a web page's address:
        // at its caret, once the chrome shows it.
        let address = self.focused(wid).and_then(|p| p.web.as_ref()).is_some_and(Web::takes_text);
        if let Some(win) = self.windows.get(&wid)
            && (win.tabs.iter().any(|t| t.rename.is_some()) || win.sidebar.edit.is_some() || win.git.editing() || address)
        {
            if let Some(caret) = win.chrome.as_ref().and_then(|(_, l)| l.caret) {
                win.window.set_ime_cursor_area(
                    PhysicalPosition::new(caret.x, caret.y),
                    PhysicalSize::new(caret.w, caret.h),
                );
            }
            return;
        }
        let (Some(win), Some(pane)) = (self.windows.get(&wid), self.focused(wid)) else {
            return;
        };
        let (col, line) = {
            let guard = pane.term.lock();
            let c = guard.term.cursor();
            (c.col, c.line as i32 + guard.term.display_offset() as i32)
        };
        let m = win.metrics;
        win.window.set_ime_cursor_area(
            PhysicalPosition::new(
                pane.rect.x + col as f32 * m.cell_w,
                pane.rect.y + line as f32 * m.cell_h,
            ),
            PhysicalSize::new(m.cell_w, m.cell_h),
        );
    }

    fn chrome_key(&self, win: &Win) -> ChromeKey {
        let focus = win.tabs.get(win.active).map(|t| t.focus);
        let pane = focus.and_then(|id| self.panes.get(&id));
        // A web pane has no shell for the status bar to tell of.
        let shell = pane.filter(|p| p.web.is_none());
        let dim = self.config.glass.dim_inactive;
        let active_kind = win.tabs.get(win.active).map_or(groups::Kind::Session, |t| self.tab_kind(t));
        ChromeKey {
            width: win.size.width as f32,
            height: win.size.height as f32,
            scale: win.scale(),
            focused: win.focused,
            tabs: win
                .tabs
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let kind = self.tab_kind(t);
                    let first = t.tree.ids().first().and_then(|id| self.panes.get(id));
                    let file = kind == groups::Kind::File;
                    ui::TabInfo {
                        title: self.tab_title(t),
                        active: i == win.active,
                        edit: t.rename.as_ref().map(tabs::Rename::view),
                        kind,
                        failed: !file && self.panes.get(&t.focus).is_some_and(|p| p.commands.failed()),
                        modified: file && first.is_some_and(|p| p.modified && !p.ended),
                        tag: first.and_then(|p| p.file.as_deref()).filter(|_| file).map(file_badge).unwrap_or_default(),
                        previewing: file && first.is_some_and(|p| p.preview.is_some()),
                        badge: webpanes::badge(
                            t.tree.ids().iter().filter_map(|id| self.panes.get(id)?.web.as_ref()).map(|w| w.page.view()),
                        ),
                    }
                })
                .collect(),
            status: StatusKey {
                branch: shell.and_then(|p| p.git.branch.clone()),
                changed: shell.map_or(0, |p| p.git.changed),
                process: shell
                    .and_then(|p| p.git.process.as_deref())
                    .map(status::clean)
                    .filter(|p| !p.is_empty()),
                command: shell
                    .and_then(|p| p.commands.last)
                    .map(|c| (c.label(), c.failed())),
                says: self.says.1.visible(Instant::now()).then(|| self.says.0.clone()),
                segments: shell.map_or_else(Vec::new, |p| p.segments.texts()),
                cols: shell.map_or(0, |p| p.grid.0),
                lines: shell.map_or(0, |p| p.grid.1),
                pane_count: win.rects.len(),
                glass: self
                    .glass_flash
                    .visible(Instant::now())
                    .then_some((self.glass.fill, self.glass.blur)),
                frame_ms: win.frame_shown,
            },
            // Without dimming every pane is drawn like the focused one.
            panes: win
                .rects
                .iter()
                .map(|&(id, r)| {
                    let pane = self.panes.get(&id);
                    // Only a file with a source to go back to has the chip.
                    let chip = pane
                        .and_then(|p| p.previewable().filter(|(k, _)| k.has_source()).map(|_| p.preview.is_some()));
                    let web = pane.and_then(|p| p.web.as_ref()).map(|w| (id, w.rev, Some(id) == focus, Some(id) == focus && !win.keys_elsewhere()));
                    (r, !dim || Some(id) == focus, chip, web)
                })
                .collect(),
            finder: win.finder.as_ref().map(|f| (f.rev, f.selected, f.scroll)),
            history: win.history.as_ref().map(|h| (h.rev, h.selected, h.scroll)),
            glass: win.glass_open.then_some((self.glass.fill, self.glass.blur)),
            watermark: self.glass.watermark,
            find: win.find.as_ref().and_then(|f| {
                let (_, rect) = win.rects.iter().find(|(id, _)| *id == f.pane)?;
                Some((*rect, f.text(), f.counter()))
            }),
            sidebar: Some(win.sidebar_px()).filter(|&w| w > 0.0).map(|w| {
                let rows = ui::sidebar_rows(win.size.height as f32, win.scale());
                let current = pane.and_then(Pane::editor_file);
                win.sidebar.view(rows, current, w)
            }),
            git: git_key(&win.git, SystemTime::now()),
            hover: win.hover,
            tab_scroll: win.tab_scroll[active_kind.index()],
            reveal_active: win.reveal_active,
            recent: groups::Kind::ALL.map(|k| self.recent_tab(win, k)),
            web: win.tabs.get(win.active).map_or(Some(false), |t| self.webs_of(t).web_chip()),
            popup: win.popup.clone().map(|p| popup::Popup { scroll_px: 0.0, ..p }),
            tip: win.tips.shown().and_then(|hit| {
                let (name, keys) = commands::tip(hit, &self.now(win, self.pane_of(win, hit)))?;
                Some((hit, name.into_owned(), keys))
            }),
            tip_clear: Vec::new(),
        }
    }

    /// The pane a button is about: the one it is in, else the focused one.
    fn pane_of(&self, win: &Win, hit: Hit) -> Option<u64> {
        match hit {
            Hit::WebBack(i) | Hit::WebForward(i) | Hit::WebReload(i) | Hit::WebSystem(i) | Hit::WebClose(i) | Hit::WebEngine(i) | Hit::WebExtra(i, _) => {
                win.rects.get(i).map(|(id, _)| *id)
            }
            _ => win.tabs.get(win.active).map(|t| t.focus),
        }
    }

    /// What names and dims the commands in window `win`, those on a pane
    /// for pane `id`.
    fn now(&self, win: &Win, id: Option<u64>) -> commands::Now {
        let pane = id.and_then(|id| self.panes.get(&id));
        let tab = win.tabs.get(win.active);
        let page = pane.and_then(|p| Some((p.id, p.web.as_ref()?))).map(|(id, web)| commands::PageNow {
            loaded: !web.url().is_empty() && self.browsers.contains_key(&id),
            bookmarked: self.stores.bookmarks.has(web.url()),
            private: web.private(),
            engine: web.engine,
            driven: matches!(web.page.view().driver, browsing::Driver::Agent(_)),
            bigger: tab.and_then(|t| t.bigger(id)),
            list: web.tools.list.as_ref().map(|l| l.shown.kind),
        });
        let on = |key| self.page_for(win, key, false).is_some();
        commands::Now {
            page,
            preview: pane.and_then(|p| p.previewable().filter(|(k, _)| k.has_source()).map(|_| p.preview.is_some())),
            previewing: pane.is_some_and(|p| p.preview.is_some()),
            text: pane.is_some_and(|p| p.web.is_none() && p.preview.is_none()),
            take_over: on(webpanes::PageKey::TakeOver),
            hand_back: on(webpanes::PageKey::HandBack),
            waiting: on(webpanes::PageKey::GoTo),
            engine: self.config.browser.agent_engine,
            tabs: win.tabs.len(),
            sidebar: win.sidebar_px() > 0.0,
            sidebar_keys: win.sidebar_keys(),
            git: win.git.open,
            git_expanded: win.git.expanded,
            watermark: self.glass.watermark,
            fullscreen: win.window.fullscreen().is_some(),
            ..tab.map(|t| self.webs_of(t)).unwrap_or_default()
        }
    }

    /// Of `now`, whether the web pages of `tab` show and can be hidden.
    fn webs_of(&self, tab: &Tab) -> commands::Now {
        let panes = tab.tree.ids();
        let webs = panes.iter().filter(|&&id| self.web(id).is_some()).count();
        let hidden = !tab.hidden().is_empty();
        let web_toggles = webpanes::toggled(hidden, webs, panes.len()) != webpanes::Toggle::Nothing;
        commands::Now { web_shown: webs > 0 && !hidden, web_toggles, ..commands::Now::default() }
    }

    /// Where the native views of the pages and previews of window `wid` lie,
    /// in pixels: they hide what NyX draws there.
    fn native_views(&mut self, wid: WindowId) -> Vec<Rect> {
        let Some(win) = self.windows.get(&wid) else {
            return Vec::new();
        };
        let (s, rects) = (win.scale(), win.rects.clone());
        let mut views = Vec::new();
        for (id, outer) in rects {
            if self.browsers.get(&id).is_some_and(|b| b.visible()) {
                views.extend(self.web_bands(id).map(|(bands, _)| bands.page));
            } else if self.views.get(&id).is_some_and(|v| v.web.visible())
                && let Some(f) = self.panes.get(&id).and_then(|p| previewing::view_frame(outer, p.rect, s))
            {
                let px = |v: f64| v as f32 * s;
                views.push(Rect::new(px(f.x), px(f.y), px(f.w), px(f.h)));
            }
        }
        views
    }

    /// Rebuild the window's chrome layout if any of its inputs changed.
    fn update_chrome(&mut self, wid: WindowId) {
        self.refresh_popup(wid);
        let tip = self.windows.get(&wid).is_some_and(|w| w.tips.shown().is_some());
        let views = if tip { self.native_views(wid) } else { Vec::new() };
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let key = ChromeKey { tip_clear: views, ..self.chrome_key(win) };
        if win.chrome.as_ref().is_some_and(|(old, _)| *old == key) {
            return;
        }
        let tip = key.tip.clone().map(|(hit, name, keys)| ui::TipView { hit, name, keys, views: key.tip_clear.clone() });
        let (Some(gpu), Some(win)) = (self.gpu.as_mut(), self.windows.get(&wid)) else {
            return;
        };
        let s = &key.status;
        let status = ui::StatusInfo {
            branch: s.branch.clone(),
            changed: s.changed,
            process: s.process.clone(),
            command: s.command.clone(),
            says: s.says.clone(),
            segments: s.segments.clone(),
            cols: s.cols,
            lines: s.lines,
            pane_count: s.pane_count,
            glass: s.glass,
            frame_ms: s.frame_ms,
        };
        let panes: Vec<ui::PaneChrome> = key
            .panes
            .iter()
            .map(|&(rect, focused, chip, web)| {
                let web = web.and_then(|(id, _, focused, keys)| {
                    let web = self.panes.get(&id)?.web.as_ref()?;
                    let tab = win.tabs.get(win.active)?;
                    let downloads = downloads_band(&self.downloads, &self.panes, tab, id);
                    let extras = web.extras(&self.stores, self.config.browser.block_ads, tab.bigger(id), downloads);
                    Some(ui::WebChrome { view: web.page.view(), extras, focused, keys })
                });
                ui::PaneChrome { rect, focused, chip, web }
            })
            .collect();
        let rows = ui::finder_rows(key.height, key.scale);
        let finder = key.finder.and(win.finder.as_ref()).map(|f| finder_view(f, rows));
        let history = key.history.and(win.history.as_ref()).map(|h| history_view(h, rows));
        let glass = key.glass.map(|(fill, blur)| ui::GlassView { fill, blur });
        let find = key.find.as_ref().map(|(pane, query, count)| ui::FindView {
            pane: *pane,
            query: query.clone(),
            count: count.clone(),
        });
        let git = key.git.map(|_| win.git.view(key.scale));
        let state = ui::UiState {
            width: key.width,
            height: key.height,
            scale: key.scale,
            window_focused: key.focused,
            tabs: &key.tabs,
            status: &status,
            panes: &panes,
            finder: finder.as_ref(),
            history: history.as_ref(),
            glass: glass.as_ref(),
            find: find.as_ref(),
            watermark: key.watermark,
            sidebar: key.sidebar.as_ref(),
            git: git.as_ref(),
            hover: key.hover,
            tab_scroll: key.tab_scroll,
            reveal_active: key.reveal_active,
            recent: key.recent,
            web: key.web,
            popup: key.popup.as_ref(),
            tip: tip.as_ref(),
        };
        let layout = ui::build(&state, gpu);
        if let Some(win) = self.windows.get_mut(&wid) {
            // Keep where the strip ended up; the key is updated to match so
            // this does not count as a change at the next frame.
            let mut key = key;
            let kind = key.tabs.iter().find(|t| t.active).map_or(groups::Kind::Session, |t| t.kind);
            win.tab_scroll[kind.index()] = layout.tab_scroll;
            win.reveal_active = false;
            key.tab_scroll = layout.tab_scroll;
            key.reveal_active = false;
            let caret = layout.caret.is_some();
            win.chrome = Some((key, layout));
            if caret {
                self.update_ime_area(wid);
            }
        }
    }

    fn draw(&mut self, wid: WindowId) {
        let start = Instant::now();
        self.refresh_find(wid);
        self.sync_sidebar(wid);
        self.update_chrome(wid);
        let chrome = start.elapsed();
        let focus = self.focused_pane(wid);
        let (Some(gpu), Some(win)) = (self.gpu.as_mut(), self.windows.get_mut(&wid)) else {
            return;
        };
        // The chrome can move under a still mouse (a tab closed, the finder
        // scrolled, the Git panel's list read again); keep the hover
        // highlight on what is under it now, and on nothing once the
        // pointer is outside the window.
        win.refresh_hover();
        let Some((_, layout)) = &win.chrome else {
            return;
        };
        // The page of a preview is drawn over its pane by WebKit, and the
        // generated ones are see-through: the text under it is not drawn.
        let covered = !webview::failed();
        let panes = win
            .rects
            .iter()
            .filter_map(|(id, area)| self.panes.get(id).map(|p| (p, *area)))
            .filter(|(p, _)| !(covered && p.preview.is_some()) && p.web.is_none())
            .map(|(p, area)| PaneView {
                id: p.id,
                term: &p.term,
                rect: p.rect,
                area,
                focused: win.focused && Some(p.id) == focus,
                preedit: &p.preedit,
                link: p.hover_link,
                find: win.find.as_ref().filter(|f| f.pane == p.id).map(|f| &f.found),
            })
            .collect();
        let [r, g, b] = self.theme.bg.map(|v| v as f32 / 255.0);
        let scene = Scene {
            clear: [r, g, b, self.glass.fill],
            watermark: layout.watermark,
            under: &layout.under,
            panes,
            over: &layout.over,
            theme: &self.theme,
            font_family: &self.config.font_family,
            ligatures: self.config.ligatures,
            metrics: win.metrics,
        };
        let stats = win.surface.draw(gpu, &scene);
        win.sync_redraw = stats.sync_deadline;
        // A frame not shown is tried again soon (sooner the first times),
        // unless the window is out of sight: it is drawn when it shows.
        win.missed = if stats.presented { 0 } else { win.missed.saturating_add(1) };
        if let Some(at) = retry_at(win.missed, win.occluded, Instant::now()) {
            win.sync_redraw = Some(win.sync_redraw.map_or(at, |d| d.min(at)));
        }
        if stats.presented {
            self.prompts_shown(wid);
        }
        self.sync_previews(wid);
        self.sync_browsers(wid);
        // A view came or went just now: the tip that shows keeps off it.
        let tip = self.windows.get(&wid).and_then(|w| w.chrome.as_ref()).filter(|(key, _)| key.tip.is_some()).map(|(key, _)| key.tip_clear.clone());
        let moved = tip.is_some_and(|clear| clear != self.native_views(wid));
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if moved {
            win.window.request_redraw();
        }
        // CPU time to build and encode the frame, smoothed a little. Shown at
        // the next redraw that happens anyway; never a reason to redraw.
        if stats.presented {
            let ms = (chrome + stats.cpu).as_secs_f32() * 1000.0;
            win.frame_ms = if win.frame_ms > 0.0 {
                win.frame_ms + (ms - win.frame_ms) * 0.25
            } else {
                ms
            };
            if win.frame_shown == 0.0 || win.frame_shown_at.elapsed() >= Duration::from_millis(500) {
                win.frame_shown = (win.frame_ms * 100.0).round() / 100.0;
                win.frame_shown_at = Instant::now();
            }
        }
    }

    /// Recompute cell metrics (font size or scale change). `None` means every window.
    fn refresh_metrics(&mut self, only: Option<WindowId>) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        let mut ids = Vec::new();
        for (id, win) in &mut self.windows {
            if only.is_some_and(|only| only != *id) {
                continue;
            }
            win.metrics = CellMetrics::new(
                gpu,
                &self.config.font_family,
                self.font_size,
                win.window.scale_factor(),
            );
            ids.push(*id);
        }
        for id in ids {
            self.relayout(id);
            self.update_ime_area(id);
            self.redraw(id);
        }
    }

    fn set_glass(&mut self, fill: f32, blur: f32) {
        let glass = Glass {
            fill,
            blur,
            ..self.glass
        }
        .clamped();
        if glass == self.glass {
            return;
        }
        let blur_changed = glass.blur.round() != self.glass.blur.round();
        self.glass = glass;
        self.glass_flash.show(Instant::now(), status::FLASH);
        for win in self.windows.values() {
            if blur_changed {
                set_blur_radius(&win.window, glass.blur);
            }
            win.window.request_redraw();
        }
    }

    /// Current directory of a pane's shell, read now: the last git query can
    /// be up to a second old, from before a `cd`.
    fn pane_cwd(&self, id: u64) -> Option<PathBuf> {
        let pane = self.panes.get(&id)?;
        pane.pty.shell_cwd().or_else(|| pane.git.cwd.clone())
    }

    /// Writes changed glass settings to the config file so they survive a restart.
    fn save_glass(&mut self) {
        if self.saved_glass == self.glass {
            return;
        }
        match config::save_glass(self.glass) {
            Ok(()) => self.saved_glass = self.glass,
            Err(err) => eprintln!("nyx: cannot save glass settings: {err}"),
        }
    }

    /// The status bars say `what` for a moment.
    fn say(&mut self, what: String) {
        self.says.0 = what;
        self.says.1.show(Instant::now(), status::SAID);
        for win in self.windows.values() {
            win.window.request_redraw();
        }
    }

    /// Agents open their next new page in the other engine, from now on and
    /// after a restart. A page that is there stays as it is.
    fn switch_engine(&mut self) {
        use browsing::Engine;
        let to = if self.config.browser.agent_engine == Engine::WebKit { Engine::Chrome } else { Engine::WebKit };
        self.config.browser.agent_engine = to;
        let how = if to == Engine::Chrome { ", where they act without asking you" } else { ", where they ask you first" };
        let mut says = format!("Agents open new pages in {}{how}", to.name());
        if let Err(err) = config::save_agent_engine(to) {
            eprintln!("nyx: cannot save the engine of agents: {err}");
            says.push_str(" (until NyX quits: the config file was not changed)");
        }
        self.say(says);
    }

    fn request_git(&mut self, id: u64) {
        // Once the program has ended its pid may name another process,
        // whose job, cwd and branch must not show as the pane's.
        if let Some(pane) = self.panes.get_mut(&id)
            && !pane.ended
            && pane.git_requests.want()
        {
            self.send_git(id);
        }
    }

    /// Send the request `GitRequests` has just marked in flight.
    fn send_git(&mut self, id: u64) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        match pane.pty.live_shell_pid().filter(|_| !pane.ended) {
            Some(pid) => {
                let _ = self.git.send(GitRequest { pane: id, pid });
            }
            None => pane.git_requests = GitRequests::default(),
        }
    }
}

/// Terminal events, commands and keyboard.
impl App {
    fn clipboard_text(&mut self) -> String {
        let Some(clipboard) = self.clipboard.as_mut() else {
            return String::new();
        };
        clipboard.get_text().unwrap_or_default()
    }

    /// Paste `text` into the focused pane of `wid`, as ⌘V does: bracketed
    /// when its program asked for it, at the bottom of its screen.
    fn paste(&mut self, wid: WindowId, text: &str) {
        if let Some(pane) = self.focused(wid).filter(|p| p.web.is_none())
            && !text.is_empty()
        {
            let mode = {
                let mut guard = pane.term.lock();
                let term = &mut guard.term;
                term.scroll_display(Scroll::Bottom);
                term.clear_selection();
                term.mode()
            };
            pane.write(input::paste(text, mode));
            self.redraw(wid);
        }
    }

    fn set_clipboard(&mut self, text: String) {
        if let Some(clipboard) = self.clipboard.as_mut()
            && let Err(err) = clipboard.set_text(text)
        {
            eprintln!("nyx: clipboard: {err}");
        }
    }

    fn pty_event(&mut self, event_loop: &ActiveEventLoop, id: u64, event: nyx_pty::Event) {
        match event {
            // Sent after the last of the child's output was parsed.
            nyx_pty::Event::Exit(status) => {
                // A web pane does not need its program: the page stays.
                if self.panes.get(&id).is_some_and(|p| p.web.is_some()) {
                    return;
                }
                let pane = match self.panes.get_mut(&id) {
                    Some(pane) => Some(pane),
                    None => self.prespawned.as_mut().filter(|p| p.id == id),
                };
                // An editor quit cleanly closes its tab however soon.
                let clean = status.is_some_and(|s| s.success());
                match pane {
                    Some(pane) if !pane.ended && pane.started.elapsed() < EARLY_EXIT && !(pane.editor.is_some() && clean) => {
                        end_pane(pane, &exit_notice(status));
                        let wid = pane.window;
                        self.redraw(wid);
                        self.leave_pages(&[id]);
                    }
                    _ => self.close_pane(event_loop, id),
                }
                self.drive_closing(event_loop);
            }
            nyx_pty::Event::Wakeup => {
                self.pane_output(id);
                if self.closing.as_ref().is_some_and(|c| c.current() == Some(id)) {
                    self.drive_closing(event_loop);
                }
            }
        }
    }

    /// New output was parsed: redraw, and act on what the terminal reported.
    fn pane_output(&mut self, id: u64) {
        let Some(pane) = self.panes.get(&id) else {
            return;
        };
        startup::mark_once("first shell output");
        let wid = pane.window;
        // Collecting an empty drain does not allocate.
        let (events, editing): (Vec<nyx_vt::Event>, bool) = {
            let mut guard = pane.term.lock();
            let editing = input::editor_mode(guard.term.mode());
            (guard.term.drain_events().collect(), editing)
        };
        let unknown_cwd = pane.cwd.is_none();
        if pane.editing != editing {
            if let Some(pane) = self.panes.get_mut(&id) {
                pane.editing = editing;
                // An editor started or left: what was known is not about it.
                forget_editor(pane);
            }
            self.tab_title_changed(id);
        }
        let mut hover = false;
        if let Some(win) = self.windows.get(&wid)
            && win.rects.iter().any(|(p, _)| *p == id)
        {
            win.window.request_redraw();
            // The text under the pointer may have changed: underline the
            // link there now, only while Cmd is held.
            hover = win.mods.super_key();
        }
        if hover {
            self.update_link_hover(wid);
        }
        // New text: search it again at the next frame.
        if let Some(find) = self.windows.get_mut(&wid).and_then(|w| w.find.as_mut())
            && find.pane == id
        {
            find.stale = true;
        }
        if self.focused_pane(wid) == Some(id) {
            self.request_git(id);
        }
        // A prompt (OSC 133) or a directory report (OSC 7) may follow a
        // `cd`: read the directory now rather than wait for the lookup.
        let mut read_cwd = unknown_cwd;
        let failed = self.panes.get(&id).map(|p| p.commands.failed());
        let last_finish = events.iter().rposition(|e| matches!(e, nyx_vt::Event::CommandFinished { .. }));
        for (i, event) in events.into_iter().enumerate() {
            match event {
                nyx_vt::Event::CwdChanged(_) => read_cwd = true,
                nyx_vt::Event::Title(title) => self.set_pane_title(id, Some(title)),
                nyx_vt::Event::ResetTitle => self.set_pane_title(id, None),
                nyx_vt::Event::ClipboardStore { text, .. } => self.set_clipboard(text),
                nyx_vt::Event::Bell => {
                    // Bounce the Dock icon once, only when nobody is looking.
                    if let Some(win) = self.windows.get(&wid)
                        && !win.focused
                    {
                        win.window
                            .request_user_attention(Some(UserAttentionType::Informational));
                    }
                }
                nyx_vt::Event::CommandStarted { abs_row } => {
                    if let Some(pane) = self.panes.get_mut(&id) {
                        pane.commands.started(Instant::now());
                        forget_editor(pane);
                        let finished = last_finish.is_some_and(|f| f > i);
                        let cwd = pane.pty.shell_cwd();
                        // With `ssh` in front, a command of the shell over
                        // there: inside the remote block.
                        let remote = pane.pty.live_shell_pid().is_some_and(git::foreground_remote);
                        if remote {
                            pane.blocks.saw_remote();
                        }
                        paths::command_started(&mut pane.blocks, &pane.term.lock().term, cwd, abs_row, finished);
                        if remote {
                            pane.blocks.saw_remote();
                        }
                    }
                }
                nyx_vt::Event::CommandFinished { exit } => {
                    if let Some(pane) = self.panes.get_mut(&id) {
                        pane.commands.finished(exit, Instant::now());
                        forget_editor(pane);
                        let remote = pane.pty.live_shell_pid().is_some_and(git::foreground_remote);
                        pane.blocks.ended(remote);
                        pane.segments.command_finished();
                        if std::mem::take(&mut pane.title_by_job) {
                            self.tab_title_changed(id);
                        }
                    }
                    read_cwd = true;
                    // Back at the prompt: what the command did shows in the
                    // Git panel.
                    if self.focused_pane(wid) == Some(id)
                        && let Some(win) = self.windows.get_mut(&wid)
                    {
                        win.git.refresh();
                    }
                }
                nyx_vt::Event::UserVar { name, value } if name == session::MODIFIED_VAR => {
                    // As for the file: only NyX's own editor says it has
                    // unsaved changes; any program may clear it.
                    if !session::edit_var_taken(&value, editing, editing && !value.is_empty() && self.own_editor(id)) {
                        continue;
                    }
                    if let Some(pane) = self.panes.get_mut(&id)
                        && pane.modified != !value.is_empty()
                    {
                        pane.modified = !value.is_empty();
                        // Saved: a preview shows what was saved.
                        if !pane.modified && pane.preview.is_some() {
                            self.render_preview(id);
                        }
                        self.redraw(wid);
                    }
                }
                nyx_vt::Event::UserVar { name, value } if name == session::FILE_VAR || name == session::POS_VAR => {
                    // Only NyX's own editor says which file to open at the
                    // next start; any program may clear it.
                    if !session::edit_var_taken(&value, editing, editing && !value.is_empty() && self.own_editor(id)) {
                        continue;
                    }
                    if let Some(pane) = self.panes.get_mut(&id) {
                        if name == session::FILE_VAR {
                            pane.edit_file = Some(PathBuf::from(value)).filter(|f| f.is_absolute());
                            pane.edit_pos = None;
                        } else {
                            pane.edit_pos = session::parse_pos(&value);
                        }
                        self.mark_session();
                    }
                }
                nyx_vt::Event::UserVar { name, value } if name == closing::ASKING_VAR => {
                    if let Some(pane) = self.panes.get_mut(&id) {
                        pane.asking = editing && !value.is_empty();
                    }
                }
                nyx_vt::Event::UserVar { name, value } => {
                    if let Some(pane) = self.panes.get_mut(&id) {
                        let running = pane.commands.running();
                        pane.segments.set_var(&name, &value, running);
                    }
                }
                nyx_vt::Event::ClipboardLoad {
                    clipboard,
                    terminator,
                } => {
                    let text = self.clipboard_text();
                    if let Some(pane) = self.panes.get(&id) {
                        let mut term = pane.term.lock();
                        term.term.clipboard_reply(clipboard, &text, terminator);
                        term.flush_replies();
                    }
                }
                // The redraw requested above covers the end of a
                // synchronized update and colour changes.
                _ => {}
            }
        }
        // A command failed or started in a tab's focused pane: its dot
        // changes colour, in the background too.
        if self.panes.get(&id).map(|p| p.commands.failed()) != failed
            && self.windows.get(&wid).is_some_and(|w| w.tabs.iter().any(|t| t.focus == id))
        {
            self.redraw(wid);
        }
        if read_cwd {
            self.refresh_cwd(id);
        }
    }

    /// Read the directory of pane `id`'s shell now, for the tab title.
    fn refresh_cwd(&mut self, id: u64) {
        let Some(pane) = self.panes.get(&id).filter(|p| !p.ended) else {
            return;
        };
        let cwd = pane.pty.shell_cwd();
        self.set_cwd(id, cwd);
    }

    /// The directory of pane `id`'s shell is `cwd` (if known).
    fn set_cwd(&mut self, id: u64, cwd: Option<PathBuf>) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        if cwd.is_none() || pane.cwd == cwd {
            return;
        }
        pane.cwd = cwd;
        self.tab_title_changed(id);
    }

    /// Something a tab title is made of changed in pane `id`: when the pane
    /// names its tab, redraw the tab strip and update the window title.
    fn tab_title_changed(&mut self, id: u64) {
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        if let Some(win) = self.windows.get(&wid)
            && win.tabs.iter().any(|t| t.focus == id)
        {
            win.window.request_redraw();
            self.sync_title(wid);
        }
    }

    /// A segment from `nyx segment`: applied as if the pane had written the
    /// user variable itself. Unknown panes (closed since) are ignored.
    fn set_segment(&mut self, segment: instance::Segment) {
        let id = segment.pane;
        let pane = match self.panes.get_mut(&id) {
            Some(pane) => pane,
            // The early shell, before it joins a window.
            None => match self.prespawned.as_mut() {
                Some(pane) if pane.id == id => pane,
                _ => return,
            },
        };
        let running = pane.commands.running();
        let name = format!("{}{}", status::PREFIX, segment.key);
        if pane.segments.set_var(&name, &segment.text, running)
            && let Some(win) = self.windows.get(&pane.window)
        {
            win.window.request_redraw();
        }
    }

    fn set_pane_title(&mut self, id: u64, title: Option<String>) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        // A title set while a job runs (vim, ssh) names the tab while that
        // job runs; one the shell sets at its prompt does not.
        let by_job = title.is_some() && !pane.ended && pane.pty.live_shell_pid().and_then(git::foreground_job).is_some();
        if pane.title == title && pane.title_by_job == by_job {
            return;
        }
        pane.title = title;
        pane.title_by_job = by_job;
        self.tab_title_changed(id);
    }

    fn git_result(&mut self, id: u64, info: GitInfo) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        // Output that came while this request was out may have changed
        // the directory or the job after the worker looked: ask once more.
        if pane.git_requests.done() {
            self.send_git(id);
        }
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        // The paths in what a program on another machine prints are not
        // here; a sighting from before the last command started is old news.
        if let Some(at) = info.remote_at {
            pane.blocks.saw_remote_at(at);
        }
        if pane.git == info {
            return;
        }
        // A `cd`: worth saving, and found without polling.
        let moved = pane.git.cwd != info.cwd;
        // The job that set the title has ended.
        let job_ended = info.process.is_none() && std::mem::take(&mut pane.title_by_job);
        let cwd = info.cwd.clone();
        let files_changed = pane.git.files != info.files;
        pane.git = info;
        let wid = pane.window;
        if moved {
            self.mark_session();
        }
        self.set_cwd(id, cwd);
        if job_ended {
            self.tab_title_changed(id);
        }
        if self.focused_pane(wid) == Some(id) {
            // Files came or went, likely: the sidebar looks at once, and the
            // Git panel reads the status again.
            if files_changed && let Some(win) = self.windows.get_mut(&wid) {
                win.sidebar.refresh_at = Some(Instant::now());
                win.git.refresh();
            }
            self.redraw(wid);
        }
    }

    fn run(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, action: Action) {
        if let Some(id) = self.focused(wid).filter(|p| p.web.is_some()).map(|p| p.id) {
            // From the sidebar or the Git panel; the pane's own keys come to
            // `web_key`.
            if action.searches() {
                self.give_keys_to_pane(wid);
                self.web_find(id);
                return;
            }
            if webpanes::acts_on_text(action) {
                return;
            }
        }
        // The search field gets the keys: the Git panel lets go of them,
        // or what is typed there would go to the panel; nor does the panel
        // hide the field (expanded, or over the panes).
        let searched = action.searches() && self.focused_pane(wid).is_some();
        if searched {
            self.git_lets_go(wid, true);
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let (count, active) = (win.tabs.len(), win.active);
        match action {
            Action::NewTab => {
                let cwd = self.focused_pane(wid).and_then(|id| self.pane_cwd(id));
                if let Err(err) = self.add_tab(wid, cwd) {
                    eprintln!("nyx: cannot open tab: {err}");
                }
            }
            Action::NewWindow => self.open_window(event_loop, None),
            Action::SplitRight => self.split(wid, Split::Right),
            Action::SplitDown => self.split(wid, Split::Down),
            Action::ClosePane => {
                if let Some(id) = self.focused_pane(wid) {
                    self.ask_close_pane(event_loop, id);
                }
            }
            Action::Quit => self.quit(event_loop),
            Action::NextTab => self.select_tab(wid, (active + 1) % count.max(1)),
            Action::PrevTab => self.select_tab(wid, (active + count.max(1) - 1) % count.max(1)),
            Action::SelectTab(index) => self.select_tab(wid, index),
            // Cmd+9 is the last tab, as in browsers.
            Action::LastTab => self.select_tab(wid, count.saturating_sub(1)),
            Action::Focus(dir) => self.move_focus(wid, dir),
            Action::ClearScrollback => {
                if let Some(pane) = self.focused(wid) {
                    pane.term.lock().clear_scrollback();
                    pane.write(&b"\x0c"[..]);
                    self.redraw(wid);
                }
            }
            Action::Copy => {
                let text = self
                    .focused(wid)
                    .and_then(|p| p.term.lock().term.selection_to_string());
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    self.set_clipboard(text);
                }
            }
            Action::Paste => {
                let text = self.clipboard_text();
                self.paste(wid, &text);
            }
            Action::FontBigger => {
                self.font_size = (self.font_size + 1.0).min(72.0);
                self.refresh_metrics(None);
            }
            Action::FontSmaller => {
                self.font_size = (self.font_size - 1.0).max(6.0);
                self.refresh_metrics(None);
            }
            Action::FontReset => {
                self.font_size = self.config.font_size;
                self.refresh_metrics(None);
            }
            Action::ToggleWatermark => {
                self.glass.watermark = !self.glass.watermark;
                self.save_glass();
                for win in self.windows.values() {
                    win.window.request_redraw();
                }
            }
            Action::ToggleGlass => {
                self.drop_menus(wid);
                let focus = self.focused_pane(wid);
                self.end_composition(wid, focus);
                let Some(win) = self.windows.get_mut(&wid) else {
                    return;
                };
                win.glass_open = !win.glass_open;
                win.finder = None;
                win.history = None;
                win.window.request_redraw();
            }
            Action::ToggleFinder => self.toggle_finder(wid, finder::Mode::Files),
            Action::SearchFiles => self.toggle_finder(wid, finder::Mode::Text),
            Action::ToggleHistory => self.toggle_history(wid),
            Action::RenameTab => self.start_rename(wid),
            Action::ToggleSidebar => self.toggle_sidebar(wid),
            Action::FocusSidebar => self.focus_sidebar(wid),
            Action::ToggleGit => self.toggle_git(wid),
            Action::ExpandGit => self.expand_git(wid),
            Action::SelectAll => {
                if let Some(pane) = self.focused(wid) {
                    let mut guard = pane.term.lock();
                    let term = &mut guard.term;
                    match find::select_all_range(term) {
                        Some((first, last)) => {
                            term.start_selection(SelectionKind::Lines, first, Side::Left);
                            term.update_selection(last, Side::Right);
                        }
                        None => term.clear_selection(),
                    }
                    drop(guard);
                    self.redraw(wid);
                }
            }
            Action::ScrollTop => self.scroll_focused(wid, Scroll::Top),
            Action::ScrollBottom => self.scroll_focused(wid, Scroll::Bottom),
            Action::ScrollPageUp => self.scroll_focused(wid, Scroll::PageUp),
            Action::ScrollPageDown => self.scroll_focused(wid, Scroll::PageDown),
            Action::PromptPrev | Action::PromptNext => {
                if let Some(pane) = self.focused(wid) {
                    let mut guard = pane.term.lock();
                    let term = &mut guard.term;
                    if let Some(offset) = find::prompt_offset(term, action == Action::PromptPrev) {
                        let delta = offset as i32 - term.display_offset() as i32;
                        term.scroll_display(Scroll::Delta(delta));
                    }
                    drop(guard);
                    self.redraw(wid);
                }
            }
            Action::ToggleFullscreen => {
                let full = win.window.fullscreen().is_some();
                if !full {
                    win.note_windowed_frame();
                }
                win.window
                    .set_fullscreen(if full { None } else { Some(Fullscreen::Borderless(None)) });
            }
            Action::Find => self.open_find(wid),
            Action::FindNext | Action::FindPrev => {
                if win.find.is_none() {
                    self.open_find(wid);
                } else {
                    self.find_step(wid, action == Action::FindNext);
                }
            }
            Action::TogglePreview => {
                if let Some(id) = self.focused_pane(wid) {
                    self.toggle_preview(id);
                }
            }
            // Only a preview and a web page reload (see `preview_key` and
            // `web_key`).
            Action::Reload => {}
            Action::WebPage => match self.focused(wid).filter(|p| p.web.is_some()).map(|p| p.id) {
                Some(id) => {
                    // From the sidebar or the Git panel: what is typed goes
                    // to the address now.
                    self.give_keys_to_pane(wid);
                    self.edit_address(id);
                }
                None => {
                    self.open_web_tab(wid, PERSONS, None, true);
                }
            },
            Action::ChromePage => {
                self.give_keys_to_pane(wid);
                self.open_web_tab(wid, (browsing::Profile::Person, browsing::Engine::Chrome), None, true);
            }
            Action::SwitchEngine => self.switch_engine(),
            Action::ToggleWebPanes => self.toggle_web_panes(wid),
            Action::PrivateTab => {
                self.give_keys_to_pane(wid);
                self.open_web_tab(wid, (browsing::Profile::Private, browsing::Engine::WebKit), None, true);
            }
            Action::WebHistory => self.web_list(wid, ui::webextras::ListKind::History),
            Action::Bookmarks => self.web_list(wid, ui::webextras::ListKind::Bookmarks),
            Action::Downloads => self.web_list(wid, ui::webextras::ListKind::Downloads),
            Action::TakeOver | Action::HandBack | Action::WaitingPage => {
                let key = match action {
                    Action::TakeOver => webpanes::PageKey::TakeOver,
                    Action::HandBack => webpanes::PageKey::HandBack,
                    _ => webpanes::PageKey::GoTo,
                };
                if let Some((key, id)) = self.windows.get(&wid).and_then(|win| self.page_for(win, key, false)) {
                    self.act_on_page(key, id);
                }
            }
            Action::Bookmark
            | Action::PageSource
            | Action::Inspect
            | Action::Print
            | Action::Bigger
            | Action::WebBack
            | Action::WebForward
            | Action::SystemBrowser => {
                let Some(id) = self.focused(wid).filter(|p| p.web.is_some()).map(|p| p.id) else {
                    return;
                };
                match action {
                    Action::Bookmark => self.bookmark_page(id),
                    Action::PageSource => self.ask_source(id),
                    Action::Inspect => self.inspect_page(id),
                    Action::Print => self.print_page(id),
                    Action::WebBack => self.web_back(event_loop, id),
                    Action::WebForward => self.web_forward(id),
                    Action::SystemBrowser => self.on_page(id, |page, _| page.open_system()),
                    _ => self.toggle_bigger(wid, id),
                }
            }
        }
    }

    /// Runs `action` as the menu names it, whatever has the focus: some keys
    /// do something else in a web pane.
    fn choose(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, action: Action) {
        let focused = self.focused(wid).map(|p| (p.id, p.web.is_some(), p.preview.is_some()));
        match (action, focused) {
            // ⌘L edits the address there.
            (Action::WebPage, _) => {
                self.give_keys_to_pane(wid);
                self.open_web_tab(wid, PERSONS, None, true);
            }
            (Action::Reload, Some((id, true, _))) => {
                // As its button does.
                self.cancel_address(id);
                self.close_web_list(id);
                self.on_page(id, |page, _| page.reload());
            }
            (Action::Reload, Some((id, _, true))) => self.render_preview(id),
            _ => self.run(event_loop, wid, action),
        }
    }

    /// Scroll an overflowing tab strip by `delta` tabs of the active
    /// group, which may take the active tab out of view. The layout clamps
    /// the result.
    fn scroll_tabs(&mut self, wid: WindowId, delta: i32) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let Some(kind) = win.tabs.get(win.active).map(|t| self.tab_kind(t)) else {
            return;
        };
        let count = win.tabs.iter().filter(|t| self.tab_kind(t) == kind).count();
        if let Some(win) = self.windows.get_mut(&wid) {
            let max = count.saturating_sub(1) as i64;
            let scroll = &mut win.tab_scroll[kind.index()];
            let to = (*scroll as i64 + delta as i64).clamp(0, max) as usize;
            if to != *scroll {
                *scroll = to;
                win.reveal_active = false;
                win.window.request_redraw();
            }
        }
    }

    fn select_tab(&mut self, wid: WindowId, index: usize) {
        let before = self.focused_pane(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if index == win.active {
            // Already active, maybe scrolled out of the tab strip.
            win.reveal_active = true;
            win.window.request_redraw();
            return;
        }
        if index >= win.tabs.len() {
            return;
        }
        win.active = index;
        self.after_focus(wid, before);
    }

    /// Every window's tabs for a `tabs` request: windows from front to
    /// back, titles as the tab bar shows them. Windows not on screen yet
    /// have no number and are left out.
    fn tab_list(&self) -> Vec<instance::TabEntry> {
        let mut wins: Vec<&Win> = self.windows.values().collect();
        wins.sort_by_key(|w| std::cmp::Reverse(w.recency()));
        let mut list = Vec::new();
        for win in wins {
            let Some(number) = listed_number(&win.window) else {
                continue;
            };
            for (index, tab) in win.tabs.iter().enumerate() {
                list.push(instance::TabEntry {
                    window: number,
                    index,
                    selected: index == win.active,
                    title: self.listed_title(tab),
                    kind: self.tab_kind(tab).name(),
                    id: tab.id,
                });
            }
        }
        list
    }

    /// A `tab` request: select the tab as a click on it does, without
    /// bringing its window forward.
    fn select_numbered_tab(&mut self, select: instance::SelectTab) -> Result<(), String> {
        let (wid, index) = match select {
            instance::SelectTab::At { window, index } => {
                let (&wid, win) = self
                    .windows
                    .iter()
                    .find(|(_, w)| listed_number(&w.window) == Some(window))
                    .ok_or_else(|| format!("no window {window}"))?;
                if index >= win.tabs.len() {
                    return Err(format!("no tab {index} in window {window}"));
                }
                (wid, index)
            }
            // Only listed windows, as `tabs` lists them.
            instance::SelectTab::Id(id) => self
                .windows
                .iter()
                .filter(|(_, w)| listed_number(&w.window).is_some())
                .find_map(|(&wid, w)| w.tabs.iter().position(|t| t.id == id).map(|i| (wid, i)))
                .ok_or_else(|| format!("no tab with id {id}"))?,
        };
        self.select_tab(wid, index);
        Ok(())
    }

    fn focus_pane(&mut self, wid: WindowId, id: u64) {
        let before = self.focused_pane(wid);
        if before == Some(id) {
            return;
        }
        if let Some(win) = self.windows.get_mut(&wid)
            && let Some(tab) = win.tabs.get_mut(win.active)
            && tab.tree.contains(id)
        {
            tab.focus = id;
            self.after_focus(wid, before);
        }
    }

    fn move_focus(&mut self, wid: WindowId, dir: Dir) {
        // The panes behind one that fills the tab are there to go to.
        if let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.get_mut(w.active))
            && tab.bigger.take().is_some()
        {
            self.relayout(wid);
        }
        let (Some(win), Some(from)) = (self.windows.get(&wid), self.focused_pane(wid)) else {
            return;
        };
        if let Some(to) = panes::neighbor(&win.rects, from, dir) {
            self.focus_pane(wid, to);
        }
    }

    /// Key presses only. Text from an input method, including the key that
    /// ended a word, arrives as `Ime::Commit` (see `vendor/winit`).
    fn keyboard(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: KeyEvent) {
        if event.state == ElementState::Pressed
            && let Some(win) = self.windows.get_mut(&wid)
        {
            win.drop_tip();
            let modifier = matches!(
                event.logical_key,
                Key::Named(NamedKey::Shift | NamedKey::Control | NamedKey::Alt | NamedKey::Super | NamedKey::Meta | NamedKey::CapsLock | NamedKey::Fn)
            );
            if !modifier && !self.held.key(event.repeat, win.mods.super_key(), win.taker(event.logical_key == Key::Named(NamedKey::Escape))) {
                return;
            }
        }
        // A pane whose program ended early closes on any key but Cmd
        // shortcuts and modifiers alone. While the finder, the history or
        // the search field is open, keys drive that instead; the glass popover takes
        // only Escape, so other keys still close the pane.
        if event.state == ElementState::Pressed
            && !self.windows.get(&wid).is_some_and(|w| {
                w.mods.super_key()
                    || w.finder.is_some()
                    || w.history.is_some()
                    || w.tabs.iter().any(|t| t.rename.is_some())
                    || (w.glass_open && event.logical_key == Key::Named(NamedKey::Escape))
                    || w.find.is_some()
                    || w.sidebar_keys()
                    || w.git_keys()
                    || w.menu_open()
                    || w.sidebar.edit.is_some()
            })
            && !matches!(
                event.logical_key,
                Key::Named(NamedKey::Shift | NamedKey::Control | NamedKey::Alt | NamedKey::Super | NamedKey::Meta | NamedKey::CapsLock | NamedKey::Fn)
            )
            && let Some(id) = self.focused(wid).filter(|p| p.ended).map(|p| p.id)
        {
            self.close_pane(event_loop, id);
            return;
        }
        if event.state == ElementState::Pressed {
            self.key(event_loop, wid, event);
        }
    }

    fn key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: KeyEvent) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let mods = win.mods;
        // From anywhere in the window: taking a page over cannot wait for a
        // field to be closed.
        if self.any_page_key(wid, &event, mods) {
            return;
        }
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        if win.tabs.iter().any(|t| t.rename.is_some()) {
            self.rename_key(event_loop, wid, &event);
            return;
        }
        if win.popup.is_some() {
            self.popup_key(event_loop, wid, event);
            return;
        }
        if win.sidebar.menu.is_some() {
            self.menu_key(event_loop, wid, &event);
            return;
        }
        if win.sidebar.edit.is_some() {
            self.field_key(event_loop, wid, &event);
            return;
        }
        if win.finder.is_some() {
            self.finder_key(event_loop, wid, &event);
            return;
        }
        if win.history.is_some() {
            self.history_key(event_loop, wid, &event);
            return;
        }
        if win.glass_open && event.logical_key == Key::Named(NamedKey::Escape) {
            let win = self.windows.get_mut(&wid).unwrap();
            win.glass_open = false;
            win.window.request_redraw();
            return;
        }
        if win.git_keys() {
            self.git_key(event_loop, wid, &event);
            return;
        }
        if win.sidebar_keys() {
            self.sidebar_key(event_loop, wid, &event);
            return;
        }
        if let Some(find) = &win.find {
            if Some(find.pane) == self.focused_pane(wid) {
                self.find_key(event_loop, wid, &event);
                return;
            }
            // Its pane went away: the keys go where they would without it.
            self.close_find(wid);
        }
        // A preview takes the keys; none reaches the program under it.
        if let Some(id) = self.focused(wid).filter(|p| p.preview.is_some()).map(|p| p.id) {
            self.preview_key(event_loop, wid, id, &event, mods);
            return;
        }
        // So does a web pane, for what its page does not have.
        if let Some(id) = self.focused(wid).filter(|p| p.web.is_some()).map(|p| p.id) {
            self.web_key(event_loop, wid, id, &event, mods);
            return;
        }
        // An editor that asked for them (?5522) gets ⌘S, ⌘Z, ⌘/⌥ arrows
        // and the like as keys instead of NyX's actions. Not once its
        // program has ended: ⌘W then closes the pane.
        let shortcut = input::shortcut_key(&event, mods);
        if let Some(pane) = self.focused(wid).filter(|p| !p.ended)
            && let Some(bytes) = input::editor_key(pane.mode(), &event.logical_key, shortcut.as_deref(), mods)
        {
            // Held down, ⌘W would close editor after editor and ⌘/ toggle
            // back and forth: only moves, deletes and undo repeat.
            if !event.repeat || input::editor_key_repeats(&event.logical_key, shortcut.as_deref()) {
                self.send_to_editor(wid, bytes);
            }
            return;
        }
        // Cmd+Left, Cmd+Backspace and the like edit the line: they go to
        // the shell through `encode_key` below, not to a command.
        if mods.super_key() && input::editing_key(&event.logical_key, mods).is_none() {
            if let Some(action) = cmd_action(&event, mods) {
                self.run(event_loop, wid, action);
            }
            return;
        }

        let Some(pane) = self.focused(wid) else {
            return;
        };
        let mode = pane.mode();
        // Shift+PageUp/Home/End scroll back, but not in a full-screen program
        // or an editor (?5522), which take them as keys.
        if mods.shift_key() && !mode.intersects(TermMode::ALT_SCREEN | TermMode::EDITOR) {
            let scroll = match event.logical_key {
                Key::Named(NamedKey::PageUp) => Some(Scroll::PageUp),
                Key::Named(NamedKey::PageDown) => Some(Scroll::PageDown),
                Key::Named(NamedKey::Home) => Some(Scroll::Top),
                Key::Named(NamedKey::End) => Some(Scroll::Bottom),
                _ => None,
            };
            if let Some(scroll) = scroll {
                pane.term.lock().term.scroll_display(scroll);
                self.redraw(wid);
                return;
            }
        }

        if let Some(bytes) = input::encode_key(&event, mods, mode, self.config.option_as_alt) {
            {
                let mut guard = pane.term.lock();
                guard.term.scroll_display(Scroll::Bottom);
                guard.term.clear_selection();
            }
            pane.write(bytes);
            self.redraw(wid);
        }
    }

    /// Send `bytes` from `editor_key` to the focused pane of `wid`.
    fn send_to_editor(&mut self, wid: WindowId, bytes: Vec<u8>) {
        if let Some(pane) = self.focused(wid) {
            {
                let mut guard = pane.term.lock();
                guard.term.scroll_display(Scroll::Bottom);
                guard.term.clear_selection();
            }
            pane.write(bytes);
            self.redraw(wid);
        }
    }

    /// What a ⌘ key typed while a field over the panes (the finder, the
    /// search field, a tab's name) or the sidebar has the keys sends the
    /// editor in the focused pane of `wid`, when it goes to the editor:
    /// only ⌘S, ⌘W, ⌘F and ⌘G (`input::FIELD_PASSES`), which close the
    /// field and go on to the editor. The editing keys (⌘A, ⌘C, ⌘X, ⌘Z
    /// and the like) stay with the field, or do nothing there; ⌘ with a
    /// named key (arrows, Backspace) is left to the field, and so is a
    /// repeat.
    fn editor_takes(&self, wid: WindowId, event: &KeyEvent) -> Option<Vec<u8>> {
        let mods = self.windows.get(&wid)?.mods;
        if event.repeat || !mods.super_key() || matches!(event.logical_key, Key::Named(_)) {
            return None;
        }
        let shortcut = input::shortcut_key(event, mods)?;
        if !input::field_passes(&shortcut) {
            return None;
        }
        let pane = self.focused(wid).filter(|p| !p.ended)?;
        input::editor_key(pane.mode(), &event.logical_key, Some(&shortcut), mods)
    }

    /// Whether the focused pane of `wid` runs an editor (?5522).
    fn focused_in_editor(&self, wid: WindowId) -> bool {
        self.focused(wid).is_some_and(|p| !p.ended && input::editor_mode(p.mode()))
    }

    /// Keys while the finder is open: they edit the query and move
    /// through the results. Tab switches between files and text, as do ⌘P
    /// and ⌘⇧F in the other mode; ⌥C ⌥W ⌥R flip the toggles of text
    /// mode. Cmd shortcuts other than paste close it and run as usual.
    fn finder_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(mods) = self.windows.get(&wid).map(|w| w.mods) else {
            return;
        };
        if let Some(bytes) = self.editor_takes(wid, event) {
            self.close_finder(wid);
            self.send_to_editor(wid, bytes);
            return;
        }
        if mods.super_key() {
            match cmd_action(event, mods) {
                Some(Action::Paste) => {
                    let text = self.clipboard_text();
                    if let Some(win) = self.windows.get_mut(&wid)
                        && let Some(finder) = win.finder.as_mut()
                    {
                        // One line of it, as the search field takes.
                        finder.push(tabs::first_line(&text));
                        win.window.request_redraw();
                    }
                }
                // Cmd+P and Cmd+Shift+F switch to their mode, or close the
                // finder in it; the others close it and run.
                // Editing keys stay with the field, which has no selection.
                Some(Action::SelectAll | Action::Copy) => {}
                Some(action @ (Action::ToggleFinder | Action::SearchFiles)) => {
                    let mode = if action == Action::SearchFiles { finder::Mode::Text } else { finder::Mode::Files };
                    if let Some(win) = self.windows.get_mut(&wid)
                        && let Some(finder) = win.finder.as_mut()
                        && finder.mode != mode
                    {
                        finder.set_mode(mode);
                        win.window.request_redraw();
                    } else {
                        self.close_finder(wid);
                    }
                }
                Some(action) => {
                    self.close_finder(wid);
                    self.run(event_loop, wid, action);
                }
                None => {}
            }
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let rows = ui::finder_rows(win.size.height as f32, win.scale());
        let Some(finder) = win.finder.as_mut() else {
            return;
        };
        let ctrl = mods.control_key();
        // Option with C, W or R flips a toggle, in either mode; other
        // Option characters are typed.
        if mods.alt_key() && !ctrl {
            let k = input::shortcut_key(event, mods).map(|k| k.to_ascii_lowercase());
            let k = k.filter(|k| !input::types_symbol(event.text.as_deref(), k));
            if let Some(k) = k.and_then(|k| ["c", "w", "r"].iter().position(|o| *o == k)) {
                finder.toggle(|o| finder_option(o, k as u8));
                win.window.request_redraw();
                return;
            }
        }
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.close_finder(wid);
                return;
            }
            Key::Named(NamedKey::Tab) => {
                let mode = match finder.mode {
                    finder::Mode::Files => finder::Mode::Text,
                    finder::Mode::Text => finder::Mode::Files,
                };
                finder.set_mode(mode);
            }
            Key::Named(NamedKey::PageUp) => finder.page(-1, rows),
            Key::Named(NamedKey::PageDown) => finder.page(1, rows),
            Key::Named(NamedKey::Enter) => {
                let row = finder.selected;
                self.open_found(wid, row);
                return;
            }
            Key::Named(NamedKey::ArrowUp) => finder.step(-1, rows),
            Key::Named(NamedKey::ArrowDown) => finder.step(1, rows),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("p") => finder.step(-1, rows),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("n") => finder.step(1, rows),
            Key::Named(NamedKey::Backspace) => finder.pop(),
            _ => match &event.text {
                Some(text) if !ctrl => finder.push(text),
                _ => return,
            },
        }
        win.window.request_redraw();
    }

    fn ime(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, ime: Ime) {
        let focus = self.focused_pane(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if let Ime::Preedit(text, _) | Ime::Commit(text) = &ime {
            self.held.composed(text, win.taker(false));
        }
        // Nothing typed reaches an editor under its preview.
        let pane = focus.and_then(|id| self.panes.get_mut(&id)).filter(|p| p.preview.is_none());
        // Nor the program under a web page: only its fields take text.
        let mut typed = None;
        let (pane, mut web) = match pane {
            Some(pane) if pane.web.is_some() => (None, pane.web.as_mut().filter(|w| w.takes_text())),
            pane => (pane, None),
        };
        let side = win.sidebar_keys();
        let rows = ui::sidebar_rows(win.size.height as f32, win.scale());
        let rename = win.tabs.iter_mut().find_map(|t| t.rename.as_mut());
        match ime {
            Ime::Preedit(text, _) => {
                if let Some(rename) = rename {
                    rename.preedit = text;
                } else if let Some(field) = win.sidebar.edit.as_mut() {
                    field.preedit = text;
                } else if win.menu_open() {
                    return;
                } else if let Some(finder) = win.finder.as_mut() {
                    finder.preedit = text;
                    finder.refilter();
                } else if let Some(history) = win.history.as_mut() {
                    history.preedit = text;
                    history.refilter();
                } else if win.git.keys() {
                    // Only a field of the panel composes.
                    if !win.git.preedit(text) {
                        return;
                    }
                } else if side {
                    // The tree takes only committed text.
                    return;
                } else if let Some(find) = win.find.as_mut() {
                    find.preedit = text;
                } else if let Some(web) = web {
                    if let Some(field) = web.field_mut() {
                        field.preedit = text;
                    }
                    web.refresh();
                    web.rev += 1;
                } else if let Some(pane) = pane {
                    pane.preedit = text;
                } else {
                    return;
                }
                self.update_ime_area(wid);
            }
            Ime::Commit(text) => {
                if let Some(rename) = rename {
                    rename.preedit.clear();
                    rename.insert(&text);
                } else if let Some(field) = win.sidebar.edit.as_mut() {
                    field.preedit.clear();
                    field.insert(&text);
                } else if let Some(popup) = win.popup.as_mut() {
                    popup.typed(&text);
                } else if win.sidebar.menu.is_some() {
                    // The menu takes no text.
                    return;
                } else if let Some(finder) = win.finder.as_mut() {
                    finder.preedit.clear();
                    finder.push(&text);
                } else if let Some(history) = win.history.as_mut() {
                    history.preedit.clear();
                    history.push(&text);
                } else if win.git.keys() {
                    // Typed into its field, or taken as its letters, which
                    // can ask for what a key can (a copy, a link opened).
                    let out = win.git.commit(&text);
                    self.git_outcome(event_loop, wid, out, None);
                    return;
                } else if side {
                    if let Some(tree) = win.sidebar.tree_mut() {
                        tree.type_ahead(&text, Instant::now(), rows);
                    }
                } else if let Some(find) = win.find.as_mut() {
                    find.preedit.clear();
                    find.push(&text);
                } else if let Some(web) = web {
                    if let Some(field) = web.field_mut() {
                        field.preedit.clear();
                        field.insert(&text);
                    }
                    typed = focus;
                } else if let Some(pane) = pane {
                    pane.preedit.clear();
                    // Committed text is typing: like a key press, it shows
                    // the bottom of the screen and drops the selection.
                    {
                        let mut guard = pane.term.lock();
                        guard.term.scroll_display(Scroll::Bottom);
                        guard.term.clear_selection();
                    }
                    pane.write(text.into_bytes());
                } else {
                    return;
                }
            }
            // The input method went away (switched, or input turned off):
            // nothing is composing any more.
            Ime::Disabled => {
                if let Some(rename) = rename {
                    rename.preedit.clear();
                }
                if let Some(field) = win.sidebar.edit.as_mut() {
                    field.preedit.clear();
                }
                if let Some(finder) = win.finder.as_mut() {
                    finder.preedit.clear();
                    finder.refilter();
                }
                if let Some(history) = win.history.as_mut()
                    && !history.preedit.is_empty()
                {
                    history.preedit.clear();
                    history.refilter();
                }
                if let Some(find) = win.find.as_mut() {
                    find.preedit.clear();
                }
                win.git.end_composition();
                if let Some(web) = web.as_mut() {
                    if let Some(field) = web.field_mut() {
                        field.preedit.clear();
                    }
                    web.refresh();
                    web.rev += 1;
                }
                if let Some(pane) = pane {
                    pane.preedit.clear();
                }
            }
            Ime::Enabled => return,
        }
        self.redraw(wid);
        if let Some(id) = typed {
            self.web_typed(id);
        }
    }
}

/// Renaming a tab: its title becomes a text field.
impl App {
    /// Rename the active tab: its title, selected, in a field in its place.
    fn start_rename(&mut self, wid: WindowId) {
        let focus = self.focused_pane(wid);
        self.drop_menus(wid);
        self.close_finder(wid);
        self.close_history(wid);
        self.end_composition(wid, focus);
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let Some(tab) = win.tabs.get(win.active) else {
            return;
        };
        if tab.rename.is_some() {
            return;
        }
        let rename = tabs::Rename::new(&self.tab_title(tab), tab.name.is_some());
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.glass_open = false;
        win.reveal_active = true;
        win.tabs[win.active].rename = Some(rename);
        win.window.request_redraw();
    }

    /// End renaming in window `wid`, giving the tab the name typed when
    /// `commit` (none when the field was emptied).
    fn end_rename(&mut self, wid: WindowId, commit: bool) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        rename_composing_ended(win);
        let mut changed = false;
        for tab in &mut win.tabs {
            let Some(rename) = tab.rename.take() else {
                continue;
            };
            if commit {
                let name = rename.name();
                changed |= tab.name != name;
                tab.name = name;
            }
        }
        win.window.request_redraw();
        if changed {
            self.mark_session();
        }
        self.sync_title(wid);
        self.update_ime_area(wid);
    }

    fn rename_mut(&mut self, wid: WindowId) -> Option<&mut tabs::Rename> {
        let win = self.windows.get_mut(&wid)?;
        win.tabs.iter_mut().find_map(|t| t.rename.as_mut())
    }

    /// Keys while a tab is renamed: they edit its name. Enter keeps it, Esc
    /// drops it. Other shortcuts keep it and run, as from the other fields.
    fn rename_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(mods) = self.windows.get(&wid).map(|w| w.mods) else {
            return;
        };
        let key = &event.logical_key;
        // ⌘S, ⌘W, ⌘F and ⌘G of an editor end the rename and go on to it.
        if let Some(bytes) = self.editor_takes(wid, event) {
            self.end_rename(wid, true);
            self.send_to_editor(wid, bytes);
            return;
        }
        if mods.super_key() {
            match key {
                Key::Named(NamedKey::ArrowLeft) => self.edit_rename(wid, tabs::Rename::home),
                Key::Named(NamedKey::ArrowRight) => self.edit_rename(wid, tabs::Rename::end),
                Key::Named(NamedKey::Backspace) => self.edit_rename(wid, tabs::Rename::delete_to_start),
                _ => match cmd_action(event, mods) {
                    Some(Action::Paste) => {
                        let text = self.clipboard_text();
                        // One line of it, as a name has one.
                        let line = tabs::first_line(&text).to_string();
                        self.edit_rename(wid, |r| r.insert(&line));
                    }
                    Some(Action::SelectAll) => self.edit_rename(wid, tabs::Rename::select_all),
                    // Editing keys stay with the field.
                    Some(Action::Copy | Action::RenameTab) => {}
                    Some(action) => {
                        self.end_rename(wid, true);
                        self.run(event_loop, wid, action);
                    }
                    None => {}
                },
            }
            return;
        }
        let ctrl = mods.control_key();
        match key {
            Key::Named(NamedKey::Escape) => self.end_rename(wid, false),
            Key::Named(NamedKey::Enter) => self.end_rename(wid, true),
            Key::Named(NamedKey::ArrowLeft) => self.edit_rename(wid, tabs::Rename::left),
            Key::Named(NamedKey::ArrowRight) => self.edit_rename(wid, tabs::Rename::right),
            Key::Named(NamedKey::Home) => self.edit_rename(wid, tabs::Rename::home),
            Key::Named(NamedKey::End) => self.edit_rename(wid, tabs::Rename::end),
            Key::Named(NamedKey::Backspace) => self.edit_rename(wid, tabs::Rename::backspace),
            Key::Named(NamedKey::Delete) => self.edit_rename(wid, tabs::Rename::delete),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("a") => self.edit_rename(wid, tabs::Rename::home),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("e") => self.edit_rename(wid, tabs::Rename::end),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("u") => self.edit_rename(wid, tabs::Rename::delete_to_start),
            _ => {
                if let Some(text) = event.text.as_ref().filter(|_| !ctrl) {
                    let text = text.to_string();
                    self.edit_rename(wid, |r| r.insert(&text));
                }
            }
        }
    }

    fn edit_rename(&mut self, wid: WindowId, edit: impl FnOnce(&mut tabs::Rename)) {
        if let Some(rename) = self.rename_mut(wid) {
            edit(rename);
            self.redraw(wid);
        }
    }
}

/// Drop what an input method composes in a tab being renamed of `win`;
/// true when there was something, and the input method was told.
fn rename_composing_ended(win: &mut Win) -> bool {
    let composing = win.tabs.iter_mut().filter_map(|t| t.rename.as_mut()).any(|r| !std::mem::take(&mut r.preedit).is_empty());
    if composing {
        win.window.set_ime_allowed(false);
        win.window.set_ime_allowed(true);
        win.window.request_redraw();
    }
    composing
}

/// The file finder (⌘P).
impl App {
    /// Open the finder in `mode` on the focused pane's directory (home
    /// when it has none), or close it.
    fn toggle_finder(&mut self, wid: WindowId, mode: finder::Mode) {
        if self.windows.get(&wid).is_some_and(|w| w.finder.is_some()) {
            self.close_finder(wid);
            return;
        }
        // One field over the panes at a time.
        self.close_history(wid);
        self.drop_menus(wid);
        // Composing goes to the pane or the finder, not across.
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        let root = focus
            .and_then(|id| self.pane_cwd(id))
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("/"));
        let cached = self.finder_cache.as_ref().filter(|(r, ..)| *r == root).map(|(_, index, capped)| (index.clone(), *capped));
        let proxy = self.proxy.clone();
        let files = self.recent.get_or_insert_with(recent::load).files(&root);
        let mut finder = finder::Finder::with_recent(root, cached, &files, move || {
            let _ = proxy.send_event(UserEvent::Finder(wid));
        });
        finder.set_mode(mode);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.finder = Some(finder);
            win.glass_open = false;
            win.window.request_redraw();
        }
    }

    fn close_finder(&mut self, wid: WindowId) {
        self.end_composition(wid, None);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.finder = None;
            win.window.request_redraw();
        }
    }

    /// The finder's scan found files, or finished.
    fn finder_found(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let rows = ui::finder_rows(win.size.height as f32, win.scale());
        let Some(finder) = win.finder.as_mut() else {
            return;
        };
        let rev = finder.rev;
        let listed = finder.poll();
        // The list changed under the selection: keep it in view.
        finder.reveal(rows);
        if let Some((listing, capped)) = listed {
            self.finder_cache = Some((finder.root.clone(), listing, capped));
            // Recent files the listing no longer has are gone.
            let gone = finder.gone_recent();
            if let Some(recent) = self.recent.as_mut()
                && recent.forget(&finder.root, &gone)
            {
                recent::store(recent);
            }
        }
        if finder.rev != rev {
            self.redraw(wid);
        }
    }

    /// Open the path of the ⌘-click waiting in `link_wait`, once whether it
    /// exists is known; a click whose answer is slow to come opens nothing.
    fn open_waiting_link(&mut self, wid: WindowId) {
        let Some(wait) = self.link_wait.take() else {
            return;
        };
        if wait.at.elapsed() > LINK_WAIT {
            return;
        }
        let Some(pane) = self.panes.get_mut(&wait.pane) else {
            return;
        };
        let found = {
            let term = &pane.term.lock().term;
            // The row clicked, wherever output since has moved it; gone
            // from the scrollback, nothing is opened.
            if wait.abs < term.abs_line(-(term.history_len() as i32)) {
                return;
            }
            let point = Point::new(term.line_of_abs(wait.abs), wait.col);
            path_dir(&mut pane.blocks, &pane.pty, &pane.git, term, point)
                .and_then(|cwd| Some((paths::link_at(&mut self.paths, term, point, cwd.as_deref())?.0, cwd)))
        };
        match found {
            Some((target, cwd)) => {
                pane.link_opened = Some((Instant::now(), (wait.abs, wait.col)));
                self.open_path(wid, cwd, target);
            }
            None => self.link_wait = Some(wait),
        }
    }

    /// Open a path ⌘-clicked in a pane (whose directory is `cwd`) in a new
    /// tab of window `wid`: a file in the editor, at its line and column,
    /// a directory in a shell there.
    fn open_path(&mut self, wid: WindowId, cwd: Option<PathBuf>, target: paths::Target) {
        // Open already: its tab is selected (the editor stays where it is).
        if !target.dir && target.path.is_absolute() && self.select_open_file(wid, &target.path) {
            return;
        }
        let opened = if target.dir {
            self.add_tab(wid, Some(target.path.clone()))
        } else {
            let Some(file) = target.path.to_str() else {
                return;
            };
            let root = cwd.or_else(|| target.path.parent().map(Path::to_path_buf));
            self.open_file(wid, root, file, target.line.map(|line| (line, target.col)), false)
        };
        if let Err(err) = opened {
            eprintln!("nyx: cannot open {}: {err}", target.path.display());
        }
    }

    /// Open result `row` of the finder in a new tab, in the editor: at the
    /// line of the match in text mode. It becomes the most recent file.
    fn open_found(&mut self, wid: WindowId, row: usize) {
        let Some(finder) = self.windows.get(&wid).and_then(|w| w.finder.as_ref()) else {
            return;
        };
        let Some((path, at)) = finder.target(row) else {
            return;
        };
        let root = finder.root.clone();
        self.close_finder(wid);
        // Keys go to the file opened, as when the sidebar opens one.
        if let Some(win) = self.windows.get_mut(&wid) {
            win.sidebar.focused = false;
        }
        let recent = self.recent.get_or_insert_with(recent::load);
        recent.add(&root, &path);
        recent::store(recent);
        // Open already: its tab is selected (the editor stays where it is).
        if self.select_open_file(wid, &root.join(&path)) {
            return;
        }
        let at = at.map(|(line, col)| (line, Some(col)));
        if let Err(err) = self.open_file(wid, Some(root), &path, at, false) {
            eprintln!("nyx: cannot open {path}: {err}");
        }
    }
}

/// The command history palette (⌘⇧H).
impl App {
    /// Open the shell's command history over the panes, or close it. The
    /// finder closes: one field over the panes at a time.
    fn toggle_history(&mut self, wid: WindowId) {
        if self.windows.get(&wid).is_some_and(|w| w.history.is_some()) {
            self.close_history(wid);
            return;
        }
        if self.windows.get(&wid).is_some_and(|w| w.finder.is_some()) {
            self.close_finder(wid);
        }
        self.drop_menus(wid);
        // Composing goes to the pane or the palette, not across.
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        let configured = self
            .config
            .shell
            .as_ref()
            .and_then(config::Shell::command)
            .and_then(|c| c.get_program().map(std::ffi::OsStr::to_os_string));
        let env = history::Env::current(configured.as_deref());
        let proxy = self.proxy.clone();
        let history = history::History::open(&env, tilde, move || {
            let _ = proxy.send_event(UserEvent::History(wid));
        });
        if let Some(win) = self.windows.get_mut(&wid) {
            win.history = Some(history);
            win.glass_open = false;
            win.window.request_redraw();
        }
    }

    fn close_history(&mut self, wid: WindowId) {
        if !self.windows.get(&wid).is_some_and(|w| w.history.is_some()) {
            return;
        }
        self.end_composition(wid, None);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.history = None;
            win.window.request_redraw();
        }
    }

    /// The history file was read.
    fn history_read(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let rows = ui::finder_rows(win.size.height as f32, win.scale());
        let Some(history) = win.history.as_mut() else {
            return;
        };
        if history.poll() {
            history.reveal(rows);
            self.redraw(wid);
        }
    }

    /// Put command `row` of the history at the focused pane's prompt the
    /// way ⌘V pastes it, without running it: it can be edited first. A
    /// preview takes no paste, so nothing goes under one.
    fn pick_history(&mut self, wid: WindowId, row: usize) {
        let Some(command) = self.windows.get(&wid).and_then(|w| w.history.as_ref()).and_then(|h| h.entry(row)).map(|e| e.command.clone()) else {
            return;
        };
        self.close_history(wid);
        // Keys go to the pane the command went to.
        if let Some(win) = self.windows.get_mut(&wid) {
            win.sidebar.focused = false;
        }
        if self.focused(wid).is_some_and(|p| p.preview.is_some()) {
            return;
        }
        self.paste(wid, &command);
    }

    /// Keys while the history is open: they edit the query and move
    /// through the commands; Return puts the selected one at the prompt.
    /// ⌘⇧H closes it; other ⌘ shortcuts but paste close it and run as
    /// usual.
    fn history_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(mods) = self.windows.get(&wid).map(|w| w.mods) else {
            return;
        };
        if let Some(bytes) = self.editor_takes(wid, event) {
            self.close_history(wid);
            self.send_to_editor(wid, bytes);
            return;
        }
        let key = &event.logical_key;
        if mods.super_key() {
            // ⌘⌫ clears the query, as in the search field; the other
            // line-editing keys have nothing to edit here.
            if input::editing_key(key, mods).is_some() {
                if *key == Key::Named(NamedKey::Backspace)
                    && let Some(win) = self.windows.get_mut(&wid)
                    && let Some(history) = win.history.as_mut()
                {
                    history.clear();
                    win.window.request_redraw();
                }
                return;
            }
            match cmd_action(event, mods) {
                Some(Action::Paste) => {
                    let text = self.clipboard_text();
                    if let Some(win) = self.windows.get_mut(&wid)
                        && let Some(history) = win.history.as_mut()
                    {
                        // One line of it, as the finder takes.
                        history.push(tabs::first_line(&text));
                        win.window.request_redraw();
                    }
                }
                // Editing keys stay with the field, which has no selection.
                Some(Action::SelectAll | Action::Copy) => {}
                Some(Action::ToggleHistory) => self.close_history(wid),
                Some(action) => {
                    self.close_history(wid);
                    self.run(event_loop, wid, action);
                }
                None => {}
            }
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let rows = ui::finder_rows(win.size.height as f32, win.scale());
        let Some(history) = win.history.as_mut() else {
            return;
        };
        let ctrl = mods.control_key();
        match key {
            Key::Named(NamedKey::Escape) => {
                self.close_history(wid);
                return;
            }
            Key::Named(NamedKey::Enter) => {
                let row = history.selected;
                self.pick_history(wid, row);
                return;
            }
            Key::Named(NamedKey::PageUp) => history.page(-1, rows),
            Key::Named(NamedKey::PageDown) => history.page(1, rows),
            Key::Named(NamedKey::ArrowUp) => history.step(-1, rows),
            Key::Named(NamedKey::ArrowDown) => history.step(1, rows),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("p") => history.step(-1, rows),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("n") => history.step(1, rows),
            Key::Named(NamedKey::Backspace) if mods.alt_key() => history.pop_word(),
            Key::Named(NamedKey::Backspace) => history.pop(),
            _ => match &event.text {
                Some(text) if !ctrl => history.push(text),
                _ => return,
            },
        }
        win.window.request_redraw();
    }
}

/// What the history palette shows: the commands in view on one line each,
/// with the bytes matched and how long ago they ran.
fn history_view(h: &history::History, rows: usize) -> ui::HistoryView {
    let text = h.text();
    let terms = history::terms(&text);
    let now = history::now();
    let offset = history::local_offset(now);
    let items = (h.scroll..h.len().min(h.scroll + rows))
        .filter_map(|row| h.entry(row))
        .map(|e| {
            let ranges = history::matched(&e.command, &terms).unwrap_or_default();
            let (command, hits) = history::one_line(&e.command, &ranges);
            let age = e.time.map(|t| history::age(now, t, offset)).unwrap_or_default();
            ui::HistoryItem { command, hits, age }
        })
        .collect();
    ui::HistoryView {
        query: text,
        source: h.source.clone(),
        items,
        first: h.scroll,
        selected: h.selected,
        matched: h.len(),
        total: h.total(),
        loading: h.loading(),
        note: h.note.clone(),
    }
}

/// What the finder shows: the rows in view, with the bytes matched.
fn finder_view(f: &finder::Finder, rows: usize) -> ui::FinderView {
    let text = f.text();
    let query = finder::Query::new(&text);
    let index = f.index();
    let mut items: Vec<ui::FinderItem> = Vec::new();
    let mut lines = Vec::new();
    match f.mode {
        finder::Mode::Files => {
            items = f
                .top
                .iter()
                .skip(f.scroll)
                .take(rows)
                .map(|hit| {
                    let i = hit.index as usize;
                    let path = index.path(i);
                    let at = index.name_start(i);
                    let hits = finder::positions(&query, path, at);
                    let name = &path[at..];
                    let dir = path[..at].trim_end_matches('/');
                    ui::FinderItem {
                        name: name.into(),
                        name_hits: hits.iter().filter(|&&p| p >= at).map(|p| p - at).collect(),
                        dir: dir.into(),
                        dir_hits: hits.iter().copied().filter(|&p| p < dir.len()).collect(),
                        badge: file_badge(name),
                        recent: f.is_recent(path),
                    }
                })
                .collect();
        }
        finder::Mode::Text => {
            lines = f
                .lines()
                .iter()
                .skip(f.scroll)
                .take(rows)
                .map(|l| ui::FinderLine {
                    path: l.file.to_string(),
                    line: l.line,
                    hits: l.hits.iter().flat_map(|r| l.text[r.clone()].char_indices().map(move |(i, _)| r.start + i)).collect(),
                    text: l.text.clone(),
                })
                .collect();
        }
    }
    let o = f.options;
    ui::FinderView {
        query: text,
        root: tilde(&f.root),
        items,
        first: f.scroll,
        selected: f.selected,
        matched: f.matched(),
        total: f.total(),
        scanning: f.scanning(),
        capped: f.capped(),
        text: f.mode == finder::Mode::Text,
        options: [o.case, o.word, o.regex],
        lines,
        found: f.lines().len(),
        files: f.text_files(),
        searching: f.searching(),
        found_capped: f.text_capped(),
        error: f.text_error().map(str::to_string),
    }
}

/// Flips toggle `k` of the search in files: 0 match case, 1 whole word,
/// 2 regular expression.
fn finder_option(o: &mut search::Options, k: u8) {
    match k {
        0 => o.case = !o.case,
        1 => o.word = !o.word,
        _ => o.regex = !o.regex,
    }
}

/// A file's extension for its badge, uppercase, at most four letters as
/// written (uppercasing can lengthen it: "ß" is "SS").
fn file_badge(name: &str) -> String {
    let ext = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext.to_uppercase(),
        _ => String::new(),
    };
    if (1..=4).contains(&ext.chars().count()) { ext } else { "·".into() }
}

/// `path` with the home directory written `~`.
fn tilde(path: &Path) -> String {
    match dirs::home_dir().and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// The sidebar (⌘B).
impl App {
    /// ⇧⌘G or the title bar's chip: show the Git panel with the keys, or
    /// hide it.
    fn toggle_git(&mut self, wid: WindowId) {
        let focus = self.focused_pane(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.git.toggle();
        if win.git.open {
            win.sidebar.focused = false;
            self.drop_menus(wid);
            self.end_composition(wid, focus);
            self.sync_sidebar(wid);
        }
        self.relayout(wid);
        self.mark_session();
        self.update_ime_area(wid);
        self.redraw(wid);
    }

    /// ⇧⌘\: the panel over the whole width, or back; it opens first when
    /// it was hidden.
    fn expand_git(&mut self, wid: WindowId) {
        let hidden = self.windows.get(&wid).is_some_and(|w| !w.git.open);
        if hidden {
            self.toggle_git(wid);
        }
        if let Some(win) = self.windows.get_mut(&wid) {
            win.git.expand(hidden);
        }
        // Over the whole window, it has the keys: the panes it hides do not.
        if self.windows.get(&wid).is_some_and(|w| w.git.expanded) {
            self.git_takes_keys(wid);
        }
        self.mark_session();
        self.update_ime_area(wid);
        self.redraw(wid);
    }

    /// The keys leave the Git panel for the panes, or for the sidebar
    /// (`overlay_too` false: a panel over the panes leaves it in sight):
    /// the panel stops hiding what gets them. Expanded, it narrows; over
    /// the panes of a narrow window, it closes; docked, it stays. Every way
    /// the keys go from the panel to the panes comes through here: Esc,
    /// a ⌘ key the editor or a search takes, another pane focused, a click
    /// elsewhere, a pane that must answer.
    fn git_lets_go(&mut self, wid: WindowId, overlay_too: bool) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let (closed, narrowed) = win.git.let_go(overlay_too);
        if closed || narrowed {
            self.relayout(wid);
            self.mark_session();
            self.update_ime_area(wid);
            self.redraw(wid);
        }
    }

    /// The panel gets the keys: the sidebar lets go of them, and what was
    /// being composed in the pane goes.
    fn git_takes_keys(&mut self, wid: WindowId) {
        if self.windows.get(&wid).is_some_and(|w| w.git.keys()) {
            return;
        }
        let focus = self.focused_pane(wid);
        self.drop_menus(wid);
        self.end_composition(wid, focus);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.sidebar.focused = false;
            win.git.focused = true;
        }
    }

    /// A key while the Git panel has them: the panel's, else a ⌘ shortcut
    /// of the app. Nothing reaches the panes.
    fn git_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let mods = win.mods;
        let key = git_key_of(event, mods);
        let m = sidebar_menu::Mods { cmd: mods.super_key(), shift: mods.shift_key(), alt: mods.alt_key(), ctrl: mods.control_key() };
        // Held down, only moving and typing repeat (see `Panel::held`).
        let out = if event.repeat { win.git.held(&key, m) } else { win.git.key(&key, m) };
        self.git_outcome(event_loop, wid, out, Some(event));
    }

    /// Do what the panel asked after a key or a click.
    fn git_outcome(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, out: gitpanel::Outcome, event: Option<&KeyEvent>) {
        use gitpanel::Outcome;
        match out {
            Outcome::Handled => {}
            Outcome::Unhandled => {
                let mods = self.windows.get(&wid).map_or_else(ModifiersState::empty, |w| w.mods);
                // ⌘S, ⌘W, ⌘F and ⌘G the panel does not take are the
                // editor's, in the focused pane, as from the sidebar: the
                // keys go back to it. Not ⇧⌘G, which hides the panel that
                // has the keys rather than being the editor's previous
                // match. Other editing keys have no pane to act on while
                // the panel has the keys.
                if let Some(event) = event.filter(|e| mods.super_key() && cmd_action(e, mods) != Some(Action::ToggleGit))
                    && let Some(bytes) = self.editor_takes(wid, event)
                {
                    self.git_lets_go(wid, true);
                    self.send_to_editor(wid, bytes);
                } else if let Some(event) = event.filter(|_| mods.super_key())
                    // ⌥⌘P is the panel's, also where it does nothing.
                    && let Some(action) = cmd_action(event, mods).filter(|&a| !sidebar_ignores(a) && a != Action::Print)
                {
                    self.run(event_loop, wid, action);
                }
            }
            Outcome::ToPanes => self.git_lets_go(wid, true),
            Outcome::Paste => {
                let text = self.clipboard_text();
                if let Some(win) = self.windows.get_mut(&wid) {
                    win.git.paste(&text);
                }
            }
            // Only an https page on the repository's GitHub host; anything
            // else is not opened (see `Panel::may_open`).
            Outcome::OpenUrl(url) => {
                if self.windows.get(&wid).is_some_and(|w| w.git.may_open(&url)) {
                    open_link(&url);
                } else {
                    eprintln!("nyx: git panel: not opening {url:?}: not an https page on the repository's GitHub host");
                }
            }
            Outcome::Copy(text) => self.set_clipboard(text),
            // As the history palette puts a command at the prompt: pasted,
            // not run, in the pane that gets the keys back, when that is a
            // shell at its prompt. Anywhere else (an editor, a preview, a
            // program running: vim would take the letters as commands, a
            // REPL as input) it is put on the clipboard, and the panel,
            // which keeps the keys, says so.
            Outcome::TypeAtPrompt(text) => {
                let at_prompt = self.focused(wid).is_some_and(|p| {
                    let shell = !p.ended && p.editor.is_none() && p.preview.is_none() && p.web.is_none() && !input::editor_mode(p.mode());
                    shell && self.running([p.id]).is_empty()
                });
                if at_prompt {
                    self.give_keys_to_pane(wid);
                    self.paste(wid, &text);
                } else {
                    self.set_clipboard(text.clone());
                    if let Some(win) = self.windows.get_mut(&wid) {
                        win.git.focused = true;
                        win.git.notify(&format!("Copied: {text}"), "Paste it at a shell prompt: the focused pane is not at one.");
                    }
                }
            }
        }
        self.update_ime_area(wid);
        self.redraw(wid);
    }

    /// A left press on the Git panel: it gets the keys, and the control
    /// under the pointer does its part.
    fn git_click(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, hit: Hit) {
        self.git_takes_keys(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.git.set_shift(win.mods.shift_key());
        let out = win.git.press(hit, Instant::now());
        self.git_outcome(event_loop, wid, out, None);
    }

    fn sync_sidebar(&mut self, wid: WindowId) {
        let pane = self.focused(wid);
        let cwd = pane.and_then(|p| p.cwd.clone().or_else(|| p.git.cwd.clone()));
        let files = pane.and_then(|p| p.git.files.clone());
        let git_cwd = pane.and_then(|p| p.git.cwd.clone());
        // The branch read for the directory the pane is in now: just after
        // a `cd` it is still the last directory's, which the Git panel
        // would show for the new repository until the next read.
        let branch = pane.and_then(|p| p.git.branch.clone().filter(|_| p.git.cwd.is_none() || p.git.cwd == cwd));
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if win.sidebar_px() > 0.0 {
            win.sidebar.follow(cwd.as_deref());
            win.sidebar.set_git(files.as_ref(), git_cwd.as_deref());
        }
        // The Git panel follows the same pane, to its repository.
        if win.git.open {
            win.git.follow(cwd.as_deref(), branch.as_deref());
        }
        // Another root is shown: the field named an entry of the last one.
        if win.sidebar.field_lost() && drop_field(win) {
            win.window.request_redraw();
        }
    }

    fn toggle_sidebar(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // Open but hidden in a narrow window counts as closed.
        win.sidebar.open = win.sidebar_px() == 0.0;
        if !win.sidebar.open {
            win.sidebar.focused = false;
            win.sidebar.menu = None;
            drop_field(win);
        }
        if win.sidebar.open && win.sidebar_px() == 0.0 {
            // Too narrow for it: make the window room.
            let s = win.scale();
            let need = (sidebar::MIN_WIDTH + sidebar::MIN_PANES) * s + win.git_px();
            let size = win.window.inner_size();
            let _ = win.window.request_inner_size(PhysicalSize::new((need.ceil() as u32).max(size.width), size.height));
        }
        self.relayout(wid);
        self.mark_session();
        self.redraw(wid);
    }

    /// ⌘⇧E: the keys go to the sidebar (shown if it was not), or back to
    /// the pane.
    fn focus_sidebar(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        if win.sidebar_keys() {
            let win = self.windows.get_mut(&wid).unwrap();
            win.sidebar.focused = false;
            win.window.request_redraw();
            return;
        }
        if win.sidebar_px() == 0.0 {
            self.toggle_sidebar(wid);
        }
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        self.sync_sidebar(wid);
        // An expanded panel would hide the sidebar; one over the panes
        // leaves it in sight.
        self.git_lets_go(wid, false);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let rows = ui::sidebar_rows(win.size.height as f32, win.scale());
        win.sidebar.focused = true;
        if let Some(tree) = win.sidebar.tree_mut()
            && tree.selected().is_none()
        {
            tree.step(1, rows);
        }
        win.window.request_redraw();
    }

    /// Keys while the sidebar has them: arrows move, → and ← open and
    /// close directories, Enter opens, letters jump to a name, Esc gives
    /// the keys back. ⌘ shortcuts run as usual, but for the editing ones
    /// (⌘V, ⌘A, ⌘C, ⌘X, ⌘Z), which do nothing here rather than reach the
    /// pane behind.
    fn sidebar_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let mods = win.mods;
        if win.sidebar.note.take().is_some() {
            win.window.request_redraw();
        }
        // The menu's shortcuts, on the selected row (see `sidebar_menu::without_menu`).
        if let Some(item) = menu_shortcut(event, mods)
            && let Some(tree) = win.sidebar.tree()
            && let Some(row) = tree.selected().and_then(|i| tree.rows().get(i))
            && sidebar_menu::without_menu(item, row.dir)
        {
            let kind = if row.dir { sidebar_menu::Kind::Folder } else { sidebar_menu::Kind::File };
            let target = sidebar_menu::Target { root: tree.root.clone(), rel: row.path.clone(), kind, lossy: row.lossy };
            if !event.repeat {
                self.run_menu_item(wid, target, item);
            }
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if mods.super_key() {
            if let Some(bytes) = self.editor_takes(wid, event) {
                if let Some(win) = self.windows.get_mut(&wid) {
                    win.sidebar.focused = false;
                }
                self.send_to_editor(wid, bytes);
            } else if let Some(action) = cmd_action(event, mods)
                && !sidebar_ignores(action)
            {
                self.run(event_loop, wid, action);
            }
            return;
        }
        let rows = ui::sidebar_rows(win.size.height as f32, win.scale());
        let Some(tree) = win.sidebar.tree_mut() else {
            if event.logical_key == Key::Named(NamedKey::Escape) {
                win.sidebar.focused = false;
                win.window.request_redraw();
            }
            return;
        };
        let page = rows.max(1) as isize;
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => win.sidebar.focused = false,
            Key::Named(NamedKey::ArrowUp) => tree.step(-1, rows),
            Key::Named(NamedKey::ArrowDown) => tree.step(1, rows),
            Key::Named(NamedKey::PageUp) => tree.step(-page, rows),
            Key::Named(NamedKey::PageDown) => tree.step(page, rows),
            Key::Named(NamedKey::Home) => tree.step(isize::MIN / 2, rows),
            Key::Named(NamedKey::End) => tree.step(isize::MAX / 2, rows),
            Key::Named(NamedKey::ArrowRight) => {
                tree.right(rows);
                win.sidebar.load();
            }
            Key::Named(NamedKey::ArrowLeft) => tree.left(rows),
            Key::Named(NamedKey::Enter) => {
                if let Some(row) = tree.selected() {
                    self.sidebar_open(wid, row);
                }
                return;
            }
            _ => match event.text.as_deref() {
                Some(text) if !mods.control_key() && !text.chars().any(char::is_control) => {
                    tree.type_ahead(text, Instant::now(), rows);
                }
                _ => return,
            },
        }
        win.window.request_redraw();
    }

    /// A click on row `row`: selects it, and opens or closes a directory
    /// (⌘-click: a shell in it) or opens a file.
    fn sidebar_click(&mut self, wid: WindowId, row: usize) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let shell = win.mods.super_key();
        let Some(tree) = win.sidebar.tree_mut() else {
            return;
        };
        tree.select(row);
        if shell && tree.rows().get(row).is_some_and(|r| r.dir) {
            self.sidebar_shell(wid, row);
            return;
        }
        if tree.rows().get(row).is_some_and(|r| r.dir) {
            win.sidebar.focused = true;
        }
        self.sidebar_open(wid, row);
    }

    /// Open row `row`: a directory opens or closes; a file opens in the
    /// editor in a new tab, or its tab is selected when an editor of NyX's
    /// has it open already.
    fn sidebar_open(&mut self, wid: WindowId, row: usize) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(tree) = win.sidebar.tree_mut() else {
            return;
        };
        let Some(r) = tree.rows().get(row) else {
            return;
        };
        if r.dir {
            tree.toggle(row);
            win.sidebar.load();
            win.window.request_redraw();
            return;
        }
        let (root, rel) = (tree.root.clone(), r.path.clone());
        if r.lossy {
            let name = r.name.clone();
            win.sidebar.note = Some((sidebar_menu::not_utf8(&name), Instant::now() + sidebar::NOTE));
            win.window.request_redraw();
            return;
        }
        self.open_tree_file(wid, root, &rel);
    }

    /// Open file `rel` of the tree at `root` in the editor in a new tab,
    /// or select the tab whose editor has it open already.
    fn open_tree_file(&mut self, wid: WindowId, root: PathBuf, rel: &Path) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let path = root.join(rel);
        win.sidebar.focused = false;
        win.window.request_redraw();
        if self.select_open_file(wid, &path) {
            return;
        }
        let Some(rel) = rel.to_str() else {
            return;
        };
        if let Err(err) = self.open_file(wid, Some(root), rel, None, false) {
            eprintln!("nyx: cannot open {rel}: {err}");
        }
    }

    /// When an editor in a tab of window `wid` has `path` open, select that
    /// tab and focus its pane; true if one does.
    fn select_open_file(&mut self, wid: WindowId, path: &Path) -> bool {
        let Some(win) = self.windows.get(&wid) else {
            return false;
        };
        let open = win.tabs.iter().enumerate().find_map(|(index, tab)| {
            let has = |id: &u64| self.panes.get(id).and_then(Pane::editor_file).is_some_and(|f| same_file(f, path));
            tab.tree.ids().into_iter().find(has).map(|id| (index, id))
        });
        let Some((index, id)) = open else {
            return false;
        };
        self.select_tab(wid, index);
        self.focus_pane(wid, id);
        true
    }

    /// A new tab with a shell in the directory of row `row`.
    fn sidebar_shell(&mut self, wid: WindowId, row: usize) {
        let dir = self
            .windows
            .get(&wid)
            .and_then(|w| w.sidebar.tree())
            .and_then(|t| t.rows().get(row).filter(|r| r.dir).map(|r| t.root.join(&r.path)));
        if let Some(dir) = dir {
            if let Some(win) = self.windows.get_mut(&wid) {
                win.sidebar.focused = false;
            }
            if let Err(err) = self.add_tab(wid, Some(dir)) {
                eprintln!("nyx: cannot open tab: {err}");
            }
        }
    }
}

/// The item whose shortcut `event` is (see `sidebar_menu::shortcut`).
fn menu_shortcut(event: &KeyEvent, mods: ModifiersState) -> Option<sidebar_menu::Item> {
    use sidebar_menu::Press;
    let m = sidebar_menu::Mods { cmd: mods.super_key(), shift: mods.shift_key(), alt: mods.alt_key(), ctrl: mods.control_key() };
    let key;
    let press = match &event.logical_key {
        Key::Named(NamedKey::Enter) => Press::Enter,
        Key::Named(NamedKey::F2) => Press::F2,
        Key::Named(NamedKey::Backspace) => Press::Backspace,
        Key::Named(_) => return None,
        _ if m.cmd => {
            key = input::shortcut_key(event, mods)?;
            Press::Char(&key)
        }
        _ => return None,
    };
    sidebar_menu::shortcut(press, m)
}

/// The sidebar's right-click menu, and the field that names a new or
/// renamed entry.
impl App {
    /// Close the menus and drop the field of window `wid`'s sidebar, as
    /// another field over the panes opens or another pane gets the focus:
    /// the sidebar's menu, and those of the title bar and of a page's address
    /// row, which would act on that other pane.
    fn drop_menus(&mut self, wid: WindowId) {
        if self.windows.get(&wid).is_some_and(|w| w.sidebar.edit.is_some()) {
            self.cancel_field(wid);
        }
        if let Some(win) = self.windows.get_mut(&wid)
            && popup::close_all(&mut win.popup, &mut win.sidebar.menu)
        {
            win.window.request_redraw();
        }
    }

    /// The menu open says how things are now, not when it opened.
    fn refresh_popup(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid).filter(|w| w.popup.is_some()) else {
            return;
        };
        let now = self.now(win, self.focused_pane(wid));
        if let Some(popup) = self.windows.get_mut(&wid).and_then(|w| w.popup.as_mut()) {
            popup.refresh(now);
        }
    }

    /// Open the menu `hit` is the button of: the commands, or which engine
    /// shows a page. One thing over the panes at a time.
    fn open_popup(&mut self, wid: WindowId, hit: Hit) {
        self.close_finder(wid);
        self.close_history(wid);
        self.drop_menus(wid);
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let Some(button) = win.chrome.as_ref().and_then(|(_, l)| l.hits.iter().rev().find(|(_, h)| *h == hit)).map(|(r, _)| *r) else {
            return;
        };
        let mut popup = match hit {
            Hit::MenuButton => popup::Popup::commands(self.now(win, focus), (0.0, 0.0)),
            _ => {
                let Some((id, web)) = self.pane_of(win, hit).and_then(|id| Some((id, self.web(id)?))) else {
                    return;
                };
                popup::Popup::engines(id, web.engine, web.private(), (0.0, 0.0))
            }
        };
        popup.at = ui::popup_at(button, win.size.width as f32, ui::popup_width(&popup.target), win.scale());
        if let Some(win) = self.windows.get_mut(&wid) {
            win.glass_open = false;
            win.popup = Some(popup);
            win.window.request_redraw();
        }
    }

    fn close_popup(&mut self, wid: WindowId) {
        if let Some(win) = self.windows.get_mut(&wid)
            && win.popup.take().is_some()
        {
            win.window.request_redraw();
        }
    }

    /// Do what item `i` of the open popup says, which closes; nothing for
    /// one that cannot act.
    fn run_popup(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, i: usize) {
        let Some(does) = self.windows.get(&wid).and_then(|w| w.popup.as_ref()?.does(i)) else {
            return;
        };
        self.close_popup(wid);
        match does {
            popup::Does::Run(action) => self.choose(event_loop, wid, action),
            popup::Does::ShowIn(id, engine) => self.show_page_in(id, engine),
        }
    }

    /// Keys while a popup is open: ↑ ↓ (⌃P ⌃N) move the highlight, ↩ runs
    /// it, Esc closes, letters filter the commands. ⌘ shortcuts close it and
    /// do what they do without it.
    fn popup_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: KeyEvent) {
        self.refresh_popup(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let mods = win.mods;
        let s = win.scale();
        let height = ui::menu_area(win.size.width as f32, win.size.height as f32, s).h / s;
        let Some(popup) = win.popup.as_mut() else {
            return;
        };
        let ctrl = mods.control_key() && !mods.super_key();
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => win.popup = None,
            Key::Named(NamedKey::ArrowUp) => popup.step(-1, height),
            Key::Named(NamedKey::ArrowDown) => popup.step(1, height),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("p") => popup.step(-1, height),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("n") => popup.step(1, height),
            Key::Named(NamedKey::Backspace) => popup.untyped(mods.super_key() || mods.alt_key()),
            Key::Named(NamedKey::Enter) => {
                let i = popup.highlight;
                if !event.repeat && mods.is_empty() {
                    self.run_popup(event_loop, wid, i);
                }
                return;
            }
            // ⌘ alone, on its way to a shortcut.
            Key::Named(NamedKey::Super | NamedKey::Meta | NamedKey::Shift | NamedKey::Alt | NamedKey::Control) => return,
            _ if mods.super_key() => {
                self.close_popup(wid);
                self.key(event_loop, wid, event);
                return;
            }
            _ if ctrl => return,
            _ => match &event.text {
                Some(text) => popup.typed(text),
                None => return,
            },
        }
        win.window.request_redraw();
    }

    /// A mouse press while the menu is open, or one that opens it: true
    /// when it is taken. A click on an item runs it; anywhere else it only
    /// closes the menu, but a right-click on the sidebar opens it there.
    fn menu_press(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, button: MouseButton) -> bool {
        let Some(win) = self.windows.get_mut(&wid) else {
            return true;
        };
        let (x, y) = win.pos();
        let hit = win.hit(x, y);
        if win.popup.is_some() {
            match hit {
                Hit::MenuItem(i) if button == MouseButton::Left => self.run_popup(event_loop, wid, i),
                Hit::Menu | Hit::MenuItem(_) => {}
                _ => self.close_popup(wid),
            }
            return true;
        }
        let opens = (button == MouseButton::Right || (button == MouseButton::Left && win.mods.control_key()))
            && matches!(hit, Hit::Sidebar | Hit::SidebarRow(_));
        if let Some(menu) = &win.sidebar.menu {
            match hit {
                Hit::MenuItem(i) if button == MouseButton::Left => {
                    let (target, item) = (menu.target.clone(), menu.entries.get(i).copied().flatten());
                    win.sidebar.menu = None;
                    if let Some(item) = item {
                        self.run_menu_item(wid, target, item);
                    }
                    return true;
                }
                Hit::Menu | Hit::MenuItem(_) => return true,
                _ => {
                    win.sidebar.menu = None;
                    win.window.request_redraw();
                    if !opens {
                        return true;
                    }
                }
            }
        }
        if !opens {
            return false;
        }
        // A palette or popover over the panes closes first, as for any
        // click outside it.
        if win.finder.is_some() || win.history.is_some() || win.glass_open {
            win.glass_open = false;
            win.window.request_redraw();
            self.close_finder(wid);
            self.close_history(wid);
            return true;
        }
        self.open_menu(wid, hit, (x, y));
        true
    }

    /// Open the menu for the row `hit` is on, or for the root when it is
    /// the sidebar's empty part, at (`x`, `y`). The row is selected and the
    /// sidebar gets the keys.
    fn open_menu(&mut self, wid: WindowId, hit: Hit, at: (f32, f32)) {
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(tree) = win.sidebar.tree_mut() else {
            return;
        };
        let target = match hit {
            Hit::SidebarRow(i) => {
                let Some(row) = tree.rows().get(i) else {
                    return;
                };
                let kind = if row.dir { sidebar_menu::Kind::Folder } else { sidebar_menu::Kind::File };
                let (rel, lossy) = (row.path.clone(), row.lossy);
                tree.select(i);
                sidebar_menu::Target { root: tree.root.clone(), rel, kind, lossy }
            }
            _ => sidebar_menu::Target { root: tree.root.clone(), rel: PathBuf::new(), kind: sidebar_menu::Kind::Root, lossy: false },
        };
        win.sidebar.focused = true;
        win.sidebar.note = None;
        win.sidebar.menu = Some(sidebar_menu::Menu::new(target, at));
        win.window.request_redraw();
    }

    /// Keys while the menu is open: ↑ ↓ (⌃P ⌃N) move the highlight, ↩ runs
    /// it, Esc closes; the keys an item shows run it. Other ⌘ shortcuts
    /// close the menu and run as usual.
    fn menu_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let mods = win.mods;
        let s = win.scale();
        let height = ui::menu_area(win.size.width as f32, win.size.height as f32, s).h / s;
        let Some(menu) = win.sidebar.menu.as_mut() else {
            return;
        };
        let ctrl = mods.control_key() && !mods.super_key();
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => win.sidebar.menu = None,
            Key::Named(NamedKey::ArrowUp) => menu.step(-1, height),
            Key::Named(NamedKey::ArrowDown) => menu.step(1, height),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("p") => menu.step(-1, height),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("n") => menu.step(1, height),
            Key::Named(NamedKey::Enter) if !event.repeat && mods.is_empty() => {
                let (target, item) = (menu.target.clone(), menu.entries.get(menu.highlight).copied().flatten());
                win.sidebar.menu = None;
                if let Some(item) = item {
                    self.run_menu_item(wid, target, item);
                }
                return;
            }
            _ => {
                if let Some(item) = menu_shortcut(event, mods).filter(|&i| menu.has(i)) {
                    if !event.repeat {
                        let target = menu.target.clone();
                        win.sidebar.menu = None;
                        self.run_menu_item(wid, target, item);
                    }
                    return;
                }
                if !mods.super_key() {
                    return;
                }
                win.sidebar.menu = None;
                win.window.request_redraw();
                if let Some(bytes) = self.editor_takes(wid, event) {
                    if let Some(win) = self.windows.get_mut(&wid) {
                        win.sidebar.focused = false;
                    }
                    self.send_to_editor(wid, bytes);
                } else if let Some(action) = cmd_action(event, mods)
                    && !sidebar_ignores(action)
                {
                    self.run(event_loop, wid, action);
                }
                return;
            }
        }
        win.window.request_redraw();
    }

    /// Do `item` to `target`. The menu is closed already.
    fn run_menu_item(&mut self, wid: WindowId, target: sidebar_menu::Target, item: sidebar_menu::Item) {
        use sidebar_menu::{Field, Item, Job, Kind};
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.sidebar.note = None;
        win.window.request_redraw();
        // Refused before any question or field opens.
        if let Some(why) = sidebar_menu::refusal(&target, item) {
            win.sidebar.note = Some((why, Instant::now() + sidebar::NOTE));
            return;
        }
        let path = target.path();
        match item {
            Item::Open if target.kind == Kind::File => self.open_tree_file(wid, target.root, &target.rel),
            Item::Open => {}
            Item::OpenWith => self.file_job(wid, Job::Open(path)),
            Item::Reveal => self.file_job(wid, Job::Reveal(path)),
            Item::NewTerminal => {
                win.sidebar.focused = false;
                if let Err(err) = self.add_tab(wid, Some(path)) {
                    eprintln!("nyx: cannot open tab: {err}");
                }
            }
            Item::NewFile | Item::NewFolder => {
                let folder = target.folder();
                self.start_field(wid, Field::new_entry(target.root, folder, item == Item::NewFolder));
            }
            Item::CopyPath => self.set_clipboard(path.to_string_lossy().into_owned()),
            Item::CopyRelative => self.set_clipboard(sidebar_menu::relative(&target.rel)),
            Item::CopyName => self.set_clipboard(target.bare_name()),
            // Never the root.
            Item::Rename | Item::Trash if target.kind == Kind::Root => {}
            Item::Rename => {
                let dir = target.kind == Kind::Folder;
                self.start_field(wid, Field::rename(target.root, target.rel, dir));
            }
            Item::Trash => {
                let window = win.window.clone();
                // The menu goes before the question shows.
                self.draw(wid);
                if confirm::ask_safe(&confirm::trash(&target.bare_name()), Some(&window)) {
                    self.file_job(wid, Job::Trash { root: target.root, rel: target.rel });
                }
            }
        }
    }

    /// Show `field` in the tree, with the keys. A new entry's folder opens.
    fn start_field(&mut self, wid: WindowId, field: sidebar_menu::Field) {
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if let sidebar_menu::FieldKind::New { parent, .. } = &field.kind
            && let Some(tree) = win.sidebar.tree_mut()
        {
            tree.expand(parent);
        }
        win.sidebar.load();
        win.sidebar.menu = None;
        win.sidebar.note = None;
        win.sidebar.focused = true;
        win.sidebar.edit = Some(field);
        win.window.request_redraw();
    }

    /// Drop the field without making or renaming anything.
    fn cancel_field(&mut self, wid: WindowId) {
        if let Some(win) = self.windows.get_mut(&wid)
            && drop_field(win)
        {
            win.window.request_redraw();
            self.update_ime_area(wid);
        }
    }

    /// ↩ in the field: make or rename the entry. A refusal keeps the field
    /// open with the reason under it; otherwise the folder shows the entry
    /// at once and is read again, the entry is selected, and a new file
    /// opens in the editor.
    fn commit_field(&mut self, wid: WindowId) {
        use sidebar_menu::FieldKind;
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let rows = ui::sidebar_rows(win.size.height as f32, win.scale());
        let Some(field) = win.sidebar.edit.as_mut() else {
            return;
        };
        let folder = field.folder();
        let dir = if folder.as_os_str().is_empty() { field.root.clone() } else { field.root.join(&folder) };
        let name = field.text.clone();
        let old = match &field.kind {
            FieldKind::Rename { rel, .. } => rel.file_name().map(|n| n.to_string_lossy().into_owned()),
            FieldKind::New { .. } => None,
        };
        let done = match (&field.kind, &old) {
            (FieldKind::Rename { rel, .. }, Some(old)) => {
                sidebar_menu::not_the_root(&field.root, rel).and_then(|()| sidebar_menu::rename(&dir, old, &name))
            }
            (FieldKind::Rename { .. }, None) => Err("It has no name to change".into()),
            (FieldKind::New { dir: true, .. }, _) => sidebar_menu::create_dir(&dir, &name),
            (FieldKind::New { dir: false, .. }, _) => sidebar_menu::create_file(&dir, &name),
        };
        if let Err(why) = done {
            field.error = Some(why);
            win.window.request_redraw();
            return;
        }
        // Through `drop_field`, as every way the field goes.
        let Some(field) = win.sidebar.edit.clone() else {
            return;
        };
        drop_field(win);
        let rel = folder.join(&name);
        let is_dir = field.dir();
        // The ignore rules leave the name out of the tree: it is not added
        // nor selected (it would be gone at the next read), and the note
        // says why.
        let hidden = !sidebar::shows(&field.root, &folder, &name);
        if hidden {
            win.sidebar.note = Some((format!("“{name}” is hidden by .gitignore"), Instant::now() + sidebar::NOTE));
        }
        if let Some(tree) = win.sidebar.tree_mut().filter(|t| t.root == field.root)
            && hidden
        {
            if let Some(old) = &old {
                tree.change_listing(&folder, |entries| entries.retain(|e| e.name != *old));
            } else if !folder.as_os_str().is_empty() {
                tree.select_path(&folder, rows);
            }
            win.sidebar.reread(&folder);
        } else if let Some(tree) = win.sidebar.tree_mut().filter(|t| t.root == field.root) {
            match &old {
                Some(old) => {
                    if let FieldKind::Rename { rel: from, dir: true } = &field.kind {
                        tree.moved(from, &rel);
                    }
                    tree.change_listing(&folder, |entries| {
                        for e in entries.iter_mut().filter(|e| e.name == *old) {
                            e.name = name.clone();
                        }
                    });
                }
                None => tree.change_listing(&folder, |entries| entries.push(sidebar::Entry { name: name.clone(), dir: is_dir, lossy: false })),
            }
            tree.select_path(&rel, rows);
            win.sidebar.reread(&folder);
            win.sidebar.load();
        }
        win.window.request_redraw();
        self.update_ime_area(wid);
        if old.is_none() && !is_dir {
            self.open_tree_file(wid, field.root, &rel);
        }
    }

    /// Keys while the field has them: they edit the name. ↩ makes it, Esc
    /// drops it; another shortcut drops it too and runs.
    fn field_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        use sidebar_menu::Field;
        let Some(mods) = self.windows.get(&wid).map(|w| w.mods) else {
            return;
        };
        let key = &event.logical_key;
        if let Some(bytes) = self.editor_takes(wid, event) {
            self.cancel_field(wid);
            if let Some(win) = self.windows.get_mut(&wid) {
                win.sidebar.focused = false;
            }
            self.send_to_editor(wid, bytes);
            return;
        }
        if mods.super_key() {
            match key {
                Key::Named(NamedKey::ArrowLeft) => self.edit_field(wid, Field::home),
                Key::Named(NamedKey::ArrowRight) => self.edit_field(wid, Field::end),
                Key::Named(NamedKey::Backspace) => self.edit_field(wid, Field::delete_to_start),
                Key::Named(_) => {}
                _ => match cmd_action(event, mods) {
                    Some(Action::Paste) => {
                        let text = self.clipboard_text();
                        // One line of it, as a name has one.
                        let line = tabs::first_line(&text).to_string();
                        self.edit_field(wid, |f| f.insert(&line));
                    }
                    Some(Action::SelectAll) => self.edit_field(wid, Field::select_all),
                    // Editing keys stay with the field.
                    Some(Action::Copy) => {}
                    Some(action) => {
                        self.cancel_field(wid);
                        self.run(event_loop, wid, action);
                    }
                    None => {}
                },
            }
            return;
        }
        let ctrl = mods.control_key();
        match key {
            Key::Named(NamedKey::Escape) => self.cancel_field(wid),
            Key::Named(NamedKey::Enter) if !event.repeat => self.commit_field(wid),
            Key::Named(NamedKey::Enter) => {}
            Key::Named(NamedKey::ArrowLeft) => self.edit_field(wid, Field::left),
            Key::Named(NamedKey::ArrowRight) => self.edit_field(wid, Field::right),
            Key::Named(NamedKey::Home) | Key::Named(NamedKey::ArrowUp) => self.edit_field(wid, Field::home),
            Key::Named(NamedKey::End) | Key::Named(NamedKey::ArrowDown) => self.edit_field(wid, Field::end),
            Key::Named(NamedKey::Backspace) if mods.alt_key() => self.edit_field(wid, Field::delete_word),
            Key::Named(NamedKey::Backspace) => self.edit_field(wid, Field::backspace),
            Key::Named(NamedKey::Delete) => self.edit_field(wid, Field::delete),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("a") => self.edit_field(wid, Field::home),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("e") => self.edit_field(wid, Field::end),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("u") => self.edit_field(wid, Field::delete_to_start),
            _ => {
                if let Some(text) = event.text.as_ref().filter(|_| !ctrl) {
                    let text = text.to_string();
                    self.edit_field(wid, |f| f.insert(&text));
                }
            }
        }
    }

    fn edit_field(&mut self, wid: WindowId, edit: impl FnOnce(&mut sidebar_menu::Field)) {
        if let Some(win) = self.windows.get_mut(&wid)
            && let Some(field) = win.sidebar.edit.as_mut()
        {
            edit(field);
            win.window.request_redraw();
        }
    }

    /// Run `job` on a thread of its own: AppKit can wait on a slow volume,
    /// the window does not.
    fn file_job(&mut self, wid: WindowId, job: sidebar_menu::Job) {
        let proxy = self.proxy.clone();
        let work = job.clone();
        let spawned = std::thread::Builder::new().name("nyx-files".into()).spawn(move || {
            let result = work.run();
            let _ = proxy.send_event(UserEvent::Files(wid, work, result));
        });
        if let Err(err) = spawned {
            self.files_done(wid, job, Err(sidebar_menu::reason(&err)));
        }
    }

    /// A job is done: after a move to the Trash its folder shows it gone
    /// and is read again; a failure is said at the bottom of the sidebar.
    fn files_done(&mut self, wid: WindowId, job: sidebar_menu::Job, result: Result<(), String>) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        match (&job, result) {
            (sidebar_menu::Job::Trash { root, rel }, Ok(())) => {
                let folder = rel.parent().map(Path::to_path_buf).unwrap_or_default();
                let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if let Some(tree) = win.sidebar.tree_mut().filter(|t| t.root == *root) {
                    tree.change_listing(&folder, |entries| entries.retain(|e| e.name != name));
                    win.sidebar.reread(&folder);
                }
            }
            (_, Ok(())) => {}
            (_, Err(why)) => win.sidebar.note = Some((job.failed(&why), Instant::now() + sidebar::NOTE)),
        }
        win.window.request_redraw();
    }
}

/// Drop window `win`'s sidebar field, if open: whatever an input method
/// was composing in it is ended too. Every way the field goes passes
/// here. True when there was one.
fn drop_field(win: &mut Win) -> bool {
    let Some(field) = win.sidebar.edit.take() else {
        return false;
    };
    if !field.preedit.is_empty() {
        // winit asks the input method to discard its composition when
        // input is turned off.
        win.window.set_ime_allowed(false);
        win.window.set_ime_allowed(true);
    }
    win.window.request_redraw();
    true
}

/// The search field (⌘F), and scrolling and selecting in the focused pane.
impl App {
    fn scroll_focused(&mut self, wid: WindowId, scroll: Scroll) {
        if let Some(pane) = self.focused(wid) {
            pane.term.lock().term.scroll_display(scroll);
            self.redraw(wid);
        }
    }

    /// Open the search field on the focused pane; when it is open already,
    /// it stays as it is.
    fn open_find(&mut self, wid: WindowId) {
        let focus = self.focused_pane(wid);
        let Some(id) = focus else {
            return;
        };
        if let Some(win) = self.windows.get_mut(&wid)
            && win.find.is_some()
        {
            win.sidebar.focused = false;
            self.redraw(wid);
            return;
        }
        // Composing goes to the pane or the field, not across.
        self.drop_menus(wid);
        self.end_composition(wid, focus);
        if let Some(win) = self.windows.get_mut(&wid) {
            // The field takes the keys from the sidebar.
            win.sidebar.focused = false;
            win.find = Some(find::FindState::new(id));
            win.window.request_redraw();
        }
    }

    fn close_find(&mut self, wid: WindowId) {
        self.end_composition(wid, None);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.find = None;
            win.window.request_redraw();
        }
    }

    /// Run the search again if its text or the pane's text changed, and
    /// bring a new current match into view. Called before each frame.
    fn refresh_find(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(pane) = win.find.as_ref().and_then(|f| self.panes.get(&f.pane)) else {
            return;
        };
        let cover = find_cover(win, pane);
        let Some(find) = win.find.as_mut() else {
            return;
        };
        let mut guard = pane.term.lock();
        if let Some(m) = find.refresh(&guard.term) {
            reveal(&mut guard.term, m, cover);
        }
    }

    /// Go to the next match up (`older`) or down, and show it.
    fn find_step(&mut self, wid: WindowId, older: bool) {
        self.refresh_find(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(pane) = win.find.as_ref().and_then(|f| self.panes.get(&f.pane)) else {
            return;
        };
        let cover = find_cover(win, pane);
        let Some(find) = win.find.as_mut() else {
            return;
        };
        if let Some(m) = find.step(older) {
            reveal(&mut pane.term.lock().term, m, cover);
        }
        self.redraw(wid);
    }

    /// Keys while the search field is open: they edit the query and move
    /// between matches, and never reach the shell. Cmd shortcuts run as
    /// usual, but paste goes into the field.
    fn find_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(mods) = self.windows.get(&wid).map(|w| w.mods) else {
            return;
        };
        let key = &event.logical_key;
        if let Some(bytes) = self.editor_takes(wid, event) {
            self.close_find(wid);
            self.send_to_editor(wid, bytes);
            return;
        }
        if mods.super_key() {
            // Cmd+Backspace clears the query; the other line-editing keys
            // have nothing to edit here.
            if input::editing_key(key, mods).is_some() {
                if *key == Key::Named(NamedKey::Backspace)
                    && let Some(find) = self.windows.get_mut(&wid).and_then(|w| w.find.as_mut())
                {
                    find.query.clear();
                    self.redraw(wid);
                }
                return;
            }
            match find_action(event, mods) {
                Some(Action::Paste) => {
                    let text = self.clipboard_text();
                    if let Some(find) = self.windows.get_mut(&wid).and_then(|w| w.find.as_mut()) {
                        // One line of it: a search does not span lines.
                        find.push(tabs::first_line(&text));
                        self.redraw(wid);
                    }
                }
                // Over an editor, editing keys stay with the field.
                Some(Action::SelectAll | Action::Copy) if self.focused_in_editor(wid) => {}
                Some(action) => self.run(event_loop, wid, action),
                None => {}
            }
            return;
        }
        let scroll = match key {
            Key::Named(NamedKey::PageUp) if mods.shift_key() => Some(Scroll::PageUp),
            Key::Named(NamedKey::PageDown) if mods.shift_key() => Some(Scroll::PageDown),
            Key::Named(NamedKey::Home) if mods.shift_key() => Some(Scroll::Top),
            Key::Named(NamedKey::End) if mods.shift_key() => Some(Scroll::Bottom),
            _ => None,
        };
        if let Some(scroll) = scroll {
            self.scroll_focused(wid, scroll);
            return;
        }
        match key {
            Key::Named(NamedKey::Escape) => return self.close_find(wid),
            Key::Named(NamedKey::Enter) => return self.find_step(wid, !mods.shift_key()),
            Key::Named(NamedKey::ArrowUp) => return self.find_step(wid, true),
            Key::Named(NamedKey::ArrowDown) => return self.find_step(wid, false),
            _ => {}
        }
        let Some(find) = self.windows.get_mut(&wid).and_then(|w| w.find.as_mut()) else {
            return;
        };
        match (key, &event.text) {
            (Key::Named(NamedKey::Backspace), _) if mods.alt_key() => find.pop_word(),
            (Key::Named(NamedKey::Backspace), _) => find.pop(),
            (_, Some(text)) if !mods.control_key() => find.push(text),
            _ => return,
        }
        self.redraw(wid);
    }
}

/// The cells of `pane` under the search field of `win`.
fn find_cover(win: &Win, pane: &Pane) -> find::Cover {
    let Some(&(_, outer)) = win.rects.iter().find(|(id, _)| *id == pane.id) else {
        return find::Cover::default();
    };
    let field = ui::find_field_rect(outer, win.scale());
    find::Cover::under(field, pane.rect, win.metrics.cell_w, win.metrics.cell_h)
}

/// Scroll so that match `m` is in view and not under the search field.
fn reveal(term: &mut nyx_vt::Terminal, m: find::Match, cover: find::Cover) {
    if let Some(offset) = find::reveal_offset(term, m, cover) {
        let delta = offset as i32 - term.display_offset() as i32;
        term.scroll_display(Scroll::Delta(delta));
    }
}

/// Mouse.
impl App {
    fn cursor_moved(&mut self, wid: WindowId, position: PhysicalPosition<f64>) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        win.cursor = position;
        win.cursor_in = true;
        let (x, y) = win.pos();
        if win.drag.is_some() {
            win.drop_tip();
            self.drag_to(wid, x, y);
            return;
        }
        let hit = win.hit(x, y);
        win.tip_over(hit);
        if hit != win.hover {
            win.hover = hit;
            win.window.request_redraw();
        }
        if let Hit::MenuItem(i) = hit
            && let Some(popup) = win.popup.as_mut()
            && popup.highlight != i
        {
            popup.highlight = i;
            win.window.request_redraw();
        }
        // The menu's item under the pointer is the highlighted one.
        if let Hit::MenuItem(i) = hit
            && let Some(menu) = win.sidebar.menu.as_mut()
            && menu.highlight != i
        {
            menu.highlight = i;
            win.window.request_redraw();
        }
        let over_pane = win.pane_at(x, y);
        // Around a page there is no text to select.
        let text = over_pane.filter(|id| self.panes.get(id).is_some_and(|p| p.web.is_none()));
        let icon = match (hit, win.divider_at(x, y), text) {
            (Hit::SidebarEdge, _, _) => CursorIcon::ColResize,
            (Hit::None, Some(d), _) if d.split == Split::Right => CursorIcon::ColResize,
            (Hit::None, Some(_), _) => CursorIcon::RowResize,
            (Hit::None, None, Some(_)) | (Hit::Rename | Hit::SidebarField | Hit::WebAddress(_), _, _) => CursorIcon::Text,
            (Hit::WebExtra(_, ui::webextras::Hit::FindField | ui::webextras::Hit::ListFilter | ui::webextras::Hit::DialogField), _, _) => CursorIcon::Text,
            (Hit::GitLink(_), _, _) => CursorIcon::Pointer,
            _ => CursorIcon::Default,
        };
        // While Cmd is held the hand over a link is managed below.
        if !(win.icon == CursorIcon::Pointer && win.mods.super_key()) {
            set_icon(win, icon);
        }
        self.update_link_hover(wid);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let target = match win.captured.pane {
            Some(id) => Some(id),
            None if hit == Hit::None => over_pane,
            None => None,
        };
        if let Some(id) = target {
            self.pane_motion(wid, id);
        }
    }

    /// Underline the link under the pointer while Cmd is held, and show the
    /// pointing hand over it.
    fn update_link_hover(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let (x, y) = win.pos();
        let target = if win.mods.super_key()
            && win.cursor_in
            && win.drag.is_none()
            && win.captured.pane.is_none()
            && win.hit(x, y) == Hit::None
        {
            win.pane_at(x, y)
        } else {
            None
        };
        if target.is_none() {
            self.paths.forget();
        }
        let mut found = false;
        let mut changed = false;
        for (id, _) in &win.rects {
            let Some(pane) = self.panes.get_mut(id) else {
                continue;
            };
            let link = if Some(*id) == target {
                let (col, row, _) = pane.mouse_cell(win.metrics, x, y);
                let point = pane.grid_point(col, row);
                let term = &pane.term.lock().term;
                openable_link(term, point).map(|l| (l.start, l.end)).or_else(|| {
                    let cwd = path_dir(&mut pane.blocks, &pane.pty, &pane.git, term, point)?;
                    paths::link_at(&mut self.paths, term, point, cwd.as_deref()).map(|(_, start, end)| (start, end))
                })
            } else {
                None
            };
            found |= link.is_some();
            if pane.hover_link != link {
                pane.hover_link = link;
                changed = true;
            }
        }
        if changed {
            win.window.request_redraw();
        }
        if found {
            set_icon(win, CursorIcon::Pointer);
        } else if win.icon == CursorIcon::Pointer && !matches!(win.hit(x, y), Hit::GitLink(_)) {
            let text = win.cursor_in && win.pane_at(x, y).is_some() && win.hit(x, y) == Hit::None;
            set_icon(win, if text { CursorIcon::Text } else { CursorIcon::Default });
        }
    }

    fn drag_to(&mut self, wid: WindowId, x: f32, y: f32) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let fraction = |track: Rect| ((x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0);
        let lerp = |range: &std::ops::RangeInclusive<f32>, t: f32| {
            range.start() + t * (range.end() - range.start())
        };
        let layout = win.chrome.as_ref().map(|(_, l)| l);
        match &win.drag {
            Some(Drag::Fill) => {
                if let Some(layout) = layout {
                    // Whole percents, as shown and saved.
                    let fill = (lerp(&FILL_RANGE, fraction(layout.fill_track)) * 100.0).round();
                    self.set_glass(fill / 100.0, self.glass.blur);
                }
            }
            Some(Drag::Blur) => {
                if let Some(layout) = layout {
                    let blur = lerp(&BLUR_RANGE, fraction(layout.blur_track)).round();
                    self.set_glass(self.glass.fill, blur);
                }
            }
            Some(Drag::Divider {
                tab,
                panes,
                divider,
            }) => {
                // The divider's path only means something in the tree it was
                // taken from, and its area while the same panes show: another
                // tab, or a pane gone, added or hidden, ends the drag.
                let same = *tab == win.active && win.tabs.get(*tab).is_some_and(|t| t.showing() == *panes);
                if !same {
                    win.drag = None;
                    return;
                }
                let ratio = divider.ratio_at(x, y, PANE_GAP);
                win.tabs[*tab].tree.set_ratio(&divider.path, ratio);
                self.mark_session();
                self.relayout(wid);
                self.redraw(wid);
            }
            Some(Drag::Sidebar) => {
                let s = win.scale();
                let width = sidebar::clamp_width(x / s, (win.size.width as f32 - win.git_px()) / s).round();
                if width != win.sidebar.width {
                    win.sidebar.width = width;
                    self.mark_session();
                    self.relayout(wid);
                    self.redraw(wid);
                }
            }
            None => {}
        }
    }

    fn mouse_input(
        &mut self,
        event_loop: &ActiveEventLoop,
        wid: WindowId,
        state: ElementState,
        button: MouseButton,
    ) {
        // Hit-test what is shown now: rows read since the last frame may
        // have moved under the pointer.
        if state == ElementState::Pressed {
            self.update_chrome(wid);
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let pressed = state == ElementState::Pressed;
        let (x, y) = win.pos();
        if pressed {
            win.drop_tip();
        }
        // A press anywhere but in the field ends a rename and keeps the
        // name; the click then goes where it would, on the tabs as they
        // are with that name.
        if pressed && win.tabs.iter().any(|t| t.rename.is_some()) && win.hit(x, y) != Hit::Rename {
            self.end_rename(wid, true);
            self.update_chrome(wid);
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // The sidebar's field: a press elsewhere only drops what was typed
        // (a name is made only with Return). It goes no further: the rows
        // under it move as the field's row goes.
        if pressed && win.sidebar.edit.is_some() && win.hit(x, y) != Hit::SidebarField {
            self.cancel_field(wid);
            self.update_chrome(wid);
            return;
        }
        if pressed && self.menu_press(event_loop, wid, button) {
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // A click on the note at the bottom of the sidebar puts it away.
        if pressed && win.hit(x, y) == Hit::SidebarNote {
            win.sidebar.note = None;
            win.window.request_redraw();
            return;
        }
        // A press of a button already held means its release was lost: end
        // the drag it began, in the pane that had it or on a divider or
        // slider, before this press goes anywhere (the chrome included).
        if pressed && let Some(code) = button_code(button) {
            let lost_drag = if code == 0 { win.drag.take() } else { None };
            let dropped = win.captured.start_over(code);
            if let Some(drag) = lost_drag
                && matches!(drag, Drag::Fill | Drag::Blur)
            {
                self.save_glass();
            }
            if let Some(id) = dropped {
                self.end_pane_drag(id);
            }
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        if button == MouseButton::Left {
            if !pressed && let Some(drag) = win.drag.take() {
                // The hover was not followed during the drag.
                win.refresh_hover();
                if matches!(drag, Drag::Fill | Drag::Blur) {
                    self.save_glass();
                }
                return;
            }
            if pressed {
                let hit = win.hit(x, y);
                if self.chrome_click(event_loop, wid, hit, x, y) {
                    return;
                }
            }
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // Middle click on a directory of the sidebar opens a shell there.
        if button == MouseButton::Middle
            && pressed
            && let Hit::SidebarRow(row) = win.hit(x, y)
        {
            self.sidebar_shell(wid, row);
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // Middle click closes a tab, as in browsers.
        if button == MouseButton::Middle
            && pressed
            && let Hit::Tab(index) | Hit::TabClose(index) = win.hit(x, y)
        {
            self.ask_close_tab(event_loop, wid, index);
            return;
        }
        let Some(code) = button_code(button) else {
            return;
        };
        let target = if pressed {
            if win.hit(x, y) != Hit::None {
                return;
            }
            let under = win.pane_at(x, y);
            win.captured.press(code, under)
        } else {
            // A release goes only to the pane its press went to: a press the
            // tabs, finder, popover, search field or a divider took has its
            // release swallowed here, so the pane under the pointer never
            // gets an unpaired release.
            win.captured.release(code)
        };
        let Some(id) = target else {
            return;
        };
        if pressed {
            self.focus_pane(wid, id);
        }
        // Around a preview (its chip's band, the padding) or a web page a
        // click only focuses the pane.
        if self.panes.get(&id).is_some_and(|p| p.preview.is_some() || p.web.is_some()) {
            if pressed {
                self.cancel_address(id);
            }
            return;
        }
        self.pane_button(wid, id, pressed, button);
    }

    /// Handle a left press on the chrome; false when it belongs to a pane.
    fn chrome_click(
        &mut self,
        event_loop: &ActiveEventLoop,
        wid: WindowId,
        hit: Hit,
        x: f32,
        y: f32,
    ) -> bool {
        let Some(win) = self.windows.get_mut(&wid) else {
            return true;
        };
        // A click outside an open finder or popover only closes it.
        if win.finder.is_some() && !matches!(hit, Hit::FinderItem(_) | Hit::Finder | Hit::FinderMode(_) | Hit::FinderOption(_)) {
            self.close_finder(wid);
            return true;
        }
        if win.history.is_some() && !matches!(hit, Hit::HistoryItem(_) | Hit::History) {
            self.close_history(wid);
            return true;
        }
        if win.glass_open
            && !matches!(
                hit,
                Hit::Glass | Hit::FillSlider | Hit::BlurSlider | Hit::GlassButton
            )
        {
            win.glass_open = false;
            win.window.request_redraw();
            return true;
        }
        // A click anywhere else gives the keys back to the pane.
        // The menu says who has them, and may give them back itself.
        if win.sidebar.focused && !matches!(hit, Hit::MenuButton | Hit::Sidebar | Hit::SidebarRow(_) | Hit::SidebarEdge | Hit::SidebarField) {
            win.sidebar.focused = false;
            win.window.request_redraw();
        }
        if win.git.focused && !on_git(hit) && !matches!(hit, Hit::GitButton | Hit::MenuButton) {
            win.window.request_redraw();
            let sidebar = matches!(hit, Hit::Sidebar | Hit::SidebarRow(_) | Hit::SidebarEdge | Hit::SidebarField);
            self.git_lets_go(wid, !sidebar);
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return true;
        };
        if on_git(hit) {
            self.git_click(event_loop, wid, hit);
            return true;
        }
        match hit {
            Hit::None => match win.divider_at(x, y) {
                Some(divider) => {
                    let panes = win.tabs.get(win.active).map(Tab::showing).unwrap_or_default();
                    win.drag = Some(Drag::Divider {
                        tab: win.active,
                        panes,
                        divider,
                    });
                }
                None => return false,
            },
            Hit::PreviewChip(index) => {
                if let Some(&(id, _)) = win.rects.get(index) {
                    self.focus_pane(wid, id);
                    self.toggle_preview(id);
                }
            }
            Hit::TitleBar => {
                let now = Instant::now();
                if win
                    .last_title_click
                    .take()
                    .is_some_and(|at| now - at < MULTI_CLICK)
                {
                    win.window.set_maximized(!win.window.is_maximized());
                } else {
                    win.last_title_click = Some(now);
                    let _ = win.window.drag_window();
                }
            }
            Hit::Tab(index) => {
                // The second click of a double click renames the tab the
                // first one selected.
                let now = Instant::now();
                let again = win
                    .last_tab_click
                    .take()
                    .is_some_and(|(at, i)| i == index && now - at < MULTI_CLICK);
                if !again {
                    win.last_tab_click = Some((now, index));
                }
                self.select_tab(wid, index);
                if again {
                    self.start_rename(wid);
                }
            }
            Hit::TabsMore(index) => self.select_tab(wid, index),
            Hit::Group(kind) => match self.windows.get(&wid).and_then(|w| self.recent_tab(w, kind)) {
                Some(index) => self.select_tab(wid, index),
                // No tab in the group: what its "+" does.
                None => match kind {
                    groups::Kind::Session => self.run(event_loop, wid, Action::NewTab),
                    groups::Kind::File => self.run(event_loop, wid, Action::ToggleFinder),
                    // A group without web pages does not show.
                    groups::Kind::Web => {}
                },
            },
            Hit::TabClose(index) => self.ask_close_tab(event_loop, wid, index),
            Hit::NewTab => self.run(event_loop, wid, Action::NewTab),
            Hit::NewFile => self.run(event_loop, wid, Action::ToggleFinder),
            Hit::NewWebTab => {
                self.open_web_tab(wid, PERSONS, None, true);
            }
            Hit::FinderButton => self.run(event_loop, wid, Action::ToggleFinder),
            Hit::HistoryButton => self.run(event_loop, wid, Action::ToggleHistory),
            Hit::SplitButton => self.run(event_loop, wid, Action::SplitRight),
            Hit::WatermarkButton => self.run(event_loop, wid, Action::ToggleWatermark),
            Hit::GlassButton => self.run(event_loop, wid, Action::ToggleGlass),
            Hit::FinderItem(row) => self.open_found(wid, row),
            Hit::HistoryItem(row) => self.pick_history(wid, row),
            Hit::FinderMode(text) => {
                if let Some(finder) = win.finder.as_mut() {
                    finder.set_mode(if text { finder::Mode::Text } else { finder::Mode::Files });
                    win.window.request_redraw();
                }
            }
            Hit::FinderOption(k) => {
                if let Some(finder) = win.finder.as_mut() {
                    finder.toggle(|o| finder_option(o, k));
                    win.window.request_redraw();
                }
            }
            Hit::FillSlider | Hit::BlurSlider => {
                win.drag = Some(if hit == Hit::FillSlider {
                    Drag::Fill
                } else {
                    Drag::Blur
                });
                self.drag_to(wid, x, y);
            }
            Hit::SidebarButton => self.run(event_loop, wid, Action::ToggleSidebar),
            Hit::Sidebar => {
                let focus = self.focused_pane(wid);
                self.end_composition(wid, focus);
                if let Some(win) = self.windows.get_mut(&wid) {
                    win.sidebar.focused = true;
                    win.window.request_redraw();
                }
            }
            Hit::SidebarRow(row) => self.sidebar_click(wid, row),
            Hit::SidebarEdge => win.drag = Some(Drag::Sidebar),
            Hit::GitButton => self.toggle_git(wid),
            Hit::WebButton => self.run(event_loop, wid, Action::ToggleWebPanes),
            Hit::MenuButton | Hit::WebEngine(_) => self.open_popup(wid, hit),
            Hit::Finder | Hit::History | Hit::Glass | Hit::Find | Hit::Rename | Hit::SidebarField | Hit::SidebarNote | Hit::Menu | Hit::MenuItem(_) => {}
            Hit::Git
            | Hit::GitSection(_)
            | Hit::GitHelp
            | Hit::GitExpand
            | Hit::GitFetch
            | Hit::GitField(_)
            | Hit::GitRow(_)
            | Hit::GitRowAction(..)
            | Hit::GitAction(_)
            | Hit::GitItem(_)
            | Hit::GitLink(_)
            | Hit::GitDialog(_)
            | Hit::GitSheet
            | Hit::GitScrim
            | Hit::GitPopover
            | Hit::GitMore => {}
            Hit::WebBack(i)
            | Hit::WebForward(i)
            | Hit::WebReload(i)
            | Hit::WebAddress(i)
            | Hit::WebSystem(i)
            | Hit::WebClose(i)
            | Hit::WebTakeOver(i)
            | Hit::WebHandBack(i)
            | Hit::WebDeny(i)
            | Hit::WebOnce(i)
            | Hit::WebAlways(i)
            | Hit::WebExtra(i, _)
            | Hit::WebRetry(i) => {
                if let Some(&(id, _)) = win.rects.get(i) {
                    self.web_click(event_loop, wid, id, hit);
                }
            }
        }
        true
    }

    fn pane_motion(&mut self, wid: WindowId, id: u64) {
        let (Some(win), Some(pane)) = (self.windows.get(&wid), self.panes.get_mut(&id)) else {
            return;
        };
        let (x, y) = win.pos();
        let (col, row, side) = pane.mouse_cell(win.metrics, x, y);
        let mode = pane.mode();
        // A drag goes where its press went (the program, or a selection),
        // whatever Shift does meanwhile; with no button held, Shift decides.
        let to_app = match (pane.mouse_buttons.first(), pane.selecting) {
            (Some(_), _) => true,
            (None, true) => false,
            (None, false) => !shift_selects(mode, win.mods),
        };
        if to_app && mode.intersects(TermMode::MOUSE_MODE) {
            // Pixel reports (1016) move with every pixel, cell reports
            // with every cell.
            if !mode.contains(TermMode::SGR_PIXELS_MOUSE) && pane.last_report_cell == Some((col, row)) {
                return;
            }
            pane.last_report_cell = Some((col, row));
            let button = match pane.mouse_buttons.first() {
                Some(b) if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) => b,
                None if mode.contains(TermMode::MOUSE_MOTION) => 3,
                _ => return,
            };
            pane.report(button + 32, true, (col, row), (x, y), win.mods);
        } else if pane.selecting {
            let point = pane.grid_point(col, row);
            pane.term.lock().term.update_selection(point, side);
            win.window.request_redraw();
        }
    }

    /// End the drag in pane `id` whose releases will not come: its
    /// selection stops following the pointer, a pending link click is
    /// dropped, and the program is told each button it got the press of is
    /// released, so it does not take hovering for a drag.
    fn end_pane_drag(&mut self, id: u64) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        pane.selecting = false;
        pane.link_click = false;
        let mut buttons = std::mem::take(&mut pane.mouse_buttons);
        let Some(win) = self.windows.get(&pane.window) else {
            return;
        };
        if buttons.is_empty() || !pane.mode().intersects(TermMode::MOUSE_MODE) {
            return;
        }
        let (x, y) = win.pos();
        let (col, row, _) = pane.mouse_cell(win.metrics, x, y);
        pane.last_report_cell = Some((col, row));
        while let Some(code) = buttons.first() {
            buttons.remove(code);
            pane.report(code, false, (col, row), (x, y), win.mods);
        }
    }

    /// The window lost focus: releases of buttons held now may never come
    /// (a system gesture or screenshot took the pointer mid-drag), so end
    /// every drag in it. A release that still comes later finds nothing
    /// held and is dropped.
    fn end_drags(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let drag = win.drag.take();
        let dropped = win.captured.drop_all();
        win.refresh_hover();
        if matches!(drag, Some(Drag::Fill | Drag::Blur)) {
            self.save_glass();
        }
        if let Some(id) = dropped {
            self.end_pane_drag(id);
        }
    }

    fn pane_button(&mut self, wid: WindowId, id: u64, pressed: bool, button: MouseButton) {
        let (Some(win), Some(pane)) = (self.windows.get(&wid), self.panes.get_mut(&id)) else {
            return;
        };
        let Some(code) = button_code(button) else {
            return;
        };
        let (x, y) = win.pos();
        let (col, row, side) = pane.mouse_cell(win.metrics, x, y);
        // Cmd+click opens a link, also when the program wants the mouse
        // (the mouse protocols cannot report Cmd anyway); the program never
        // gets the click.
        if code == 0 && pressed && win.mods.super_key() {
            pane.link_click = true;
            let point = pane.grid_point(col, row);
            let abs = (pane.term.lock().term.abs_line(point.line), point.col);
            let now = Instant::now();
            // The second press of a double-click on what it opened.
            if pane.link_opened.is_some_and(|(at, p)| p == abs && now - at < MULTI_CLICK) {
                return;
            }
            let link = openable_link(&pane.term.lock().term, point);
            if let Some(link) = link {
                pane.link_opened = Some((now, abs));
                self.follow_link(wid, &link.uri);
                return;
            }
            // Else a file or directory named in the text.
            self.link_wait = Some(LinkWait { pane: id, abs: abs.0, col: abs.1, at: now });
            self.open_waiting_link(wid);
            return;
        }
        if code == 0 && !pressed && std::mem::take(&mut pane.link_click) {
            return;
        }
        let mode = pane.mode();
        if !pressed {
            // A release goes where its press went, whatever Shift does
            // meanwhile: to the program if it got this button's press. A
            // left release ends the selection drag either way.
            let to_app = pane.mouse_buttons.remove(code);
            if code == 0 {
                pane.selecting = false;
            }
            if to_app && mode.intersects(TermMode::MOUSE_MODE) {
                pane.last_report_cell = Some((col, row));
                pane.report(code, false, (col, row), (x, y), win.mods);
            }
            return;
        }
        if mode.intersects(TermMode::MOUSE_MODE) && !shift_selects(mode, win.mods) {
            pane.mouse_buttons.insert(code);
            pane.last_report_cell = Some((col, row));
            pane.report(code, true, (col, row), (x, y), win.mods);
            return;
        }
        if code != 0 {
            return;
        }

        let point = pane.grid_point(col, row);
        if win.mods.super_key() {
            // Cmd+click away from a link does nothing.
            return;
        }
        if win.mods.shift_key() {
            // Shift+click extends the selection to the click: the end
            // farther from it stays put. A word or line selection goes on
            // by characters from its edge.
            let mut guard = pane.term.lock();
            let term = &mut guard.term;
            if let Some(range) = term.selection_range() {
                let (anchor, anchor_side) = if extend_keeps_start(range.start, range.end, point, term.cols()) {
                    (range.start, Side::Left)
                } else {
                    (range.end, Side::Right)
                };
                let kind = if range.block { SelectionKind::Block } else { SelectionKind::Simple };
                term.start_selection(kind, anchor, anchor_side);
                term.update_selection(point, side);
                drop(guard);
                pane.last_click = None;
                pane.selecting = true;
                win.window.request_redraw();
                return;
            }
        }

        let now = Instant::now();
        let count = match pane.last_click {
            Some((at, p, n)) if p == point && now - at < MULTI_CLICK => n % 3 + 1,
            _ => 1,
        };
        pane.last_click = Some((now, point, count));
        let kind = match count {
            1 => SelectionKind::Simple,
            2 => SelectionKind::Semantic,
            _ => SelectionKind::Lines,
        };
        pane.term.lock().term.start_selection(kind, point, side);
        pane.selecting = true;
        win.window.request_redraw();
    }

    fn mouse_wheel(&mut self, wid: WindowId, delta: MouseScrollDelta) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let (x, y) = win.pos();
        let hit = win.hit(x, y);
        win.drop_tip();
        // A menu is modal: nothing behind it scrolls. It scrolls itself
        // when the window is too short for it.
        if win.menu_open() {
            if matches!(hit, Hit::Menu | Hit::MenuItem(_)) {
                let s = win.window.scale_factor() as f32;
                let height = ui::menu_area(win.size.width as f32, win.size.height as f32, s).h / s;
                let scrolled = match (&mut win.popup, &mut win.sidebar.menu) {
                    (Some(popup), _) => scroll_menu(popup, delta, s, height),
                    (_, Some(menu)) => scroll_menu(menu, delta, s, height),
                    _ => false,
                };
                if scrolled {
                    win.window.request_redraw();
                }
            }
            return;
        }
        if let Some(finder) = win.finder.as_mut() {
            // The finder is modal: the wheel scrolls its list or nothing.
            if matches!(hit, Hit::Finder | Hit::FinderItem(_)) {
                let rows = ui::finder_rows(win.size.height as f32, win.window.scale_factor() as f32);
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        finder.scroll_px = 0.0;
                        -y.round() as i32
                    }
                    MouseScrollDelta::PixelDelta(p) => {
                        let row = ui::finder_row_height(win.window.scale_factor() as f32) as f64;
                        wheel_steps(&mut finder.scroll_px, -p.y, row)
                    }
                };
                let before = finder.scroll;
                finder.scroll_by(lines, rows);
                if finder.scroll != before {
                    win.window.request_redraw();
                }
            }
            return;
        }
        if let Some(history) = win.history.as_mut() {
            // Modal too.
            if matches!(hit, Hit::History | Hit::HistoryItem(_)) {
                let rows = ui::finder_rows(win.size.height as f32, win.window.scale_factor() as f32);
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        history.scroll_px = 0.0;
                        -y.round() as i32
                    }
                    MouseScrollDelta::PixelDelta(p) => {
                        let row = ui::finder_row_height(win.window.scale_factor() as f32) as f64;
                        wheel_steps(&mut history.scroll_px, -p.y, row)
                    }
                };
                let before = history.scroll;
                history.scroll_by(lines, rows);
                if history.scroll != before {
                    win.window.request_redraw();
                }
            }
            return;
        }
        if on_git(hit) {
            let points = match delta {
                MouseScrollDelta::LineDelta(_, y) => -y * gitpanel::WHEEL_LINE,
                MouseScrollDelta::PixelDelta(p) => -p.y as f32 / win.scale(),
            };
            let from_right = (win.size.width as f32 - x) / win.scale();
            win.git.scroll_at(points, from_right);
            win.window.request_redraw();
            return;
        }
        if matches!(hit, Hit::Sidebar | Hit::SidebarRow(_) | Hit::SidebarEdge | Hit::SidebarField) {
            let s = win.scale();
            let rows = ui::sidebar_rows(win.size.height as f32, s);
            let Some(tree) = win.sidebar.tree_mut() else {
                return;
            };
            let lines = match delta {
                MouseScrollDelta::LineDelta(_, y) => {
                    tree.scroll_px = 0.0;
                    -(y * 3.0).round() as isize
                }
                MouseScrollDelta::PixelDelta(p) => {
                    let row = ui::sidebar_row_height(s) as f64;
                    wheel_steps(&mut tree.scroll_px, -p.y, row) as isize
                }
            };
            let before = tree.first;
            tree.scroll_by(lines, rows);
            if tree.first != before {
                win.window.request_redraw();
            }
            return;
        }
        if matches!(hit, Hit::Tab(_) | Hit::TabClose(_) | Hit::TabsMore(_)) {
            // Either wheel axis scrolls a tab strip that does not fit.
            let tabs = match delta {
                MouseScrollDelta::LineDelta(dx, dy) => {
                    win.tab_scroll_px = 0.0;
                    let d = if dx.abs() > dy.abs() { -dx } else { -dy };
                    d.signum() as i32 * (d.abs() > 0.0) as i32
                }
                MouseScrollDelta::PixelDelta(p) => {
                    let d = if p.x.abs() > p.y.abs() { -p.x } else { -p.y };
                    wheel_steps(&mut win.tab_scroll_px, d, 40.0 * win.window.scale_factor())
                }
            };
            if tabs != 0 {
                self.scroll_tabs(wid, tabs);
            }
            return;
        }
        if let Some(id) = win.pane_at(x, y)
            && matches!(hit, Hit::None | Hit::WebExtra(..))
            && self.panes.get(&id).and_then(|p| p.web.as_ref()).is_some_and(|w| w.tools.list.is_some())
        {
            let points = match delta {
                MouseScrollDelta::LineDelta(_, y) => -y * gitpanel::WHEEL_LINE,
                MouseScrollDelta::PixelDelta(p) => -p.y as f32 / win.scale(),
            };
            self.scroll_web_list(id, points);
            return;
        }
        if hit != Hit::None {
            return;
        }
        let Some(pane) = win.pane_at(x, y).and_then(|id| self.panes.get_mut(&id)) else {
            return;
        };
        // Around a preview (its chip's band, the padding) or a web page the
        // wheel does nothing: the program under it is not shown.
        if pane.preview.is_some() || pane.web.is_some() {
            return;
        }
        let delta = if win.mods.shift_key() { shift_wheel(delta) } else { delta };
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => {
                pane.scroll_px = 0.0;
                (y * 3.0).round() as i32
            }
            // A trackpad: a line per cell height of travel, the swipe's
            // momentum included (macOS sends it as more of these).
            MouseScrollDelta::PixelDelta(p) => wheel_steps(&mut pane.scroll_px, p.y, win.metrics.cell_h as f64),
        };
        if lines == 0 {
            return;
        }
        let count = lines.unsigned_abs() as usize;
        let mode = pane.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !win.mods.shift_key() {
            let (col, row, _) = pane.mouse_cell(win.metrics, x, y);
            let button = if lines > 0 { 64 } else { 65 };
            pane.report_n(button, true, count, (col, row), (x, y), win.mods);
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            let prefix = if mode.contains(TermMode::APP_CURSOR) {
                "\x1bO"
            } else {
                "\x1b["
            };
            let arrow = if lines > 0 { 'A' } else { 'B' };
            pane.write(format!("{prefix}{arrow}").repeat(count).into_bytes());
        } else {
            pane.term.lock().term.scroll_display(Scroll::Delta(lines));
            win.window.request_redraw();
            // Other text is under the pointer now.
            self.update_link_hover(wid);
        }
    }
}

/// Previews: a pane's file shown as a page over it (see `preview`,
/// `previewing` and `webview`).
impl App {
    /// What generated pages look like: the theme's colours and font.
    fn look(&self) -> preview::Look {
        let t = &self.theme;
        let mix = |a: u8, b: u8| ((a as u16 * 3 + b as u16 * 2) / 5) as u8;
        let mut palette = [[0; 3]; 16];
        palette.copy_from_slice(&t.table[..16]);
        preview::Look {
            fg: t.fg,
            bg: t.bg,
            dim: [mix(t.fg[0], t.bg[0]), mix(t.fg[1], t.bg[1]), mix(t.fg[2], t.bg[2])],
            accent: [0x6F, 0xE3, 0xB6],
            palette,
            mono: self.config.font_family.clone(),
            mono_size: self.config.font_size,
        }
    }

    /// Show pane `id`'s file as a preview. WebKit is loaded the first time.
    fn start_preview(&mut self, id: u64) {
        let Some((kind, path)) = self.panes.get(&id).and_then(|p| p.previewable()).map(|(k, p)| (k, p.to_path_buf())) else {
            return;
        };
        if self.panes.get(&id).is_some_and(|p| p.preview.is_some()) {
            return;
        }
        let proxy = self.proxy.clone();
        webview::set_waker(move || {
            let _ = proxy.send_event(UserEvent::Preview);
        });
        webview::ready();
        if webview::failed() {
            eprintln!("nyx: previews need WebKit, which could not be loaded");
            return;
        }
        let wid = {
            let Some(pane) = self.panes.get_mut(&id) else {
                return;
            };
            pane.preview = Some(Shown { kind, path, render: 0, stamp: None, page: None, zoom: 1.0, renders: Default::default() });
            pane.preedit.clear();
            pane.window
        };
        // The scrollback search is not for a preview.
        if self.windows.get(&wid).and_then(|w| w.find.as_ref()).is_some_and(|f| f.pane == id) {
            self.close_find(wid);
        }
        self.render_preview(id);
        self.mark_session();
        self.redraw(wid);
    }

    /// Back to the file's source: the preview of pane `id` goes, its view
    /// with it.
    fn stop_preview(&mut self, id: u64) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        if pane.preview.take().is_none() {
            return;
        }
        let wid = pane.window;
        self.views.remove(&id);
        self.mark_session();
        self.redraw(wid);
    }

    /// ⌘⇧V and the chip: the preview of pane `id` on or off. An image
    /// has no source to go back to.
    fn toggle_preview(&mut self, id: u64) {
        let Some(pane) = self.panes.get(&id) else {
            return;
        };
        match pane.previewable() {
            Some((kind, _)) if pane.preview.is_some() => {
                if kind.has_source() {
                    self.stop_preview(id);
                }
            }
            Some(_) => self.start_preview(id),
            None => {}
        }
    }

    /// Make pane `id`'s page again from its file as it is now (on a
    /// worker thread), or load the HTML file again. One page is made at a
    /// time: asked for while one is being made, that one is stopped and
    /// this one follows it (see `previewing::Renders`).
    fn render_preview(&mut self, id: u64) {
        let look = self.look();
        let Some(shown) = self.panes.get_mut(&id).and_then(|p| p.preview.as_mut()) else {
            return;
        };
        shown.stamp = previewing::Stamp::of(&shown.path);
        let (kind, path) = (shown.kind, shown.path.clone());
        if !kind.generated() {
            if let Some(view) = self.views.get(&id).filter(|v| v.loaded) {
                view.web.reload();
            }
            return;
        }
        let Some(stop) = shown.renders.ask() else {
            return;
        };
        self.renders += 1;
        let render = self.renders;
        shown.render = render;
        let proxy = self.proxy.clone();
        let spawned = std::thread::Builder::new().name("nyx-preview".into()).spawn(move || {
            let pixels = (kind == preview::Kind::Image).then(|| webview::image_size(&path)).flatten();
            let page = preview::page(&path, kind, &look, pixels, &stop);
            let _ = proxy.send_event(UserEvent::PreviewPage(id, render, page));
        });
        if let Err(err) = spawned {
            shown.renders.done();
            eprintln!("nyx: cannot make the preview: {err}");
        }
    }

    /// A page made for pane `id`: shown, if it is the latest one asked for;
    /// one asked for while it was made starts now instead.
    fn preview_page(&mut self, id: u64, render: u64, page: String) {
        let Some(shown) = self.panes.get_mut(&id).and_then(|p| p.preview.as_mut()).filter(|s| s.render == render) else {
            return;
        };
        if !shown.renders.done() {
            self.render_preview(id);
            return;
        }
        let dir = shown.path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/"));
        if let Some(view) = self.views.get_mut(&id) {
            view.web.load_html(&page, &dir, view.loaded);
            view.loaded = true;
        }
        shown.page = Some(page);
    }

    /// Put the views of window `wid`'s previews where their panes are, or
    /// hide them: their tab is not the active one, or the finder, the
    /// history, the sidebar's menu or the glass controls are open over the
    /// panes. A view is made when its
    /// preview is first shown, and let go when the preview goes.
    fn sync_previews(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let previews: Vec<u64> = win
            .tabs
            .iter()
            .flat_map(|t| t.tree.ids())
            .filter(|id| self.panes.get(id).is_some_and(|p| p.preview.is_some()))
            .collect();
        if previews.is_empty() && !self.views.values().any(|v| v.window == wid) {
            return;
        }
        // A pane whose program ended has nothing to preview.
        let ended: Vec<u64> =
            previews.iter().copied().filter(|id| self.panes.get(id).is_some_and(|p| p.previewable().is_none())).collect();
        for id in ended {
            self.stop_preview(id);
        }
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let Some(content) = content_view(&win.window) else {
            return;
        };
        let over = win.finder.is_some() || win.history.is_some() || win.menu_open();
        let open = previewing::shown(true, over, win.glass_open, win.occluded);
        let scale = win.scale();
        let now = Instant::now();
        let frames: Vec<(u64, Option<webview::Frame>)> = previews
            .iter()
            .filter_map(|&id| {
                let pane = self.panes.get(&id).filter(|p| p.preview.is_some())?;
                let outer = win.rects.iter().find(|(p, _)| *p == id).map(|(_, r)| *r);
                Some((id, outer.filter(|_| open).and_then(|outer| previewing::view_frame(outer, pane.rect, scale))))
            })
            .collect();
        for (id, frame) in frames {
            if frame.is_some() && !self.views.contains_key(&id) && !self.make_view(wid, id, &content) {
                continue;
            }
            if let Some(view) = self.views.get_mut(&id) {
                view.web.place(&content, frame);
                if frame.is_some() {
                    view.shown_at = now;
                }
            }
        }
        // Views of panes no longer previewing.
        let panes = &self.panes;
        self.views.retain(|id, _| panes.get(id).is_some_and(|p| p.preview.is_some()));
    }

    /// A view for pane `id`'s preview, over window `wid`'s `content`,
    /// with its page loaded. False when it cannot be made yet.
    fn make_view(&mut self, wid: WindowId, id: u64, content: &objc2_app_kit::NSView) -> bool {
        if !webview::ready() {
            return false;
        }
        let kept: Vec<(u64, Instant, bool)> = self.views.iter().map(|(&id, v)| (id, v.shown_at, v.web.visible())).collect();
        if let Some(old) = previewing::evict(&kept) {
            self.views.remove(&old);
        }
        let Some(shown) = self.panes.get(&id).and_then(|p| p.preview.as_ref()) else {
            return false;
        };
        let root = shown.path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/"));
        let generated = shown.kind.generated();
        let Some(web) = webview::WebView::new(content, id, &root, generated, self.config.preview.network) else {
            return false;
        };
        if shown.zoom != 1.0 {
            web.set_zoom(shown.zoom);
        }
        let loaded = match &shown.page {
            Some(page) if generated => {
                web.load_html(page, &root, false);
                true
            }
            None if generated => false,
            _ => {
                web.load_file(&shown.path, &root);
                true
            }
        };
        self.views.insert(id, View { web, window: wid, shown_at: Instant::now(), loaded });
        true
    }

    /// A key while pane `id`, focused, shows its preview.
    fn preview_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, event: &KeyEvent, mods: ModifiersState) {
        let action = if mods.super_key() { cmd_action(event, mods) } else { None };
        fn view(app: &App, id: u64) -> Option<&webview::WebView> {
            app.views.get(&id).map(|v| &v.web)
        }
        match previewing::key_use(&event.logical_key, mods, action) {
            previewing::KeyUse::Scroll(how) => {
                if let Some(web) = view(self, id) {
                    web.scroll(how);
                }
            }
            previewing::KeyUse::Copy => {
                if let Some(web) = view(self, id) {
                    web.copy();
                }
            }
            previewing::KeyUse::SelectAll => {
                if let Some(web) = view(self, id) {
                    web.select_all();
                }
            }
            previewing::KeyUse::Zoom(dir) => {
                let Some(shown) = self.panes.get_mut(&id).and_then(|p| p.preview.as_mut()) else {
                    return;
                };
                shown.zoom = previewing::zoom_step(shown.zoom, dir);
                let zoom = shown.zoom;
                if let Some(web) = view(self, id) {
                    web.set_zoom(zoom);
                }
            }
            previewing::KeyUse::Reload => self.render_preview(id),
            // An image has no source to go back to.
            previewing::KeyUse::Leave => self.toggle_preview(id),
            previewing::KeyUse::Run(action) => self.run(event_loop, wid, action),
            previewing::KeyUse::Swallow => {}
        }
    }

    /// What happened in the web views.
    fn preview_events(&mut self) {
        for event in webview::take_events() {
            match event {
                webview::Event::Clicked(id) => {
                    if let Some(wid) = self.panes.get(&id).map(|p| p.window) {
                        self.give_keys_to_pane(wid);
                        self.focus_pane(wid, id);
                        self.sync_ime(wid);
                        self.redraw(wid);
                    }
                }
                webview::Event::OpenLink(url) => open_link(&url),
                webview::Event::OpenFile(path) => {
                    let Some(wid) = self.front_window() else {
                        continue;
                    };
                    if self.select_open_file(wid, &path) {
                        continue;
                    }
                    let (root, file) = (path.parent().map(Path::to_path_buf), path.to_str());
                    if let Some(file) = file
                        && let Err(err) = self.open_file(wid, root, file, None, false)
                    {
                        eprintln!("nyx: cannot open {}: {err}", path.display());
                    }
                }
                webview::Event::Settled => {
                    if webview::failed() {
                        let ids: Vec<u64> = self.panes.iter().filter(|(_, p)| p.preview.is_some()).map(|(&id, _)| id).collect();
                        for id in ids {
                            self.stop_preview(id);
                        }
                    }
                    for win in self.windows.values() {
                        win.window.request_redraw();
                    }
                }
            }
        }
    }

    /// Looks at the files of the previews on screen in a focused window,
    /// once a second, and shows them again when they changed. When the
    /// next look is due; `None` while no preview is on screen, so nothing
    /// wakes NyX then.
    fn preview_look(&mut self, now: Instant) -> Option<Instant> {
        let shown: Vec<u64> = self
            .views
            .iter()
            .filter(|(_, v)| v.web.visible() && self.windows.get(&v.window).is_some_and(|w| w.focused))
            .map(|(&id, _)| id)
            .collect();
        let Some(at) = previewing::next_look(!shown.is_empty(), self.preview_looked, now) else {
            self.preview_looked = None;
            return None;
        };
        if at > now {
            self.preview_looked.get_or_insert(now);
            return Some(at);
        }
        self.preview_looked = Some(now);
        for id in shown {
            let changed = self
                .panes
                .get(&id)
                .and_then(|p| p.preview.as_ref())
                .is_some_and(|s| previewing::Stamp::of(&s.path) != s.stamp);
            if changed {
                self.render_preview(id);
            }
        }
        Some(now + previewing::LOOK)
    }
}

/// Web panes: pages over panes, driven by the person or by a program in a
/// terminal pane (see `browsing`, `webpanes` and `webview::browser`).
impl App {
    fn web(&self, id: u64) -> Option<&Web> {
        self.panes.get(&id)?.web.as_ref()
    }

    fn web_mut(&mut self, id: u64) -> Option<&mut Web> {
        self.panes.get_mut(&id)?.web.as_mut()
    }

    /// A pane for `web`, its program (which only waits) in `cwd`: what is
    /// opened from it, a tab or the finder, goes there.
    fn spawn_web_pane(
        &self,
        window: WindowId,
        id: u64,
        metrics: CellMetrics,
        rect: Rect,
        cwd: Option<PathBuf>,
        web: Web,
    ) -> Result<Pane, Box<dyn Error>> {
        let grid = grid_of(metrics, rect);
        let size = window_size(grid, metrics);
        let command = startup::web_command(&self.config, cwd.clone(), &self.reach, id);
        let pty = Pty::spawn(&command, size, nyx_pty::Options::default()).or_else(|err| {
            // The page does not need NyX's own program: any that waits does.
            eprintln!("nyx: cannot start the program of a web pane: {err}");
            let mut hold = nyx_pty::Command::new("/bin/sleep");
            hold.arg("2147483647");
            Pty::spawn(&hold, size, nyx_pty::Options::default())
        })?;
        let mut pane = self.start_pane(window, id, grid, rect, pty)?;
        pane.cwd = cwd;
        pane.web = Some(web);
        Ok(pane)
    }

    /// A new tab holding one web pane, in front: loading `url`, or empty
    /// with its address being edited. Not `front`: the tab in front stays,
    /// and the page loads behind it.
    fn open_web_tab(&mut self, wid: WindowId, kind: (browsing::Profile, browsing::Engine), url: Option<&str>, front: bool) -> Option<u64> {
        let id = self.add_web_tab(wid, kind, front)?;
        match url {
            Some(url) => self.on_page(id, |page, _| page.go(url)),
            None => self.edit_address(id),
        }
        Some(id)
    }

    /// A new tab holding one web pane with nothing in it yet.
    fn add_web_tab(&mut self, wid: WindowId, kind: (browsing::Profile, browsing::Engine), front: bool) -> Option<u64> {
        let before = self.focused_pane(wid);
        let cwd = before.and_then(|id| self.pane_cwd(id));
        let win = self.windows.get(&wid)?;
        let (metrics, rect) = (win.metrics, win.content().inset(self.config.padding * win.scale()));
        let id = self.next_pane;
        self.next_pane += 1;
        let web = Web::new(kind, None, &self.browsing);
        match self.spawn_web_pane(wid, id, metrics, rect, cwd, web) {
            Ok(pane) => self.panes.insert(id, pane),
            Err(err) => {
                eprintln!("nyx: cannot open a web tab: {err}");
                return None;
            }
        };
        let win = self.windows.get_mut(&wid)?;
        win.tabs.push(Tab::new(Tree::new(id), id));
        if front {
            win.active = win.tabs.len() - 1;
        }
        self.regroup(wid);
        if front {
            self.after_focus(wid, before);
        } else {
            self.mark_session();
            self.redraw(wid);
        }
        Some(id)
    }

    /// The page of pane `id` in the other `engine`: a new pane, in the place of
    /// this one, loads its address. The terminal an agent drove it from can
    /// go on with it.
    fn show_page_in(&mut self, id: u64, engine: browsing::Engine) {
        let Some((wid, web)) = self.panes.get(&id).and_then(|p| Some((p.window, p.web.as_ref()?))) else {
            return;
        };
        if web.engine == engine || web.private() {
            return;
        }
        if engine == browsing::Engine::Chrome
            && let Err(why) = webview::chrome::ready()
        {
            return self.say(why);
        }
        let (url, owner) = (web.url().to_string(), web.owner);
        let mut other = Web::new((web.profile, engine), None, &self.browsing);
        other.zoom = web.zoom;
        let cwd = self.pane_cwd(id);
        let before = self.focused_pane(wid);
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let (metrics, rect) = (win.metrics, win.content().inset(self.config.padding * win.scale()));
        let new = self.next_pane;
        self.next_pane += 1;
        let pane = match self.spawn_web_pane(wid, new, metrics, rect, cwd, other) {
            Ok(pane) => pane,
            Err(err) => return self.say(format!("NyX could not open the page in {}: {err}", engine.name())),
        };
        let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.iter_mut().find(|t| t.tree.contains(id))) else {
            return;
        };
        tab.tree.replace(id, new);
        let instead = |pane: &mut u64| {
            if *pane == id {
                *pane = new;
            }
        };
        instead(&mut tab.focus);
        tab.bigger.iter_mut().chain(&mut tab.hidden).for_each(instead);
        self.panes.insert(new, pane);
        self.drop_panes(wid, &[id]);
        if let Some(web) = self.web_mut(new) {
            web.owner = owner;
        }
        self.regroup(wid);
        self.after_focus(wid, before);
        if browsing::host(&url).is_some() {
            self.on_page(new, |page, _| page.go(&url));
        } else {
            self.focus_pane(wid, new);
            self.edit_address(new);
        }
    }

    /// The page for the program `name` in terminal pane `owner`: a web pane
    /// on its right, in its tab. The focus stays where it is.
    fn open_agent_page(&mut self, owner: u64, name: &str, engine: browsing::Engine) -> Option<u64> {
        let web = Web::new((browsing::Profile::Agent, engine), Some((owner, name.to_string())), &self.browsing);
        self.add_page_beside(owner, web)
    }

    /// A web pane for `web` to the right of pane `beside`, in its tab, where
    /// all panes show then. The focus stays where it is.
    fn add_page_beside(&mut self, beside: u64, web: Web) -> Option<u64> {
        let wid = self.panes.get(&beside)?.window;
        let cwd = self.pane_cwd(beside);
        let id = self.next_pane;
        self.next_pane += 1;
        let win = self.windows.get_mut(&wid)?;
        let (content, metrics, pad) = (win.content(), win.metrics, self.config.padding * win.scale());
        let tab = win.tabs.iter_mut().find(|t| t.tree.contains(beside))?;
        let tab_id = tab.id;
        tab.tree.split(beside, id, Split::Right);
        // Not behind a page of the person's that fills the tab, nor the only
        // one to show of several.
        tab.bigger = None;
        tab.hidden.clear();
        let rect = tab.tree.layout(content, PANE_GAP).iter().find(|(p, _)| *p == id).map_or(Rect::default(), |(_, r)| r.inset(pad));
        match self.spawn_web_pane(wid, id, metrics, rect, cwd, web) {
            Ok(pane) => self.panes.insert(id, pane),
            Err(err) => {
                eprintln!("nyx: cannot open a web pane: {err}");
                if let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.iter_mut().find(|t| t.id == tab_id)) {
                    tab.tree.remove(id);
                }
                return None;
            }
        };
        self.relayout(wid);
        self.update_ime_area(wid);
        self.mark_session();
        self.redraw(wid);
        Some(id)
    }

    /// A page an agent opened that no terminal drives any more (NyX was
    /// started again, or its terminal ended), in the tab of terminal pane
    /// `owner`: that terminal's from now on. Only one drawn by `engine`.
    fn adopt_page(&mut self, owner: u64, engine: browsing::Engine) -> Option<u64> {
        let win = self.windows.get(&self.panes.get(&owner)?.window)?;
        let ids = win.tabs.iter().find(|t| t.tree.contains(owner))?.tree.ids();
        let id = webpanes::adopted(ids.into_iter().filter_map(|id| self.web(id).filter(|w| w.engine == engine).map(|w| (id, w.profile, w.owner))))?;
        let web = self.web_mut(id)?;
        web.owner = Some(owner);
        // The page of the session that was never shown: another opens now.
        if std::mem::take(&mut web.later) {
            web.waiting.clear();
            web.keeps.restores = false;
            web.keeps.revisits = false;
        }
        Some(id)
    }

    /// The web pane saved as `page`, the person driving it. Its page loads
    /// when it is first shown.
    fn restore_web_pane(
        &self,
        window: WindowId,
        id: u64,
        metrics: CellMetrics,
        rect: Rect,
        cwd: Option<PathBuf>,
        page: &session::WebPage,
    ) -> Result<Pane, Box<dyn Error>> {
        let profile = if page.agent { browsing::Profile::Agent } else { browsing::Profile::Person };
        let engine = if page.chrome { browsing::Engine::Chrome } else { browsing::Engine::WebKit };
        let mut web = Web::new((profile, engine), None, &self.browsing);
        if browsing::host(&page.url).is_some() || browsing::maker(&page.url).is_some() {
            web.later = true;
            web.asked = page.url.clone();
            web.keeps.revisits = true;
            if let Some(key) = webstores::state_key(&page.state) {
                web.keeps.state = key.to_string();
                web.keeps.restores = true;
            }
            web.waiting = web.page.resume(&page.url).into_iter().filter(|e| *e != browsing::Effect::Redraw).collect();
        }
        self.spawn_web_pane(window, id, metrics, rect, cwd, web)
    }

    /// A ⌘-clicked link of a terminal: in a web tab when the config says
    /// so, else where the system opens it.
    fn follow_link(&mut self, wid: WindowId, url: &str) {
        if self.config.browser.links == config::Links::Nyx && browsing::host(url).is_some() {
            self.open_web_tab(wid, PERSONS, Some(url), true);
        } else {
            open_link(url);
        }
    }

    /// Call into pane `id`'s page and carry out what it asks for.
    fn on_page(&mut self, id: u64, act: impl FnOnce(&mut browsing::Page, Instant) -> Vec<browsing::Effect>) {
        if let Some(web) = self.web_mut(id) {
            let asked = web.asks();
            let effects = act(&mut web.page, Instant::now());
            let asks = !asked && web.asks();
            self.web_effects(id, effects);
            // A question nobody sees would hold the page up. One that was
            // open when the person hid the page stays hidden with it.
            if asks && self.tab_of(id).is_some_and(|t| t.hidden().contains(&id)) {
                self.show_page(id);
            }
        }
    }

    /// Carry out `effects` of pane `id`'s page, in order. What needs its
    /// view waits for there to be one.
    fn web_effects(&mut self, id: u64, effects: Vec<browsing::Effect>) {
        use browsing::Effect;
        let now = Instant::now();
        let (mut redraw, mut loads) = (false, false);
        for effect in effects {
            match effect {
                Effect::Reply { ticket, text } => self.tickets.reply(ticket, text, now),
                Effect::OpenSystem(url) => open_link(&url),
                Effect::Redraw => redraw = true,
                Effect::Download { id, go: true } => self.start_download(id),
                Effect::Download { id, go: false } => self.drop_download(id),
                Effect::Files { id, files } => {
                    webview::browser::files_answer(id, files);
                }
                Effect::Permit { id: asked, host, kind, allow, keep } => {
                    webview::browser::permission_answer(asked, allow);
                    if keep && self.web(id).is_some_and(|w| !w.private()) {
                        for kind in webpanes::permitted(kind) {
                            self.stores.sites.allow(&host, *kind);
                        }
                        self.stores.settled(now);
                    }
                }
                effect => {
                    if let Some(web) = self.web_mut(id) {
                        if let Effect::Load(url) = &effect {
                            web.asked = url.clone();
                            loads = true;
                        }
                        web.waiting.push(effect);
                    }
                }
            }
        }
        self.send_waiting(id);
        if loads {
            // Its address is worth keeping before it has loaded, or cannot.
            self.mark_session();
        }
        if redraw {
            self.web_redraw(id);
        }
    }

    /// Give pane `id`'s view what waits for it, making the view first.
    fn send_waiting(&mut self, id: u64) {
        use browsing::Effect;
        if self.web(id).is_none_or(|w| w.waiting.is_empty() || w.later) {
            return;
        }
        if !self.browsers.contains_key(&id) && !self.make_browser(id) {
            return;
        }
        let block_ads = self.config.browser.block_ads;
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        let waiting = std::mem::take(&mut web.waiting);
        let Some(browser) = self.browsers.get(&id) else {
            return;
        };
        let mut left = false;
        for effect in waiting {
            if matches!(effect, Effect::Load(_) | Effect::Back | Effect::Forward | Effect::Reload) {
                // A page that waits in a dialog would not go.
                for (dialog, answer) in web.dialogs.leave(Instant::now()) {
                    webview::browser::dialog_answer(dialog, answer);
                    left = true;
                }
                browser.end_prints();
            }
            match effect {
                Effect::Made(url) => browser.load_made(&url),
                Effect::Load(url) => {
                    // What a page made is gone with it; its site is not.
                    let url = browsing::maker(&url).unwrap_or(url);
                    // Before the page asks for anything of others.
                    if let Some(host) = browsing::host(&url) {
                        browser.rules(block_ads && !web.ads_off(&self.stores.sites, &host));
                    }
                    let state = if std::mem::take(&mut web.keeps.restores) { self.stores.state(&web.keeps.state) } else { None };
                    if !state.is_some_and(|bytes| browser.restore_state(&bytes)) {
                        browser.load(&url);
                    }
                }
                Effect::Back => browser.back(),
                Effect::Forward => browser.forward(),
                Effect::Reload => browser.reload(),
                Effect::Stop => browser.stop(),
                Effect::Acts => browser.acts(),
                Effect::Eval { tag, script, gesture } => browser.eval(tag, &script, gesture),
                Effect::ActsInside => browser.acts_inside(),
                Effect::Halt => browser.halt(),
                Effect::Shot { tag } => browser.shot(tag),
                Effect::Make { tag, work } => webview::browser::make(id, tag, work),
                Effect::Watch { tag, wait } => browser.watch(tag, wait),
                Effect::Unwatch => browser.unwatch(),
                Effect::Guard(hosts) => browser.guard(hosts.as_deref()),
                Effect::Form(to) => browser.allow_form(to.as_deref()),
                // Done at once (see `web_effects`).
                Effect::Reply { .. } | Effect::OpenSystem(_) | Effect::Download { .. } | Effect::Files { .. } | Effect::Permit { .. } | Effect::Redraw => {}
            }
        }
        if left {
            self.dialogs_changed(id);
        }
    }

    /// What pane `id` shows around its page changed.
    fn web_redraw(&mut self, id: u64) {
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        let wid = pane.window;
        if let Some(web) = pane.web.as_mut() {
            web.rev += 1;
            if let Some(browser) = self.browsers.get(&id) {
                browser.driven(matches!(web.page.view().driver, browsing::Driver::Agent(_)));
            }
        }
        self.sync_title(wid);
        self.redraw(wid);
    }

    /// Where pane `id`'s page goes in its tab, whether or not that is the
    /// active one. `None` when there is no room for it.
    fn web_frame(&mut self, id: u64) -> Option<webview::Frame> {
        let (bands, scale) = self.web_bands(id)?;
        webpanes::frame(bands.page, scale)
    }

    /// The bands of web pane `id` in its tab, and the scale.
    fn web_bands(&mut self, id: u64) -> Option<(ui::webpane::Bands, f32)> {
        self.web_bands_with(id, None)
    }

    /// The same as if the page showed `dialog` too.
    fn web_bands_with(&mut self, id: u64, dialog: Option<&ui::webextras::Dialog>) -> Option<(ui::webpane::Bands, f32)> {
        let pane = self.panes.get(&id)?;
        let win = self.windows.get(&pane.window)?;
        let tab = win.tabs.iter().find(|t| t.tree.contains(id))?;
        let shown = tab.layout(win.content()).into_iter().find(|(p, _)| *p == id);
        // One behind a pane that fills the tab, or hidden, is laid out in its
        // own place.
        let (_, rect) = shown.or_else(|| tab.tree.layout(win.content(), PANE_GAP).into_iter().find(|(p, _)| *p == id))?;
        let web = pane.web.as_ref()?;
        let downloads = downloads_band(&self.downloads, &self.panes, tab, id);
        let mut extras = web.extras(&self.stores, self.config.browser.block_ads, tab.bigger(id), downloads);
        extras.dialog = extras.dialog.or(dialog);
        Some((ui::webpane::bands(rect, &web.page.view(), &extras, win.scale(), self.gpu.as_mut()?), win.scale()))
    }

    /// A view for pane `id`'s page, hidden. False when it cannot be made
    /// yet.
    fn make_browser(&mut self, id: u64) -> bool {
        let Some((wid, web)) = self.panes.get(&id).and_then(|p| Some((p.window, p.web.as_ref()?))) else {
            return false;
        };
        let shared = self.config.browser.agent_profile == config::AgentProfile::Shared;
        let (profile, zoom, engine) = (webpanes::store_of(web.profile, shared), web.zoom, web.engine);
        let driven = matches!(web.page.view().driver, browsing::Driver::Agent(_));
        let Some(content) = self.windows.get(&wid).and_then(|w| content_view(&w.window)) else {
            return false;
        };
        let browser = match engine {
            browsing::Engine::WebKit => webview::browser::Browser::new(&content, id, profile).map(|browser| {
                browser.downloads(true);
                browser.permissions(true);
                browser.dialogs(false);
                webview::view::View::WebKit(browser)
            }),
            // It has one profile, which is none of the stores of WebKit's.
            browsing::Engine::Chrome => webview::chrome::Chrome::new(&content, id).map(webview::view::View::Chrome),
        };
        let Some(browser) = browser else {
            return false;
        };
        browser.driven(driven);
        if zoom != 1.0 {
            browser.set_zoom(zoom);
        }
        // Not when NyX starts: that would load WebKit for one who only wants
        // a terminal. Pages do not wait for the rules.
        if engine == browsing::Engine::WebKit && self.config.browser.block_ads && !std::mem::replace(&mut self.ads_asked, true) {
            let hosts = adblock::hosts(adblock::HOSTS);
            webview::browser::rules_compile(&format!("nyx-ads-{}", adblock::version(adblock::HOSTS)), &adblock::rules(&hosts));
        }
        // A page loading out of sight is laid out as it will show: in a
        // view with no size its elements would have none either.
        if let Some(frame) = self.web_frame(id) {
            browser.place(&content, Some(frame));
            browser.place(&content, None);
        }
        self.browsers.insert(id, browser);
        true
    }

    /// Put the views of window `wid`'s web panes where their pages go, or
    /// hide them (see `Win::panes_covered`), and give those that were
    /// waiting to be shown their work.
    fn sync_browsers(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        // A page on the whole screen hides the window, and stays: it gives the
        // screen back when its pane goes out of sight behind it.
        for (id, browser) in &self.browsers {
            let here = self.panes.get(id).is_some_and(|p| p.window == wid);
            if here && !win.rects.iter().any(|(p, _)| p == id) {
                browser.leave_full();
            }
        }
        let pages: Vec<(u64, bool)> = win
            .tabs
            .iter()
            .flat_map(|t| t.tree.ids())
            .filter_map(|id| {
                let web = self.web(id)?;
                let shows = *web.page.view().shown == browsing::Shown::Page && web.tools.list.is_none();
                Some((id, shows && !win.panes_covered() && win.rects.iter().any(|(p, _)| *p == id)))
            })
            .collect();
        if pages.is_empty() {
            return;
        }
        let Some(content) = content_view(&win.window) else {
            return;
        };
        // A dialog there is no room for would hold its page up unseen.
        let asks: Vec<u64> = win.rects.iter().map(|(id, _)| *id).filter(|&id| self.web(id).is_some_and(|w| !w.dialogs.is_empty())).collect();
        for id in asks {
            if self.web_bands(id).is_some_and(|(b, _)| b.dialog.is_none()) {
                let told = self.web_mut(id).map(|w| w.dialogs.cancel()).unwrap_or_default();
                self.tell_dialogs(id, told);
            }
        }
        for (id, shows) in pages {
            let frame = if shows { self.web_frame(id) } else { None };
            if frame.is_some() {
                if !self.browsers.contains_key(&id) && !self.make_browser(id) {
                    continue;
                }
                if let Some(web) = self.web_mut(id) {
                    web.later = false;
                }
            }
            if let Some(browser) = self.browsers.get(&id) {
                browser.place(&content, frame);
            }
            self.send_waiting(id);
        }
    }

    /// Give the keys of window `wid` to the focused pane's page, or back to
    /// NyX (see `webpanes::page_has_keys`). The one place that decides it.
    fn sync_keys(&mut self, wid: WindowId) {
        if self.browsers.is_empty() {
            return;
        }
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let focused = self.focused(wid).and_then(|p| Some((p.id, p.web.as_ref()?)));
        // Whether or not the window is in front: keys can be sent to one
        // behind, and its page has them all the same.
        if let Some((id, web)) = focused {
            let filled = win.tabs.get(win.active).and_then(Tab::filled).is_some();
            let takes = webpanes::Takes { asking: web.page.view().prompt.is_some(), closing: filled || web.tools.find.is_some() };
            webpanes::set_takes(id, takes);
        }
        let here = |id: &u64| self.panes.get(id).filter(|p| p.window == wid);
        // An inspector that cannot be moved out keeps the keys it has.
        if self.browsers.iter().any(|(id, b)| here(id).and_then(|p| p.web.as_ref()).is_some_and(|w| w.inspectable) && b.undock()) {
            return;
        }
        let page = focused.and_then(|(id, web)| {
            let browser = self.browsers.get(&id)?;
            webpanes::page_has_keys(browser.visible(), web.has_keys(), win.busy()).then_some(browser)
        });
        if let Some(browser) = page {
            if !browser.has_keys() {
                browser.take_keys();
            }
            return;
        }
        if let Some((_, browser)) = self.browsers.iter().find(|(id, b)| here(id).is_some() && b.has_keys())
            && let Some(content) = content_view(&win.window)
        {
            browser.give_keys(&content);
        }
    }

    /// Edit the address of pane `id`, all of it selected.
    fn edit_address(&mut self, id: u64) {
        // What is composed belongs to the field that has the keys until now.
        if let Some(wid) = self.panes.get(&id).map(|p| p.window) {
            self.end_composition(wid, Some(id));
        }
        let Some(web) = self.web_mut(id) else {
            return;
        };
        if let Some(find) = &mut web.tools.find {
            find.keys = false;
        }
        web.page.edit();
        let url = web.page.edit_field().map(|f| f.text.clone()).unwrap_or_default();
        web.tools.suggest.start(&url);
        self.web_redraw(id);
    }

    /// The fields of web pane `id` let go of the keys: the address stays as
    /// it was, the search stays open.
    fn leave_web_fields(&mut self, id: u64) {
        self.cancel_address(id);
        let wid = self.panes.get(&id).map(|p| p.window);
        if let Some(wid) = wid.filter(|_| self.web(id).is_some_and(|w| w.tools.find.as_ref().is_some_and(|f| f.keys))) {
            self.end_composition(wid, Some(id));
            if let Some(find) = self.web_mut(id).and_then(|w| w.tools.find.as_mut()) {
                find.keys = false;
            }
            self.web_redraw(id);
        }
    }

    /// Stop editing the address of pane `id`: it stays as it was.
    fn cancel_address(&mut self, id: u64) {
        let Some(wid) = self.panes.get(&id).filter(|p| p.web.as_ref().is_some_and(Web::editing)).map(|p| p.window) else {
            return;
        };
        self.end_composition(wid, Some(id));
        if let Some(web) = self.web_mut(id) {
            web.page.edit_cancel();
            web.tools.suggest = Default::default();
        }
        self.web_redraw(id);
    }

    /// ⌘. ⇧⌘. and ⌥⌘. act on a page of window `wid` whichever pane has the
    /// focus. False when the key is none of them, or no page is there for
    /// it.
    fn any_page_key(&mut self, wid: WindowId, event: &KeyEvent, mods: ModifiersState) -> bool {
        if !mods.super_key() {
            return false;
        }
        let Some(key) = webpanes::page_key(input::shortcut_key(event, mods).as_deref(), mods) else {
            return false;
        };
        let shifted = input::shifted_period(&event.key_without_modifiers(), event.physical_key);
        let Some((key, id)) = self.windows.get(&wid).and_then(|win| self.page_for(win, key, shifted)) else {
            return false;
        };
        if !event.repeat {
            self.act_on_page(key, id);
        }
        true
    }

    /// What `key` does in window `win`, and to which page (see
    /// `webpanes::page_key_on`).
    fn page_for(&self, win: &Win, key: webpanes::PageKey, shifted: bool) -> Option<(webpanes::PageKey, u64)> {
        // The nearest first: the focused pane, its tab, the other tabs.
        let tab = win.tabs.get(win.active);
        let focus = tab.map(|t| t.focus);
        let here = tab.map(|t| t.tree.ids()).unwrap_or_default();
        let all = win.tabs.iter().flat_map(|t| t.tree.ids());
        let mut ids: Vec<u64> = Vec::new();
        for id in focus.into_iter().chain(here).chain(all) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let pages: Vec<webpanes::Candidate> = ids
            .iter()
            .filter_map(|&pane| {
                let view = self.web(pane)?.page.view();
                Some(webpanes::Candidate { pane, driver: view.driver, asking: view.prompt.is_some() || view.dialog, focused: focus == Some(pane) })
            })
            .collect();
        webpanes::page_key_on(key, shifted, &pages)
    }

    /// Does what `key` does to pane `id`'s page.
    fn act_on_page(&mut self, key: webpanes::PageKey, id: u64) {
        match key {
            webpanes::PageKey::TakeOver => self.on_page(id, browsing::Page::take_over),
            webpanes::PageKey::HandBack => self.hand_back(id),
            webpanes::PageKey::GoTo => {
                // The prompt's keys are its own, not the address's.
                self.cancel_address(id);
                // The page's own message has them once no field or list does.
                if self.web(id).is_some_and(|w| w.page.view().dialog) {
                    self.leave_web_fields(id);
                    self.close_web_list(id);
                }
                self.reveal_pane(id);
            }
        }
    }

    /// The person gives pane `id`'s page back to its agent, from any tab: a
    /// page out of sight is not looked at, so its inspector goes now.
    fn hand_back(&mut self, id: u64) {
        self.on_page(id, browsing::Page::hand_back);
        self.close_driven_inspector(id);
    }

    /// A frame of window `wid` is on screen: the person can read, and
    /// answer, what its web panes ask in it, unless something lies over it.
    fn prompts_shown(&mut self, wid: WindowId) {
        let now = Instant::now();
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let (covered, panel) = (win.all_covered(), win.git_over());
        for (id, rect) in &win.rects {
            if let Some(web) = self.panes.get_mut(id).and_then(|p| p.web.as_mut()) {
                web.drawn = web.page.view().prompt.map(|p| p.id);
                if !webpanes::readable(*rect, covered, panel) {
                    continue;
                }
                if let Some(prompt) = web.drawn {
                    web.page.seen(prompt, now);
                }
                web.dialogs.seen(now);
            }
        }
    }

    /// The answers pane `id`'s prompt has buttons for now.
    fn web_offers(&self, wid: WindowId, id: u64) -> webpanes::Offers {
        let Some(win) = self.windows.get(&wid) else {
            return Default::default();
        };
        let Some(i) = win.rects.iter().position(|(p, _)| *p == id) else {
            return Default::default();
        };
        let has = |hit: Hit| win.chrome.as_ref().is_some_and(|(_, l)| l.hits.iter().any(|(_, h)| *h == hit));
        let open = self.web(id).is_some_and(|w| w.page.view().prompt.is_some());
        webpanes::Offers { open, deny: has(Hit::WebDeny(i)), once: has(Hit::WebOnce(i)), always: has(Hit::WebAlways(i)) }
    }

    /// A key while web pane `id` is focused: one the page gave back, or any
    /// while it does not have them.
    fn web_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, event: &KeyEvent, mods: ModifiersState) {
        let mut action = if mods.super_key() { cmd_action(event, mods) } else { None };
        let Some(web) = self.web(id) else {
            return;
        };
        // ⇧⌘G is the match before while a search is open here, as in a
        // terminal's; else it stays the Git panel.
        if web.tools.find.is_some() {
            action = action.map(actions::in_search);
        }
        if web.editing() {
            self.address_key(event_loop, wid, id, event, mods, action);
            return;
        }
        let (listed, finding, dialog) = (web.tools.list.is_some(), web.tools.has_keys(), web.dialog_keys());
        self.update_chrome(wid);
        let used = webpanes::key_use(&event.logical_key, input::shortcut_key(event, mods).as_deref(), mods, action, self.web_offers(wid, id));
        // A prompt is answered whatever is open beside it.
        if matches!(used, webpanes::KeyUse::Answer(_)) {
            self.use_key(event_loop, wid, id, used, event.repeat);
        } else if listed {
            self.web_list_key(event_loop, wid, id, event, mods, action);
        } else if finding {
            self.web_find_key(event_loop, wid, id, event, mods, action);
        } else if dialog {
            self.web_dialog_key(event_loop, wid, id, event, mods, action);
        } else if event.logical_key == Key::Named(NamedKey::Escape) && mods.is_empty() {
            // Held down it does one of these, not the next too.
            if event.repeat {
                return;
            }
            if self.web(id).is_some_and(|w| w.tools.find.is_some()) {
                self.close_web_find(id);
            } else if self.fills_tab(wid, id) {
                self.toggle_bigger(wid, id);
            }
        } else {
            self.use_key(event_loop, wid, id, used, event.repeat);
        }
    }

    /// Do what a key does in web pane `id`.
    fn use_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, used: webpanes::KeyUse, repeat: bool) {
        use webpanes::KeyUse;
        if repeat && !webpanes::repeats(used) {
            return;
        }
        // Another page takes the list's place.
        if matches!(used, KeyUse::Reload | KeyUse::Back | KeyUse::Forward) {
            self.close_web_list(id);
        }
        match used {
            KeyUse::Answer(answer) => self.web_answer(id, answer),
            KeyUse::Reload => self.on_page(id, |page, _| page.reload()),
            KeyUse::Stop => self.on_page(id, |page, _| page.stop()),
            KeyUse::Back => self.web_back(event_loop, id),
            KeyUse::Forward => self.web_forward(id),
            KeyUse::Address => self.edit_address(id),
            KeyUse::System => self.on_page(id, |page, _| page.open_system()),
            KeyUse::Zoom(dir) => {
                let Some(web) = self.web_mut(id) else {
                    return;
                };
                web.zoom = previewing::zoom_step(web.zoom, dir);
                let (zoom, private) = (web.zoom, web.private());
                let Some(browser) = self.browsers.get(&id) else {
                    return;
                };
                browser.set_zoom(zoom);
                if dir == 0 {
                    browser.unpinch();
                }
                let Some(host) = browser.host() else {
                    return;
                };
                if private {
                    if let Some(web) = self.web_mut(id) {
                        web.keeps.zooms.insert(host, zoom);
                    }
                } else if self.stores.sites.set_zoom(&host, zoom) {
                    self.stores.settled(Instant::now());
                }
            }
            KeyUse::Find => self.web_find(id),
            KeyUse::FindStep(forward) => {
                if self.web(id).is_some_and(|w| w.tools.find.is_some()) {
                    self.search_page(id, forward);
                } else {
                    self.web_find(id);
                }
            }
            KeyUse::Run(action) => self.run(event_loop, wid, action),
            KeyUse::Nothing => {}
        }
    }

    /// A key while the address of web pane `id` is edited.
    fn address_key(
        &mut self,
        event_loop: &ActiveEventLoop,
        wid: WindowId,
        id: u64,
        event: &KeyEvent,
        mods: ModifiersState,
        action: Option<Action>,
    ) {
        use webpanes::FieldKey;
        let asks = self.web(id).is_some_and(|w| w.page.view().prompt.is_some());
        let key = webpanes::field_key(&event.logical_key, input::shortcut_key(event, mods).as_deref(), mods, action, asks);
        match key {
            key if event.repeat && !webpanes::field_repeats(key) => {}
            FieldKey::Commit => {
                self.close_web_list(id);
                let chosen = self.web_mut(id).and_then(|w| {
                    let chosen = w.tools.suggest.chosen().map(str::to_string);
                    w.tools.suggest = Default::default();
                    chosen
                });
                match chosen {
                    Some(url) => self.on_page(id, |page, _| page.go(&url)),
                    None => self.on_page(id, |page, _| page.edit_commit()),
                }
            }
            FieldKey::Cancel => self.cancel_address(id),
            // ⌘L again.
            FieldKey::Pane(webpanes::KeyUse::Address) => self.web_field_key(id, FieldKey::Edit(tabs::Rename::select_all), event),
            FieldKey::Step(by) if self.web_mut(id).is_some_and(|w| w.tools.suggest.step(by)) => self.web_redraw(id),
            FieldKey::Pane(used) => {
                if !webpanes::keeps_address(used) {
                    self.cancel_address(id);
                }
                self.use_key(event_loop, wid, id, used, event.repeat);
            }
            key => self.web_field_key(id, key, event),
        }
    }

    /// A key that edits the field of web pane `id` that has the keys.
    fn web_field_key(&mut self, id: u64, key: webpanes::FieldKey, event: &KeyEvent) {
        use webpanes::FieldKey;
        let pasted = matches!(key, FieldKey::Paste).then(|| self.clipboard_text());
        let Some(field) = self.web_mut(id).and_then(Web::field_mut) else {
            return;
        };
        match key {
            FieldKey::Edit(edit) => edit(field),
            FieldKey::Step(by) | FieldKey::Page(by) => webpanes::ends(by)(field),
            FieldKey::Type => match &event.text {
                Some(text) => field.insert(text),
                None => return,
            },
            // One line of it, as the field is.
            FieldKey::Paste => field.insert(tabs::first_line(&pasted.unwrap_or_default())),
            FieldKey::Copy | FieldKey::Cut => {
                let Some(text) = field.selection().map(str::to_string) else {
                    return;
                };
                if matches!(key, FieldKey::Cut) {
                    field.backspace();
                }
                self.set_clipboard(text);
            }
            FieldKey::Commit | FieldKey::Cancel | FieldKey::Pane(_) | FieldKey::Nothing => return,
        }
        self.web_typed(id);
    }

    /// The field of web pane `id` that has the keys may hold another text:
    /// what goes with it follows.
    fn web_typed(&mut self, id: u64) {
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        if let Some(field) = web.page.edit_field() {
            web.tools.suggest.typed(&field.text, &self.stores.history, &self.stores.bookmarks);
        } else if web.tools.list.is_none()
            && web.tools.has_keys()
            && let Some(find) = &mut web.tools.find
        {
            find.typed(Instant::now());
        }
        web.refresh();
        self.update_web_list(id);
        self.web_redraw(id);
    }

    /// The person answers the prompt of web pane `id` that is on screen. One
    /// that came since is not answered: nobody has read it.
    fn web_answer(&mut self, id: u64, answer: browsing::Answer) {
        if let Some(prompt) = self.web(id).and_then(|w| w.drawn) {
            self.on_page(id, |page, now| page.answer(answer, prompt, now));
        }
    }

    /// Back a page. "Go back" of a bad certificate's error page leaves it
    /// also when there is no page before: the pane closes.
    fn web_back(&mut self, event_loop: &ActiveEventLoop, id: u64) {
        let Some(web) = self.web(id) else {
            return;
        };
        let view = web.page.view();
        if view.can_back {
            self.on_page(id, |page, _| page.back());
        } else if matches!(view.shown, browsing::Shown::Failed { failure: browsing::Failure::Certificate(_), .. }) {
            self.ask_close_pane(event_loop, id);
        }
    }

    fn web_forward(&mut self, id: u64) {
        if self.web(id).is_some_and(|w| w.page.view().can_forward) {
            self.on_page(id, |page, _| page.forward());
        }
    }

    /// A click on `hit` in the chrome of web pane `id`, which gets the
    /// focus, but for the ✕: closing a page beside a terminal leaves the keys
    /// where they are.
    fn web_click(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, hit: Hit) {
        if let Hit::WebClose(_) = hit {
            return self.ask_close_pane(event_loop, id);
        }
        self.focus_pane(wid, id);
        if let Hit::WebAddress(_) = hit {
            if self.web(id).is_some_and(Web::editing) {
                // Clicked again: nothing selected, to type on.
                self.end_composition(wid, Some(id));
                if let Some(field) = self.web_mut(id).and_then(|w| w.page.edit_field()) {
                    field.end();
                }
                self.web_redraw(id);
            } else {
                self.edit_address(id);
            }
            return;
        }
        if let Hit::WebExtra(_, hit) = hit {
            return self.web_extra_click(wid, id, hit);
        }
        self.cancel_address(id);
        if matches!(hit, Hit::WebBack(_) | Hit::WebForward(_) | Hit::WebReload(_) | Hit::WebRetry(_)) {
            self.close_web_list(id);
        }
        match hit {
            Hit::WebBack(_) => self.web_back(event_loop, id),
            Hit::WebForward(_) => self.web_forward(id),
            Hit::WebReload(_) | Hit::WebRetry(_) => self.on_page(id, |page, _| page.reload()),
            Hit::WebSystem(_) => self.on_page(id, |page, _| page.open_system()),
            Hit::WebTakeOver(_) => self.on_page(id, browsing::Page::take_over),
            Hit::WebHandBack(_) => self.hand_back(id),
            Hit::WebDeny(_) => self.web_answer(id, browsing::Answer::Deny),
            Hit::WebOnce(_) => self.web_answer(id, browsing::Answer::Once),
            Hit::WebAlways(_) => self.web_answer(id, browsing::Answer::Always),
            _ => {}
        }
    }

    /// The answer to a `nyx web` command: its reply when there is one at
    /// once, else a ticket to ask about.
    fn web_request(&mut self, web: &instance::Web) -> String {
        let now = Instant::now();
        if let [word, ticket] = &web.args[..]
            && word == "result"
        {
            return self.tickets.ask(ticket, now);
        }
        let command = match browsing::parse_command(&web.args) {
            Ok(command) => command,
            Err(err) => return format!("error  {err}"),
        };
        // An `open` is one also when more is to follow it.
        let (command, more) = command.first();
        let more = match more.found() {
            Ok(more) => more,
            Err(err) => return format!("error  {err}"),
        };
        // The person is asked about the address as WebKit reads it.
        let command = match command {
            browsing::Command::Open(text) => match webview::browser::plain_url(&browsing::address(&text, &self.browsing.search)) {
                Some(url) => browsing::Command::Open(url),
                None => return "error  this is not an address NyX can open".into(),
            },
            command => command,
        };
        let Some(pane) = self.panes.get(&web.pane).filter(|p| !p.ended && p.web.is_none()) else {
            return "error  this terminal is not a pane of NyX any more".into();
        };
        // What the status bar shows can be from before the program started.
        let program = pane.git.process.clone().or_else(|| pane.pty.live_shell_pid().and_then(git::foreground_job));
        let name = webpanes::agent_name(program.as_deref());
        let page = self.panes.values().find(|p| p.web.as_ref().is_some_and(|w| w.owner == Some(web.pane))).map(|p| p.id);
        // One of the other engine that was named is another page: the one
        // before stays, as the person's. Not while they have it: then the agent
        // is to wait, in whatever page.
        let other = |w: &Web| more.engine.is_some_and(|e| e != w.engine) && !matches!(w.page.view().driver, browsing::Driver::Paused(_));
        let left = page.filter(|&id| self.web(id).is_some_and(other));
        let page = page.filter(|_| left.is_none());
        let id = match page {
            Some(id) => id,
            None if let browsing::Command::Open(url) = &command => {
                // No pane is made for what will not open in it.
                if browsing::host(url).is_none() {
                    return "error  only http and https addresses open here".into();
                }
                let engine = more.engine.unwrap_or(self.config.browser.agent_engine);
                // Never in the other one instead: that has other logins, and
                // other rules.
                if engine == browsing::Engine::Chrome
                    && let Err(why) = webview::chrome::ready()
                {
                    return format!("error  {why}");
                }
                if let Some(left) = left {
                    if let Some(web) = self.web_mut(left) {
                        web.owner = None;
                    }
                    self.on_page(left, |page, now| page.leave("another page was opened", now));
                }
                match self.adopt_page(web.pane, engine).or_else(|| self.open_agent_page(web.pane, &name, engine)) {
                    Some(id) => id,
                    None => return "error  NyX could not open a web pane".into(),
                }
            }
            None => return "error  no page yet: run nyx web open URL first".into(),
        };
        if matches!(command, browsing::Command::Open(_)) {
            self.uncover_page(id);
        }
        let command = command.and(more);
        self.look_at_page(id);
        // What nobody took is not known to the agent.
        for ticket in self.tickets.unheard(id) {
            self.on_page(id, |page, _| page.unheard(ticket));
        }
        let ticket = self.tickets.open(id, now);
        self.on_page(id, |page, now| page.command(ticket, &name, command, web.timing.timeout, now));
        self.tickets.first(ticket)
    }

    /// An agent opens an address in web pane `id`: another page that fills
    /// its tab goes back in its place, and hidden pages show again, or this
    /// one would open unseen.
    fn uncover_page(&mut self, id: u64) {
        if self.web(id).is_none_or(|w| matches!(w.page.view().driver, browsing::Driver::Paused(_))) {
            return;
        }
        self.show_page(id);
    }

    /// The tab of pane `id`.
    fn tab_of(&self, id: u64) -> Option<&Tab> {
        self.windows.get(&self.panes.get(&id)?.window)?.tabs.iter().find(|t| t.tree.contains(id))
    }

    /// Web pane `id` shows in its tab: not hidden, nor behind another pane.
    fn show_page(&mut self, id: u64) {
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.iter_mut().find(|t| t.tree.contains(id))) else {
            return;
        };
        if webpanes::covers(tab.filled(), id) || tab.hidden().contains(&id) {
            tab.bigger = None;
            tab.hidden.clear();
            self.relayout(wid);
            self.update_ime_area(wid);
            self.redraw(wid);
        }
    }

    /// The panes `gone` close, or their programs ended: the pages among
    /// them, and those their programs drove, answer what is still waited
    /// for. A page whose terminal went stays, as the person's.
    fn leave_pages(&mut self, gone: &[u64]) {
        let pages: Vec<u64> = self
            .panes
            .values()
            .filter(|p| p.web.as_ref().is_some_and(|w| gone.contains(&p.id) || w.owner.is_some_and(|o| gone.contains(&o))))
            .map(|p| p.id)
            .collect();
        for id in pages {
            let closes = gone.contains(&id);
            let Some(web) = self.web_mut(id) else {
                continue;
            };
            web.owner = None;
            if closes {
                webpanes::set_takes(id, webpanes::Takes::default());
            }
            let why = if closes { "the page was closed" } else { "the terminal of this page ended" };
            let mut effects = web.page.leave(why, Instant::now());
            if closes {
                // Nothing more is asked of its view.
                effects.retain(|e| matches!(e, browsing::Effect::Reply { .. }));
            }
            self.web_effects(id, effects);
        }
    }

    /// Read what pane `id`'s page is at now from its view.
    fn look_at_page(&mut self, id: u64) {
        let Some(mut state) = self.browsers.get(&id).map(webview::view::View::state) else {
            return;
        };
        state.progress = webpanes::step(state.progress);
        let Some(web) = self.web_mut(id) else {
            return;
        };
        web.looked = Instant::now();
        let before = web.url().to_string();
        self.on_page(id, |page, now| page.changed(state, now));
        self.page_looked_at(id);
        if self.web(id).is_some_and(|w| w.url() != before) {
            self.mark_session();
        }
    }

    /// Read what pane `id`'s page fetches now, which nothing tells of.
    fn look_at_loads(&mut self, id: u64) {
        let fetching = self.browsers.get(&id).map(webview::view::View::fetching);
        if let (Some(fetching), Some(web)) = (fetching, self.web_mut(id)) {
            web.page.fetches(fetching);
        }
    }

    /// What happened in the web panes' views. Events of a pane that is gone
    /// do nothing.
    fn browser_events(&mut self) {
        use webview::browser::Event;
        for event in webview::browser::take_events() {
            match event {
                Event::Pressed(id) => {
                    if let Some(web) = self.web_mut(id) {
                        web.page.touched(Instant::now());
                    }
                }
                Event::Clicked(id) => {
                    if let Some(web) = self.web_mut(id) {
                        web.page.touched(Instant::now());
                    }
                    if let Some(wid) = self.panes.get(&id).map(|p| p.window) {
                        self.leave_web_fields(id);
                        self.give_keys_to_pane(wid);
                        self.focus_pane(wid, id);
                        self.sync_ime(wid);
                        self.redraw(wid);
                    }
                }
                Event::Changed(id) => self.look_at_page(id),
                Event::Committed(id) => {
                    self.look_at_page(id);
                    self.may_ask_again(id);
                    self.on_page(id, browsing::Page::committed);
                    self.page_came(id);
                }
                Event::Refused { pane, url, why } => self.on_page(pane, |page, now| page.refused(&url, &why, now)),
                Event::Ready { pane, since } => {
                    self.look_at_page(pane);
                    self.on_page(pane, |page, now| page.ready(since, now));
                }
                Event::Finished(id) => {
                    self.look_at_page(id);
                    self.on_page(id, browsing::Page::finished);
                }
                Event::Kept { pane, why } => {
                    self.look_at_page(pane);
                    self.page_stays(pane);
                    self.on_page(pane, |page, now| page.kept(&why, now));
                }
                Event::Again { pane, url, ours } => {
                    if let Some(browser) = self.browsers.get(&pane) {
                        if ours { browser.load(&url) } else { browser.load_made(&url) }
                    }
                }
                Event::Unsent { pane, why } => self.on_page(pane, |page, now| page.kept(&why, now)),
                Event::Failed { pane, url, failure } => {
                    self.page_stays(pane);
                    self.on_page(pane, |page, now| page.failed(url, failure, now));
                }
                Event::Blocked { pane, url } => self.on_page(pane, |page, now| page.blocked(url, now)),
                Event::Evaluated { pane, tag: SOURCE_TAG, result } => self.show_source(pane, result),
                Event::Evaluated { pane, tag, result } => {
                    self.look_at_loads(pane);
                    self.on_page(pane, |page, now| page.evaluated(tag, result, now));
                }
                Event::Holds { pane, tag, idle } => {
                    // What it still fetches is only known by looking.
                    self.look_at_page(pane);
                    self.on_page(pane, |page, now| page.holds(tag, idle, now));
                }
                Event::Shot { pane, tag, png } => {
                    self.on_page(pane, |page, now| page.shot(tag, png, |file, png| std::fs::write(file, png).is_ok(), now));
                }
                Event::Made { pane, tag, made } => {
                    self.on_page(pane, |page, now| page.made(tag, made, |file, png| std::fs::write(file, png).is_ok(), now));
                }
                Event::Moved { pane, tag, moved } => self.on_page(pane, |page, now| page.moved(tag, moved, now)),
                Event::NewTab { pane, url, front, asked } => {
                    let Some(wid) = self.panes.get(&pane).map(|p| p.window) else {
                        continue;
                    };
                    let Some(web) = self.web_mut(pane) else {
                        continue;
                    };
                    let kind = (web.profile, web.engine);
                    match web.page.new_window(&url, asked, Instant::now()) {
                        browsing::Window::Here(effects) => self.web_effects(pane, effects),
                        browsing::Window::Tab(opener) => {
                            if let Some(id) = self.add_web_tab(wid, kind, front) {
                                self.on_page(id, |page, _| page.go_from(&url, opener));
                            }
                        }
                    }
                }
                Event::Found { pane, text, matched, at, count } => {
                    if let Some(find) = self.web_mut(pane).and_then(|w| w.tools.find.as_mut()) {
                        find.found(&text, matched, at, count);
                        self.web_redraw(pane);
                    }
                }
                Event::Menu { pane, item, link } => self.page_menu(pane, item, link),
                Event::RulesReady { identifier, result } => match result {
                    Ok(()) => eprintln!("nyx: ad blocking is ready ({identifier})"),
                    Err(why) => eprintln!("nyx: ads are not blocked: {why}"),
                },
                Event::DownloadBegan { pane, id, began, chosen } => {
                    if let Some(web) = self.web_mut(pane) {
                        if chosen { web.page.chose(id) } else { web.page.began(id, began) }
                    }
                }
                Event::DownloadAsked { pane, id, host, name, foreign, began } => self.download_asked(pane, id, host, &name, (foreign, began)),
                Event::DownloadDone { pane, id, path } => self.download_over(pane, id, Ok(&path)),
                Event::DownloadFailed { pane, id, why } => self.download_over(pane, id, Err(&why)),
                Event::PermissionAsked { pane, id, host, kind } => self.permission_asked(pane, id, host, kind),
                Event::DialogAsked { pane, id, host, kind, message, default, ours } => {
                    self.look_at_page(pane);
                    let Some(web) = self.web_mut(pane) else {
                        continue;
                    };
                    if kind == webview::browser::Dialog::Leave && matches!(web.page.view().driver, browsing::Driver::Agent(_)) {
                        // What is there is the agent's, which goes on.
                        webview::browser::dialog_answer(id, webview::browser::Answer::Ok);
                        continue;
                    }
                    if web.page.dismisses(kind, &message) {
                        webview::browser::dialog_answer(id, webview::browser::Answer::Cancel);
                        self.web_redraw(pane);
                        continue;
                    }
                    if !web.page.view().loading {
                        web.dialogs.at_rest(Instant::now());
                    }
                    let told = web.dialogs.ask(id, host, kind, message, &default, ours);
                    let stays = kind == webview::browser::Dialog::Leave && told.as_ref().is_some_and(|t| t.1 == webview::browser::Answer::Cancel);
                    self.tell_dialogs(pane, told.into_iter().collect());
                    if stays && self.page_is_kept(pane) {
                        self.on_page(pane, browsing::Page::held);
                    }
                }
                Event::FilesAsked { pane, id, host, many, folders } => self.files_asked(pane, id, &host, many, folders),
                Event::PrintAsked { pane, id } => self.print_asked(pane, id),
                Event::Returned(id) => {
                    if let Some(wid) = self.panes.get(&id).map(|p| p.window) {
                        self.page_returned(wid, id);
                    }
                }
                Event::Withdrawn { pane, id } => {
                    webview::filepanel::close(id);
                    self.on_page(pane, |page, _| page.withdrawn(id));
                    if self.web_mut(pane).is_some_and(|w| w.dialogs.withdrawn(id)) {
                        self.dialogs_changed(pane);
                    }
                }
            }
        }
    }

    /// Does what is due at `now` for the web panes: a page's own delays, a
    /// look at the views that need one, tickets that ran out. When the next
    /// is due; `None` when nothing is.
    fn web_time(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut sooner = |at: Instant| next = Some(next.map_or(at, |n| n.min(at)));
        let ids: Vec<u64> = self.panes.iter().filter(|(_, p)| p.web.is_some()).map(|(&id, _)| id).collect();
        for id in ids {
            let wake = |app: &App| {
                let page = &app.web(id)?.page;
                let shown = app.browsers.get(&id).is_some_and(webview::view::View::visible);
                page.wake().filter(|_| webpanes::wakes(page.view().driver, shown))
            };
            if wake(self).is_some_and(|at| at <= now) {
                self.look_at_loads(id);
                self.on_page(id, |page, _| page.tick(now));
            }
            let search = |app: &App| app.web(id)?.tools.find.as_ref()?.due;
            if search(self).is_some_and(|at| at <= now) {
                self.search_page(id, true);
            }
            if let Some(at) = search(self) {
                sooner(at);
            }
            // A page visited meanwhile, or another day.
            if self.update_web_list(id) {
                self.web_redraw(id);
            }
            let every = |app: &App| {
                let shown = app.browsers.get(&id)?.visible();
                let web = app.web(id)?;
                Some(web.looked + webpanes::look_every(shown, web.page.view().loading)?)
            };
            if every(self).is_some_and(|at| at <= now) {
                self.look_at_page(id);
            }
            if let Some(at) = every(self) {
                sooner(at);
            }
            // Never at once: something always due would spin the loop.
            if let Some(at) = wake(self) {
                sooner(at.max(now + Duration::from_millis(10)));
            }
        }
        for (page, ticket) in self.tickets.sweep(now) {
            self.on_page(page, |page, now| page.forget(ticket, now));
        }
        if let Some(at) = self.tickets.due() {
            sooner(at);
        }
        if self.downloads.due().is_some_and(|at| at <= now) && self.downloads.look(now, webview::browser::download_progress) {
            self.redraw_webs();
        }
        if let Some(at) = self.downloads.due() {
            sooner(at);
        }
        if self.stores.due().is_some_and(|at| at <= now) {
            self.stores.save();
        }
        if let Some(at) = self.stores.due() {
            sooner(at);
        }
        next
    }
}

/// The tag `Browser::source` answers with: a page counts its own from 1.
const SOURCE_TAG: u64 = u64::MAX;
/// How long the files that sources are shown from are kept.
const SOURCE_KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// What web panes have for the person beside the page: what is remembered of
/// it, the search in it, the lists, and the buttons of the toolbar. An agent
/// that drives the page goes on meanwhile; only going to another page takes
/// it over, as from the address row.
impl App {
    /// Another page is in pane `id`'s view.
    fn page_came(&mut self, id: u64) {
        let Some(browser) = self.browsers.get(&id) else {
            return;
        };
        // A link led to another site than the one asked for.
        self.rule_page(id);
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        if let Some(host) = browser.host() {
            let zoom = web.zoom_of(&self.stores.sites, &host);
            if web.zoom != zoom {
                web.zoom = zoom;
                browser.set_zoom(zoom);
            }
        }
        if let Some(find) = &mut web.tools.find {
            find.new_page();
            web.rev += 1;
        }
        if web.private() {
            return;
        }
        let view = web.page.view();
        let (url, agent) = (view.url.to_string(), matches!(view.driver, browsing::Driver::Agent(_)));
        web.keeps.visited = Some((url.clone(), String::new()));
        // Coming back after a restart is no visit.
        if std::mem::take(&mut web.keeps.revisits) && self.stores.history.has(&url) {
            return;
        }
        // Its title comes later (see `page_looked_at`).
        self.stores.history.visit(&url, "", history::now(), agent);
        self.stores.visited(Instant::now());
    }

    /// The inspector goes from pane `id`'s page if an agent drives it.
    fn close_driven_inspector(&mut self, id: u64) {
        if let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut())
            && web.inspectable
            && matches!(web.page.view().driver, browsing::Driver::Agent(_))
            && let Some(browser) = self.browsers.get(&id)
        {
            browser.set_inspectable(false);
            web.inspectable = false;
        }
    }

    /// Pane `id`'s view was read: the history learns the page's title, and
    /// the inspector goes from a page an agent drives.
    fn page_looked_at(&mut self, id: u64) {
        self.close_driven_inspector(id);
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        let view = web.page.view();
        let title = view.title.to_string();
        if let Some((url, known)) = &mut web.keeps.visited
            && url == view.url
            && !title.is_empty()
            && *known != title
        {
            let told = self.stores.history.retitle(url, &title);
            *known = title;
            if told {
                self.stores.visited(Instant::now());
            }
        }
    }

    /// The chrome of every web pane may show something else (a star, a
    /// shield).
    fn redraw_webs(&mut self) {
        let ids: Vec<u64> = self.panes.iter().filter(|(_, p)| p.web.is_some()).map(|(&id, _)| id).collect();
        for id in ids {
            self.web_redraw(id);
        }
    }

    // The toolbar

    /// Adds pane `id`'s page to the bookmarks, or takes it out.
    fn bookmark_page(&mut self, id: u64) {
        let Some(web) = self.web(id) else {
            return;
        };
        let (url, title) = (web.url().to_string(), web.title());
        let had = self.stores.bookmarks.has(&url);
        if self.stores.bookmarks.toggle(&url, &title, history::now()) || had {
            self.stores.bookmarked(Instant::now());
            self.redraw_webs();
        }
    }

    /// Lets the ads of pane `id`'s site through, or blocks them again, and
    /// loads its page anew.
    fn toggle_ads(&mut self, id: u64) {
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        let Some(host) = browsing::host(web.url()).filter(|_| self.config.browser.block_ads) else {
            return;
        };
        let (off, private) = (!web.ads_off(&self.stores.sites, &host), web.private());
        if private {
            // Which sites were open in a private tab is not written down.
            web.keeps.ads.insert(host.clone(), off);
        } else {
            self.stores.sites.set_ads_off(&host, off);
            self.stores.settled(Instant::now());
        }
        // The site's other pages follow with what they load next.
        for (at, browser) in &self.browsers {
            let own = self.panes.get(at).and_then(|p| p.web.as_ref()).is_some_and(|w| !w.private());
            if *at == id || (!private && own && browser.host().as_ref() == Some(&host)) {
                browser.rules(!off);
            }
        }
        self.close_web_list(id);
        self.on_page(id, |page, _| page.reload());
        self.redraw_webs();
    }

    fn fills_tab(&self, wid: WindowId, id: u64) -> bool {
        self.windows.get(&wid).and_then(|w| w.tabs.get(w.active)).is_some_and(|t| t.filled() == Some(id))
    }

    /// Web pane `id`, which has the focus, over its whole tab, or back in
    /// its place. The other panes go on behind it.
    fn toggle_bigger(&mut self, wid: WindowId, id: u64) {
        let fills = self.fills_tab(wid, id);
        let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.get_mut(w.active)) else {
            return;
        };
        tab.bigger = (!fills).then_some(id);
        self.relayout(wid);
        self.web_redraw(id);
        self.update_ime_area(wid);
    }

    /// Hide the web panes of the active tab, whose pages go on running, or
    /// show them again where they were; with none there, open an empty one
    /// beside the focused pane.
    fn toggle_web_panes(&mut self, wid: WindowId) {
        let Some(tab) = self.windows.get(&wid).and_then(|w| w.tabs.get(w.active)) else {
            return;
        };
        let (focus, panes) = (tab.focus, tab.tree.ids());
        let webs: Vec<u64> = panes.iter().copied().filter(|&id| self.web(id).is_some()).collect();
        let hide = match webpanes::toggled(!tab.hidden().is_empty(), webs.len(), panes.len()) {
            webpanes::Toggle::Hide => true,
            webpanes::Toggle::Show => false,
            webpanes::Toggle::Open => {
                let web = Web::new(PERSONS, None, &self.browsing);
                if let Some(id) = self.add_page_beside(focus, web) {
                    self.focus_pane(wid, id);
                    self.edit_address(id);
                }
                return;
            }
            webpanes::Toggle::Nothing => return,
        };
        // From a page the focus goes to the terminal that drives it, else to
        // the pane next to it.
        let owner = self.web(focus).and_then(|w| w.owner).filter(|id| panes.contains(id));
        let beside = tab.tree.clone().remove(focus);
        let next = webpanes::in_sight([focus].into_iter().chain(owner).chain(beside).chain(panes), &webs);
        let Some(tab) = self.windows.get_mut(&wid).and_then(|w| w.tabs.get_mut(w.active)) else {
            return;
        };
        tab.bigger = None;
        tab.hidden = if hide { webs } else { Vec::new() };
        if let Some(next) = next.filter(|&id| id != focus) {
            // Lays the tab out too.
            self.focus_pane(wid, next);
            return;
        }
        self.relayout(wid);
        self.update_ime_area(wid);
        self.redraw(wid);
    }

    /// An entry of NyX's was chosen in the menu of pane `id`'s page.
    fn page_menu(&mut self, id: u64, item: webview::browser::MenuItem, link: Option<String>) {
        use webview::browser::MenuItem;
        let Some((wid, web)) = self.panes.get(&id).and_then(|p| Some((p.window, p.web.as_ref()?))) else {
            return;
        };
        let kind = (web.profile, web.engine);
        match item {
            MenuItem::OpenLinkInNewTab => {
                if let Some(url) = link.filter(|url| browsing::host(url).is_some()) {
                    self.open_web_tab(wid, kind, Some(&url), false);
                }
            }
            MenuItem::CopyAddress => {
                let url = web.url().to_string();
                self.set_clipboard(url);
            }
            MenuItem::ViewSource => self.ask_source(id),
            MenuItem::InspectElement => self.inspect_page(id),
            MenuItem::Print => self.print_page(id),
        }
    }

    // Source and inspector

    /// Asks pane `id`'s page for its source, which `show_source` gets. Not a
    /// private page: it is shown from a file, and nothing of it is written.
    fn ask_source(&mut self, id: u64) {
        if self.web(id).is_some_and(|w| !w.private())
            && let Some(browser) = self.browsers.get(&id)
        {
            browser.source(SOURCE_TAG);
        }
    }

    /// Shows the source of pane `id`'s page in a new tab. NyX shows text
    /// only from a file, so it goes in one of its own in the cache folder.
    fn show_source(&mut self, id: u64, html: Result<String, String>) {
        static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let Some((wid, web)) = self.panes.get(&id).and_then(|p| Some((p.window, p.web.as_ref()?))) else {
            return;
        };
        let html = match html {
            Ok(html) => html,
            Err(why) => return eprintln!("nyx: cannot read the source of a page: {why}"),
        };
        let Some(dir) = dirs::cache_dir().map(|d| d.join("Nyx/page-source")) else {
            return;
        };
        let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = webtools::source_name(browsing::host(web.url()).as_deref(), count, history::now());
        if let Err(err) = webhistory::write(&dir.join(&name), html) {
            return eprintln!("nyx: cannot write the source of a page: {err}");
        }
        forget_sources(&dir);
        // As text whatever the config says: a preview would show the page.
        if let Err(err) = self.add_tab_at(wid, Some(dir), Some((&name, startup::Editor::Builtin)), None) {
            eprintln!("nyx: cannot show the source of a page: {err}");
        }
    }

    /// Opens WebKit's inspector on pane `id`'s page. Not while an agent
    /// drives it: what is changed there would be under its hands.
    fn inspect_page(&mut self, id: u64) {
        let Some(web) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()) else {
            return;
        };
        if matches!(web.page.view().driver, browsing::Driver::Agent(_)) {
            return;
        }
        if web.engine == browsing::Engine::Chrome {
            return self.on_page(id, |page, now| page.refused("", "NyX has no inspector for a page in Chrome", now));
        }
        if let Some(browser) = self.browsers.get(&id) {
            web.inspectable = browser.set_inspectable(true) && browser.inspect();
            if !web.inspectable {
                browser.set_inspectable(false);
            }
            web.page.inspected(web.inspectable);
            self.web_redraw(id);
        }
    }

    // Find in page

    /// Opens the search in pane `id`'s page, or gives its field the keys,
    /// what is there selected.
    fn web_find(&mut self, id: u64) {
        // An empty pane has nothing to search.
        if !self.browsers.contains_key(&id) {
            return;
        }
        self.cancel_address(id);
        self.close_web_list(id);
        // Of the page's dialog, which has the keys until now.
        if let Some(wid) = self.panes.get(&id).map(|p| p.window) {
            self.end_composition(wid, Some(id));
        }
        let Some(web) = self.web_mut(id) else {
            return;
        };
        let find = web.tools.find.get_or_insert_default();
        find.keys = true;
        find.field.select_all();
        web.tools.refresh();
        self.web_redraw(id);
    }

    /// Closes the search and takes its marks off the page.
    fn close_web_find(&mut self, id: u64) {
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        self.end_composition(wid, Some(id));
        if self.web_mut(id).and_then(|w| w.tools.find.take()).is_some() {
            if let Some(browser) = self.browsers.get(&id) {
                browser.find_clear();
            }
            self.web_redraw(id);
        }
    }

    /// Goes to the next match of what is in the search field, or the one
    /// before.
    fn search_page(&mut self, id: u64, forward: bool) {
        let Some(browser) = self.browsers.get(&id) else {
            return;
        };
        let Some(find) = self.panes.get_mut(&id).and_then(|p| p.web.as_mut()?.tools.find.as_mut()) else {
            return;
        };
        let (text, new) = find.ask();
        if new {
            browser.find_clear();
        }
        browser.find(&text, forward);
        self.web_redraw(id);
    }

    /// A key while the search field of web pane `id` has them.
    fn web_find_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, event: &KeyEvent, mods: ModifiersState, action: Option<Action>) {
        use webpanes::FieldKey;
        let asks = self.web_offers(wid, id).open;
        match webpanes::field_key(&event.logical_key, input::shortcut_key(event, mods).as_deref(), mods, action, asks) {
            FieldKey::Commit => self.search_page(id, !mods.shift_key()),
            FieldKey::Step(by) => self.search_page(id, by > 0),
            // Held down, it closed something else before.
            key if event.repeat && !webpanes::find_repeats(key) => {}
            FieldKey::Cancel => self.close_web_find(id),
            FieldKey::Pane(used) => self.use_key(event_loop, wid, id, used, event.repeat),
            key => self.web_field_key(id, key, event),
        }
    }

    // Lists

    /// Shows the list `kind` in the focused web pane, else in one of the
    /// tab, else in a new web tab; or closes it where it is open already.
    fn web_list(&mut self, wid: WindowId, kind: ui::webextras::ListKind) {
        let focus = self.focused_pane(wid);
        let here = self.windows.get(&wid).and_then(|w| w.tabs.get(w.active)).map(|t| t.tree.ids()).unwrap_or_default();
        let web = focus.into_iter().chain(here).find(|&id| self.web(id).is_some());
        self.give_keys_to_pane(wid);
        let Some(id) = web.or_else(|| self.open_web_tab(wid, PERSONS, None, true)) else {
            return;
        };
        let open = self.web(id).and_then(|w| w.tools.list.as_ref()).is_some_and(|l| l.shown.kind == kind);
        if open && focus == Some(id) {
            return self.close_web_list(id);
        }
        self.focus_pane(wid, id);
        self.cancel_address(id);
        self.close_web_find(id);
        if !open {
            self.close_web_list(id);
            if let Some(web) = self.web_mut(id) {
                web.tools.list = Some(webtools::Listing::new(kind));
                web.tools.refresh();
            }
            self.update_web_list(id);
        }
        self.web_redraw(id);
    }

    fn close_web_list(&mut self, id: u64) {
        let Some(wid) = self.panes.get(&id).filter(|p| p.web.as_ref().is_some_and(|w| w.tools.list.is_some())).map(|p| p.window) else {
            return;
        };
        self.end_composition(wid, Some(id));
        if let Some(web) = self.web_mut(id) {
            web.tools.list = None;
        }
        self.web_redraw(id);
    }

    /// Makes the rows of pane `id`'s list again if what they are made from
    /// changed; whether it did.
    fn update_web_list(&mut self, id: u64) -> bool {
        let Some(pane) = self.panes.get_mut(&id) else {
            return false;
        };
        let scale = self.windows.get(&pane.window).map_or(1.0, Win::scale);
        let Some(list) = pane.web.as_mut().and_then(|w| w.tools.list.as_mut()) else {
            return false;
        };
        let s = &self.stores;
        list.update_in_place(&s.history, &s.bookmarks, &s.downloads, s.rev(), (webtools::Clock::read(), scale))
    }

    /// The height of the rows' part of pane `id`'s list and the scale, in
    /// pixels.
    fn web_list_room(&mut self, id: u64) -> Option<(f32, f32)> {
        let pane = self.panes.get(&id)?;
        let win = self.windows.get(&pane.window)?;
        let (_, rect) = *win.rects.iter().find(|(p, _)| *p == id)?;
        let web = pane.web.as_ref()?;
        let list = web.tools.list.as_ref()?;
        let tab = win.tabs.get(win.active)?;
        let downloads = downloads_band(&self.downloads, &self.panes, tab, id);
        let extras = web.extras(&self.stores, self.config.browser.block_ads, tab.bigger(id), downloads);
        let (scale, gpu) = (win.scale(), self.gpu.as_mut()?);
        let page = ui::webpane::bands(rect, &web.page.view(), &extras, scale, gpu).page;
        Some((ui::webextras::list_bands(page, &list.shown, scale, gpu).rows.h, scale))
    }

    /// Moves the choice in pane `id`'s list by `by` rows, or pages, and
    /// scrolls to it.
    fn step_web_list(&mut self, id: u64, by: isize, pages: bool) {
        let Some((room, scale)) = self.web_list_room(id) else {
            return;
        };
        let Some(list) = self.web_mut(id).and_then(|w| w.tools.list.as_mut()) else {
            return;
        };
        let row = ui::webextras::list_row_place(&list.shown, 0, scale).map_or(1.0, |(_, h)| h.max(1.0));
        let rows = if pages { ((room / row) as isize - 1).max(1) } else { 1 };
        list.step(by * rows);
        if let Some(place) = list.shown.chosen.and_then(|c| ui::webextras::list_row_place(&list.shown, c, scale)) {
            // From where it is drawn: the list may have got shorter.
            let from = webtools::scroll_within(list.shown.scroll, ui::webextras::list_content_height(&list.shown, scale), room);
            list.shown.scroll = webtools::scroll_to(from, place, room);
        }
        self.web_redraw(id);
    }

    /// The wheel moved over pane `id`'s list, by `points`.
    fn scroll_web_list(&mut self, id: u64, points: f32) {
        let Some((room, scale)) = self.web_list_room(id) else {
            return;
        };
        let Some(list) = self.web_mut(id).and_then(|w| w.tools.list.as_mut()) else {
            return;
        };
        let content = ui::webextras::list_content_height(&list.shown, scale);
        let from = webtools::scroll_within(list.shown.scroll, content, room);
        let to = webtools::scroll_within(from + points * scale, content, room);
        if to != list.shown.scroll {
            list.shown.scroll = to;
            self.web_redraw(id);
        }
    }

    /// Opens row `row` of pane `id`'s list there; a file, in its app.
    fn open_listed(&mut self, id: u64, row: usize) {
        if self.lists_downloads(id) {
            return self.on_file(id, row, sidebar_menu::appkit::open);
        }
        let Some(url) = self.web(id).and_then(|w| w.tools.list.as_ref()?.url(row)).map(str::to_string) else {
            return;
        };
        self.close_web_list(id);
        self.on_page(id, |page, _| page.go(&url));
    }

    /// Takes the chosen row out of what pane `id` lists.
    fn remove_listed(&mut self, id: u64) {
        use ui::webextras::ListKind;
        let Some((kind, url)) = self.web(id).and_then(|w| w.tools.list.as_ref()).and_then(|l| Some((l.shown.kind, l.chosen()?.to_string()))) else {
            return;
        };
        let now = Instant::now();
        match kind {
            ListKind::History if self.stores.history.remove(&url) => self.stores.visited(now),
            ListKind::Bookmarks if self.stores.bookmarks.remove(&url) => self.stores.bookmarked(now),
            ListKind::Downloads if url.parse().is_ok_and(|n| self.stores.downloads.remove(n)) => self.stores.downloaded(now),
            _ => return,
        }
        self.update_web_list(id);
        self.redraw_webs();
    }

    /// A key while web pane `id` shows a list: its filter has the keys, or
    /// the sheet that asks what to clear.
    fn web_list_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, event: &KeyEvent, mods: ModifiersState, action: Option<Action>) {
        use webpanes::{FieldKey, KeyUse};
        let shortcut = input::shortcut_key(event, mods);
        if self.web(id).and_then(|w| w.tools.list.as_ref()).is_some_and(|l| l.shown.clear.is_some()) {
            match event.logical_key {
                Key::Named(NamedKey::Escape) => self.set_clear_sheet(id, None),
                Key::Named(NamedKey::Enter) if mods.is_empty() && !event.repeat => {
                    // Only what is on screen to be read is agreed to.
                    let go = ui::webextras::Hit::ClearGo;
                    let shown = |w: &Win| w.chrome.as_ref().is_some_and(|(_, l)| l.hits.iter().any(|(_, h)| matches!(h, Hit::WebExtra(_, h) if *h == go)));
                    if self.windows.get(&wid).is_some_and(shown) {
                        self.clear_browsing_data(id);
                    }
                }
                _ => {
                    let used = webpanes::key_use(&event.logical_key, shortcut.as_deref(), mods, action, self.web_offers(wid, id));
                    if matches!(used, KeyUse::Run(_)) {
                        self.use_key(event_loop, wid, id, used, event.repeat);
                    }
                }
            }
            return;
        }
        if event.logical_key == Key::Named(NamedKey::Backspace) && mods == ModifiersState::SUPER {
            if !event.repeat {
                self.remove_listed(id);
            }
            return;
        }
        let asks = self.web_offers(wid, id).open;
        match webpanes::field_key(&event.logical_key, shortcut.as_deref(), mods, action, asks) {
            FieldKey::Step(by) => self.step_web_list(id, by, false),
            FieldKey::Page(by) => self.step_web_list(id, by, true),
            // Held down, Esc closed the sheet, or left the address.
            FieldKey::Commit | FieldKey::Cancel if event.repeat => {}
            FieldKey::Commit => {
                if let Some(row) = self.web(id).and_then(|w| w.tools.list.as_ref()?.shown.chosen) {
                    self.open_listed(id, row);
                }
            }
            FieldKey::Cancel => self.close_web_list(id),
            // The page is not to be seen: it is not zoomed either.
            FieldKey::Pane(KeyUse::Zoom(_)) => {}
            FieldKey::Pane(used) => self.use_key(event_loop, wid, id, used, event.repeat),
            key => self.web_field_key(id, key, event),
        }
    }

    fn set_clear_sheet(&mut self, id: u64, sheet: Option<ui::webextras::Clear>) {
        let Some(wid) = self.panes.get(&id).map(|p| p.window) else {
            return;
        };
        self.end_composition(wid, Some(id));
        if let Some(list) = self.web_mut(id).and_then(|w| w.tools.list.as_mut()) {
            list.shown.clear = sheet;
            self.web_redraw(id);
        }
    }

    /// Whether pane `id` can show `sheet`: one not seen would only take the
    /// keys.
    fn sheet_has_room(&mut self, id: u64, sheet: ui::webextras::Clear) -> bool {
        let Some((bands, scale)) = self.web_bands(id) else {
            return false;
        };
        let asks = ui::webextras::List { clear: Some(sheet), ..Default::default() };
        self.gpu.as_mut().is_some_and(|gpu| ui::webextras::list_bands(bands.page, &asks, scale, gpu).sheet.is_some())
    }

    /// Clears what is ticked in the sheet of pane `id`'s list.
    fn clear_browsing_data(&mut self, id: u64) {
        use browsing::Profile;
        let Some(what) = self.web(id).and_then(|w| w.tools.list.as_ref()?.shown.clear).filter(ui::webextras::Clear::any) else {
            return;
        };
        self.set_clear_sheet(id, None);
        if what.history {
            self.stores.history.clear();
            self.stores.visited(Instant::now());
            // Not in a while: it is to be gone now.
            self.stores.save();
        }
        if what.cookies || what.cache {
            webview::browser::clear_data(Profile::Person, what.cookies, what.cache);
            if what.agents == Some(true) {
                webview::browser::clear_data(Profile::Agent, what.cookies, what.cache);
            }
        }
        if what.chrome == Some(true) {
            let proxy = self.proxy.clone();
            webview::chrome::delete_profile(move |result| {
                let _ = proxy.send_event(UserEvent::ChromeCleared(result));
            });
        }
        self.update_web_list(id);
        self.web_redraw(id);
    }

    /// A click on something `ui::webextras` drew in web pane `id`.
    fn web_extra_click(&mut self, wid: WindowId, id: u64, hit: ui::webextras::Hit) {
        use ui::webextras::Hit as Extra;
        if let Extra::Suggestion(row) = hit {
            let url = self.web(id).and_then(|w| w.tools.suggest.url(row)).map(str::to_string);
            self.cancel_address(id);
            self.close_web_list(id);
            if let Some(url) = url {
                self.on_page(id, |page, _| page.go(&url));
            }
            return;
        }
        self.cancel_address(id);
        match hit {
            Extra::Star => self.bookmark_page(id),
            Extra::Shield => self.toggle_ads(id),
            Extra::Bigger => self.toggle_bigger(wid, id),
            Extra::FindField | Extra::ListFilter => {
                self.end_composition(wid, Some(id));
                if let Some(web) = self.web_mut(id) {
                    if let Some(find) = &mut web.tools.find {
                        find.keys = true;
                    }
                    // Clicked: nothing selected, to type on.
                    if let Some(field) = web.tools.field_mut() {
                        field.end();
                    }
                    web.tools.refresh();
                }
                self.web_redraw(id);
            }
            Extra::FindNext => self.search_page(id, true),
            Extra::FindPrevious => self.search_page(id, false),
            Extra::FindClose => self.close_web_find(id),
            Extra::ListRow(row) => self.open_listed(id, row),
            Extra::ListClear if self.lists_downloads(id) => {
                self.stores.downloads.clear();
                self.stores.downloaded(Instant::now());
                // Not in a while: it is to be gone now.
                self.stores.save();
                self.update_web_list(id);
                self.redraw_webs();
            }
            Extra::ListClear => {
                let separate = self.config.browser.agent_profile == config::AgentProfile::Separate;
                let sheet = webtools::clear_sheet(separate, webview::chrome::has_profile());
                let room = self.sheet_has_room(id, sheet);
                if let Some(list) = self.web_mut(id).and_then(|w| w.tools.list.as_mut()) {
                    list.shown.cramped = (!room).then_some(sheet);
                }
                if room {
                    self.set_clear_sheet(id, Some(sheet));
                } else {
                    // The status line says to make the pane bigger.
                    self.web_redraw(id);
                }
            }
            Extra::ClearHistory | Extra::ClearCookies | Extra::ClearCache | Extra::ClearAgents | Extra::ClearChrome => {
                if let Some(clear) = self.web_mut(id).and_then(|w| w.tools.list.as_mut()?.shown.clear.as_mut()) {
                    match hit {
                        Extra::ClearHistory => clear.history ^= true,
                        Extra::ClearCookies => clear.cookies ^= true,
                        Extra::ClearCache => clear.cache ^= true,
                        Extra::ClearChrome => clear.chrome = clear.chrome.map(|on| !on),
                        _ => clear.agents = clear.agents.map(|on| !on),
                    }
                    self.web_redraw(id);
                }
            }
            Extra::ClearCancel => self.set_clear_sheet(id, None),
            Extra::ClearGo => self.clear_browsing_data(id),
            Extra::ListShow(row) => self.on_file(id, row, sidebar_menu::appkit::reveal),
            Extra::DownloadCancel(row) => {
                if let Some(row) = self.downloads.row(row) {
                    webview::browser::download_cancel(row.id);
                    self.downloads.drop(row.id);
                    self.on_page(row.pane, |page, now| page.downloaded(row.id, Err("the person cancelled it"), now));
                    self.redraw_webs();
                }
            }
            Extra::DownloadShow(row) => {
                if let Some(row) = self.downloads.row(row)
                    && let Err(why) = sidebar_menu::appkit::reveal(&row.path)
                {
                    eprintln!("nyx: cannot show {}: {why}", row.path.display());
                }
            }
            Extra::DownloadsClear => {
                self.downloads.clear();
                self.redraw_webs();
            }
            Extra::DialogField => {
                self.leave_web_fields(id);
                self.close_web_list(id);
                self.end_composition(wid, Some(id));
                if let Some(web) = self.web_mut(id) {
                    if let Some(field) = web.dialogs.field_mut() {
                        field.end();
                    }
                    web.refresh();
                }
                self.web_redraw(id);
            }
            Extra::DialogOk => self.answer_dialog(wid, id, true),
            Extra::DialogCancel => self.answer_dialog(wid, id, false),
            Extra::DialogStop => {
                if let Some(web) = self.web_mut(id) {
                    web.dialogs.tick();
                }
                self.web_redraw(id);
            }
            Extra::None | Extra::Suggestion(_) => {}
        }
    }
}

/// What a page asks of the person beside its content: files to keep, things of
/// this Mac to use, its dialogs, files to send. An agent that drives the page
/// answers none of it.
impl App {
    // Downloads

    /// Pane `pane`'s page sends the file `name`: download `id`. `foreign`: a
    /// frame of another site does. `began`: when.
    fn download_asked(&mut self, pane: u64, id: u64, host: String, name: &str, (foreign, began): (bool, Instant)) {
        let name = webdownloads::file_name(name);
        let Some(web) = self.web_mut(pane) else {
            webview::browser::download_cancel(id);
            return;
        };
        let private = web.private();
        let asked = web.page.download(id, &name, &host, foreign, began, Instant::now());
        self.downloads.offer(webdownloads::Offer { id, pane, name, host, private });
        match asked {
            Some(effects) => self.web_effects(pane, effects),
            None => self.start_download(id),
        }
    }

    /// Lets download `id` go to the Downloads folder, under a name nothing
    /// there has.
    fn start_download(&mut self, id: u64) {
        let Some(offer) = self.downloads.take_offer(id) else {
            return;
        };
        let (pane, now) = (offer.pane, Instant::now());
        let dir = dirs::download_dir().or_else(|| dirs::home_dir().map(|h| h.join("Downloads"))).unwrap_or_default();
        let made = std::fs::create_dir_all(&dir);
        let free = webdownloads::names(&offer.name)
            .map(|name| dir.join(name))
            // One on its way there may not have made its file yet.
            .find(|path| made.is_ok() && !self.downloads.writes(path) && webview::browser::download_to(id, path));
        let there = free.is_some();
        let path = free.unwrap_or_else(|| dir.join(&offer.name));
        self.downloads.start(offer, path, now);
        if there {
            self.redraw_webs();
        } else {
            webview::browser::download_cancel(id);
            self.download_over(pane, id, Err("NyX could not write to the Downloads folder"));
        }
    }

    /// Download `id` is not wanted.
    fn drop_download(&mut self, id: u64) {
        self.downloads.take_offer(id);
        webview::browser::download_cancel(id);
    }

    /// Download `id` of pane `pane` is over; the pane may be gone.
    fn download_over(&mut self, pane: u64, id: u64, result: Result<&Path, &str>) {
        let size = result.map(|path| path.metadata().map_or(0, |m| m.len())).map_err(str::to_string);
        self.downloads.take_offer(id);
        if let Some(Some(record)) = self.downloads.end(id, size, history::now()) {
            self.stores.downloads.add(record);
            self.stores.downloaded(Instant::now());
        }
        self.on_page(pane, |page, now| page.downloaded(id, result, now));
        self.forget_private_downloads();
        self.redraw_webs();
    }

    /// Once no private tab is open, nothing says what they downloaded.
    fn forget_private_downloads(&mut self) {
        let private = self.panes.values().any(|p| p.web.as_ref().is_some_and(Web::private));
        if !private && self.downloads.forget_private() {
            self.redraw_webs();
        }
    }

    /// NyX quits: what is under way ends, and the list says so.
    fn end_downloads(&mut self) {
        for row in self.downloads.going() {
            let stopped = webview::browser::download_cancel(row.id);
            if let Some(Some(record)) = self.downloads.end(row.id, webdownloads::at_quit(&row.path, stopped), history::now()) {
                self.stores.downloads.add(record);
                self.stores.downloaded(Instant::now());
            }
        }
    }

    fn lists_downloads(&self, id: u64) -> bool {
        self.web(id).and_then(|w| w.tools.list.as_ref()).is_some_and(|l| l.shown.kind == ui::webextras::ListKind::Downloads)
    }

    /// Does `act` with the file of row `row` of pane `id`'s list, or lets the
    /// list say that it is gone.
    fn on_file(&mut self, id: u64, row: usize, act: fn(&Path) -> Result<(), String>) {
        let number = self.web(id).and_then(|w| w.tools.list.as_ref()?.url(row)?.parse().ok());
        let Some(record) = number.and_then(|n| self.stores.downloads.get(n)) else {
            return;
        };
        if record.failed.is_some() {
            // Nothing of it was kept: a file there now is another.
            return;
        }
        if record.path.symlink_metadata().is_err() {
            self.stores.look_again();
            self.update_web_list(id);
            return self.redraw_webs();
        }
        if let Err(why) = act(&record.path) {
            eprintln!("nyx: cannot open {}: {why}", record.path.display());
        }
    }

    // Permissions

    /// The page of `host` in pane `pane` asks to use `kind`. The person is
    /// asked unless they always allow it there; a private tab always asks.
    fn permission_asked(&mut self, pane: u64, id: u64, host: String, kind: webview::browser::Permission) {
        let Some(web) = self.web(pane) else {
            webview::browser::permission_answer(id, false);
            return;
        };
        let kinds = webpanes::permitted(kind);
        if !web.private() && !kinds.is_empty() && kinds.iter().all(|k| self.stores.sites.allowed(&host, *k)) {
            webview::browser::permission_answer(id, true);
            return;
        }
        self.on_page(pane, |page, now| page.permission(id, host, kind, now));
    }

    // Dialogs

    /// Gives WebKit the answers to dialogs of pane `id`'s page, and shows the
    /// next one.
    fn tell_dialogs(&mut self, id: u64, told: Vec<webdialogs::Told>) {
        for (dialog, answer) in told {
            webview::browser::dialog_answer(dialog, answer);
        }
        self.dialogs_changed(id);
    }

    /// Another dialog of pane `id`'s page is shown, or none: the page's side
    /// hears of it, and the keys follow.
    fn dialogs_changed(&mut self, id: u64) {
        let Some(web) = self.web(id) else {
            return;
        };
        let says = web.dialogs.shown().map(|d| d.message.clone());
        self.on_page(id, |page, now| page.dialog(says.as_deref(), now));
        self.web_redraw(id);
        if let Some(wid) = self.panes.get(&id).map(|p| p.window) {
            self.sync_ime(wid);
        }
    }

    /// The person answers the dialog of web pane `id`.
    fn answer_dialog(&mut self, wid: WindowId, id: u64, ok: bool) {
        if self.web(id).is_some_and(Web::dialog_keys) {
            self.end_composition(wid, Some(id));
        }
        let stays = !ok && self.web(id).is_some_and(|w| w.dialogs.asks_to_leave());
        let told = self.web_mut(id).map(|w| w.dialogs.answer(ok, Instant::now())).unwrap_or_default();
        if !told.is_empty() {
            self.tell_dialogs(id, told);
            if stays {
                self.page_is_kept(id);
            }
        }
    }

    /// Pane `id`'s page, or a frame in it, was not left: when it was the
    /// page, nothing comes of the load. Whether it was.
    fn page_is_kept(&mut self, id: u64) -> bool {
        if !self.browsers.get(&id).is_some_and(webview::view::View::rests) {
            return false;
        }
        self.page_stays(id);
        self.on_page(id, browsing::Page::stayed);
        self.look_at_page(id);
        self.rule_page(id);
        // It may have been saved on its way.
        self.mark_session();
        true
    }

    /// Holds the page that is in pane `id` to what is set for ads on its site.
    fn rule_page(&self, id: u64) {
        if let (Some(web), Some(browser)) = (self.web(id), self.browsers.get(&id))
            && let Some(host) = browser.host()
        {
            browser.rules(self.config.browser.block_ads && !web.ads_off(&self.stores.sites, &host));
        }
    }

    /// Pane `id`'s page stays after all: its dialogs are shown again, unless
    /// the person stopped them.
    fn page_stays(&mut self, id: u64) {
        if let Some(web) = self.web_mut(id) {
            web.dialogs.stays();
        }
    }

    /// Another page is in pane `id`: its dialogs are shown again.
    fn may_ask_again(&mut self, id: u64) {
        if let Some(web) = self.web_mut(id) {
            web.dialogs.new_page();
        }
    }

    /// A key while the dialog of web pane `id` has them.
    fn web_dialog_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, id: u64, event: &KeyEvent, mods: ModifiersState, action: Option<Action>) {
        use webpanes::FieldKey;
        let asks = self.web_offers(wid, id).open;
        match webpanes::field_key(&event.logical_key, input::shortcut_key(event, mods).as_deref(), mods, action, asks) {
            key if event.repeat && !webpanes::field_repeats(key) => {}
            FieldKey::Commit => self.answer_dialog(wid, id, true),
            FieldKey::Cancel => self.answer_dialog(wid, id, false),
            FieldKey::Pane(used) => self.use_key(event_loop, wid, id, used, event.repeat),
            key => self.web_field_key(id, key, event),
        }
    }

    // Files and paper

    /// Pane `pane`'s page asks for files of the person's: they choose, or
    /// allowed the agent's step to give some.
    fn files_asked(&mut self, pane: u64, id: u64, host: &str, many: bool, folders: bool) {
        let driven = self.web(pane).is_some_and(|w| matches!(w.page.view().driver, browsing::Driver::Agent(_)));
        if driven {
            return self.on_page(pane, |page, now| page.files_asked(id, host, many, folders, browsing::sendable, now));
        }
        let shown = self.browsers.get(&pane).is_some_and(webview::view::View::visible);
        let content = self.panes.get(&pane).and_then(|p| self.windows.get(&p.window)).and_then(|w| content_view(&w.window));
        let opens = shown
            && content.is_some_and(|c| webview::filepanel::choose(&c, (pane, id), &webpanes::choose_files(host, many), many, folders));
        if !opens {
            webview::browser::files_answer(id, None);
        }
    }

    /// Pane `pane`'s page wants to print, and waits: question `id`. It may once
    /// for each click of the person, where it could show a message too.
    fn print_asked(&mut self, pane: u64, id: u64) {
        let room = self.web_bands_with(pane, Some(&Default::default())).is_some_and(|(b, _)| b.dialog.is_some());
        let shown = self.browsers.get(&pane).is_some_and(webview::view::View::visible);
        let may = room && shown && self.web_mut(pane).is_some_and(|w| w.page.prints(Instant::now()));
        if may && self.browsers.get(&pane).is_some_and(|b| b.print_asked(id)) {
            return;
        }
        webview::browser::print_over(id);
        let driven = self.web(pane).is_some_and(|w| matches!(w.page.view().driver, browsing::Driver::Agent(_)));
        let why = if driven {
            "the page wanted to print, which only the person can, once they take over"
        } else {
            "The page wanted to print; \u{2325}\u{2318}P prints it"
        };
        self.on_page(pane, |page, now| page.refused("", why, now));
    }

    /// The view of pane `id`'s page is back from the whole screen: it goes
    /// where the pane has it now, and gets the keys back.
    fn page_returned(&mut self, wid: WindowId, id: u64) {
        // It is in no window for a moment on its way there too.
        if self.browsers.get(&id).is_none_or(webview::view::View::is_full) {
            return;
        }
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // In sight again, whatever the last occlusion event said.
        win.occluded = false;
        self.sync_browsers(wid);
        self.sync_ime(wid);
        self.web_redraw(id);
    }

    /// Opens the system's print panel for pane `id`'s page. Not while an
    /// agent drives it: the page could change under the panel.
    fn print_page(&mut self, id: u64) {
        let driven = self.web(id).is_none_or(|w| matches!(w.page.view().driver, browsing::Driver::Agent(_)));
        let Some(browser) = self.browsers.get(&id).filter(|_| !driven) else {
            return;
        };
        if browser.engine() == browsing::Engine::Chrome {
            return self.on_page(id, |page, now| page.refused("", "NyX does not print a page in Chrome", now));
        }
        browser.print();
    }
}

/// Removes the files in `dir` that sources were shown from a while ago.
fn forget_sources(dir: &Path) {
    let Ok(files) = std::fs::read_dir(dir) else {
        return;
    };
    for file in files.flatten() {
        let old = file.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > SOURCE_KEPT));
        if old {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        startup::mark_once("resumed");
        if self.gpu.is_none() {
            event_loop.set_allows_automatic_window_tabbing(false);
            let gpu = match self.early.as_mut() {
                Some(early) => early.gpu(),
                None => Gpu::new(event_loop.owned_display_handle()),
            };
            self.gpu = Some(gpu);
            self.early = None;
            startup::mark("gpu ready");
            unbind_menu_quit();
            // The menu's Quit, the Dock and logout ask through here too.
            let proxy = self.proxy.clone();
            event_loop.on_terminate_request(move || {
                let _ = proxy.send_event(UserEvent::Quit);
            });
        }
        if self.windows.is_empty() {
            let restored = self
                .restore
                .take()
                .is_some_and(|saved| self.restore_session(event_loop, saved));
            // A directory given on the command line opens on top of the
            // restored session, or instead of the usual first window.
            if !restored && self.pending_open.is_empty() {
                self.open_window(event_loop, None);
            }
            startup::mark_once("window opened");
        }
        for open in std::mem::take(&mut self.pending_open) {
            self.open_request(event_loop, open);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Pty(id, event) => self.pty_event(event_loop, id, event),
            UserEvent::Git(id, info) => self.git_result(id, info),
            UserEvent::Open(open) if self.gpu.is_none() => self.pending_open.push(open),
            UserEvent::Open(open) => self.open_request(event_loop, open),
            UserEvent::Segment(segment) => self.set_segment(segment),
            UserEvent::Tabs(reply) => {
                let _ = reply.try_send(Ok(instance::format_tabs(&self.tab_list())));
            }
            UserEvent::SelectTab(select, reply) => {
                let _ = reply.try_send(self.select_numbered_tab(select).map(|()| String::new()));
            }
            UserEvent::Quit => self.quit(event_loop),
            UserEvent::Paths => {
                let ids: Vec<WindowId> = self.windows.keys().copied().collect();
                if let Some(wid) = self.link_wait.as_ref().and_then(|w| self.panes.get(&w.pane)).map(|p| p.window) {
                    self.open_waiting_link(wid);
                }
                for wid in ids {
                    self.update_link_hover(wid);
                }
            }
            UserEvent::Finder(wid) => self.finder_found(wid),
            UserEvent::History(wid) => self.history_read(wid),
            UserEvent::Sidebar(wid) => {
                if let Some(win) = self.windows.get_mut(&wid)
                    && win.sidebar.poll()
                {
                    win.window.request_redraw();
                    // The entry being renamed, or the folder a new one goes
                    // in, is gone: so is the field, and the keys go back to
                    // the tree.
                    if win.sidebar.field_lost() && drop_field(win) {
                        self.update_ime_area(wid);
                        self.sync_ime(wid);
                    }
                }
            }
            UserEvent::GitPanel(wid) => {
                if let Some(win) = self.windows.get_mut(&wid)
                    && win.git.poll()
                {
                    win.window.request_redraw();
                    // The panel switched, made or checked out a branch,
                    // committed or pulled: the branch chips and titles of
                    // the panes in that repository are read again now,
                    // not at their shell's next prompt.
                    if let Some(root) = win.git.take_changed() {
                        // The focused pane, which the panel follows, even
                        // when its directory is spelt another way.
                        let mut ids: Vec<u64> = self.panes.values().filter(|p| p.git.cwd.as_ref().is_some_and(|c| c.starts_with(&root))).map(|p| p.id).collect();
                        if let Some(id) = self.focused_pane(wid).filter(|id| !ids.contains(id)) {
                            ids.push(id);
                        }
                        for id in ids {
                            self.request_git(id);
                        }
                    }
                    self.update_ime_area(wid);
                    self.sync_ime(wid);
                }
            }
            UserEvent::Files(wid, job, result) => self.files_done(wid, job, result),
            UserEvent::Preview => self.preview_events(),
            UserEvent::Browser => self.browser_events(),
            UserEvent::ChromeCleared(result) => self.say(result.map_or_else(|why| why, |()| "The Chrome profile is deleted".into())),
            UserEvent::Web(web, reply, asked) => {
                // Held up (a question of NyX's was open), its sender was
                // told that NyX is busy: it must not run after all.
                let answer = if web.is_result() || !instance::too_late(asked, Instant::now()) {
                    Ok(self.web_request(&web))
                } else {
                    Err(instance::BUSY.to_string())
                };
                let _ = reply.try_send(answer);
            }
            UserEvent::PreviewPage(id, render, page) => self.preview_page(id, render, page),
            UserEvent::Images(id) => {
                let Some(pane) = self.panes.get(&id) else {
                    return;
                };
                let redraw = pane.term.lock().poll_images();
                if redraw
                    && let Some(win) = self.windows.get(&pane.window)
                {
                    win.window.request_redraw();
                }
            }
        }
    }

    /// Wakes the loop for synchronized updates that are about to time out;
    /// otherwise it sleeps until the next event.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // A click in a page moves the focus before who has the keys is
        // looked at below.
        self.browser_events();
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        for win in self.windows.values_mut() {
            match win.sync_redraw {
                Some(at) if at <= now => {
                    win.sync_redraw = None;
                    win.window.request_redraw();
                }
                Some(at) => next = Some(next.map_or(at, |n| n.min(at))),
                None => {}
            }
            // A shown sidebar looks for changed directories now and then,
            // while its window has the focus.
            if win.focused && win.sidebar_px() > 0.0 {
                let mut at = *win.sidebar.refresh_at.get_or_insert(now + sidebar::REFRESH);
                if at <= now {
                    win.sidebar.refresh();
                    at = now + sidebar::REFRESH;
                    win.sidebar.refresh_at = Some(at);
                }
                next = Some(next.map_or(at, |n| n.min(at)));
            }
            // The pointer has rested on a button: its tip, unless something
            // lies over the panes or another window is in use.
            let (tip, at) = win.tips.poll(now);
            if tip && win.focused && !win.menu_open() && !win.glass_open && win.finder.is_none() && win.history.is_none() {
                win.window.request_redraw();
            } else if tip {
                win.tips.put_away();
            }
            if let Some(at) = at {
                next = Some(next.map_or(at, |n| n.min(at)));
            }
            // The Git panel's "fetched … ago" says something else.
            let (fire, at) = win.git.due(now);
            if fire {
                win.window.request_redraw();
            }
            if let Some(at) = at {
                next = Some(next.map_or(at, |n| n.min(at)));
            }
            // GitHub is read again now and then while the panel shows in
            // the focused window.
            // A read started shows ("refreshing…"): drawn now, not at the
            // next event.
            let rev = win.git.rev();
            if let Some(at) = win.git.github_due(now, win.focused) {
                next = Some(next.map_or(at, |n| n.min(at)));
            }
            if win.git.rev() != rev {
                win.window.request_redraw();
            }
            // A note of the sidebar goes after a while.
            if let Some((_, at)) = &win.sidebar.note {
                let at = *at;
                if at <= now {
                    win.sidebar.note = None;
                    win.window.request_redraw();
                } else {
                    next = Some(next.map_or(at, |n| n.min(at)));
                }
            }
        }
        // Pages whose time has come, before the keys and the session are
        // looked at: they can change both.
        if let Some(at) = self.web_time(now) {
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        // Whatever moved the keys outside a window's own events (a pane
        // that ended, a reply from git) left the input method set for
        // what had them before.
        let wids: Vec<WindowId> = self.windows.keys().copied().collect();
        for wid in wids {
            self.sync_ime(wid);
        }
        match self.session_due {
            Some(at) if at <= now => self.save_session(),
            Some(at) => next = Some(next.map_or(at, |n| n.min(at))),
            None => {}
        }
        if self.closing_due.is_some_and(|at| at <= now) {
            self.drive_closing(event_loop);
        }
        if let Some(at) = self.closing_due {
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        // The files of the previews shown are looked at now and then.
        if let Some(at) = self.preview_look(now) {
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        for flash in [&mut self.glass_flash, &mut self.says.1] {
            match flash.poll(now) {
                status::FlashPoll::Expired => {
                    for win in self.windows.values() {
                        win.window.request_redraw();
                    }
                }
                status::FlashPoll::At(at) => next = Some(next.map_or(at, |n| n.min(at))),
                status::FlashPoll::Idle => {}
            }
        }
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    /// Quitting (also at logout or restart): keep the windows still open.
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.save_session();
        if !self.config.restore_session {
            // Of the sessions before that was turned off.
            self.stores.sweep_states(&Default::default());
        }
        self.end_downloads();
        self.stores.save();
        webview::chrome::quit();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: WindowEvent) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        // What has the keys may have changed: the input method follows.
        let keys = matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_) | WindowEvent::MouseInput { .. } | WindowEvent::Focused(_));
        match event {
            WindowEvent::CloseRequested => self.ask_close_window(event_loop, wid),
            WindowEvent::RedrawRequested => self.draw(wid),
            WindowEvent::KeyboardInput { event, .. } => self.keyboard(event_loop, wid, event),
            WindowEvent::Ime(ime) => self.ime(event_loop, wid, ime),
            WindowEvent::ModifiersChanged(mods) => {
                win.mods = mods.state();
                self.update_link_hover(wid);
            }
            WindowEvent::CursorMoved { position, .. } => self.cursor_moved(wid, position),
            WindowEvent::CursorLeft { .. } => {
                win.cursor_in = false;
                win.tip_over(Hit::None);
                if win.hover != Hit::None {
                    win.hover = Hit::None;
                    win.window.request_redraw();
                }
                self.update_link_hover(wid);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.mouse_input(event_loop, wid, state, button)
            }
            WindowEvent::MouseWheel { delta, .. } => self.mouse_wheel(wid, delta),
            WindowEvent::Resized(_) => {
                // The event can be stale: the one for the size the window was
                // created with arrives after the resize that opening the
                // window asks for. Laying out for it would reflow the whole
                // scrollback twice (and signal the shell twice), so go by the
                // size the window has now.
                let size = win.window.inner_size();
                if let Some(gpu) = self.gpu.as_ref() {
                    win.surface.resize(gpu, size.width, size.height);
                }
                win.size = size;
                // Its button is somewhere else now.
                win.popup = None;
                win.reveal_active = true;
                win.note_windowed_frame();
                let rows = ui::finder_rows(size.height as f32, win.scale());
                if let Some(finder) = win.finder.as_mut() {
                    finder.reveal(rows);
                }
                if let Some(history) = win.history.as_mut() {
                    history.reveal(rows);
                }
                self.relayout(wid);
                self.update_ime_area(wid);
                self.redraw(wid);
                self.mark_session();
            }
            WindowEvent::Moved(_) => {
                win.note_windowed_frame();
                self.mark_session();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                // The pixel size changes with the scale, and the `Resized`
                // that follows comes after this layout: lay out at the new
                // size now, so panes get one resize, not one at the stale
                // size and another at the right one. `Resized` then finds
                // the grid unchanged.
                let size = win.window.inner_size();
                if let Some(gpu) = self.gpu.as_ref() {
                    win.surface.resize(gpu, size.width, size.height);
                }
                win.size = size;
                self.refresh_metrics(Some(wid));
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    let focus = self.focused_pane(wid);
                    self.end_composition(wid, focus);
                    self.end_drags(wid);
                    // An open menu closes when the app or window goes to
                    // the back, as a system menu does.
                    if let Some(win) = self.windows.get_mut(&wid) {
                        win.sidebar.menu = None;
                        win.popup = None;
                        win.drop_tip();
                    }
                }
                let Some(win) = self.windows.get_mut(&wid) else {
                    return;
                };
                win.focused = focused;
                // The Git panel's popovers stay (see `Panel::window_focus`).
                win.git.window_focus(focused);
                if focused {
                    win.focused_at = Instant::now();
                    // A window with the focus is in sight, whatever the last
                    // occlusion event said: its previews show again.
                    win.occluded = false;
                }
                win.window.request_redraw();
                if let Some(pane) = self.focused(wid) {
                    pane.focus_report(focused);
                    if focused {
                        self.request_git(pane.id);
                    }
                }
            }
            WindowEvent::Occluded(occluded) => {
                win.occluded = occluded;
                if !occluded {
                    win.window.request_redraw();
                } else {
                    self.sync_previews(wid);
                    self.sync_browsers(wid);
                }
            }
            _ => {}
        }
        if keys {
            self.sync_ime(wid);
        }
    }
}

/// Scrolls an open menu in a window at scale `s` with `height` points for
/// it; whether it moved.
fn scroll_menu<T, R: sidebar_menu::Row>(menu: &mut sidebar_menu::Menu<T, R>, delta: MouseScrollDelta, s: f32, height: f32) -> bool {
    let steps = match delta {
        MouseScrollDelta::LineDelta(_, y) => {
            menu.scroll_px = 0.0;
            -y.round() as i32
        }
        MouseScrollDelta::PixelDelta(p) => wheel_steps(&mut menu.scroll_px, -p.y, (sidebar_menu::ITEM_H * s) as f64),
    };
    menu.scroll(steps as isize, height)
}

/// Whole `step`s in the pixel deltas added up in `acc`, which keeps the
/// rest for the next delta. A delta the other way drops the rest first, so
/// turning back scrolls after a full step, as going the first way did, and
/// a swipe never scrolls the wrong way at its start.
///
/// The rest is not dropped when a gesture starts: winit reports the start
/// of a swipe's momentum as a start too, and a swipe would then lose up to
/// a step where the finger lifts.
fn wheel_steps(acc: &mut f64, delta: f64, step: f64) -> i32 {
    if delta * *acc < 0.0 {
        *acc = 0.0;
    }
    *acc += delta;
    let n = (*acc / step).trunc();
    *acc -= n * step;
    n as i32
}

/// The wheel delta over a pane while Shift is held. macOS turns Shift+wheel
/// from an ordinary mouse into a horizontal scroll; panes only scroll
/// vertically, so a purely horizontal delta counts as a vertical one.
fn shift_wheel(delta: MouseScrollDelta) -> MouseScrollDelta {
    match delta {
        MouseScrollDelta::LineDelta(x, 0.0) => MouseScrollDelta::LineDelta(0.0, x),
        MouseScrollDelta::PixelDelta(p) if p.y == 0.0 => {
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, p.x))
        }
        delta => delta,
    }
}

fn window_size(grid: (usize, usize), m: CellMetrics) -> WindowSize {
    WindowSize::with_cells(grid.0 as u16, grid.1 as u16, m.cell_w as u16, m.cell_h as u16)
}

/// Inner window size in physical pixels whose content area holds exactly the
/// configured grid at these cell metrics.
fn window_px_for_grid(cfg: &Config, m: CellMetrics, scale: f32) -> (u32, u32) {
    let probe_side = 4000.0 * scale;
    let probe = ui::content_rect(probe_side, probe_side, scale);
    let pad = 2.0 * cfg.padding * scale;
    let w = f32::from(cfg.cols) * m.cell_w + pad + (probe_side - probe.w);
    let h = f32::from(cfg.rows) * m.cell_h + pad + (probe_side - probe.h);
    (w.ceil() as u32, h.ceil() as u32)
}

/// Grid that fits `rect`, at least one cell.
fn grid_of(m: CellMetrics, rect: Rect) -> (usize, usize) {
    let (cols, lines) = m.grid(rect.w, rect.h);
    (cols.max(1), lines.max(1))
}

/// The link a Cmd+click at `point` opens: the cell's OSC 8 hyperlink, else
/// a URL found in the text under the pointer. Only web and mail links are
/// opened.
/// A ⌘-click on a path not known to exist yet: opened if the answer
/// comes within `LINK_WAIT`.
struct LinkWait {
    pane: u64,
    /// The absolute row and the column clicked: output that comes
    /// meanwhile moves the text on the screen.
    abs: u64,
    col: usize,
    at: Instant,
}

const LINK_WAIT: Duration = Duration::from_millis(300);

/// The directory relative paths at `point` of a pane's `term` are in: where
/// the command that printed them ran, else the shell's. `None` while they
/// come from another machine (ssh and the like run in the foreground, or
/// ran while they were printed): they are not paths on this disk.
fn path_dir(
    blocks: &mut paths::Blocks,
    pty: &Pty,
    git: &GitInfo,
    term: &nyx_vt::Terminal,
    point: Point,
) -> Option<Option<PathBuf>> {
    if pty.live_shell_pid().is_some_and(git::foreground_remote) {
        blocks.saw_remote();
        return None;
    }
    match paths::base_at(blocks, term, point) {
        paths::Base::Remote => None,
        paths::Base::Dir(Some(dir)) => Some(Some(dir)),
        paths::Base::Dir(None) | paths::Base::Current => Some(pty.shell_cwd().or_else(|| git.cwd.clone())),
    }
}

fn openable_link(term: &nyx_vt::Terminal, point: Point) -> Option<nyx_vt::Link> {
    term.link_at(point)
        .filter(|l| ["http://", "https://", "mailto:"].iter().any(|s| l.uri.starts_with(s)))
}

/// The command that opens `url` in the default browser or mail client.
fn open_command(url: &str) -> Command {
    let mut cmd = Command::new("/usr/bin/open");
    cmd.arg(url);
    cmd
}

fn open_link(url: &str) {
    // Held so the child cannot inherit a descriptor a pane being spawned
    // has not yet made close-on-exec.
    let spawned = {
        let _guard = nyx_pty::spawn_lock();
        open_command(url).spawn()
    };
    match spawned {
        // Reap it so it does not linger as a zombie.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(err) => eprintln!("nyx: open {url}: {err}"),
    }
}

fn set_icon(win: &mut Win, icon: CursorIcon) {
    if icon != win.icon {
        win.icon = icon;
        win.window.set_cursor(icon);
    }
}

/// Takes Cmd+Q away from the application menu's Quit item, so the key comes
/// to NyX like its other shortcuts. Quit stays in the menu; both ask before
/// ending a running program (`App::quit`).
fn unbind_menu_quit() {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Sel};
    use objc2::{class, msg_send, msg_send_id, sel};

    // SAFETY: called on the main thread once the application has its menu;
    // these are plain NSMenu / NSMenuItem messages.
    unsafe {
        let app: Option<Retained<AnyObject>> = msg_send_id![class!(NSApplication), sharedApplication];
        let menu: Option<Retained<AnyObject>> = match &app {
            Some(app) => msg_send_id![app, mainMenu],
            None => None,
        };
        let Some(menu) = menu else {
            return;
        };
        let empty: Retained<AnyObject> = msg_send_id![class!(NSString), string];
        let count: isize = msg_send![&menu, numberOfItems];
        for i in 0..count {
            let item: Option<Retained<AnyObject>> = msg_send_id![&menu, itemAtIndex: i];
            let sub: Option<Retained<AnyObject>> = match &item {
                Some(item) => msg_send_id![item, submenu],
                None => None,
            };
            let Some(sub) = sub else {
                continue;
            };
            let items: isize = msg_send![&sub, numberOfItems];
            for j in 0..items {
                let entry: Option<Retained<AnyObject>> = msg_send_id![&sub, itemAtIndex: j];
                let Some(entry) = entry else {
                    continue;
                };
                let action: Option<Sel> = msg_send![&entry, action];
                if action == Some(sel!(terminate:)) {
                    let _: () = msg_send![&entry, setKeyEquivalent: &*empty];
                }
            }
        }
    }
}

/// `cmd_action` while a pane's search field has the keys: ⇧⌘G is the
/// previous match there (see `actions::in_search`), held down or not.
fn find_action(event: &KeyEvent, mods: ModifiersState) -> Option<Action> {
    let mut first = event.clone();
    first.repeat = false;
    let action = actions::in_search(cmd_action(&first, mods)?);
    (!event.repeat || action.repeats()).then_some(action)
}

/// The Git panel's own hits (its chip in the title bar is not one).
fn on_git(hit: Hit) -> bool {
    matches!(
        hit,
        Hit::Git
            | Hit::GitSection(_)
            | Hit::GitHelp
            | Hit::GitExpand
            | Hit::GitFetch
            | Hit::GitField(_)
            | Hit::GitRow(_)
            | Hit::GitRowAction(..)
            | Hit::GitAction(_)
            | Hit::GitItem(_)
            | Hit::GitLink(_)
            | Hit::GitDialog(_)
            | Hit::GitSheet
            | Hit::GitScrim
            | Hit::GitPopover
            | Hit::GitMore
    )
}

/// A key as the Git panel takes it. With ⌘ a letter is the key without
/// its modifiers, as shortcuts read it; else what the key types ("G").
fn git_key_of(event: &KeyEvent, mods: ModifiersState) -> gitpanel::Key {
    use gitpanel::Key as K;
    match &event.logical_key {
        Key::Named(named) => match named {
            NamedKey::Enter => K::Enter,
            NamedKey::Escape => K::Escape,
            NamedKey::Tab => K::Tab,
            NamedKey::ArrowUp => K::Up,
            NamedKey::ArrowDown => K::Down,
            NamedKey::ArrowLeft => K::Left,
            NamedKey::ArrowRight => K::Right,
            NamedKey::Home => K::Home,
            NamedKey::End => K::End,
            NamedKey::PageUp => K::PageUp,
            NamedKey::PageDown => K::PageDown,
            NamedKey::Backspace => K::Backspace,
            NamedKey::Delete => K::Delete,
            NamedKey::Space => K::Char(" ".into()),
            _ => K::Other,
        },
        Key::Character(_) if mods.super_key() => input::shortcut_key(event, mods).map_or(K::Other, K::Char),
        Key::Character(c) => K::Char(c.to_string()),
        _ => K::Other,
    }
}

/// The action for a key pressed with Cmd, if any. An auto-repeat only
/// repeats actions where that makes sense (see `Action::repeats`).
fn cmd_action(event: &KeyEvent, mods: ModifiersState) -> Option<Action> {
    let action = match (&event.logical_key, mods.alt_key()) {
        (Key::Named(key), true) => match key {
            NamedKey::ArrowLeft => Some(Action::Focus(Dir::Left)),
            NamedKey::ArrowRight => Some(Action::Focus(Dir::Right)),
            NamedKey::ArrowUp => Some(Action::Focus(Dir::Up)),
            NamedKey::ArrowDown => Some(Action::Focus(Dir::Down)),
            _ => None,
        },
        (Key::Named(key), false) => actions::named_shortcut(*key, mods.shift_key()),
        _ => char_action(&input::shortcut_key(event, mods)?, mods),
    }?;
    (!event.repeat || action.repeats()).then_some(action)
}

/// Whether Shift makes a click or drag select text in a pane whose program
/// wants the mouse, rather than go to the program. Not in an editor
/// (?5522): it gets Shift-clicks with the shift bit, to extend its own
/// selection.
fn shift_selects(mode: TermMode, mods: ModifiersState) -> bool {
    mods.shift_key() && !input::editor_mode(mode)
}

/// Whether Shift+click at `click` keeps the selection's `start` (and moves
/// its end), rather than keeping its `end`: the end farther from the click,
/// in text order, stays put.
fn extend_keeps_start(start: Point, end: Point, click: Point, cols: usize) -> bool {
    let at = |p: Point| i64::from(p.line) * cols as i64 + p.col as i64;
    (at(click) - at(start)).abs() >= (at(click) - at(end)).abs()
}

/// The action for Cmd + a character key. With Option down it is one of
/// Option's own (`actions::option_shortcut`), never the command of the
/// same key without it (⌘⌥W).
fn char_action(key: &str, mods: ModifiersState) -> Option<Action> {
    if mods.alt_key() {
        return actions::option_shortcut(key).filter(|_| !mods.shift_key() && !mods.control_key());
    }
    actions::shortcut(key, mods.shift_key(), mods.control_key())
}

/// The window's number (`NSWindow.windowNumber`): what the window server,
/// and other apps through it, know the window by. Not positive before the
/// window is first on screen. Call on the main thread.
fn window_number(window: &Window) -> Option<isize> {
    let window = content_view(window)?.window()?;
    // SAFETY: on the main thread, as the caller promises.
    Some(unsafe { window.windowNumber() })
}

/// The window's content view. Call on the main thread.
fn content_view(window: &Window) -> Option<objc2::rc::Retained<objc2_app_kit::NSView>> {
    use objc2::rc::Retained;
    use objc2_app_kit::NSView;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(RawWindowHandle::AppKit(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return None;
    };
    // SAFETY: winit hands out a valid NSView pointer, and we are on the main
    // thread, as the caller promises.
    unsafe { Retained::<NSView>::retain(handle.ns_view.as_ptr().cast()) }
}

/// The number a `tabs` request lists the window under: `None` until it has
/// been on screen.
fn listed_number(window: &Window) -> Option<i64> {
    window_number(window).filter(|&n| n > 0).map(|n| n as i64)
}

/// Background blur radius of the window, in points: a layer of ours under the
/// content (see `backdrop`). Where that cannot be had, the window server's
/// blur: winit only offers it on/off (a fixed radius of 80), so this makes
/// the same private call with our radius.
fn set_blur_radius(window: &Window, radius: f32) {
    use std::ffi::c_void;

    if content_view(window).is_some_and(|view| backdrop::set_radius(&view, radius)) {
        return;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn CGSMainConnectionID() -> *mut c_void;
        fn CGSSetWindowBackgroundBlurRadius(
            connection: *mut c_void,
            window_number: isize,
            radius: i64,
        ) -> i32;
    }

    let Some(number) = window_number(window) else {
        window.set_blur(radius > 0.0);
        return;
    };
    // SAFETY: the two CGS functions are the ones winit itself declares and
    // calls for `set_blur`, with the same argument types.
    let status =
        unsafe { CGSSetWindowBackgroundBlurRadius(CGSMainConnectionID(), number, radius.round() as i64) };
    if status != 0 {
        window.set_blur(radius > 0.0);
    }
}

/// Make this the one running NyX. When another one runs, the app inside
/// NyX.app hands it `open` (a new window by default) and exits; a binary
/// outside the app (a development build) runs anyway but leaves the session
/// alone, since the other one owns it. `None` when this process does not
/// hold the lock.
fn claim_instance(
    ctx: cli::Context,
    open: &Option<instance::Open>,
    config: &mut Config,
) -> Option<instance::Lock> {
    match claim(instance::state_dir().as_deref(), ctx.bundled, open) {
        Claim::Owner(lock) => Some(lock),
        Claim::Delivered => std::process::exit(0),
        // Whatever the reason (another NyX, or a lock that cannot be taken),
        // the session may belong to someone else: leave it alone.
        Claim::Guest(why) => {
            eprintln!("nyx: {why}; this one does not restore or save the session");
            config.restore_session = false;
            None
        }
    }
}

enum Claim {
    /// This process holds the lock: it owns the session and the socket.
    Owner(instance::Lock),
    /// The running NyX took the request; this process should exit.
    Delivered,
    /// Run without the lock, and so without the session; why.
    Guest(String),
}

/// The decision behind `claim_instance`, for the state directory `dir`.
fn claim(dir: Option<&Path>, bundled: bool, open: &Option<instance::Open>) -> Claim {
    let Some(dir) = dir else {
        return Claim::Guest("no application support directory".into());
    };
    match instance::lock(dir) {
        Ok(Some(lock)) => return Claim::Owner(lock),
        Ok(None) => {}
        Err(err) => return Claim::Guest(format!("cannot check for a running NyX: {err}")),
    }
    if bundled {
        let request = open.clone().unwrap_or(instance::Open { dir: None, tab: false, preview: false });
        match instance::send(dir, &request) {
            Ok(instance::Sent::Delivered) => return Claim::Delivered,
            // It quit in the meantime: take its place.
            Ok(instance::Sent::NotRunning) => {
                if let Ok(Some(lock)) = instance::lock(dir) {
                    return Claim::Owner(lock);
                }
            }
            Err(err) => eprintln!("nyx: {err}"),
        }
    }
    Claim::Guest("another NyX is running".into())
}

fn main() {
    startup::init();
    startup::mark("main");
    let ctx = cli::Context::current();
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let first_open = match cli::parse(&args, ctx) {
        Ok(cli::Cli::App(open)) => open,
        Ok(cli::Cli::Open { dir, tab }) => std::process::exit(cli::open(dir.as_deref(), tab)),
        Ok(cli::Cli::Segment { key, text }) => {
            std::process::exit(cli::segment(&key, &text, |name| std::env::var_os(name)))
        }
        Ok(cli::Cli::Edit { path, line, col, wrap }) => std::process::exit(cli::edit(path, line, col, wrap)),
        Ok(cli::Cli::Preview(file)) => std::process::exit(cli::preview(&file)),
        Ok(cli::Cli::View(file)) => std::process::exit(cli::view(file)),
        Ok(cli::Cli::WebPane) => std::process::exit(cli::web_pane()),
        Ok(cli::Cli::Tabs) => std::process::exit(cli::tabs(None)),
        Ok(cli::Cli::SelectTab(select)) => std::process::exit(cli::tabs(Some(select))),
        Ok(cli::Cli::Web { words, timeout }) => std::process::exit(cli::web(words, timeout, |name| std::env::var_os(name))),
        Ok(cli::Cli::Setup(args)) => std::process::exit(match setup::Env::current(&args) {
            Ok(env) => setup::run(&args, &env, &mut std::io::stdout()),
            Err(err) => {
                eprintln!("nyx: {err}");
                1
            }
        }),
        Ok(cli::Cli::Help(text)) => {
            print!("{text}");
            return;
        }
        Ok(cli::Cli::Version) => {
            println!("nyx {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Err(err) => {
            eprintln!("nyx: {err}\nTry `nyx --help`.");
            std::process::exit(2);
        }
    };
    let mut config = config::load();
    startup::mark("config loaded");
    let lock = claim_instance(ctx, &first_open, &mut config);
    // Bound now so the first shell, started next, can be told where it is.
    let listener = lock.as_ref().and_then(|lock| {
        lock.listen()
            .map_err(|err| eprintln!("nyx: `nyx DIR` will not reach this app: {err}"))
            .ok()
    });
    let reach = startup::Reach {
        socket: listener.as_ref().map(|l| l.path().to_path_buf()),
        exe: std::env::current_exe().ok(),
    };
    // Read beside the rest of the start: the history can be megabytes.
    let owner = lock.is_some();
    let stores = std::thread::spawn(move || webstores::WebStores::load(instance::state_dir(), owner));
    let restore = if config.restore_session {
        session::load()
    } else {
        None
    };
    // The first shell starts where the first restored pane was, or else in
    // the directory asked for.
    let first_cwd = match &restore {
        Some(session) => session.first_cwd(),
        None => first_open.as_ref().and_then(|o| o.dir.clone()),
    };
    let mut early = startup::Early::start(&config, first_cwd.clone(), &reach);
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            eprintln!("nyx: {err}");
            std::process::exit(1);
        }
    };
    startup::mark("event loop created");
    let clipboard = arboard::Clipboard::new()
        .map_err(|err| eprintln!("nyx: clipboard unavailable: {err}"))
        .ok();
    startup::mark("clipboard ready");
    let (git, requests) = mpsc::channel();
    let worker_proxy = event_loop.create_proxy();
    if let Err(err) = std::thread::Builder::new()
        .name("nyx-git".into())
        .spawn(move || {
            git::worker(requests, |pane, info| {
                worker_proxy.send_event(UserEvent::Git(pane, info)).is_ok()
            })
        })
    {
        eprintln!("nyx: git status unavailable: {err}");
    }
    let browsing = browsing::Shared { search: config.browser.search.clone(), ..Default::default() };
    let mut app = App {
        theme: config.colors.theme(),
        glass: config.glass,
        saved_glass: config.glass,
        font_size: config.font_size,
        glass_flash: status::Flash::default(),
        says: Default::default(),
        held: Default::default(),
        config,
        gpu: None,
        windows: HashMap::new(),
        panes: HashMap::new(),
        next_pane: startup::FIRST_PANE,
        clipboard,
        proxy: event_loop.create_proxy(),
        git,
        early: None,
        prespawned: None,
        prespawned_cwd: first_cwd,
        restore,
        session_due: None,
        session_text: None,
        pending_open: first_open.into_iter().collect(),
        _instance: None,
        reach,
        finder_cache: None,
        recent: None,
        closing: None,
        closing_due: None,
        quit_session: Default::default(),
        paths: {
            let proxy = event_loop.create_proxy();
            paths::Prober::new(move || {
                let _ = proxy.send_event(UserEvent::Paths);
            })
        },
        link_wait: None,
        views: HashMap::new(),
        preview_looked: None,
        renders: 0,
        browsers: HashMap::new(),
        browsing,
        tickets: Default::default(),
        stores: stores.join().unwrap_or_default(),
        downloads: Default::default(),
        ads_asked: false,
    };
    // Neither loads WebKit: the first page does.
    let proxy = event_loop.create_proxy();
    webview::browser::set_waker(move || {
        let _ = proxy.send_event(UserEvent::Browser);
    });
    webview::browser::set_key_filter(webpanes::takes_key);
    winit::platform::macos::set_key_down_filter(webview::browser::is_new_press);
    // Take `nyx DIR` requests from now on; they wait for the GPU like the
    // first window does.
    if let Some(lock) = lock {
        let proxy = event_loop.create_proxy();
        let pid = std::process::id();
        let server = listener.and_then(|listener| {
            listener
                .serve(move |request| {
                    // `tabs`, `tab` and `web` are answered by the event loop, on a
                    // channel that goes with the request; the others are
                    // only handed over.
                    let (event, answer) = match request {
                        instance::Request::Open(open) => (UserEvent::Open(open), None),
                        // For panes of an earlier app (a shell that
                        // outlived it, in tmux say): nothing to do.
                        instance::Request::Segment(segment) if segment.pid != pid => {
                            return Ok(String::new());
                        }
                        instance::Request::Segment(segment) => (UserEvent::Segment(segment), None),
                        instance::Request::Tabs => {
                            let (reply, answer) = mpsc::sync_channel(1);
                            (UserEvent::Tabs(reply), Some(answer))
                        }
                        instance::Request::SelectTab(select) => {
                            let (reply, answer) = mpsc::sync_channel(1);
                            (UserEvent::SelectTab(select, reply), Some(answer))
                        }
                        instance::Request::Web(web) if web.pid != pid => return Ok(String::new()),
                        instance::Request::Web(web) => {
                            let (reply, answer) = mpsc::sync_channel(1);
                            let asked = web.asked(Instant::now(), instance::uptime());
                            (UserEvent::Web(web, reply, asked), Some(answer))
                        }
                    };
                    proxy
                        .send_event(event)
                        .map_err(|_| instance::QUITTING.to_string())?;
                    match answer {
                        Some(answer) => instance::wait_answer(&answer, instance::ANSWER_WAIT)?,
                        None => Ok(String::new()),
                    }
                })
                .map_err(|err| eprintln!("nyx: `nyx DIR` will not reach this app: {err}"))
                .ok()
        });
        app._instance = Some((server, lock));
    }
    // Start reading the early shell now, so its first output is parsed by
    // the time the window draws.
    if let Some(pty) = early.pty.take() {
        let id = app.next_pane;
        app.next_pane += 1;
        // Its NYX_PANE was given before the app existed.
        debug_assert_eq!(id, startup::FIRST_PANE);
        // The real window id is set when the first window adopts the pane.
        match app.start_pane(WindowId::dummy(), id, early.grid, Rect::default(), pty) {
            Ok(pane) => app.prespawned = Some(pane),
            Err(err) => eprintln!("nyx: cannot start shell: {err}"),
        }
    }
    app.early = Some(early);
    if let Err(err) = event_loop.run_app(&mut app) {
        eprintln!("nyx: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The chrome's key for the Git panel builds no view: typing in a pane
    /// redraws with the same key, and the chrome is not laid out again.
    /// A frame that was not shown (a drawable timed out, the window was
    /// behind another) is drawn again soon, with no input event: 8 ms,
    /// then twice as long each time, up to a second; said to be occluded,
    /// every second for a while, then not.
    #[test]
    fn a_frame_not_shown_is_drawn_again() {
        let now = Instant::now();
        assert_eq!(retry_at(0, false, now), None, "shown: nothing to do");
        assert_eq!(retry_at(1, false, now), Some(now + Duration::from_millis(8)));
        assert_eq!(retry_at(2, false, now), Some(now + Duration::from_millis(16)));
        assert_eq!(retry_at(40, false, now), Some(now + Duration::from_millis(1000)));
        assert_eq!(retry_at(3, true, now), Some(now + Duration::from_millis(1000)), "said to be out of sight, maybe in view");
        assert_eq!(retry_at(OCCLUDED_TRIES + 1, true, now), None, "out of sight for long: the next request draws");
    }

    /// A change of the panel, or of the minute its ages are counted in,
    /// is another key.
    #[test]
    fn the_git_panel_key_builds_no_view() {
        let mut git = gitpanel::Watched::new(gitpanel::Panel::default());
        let now = SystemTime::now();
        assert_eq!(git_key(&git, now), None, "hidden");
        git.toggle();
        let views = gitpanel::VIEWS.with(std::cell::Cell::get);
        let key = git_key(&git, now);
        assert!(key.is_some());
        for _ in 0..100 {
            // What a frame does with the panel while a pane is typed in.
            git.follow(None, None);
            let _ = git.poll();
            let _ = git.due(Instant::now());
            assert_eq!(git_key(&git, now), key);
        }
        assert_eq!(gitpanel::VIEWS.with(std::cell::Cell::get), views, "no view built");
        assert_ne!(git_key(&git, now + Duration::from_secs(60)), key, "a minute later");
        git.blur();
        assert_ne!(git_key(&git, now), key, "a change");
    }

    #[test]
    fn a_private_tab_keeps_what_was_set_for_each_site() {
        let mut sites = sitesettings::Sites::default();
        sites.set_ads_off("b.test", true);
        sites.set_zoom("b.test", 1.5);
        let mut web = Web::new((browsing::Profile::Private, browsing::Engine::WebKit), None, &browsing::Shared::default());
        assert_eq!((web.ads_off(&sites, "b.test"), web.zoom_of(&sites, "b.test")), (true, 1.5), "what is stored holds here too");
        for (host, off, zoom) in [("a.test", true, 2.0), ("b.test", false, 1.0)] {
            web.keeps.ads.insert(host.into(), off);
            web.keeps.zooms.insert(host.into(), zoom);
        }
        // Another site in between does not make it forget the first.
        assert_eq!((web.ads_off(&sites, "a.test"), web.zoom_of(&sites, "a.test")), (true, 2.0));
        assert_eq!((web.ads_off(&sites, "b.test"), web.zoom_of(&sites, "b.test")), (false, 1.0));
        assert_eq!((web.ads_off(&sites, "c.test"), web.zoom_of(&sites, "c.test")), (false, 1.0));
    }

    #[test]
    fn file_badges_are_short_extensions() {
        assert_eq!(file_badge("main.rs"), "RS");
        assert_eq!(file_badge("a.json"), "JSON");
        assert_eq!(file_badge("a.swift"), "·");
        assert_eq!(file_badge(".bashrc"), "·");
        assert_eq!(file_badge("Makefile"), "·");
        assert_eq!(file_badge("a."), "·");
        // Uppercasing lengthens some letters: the limit counts the badge.
        assert_eq!(file_badge("a.ßß"), "SSSS");
        assert_eq!(file_badge("a.ßßß"), "·");
        assert_eq!(file_badge("a.ﬃx"), "FFIX");
        assert_eq!(file_badge("a.ﬃxy"), "·");
        assert_eq!(file_badge("写真.日本語"), "日本語");
    }

    /// While the sidebar has the keys, ⌘V, ⌘A and ⌘C do nothing; the
    /// other shortcuts run.
    #[test]
    fn sidebar_keeps_editing_keys_from_the_pane() {
        let cmd = ModifiersState::SUPER;
        for (k, ignored) in [("v", true), ("a", true), ("c", true), ("t", false), ("d", false), ("1", false), ("f", false)] {
            let action = char_action(k, cmd).unwrap();
            assert_eq!(sidebar_ignores(action), ignored, "⌘{k}");
        }
        // ⌘X and ⌘Z are no NyX actions: nothing to run.
        assert_eq!(char_action("x", cmd), None);
        assert_eq!(char_action("z", cmd), None);
    }

    /// A field over an editor passes on ⌘S, ⌘W, ⌘F, ⌘G only.
    #[test]
    fn fields_pass_on_only_save_close_and_find() {
        for k in ["s", "w", "f", "g", "S"] {
            assert!(input::field_passes(k), "⌘{k}");
        }
        for k in ["a", "c", "x", "z", "l", "/", "v"] {
            assert!(!input::field_passes(k), "⌘{k}");
        }
    }

    /// The file an editor pane has open: what NyX's editor reported, else
    /// what NyX started it on; nothing without an editor.
    #[test]
    fn editor_file_prefers_what_the_editor_reported() {
        let (r, p) = (Path::new("/a/reported.rs"), Path::new("/a/started.rs"));
        assert_eq!(editor_file(true, false, Some(r), None), Some(r));
        assert_eq!(editor_file(true, true, Some(r), Some(p)), Some(r));
        assert_eq!(editor_file(true, true, None, Some(p)), Some(p));
        // An external editor started on a file: its path.
        assert_eq!(editor_file(false, true, Some(r), Some(p)), Some(p));
        // No editor (a shell, or the editor ended).
        assert_eq!(editor_file(false, false, Some(r), Some(p)), None);
    }

    #[test]
    fn same_file_through_symlinks_and_case() {
        let dir = std::env::temp_dir().join(format!("nyx-same-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("real")).unwrap();
        std::fs::write(dir.join("real/Main.rs"), "").unwrap();
        std::fs::write(dir.join("real/other.rs"), "").unwrap();
        std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
        assert!(same_file(&dir.join("real/Main.rs"), &dir.join("link/Main.rs")));
        assert!(!same_file(&dir.join("real/Main.rs"), &dir.join("link/other.rs")));
        // Case-insensitive volumes (the default on macOS) find it either way.
        let insensitive = std::fs::metadata(dir.join("real/main.rs")).is_ok();
        assert_eq!(same_file(&dir.join("real/Main.rs"), &dir.join("link/main.rs")), insensitive);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// On a volume that ignores Unicode normalization (APFS, HFS+), `café.rs`
    /// typed (NFC) and as a listing holds it (NFD) name one file.
    #[test]
    fn same_file_ignores_unicode_normalization_like_the_volume() {
        let dir = std::env::temp_dir().join(format!("nyx-same-nfd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let nfc = dir.join("caf\u{e9}.rs");
        let nfd = dir.join("cafe\u{301}.rs");
        std::fs::write(&nfc, "").unwrap();
        let one_file = std::fs::metadata(&nfd).is_ok();
        let same = same_file(&nfc, &nfd);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(same, one_file, "one file on this volume, under two spellings of its name");
    }

    /// A symlink to a file under another name (`README -> README.md`)
    /// names the same file as its target.
    #[test]
    fn same_file_through_a_symlinked_file() {
        let dir = std::env::temp_dir().join(format!("nyx-same-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("README.md"), "").unwrap();
        std::fs::write(dir.join("other.md"), "").unwrap();
        std::os::unix::fs::symlink(dir.join("README.md"), dir.join("README")).unwrap();
        let same = same_file(&dir.join("README"), &dir.join("README.md"));
        let other = same_file(&dir.join("README"), &dir.join("other.md"));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(same && !other);
    }

    #[test]
    fn a_second_close_of_a_tab_is_the_same_close() {
        let w = WindowId::dummy();
        let tab = |ids: &[u64]| CloseTarget::Tab(w, ids.to_vec());
        // Its panes changed while the close waited: still the same tab.
        assert!(tab(&[1, 2, 3]).same_close(&tab(&[2, 3, 9])));
        assert!(!tab(&[1, 2]).same_close(&tab(&[3])));
        assert!(CloseTarget::App.same_close(&CloseTarget::App));
        assert!(!CloseTarget::Pane(1).same_close(&CloseTarget::Pane(2)));
        assert!(!tab(&[1]).same_close(&CloseTarget::Pane(1)));
    }

    #[test]
    fn nyx_edit_run_by_another_program_is_trusted() {
        let own = Path::new("/Applications/NyX.app/Contents/MacOS/nyx");
        let m = |list: &[Option<&str>]| -> Vec<(u32, Option<PathBuf>)> {
            list.iter().enumerate().map(|(i, p)| (i as u32 + 10, p.map(PathBuf::from))).collect()
        };
        // Typed at the prompt, or run by git, a wrapper or sudo (its leader
        // not readable): one member is this program.
        assert!(runs_own_exe(&m(&[Some(own.to_str().unwrap())]), own));
        assert!(runs_own_exe(&m(&[Some("/usr/bin/git"), Some(own.to_str().unwrap())]), own));
        assert!(runs_own_exe(&m(&[None, Some(own.to_str().unwrap())]), own));
        // Another build, `cat` or a shell: not.
        assert!(!runs_own_exe(&m(&[Some("/nonexistent/other/nyx"), Some("/bin/cat")]), own));
        assert!(!runs_own_exe(&m(&[None]), own));
        assert!(!runs_own_exe(&[], own));
    }

    #[test]
    fn cmd_option_letters_run_nothing() {
        let cmd = ModifiersState::SUPER;
        let cmd_alt = ModifiersState::SUPER | ModifiersState::ALT;
        assert_eq!(char_action("w", cmd), Some(Action::ClosePane));
        assert_eq!(char_action("w", cmd_alt), None);
        assert_eq!(char_action("q", cmd_alt), None);
        assert_eq!(char_action("1", cmd_alt), None);
        // But those of web pages, whose plain ones split and open windows.
        assert_eq!(char_action("b", cmd_alt), Some(Action::Bookmark));
        assert_eq!(char_action("n", cmd_alt), Some(Action::PrivateTab));
        assert_eq!(char_action("n", cmd_alt | ModifiersState::SHIFT), None);
        assert_eq!(char_action("k", cmd_alt | ModifiersState::SHIFT), None);
        assert_eq!(char_action("f", cmd | ModifiersState::CONTROL), Some(Action::ToggleFullscreen));
    }

    #[test]
    fn shift_click_keeps_the_far_end() {
        let p = |line, col| Point::new(line, col);
        let (start, end) = (p(2, 10), p(4, 5));
        // After the selection or nearer its end: the start stays.
        assert!(extend_keeps_start(start, end, p(6, 0), 80));
        assert!(extend_keeps_start(start, end, p(4, 0), 80));
        // Before it or nearer its start: the end stays.
        assert!(!extend_keeps_start(start, end, p(0, 0), 80));
        assert!(!extend_keeps_start(start, end, p(2, 20), 80));
        // Scrollback lines are negative.
        assert!(!extend_keeps_start(p(-3, 0), p(1, 0), p(-5, 4), 80));
    }

    #[test]
    fn shift_wheel_turns_horizontal_into_vertical() {
        let line = |x, y| MouseScrollDelta::LineDelta(x, y);
        let pixel = |x, y| MouseScrollDelta::PixelDelta(PhysicalPosition::new(x, y));
        // macOS sends Shift+wheel from a mouse as a horizontal scroll.
        assert_eq!(shift_wheel(line(-1.0, 0.0)), line(0.0, -1.0));
        assert_eq!(shift_wheel(pixel(12.0, 0.0)), pixel(0.0, 12.0));
        // A vertical delta (a trackpad) is kept as it is.
        assert_eq!(shift_wheel(line(0.5, 2.0)), line(0.5, 2.0));
        assert_eq!(shift_wheel(pixel(3.0, -8.0)), pixel(3.0, -8.0));
    }

    #[test]
    fn early_exit_and_config_notices() {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(exit_notice(Some(std::process::ExitStatus::from_raw(127 << 8))), "[process exited: code 127]");
        assert_eq!(exit_notice(Some(std::process::ExitStatus::from_raw(9))), "[process exited: signal 9]");
        assert_eq!(exit_notice(None), "[process exited]");
        let text = config_notice(&["unknown setting `x`; skipped".into()]);
        assert!(text.contains("config.toml were skipped:\r\n  - unknown setting `x`; skipped\r\n"), "{text:?}");
    }

    /// What a Cmd+click at viewport cell (col, row) would open: the same
    /// steps as `pane_button`, from the grid point to the command line.
    fn click(term: &nyx_vt::Terminal, col: usize, row: usize) -> Option<Vec<String>> {
        let point = Point::new(row as i32 - term.display_offset() as i32, col);
        let link = openable_link(term, point)?;
        let cmd = open_command(&link.uri);
        assert_eq!(cmd.get_program(), "/usr/bin/open");
        Some(cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect())
    }

    fn term_with(cols: usize, lines: usize, text: &str) -> nyx_vt::Terminal {
        let mut t = nyx_vt::Terminal::new(cols, lines, nyx_vt::Config::default());
        t.advance(text.as_bytes());
        t
    }

    #[test]
    fn cmd_click_opens_plain_urls() {
        let t = term_with(40, 3, "see https://example.com/a?b=1. ok");
        for col in [4, 15, 28] {
            assert_eq!(click(&t, col, 0), Some(vec!["https://example.com/a?b=1".into()]));
        }
        assert_eq!(click(&t, 3, 0), None);
        assert_eq!(click(&t, 29, 0), None);
    }

    #[test]
    fn cmd_click_opens_osc8_links() {
        let t = term_with(
            40,
            3,
            "go \x1b]8;id=1;https://example.org/x\x1b\\here\x1b]8;;\x1b\\ now",
        );
        for col in 3..7 {
            assert_eq!(click(&t, col, 0), Some(vec!["https://example.org/x".into()]));
        }
        assert_eq!(click(&t, 7, 0), None);
        // Only web and mail links are opened.
        let t = term_with(40, 3, "\x1b]8;;file:///etc/passwd\x1b\\f\x1b]8;;\x1b\\");
        assert_eq!(click(&t, 0, 0), None);
    }

    #[test]
    fn cmd_click_opens_urls_wrapped_across_rows() {
        let url = "https://example.com/0123456789abcdef";
        let mut t = term_with(20, 4, &format!("xx {url} end"));
        for (col, row) in [(3, 0), (19, 0), (0, 1), (18, 1)] {
            assert_eq!(click(&t, col, row), Some(vec![url.into()]), "{col},{row}");
        }
        // Still right when scrolled back: push it into the scrollback and
        // look at it there.
        t.advance(b"\r\n\n\n\n\n");
        assert_eq!(click(&t, 3, 0), None);
        t.scroll_display(Scroll::Delta(4));
        assert_eq!(t.display_offset(), 4);
        assert_eq!(click(&t, 3, 0), Some(vec![url.into()]));
        assert_eq!(click(&t, 18, 1), Some(vec![url.into()]));
    }

    /// The window opens with the configured grid at the real scale, whose
    /// rounded cells are not the points-sized ones scaled up.
    #[test]
    fn window_size_fits_the_configured_grid() {
        let cfg = Config {
            cols: 100,
            rows: 30,
            ..Config::default()
        };
        for scale in [1.0f32, 2.0, 1.5] {
            let m = CellMetrics {
                font_px: 14.0 * scale,
                cell_w: (8.43 * scale).round(),
                cell_h: (16.5 * scale).ceil(),
            };
            let (w, h) = window_px_for_grid(&cfg, m, scale);
            let rect = ui::content_rect(w as f32, h as f32, scale).inset(cfg.padding * scale);
            assert_eq!(grid_of(m, rect), (100, 30), "scale {scale}");
        }
    }

    /// Without the lock, for whatever reason, the app must leave the
    /// session alone: a lock that cannot be taken counts as a guest.
    #[test]
    fn unclaimable_instance_is_a_guest() {
        let base = PathBuf::from(format!("/tmp/nyx-claim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        // The state directory is a file: the lock cannot be taken at all.
        let file = base.join("file");
        std::fs::write(&file, "").unwrap();
        assert!(matches!(claim(Some(&file), false, &None), Claim::Guest(_)));
        assert!(matches!(claim(Some(&file), true, &None), Claim::Guest(_)));
        assert!(matches!(claim(None, true, &None), Claim::Guest(_)));
        // Held by someone else, and not the bundled app: a guest.
        let dir = base.join("state");
        let held = instance::lock(&dir).unwrap().unwrap();
        assert!(matches!(claim(Some(&dir), false, &None), Claim::Guest(_)));
        drop(held);
        assert!(matches!(claim(Some(&dir), false, &None), Claim::Owner(_)));
        let _ = std::fs::remove_dir_all(&base);
    }

    const LEFT: u8 = 0;
    const MIDDLE: u8 = 1;
    const RIGHT: u8 = 2;

    /// With two buttons held over a pane, both releases reach it, in
    /// either order, and the capture ends with the last one.
    #[test]
    fn capture_keeps_every_held_button() {
        let mut c = Capture::default();
        assert_eq!(c.press(LEFT, Some(1)), Some(1));
        // The second press goes to the pane that has the first, wherever
        // the pointer is.
        assert_eq!(c.press(RIGHT, Some(2)), Some(1));
        assert_eq!(c.release(RIGHT), Some(1));
        assert_eq!(c.pane, Some(1));
        assert_eq!(c.release(LEFT), Some(1));
        assert_eq!(c.pane, None);
        assert_eq!(c.release(LEFT), None);
    }

    /// A press the chrome took is never captured, so its release reaches
    /// no pane, and it does not end the capture of a button that is held.
    #[test]
    fn capture_drops_releases_of_presses_it_did_not_get() {
        let mut c = Capture::default();
        assert_eq!(c.press(LEFT, Some(1)), Some(1));
        // A right press or middle click on a tab never calls `press`.
        assert_eq!(c.release(RIGHT), None);
        assert_eq!(c.release(MIDDLE), None);
        assert_eq!(c.pane, Some(1));
        assert_eq!(c.release(LEFT), Some(1));
        // A press over no pane is not captured either.
        assert_eq!(c.press(LEFT, None), None);
        assert_eq!(c.release(LEFT), None);
    }

    /// A press of a button already held (its release never came) starts
    /// over at the pane under the pointer.
    #[test]
    fn capture_starts_over_after_a_lost_release() {
        let mut c = Capture::default();
        c.press(LEFT, Some(1));
        assert_eq!(c.press(LEFT, Some(2)), Some(2));
        assert_eq!(c.release(LEFT), Some(2));
        assert_eq!(c.pane, None);
    }

    /// Starting over hands back the pane that lost the capture, so its drag
    /// can be ended, whether the new press goes to a pane or the chrome.
    #[test]
    fn capture_start_over_hands_back_the_dropped_pane() {
        let mut c = Capture::default();
        assert_eq!(c.start_over(LEFT), None);
        c.press(LEFT, Some(1));
        c.press(RIGHT, Some(1));
        // A middle press is no lost release: the capture stays.
        assert_eq!(c.start_over(MIDDLE), None);
        assert_eq!(c.pane, Some(1));
        // A second left press: pane 1's left release was lost.
        assert_eq!(c.start_over(LEFT), Some(1));
        assert_eq!(c.pane, None);
        assert_eq!(c.press(LEFT, Some(2)), Some(2));
        // Pane 1's lost releases go nowhere now, pane 2's to it.
        assert_eq!(c.release(RIGHT), None);
        assert_eq!(c.release(LEFT), Some(2));
        // A left press the chrome takes (no `press` after) also ends a
        // stale capture.
        c.press(LEFT, Some(3));
        assert_eq!(c.start_over(LEFT), Some(3));
        assert_eq!(c.release(LEFT), None);
        // Over no pane: nothing to hand back.
        c.press(LEFT, None);
        assert_eq!(c.start_over(LEFT), None);
    }

    /// Losing focus drops the capture and every held button with it.
    #[test]
    fn capture_drop_all_hands_back_the_pane() {
        let mut c = Capture::default();
        assert_eq!(c.drop_all(), None);
        c.press(LEFT, Some(1));
        c.press(MIDDLE, Some(4));
        assert_eq!(c.drop_all(), Some(1));
        assert_eq!(c.release(LEFT), None);
        assert_eq!(c.release(MIDDLE), None);
        assert_eq!(c.press(RIGHT, Some(2)), Some(2));
    }

    #[test]
    fn capture_forgets_a_closed_pane() {
        let mut c = Capture::default();
        c.press(LEFT, Some(1));
        c.press(RIGHT, Some(1));
        c.forget(2);
        assert_eq!(c.pane, Some(1));
        c.forget(1);
        assert_eq!(c.release(RIGHT), None);
        assert_eq!(c.release(LEFT), None);
        assert_eq!(c.press(RIGHT, Some(3)), Some(3));
    }

    /// Shift makes the mouse select in a program that wants the mouse, but
    /// an editor (?5522) gets Shift-clicks with the shift bit.
    #[test]
    fn shift_click_goes_to_an_editor() {
        let shift = ModifiersState::SHIFT;
        let mouse = TermMode::MOUSE_DRAG | TermMode::SGR_MOUSE;
        assert!(shift_selects(mouse, shift));
        assert!(!shift_selects(mouse, ModifiersState::empty()));
        assert!(!shift_selects(mouse | TermMode::EDITOR | TermMode::ALT_SCREEN, shift));
        // The mode left set on the main screen counts for nothing.
        assert!(shift_selects(mouse | TermMode::EDITOR, shift));
        assert_eq!(
            input::mouse_report(0, true, (2, 3), (0, 0), shift, mouse | TermMode::EDITOR),
            Some(b"\x1b[<4;3;4M".to_vec())
        );
    }

    /// Only a button whose press was reported has its release reported,
    /// and a drag names the lowest held one.
    #[test]
    fn reported_buttons_pair_presses_and_releases() {
        let mut b = Buttons::default();
        assert_eq!(b.first(), None);
        b.insert(RIGHT);
        b.insert(LEFT);
        assert_eq!(b.first(), Some(LEFT));
        assert!(b.remove(RIGHT));
        assert!(!b.remove(RIGHT));
        assert!(!b.remove(MIDDLE));
        assert_eq!(b.first(), Some(LEFT));
        assert!(b.remove(LEFT));
        assert!(b.is_empty());
    }

    /// Pixel reports stay inside the grid the PTY reports, though the pane
    /// rect is wider by the part of a cell the grid leaves over.
    #[test]
    fn report_pixel_stays_in_the_grid() {
        // 10 cells of 8 pixels from x = 5: pixels 0 to 79.
        assert_eq!(report_pixel(5.0, 5.0, 10, 8), 0);
        assert_eq!(report_pixel(2.0, 5.0, 10, 8), 0);
        assert_eq!(report_pixel(84.9, 5.0, 10, 8), 79);
        assert_eq!(report_pixel(85.0, 5.0, 10, 8), 79);
        assert_eq!(report_pixel(91.0, 5.0, 10, 8), 79);
        assert_eq!(report_pixel(40.5, 5.0, 10, 8), 35);
        assert_eq!(report_pixel(9.0, 0.0, 0, 8), 0);
    }

    /// Pixel deltas make a step per full `step`, keep the rest across
    /// deltas (momentum continues a swipe), and a turn back drops it.
    #[test]
    fn wheel_steps_count_whole_steps_and_restart_on_a_turn() {
        let mut acc = 0.0;
        assert_eq!(wheel_steps(&mut acc, 7.0, 10.0), 0);
        assert_eq!(wheel_steps(&mut acc, 7.0, 10.0), 1);
        assert_eq!(acc, 4.0);
        assert_eq!(wheel_steps(&mut acc, 35.0, 10.0), 3);
        assert_eq!(acc, 9.0);
        // Back the other way: the 9 left over does not take 9 of the 10.
        assert_eq!(wheel_steps(&mut acc, -9.0, 10.0), 0);
        assert_eq!(wheel_steps(&mut acc, -1.0, 10.0), -1);
        assert_eq!(acc, 0.0);
        assert_eq!(wheel_steps(&mut acc, -25.0, 10.0), -2);
        assert_eq!(wheel_steps(&mut acc, 4.0, 10.0), 0);
        assert_eq!(acc, 4.0);
        // Many small deltas add up to the same as one big one.
        let mut acc = 0.0;
        let n: i32 = (0..100).map(|_| wheel_steps(&mut acc, 1.5, 16.0)).sum();
        assert_eq!(n, 9);
        assert!((acc - 6.0).abs() < 1e-9);
    }

    /// A lookup wanted while one is in flight is sent once when it returns;
    /// any number of wants meanwhile make one follow-up, and none make
    /// none.
    #[test]
    fn git_requests_follow_up_once() {
        let mut g = GitRequests::default();
        assert!(g.want());
        assert!(!g.want());
        assert!(!g.want());
        assert!(g.done());
        assert!(!g.done());
        assert_eq!(g, GitRequests::default());
        assert!(g.want());
        assert!(!g.done());
        assert!(g.want());
    }

    #[test]
    fn fullscreen_saves_the_windowed_frame() {
        let screen = Frame {
            x: 0.0,
            y: 0.0,
            width: 1512.0,
            height: 982.0,
        };
        let windowed = Frame {
            x: 100.0,
            y: 80.0,
            width: 800.0,
            height: 500.0,
        };
        assert_eq!(frame_to_save(Some(windowed), false, None), Some(windowed));
        assert_eq!(frame_to_save(Some(screen), true, Some(windowed)), Some(windowed));
        assert_eq!(frame_to_save(Some(screen), true, None), None);
    }
}
