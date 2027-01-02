//! Window chrome: title bar with tabs, status bar, pane dividers, file
//! finder and glass popover. Pure layout: no GPU, no window, no terminal
//! state. The public items below are the contract `main.rs` relies on; keep
//! their signatures.

use crate::actions::Action;
use crate::commands::{chip_word, keys};
use crate::scene::{Font, Label, Measure, Prim, Quad, Rect, Rgba, Watermark, rgb};

// Not all of it is asked for until the windows hold a Council.
#[allow(dead_code, unused_imports)]
pub mod council;
pub mod git;
mod menu;
mod overlays;
mod palette;
mod phone;
pub mod pilotbar;
mod sidebar;
mod statusbar;
mod tabbar;
mod titlebar;
mod voicebar;
mod workers;
pub mod webextras;
pub mod webpane;
#[cfg(test)]
mod tabbar_layout_tests;
#[cfg(test)]
mod tests;
pub use crate::groups::Kind;
pub use git::GitView;
pub use menu::{MenuView, TipView, area as menu_area, popup_at, popup_width};
pub use sidebar::{FieldView, SidebarRow, SidebarView, Tint, panes_rect, sidebar_row_height, sidebar_rows};
pub use overlays::*;
pub use workers::{WorkersList, WorkersView};
use palette::*;
use statusbar::*;
use titlebar::*;
use voicebar::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabInfo {
    pub title: String,
    pub active: bool,
    /// The tab is being renamed: its title is a text field.
    pub edit: Option<TabEdit>,
    /// Its group: a terminal session, a file or a web page.
    pub kind: Kind,
    /// A session whose last command, in its focused pane, failed.
    pub failed: bool,
    /// A file with unsaved changes.
    pub modified: bool,
    /// A file's type, short and uppercase ("RS", "MD").
    pub tag: String,
    /// The file shows as a preview: its tag is drawn filled.
    pub previewing: bool,
    /// Who drives the web page in it, when that is worth saying: any kind
    /// of tab can hold one in a split.
    pub badge: Option<Badge>,
}

/// The pill after a tab's title: who drives the web page in the tab, or
/// that it is private.
#[derive(Clone, Debug, PartialEq)]
pub enum Badge {
    /// The program of this name drives it.
    Driving(String),
    /// The program waits for the person's answer.
    NeedsYou,
    /// A task of the run whose pages are in the tab failed.
    Failed,
    /// The person took over from the program.
    You,
    /// The page is in a private tab.
    Private,
}

/// The text field of a tab being renamed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabEdit {
    /// The text, with any IME composition in it.
    pub text: String,
    /// Byte offset of the caret in `text`.
    pub caret: usize,
    /// All of it is selected.
    pub selected: bool,
    /// Byte range of the composition in `text`.
    pub preedit: Option<(usize, usize)>,
}

#[derive(Default)]
pub struct StatusInfo {
    /// Git branch of the focused pane's directory, if it is in a repository.
    pub branch: Option<String>,
    /// Number of changed files in that repository.
    pub changed: usize,
    /// Foreground job of the focused pane, when it is not the shell itself.
    pub process: Option<String>,
    /// How the last command ended (label, failed), from OSC 133.
    pub command: Option<(String, bool)>,
    /// What NyX itself says for a moment, in place of the rest.
    pub says: Option<String>,
    /// Voice typing, while there is a session.
    pub voice: Option<crate::voice::Shown>,
    /// The language voice expects, in a word: a button.
    pub language: Option<String>,
    /// Segments set by programs in the focused pane, in key order.
    pub segments: Vec<String>,
    pub cols: usize,
    pub lines: usize,
    pub pane_count: usize,
    /// Glass fill (0.0..=1.0) and blur radius, shown only shortly after
    /// they changed.
    pub glass: Option<(f32, f32)>,
    pub frame_ms: f32,
}

pub struct FinderItem {
    /// The file name, and the bytes of it the query matched.
    pub name: String,
    pub name_hits: Vec<usize>,
    /// Its directory relative to the root ("" at the root), and the bytes
    /// of it the query matched.
    pub dir: String,
    pub dir_hits: Vec<usize>,
    /// The extension, short and uppercase, for the badge.
    pub badge: String,
    /// Opened from the finder before: marked with a clock.
    pub recent: bool,
}

/// A matching line of the search in files.
pub struct FinderLine {
    /// The file, relative to the root.
    pub path: String,
    /// From 1.
    pub line: usize,
    /// The line as shown, and the bytes of it that match (sorted).
    pub text: String,
    pub hits: Vec<usize>,
}

