mod actions;
mod adblock;
mod agents;
mod app;
mod backdrop;
mod blot;
mod bookmarks;
mod browsing;
mod capture;
mod cli;
mod closing;
mod commands;
mod config;
mod council;
mod confirm;
mod discards;
mod editors;
mod emoji;
mod files;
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
mod picture;
mod pilot;
mod remote;
mod popup;
mod preview;
mod previewing;
mod recent;
mod render;
mod review;
mod scene;
mod search;
mod session;
mod setup;
mod sidebar;
mod sidebar_menu;
mod sitesettings;
mod startup;
mod status;
mod swarm;
mod swarmlist;
mod tabs;
mod terminal;
mod tips;
mod ui;
mod voice;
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
mod workspace;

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

use app::*;
use git::{GitInfo, GitRequest};
use config::{BLUR_RANGE, Config, FILL_RANGE, Glass, Theme};
use actions::Action;
use panes::{Dir, Divider, Split, Tree};
use render::{CellMetrics, Gpu, Surface};
use scene::{PaneView, Rect, Scene};
use session::{Frame, Placement, Session, TabState, WindowState};
use terminal::{PaneTerm, SharedTerm};
use ui::{Hit, Layout};
use workspace::{PaneId, PaneIds};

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
    /// `nyx review` was run in one of this app's panes, in the same way.
    Review(Box<nyx_review::wire::Message>, mpsc::SyncSender<instance::Answer>, Instant),
    /// `nyx pilot` was run in one of this app's panes: the same.
    Pilot(instance::pilot::Ask, mpsc::SyncSender<instance::Answer>, Instant),
    /// Something for the phones that are paired, or from one.
    Remote(remote::Event),
    /// A hook of an agent in a pane says something, or asks for an answer.
    Agent(Box<instance::agent::Ask>, mpsc::SyncSender<instance::Answer>),
    /// Something for a Council: a request, or word from one of its threads.
    Council(council::Event),
    /// What was picked for question `.1` of the draft in this window.
    PilotAnswer(WindowId, u64, app::Came),
    /// The agents that look `.1` for the draft in this window found.
    PilotAgents(WindowId, u64, Vec<pilot::destination::Place>),
    /// What became of the draft that this window sends to an agent is known.
    PilotWent(WindowId),
    /// The page for pane `.0`'s preview, made for its render `.1`.
    PreviewPage(u64, u64, String),
    /// What the sidebar's menu asked of AppKit in this window is done.
    Files(WindowId, sidebar_menu::Job, Result<(), String>),
    /// Voice session `.0` tells something.
    Voice(u64, nyx_voice::Event),
    /// The Fn key, held alone to talk (see `voice::hold`).
    Fn(voice::hold::FnKey, Instant),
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
    /// Where that editor is asked for the lines Pilot points at.
    edit_door: Option<nyx_edit::pointing::Door>,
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
    /// What the phones are told of it.
    kept: remote::Kept,
}

/// A web pane's page, and what the app keeps beside it. Its view is in
/// `App::browsers`.
struct Web {
    page: browsing::Page,
    profile: browsing::Profile,
    /// What draws the page, for as long as the pane is there.
    engine: browsing::Engine,
    /// The terminal pane whose `nyx web` commands the page takes.
    owner: Option<u64>,
    /// The session of a run whose commands it takes instead. Such a page has no
    /// `owner`, and is nobody's when that is gone.
    session: Option<swarm::Member>,
    /// It was made for a session, and still is such a page once the person has it
    /// and `session` is gone.
    of_run: bool,
    /// Where its cookies and logins are when its session asked for a place apart;
    /// `None` for the store of its `profile`.
    apart: Option<webview::Apart>,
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
    /// When a phone got a picture of it, or did something in it, last.
    phoned: Option<Instant>,
    /// What the pane shows for the person beside the page.
    tools: webtools::Tools,
    /// What the page says or asks with its own dialogs.
    dialogs: webdialogs::Dialogs,
    keeps: Keeps,
    /// WebKit's inspector may look at the page.
    inspectable: bool,
    /// What Pilot knows of the page, and its view over it while it is open.
    sees: pilot::web::Sees,
    pilot_over: Option<webview::pilotover::Over>,
}

