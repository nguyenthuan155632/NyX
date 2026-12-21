//! Pull requests: the rows of the Pull requests list and of "Needs your
//! attention", the filter chips, and the page of one pull request with its
//! merge box. The views are plain data `gitpanel::pulls` and
//! `gitpanel::pull` make; every height is decided there, so the screens can
//! move and scroll by them.

use super::cards::{self, CARD_PAD, FieldView};
use super::diff::{ADDED, Kind, REMOVED};
use super::widgets::{
    self, BORDER, ButtonSize, DANGER, DIM, DIM_RAISED, DIM_SELECTED, HOVER, MINT, SELECTED, SELECTED_BORDER, SURFACE_1, SURFACE_2, TEXT, TEXT_2, WINDOW, chip,
    chip_width, framed, icon, quad, text, text_cut, tone,
};
use super::{ActionView, Block, BlockView, ButtonKind, ButtonView, CardPart, ChipStyle, ChipView, Icon, RowButton, Span, Tone};
use crate::scene::{Font, Prim, Rect, Rgba};
use crate::ui::{Hit, Ui, ellipsize};

/// Height of a pull request's row.
pub const ROW_H: f32 = 56.0;
/// Height of a row of "Needs your attention".
pub const ATTENTION_H: f32 = 50.0;
/// Height of the filter chips and the line under them.
pub const HEAD_H: f32 = 28.0 + 8.0 + 18.0;
/// Height of the row that says more is being read.
pub const MORE_H: f32 = 28.0;
/// Width of the right-hand columns of a row: checks, review, comments.
pub const CHECKS_W: f32 = 52.0;
pub const REVIEW_W: f32 = 128.0;
pub const COMMENTS_W: f32 = 34.0;
/// Widest an author's name gets on a row.
pub const AUTHOR_W: f32 = 118.0;

/// A line of the Pull requests list.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// The filter chips, and "Updated 2m ago · 7 open · owner/repo on
    /// GitHub" under them.
    Head(Head),
    /// A pull request.
    Row(Row),
    /// A row of "Needs your attention" (in the Overview's card).
    Attention(AttentionRow),
    /// The end of the rows read so far: "Loading more…".
    More(String),
}

impl Line {
    pub fn height(&self) -> f32 {
        match self {
            Line::Head(_) => HEAD_H,
            Line::Row(_) => ROW_H,
            Line::Attention(_) => ATTENTION_H,
            Line::More(_) => MORE_H,
        }
    }

    pub fn selectable(&self) -> bool {
        matches!(self, Line::Row(_) | Line::Attention(_))
    }
}

/// One filter chip: its label, its count (left out when narrow), its digit
/// key, and whether it is the one shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilterChip {
    pub label: String,
    /// The label when the chips are too wide for it ("Review"); empty when
    /// it has none.
    pub short: String,
    pub count: Option<u32>,
    pub key: String,
    pub selected: bool,
    /// The index `Screen::action` gets for a click on it.
    pub action: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    pub chips: Vec<FilterChip>,
    /// "Updated 2m ago · 7 open · nyx-term/nyx on GitHub" (the repository
    /// in mono).
    pub meta: Vec<Span>,
    /// The sort button at the right of the meta line ("Updated ▾").
    pub sort: Option<RowButton>,
}

/// A right-hand column of a row: an icon and a text in a tone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub icon: Option<Icon>,
    pub tone: Tone,
    pub text: String,
    /// The text in the mono font ("1/2", "6").
    pub mono: bool,
}

/// A pull request's row: its state icon, title, number and age; then its
/// author, branches, size and columns for checks, review and comments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub icon: Icon,
    pub tone: Tone,
    pub title: String,
    /// "#418".
    pub number: String,
    /// "2h".
    pub age: String,
    /// A dashed "Draft" chip after the title.
    pub draft: bool,
    /// The author's name for the avatar, and shown after it unless
    /// `None` (left out when narrow).
    pub avatar: String,
    pub author: Option<String>,
    /// The head branch ("feat/history-palette"), in mono; cut in its
    /// middle when long, so both its ends show.
    pub branches: String,
    /// "→ main", kept whole after it; empty when the base is the
    /// repository's default branch.
    pub base: String,
    /// "43 files", for large ones.
    pub files: Option<String>,
    /// Checks ("1/2" with ✕ in danger; "—" dim when there are none).
    pub checks: Cell,
    /// "Review pending", "Your review", …
    pub review: Cell,
    /// The comment count, `None` when narrow or when there are none.
    pub comments: Option<Cell>,
    /// The comments column is shown (not narrow): a row without comments
    /// keeps its room blank.
    pub comments_column: bool,
}

/// A row of "Needs your attention": why the pull request needs you, as a
/// chip with an icon, under its title.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttentionRow {
    pub icon: Icon,
    pub tone: Tone,
    pub title: String,
    pub number: String,
    pub age: String,
    pub author: String,
    /// The author's name for the avatar: "you" is said, but the avatar
    /// has the same initials as everywhere else.
    pub avatar: String,
    pub reason: ChipView,
}

/// The page of one pull request: rows laid out by the screen, of which
/// only those whole in view come, each with where it starts from the top
/// of the body; and the merge box or the reply field pinned at the bottom.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PullView {
    pub rows: Vec<(f32, PullRow)>,
    /// Pinned under the rows.
    pub dock: Option<Dock>,
    /// The height of the rows' part of the body (above the dock).
    pub room: f32,
    /// Pinned over the rows once the page's header (its title and tabs)
    /// has scrolled out: the rows scroll under it.
    pub pinned: Option<PinnedView>,
}

impl PullView {
    /// Where a notice goes from the top of the body, in points: under the
    /// pinned strip, or under the header's row of buttons while it shows,
    /// never over them.
    pub fn notice_top(&self) -> f32 {
        if self.pinned.is_some() {
            return PIN_H;
        }
        self.rows.iter().find(|(_, r)| matches!(r.kind, PullKind::Top { .. })).map_or(0.0, |(y, r)| (y + r.height).max(0.0))
    }
}

/// Height of the strip pinned over a long page.
pub const PIN_H: f32 = 36.0;

/// The compact header pinned over a page scrolled past its own: ← back,
/// "#418" and the title (cut at its end), the state's pill, and the
/// tabs with their counts, which click as the full header's do.
#[derive(Clone, Debug, PartialEq)]
pub struct PinnedView {
    pub back: ActionView,
    pub number: String,
    pub title: String,
    pub chip: ChipView,
    pub tabs: Vec<(String, Option<u32>, bool, u8)>,
}

/// What is pinned at the bottom of a pull request's page.
#[derive(Clone, Debug, PartialEq)]
pub enum Dock {
    Merge(MergeView),
    /// A reply being written (the field and its Send button).
    Reply(ReplyView),
}

impl Dock {
    pub fn height(&self) -> f32 {
        match self {
            Dock::Merge(m) => m.height,
            Dock::Reply(r) => r.height(),
        }
    }
}

/// A reply being written: what to, and the field.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReplyView {
    /// "Comment on #418", "Reply to Kenji Mori on rank.rs".
    pub title: String,
    pub field: FieldView,
    /// "Cancel Esc" at the right of the title: lets the field go and
    /// keeps the draft.
    pub cancel: Option<ActionView>,
}

impl ReplyView {
    pub fn height(&self) -> f32 {
        Self::height_for(self.field.rows)
    }

    /// The height of one whose field has `rows` lines.
    pub fn height_for(rows: usize) -> f32 {
        24.0 + FieldView::height(rows) + 2.0 * 12.0
    }
}

/// The merge box. Folded (`open` false) it is one bar: the state's icon,
/// one line of why (cut), and the button with the chosen method ("Squash
/// and merge ▾"), which opens the box as `m` does. Open: the methods the
/// repository allows, the whole sentence, and the button. A merged,
/// closed or draft pull request has only its bar, in its tone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MergeView {
    pub methods: Vec<MethodView>,
    /// Blocked (danger, ✕), ready (mint, ✓), or neither: it can be
    /// merged past what the message says (amber, ⚠ "Can merge.").
    pub blocked: bool,
    pub ready: bool,
    /// The bar's icon, tone and word when it is not one of the three
    /// above (merged, closed, draft): `None` for those.
    pub state: Option<(Icon, Tone, String)>,
    /// The sentence after "Blocked." or "Ready.", in lines as laid out.
    pub message: Vec<String>,
    /// "Squash and merge ⌘↩"; disabled while blocked. No label: none.
    pub button: ActionView,
    /// The open box's button label when the method is named above it
    /// ("Merge"): a method is never named twice.
    pub open_label: Option<String>,
    /// A dim line where no method is allowed.
    pub note: Option<String>,
    /// Open: the whole box; else the bar.
    pub open: bool,
    /// What a click on the folded bar's button does (open the box).
    pub expand: u8,
    /// `m` put the keys on it: ←/→ change the method.
    pub focused: bool,
    /// The methods can be chosen: merging is not blocked, or auto-merge
    /// is offered. Else they are drawn alike, dim, and take no click.
    pub live: bool,
    pub height: f32,
}

/// A method of the segmented control.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MethodView {
    pub label: String,
    pub selected: bool,
    pub available: bool,
    /// Why it is off ("Off: branch has a merge commit").
    pub reason: Option<String>,
    /// The index `Screen::action` gets for a click on it.
    pub action: u8,
}

/// Height of the method buttons of the merge box.
pub const METHOD_H: f32 = 46.0;
/// Height of a line of the merge box's sentence.
pub const MESSAGE_LINE: f32 = 18.0;
/// Height of the folded merge bar.
pub const BAR_H: f32 = 44.0;

impl MergeView {
    /// The open box's height with `lines` lines of message, padding
    /// included: the methods (`methods`) or the note in place of them
    /// (`note`), the message over the whole width, the button under it.
    pub fn height_for(lines: usize, methods: bool, note: bool) -> f32 {
        let top = if methods {
            METHOD_H + 10.0
        } else if note {
            MESSAGE_LINE + 6.0
        } else {
            0.0
        };
        2.0 * 12.0 + top + lines.max(1) as f32 * MESSAGE_LINE + 8.0 + 28.0
    }
}

/// The left rail of the timeline: a dot with an icon on the first row of
/// an item, the line down the rows after it. A row with a rail has the
/// rail's column at its left whatever its indent, so the line is one
/// straight line from one dot to the next; `Blank` keeps the column
/// without a line (after the last item).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Rail {
    #[default]
    None,
    Dot(Icon, Tone),
    Line,
    Blank,
}

/// Width taken by the timeline's rail, gap included.
pub const RAIL_W: f32 = 34.0;
/// The centre of the rail's line from the left of its column.
pub const RAIL_X: f32 = 12.0;

/// What a row's card part is filled with: a card of the page (surface-2),
/// a comment's box (surface-1), or the strip at the head of a box
/// (surface-2, a line under it).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fill {
    #[default]
    Card,
    Box,
    Strip,
}

/// One row of a pull request's page. `height` is decided by the screen;
/// `indent` is from the left of the body (or of the card's padding), and
/// a click on a row with `hit` goes to `Screen::action` with it. The rows
/// of one comment's box share its `group` (its stop): selected, they are
/// all marked, and under the pointer the whole box lights.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PullRow {
    pub height: f32,
    pub indent: f32,
    pub card: Option<CardPart>,
    pub fill: Fill,
    pub rail: Rail,
    pub hit: Option<u8>,
    pub group: Option<usize>,
    /// The stops of the outermost box it is in (first, last): the pointer
    /// on any of them lights that box's border.
    pub outer: Option<(usize, usize)>,
    pub selected: bool,
    pub kind: PullKind,
}

/// What a row of a pull request's page shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PullKind {
    /// Room.
    #[default]
    Space,
    /// "← Pull requests Esc" left, buttons right ("Checkout c", "GitHub o").
    Top { back: ActionView, buttons: Vec<ActionView> },
    /// A line of the title, 18pt semibold; the last one ends with the
    /// number in mono ("#418").
    Title { text: String, number: Option<String> },
    /// The state chip, the author's avatar, and "you want to merge 4
    /// commits into main from feat/history-palette".
    State { chip: ChipView, avatar: String, text: Vec<Span> },
    /// The tabs: label, count, selected, the index for a click; "[ ] tabs"
    /// at the right.
    Tabs(Vec<(String, Option<u32>, bool, u8)>),
    /// A line of text, laid out by the screen. Mono spans are inline code
    /// (drawn on a code background).
    Text { spans: Vec<Span>, size: f32, bold: bool },
    /// A card's title and a dim note after it ("Checks  1 failing, 1
    /// passed").
    Heading { title: String, note: String },
    /// A check: its icon, name, an amber "Required" pill when it is, the
    /// word in its tone, the note ("after 1m 48s · error…"), and "Details
    /// ↩" while it has a page; its `controls` (Log, Re-run…) at the right,
    /// only while it is selected or under the pointer.
    Check { icon: Icon, tone: Tone, name: String, required: bool, word: String, note: String, details: bool, controls: Vec<ItemControl> },
    /// A labelled line in a card ("Reviewers", "Labels"): the label on the
    /// first row only, then the items; `controls` (a reviewer's Re-request
    /// review, Remove request) at the right of the row, shown only while it
    /// is selected or under the pointer, so rows never make room for them.
    Field { label: Option<String>, items: Vec<FieldItem>, controls: Vec<ItemControl> },
    /// A timeline item's headline (a comment box's head): an avatar or
    /// not, what happened, its age at the right; `controls` (Quote reply,
    /// Edit, Delete) left of the age, only while it is selected or under
    /// the pointer.
    Event { avatar: Option<String>, text: Vec<Span>, age: String, controls: Vec<ItemControl> },
    /// A commit: its author's avatar when given, short SHA (mono, dim),
    /// subject, its CI's mark when known (✓ ✗ ●, in its tone), its age.
    Commit { sha: String, subject: String, age: Option<String>, avatar: Option<String>, ci: Option<Tone> },
    /// A review thread's place: the path in mono (cut in its middle, the
    /// file name kept) and ":18", "Resolved" / "Outdated" pills, a dim
    /// note ("3 comments · Kenji Mori" when folded, "▸" before it then),
    /// and `controls` at the right while selected or under the pointer.
    Place { path: String, line: String, chips: Vec<ChipView>, folded: bool, note: String, controls: Vec<ItemControl> },
    /// A line of a thread's code, as a diff line: its number and text;
    /// `lit` on the lines a multi-line thread is on. `first` and `last`
    /// round the box's corners.
    Code { number: String, text: String, kind: Kind, lit: bool, first: bool, last: bool },
    /// A changed file: status letter in its tone, the path, its counts.
    File { letter: String, tone: Tone, path: String, added: u32, removed: u32 },
    /// A line of state inside the page ("Loading the pull request…", an
    /// error), with an icon and a button.
    Note { icon: Icon, tone: Tone, text: String, button: Option<ActionView> },
    /// A line of a comment's or the description's body as GitHub renders
    /// it (`rich`), with the stop of its links and folds that is selected.
    Rich { line: super::rich::RichLine, focus: Option<u32> },
    /// The controls under a comment or a thread: reactions and the
    /// picker's ☺ from the left, buttons (Reply…, Resolve conversation,
    /// Edit, Delete) from the right.
    Controls { left: Vec<ItemControl>, right: Vec<ItemControl> },
}

