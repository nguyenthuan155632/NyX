//! Window chrome: title bar with tabs, status bar, pane dividers, file
//! finder and glass popover. Pure layout: no GPU, no window, no terminal
//! state. The public items below are the contract `main.rs` relies on; keep
//! their signatures.

use crate::actions::Action;
use crate::commands::{chip_word, keys};
use crate::scene::{Font, Label, Measure, Prim, Quad, Rect, Rgba, Watermark, rgb};

pub mod git;
mod menu;
mod sidebar;
mod tabbar;
pub mod webextras;
pub mod webpane;
#[cfg(test)]
mod tabbar_layout_tests;
pub use crate::groups::Kind;
pub use git::GitView;
pub use menu::{MenuView, TipView, area as menu_area, popup_at, popup_width};
pub use sidebar::{FieldView, SidebarRow, SidebarView, Tint, panes_rect, sidebar_row_height, sidebar_rows};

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
    /// Show the NyX mark behind the panes.
    pub watermark: bool,
    /// The file tree on the left, when shown; the panes are beside it.
    pub sidebar: Option<&'a SidebarView>,
    /// The Git panel on the right, when shown.
    pub git: Option<&'a GitView>,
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
    /// The "Git ⇧⌘G" chip: shows or hides the Git panel.
    GitButton,
    /// The "Web ⇧⌘L" chip: shows or hides the web pages of the tab.
    WebButton,
    /// Opens the menu of commands.
    MenuButton,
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
    status_bar(&mut ui, state);
    // Labels are drawn after every quad of their layer: what the menu
    // covers of the other things over the panes is left out, so their
    // text does not show through it.
    let covered = menu.as_ref().map(|m| menu::rect(state, m, s));
    // So is what the Git panel covers when it lies over the panes.
    let git_over = state.git.filter(|g| g.mode != git::Mode::Docked).map(|g| git::rect(state, g));
    let clear = |r: Rect| covered.is_none_or(|m| !overlaps(&m, &r)) && git_over.is_none_or(|g| !overlaps(&g, &r));
    pane_chrome(&mut ui, state, &clear);
    if let Some(v) = state.sidebar {
        sidebar::draw(&mut ui, state, v);
    }
    if let Some(f) = state.find.filter(|f| clear(find_field_rect(f.pane, s))) {
        find_field(&mut ui, f);
    }
    let git_from = ui.over.len();
    if let Some(g) = state.git {
        git::draw(&mut ui, state, g);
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
    if let Some(m) = &menu {
        menu::draw(&mut ui, state, m);
    }
    if git_to > git_from {
        let tops: Vec<Rect> = ui.hits.iter().filter(|(_, h)| matches!(h, Hit::Finder | Hit::History | Hit::Glass | Hit::Menu)).map(|(r, _)| *r).collect();
        drop_covered_labels(&mut ui, git_from, git_to, &tops);
    }
    let to = ui.over.len();
    if let Some(r) = state.tip.and_then(|tip| menu::draw_tip(&mut ui, state, tip)) {
        drop_covered_labels(&mut ui, 0, to, &[r]);
    }
    Layout {
        watermark,
        under: ui.under,
        over: ui.over,
        hits: ui.hits,
        fill_track,
        blur_track,
        tab_scroll,
        caret: ui.caret,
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

/// Draws the title bar; returns the first tab shown.
fn title_bar(ui: &mut Ui, st: &UiState) -> usize {
    let s = ui.s;
    let bar = Rect::new(0.0, 0.0, st.width, TITLE_H * s);
    // A dark wash under the light veil, so what shows through the glass does
    // not crowd the tabs.
    quad(&mut ui.under, bar, 0.0, rgb(0x060912, 0.3));
    quad(&mut ui.under, bar, 0.0, white(0.045));
    quad(&mut ui.under, Rect::new(0.0, bar.h - ui.hair, st.width, ui.hair), 0.0, white(0.08));
    ui.hits.push((bar, Hit::TitleBar));
    let cy = bar.h / 2.0;

    // Right cluster from the right edge: menu, glass, split, watermark, then
    // the Files, History, Git and Web chips. Their words show only while all of
    // them fit beside the tabs, and go first. Then the last three chips go, the
    // Web chip first, as soon as the tabs would show less beside them. In a
    // narrow window the ones that would reach the tabs' start are left out, from
    // the Files chip on; so are more of them while the tabs left would not even
    // show the active tab and "+N".
    let menu = Rect::new(st.width - 44.0 * s, cy - 15.0 * s, 30.0 * s, 30.0 * s);
    let glass = Rect { x: menu.x - 36.0 * s, ..menu };
    let split = Rect { x: glass.x - 36.0 * s, ..glass };
    let mark = Rect { x: split.x - 36.0 * s, ..glass };
    // Lit while what they show is there; `None` for one that does nothing.
    let of = [
        (Action::ToggleFinder, Hit::FinderButton, Some(st.finder.is_some())),
        (Action::ToggleHistory, Hit::HistoryButton, Some(st.history.is_some())),
        (Action::ToggleGit, Hit::GitButton, Some(st.git.is_some())),
        (Action::ToggleWebPanes, Hit::WebButton, st.web),
    ];
    let mut chips = |words: bool| {
        let mut next = Rect::new(mark.x, cy - 13.0 * s, 0.0, 26.0 * s);
        of.map(|(action, hit, lit)| {
            let chip = Chip::new(ui, next, action, hit, lit, words);
            next = chip.rect;
            chip
        })
    };
    let (worded, plain) = (chips(true), chips(false));
    let row = |chips: &[Chip; 4]| [menu, glass, split, mark, chips[0].rect, chips[1].rect, chips[2].rect, chips[3].rect];
    let fits = |r: &Rect| r.x >= TABS_X * s;
    let tabs = tabbar::TabBar::new(ui, st);
    let room = |buttons: &[Rect]| buttons.iter().map(|r| r.x).fold(st.width, f32::min) - 14.0 * s - TABS_X * s;
    let buttons = row(&worded);
    let whole = tabs.plan(ui, room(&buttons));
    let base = tabs.plan(ui, room(&row(&plain)[..5]));
    let words = buttons.iter().all(fits) && whole.same(&base) && !whole.crowded(st.tabs.len(), s);
    let (chips, buttons) = if words { (worded, buttons) } else { (plain, row(&plain)) };
    let mut shown = buttons.iter().take_while(|r| fits(r)).count();
    let mut plan = tabs.plan(ui, room(&buttons[..shown]));
    // The last three chips never take room from the tabs: they show only in
    // room the tabs leave, when they look the same without them.
    while shown > 5 && !plan.same(&base) {
        shown -= 1;
        plan = tabs.plan(ui, room(&buttons[..shown]));
    }
    while shown > 0 && plan.crowded(st.tabs.len(), s) {
        shown -= 1;
        plan = tabs.plan(ui, room(&buttons[..shown]));
    }
    for chip in chips.iter().take(shown.saturating_sub(4)).rev() {
        chip.draw(ui);
    }
    if shown >= 4 {
        let c = icon_button(ui, mark, Hit::WatermarkButton, st.watermark);
        watermark_icon(ui, mark, c);
    }
    if shown >= 3 {
        let c = icon_button(ui, split, Hit::SplitButton, false);
        split_icon(&mut ui.under, split, s, c);
    }
    if shown >= 2 {
        let c = icon_button(ui, glass, Hit::GlassButton, st.glass.is_some());
        glass_icon(&mut ui.under, glass, s, c);
    }
    if shown >= 1 {
        let c = icon_button(ui, menu, Hit::MenuButton, st.popup.is_some_and(|p| matches!(p.target, crate::popup::Kind::Commands { .. })));
        menu_icon(&mut ui.under, menu, s, c);
    }
    let side = Rect { x: SIDEBAR_X * s, ..glass };
    let c = icon_button(ui, side, Hit::SidebarButton, st.sidebar.is_some());
    sidebar::icon(&mut ui.under, side, s, c, st.sidebar.is_some());

    tabs.draw(ui, &plan, cy, TABS_X * s)
}

/// A chip of the title bar: a word, while there is room for it, and keys.
#[derive(Clone, Copy)]
struct Chip {
    rect: Rect,
    /// "" when it shows only the keys.
    word: &'static str,
    keys: &'static str,
    /// Where the keys start, from the chip's left edge.
    keys_x: f32,
    hit: Hit,
    /// `None`: it does nothing now.
    lit: Option<bool>,
}

impl Chip {
    /// Left of `next`.
    fn new(ui: &mut Ui, next: Rect, action: Action, hit: Hit, lit: Option<bool>, words: bool) -> Chip {
        let (s, keys) = (ui.s, keys(action));
        let word = if words { chip_word(action) } else { "" };
        let keys_x = if word.is_empty() { 10.0 * s } else { 16.0 * s + ui.width(word, Font::UiMedium, CHIP_SIZE * s) };
        let w = keys_x + ui.width(keys, Font::UiMedium, CHIP_SIZE * s) + 10.0 * s;
        Chip { rect: Rect::new(next.x - 6.0 * s - w, next.y, w, next.h), word, keys, keys_x, hit, lit }
    }

    fn draw(&self, ui: &mut Ui) {
        let (s, r) = (ui.s, self.rect);
        let (fill, color, keys) = match (self.lit, ui.hover == self.hit) {
            (Some(true), hov) => (mint(if hov { 0.22 } else { 0.16 }), MINT, mint(0.7)),
            (Some(false), true) => (white(0.12), BRIGHT, CHIP),
            (Some(false), false) => (white(0.08), CHIP, MUTED),
            (None, _) => (white(0.04), white(0.3), white(0.3)),
        };
        let cy = r.y + r.h / 2.0;
        quad(&mut ui.under, r, 8.0 * s, fill);
        // Alone, the keys are what the chip says.
        let keys = if self.word.is_empty() { color } else { keys };
        if !self.word.is_empty() {
            label(&mut ui.under, r.x + 10.0 * s, cy, self.word, (Font::UiMedium, CHIP_SIZE * s, color), None);
        }
        label(&mut ui.under, r.x + self.keys_x, cy, self.keys, (Font::UiMedium, CHIP_SIZE * s, keys), None);
        ui.hits.push((r, self.hit));
    }
}

/// The menu button's icon: three lines.
fn menu_icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    for dy in [-4.5, 0.0, 4.5] {
        quad(out, Rect::new(cx - 7.0 * s, cy + (dy - 0.7) * s, 14.0 * s, 1.4 * s), 0.7 * s, c);
    }
}

fn icon_button(ui: &mut Ui, r: Rect, hit: Hit, active: bool) -> Rgba {
    ui.hits.push((r, hit));
    let hov = ui.hover == hit;
    if !active && !hov {
        return ICON;
    }
    quad(&mut ui.under, r, 8.0 * ui.s, white(if hov { 0.12 } else { 0.08 }));
    BRIGHT
}

/// The watermark button's icon: the mark's first letter in a rounded frame.
fn watermark_icon(ui: &mut Ui, r: Rect, c: Rgba) {
    let s = ui.s;
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let side = 14.0 * s;
    framed(&mut ui.under, Rect::new(cx - side / 2.0, cy - side / 2.0, side, side), 3.6 * s, NONE, c, 1.4 * s);
    let (letter, size) = (&LOGO[..1], 9.0 * s);
    let w = ui.width(letter, Font::UiBold, size);
    label(&mut ui.under, cx - w / 2.0, cy, letter, (Font::UiBold, size, c), None);
}

/// The NyX mark pressed into the background, in the middle of the area the
/// panes share. Drawn behind the cells, so text and coloured backgrounds
/// cover it.
fn watermark(st: &UiState, s: f32) -> Option<Watermark> {
    let c = pane_area(st, s);
    // The design's 200px letters in a 1098 by 732 area; none in an area
    // too small to hold them.
    let size = (c.w * 0.182).min(c.h * 0.273).floor();
    if size < 28.0 * s {
        return None;
    }
    let (x, y) = ((c.x + c.w / 2.0).round(), (c.y + c.h / 2.0).round());
    Some(Watermark { x, y, text: LOGO, size })
}

/// The design's 16px "split right" icon: rounded frame with a vertical bar.
fn split_icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba) {
    let (x, y) = (r.x + 7.0 * s, r.y + 7.0 * s);
    framed(out, Rect::new(x + 1.3 * s, y + 1.8 * s, 13.4 * s, 12.4 * s), 2.7 * s, NONE, c, 1.4 * s);
    quad(out, Rect::new(x + 7.8 * s, y + 2.5 * s, 1.4 * s, 11.0 * s), 0.0, c);
}

/// The design's 16px glass icon: a ring with its right half filled.
fn glass_icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let outer = 6.3 * s;
    framed(
        out,
        Rect::new(cx - outer, cy - outer, 2.0 * outer, 2.0 * outer),
        outer,
        NONE,
        c,
        1.4 * s,
    );
    // Quads cannot draw a half disc, so stack horizontal strips.
    const STRIPS: usize = 8;
    let rad = 5.6 * s;
    let step = 2.0 * rad / STRIPS as f32;
    for k in 0..STRIPS {
        let y0 = -rad + k as f32 * step;
        let mid = y0 + step / 2.0;
        let w = (rad * rad - mid * mid).max(0.0).sqrt();
        quad(out, Rect::new(cx, cy + y0, w, step), 0.0, c);
    }
}

/// More characters than any field shows: no more of a text is measured, as a
/// page can give itself an address of any length.
const FIELD_CHARS: usize = 1024;

/// Where the text of a field starts to show, `before` being what is before
/// the caret: characters are dropped from the front until the caret fits in
/// `max`.
fn field_start(ui: &mut Ui, before: &str, (font, size): (Font, f32), max: f32) -> usize {
    let far = before.char_indices().rev().nth(FIELD_CHARS - 1).map_or(0, |(i, _)| i);
    if far == 0 && ui.width(before, font, size) <= max {
        return 0;
    }
    let starts: Vec<usize> = before[far..].char_indices().map(|(i, _)| far + i).collect();
    let drop = starts.partition_point(|&i| ui.width(&before[i..], font, size) > max);
    starts.get(drop).copied().unwrap_or(before.len())
}

/// The text field of a tab being renamed, in `field`: the text from where
/// the caret stays in view, the selection or the composition marked, the
/// caret.
fn tab_field(ui: &mut Ui, e: &TabEdit, field: Rect, size: f32) {
    let s = ui.s;
    framed(&mut ui.under, field, 6.0 * s, rgb(0x0B0F19, 0.55), mint(0.55), ui.hair);
    ui.hits.push((field, Hit::Rename));
    let (x0, room) = (field.x + 5.0 * s, (field.w - 10.0 * s).max(0.0));
    let cy = field.y + field.h / 2.0;
    let caret = e.caret.min(e.text.len());
    let start = field_start(ui, &e.text[..caret], (Font::UiMedium, size), room - 2.0 * s);
    // An address can be far longer than what a field shows of it.
    let end = e.text[start..].char_indices().nth(FIELD_CHARS).map_or(e.text.len(), |(i, _)| start + i).max(caret);
    let shown = &e.text[start..end];
    let x_of = |ui: &mut Ui, at: usize| x0 + ui.width(&e.text[start..at.max(start)], Font::UiMedium, size).min(room);
    if e.selected && !shown.is_empty() {
        let w = ui.width(shown, Font::UiMedium, size).min(room);
        quad(&mut ui.under, Rect::new(x0 - 1.0 * s, cy - 8.0 * s, w + 2.0 * s, 16.0 * s), 3.0 * s, mint(0.32));
    }
    if let Some((a, b)) = e.preedit.filter(|&(a, b)| a <= b && b <= e.text.len()) {
        let (xa, xb) = (x_of(ui, a), x_of(ui, b));
        quad(&mut ui.under, Rect::new(xa, cy + 7.0 * s, (xb - xa).max(0.0), 1.0 * s), 0.0, BRIGHT);
    }
    label(&mut ui.under, x0, cy, shown, (Font::UiMedium, size, BRIGHT), Some(room));
    let cx = x_of(ui, caret);
    let caret = Rect::new(cx, cy - 8.0 * s, 1.5 * s, 16.0 * s);
    quad(&mut ui.under, caret, 0.0, MINT);
    ui.caret = Some(caret);
}