/// What is remembered of a web pane's page, in the history and between runs.
#[derive(Default)]
struct Keeps {
    /// The name its history and scroll are saved under (see `webstores`);
    /// empty for a private page, of which nothing is saved.
    state: String,
    /// What is there under it.
    disk: webstores::OnDisk,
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

/// Smallest a window gets, in points: room for the title bar's buttons
/// and a few lines.
const MIN_WINDOW: (f64, f64) = (360.0, 240.0);

/// An answer of `App::own_editor`: whether NyX's own executable was in
/// front, in which foreground group, and when it was looked up.
#[derive(Clone, Copy, Debug)]
struct Trust {
    own: bool,
    pgrp: Option<u32>,
    at: Instant,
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
    /// The control that listens while it is held (see `App::press_talk`).
    Talk,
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
    /// The workers of the window's runs, while it has any.
    workers: Option<SwarmKey>,
    /// The panel that pairs a phone, while it is open.
    phone: Option<(remote::panel::Panel, remote::panel::Shown)>,
    watermark: bool,
    /// Search field: the searched pane's area, the displayed query, the count.
    find: Option<(Rect, String, String)>,
    sidebar: Option<ui::SidebarView>,
    /// The Git panel, while it shows (`git_key`): its view is built only
    /// when the layout is.
    git: Option<GitKey>,
    /// The findings of the reviews of its repository, when it has any.
    review: Option<usize>,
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
    /// Pilot: what is written, what is pinned and where that is now.
    pilot: Option<ui::pilotbar::PilotView>,
    /// The place of a finding that has a mark, where it is now.
    found: Option<ui::pilotbar::Found>,
}

/// What a web pane's chrome depends on: the pane, its changes (`Web::rev`),
/// whether it has the focus, and whether it has the keys too.
type WebKey = (u64, u64, bool, bool);

/// What the Git panel's view depends on beyond the window's size: its
/// changes (`gitpanel::Watched::rev`), and the minute, as the ages it shows
/// ("3 minutes ago") are of the time it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GitKey {
    rev: u64,
    minute: u64,
}