/// A control on an item of the page; its clicks come as `Hit::GitItem`.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemControl {
    /// A reaction: its emoji and how many reacted (none in the picker),
    /// lit when the viewer is one of them.
    Reaction { emoji: String, count: u32, mine: bool, hit: u32, key: Option<String> },
    /// A small button ("Reply…", "Edit").
    Button { button: ButtonView, hit: u32 },
    /// Add a reaction: a 24×20 outlined ghost button with ☺.
    React { hit: u32 },
}

/// An item of a `Field` row.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldItem {
    /// A person: avatar, name, and their state as an icon and a word.
    Person { name: String, icon: Icon, tone: Tone, word: String },
    /// A label: an outlined chip in the label's colour.
    Label { name: String, tone: Tone },
}

const NONE: Rgba = [0.0; 4];
/// Height of a reaction's pill.
const PILL_H: f32 = 22.0;
/// Room between the items of a row's second line, and its padding.
const GAP: f32 = 10.0;
const PAD: f32 = 10.0;

// Shared bits -----------------------------------------------------------------

/// A row's background: selected, hovered, or nothing.
fn row_fill(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, selected: bool, hover: bool) {
    widgets::row_fill(ui, out, r, selected, hover, false);
}

/// Dim text where it is drawn: raised on a hover, lighter on a selection.
fn dim_on(selected: bool, hover: bool) -> Rgba {
    if selected {
        DIM_SELECTED
    } else if hover {
        DIM_RAISED
    } else {
        DIM
    }
}

/// `free` shared out between things `wants` wide: each gets what it
/// wants up to an even share of what is left, the narrow ones first, so
/// what one does not need goes to the others.
fn fair_shares(wants: &[f32], free: f32) -> Vec<f32> {
    let mut order: Vec<usize> = (0..wants.len()).collect();
    order.sort_by(|&a, &b| wants[a].total_cmp(&wants[b]));
    let mut out = vec![0.0; wants.len()];
    let mut left = free;
    for (k, &i) in order.iter().enumerate() {
        let share = left / (order.len() - k) as f32;
        out[i] = wants[i].min(share);
        left -= out[i];
    }
    out
}

/// `t` cut in its middle to `max` (`widgets::cut_middle`), drawn at (`x`,
/// `cy`); its width.
fn text_cut_middle(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, t: &str, style: widgets::Style, max: f32) -> f32 {
    let (font, size, _) = style;
    let max = max.max(0.0);
    let shown = widgets::cut_middle(ui, t, font, size, max);
    let w = ui.width(&shown, font, size).min(max);
    text(out, x, cy, shown, style, Some(max));
    w
}

/// Spans from `x` up to `right`, plain ones in `plain`, mono ones in the
/// mono font, each in its tone; the last that does not fit is cut. Where
/// they end.
fn spans(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, right: f32, sps: &[Span], (size, plain): (f32, Font)) -> f32 {
    let s = ui.s;
    let mut at = x;
    for sp in sps {
        let room = right - at;
        if room <= 4.0 * s {
            break;
        }
        let font = if sp.mono { Font::Mono } else { plain };
        at += text_cut(ui, out, at, cy, &sp.text, (font, size, tone(sp.tone)), room);
    }
    at
}

/// A button whose clicks go to `Screen::action`; its rect. A disabled one
/// takes no click: it goes to what is under it.
fn action(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, b: &ButtonView, act: u8, size: ButtonSize) -> Rect {
    let hit = Hit::GitAction(act);
    let hov = ui.hover == hit && !b.disabled;
    let r = widgets::button(ui, out, x, cy, b, size, hov);
    if !b.disabled {
        ui.hits.push((r, hit));
    }
    r
}

// The list ------------------------------------------------------------------

/// Draw line `l` of the list in `r`.
pub(in crate::ui) fn draw_line(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, l: &Line, selected: bool, hover: bool) {
    match l {
        Line::Head(h) => head(ui, out, r, h),
        Line::Row(row) => pr_row(ui, out, r, row, selected, hover),
        Line::Attention(a) => attention(ui, out, r, a, selected, hover),
        Line::More(t) => {
            let s = ui.s;
            let cy = r.y + r.h / 2.0;
            let x = r.x + PAD * s;
            icon(out, Icon::Clock, x, cy - 7.0 * s, 14.0 * s, DIM);
            text_cut(ui, out, x + 22.0 * s, cy, t, (Font::Ui, 12.5 * s, DIM), r.x + r.w - x - 22.0 * s);
        }
    }
}

const FILTER_H: f32 = 28.0;
const FILTER_SIZE: f32 = 12.5;
const FILTER_GAP: f32 = 6.0;

/// How the filter chips are drawn: with their counts, with their keys
/// (only beside a count, so a lone keycap is not read as one), with
/// their short labels, with less room inside them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ChipFit {
    count: bool,
    key: bool,
    short: bool,
    tight: bool,
}

/// From the fullest to the barest: the keys go first, then the long
/// labels ("Review requested" is "Review"), then room inside the chips,
/// and the counts (what a chip is for) only last. The last scrolls to the
/// chosen chip when even it is too wide.
const CHIP_FITS: [ChipFit; 5] = [
    ChipFit { count: true, key: true, short: false, tight: false },
    ChipFit { count: true, key: false, short: false, tight: false },
    ChipFit { count: true, key: false, short: true, tight: false },
    ChipFit { count: true, key: false, short: true, tight: true },
    ChipFit { count: false, key: false, short: true, tight: true },
];

impl ChipFit {
    /// Room at each end of a chip, and between its label and its count.
    fn pads(self) -> (f32, f32) {
        if self.tight { (8.0, 4.0) } else { (11.0, 6.0) }
    }
}

impl FilterChip {
    fn label_for(&self, fit: ChipFit) -> &str {
        if fit.short && !self.short.is_empty() { &self.short } else { &self.label }
    }

    fn count_for(&self, fit: ChipFit) -> Option<u32> {
        self.count.filter(|_| fit.count)
    }

    fn key_for(&self, fit: ChipFit) -> Option<&str> {
        (fit.key && self.count_for(fit).is_some() && !self.key.is_empty()).then_some(self.key.as_str())
    }
}

/// Width of a filter chip drawn as `fit` says.
fn filter_width(ui: &mut Ui, c: &FilterChip, fit: ChipFit) -> f32 {
    let s = ui.s;
    let (pad, inner) = fit.pads();
    let mut w = pad * s + ui.width(c.label_for(fit), Font::UiMedium, FILTER_SIZE * s) + pad * s;
    if let Some(n) = c.count_for(fit) {
        w += widgets::counter_width(ui, &n.to_string()) + inner * s;
    }
    if let Some(k) = c.key_for(fit) {
        w += widgets::keycap_width(ui, k) + inner * s;
    }
    w
}

/// The fullest way the chips `chips` fit in `room` (`CHIP_FITS`), with
/// their widths; else the barest.
fn chip_fit(ui: &mut Ui, chips: &[FilterChip], room: f32) -> (ChipFit, Vec<f32>) {
    let gap = FILTER_GAP * ui.s;
    let mut out = (CHIP_FITS[CHIP_FITS.len() - 1], Vec::new());
    for f in CHIP_FITS {
        let widths: Vec<f32> = chips.iter().map(|c| filter_width(ui, c, f)).collect();
        let fits = widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32 <= room + 0.01;
        out = (f, widths);
        if fits {
            break;
        }
    }
    out
}

/// The filter chips, then the line under them. Keys go first when the
/// chips are too wide, then long labels, then counts (what a chip is
/// for, kept the longest); past that the row starts at a chip that leaves
/// the chosen one in view.
fn head(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, h: &Head) {
    let (s, hair) = (ui.s, ui.hair);
    let cy = r.y + FILTER_H * s / 2.0;
    let right = r.x + r.w;
    let gap = FILTER_GAP * s;
    let (fit, widths) = chip_fit(ui, &h.chips, r.w);
    let (pad, inner) = fit.pads();
    let first = chips_from(&widths, h.chips.iter().position(|c| c.selected), r.w, gap);
    let mut x = r.x;
    for (c, &w) in h.chips.iter().zip(&widths).skip(first) {
        if x + w > right + 0.01 {
            break;
        }
        let hit = Hit::GitAction(c.action);
        let rect = Rect::new(x, cy - FILTER_H * s / 2.0, w, FILTER_H * s);
        let (fill, border, color, nc) = if c.selected {
            (SELECTED, SELECTED_BORDER, MINT, MINT)
        } else {
            (if ui.hover == hit { HOVER } else { NONE }, BORDER, TEXT_2, DIM)
        };
        framed(out, rect, FILTER_H * s / 2.0, fill, border, hair);
        let mut at = x + pad * s;
        let label = c.label_for(fit);
        text(out, at, cy, label, (Font::UiMedium, FILTER_SIZE * s, color), None);
        at += ui.width(label, Font::UiMedium, FILTER_SIZE * s) + inner * s;
        // The count on its own counter pill.
        if let Some(n) = c.count_for(fit) {
            at += widgets::counter(ui, out, at, cy, &n.to_string(), nc) + inner * s;
        }
        if let Some(k) = c.key_for(fit) {
            widgets::keycap(ui, out, at, cy, k, DIM);
        }
        ui.hits.push((rect, hit));
        x += w + gap;
    }
    let my = r.y + (FILTER_H + 8.0 + 9.0) * s;
    let x = r.x + PAD * s;
    let size = 12.0 * s;
    // The sort button at the line's right; the line keeps what is left.
    let mut end = right - PAD * s;
    if let Some(b) = &h.sort {
        let bw = widgets::button_width(ui, &b.button, widgets::ButtonSize::Toolbar);
        if bw < r.w / 2.0 {
            let hit = Hit::GitAction(b.action);
            let on = ui.hover == hit;
            let br = widgets::button(ui, out, right - bw, my, &b.button, widgets::ButtonSize::Toolbar, on);
            ui.hits.push((br, hit));
            end = br.x - 8.0 * s;
        }
    }
    let mut at = x;
    for sp in &h.meta {
        let room = end - at;
        if room <= 4.0 * s {
            break;
        }
        let font = if sp.mono { Font::Mono } else { Font::Ui };
        at += text_cut(ui, out, at, my, &sp.text, (font, size, tone(sp.tone)), room);
    }
}

/// The first of chips `widths` wide to draw in `room` so that the chosen
/// one is whole: 0 when it fits from the start, else the fewest chips
/// left out before it.
fn chips_from(widths: &[f32], chosen: Option<usize>, room: f32, gap: f32) -> usize {
    let Some(c) = chosen.filter(|&c| c < widths.len()) else { return 0 };
    let mut first = 0;
    while first < c && widths[first..=c].iter().sum::<f32>() + gap * (c - first) as f32 > room + 0.01 {
        first += 1;
    }
    first
}

/// The dashed "Draft" chip after a draft's title.
fn draft_chip() -> ChipView {
    ChipView { text: "Draft".into(), style: ChipStyle::Dashed, tone: Tone::Dim, ..ChipView::default() }
}

/// A right-hand column of a row, `w` wide from `x`: its icon, then its
/// text cut to the column.
fn cell(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, c: &Cell, (icon_size, w): (f32, f32), dim: Rgba) {
    let s = ui.s;
    let color = if c.tone == Tone::Dim { dim } else { tone(c.tone) };
    let mut at = x;
    if let Some(i) = c.icon {
        icon(out, i, at, cy - icon_size * s / 2.0, icon_size * s, color);
        at += (icon_size + 4.0) * s;
    }
    let font = if c.mono { Font::Mono } else { Font::Ui };
    if x + w - at > 4.0 * s {
        text_cut(ui, out, at, cy, &c.text, (font, 12.0 * s, color), x + w - at);
    }
}

