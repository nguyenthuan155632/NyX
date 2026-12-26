//! The list: a card for each review of the repository, the newest first,
//! with its findings in the order they came, so that one more never moves
//! those before it. Only the rows near the view are made.

use nyx_review::{Confidence, Origin, Severity, State};

use super::super::{screen, tops};
use super::*;
use crate::ui::git::finding::{self, Head, Line};
use crate::ui::git::{Block, BlockView, Body, ButtonKind, ButtonView, CardPart, Hint, Icon, RowButton, RowView, RowWindow, Span, Tone};

/// Between two cards, and under the last row of one.
const CARD_GAP: f32 = 10.0;
const END_H: f32 = 10.0;

/// A row of the list: of which review, and of which of its findings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Gap,
    Head(usize),
    Finding(usize, usize),
    /// Of a review with no finding.
    None(usize),
    End,
}

fn items(reviews: &[Arc<Review>]) -> Vec<Item> {
    let mut v = Vec::new();
    for (r, review) in reviews.iter().enumerate() {
        if r > 0 {
            v.push(Item::Gap);
        }
        v.push(Item::Head(r));
        if review.items.is_empty() {
            v.push(Item::None(r));
        }
        v.extend((0..review.items.len()).map(|i| Item::Finding(r, i)));
        v.push(Item::End);
    }
    v
}

fn height(item: Item) -> f32 {
    match item {
        Item::Gap => CARD_GAP,
        Item::Head(_) => finding::HEAD_H,
        Item::Finding(..) => finding::ROW_H,
        Item::None(_) => finding::NONE_H,
        Item::End => END_H,
    }
}

/// The finding of row `row`.
pub(super) fn finding(reviews: &[Arc<Review>], row: usize) -> Option<(&Arc<Review>, usize)> {
    match items(reviews).get(row)? {
        Item::Finding(r, i) => Some((&reviews[*r], *i)),
        _ => None,
    }
}

/// The first finding of the newest review that has one.
pub(super) fn first(reviews: &[Arc<Review>]) -> Option<usize> {
    items(reviews).iter().position(|i| matches!(i, Item::Finding(..)))
}

/// The id of row `row`: a finding's, or its review's for the title.
pub(super) fn id(reviews: &[Arc<Review>], row: usize) -> Option<String> {
    match items(reviews).get(row)? {
        Item::Finding(r, i) => Some(id_of(&reviews[*r], &reviews[*r].items[*i])),
        Item::Head(r) => Some(reviews[*r].id.to_string()),
        _ => None,
    }
}

pub(super) fn row(reviews: &[Arc<Review>], id: &str) -> Option<usize> {
    let (review, finding) = id.split_once('/').map_or((id, None), |(r, f)| (r, Some(f)));
    let r = reviews.iter().position(|r| r.id.to_string() == review)?;
    let want = match finding {
        Some(f) => Item::Finding(r, reviews[r].items.iter().position(|i| i.finding.id == f)?),
        None => Item::Head(r),
    };
    items(reviews).iter().position(|i| *i == want)
}

/// The reviews with a row in a view of `room` points from `top`.
pub(super) fn in_view(reviews: &[Arc<Review>], top: f32, room: f32) -> Vec<&Arc<Review>> {
    let all = items(reviews);
    let heights: Vec<f32> = all.iter().map(|&i| height(i)).collect();
    let mut seen: Vec<usize> = Vec::new();
    for ((item, y), h) in all.iter().zip(tops(&heights)).zip(&heights) {
        if let Item::Head(r) | Item::Finding(r, _) = item
            && y + h > top
            && y < top + room
            && seen.last() != Some(r)
        {
            seen.push(*r);
        }
    }
    seen.into_iter().map(|r| &reviews[r]).collect()
}

/// How bad it is, as an icon, a tone and a word.
pub(super) fn severity(s: Severity) -> (Icon, Tone, &'static str) {
    match s {
        Severity::Critical => (Icon::Warning, Tone::Danger, "Critical"),
        Severity::High => (Icon::Warning, Tone::Orange, "High"),
        Severity::Medium => (Icon::Warning, Tone::Amber, "Medium"),
        Severity::Low => (Icon::Comment, Tone::Blue, "Low"),
    }
}

pub(super) fn confidence(c: Confidence) -> &'static str {
    match c {
        Confidence::Reproduced => "reproduced",
        Confidence::Likely => "likely",
        Confidence::Possible => "possible",
    }
}

/// The pill of a place that is not where it was, or was never there.
pub(super) fn state(place: Option<&Resolution>) -> Option<(String, Tone)> {
    match place? {
        Resolution::Resolved(_) => None,
        Resolution::Stale => Some(("Stale".into(), Tone::Amber)),
        Resolution::Unavailable(_) => Some(("Unavailable".into(), Tone::Dim)),
    }
}