#[derive(PartialEq)]
struct StatusKey {
    branch: Option<String>,
    changed: usize,
    process: Option<String>,
    command: Option<(String, bool)>,
    says: Option<String>,
    voice: Option<voice::Shown>,
    language: String,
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
    /// The list of browser workers (⇧⌘S).
    workers: swarmlist::List,
    /// The panel that pairs a phone (⇧⌘I).
    phone: remote::panel::Panel,
    /// The tab and the pane the person looked at before a page of a run.
    came_from: Option<(u64, u64)>,
    /// The open search field (⌘F) and its matches. Keys go to it while it
    /// is open and the finder is not.
    find: Option<find::FindState>,
    /// The draft of Pilot (⇧⌘P), while it is open (see `app::pilot`).
    pilot: Option<pilot::Pilot>,
    /// One that was closed on its way to an agent, until it is known to be there
    /// or Pilot opens again.
    pilot_apart: Option<pilot::Pilot>,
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
    /// Frames drawn so far, and how many of them had another layout.
    frames: (u64, u64),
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
    pane_ids: PaneIds,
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
    /// hold live pages (see `app::teardown`).
    browsers: HashMap<u64, webview::view::View>,
    /// What all pages are given.
    browsing: browsing::Shared,
    /// The commands of `nyx web` and the replies to them.
    tickets: webpanes::Tickets,
    /// The runs that agents started, and whose session is which.
    swarm: swarm::Swarm,
    run_shares: RunShares,
    /// What the windows show of the runs.
    showing: Showing,
    /// The tasks that wait for a slot, and what each is to do then.
    line: Line,
    /// Pictures that helpers asked for and that are not there yet, how many were
    /// asked for so far, and when the first was.
    shots: Shots,
    shots_made: usize,
    shots_since: Option<u64>,
    /// What agents found while they reviewed (see `app::reviews`).
    reviews: nyx_review::Service,
    /// The terminal each of them was started in.
    review_panes: HashMap<nyx_review::ReviewId, u64>,
    /// The findings of them that were followed into an editor.
    following: app::following::Following,
    /// What is remembered of web pages between runs.
    stores: webstores::WebStores,
    /// The downloads of all pages.
    downloads: webdownloads::Tray,
    /// The rules that block ads were asked for: once, with the first page.
    ads_asked: bool,
    /// Voice typing: off until its key is pressed.
    voice: voice::Voice,
    /// While it listens; dropped, the microphone goes off.
    voice_session: Option<nyx_voice::Session>,
    /// What is typed of the piece being said, where it is typed as it is said.
    voice_live: Option<voice::live::Live>,
    fn_hold: voice::hold::Hold,
    /// The control of Pilot is held in the place of Fn.
    talk_pressed: bool,
    /// What Pilot asked of pages and has no answer to yet.
    page_asks: Vec<app::PageAsk>,
    /// The server of the phones, and what the panel shows of it.
    remote: app::Remote,
    /// What the agents in the panes do.
    agents: agents::Agents,
    council: app::Council,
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
        Ok(cli::Cli::CodexBar) => std::process::exit(cli::codex_bar::run()),
        Ok(cli::Cli::Edit { path, line, col, wrap, reviewed }) => std::process::exit(cli::edit(path, line, col, wrap, reviewed)),
        Ok(cli::Cli::Preview(file)) => std::process::exit(cli::preview(&file)),
        Ok(cli::Cli::View(file)) => std::process::exit(cli::view(file)),
        Ok(cli::Cli::WebPane) => std::process::exit(cli::web_pane()),
        Ok(cli::Cli::Tabs) => std::process::exit(cli::tabs(None)),
        Ok(cli::Cli::SelectTab(select)) => std::process::exit(cli::tabs(Some(select))),
        Ok(cli::Cli::Web { words, timeout, session }) => std::process::exit(cli::web(words, timeout, session, |name| std::env::var_os(name))),
        Ok(cli::Cli::Review(command)) => std::process::exit(review::run(command, |name| std::env::var_os(name))),
        Ok(cli::Cli::Pilot(order)) => std::process::exit(cli::pilot::run(&order, |name| std::env::var_os(name))),
        Ok(cli::Cli::Remote(command)) => std::process::exit(cli::remote::run(&command)),
        Ok(cli::Cli::Agent(agent)) => std::process::exit(cli::agent::run(agent, |name| std::env::var_os(name))),
        Ok(cli::Cli::Council(command)) => std::process::exit(cli::council::run(&command, |name| std::env::var_os(name))),
        Ok(cli::Cli::AgentLimits) => std::process::exit(cli::agent::run_limits(|name| std::env::var_os(name))),
        Ok(cli::Cli::Setup(args)) => std::process::exit(match setup::Env::current(&args) {
            // What a Council needs is shown, and asked for, before it is written.
            Ok(env) if !setup::council::agrees(&args, &env, &mut std::io::stdout(), setup::council::typed) => 1,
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
    let mut pane_ids = PaneIds::new();
    let mut early = startup::Early::start(&config, first_cwd.clone(), &reach, &mut pane_ids);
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
        pane_ids,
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
        swarm: Default::default(),
        run_shares: Default::default(),
        showing: Default::default(),
        line: Default::default(),
        shots: Default::default(),
        shots_made: 0,
        shots_since: None,
        reviews: Default::default(),
        review_panes: HashMap::new(),
        following: Default::default(),
        stores: stores.join().unwrap_or_default(),
        downloads: Default::default(),
        ads_asked: false,
        voice: Default::default(),
        voice_session: None,
        voice_live: None,
        fn_hold: Default::default(),
        talk_pressed: false,
        page_asks: Vec::new(),
        remote: Default::default(),
        agents: Default::default(),
        council: Default::default(),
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
            let (take, seated) = (app::takes_councils(event_loop.create_proxy()), app.council.seated.clone());
            listener
                .serve_with(move |request| {
                    // `tabs`, `tab`, `web`, `review`, `pilot`, `remote` are answered by
                    // the event loop, on a channel that goes with the request;
                    // the others are only handed over.
                    let mut limit = instance::ANSWER_WAIT;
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
                            let asked = web.timing.asked(Instant::now(), instance::uptime());
                            (UserEvent::Web(web, reply, asked), Some(answer))
                        }
                        instance::Request::Review(message) if message.pane.pid != pid => return Ok(String::new()),
                        instance::Request::Review(message) => {
                            let (reply, answer) = mpsc::sync_channel(1);
                            let asked = instance::asked(message.sent, Instant::now(), instance::uptime());
                            (UserEvent::Review(message, reply, asked), Some(answer))
                        }
                        instance::Request::Pilot(ask) => {
                            let (reply, answer) = mpsc::sync_channel(1);
                            let asked = ask.sent_to(pid)?;
                            (UserEvent::Pilot(ask, reply, asked), Some(answer))
                        }
                        instance::Request::Agent(ask) if ask.pid != pid => return Ok(String::new()),
                        // What happened is only handed over: the agent goes on at once.
                        instance::Request::Agent(ask) => {
                            let (reply, answer) = mpsc::sync_channel(1);
                            // To one with a seat its Council may have to say something.
                            let waits = ask.waits_for(seated.has(ask.pane));
                            limit = waits.unwrap_or(limit);
                            (UserEvent::Agent(ask, reply), waits.map(|_| answer))
                        }
                        instance::Request::Remote(ask) => {
                            let (reply, answer) = mpsc::sync_channel(1);
                            let asked = ask.timing.asked(Instant::now(), instance::uptime());
                            (UserEvent::Remote(remote::Event::Command(ask.order, reply, asked)), Some(answer))
                        }
                    };
                    proxy
                        .send_event(event)
                        .map_err(|_| instance::QUITTING.to_string())?;
                    match answer {
                        Some(answer) => instance::wait_answer(&answer, limit)?,
                        None => Ok(String::new()),
                    }
                }, Some(take))
                .map_err(|err| eprintln!("nyx: `nyx DIR` will not reach this app: {err}"))
                .ok()
        });
        app._instance = Some((server, lock));
    }
    // Start reading the early shell now, so its first output is parsed by
    // the time the window draws.
    if let Some((id, pty)) = early.shell.take() {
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
mod tests;
