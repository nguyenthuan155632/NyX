//! The findings of local reviews as drawn: the lines of their list, each
//! review a card, and the page of one, its words over the diff it is
//! about. The words are rows as a pull request's page has them, and the
//! diff is the panel's own (`diff`), some of its lines marked.

use super::diff::{self, DiffView};
use super::pr::{self, PullRow, PullView};
use super::widgets::{
    self, BORDER, ButtonSize, DIM_RAISED, DIM_SELECTED, MINT, SURFACE_1, TEXT, TEXT_2, icon, pill, pill_width, quad, text, text_cut, tone,
};
use super::{ButtonView, Icon, RowButton, Tone};
use crate::scene::{Font, Prim, Rect};
use crate::ui::{Hit, Ui};

/// Height of a review's title line, of a finding's row, and of the row of
/// a review with none.
pub const HEAD_H: f32 = 62.0;
pub const ROW_H: f32 = 50.0;
pub const NONE_H: f32 = 30.0;
/// Between a finding's words and the diff under them: a line in the middle.
pub const SPLIT_GAP: f32 = 16.0;

const PAD: f32 = 10.0;
/// How much of its line the terminal of a review gets at most.
const FROM_MOST: f32 = 0.45;
/// Widest a reviewer's name gets on a row.
const AGENT_W: f32 = 118.0;
/// Most reviewers of one finding whose letters show, and from one to the
/// next.
const FACES: usize = 3;
const FACE_STEP: f32 = 18.0;

/// A line of the Review list, inside its review's card.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Head(Head),
    Row(Row),
    /// No finding yet, or none at all.
    None(String),
}

impl Line {
    pub fn height(&self) -> f32 {
        match self {
            Line::Head(_) => HEAD_H,
            Line::Row(_) => ROW_H,
            Line::None(_) => NONE_H,
        }
    }

    pub fn selectable(&self) -> bool {
        matches!(self, Line::Row(_))
    }
}

/// A review: its title and whether more is to come; under them what is
/// compared, how many findings there are and where it comes from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    pub title: String,
    pub state: (String, Tone),
    pub sub: String,
    /// Shown under the pointer.
    pub button: Option<HeadButton>,
    /// The terminal it was started in, and the code of a click that goes there
    /// (`Hit::GitItem`), unless it is closed.
    pub from: Option<(String, Option<u32>)>,
}

/// The button of a review's title, which no key selects: a click on it is a
/// `Hit::GitItem` with `code`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeadButton {
    pub button: ButtonView,
    pub code: u32,
}

/// A finding: how bad it is and its title; under them where it is, who
/// found it and how sure they are. Several reviewers who found the same are
/// one row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub icon: Icon,
    pub tone: Tone,
    pub title: String,
    /// "High".
    pub severity: String,
    /// "src/checkout.ts:41-45"; its file name is kept when it is cut.
    pub place: String,
    /// What there is to know of it, if anything: that its lines are not what
    /// they were ("Stale"), its status, whether it was checked.
    pub state: Vec<(String, Tone)>,
    /// Nothing is left to do about it: it steps back.
    pub settled: bool,
    /// The person picked it, with others.
    pub marked: bool,
    /// Who found it; most have one.
    pub agents: Vec<String>,
    /// "reproduced".
    pub confidence: String,
    /// Shown under the pointer.
    pub button: Option<RowButton>,
}

/// The page of one finding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FindingView {
    /// Its words, each row with where it starts from the top of the page.
    pub words: Vec<(f32, PullRow)>,
    /// The height they have; what is under it is the diff's.
    pub room: f32,
    pub under: Option<Under>,
}

/// What is under the words: the lines the finding is about, in their diff.
#[derive(Clone, Debug, PartialEq)]
pub enum Under {
    /// They are being looked up.
    Reading,
    Diff(DiffView),
}

/// Draw line `l` in `r`, inside its card; the rect of its button and the
/// button's action, while it shows.
pub(super) fn draw_line(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, l: &Line, selected: bool, hover: bool) -> Option<(Rect, u8)> {
    let s = ui.s;
    match l {
        Line::Head(h) => head(ui, out, r, h, hover),
        Line::Row(row) => return finding(ui, out, r, row, selected, hover),
        Line::None(t) => {
            text_cut(ui, out, r.x, r.y + 11.0 * s, t, (Font::Ui, 12.5 * s, DIM_RAISED), r.w);
        }
    }
    None
}