/// An 8px "×" made of two diagonal strokes, centred in `r`.
fn close_icon(out: &mut Vec<Prim>, r: Rect, s: f32, c: Rgba) {
    // Quads are axis-aligned, so step small squares along both diagonals.
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (half, dot) = (3.5 * s, 1.4 * s);
    const STEPS: usize = 9;
    for k in 0..STEPS {
        let t = -half + 2.0 * half * k as f32 / (STEPS - 1) as f32;
        for (x, y) in [(cx + t, cy + t), (cx + t, cy - t)] {
            let d = Rect::new(x - dot / 2.0, y - dot / 2.0, dot, dot);
            quad(out, d, dot / 2.0, c);
        }
    }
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

/// One thing in the status bar.
#[derive(Clone, Debug, PartialEq)]
enum Item {
    /// The NyX mark.
    Logo,
    /// A thin vertical line between groups.
    Rule,
    /// The git branch, in a solid chip behind a branch icon.
    Branch(String),
    /// The program in the foreground: a dot and its name, in its colour.
    Agent(String, Rgba),
    Text(String, Font, Rgba),
    /// A percentage, as "7d ▭ 4%": name, bar (when there is room), value.
    Gauge { name: String, value: String, pct: f32 },
}

/// An item and where it stands when room runs out.
#[derive(Clone, Debug)]
struct Entry {
    item: Item,
    /// Part of a program's segment: cut or dropped before NyX's own items.
    segment: bool,
    /// Stays in the narrow bar.
    narrow: bool,
}

const fn entry(item: Item, segment: bool, narrow: bool) -> Entry {
    Entry { item, segment, narrow }
}

impl Item {
    fn text(&self) -> Option<&str> {
        match self {
            Item::Branch(t) | Item::Text(t, ..) => Some(t),
            _ => None,
        }
    }

    fn set_text(&mut self, text: String) {
        if let Item::Branch(t) | Item::Text(t, ..) = self {
            *t = text;
        }
    }

    fn font(&self) -> Font {
        match self {
            Item::Logo => Font::UiBold,
            Item::Branch(_) => Font::MonoBold,
            Item::Text(_, font, _) => *font,
            _ => Font::Mono,
        }
    }

    /// Width of what is around the item's text.
    fn chrome(&self, s: f32) -> f32 {
        match self {
            Item::Branch(_) => (2.0 * BRANCH_PAD + BRANCH_ICON + BRANCH_ICON_GAP) * s,
            _ => 0.0,
        }
    }

    fn width(&self, ui: &mut Ui, bars: bool) -> f32 {
        let (s, size) = (ui.s, STATUS_SIZE * ui.s);
        match self {
            Item::Logo => ui.width(LOGO, Font::UiBold, LOGO_SIZE * s),
            Item::Rule => ui.hair,
            Item::Branch(t) => self.chrome(s) + ui.width(t, Font::MonoBold, size),
            Item::Agent(t, _) => (DOT + DOT_GAP) * s + ui.width(t, Font::Mono, size),
            Item::Text(t, font, _) => ui.width(t, *font, size),
            Item::Gauge { name, value, .. } => {
                let mut w = ui.width(value, Font::Mono, size);
                if !name.is_empty() {
                    w += ui.width(name, Font::Mono, size) + GAUGE_GAP * s;
                }
                if bars {
                    w += (GAUGE_W + GAUGE_GAP) * s;
                }
                w
            }
        }
    }
}

/// Space before item `i` of `items`: tight around the rule between the mark
/// and the branch chip, the same everywhere else.
fn gap_before(items: &[Entry], i: usize, s: f32) -> f32 {
    match i {
        0 => 0.0,
        1 if items[0].item == Item::Logo => 12.0 * s,
        2 if items[0].item == Item::Logo && matches!(items[2].item, Item::Branch(_)) => 4.0 * s,
        _ => STATUS_GAP * s,
    }
}

fn total_width(ui: &mut Ui, items: &[Entry], bars: bool) -> f32 {
    let mut w = 0.0;
    for i in 0..items.len() {
        w += gap_before(items, i, ui.s) + items[i].item.width(ui, bars);
    }
    w
}

/// The groups in one row, with a rule between those that have anything.
fn join(groups: Vec<Vec<Entry>>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for group in groups.into_iter().filter(|g| !g.is_empty()) {
        if !out.is_empty() {
            let (segment, narrow) = (group[0].segment, group.iter().any(|e| e.narrow));
            out.push(entry(Item::Rule, segment, narrow));
        }
        out.extend(group);
    }
    out
}

/// A segment's part with a percentage, as a gauge: "7d 4%" is the name
/// "7d" and the value "4%".
fn gauge(part: &str) -> Option<Item> {
    let pct = percent(part)?;
    let end = part.find('%')?;
    let head = &part[..end];
    let start = head.len() - head.chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').count();
    let name = part[..start].trim().to_string();
    let value = format!("{}%{}", &part[start..end], &part[end + 1..]).trim().to_string();
    Some(Item::Gauge { name, value, pct })
}

/// A program's segment as groups: its texts, then its gauges. The first
/// part (its name) takes the accent. Text with right-to-left letters is
/// reordered when it is shaped, so parts placed by the width of the logical
/// text before them would land in the wrong place: such a segment is one
/// item, in one colour.
fn segment_groups(text: &str, accent: Rgba) -> [Vec<Entry>; 2] {
    if has_rtl(text) {
        let item = Item::Text(text.to_string(), Font::Mono, BAR_TEXT);
        return [vec![entry(item, true, true)], Vec::new()];
    }
    let (mut texts, mut gauges) = (Vec::new(), Vec::new());
    for (n, part) in text.split(SEGMENT_SEP).map(str::trim).filter(|p| !p.is_empty()).enumerate() {
        match gauge(part) {
            Some(g) => gauges.push(entry(g, true, true)),
            None => {
                let color = if n == 0 { accent } else { BAR_TEXT };
                texts.push(entry(Item::Text(part.to_string(), Font::Mono, color), true, n == 0));
            }
        }
    }
    [texts, gauges]
}

/// Makes `items` fit in `room` by cutting the texts `flexible` allows with
/// an ellipsis, the widest first. While that would leave one narrower than
/// `min`, the last item goes instead, if `droppable` allows; false if it
/// does not, with `items` as far as it got.
fn squeeze(
    ui: &mut Ui,
    items: &mut Vec<Entry>,
    room: f32,
    min: f32,
    flexible: fn(&Entry) -> bool,
    droppable: fn(&Entry) -> bool,
) -> bool {
    let size = STATUS_SIZE * ui.s;
    let cap = loop {
        while items.last().is_some_and(|e| e.item == Item::Rule) {
            items.pop();
        }
        if items.is_empty() {
            return true;
        }
        let mut fixed = total_width(ui, items, false);
        let mut texts = Vec::new();
        for e in items.iter().filter(|e| flexible(e)) {
            if let Some(t) = e.item.text() {
                let w = ui.width(t, e.item.font(), size);
                fixed -= w;
                texts.push(w);
            }
        }
        let cap = shrink_cap(&texts, room - fixed);
        let fits = if texts.is_empty() { fixed <= room + 0.5 } else { room - fixed >= 0.0 };
        if fits && (cap >= min || cap.is_infinite()) {
            break cap;
        }
        if !items.last().is_some_and(droppable) {
            return false;
        }
        items.pop();
    };
    for e in items.iter_mut().filter(|e| flexible(e)) {
        let font = e.item.font();
        if let Some(t) = e.item.text()
            && ui.width(t, font, size) > cap
        {
            let cut = ellipsize(ui, t, font, size, cap);
            e.item.set_text(cut);
        }
    }
    true
}

/// Status bar: a rounded bar floating over the bottom of the window. From
/// the left: the mark, facts about the focused pane (branch, foreground
/// program, last command, panes), then the segments programs set, their
/// percentages as gauges; readouts on the right. As room runs out the
/// gauges lose their bars, then long segment texts are cut and the last
/// dropped; when that is not enough the bar goes narrow: mark, branch and
/// each segment's name on the left, the percentages on the right.
fn status_bar(ui: &mut Ui, st: &UiState) {
    let s = ui.s;
    let margin = BAR_MARGIN * s;
    let bar = Rect::new(
        margin,
        st.height - (BAR_H + BAR_MARGIN) * s,
        (st.width - 2.0 * margin).max(0.0),
        BAR_H * s,
    );
    framed(&mut ui.under, bar, 10.0 * s, BAR_FILL, BAR_BORDER, ui.hair);
    let info = st.status;
    let cy = bar.y + bar.h / 2.0;

    // NyX's own words have the bar to themselves while they show.
    if let Some(says) = &info.says {
        let (x0, x1) = (bar.x + 14.0 * s, bar.x + bar.w - 16.0 * s);
        let mut items = vec![entry(Item::Logo, false, true), entry(Item::Text(says.clone(), Font::Mono, BAR_TEXT), true, true)];
        squeeze(ui, &mut items, x1 - x0, 0.0, |e| e.segment, |_| false);
        draw_left(ui, &items, x0, x1, cy, false);
        return;
    }

    let mut own = Vec::new();
    if let Some(b) = &info.branch {
        let text = if info.changed > 0 { format!("{b} ±{}", info.changed) } else { b.clone() };
        own.push(entry(Item::Branch(text), false, true));
    }
    if let Some(p) = &info.process {
        own.push(entry(Item::Agent(p.clone(), agent_color(p)), false, false));
    }
    if let Some((text, failed)) = &info.command {
        let color = if *failed { RED } else { BAR_MINT };
        own.push(entry(Item::Text(text.clone(), Font::Mono, color), false, false));
    }
    if info.pane_count > 1 {
        let text = format!("{} panes", info.pane_count);
        own.push(entry(Item::Text(text, Font::Mono, BAR_MUTED), false, false));
    }
    let mut groups = vec![vec![entry(Item::Logo, false, true)], own];
    for (i, text) in info.segments.iter().enumerate() {
        groups.extend(segment_groups(text, SEGMENT_ACCENTS[i % SEGMENT_ACCENTS.len()]));
    }

    let mut readouts = Vec::new();
    if let Some((fill, blur)) = info.glass {
        for text in [format!("fill {:.0}%", fill * 100.0), format!("blur {blur:.0}px")] {
            readouts.push(entry(Item::Text(text, Font::Mono, BAR_MUTED), false, false));
        }
    }
    if info.cols > 0 && info.lines > 0 {
        let text = format!("{}×{}", info.cols, info.lines);
        readouts.push(entry(Item::Text(text, Font::Mono, BAR_MUTED), false, false));
    }
    let text = format!("{:.2} ms", info.frame_ms);
    readouts.push(entry(Item::Text(text, Font::Mono, BAR_MINT), false, false));

    // Inside the bar: the mark's own inset on the left, the last readout's
    // on the right, and at least a gap between the two sides.
    let (x0, x1) = (bar.x + 14.0 * s, bar.x + bar.w - 16.0 * s);
    let room = x1 - x0 - STATUS_GAP * s;
    let right_w = total_width(ui, &readouts, false);
    let (mut left, mut right, mut bars) = (join(groups.clone()), readouts, true);
    let min = MIN_SEGMENT * s;
    let is_gauge = |e: &Entry| matches!(e.item, Item::Gauge { .. });
    if total_width(ui, &left, true) + right_w > room {
        bars = false;
        // A percentage is not given up for the room it takes here: the
        // narrow bar keeps it.
        let cut: fn(&Entry) -> bool = |e| e.segment;
        let dropped: fn(&Entry) -> bool = |e| e.segment && !matches!(e.item, Item::Gauge { .. });
        if !squeeze(ui, &mut left, room - right_w, min, cut, dropped) {
            // Narrow: what must stay on the left, the percentages on the right.
            let kept = |g: Vec<Entry>| g.into_iter().filter(|e| e.narrow).collect::<Vec<_>>();
            let (gauges, rest): (Vec<Vec<Entry>>, Vec<Vec<Entry>>) =
                groups.into_iter().map(kept).partition(|g| g.iter().any(is_gauge));
            left = join(rest);
            right = gauges.into_iter().flatten().collect();
            // The right side gives way first, from its left end, then the left.
            while !right.is_empty()
                && total_width(ui, &right, false) + total_width(ui, &left[..1], false) > room
            {
                right.remove(0);
            }
            let left_room = room - total_width(ui, &right, false);
            squeeze(ui, &mut left, left_room, min, |_| true, |_| true);
        }
    }

    let mut x = x1 - total_width(ui, &right, bars);
    if x >= x0 {
        for i in 0..right.len() {
            x += gap_before(&right, i, s);
            x += draw_item(ui, &right[i].item, x, cy, bars, x1);
        }
    }
    let limit = x1 - total_width(ui, &right, bars) - STATUS_GAP * s;
    draw_left(ui, &left, x0, limit, cy, bars);
}

/// Draws `items` from `x` on, those that fit before `limit`.
fn draw_left(ui: &mut Ui, items: &[Entry], mut x: f32, limit: f32, cy: f32, bars: bool) {
    for i in 0..items.len() {
        x += gap_before(items, i, ui.s);
        let w = items[i].item.width(ui, bars);
        if x + w > limit + 0.5 {
            break;
        }
        x += draw_item(ui, &items[i].item, x, cy, bars, limit);
    }
}

/// Draws `item` with its left edge at `x`, centred on `cy`; returns its width.
fn draw_item(ui: &mut Ui, item: &Item, x: f32, cy: f32, bars: bool, limit: f32) -> f32 {
    let (s, size) = (ui.s, STATUS_SIZE * ui.s);
    let w = item.width(ui, bars);
    let max = Some(limit - x);
    match item {
        Item::Logo => {
            // Pressed into the bar: dark letters, a dark edge above and a
            // lit one below.
            let style = |color| (Font::UiBold, LOGO_SIZE * s, color);
            label(&mut ui.under, x, cy - ui.hair, LOGO, style(rgb(0x000000, 0.6)), max);
            label(&mut ui.under, x, cy + ui.hair, LOGO, style(white(0.18)), max);
            label(&mut ui.under, x, cy, LOGO, style(rgb(0x15171D, 1.0)), max);
        }
        Item::Rule => {
            let h = 16.0 * s;
            quad(&mut ui.under, Rect::new(x, cy - h / 2.0, ui.hair, h), 0.0, BAR_RULE);
        }
        Item::Branch(text) => {
            let h = 26.0 * s;
            quad(&mut ui.under, Rect::new(x, cy - h / 2.0, w, h), 7.0 * s, BAR_MINT);
            let ix = x + BRANCH_PAD * s;
            branch_icon(&mut ui.under, ix, cy - BRANCH_ICON * s / 2.0, s, BAR_INK);
            let tx = ix + (BRANCH_ICON + BRANCH_ICON_GAP) * s;
            label(&mut ui.under, tx, cy, text.as_str(), (Font::MonoBold, size, BAR_INK), max);
        }
        Item::Agent(text, color) => {
            let d = DOT * s;
            quad(&mut ui.under, Rect::new(x, cy - d / 2.0, d, d), d / 2.0, *color);
            let tx = x + (DOT + DOT_GAP) * s;
            label(&mut ui.under, tx, cy, text.as_str(), (Font::Mono, size, *color), max);
        }
        Item::Text(text, font, color) => {
            label(&mut ui.under, x, cy, text.as_str(), (*font, size, *color), max);
        }
        Item::Gauge { name, value, pct } => {
            let color = if *pct >= GAUGE_HOT { ORANGE } else { BAR_MINT };
            let mut gx = x;
            if !name.is_empty() {
                label(&mut ui.under, gx, cy, name.as_str(), (Font::Mono, size, BAR_MUTED), max);
                gx += ui.width(name, Font::Mono, size) + GAUGE_GAP * s;
            }
            if bars {
                let (gw, gh) = (GAUGE_W * s, 6.0 * s);
                let track = Rect::new(gx, cy - gh / 2.0, gw, gh);
                quad(&mut ui.under, track, gh / 2.0, BAR_TRACK);
                // Never so short that the rounded ends eat it.
                let filled = (gw * pct.clamp(0.0, 100.0) / 100.0).max(3.0 * s).min(gw);
                quad(&mut ui.under, Rect { w: filled, ..track }, gh / 2.0, color);
                gx += gw + GAUGE_GAP * s;
            }
            label(&mut ui.under, gx, cy, value.as_str(), (Font::Mono, size, color), max);
        }
    }
    w
}

/// The git branch pictogram, 14 design pixels square with its top-left
/// corner at (`x`, `y`): a trunk between two commits, and a third commit
/// joined to it from the side.
fn branch_icon(out: &mut Vec<Prim>, x: f32, y: f32, s: f32, c: Rgba) {
    // Drawn on a 24 unit grid, like the design's.
    let u = BRANCH_ICON * s / 24.0;
    let (line, d) = (2.4 * u, 7.4 * u);
    let at = |cx: f32, cy: f32, w: f32, h: f32| Rect::new(x + cx * u - w / 2.0, y + cy * u - h / 2.0, w, h);
    for (cx, cy) in [(6.0, 5.0), (6.0, 19.0), (18.0, 8.0)] {
        framed(out, at(cx, cy, d, d), d / 2.0, NONE, c, line);
    }
    quad(out, at(6.0, 12.0, line, 9.0 * u), 0.0, c);
    quad(out, at(18.0, 12.75, line, 4.5 * u), 0.0, c);
    quad(out, at(12.0, 15.0, 12.0 * u + line, line), line / 2.0, c);
}

/// Colour of the foreground program's dot and name: a coding agent wears
/// its own (orange for claude, teal for codex), other programs blue.
fn agent_color(process: &str) -> Rgba {
    match process {
        "claude" => rgb(0xF2A184, 1.0),
        "codex" => rgb(0x4FD1B0, 1.0),
        _ => BLUE,
    }
}

/// Whether `text` has right-to-left letters (Hebrew, Arabic, Syriac, Thaana,
/// N'Ko and the like) or explicit right-to-left marks.
fn has_rtl(text: &str) -> bool {
    !text.is_ascii()
        && text.chars().any(|c| {
            matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF
                | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF | 0x200F | 0x202B | 0x202E | 0x2067)
        })
}

