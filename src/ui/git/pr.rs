//! Pull requests: the rows of the Pull requests list and of "Needs your
//! attention", the filter chips, and the page of one pull request with its
//! merge box. The views are plain data `gitpanel::pulls` and
//! `gitpanel::pull` make; every height is decided there, so the screens can
//! move and scroll by them.

use super::cards::{self, CARD_PAD, FieldView};
use super::diff::{ADDED, Kind, REMOVED};
use super::rich;
use super::widgets::{
    self, BORDER, ButtonSize, DANGER, DIM, DIM_RAISED, DIM_SELECTED, HOVER, MINT, SELECTED, SELECTED_BORDER, SURFACE_1, SURFACE_2, TEXT, TEXT_2, WINDOW, chip,
    chip_width, framed, icon, quad, text, text_cut, tone,
};
use super::{ActionView, Block, BlockView, ButtonKind, ButtonView, CardPart, ChipStyle, ChipView, Icon, RowButton, Span, Tone};
use crate::scene::{Font, Prim, Rect, Rgba};
use crate::ui::{Hit, Ui, ellipsize};

mod controls;
mod list;
mod merge;
mod page;
#[cfg(test)]
mod tests;

pub(in crate::ui) use controls::*;
pub(in crate::ui) use list::*;
use merge::*;
pub(in crate::ui) use page::*;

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
    /// A line of a thread's code, as a diff line: its number and text (code that
    /// is not `numbered` has no room for numbers);
    /// `lit` on the lines a multi-line thread is on. `first` and `last`
    /// round the box's corners.
    Code { number: String, numbered: bool, text: String, kind: Kind, lit: bool, first: bool, last: bool },
    /// A changed file: status letter in its tone, the path, its counts.
    File { letter: String, tone: Tone, path: String, added: u32, removed: u32 },
    /// A line of state inside the page ("Loading the pull request…", an
    /// error), with an icon and its buttons, the last at the right edge.
    Note { icon: Icon, tone: Tone, text: String, buttons: Vec<ActionView> },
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