fn head(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, h: &Head, hover: bool) {
    let s = ui.s;
    let (cy1, cy2) = (r.y + 21.0 * s, r.y + 42.0 * s);
    let mut end = r.x + r.w - pill_width(ui, &h.state.0);
    pill(ui, out, end, cy1, &h.state.0, h.state.1);
    end -= 10.0 * s;
    if let Some(b) = &h.button {
        let hit = Hit::GitItem(b.code);
        let w = widgets::button_width(ui, &b.button, ButtonSize::Toolbar);
        if (hover || ui.hover == hit) && end - w > r.x + 80.0 * s {
            let br = widgets::button(ui, out, end - w, cy1, &b.button, ButtonSize::Toolbar, ui.hover == hit);
            ui.hits.push((br, hit));
            end = br.x - 10.0 * s;
        }
    }
    text_cut(ui, out, r.x, cy1, &h.title, (Font::UiBold, 14.0 * s, TEXT), end - r.x);
    let mut room = r.w;
    if let Some((from, code)) = &h.from {
        let size = 12.0 * s;
        let w = ui.width(from, Font::Ui, size).min(r.w * FROM_MOST);
        let at = Rect::new(r.x + r.w - w, cy2 - 9.0 * s, w, 18.0 * s);
        let hit = code.map(Hit::GitItem);
        let color = if hit.is_some_and(|hit| ui.hover == hit) { TEXT } else if hit.is_some() { TEXT_2 } else { DIM_RAISED };
        text_cut(ui, out, at.x, cy2, from, (Font::Ui, size, color), w + 1.0);
        ui.hits.extend(hit.map(|hit| (at, hit)));
        room -= w + 12.0 * s;
    }
    text_cut(ui, out, r.x, cy2, &h.sub, (Font::Ui, 12.0 * s, DIM_RAISED), room);
}

fn finding(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, row: &Row, selected: bool, hover: bool) -> Option<(Rect, u8)> {
    let s = ui.s;
    widgets::row_fill(ui, out, r, selected, hover, true);
    let dim = if selected || hover { DIM_SELECTED } else { DIM_RAISED };
    let x = r.x + PAD * s;
    let mut right = r.x + r.w - PAD * s;
    let (cy1, cy2) = (r.y + r.h / 2.0 - 10.0 * s, r.y + r.h / 2.0 + 10.0 * s);
    let severity = if row.settled { dim } else { tone(row.tone) };
    if row.marked {
        // In the place of the icon, so nothing moves.
        quad(out, Rect::new(x, cy1 - 8.0 * s, 16.0 * s, 16.0 * s), 8.0 * s, MINT);
        icon(out, Icon::Check, x + 2.5 * s, cy1 - 5.5 * s, 11.0 * s, SURFACE_1);
    } else {
        icon(out, row.icon, x, cy1 - 8.0 * s, 16.0 * s, severity);
    }
    let tx = x + 24.0 * s;
    // The button takes the right side of both lines.
    let mut button = None;
    if let Some(b) = row.button.as_ref().filter(|_| hover) {
        let w = widgets::button_width(ui, &b.button, ButtonSize::Toolbar);
        if right - w > tx + 80.0 * s {
            let over = matches!(ui.hover, Hit::GitRowAction(..));
            let br = widgets::button(ui, out, right - w, r.y + r.h / 2.0, &b.button, ButtonSize::Toolbar, over);
            button = Some((br, b.action));
            right = br.x - 10.0 * s;
        }
    }
    let mut end = right;
    for (word, t) in row.state.iter().rev() {
        let w = pill_width(ui, word);
        if end - w > tx + 60.0 * s {
            pill(ui, out, end - w, cy1, word, *t);
            end -= w + 6.0 * s;
        }
    }
    let title = if row.settled { dim } else { TEXT };
    text_cut(ui, out, tx, cy1, &row.title, (Font::UiMedium, 13.0 * s, title), end - 2.0 * s - tx);
    // The second line: how sure, then who, from the right; the place has
    // the room between, down to its file name, before they give way.
    let size = 12.0 * s;
    let mut at = tx + text_cut(ui, out, tx, cy2, &row.severity, (Font::UiMedium, size, severity), right - tx) + 10.0 * s;
    let file = row.place.rsplit('/').next().unwrap_or_default();
    let least = ui.width(file, Font::Mono, size).min(160.0 * s) + 12.0 * s;
    let mut end = right;
    let w = ui.width(&row.confidence, Font::Ui, size);
    if end - w - at > least {
        text(out, end - w, cy2, row.confidence.clone(), (Font::Ui, size, dim), None);
        end -= w + 12.0 * s;
    }
    let who = match row.agents.as_slice() {
        [one] => one.clone(),
        all => format!("{} reviewers", all.len()),
    };
    let faces = row.agents.iter().take(FACES);
    let name = ui.width(&who, Font::Ui, size).min(AGENT_W * s);
    let wide = (22.0 + FACE_STEP * faces.len().saturating_sub(1) as f32) * s;
    if !row.agents.is_empty() && end - name - wide - at > least {
        let ax = end - name - wide;
        for (k, agent) in faces.enumerate() {
            widgets::avatar(ui, out, ax + FACE_STEP * s * k as f32, cy2, agent);
        }
        text_cut(ui, out, ax + wide, cy2, &who, (Font::Ui, size, TEXT_2), name + 0.5);
        end = ax - 12.0 * s;
    }
    at = at.min(end);
    if end - at > 20.0 * s && !row.place.is_empty() {
        let shown = cut_place(ui, &row.place, size, end - at);
        text(out, at, cy2, shown, (Font::Mono, size, dim), Some(end - at));
    }
    button
}

