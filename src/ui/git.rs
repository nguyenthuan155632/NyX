//! The Git panel (⇧⌘G) as drawn: docked on the right under the title bar,
//! or over the panes in a narrow window or expanded. A header with the
//! repository, its branch and how it is in sync; the sections' rail; the
//! current screen's body; a footer of key hints. Everything comes from a
//! `GitView`, plain data `gitpanel` makes; the shared pieces are in
//! `widgets`.

pub mod bar;
pub mod branchrow;
pub mod cards;
pub mod commits;
pub mod diff;
pub mod finding;
pub mod graph;
pub mod lines;
pub mod popover;
pub mod pr;
pub mod review;
pub mod rich;
pub mod split;
pub mod widgets;

pub use self::diff::DiffView;
use self::widgets::{ButtonSize, DIM, DIM_RAISED, MINT, SELECTED, SELECTED_BORDER, SURFACE_1, TEXT, TEXT_2, quad, text};
use super::{Hit, Ui, UiState, content_rect};
use crate::gitpanel::{
    BANNER_H, Control, FILTER_H, FOOTER_H, FOOTNOTE_H, Field, GAP, HEADER_H, PAD, RAIL_W, ROW_GAP, SHEET_GAP, SHEET_GROUP, SHEET_HEAD, SHEET_ROW,
    Section, tops,
};
use crate::scene::{Font, Prim, Rect};

/// The shadow down the left edge of a panel over the panes: its width in
/// points, and its black at the edge.
const SHADOW_W: f32 = 20.0;
const SHADOW_A: f32 = 0.45;

/// How the panel sits in the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Beside the panes, which are narrower for it.
    #[default]
    Docked,
    /// Over the panes' right side: the window is too narrow to share.
    Overlay,
    /// Over the whole width (⇧⌘\).
    Full,
}

/// Colours of text and icons, as the design names them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Text,
    Text2,
    Dim,
    Mint,
    Danger,
    Orange,
    Purple,
    Amber,
    Blue,
}

/// A run of text: plain, or in the mono font (paths, branches, SHAs).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub mono: bool,
    pub tone: Tone,
}

impl Span {
    pub fn plain(text: &str) -> Span {
        Span { text: text.into(), mono: false, tone: Tone::Text }
    }

    pub fn mono(text: &str) -> Span {
        Span { text: text.into(), mono: true, tone: Tone::Text }
    }

    pub fn tone(self, tone: Tone) -> Span {
        Span { tone, ..self }
    }
}

/// The icons of the design, drawn with quads (`widgets::icon`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Icon {
    #[default]
    Commit,
    Branch,
    PullRequest,
    Draft,
    Merge,
    Check,
    Cross,
    Clock,
    Comment,
    ChevronRight,
    ChevronDown,
    Expand,
    Grid,
    Search,
    Repo,
    ArrowUp,
    ArrowDown,
    Fetch,
    Offline,
    Lock,
    Warning,
    Push,
    Pull,
    Pencil,
    Plus,
}

/// A file's state in the working tree, as a letter in a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Copied,
    /// Changed kind (a file that became a symlink).
    TypeChanged,
    /// Unresolved conflicts.
    Conflicted,
}

impl Status {
    /// The letter box for a status from nyx-git.
    pub fn of(s: nyx_git::FileStatus) -> Status {
        use nyx_git::FileStatus as F;
        match s {
            F::Modified => Status::Modified,
            F::Added => Status::Added,
            F::Deleted => Status::Deleted,
            F::Renamed => Status::Renamed,
            F::Copied => Status::Copied,
            F::TypeChanged => Status::TypeChanged,
            F::Unmerged => Status::Conflicted,
            F::Untracked => Status::Untracked,
        }
    }
}

/// One text field: its text with any composition in it, and where the
/// caret, the selection and the composition are (byte offsets).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputView {
    pub text: String,
    pub caret: usize,
    pub selection: Option<(usize, usize)>,
    pub preedit: Option<(usize, usize)>,
    pub focused: bool,
    /// Shown while it is empty.
    pub placeholder: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonKind {
    #[default]
    Default,
    /// Mint: the action the screen is for.
    Primary,
    Danger,
    /// No fill until hovered.
    Ghost,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonView {
    pub label: String,
    pub kind: ButtonKind,
    pub icon: Option<Icon>,
    /// The keycap after the label ("⌘↩").
    pub keys: Option<String>,
    /// Drawn dim; a click still reaches the screen, which says why.
    pub disabled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChipStyle {
    /// On the panel's colour with a border.
    #[default]
    Plain,
    /// Mint: the filter that is on, the current branch.
    Selected,
    /// A dashed outline: a draft, something not there yet.
    Dashed,
    /// A word in its tone with a border of it ("CI passing").
    Word,
    // For failing checks of pull requests, to come.
    Danger,
    /// A state ("current", "merged", "stale", "shown"): the panel's one
    /// pill (`widgets::pill`), a 1 pt border in its tone, its icon and
    /// word in it.
    Pill,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChipView {
    pub text: String,
    pub style: ChipStyle,
    pub icon: Option<Icon>,
    pub tone: Tone,
    /// A number after the text ("Open 12").
    pub count: Option<String>,
    /// A keycap after it: the chip is a filter and taller.
    pub keys: Option<String>,
    /// The text in the mono font (branch names).
    pub mono: bool,
}

/// Something on a row's line after or beside its text.
#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text(Span),
    Chip(ChipView),
    /// "+N −M".
    Counts(u32, u32),
}

/// What comes first on a one-line row.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lead {
    #[default]
    None,
    Status(Status),
}

/// A 28pt row: a file, a branch, a commit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OneLine {
    pub lead: Lead,
    pub text: Vec<Span>,
    /// Right-aligned.
    pub right: Vec<Inline>,
    /// Keys shown before `right` while the row is selected ("u unstage").
    pub hints: Vec<Hint>,
    /// The last span of `text` is kept whole and the ones before it are
    /// cut first: a path's folder goes before its file name does.
    pub keep_last: bool,
    /// Buttons shown under the pointer ("Unstage u"), in place of the hints.
    /// The last ones stay where they do not all fit.
    pub buttons: Vec<RowButton>,
}

/// A button a row shows while the pointer is over it: a click selects the
/// row and is the screen's `action` with this index, as the key is.
#[derive(Clone, Debug, PartialEq)]
pub struct RowButton {
    pub button: ButtonView,
    pub action: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowView {
    One(OneLine),
    /// A section label inside the list ("STAGED 2"), with a button for all of
    /// it at the right; the selection passes over it.
    Label { text: String, count: Option<usize>, button: Option<ActionView> },
    /// Something of its own height that is not an item (a card's head, a
    /// form); the selection passes over it.
    Block(BlockView),
    /// A row drawn inside a card: the card's part behind it (over the gap
    /// under it too, but for the card's last part), the row inset in it.
    InCard { row: Box<RowView>, part: CardPart },
    /// A line of the Branches list: a branch in its columns, a label.
    Branch(branchrow::Line),
    /// A line of the Pull requests list, or of "Needs your attention".
    Pr(pr::Line),
    /// A line of the Review list: a review, one of its findings.
    Finding(finding::Line),
}

impl RowView {
    /// Height in points.
    pub fn height(&self) -> f32 {
        match self {
            RowView::One(_) => 28.0,
            RowView::Label { .. } => 26.0,
            RowView::Block(b) => b.height,
            RowView::InCard { row, .. } => row.height(),
            RowView::Branch(l) => l.height(),
            RowView::Pr(l) => l.height(),
            RowView::Finding(l) => l.height(),
        }
    }

    /// The selection can stop on it.
    pub fn selectable(&self) -> bool {
        match self {
            RowView::One(_) => true,
            RowView::Label { .. } | RowView::Block(_) => false,
            RowView::InCard { row, .. } => row.selectable(),
            RowView::Branch(l) => l.selectable(),
            RowView::Pr(l) => l.selectable(),
            RowView::Finding(l) => l.selectable(),
        }
    }

    /// The row inside a card, between its head and its foot.
    pub fn in_card(self) -> RowView {
        RowView::InCard { row: Box::new(self), part: CardPart::Middle }
    }
}

/// Which part of a card a row is: cards are drawn row by row, so a row
/// cut by the list's edge takes its part of the card with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardPart {
    /// The rounded top, the card's padding over its first row.
    Top,
    #[default]
    Middle,
    /// The rounded bottom: nothing of the card under it.
    Bottom,
    /// A card in one row.
    Whole,
}

