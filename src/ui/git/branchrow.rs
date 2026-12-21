//! The Branches screen's rows: a branch in fixed columns (name with its
//! chip, ahead/behind, last commit, age, pull request), a section label
//! with a line after it ("REMOTE 5 origin · github.com/…"), a note line
//! ("detached at c41d0aa") and room between sections. The name column is
//! up to 230 points and never more than 40% of the row, so the columns
//! after it line up; a long name is cut in its middle. The message takes
//! the rest, at least 160 points, or is left out.

use super::widgets::{self, DIM, DIM_RAISED, DIM_SELECTED, TEXT_2, text, text_cut};
use super::{ChipView, Icon, Span, Tone};
use crate::scene::{Font, Prim, Rect, Rgba};
use crate::ui::{Hit, Ui};

/// A branch row's height.
pub const ROW_H: f32 = 30.0;
/// A section label's height.
pub const LABEL_H: f32 = 24.0;
/// The name column, the ahead/behind column, the age and the pull request.
pub const NAME_W: f32 = 230.0;
pub const SYNC_W: f32 = 74.0;
pub const AGE_W: f32 = 30.0;
pub const PR_W: f32 = 58.0;
/// Room between columns, and inside the row's ends.
const COL_GAP: f32 = 10.0;
const PAD: f32 = 10.0;

/// What the pull request of a branch is, for the mark before its number:
/// a word's worth of state that never relies on colour alone (each has its
/// own icon).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrMark {
    /// Open, checks passing (✓, mint).
    Passing,
    /// Open, a check failing (✕, danger).
    Failing,
    /// Open, checks running (clock, amber).
    Pending,
    /// A draft (the draft icon, dim).
    Draft,
    /// Merged (the merge icon, purple).
    Merged,
    /// Open, no checks (the pull request icon, mint).
    Open,
    /// Closed without merging (the pull request icon, red).
    Closed,
}

impl PrMark {
    /// GitHub's state, without the checks.
    pub fn of(state: nyx_git::github::PrState) -> PrMark {
        use nyx_git::github::PrState;
        match state {
            PrState::Open => PrMark::Open,
            PrState::Draft => PrMark::Draft,
            PrState::Merged => PrMark::Merged,
            PrState::Closed => PrMark::Closed,
        }
    }

    /// GitHub's state, and for an open pull request its checks when known
    /// (skipped ones say nothing).
    pub fn with_checks(state: nyx_git::github::PrState, checks: Option<nyx_git::github::CheckState>) -> PrMark {
        use nyx_git::github::{CheckState, PrState};
        match (state, checks) {
            (PrState::Open, Some(CheckState::Passed)) => PrMark::Passing,
            (PrState::Open, Some(CheckState::Failed)) => PrMark::Failing,
            (PrState::Open, Some(CheckState::Pending)) => PrMark::Pending,
            _ => PrMark::of(state),
        }
    }

    pub fn icon(self) -> (Icon, Tone) {
        match self {
            PrMark::Passing => (Icon::Check, Tone::Mint),
            PrMark::Failing => (Icon::Cross, Tone::Danger),
            PrMark::Pending => (Icon::Clock, Tone::Amber),
            PrMark::Draft => (Icon::Draft, Tone::Dim),
            PrMark::Merged => (Icon::Merge, Tone::Purple),
            // As GitHub colours a pull request's state: open green,
            // closed red, merged purple, draft grey.
            PrMark::Open => (Icon::PullRequest, Tone::Mint),
            PrMark::Closed => (Icon::PullRequest, Tone::Danger),
        }
    }
}

/// The ahead/behind column.
#[derive(Clone, Debug, PartialEq)]
pub enum SyncCell {
    /// ↑ahead ↓behind its upstream; an arrow is coloured only when its
    /// count is not 0.
    Counts(u32, u32),
    /// A word or a dash in its tone ("—" for no upstream, "gone").
    Text(String, Tone),
}

impl Default for SyncCell {
    fn default() -> Self {
        SyncCell::Text("—".into(), Tone::Dim)
    }
}

/// A branch, local or remote, in its columns.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BranchRow {
    /// The branch icon for most, the merge icon for a merged branch, the
    /// clock for a stale one; in `tone`.
    pub icon: Icon,
    pub tone: Tone,
    pub name: String,
    /// Mint and bold for the current branch, dim for merged and stale.
    pub name_tone: Tone,
    pub bold: bool,
    /// "current", "merged" or "stale", after the name in its column.
    pub chip: Option<ChipView>,
    pub sync: SyncCell,
    /// The last commit's subject; `None` when the panel is narrow (the
    /// column is left out, not cut to nothing).
    pub subject: Option<String>,
    pub subject_tone: Tone,
    /// "2h", "4mo".
    pub age: String,
    /// The branch's pull request: its number and state. The slot keeps its
    /// width when there is none.
    pub pr: Option<(u32, PrMark)>,
    /// The screen's action that opens the pull request: its number takes
    /// a click.
    pub pr_action: Option<u8>,
}