/// "src/checkout.ts:41-45" in `max`: its folders are cut first, then the
/// name of the file, and the lines last.
fn cut_place(ui: &mut Ui, place: &str, size: f32, max: f32) -> String {
    let file = place.rsplit('/').next().unwrap_or_default();
    let shown = widgets::cut_middle(ui, place, Font::Mono, size, max);
    if shown.ends_with(file) {
        return shown;
    }
    let (name, lines) = file.split_at(file.rfind(':').unwrap_or(file.len()));
    let left = max - ui.width(lines, Font::Mono, size);
    widgets::cut_middle(ui, name, Font::Mono, size, left) + lines
}

/// Where the words of the page `v` are in `area`, at `s` pixels to a point.
fn top(area: Rect, v: &FindingView, s: f32) -> Rect {
    Rect { h: (v.room * s).min(area.h), ..area }
}

/// Where what is under them is.
pub fn below(area: Rect, v: &FindingView, s: f32) -> Rect {
    let top = top(area, v, s);
    let y = top.y + top.h + SPLIT_GAP * s;
    Rect::new(area.x, y, area.w, (area.y + area.h - y).max(0.0))
}

/// Draw the page `v` in `area`.
pub(super) fn draw(ui: &mut Ui, out: &mut Vec<Prim>, area: Rect, v: &FindingView) {
    let (s, hair) = (ui.s, ui.hair);
    // A page as a pull request's has the rows partly in view cut.
    pr::draw_pull(ui, out, top(area, v, s), &PullView { rows: v.words.clone(), ..PullView::default() });
    let Some(under) = &v.under else {
        return;
    };
    let below = below(area, v, s);
    let y = below.y;
    quad(out, Rect::new(area.x, y - (SPLIT_GAP * s / 2.0).round(), area.w, hair), 0.0, BORDER);
    match under {
        Under::Diff(d) => diff::draw(ui, out, below, d),
        Under::Reading if below.h > 24.0 * s => {
            let cy = y + 12.0 * s;
            icon(out, Icon::Clock, area.x, cy - 7.0 * s, 14.0 * s, DIM_RAISED);
            text_cut(ui, out, area.x + 22.0 * s, cy, "Reading the diff…", (Font::Ui, 12.5 * s, TEXT_2), area.w - 22.0 * s);
        }
        Under::Reading => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::FakeMeasure as Fake;

    fn row() -> Row {
        Row {
            title: "A second click submits the same order twice".into(),
            severity: "High".into(),
            place: "packages/checkout/src/components/checkout.ts:41-45".into(),
            state: vec![("Stale".into(), Tone::Amber), ("Assigned to Kim".into(), Tone::Purple), ("Check failed".into(), Tone::Danger)],
            agents: vec!["tester".into()],
            confidence: "reproduced".into(),
            button: Some(RowButton { button: ButtonView { label: "Show".into(), keys: Some("↩".into()), ..ButtonView::default() }, action: 7 }),
            ..Row::default()
        }
    }

    /// The texts of `out` with where they are, after a check that none lies
    /// over another or leaves `r`.
    fn texts(ui: &mut Ui, out: &[Prim], r: Rect) -> Vec<(f32, f32, f32, String)> {
        let mut spans: Vec<(f32, f32, f32, String)> = Vec::new();
        for p in out {
            if let Prim::Label(l) = p {
                let lw = ui.width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
                spans.push((l.y, l.x, l.x + lw, l.text.to_string()));
            }
        }
        for (i, a) in spans.iter().enumerate() {
            assert!(a.1 >= r.x && a.2 <= r.x + r.w + 0.5, "{a:?} out of {r:?}");
            assert!(spans[i + 1..].iter().all(|b| a.0 != b.0 || a.2 <= b.1 + 0.5 || b.2 <= a.1 + 0.5), "{r:?}: {a:?} under another of {spans:?}");
        }
        spans
    }

    fn ui(m: &mut Fake, hover: Hit) -> Ui<'_> {
        Ui { s: 2.0, hair: 2.0, hover, m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None }
    }

    /// The button of a review shows under the pointer only, also once that is
    /// on the button, and its title gives way to it.
    #[test]
    fn a_head_has_its_button_under_the_pointer() {
        let button = HeadButton { button: ButtonView { label: "Dismiss".into(), keys: Some("x".into()), ..ButtonView::default() }, code: 9 };
        let h = Head { title: "Checkout, before the release of the new prices".into(), sub: "feat against main".into(), state: ("open".into(), Tone::Mint), button: Some(button), from: None };
        for w in [260.0, 420.0, 900.0] {
            let r = Rect::new(10.0, 0.0, w * 2.0, HEAD_H * 2.0);
            for (row, over) in [(false, Hit::None), (true, Hit::None), (false, Hit::GitItem(9))] {
                let mut m = Fake;
                let (mut ui, mut out) = (ui(&mut m, over), Vec::new());
                head(&mut ui, &mut out, r, &h, row);
                let shows = row || over != Hit::None;
                assert_eq!(ui.hits.iter().filter(|(_, h)| *h == Hit::GitItem(9)).count(), shows as usize, "{w}");
                let texts = texts(&mut ui, &out, r);
                assert_eq!(texts.iter().any(|t| t.3 == "Dismiss"), shows, "{w}");
            }
        }
    }

    /// The terminal of a review has a side of the line under its title, also when
    /// both are long, and a click only while it is there.
    #[test]
    fn a_head_says_where_it_is_from() {
        let sub = "feat against main, with all that is in the work tree · 12 of 40 findings · 3 left";
        for (from, code) in [("in repo", Some(5)), ("in a tab that was given a very long name by the person", Some(5)), ("its terminal is closed", None)] {
            let h = Head { title: "Checkout".into(), sub: sub.into(), state: ("open".into(), Tone::Mint), button: None, from: Some((from.into(), code)) };
            for w in [260.0, 420.0, 900.0] {
                let r = Rect::new(10.0, 0.0, w * 2.0, HEAD_H * 2.0);
                let mut m = Fake;
                let (mut ui, mut out) = (ui(&mut m, Hit::None), Vec::new());
                head(&mut ui, &mut out, r, &h, false);
                let texts = texts(&mut ui, &out, r);
                let at = texts.iter().find(|t| from.starts_with(t.3.trim_end_matches('…'))).unwrap_or_else(|| panic!("{texts:?}"));
                let hit: Vec<Rect> = ui.hits.iter().filter(|(_, h)| *h == Hit::GitItem(5)).map(|(r, _)| *r).collect();
                assert_eq!(hit.len(), code.is_some() as usize);
                assert!(hit.iter().all(|h| h.x <= at.1 && at.2 <= h.x + h.w + 2.0), "{hit:?} {at:?}");
            }
        }
    }

    /// Whatever its width, nothing of a row lies over another part of it or
    /// leaves the row, and the file and its lines are the last to go.
    #[test]
    fn the_parts_of_a_row_keep_apart() {
        for w in [260.0, 340.0, 420.0, 540.0, 900.0] {
            for (hover, agents) in [(false, 1), (true, 1), (false, 2), (true, 5)] {
                let mut m = Fake;
                let (mut ui, mut out) = (ui(&mut m, Hit::None), Vec::new());
                let r = Rect::new(10.0, 0.0, w * 2.0, ROW_H * 2.0);
                let row = Row { agents: vec!["tester".into(); agents], marked: hover, settled: agents > 1, ..row() };
                let button = finding(&mut ui, &mut out, r, &row, false, hover);
                assert_eq!(button.is_some(), hover, "{w}");
                let texts = texts(&mut ui, &out, r);
                let end = if w > 400.0 { "checkout.ts:41-45" } else { ":41-45" };
                assert!(texts.iter().any(|t| t.3.ends_with(end)), "{w}: {texts:?}");
                if w > 800.0 && agents > 1 {
                    assert!(texts.iter().any(|t| t.3 == format!("{agents} reviewers")), "{texts:?}");
                }
            }
        }
    }
}