/// A pull request: state icon, title, draft chip, number and age; under
/// the title its author, branches, size, checks, review and comments.
fn pr_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, row: &Row, selected: bool, hover: bool) {
    let s = ui.s;
    row_fill(ui, out, r, selected, hover);
    let dim = dim_on(selected, hover);
    let x = r.x + PAD * s;
    let right = r.x + r.w - PAD * s;
    let (cy1, cy2) = (r.y + r.h / 2.0 - 10.5 * s, r.y + r.h / 2.0 + 10.5 * s);
    icon(out, row.icon, x, cy1 - 8.0 * s, 16.0 * s, tone(row.tone));
    let tx = x + 24.0 * s;
    // The first line: age in its column, then the title and what follows it.
    let mut end = right;
    if !row.age.is_empty() {
        let w = ui.width(&row.age, Font::Ui, 12.0 * s);
        if right - w > tx {
            text(out, right - w, cy1, row.age.clone(), (Font::Ui, 12.0 * s, dim), None);
        }
        end = right - w.max(26.0 * s) - 8.0 * s;
    }
    let chip = draft_chip();
    let draft_w = if row.draft { chip_width(ui, &chip) + 8.0 * s } else { 0.0 };
    let number_w = if row.number.is_empty() { 0.0 } else { ui.width(&row.number, Font::Mono, 12.0 * s) + 8.0 * s };
    let room = (end - tx - draft_w - number_w).max(0.0);
    let mut at = tx + text_cut(ui, out, tx, cy1, &row.title, (Font::UiMedium, 13.5 * s, TEXT), room);
    if row.draft && at + draft_w <= end {
        widgets::chip(ui, out, at + 8.0 * s, cy1, &chip);
        at += draft_w;
    }
    if number_w > 0.0 && at + number_w <= end + 0.01 {
        text(out, at + 8.0 * s, cy1, row.number.clone(), (Font::Mono, 12.0 * s, dim), None);
    }
    // The second line: fixed columns from the right, while they fit.
    let left = tx + 16.0 * s + GAP * s;
    let mut end = right;
    let fits = |w: f32, end: &mut f32| {
        if *end - w < left {
            return None;
        }
        *end -= w;
        let at = *end;
        *end -= GAP * s;
        Some(at)
    };
    // The comments column keeps its place when a row has none, so the
    // columns line up from row to row.
    match &row.comments {
        Some(c) => {
            if let Some(at) = fits(COMMENTS_W * s, &mut end) {
                cell(ui, out, at, cy2, c, (13.0, COMMENTS_W * s), dim);
            }
        }
        None if row.comments_column => {
            fits(COMMENTS_W * s, &mut end);
        }
        None => {}
    }
    let mut columns = true;
    match fits(REVIEW_W * s, &mut end) {
        Some(at) => cell(ui, out, at, cy2, &row.review, (14.0, REVIEW_W * s), dim),
        None => columns = false,
    }
    if columns {
        match fits(CHECKS_W * s, &mut end) {
            Some(at) => cell(ui, out, at, cy2, &row.checks, (14.0, CHECKS_W * s), dim),
            None => columns = false,
        }
    }
    if columns && let Some(f) = &row.files {
        let w = ui.width(f, Font::Mono, 12.0 * s);
        if let Some(at) = fits(w, &mut end) {
            text(out, at, cy2, f.clone(), (Font::Mono, 12.0 * s, dim), None);
        }
    }
    let mut at = tx;
    if end - at >= 16.0 * s {
        at += widgets::avatar(ui, out, at, cy2, &row.avatar) + GAP * s;
    }
    if let Some(a) = &row.author
        && end - at > 8.0 * s
    {
        at += text_cut(ui, out, at, cy2, a, (Font::Ui, 12.0 * s, TEXT_2), (end - at).min(AUTHOR_W * s)) + GAP * s;
    }
    if end - at > 8.0 * s {
        // The head cut in the middle (both ends of a branch name tell it
        // apart), about half of each side kept; "→ base" after it whole.
        let size = 12.0 * s;
        let bw = if row.base.is_empty() { 0.0 } else { ui.width(&row.base, Font::Mono, size) + ui.width(" ", Font::Mono, size) };
        let head_room = if bw > 0.0 && end - at - bw >= 48.0 * s { end - at - bw } else { end - at };
        let b = widgets::cut_middle(ui, &row.branches, Font::Mono, size, head_room);
        let hw = ui.width(&b, Font::Mono, size);
        text(out, at, cy2, b, (Font::Mono, size, dim), None);
        if bw > 0.0 && at + hw + bw <= end + 0.5 {
            text(out, at + hw + ui.width(" ", Font::Mono, size), cy2, row.base.clone(), (Font::Mono, size, dim), None);
        }
    }
}

/// A row of "Needs your attention": icon, title and number, age; under
/// them the author and the reason's chip.
fn attention(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, a: &AttentionRow, selected: bool, hover: bool) {
    let s = ui.s;
    row_fill(ui, out, r, selected, hover);
    let x = r.x + PAD * s;
    let right = r.x + r.w - PAD * s;
    let (cy1, cy2) = (r.y + r.h / 2.0 - 10.0 * s, r.y + r.h / 2.0 + 10.0 * s);
    icon(out, a.icon, x, cy1 - 8.0 * s, 16.0 * s, tone(a.tone));
    let tx = x + 24.0 * s;
    let dim = if selected { DIM_SELECTED } else { DIM };
    let mut end = right;
    if !a.age.is_empty() {
        let w = ui.width(&a.age, Font::Ui, 12.0 * s);
        if right - w > tx {
            text(out, right - w, cy1, a.age.clone(), (Font::Ui, 12.0 * s, dim), None);
        }
        end = right - w.max(26.0 * s) - 8.0 * s;
    }
    let number_w = if a.number.is_empty() { 0.0 } else { ui.width(&a.number, Font::Mono, 12.0 * s) + 8.0 * s };
    let tw = text_cut(ui, out, tx, cy1, &a.title, (Font::UiMedium, 13.0 * s, TEXT), (end - tx - number_w).max(0.0));
    if number_w > 0.0 && tx + tw + number_w <= end + 0.01 {
        let c = if selected { DIM_SELECTED } else { DIM_RAISED };
        text(out, tx + tw + 8.0 * s, cy1, a.number.clone(), (Font::Mono, 12.0 * s, c), None);
    }
    let mut at = tx;
    if right - at >= 16.0 * s {
        at += widgets::avatar(ui, out, at, cy2, &a.avatar) + 8.0 * s;
    }
    let cw = if a.reason.text.is_empty() { 0.0 } else { chip_width(ui, &a.reason) };
    let room = right - at - if cw > 0.0 { cw + 8.0 * s } else { 0.0 };
    if room > 8.0 * s {
        at += text_cut(ui, out, at, cy2, &a.author, (Font::Ui, 12.0 * s, TEXT_2), room.min(AUTHOR_W * s)) + 8.0 * s;
    }
    if cw > 0.0 && at + cw <= right + 0.01 {
        chip(ui, out, at, cy2, &a.reason);
    }
}

// The page ------------------------------------------------------------------

/// Draw a pull request's page in `body` (the list's rect).
pub(in crate::ui) fn draw_pull(ui: &mut Ui, out: &mut Vec<Prim>, body: Rect, v: &PullView) {
    let s = ui.s;
    let dock_h = v.dock.as_ref().map_or(0.0, |d| d.height() * s);
    // Rows stay above the dock, and in the body.
    let mut bottom = body.y + body.h;
    if v.dock.is_some() {
        bottom -= dock_h;
        if v.room > 0.0 {
            bottom = bottom.max(body.y + v.room * s).min(body.y + body.h - dock_h);
        }
    }
    // The rows scroll under the pinned strip: cut to below it.
    let pin_h = if v.pinned.is_some() { (PIN_H * s).min(body.h) } else { 0.0 };
    let lo = body.y + pin_h;
    // The rail goes on from the row before: a dot under a line or a dot
    // has the line up to it.
    let mut joined = false;
    for (y, row) in &v.rows {
        let above = std::mem::replace(&mut joined, matches!(row.rail, Rail::Line | Rail::Dot(..)));
        let (top, h) = (body.y + y * s, row.height * s);
        if top + h <= lo + 0.5 || top >= bottom - 0.5 || h <= 0.0 {
            continue;
        }
        // A row only partly above the dock or the body's top shows its part.
        let from = widgets::mark(ui, out);
        pull_row_in(ui, out, Rect::new(body.x, top, body.w, h), row, above);
        if top < lo - 0.5 || top + h > bottom + 0.5 {
            widgets::clip_band(ui, out, from, lo, bottom);
        }
    }
    if let Some(p) = &v.pinned {
        pinned(ui, out, Rect::new(body.x, body.y, body.w, pin_h), p);
    }
    if let Some(d) = &v.dock {
        let r = Rect::new(body.x, body.y + body.h - dock_h, body.w, dock_h);
        match d {
            Dock::Merge(m) => merge(ui, out, r, m),
            Dock::Reply(rv) => reply(ui, out, r, rv),
        }
    }
}

/// The strip pinned over a page scrolled past its header, in `r`:
/// surface-1 with a line under it; ← at the left, the tabs at the right,
/// "#418" and the title between (cut at its end), then the state's pill.
/// Short of room the tabs lose their counts, then the pill goes; the
/// title keeps at least a few words.
fn pinned(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, p: &PinnedView) {
    let (s, hair) = (ui.s, ui.hair);
    if r.h <= 0.0 {
        return;
    }
    quad(out, r, 0.0, SURFACE_1);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    // The rows under it are cut to below it, their hits too: a click on
    // the strip's ground is the panel's.
    let cy = r.y + r.h / 2.0;
    let right = r.x + r.w;
    let back = ButtonView { label: "←".into(), keys: None, icon: None, kind: ButtonKind::Ghost, ..p.back.button.clone() };
    let br = action(ui, out, r.x, cy, &back, p.back.action, ButtonSize::Toolbar);
    let x = br.x + br.w + 8.0 * s;
    let (size, count_size, gap) = (12.5 * s, 11.0 * s, 14.0 * s);
    let tab_w = |ui: &mut Ui, counts: bool| -> Vec<f32> {
        p.tabs.iter().map(|(l, n, _, _)| ui.width(l, Font::UiMedium, size) + n.filter(|_| counts).map_or(0.0, |n| 5.0 * s + ui.width(&n.to_string(), Font::Mono, count_size))).collect()
    };
    let total = |ws: &[f32]| ws.iter().sum::<f32>() + gap * ws.len().saturating_sub(1) as f32;
    let number_w = ui.width(&p.number, Font::Mono, 12.0 * s) + 6.0 * s;
    let chip_w = widgets::chip_width(ui, &p.chip) + 8.0 * s;
    // The title's least: its number and a few words.
    let least = number_w + 60.0 * s;
    let mut counts = true;
    let mut widths = tab_w(ui, true);
    if right - total(&widths) - 12.0 * s - chip_w - x < least {
        counts = false;
        widths = tab_w(ui, false);
    }
    let tabs_x = right - total(&widths);
    let with_chip = tabs_x - 12.0 * s - chip_w - x >= least;
    // The tabs, a mint bar under the chosen one.
    let mut tx = tabs_x;
    for ((label, n, selected, act), w) in p.tabs.iter().zip(&widths) {
        if tx < x {
            break;
        }
        let color = if *selected || ui.hover == Hit::GitAction(*act) { TEXT } else { DIM_RAISED };
        text(out, tx, cy, label.clone(), (Font::UiMedium, size, color), None);
        if let Some(n) = n.filter(|_| counts) {
            let lw = ui.width(label, Font::UiMedium, size);
            text(out, tx + lw + 5.0 * s, cy, n.to_string(), (Font::Mono, count_size, DIM), None);
        }
        if *selected {
            quad(out, Rect::new(tx, r.y + r.h - 2.0 * s, *w, 2.0 * s), 0.0, MINT);
        }
        ui.hits.push((Rect::new(tx - gap / 2.0, r.y, w + gap, r.h), Hit::GitAction(*act)));
        tx += w + gap;
    }
    // The number and the title, then the pill after the title.
    let end = tabs_x - 12.0 * s - if with_chip { chip_w } else { 0.0 };
    if end - x <= number_w {
        return;
    }
    text(out, x, cy, p.number.clone(), (Font::Mono, 12.0 * s, DIM), None);
    let tx = x + number_w;
    let tw = text_cut(ui, out, tx, cy, &p.title, (Font::UiMedium, 13.0 * s, TEXT), end - tx);
    if with_chip {
        chip(ui, out, tx + tw + 8.0 * s, cy, &p.chip);
    }
}

/// A comment box's body under the pointer: a shade over surface-1.
const BOX_HOVER: Rgba = crate::scene::rgb(0x252833, 1.0);

/// The rail's part on a row in `r` (the rail's column): a dot with its
/// icon centred on the row's first 36 points, or the line. The line is
/// always at the column's `RAIL_X`, so it is unbroken from dot to dot: it
/// runs behind a dot (from the row's top when the rail comes from `above`),
/// the dot opaque over it.
fn rail(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, rail: Rail, above: bool) {
    let (s, hair) = (ui.s, ui.hair);
    let x = r.x + RAIL_X * s - hair / 2.0;
    match rail {
        Rail::None | Rail::Blank => {}
        Rail::Dot(i, t) => {
            let d = 24.0 * s;
            let dy = r.y + ((r.h.min(36.0 * s) - d) / 2.0).max(0.0);
            let from = if above { r.y } else { dy + d / 2.0 };
            if r.y + r.h > from {
                quad(out, Rect::new(x, from, hair, r.y + r.h - from), 0.0, BORDER);
            }
            let dx = r.x + RAIL_X * s - d / 2.0;
            framed(out, Rect::new(dx, dy, d, d), d / 2.0, SURFACE_1, BORDER, hair);
            icon(out, i, dx + 5.5 * s, dy + 5.5 * s, 13.0 * s, tone(t));
        }
        Rail::Line => quad(out, Rect::new(x, r.y, hair, r.h), 0.0, BORDER),
    }
}

/// The stop of the page the pointer is on: a stop's row (`GitAction`
/// from `pull::ITEM`) or a control of one (`GitItem`, `pull::item_code`).
fn hovered_stop(h: Hit) -> Option<usize> {
    use crate::gitpanel::pull::{ITEM, PICK_CODE};
    match h {
        Hit::GitAction(a) if (ITEM..u8::MAX).contains(&a) => Some((a - ITEM) as usize),
        Hit::GitItem(c) if c < PICK_CODE => ((c >> 8) as usize).checked_sub(1),
        _ => None,
    }
}

/// Row `row` of the page in `full`: the rail's column, its card's part
/// (or its comment box's), then the row in it.
fn pull_row_in(ui: &mut Ui, out: &mut Vec<Prim>, full: Rect, row: &PullRow, above: bool) {
    let (s, hair) = (ui.s, ui.hair);
    let mut r = full;
    if row.rail != Rail::None {
        rail(ui, out, r, row.rail, above);
        let w = (RAIL_W * s).min(r.w);
        r = Rect::new(r.x + w, r.y, r.w - w, r.h);
    }
    let boxed = row.card.is_some() && row.fill != Fill::Card;
    if let Some(part) = row.card {
        let hov = row.hit.is_some_and(|h| ui.hover == Hit::GitAction(h));
        let (fill, radius) = match row.fill {
            Fill::Card => (SURFACE_2, 12.0),
            Fill::Box if hov => (BOX_HOVER, 8.0),
            Fill::Box => (SURFACE_1, 8.0),
            Fill::Strip => (SURFACE_2, 8.0),
        };
        // The pointer anywhere on a box (a control of it too) lights its
        // whole border.
        let lit = boxed && row.outer.is_some_and(|(a, b)| hovered_stop(ui.hover).is_some_and(|k| (a..=b).contains(&k)));
        let border = if lit { widgets::BORDER_HOVER } else { BORDER };
        widgets::card_part_lined(ui, out, r, part, (radius * s, fill, border));
        if row.fill == Fill::Strip && !part.bottom() {
            quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, border);
        }
        // A selected comment: a bar down its box's left, in its rows.
        if boxed && row.selected {
            let rad = 8.0 * s;
            let top = if matches!(part, CardPart::Top | CardPart::Whole) { rad } else { 0.0 };
            let bottom = if part.bottom() { rad } else { 0.0 };
            quad(out, Rect::new(r.x + hair, r.y + top, 2.0 * s, (r.h - top - bottom).max(0.0)), 0.0, MINT);
        }
        r = Rect::new(r.x + CARD_PAD * s, r.y, (r.w - 2.0 * CARD_PAD * s).max(0.0), r.h);
    }
    let indent = (row.indent * s).min(r.w);
    r = Rect::new(r.x + indent, r.y, r.w - indent, r.h);
    pull_row(ui, out, r, row, boxed);
}