/// One line of the Branches list.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// "LOCAL 7", "REMOTE 5 origin · github.com/nyx-term/nyx".
    Label { text: String, count: usize, note: String },
    /// A line of text over the lists ("detached at c41d0aa").
    Note(Vec<Span>),
    /// Room between two sections.
    Gap(f32),
    Branch(BranchRow),
}

impl Line {
    pub fn height(&self) -> f32 {
        match self {
            Line::Label { .. } | Line::Note(_) => LABEL_H,
            Line::Gap(h) => *h,
            Line::Branch(_) => ROW_H,
        }
    }

    /// Only branches take the selection.
    pub fn selectable(&self) -> bool {
        matches!(self, Line::Branch(_))
    }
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

fn color(t: Tone, selected: bool, hover: bool) -> Rgba {
    if t == Tone::Dim { dim_on(selected, hover) } else { widgets::tone(t) }
}

/// Draw `line` in `r`; the rect of its pull request's number, when that
/// takes a click, with the action.
pub(in crate::ui) fn draw(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, line: &Line, selected: bool, hover: bool) -> Option<(Rect, u8)> {
    let s = ui.s;
    match line {
        Line::Gap(_) => {}
        Line::Label { text: t, count, note } => {
            let cy = r.y + r.h / 2.0;
            let x = r.x + PAD * s;
            let w = widgets::section_label(ui, out, x, cy, t, Some(*count));
            let nx = x + w + 8.0 * s;
            if !note.is_empty() && r.x + r.w - nx > 20.0 * s {
                text_cut(ui, out, nx, cy, note, (Font::Ui, 12.0 * s, DIM), r.x + r.w - PAD * s - nx);
            }
        }
        Line::Note(spans) => {
            let cy = r.y + r.h / 2.0;
            let mut x = r.x + PAD * s;
            let right = r.x + r.w - PAD * s;
            for sp in spans {
                if right - x <= 8.0 * s {
                    break;
                }
                let font = if sp.mono { Font::Mono } else { Font::Ui };
                let c = if sp.tone == Tone::Dim { DIM } else { widgets::tone(sp.tone) };
                x += text_cut(ui, out, x, cy, &sp.text, (font, 12.0 * s, c), right - x);
            }
        }
        Line::Branch(b) => return branch(ui, out, r, b, selected, hover),
    }
    None
}

/// Where the columns of a row `w` points wide start, from its left: name,
/// ahead/behind, subject (with its width, 0 when left out), age, pull
/// request. In points.
pub fn columns(w: f32, subject: bool) -> [(f32, f32); 5] {
    // The name takes at most 40% of the row. It gives the message its
    // least room, but only down to `NAME_MIN` (or 40% of a narrower row):
    // a name is what a row is read by, so a wider row never has a
    // narrower name column; the message is left out first.
    let pr = (w - PAD - PR_W, PR_W);
    let age = (pr.0 - COL_GAP - AGE_W, AGE_W);
    let fixed = PAD + 20.0 + COL_GAP + SYNC_W + COL_GAP + COL_GAP + AGE_W + COL_GAP + PR_W + PAD;
    let least = NAME_MIN.min(w * 0.4);
    let most = if subject { (w - fixed - SUBJECT_MIN).max(least) } else { w - fixed };
    let nw = NAME_W.min(w * 0.4).min(most).max(80.0);
    let name = (PAD, nw);
    let sync = (PAD + nw + COL_GAP, SYNC_W);
    let sx = sync.0 + SYNC_W + COL_GAP;
    let room = age.0 - COL_GAP - sx;
    let sw = if subject && room >= SUBJECT_MIN { room } else { 0.0 };
    [name, sync, (sx, sw), age, pr]
}

/// The least room of the last commit's message; less, it is left out.
pub const SUBJECT_MIN: f32 = 120.0;
/// The name column's least width where the row has room for it.
pub const NAME_MIN: f32 = 200.0;

fn branch(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, b: &BranchRow, selected: bool, hover: bool) -> Option<(Rect, u8)> {
    let s = ui.s;
    widgets::row_fill(ui, out, r, selected, hover, false);
    let cy = r.y + r.h / 2.0;
    let cols = columns(r.w / s, b.subject.is_some());
    let at = |c: (f32, f32)| (r.x + c.0 * s, c.1 * s);
    // The name column: icon, name, chip. The name gives way to the chip.
    let (nx, nw) = at(cols[0]);
    widgets::icon(out, b.icon, nx, cy - 7.0 * s, 14.0 * s, color(b.tone, selected, hover));
    let mut x = nx + 20.0 * s;
    let chip_w = b.chip.as_ref().map_or(0.0, |c| widgets::chip_width(ui, c) + 6.0 * s);
    let font = if b.bold { Font::MonoBold } else { Font::Mono };
    let room = (nx + nw - x - chip_w).max(0.0);
    // Cut in its middle: a branch keeps its last word.
    let shown = widgets::cut_middle(ui, &b.name, font, 12.5 * s, room);
    let nwid = ui.width(&shown, font, 12.5 * s).min(room);
    text(out, x, cy, shown, (font, 12.5 * s, color(b.name_tone, selected, hover)), Some(room));
    x += nwid;
    if let Some(c) = &b.chip
        && x + chip_w <= nx + nw + 0.5
    {
        widgets::chip(ui, out, x + 6.0 * s, cy, c);
    }
    // Ahead and behind.
    let (sx, sw) = at(cols[1]);
    match &b.sync {
        SyncCell::Counts(ahead, behind) => {
            let size = 12.0 * s;
            let mut x = sx;
            for (n, icon, tone) in [(*ahead, Icon::ArrowUp, widgets::MINT), (*behind, Icon::ArrowDown, widgets::AMBER)] {
                let c = if n > 0 { tone } else { dim_on(selected, hover) };
                widgets::icon(out, icon, x, cy - 6.0 * s, 12.0 * s, c);
                x += 14.0 * s;
                let t = n.to_string();
                text(out, x, cy, t.clone(), (Font::Mono, size, TEXT_2), None);
                x += ui.width(&t, Font::Mono, size) + 8.0 * s;
                if x > sx + sw {
                    break;
                }
            }
        }
        SyncCell::Text(t, tone) => {
            text_cut(ui, out, sx, cy, t, (Font::Mono, 12.0 * s, color(*tone, selected, hover)), sw);
        }
    }
    // The last commit, when there is room for it.
    if let Some(subject) = &b.subject {
        let (x, w) = at(cols[2]);
        if w > 12.0 * s {
            text_cut(ui, out, x, cy, subject, (Font::Ui, 12.5 * s, color(b.subject_tone, selected, hover)), w);
        }
    }
    // The age, right-aligned in its column.
    let (ax, aw) = at(cols[3]);
    let size = 12.0 * s;
    let shown = crate::ui::ellipsize(ui, &b.age, Font::Ui, size, aw);
    let w = ui.width(&shown, Font::Ui, size);
    text(out, ax + aw - w, cy, shown, (Font::Ui, size, dim_on(selected, hover)), None);
    // The pull request, right-aligned in its slot.
    let (n, mark) = b.pr?;
    let (px, pw) = at(cols[4]);
    let (icon, tone) = mark.icon();
    let c = color(tone, selected, hover);
    let t = format!("#{n}");
    let tw = ui.width(&t, Font::Mono, size);
    let x = px + pw - tw;
    // Under the pointer the number, a link to its page, is underlined.
    let link = b.pr_action.map(|a| (Rect::new(x - 21.0 * s, cy - 11.0 * s, tw + 25.0 * s, 22.0 * s), a));
    let on = link.is_some_and(|(_, a)| matches!(ui.hover, Hit::GitRowAction(_, h) if h == a));
    let c = if on { widgets::TEXT } else { c };
    text(out, x, cy, t, (Font::Mono, size, c), None);
    if on {
        widgets::quad(out, Rect::new(x, cy + 7.0 * s, tw, ui.hair.max(1.0)), 0.0, c);
    }
    widgets::icon(out, icon, x - 17.0 * s, cy - 6.5 * s, 13.0 * s, c);
    link
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The columns line up whatever the row's width, the subject takes
    /// what is left, and a narrow row leaves it out.
    #[test]
    fn columns_line_up() {
        let wide = columns(556.0, true);
        let narrow = columns(436.0, false);
        assert!(wide[0].1 <= 556.0 * 0.4 + 0.01, "the name at most 40%: {wide:?}");
        assert!(wide[2].1 >= SUBJECT_MIN, "the message keeps its least room: {wide:?}");
        assert_eq!(wide[4].0 + wide[4].1, 546.0, "the pull request ends at the row's padding");
        assert_eq!(columns(1200.0, true)[0].1, NAME_W, "a wide row: the name's full column");
        assert!(columns(1200.0, true)[2].1 > 600.0, "the message takes the rest");
        assert_eq!(narrow[2].1, 0.0);
        assert!(narrow[3].0 > narrow[1].0 + SYNC_W, "the age still fits at 520 points");
        // The name is never narrower in a wider row, and has 200 points
        // where the row has room.
        assert!(wide[0].1 >= NAME_MIN, "{wide:?}");
        for w in (300..1300).step_by(10) {
            let (a, b) = (columns(w as f32, true)[0].1, columns(w as f32 + 10.0, true)[0].1);
            assert!(b >= a, "{w}: {a} then {b}");
            assert!(columns(w as f32, true)[0].1 >= columns(w as f32, false)[0].1.min(NAME_MIN.min(w as f32 * 0.4)) - 0.01);
        }
        assert_eq!(Line::Branch(BranchRow::default()).height(), ROW_H);
        assert!(!Line::Gap(8.0).selectable() && !Line::Label { text: "Local".into(), count: 1, note: String::new() }.selectable());
    }
}