/// Separator between the parts of a program's status segment.
const SEGMENT_SEP: &str = " · ";
/// Colour of the name of the first, second, ... program segment.
const SEGMENT_ACCENTS: [Rgba; 4] = [rgb(0xF0C674, 1.0), BLUE, VIOLET, BAR_MINT];

/// The number before a `%` in `part`, as in "ctx 51%" or "5h 6.5%".
fn percent(part: &str) -> Option<f32> {
    let head = &part[..part.find('%')?];
    let start = head
        .rfind(|c: char| !c.is_ascii_digit() && c != '.')
        .map_or(0, |i| i + head[i..].chars().next().map_or(1, char::len_utf8));
    head[start..].parse().ok()
}

/// Whether two rects share pixels.
fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// Dividers, dimming, preview chips and web panes; a chip `clear` refuses
/// is left out. A web pane is not dimmed: its page cannot be.
fn pane_chrome(ui: &mut Ui, st: &UiState, clear: &dyn Fn(Rect) -> bool) {
    for (i, p) in st.panes.iter().enumerate() {
        if let Some(web) = &p.web {
            webpane::draw(ui, p.rect, (web.focused, web.keys), i, &web.view, &web.extras);
        }
        if let Some(on) = p.chip
            && clear(crate::previewing::chip_rect(p.rect, ui.s, CHIP_W))
        {
            preview_chip(ui, p.rect, on, i);
        }
    }
    if st.panes.len() < 2 {
        return;
    }
    let c = pane_area(st, ui.s);
    let (right, bottom, line) = (c.x + c.w - 0.5, c.y + c.h - 0.5, white(0.10));
    for p in st.panes {
        let r = p.rect;
        if !p.focused && p.web.is_none() {
            // "Dim inactive panes": 8% darker fill under the text.
            quad(&mut ui.under, r, 0.0, rgb(0x04060C, 0.08));
        }
        if r.x + r.w < right {
            quad(&mut ui.under, Rect::new(r.x + r.w - ui.hair, r.y, ui.hair, r.h), 0.0, line);
        }
        if r.y + r.h < bottom {
            quad(&mut ui.under, Rect::new(r.x, r.y + r.h - ui.hair, r.w, ui.hair), 0.0, line);
        }
    }
}

/// Width of the preview chip's text area, in CSS px: room for "Preview"
/// and "Source" alike.
pub const CHIP_W: f32 = 66.0;

/// The chip at the top right of a pane (outer rect `pane`) whose file can
/// be previewed: "Source" while the preview shows (`on`), else "Preview".
fn preview_chip(ui: &mut Ui, pane: Rect, on: bool, i: usize) {
    let s = ui.s;
    let r = crate::previewing::chip_rect(pane, s, CHIP_W);
    if r.w < 30.0 * s {
        return;
    }
    let hov = ui.hover == Hit::PreviewChip(i);
    let (fill, border, color) = match (on, hov) {
        (true, false) => (mint(0.16), mint(0.45), MINT),
        (true, true) => (mint(0.24), mint(0.6), MINT),
        (false, false) => (rgb(0x121726, 0.82), white(0.14), CHIP),
        (false, true) => (rgb(0x1A2033, 0.9), white(0.22), BRIGHT),
    };
    framed(&mut ui.over, r, r.h / 2.0, fill, border, ui.hair);
    let text = if on { "Source" } else { "Preview" };
    let size = 11.0 * s;
    let tw = ui.width(text, Font::UiMedium, size);
    label(&mut ui.over, r.x + (r.w - tw) / 2.0, r.y + r.h / 2.0, text, (Font::UiMedium, size, color), Some(r.w));
    ui.hits.push((r, Hit::PreviewChip(i)));
}

/// `n` with thousands separators: 40,312.
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `text` from (`x`, `y`), with the bytes at `hits` (sorted) drawn in `hi`, cut at
/// `max` wide. A label has one colour, so each run is a label of its own.
fn highlighted(ui: &mut Ui, (x, y): (f32, f32), text: &str, hits: &[usize], style: Style, hi: Rgba, max: f32) {
    let (font, size, color) = style;
    if hits.is_empty() {
        label(&mut ui.over, x, y, text, style, Some(max));
        return;
    }
    let end = x + max.max(0.0);
    let mut cx = x;
    let mut start = 0;
    let mut on = hits.first() == Some(&0);
    let cut = |ui: &mut Ui, cx: &mut f32, run: &str, on: bool| {
        if run.is_empty() || *cx >= end {
            return;
        }
        let w = ui.width(run, font, size);
        label(&mut ui.over, *cx, y, run, (font, size, if on { hi } else { color }), Some(end - *cx));
        *cx += w;
    };
    for (i, _) in text.char_indices().skip(1) {
        let hit = hits.binary_search(&i).is_ok();
        if hit != on {
            cut(ui, &mut cx, &text[start..i], on);
            start = i;
            on = hit;
        }
    }
    cut(ui, &mut cx, &text[start..], on);
}

/// The frame of a palette over the panes (the finder, the history): where
/// its parts went.
struct Palette {
    panel: Rect,
    /// The right edge of its content.
    right: f32,
    /// The middle of the search row, and where the query starts.
    cy: f32,
    qx: f32,
    /// The esc chip at the right of the search row.
    esc: Rect,
    /// The rule under the search row.
    sep: f32,
    /// Rows the panel has room for (at least one, for a note).
    rows: usize,
}

/// Draws a palette with `shown` rows (fewer than `finder_rows`): the shade
/// over the panes, the panel (`hit`), the magnifier, the esc chip and the
/// rule under the search row.
fn palette(ui: &mut Ui, st: &UiState, shown: usize, hit: Hit) -> Palette {
    let (s, hair) = (ui.s, ui.hair);
    let c = content_rect(st.width, st.height, s);
    quad(&mut ui.over, c, 0.0, rgb(0x04060C, 0.46));
    let fixed = finder_chrome(s, hair);
    let rows = shown.max(1);
    let w = (FINDER_W * s).min(st.width - 32.0 * s).max(0.0);
    let panel = Rect::new((st.width - w) / 2.0, c.y + 56.0 * s, w, fixed + rows as f32 * ROW_H * s);
    framed(&mut ui.over, panel, 14.0 * s, rgb(0x121726, 0.86), white(0.16), hair);
    ui.hits.push((panel, hit));
    let right = panel.x + panel.w - 18.0 * s;

    // Search row: magnifier, query with caret, esc chip.
    let cy = panel.y + hair + 29.0 * s;
    let (mx, my) = (panel.x + 18.0 * s, cy - 8.5 * s);
    magnifier(&mut ui.over, mx, my, s);
    let esc_size = 11.0 * s;
    let esc_w = ui.width("esc", Font::UiMedium, esc_size) + 16.0 * s;
    let esc = Rect::new(right - esc_w, cy - 10.5 * s, esc_w, 21.0 * s);
    quad(&mut ui.over, esc, 6.0 * s, white(0.08));
    label(&mut ui.over, esc.x + 8.0 * s, cy, "esc", (Font::UiMedium, esc_size, MUTED), None);
    let sep = panel.y + hair + 58.0 * s;
    quad(&mut ui.over, Rect::new(panel.x, sep, panel.w, hair), 0.0, white(0.09));
    Palette { panel, right, cy, qx: mx + 29.0 * s, esc, sep, rows }
}

/// The query of a palette, or `hint` while it is empty, with the caret,
/// ending at `end`.
fn palette_query(ui: &mut Ui, p: &Palette, end: f32, query: &str, hint: &str) {
    let s = ui.s;
    let (qx, cy) = (p.qx, p.cy);
    let qmax = (end - 12.0 * s - qx).max(0.0);
    let qsize = 15.0 * s;
    let mut caret = qx;
    if query.is_empty() {
        label(&mut ui.over, qx, cy, hint, (Font::Ui, qsize, MUTED), Some(qmax));
    } else {
        caret += ui.width(query, Font::Ui, qsize).min(qmax) + 1.0 * s;
        label(&mut ui.over, qx, cy, query, (Font::Ui, qsize, BRIGHT), Some(qmax));
    }
    quad(&mut ui.over, Rect::new(caret, cy - 9.0 * s, 1.5 * s, 18.0 * s), 0.0, MINT);
}

/// What an empty palette says, where its first row would be.
fn palette_note(ui: &mut Ui, p: &Palette, text: &str) {
    let s = ui.s;
    let y = p.sep + ui.hair + 8.0 * s;
    let x = p.panel.x + 21.0 * s;
    label(&mut ui.over, x, y + ROW_H * s / 2.0, text, (Font::Ui, 13.0 * s, MUTED), Some((p.right - x).max(0.0)));
}

/// The background of a palette's row, selected or under the mouse (`hit`).
fn palette_row(ui: &mut Ui, row: Rect, selected: bool, hit: Hit) {
    let s = ui.s;
    if selected {
        framed(&mut ui.over, row, 10.0 * s, mint(0.14), mint(0.34), ui.hair);
    } else if ui.hover == hit {
        quad(&mut ui.over, row, 10.0 * s, white(0.05));
    }
    ui.hits.push((row, hit));
}

/// The rule over a palette's footer; the left of the footer, its middle
/// and its text size.
fn palette_footer(ui: &mut Ui, p: &Palette) -> (f32, f32, f32) {
    let (s, hair) = (ui.s, ui.hair);
    let foot = p.sep + hair + (16.0 + p.rows as f32 * ROW_H) * s;
    quad(&mut ui.over, Rect::new(p.panel.x, foot, p.panel.w, hair), 0.0, white(0.09));
    (p.panel.x + 18.0 * s, foot + hair + 17.0 * s, 11.5 * s)
}

/// The count at the right of a palette's footer, from `x` to `right`; it
/// loses what follows `·`, then is cut, when it does not fit. Returns where
/// it starts.
fn palette_count(ui: &mut Ui, (x, right): (f32, f32), fcy: f32, fsize: f32, count: String) -> f32 {
    let mut count = count;
    if ui.width(&count, Font::Ui, fsize) > right - x
        && let Some((short, _)) = count.split_once(" · ")
    {
        count = short.to_string();
    }
    let cw = ui.width(&count, Font::Ui, fsize).min((right - x).max(0.0));
    let count_x = right - cw;
    label(&mut ui.over, count_x, fcy, count, (Font::Ui, fsize, MINT), Some(cw));
    count_x
}

/// The left of a palette's footer, up to the count at `count_x`: where it
/// looks (`place`), then `hint` when there is room.
fn palette_place(ui: &mut Ui, (x, count_x): (f32, f32), fcy: f32, fsize: f32, place: &str, hint: &str) {
    let s = ui.s;
    let hw = ui.width(hint, Font::Ui, fsize);
    let room = count_x - 16.0 * s - x;
    if room > 0.0 {
        label(&mut ui.over, x, fcy, place, (Font::UiMedium, fsize, DIM), Some(room));
        let hx = if place.is_empty() { x } else { x + ui.width(place, Font::UiMedium, fsize) + 14.0 * s };
        if hx + hw <= count_x - 16.0 * s {
            label(&mut ui.over, hx, fcy, hint, (Font::Ui, fsize, MUTED), None);
        }
    }
}

fn finder(ui: &mut Ui, st: &UiState, f: &FinderView) {
    let s = ui.s;
    // Rows shrink to fit short windows.
    let count = if f.text { f.lines.len() } else { f.items.len() };
    let shown = count.min(finder_rows(st.height, s));
    let p = palette(ui, st, shown, Hit::Finder);
    let (panel, right, cy, sep) = (p.panel, p.right, p.cy, p.sep);
    let end = finder_header(ui, f, cy, p.esc.x - 10.0 * s, p.qx + 120.0 * s);
    let hint = if f.text { "Search in files…" } else { "Open a file…" };
    palette_query(ui, &p, end, &f.query, hint);

    // Rows.
    let mut y = sep + ui.hair + 8.0 * s;
    let row_w = (panel.w - 16.0 * s).max(0.0);
    if shown == 0 {
        let empty = if f.text {
            if f.error.is_some() {
                "The query is not a valid regular expression"
            } else if f.query.chars().count() < 2 {
                "Type two characters or more to search the files"
            } else if f.searching {
                "Searching…"
            } else {
                "No matches"
            }
        } else if f.total > 0 {
            "No matching files"
        } else if f.scanning {
            "Looking for files…"
        } else {
            "No files here"
        };
        palette_note(ui, &p, empty);
    }
    if f.text {
        for (k, line) in f.lines.iter().take(shown).enumerate() {
            let row = Rect::new(panel.x + 8.0 * s, y + k as f32 * ROW_H * s, row_w, ROW_H * s);
            finder_line(ui, row, f.first + k, f.selected, line);
        }
    }
    for (k, item) in f.items.iter().take(if f.text { 0 } else { shown }).enumerate() {
        let i = f.first + k;
        let row = Rect::new(panel.x + 8.0 * s, y, row_w, ROW_H * s);
        y += ROW_H * s;
        let sel = i == f.selected;
        palette_row(ui, row, sel, Hit::FinderItem(i));
        let rcy = row.y + row.h / 2.0;
        let badge = Rect::new(row.x + 11.0 * s, rcy - 14.0 * s, 30.0 * s, 28.0 * s);
        let (bfill, bcolor) = if sel { (mint(0.22), MINT) } else { (white(0.08), STATUS) };
        quad(&mut ui.over, badge, 8.0 * s, bfill);
        let bsize = if item.badge.chars().count() > 3 { 8.5 } else { 10.0 } * s;
        let bw = ui.width(&item.badge, Font::MonoBold, bsize);
        let bx = badge.x + (badge.w - bw) / 2.0;
        label(&mut ui.over, bx, rcy, item.badge.as_str(), (Font::MonoBold, bsize, bcolor), Some(badge.w));

        let tx = badge.x + badge.w + 12.0 * s;
        let mut max = row.x + row.w - 13.0 * s - tx;
        if item.recent {
            let rsize = 10.5 * s;
            let rw = ui.width("recent", Font::Ui, rsize);
            let rx = row.x + row.w - 13.0 * s - rw;
            label(&mut ui.over, rx, rcy, "recent", (Font::Ui, rsize, if sel { mint(0.85) } else { MUTED }), None);
            max = (rx - 10.0 * s - tx).max(0.0);
        }
        let tcolor = if sel { BRIGHT } else { ROW_TITLE };
        let name = (Font::UiMedium, 13.5 * s, tcolor);
        highlighted(ui, (tx, row.y + 15.5 * s), &item.name, &item.name_hits, name, MINT, max);
        let dir = if item.dir.is_empty() { "." } else { item.dir.as_str() };
        let sub = (Font::Ui, 11.5 * s, MUTED);
        highlighted(ui, (tx, row.y + 31.5 * s), dir, &item.dir_hits, sub, mint(0.85), max);
    }

    // Footer: the root on the left, the count on the right.
    let (x, fcy, fsize) = palette_footer(ui, &p);
    if let Some(err) = f.error.as_deref().filter(|_| f.text) {
        label(&mut ui.over, x, fcy, err, (Font::Ui, fsize, RED), Some((right - x).max(0.0)));
        return;
    }
    let count = if f.text {
        finder_text_count(f)
    } else {
        let mut count = format!("{} / {}", thousands(f.matched), thousands(f.total));
        if f.scanning {
            count.push_str(" · scanning…");
        } else if f.capped {
            count.push_str(&format!(" · stopped at {}", thousands(f.total)));
        }
        count
    };
    let count_x = palette_count(ui, (x, right), fcy, fsize, count);
    let hint = if f.text { "↩ opens at the line" } else { "↩ opens in a new tab" };
    palette_place(ui, (x, count_x), fcy, fsize, &f.root, hint);
}