/// The file finder (⌘P).
pub struct FinderView {
    pub query: String,
    /// The directory searched, as shown ("~/src/nyx").
    pub root: String,
    /// The rows shown, at most `finder_rows`; the first is result `first`.
    pub items: Vec<FinderItem>,
    pub first: usize,
    pub selected: usize,
    /// Paths that match, and paths listed.
    pub matched: usize,
    pub total: usize,
    /// The listing is still going on.
    pub scanning: bool,
    /// It stopped at its limit.
    pub capped: bool,
    /// Searching the text of the files rather than their names.
    pub text: bool,
    /// Match case, whole word, regular expression.
    pub options: [bool; 3],
    /// The matching lines in view, the first being result `first`.
    pub lines: Vec<FinderLine>,
    /// Matching lines and files so far.
    pub found: usize,
    pub files: usize,
    /// The search is running; it stopped at its limit.
    pub searching: bool,
    pub found_capped: bool,
    /// Why the query is not a pattern.
    pub error: Option<String>,
}

/// A command of the history palette, on one line.
pub struct HistoryItem {
    /// The command as shown, and the bytes of it the query matched (the
    /// start of each character, sorted).
    pub command: String,
    pub hits: Vec<usize>,
    /// How long ago it ran ("5m", "12 Dec"); empty when unknown.
    pub age: String,
}

/// The command history palette (⌘⇧H).
pub struct HistoryView {
    pub query: String,
    /// The history file, as shown ("~/.zsh_history").
    pub source: String,
    /// The rows shown, at most `finder_rows`; the first is command `first`.
    pub items: Vec<HistoryItem>,
    pub first: usize,
    pub selected: usize,
    /// Commands that match, and commands in the history.
    pub matched: usize,
    pub total: usize,
    /// The file is still being read.
    pub loading: bool,
    /// Why there are no commands.
    pub note: Option<String>,
}

/// The search field of a pane (⌘F).
pub struct FindView {
    /// Area of the pane searched; the field sits at its top right.
    pub pane: Rect,
    /// The query, with any IME composition after it.
    pub query: String,
    /// "3/12", "No matches", or empty while nothing is searched for.
    pub count: String,
}

pub struct GlassView {
    pub fill: f32,
    pub blur: f32,
}

pub struct PaneChrome<'a> {
    pub rect: Rect,
    pub focused: bool,
    /// The pane's file can be previewed: the chip at its top right, which
    /// says "Source" while the preview shows (true), else "Preview".
    pub chip: Option<bool>,
    /// The page of a web pane.
    pub web: Option<WebChrome<'a>>,
}

/// What a web pane shows around its page.
pub struct WebChrome<'a> {
    pub view: crate::browsing::View<'a>,
    /// What it shows beside the page.
    pub extras: webpane::Extras<'a>,
    /// The pane has the focus, whether or not the others are dimmed.
    pub focused: bool,
    /// It has the keys too: no tab's name, say, is being typed.
    pub keys: bool,
}

pub struct UiState<'a> {
    /// Surface size in physical pixels.
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub window_focused: bool,
    pub tabs: &'a [TabInfo],
    pub status: &'a StatusInfo,
    /// Pane areas inside `content_rect`, as computed by `main.rs`.
    pub panes: &'a [PaneChrome<'a>],
    pub finder: Option<&'a FinderView>,
    pub history: Option<&'a HistoryView>,
    pub glass: Option<&'a GlassView>,
    pub find: Option<&'a FindView>,
    /// The browser workers of the window's runs, while it has any or their list
    /// is open.
    pub workers: Option<&'a WorkersView<'a>>,
    /// The panel that pairs a phone, while it is open.
    pub phone: Option<&'a (crate::remote::panel::Panel, crate::remote::panel::Shown)>,
    /// Show the NyX mark behind the panes.
    pub watermark: bool,
    /// The file tree on the left, when shown; the panes are beside it.
    pub sidebar: Option<&'a SidebarView>,
    /// The Git panel on the right, when shown.
    pub git: Option<&'a GitView>,
    /// How many findings are left in the reviews of the focused pane's
    /// repository: neither dismissed nor resolved, or resolved with a check
    /// that failed (`nyx_review::Review::left`). `None` with no review, and no
    /// chip.
    pub review: Option<usize>,
    /// Element under the mouse, for hover highlights.
    pub hover: Hit,
    /// First tab shown when there are more tabs than fit, counted in the
    /// active tab's group.
    pub tab_scroll: usize,
    /// Move the strip so the active tab shows; else `tab_scroll` is kept
    /// as far as the room allows, the active tab in view or not.
    pub reveal_active: bool,
    /// The tab of each group (by `Kind::index`) that was active last,
    /// which its folded chip shows.
    pub recent: [Option<usize>; Kind::COUNT],
    /// The chip of the web pages: lit while one shows in the active tab,
    /// `None` when it does nothing there.
    pub web: Option<bool>,
    /// The open menu of one of NyX's own buttons.
    pub popup: Option<&'a crate::popup::Popup>,
    /// The tip of the button the pointer rests on.
    pub tip: Option<&'a TipView>,
    /// Pilot, while it is open: its strip is drawn in place of the status bar.
    pub pilot: Option<&'a pilotbar::PilotView>,
    /// The place of a finding that has a mark, with Pilot open or closed.
    pub found: Option<&'a pilotbar::Found>,
    /// The Council of the tab: its chip, and where its panes are in the tab the
    /// seam between them. None: there is none, and nothing of it is drawn.
    pub council: Option<&'a council::CouncilView>,
}

