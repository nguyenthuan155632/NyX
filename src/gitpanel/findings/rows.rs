//! The list: a card for each review of the repository, the newest first,
//! with its findings in the order they came, so that one more never moves
//! those before it. Findings that are probably the same (`nyx_review::alike`)
//! are one row, where the first of them is. A filter leaves some of them out,
//! and the reviews with none left. Which rows there are is worked out once for
//! what they come from, and only the rows near the view are made.

use std::collections::HashSet;
use std::rc::Rc;

use nyx_review::filter::{self, Filter};
use nyx_review::{Groups, Severity, State, Status};

use super::super::{screen, tops};
use super::page::button;
use super::*;
use crate::ui::git::finding::{self, Head, HeadButton, Line};
use crate::ui::git::{Block, BlockView, Body, ButtonKind, CardPart, Hint, Icon, RowButton, RowView, RowWindow, Tone};

/// Between two cards, and under the last row of one.
const CARD_GAP: f32 = 10.0;
const END_H: f32 = 10.0;

/// A row of the list: of which review, and of which of its findings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Gap,
    /// A review, and how many of its findings show.
    Head(usize, usize),
    /// By the first of those that are together in it.
    Finding(usize, usize),
    /// Of a review with no finding.
    None(usize),
    End,
}

fn height(row: Row) -> f32 {
    match row {
        Row::Gap => CARD_GAP,
        Row::Head(..) => finding::HEAD_H,
        Row::Finding(..) => finding::ROW_H,
        Row::None(_) => finding::NONE_H,
        Row::End => END_H,
    }
}

/// The rows, and what they were worked out from.
pub(super) struct Kept {
    filter: String,
    of: Vec<Arc<Review>>,
    /// Which findings of each are together. Only worked out again for one
    /// that changed.
    groups: Vec<Rc<Groups>>,
    answers: u64,
    rows: Rc<[Row]>,
}

/// The finding the person selected. One that a filter leaves out for now is
/// selected again as soon as it shows.
#[derive(Default)]
pub(super) struct Chosen {
    id: Option<String>,
    /// The row that is selected in its place meanwhile.
    instead: Option<usize>,
}

/// A number for a review that stays the same while others come and go.
pub(super) fn code(id: &ReviewId) -> u32 {
    let digest = nyx_edit::reviewed::digest([id.to_string()]);
    (digest ^ (digest >> 32)) as u32
}

/// The code of a click on its terminal.
pub(super) fn terminal_code(id: &ReviewId) -> u32 {
    !code(id)
}