/// The history palette: the commands newest first, each on one line with
/// how long ago it ran at the right.
fn history(ui: &mut Ui, st: &UiState, h: &HistoryView) {
    let s = ui.s;
    let shown = h.items.len().min(finder_rows(st.height, s));
    let p = palette(ui, st, shown, Hit::History);
    palette_query(ui, &p, p.esc.x - 10.0 * s, &h.query, "Search the command history…");

    let y = p.sep + ui.hair + 8.0 * s;
    let row_w = (p.panel.w - 16.0 * s).max(0.0);
    if shown == 0 {
        let empty = match &h.note {
            Some(note) => note.as_str(),
            None if h.loading => "Reading the history…",
            None if h.total > 0 => "No matching commands",
            None => "The history is empty",
        };
        palette_note(ui, &p, empty);
    }
    for (k, item) in h.items.iter().take(shown).enumerate() {
        let i = h.first + k;
        let row = Rect::new(p.panel.x + 8.0 * s, y + k as f32 * ROW_H * s, row_w, ROW_H * s);
        let sel = i == h.selected;
        palette_row(ui, row, sel, Hit::HistoryItem(i));
        let rcy = row.y + row.h / 2.0;
        let tx = row.x + 14.0 * s;
        let end = row.x + row.w - 13.0 * s;
        let mut max = (end - tx).max(0.0);
        if !item.age.is_empty() {
            let asize = 11.5 * s;
            let aw = ui.width(&item.age, Font::Ui, asize);
            let ax = end - aw;
            if ax - 12.0 * s > tx {
                let color = if sel { mint(0.85) } else { MUTED };
                label(&mut ui.over, ax, rcy, item.age.as_str(), (Font::Ui, asize, color), Some(aw));
                max = ax - 12.0 * s - tx;
            }
        }
        let size = 13.0 * s;
        let text = ellipsize(ui, &item.command, Font::Mono, size, max);
        // Marks past the cut go with it.
        let kept = if text == item.command { text.len() } else { text.len() - "…".len() };
        let hits: Vec<usize> = item.hits.iter().copied().filter(|&b| b < kept).collect();
        let color = if sel { BRIGHT } else { ROW_TITLE };
        highlighted(ui, (tx, rcy), &text, &hits, (Font::Mono, size, color), MINT, max);
    }

    // Footer: the file on the left, the count on the right.
    let (x, fcy, fsize) = palette_footer(ui, &p);
    let count = history_count(h);
    let count_x = palette_count(ui, (x, p.right), fcy, fsize, count);
    palette_place(ui, (x, count_x), fcy, fsize, &h.source, "↩ puts it at the prompt");
}

/// The count of the history palette: "1,234 commands", "12 of 1,234", or
/// "reading…" before the file is in.
fn history_count(h: &HistoryView) -> String {
    let n = |k: usize| format!("{} {}", thousands(k), if k == 1 { "command" } else { "commands" });
    if h.loading {
        "reading…".into()
    } else if h.query.trim().is_empty() {
        n(h.total)
    } else {
        format!("{} of {}", thousands(h.matched), n(h.total))
    }
}

/// The count of the search in files: "1,204 matches in 31 files", "5,000+
/// …" at the limit, "· searching…" while it runs; empty for a short query.
fn finder_text_count(f: &FinderView) -> String {
    if f.query.chars().count() < 2 {
        return String::new();
    }
    let plus = if f.found_capped { "+" } else { "" };
    let mut count = format!(
        "{}{plus} {} in {} {}",
        thousands(f.found),
        if f.found == 1 { "match" } else { "matches" },
        thousands(f.files),
        if f.files == 1 { "file" } else { "files" }
    );
    if f.searching {
        count.push_str(" · searching…");
    } else if f.capped {
        count.push_str(&format!(" · in the first {} files", thousands(f.total)));
    }
    count
}

/// The right of the finder's search row, ending at `end`: the toggles of
/// text mode, then the Files and Text tabs. Returns where they start; they
/// are left out when that would be left of `min`.
fn finder_header(ui: &mut Ui, f: &FinderView, cy: f32, end: f32, min: f32) -> f32 {
    let s = ui.s;
    let size = 11.5 * s;
    let h = 22.0 * s;
    let pad = 9.0 * s;
    let tabs = [("Files", false), ("Text", true)];
    let tab_w: Vec<f32> = tabs.iter().map(|(t, _)| ui.width(t, Font::UiMedium, size) + 2.0 * pad).collect();
    let opts = [("Aa", "⌥C"), ("ab", "⌥W"), (".*", "⌥R")];
    let opt_w = 26.0 * s;
    let mut need = tab_w.iter().sum::<f32>() + 4.0 * s;
    if f.text {
        need += 3.0 * (opt_w + 4.0 * s) + 8.0 * s;
    }
    let start = end - need;
    if start < min {
        return end + 10.0 * s;
    }
    let mut x = start;
    if f.text {
        for (k, (t, _)) in opts.iter().enumerate() {
            let r = Rect::new(x, cy - h / 2.0, opt_w, h);
            let on = f.options[k];
            let hover = ui.hover == Hit::FinderOption(k as u8);
            match (on, hover) {
                (true, _) => framed(&mut ui.over, r, 6.0 * s, mint(0.18), mint(0.5), ui.hair),
                (false, true) => quad(&mut ui.over, r, 6.0 * s, white(0.08)),
                (false, false) => {}
            }
            let tw = ui.width(t, Font::MonoBold, size);
            let color = if on { MINT } else { DIM };
            label(&mut ui.over, r.x + (r.w - tw) / 2.0, cy, *t, (Font::MonoBold, size, color), None);
            ui.hits.push((r, Hit::FinderOption(k as u8)));
            x += opt_w + 4.0 * s;
        }
        x += 8.0 * s;
    }
    // The two tabs in one rounded track.
    let track = Rect::new(x, cy - h / 2.0 - 2.0 * s, tab_w.iter().sum::<f32>() + 4.0 * s, h + 4.0 * s);
    quad(&mut ui.over, track, 8.0 * s, white(0.06));
    let mut tx = x + 2.0 * s;
    for ((t, text), w) in tabs.iter().zip(&tab_w) {
        let r = Rect::new(tx, cy - h / 2.0, *w, h);
        let on = f.text == *text;
        if on {
            quad(&mut ui.over, r, 6.0 * s, white(0.14));
        } else if ui.hover == Hit::FinderMode(*text) {
            quad(&mut ui.over, r, 6.0 * s, white(0.07));
        }
        let color = if on { BRIGHT } else { MUTED };
        label(&mut ui.over, r.x + pad, cy, *t, (Font::UiMedium, size, color), None);
        ui.hits.push((r, Hit::FinderMode(*text)));
        tx += w;
    }
    start
}

/// Row `i` of the search in files: the line number in the badge, the line
/// with its matches lit, the file under it.
fn finder_line(ui: &mut Ui, row: Rect, i: usize, selected: usize, line: &FinderLine) {
    let s = ui.s;
    let sel = i == selected;
    palette_row(ui, row, sel, Hit::FinderItem(i));
    let rcy = row.y + row.h / 2.0;
    let number = line.line.to_string();
    let bsize = 10.0 * s;
    let bw = ui.width(&number, Font::MonoBold, bsize);
    let badge_w = (bw + 12.0 * s).max(30.0 * s);
    let badge = Rect::new(row.x + 11.0 * s, rcy - 14.0 * s, badge_w, 28.0 * s);
    let (bfill, bcolor) = if sel { (mint(0.22), MINT) } else { (white(0.08), STATUS) };
    quad(&mut ui.over, badge, 8.0 * s, bfill);
    label(&mut ui.over, badge.x + (badge.w - bw) / 2.0, rcy, number, (Font::MonoBold, bsize, bcolor), Some(badge.w));
    let tx = badge.x + badge.w + 12.0 * s;
    let max = (row.x + row.w - 13.0 * s - tx).max(0.0);
    let tcolor = if sel { BRIGHT } else { ROW_TITLE };
    highlighted(ui, (tx, row.y + 15.5 * s), &line.text, &line.hits, (Font::Mono, 12.5 * s, tcolor), MINT, max);
    label(&mut ui.over, tx, row.y + 31.5 * s, line.path.as_str(), (Font::Ui, 11.5 * s, MUTED), Some(max));
}

/// The design's 17px magnifier, its top-left corner at (`x`, `y`).
fn magnifier(out: &mut Vec<Prim>, x: f32, y: f32, s: f32) {
    framed(out, Rect::new(x + 1.9 * s, y + 1.9 * s, 12.2 * s, 12.2 * s), 6.1 * s, NONE, MUTED, 1.5 * s);
    for t in [12.4, 13.5, 14.6, 15.4] {
        let d = Rect::new(x + (t - 0.8) * s, y + (t - 0.8) * s, 1.6 * s, 1.6 * s);
        quad(out, d, 0.8 * s, MUTED);
    }
}

/// Where the search field sits over a pane whose outer rect is `pane`, at
/// scale `s`.
pub fn find_field_rect(pane: Rect, s: f32) -> Rect {
    let w = (FIND_W * s).min(pane.w - 20.0 * s).max(0.0);
    Rect::new(pane.x + pane.w - 10.0 * s - w, pane.y + 10.0 * s, w, FIND_H * s)
}

/// The search field at the top right of the searched pane: magnifier, the
/// query with its caret, and the match count.
fn find_field(ui: &mut Ui, f: &FindView) {
    let (s, hair) = (ui.s, ui.hair);
    let panel = find_field_rect(f.pane, s);
    framed(&mut ui.over, panel, 10.0 * s, rgb(0x121726, 0.88), white(0.16), hair);
    ui.hits.push((panel, Hit::Find));
    let cy = panel.y + panel.h / 2.0;
    magnifier(&mut ui.over, panel.x + 12.0 * s, cy - 8.5 * s, s);
    let mut end = panel.x + panel.w - 12.0 * s;
    if !f.count.is_empty() {
        let size = 11.5 * s;
        let cw = ui.width(&f.count, Font::UiMedium, size);
        let found = f.count.starts_with(|c: char| c.is_ascii_digit());
        let x = (end - cw).max(panel.x + 38.0 * s);
        label(&mut ui.over, x, cy, f.count.as_str(), (Font::UiMedium, size, if found { MINT } else { RED }), Some(end - x));
        end = x - 10.0 * s;
    }
    let qx = panel.x + 38.0 * s;
    let qmax = (end - qx).max(0.0);
    let qsize = 13.5 * s;
    let mut caret = qx;
    if f.query.is_empty() {
        label(&mut ui.over, qx, cy, "Find in scrollback", (Font::Ui, qsize, MUTED), Some(qmax));
    } else {
        caret += ui.width(&f.query, Font::Ui, qsize).min(qmax) + 1.0 * s;
        label(&mut ui.over, qx, cy, f.query.as_str(), (Font::Ui, qsize, BRIGHT), Some(qmax));
    }
    quad(&mut ui.over, Rect::new(caret, cy - 8.0 * s, 1.5 * s, 16.0 * s), 0.0, MINT);
}

/// Glass popover under the glass button; returns the fill and blur tracks.
fn glass(ui: &mut Ui, st: &UiState, g: &GlassView) -> (Rect, Rect) {
    let s = ui.s;
    let w = (GLASS_W * s).min(st.width - 16.0 * s).max(0.0);
    let x = (st.width - 14.0 * s - w).max(0.0);
    let panel = Rect::new(x, TITLE_H * s + 6.0 * s, w, GLASS_H * s);
    framed(&mut ui.over, panel, 14.0 * s, rgb(0x121726, 0.88), white(0.16), ui.hair);
    ui.hits.push((panel, Hit::Glass));

    let (ix, iw) = (x + 18.0 * s, (w - 36.0 * s).max(0.0));
    let mut y = panel.y + ui.hair + 16.0 * s;
    let hsize = 12.0 * s;
    let hw = ui.width("GLASS", Font::UiMedium, hsize);
    label(&mut ui.over, ix, y + 7.5 * s, "GLASS", (Font::UiMedium, hsize, BRIGHT), None);
    let sub = (Font::Ui, 11.5 * s, MUTED);
    label(&mut ui.over, ix + hw + 8.0 * s, y + 7.5 * s, format!("{} · live", keys(Action::ToggleGlass)), sub, Some(iw - hw - 8.0 * s));
    y += 29.0 * s;

    let fill_t = (g.fill - FILL_MIN) / (1.0 - FILL_MIN);
    let fill_value = format!("{:.0}%", g.fill * 100.0);
    let fill = slider(ui, ix, iw, y, ("Fill", fill_value), fill_t, Hit::FillSlider);
    y += 47.0 * s;
    let blur_value = format!("{:.0}px", g.blur);
    let blur = slider(ui, ix, iw, y, ("Blur", blur_value), g.blur / BLUR_MAX, Hit::BlurSlider);
    y += 49.0 * s + 8.6 * s;
    let lh = 17.25 * s;
    let lines = ["Changes apply to every window right away,", "and are kept in ~/.config/nyx/config.toml."];
    for (k, line) in lines.into_iter().enumerate() {
        label(&mut ui.over, ix, y + k as f32 * lh, line, sub, Some(iw));
    }
    (fill, blur)
}