impl UiState<'_> {
    /// Whether a list or the glass controls lie over the panes: the finder, the
    /// history, the browser workers or the phones.
    pub(crate) fn palette(&self) -> bool {
        let workers = self.workers.is_some_and(|w| w.list.is_some());
        self.finder.is_some() || self.history.is_some() || workers || self.phone.is_some() || self.glass.is_some()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Hit {
    #[default]
    None,
    /// Empty title bar area: dragging it moves the window.
    TitleBar,
    Tab(usize),
    TabClose(usize),
    /// "+N" after the tabs of a tray that does not show them all: selects
    /// the tab given, the next one left out.
    TabsMore(usize),
    /// A group's header in its tray, or its folded chip: selects the
    /// group's tab that was active last.
    Group(Kind),
    /// The sessions' "+": a new terminal tab.
    NewTab,
    /// The files' "+": opens the finder.
    NewFile,
    /// The web pages' "+": an empty web tab.
    NewWebTab,
    /// The "Files ⌘P" chip: opens the finder.
    FinderButton,
    /// The "History ⇧⌘H" chip: opens the command history.
    HistoryButton,
    SplitButton,
    /// Shows or hides the watermark.
    WatermarkButton,
    GlassButton,
    /// A result of the finder, by its place in the results.
    FinderItem(usize),
    /// Anywhere on the finder that is not a result (swallows the click).
    Finder,
    /// The Files (false) and Text (true) tabs of the finder.
    FinderMode(bool),
    /// A toggle of the search in files: match case, whole word, regex.
    FinderOption(u8),
    /// A command of the history palette, by its place in the list.
    HistoryItem(usize),
    /// Anywhere on the history palette that is not a command.
    History,
    /// The chip with the counts of the browser workers: opens their list.
    SwarmButton,
    /// A row of that list.
    SwarmRow(crate::swarmlist::Lit),
    /// A button of it, for what it says.
    SwarmDo(crate::swarmlist::Deed),
    /// Anywhere else on that list.
    Swarm,
    /// The "Phone ⇧⌘I" chip: opens the panel that pairs a phone.
    PhoneButton,
    /// A button of it, for what it does.
    PhoneDo(crate::remote::panel::Deed),
    /// Anywhere else on that panel.
    Phone,
    FillSlider,
    BlurSlider,
    /// Anywhere on the glass popover that is not a slider.
    Glass,
    /// The search field (swallows the click).
    Find,
    /// The text field of a tab being renamed.
    Rename,
    /// Shows or hides the sidebar.
    SidebarButton,
    /// A row of the sidebar, by its index in the whole tree.
    SidebarRow(usize),
    /// Anywhere on the sidebar that is not a row.
    Sidebar,
    /// The sidebar's right edge: dragging it sets the width.
    SidebarEdge,
    /// The inline field naming a new or renamed entry, on its row.
    SidebarField,
    /// The note at the bottom of the sidebar.
    SidebarNote,
    /// An item of the open menu, the sidebar's or one of `popup`'s, by its
    /// place in the menu's entries.
    MenuItem(usize),
    /// Anywhere on that menu that is not an item.
    Menu,
    /// The "Preview" / "Source" chip of a pane, by its place in
    /// `UiState::panes`.
    PreviewChip(usize),
    /// The surface of a Council, or its chip in the title bar.
    Council(council::CouncilHit),
    /// The "Git ⇧⌘G" chip: shows or hides the Git panel.
    GitButton,
    /// The "Review 2" chip, while the repository has reviews: shows them in
    /// the Git panel, or hides it.
    ReviewButton,
    /// The "Web ⇧⌘L" chip: shows or hides the web pages of the tab.
    WebButton,
    /// The "Pilot ⇧⌘P" chip: opens Pilot, or closes it.
    PilotToggle,
    /// Opens the menu of commands.
    MenuButton,
    /// The language of voice typing, in the status bar: opens its menu.
    VoiceLanguage,
    /// Anywhere on Pilot's strip that is not a control.
    Pilot,
    /// The field of its instruction.
    PilotField,
    /// A target: while a pick waits for a slot, it gets this one.
    PilotChip(crate::pilot::Slot),
    /// Shares the lines around a target too, or the line alone.
    PilotAround(crate::pilot::Slot),
    /// Takes a target out.
    PilotRemove(crate::pilot::Slot),
    /// The request to repair findings, and taking it out.
    PilotRequest,
    PilotDropRequest,
    /// Delivers the draft, or ends a change of what is shared.
    PilotButton(pilotbar::Button),
    /// A row of the text that is changed, by the byte it ends at: the caret
    /// goes there.
    PilotLine(usize),
    /// Listens while it is held, as while Fn is; ends voice that is on.
    PilotTalk,
    /// Drops what is being said.
    PilotHush,
    /// As Esc: drops what is being said or the pick that waits, else closes
    /// Pilot.
    PilotCancel,
    /// Anywhere on the Git panel that is not a control.
    Git,
    /// A section of the panel's rail.
    GitSection(crate::gitpanel::Section),
    /// The rail's "?": the shortcuts sheet.
    GitHelp,
    /// The header's expand button (⇧⌘\).
    GitExpand,
    /// The header's sync line: fetch (`f`).
    GitFetch,
    /// The screen's filter.
    GitField(crate::gitpanel::Field),
    /// A row of the screen's list, by its index in the list.
    GitRow(usize),
    /// The button a row of the list shows under the pointer: the row, and
    /// the screen's action.
    GitRowAction(usize, u8),
    /// A button of the screen: of its notice by place, or the banner's
    /// (`gitpanel::BANNER`).
    GitAction(u8),
    /// A control on an item of a long page (a comment's reaction or Edit
    /// button), by a code the screen made: more than `GitAction` holds.
    GitItem(u32),
    /// A link or a fold in a body of the screen (a comment's text), by
    /// the number the screen gave it.
    GitLink(u32),
    /// A control of the confirmation dialog.
    GitDialog(crate::gitpanel::Control),
    /// The shortcuts sheet (swallows the click).
    GitSheet,
    /// The dialog's scrim and card around its controls.
    GitScrim,
    /// A popover menu's body around its entries (swallows the click).
    GitPopover,
    /// "⋯" at the end of an action bar too narrow for its buttons: the
    /// popover of those left out.
    GitMore,
    /// Back, forward and reload in a web pane's address row. This and the
    /// other hits of a web pane carry its place in `UiState::panes`.
    WebBack(usize),
    WebForward(usize),
    WebReload(usize),
    /// The address, or the field it is edited in.
    WebAddress(usize),
    /// What draws the page: opens the choice for the pages of agents.
    WebEngine(usize),
    /// Opens the page in the system's browser.
    WebSystem(usize),
    /// Closes the web pane, whichever pane has the focus.
    WebClose(usize),
    /// The person takes the page from the agent, or gives it back.
    WebTakeOver(usize),
    WebHandBack(usize),
    /// The answers of a web pane's prompt.
    WebDeny(usize),
    WebOnce(usize),
    WebAlways(usize),
    /// "Try again" on an error page.
    WebRetry(usize),
    /// What `webextras` draws: suggestions, the search, lists and the small
    /// buttons of the toolbar.
    WebExtra(usize, webextras::Hit),
}

pub struct Layout {
    /// Drawn below the panes' cell backgrounds and text.
    pub watermark: Option<Watermark>,
    /// Drawn below terminal text: bars, tabs, dividers, inactive-pane dimming.
    pub under: Vec<Prim>,
    /// Drawn above everything: finder, history, glass popover, menus and
    /// tips.
    pub over: Vec<Prim>,
    /// Hit regions, later entries on top.
    pub hits: Vec<(Rect, Hit)>,
    /// Slider tracks, for converting a mouse x to a value while dragging.
    pub fill_track: Rect,
    pub blur_track: Rect,
    /// First tab shown, counted in the active tab's group; differs from
    /// `UiState::tab_scroll` after revealing the active tab or when fewer
    /// tabs need scrolling.
    pub tab_scroll: usize,
    /// The caret of a tab being renamed or of the sidebar's field, for
    /// the input method's window.
    pub caret: Option<Rect>,
    /// How high the rows of the list of workers may be together, in points.
    pub workers_room: f32,
    /// The rows of Pilot's review, and how many of them show, while it does.
    pub pilot_rows: Option<pilotbar::Rows>,
    /// What Pilot draws over the page of a pane, by the pane.
    pub pilot_pages: Vec<(u64, Vec<Prim>)>,
}

impl Layout {
    pub fn hit(&self, x: f32, y: f32) -> Hit {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map_or(Hit::None, |(_, hit)| *hit)
    }
}

/// Most rows shown in the finder list; short windows show fewer, see
/// `finder_rows`.
pub const FINDER_ROWS: usize = 9;

// Design sizes below are CSS px; they are multiplied by the scale at use.
const TITLE_H: f32 = 46.0;
/// The status bar and the margin under it, plus a little air above.
const STATUS_H: f32 = BAR_H + BAR_MARGIN + 4.0;
const BAR_H: f32 = 36.0;
/// Between the status bar and the window's sides and bottom.
const BAR_MARGIN: f32 = 12.0;
const STATUS_SIZE: f32 = 13.0;
const LOGO: &str = "NyX";
const LOGO_SIZE: f32 = 15.0;
const BRANCH_PAD: f32 = 11.0;
const BRANCH_ICON: f32 = 14.0;
const BRANCH_ICON_GAP: f32 = 7.0;
const DOT: f32 = 7.0;
const DOT_GAP: f32 = 8.0;
const GAUGE_W: f32 = 56.0;
const GAUGE_GAP: f32 = 9.0;
/// From this percentage a gauge turns orange.
const GAUGE_HOT: f32 = 75.0;
const BAR_FILL: Rgba = rgb(0x1F222B, 0.92);
const BAR_BORDER: Rgba = rgb(0x2C303B, 1.0);
const BAR_RULE: Rgba = rgb(0x343845, 1.0);
const BAR_TRACK: Rgba = rgb(0x333745, 1.0);
const BAR_TEXT: Rgba = rgb(0xC9CDD8, 1.0);
const BAR_MUTED: Rgba = rgb(0x8D93A3, 1.0);
const BAR_MINT: Rgba = rgb(0x7FD6B0, 1.0);
/// Text on the mint branch chip.
const BAR_INK: Rgba = rgb(0x0D1712, 1.0);
const ORANGE: Rgba = rgb(0xFF9E64, 1.0);
/// Left of the sidebar button stays free for the native traffic lights
/// (14 padding + three 12px lights + two 8px gaps + 14 gap); the tabs
/// start after the button.
const SIDEBAR_X: f32 = 80.0;
const TABS_X: f32 = SIDEBAR_X + 30.0 + 8.0;
/// The text of the title bar's chips.
const CHIP_SIZE: f32 = 11.5;
const ROW_H: f32 = 46.0;
const FINDER_W: f32 = 680.0;
const GLASS_W: f32 = 330.0;
const GLASS_H: f32 = 196.0;
const FIND_W: f32 = 320.0;
const FIND_H: f32 = 38.0;
/// Width of the text field of a tab being renamed.
const FIELD_MIN: f32 = 120.0;
const FIELD_MAX: f32 = 260.0;
const FILL_MIN: f32 = 0.2;
const BLUR_MAX: f32 = 60.0;
/// Narrowest a program's status segment is cut to; past that it is dropped.
const MIN_SEGMENT: f32 = 72.0;
/// Between two items of the status bar.
const STATUS_GAP: f32 = 14.0;

const BRIGHT: Rgba = rgb(0xECEFF8, 1.0);
const TEXT: Rgba = rgb(0xDDE3F0, 1.0);
const LABEL: Rgba = rgb(0xC6CDDD, 1.0);
const ROW_TITLE: Rgba = rgb(0xCBD2E2, 1.0);
const CHIP: Rgba = rgb(0xB6BECF, 1.0);
const ICON: Rgba = rgb(0xAEB6C8, 1.0);
const STATUS: Rgba = rgb(0xA6AEC2, 1.0);
const DIM: Rgba = rgb(0x9AA3B8, 1.0);
const MUTED: Rgba = rgb(0x8A93AB, 1.0);
const MINT: Rgba = rgb(0x6FE3B6, 1.0);
const RED: Rgba = rgb(0xFF7A85, 1.0);
const BLUE: Rgba = rgb(0x7FB2FF, 1.0);
const VIOLET: Rgba = rgb(0xB79CFF, 1.0);
const NONE: Rgba = [0.0; 4];

const fn white(a: f32) -> Rgba {
    [1.0, 1.0, 1.0, a]
}

const fn mint(a: f32) -> Rgba {
    rgb(0x6FE3B6, a)
}

/// Area left for terminal panes between the title bar and the status bar.
pub fn content_rect(width: f32, height: f32, scale: f32) -> Rect {
    let top = TITLE_H * scale;
    Rect::new(0.0, top, width.max(0.0), (height - top - STATUS_H * scale).max(0.0))
}

/// The area the panes share: `content_rect` beside the sidebar and the
/// docked Git panel.
fn pane_area(st: &UiState, s: f32) -> Rect {
    let mut c = content_rect(st.width, st.height, s);
    c.w = (c.w - st.git.map_or(0.0, |g| g.docked)).max(0.0);
    panes_rect(c, st.sidebar.map_or(0.0, |v| v.width))
}

/// Finder search row, list padding, footer and borders.
fn finder_chrome(s: f32, hair: f32) -> f32 {
    4.0 * hair + (58.0 + 16.0 + 34.0) * s
}

/// Rows the finder list can show in a window of this height (physical
/// pixels), at least one.
pub fn finder_rows(height: f32, scale: f32) -> usize {
    let s = scale.max(0.1);
    let c = content_rect(0.0, height, s);
    let fit = (c.h - 72.0 * s - finder_chrome(s, s.round().max(1.0))) / (ROW_H * s);
    (fit.floor().max(1.0) as usize).min(FINDER_ROWS)
}

/// Height of one finder row in physical pixels.
pub fn finder_row_height(scale: f32) -> f32 {
    ROW_H * scale.max(0.1)
}

pub fn build(state: &UiState, measure: &mut dyn Measure) -> Layout {
    let s = state.scale.max(0.1);
    let menu = menu::open(state);
    let mut ui = Ui {
        s,
        hair: s.round().max(1.0),
        // While the menu is open only its items light up under the pointer.
        hover: match state.hover {
            Hit::MenuItem(i) => Hit::MenuItem(i),
            _ if menu.is_some() => Hit::None,
            hover => hover,
        },
        m: measure,
        under: Vec::with_capacity(48 + 4 * state.tabs.len() + 3 * state.panes.len()),
        over: Vec::new(),
        hits: Vec::with_capacity(8 + 2 * state.tabs.len()),
        caret: None,
    };
    let tab_scroll = title_bar(&mut ui, state);
    let watermark = state.watermark.then(|| watermark(state, s)).flatten();
    let pilot_caret = match state.pilot {
        Some(pilot) => pilotbar::draw(&mut ui, state, pilot),
        None => {
            status_bar(&mut ui, state);
            None
        }
    };
    // Labels are drawn after every quad of their layer: what the menu
    // covers of the other things over the panes is left out, so their
    // text does not show through it.
    let covered = menu.as_ref().map(|m| menu::rect(state, m, s));
    // So is what the Git panel covers when it lies over the panes.
    let git_over = state.git.filter(|g| g.mode != git::Mode::Docked).map(|g| git::rect(state, g));
    let clear = |r: Rect| covered.is_none_or(|m| !overlaps(&m, &r)) && git_over.is_none_or(|g| !overlaps(&g, &r));
    pane_chrome(&mut ui, state, &clear);
    let palette = state.palette();
    let find = state.find.map(|f| find_field_rect(f.pane, s));
    pointed(&mut ui, state, pilotbar::Layer::Panes, &|r| !palette && clear(r) && find.is_none_or(|f| !overlaps(&f, &r)));
    // Over the edges of the panes, and under all that opens over them.
    let covered_by_it = ui.over.len();
    let surface = state.council.and_then(|v| council::draw(&mut ui, v));
    let drawn = ui.over.len() - covered_by_it;
    if let Some(r) = surface {
        drop_covered_labels(&mut ui, 0, covered_by_it, &[r]);
    }
    let council_to = ui.over.len();
    let council_from = council_to - drawn;
    if let Some(v) = state.sidebar {
        sidebar::draw(&mut ui, state, v);
    }
    if let Some(f) = state.find.filter(|f| clear(find_field_rect(f.pane, s))) {
        find_field(&mut ui, f);
    }
    let git_from = ui.over.len();
    if let Some(g) = state.git {
        git::draw(&mut ui, state, g);
        pointed(&mut ui, state, pilotbar::Layer::Git, &|r| !palette && covered.is_none_or(|m| !overlaps(&m, &r)));
    }
    let git_to = ui.over.len();
    if let Some(f) = state.finder {
        finder(&mut ui, state, f);
    }
    if let Some(h) = state.history {
        history(&mut ui, state, h);
    }
    let (fill_track, blur_track) = match state.glass {
        Some(g) => glass(&mut ui, state, g),
        None => (Rect::default(), Rect::default()),
    };
    let under_workers = ui.over.len();
    let workers = state.workers.and_then(|w| w.list.as_ref()).map(|list| workers::list(&mut ui, state, list));
    let phone = state.phone.map(|(panel, shown)| phone::panel(&mut ui, state, *panel, shown));
    if let Some(m) = &menu {
        menu::draw(&mut ui, state, m);
    }
    // What opened over the Council covers its text as well.
    let mut gone = 0;
    if surface.is_some() {
        let over = |h: &Hit| matches!(h, Hit::Finder | Hit::History | Hit::Glass | Hit::Menu | Hit::Git | Hit::Find);
        let tops: Vec<Rect> = ui.hits.iter().filter(|(_, h)| over(h)).map(|(r, _)| *r).collect();
        let all = ui.over.len();
        drop_covered_labels(&mut ui, council_from, council_to, &tops);
        gone = all - ui.over.len();
    }
    let (git_from, git_to, under_workers) = (git_from - gone, git_to - gone, under_workers - gone);
    if let Some(panel) = workers.map(|(panel, _)| panel).or(phone) {
        // The panel's labels are among them.
        drop_covered_labels(&mut ui, 0, under_workers, &[panel]);
    } else if git_to > git_from {
        let tops: Vec<Rect> = ui.hits.iter().filter(|(_, h)| matches!(h, Hit::Finder | Hit::History | Hit::Glass | Hit::Menu)).map(|(r, _)| *r).collect();
        drop_covered_labels(&mut ui, git_from, git_to, &tops);
    }
    let to = ui.over.len();
    let panel = state.pilot.and_then(|pilot| pilotbar::over(&mut ui, state, pilot));
    if let Some((r, _)) = panel {
        drop_covered_labels(&mut ui, 0, to, &[r]);
    }
    let to = ui.over.len();
    if let Some(r) = state.tip.and_then(|tip| menu::draw_tip(&mut ui, state, tip)) {
        drop_covered_labels(&mut ui, 0, to, &[r]);
    }
    let pilot_pages = state.pilot.map(|pilot| pilotbar::over_pages(&mut ui, pilot)).unwrap_or_default();
    Layout {
        watermark,
        under: ui.under,
        over: ui.over,
        hits: ui.hits,
        fill_track,
        blur_track,
        tab_scroll,
        caret: pilot_caret.or(ui.caret),
        workers_room: workers.map_or(f32::MAX, |(_, room)| room),
        pilot_rows: panel.and_then(|(_, rows)| rows),
        pilot_pages,
    }
}

/// Draws what is pointed at on `layer`: by Pilot, and by the finding before the
/// person.
fn pointed(ui: &mut Ui, state: &UiState, layer: pilotbar::Layer, clear: &dyn Fn(Rect) -> bool) {
    let tags = state.pilot.map(|pilot| pilotbar::outlines(ui, pilot, layer, clear)).unwrap_or_default();
    if let Some(found) = state.found {
        pilotbar::mark(ui, found, state.pilot, layer, &tags, clear);
    }
}

/// Drops the labels of `ui.over[from..to]` (the overlaid Git panel, or all
/// under a tip) that `tops`, drawn after them, cover: every label is drawn
/// after every quad, so they would show through.
fn drop_covered_labels(ui: &mut Ui, from: usize, to: usize, tops: &[Rect]) {
    if tops.is_empty() {
        return;
    }
    let mut k = 0;
    let m = &mut ui.m;
    ui.over.retain(|p| {
        let i = k;
        k += 1;
        let Prim::Label(l) = p else { return true };
        if i < from || i >= to {
            return true;
        }
        let w = m.text_width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
        let r = Rect::new(l.x, l.y - l.size / 2.0, w, l.size);
        !tops.iter().any(|t| overlaps(t, &r))
    });
}

/// Of the labels in `over[..to]` that one of `tops` covers a part, only what
/// is beside that is left: the line of a diff a word lies on is still read.
fn cut_covered_labels(ui: &mut Ui, to: usize, tops: &[Rect]) {
    use unicode_segmentation::UnicodeSegmentation;
    let mut rest = Vec::new();
    for top in tops {
        for l in ui.over[..to].iter_mut().filter_map(|p| if let Prim::Label(l) = p { Some(l) } else { None }) {
            let whole = ui.m.text_width(&l.text, l.font, l.size);
            let w = whole.min(l.max_width.unwrap_or(f32::MAX));
            if !overlaps(top, &Rect::new(l.x, l.y - l.size / 2.0, w, l.size)) {
                continue;
            }
            let end = top.x + top.w - l.x;
            let after = l.text.grapheme_indices(true).map(|(i, _)| (i, ui.m.text_width(&l.text[..i], l.font, l.size))).find(|(_, x)| *x >= end);
            if let Some((i, x)) = after.filter(|(_, x)| *x < w) {
                rest.push(Prim::Label(Label { x: l.x + x, text: l.text[i..].into(), max_width: l.max_width.map(|w| w - x), ..l.clone() }));
            }
            l.max_width = Some((top.x - l.x).max(0.0));
        }
    }
    ui.over.extend(rest);
}

struct Ui<'a> {
    s: f32,
    /// One CSS pixel, rounded to whole physical pixels.
    hair: f32,
    hover: Hit,
    m: &'a mut dyn Measure,
    under: Vec<Prim>,
    over: Vec<Prim>,
    hits: Vec<(Rect, Hit)>,
    caret: Option<Rect>,
}