/// Where a review comes from, for the title of its card.
fn from(id: &ReviewId, ctx: &Ctx) -> Option<(String, Option<u32>)> {
    let terminal = ctx.terminals.iter().find(|t| t.review == *id)?;
    Some(match &terminal.tab {
        Some(tab) => (format!("in {tab}"), Some(terminal_code(id))),
        None => ("its terminal is closed".into(), None),
    })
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

/// The pill of a place that is not where it was, or was never there.
pub(super) fn state(place: Option<&Resolution>) -> Option<(String, Tone)> {
    match place? {
        Resolution::Resolved(_) => None,
        Resolution::Stale => Some(("Stale".into(), Tone::Amber)),
        Resolution::Unavailable(_) => Some(("Unavailable".into(), Tone::Dim)),
    }
}

/// How far a finding is from settled: of several the first one counts.
fn progress(s: Status) -> usize {
    [Status::Open, Status::Acknowledged, Status::Assigned, Status::Resolved, Status::Dismissed].iter().position(|&o| o == s).unwrap_or(0)
}

/// The pills of what was made of `items`, which are one row; none for what
/// nobody said anything of.
fn made(items: &[&Item]) -> Vec<(String, Tone)> {
    let mut pills = Vec::new();
    if let Some(item) = items.iter().min_by_key(|i| progress(i.status()))
        && item.status() != Status::Open
    {
        let (_, tone, word) = status::status(item.status());
        pills.push((item.standing.to.clone().unwrap_or_else(|| word.into()), tone));
    }
    let passed = |i: &&Item| i.verification.as_ref().map(|v| v.passed);
    if items.iter().any(|i| passed(i) == Some(false)) {
        pills.push(("Check failed".into(), Tone::Danger));
    } else if items.iter().all(|i| passed(i) == Some(true)) {
        pills.push(("Verified".into(), Tone::Mint));
    }
    pills
}

/// "feat against main · 3 of 12 findings · 9 left · tester": those left are
/// what the chip in the title bar counts.
fn sub(review: &Review, shown: usize) -> String {
    let n = review.items.len();
    let of = if shown < n { format!("{shown} of ") } else { String::new() };
    let mut s = format!("{} · {of}{}", review.comparison.label(&review.snapshot), status::findings(n));
    let left = review.left();
    if left < n {
        s.push_str(&format!(" · {left} left"));
    }
    match review.reviewers.as_slice() {
        [one] => s.extend(one.name.iter().map(|name| format!(" · {name}"))),
        all => s.push_str(&format!(" · {} reviewers", all.len())),
    }
    s.extend(review.origin.label().map(|of| format!(" · {of}")));
    s
}

/// "src/checkout.ts:41-45", and how many more places there are.
fn place(item: &Item) -> String {
    let label = item.primary().map(|(l, _)| l.label()).unwrap_or_default();
    match item.finding.locations.len() {
        0 | 1 => label,
        n => format!("{label} +{}", n - 1),
    }
}

impl Findings {
    fn rows(&self, ctx: &Ctx) -> Rc<[Row]> {
        let mut kept = self.rows.borrow_mut();
        let same = |k: &&Kept| {
            let of = k.of.len() == ctx.reviews.len() && k.of.iter().zip(ctx.reviews).all(|(a, b)| Arc::ptr_eq(a, b));
            of && k.filter == ctx.filter && k.answers == self.answers
        };
        if let Some(k) = kept.as_ref().filter(same) {
            return Rc::clone(&k.rows);
        }
        #[cfg(test)]
        tests::worked(|w| w.lists += 1);
        let known = |review: &Arc<Review>| kept.as_ref().and_then(|k| Some(Rc::clone(&k.groups[k.of.iter().position(|r| Arc::ptr_eq(r, review))?])));
        let groups: Vec<Rc<Groups>> = ctx.reviews.iter().map(|r| known(r).unwrap_or_else(|| Rc::new(Groups::new(r)))).collect();
        let filter = Filter::parse(ctx.filter);
        let mut rows = Vec::new();
        for (r, (review, groups)) in ctx.reviews.iter().zip(&groups).enumerate() {
            // A row shows when any of its findings is asked for.
            let taken = |g: &&[usize]| if filter.is_empty() { g.len() } else { g.iter().filter(|&&i| filter.takes(review, &review.items[i], self.primary(review, i))).count() };
            let shown: Vec<(usize, usize)> = groups.iter().map(|g| (g[0], taken(&g))).filter(|(_, n)| *n > 0).collect();
            if shown.is_empty() && !filter.is_empty() {
                continue;
            }
            if !rows.is_empty() {
                rows.push(Row::Gap);
            }
            rows.push(Row::Head(r, shown.iter().map(|(_, n)| n).sum()));
            if shown.is_empty() {
                rows.push(Row::None(r));
            }
            rows.extend(shown.into_iter().map(|(first, _)| Row::Finding(r, first)));
            rows.push(Row::End);
        }
        let rows: Rc<[Row]> = rows.into();
        *kept = Some(Kept { filter: ctx.filter.into(), of: ctx.reviews.to_vec(), groups, answers: self.answers, rows: Rc::clone(&rows) });
        rows
    }

    /// The findings that finding `i` of `review` is together with, itself
    /// among them, in the order they came.
    pub(super) fn together(&self, review: &Arc<Review>, i: usize, ctx: &Ctx) -> Vec<usize> {
        self.rows(ctx);
        let kept = self.rows.borrow();
        let groups = kept.as_ref().and_then(|k| k.groups.get(k.of.iter().position(|r| Arc::ptr_eq(r, review))?));
        groups.map_or_else(|| vec![i], |g| g.of(i).to_vec())
    }

    /// Which of the findings that are together with finding `i` speaks for
    /// them: the worst one, of those the surest, among those asked for.
    fn lead(&self, review: &Arc<Review>, i: usize, ctx: &Ctx) -> usize {
        let all = self.together(review, i, ctx);
        if all.len() < 2 {
            return i;
        }
        let filter = Filter::parse(ctx.filter);
        let taken = |i: &&usize| filter.is_empty() || filter.takes(review, &review.items[**i], self.primary(review, **i));
        let weight = |i: &&usize| (review.items[**i].finding.severity, review.items[**i].finding.confidence);
        all.iter().filter(taken).min_by_key(weight).copied().unwrap_or(i)
    }

    /// The finding of row `row`, the one that speaks for it.
    pub(super) fn finding<'a>(&self, row: usize, ctx: &Ctx<'a>) -> Option<(&'a Arc<Review>, usize)> {
        let Row::Finding(r, i) = *self.rows(ctx).get(row)? else { return None };
        let review = &ctx.reviews[r];
        Some((review, self.lead(review, i, ctx)))
    }

    /// The review row `row` is of.
    pub(super) fn review_of<'a>(&self, row: usize, ctx: &Ctx<'a>) -> Option<&'a Arc<Review>> {
        match self.rows(ctx).get(row)? {
            Row::Finding(r, _) | Row::Head(r, _) | Row::None(r) => ctx.reviews.get(*r),
            Row::Gap | Row::End => None,
        }
    }

    /// The first finding of the newest review that has one.
    pub(super) fn first(&self, ctx: &Ctx) -> Option<usize> {
        self.rows(ctx).iter().position(|r| matches!(r, Row::Finding(..)))
    }

    /// The id of row `row`: a finding's, or its review's for the title. Of
    /// those together in it, the one the person read last, so that the row
    /// follows it when they are taken apart.
    pub(super) fn id(&self, row: usize, ctx: &Ctx) -> Option<String> {
        if let Some(id) = &self.chosen.id
            && self.row(id, ctx) == Some(row)
        {
            return Some(id.clone());
        }
        match self.rows(ctx).get(row)? {
            Row::Finding(r, i) => Some(id_of(&ctx.reviews[*r], &ctx.reviews[*r].items[*i])),
            Row::Head(r, _) => Some(ctx.reviews[*r].id.to_string()),
            _ => None,
        }
    }

    pub(super) fn row(&self, id: &str, ctx: &Ctx) -> Option<usize> {
        if let Some((review, i)) = find(id, ctx) {
            let r = ctx.reviews.iter().position(|r| Arc::ptr_eq(r, review))?;
            let first = *self.together(review, i, ctx).first()?;
            return self.rows(ctx).iter().position(|row| *row == Row::Finding(r, first));
        }
        let r = ctx.reviews.iter().position(|r| r.id.to_string() == id)?;
        self.rows(ctx).iter().position(|row| matches!(row, Row::Head(h, _) if *h == r))
    }

    /// The rows with a finding of `ids` in them, from the top.
    pub(super) fn rows_with(&self, ids: &HashSet<String>, ctx: &Ctx) -> Vec<usize> {
        if ids.is_empty() {
            return Vec::new();
        }
        let rows = self.rows(ctx);
        let has = |(k, row): (usize, &Row)| {
            let Row::Finding(r, i) = *row else { return None };
            let review = &ctx.reviews[r];
            self.together(review, i, ctx).into_iter().any(|m| ids.contains(&id_of(review, &review.items[m]))).then_some(k)
        };
        rows.iter().enumerate().filter_map(has).collect()
    }

    /// The finding `by` after row `row`, or the first one.
    pub(super) fn finding_after<'a>(&self, row: Option<usize>, by: isize, ctx: &Ctx<'a>) -> Option<(usize, &'a Arc<Review>, usize)> {
        let rows = self.rows(ctx);
        let mut found = rows.iter().enumerate().filter(|(_, r)| matches!(r, Row::Finding(..))).map(|(k, _)| k);
        let to = match row {
            None => found.next(),
            Some(at) if by > 0 => found.find(|&k| k > at),
            Some(at) => found.take_while(|&k| k < at).last(),
        }?;
        self.finding(to, ctx).map(|(review, i)| (to, review, i))
    }

    /// The finding `by` after the one of page `id`, which the filter may
    /// leave out by now.
    pub(super) fn finding_after_id<'a>(&self, id: &str, by: isize, ctx: &Ctx<'a>) -> Option<(usize, &'a Arc<Review>, usize)> {
        if let Some(row) = self.row(id, ctx) {
            return self.finding_after(Some(row), by, ctx);
        }
        let (review, i) = find(id, ctx)?;
        let r = ctx.reviews.iter().position(|r| Arc::ptr_eq(r, review))?;
        let i = *self.together(review, i, ctx).first()?;
        let rows = self.rows(ctx);
        let after = |row: &Row| matches!(row, Row::Finding(a, b) if (*a, *b) > (r, i));
        let before = |row: &Row| matches!(row, Row::Finding(a, b) if (*a, *b) < (r, i));
        let to = if by > 0 { rows.iter().position(after) } else { rows.iter().rposition(before) }?;
        self.finding(to, ctx).map(|(review, i)| (to, review, i))
    }

    /// "3 of 12": which of the rows finding `id` is in.
    pub(super) fn count(&self, id: &str, ctx: &Ctx) -> Option<String> {
        let at = self.row(id, ctx)?;
        let rows = self.rows(ctx);
        let findings = |rows: &[Row]| rows.iter().filter(|r| matches!(r, Row::Finding(..))).count();
        Some(format!("{} of {}", findings(&rows[..=at]), findings(&rows)))
    }

    /// The person reads finding `id`.
    pub(super) fn follow(&mut self, id: &str) {
        self.chosen = Chosen { id: Some(id.into()), instead: None };
    }

    /// Row `row` is selected now, by the person or in the place of theirs.
    pub(super) fn choose(&mut self, row: Option<usize>, ctx: &Ctx) {
        if row.is_none() || (row == self.chosen.instead && self.chosen.instead.is_some()) {
            return;
        }
        if let Some(id) = row.and_then(|row| self.id(row, ctx)) {
            self.chosen = Chosen { id: Some(id), instead: None };
        }
    }

    /// The rows are others by the filter: the one of the finding selected, or
    /// the first while that is not among them.
    pub(super) fn chosen_row(&mut self, ctx: &Ctx) -> Option<usize> {
        let row = self.chosen.id.as_ref().and_then(|id| self.row(id, ctx));
        self.chosen.instead = if row.is_none() { self.first(ctx) } else { None };
        row.or(self.chosen.instead)
    }

    /// The reviews with a row in view, or all of them when the filter asks
    /// where their findings are.
    pub(super) fn in_view<'a>(&self, ctx: &Ctx<'a>) -> Vec<&'a Arc<Review>> {
        if Filter::parse(ctx.filter).asks_where() {
            return ctx.reviews.iter().collect();
        }
        let rows = self.rows(ctx);
        let heights: Vec<f32> = rows.iter().map(|&r| height(r)).collect();
        let mut seen: Vec<usize> = Vec::new();
        for ((row, y), h) in rows.iter().zip(tops(&heights)).zip(&heights) {
            if let Row::Head(r, _) | Row::Finding(r, _) = row
                && y + h > ctx.top
                && y < ctx.top + ctx.room
                && seen.last() != Some(r)
            {
                seen.push(*r);
            }
        }
        seen.into_iter().map(|r| &ctx.reviews[r]).collect()
    }

    fn row_view(&self, row: Row, marked: bool, ctx: &Ctx) -> RowView {
        #[cfg(test)]
        tests::worked(|w| w.rows += 1);
        let reviews = ctx.reviews;
        let space = |height: f32, card: Option<CardPart>| RowView::Block(BlockView { height, card, kind: Block::Space });
        let (line, part) = match row {
            Row::Gap => return space(CARD_GAP, None),
            Row::End => return space(END_H, Some(CardPart::Bottom)),
            Row::Head(r, shown) => {
                let review = &reviews[r];
                let state = match review.state {
                    State::Open => ("open".to_string(), Tone::Mint),
                    State::Finished => ("finished".to_string(), Tone::Dim),
                };
                let button = HeadButton { button: button("Remove review", ButtonKind::Ghost, ""), code: code(&review.id) };
                (Line::Head(Head { title: review.title.clone(), state, sub: sub(review, shown), button: Some(button), from: from(&review.id, ctx) }), CardPart::Top)
            }
            Row::None(r) => {
                let t = if reviews[r].state == State::Open { "No finding yet: each shows here as it comes." } else { "Nothing was found." };
                (Line::None(t.into()), CardPart::Middle)
            }
            Row::Finding(r, i) => {
                let review = &reviews[r];
                let all: Vec<&Item> = self.together(review, i, ctx).into_iter().map(|m| review.items[m].as_ref()).collect();
                let i = self.lead(review, i, ctx);
                let item = &review.items[i];
                let f = &item.finding;
                let (icon, tone, word) = severity(f.severity);
                let agents: Vec<String> = all.iter().filter_map(|i| review.agent(i)).map(String::from).collect();
                let row = finding::Row {
                    icon,
                    tone,
                    title: f.title.clone(),
                    severity: word.into(),
                    place: place(item),
                    state: state(self.primary(review, i)).into_iter().chain(made(&all)).collect(),
                    settled: all.iter().all(|i| i.is_settled()),
                    marked,
                    agents,
                    confidence: f.confidence.name().into(),
                    button: Some(RowButton { button: button("Show", ButtonKind::Default, "↩"), action: ACT_SHOW }),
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
            let hint = |keys: &[&str], word: &str| Hint::new(keys, word);
            let footer = if self.has_menu() {
                Findings::menu_hints()
            } else {
                vec![hint(&["j", "k"], "move"), hint(&["↩"], "show"), hint(&["Space"], "select"), hint(&["s"], "status"), hint(&["c"], "copy request"), hint(&["/"], "filter"), hint(&["?"], "shortcuts")]
            };
            let none = self.rows(ctx).is_empty();
            let body = if none { self.none_left(ctx) } else { Body::Window(self.window(ctx)) };
            let popover = self.menu_view(&Page::List, ctx.selected, ctx);
            return ScreenView { body, filter: Some(format!("Filter: {}", filter::KEYS)), bar: self.marks_bar(ctx), popover, footer, ..ScreenView::default() };
        };
        ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() }
    }

    /// The rows near the view, with every row's height.
    fn window(&self, ctx: &Ctx) -> RowWindow {
        let all = self.rows(ctx);
        let heights: Vec<f32> = all.iter().map(|&r| height(r)).collect();
        let stops = all.iter().map(|r| matches!(r, Row::Finding(..))).collect();
        let tops = tops(&heights);
        // A view's worth either side, so a step or a page has its rows.
        let (lo, hi) = (ctx.top - ctx.room, ctx.top + 2.0 * ctx.room);
        let first = tops.partition_point(|&t| t < lo).saturating_sub(1);
        let end = tops.partition_point(|&t| t <= hi).max(first).min(all.len());
        let marked = self.marked(ctx);
        let rows = (first..end).map(|k| self.row_view(all[k], marked.binary_search(&k).is_ok(), ctx)).collect();
        RowWindow { heights, stops, first, rows }
    }

    /// The filter leaves nothing.
    fn none_left(&self, ctx: &Ctx) -> Body {
        let n: usize = ctx.reviews.iter().map(|r| r.items.len()).sum();
        let text = vec![Span::plain(&format!("None of the {n} findings has all of ")), Span::mono(ctx.filter.trim()), Span::plain(".")];
        screen::empty(Icon::Search, Tone::Text2, "No finding like that", text, Vec::new())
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