impl CardPart {
    pub fn top(self) -> bool {
        matches!(self, CardPart::Top | CardPart::Whole)
    }

    pub fn bottom(self) -> bool {
        matches!(self, CardPart::Bottom | CardPart::Whole)
    }
}

/// A button and the index `Screen::action` gets for a click on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionView {
    pub button: ButtonView,
    pub action: u8,
}

/// A block of a list: what it is, its height, the card it is part of.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockView {
    pub height: f32,
    pub card: Option<CardPart>,
    pub kind: Block,
}

/// What a block shows (each drawn by `cards`).
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// Room between cards.
    Space,
    /// The Overview's card of the current branch.
    Branch(cards::BranchCard),
    /// A card's title line: a title, a line beside it, buttons at the right.
    Head(cards::CardHead),
    /// A multi-line text field with its keys (the commit message).
    Field(cards::FieldView),
    /// An empty or error state inside a card.
    Notice(NoticeView),
}

/// The empty and error states: an icon in a tile, a title, a line or two,
/// buttons, and a note at the bottom.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoticeView {
    pub icon: Icon,
    pub tone: Tone,
    pub title: String,
    pub text: Vec<Span>,
    pub actions: Vec<ButtonView>,
    pub note: Vec<Span>,
}

/// The amber banner over content kept from before ("Offline.").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BannerView {
    pub strong: String,
    pub text: String,
    pub action: Option<ButtonView>,
}

/// What a screen's body shows. One is built for each layout of the
/// panel, so the variants' sizes do not matter.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    /// Skeleton rows under a line saying what is read.
    Loading { text: String, icon: Icon },
    Notice(NoticeView),
    Rows(Vec<RowView>),
    /// A long list of which only the rows near the view are made: every
    /// row's height and whether the selection stops on it, and the rows
    /// from `first` on.
    Window(RowWindow),
    /// A diff, scrolled by its screen (see `diff`).
    Diff(DiffView),
    /// A pull request's page, laid out and scrolled by its screen.
    Pull(pr::PullView),
    /// The Commits screen: its list with the graph, the detail under it.
    Commits(Box<commits::CommitsView>),
    /// A pull request's review, over the whole body (see `review`).
    Review(Box<review::ReviewView>),
    /// A finding of a local review, over the lines it is about.
    Finding(Box<finding::FindingView>),
}

/// Rows of a long list, made only around what shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowWindow {
    pub heights: Vec<f32>,
    pub stops: Vec<bool>,
    /// Index of `rows[0]` in the list.
    pub first: usize,
    pub rows: Vec<RowView>,
}

impl Default for Body {
    fn default() -> Self {
        Body::Rows(Vec::new())
    }
}

/// A key hint of the footer: keycaps and a word.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hint {
    pub keys: Vec<String>,
    pub word: String,
}

impl Hint {
    pub fn new(keys: &[&str], word: &str) -> Hint {
        Hint { keys: keys.iter().map(|k| k.to_string()).collect(), word: word.into() }
    }
}

/// What a `Screen` shows, as plain data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenView {
    /// The `/` field above the list, with this placeholder.
    pub filter: Option<String>,
    pub banner: Option<BannerView>,
    /// The banner tells of something that was done, not of a problem.
    pub banner_done: bool,
    /// A word for a moment (why a key or click did nothing, what a write
    /// said): a strip over the top of the list, taking no room, so the page
    /// never moves for it.
    pub notice: Option<BannerView>,
    pub body: Body,
    /// The rows are kept from before: drawn faded.
    pub stale: bool,
    /// A line under the list.
    pub footnote: Option<String>,
    /// Buttons at the right of the filter field.
    pub tools: Vec<ActionView>,
    /// Pinned under the list: a line and the selected item's actions.
    pub bar: Option<bar::BarView>,
    pub footer: Vec<Hint>,
    /// A menu or picker open over the body, by the button that opened it.
    pub popover: Option<popover::Popover>,
    /// A page's way back ("← Overview  Esc"), at the left of the row the
    /// filter takes on a list.
    pub back: Option<ActionView>,
}

/// Ahead, behind and the last fetch, as the header says them:
/// "↑2 ahead ↓1 behind · fetched 2m ago", or a note in place of the counts
/// ("no upstream", "detached at c41d0aa").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncView {
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    pub note: Option<String>,
    /// "2m ago".
    pub fetched: Option<String>,
    /// A fetch runs: "fetching…" in place of when the last was.
    pub fetching: bool,
}

/// A group of the shortcuts sheet: keys and what they do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetGroup {
    pub title: String,
    pub rows: Vec<(Vec<String>, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetView {
    /// Scrolled this far, in points.
    pub top: f32,
    pub groups: Vec<SheetGroup>,
}

/// A confirmation: what it does, what it costs, a box and options, Cancel
/// (focused first) and the action.
#[derive(Clone, Debug, PartialEq)]
pub struct DialogView {
    pub title: Vec<Span>,
    pub text: Vec<Span>,
    pub check: Option<(String, bool)>,
    pub radios: Vec<(String, Option<String>)>,
    pub radio: usize,
    /// A multi-line field above the buttons (a review's summary).
    pub field: Option<cards::FieldView>,
    pub cancel: ButtonView,
    pub confirm: ButtonView,
    pub focus: Control,
}

/// Everything the panel draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GitView {
    /// The panel's width, and the part of it the panes give up, in pixels.
    pub width: f32,
    pub docked: f32,
    pub mode: Mode,
    /// It has the keys.
    pub focused: bool,
    pub repo: String,
    pub branch: Option<String>,
    pub sync: Option<SyncView>,
    pub expanded: bool,
    pub filter: Option<InputView>,
    pub section: Section,
    /// `g` was typed: the rail shows its letters.
    pub pending: bool,
    /// Pages open in this section: past 1 the header has a way back.
    pub depth: usize,
    pub footer: Vec<Hint>,
    pub screen: ScreenView,
    pub selected: Option<usize>,
    /// The list scrolled this far, in points.
    pub top: f32,
    pub sheet: Option<SheetView>,
    pub dialog: Option<DialogView>,
    /// Sections with nothing to show here (not a repository, not on
    /// GitHub): their rail icons are dimmed.
    pub off: Vec<Section>,
    /// The action bar's "⋯" popover, of the buttons left out, is open.
    pub bar_more: bool,
}

/// The panel's rect in a window of `st`'s size.
pub fn rect(st: &UiState, v: &GitView) -> Rect {
    rect_in((st.width, st.height), st.scale, v.mode, v.width)
}

/// The same for a window of `size` pixels at `scale`.
pub fn rect_in((width, height): (f32, f32), scale: f32, mode: Mode, panel: f32) -> Rect {
    let c = content_rect(width, height, scale.max(0.1));
    let w = if mode == Mode::Full { c.w } else { panel.min(c.w) };
    Rect::new(c.x + c.w - w, c.y, w, c.h)
}

/// Where the parts of the panel go.
pub struct Areas {
    pub header: Rect,
    pub rail: Rect,
    pub body: Rect,
    pub footer: Rect,
    /// Inside the body: the filter, the banner, the list or notice, the
    /// footnote (empty rects when there is none).
    pub filter: Rect,
    pub banner: Rect,
    pub list: Rect,
    pub footnote: Rect,
    pub bar: Rect,
}