impl Ui<'_> {
    fn width(&mut self, text: &str, font: Font, size: f32) -> f32 {
        self.m.text_width(text, font, size)
    }
}

type Style = (Font, f32, Rgba);

fn quad(out: &mut Vec<Prim>, rect: Rect, radius: f32, fill: Rgba) {
    out.push(Prim::Quad(Quad::fill(rect, radius, fill)));
}

fn framed(out: &mut Vec<Prim>, rect: Rect, radius: f32, fill: Rgba, border: Rgba, width: f32) {
    out.push(Prim::Quad(Quad { rect, radius, fill, border, border_width: width }));
}

fn label(
    out: &mut Vec<Prim>,
    x: f32,
    y: f32,
    text: impl Into<String>,
    style: Style,
    max: Option<f32>,
) {
    let (font, size, color) = style;
    let max_width = max.map(|m| m.max(0.0));
    out.push(Prim::Label(Label { x, y, text: text.into(), font, size, color, max_width }));
}

/// `text`, cut and ended with "…" if it is wider than `max`.
fn ellipsize(ui: &mut Ui, text: &str, font: Font, size: f32, max: f32) -> String {
    if ui.width(text, font, size) <= max + 0.5 {
        return text.to_string();
    }
    // Cut points: char boundaries not followed by a combining mark or joiner,
    // so accents stay on their letters.
    let joins = |c: char| {
        matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x200D | 0xE0020..=0xE007F | 0x1F3FB..=0x1F3FF)
    };
    let cuts: Vec<usize> = text
        .char_indices()
        .filter(|&(i, c)| i > 0 && !joins(c))
        .map(|(i, _)| i)
        .collect();
    let candidate = |k: usize| format!("{}…", text[..cuts[k]].trim_end());
    // Largest prefix that fits, by bisection over the cut points.
    let (mut lo, mut hi) = (0, cuts.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if ui.width(&candidate(mid), font, size) <= max + 0.5 {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo == 0 { "…".to_string() } else { candidate(lo - 1) }
}

/// Largest width cap such that the capped widths sum to at most `budget`.
fn shrink_cap(widths: &[f32], budget: f32) -> f32 {
    if widths.iter().sum::<f32>() <= budget {
        return f32::INFINITY;
    }
    let mut sorted = widths.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = budget.max(0.0);
    for (k, &w) in sorted.iter().enumerate() {
        let share = left / (sorted.len() - k) as f32;
        if w > share {
            return share;
        }
        left -= w;
    }
    f32::INFINITY
}

/// Whether two rects share pixels.
fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}