/// One row of the page in `r` (rail, indent and card padding taken off);
/// `boxed` when its box shows its selection and hover.
fn pull_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, row: &PullRow, boxed: bool) {
    let (s, hair) = (ui.s, ui.hair);
    let hit = row.hit.map(Hit::GitAction);
    let hov = hit.is_some_and(|h| ui.hover == h);
    if !boxed {
        widgets::row_fill(ui, out, r, row.selected, hov, row.card.is_some());
    }
    // The row's hit goes first, so buttons on it take their own clicks.
    if let Some(h) = hit {
        ui.hits.push((r, h));
    }
    // A group of checks and a check select as rows: what starts them (the
    // ▸ / ▾, the icon) keeps clear of the selection's bar.
    let c = if !boxed && hit.is_some() && matches!(row.kind, PullKind::Heading { .. } | PullKind::Check { .. }) {
        let inset = (widgets::SELECTION_BAR + 6.0) * s;
        Rect::new(r.x + inset, r.y, (r.w - inset).max(0.0), r.h)
    } else {
        r
    };
    let cy = c.y + c.h / 2.0;
    let right = c.x + c.w;
    match &row.kind {
        PullKind::Space => {}
        PullKind::Top { back, buttons } => {
            let (b, bs) = top_fit(ui, c.w, ButtonView { kind: ButtonKind::Ghost, ..back.button.clone() }, buttons);
            let br = action(ui, out, c.x, cy, &b, back.action, ButtonSize::Regular);
            let mut x = right;
            for a in bs.iter().rev() {
                let w = widgets::button_width(ui, &a.button, ButtonSize::Regular);
                if x - w < br.x + br.w + 8.0 * s {
                    break;
                }
                x -= w;
                action(ui, out, x, cy, &a.button, a.action, ButtonSize::Regular);
                x -= 8.0 * s;
            }
        }
        PullKind::Title { text: t, number } => {
            let nw = number.as_ref().map_or(0.0, |n| ui.width(n, Font::Mono, 15.0 * s) + 8.0 * s);
            let tw = text_cut(ui, out, c.x, cy, t, (Font::UiBold, 18.0 * s, TEXT), (c.w - nw).max(0.0));
            if let Some(n) = number
                && c.x + tw + nw <= right + 0.01
            {
                text(out, c.x + tw + 8.0 * s, cy, n.clone(), (Font::Mono, 15.0 * s, DIM), None);
            }
        }
        PullKind::State { chip: ch, avatar, text: t } => {
            let mut at = c.x;
            let cw = chip_width(ui, ch);
            if at + cw <= right {
                chip(ui, out, at, cy, ch);
                at += cw + 8.0 * s;
            }
            if at + 16.0 * s <= right {
                at += widgets::avatar(ui, out, at, cy, avatar) + 8.0 * s;
            }
            // The base and the head as branch chips, the words between.
            // The words keep their room; the chips share what is left,
            // each as wide as it needs up to an even share, so the head is
            // never starved by the base before it.
            let words: f32 = t.iter().filter(|sp| !sp.mono).map(|sp| ui.width(&sp.text, Font::Ui, 12.5 * s)).sum();
            let natural: Vec<f32> = t.iter().filter(|sp| sp.mono).map(|sp| widgets::branch_chip_width(ui, &sp.text)).collect();
            let free = (right - at - words - natural.len() as f32 * 6.0 * s).max(0.0);
            let shares = fair_shares(&natural, free);
            let mut chips = shares.into_iter();
            for sp in t {
                if right - at <= 4.0 * s {
                    break;
                }
                if sp.mono {
                    let room = chips.next().unwrap_or(0.0).min(right - at - 4.0 * s);
                    at += widgets::branch_chip(ui, out, at + 2.0 * s, cy, &sp.text, room) + 6.0 * s;
                } else {
                    at += text_cut(ui, out, at, cy, &sp.text, (Font::Ui, 12.5 * s, tone(sp.tone)), right - at);
                }
            }
        }
        PullKind::Tabs(tabs) => tab_row(ui, out, c, tabs),
        PullKind::Text { spans: sps, size, bold } => text_line(ui, out, c.x, cy, right, sps, (*size, *bold)),
        PullKind::Rich { line, focus } => super::rich::draw_line(ui, out, c, line, *focus),
        PullKind::Heading { title, note } => {
            let tw = text_cut(ui, out, c.x, cy, title, (Font::UiBold, 13.0 * s, TEXT), c.w);
            let at = c.x + tw + 8.0 * s;
            if right - at > 8.0 * s {
                text_cut(ui, out, at, cy, note, (Font::Ui, 12.0 * s, DIM), right - at);
            }
        }
        PullKind::Check { icon: i, tone: t, name, required, word, note, details, controls: ctl } => {
            let color = tone(*t);
            icon(out, *i, c.x, cy - 7.5 * s, 15.0 * s, color);
            let mut end = right;
            // Details ↩ (the row's own click) only on the check selected or
            // under the pointer, as its Log and Re-run.
            let over = ctl.iter().any(|x| matches!(x, ItemControl::Button { hit, .. } | ItemControl::React { hit } if ui.hover == Hit::GitItem(*hit)));
            let shows = row.selected || hov || over;
            // The name keeps its first 24 characters (or all of it): the
            // buttons give up their keycaps for it first.
            let pw = if *required { widgets::pill_width(ui, "Required") + widgets::PILL_AFTER * s } else { 0.0 };
            let ww = ui.width(word, Font::UiMedium, 12.5 * s);
            let first: String = name.chars().take(24).collect();
            let need = 23.0 * s + ui.width(&first, Font::UiMedium, 13.0 * s) + 8.0 * s + pw + if word.is_empty() { 0.0 } else { ww + 8.0 * s };
            let mut details_b = ButtonView { label: "Details".into(), kind: ButtonKind::Ghost, keys: Some("↩".into()), ..ButtonView::default() };
            let mut ctl: Vec<ItemControl> = ctl.clone();
            if shows {
                let dw = if *details { widgets::button_width(ui, &details_b, ButtonSize::Toolbar) + 8.0 * s } else { 0.0 };
                let cw = if ctl.is_empty() { 0.0 } else { controls_width(ui, &ctl) + 8.0 * s };
                if c.w - dw - cw < need {
                    details_b.keys = None;
                    for x in &mut ctl {
                        if let ItemControl::Button { button, .. } = x {
                            button.keys = None;
                        }
                    }
                }
            }
            let ctl = &ctl;
            if *details && shows {
                let b = details_b;
                let w = widgets::button_width(ui, &b, ButtonSize::Toolbar);
                if end - w > c.x + 80.0 * s {
                    // The row's hit is the button's too.
                    widgets::button(ui, out, end - w, cy, &b, ButtonSize::Toolbar, hov);
                    end -= w + 8.0 * s;
                }
            }
            // Log and Re-run, inline, only on the check selected or under
            // the pointer: the list stays one line a check.
            if !ctl.is_empty() && shows {
                let w = controls_width(ui, ctl);
                let x0 = (end - w).max(c.x + 140.0 * s);
                if x0 < end {
                    controls(ui, out, Rect::new(x0, c.y, end - x0, c.h), &[], ctl);
                    end = x0 - 8.0 * s;
                }
            }
            let mut at = c.x + 23.0 * s;
            let room = (end - at - pw - if word.is_empty() { 0.0 } else { ww + 8.0 * s }).max(0.0);
            at += text_cut(ui, out, at, cy, name, (Font::UiMedium, 13.0 * s, TEXT), room) + 8.0 * s;
            if *required && at + pw <= end + 0.5 {
                at += widgets::pill(ui, out, at, cy, "Required", Tone::Amber) + widgets::PILL_AFTER * s;
            }
            // The state's word whole, never cut (the name is, for it); the
            // note (how long it ran, why) where there is room for some of it.
            if !word.is_empty() && end - at >= ww - 0.5 {
                text(out, at, cy, word.clone(), (Font::UiMedium, 12.5 * s, color), None);
                at += ww + 8.0 * s;
            }
            if !note.is_empty() && end - at > 40.0 * s {
                text_cut(ui, out, at, cy, note, (Font::Ui, 12.0 * s, DIM), end - at);
            }
        }
        PullKind::Field { label, items, controls: ctl } => {
            // Its controls at the right while it is selected or under the
            // pointer (or one of them is), the items cut to the room left.
            let over = ctl.iter().any(|x| matches!(x, ItemControl::Button { hit, .. } | ItemControl::React { hit } if ui.hover == Hit::GitItem(*hit)));
            let mut end = right;
            if !ctl.is_empty() && (row.selected || hov || over) {
                let w = controls_width(ui, ctl);
                let x0 = (right - w).max(c.x + (FIELD_COL * s).min(c.w));
                controls(ui, out, Rect::new(x0, c.y, right - x0, c.h), &[], ctl);
                end = x0 - 8.0 * s;
            }
            field_row(ui, out, Rect::new(c.x, c.y, (end - c.x).max(0.0), c.h), label.as_deref(), items);
        }
        PullKind::Event { avatar, text: t, age, controls: ctl } => {
            let mut at = c.x;
            if let Some(a) = avatar
                && at + 16.0 * s <= right
            {
                at += widgets::avatar(ui, out, at, cy, a) + 8.0 * s;
            }
            let mut end = right;
            if !age.is_empty() {
                let w = ui.width(age, Font::Ui, 12.0 * s);
                if end - w > at {
                    text(out, end - w, cy, age.clone(), (Font::Ui, 12.0 * s, DIM), None);
                    end -= w + 10.0 * s;
                }
            }
            // Quote reply, Edit, Delete: on the comment selected or under
            // the pointer only, left of its age.
            let over = ctl.iter().any(|x| matches!(x, ItemControl::Button { hit, .. } | ItemControl::React { hit } if ui.hover == Hit::GitItem(*hit)));
            if !ctl.is_empty() && (row.selected || hov || over) {
                let w = controls_width(ui, ctl);
                let x0 = (end - w).max(at + 120.0 * s);
                if x0 < end {
                    controls(ui, out, Rect::new(x0, c.y, end - x0, c.h), &[], ctl);
                    end = x0 - 8.0 * s;
                }
            }
            // With an avatar the first span is the author's name: bold.
            match t.split_first() {
                Some((first, rest)) if avatar.is_some() && end - at > 4.0 * s => {
                    let room = end - at;
                    at += text_cut(ui, out, at, cy, &first.text, (Font::UiBold, 12.5 * s, tone(first.tone)), room);
                    spans(ui, out, at, cy, end, rest, (12.5 * s, Font::Ui));
                }
                _ => {
                    spans(ui, out, at, cy, end, t, (12.5 * s, Font::Ui));
                }
            }
        }
        PullKind::Commit { sha, subject, age, avatar, ci } => {
            let mut x = c.x;
            if let Some(a) = avatar
                && c.w > 120.0 * s
            {
                x += widgets::avatar(ui, out, x, cy, a) + 8.0 * s;
            }
            let sw = text_cut(ui, out, x, cy, sha, (Font::Mono, 12.0 * s, DIM), (right - x).max(0.0));
            let at = x + sw + 10.0 * s;
            let mut end = right;
            if let Some(a) = age {
                let w = ui.width(a, Font::Ui, 12.0 * s);
                if end - w > at {
                    text(out, end - w, cy, a.clone(), (Font::Ui, 12.0 * s, DIM), None);
                    end -= w + 10.0 * s;
                }
            }
            if let Some(t) = ci {
                let mark = match t {
                    Tone::Mint => "✓",
                    Tone::Danger => "✗",
                    _ => "●",
                };
                let w = ui.width(mark, Font::UiMedium, 12.0 * s);
                if end - w > at + 40.0 * s {
                    text(out, end - w, cy, mark, (Font::UiMedium, 12.0 * s, tone(*t)), None);
                    end -= w + 10.0 * s;
                }
            }
            if end - at > 8.0 * s {
                text_cut(ui, out, at, cy, subject, (Font::Ui, 12.5 * s, TEXT), end - at);
            }
        }
        PullKind::Place { path, line, chips, folded, note, controls: ctl } => {
            let mut end = right;
            let over = ctl.iter().any(|x| matches!(x, ItemControl::Button { hit, .. } | ItemControl::React { hit } if ui.hover == Hit::GitItem(*hit)));
            if !ctl.is_empty() && (row.selected || hov || over) {
                let w = controls_width(ui, ctl);
                let x0 = (end - w).max(c.x + 140.0 * s);
                if x0 < end {
                    controls(ui, out, Rect::new(x0, c.y, end - x0, c.h), &[], ctl);
                    end = x0 - 8.0 * s;
                }
            }
            let mut x = c.x;
            if *folded {
                text(out, x, cy, "▸", (Font::Ui, 12.0 * s, DIM), None);
                x += 14.0 * s;
            }
            let lw = if line.is_empty() { 0.0 } else { ui.width(line, Font::Mono, 12.0 * s) };
            let widths: Vec<f32> = chips.iter().map(|ch| widgets::pill_width(ui, &ch.text)).collect();
            let cw = widths.iter().map(|w| w + widgets::PILL_AFTER * s).sum::<f32>();
            // A folded thread's note ("2 comments · Ada") is kept whole: the
            // path is cut in its middle for it first.
            let nw = if note.is_empty() { 0.0 } else { ui.width(note, Font::Ui, 12.0 * s) + 8.0 * s };
            // The path keeps at least a few characters, before the pills do;
            // it is cut in its middle, its file name kept.
            let room = (end - x - lw - cw - nw - 8.0 * s).max((end - x - lw - nw).min(120.0 * s)).max((end - x - lw - nw).min(60.0 * s)).max(0.0);
            // Never less than its file name (up to 120 points) while the
            // row has that: the note gives way first, the folders are cut.
            let file = path.rsplit('/').next().unwrap_or(path);
            let least = (ui.width(&format!("…/{file}"), Font::Mono, 12.0 * s)).min(120.0 * s).min((end - x - lw).max(0.0));
            let room = room.max(least);
            let mut at = x + text_cut_middle(ui, out, x, cy, path, (Font::Mono, 12.0 * s, TEXT_2), room);
            if lw > 0.0 && at + lw <= end + 0.01 {
                text(out, at, cy, line.clone(), (Font::Mono, 12.0 * s, DIM), None);
                at += lw;
            }
            at += 8.0 * s;
            for (ch, w) in chips.iter().zip(widths) {
                if at + w + nw > end + 0.01 {
                    break;
                }
                at += widgets::pill(ui, out, at, cy, &ch.text, ch.tone) + widgets::PILL_AFTER * s;
            }
            if !note.is_empty() && end - at > 24.0 * s {
                text_cut(ui, out, at, cy, note, (Font::Ui, 12.0 * s, DIM), end - at);
            }
        }
        PullKind::Code { number, text: t, kind, lit, first, last } => {
            let fill = match kind {
                Kind::Context if *lit => widgets::AMBER_FILL,
                Kind::Context => WINDOW,
                Kind::Added => ADDED,
                Kind::Removed => REMOVED,
            };
            let part = match (first, last) {
                (true, true) => CardPart::Whole,
                (true, false) => CardPart::Top,
                (false, true) => CardPart::Bottom,
                (false, false) => CardPart::Middle,
            };
            widgets::card_part(ui, out, c, part, 8.0 * s, fill);
            let dim = if *kind == Kind::Context { DIM } else { DIM_RAISED };
            let size = 12.0 * s;
            let col = 36.0 * s;
            if !number.is_empty() {
                let nw = ui.width(number, Font::Mono, size).min(col - 4.0 * s);
                text_cut(ui, out, c.x + col - 6.0 * s - nw, cy, number, (Font::Mono, size, dim), nw.max(0.0));
            }
            let at = c.x + col + 6.0 * s;
            if right - 8.0 * s - at > 4.0 * s {
                text_cut(ui, out, at, cy, t, (Font::Mono, size, TEXT), right - 8.0 * s - at);
            }
        }
        PullKind::File { letter, tone: t, path, added, removed } => {
            let color = tone(*t);
            let side = 16.0 * s;
            framed(out, Rect::new(c.x, cy - side / 2.0, side, side), 4.0 * s, NONE, color, hair);
            let lw = ui.width(letter, Font::MonoBold, 11.0 * s);
            text(out, c.x + (side - lw) / 2.0, cy, letter.clone(), (Font::MonoBold, 11.0 * s, color), None);
            let at = c.x + 24.0 * s;
            let cw = widgets::draw_counts(ui, out, right, cy, *added, *removed);
            let room = right - cw - 10.0 * s - at;
            if room > 8.0 * s {
                // The folder dim, the name bright; cut in the middle.
                let shown = widgets::cut_middle(ui, path, Font::Mono, 12.5 * s, room);
                let (dir, name) = match shown.rfind('/') {
                    Some(i) => shown.split_at(i + 1),
                    None => ("", shown.as_str()),
                };
                let mut x = at;
                if !dir.is_empty() {
                    text(out, x, cy, dir.to_string(), (Font::Mono, 12.5 * s, DIM), None);
                    x += ui.width(dir, Font::Mono, 12.5 * s);
                }
                text(out, x, cy, name.to_string(), (Font::Mono, 12.5 * s, TEXT), None);
            }
        }
        PullKind::Note { icon: i, tone: t, text: note, button } => {
            icon(out, *i, c.x, cy - 7.0 * s, 14.0 * s, tone(*t));
            let at = c.x + 22.0 * s;
            let mut end = right;
            if let Some(b) = button {
                let size = if c.h >= 28.0 * s { ButtonSize::Regular } else { ButtonSize::Toolbar };
                let w = widgets::button_width(ui, &b.button, size);
                if end - w > at + 40.0 * s {
                    action(ui, out, end - w, cy, &b.button, b.action, size);
                    end -= w + 10.0 * s;
                }
            }
            if end - at > 8.0 * s {
                text_cut(ui, out, at, cy, note, (Font::Ui, 12.5 * s, TEXT_2), end - at);
            }
        }
        PullKind::Controls { left, right } => {
            // The add-reaction button shows on the comment selected or under
            // the pointer, or where it has reactions already; its room stays,
            // so nothing moves when it shows.
            let reacted = left.iter().any(|x| matches!(x, ItemControl::Reaction { .. }));
            let here = row.selected || row.outer.is_some_and(|(a, b)| hovered_stop(ui.hover).is_some_and(|k| (a..=b).contains(&k)));
            if reacted || here || !left.iter().any(|x| matches!(x, ItemControl::React { .. })) {
                controls(ui, out, c, left, right);
            } else {
                let left: Vec<ItemControl> = left.iter().filter(|x| !matches!(x, ItemControl::React { .. })).cloned().collect();
                controls(ui, out, c, &left, right);
            }
        }
    }
}