pub fn areas(panel: Rect, v: &ScreenView, s: f32) -> Areas {
    let header = Rect::new(panel.x, panel.y, panel.w, (HEADER_H * s).min(panel.h));
    let fh = (FOOTER_H * s).min((panel.h - header.h).max(0.0));
    let footer = Rect::new(panel.x, panel.y + panel.h - fh, panel.w, fh);
    let mid_y = header.y + header.h;
    let mid_h = (footer.y - mid_y).max(0.0);
    let rail = Rect::new(panel.x, mid_y, (RAIL_W * s).min(panel.w), mid_h);
    let body = Rect::new(rail.x + rail.w, mid_y, (panel.w - rail.w).max(0.0), mid_h);
    let inner = body.inset(PAD * s);
    let mut y = inner.y;
    let mut take = |h: f32, on: bool| {
        if !on {
            return Rect::new(inner.x, y, inner.w, 0.0);
        }
        let r = Rect::new(inner.x, y, inner.w, h * s);
        y += (h + GAP) * s;
        r
    };
    let filter = take(FILTER_H, v.filter.is_some() || v.back.is_some());
    let banner = take(BANNER_H, v.banner.is_some());
    let bar_h = v.bar.as_ref().map_or(0.0, |b| b.height() * s);
    let below = if v.footnote.is_some() { FOOTNOTE_H * s } else { 0.0 };
    let list = Rect::new(inner.x, y, inner.w, (inner.y + inner.h - below - bar_h - y).max(0.0));
    let footnote = Rect::new(inner.x, list.y + list.h, inner.w, below);
    let bar = Rect::new(inner.x, footnote.y + footnote.h, inner.w, bar_h);
    Areas { header, rail, body, footer, filter, banner, list, footnote, bar }
}

/// Draw the panel: beside the panes in the layer under their text, or
/// over them in the layer above everything.
pub(super) fn draw(ui: &mut Ui, st: &UiState, v: &GitView) {
    let s = ui.s;
    let panel = rect(st, v);
    if panel.w <= 0.0 || panel.h <= 0.0 {
        return;
    }
    let a = areas(panel, &v.screen, s);
    let mut out = Vec::new();
    let hair = ui.hair;
    // Over the panes the panel is opaque; docked it lets the window's
    // glass through as the bars do.
    let fill = if v.mode == Mode::Docked { rgb_a(SURFACE_1, 0.96) } else { SURFACE_1 };
    if v.mode == Mode::Overlay {
        // Over the panes: a shadow down its left edge, 20 points, from 45%
        // black at the edge to nothing.
        let steps = 10;
        let w = SHADOW_W * s / steps as f32;
        for k in 0..steps {
            let f = 1.0 - k as f32 / steps as f32;
            quad(&mut out, Rect::new(panel.x - (k + 1) as f32 * w, panel.y, w, panel.h), 0.0, [0.0, 0.0, 0.0, SHADOW_A * f * f]);
        }
    }
    quad(&mut out, panel, 0.0, fill);
    quad(&mut out, Rect::new(panel.x, panel.y, hair, panel.h), 0.0, widgets::BORDER);
    ui.hits.push((panel, Hit::Git));
    header(ui, &mut out, &a, v);
    rail(ui, &mut out, &a, v);
    body(ui, &mut out, &a, v);
    footer(ui, &mut out, &a, v);
    // A menu over the body: docked, in the layer over everything (the
    // body's labels are drawn after every quad of theirs, so they would
    // show through it); over the panes, the labels it covers left out.
    if let Some(p) = v.screen.popover.as_ref().filter(|_| v.sheet.is_none() && v.dialog.is_none()) {
        if v.mode == Mode::Docked {
            let mut top = Vec::new();
            popover::draw(ui, &mut top, a.body, p);
            ui.over.extend(top);
        } else {
            let under = out.len();
            if let Some(r) = popover::draw(ui, &mut out, a.body, p) {
                cover_labels(ui, &mut out, under, r, None);
            }
        }
    }
    // A notice over the top of the list: opaque, the labels it covers left
    // out, as for a popover.
    if let Some(n) = v.screen.notice.as_ref().filter(|_| v.sheet.is_none() && v.dialog.is_none()) {
        let r = notice_rect(&a, &v.screen, s);
        if r.w > 0.0 && r.h > 0.0 {
            let under = out.len();
            widgets::hard_shadow(&mut out, r, 9.0 * s, s);
            quad(&mut out, r, 9.0 * s, SURFACE_1);
            let hover = ui.hover;
            widgets::banner(ui, &mut out, r, n, false, hover);
            ui.hits.push((r, Hit::GitPopover));
            cover_labels(ui, &mut out, under, r, None);
        }
    }
    // Every label is drawn after every quad of its layer, so the text of
    // what a sheet or dialog lies over is left out (or dimmed as the scrim
    // would dim it) here, or it would show through them.
    if let Some(sheet) = &v.sheet {
        let under = out.len();
        draw_sheet(ui, &mut out, a.body, sheet);
        cover_labels(ui, &mut out, under, a.body, None);
    }
    if let Some(d) = &v.dialog {
        let (hover, under) = (ui.hover, out.len());
        let card = widgets::dialog(ui, &mut out, panel, d, hover);
        cover_labels(ui, &mut out, under, card, Some(widgets::SCRIM));
        // The hints say the dialog's keys: over the scrim, not dimmed.
        if a.footer.h > 0.0 {
            let n = out.len();
            cover_labels(ui, &mut out, n, a.footer, None);
            quad(&mut out, a.footer, 0.0, SURFACE_1);
            footer(ui, &mut out, &a, v);
        }
    }
    if v.focused && v.dialog.is_none() {
        // The panel has the keys: a mint rule down its left edge.
        quad(&mut out, Rect::new(panel.x, panel.y, 2.0 * s, panel.h), 0.0, rgb_a(MINT, 0.7));
    }
    if v.mode == Mode::Docked {
        ui.under.extend(out);
    } else {
        ui.over.extend(out);
    }
}

/// Where the notice of `v` is, over the top of the list.
pub fn notice_rect(a: &Areas, v: &ScreenView, s: f32) -> Rect {
    let top = if a.banner.h > 0.0 { a.banner } else { a.list };
    // On a pull request's page: under its row of buttons (or the
    // strip pinned in its place), which it would hide.
    let below = match &v.body {
        Body::Pull(p) if a.banner.h <= 0.0 => p.notice_top() * s,
        _ => 0.0,
    };
    let below = if below > 0.0 { below + 4.0 * s } else { 0.0 };
    Rect::new(top.x, top.y + below, top.w, (BANNER_H * s).min(a.body.h))
}

fn rgb_a(c: crate::scene::Rgba, a: f32) -> crate::scene::Rgba {
    [c[0], c[1], c[2], a]
}

/// The labels of `out[..under]` that an opaque `top` drawn after them
/// covers are left out; with a `scrim` over the rest, those are given the
/// colour they would have under it (the scrim blended over the text gives
/// the same pixels as the text blended over the scrim in that colour).
fn cover_labels(ui: &mut Ui, out: &mut Vec<Prim>, under: usize, top: Rect, scrim: Option<crate::scene::Rgba>) {
    let mut k = 0;
    let m = &mut ui.m;
    out.retain_mut(|p| {
        let i = k;
        k += 1;
        let Prim::Label(l) = p else { return true };
        if i >= under {
            return true;
        }
        let w = m.text_width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
        let r = Rect::new(l.x, l.y - l.size / 2.0, w, l.size);
        if super::overlaps(&top, &r) {
            return false;
        }
        if let Some(c) = scrim {
            for (x, s) in l.color.iter_mut().zip(&c[..3]) {
                *x = *x * (1.0 - c[3]) + s * c[3];
            }
        }
        true
    });
}

fn header(ui: &mut Ui, out: &mut Vec<Prim>, a: &Areas, v: &GitView) {
    let (s, hair) = (ui.s, ui.hair);
    let h = a.header;
    quad(out, Rect::new(h.x, h.y + h.h - hair, h.w, hair), 0.0, widgets::BORDER);
    let (x0, right) = (h.x + 14.0 * s, h.x + h.w - 14.0 * s);
    let cy = h.y + 12.0 * s + 13.0 * s;
    // The expand button at the right, with its keys.
    let expand = ButtonView {
        label: String::new(),
        kind: ButtonKind::Ghost,
        icon: Some(Icon::Expand),
        keys: Some("⇧⌘\\".into()),
        disabled: false,
    };
    let ew = widgets::button_width(ui, &expand, ButtonSize::Regular);
    let mut end = right;
    if ew < h.w / 3.0 {
        let hov = ui.hover == Hit::GitExpand;
        let r = widgets::button(ui, out, right - ew, cy, &expand, ButtonSize::Regular, hov || v.expanded);
        let r = Rect { y: cy - 13.0 * s, h: 26.0 * s, ..r };
        ui.hits.push((r, Hit::GitExpand));
        end = r.x - 10.0 * s;
    }
    let mut x = x0;
    widgets::icon(out, Icon::Repo, x, cy - 8.0 * s, 16.0 * s, DIM_RAISED);
    x += 24.0 * s;
    let name = if v.repo.is_empty() { "Git" } else { v.repo.as_str() };
    x += widgets::text_cut(ui, out, x, cy, name, (Font::UiBold, 15.0 * s, TEXT), (end - x).max(0.0));
    if let Some(b) = &v.branch {
        let chip = ChipView { text: b.clone(), style: ChipStyle::Selected, icon: Some(Icon::Branch), mono: true, ..ChipView::default() };
        let cw = widgets::chip_width(ui, &chip);
        if x + 10.0 * s + cw <= end {
            x = widgets::chip(ui, out, x + 10.0 * s, cy, &chip).x + cw;
        }
    }
    if let Some(sync) = &v.sync {
        sync_line(ui, out, x + 6.0 * s, cy, end, sync);
    }
}