/// Label row plus a 20px slider; returns the track rect.
fn slider(ui: &mut Ui, ix: f32, iw: f32, y: f32, text: (&str, String), t: f32, hit: Hit) -> Rect {
    let s = ui.s;
    let (name, value) = text;
    let cy = y + 7.5 * s;
    label(&mut ui.over, ix, cy, name, (Font::UiMedium, 12.0 * s, LABEL), None);
    let vsize = 12.0 * s;
    let vw = ui.width(&value, Font::Mono, vsize);
    label(&mut ui.over, ix + iw - vw, cy, value, (Font::Mono, vsize, MINT), None);

    let track = Rect::new(ix, y + 17.0 * s, iw, 20.0 * s);
    let tcy = track.y + track.h / 2.0;
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    let knob_x = ix + t * iw;
    quad(&mut ui.over, Rect::new(ix, tcy - 2.0 * s, iw, 4.0 * s), 2.0 * s, white(0.14));
    quad(&mut ui.over, Rect::new(ix, tcy - 2.0 * s, knob_x - ix, 4.0 * s), 2.0 * s, MINT);
    let r = if ui.hover == hit { 8.0 * s } else { 7.0 * s };
    quad(&mut ui.over, Rect::new(knob_x - r, tcy - r, 2.0 * r, 2.0 * r), r, MINT);
    ui.hits.push((track, hit));
    track
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_get_their_own_colour() {
        assert_ne!(agent_color("claude"), agent_color("codex"));
        assert_ne!(agent_color("claude"), agent_color("vim"));
        assert_eq!(agent_color("vim"), agent_color("cargo"));
    }

    use crate::scene::FakeMeasure as Fake;

    /// `Fake`, counting the characters it is given.
    struct Counting(usize);

    impl Measure for Counting {
        fn text_width(&mut self, text: &str, font: Font, size: f32) -> f32 {
            self.0 += text.len();
            Fake.text_width(text, font, size)
        }
    }

    #[test]
    fn a_field_measures_little_of_a_long_text() {
        // What is shown of `text` in a field 100 wide, where characters are
        // 6 wide, and how much was measured for it.
        let shown = |text: &str, caret: usize| {
            let mut m = Counting(0);
            let mut ui = Ui { s: 1.0, hair: 1.0, hover: Hit::None, m: &mut m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
            let edit = TabEdit { text: text.into(), caret, selected: true, preedit: None };
            tab_field(&mut ui, &edit, Rect::new(0.0, 0.0, 100.0, 28.0), 10.0);
            let caret = ui.caret.unwrap();
            let label = ui.under.iter().find_map(|p| if let Prim::Label(l) = p { Some(l.text.to_string()) } else { None }).unwrap();
            (label, caret.x, m.0)
        };
        assert_eq!((shown("abc", 3).0, shown("abc", 3).1), ("abc".into(), 5.0 + 18.0));
        // 88 of room: 14 characters before the caret.
        let long = format!("https://a.test/{}end", "é".repeat(50_000));
        let (text, x, measured) = shown(&long, long.len());
        assert_eq!((text, x), (format!("{}end", "é".repeat(11)), 5.0 + 84.0));
        assert!(measured < 40_000, "{measured}");
        let (text, x, measured) = shown(&long, 0);
        assert!(text.starts_with("https://a.test/") && text.chars().count() <= FIELD_CHARS && x == 5.0);
        assert!(measured < 40_000, "{measured}");
    }

    fn tabs(n: usize) -> Vec<TabInfo> {
        (0..n).map(|i| TabInfo { title: format!("tab {i} · zsh"), active: i == 0, ..Default::default() }).collect()
    }

    fn items(n: usize) -> Vec<FinderItem> {
        (0..n)
            .map(|i| FinderItem {
                name: format!("file{i}.rs"),
                name_hits: if i % 2 == 0 { vec![0, 1, 4] } else { Vec::new() },
                dir: if i % 3 == 0 { String::new() } else { "src/ui".into() },
                dir_hits: vec![0],
                badge: "RS".into(),
                recent: false,
            })
            .collect()
    }

    /// The finder showing `items` from result `first`.
    fn finder_view(query: &str, items: Vec<FinderItem>, first: usize, selected: usize) -> FinderView {
        let matched = first + items.len();
        FinderView {
            query: query.into(),
            root: "~/src/nyx".into(),
            items,
            first,
            selected,
            matched,
            total: 40_312,
            scanning: false,
            capped: false,
            text: false,
            options: [false; 3],
            lines: Vec::new(),
            found: 0,
            files: 0,
            searching: false,
            found_capped: false,
            error: None,
        }
    }

    /// The finder searching the files for `query`, showing `n` lines from
    /// result `first`.
    fn text_view(query: &str, n: usize, first: usize, selected: usize) -> FinderView {
        let lines = (0..n)
            .map(|i| FinderLine {
                path: format!("src/file{}.rs", first + i),
                line: 10 * (first + i) + 7,
                text: "let needle = find(needle);".into(),
                hits: (4..10).chain(18..24).collect(),
            })
            .collect();
        let mut f = finder_view(query, Vec::new(), first, selected);
        f.text = true;
        f.lines = lines;
        f.found = 1204;
        f.files = 31;
        f
    }

    fn state<'a>(w: f32, h: f32, tabs: &'a [TabInfo], status: &'a StatusInfo) -> UiState<'a> {
        UiState {
            width: w,
            height: h,
            scale: 2.0,
            window_focused: true,
            tabs,
            status,
            panes: &[],
            finder: None,
            history: None,
            glass: None,
            find: None,
            watermark: true,
            sidebar: None,
            git: None,
            hover: Hit::None,
            tab_scroll: 0,
            reveal_active: true,
            recent: Default::default(),
            web: Some(false),
            popup: None,
            tip: None,
        }
    }

    fn rect_of(l: &Layout, hit: Hit) -> Rect {
        l.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r).unwrap_or_else(|| panic!("{hit:?}"))
    }

    fn center(r: Rect) -> (f32, f32) {
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    #[test]
    fn content_sits_between_bars() {
        let r = content_rect(1600.0, 1000.0, 2.0);
        assert_eq!(r.y, 92.0);
        assert_eq!(r.y + r.h, 1000.0 - STATUS_H * 2.0);
        assert_eq!(r.w, 1600.0);
        assert_eq!(content_rect(10.0, 10.0, 2.0).h, 0.0);
    }

    /// The ⇧⌘H chip sits left of ⌘P, and goes before any tab is narrowed.
    #[test]
    fn history_chip_shows_while_the_tabs_fit() {
        let (t, status) = (tabs(3), StatusInfo::default());
        let l = build(&state(2000.0, 1200.0, &t, &status), &mut Fake);
        let (hist, finder) = (rect_of(&l, Hit::HistoryButton), rect_of(&l, Hit::FinderButton));
        assert!(hist.x + hist.w <= finder.x);
        let (x, y) = center(hist);
        assert_eq!(l.hit(x, y), Hit::HistoryButton);
        let wide: Vec<Rect> = (0..3).map(|i| rect_of(&l, Hit::Tab(i))).collect();
        // Narrower windows: the chip is there only while the tabs are whole.
        for w in (400..2000).step_by(20) {
            let l = build(&state(w as f32, 1200.0, &t, &status), &mut Fake);
            if l.hits.iter().any(|(_, h)| *h == Hit::HistoryButton) {
                for (i, r) in wide.iter().enumerate() {
                    assert_eq!(rect_of(&l, Hit::Tab(i)).w, r.w, "width {w}");
                }
            } else {
                assert!(l.hits.iter().any(|(_, h)| *h == Hit::FinderButton) || w < 800, "width {w}");
            }
        }
    }

    /// The Git chip sits left of ⇧⌘H, and goes before it: it shows only while
    /// the tabs are whole beside it, ⇧⌘H outlasts it and ⌘P outlasts both.
    #[test]
    fn git_chip_goes_before_the_history_chip() {
        let (t, status) = (tabs(3), StatusInfo::default());
        let l = build(&state(2400.0, 1200.0, &t, &status), &mut Fake);
        let (git, hist) = (rect_of(&l, Hit::GitButton), rect_of(&l, Hit::HistoryButton));
        assert!(git.x + git.w <= hist.x);
        let (x, y) = center(git);
        assert_eq!(l.hit(x, y), Hit::GitButton);
        let wide: Vec<Rect> = (0..3).map(|i| rect_of(&l, Hit::Tab(i))).collect();
        let has = |l: &Layout, hit: Hit| l.hits.iter().any(|(_, h)| *h == hit);
        let (mut saw_hist_alone, mut saw_finder_alone) = (false, false);
        for w in (400..2400).step_by(10) {
            let l = build(&state(w as f32, 1200.0, &t, &status), &mut Fake);
            if has(&l, Hit::GitButton) {
                assert!(has(&l, Hit::HistoryButton), "width {w}");
                for (i, r) in wide.iter().enumerate() {
                    assert_eq!(rect_of(&l, Hit::Tab(i)).w, r.w, "width {w}");
                }
            }
            if has(&l, Hit::HistoryButton) {
                assert!(has(&l, Hit::FinderButton), "width {w}");
            }
            saw_hist_alone |= has(&l, Hit::HistoryButton) && !has(&l, Hit::GitButton);
            saw_finder_alone |= has(&l, Hit::FinderButton) && !has(&l, Hit::HistoryButton);
        }
        assert!(saw_hist_alone && saw_finder_alone, "each chip goes at its own width");
        // Lit while the panel is open.
        let v = git::GitView { width: 1280.0, docked: 1280.0, ..git::GitView::default() };
        let mut st = state(3200.0, 1200.0, &t, &status);
        let closed = build(&st, &mut Fake);
        st.git = Some(&v);
        let open = build(&st, &mut Fake);
        let fill = |l: &Layout| {
            let r = rect_of(l, Hit::GitButton);
            l.under.iter().find_map(|p| if let Prim::Quad(q) = p && q.rect == r { Some(q.fill) } else { None }).unwrap()
        };
        assert_eq!(fill(&open), mint(0.16));
        assert_eq!(fill(&closed), white(0.08));
    }

    /// The Web chip looks as the Git chip does, sits left of it and goes
    /// first; the menu's button is the last of all to go.
    #[test]
    fn web_chip_goes_first_and_the_menu_last() {
        let (t, status) = (tabs(3), StatusInfo::default());
        let order = [
            Hit::MenuButton,
            Hit::GlassButton,
            Hit::SplitButton,
            Hit::WatermarkButton,
            Hit::FinderButton,
            Hit::HistoryButton,
            Hit::GitButton,
            Hit::WebButton,
        ];
        let mut seen = std::collections::BTreeSet::new();
        for scale in [1.0, 2.0] {
            for w in 200..1400 {
                let mut st = state(w as f32 * scale, 600.0 * scale, &t, &status);
                st.scale = scale;
                let l = build(&st, &mut Fake);
                let has = |hit| l.hits.iter().any(|(_, h)| *h == hit);
                let shown = order.iter().take_while(|&&h| has(h)).count();
                assert_eq!(order.iter().filter(|&&h| has(h)).count(), shown, "{w}: one goes before those after it");
                assert!(shown > 0 || w < 360, "{w}: no menu");
                for pair in order[..shown].windows(2) {
                    let (a, b) = (rect_of(&l, pair[1]), rect_of(&l, pair[0]));
                    assert!(a.x + a.w <= b.x && b.x + b.w <= st.width, "{w}: {pair:?}");
                }
                seen.insert(shown);
            }
        }
        assert!((1..=8).all(|n| seen.contains(&n)), "each at its own width: {seen:?}");
        let mut st = state(3200.0, 1200.0, &t, &status);
        let look = |st: &UiState, hit| {
            let l = build(st, &mut Fake);
            let r = rect_of(&l, hit);
            l.under.iter().find_map(|p| if let Prim::Quad(q) = p && q.rect == r { Some(q.fill) } else { None }).unwrap()
        };
        assert_eq!(look(&st, Hit::WebButton), look(&st, Hit::GitButton));
        st.web = Some(true);
        assert_eq!(look(&st, Hit::WebButton), mint(0.16));
        let l = build(&st, &mut Fake);
        let texts: Vec<&str> = labels(&l.under).iter().map(|l| l.text.as_str()).collect();
        for words in [["Web", "⇧⌘L"], ["Git", "⇧⌘G"], ["History", "⇧⌘H"], ["Files", "⌘P"]] {
            assert!(texts.windows(2).any(|w| w == words), "{words:?}");
        }
    }

    /// The chips' words go before any of the chips does, all at once, and take
    /// no room from the tabs; the keys stay with each chip.
    #[test]
    fn the_words_of_the_chips_go_before_the_chips() {
        let (t, status) = (tabs(3), StatusInfo::default());
        let chips = [
            ("Files", "⌘P", Hit::FinderButton),
            ("History", "⇧⌘H", Hit::HistoryButton),
            ("Git", "⇧⌘G", Hit::GitButton),
            ("Web", "⇧⌘L", Hit::WebButton),
        ];
        let wide = build(&state(3200.0, 1200.0, &t, &status), &mut Fake);
        let mut seen = std::collections::BTreeSet::new();
        for w in (400..3200).step_by(4) {
            let l = build(&state(w as f32, 1200.0, &t, &status), &mut Fake);
            let texts: Vec<&str> = labels(&l.under).iter().map(|l| l.text.as_str()).collect();
            let words = chips.iter().filter(|c| texts.contains(&c.0)).count();
            let shown = chips.iter().filter(|c| l.hits.iter().any(|(_, h)| *h == c.2)).count();
            for (_, keys, hit) in chips {
                assert_eq!(texts.contains(&keys), l.hits.iter().any(|(_, h)| *h == hit), "{w}: {keys}");
            }
            assert!(words == 0 || (words, shown) == (4, 4), "{w}: {words} words on {shown} chips");
            if words > 0 {
                for i in 0..3 {
                    assert_eq!(rect_of(&l, Hit::Tab(i)).w, rect_of(&wide, Hit::Tab(i)).w, "{w}");
                }
            }
            seen.insert((words, shown));
        }
        assert!(seen.contains(&(4, 4)) && seen.contains(&(0, 4)), "{seen:?}");
    }

    /// The docked Git panel takes its width from the panes' area, and the
    /// watermark moves to the middle of what is left.
    #[test]
    fn the_docked_panel_narrows_the_panes() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let mut st = state(2880.0, 1800.0, &t, &status);
        let full = pane_area(&st, 2.0);
        let v = git::GitView { width: 1280.0, docked: 1280.0, ..git::GitView::default() };
        st.git = Some(&v);
        assert_eq!(pane_area(&st, 2.0).w, full.w - 1280.0);
        let over = git::GitView { width: 1040.0, docked: 0.0, mode: git::Mode::Overlay, ..git::GitView::default() };
        st.git = Some(&over);
        assert_eq!(pane_area(&st, 2.0).w, full.w, "overlaid, the panes keep their width");
    }

    /// A folded group does not hide the ⇧⌘H chip: one session active and
    /// six files folded into their chip leave room for it.
    #[test]
    fn history_chip_shows_beside_a_folded_group() {
        let (t, status) = (grouped(1, 6, 0, false), StatusInfo::default());
        let l = build(&state(1870.0, 1200.0, &t, &status), &mut Fake);
        assert!(l.hits.iter().any(|(_, h)| *h == Hit::Group(Kind::File)), "the files fold");
        let hist = rect_of(&l, Hit::HistoryButton);
        assert!(hist.x + hist.w <= rect_of(&l, Hit::FinderButton).x);
    }

    #[test]
    fn hits_tabs_and_buttons() {
        let (t, status) = (tabs(3), StatusInfo::default());
        let mut st = state(2000.0, 1200.0, &t, &status);
        let l = build(&st, &mut Fake);
        for i in 0..3 {
            let r = rect_of(&l, Hit::Tab(i));
            assert!(r.x >= TABS_X * 2.0);
            let (x, y) = center(r);
            assert_eq!(l.hit(x, y), Hit::Tab(i));
        }
        for h in [Hit::NewTab, Hit::FinderButton, Hit::SplitButton, Hit::GlassButton] {
            let (x, y) = center(rect_of(&l, h));
            assert_eq!(l.hit(x, y), h);
        }
        assert_eq!(l.hit(1000.0, 4.0), Hit::TitleBar);
        assert_eq!(l.hit(1000.0, 600.0), Hit::None);

        st.hover = Hit::Tab(1);
        let l = build(&st, &mut Fake);
        let (x, y) = center(rect_of(&l, Hit::TabClose(1)));
        assert_eq!(l.hit(x, y), Hit::TabClose(1));
    }

    /// Every label of the finder stays inside its panel, at any width and
    /// scale: the footer's count, the root, the rows, the header.
    #[test]
    fn finder_labels_stay_in_the_panel() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let mut bad = Vec::new();
        for scale in [1.0f32, 2.0, 3.0] {
            for w in (400..=2400).step_by(100) {
                let w = w as f32 * scale / 2.0;
                for text in [false, true] {
                    let mut f = if text { text_view("needle", 3, 0, 0) } else { finder_view("ab", items(3), 0, 0) };
                    f.found = 5000;
                    f.files = 12_345;
                    f.found_capped = true;
                    f.searching = true;
                    f.scanning = true;
                    f.total = 412_345;
                    f.matched = 412_345;
                    f.root = "~/src/some/very/long/project/path/that/goes/on".into();
                    let mut st = state(w, 1400.0 * scale / 2.0, &t, &status);
                    st.scale = scale;
                    st.finder = Some(&f);
                    let l = build(&st, &mut Fake);
                    let panel = rect_of(&l, Hit::Finder);
                    let mut fake = Fake;
                    for lb in labels(&l.over) {
                        if lb.y < panel.y || lb.y > panel.y + panel.h {
                            continue;
                        }
                        let width = fake.text_width(&lb.text, lb.font, lb.size).min(lb.max_width.unwrap_or(f32::INFINITY));
                        if lb.x < panel.x - 0.5 || lb.x + width > panel.x + panel.w + 0.5 {
                            bad.push(format!("scale {scale} width {w} text {text}: {:?} at {:.0}..{:.0}", lb.text, lb.x, lb.x + width));
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} labels outside the panel, e.g.\n{}", bad.len(), bad[..bad.len().min(8)].join("\n"));
    }

    fn history_view(n: usize, selected: usize) -> HistoryView {
        let ages = ["now", "5m", "3h", "2d", "12 Dec", "29 Feb 2024"];
        HistoryView {
            query: "git st".into(),
            source: "~/.config/some/long/place/for/the/history/.zsh_history".into(),
            items: (0..n)
                .map(|i| {
                    let long = "git status --short && cargo test --workspace -- --nocapture ↵ echo done".repeat(1 + i % 2);
                    let command = if i % 3 == 0 { "git status".to_string() } else { long };
                    HistoryItem { hits: vec![0, 1, 2, 4, 5], command, age: ages[i % ages.len()].to_string() }
                })
                .collect(),
            first: 0,
            selected,
            matched: 12_345,
            total: 1_234_567,
            loading: false,
            note: None,
        }
    }

    /// Every label of the history palette stays inside its panel, at any
    /// width and scale: the commands, their ages, the footer.
    #[test]
    fn history_labels_stay_in_the_panel() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let mut bad = Vec::new();
        for scale in [1.0f32, 2.0, 3.0] {
            for w in (400..=2400).step_by(100) {
                let w = w as f32 * scale / 2.0;
                for case in 0..3 {
                    let mut h = history_view(if case == 2 { 0 } else { 6 }, 1);
                    if case == 1 {
                        h.query.clear();
                    }
                    if case == 2 {
                        h.note = Some("No history at ~/.local/share/fish/fish_history".into());
                    }
                    let mut st = state(w, 1400.0 * scale / 2.0, &t, &status);
                    st.scale = scale;
                    st.history = Some(&h);
                    let l = build(&st, &mut Fake);
                    let panel = rect_of(&l, Hit::History);
                    let mut fake = Fake;
                    for lb in labels(&l.over) {
                        if lb.y < panel.y || lb.y > panel.y + panel.h {
                            continue;
                        }
                        let width = fake.text_width(&lb.text, lb.font, lb.size).min(lb.max_width.unwrap_or(f32::INFINITY));
                        if lb.x < panel.x - 0.5 || lb.x + width > panel.x + panel.w + 0.5 {
                            bad.push(format!("scale {scale} width {w} case {case}: {:?} at {:.0}..{:.0}", lb.text, lb.x, lb.x + width));
                        }
                    }
                    if case == 0 {
                        // Rows are hit where they are drawn, and long
                        // commands end in an ellipsis.
                        let (x, y) = center(rect_of(&l, Hit::HistoryItem(1)));
                        assert_eq!(l.hit(x, y), Hit::HistoryItem(1));
                        assert!(labels(&l.over).iter().any(|lb| lb.text.ends_with('…')), "scale {scale} width {w}");
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} labels outside the panel, e.g.\n{}", bad.len(), bad[..bad.len().min(8)].join("\n"));
    }

    #[test]
    fn history_counts() {
        let mut h = history_view(1, 0);
        assert_eq!(history_count(&h), "12,345 of 1,234,567 commands");
        h.query.clear();
        assert_eq!(history_count(&h), "1,234,567 commands");
        h.total = 1;
        assert_eq!(history_count(&h), "1 command");
        h.loading = true;
        assert_eq!(history_count(&h), "reading…");
    }

    fn labels(prims: &[Prim]) -> Vec<&Label> {
        prims
            .iter()
            .filter_map(|p| match p {
                Prim::Label(l) => Some(l),
                Prim::Quad(_) => None,
            })
            .collect()
    }

    #[test]
    fn hover_moves_nothing_and_close_does_not_touch_title() {
        let mut t = tabs(3);
        t[1].title = "✳ Build log".into();
        let status = StatusInfo::default();
        let mut st = state(2000.0, 1200.0, &t, &status);
        let plain = build(&st, &mut Fake);
        for hover in [Hit::Tab(0), Hit::Tab(1), Hit::TabClose(1)] {
            st.hover = hover;
            let l = build(&st, &mut Fake);
            for i in 0..3 {
                assert_eq!(rect_of(&l, Hit::Tab(i)), rect_of(&plain, Hit::Tab(i)));
            }
            let i = match hover {
                Hit::Tab(i) | Hit::TabClose(i) => i,
                _ => unreachable!(),
            };
            let pill = rect_of(&l, Hit::Tab(i));
            let close = rect_of(&l, Hit::TabClose(i));
            assert!(close.x + close.w < pill.x + pill.w && close.x > pill.x);
            // The title ends at least 4px (scale 2) before the close button.
            let title = labels(&l.under)
                .into_iter()
                .find(|lb| lb.text == st.tabs[i].title)
                .unwrap();
            let end = title.x + Fake.text_width(&title.text, title.font, title.size);
            assert!(end + 8.0 <= close.x, "{end} vs {}", close.x);
            assert!(title.x >= pill.x + 26.0);
        }
    }

    #[test]
    fn long_titles_get_an_ellipsis() {
        let mut t = tabs(4);
        t[2].title = "a very long title that cannot possibly fit in a narrow window".into();
        let status = StatusInfo::default();
        // Wide enough for the tabs at their natural width, the long title
        // still cut.
        let l = build(&state(2000.0, 800.0, &t, &status), &mut Fake);
        let cut = labels(&l.under).into_iter().find(|lb| lb.text.starts_with("a very")).unwrap();
        assert!(cut.text.ends_with('…'));
        assert!(Fake.text_width(&cut.text, cut.font, cut.size) <= cut.max_width.unwrap() + 0.5);
        // Combining marks stay with their letter.
        let mut ui = Ui {
            s: 1.0,
            hair: 1.0,
            hover: Hit::None,
            m: &mut Fake,
            under: Vec::new(),
            over: Vec::new(),
            hits: Vec::new(),
            caret: None,
        };
        let text = "e\u{301}e\u{301}e\u{301}e\u{301}";
        let out = ellipsize(&mut ui, text, Font::Ui, 10.0, 6.0 * 3.0);
        assert_eq!(out, "e\u{301}…");
        assert_eq!(ellipsize(&mut ui, "abc", Font::Ui, 10.0, 18.0), "abc");
        assert_eq!(ellipsize(&mut ui, "abcdef", Font::Ui, 10.0, 1.0), "…");
    }

    /// `ns` sessions then `nf` files; the active one is session `active`
    /// counted from 0, or file `active - ns`.
    fn grouped(ns: usize, nf: usize, active: usize, long: bool) -> Vec<TabInfo> {
        (0..ns + nf)
            .map(|i| {
                let file = i >= ns;
                let title = match (file, long) {
                    (false, false) => format!("~/src/s{i}"),
                    (false, true) => format!("~/workspaces/project-{i}/a/long/path · nvim"),
                    (true, false) => format!("f{i}.rs"),
                    (true, true) => format!("a_rather_long_file_name_{i}.md"),
                };
                TabInfo {
                    title,
                    active: i == active,
                    kind: if file { Kind::File } else { Kind::Session },
                    tag: if file { "RS".into() } else { String::new() },
                    failed: !file && i % 3 == 1,
                    modified: file && i % 2 == 0,
                    ..Default::default()
                }
            })
            .collect()
    }

    fn tab_hits(l: &Layout) -> Vec<(usize, Rect)> {
        l.hits.iter().filter_map(|(r, h)| if let Hit::Tab(i) = h { Some((*i, *r)) } else { None }).collect()
    }

    /// Tabs a title bar accounts for: those shown, those counted in a
    /// "+N", and those in a folded chip (a group with a chip or header
    /// and no tab shown).
    fn reachable(l: &Layout, t: &[TabInfo]) -> usize {
        let shown = tab_hits(l);
        let more: usize = labels(&l.under)
            .iter()
            .filter(|lb| lb.y < TITLE_H * 4.0 && lb.text.starts_with('+') && lb.text.len() > 1)
            .filter_map(|lb| lb.text[1..].parse::<usize>().ok())
            .sum();
        let folded: usize = [Kind::Session, Kind::File]
            .into_iter()
            .filter(|&k| l.hits.iter().any(|(_, h)| *h == Hit::Group(k)))
            .filter(|&k| !shown.iter().any(|(i, _)| t[*i].kind == k))
            .map(|k| t.iter().filter(|x| x.kind == k).count())
            .sum();
        shown.len() + more + folded
    }

    fn overlap(a: &Rect, b: &Rect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    /// Both trays at any width and scale, with 0, 1 or many files, the
    /// active tab in either group, a rename open or not: nothing in the
    /// tab bar overlaps or reaches the buttons on the right, and from the
    /// smallest window on the active tab shows whole and every tab can be
    /// got to.
    #[test]
    fn tab_strip_stays_left_of_the_buttons() {
        let status = StatusInfo::default();
        let mut bad = Vec::new();
        let configs: [(usize, usize); 9] = [(1, 0), (2, 0), (5, 0), (0, 1), (1, 1), (2, 5), (5, 2), (12, 12), (0, 6)];
        for scale in [1.0f32, 2.0] {
            for w in (200..=900).step_by(10) {
                for &(ns, nf) in &configs {
                    for active in [ns.saturating_sub(1), ns + nf - 1, ns] {
                        if active >= ns + nf {
                            continue;
                        }
                        for (long, rename, hover) in [(false, false, Hit::None), (true, false, Hit::Tab(active)), (false, true, Hit::TabClose(0)), (true, true, Hit::Group(Kind::Session))] {
                            let mut t = grouped(ns, nf, active, long);
                            if rename {
                                t[active].edit = Some(TabEdit { text: "x".repeat(60), caret: 60, selected: false, preedit: None });
                            }
                            let mut st = state(w as f32 * scale, 600.0 * scale, &t, &status);
                            st.scale = scale;
                            st.hover = hover;
                            st.tab_scroll = ns / 2;
                            let l = build(&st, &mut Fake);
                            let what = format!("scale {scale} width {w}: {ns}+{nf} tabs, active {active}, long {long}, rename {rename}");
                            let chip = [Hit::HistoryButton, Hit::FinderButton, Hit::WatermarkButton, Hit::SplitButton, Hit::GlassButton, Hit::MenuButton]
                                .into_iter()
                                .find_map(|h| l.hits.iter().find(|(_, x)| *x == h).map(|(r, _)| *r))
                                .unwrap_or(Rect::new(st.width, 0.0, 0.0, 0.0));
                            let start = TABS_X * scale;
                            let strip: Vec<&(Rect, Hit)> = l
                                .hits
                                .iter()
                                .filter(|(_, h)| matches!(h, Hit::Tab(_) | Hit::TabClose(_) | Hit::TabsMore(_) | Hit::Group(_) | Hit::NewTab | Hit::NewFile | Hit::Rename))
                                .collect();
                            for (r, h) in &strip {
                                if r.x < start - 0.01 || r.x + r.w > chip.x + 0.01 {
                                    bad.push(format!("{what}: {h:?} at {r:?}, room {start}..{}", chip.x));
                                }
                            }
                            // Tabs, close buttons and fields sit inside their tab; the
                            // rest never share pixels.
                            let tops: Vec<&&(Rect, Hit)> = strip.iter().filter(|(_, h)| !matches!(h, Hit::TabClose(_) | Hit::Rename)).collect();
                            for (i, a) in tops.iter().enumerate() {
                                for b in &tops[i + 1..] {
                                    if overlap(&a.0, &b.0) {
                                        bad.push(format!("{what}: {:?} and {:?} overlap", a.1, b.1));
                                    }
                                }
                            }
                            // Everything drawn in the bar from the tabs' start stops
                            // before the buttons.
                            for p in &l.under {
                                let (x, right, y) = match p {
                                    Prim::Quad(q) => (q.rect.x, q.rect.x + q.rect.w, q.rect.y),
                                    Prim::Label(lb) => {
                                        let tw = Fake.text_width(&lb.text, lb.font, lb.size);
                                        (lb.x, lb.x + lb.max_width.map_or(tw, |m| m.min(tw)), lb.y)
                                    }
                                };
                                if y < TITLE_H * scale && x >= start && x < chip.x && right > chip.x + 0.01 {
                                    bad.push(format!("{what}: drawn to {right}, buttons at {}: {p:?}", chip.x));
                                }
                            }
                            if w >= 360 {
                                match tab_hits(&l).into_iter().find(|(i, _)| *i == active) {
                                    Some((_, r)) => {
                                        let min = if rename { 0.0 } else { 30.0 * scale };
                                        if r.w < min || r.x < start || r.x + r.w > chip.x {
                                            bad.push(format!("{what}: active tab cut, {r:?}"));
                                        }
                                    }
                                    None => bad.push(format!("{what}: no active tab")),
                                }
                                let n = reachable(&l, &t);
                                if n != t.len() {
                                    bad.push(format!("{what}: {n} of {} tabs reachable", t.len()));
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} problems, e.g.\n{}", bad.len(), bad[..bad.len().min(10)].join("\n"));
        // A wide window shows the whole title.
        let t = tabs(1);
        let l = build(&state(1600.0, 800.0, &t, &status), &mut Fake);
        assert!(labels(&l.under).iter().any(|lb| lb.text == t[0].title));
    }

    #[test]
    fn a_tab_being_renamed_holds_a_field() {
        let status = StatusInfo::default();
        let mut t = tabs(3);
        t[0].edit = Some(TabEdit { text: "api".into(), caret: 3, selected: true, preedit: None });
        let l = build(&state(1400.0, 800.0, &t, &status), &mut Fake);
        let pill = rect_of(&l, Hit::Tab(0));
        let field = rect_of(&l, Hit::Rename);
        assert!(field.x >= pill.x && field.x + field.w <= pill.x + pill.w, "{field:?} in {pill:?}");
        assert!(field.y >= pill.y && field.y + field.h <= pill.y + pill.h);
        assert!(field.w >= FIELD_MIN * 2.0, "a usable width: {field:?}");
        // The field is above the pill, so a click in it is the field's; no
        // close button while renaming.
        assert_eq!(l.hit(field.x + 2.0, field.y + 2.0), Hit::Rename);
        assert!(!l.hits.iter().any(|(_, h)| *h == Hit::TabClose(0)));
        assert!(l.hits.iter().any(|(_, h)| *h == Hit::TabClose(1)));
        let caret = l.caret.expect("a caret");
        assert!(caret.x > field.x && caret.x + caret.w < field.x + field.w);
        assert!(labels(&l.under).iter().any(|lb| lb.text == "api"));

        // A long text scrolls: the caret at its end stays in the field, and
        // the text drawn is cut at the front.
        let long = "a long name that is wider than the field can ever show".to_string();
        t[0].edit = Some(TabEdit { caret: long.len(), text: long.clone(), selected: false, preedit: None });
        let l = build(&state(1400.0, 800.0, &t, &status), &mut Fake);
        let field = rect_of(&l, Hit::Rename);
        let pill = rect_of(&l, Hit::Tab(0));
        assert!(field.x + field.w <= pill.x + pill.w);
        let caret = l.caret.unwrap();
        assert!(caret.x + caret.w <= field.x + field.w, "{caret:?} in {field:?}");
        let text = labels(&l.under).into_iter().find(|lb| long.ends_with(lb.text.as_str()) && lb.text.len() > 5).unwrap();
        assert!(text.text.len() < long.len());
        // Caret at the start: the text starts at its beginning.
        t[0].edit = Some(TabEdit { caret: 0, text: long.clone(), selected: false, preedit: None });
        let l = build(&state(1400.0, 800.0, &t, &status), &mut Fake);
        assert!(labels(&l.under).iter().any(|lb| lb.text == long));
        let field = rect_of(&l, Hit::Rename);
        assert!(l.caret.unwrap().x < field.x + 8.0 * 2.0);
        // No field, no caret.
        let l = build(&state(1400.0, 800.0, &tabs(3), &status), &mut Fake);
        assert!(l.caret.is_none());
    }

    /// The group not in use folds into a chip once both do not fit; the
    /// active group's tabs then end in "+N", which selects one left out.
    #[test]
    fn the_group_not_in_use_folds() {
        let status = StatusInfo::default();
        let kinds_shown = |l: &Layout, t: &[TabInfo]| -> [bool; 2] {
            let shown = tab_hits(l);
            [Kind::Session, Kind::File].map(|k| shown.iter().any(|(i, _)| t[*i].kind == k))
        };
        // Wide: both trays, each with its header and "+".
        let t = grouped(2, 3, 4, false);
        let l = build(&state(3000.0, 800.0, &t, &status), &mut Fake);
        assert_eq!(kinds_shown(&l, &t), [true, true]);
        assert_eq!(tab_hits(&l).len(), 5);
        for h in [Hit::NewTab, Hit::NewFile, Hit::Group(Kind::Session), Hit::Group(Kind::File)] {
            assert!(l.hits.iter().any(|(_, x)| *x == h), "{h:?}");
        }
        assert!(rect_of(&l, Hit::NewTab).x < rect_of(&l, Hit::Tab(2)).x, "sessions, then files");
        // Narrower, working in a file: the sessions fold, without their "+".
        let l = build(&state(1572.0, 800.0, &t, &status), &mut Fake);
        assert_eq!(kinds_shown(&l, &t), [false, true]);
        assert!(l.hits.iter().any(|(_, x)| *x == Hit::Group(Kind::Session)));
        assert!(!l.hits.iter().any(|(_, x)| *x == Hit::NewTab));
        assert!(l.hits.iter().any(|(_, x)| *x == Hit::NewFile));
        // The chip shows the sessions' last tab.
        let mut st = state(1572.0, 800.0, &t, &status);
        st.recent = [Some(0), Some(4), None];
        let l = build(&st, &mut Fake);
        assert!(labels(&l.under).iter().any(|lb| lb.text == t[0].title));
        st.recent = [Some(1), Some(4), None];
        let l = build(&st, &mut Fake);
        assert!(labels(&l.under).iter().any(|lb| lb.text == t[1].title));
        // Working in a terminal: the files fold.
        let t = grouped(2, 3, 1, false);
        let l = build(&state(1572.0, 800.0, &t, &status), &mut Fake);
        assert_eq!(kinds_shown(&l, &t), [true, false]);
        assert!(l.hits.iter().any(|(_, x)| *x == Hit::NewTab));
        assert!(!l.hits.iter().any(|(_, x)| *x == Hit::NewFile));
        assert!(l.hits.iter().any(|(_, x)| *x == Hit::Group(Kind::File)));
        // No files: no files tray, divider or "+".
        let t = grouped(3, 0, 0, false);
        let l = build(&state(3000.0, 800.0, &t, &status), &mut Fake);
        assert!(!l.hits.iter().any(|(_, x)| matches!(x, Hit::NewFile | Hit::Group(Kind::File))));
        assert!(l.hits.iter().any(|(_, x)| *x == Hit::Group(Kind::Session)));

        // What folds depends on the tabs, the active one and the width, not
        // on the titles: a title growing never folds or unfolds a group
        // (tab widths do not follow their titles).
        for w in (700..=3000).step_by(25) {
            let short = grouped(3, 4, 5, false);
            let long = grouped(3, 4, 5, true);
            let a = build(&state(w as f32, 800.0, &short, &status), &mut Fake);
            let b = build(&state(w as f32, 800.0, &long, &status), &mut Fake);
            assert_eq!(kinds_shown(&a, &short), kinds_shown(&b, &long), "width {w}");
        }
    }

    #[test]
    fn every_tab_is_reachable() {
        let status = StatusInfo::default();
        let t = grouped(12, 0, 9, false);
        let mut st = state(1300.0, 800.0, &t, &status);
        st.tab_scroll = 0;
        let l = build(&st, &mut Fake);
        let shown: Vec<usize> = tab_hits(&l).iter().map(|t| t.0).collect();
        assert!(shown.len() < 12 && shown.contains(&9), "{shown:?}");
        assert_eq!(l.tab_scroll, shown[0]);
        assert_eq!(reachable(&l, &t), 12);
        // "+N" selects a tab left out.
        let more = l.hits.iter().find_map(|(_, h)| if let Hit::TabsMore(i) = h { Some(*i) } else { None }).unwrap();
        assert!(!shown.contains(&more));
        let finder_btn = rect_of(&l, Hit::FinderButton);
        for (r, h) in &l.hits {
            if matches!(h, Hit::Tab(_) | Hit::TabClose(_) | Hit::NewTab | Hit::TabsMore(_)) {
                assert!(r.x + r.w <= finder_btn.x, "{h:?}");
            }
        }
        // Scrolled to the start: tab 0 shows while the active one still
        // does; scrolled too far, clamped so the active one shows.
        let t = grouped(12, 0, 1, false);
        let mut st = state(1300.0, 800.0, &t, &status);
        let l = build(&st, &mut Fake);
        assert!(tab_hits(&l).iter().any(|x| x.0 == 0) && tab_hits(&l).iter().any(|x| x.0 == 1));
        st.tab_scroll = 11;
        let l = build(&st, &mut Fake);
        assert!(l.tab_scroll <= 1 && tab_hits(&l).iter().any(|x| x.0 == 1));
        // A few tabs fit without "+N".
        let t = tabs(3);
        let l = build(&state(1300.0, 800.0, &t, &status), &mut Fake);
        assert!(!l.hits.iter().any(|(_, h)| matches!(h, Hit::TabsMore(_))));
    }

    /// A session's dot turns orange when its last command failed; a file
    /// shows its type tag, and a dot for unsaved changes where its close
    /// button goes until the pointer is over it.
    #[test]
    fn dots_and_tags() {
        let status = StatusInfo::default();
        let quads = |l: &Layout, color: Rgba| -> usize {
            l.under.iter().filter(|p| matches!(p, Prim::Quad(q) if q.fill == color && q.rect.y < TITLE_H * 2.0)).count()
        };
        let mut t = grouped(2, 2, 0, false);
        t[0].failed = false;
        t[1].failed = true;
        t[2].modified = true;
        t[3].modified = false;
        t[2].tag = "MD".into();
        let mut st = state(3000.0, 800.0, &t, &status);
        let l = build(&st, &mut Fake);
        assert_eq!(quads(&l, tabbar::tag_color("XX")), 1, "one unsaved dot");
        assert!(quads(&l, ORANGE) >= 1);
        let md = labels(&l.under).into_iter().find(|lb| lb.text == "MD").unwrap();
        assert_eq!(md.color, tabbar::tag_color("MD"));
        assert_ne!(tabbar::tag_color("MD"), tabbar::tag_color("RB"));
        // Hovered, the close button takes the dot's place.
        st.hover = Hit::Tab(2);
        let l = build(&st, &mut Fake);
        assert_eq!(quads(&l, tabbar::tag_color("XX")), 0);
        // Not failing any more: mint.
        t[1].failed = false;
        let l = build(&state(3000.0, 800.0, &t, &status), &mut Fake);
        assert_eq!(quads(&l, ORANGE), 0);
    }

    #[test]
    fn finder_rows_fit_short_windows() {
        assert_eq!(finder_rows(1400.0, 2.0), FINDER_ROWS);
        let short = finder_rows(700.0, 2.0);
        assert!((1..FINDER_ROWS).contains(&short));
        assert_eq!(finder_rows(10.0, 2.0), 1);
        // The panel shows exactly that many rows.
        let (t, status) = (tabs(1), StatusInfo::default());
        let f = finder_view("", items(10), 0, 0);
        let mut st = state(1600.0, 700.0, &t, &status);
        st.finder = Some(&f);
        let l = build(&st, &mut Fake);
        let n = l.hits.iter().filter(|(_, h)| matches!(h, Hit::FinderItem(_))).count();
        assert_eq!(n, short);
        let panel = rect_of(&l, Hit::Finder);
        assert!(panel.y + panel.h <= content_rect(1600.0, 700.0, 2.0).y + content_rect(1600.0, 700.0, 2.0).h);
    }

    #[test]
    fn hits_finder_items() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let f = finder_view("fi", items(FINDER_ROWS), 2, 3);
        let mut st = state(2000.0, 1400.0, &t, &status);
        st.finder = Some(&f);
        let l = build(&st, &mut Fake);
        for i in 2..2 + FINDER_ROWS {
            let (x, y) = center(rect_of(&l, Hit::FinderItem(i)));
            assert_eq!(l.hit(x, y), Hit::FinderItem(i));
        }
        assert!(
            !l.hits.iter().any(|(_, h)| *h == Hit::FinderItem(1) || *h == Hit::FinderItem(2 + FINDER_ROWS))
        );
        let panel = rect_of(&l, Hit::Finder);
        assert_eq!(l.hit(panel.x + 4.0, panel.y + 4.0), Hit::Finder);
    }

    #[test]
    fn finder_shows_names_dirs_root_and_count() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let f = finder_view("f", items(2), 0, 0);
        let mut st = state(2000.0, 1400.0, &t, &status);
        st.finder = Some(&f);
        let l = build(&st, &mut Fake);
        let texts: Vec<&str> = labels(&l.over).into_iter().map(|lb| lb.text.as_str()).collect();
        // file0.rs with bytes 0, 1 and 4 matched is four runs.
        assert!(texts.contains(&"fi") && texts.contains(&"le") && texts.contains(&"0") && texts.contains(&".rs"), "{texts:?}");
        assert!(texts.contains(&"."), "{texts:?}");
        assert!(texts.contains(&"file1.rs") && texts.contains(&"s") && texts.contains(&"rc/ui"), "{texts:?}");
        assert!(texts.contains(&"~/src/nyx") && texts.contains(&"2 / 40,312"), "{texts:?}");
        // The runs of a name sit side by side.
        let runs: Vec<&Label> = labels(&l.over).into_iter().filter(|lb| ["fi", "le", "0", ".rs"].contains(&lb.text.as_str())).collect();
        assert_eq!(runs.len(), 4);
        assert!(runs.windows(2).all(|w| w[0].x < w[1].x && w[0].y == w[1].y));
        // Still listing, and the empty states.
        for (scanning, total, text) in [(true, 0, "Looking for files…"), (false, 0, "No files here"), (true, 12, "No matching files")] {
            let mut f = finder_view("", Vec::new(), 0, 0);
            f.matched = 0;
            f.scanning = scanning;
            f.total = total;
            let mut st = state(2000.0, 1400.0, &t, &status);
            st.finder = Some(&f);
            let l = build(&st, &mut Fake);
            let texts: Vec<&str> = labels(&l.over).into_iter().map(|lb| lb.text.as_str()).collect();
            assert!(texts.contains(&text), "{texts:?}");
            assert_eq!(texts.iter().any(|t| t.ends_with("scanning…")), scanning, "{texts:?}");
        }
    }

    #[test]
    fn finder_text_mode_rows_tabs_and_toggles() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let mut f = text_view("needle", FINDER_ROWS, 2, 3);
        f.options = [true, false, true];
        let mut st = state(2000.0, 1400.0, &t, &status);
        st.finder = Some(&f);
        let l = build(&st, &mut Fake);
        let all = labels(&l.over);
        let texts: Vec<&str> = all.iter().map(|lb| lb.text.as_str()).collect();
        // Path, line number, the line in runs with the matches lit.
        assert!(texts.contains(&"src/file2.rs") && texts.contains(&"27"), "{texts:?}");
        for run in ["let ", "needle", " = find(", ");"] {
            assert!(texts.contains(&run), "{run} {texts:?}");
        }
        let row = rect_of(&l, Hit::FinderItem(2));
        let lit: Vec<&&Label> = all.iter().filter(|lb| lb.text == "needle" && row.contains(lb.x + 1.0, lb.y)).collect();
        assert_eq!(lit.len(), 2);
        assert!(lit.iter().all(|lb| lb.color == MINT));
        let plain = all.iter().find(|lb| lb.text == "let " && row.contains(lb.x + 1.0, lb.y)).unwrap();
        assert!(plain.color != MINT && plain.x < lit[0].x && lit[0].x < lit[1].x);
        // Rows hit like file rows.
        for i in 2..2 + FINDER_ROWS {
            let (x, y) = center(rect_of(&l, Hit::FinderItem(i)));
            assert_eq!(l.hit(x, y), Hit::FinderItem(i));
        }
        // Footer: counts. Header: both tabs and the three toggles, inside
        // the panel and clickable; the on ones lit.
        assert!(texts.contains(&"1,204 matches in 31 files"), "{texts:?}");
        assert!(texts.contains(&"Files") && texts.contains(&"Text"));
        let panel = rect_of(&l, Hit::Finder);
        for h in [Hit::FinderMode(false), Hit::FinderMode(true), Hit::FinderOption(0), Hit::FinderOption(1), Hit::FinderOption(2)] {
            let r = rect_of(&l, h);
            assert!(r.x >= panel.x && r.x + r.w <= panel.x + panel.w, "{h:?}");
            let (x, y) = center(r);
            assert_eq!(l.hit(x, y), h);
        }
        let color = |text: &str| all.iter().find(|lb| lb.text == text).unwrap().color;
        assert_eq!(color("Aa"), MINT);
        assert_eq!(color(".*"), MINT);
        assert_ne!(color("ab"), MINT);
        assert_eq!(color("Text"), BRIGHT);
        assert_eq!(color("Files"), MUTED);
        // Files mode: the tabs, no toggles.
        let files = finder_view("x", items(2), 0, 0);
        st.finder = Some(&files);
        let l = build(&st, &mut Fake);
        assert!(l.hits.iter().any(|(_, h)| *h == Hit::FinderMode(true)));
        assert!(!l.hits.iter().any(|(_, h)| matches!(h, Hit::FinderOption(_))));
    }

    #[test]
    fn finder_text_mode_footer_and_empty_states() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let texts_of = |f: &FinderView| -> Vec<String> {
            let mut st = state(2000.0, 1400.0, &t, &status);
            st.finder = Some(f);
            let l = build(&st, &mut Fake);
            labels(&l.over).into_iter().map(|lb| lb.text.clone()).collect()
        };
        let mut f = text_view("needle", 3, 0, 0);
        f.found = 5000;
        f.files = 312;
        f.found_capped = true;
        assert!(texts_of(&f).contains(&"5,000+ matches in 312 files".into()));
        f.found_capped = false;
        f.found = 1;
        f.files = 1;
        f.searching = true;
        assert!(texts_of(&f).contains(&"1 match in 1 file · searching…".into()));
        // Empty states.
        for (query, searching, text) in [("n", false, "Type two characters or more to search the files"), ("needle", true, "Searching…"), ("needle", false, "No matches")] {
            let mut f = text_view(query, 0, 0, 0);
            f.found = 0;
            f.files = 0;
            f.searching = searching;
            assert!(texts_of(&f).contains(&text.into()), "{text}");
        }
        // A bad pattern: its error, in red, instead of counts.
        let mut f = text_view("(", 0, 0, 0);
        f.error = Some("unclosed group".into());
        let mut st = state(2000.0, 1400.0, &t, &status);
        st.finder = Some(&f);
        let l = build(&st, &mut Fake);
        let err = labels(&l.over).into_iter().find(|lb| lb.text == "unclosed group").expect("error shown");
        assert_eq!(err.color, RED);
        assert!(!labels(&l.over).iter().any(|lb| lb.text.contains("matches")));
    }

    #[test]
    fn recent_files_are_marked() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let mut list = items(3);
        list[0].recent = true;
        let f = finder_view("", list, 0, 0);
        let mut st = state(2000.0, 1400.0, &t, &status);
        st.finder = Some(&f);
        let l = build(&st, &mut Fake);
        let marks: Vec<&Label> = labels(&l.over).into_iter().filter(|lb| lb.text == "recent").collect();
        assert_eq!(marks.len(), 1);
        let row = rect_of(&l, Hit::FinderItem(0));
        assert!(row.contains(marks[0].x, marks[0].y));
    }

    #[test]
    fn thousands_separators() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(40312), "40,312");
        assert_eq!(thousands(1234567), "1,234,567");
    }

    #[test]
    fn preview_chip_in_the_pane_corner() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let panes = [
            PaneChrome { rect: Rect::new(0.0, 92.0, 800.0, 500.0), focused: true, chip: Some(false), web: None },
            PaneChrome { rect: Rect::new(800.0, 92.0, 800.0, 500.0), focused: false, chip: None, web: None },
            PaneChrome { rect: Rect::new(0.0, 592.0, 1600.0, 300.0), focused: false, chip: Some(true), web: None },
        ];
        let mut st = state(1600.0, 1000.0, &t, &status);
        st.panes = &panes;
        let l = build(&st, &mut Fake);
        let chip = rect_of(&l, Hit::PreviewChip(0));
        let p = panes[0].rect;
        assert!(chip.x > p.x + p.w / 2.0 && chip.x + chip.w < p.x + p.w && chip.y > p.y && chip.y + chip.h < p.y + p.h / 4.0);
        assert_eq!(l.hit(center(chip).0, center(chip).1), Hit::PreviewChip(0));
        assert!(!l.hits.iter().any(|(_, h)| *h == Hit::PreviewChip(1)));
        assert!(l.hits.iter().any(|(_, h)| *h == Hit::PreviewChip(2)));
        let texts: Vec<&str> = labels(&l.over).into_iter().map(|lb| lb.text.as_str()).collect();
        assert!(texts.contains(&"Preview") && texts.contains(&"Source"), "{texts:?}");
        // A single pane has its chip too.
        st.panes = &panes[..1];
        assert!(build(&st, &mut Fake).hits.iter().any(|(_, h)| *h == Hit::PreviewChip(0)));
    }

    #[test]
    fn find_field_sits_in_its_pane() {
        let (t, status) = (tabs(1), StatusInfo::default());
        let pane = Rect::new(800.0, 92.0, 800.0, 840.0);
        let f = FindView { pane, query: "needle".into(), count: "3/12".into() };
        let mut st = state(1600.0, 1000.0, &t, &status);
        st.find = Some(&f);
        let l = build(&st, &mut Fake);
        let field = rect_of(&l, Hit::Find);
        assert!(field.x >= pane.x && field.x + field.w <= pane.x + pane.w);
        assert!(field.y >= pane.y && field.y + field.h <= pane.y + pane.h);
        let (x, y) = center(field);
        assert_eq!(l.hit(x, y), Hit::Find);
        let texts: Vec<&str> = labels(&l.over).into_iter().map(|lb| lb.text.as_str()).collect();
        assert!(texts.contains(&"needle") && texts.contains(&"3/12"), "{texts:?}");
        // Empty: a hint, no count. The finder is drawn over it.
        let empty = FindView { pane, query: String::new(), count: String::new() };
        let p = finder_view("", items(3), 0, 0);
        st.find = Some(&empty);
        st.finder = Some(&p);
        let l = build(&st, &mut Fake);
        let texts: Vec<&str> = labels(&l.over).into_iter().map(|lb| lb.text.as_str()).collect();
        assert!(texts.contains(&"Find in scrollback"), "{texts:?}");
        let field = rect_of(&l, Hit::Find);
        let panel = rect_of(&l, Hit::Finder);
        let at = |h: Hit| l.hits.iter().position(|(_, x)| *x == h).unwrap();
        assert!(at(Hit::Find) < at(Hit::Finder));
        assert!(field.w > 0.0 && panel.w > 0.0);
        // A pane too narrow for it does not panic or spill out.
        let tiny = FindView { pane: Rect::new(0.0, 92.0, 10.0, 40.0), query: "x".repeat(80), count: "No matches".into() };
        st.find = Some(&tiny);
        let l = build(&st, &mut Fake);
        let field = rect_of(&l, Hit::Find);
        assert!(field.w >= 0.0 && field.x + field.w <= 10.0);
    }

    #[test]
    fn slider_tracks_inside_popover() {
        let (t, status) = (tabs(2), StatusInfo::default());
        let g = GlassView { fill: 0.55, blur: 36.0 };
        let mut st = state(1600.0, 1000.0, &t, &status);
        st.glass = Some(&g);
        let l = build(&st, &mut Fake);
        let pop = rect_of(&l, Hit::Glass);
        for (track, hit) in [(l.fill_track, Hit::FillSlider), (l.blur_track, Hit::BlurSlider)] {
            assert!(track.w > 0.0 && track.h > 0.0);
            assert!(track.x >= pop.x && track.x + track.w <= pop.x + pop.w);
            assert!(track.y >= pop.y && track.y + track.h <= pop.y + pop.h);
            let (x, y) = center(track);
            assert_eq!(l.hit(x, y), hit);
        }
        assert!(pop.x + pop.w <= 1600.0 && pop.y >= TITLE_H * 2.0);
    }

    #[test]
    fn edge_cases_do_not_panic() {
        let status = StatusInfo {
            branch: Some("main".into()),
            changed: 3,
            process: Some("vim".into()),
            command: Some(("✗ 1 · 2.0s".into(), true)),
            says: None,
            segments: vec!["x".repeat(500); 8],
            cols: 80,
            lines: 24,
            pane_count: 3,
            glass: Some((0.5, f32::NAN)),
            frame_ms: f32::NAN,
        };
        let g = GlassView { fill: 0.1, blur: f32::NAN };
        let empty = finder_view("", Vec::new(), 5, 0);
        let mut full = finder_view(&"x".repeat(200), items(3), 0, 9);
        full.items[0].name = "x".repeat(300);
        full.items[0].name_hits = (0..300).step_by(2).collect();
        full.items[1].dir = "é/ü/".repeat(50);
        full.items[1].dir_hits = vec![0, 3, 999];
        full.root = "/".repeat(400);
        let mut text = text_view(&"x".repeat(200), 3, 0, 9);
        text.lines[0].text = "é".repeat(300);
        text.lines[0].hits = vec![0, 2, 999];
        text.lines[1].line = usize::MAX;
        text.lines[2].path = "p/".repeat(300);
        let mut bad = text_view("((", 0, 0, 0);
        bad.error = Some("x".repeat(500));
        let panes = [
            PaneChrome { rect: Rect::new(0.0, 92.0, 800.0, 500.0), focused: true, chip: Some(true), web: None },
            PaneChrome { rect: Rect::new(800.0, 92.0, 800.0, 500.0), focused: false, chip: None, web: None },
        ];
        for n in [0, 1, 30] {
            let t = tabs(n);
            for (w, h) in [(200.0, 100.0), (1600.0, 1000.0), (0.0, 0.0)] {
                for p in [&empty, &full, &text, &bad] {
                    let mut st = state(w, h, &t, &status);
                    st.panes = &panes;
                    st.finder = Some(p);
                    st.glass = Some(&g);
                    st.hover = Hit::Tab(n.saturating_sub(1));
                    let l = build(&st, &mut Fake);
                    assert!(!l.under.is_empty() && !l.over.is_empty());
                }
            }
        }
        // 30 tabs on a wide window: the visible ones stay inside the title bar.
        let t = tabs(30);
        let l = build(&state(1600.0, 1000.0, &t, &status), &mut Fake);
        let finder_btn = rect_of(&l, Hit::FinderButton);
        for (r, h) in &l.hits {
            if matches!(h, Hit::Tab(_) | Hit::NewTab) {
                assert!(r.x + r.w <= finder_btn.x);
            }
        }
    }

    /// Status bar labels as (x, right edge, text), left to right. The mark
    /// is three labels on top of each other; it is listed once.
    fn status_labels(l: &Layout, h: f32) -> Vec<(f32, f32, String)> {
        let mut out: Vec<(f32, f32, String)> = labels(&l.under)
            .into_iter()
            .filter(|lb| lb.y > h - STATUS_H * 2.0)
            .map(|lb| (lb.x, lb.x + Fake.text_width(&lb.text, lb.font, lb.size), lb.text.clone()))
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.dedup_by(|a, b| a.2 == LOGO && b.2 == LOGO);
        out
    }

    fn status_texts(w: f32, status: &StatusInfo) -> Vec<String> {
        let l = build(&state(w, 1000.0, &[], status), &mut Fake);
        status_labels(&l, 1000.0).into_iter().map(|i| i.2).collect()
    }

    /// Quads of the status bar that are `w` wide, at scale 2.
    fn status_quads(l: &Layout, w: f32) -> Vec<&Quad> {
        l.under
            .iter()
            .filter_map(|p| match p {
                Prim::Quad(q) if q.rect.y > 1000.0 - STATUS_H * 2.0 => Some(q),
                _ => None,
            })
            .filter(|q| (q.rect.w - w).abs() < 0.01)
            .collect()
    }

    #[test]
    fn segment_parts_become_texts_and_gauges() {
        assert_eq!(percent("ctx 51%"), Some(51.0));
        assert_eq!(percent("5h 6.5%"), Some(6.5));
        assert_eq!(percent("7d 100%"), Some(100.0));
        assert_eq!(percent("%"), None);
        assert_eq!(percent("Opus"), None);
        let g = |name: &str, value: &str, pct| {
            Some(Item::Gauge { name: name.into(), value: value.into(), pct })
        };
        assert_eq!(gauge("7d 4%"), g("7d", "4%", 4.0));
        assert_eq!(gauge("5h 6.5%"), g("5h", "6.5%", 6.5));
        assert_eq!(gauge("82%"), g("", "82%", 82.0));
        assert_eq!(gauge("ctx 51% used"), g("ctx", "51% used", 51.0));
        assert_eq!(gauge("$16.91"), None);

        // Texts first, then the gauges: name, bar, value.
        let status = StatusInfo {
            segments: vec!["Fable 5.2 · ctx 51% · $16.91 · 7d 85%".into()],
            ..StatusInfo::default()
        };
        let l = build(&state(2400.0, 1000.0, &[], &status), &mut Fake);
        let items = status_labels(&l, 1000.0);
        let texts: Vec<&str> = items.iter().map(|i| i.2.as_str()).collect();
        assert_eq!(texts, [LOGO, "Fable 5.2", "$16.91", "ctx", "51%", "7d", "85%", "0.00 ms"]);
        for pair in items.windows(2) {
            assert!(pair[0].1 <= pair[1].0 + 0.5, "{pair:?}");
        }
        let color = |text: &str| labels(&l.under).into_iter().find(|lb| lb.text == text).unwrap().color;
        assert_eq!(color("Fable 5.2"), SEGMENT_ACCENTS[0]);
        assert_eq!(color("$16.91"), BAR_TEXT);
        assert_eq!(color("51%"), BAR_MINT);
        assert_eq!(color("85%"), ORANGE);
        // Two tracks, and a fill as long as each percentage.
        let track = GAUGE_W * 2.0;
        assert_eq!(status_quads(&l, track).len(), 2);
        assert_eq!(status_quads(&l, track * 0.51).len(), 1);
        assert_eq!(status_quads(&l, track * 0.85).len(), 1);
    }

    /// A segment with right-to-left text is one label: its parts cannot be
    /// placed by the width of the (logical) text before them.
    #[test]
    fn right_to_left_segments_are_drawn_whole() {
        assert!(has_rtl("שלום"));
        assert!(has_rtl("ctx · مرحبا"));
        assert!(!has_rtl("Fable 5.2 · ctx 51% · 日本"));
        let segment = "עברית · ctx 51% · $1.20";
        let status = StatusInfo {
            segments: vec![segment.into(), "Fable · ctx 5%".into()],
            ..StatusInfo::default()
        };
        let texts = status_texts(2400.0, &status);
        assert_eq!(texts.iter().filter(|t| t.as_str() == segment).count(), 1, "{texts:?}");
        assert!(!texts.iter().any(|t| t == "עברית" || t == "51%"), "{texts:?}");
        // Left-to-right segments still get their parts.
        assert!(texts.iter().any(|t| t == "Fable") && texts.iter().any(|t| t == "5%"), "{texts:?}");
    }

    #[test]
    fn watermark_sits_in_the_middle_and_can_be_hidden() {
        let status = StatusInfo::default();
        let mut st = state(1600.0, 1000.0, &[], &status);
        let l = build(&st, &mut Fake);
        let mark = l.watermark.expect("watermark");
        assert_eq!(mark.text, LOGO);
        // Centred in the area the panes share, on whole pixels.
        let c = content_rect(1600.0, 1000.0, 2.0);
        assert!((mark.x - (c.x + c.w / 2.0)).abs() <= 0.5);
        assert!((mark.y - (c.y + c.h / 2.0)).abs() <= 0.5);
        assert_eq!((mark.x.fract(), mark.y.fract(), mark.size.fract()), (0.0, 0.0, 0.0));
        // As in the design, 200px letters in a 1098 by 732 area.
        assert_eq!(mark.size, (c.w * 0.182).min(c.h * 0.273).floor());
        assert!(Fake.text_width(LOGO, Font::UiBold, mark.size) < c.w && mark.size < c.h);
        // Its button is among the title bar's, left of the split button.
        let (mark, split) = (rect_of(&l, Hit::WatermarkButton), rect_of(&l, Hit::SplitButton));
        assert!(mark.x + mark.w <= split.x);
        assert!(rect_of(&l, Hit::FinderButton).x + rect_of(&l, Hit::FinderButton).w <= mark.x);
        // Off: nothing behind the panes, and the button stays.
        st.watermark = false;
        let l = build(&st, &mut Fake);
        assert_eq!(l.watermark, None);
        rect_of(&l, Hit::WatermarkButton);
        // Too small an area holds no mark.
        assert_eq!(build(&state(200.0, 260.0, &[], &status), &mut Fake).watermark, None);
    }

    #[test]
    fn the_bar_gives_way_in_steps() {
        let status = StatusInfo {
            branch: Some("main".into()),
            process: Some("claude".into()),
            segments: vec!["Fable 5.2 · $0.00 · 7d 4%".into()],
            cols: 100,
            lines: 30,
            frame_ms: 0.41,
            ..StatusInfo::default()
        };
        let has_bar = |w: f32| {
            let l = build(&state(w, 1000.0, &[], &status), &mut Fake);
            !status_quads(&l, GAUGE_W * 2.0).is_empty()
        };
        let full = [LOGO, "main", "claude", "Fable 5.2", "$0.00", "7d", "4%", "100×30", "0.41 ms"];
        // Everything, with the gauge's bar.
        assert_eq!(status_texts(2000.0, &status), full);
        assert!(has_bar(2000.0));
        // The bar goes first.
        assert_eq!(status_texts(1260.0, &status), full);
        assert!(!has_bar(1260.0));
        // Narrow: the program, the cost and the readouts go, and the
        // percentage moves to the right.
        let narrow = status_texts(1100.0, &status);
        assert_eq!(narrow, [LOGO, "main", "Fable 5.2", "7d", "4%"]);
        assert!(!has_bar(1100.0));
        let l = build(&state(1100.0, 1000.0, &[], &status), &mut Fake);
        let last = status_labels(&l, 1000.0).pop().unwrap();
        assert!(last.1 > 1100.0 - 80.0, "{last:?}");
    }

    /// What NyX says is read in the narrowest window: the rest makes room.
    #[test]
    fn what_nyx_says_has_the_bar_to_itself() {
        let says = "Agents open new pages in Chrome, where they act without asking you";
        let mut status = StatusInfo {
            branch: Some("feature/a-very-long-branch-name-indeed".into()),
            process: Some("claude".into()),
            segments: vec!["Fable 5.2 · ctx 51% · 7d 85%".into(); 3],
            cols: 120,
            lines: 40,
            says: Some(says.into()),
            ..StatusInfo::default()
        };
        assert_eq!(status_texts(1600.0, &status), [LOGO, says]);
        // 360 points, the narrowest: what is cut is not the engine.
        let narrow = status_texts(720.0, &status);
        assert!(narrow.len() == 2 && narrow[1].starts_with("Agents open new pages in Chrome") && narrow[1].ends_with('…'), "{narrow:?}");
        // Right to left or with a percentage, it is one text all the same.
        status.says = Some("51% · שלום".into());
        assert_eq!(status_texts(1600.0, &status), [LOGO, "51% · שלום"]);
        for w in [120.0, 20.0] {
            assert!(status_labels(&build(&state(w, 1000.0, &[], &status), &mut Fake), 1000.0).iter().all(|i| i.1 <= w + 0.5));
        }
    }

    #[test]
    fn status_items_never_overlap() {
        let mut status = StatusInfo {
            branch: Some("feature/a-very-long-branch-name-indeed".into()),
            changed: 12,
            process: Some("cargo".into()),
            command: Some(("✓ 3.1s".into(), false)),
            says: None,
            segments: (0..8).map(|i| format!("segment {i} {}", "word ".repeat(15))).collect(),
            cols: 120,
            lines: 40,
            pane_count: 2,
            glass: Some((0.8, 24.0)),
            frame_ms: 1.25,
        };
        for w in [6000.0, 3000.0, 1600.0, 900.0, 400.0, 120.0, 20.0] {
            for glass in [Some((0.8, 24.0)), None] {
                status.glass = glass;
                let l = build(&state(w, 1000.0, &[], &status), &mut Fake);
                let items = status_labels(&l, 1000.0);
                for pair in items.windows(2) {
                    assert!(pair[0].1 <= pair[1].0 + 0.5, "{w}: {pair:?}");
                }
                assert!(items.iter().all(|i| i.0 >= 0.0 && i.1 <= w + 0.5), "{w}: {items:?}");
                let has_fill = items.iter().any(|i| i.2.starts_with("fill "));
                assert!(!has_fill || glass.is_some());
            }
        }
        // NyX's own items stay whole; long segments are cut, and those
        // that would get too narrow are dropped from the last key.
        status.glass = Some((0.8, 24.0));
        let texts = status_texts(3000.0, &status);
        for t in ["cargo", "✓ 3.1s", "2 panes", "fill 80%", "blur 24px", "120×40", "1.25 ms"] {
            assert!(texts.iter().any(|x| x == t), "{t} in {texts:?}");
        }
        assert!(texts.iter().any(|t| t.starts_with("feature/") && t.ends_with("±12")), "{texts:?}");
        assert!(texts.iter().any(|t| t.starts_with("segment 0") && t.ends_with('…')));
        assert!(!texts.iter().any(|t| t.starts_with("segment 7")));
        // Narrow: the branch and the segments' names, cut to share the room.
        let texts = status_texts(1600.0, &status);
        assert!(texts.iter().any(|t| t.starts_with("feature/") && t.ends_with('…')), "{texts:?}");
        assert!(texts.iter().any(|t| t.starts_with("segment 0")), "{texts:?}");
        assert!(!texts.iter().any(|t| t == "cargo" || t == "1.25 ms"), "{texts:?}");
        // Nothing to say: no placeholders.
        assert_eq!(status_texts(1600.0, &StatusInfo::default()), [LOGO, "0.00 ms"]);
    }
}