/// The page's header made to fit `w`: the back button and the buttons as
/// they are, or, short of room, in this order of sacrifice: the keycaps,
/// then the labels of buttons that have an icon (GitHub becomes its
/// icon), then the buttons between the first (Review) and the last (⋯),
/// the first of them first (Checkout, which ⋯ has too), then the back
/// button's words. The first and the last are never left out.
fn top_fit(ui: &mut Ui, w: f32, back: ButtonView, buttons: &[ActionView]) -> (ButtonView, Vec<ActionView>) {
    let s = ui.s;
    let width = |ui: &mut Ui, back: &ButtonView, bs: &[ActionView]| {
        widgets::button_width(ui, back, ButtonSize::Regular) + bs.iter().map(|a| widgets::button_width(ui, &a.button, ButtonSize::Regular) + 8.0 * s).sum::<f32>()
    };
    let mut back = back;
    let mut bs: Vec<ActionView> = buttons.to_vec();
    if width(ui, &back, &bs) <= w {
        return (back, bs);
    }
    back.keys = None;
    for a in &mut bs {
        a.button.keys = None;
    }
    if width(ui, &back, &bs) <= w {
        return (back, bs);
    }
    for a in &mut bs {
        if a.button.icon.is_some() {
            a.button.label.clear();
        }
    }
    while width(ui, &back, &bs) > w && bs.len() > 2 {
        bs.remove(1);
    }
    if width(ui, &back, &bs) > w {
        back.label = "←".into();
    }
    (back, bs)
}

/// Width of a reaction's pill: the emoji, then its count when it has one.
fn pill_width(ui: &mut Ui, emoji: &str, count: u32, key: Option<&str>) -> f32 {
    let s = ui.s;
    let mut w = 8.0 * s + ui.width(emoji, Font::Ui, 13.0 * s) + 8.0 * s;
    if count > 0 {
        w += 5.0 * s + ui.width(&count.to_string(), Font::Mono, 11.5 * s);
    }
    if let Some(k) = key {
        w += 5.0 * s + widgets::keycap_width(ui, k);
    }
    w
}

/// Size of the add-reaction button.
const REACT_W: f32 = 24.0;
const REACT_H: f32 = 20.0;

/// Width of buttons `ctl` side by side, as `controls` draws them on the
/// right.
fn controls_width(ui: &mut Ui, ctl: &[ItemControl]) -> f32 {
    let s = ui.s;
    let ws: Vec<f32> = ctl
        .iter()
        .filter_map(|x| match x {
            ItemControl::Button { button, .. } => Some(widgets::button_width(ui, button, ButtonSize::Toolbar)),
            ItemControl::React { .. } => Some(REACT_W * s),
            _ => None,
        })
        .collect();
    ws.iter().sum::<f32>() + 6.0 * s * ws.len().saturating_sub(1) as f32
}

/// The add-reaction button at `x`: ☺ in a 24×20 outline; its rect.
fn react_button(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, hit: u32) -> Rect {
    let (s, hair) = (ui.s, ui.hair);
    let h = Hit::GitItem(hit);
    let r = Rect::new(x, cy - REACT_H * s / 2.0, REACT_W * s, REACT_H * s);
    framed(out, r, 6.0 * s, if ui.hover == h { HOVER } else { NONE }, BORDER, hair);
    let w = ui.width("☺", Font::Ui, 13.0 * s);
    text(out, x + (r.w - w) / 2.0, cy, "☺", (Font::Ui, 13.0 * s, DIM_RAISED), None);
    ui.hits.push((r, h));
    r
}

/// The controls of a comment or a thread in `r`: reactions from the left,
/// buttons from the right; what does not fit is left out, the buttons
/// first kept.
fn controls(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, left: &[ItemControl], right: &[ItemControl]) {
    let (s, hair) = (ui.s, ui.hair);
    let cy = r.y + r.h / 2.0;
    let mut end = r.x + r.w;
    for c in right.iter().rev() {
        match c {
            ItemControl::Button { button, hit } => {
                let w = widgets::button_width(ui, button, ButtonSize::Toolbar);
                if end - w < r.x {
                    break;
                }
                end -= w;
                let h = Hit::GitItem(*hit);
                let hov = ui.hover == h;
                let br = widgets::button(ui, out, end, cy, button, ButtonSize::Toolbar, hov);
                if !button.disabled {
                    ui.hits.push((br, h));
                }
            }
            ItemControl::React { hit } => {
                if end - REACT_W * s < r.x {
                    break;
                }
                end -= REACT_W * s;
                react_button(ui, out, end, cy, *hit);
            }
            _ => continue,
        }
        end -= 6.0 * s;
    }
    let mut at = r.x;
    for c in left {
        match c {
            ItemControl::React { hit } => {
                if at + REACT_W * s > end - 4.0 * s {
                    break;
                }
                react_button(ui, out, at, cy, *hit);
                at += (REACT_W + 6.0) * s;
            }
            ItemControl::Reaction { emoji, count, mine, hit, key } => {
                let w = pill_width(ui, emoji, *count, key.as_deref());
                if at + w > end - 4.0 * s {
                    break;
                }
                let h = Hit::GitItem(*hit);
                let hov = ui.hover == h;
                let pr = Rect::new(at, cy - PILL_H * s / 2.0, w, PILL_H * s);
                let (fill, border) = if *mine {
                    (SELECTED, SELECTED_BORDER)
                } else {
                    (if hov { HOVER } else { NONE }, BORDER)
                };
                framed(out, pr, PILL_H * s / 2.0, fill, border, hair);
                let mut x = at + 8.0 * s;
                text(out, x, cy, emoji.clone(), (Font::Ui, 13.0 * s, TEXT), None);
                x += ui.width(emoji, Font::Ui, 13.0 * s) + 5.0 * s;
                if *count > 0 {
                    let t = count.to_string();
                    text(out, x, cy, t.clone(), (Font::Mono, 11.5 * s, if *mine { MINT } else { TEXT_2 }), None);
                    x += ui.width(&t, Font::Mono, 11.5 * s) + 5.0 * s;
                }
                if let Some(k) = key {
                    widgets::keycap(ui, out, x, cy, k, DIM);
                }
                ui.hits.push((pr, h));
                at += w + 6.0 * s;
            }
            ItemControl::Button { button, hit } => {
                let w = widgets::button_width(ui, button, ButtonSize::Toolbar);
                if at + w > end - 4.0 * s {
                    break;
                }
                let h = Hit::GitItem(*hit);
                let hov = ui.hover == h;
                let br = widgets::button(ui, out, at, cy, button, ButtonSize::Toolbar, hov);
                ui.hits.push((br, h));
                at += w + 6.0 * s;
            }
        }
    }
}

/// The tabs: label and count each, a mint bar under the selected one, a
/// line under them all, and "[ ] tabs" at the right while it fits.
fn tab_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, tabs: &[(String, Option<u32>, bool, u8)]) {
    let (s, hair) = (ui.s, ui.hair);
    let bottom = r.y + r.h;
    quad(out, Rect::new(r.x, bottom - hair, r.w, hair), 0.0, BORDER);
    let cy = r.y + r.h / 2.0 - 1.0 * s;
    let right = r.x + r.w;
    let widths: Vec<f32> = tabs
        .iter()
        .map(|(label, count, _, _)| ui.width(label, Font::UiMedium, 13.0 * s) + count.map_or(0.0, |n| 6.0 * s + ui.width(&n.to_string(), Font::Mono, 11.0 * s)))
        .collect();
    let total = widths.iter().sum::<f32>() + 20.0 * s * widths.len().saturating_sub(1) as f32;
    let keys = ["[".to_string(), "]".to_string()];
    let hint_w = widgets::keycaps_width(ui, &keys) + 6.0 * s + ui.width("tabs", Font::Ui, 12.0 * s);
    if total + 20.0 * s + hint_w <= r.w {
        let x = right - hint_w;
        let at = x + widgets::keycaps(ui, out, x, cy, &keys, DIM) + 6.0 * s;
        text(out, at, cy, "tabs", (Font::Ui, 12.0 * s, DIM), None);
    }
    let mut x = r.x;
    for ((label, count, selected, act), w) in tabs.iter().zip(widths) {
        if x + w > right + 0.01 {
            break;
        }
        // A tab under the pointer is lit as the chosen one's text is.
        let color = if *selected || ui.hover == Hit::GitAction(*act) { TEXT } else { DIM_RAISED };
        text(out, x, cy, label.clone(), (Font::UiMedium, 13.0 * s, color), None);
        if let Some(n) = count {
            let lw = ui.width(label, Font::UiMedium, 13.0 * s);
            text(out, x + lw + 6.0 * s, cy, n.to_string(), (Font::Mono, 11.0 * s, DIM), None);
        }
        if *selected {
            quad(out, Rect::new(x, bottom - 2.0 * s, w, 2.0 * s), 0.0, MINT);
        }
        ui.hits.push((Rect::new(x, r.y, w, r.h), Hit::GitAction(*act)));
        x += w + 20.0 * s;
    }
}

/// A line of text laid out by the screen: plain spans in the UI font,
/// mono ones as inline code on a dark ground, cut at `right`.
pub(in crate::ui) fn text_line(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, right: f32, sps: &[Span], (size, bold): (f32, bool)) {
    let s = ui.s;
    let plain = if bold { Font::UiBold } else { Font::Ui };
    let mut at = x;
    for sp in sps {
        let room = right - at;
        if room <= 4.0 * s {
            break;
        }
        if sp.mono {
            // Inline code: the mono font a little smaller, on a light
            // surface-2 chip no taller than the line.
            let size = size * widgets::CODE_EM * s;
            let pad = widgets::CODE_PAD_X * s;
            if room <= 2.0 * pad + 4.0 * s {
                break;
            }
            let shown = ellipsize(ui, &sp.text, Font::Mono, size, room - 2.0 * pad);
            let w = ui.width(&shown, Font::Mono, size).min(room - 2.0 * pad);
            let h = widgets::code_chip_h(size, s);
            quad(out, Rect::new(at, cy - h / 2.0, w + 2.0 * pad, h), widgets::CODE_RADIUS * s, SURFACE_2);
            text(out, at + pad, cy, shown, (Font::Mono, size, tone(sp.tone)), Some(room - 2.0 * pad));
            at += w + 2.0 * pad;
        } else {
            at += text_cut(ui, out, at, cy, &sp.text, (plain, size * s, tone(sp.tone)), room);
        }
    }
}