/// A part of the sync line: an icon in a tone, the text and its tone.
pub type SyncPart = (Option<(Icon, Tone)>, String, Tone);

/// The parts of the header's sync line: an arrow icon (mint up, amber
/// down) or none, the text, and its colour.
pub fn sync_parts(sync: &SyncView) -> Vec<SyncPart> {
    let mut parts = Vec::new();
    if let Some(a) = sync.ahead {
        parts.push((Some((Icon::ArrowUp, Tone::Mint)), format!("{a} ahead"), Tone::Text2));
    }
    if let Some(b) = sync.behind {
        parts.push((Some((Icon::ArrowDown, Tone::Amber)), format!("{b} behind"), Tone::Text2));
    }
    if let Some(n) = &sync.note {
        parts.push((None, n.clone(), Tone::Text2));
    }
    let fetched = if sync.fetching { Some("fetching…".to_string()) } else { sync.fetched.as_ref().map(|f| format!("fetched {f}")) };
    if let Some(f) = fetched {
        let t = if parts.is_empty() { f } else { format!("· {f}") };
        parts.push((None, t, Tone::Dim));
    }
    parts
}

/// `sync_parts` in few words, for a narrow header: "↑2 ↓1 · 2m ago", and
/// "upstream gone" for "origin/x is gone".
pub fn sync_parts_short(sync: &SyncView) -> Vec<SyncPart> {
    sync_parts(sync)
        .into_iter()
        .map(|(icon, t, tone)| {
            let t = match icon {
                Some(_) => t.split(' ').next().unwrap_or_default().to_string(),
                None if t.ends_with(" is gone") => "upstream gone".into(),
                None => t.replace("fetched ", ""),
            };
            (icon, t, tone)
        })
        .collect()
}

/// "↑2 ahead ↓1 behind · fetched 2m ago" from `x`, up to `end`, in fewer
/// words when it does not fit (`sync_parts_short`); what still does not
/// fit is left out from the end, whole. A click on it fetches (`f`), so it
/// shows a hover like a ghost button's.
fn sync_line(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, end: f32, sync: &SyncView) {
    let s = ui.s;
    let size = 12.0 * s;
    let (pad, h) = (6.0 * s, 24.0 * s);
    let under = out.len();
    let x = x + pad;
    let mut at = x;
    let width = |ui: &mut Ui, parts: &[SyncPart]| parts.iter().enumerate().map(|(i, (icon, t, _))| if i > 0 { 10.0 * s } else { 0.0 } + if icon.is_some() { 16.0 * s } else { 0.0 } + ui.width(t, Font::Mono, size)).sum::<f32>();
    let mut parts = sync_parts(sync);
    if x + width(ui, &parts) > end {
        parts = sync_parts_short(sync);
    }
    for (i, (icon, t, tone)) in parts.into_iter().enumerate() {
        let gap = if i > 0 { 10.0 * s } else { 0.0 };
        let iw = if icon.is_some() { 16.0 * s } else { 0.0 };
        let tw = ui.width(&t, Font::Mono, size);
        if at + gap + iw + tw > end {
            break;
        }
        at += gap;
        if let Some((i, c)) = icon {
            widgets::icon(out, i, at, cy - 6.5 * s, 13.0 * s, widgets::tone(c));
            at += iw;
        }
        text(out, at, cy, t, (Font::Mono, size, widgets::tone(tone)), None);
        at += tw;
    }
    if at > x {
        let r = Rect::new(x - pad, cy - h / 2.0, at - x + 2.0 * pad, h);
        if ui.hover == Hit::GitFetch {
            out.insert(under, Prim::Quad(crate::scene::Quad::fill(r, 6.0 * s, widgets::HOVER)));
        }
        ui.hits.push((r, Hit::GitFetch));
    }
}

fn rail(ui: &mut Ui, out: &mut Vec<Prim>, a: &Areas, v: &GitView) {
    let (s, hair) = (ui.s, ui.hair);
    let r = a.rail;
    quad(out, Rect::new(r.x + r.w - hair, r.y, hair, r.h), 0.0, widgets::BORDER);
    let bx = r.x + (r.w - 44.0 * s) / 2.0;
    let mut y = r.y + 10.0 * s;
    for sec in Section::ALL {
        if y + 48.0 * s > r.y + r.h - 46.0 * s {
            break;
        }
        let b = Rect::new(bx, y, 44.0 * s, 48.0 * s);
        let hit = Hit::GitSection(sec);
        let on = v.section == sec;
        if on {
            widgets::framed(out, b, 9.0 * s, SELECTED, SELECTED_BORDER, hair);
        } else if ui.hover == hit {
            quad(out, b, 9.0 * s, widgets::HOVER);
        }
        let c = if on { MINT } else if v.off.contains(&sec) { widgets::DISABLED } else { DIM_RAISED };
        widgets::icon(out, sec.icon(), b.x + 14.0 * s, b.y + 9.0 * s, 16.0 * s, c);
        // The keys that go there; after a `g`, only the letter, brighter.
        let (hint, hc) = if v.pending { (sec.key().to_string(), MINT) } else { (format!("g {}", sec.key()), if on { MINT } else { DIM }) };
        let size = 10.0 * s;
        let tw = ui.width(&hint, Font::Mono, size);
        text(out, b.x + (b.w - tw) / 2.0, b.y + 36.0 * s, hint, (Font::Mono, size, hc), None);
        ui.hits.push((b, hit));
        y += 52.0 * s;
    }
    let help = Rect::new(bx, r.y + r.h - 10.0 * s - 36.0 * s, 44.0 * s, 36.0 * s);
    if help.y >= r.y {
        let on = v.sheet.is_some();
        if on {
            widgets::framed(out, help, 9.0 * s, SELECTED, SELECTED_BORDER, hair);
        } else if ui.hover == Hit::GitHelp {
            quad(out, help, 9.0 * s, widgets::HOVER);
        }
        let size = 13.0 * s;
        let tw = ui.width("?", Font::MonoBold, size);
        text(out, help.x + (help.w - tw) / 2.0, help.y + help.h / 2.0, "?", (Font::MonoBold, size, if on { MINT } else { DIM_RAISED }), None);
        ui.hits.push((help, Hit::GitHelp));
    }
}

fn footer(ui: &mut Ui, out: &mut Vec<Prim>, a: &Areas, v: &GitView) {
    let (s, hair) = (ui.s, ui.hair);
    let f = a.footer;
    if f.h <= 0.0 {
        return;
    }
    quad(out, Rect::new(f.x, f.y, f.w, hair), 0.0, widgets::BORDER);
    let cy = f.y + f.h / 2.0;
    let right = f.x + f.w - 14.0 * s;
    let mut x = f.x + 14.0 * s;
    let size = 12.0 * s;
    for (i, h) in v.footer.iter().enumerate() {
        let w = widgets::keycaps_width(ui, &h.keys) + 6.0 * s + ui.width(&h.word, Font::Ui, size);
        let gap = if i > 0 { 16.0 * s } else { 0.0 };
        // Hints that do not fit are left out whole.
        if x + gap + w > right {
            break;
        }
        x += gap;
        x += widgets::keycaps(ui, out, x, cy, &h.keys, DIM_RAISED) + 6.0 * s;
        text(out, x, cy, h.word.clone(), (Font::Ui, size, DIM), None);
        x += ui.width(&h.word, Font::Ui, size);
    }
}