/// "feat against main · 3 findings · tester".
fn sub(review: &Review) -> String {
    let n = review.items.len();
    let mut s = format!("{} · {n} finding{}", review.comparison.label(&review.snapshot), if n == 1 { "" } else { "s" });
    if let Some(agent) = review.publishers.first().and_then(|p| p.agent.as_deref()) {
        s.push_str(&format!(" · {agent}"));
    }
    if review.origin == Origin::Import {
        s.push_str(" · imported");
    }
    s
}

impl Findings {
    fn row_view(&self, item: Item, reviews: &[Arc<Review>]) -> RowView {
        let space = |height: f32, card: Option<CardPart>| RowView::Block(BlockView { height, card, kind: Block::Space });
        let (line, part) = match item {
            Item::Gap => return space(CARD_GAP, None),
            Item::End => return space(END_H, Some(CardPart::Bottom)),
            Item::Head(r) => {
                let review = &reviews[r];
                let state = match review.state {
                    State::Open => ("open".to_string(), Tone::Mint),
                    State::Finished => ("finished".to_string(), Tone::Dim),
                };
                (Line::Head(Head { title: review.title.clone(), state, sub: sub(review) }), CardPart::Top)
            }
            Item::None(r) => {
                let t = if reviews[r].state == State::Open { "No finding yet: each shows here as it comes." } else { "Nothing was found." };
                (Line::None(t.into()), CardPart::Middle)
            }
            Item::Finding(r, i) => {
                let (review, item) = (&reviews[r], &reviews[r].items[i]);
                let f = &item.finding;
                let (icon, tone, word) = severity(f.severity);
                let show = ButtonView { label: "Show".into(), kind: ButtonKind::Default, icon: None, keys: Some("↩".into()), disabled: false };
                let row = finding::Row {
                    icon,
                    tone,
                    title: f.title.clone(),
                    severity: word.into(),
                    place: item.primary().map(|(l, _)| l.label()).unwrap_or_default(),
                    state: state(self.primary(review, i)),
                    agent: review.agent(item).unwrap_or_default().into(),
                    confidence: confidence(f.confidence).into(),
                    button: Some(RowButton { button: show, action: ACT_SHOW }),
                };
                (Line::Row(row), CardPart::Middle)
            }
        };
        RowView::InCard { row: Box::new(RowView::Finding(line)), part }
    }

    pub(super) fn list_view(&self, ctx: &Ctx) -> ScreenView {
        let repo = ctx.repo;
        let body = if repo.dir.is_none() {
            screen::loading("Reading the reviews…", Icon::Search)
        } else if repo.root.is_none() {
            screen::not_a_repo(&repo.shown_dir())
        } else if ctx.reviews.is_empty() {
            empty()
        } else {
            let footer = vec![Hint::new(&["j", "k"], "move"), Hint::new(&["↩"], "show"), Hint::new(&["?"], "shortcuts"), Hint::new(&["Esc"], "terminal")];
            return ScreenView { body: Body::Window(self.window(ctx)), footer, ..ScreenView::default() };
        };
        ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() }
    }

    /// The rows near the view, with every row's height.
    fn window(&self, ctx: &Ctx) -> RowWindow {
        let all = items(ctx.reviews);
        let heights: Vec<f32> = all.iter().map(|&i| height(i)).collect();
        let stops = all.iter().map(|i| matches!(i, Item::Finding(..))).collect();
        let tops = tops(&heights);
        // A view's worth either side, so a step or a page has its rows.
        let (lo, hi) = (ctx.top - ctx.room, ctx.top + 2.0 * ctx.room);
        let first = tops.partition_point(|&t| t < lo).saturating_sub(1);
        let end = tops.partition_point(|&t| t <= hi).max(first).min(all.len());
        let rows = all[first..end].iter().map(|&i| self.row_view(i, ctx.reviews)).collect();
        RowWindow { heights, stops, first, rows }
    }
}

/// No review yet: how one comes here.
fn empty() -> Body {
    let text = vec![
        Span::plain("An agent in a terminal of this repository starts one with "),
        Span::mono("nyx review start"),
        Span::plain(". What it finds shows here at once, each finding with the lines it is about."),
    ];
    let mut body = screen::empty(Icon::Search, Tone::Text2, "No reviews yet", text, Vec::new());
    if let Body::Notice(n) = &mut body {
        n.note = vec![Span::mono("nyx review help"), Span::plain(" says how, with an example.")];
    }
    body
}