/// The width (points) of a card's label column ("Reviewers", "Labels").
const FIELD_COL: f32 = 72.0;

/// A labelled line of a card: the label's column, then people and labels.
/// A person short of room loses their state's word, then the end of their
/// name.
fn field_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, label: Option<&str>, items: &[FieldItem]) {
    let (s, hair) = (ui.s, ui.hair);
    let cy = r.y + r.h / 2.0;
    let right = r.x + r.w;
    let col = (FIELD_COL * s).min(r.w);
    if let Some(l) = label {
        text_cut(ui, out, r.x, cy, l, (Font::Ui, 12.0 * s, DIM), col - 8.0 * s);
    }
    let mut at = r.x + col;
    for (k, item) in items.iter().enumerate() {
        if k > 0 {
            at += 16.0 * s;
        }
        match item {
            FieldItem::Person { name, icon: i, tone: t, word } => {
                let nw = ui.width(name, Font::Ui, 12.5 * s);
                let ww = if word.is_empty() { 0.0 } else { 6.0 * s + 14.0 * s + 4.0 * s + ui.width(word, Font::Ui, 12.0 * s) };
                if at + 16.0 * s + 6.0 * s + nw.min(24.0 * s) > right + 0.01 {
                    break;
                }
                let whole = at + 16.0 * s + 6.0 * s + nw + ww <= right + 0.01;
                at += widgets::avatar(ui, out, at, cy, name) + 6.0 * s;
                at += text_cut(ui, out, at, cy, name, (Font::Ui, 12.5 * s, TEXT_2), right - at);
                if whole && !word.is_empty() {
                    let color = tone(*t);
                    icon(out, *i, at + 6.0 * s, cy - 7.0 * s, 14.0 * s, color);
                    text(out, at + 24.0 * s, cy, word.clone(), (Font::Ui, 12.0 * s, color), None);
                    at += ww;
                }
            }
            FieldItem::Label { name, tone: t } => {
                let tw = ui.width(name, Font::UiMedium, 11.0 * s);
                let w = tw + 18.0 * s;
                if at + w > right + 0.01 {
                    break;
                }
                let color = tone(*t);
                let mut border = color;
                border[3] *= 0.55;
                let h = 20.0 * s;
                framed(out, Rect::new(at, cy - h / 2.0, w, h), h / 2.0, NONE, border, hair);
                text(out, at + 9.0 * s, cy, name.clone(), (Font::UiMedium, 11.0 * s, color), None);
                at += w;
            }
        }
    }
}

// The dock ------------------------------------------------------------------

/// The merge box in `r`: the methods side by side, what blocks merging or
/// that it is ready, and the button.
/// The state's icon, tone and leading word.
fn merge_state(m: &MergeView) -> (Icon, Rgba, String) {
    if let Some((i, t, w)) = &m.state {
        return (*i, tone(*t), w.clone());
    }
    if m.blocked {
        (Icon::Cross, DANGER, "Blocked.".into())
    } else if m.ready {
        (Icon::Check, MINT, "Ready.".into())
    } else {
        (Icon::Warning, widgets::AMBER, "Can merge.".into())
    }
}

/// The folded merge bar in `r`: icon, the word and one line of why (cut;
/// the whole of it is in the open box), the button at the right.
fn merge_bar(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, m: &MergeView) {
    let (s, hair) = (ui.s, ui.hair);
    widgets::hard_shadow(out, r, 10.0 * s, s);
    framed(out, r, 10.0 * s, SURFACE_2, BORDER, hair);
    // The whole bar takes a click (under its button's): it opens the box.
    if m.state.is_none() {
        ui.hits.push((r, Hit::GitAction(m.expand)));
    }
    let pad = 12.0 * s;
    let cy = r.y + r.h / 2.0;
    let x = r.x + pad;
    let mut right = r.x + r.w - pad;
    if m.state.is_some() && !m.button.button.label.is_empty() {
        // A draft's Ready for review, as it is.
        let bw = widgets::button_width(ui, &m.button.button, ButtonSize::Regular);
        if right - bw > x + 60.0 * s {
            action(ui, out, right - bw, cy, &m.button.button, m.button.action, ButtonSize::Regular);
            right -= bw + 12.0 * s;
        }
    } else if m.button.button.disabled && !m.button.button.label.is_empty() {
        // Blocked: the merge button as it is, dim, beside the reason; a
        // click on the bar still opens the box.
        let b = ButtonView { keys: None, ..m.button.button.clone() };
        let bw = widgets::button_width(ui, &b, ButtonSize::Regular);
        if right - bw > x + 60.0 * s {
            widgets::button(ui, out, right - bw, cy, &b, ButtonSize::Regular, false);
            right -= bw + 12.0 * s;
        }
    } else if !m.button.button.label.is_empty() {
        // The method chosen (or auto-merge), and ▾: a click opens the box,
        // where the merge is confirmed.
        let b = ButtonView { label: format!("{} ▾", m.button.button.label), keys: None, ..m.button.button.clone() };
        let bw = widgets::button_width(ui, &b, ButtonSize::Regular);
        if right - bw > x + 60.0 * s {
            action(ui, out, right - bw, cy, &b, m.expand, ButtonSize::Regular);
            right -= bw + 12.0 * s;
        }
    }
    let (ic, color, word) = merge_state(m);
    icon(out, ic, x, cy - 7.5 * s, 15.0 * s, color);
    let mx = x + 25.0 * s;
    let size = 12.5 * s;
    if right - mx <= 8.0 * s {
        return;
    }
    let ww = text_cut(ui, out, mx, cy, &word, (Font::UiBold, size, color), right - mx);
    let lx = mx + ww + ui.width(" ", Font::Ui, size);
    if right - lx > 8.0 * s {
        text_cut(ui, out, lx, cy, &m.message.join(" "), (Font::Ui, size, TEXT), right - lx);
    }
}

fn merge(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, m: &MergeView) {
    if !m.open {
        return merge_bar(ui, out, r, m);
    }
    let (s, hair) = (ui.s, ui.hair);
    widgets::hard_shadow(out, r, 12.0 * s, s);
    framed(out, r, 12.0 * s, SURFACE_2, BORDER, hair);
    let pad = 12.0 * s;
    let x = r.x + pad;
    let inner = (r.w - 2.0 * pad).max(0.0);
    let mut y = r.y + pad;
    let n = m.methods.len();
    if n == 0
        && let Some(note) = &m.note
    {
        text_cut(ui, out, x, y + MESSAGE_LINE * s / 2.0, note, (Font::Ui, 12.5 * s, DIM), inner);
        y += (MESSAGE_LINE + 6.0) * s;
    }
    if n > 0 {
        let gap = 6.0 * s;
        let bw = ((inner - gap * (n - 1) as f32) / n as f32).max(0.0);
        for (k, mv) in m.methods.iter().enumerate() {
            let br = Rect::new(x + k as f32 * (bw + gap), y, bw, METHOD_H * s);
            let hit = Hit::GitAction(mv.action);
            let hov = m.live && mv.available && ui.hover == hit;
            // Never a mint fill: mint fills only the one primary button.
            // Chosen: the box's surface, a 1 pt mint outline and a bar at
            // its left. Merging blocked with nothing to choose for: all
            // alike, dim, taking no click.
            let chosen = m.live && mv.selected;
            let (fill, border, color) = if chosen {
                (SURFACE_2, SELECTED_BORDER, TEXT)
            } else if m.live && mv.available {
                (if hov { HOVER } else { NONE }, BORDER, TEXT_2)
            } else {
                (NONE, BORDER, DIM)
            };
            framed(out, br, 8.0 * s, fill, border, hair);
            if chosen {
                quad(out, Rect::new(br.x + 4.0 * s, br.y + 9.0 * s, widgets::SELECTION_BAR * s, br.h - 18.0 * s), 1.0 * s, MINT);
            }
            let reason = mv.reason.as_ref().filter(|_| !mv.available && m.live);
            let ccy = br.y + br.h / 2.0;
            let lcy = if reason.is_some() { ccy - 8.0 * s } else { ccy };
            // The icon and label, centred; cut when the button is narrow.
            let room = (bw - 20.0 * s - 20.0 * s).max(0.0);
            let label = ellipsize(ui, &mv.label, Font::UiMedium, 12.5 * s, room);
            let lw = ui.width(&label, Font::UiMedium, 12.5 * s).min(room);
            let lx = br.x + (bw - lw - 20.0 * s) / 2.0;
            if room > 0.0 {
                icon(out, Icon::Merge, lx, lcy - 7.0 * s, 14.0 * s, if chosen { MINT } else { color });
                text(out, lx + 20.0 * s, lcy, label, (Font::UiMedium, 12.5 * s, color), Some(room));
            }
            if let Some(why) = reason {
                let room = (bw - 20.0 * s).max(0.0);
                let shown = ellipsize(ui, why, Font::Ui, 11.5 * s, room);
                let ww = ui.width(&shown, Font::Ui, 11.5 * s).min(room);
                text(out, br.x + (bw - ww) / 2.0, ccy + 9.0 * s, shown, (Font::Ui, 11.5 * s, DIM_RAISED), Some(room));
            }
            if m.live {
                ui.hits.push((br, hit));
            }
        }
        y += (METHOD_H + 10.0) * s;
    }
    // What blocks merging, or that it is ready, over the box's whole
    // width; the button under it, at the right.
    let (ic, color, word) = merge_state(m);
    let cy0 = y + MESSAGE_LINE * s / 2.0;
    icon(out, ic, x, cy0 - 7.5 * s, 15.0 * s, color);
    let mx = x + 25.0 * s;
    let size = 12.5 * s;
    let right = r.x + r.w - pad;
    if right - mx > 8.0 * s {
        let ww = text_cut(ui, out, mx, cy0, &word, (Font::UiBold, size, color), right - mx);
        for (k, line) in m.message.iter().enumerate() {
            let lx = if k == 0 { mx + ww + ui.width(" ", Font::Ui, size) } else { mx };
            let cy = cy0 + k as f32 * MESSAGE_LINE * s;
            if right - lx > 8.0 * s && cy + MESSAGE_LINE * s / 2.0 <= r.y + r.h + 0.5 {
                text_cut(ui, out, lx, cy, line, (Font::Ui, size, TEXT), right - lx);
            }
        }
    }
    let lines = m.message.len().max(1) as f32;
    let bcy = y + (lines * MESSAGE_LINE + 8.0 + 14.0) * s;
    let shown = ButtonView { label: m.open_label.clone().unwrap_or_else(|| m.button.button.label.clone()), ..m.button.button.clone() };
    let bw = widgets::button_width(ui, &shown, ButtonSize::Regular);
    if !shown.label.is_empty() && right - bw >= x {
        action(ui, out, right - bw, bcy, &shown, m.button.action, ButtonSize::Regular);
    }
}