fn body(ui: &mut Ui, out: &mut Vec<Prim>, a: &Areas, v: &GitView) {
    let s = ui.s;
    let sv = &v.screen;
    let mut filter = a.filter;
    if let Some(b) = sv.back.as_ref().filter(|_| a.filter.h > 0.0) {
        let hit = Hit::GitAction(b.action);
        let hover = ui.hover == hit;
        let r = widgets::button(ui, out, a.filter.x, a.filter.y + a.filter.h / 2.0, &b.button, widgets::ButtonSize::Toolbar, hover);
        ui.hits.push((r, hit));
        let x = r.x + r.w + 8.0 * s;
        filter = Rect::new(x, filter.y, (filter.x + filter.w - x).max(0.0), filter.h);
    }
    if !sv.tools.is_empty() && a.filter.h > 0.0 {
        let hover = ui.hover;
        filter.w = (bar::tools(ui, out, a.filter, &sv.tools, hover) - 8.0 * s - a.filter.x).max(0.0);
    }
    if let Body::Commits(c) = &sv.body
        && a.filter.h > 0.0
    {
        filter = commits::toolbar(ui, out, filter, c);
    }
    if let Some(f) = &v.filter
        && a.filter.h > 0.0
    {
        widgets::input(ui, out, filter, f, Some("/"));
        ui.hits.push((filter, Hit::GitField(Field::Filter)));
    }
    if let Some(b) = &sv.banner
        && a.banner.h > 0.0
    {
        let hover = ui.hover;
        widgets::banner(ui, out, a.banner, b, sv.banner_done, hover);
    }
    let list = a.list;
    match &sv.body {
        Body::Loading { text: t, icon } => {
            let cy = list.y + 10.0 * s;
            widgets::icon(out, *icon, list.x + 4.0 * s, cy - 7.0 * s, 14.0 * s, DIM);
            widgets::text_cut(ui, out, list.x + 26.0 * s, cy, t, (Font::Ui, 12.5 * s, TEXT_2), list.w - 30.0 * s);
            let mut y = list.y + 28.0 * s;
            let mut k = 0;
            while y + widgets::SKELETON_H * s <= list.y + list.h && k < 8 {
                widgets::skeleton(out, Rect::new(list.x, y, list.w, widgets::SKELETON_H * s), k, s);
                y += widgets::SKELETON_H * s;
                k += 1;
            }
        }
        Body::Notice(n) => {
            let hover = ui.hover;
            widgets::notice(ui, out, list, n, hover);
        }
        Body::Rows(rows) => {
            let start = out.len();
            let heights: Vec<f32> = rows.iter().map(RowView::height).collect();
            let tops = tops(&heights);
            for (i, row) in rows.iter().enumerate() {
                list_row(ui, out, list, v, i, tops[i], row);
            }
            if sv.stale {
                fade(&mut out[start..]);
            }
        }
        Body::Window(w) => {
            let start = out.len();
            let tops = tops(&w.heights);
            for (k, row) in w.rows.iter().enumerate() {
                let i = w.first + k;
                if let Some(&top) = tops.get(i) {
                    list_row(ui, out, list, v, i, top, row);
                }
            }
            if sv.stale {
                fade(&mut out[start..]);
            }
        }
        Body::Diff(d) => diff::draw(ui, out, list, d),
        Body::Pull(p) => pr::draw_pull(ui, out, list, p),
        Body::Commits(c) => commits::draw(ui, out, list, v, c),
        Body::Review(r) => review::draw(ui, out, a.body, r, a.body.w / s + RAIL_W),
        Body::Finding(f) => finding::draw(ui, out, list, f),
    }
    if let Some(note) = &sv.footnote
        && a.footnote.h > 0.0
    {
        let lines = widgets::flow(ui, &[Span::plain(note).tone(Tone::Dim)], Font::Ui, 12.0 * s, a.footnote.w);
        widgets::draw_flow(out, lines, a.footnote.x, a.footnote.y + 14.0 * s, 12.0 * s, 17.0 * s, false);
    }
    if let Some(b) = &sv.bar
        && a.bar.h > 0.0
    {
        // A list shorter than its room has the bar's line (a legend) right
        // under its last row.
        let content = match &sv.body {
            Body::Rows(rows) => Some(rows.iter().map(|r| r.height() + ROW_GAP).sum::<f32>()),
            Body::Window(w) => Some(w.heights.iter().sum::<f32>() + ROW_GAP * w.heights.len() as f32),
            _ => None,
        };
        let line_y = content.map(|h| list.y + (h - v.top + GAP) * s).filter(|&y| y > list.y && y < a.bar.y);
        let hover = ui.hover;
        bar::draw(ui, out, a.bar, b, (hover, v.bar_more && v.sheet.is_none() && v.dialog.is_none()), line_y);
    }
}

/// Row `i` of a list, `top` points from the list's start: drawn when any
/// of it is in the list's rect, cut to it (`widgets::clip_band`), so a
/// tall card scrolled half out still shows its half.
fn list_row(ui: &mut Ui, out: &mut Vec<Prim>, list: Rect, v: &GitView, i: usize, top: f32, row: &RowView) {
    let s = ui.s;
    let (top, h) = ((top - v.top) * s, row.height() * s);
    if top + h <= 0.5 || top >= list.h - 0.5 {
        return;
    }
    let whole = top >= -0.5 && top + h <= list.h + 0.5;
    let from = widgets::mark(ui, out);
    list_row_at(ui, out, list, v, i, top, h, row);
    if !whole {
        widgets::clip_band(ui, out, from, list.y, list.y + list.h);
    }
}

#[allow(clippy::too_many_arguments)]
fn list_row_at(ui: &mut Ui, out: &mut Vec<Prim>, list: Rect, v: &GitView, i: usize, top: f32, h: f32, row: &RowView) {
    let s = ui.s;
    let r = Rect::new(list.x, list.y + top, list.w, h);
    let hit = Hit::GitRow(i);
    // Over the row's own button the row is still under the pointer.
    let (sel, hov) = (v.selected == Some(i), ui.hover == hit || matches!(ui.hover, Hit::GitRowAction(r, _) if r == i));
    // The gap under a row is its own, so the pointer always finds one.
    // The row's hit goes first: the last hit pushed wins (`Layout::hit`),
    // so the buttons, chips and fields drawn on it take their own clicks.
    ui.hits.push((Rect { h: h + ROW_GAP * s, ..r }, hit));
    let start = out.len();
    let buttons = draw_row(ui, out, r, row, sel, hov);
    if sel && !v.focused {
        unfocus(&mut out[start..], r, ui.s);
    }
    for (b, action) in buttons {
        ui.hits.push((b, Hit::GitRowAction(i, action)));
    }
}

/// Draw `row` in `r`; the rects of the buttons it shows under the pointer,
/// each with its action.
fn draw_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, row: &RowView, sel: bool, hov: bool) -> Vec<(Rect, u8)> {
    let s = ui.s;
    match row {
        RowView::One(o) => return widgets::one_line_row(ui, out, r, o, sel, hov),
        RowView::Label { text, count, button } => widgets::label_row(ui, out, r, text, *count, button.as_ref()),
        RowView::Block(b) => cards::block(ui, out, r, b),
        RowView::InCard { row, part } => {
            // The card reaches over the gap under the row, but for its end.
            let gap = if part.bottom() { 0.0 } else { ROW_GAP * s };
            widgets::card_part(ui, out, Rect { h: r.h + gap, ..r }, *part, 12.0 * s, widgets::SURFACE_2);
            let inner = Rect::new(r.x + cards::CARD_PAD * s, r.y, (r.w - 2.0 * cards::CARD_PAD * s).max(0.0), r.h);
            // Selection and hover inside the card are on its colour; a
            // one-line row draws a selection over its hover itself, and
            // shows its button under the pointer either way.
            let hov = if matches!(**row, RowView::One(_) | RowView::Finding(_)) { hov } else { hov && !sel };
            return draw_row(ui, out, inner, row, sel, hov);
        }
        RowView::Branch(l) => return branchrow::draw(ui, out, r, l, sel, hov).into_iter().collect(),
        RowView::Pr(l) => pr::draw_line(ui, out, r, l, sel, hov),
        RowView::Finding(l) => return finding::draw_line(ui, out, r, l, sel, hov).into_iter().collect(),
    }
    Vec::new()
}

/// The selection's bar while the panel does not hold the keys: grey, so
/// only the side with the keys shows mint.
pub const UNFOCUSED: crate::scene::Rgba = widgets::DIM;