/// The reply being written: a card with what it is to, and the field.
fn reply(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, rv: &ReplyView) {
    let (s, hair) = (ui.s, ui.hair);
    widgets::hard_shadow(out, r, 12.0 * s, s);
    framed(out, r, 12.0 * s, SURFACE_2, BORDER, hair);
    let pad = 12.0 * s;
    let x = r.x + pad;
    let w = (r.w - 2.0 * pad).max(0.0);
    let mut tw = w;
    if let Some(c) = &rv.cancel {
        let bw = widgets::button_width(ui, &c.button, ButtonSize::Toolbar);
        if bw + 80.0 * s < w {
            // On the title's line: one centre for both.
            action(ui, out, x + w - bw, r.y + pad + 12.0 * s, &c.button, c.action, ButtonSize::Toolbar);
            tw -= bw + 10.0 * s;
        }
    }
    text_cut(ui, out, x, r.y + pad + 12.0 * s, &rv.title, (Font::UiBold, 13.0 * s, TEXT), tw);
    let height = FieldView::height(rv.field.rows);
    let fr = Rect::new(x, r.y + pad + 24.0 * s, w, height * s);
    cards::block(ui, out, fr, &BlockView { height, card: None, kind: Block::Field(rv.field.clone()) });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Measure;

    struct Fake;
    impl Measure for Fake {
        fn text_width(&mut self, text: &str, _font: Font, size: f32) -> f32 {
            text.chars().count() as f32 * size * 0.6
        }
    }

    fn ui(m: &mut Fake, s: f32) -> Ui<'_> {
        Ui { s, hair: s.round().max(1.0), hover: Hit::None, m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None }
    }

    /// Every primitive's box: quads whole, labels as wide as measured (cut
    /// to their most) and from their centre line.
    fn bounds(out: &[Prim]) -> Rect {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in out {
            let (a, b, c, d) = match p {
                Prim::Quad(q) => (q.rect.x, q.rect.y, q.rect.x + q.rect.w, q.rect.y + q.rect.h),
                Prim::Label(l) => {
                    let w = Fake.text_width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
                    (l.x, l.y - l.size / 2.0, l.x + w, l.y + l.size / 2.0)
                }
            };
            (x0, y0, x1, y1) = (x0.min(a), y0.min(b), x1.max(c), y1.max(d));
        }
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    fn inside(b: Rect, r: Rect) -> bool {
        b.x >= r.x - 0.6 && b.y >= r.y - 0.6 && b.x + b.w <= r.x + r.w + 0.6 && b.y + b.h <= r.y + r.h + 0.6
    }

    fn labels(out: &[Prim]) -> Vec<String> {
        out.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l.text.clone()) } else { None }).collect()
    }

    fn actions(u: &Ui) -> Vec<u8> {
        u.hits.iter().filter_map(|(_, h)| if let Hit::GitAction(a) = h { Some(*a) } else { None }).collect()
    }

    fn row() -> Row {
        Row {
            icon: Icon::PullRequest,
            tone: Tone::Mint,
            title: "Add fuzzy history palette (⌃R) with per-directory ranking".into(),
            number: "#418".into(),
            age: "2h".into(),
            draft: false,
            avatar: "you".into(),
            author: Some("you".into()),
            branches: "feat/history-palette".into(),
            base: "→ main".into(),
            files: Some("43 files".into()),
            checks: Cell { icon: Some(Icon::Cross), tone: Tone::Danger, text: "17".into(), mono: true },
            review: Cell { icon: Some(Icon::Clock), tone: Tone::Dim, text: "Review pending".into(), mono: false },
            comments: Some(Cell { icon: Some(Icon::Comment), tone: Tone::Dim, text: "6".into(), mono: true }),
            comments_column: true,
        }
    }

    #[test]
    fn rows_stay_in_their_rect() {
        let attention = AttentionRow {
            icon: Icon::Cross,
            tone: Tone::Danger,
            title: "Move PTY reads off the main thread".into(),
            number: "#409".into(),
            age: "3h".into(),
            author: "Kenji Mori".into(),
            avatar: "Kenji Mori".into(),
            reason: ChipView { text: "Checks failing".into(), style: ChipStyle::Word, tone: Tone::Danger, ..ChipView::default() },
        };
        let head = Head {
            chips: (0..5).map(|k| FilterChip { label: format!("Filter {k}"), short: String::new(), count: Some(k * 7), key: (k + 1).to_string(), selected: k == 0, action: k as u8 }).collect(),
            meta: vec![Span::plain("Updated 2m ago · 7 open · ").tone(Tone::Dim), Span::mono("nyx-term/nyx on GitHub").tone(Tone::Dim)],
            sort: None,
        };
        let lines = [
            Line::Row(row()),
            Line::Row(Row { draft: true, comments: None, author: None, ..row() }),
            Line::Attention(attention),
            Line::Head(head),
            Line::More("Loading more…".into()),
        ];
        for s in [1.0, 2.0] {
            for w in [120.0, 260.0, 420.0, 900.0] {
                for l in &lines {
                    for (sel, hov) in [(false, false), (true, false), (false, true)] {
                        let mut m = Fake;
                        let mut u = ui(&mut m, s);
                        let mut out = Vec::new();
                        let r = Rect::new(30.0, 40.0, w * s, l.height() * s);
                        draw_line(&mut u, &mut out, r, l, sel, hov);
                        assert!(!out.is_empty());
                        let b = bounds(&out);
                        assert!(inside(b, r), "{w} at {s}: {b:?} out of {r:?} for {l:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_row_leaves_out_what_it_lacks() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let r = Rect::new(0.0, 0.0, 900.0, ROW_H);
        let mut out = Vec::new();
        draw_line(&mut u, &mut out, r, &Line::Row(row()), false, false);
        let all = labels(&out);
        for t in ["6", "17", "Review pending", "43 files", "you", "#418", "2h"] {
            assert!(all.iter().any(|l| l == t), "{t} in {all:?}");
        }
        assert!(!all.iter().any(|l| l == "Draft"));
        let mut out = Vec::new();
        draw_line(&mut u, &mut out, r, &Line::Row(Row { comments: None, author: None, draft: true, ..row() }), false, false);
        let all = labels(&out);
        assert!(!all.iter().any(|l| l == "6"), "no comments column: {all:?}");
        assert!(!all.iter().any(|l| l == "you"), "no author: {all:?}");
        assert!(all.iter().any(|l| l == "Draft"), "a draft says so: {all:?}");
        assert!(all.iter().any(|l| l == "Y"), "the avatar stays");
    }

    #[test]
    fn filter_chips_hit_their_actions() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let head = Head {
            chips: (0..3).map(|k| FilterChip { label: "Open".into(), short: String::new(), count: Some(3), key: (k + 1).to_string(), selected: k == 1, action: 10 + k as u8 }).collect(),
            meta: vec![],
            sort: None,
        };
        let mut out = Vec::new();
        draw_line(&mut u, &mut out, Rect::new(0.0, 0.0, 600.0, HEAD_H), &Line::Head(head.clone()), false, false);
        assert_eq!(actions(&u), [10, 11, 12]);
        // Too narrow for all: counts go, then the last chips.
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        draw_line(&mut u, &mut out, Rect::new(0.0, 0.0, 140.0, HEAD_H), &Line::Head(head), false, false);
        assert!(!labels(&out).iter().any(|l| l == "3"));
        assert!(actions(&u).len() < 3);
        assert!(actions(&u).contains(&11), "the chosen chip stays");
    }

    /// The pull requests' chips as `pulls` makes them.
    fn filters(counts: bool, chosen: usize) -> Head {
        let names = ["Open", "Mine", "Review requested", "Draft", "Merged"];
        let chips = names
            .iter()
            .enumerate()
            .map(|(k, n)| FilterChip {
                label: n.to_string(),
                short: if k == 2 { "Review".into() } else { String::new() },
                count: counts.then_some(10 + k as u32),
                key: (k + 1).to_string(),
                selected: k == chosen,
                action: 20 + k as u8,
            })
            .collect();
        Head { chips, meta: vec![], sort: None }
    }

    /// In the narrow (520 pt) and the wide (640 pt) panel, with counts or
    /// without (not read yet): every filter has its chip, the
    /// chosen one is drawn chosen, and a key is never alone in a chip
    /// where it would read as a count.
    #[test]
    fn every_filter_chip_is_reachable() {
        let (rail, pad) = (crate::gitpanel::RAIL_W, crate::gitpanel::PAD);
        for s in [1.0, 2.0] {
            for panel in [crate::gitpanel::NARROW_WIDTH, crate::gitpanel::WIDTH] {
                for counts in [false, true] {
                    for chosen in 0..5 {
                        let mut m = Fake;
                        let mut u = ui(&mut m, s);
                        let mut out = Vec::new();
                        let r = Rect::new(0.0, 0.0, (panel - rail - 2.0 * pad) * s, HEAD_H * s);
                        draw_line(&mut u, &mut out, r, &Line::Head(filters(counts, chosen)), false, false);
                        let what = format!("{panel} pt at {s}×, counts {counts}, chosen {chosen}");
                        assert_eq!(actions(&u), [20, 21, 22, 23, 24], "{what}");
                        let all = labels(&out);
                        for k in 1..=5 {
                            let key = k.to_string();
                            if all.contains(&key) {
                                assert!(all.contains(&format!("{}", 9 + k)), "{what}: key {key} without a count: {all:?}");
                            }
                        }
                        // The chosen chip is the one in the mint frame.
                        let chip = u.hits.iter().find(|(_, h)| *h == Hit::GitAction(20 + chosen as u8)).unwrap().0;
                        assert!(out.iter().any(|p| matches!(p, Prim::Quad(q) if q.rect == chip && q.fill == SELECTED)), "{what}");
                        assert!(inside(bounds(&out), r), "{what}");
                    }
                }
            }
        }
    }

    /// In the narrow panel (520 pt), measured with the app's own fonts,
    /// the five chips keep their counts: the keys go first, then the long
    /// label, then room inside the chips, and the counts only after that.
    #[test]
    fn the_narrow_panel_keeps_the_counts() {
        let mut m = crate::render::RealMeasure::new();
        let room = crate::gitpanel::NARROW_WIDTH - crate::gitpanel::RAIL_W - 2.0 * crate::gitpanel::PAD;
        let counts = [70, 0, 0, 9, 2411];
        let mut head = filters(true, 0);
        for (c, n) in head.chips.iter_mut().zip(counts) {
            c.count = Some(n);
        }
        for s in [1.0, 2.0] {
            let mut u = Ui { s, hair: s.round().max(1.0), hover: Hit::None, m: &mut m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
            let (fit, widths) = chip_fit(&mut u, &head.chips, room * s);
            assert!(fit.count, "{s}×: the counts stay ({fit:?}, {} of {})", widths.iter().sum::<f32>(), room * s);
            assert!(!fit.key, "{s}×: the keys go first");
            let mut out = Vec::new();
            draw_line(&mut u, &mut out, Rect::new(0.0, 0.0, room * s, HEAD_H * s), &Line::Head(head.clone()), false, false);
            let all = labels(&out);
            for t in ["70", "0", "9", "2411", "Open", "Mine", "Review", "Draft", "Merged"] {
                assert!(all.iter().any(|l| l == t), "{s}×: {t} in {all:?}");
            }
            assert_eq!(actions(&u), [20, 21, 22, 23, 24], "{s}×: every chip whole");
        }
        // Each step gives up only what it says, in that order.
        assert!(CHIP_FITS.windows(2).all(|w| (w[0].key || !w[1].key) && (!w[0].short || w[1].short) && (!w[0].tight || w[1].tight)));
        assert_eq!(CHIP_FITS.iter().position(|f| !f.count), Some(CHIP_FITS.len() - 1), "the counts go last");
    }

    /// Too narrow for every chip, the row starts late enough to show the
    /// chosen one.
    #[test]
    fn the_chosen_chip_is_scrolled_into_view() {
        let mut m = Fake;
        for chosen in 0..5 {
            let mut u = ui(&mut m, 1.0);
            let mut out = Vec::new();
            draw_line(&mut u, &mut out, Rect::new(0.0, 0.0, 200.0, HEAD_H), &Line::Head(filters(false, chosen)), false, false);
            let shown = actions(&u);
            assert!(shown.contains(&(20 + chosen as u8)), "{chosen}: {shown:?}");
            assert!(shown.len() < 5);
        }
        assert_eq!(chips_from(&[50.0, 50.0, 50.0], Some(2), 110.0, 5.0), 1);
        assert_eq!(chips_from(&[50.0, 50.0, 50.0], Some(0), 60.0, 5.0), 0);
        assert_eq!(chips_from(&[50.0, 50.0, 50.0], None, 60.0, 5.0), 0);
    }

    fn page(rows: Vec<PullRow>) -> PullView {
        let mut y = 0.0;
        let rows = rows
            .into_iter()
            .map(|r| {
                let at = y;
                y += r.height;
                (at, r)
            })
            .collect();
        PullView { rows, dock: None, room: y, pinned: None }
    }

    fn act(label: &str, action: u8) -> ActionView {
        ActionView { button: ButtonView { label: label.into(), ..ButtonView::default() }, action }
    }

    fn all_kinds() -> Vec<PullRow> {
        let row = |height: f32, kind: PullKind| PullRow { height, kind, ..PullRow::default() };
        vec![
            row(40.0, PullKind::Top { back: act("Pull requests", 1), buttons: vec![act("Checkout", 2), act("GitHub", 3)] }),
            row(24.0, PullKind::Title { text: "Add fuzzy history palette (⌃R) with per-directory ranking".into(), number: Some("#418".into()) }),
            row(
                28.0,
                PullKind::State {
                    chip: ChipView { text: "Open".into(), style: ChipStyle::Word, tone: Tone::Mint, icon: Some(Icon::PullRequest), ..ChipView::default() },
                    avatar: "you".into(),
                    text: vec![Span::plain("you want to merge 4 commits into "), Span::mono("main")],
                },
            ),
            row(36.0, PullKind::Tabs(vec![("Conversation".into(), None, true, 4), ("Commits".into(), Some(4), false, 5), ("Files".into(), Some(12), false, 6)])),
            row(
                20.0,
                PullKind::Text { spans: vec![Span::plain("Ranks by "), Span::mono("frecency"), Span::plain(" per directory and more words")], size: 13.0, bold: false },
            ),
            PullRow { card: Some(CardPart::Top), ..row(40.0, PullKind::Heading { title: "Checks".into(), note: "1 failing, 1 passed".into() }) },
            PullRow {
                card: Some(CardPart::Middle),
                hit: Some(7),
                ..row(
                    32.0,
                    PullKind::Check {
                        icon: Icon::Cross,
                        tone: Tone::Danger,
                        name: "Build NyX.app".into(),
                        required: false,
                        word: "failing".into(),
                        note: "after 1m 48s · error[E0308]".into(),
                        details: true,
                        controls: Vec::new(),
                    },
                )
            },
            PullRow {
                card: Some(CardPart::Bottom),
                ..row(
                    32.0,
                    PullKind::Field {
                        label: Some("Reviewers".into()),
                        items: vec![
                            FieldItem::Person { name: "Kenji Mori".into(), icon: Icon::Clock, tone: Tone::Amber, word: "pending".into() },
                            FieldItem::Label { name: "enhancement".into(), tone: Tone::Blue },
                        ],
                        controls: Vec::new(),
                    },
                )
            },
            PullRow {
                rail: Rail::Dot(Icon::Commit, Tone::Dim),
                ..row(30.0, PullKind::Event { avatar: Some("you".into()), text: vec![Span::plain("you pushed 2 commits")], age: "2h".into(), controls: Vec::new() })
            },
            PullRow {
                rail: Rail::Line,
                indent: 34.0,
                ..row(24.0, PullKind::Commit { sha: "c41d0aa".into(), subject: "Rank by frecency".into(), age: Some("2h".into()), avatar: Some("Ada".into()), ci: Some(Tone::Mint) })
            },
            row(
                28.0,
                PullKind::Place {
                    path: "src/history/rank.rs".into(),
                    line: ":18".into(),
                    chips: vec![ChipView { text: "Outdated".into(), ..ChipView::default() }],
                    folded: false,
                    note: String::new(),
                    controls: Vec::new(),
                },
            ),
            row(20.0, PullKind::Code { number: "18".into(), text: "let score = hits * decay;".into(), kind: Kind::Context, lit: false, first: true, last: false }),
            row(20.0, PullKind::Code { number: "19".into(), text: "let score = hits / age;".into(), kind: Kind::Removed, lit: false, first: false, last: false }),
            row(20.0, PullKind::Code { number: "19".into(), text: "let score = hits * decay(age);".into(), kind: Kind::Added, lit: false, first: false, last: true }),
            PullRow {
                selected: true,
                ..row(28.0, PullKind::File { letter: "M".into(), tone: Tone::Orange, path: "src/history/palette/rank.rs".into(), added: 38, removed: 6 })
            },
            row(
                28.0,
                PullKind::Note { icon: Icon::Warning, tone: Tone::Danger, text: "Could not read the pull request".into(), button: Some(act("Retry", 9)) },
            ),
            row(12.0, PullKind::Space),
        ]
    }

    #[test]
    fn page_rows_stay_in_the_body() {
        for s in [1.0, 2.0] {
            for w in [160.0, 340.0, 800.0] {
                let mut m = Fake;
                let mut u = ui(&mut m, s);
                let mut out = Vec::new();
                let v = page(all_kinds());
                let body = Rect::new(20.0, 50.0, w * s, (v.room + 10.0) * s);
                draw_pull(&mut u, &mut out, body, &v);
                let b = bounds(&out);
                assert!(inside(b, body), "{w} at {s}: {b:?} out of {body:?}");
                for (r, _) in &u.hits {
                    assert!(inside(*r, body), "hit {r:?}");
                }
            }
        }
    }

    /// The rail runs on behind each dot that follows a line or a dot: no
    /// break above the icon; the first dot has no line above it.
    #[test]
    fn the_rail_is_unbroken_above_its_dots() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        let event = || PullKind::Event { avatar: None, text: vec![Span::plain("you pushed 2 commits")], age: "2h".into(), controls: Vec::new() };
        let rows = vec![
            PullRow { rail: Rail::Dot(Icon::Commit, Tone::Dim), ..row_of(28.0, event()) },
            PullRow { rail: Rail::Line, ..row_of(16.0, PullKind::Space) },
            PullRow { rail: Rail::Dot(Icon::Comment, Tone::Dim), ..row_of(28.0, event()) },
        ];
        let v = page(rows);
        draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, 600.0, 200.0), &v);
        let x = RAIL_X;
        // The line's quads at the rail's x, one pixel wide.
        let line: Vec<Rect> = out.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q.rect) } else { None }).filter(|r| r.w <= 1.01 && (r.x - (x - 0.5)).abs() < 0.6).collect();
        let covered = |y: f32| line.iter().any(|r| r.y <= y + 0.01 && y <= r.y + r.h + 0.01);
        // From the first dot's centre down to the second dot: no gap.
        for y in (14..=44 + 14).map(|y| y as f32) {
            assert!(covered(y), "a break in the rail at {y}: {line:?}");
        }
        // Nothing above the first dot.
        assert!(!covered(2.0), "{line:?}");
    }

    fn row_of(height: f32, kind: PullKind) -> PullRow {
        PullRow { height, kind, ..PullRow::default() }
    }

    #[test]
    fn rows_out_of_the_body_are_not_drawn() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        let v = page(all_kinds());
        let body = Rect::new(0.0, 0.0, 600.0, 100.0);
        draw_pull(&mut u, &mut out, body, &v);
        assert!(inside(bounds(&out), body));
    }

    #[test]
    fn page_buttons_hit_their_actions() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        let v = page(all_kinds());
        draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, 800.0, 600.0), &v);
        let a = actions(&u);
        for want in [1, 2, 3, 4, 5, 6, 7, 9] {
            assert!(a.contains(&want), "{want} in {a:?}");
        }
        // The check's Details button is the row's hit, not one of its own.
        assert_eq!(a.iter().filter(|&&x| x == 7).count(), 1);
        // Buttons on a row come after it, so they take the click.
        assert!(a.iter().position(|&x| x == 1) < a.iter().position(|&x| x == 2));
    }

    /// A reviewer's control is drawn, and takes clicks, only while its row
    /// is selected; it stays on the row and in the body.
    #[test]
    fn a_reviewers_control_shows_on_its_row_when_selected() {
        let reviewer = |selected: bool| PullRow {
            height: 26.0,
            hit: Some(3),
            selected,
            kind: PullKind::Field {
                label: Some("Reviewers".into()),
                items: vec![FieldItem::Person { name: "copilot-pull-request-reviewer".into(), icon: Icon::Comment, tone: Tone::Text2, word: "Commented".into() }],
                controls: vec![ItemControl::Button { button: ButtonView { label: "Re-request review".into(), kind: ButtonKind::Ghost, ..ButtonView::default() }, hit: 0x0C0C }],
            },
            ..PullRow::default()
        };
        for w in [340.0, 800.0] {
            let item_hits = |selected: bool| {
                let mut m = Fake;
                let mut u = ui(&mut m, 1.0);
                let mut out = Vec::new();
                let body = Rect::new(0.0, 0.0, w, 100.0);
                draw_pull(&mut u, &mut out, body, &page(vec![reviewer(selected)]));
                assert!(inside(bounds(&out), body));
                u.hits.iter().filter(|(r, h)| *h == Hit::GitItem(0x0C0C) && r.y >= 0.0 && r.y + r.h <= 26.0 + 0.5).count()
            };
            assert_eq!(item_hits(false), 0, "hidden at {w}");
            assert_eq!(item_hits(true), 1, "shown at {w}");
        }
    }

    #[test]
    fn code_rows_fill_by_kind() {
        let fills = |kind: Kind| {
            let mut m = Fake;
            let mut u = ui(&mut m, 1.0);
            let mut out = Vec::new();
            let code = PullKind::Code { number: "1".into(), text: "x".into(), kind, lit: false, first: false, last: false };
            let v = page(vec![PullRow { height: 20.0, kind: code, ..PullRow::default() }]);
            draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, 400.0, 100.0), &v);
            out.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q.fill) } else { None }).collect::<Vec<_>>()
        };
        assert!(fills(Kind::Added).contains(&ADDED));
        assert!(fills(Kind::Removed).contains(&REMOVED));
        let context = fills(Kind::Context);
        assert!(!context.contains(&ADDED) && !context.contains(&REMOVED));
    }

    fn merge_view(focused: bool) -> MergeView {
        let method = |label: &str, selected: bool, available: bool, action: u8| MethodView {
            label: label.into(),
            selected,
            available,
            reason: (!available).then(|| "Off: branch has a merge commit".into()),
            action,
        };
        MergeView {
            methods: vec![
                method("Merge commit", false, true, 20),
                method("Squash and merge", true, true, 21),
                method("Rebase and merge", false, false, 22),
            ],
            blocked: true,
            ready: false,
            message: vec!["Build NyX.app is failing, and".into(), "Kenji Mori’s review is still pending.".into()],
            button: ActionView {
                button: ButtonView { label: "Squash and merge".into(), keys: Some("⌘↩".into()), disabled: true, ..ButtonView::default() },
                action: 23,
            },
            focused,
            live: true,
            height: MergeView::height_for(2, true, false),
            open: true,
            expand: 24,
            ..MergeView::default()
        }
    }

    /// The methods take clicks while one can be chosen; blocked with
    /// nothing to choose for they are alike and dim, and take none. The
    /// chosen one is never filled mint, and no ring says it has the keys:
    /// mint fills only the primary button.
    #[test]
    fn the_merge_box_hits_its_methods_and_button() {
        for (focused, live) in [(false, true), (true, true), (true, false)] {
            let mut m = Fake;
            let mut u = ui(&mut m, 2.0);
            let mut out = Vec::new();
            let v = PullView { rows: vec![], dock: Some(Dock::Merge(MergeView { live, ..merge_view(focused) })), room: 100.0, pinned: None };
            let body = Rect::new(0.0, 0.0, 1200.0, 900.0);
            draw_pull(&mut u, &mut out, body, &v);
            // The button is disabled (blocked): it takes no click.
            assert_eq!(actions(&u), if live { vec![20, 21, 22] } else { vec![] });
            let all = labels(&out);
            assert!(all.iter().any(|l| l == "Blocked."));
            assert_eq!(all.iter().any(|l| l.starts_with("Off:")), live, "{all:?}");
            // The dock sits at the bottom of the body.
            let h = MergeView::height_for(2, true, false) * 2.0;
            let top = out.iter().filter_map(|p| if let Prim::Quad(q) = p { (q.border == BORDER || q.border == SELECTED_BORDER).then_some(q.rect.y) } else { None }).fold(f32::MAX, f32::min);
            assert!(top >= 900.0 - h - 0.5, "{top} {h}");
            let mint_rings = out.iter().filter(|p| matches!(p, Prim::Quad(q) if q.border == MINT && q.border_width == 4.0)).count();
            assert_eq!(mint_rings, 0);
            assert!(!out.iter().any(|p| matches!(p, Prim::Quad(q) if q.fill == SELECTED)), "a mint fill");
            // The message has the whole width: the button is under it.
            let msg = out.iter().find_map(|p| if let Prim::Label(t) = p { t.text.starts_with("Build NyX").then_some(t.y) } else { None }).unwrap();
            let btn = out.iter().find_map(|p| if let Prim::Label(t) = p { (t.text == "Squash and merge" && t.x > 600.0).then_some(t.y) } else { None }).unwrap();
            assert!(btn > msg + 30.0, "the button {btn} under the message {msg}");
        }
    }

    /// Folded, the merge box is one 44pt bar: its state, the reason on one
    /// line, and the method once, on its button: blocked, dim and without
    /// ▾ (it cannot merge); the bar opens the box.
    #[test]
    fn the_folded_merge_box_is_one_bar() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        let mv = MergeView { open: false, height: BAR_H, ..merge_view(false) };
        let v = PullView { rows: vec![], dock: Some(Dock::Merge(mv)), room: 100.0, pinned: None };
        draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, 800.0, 600.0), &v);
        let all = labels(&out);
        assert_eq!(all.iter().filter(|l| l.contains("Squash and merge")).count(), 1, "{all:?}");
        assert!(all.iter().any(|l| l == "Squash and merge"), "{all:?}");
        assert!(!all.iter().any(|l| l.contains('▾')), "blocked: no ▾ {all:?}");
        assert!(!all.iter().any(|l| l.starts_with("Off:") || l == "Merge commit"), "no methods: {all:?}");
        assert!(actions(&u).iter().all(|&a| a == 24), "only opening: {:?}", actions(&u));
        assert!(inside(bounds(&out), Rect::new(0.0, 600.0 - BAR_H - 0.5, 800.0, BAR_H + 1.0)) || bounds(&out).h <= BAR_H + 24.0);
    }

    /// The header gives up its keycaps, then GitHub's label, then
    /// Checkout, and keeps Review and ⋯.
    #[test]
    fn a_narrow_header_keeps_review() {
        let top = |w: f32| {
            let mut m = Fake;
            let mut u = ui(&mut m, 1.0);
            let mut out = Vec::new();
            let buttons = vec![
                ActionView { button: ButtonView { label: "Review".into(), keys: Some("⇧R".into()), ..ButtonView::default() }, action: 1 },
                ActionView { button: ButtonView { label: "Checkout".into(), keys: Some("c".into()), ..ButtonView::default() }, action: 2 },
                ActionView { button: ButtonView { label: "GitHub".into(), icon: Some(Icon::Repo), keys: Some("o".into()), ..ButtonView::default() }, action: 3 },
                act("↻", 4),
                act("⋯", 5),
            ];
            let back = ActionView { button: ButtonView { label: "← Pull requests".into(), keys: Some("Esc".into()), ..ButtonView::default() }, action: 0 };
            let row = PullRow { height: 40.0, kind: PullKind::Top { back, buttons }, ..PullRow::default() };
            draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, w, 200.0), &page(vec![row]));
            (labels(&out), actions(&u))
        };
        let (wide, mut acts) = top(1200.0);
        assert!(wide.iter().any(|l| l == "GitHub") && wide.iter().any(|l| l == "⇧R"), "{wide:?}");
        acts.sort_unstable();
        assert_eq!(acts, [0, 1, 2, 3, 4, 5]);
        let (narrow, acts) = top(520.0);
        assert!(narrow.iter().any(|l| l == "Review"), "{narrow:?}");
        assert!(acts.contains(&1) && acts.contains(&5), "Review and ⋯ stay: {acts:?}");
        assert!(!narrow.iter().any(|l| l == "⇧R" || l == "Esc"), "keycaps go first: {narrow:?}");
    }

    /// The rail is one column, whatever a row's indent: its segments line
    /// up with the dots.
    #[test]
    fn the_rail_is_one_column() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        let row = |height: f32, kind: PullKind| PullRow { height, kind, ..PullRow::default() };
        let rows = vec![
            PullRow { rail: Rail::Dot(Icon::Commit, Tone::Dim), ..row(30.0, PullKind::Event { avatar: None, text: vec![Span::plain("you pushed 2 commits")], age: "2h".into(), controls: Vec::new() }) },
            PullRow { rail: Rail::Line, indent: 34.0, ..row(24.0, PullKind::Commit { sha: "c41d0aa".into(), subject: "Rank".into(), age: None, avatar: None, ci: None }) },
            PullRow { rail: Rail::Line, indent: 0.0, ..row(24.0, PullKind::Commit { sha: "c41d0ab".into(), subject: "Rank".into(), age: None, avatar: None, ci: None }) },
        ];
        draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, 600.0, 200.0), &page(rows));
        // The thin rail quads: all centred on one x.
        let xs: Vec<f32> = out.iter().filter_map(|p| match p { Prim::Quad(q) if q.rect.w <= 2.5 && q.rect.h >= 10.0 && q.fill == BORDER => Some(q.rect.x + q.rect.w / 2.0), _ => None }).collect();
        assert!(xs.len() >= 2, "{xs:?}");
        assert!(xs.iter().all(|x| (x - xs[0]).abs() < 0.01), "{xs:?}");
    }

    /// Inline code: a chip no taller than the line, filled, with no border.
    #[test]
    fn inline_code_is_a_flat_chip() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        text_line(&mut u, &mut out, 0.0, 10.0, 400.0, &[Span::plain("run "), Span::mono("cargo test"), Span::plain(" then")], (13.0, false));
        let chips: Vec<&crate::scene::Quad> = out.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q) } else { None }).collect();
        assert_eq!(chips.len(), 1);
        assert!(chips[0].rect.h <= 13.0 * 1.4 && chips[0].border_width == 0.0, "{:?}", chips[0]);
        assert_eq!(chips[0].fill, SURFACE_2);
    }

    /// A check's controls show on its row only while it is selected.
    #[test]
    fn a_checks_controls_show_when_selected() {
        let check = |selected: bool| PullRow {
            height: 28.0,
            hit: Some(3),
            selected,
            kind: PullKind::Check {
                icon: Icon::Cross,
                tone: Tone::Danger,
                name: "CI / Build".into(),
                required: true,
                word: "Failed".into(),
                note: "after 1m".into(),
                details: true,
                controls: vec![ItemControl::Button { button: ButtonView { label: "Re-run failed".into(), ..ButtonView::default() }, hit: 0x0D0D }],
            },
            ..PullRow::default()
        };
        for selected in [false, true] {
            let mut m = Fake;
            let mut u = ui(&mut m, 1.0);
            let mut out = Vec::new();
            draw_pull(&mut u, &mut out, Rect::new(0.0, 0.0, 800.0, 100.0), &page(vec![check(selected)]));
            let all = labels(&out);
            assert_eq!(all.iter().any(|l| l == "Re-run failed"), selected, "{all:?}");
            assert!(all.iter().any(|l| l == "Required"), "the pill: {all:?}");
        }
    }

    #[test]
    fn the_reply_dock_draws_its_field() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        let field = FieldView { rows: 3, action: 30, button: Some(act("Comment", 31)), placeholder: "Leave a comment".into(), ..FieldView::default() };
        let rv = ReplyView { title: "Comment on #418".into(), field, cancel: Some(act("Cancel", 32)) };
        let h = rv.height();
        let v = PullView { rows: vec![], dock: Some(Dock::Reply(rv)), room: 100.0, pinned: None };
        let body = Rect::new(0.0, 0.0, 500.0, 400.0);
        draw_pull(&mut u, &mut out, body, &v);
        let a = actions(&u);
        assert!(a.contains(&30) && a.contains(&31) && a.contains(&32), "{a:?}");
        assert!(labels(&out).iter().any(|l| l == "Comment on #418"));
        let field = u.hits.iter().find(|(_, h)| *h == Hit::GitAction(30)).unwrap().0;
        assert!(field.y >= 400.0 - h && field.y + field.h <= 400.0);
    }
}