/// The selection's bar among a row's `prims` (in `r`) unlit: the mint bar
/// down the row's left (`widgets::selection`) turns grey; chips and
/// buttons in the row keep their colours.
fn unfocus(prims: &mut [Prim], r: Rect, s: f32) {
    for p in prims {
        if let Prim::Quad(q) = p
            && q.fill == widgets::MINT
            && (q.rect.x - r.x).abs() < 0.5
            && q.rect.w <= widgets::SELECTION_BAR * s + 0.01
            && q.rect.h >= r.h * 0.5
        {
            q.fill = UNFOCUSED;
        }
    }
}

/// Make `prims` a little more than half as opaque as they are (rows
/// that are not there yet, or no longer).
fn fade(prims: &mut [Prim]) {
    let alpha = 0.55;
    for p in prims {
        match p {
            Prim::Quad(q) => {
                q.fill[3] *= alpha;
                q.border[3] *= alpha;
            }
            Prim::Label(l) => l.color[3] *= alpha,
        }
    }
}

/// The shortcuts sheet over the body: a title, then a card per group of
/// keycaps and what they do. Parts scrolled past the body are left out;
/// a card cut by its edge is cut with it.
fn draw_sheet(ui: &mut Ui, out: &mut Vec<Prim>, body: Rect, sheet: &SheetView) {
    let (s, hair) = (ui.s, ui.hair);
    quad(out, body, 0.0, SURFACE_1);
    ui.hits.push((body, Hit::GitSheet));
    let area = body.inset(PAD * s);
    let (lo, hi) = (area.y, area.y + area.h);
    let inside = |y: f32, h: f32| y >= lo - 0.5 && y + h <= hi + 0.5;
    let mut y = area.y - sheet.top * s;
    if inside(y, 40.0 * s) {
        text(out, area.x, y + 14.0 * s, "Keyboard shortcuts", (Font::UiBold, 15.0 * s, TEXT), None);
        let esc = vec!["Esc".to_string()];
        let w = widgets::keycaps_width(ui, &esc);
        widgets::keycaps(ui, out, area.x + area.w - w, y + 14.0 * s, &esc, DIM_RAISED);
        text(out, area.x, y + 36.0 * s, "Single letters work while no field has focus.", (Font::Ui, 12.0 * s, DIM), Some(area.w));
    }
    y += SHEET_HEAD * s;
    // The text starts after the widest keys of the sheet (PageUp PageDown
    // is wider than the usual column), the same for every group.
    let widest = sheet.groups.iter().flat_map(|g| &g.rows).map(|(keys, _)| widgets::keycaps_width(ui, keys)).fold(0.0, f32::max);
    let col = (84.0 * s).max(widest + 12.0 * s).min(area.w * 0.5);
    for (gi, g) in sheet.groups.iter().enumerate() {
        if gi > 0 {
            y += SHEET_GAP * s;
        }
        let h = (SHEET_GROUP + g.rows.iter().map(|r| crate::gitpanel::sheet_row_height(&r.1)).sum::<f32>()) * s;
        // The card, cut to the area.
        let (top, bottom) = (y.max(lo), (y + h).min(hi));
        if bottom > top {
            widgets::framed(out, Rect::new(area.x, top, area.w, bottom - top), 12.0 * s, SURFACE_1, widgets::BORDER, hair);
        }
        let x = area.x + 16.0 * s;
        if inside(y + 14.0 * s, 18.0 * s) {
            text(out, x, y + 23.0 * s, g.title.clone(), (Font::UiBold, 13.0 * s, MINT), None);
        }
        let mut ry = y + 37.0 * s;
        for (keys, what) in &g.rows {
            // A row too long for its column comes wrapped (`\n`): its
            // lines under each other, the keys on the first.
            let rh = crate::gitpanel::sheet_row_height(what) * s;
            if inside(ry, rh) {
                let cy = ry + SHEET_ROW * s / 2.0;
                widgets::keycaps(ui, out, x, cy, keys, DIM_RAISED);
                for (k, l) in what.split('\n').enumerate() {
                    widgets::text_cut(ui, out, x + col, cy + k as f32 * crate::gitpanel::SHEET_LINE * s, l, (Font::Ui, 13.0 * s, TEXT_2), area.w - 32.0 * s - col);
                }
            }
            ry += rh;
        }
        y += h;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Measure;
    use crate::ui::{Layout, StatusInfo, TabInfo, build};

    use crate::scene::FakeMeasure as Fake;

    /// A narrow header says the sync in fewer words rather than dropping
    /// the fetch time, and a gone upstream as "upstream gone".
    #[test]
    fn the_sync_line_shortens() {
        let s = SyncView { ahead: Some(0), behind: Some(3), note: None, fetched: Some("2m ago".into()), fetching: false };
        let texts = |p: Vec<SyncPart>| p.into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(texts(sync_parts(&s)), ["0 ahead", "3 behind", "· fetched 2m ago"]);
        assert_eq!(texts(sync_parts_short(&s)), ["0", "3", "· 2m ago"]);
        let gone = SyncView { note: Some("origin/feat/x is gone".into()), fetched: None, ..SyncView::default() };
        assert_eq!(texts(sync_parts_short(&gone)), ["upstream gone"]);
    }

    fn state<'a>(w: f32, h: f32, tabs: &'a [TabInfo], status: &'a StatusInfo, git: Option<&'a GitView>) -> UiState<'a> {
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
            workers: None,
            phone: None,
            watermark: false,
            sidebar: None,
            git,
            hover: Hit::None,
            tab_scroll: 0,
            reveal_active: true,
            recent: Default::default(),
            web: Some(false),
            review: None,
            popup: None,
            tip: None,
            pilot: None,
            found: None,
            council: None,
        }
    }

    fn rect_of(l: &Layout, hit: Hit) -> Rect {
        l.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r).unwrap_or_else(|| panic!("{hit:?}"))
    }

    fn centre(r: Rect) -> (f32, f32) {
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    /// A panel as `gitpanel` makes it for a 1440 × 900 window at 2×.
    fn view(mode: Mode) -> GitView {
        GitView {
            width: 1280.0,
            docked: if mode == Mode::Docked { 1280.0 } else { 0.0 },
            mode,
            focused: true,
            repo: "nyx".into(),
            branch: Some("main".into()),
            sync: Some(SyncView { ahead: Some(2), behind: Some(1), note: None, fetched: Some("2m ago".into()), fetching: false }),
            section: Section::Commits,
            footer: vec![Hint::new(&["j", "k"], "move"), Hint::new(&["↩"], "open")],
            screen: ScreenView {
                filter: Some("Filter".into()),
                body: Body::Rows(
                    (0..40)
                        .map(|i| if i % 4 == 0 { RowView::Pr(pr::Line::Row(pr::Row { title: format!("pull {i}"), ..pr::Row::default() })) } else { RowView::One(OneLine { text: vec![Span::plain("a")], ..OneLine::default() }) })
                        .collect(),
                ),
                ..ScreenView::default()
            },
            filter: Some(InputView::default()),
            selected: Some(1),
            ..GitView::default()
        }
    }

    #[test]
    fn the_panel_docks_right_under_the_title_bar() {
        let (t, status) = (Vec::new(), StatusInfo::default());
        let v = view(Mode::Docked);
        let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
        let p = rect_of(&l, Hit::Git);
        let c = content_rect(2880.0, 1800.0, 2.0);
        assert_eq!((p.x, p.y, p.w, p.h), (2880.0 - 1280.0, c.y, 1280.0, c.h));
        assert!(l.over.is_empty(), "docked, it is drawn under the panes' layer");
        let v = view(Mode::Full);
        let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
        let p = rect_of(&l, Hit::Git);
        assert_eq!((p.x, p.w), (0.0, 2880.0));
        assert!(!l.over.is_empty());
    }

    /// Each rail button and header control is found under the pointer.
    #[test]
    fn the_rail_and_header_hit() {
        let (t, status) = (Vec::new(), StatusInfo::default());
        let v = view(Mode::Docked);
        let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
        let panel = rect_of(&l, Hit::Git);
        let mut last = 0.0;
        for sec in Section::ALL {
            let r = rect_of(&l, Hit::GitSection(sec));
            assert!(r.x >= panel.x && r.x + r.w <= panel.x + RAIL_W * 2.0, "{sec:?} in the rail");
            assert!(r.y > last, "{sec:?} under the one before");
            last = r.y;
            let (x, y) = centre(r);
            assert_eq!(l.hit(x, y), Hit::GitSection(sec));
        }
        let help = rect_of(&l, Hit::GitHelp);
        assert!(help.y > last, "? at the bottom");
        assert_eq!(l.hit(centre(help).0, centre(help).1), Hit::GitHelp);
        for hit in [Hit::GitExpand, Hit::GitField(Field::Filter)] {
            let r = rect_of(&l, hit);
            let (x, y) = centre(r);
            assert_eq!(l.hit(x, y), hit);
        }
        // The header is one row, the expand button in its middle; no field
        // under it, nor an empty band where one was.
        let expand = rect_of(&l, Hit::GitExpand);
        assert!(expand.y > panel.y && expand.y + expand.h < panel.y + HEADER_H * 2.0, "{expand:?} in the header");
        let (above, below) = (expand.y - panel.y, panel.y + HEADER_H * 2.0 - (expand.y + expand.h));
        assert!((above - below).abs() <= 2.0, "balanced: {above} above, {below} below");
        assert!(rect_of(&l, Hit::GitField(Field::Filter)).y >= panel.y + HEADER_H * 2.0, "the filter is under the header");
        // Between controls the panel takes the click.
        assert_eq!(l.hit(panel.x + RAIL_W * 2.0 + 4.0, panel.y + HEADER_H * 2.0 + 2.0), Hit::Git);
    }

    /// A row with a button shows it only under the pointer, over the
    /// row's hit: a click there is the button's, elsewhere the row's.
    #[test]
    fn a_rows_button_shows_under_the_pointer() {
        let (t, status) = (Vec::new(), StatusInfo::default());
        let mut v = view(Mode::Docked);
        let b = RowButton { button: ButtonView { label: "Stage".into(), keys: Some("s".into()), ..ButtonView::default() }, action: 7 };
        let other = RowButton { button: ButtonView { label: "Discard…".into(), keys: Some("⌫".into()), ..ButtonView::default() }, action: 8 };
        v.screen.body = Body::Rows((0..3).map(|_| RowView::One(OneLine { text: vec![Span::plain("a")], buttons: vec![other.clone(), b.clone()], ..OneLine::default() })).collect());
        let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
        assert!(!l.hits.iter().any(|(_, h)| matches!(h, Hit::GitRowAction(..))), "no pointer, no button");
        for hover in [Hit::GitRow(1), Hit::GitRowAction(1, 7), Hit::GitRowAction(1, 8)] {
            let mut st = state(2880.0, 1800.0, &t, &status, Some(&v));
            st.hover = hover;
            let l = build(&st, &mut Fake);
            let r = rect_of(&l, Hit::GitRowAction(1, 7));
            assert_eq!(l.hit(centre(r).0, centre(r).1), Hit::GitRowAction(1, 7), "{hover:?}");
            let row = rect_of(&l, Hit::GitRow(1));
            assert_eq!(l.hit(row.x + 4.0, centre(row).1), Hit::GitRow(1));
            let left = rect_of(&l, Hit::GitRowAction(1, 8));
            assert_eq!(l.hit(centre(left).0, centre(left).1), Hit::GitRowAction(1, 8), "{hover:?}");
            assert!(left.x + left.w < r.x, "in their order");
            assert_eq!(l.hits.iter().filter(|(_, h)| matches!(h, Hit::GitRowAction(..))).count(), 2, "only the row under the pointer");
        }
    }

    /// The button for all of a group is on its label, always there.
    #[test]
    fn a_labels_button_is_at_its_right() {
        let (t, status) = (Vec::new(), StatusInfo::default());
        let mut v = view(Mode::Docked);
        let all = ActionView { button: ButtonView { label: "Discard all…".into(), kind: ButtonKind::Ghost, ..ButtonView::default() }, action: 9 };
        let label = |button| RowView::Label { text: "Unstaged".into(), count: Some(2), button };
        v.screen.body = Body::Rows(vec![label(Some(all)), label(None)]);
        let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
        let r = rect_of(&l, Hit::GitAction(9));
        assert_eq!(l.hit(centre(r).0, centre(r).1), Hit::GitAction(9));
        assert_eq!(l.hits.iter().filter(|(_, h)| matches!(h, Hit::GitAction(9))).count(), 1, "one label has it");
    }

    /// Rows are where the list maths says; one partly in the list is drawn
    /// and takes clicks only on its part in the list.
    #[test]
    fn rows_hit_where_they_are() {
        let (t, status) = (Vec::new(), StatusInfo::default());
        let mut v = view(Mode::Docked);
        v.top = 30.0;
        let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
        let rows: Vec<(Rect, usize)> = l.hits.iter().filter_map(|(r, h)| if let Hit::GitRow(i) = h { Some((*r, *i)) } else { None }).collect();
        let a = areas(rect_of(&l, Hit::Git), &v.screen, 2.0);
        assert!(!rows.is_empty());
        let heights: Vec<f32> = (0..40).map(|i| if i % 4 == 0 { 56.0 } else { 28.0 }).collect();
        let t = tops(&heights);
        for (r, i) in &rows {
            let y = a.list.y + (t[*i] - 30.0) * 2.0;
            assert_eq!(r.y, y.max(a.list.y), "row {i}");
            assert!(r.y >= a.list.y && r.y < a.list.y + a.list.h);
        }
        assert_eq!((rows[0].1, rows[0].0.h), (0, (56.0 - 30.0 + ROW_GAP) * 2.0), "row 0's part below the top, with its gap");
        assert_eq!(rows[1].1, 1);
        let (x, y) = centre(rows[1].0);
        assert_eq!(l.hit(x, y), Hit::GitRow(1));
    }

    /// A review over the whole window: its controls take their clicks, and
    /// the diff's rows stay in its box above the pending-review bar.
    #[test]
    fn a_review_is_drawn_over_the_whole_body() {
        use review::{BarView, DiffArea, DiffPart, Half, HeadView, ReviewView, Row, TreeKind, TreeRow, TreeView};
        let (t, status) = (Vec::new(), StatusInfo::default());
        let mut v = view(Mode::Full);
        v.width = 1440.0;
        v.filter = None;
        let half = |n: u32, k: diff::Kind| Some(Half { kind: k, number: Some(n), first: true, text: "let x = 1;".into(), marks: vec![(4, 5)] });
        let mut rows = vec![(0.0, Row::Hunk("@@ -1,2 +1,2 @@".into()))];
        for i in 0..60 {
            rows.push((26.0 + 20.0 * i as f32, Row::Pair { left: half(i, diff::Kind::Removed), right: half(i, diff::Kind::Added), cursor: None, hit: Some(160 + i as u8) }));
        }
        let rv = ReviewView {
            head: HeadView { close: ActionView { button: ButtonView { label: "Close review".into(), keys: Some("Esc".into()), ..ButtonView::default() }, action: 0 }, number: "#418".into(), title: "Palette".into(), split: true, modes: (1, 2), ..HeadView::default() },
            tree: TreeView {
                rows: vec![(0.0, TreeRow { kind: TreeKind::File { status: Status::Modified, name: "cell.rs".into(), indent: 0.0, added: 2, removed: 1, viewed: false }, selected: true, hit: Some(40), box_hit: Some(100) })],
                filter_hit: 3,
                ..TreeView::default()
            },
            diff: DiffPart::Diff(DiffArea { split: true, rows, ..DiffArea::default() }),
            bar: Some(BarView { pending: true, text: "1 comment on 1 file".into(), buttons: vec![ActionView { button: ButtonView { label: "Approve".into(), keys: Some("⌘↩".into()), ..ButtonView::default() }, action: 9 }] }),
            ..ReviewView::default()
        };
        v.screen = ScreenView { body: Body::Review(Box::new(rv)), ..ScreenView::default() };
        let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
        for hit in [Hit::GitAction(0), Hit::GitAction(1), Hit::GitAction(2), Hit::GitAction(3), Hit::GitAction(40), Hit::GitAction(100), Hit::GitAction(9), Hit::GitAction(160)] {
            let r = rect_of(&l, hit);
            let (x, y) = centre(r);
            assert_eq!(l.hit(x, y), hit);
        }
        let bar = rect_of(&l, Hit::GitAction(9));
        let lines: Vec<Rect> = l.hits.iter().filter_map(|(r, h)| matches!(h, Hit::GitAction(160..=254)).then_some(*r)).collect();
        assert!(lines.len() > 5 && lines.len() < 60, "only the rows in view: {}", lines.len());
        assert!(lines.iter().all(|r| r.y + r.h <= bar.y - 10.0), "above the bar");
    }

    /// The overlaid panel hides what is under it and is under the finder.
    #[test]
    fn overlay_keeps_popovers_on_top() {
        let (t, status) = (Vec::new(), StatusInfo::default());
        let v = view(Mode::Overlay);
        let l = build(&state(1998.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
        let p = rect_of(&l, Hit::Git);
        assert_eq!(p.x, 1998.0 - 1280.0);
        assert!(l.over.iter().any(|q| matches!(q, Prim::Label(_))));
    }

    #[test]
    fn a_dialog_takes_the_panel() {
        let (t, status) = (Vec::new(), StatusInfo::default());
        let mut v = view(Mode::Docked);
        v.dialog = Some(crate::gitpanel::screen::confirm_delete("d", "perf/glyph", "Loses one commit.", Some("origin/perf/glyph")).view());
        let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
        let cancel = rect_of(&l, Hit::GitDialog(Control::Cancel));
        let confirm = rect_of(&l, Hit::GitDialog(Control::Confirm));
        assert!(cancel.x + cancel.w <= confirm.x, "Cancel, then the action, at the right");
        let (x, y) = centre(rect_of(&l, Hit::GitSection(Section::Overview)));
        assert_eq!(l.hit(x, y), Hit::GitScrim, "the rail is under the scrim");
        let (x, y) = centre(rect_of(&l, Hit::GitDialog(Control::Check)));
        assert_eq!(l.hit(x, y), Hit::GitDialog(Control::Check));
    }

    /// The selected row is mint while the panel has the keys, and only a
    /// neutral fill while the terminal has them, as in the sidebar.
    #[test]
    fn the_selection_dims_without_the_keys() {
        let (t, status) = (Vec::new(), StatusInfo::default());
        // Rows' fills, not the rail's chosen section.
        let bar = |l: &Layout, c| l.under.iter().filter(|p| matches!(p, Prim::Quad(q) if q.fill == c && q.rect.w <= widgets::SELECTION_BAR * 2.0 + 0.01 && q.rect.h > 20.0)).count();
        let mint = |l: &Layout| bar(l, widgets::MINT);
        let unlit = |l: &Layout| bar(l, UNFOCUSED);
        let mut v = view(Mode::Docked);
        v.screen.body = Body::Rows((0..6).map(|_| RowView::One(OneLine { text: vec![Span::plain("a")], ..OneLine::default() })).collect());
        let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
        assert!(mint(&l) >= 1);
        assert_eq!(unlit(&l), 0);
        v.focused = false;
        let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
        assert_eq!(mint(&l), 0, "no mint selection without the keys");
        assert_eq!(unlit(&l), 1);
    }

    fn labels(prims: &[Prim]) -> Vec<&crate::scene::Label> {
        prims.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l) } else { None }).collect()
    }

    fn label_rect(l: &crate::scene::Label) -> Rect {
        let w = Fake.text_width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
        Rect::new(l.x, l.y - l.size / 2.0, w, l.size)
    }

    /// Labels are drawn after every quad of their layer: none of the
    /// screen's under a sheet or a dialog may be left to show through it,
    /// and those under the scrim are dimmed with it.
    #[test]
    fn overlays_hide_the_text_under_them() {
        let (t, status) = (Vec::new(), StatusInfo::default());
        for mode in [Mode::Docked, Mode::Overlay] {
            let plain = view(mode);
            let st = state(2880.0, 1800.0, &t, &status, Some(&plain));
            let base = build(&st, &mut Fake);
            let layer = |l: &Layout| if mode == Mode::Docked { l.under.clone() } else { l.over.clone() };
            let before = layer(&base);
            let screen = labels(&before);
            let same = |a: &crate::scene::Label, b: &crate::scene::Label| a.text == b.text && a.x == b.x && a.y == b.y;

            let mut v = view(mode);
            v.sheet = Some(SheetView { top: 0.0, groups: vec![SheetGroup { title: "Move".into(), rows: vec![(vec!["j".into()], "Down".into())] }] });
            let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
            let body = rect_of(&l, Hit::GitSheet);
            let after = layer(&l);
            let shown = labels(&after);
            assert!(shown.iter().any(|a| a.text == "Keyboard shortcuts"));
            for a in &shown {
                if screen.iter().any(|b| same(a, b)) {
                    assert!(!crate::ui::overlaps(&body, &label_rect(a)), "{mode:?}: {:?} shows through the sheet", a.text);
                }
            }

            let mut v = view(mode);
            v.dialog = Some(crate::gitpanel::screen::confirm_delete("d", "perf/glyph", "Loses one commit.", Some("origin/perf/glyph")).view());
            let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
            let panel = rect_of(&l, Hit::Git);
            let card = l.hits.iter().filter(|(r, h)| *h == Hit::GitScrim && *r != panel).map(|(r, _)| *r).next().expect("the dialog");
            let after = layer(&l);
            let shown = labels(&after);
            let mut dimmed = 0;
            for a in &shown {
                if let Some(b) = screen.iter().find(|b| same(a, b)) {
                    assert!(!crate::ui::overlaps(&card, &label_rect(a)), "{mode:?}: {:?} shows through the dialog", a.text);
                    // The hint bar says the dialog's keys: over the scrim.
                    let hints = label_rect(a).y >= panel.y + panel.h - FOOTER_H * 2.0;
                    if crate::ui::overlaps(&panel, &label_rect(a)) && !hints {
                        assert_ne!(a.color, b.color, "{mode:?}: {:?} is under the scrim", a.text);
                        dimmed += 1;
                    }
                }
            }
            assert!(dimmed > 0, "the rest of the panel is still drawn, dimmed");
        }
    }

    /// Buttons, chips and fields drawn on a row of the list take their own
    /// clicks: the row's hit, under them, does not shadow them (the
    /// Overview's Pull, Push, Stage all, Commit…, the pull requests' filter
    /// chips).
    #[test]
    fn controls_on_rows_take_their_clicks() {
        let (t, status) = (Vec::new(), StatusInfo::default());
        let button = |label: &str, action: u8| ActionView { button: ButtonView { label: label.into(), ..ButtonView::default() }, action };
        let card = cards::BranchCard { name: "main".into(), buttons: vec![button("Pull", 1), button("Push", 2)], ..cards::BranchCard::default() };
        let head = cards::CardHead { title: "Changes".into(), sub: "3 files".into(), buttons: vec![button("Stage all", 3), button("Commit…", 4)] };
        let field = cards::FieldView { rows: 2, action: 5, button: Some(button("Commit", 6)), ..cards::FieldView::default() };
        let chip = |label: &str, action: u8| pr::FilterChip { label: label.into(), key: (action - 6).to_string(), selected: action == 7, action, ..pr::FilterChip::default() };
        let rows = vec![
            RowView::Block(BlockView { height: card.height(), card: None, kind: Block::Branch(card) }),
            RowView::Block(BlockView { height: cards::HEAD_H, card: Some(CardPart::Top), kind: Block::Head(head) }),
            RowView::Block(BlockView { height: cards::FieldView::height(2), card: Some(CardPart::Bottom), kind: Block::Field(field) }),
            RowView::Pr(pr::Line::Head(pr::Head { chips: vec![chip("Open", 7), chip("Mine", 8)], meta: vec![Span::plain("Updated 2m ago")], sort: None })),
        ];
        for mode in [Mode::Docked, Mode::Full] {
            let mut v = view(mode);
            v.screen.body = Body::Rows(rows.clone());
            v.selected = None;
            let l = build(&state(2880.0, 1800.0, &t, &status, Some(&v)), &mut Fake);
            for action in 1..=8 {
                let (x, y) = centre(rect_of(&l, Hit::GitAction(action)));
                assert_eq!(l.hit(x, y), Hit::GitAction(action), "{mode:?}: action {action}");
            }
            // Beside them, the row still takes the click.
            let row = rect_of(&l, Hit::GitRow(1));
            assert_eq!(l.hit(row.x + 4.0, row.y + row.h / 2.0), Hit::GitRow(1), "{mode:?}");
        }
    }
}
