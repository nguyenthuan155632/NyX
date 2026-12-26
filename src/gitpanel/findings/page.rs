//! The page of one finding: its words over the diff, scrolled to the lines
//! of the place shown, which are marked. Where those lines are not what they
//! were, or are in a file and not in the diff, there is no diff, as any lines
//! of it would be the wrong ones: the page says so and has them as they were
//! when they were found.
//!
//! Where several reviewers found the same, all of them are on it: the one
//! whose words and lines show, and under those what each of the others says.

use std::rc::Rc;

use nyx_review::{Binding, By, Side};

use super::super::markdown::{self, ParaKind};
use super::super::{BANNER_H, FILTER_H, GAP, screen};
use super::rows::{severity, state};
use super::*;
use crate::ui::git::diff::{self, Kind, LINE_H};
use crate::ui::git::finding::{FindingView, SPLIT_GAP, Under};
use crate::ui::git::pr::{PullKind, PullRow};
use crate::ui::git::{ActionView, BannerView, Body, ButtonKind, ButtonView, ChipStyle, ChipView, Hint, Icon, Span, Tone};

/// The body's text: 13 points on lines of 20, as everywhere in the panel.
const TEXT: f32 = 13.0;
const LINE: f32 = 20.0;
const CODE_LINE: f32 = 18.0;
/// Left of the text of a line of code, and right of it (`PullKind::Code`).
const CODE_ROOM: f32 = 42.0 + 8.0;
/// The same in a box without numbers.
const PLAIN_ROOM: f32 = 12.0 + 8.0;
/// The most of a page the words take while there is a diff under them.
const WORDS: f32 = 0.45;
/// The most places that show at once: those around the one shown.
const PLACES: usize = 4;

/// The words of the page shown last, and all that they come from: they are
/// read as markdown and wrapped again only when one of these is another, not
/// for each key or turn of the wheel.
pub(super) struct Laid {
    review: Arc<Review>,
    item: usize,
    shown: Option<usize>,
    /// What was read (`Findings::answers`), and what the editors said.
    answers: u64,
    in_editor: Vec<InEditor>,
    size: (f32, f32),
    words: Rc<Rows>,
}

/// A page laid out: its words, and how the words and the diff share it.
pub(super) struct Split {
    all: Rc<Rows>,
    /// The height of all the words.
    total: f32,
    /// What there is for them over the diff, and what is left for that.
    words: f32,
    pub(super) diff: f32,
    /// The whole page.
    room: f32,
    /// The diff is to show: the lines are in it, or it is being read.
    there: bool,
}

impl Split {
    /// There is more of the words than shows over the diff.
    fn cut(&self) -> bool {
        self.there && self.total > self.words + 0.5
    }
}

/// Rows, each under the last.
#[derive(Default)]
struct Rows {
    rows: Vec<(f32, PullRow)>,
    y: f32,
}

impl Rows {
    fn push(&mut self, height: f32, indent: f32, kind: PullKind) {
        self.row(PullRow { height, indent, kind, ..PullRow::default() });
    }

    fn row(&mut self, row: PullRow) {
        let y = self.y;
        self.y += row.height;
        self.rows.push((y, row));
    }

    fn space(&mut self, height: f32) {
        self.push(height, 0.0, PullKind::Space);
    }

    /// What an agent wrote: paragraphs, lists and code as markdown has them,
    /// but with every line of it on a line, as in a log.
    fn text(&mut self, text: &str, width: f32, mono: f32) {
        let (mut block, mut fenced) = (String::new(), false);
        for line in text.lines().map(str::trim_end) {
            fenced ^= line.trim_start().starts_with("```");
            if line.is_empty() && !fenced {
                self.block(&std::mem::take(&mut block), width, mono);
            } else {
                // Two spaces: the line ends here.
                block.push_str(line);
                block.push_str(if fenced { "\n" } else { "  \n" });
            }
        }
        self.block(&block, width, mono);
    }

    /// One of its paragraphs, lists or pieces of code.
    fn block(&mut self, text: &str, width: f32, mono: f32) {
        let paras = markdown::reduce(text);
        if paras.is_empty() {
            return;
        }
        let mut code: Vec<(String, String)> = Vec::new();
        for (k, p) in paras.iter().enumerate() {
            let next = paras.get(k + 1).map(|n| n.kind);
            if p.kind == ParaKind::Code {
                let line: String = p.spans.iter().map(|s| s.text.as_str()).collect();
                code.push((String::new(), line.trim_end().to_string()));
                if next != Some(ParaKind::Code) {
                    self.code(std::mem::take(&mut code), width, mono);
                }
                continue;
            }
            let indent = if let ParaKind::Item(depth) = p.kind { 14.0 * depth.saturating_sub(1) as f32 } else { 0.0 };
            let spans: Vec<Span> = match p.kind {
                ParaKind::Quote => p.spans.iter().map(|s| s.clone().tone(Tone::Dim)).collect(),
                _ => p.spans.clone(),
            };
            for spans in markdown::wrap(&spans, TEXT, (width - indent).max(40.0), mono) {
                self.push(LINE, indent, PullKind::Text { spans, size: TEXT, bold: p.kind == ParaKind::Heading });
            }
        }
        self.space(6.0);
    }

    /// Lines of code with their numbers, if they have any, in a box; long
    /// ones go on under themselves.
    fn code(&mut self, lines: Vec<(String, String)>, width: f32, mono: f32) {
        let numbered = lines.iter().any(|(number, _)| !number.is_empty());
        let room = width - if numbered { CODE_ROOM } else { PLAIN_ROOM };
        let cols = ((room / (mono.max(0.1) * 12.0)) as usize).max(8);
        let mut out: Vec<(String, String)> = Vec::new();
        for (number, line) in lines {
            for (k, (range, col)) in diff::wrap(&line, cols).into_iter().enumerate() {
                out.push((if k == 0 { number.clone() } else { String::new() }, diff::piece(&line, range, col, &[]).0));
            }
        }
        let n = out.len();
        for (k, (number, text)) in out.into_iter().enumerate() {
            self.push(CODE_LINE, 0.0, PullKind::Code { number, numbered, text, kind: Kind::Context, lit: false, first: k == 0, last: k + 1 == n });
        }
    }

    fn part(&mut self, title: &str, text: Option<&str>, width: f32, mono: f32) {
        let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
            return;
        };
        self.push(26.0, 0.0, PullKind::Heading { title: title.into(), note: String::new() });
        self.text(text, width, mono);
    }

    /// What the reviewer of `item` says of it, but for its title.
    fn says(&mut self, item: &Item, width: f32, mono: f32) {
        let f = &item.finding;
        self.text(&f.impact, width, mono);
        self.part("Evidence", Some(&f.evidence), width, mono);
        let steps = f.reproduce.iter().enumerate().map(|(k, s)| format!("{}. {}", k + 1, s.replace('\n', " "))).collect::<Vec<_>>().join("\n");
        self.part("To reproduce", Some(&steps), width, mono);
        self.part("Expected", f.expected.as_deref(), width, mono);
        self.part("Actual", f.actual.as_deref(), width, mono);
        self.part("Suggestion", f.suggestion.as_deref(), width, mono);
    }

    fn note(&mut self, icon: Icon, tone: Tone, text: &str, buttons: impl IntoIterator<Item = ActionView>) {
        self.push(26.0, 0.0, PullKind::Note { icon, tone, text: text.into(), buttons: buttons.into_iter().collect() });
    }
}

pub(super) fn button(label: &str, kind: ButtonKind, keys: &str) -> ButtonView {
    ButtonView { label: label.into(), kind, icon: None, keys: Some(keys).filter(|k| !k.is_empty()).map(String::from), disabled: false }
}

/// Who found `item`, how bad they say it is and how sure they are of it.
fn reviewer(review: &Review, item: &Item) -> PullKind {
    let f = &item.finding;
    let (icon, tone, word) = severity(f.severity);
    let chip = ChipView { text: word.into(), tone, icon: Some(icon), style: ChipStyle::Pill, ..ChipView::default() };
    let agent = review.agent(item).unwrap_or("Agent");
    let text = vec![Span::plain(&format!("{agent} · {} · {}", f.category.name(), f.confidence.name())).tone(Tone::Text2)];
    PullKind::State { chip, avatar: agent.into(), text }
}

/// Location `k` of `item` on a line of its own: the path, its lines, what
/// became of it, and where the agent had it when the person moved it.
fn place(item: &Item, k: usize, now: Option<&Resolution>) -> Option<PullKind> {
    let l = item.location(k)?;
    let chips = state(now).map(|(text, tone)| ChipView { text, tone, style: ChipStyle::Pill, ..ChipView::default() });
    let mut note = match l.side() {
        Some(Side::Old) => "before the change".to_string(),
        Some(Side::New) => String::new(),
        None => "in the file".to_string(),
    };
    if let Some(from) = item.finding.locations.get(k).filter(|from| *from != l) {
        let (start, end) = from.range();
        note = format!("moved by you, was {}", range(start, end));
    }
    let path = l.path().to_string();
    Some(PullKind::Place { line: l.label()[path.len()..].into(), path, chips: chips.into_iter().collect(), folded: false, note, controls: Vec::new() })
}

fn range(start: u32, end: u32) -> String {
    if start == end { start.to_string() } else { format!("{start}–{end}") }
}

impl Findings {
    /// The words of finding `i`, over a diff or alone.
    fn words(&self, review: &Arc<Review>, i: usize, ctx: &Ctx) -> Rc<Rows> {
        let shown = self.showing(&review.items[i]);
        let mut laid = self.laid.borrow_mut();
        let same = |l: &&Laid| Arc::ptr_eq(&l.review, review) && (l.item, l.shown, l.answers, l.size) == (i, shown, self.answers, (ctx.width, ctx.mono)) && l.in_editor == ctx.in_editor;
        if let Some(l) = laid.as_ref().filter(same) {
            return Rc::clone(&l.words);
        }
        let words = Rc::new(self.lay_out(review, i, ctx));
        *laid = Some(Laid { review: Arc::clone(review), item: i, shown, answers: self.answers, in_editor: ctx.in_editor.to_vec(), size: (ctx.width, ctx.mono), words: Rc::clone(&words) });
        words
    }

    fn lay_out(&self, review: &Arc<Review>, i: usize, ctx: &Ctx) -> Rows {
        #[cfg(test)]
        tests::worked(|w| w.pages += 1);
        let (width, mono) = (ctx.width, ctx.mono);
        let item = &review.items[i];
        let f = &item.finding;
        let all = self.together(review, i, ctx);
        let mut v = Rows::default();
        for text in markdown::wrap_plain(&f.title, 18.0, width * 0.96) {
            v.push(24.0, 0.0, PullKind::Title { text, number: None });
        }
        v.space(6.0);
        for (k, &m) in all.iter().enumerate() {
            let hit = if all.len() > 1 { u8::try_from(k).ok().and_then(|k| ACT_REVIEWER.checked_add(k)) } else { None };
            v.row(PullRow { height: if hit.is_some() { 26.0 } else { 22.0 }, hit, selected: hit.is_some() && m == i, kind: reviewer(review, &review.items[m]), ..PullRow::default() });
        }
        v.space(4.0);
        self.how_it_stands(&mut v, review, item, width);
        let shown = self.showing(item);
        self.list_places(&mut v, review, i, shown);
        v.space(4.0);
        // What became of the lines, before anything that is about them.
        if let Some(k) = shown {
            let before = v.y;
            self.what_became(&mut v, review, (i, k), ctx);
            if v.y > before {
                v.space(6.0);
            }
        }
        v.says(item, width, mono);
        if let Some(k) = shown
            && let (Some(from), Some(anchor)) = (f.locations.get(k), item.anchor(k))
            && !self.there(review, i, k)
            && !anchor.text.is_empty()
        {
            // As they were, so with the numbers they had.
            let stale = matches!(self.place(review, i, k), Some(Resolution::Stale));
            v.push(26.0, 0.0, PullKind::Heading { title: if stale { "The lines, as they were" } else { "The lines" }.into(), note: from.label() });
            let numbers = from.range().0..;
            v.code(numbers.zip(anchor.text.lines()).map(|(n, t)| (n.to_string(), t.to_string())).collect(), width, mono);
        }
        for other in all.iter().filter(|&&m| m != i).map(|&m| &review.items[m]) {
            v.space(12.0);
            let place = other.primary().map(|(l, _)| l.label()).unwrap_or_default();
            v.push(26.0, 0.0, PullKind::Heading { title: format!("{} says", review.name(By::Reviewer(other.by))), note: place });
            for spans in markdown::wrap(&[Span::plain(&other.finding.title)], TEXT, width, mono) {
                v.push(LINE, 0.0, PullKind::Text { spans, size: TEXT, bold: true });
            }
            v.space(4.0);
            v.says(other, width, mono);
        }
        v
    }

    /// The status of `item` and whether it was checked, who said so, and
    /// where to change it or to ask for a fix.
    fn how_it_stands(&self, v: &mut Rows, review: &Review, item: &Item, width: f32) {
        let who = |by: By| if by == By::Person { "you".to_string() } else { review.name(by).to_string() };
        let (mut icon, mut tone, word) = status::status(item.status());
        let to = item.standing.to.as_ref().map(|to| format!(" to {to}")).unwrap_or_default();
        let by = item.standing.by.map(|by| format!(" by {}", who(by))).unwrap_or_default();
        let checked = match &item.verification {
            None => "not checked".to_string(),
            Some(check) if check.passed => format!("verified by {}", who(check.by)),
            Some(check) => {
                (icon, tone) = (Icon::Warning, Tone::Danger);
                format!("the check by {} failed", who(check.by))
            }
        };
        let fix = ActionView { button: button("Fix…", ButtonKind::Ghost, "⇧F"), action: ACT_REPAIR };
        let button = ActionView { button: button("Status", ButtonKind::Ghost, "s"), action: ACT_STATUS };
        v.note(icon, tone, &format!("{word}{to}{by} · {checked}"), [fix, button]);
        let notes = [&item.standing.note, &item.verification.as_ref().and_then(|c| c.note.clone())].into_iter().flatten().cloned().collect::<Vec<_>>();
        for note in notes {
            for text in markdown::wrap_plain(&format!("“{note}”"), 12.5, width - 22.0) {
                v.push(18.0, 22.0, PullKind::Text { spans: vec![Span::plain(&text).tone(Tone::Text2)], size: 12.5, bold: false });
            }
        }
        v.space(4.0);
    }

    /// The places finding `i` is about, the one `shown` selected when there
    /// are others.
    fn list_places(&self, v: &mut Rows, review: &Review, i: usize, shown: Option<usize>) {
        let item = &review.items[i];
        let n = item.finding.locations.len();
        let first = shown.unwrap_or(0).saturating_sub(1).min(n.saturating_sub(PLACES));
        for k in first..n.min(first + PLACES) {
            let Some(kind) = place(item, k, self.place(review, i, k)) else {
                continue;
            };
            let hit = if n > 1 { u8::try_from(k).ok().and_then(|k| ACT_PLACE.checked_add(k)) } else { None };
            v.row(PullRow { height: 24.0, hit: hit.filter(|&h| h != BANNER), selected: n > 1 && shown == Some(k), kind, ..PullRow::default() });
        }
        if n > PLACES
            && let Some(k) = shown
        {
            let text = vec![Span::plain(&format!("Place {} of {n}", k + 1)).tone(Tone::Dim)];
            v.push(20.0, 8.0, PullKind::Text { spans: text, size: 12.0, bold: false });
        }
    }

    /// What became of the lines of location `k` of finding `i`: in the diff
    /// or the file, and in the editor that was asked to show them.
    fn what_became(&self, v: &mut Rows, review: &Review, (i, k): (usize, usize), ctx: &Ctx) {
        let item = &review.items[i];
        match self.place(review, i, k) {
            Some(Resolution::Stale) => {
                v.note(Icon::Warning, Tone::Amber, "These lines have changed since. They are below as they were.", None);
                if let Some(offer) = self.offer(review, i, k) {
                    let (start, end) = offer.to.range();
                    let s = if start == end { "" } else { "s" };
                    let elsewhere = if item.location(k).is_some_and(|l| l.path() != offer.to.path()) { format!(" of {}", offer.to.path()) } else { String::new() };
                    let text = format!("The same text is only at line{s} {}{elsewhere} now.", range(start, end));
                    let down = item.location(k).is_none_or(|l| l.range().0 <= start);
                    v.note(if down { Icon::ArrowDown } else { Icon::ArrowUp }, Tone::Blue, &text, Some(ActionView { button: button("Use", ButtonKind::Default, "u"), action: ACT_USE }));
                }
            }
            Some(Resolution::Unavailable(why)) => {
                v.note(Icon::Warning, Tone::Dim, "There are no such lines to show:", None);
                v.text(why, ctx.width, ctx.mono);
            }
            _ => {}
        }
        let of = |e: &&InEditor| e.at.location == k && e.at.review == review.id && item.is(&e.at.finding);
        match ctx.in_editor.iter().find(of) {
            Some(InEditor { same: true, .. }) => v.note(Icon::Check, Tone::Mint, "Marked in the editor: it has the lines as reviewed.", None),
            Some(_) => v.note(Icon::Warning, Tone::Amber, "Not marked in the editor: the lines are different there.", None),
            None => {}
        }
    }

    /// The diff goes under the words of finding `i`: the lines of location
    /// `k` are in it, or that is not known yet.
    fn there(&self, review: &Review, i: usize, k: usize) -> bool {
        let item = &review.items[i];
        let of_a_diff = item.location(k).is_some_and(|l| l.side().is_some()) && matches!(item.bindings.get(k), Some(Binding::Bound(_)));
        of_a_diff && self.error(review).is_none() && matches!(self.place(review, i, k), None | Some(Resolution::Resolved(_)))
    }

    /// Finding `i` of `review` laid out in the page.
    pub(super) fn split(&self, review: &Arc<Review>, i: usize, ctx: &Ctx) -> Split {
        let banner = if self.error(review).is_some() { BANNER_H + GAP } else { 0.0 };
        let room = (ctx.room - FILTER_H - GAP - banner).max(0.0);
        let all = self.words(review, i, ctx);
        let total = all.y;
        let words = total.min((room * WORDS).round());
        Split { all, total, words, diff: (room - words - SPLIT_GAP).max(0.0), room, there: self.showing(&review.items[i]).is_some_and(|k| self.there(review, i, k)) }
    }

    pub(super) fn page_view(&self, id: &str, ctx: &Ctx) -> ScreenView {
        let back = Some(screen::back_button("← Review", ACT_BACK));
        let Some((review, i)) = find(id, ctx) else {
            let text = vec![Span::plain("NyX keeps the last reviews only, and this one is not among them any more.")];
            let body = screen::empty(Icon::Search, Tone::Text2, "This finding is gone", text, Vec::new());
            return ScreenView { body, back, footer: vec![Hint::new(&["Esc"], "back")], ..ScreenView::default() };
        };
        let split = self.split(review, i, ctx);
        let item = &review.items[i];
        let count = self.count(id, ctx).unwrap_or_else(|| "finding".into());
        let mut footer = vec![Hint::new(&["n", "p"], &count)];
        let together = self.together(review, i, ctx);
        if together.len() > 1 {
            footer.push(Hint::new(&["←", "→"], "reviewer"));
        }
        if item.finding.locations.len() > 1 {
            footer.push(Hint::new(&["]", "["], "place"));
        }
        let mut tools = Vec::new();
        let whole = self.open.words && split.there;
        // Where there is no room for all of them, the first goes first.
        if split.there && !whole {
            let label = if self.split { "Unified" } else { "Split" };
            tools.push(ActionView { button: button(label, ButtonKind::Ghost, "d"), action: ACT_SPLIT });
        }
        if whole || split.cut() {
            let label = if whole { "Show diff" } else { "Whole text" };
            tools.push(ActionView { button: button(label, ButtonKind::Ghost, "e"), action: ACT_WORDS });
        }
        if self.showing(item).is_some() {
            tools.push(ActionView { button: button("Open in editor", ButtonKind::Default, "o"), action: ACT_EDIT });
        }
        footer.extend([Hint::new(&["s"], "status"), Hint::new(&["⇧F"], "fix"), Hint::new(&["c"], "copy request"), Hint::new(&["?"], "shortcuts"), Hint::new(&["Esc"], "back")]);
        if self.has_menu() {
            footer = Findings::menu_hints();
        }
        let banner = self.error(review).map(|why| BannerView {
            strong: "Could not read the diff.".into(),
            text: why.into(),
            action: Some(button("Retry", ButtonKind::Default, "r")),
        });
        let over = split.there && !whole;
        let room = if over { split.words } else { split.room };
        let top = if over { 0.0 } else { self.open.top.clamp(0.0, (split.total - room).max(0.0)) };
        let words = split.all.rows.iter().map(|(y, r)| (y - top, r)).filter(|(y, r)| y + r.height > 0.0 && *y < room).map(|(y, r)| (y, r.clone())).collect();
        let read = self.showing(item).is_some_and(|k| self.place(review, i, k).is_some()) && self.reads.get(&review.id).is_some_and(|r| r.diff.is_some());
        let under = over.then(|| if read { Under::Diff(self.open.pane.view(ctx.width, split.diff, ctx.mono)) } else { Under::Reading });
        let popover = self.menu_view(&Page::Detail(id.into()), None, ctx);
        ScreenView { body: Body::Finding(Box::new(FindingView { words, room, under })), banner, back, tools, footer, popover, ..ScreenView::default() }
    }

    /// `e`: the words over the whole page, or the diff under them again.
    pub(super) fn turn(&mut self, id: &str, ctx: &Ctx) {
        if self.open.words || find(id, ctx).is_some_and(|(r, i)| self.split(r, i, ctx).cut()) {
            self.open.words = !self.open.words;
            self.open.top = 0.0;
        }
    }

    /// The keys that scroll: the diff, or the words when they are alone.
    pub(super) fn page_key(&mut self, id: &str, key: &Key, m: Mods, ctx: &Ctx) {
        let Some((review, i)) = find(id, ctx) else {
            return;
        };
        let split = self.split(review, i, ctx);
        if split.there && !self.open.words {
            self.open.pane.key(key, m, ctx.width, split.diff, ctx.mono);
            return;
        }
        let page = (split.room - 2.0 * LINE_H).max(LINE_H);
        let by = match key {
            Key::Down => LINE_H,
            Key::Up => -LINE_H,
            Key::PageDown => page,
            Key::PageUp => -page,
            Key::Home => f32::NEG_INFINITY,
            Key::End => f32::INFINITY,
            Key::Char(c) => match (c.as_str(), m.ctrl, m.shift) {
                ("j", false, _) | ("n" | "N", true, _) => LINE_H,
                ("k", false, _) | ("p" | "P", true, _) => -LINE_H,
                (" ", false, false) => page,
                (" ", false, true) => -page,
                ("G", false, _) => f32::INFINITY,
                _ => return,
            },
            _ => return,
        };
        self.scroll_words(by, &split);
    }

    fn scroll_words(&mut self, by: f32, split: &Split) {
        self.open.top = (self.open.top + by).clamp(0.0, (split.total - split.room).max(0.0));
    }

    pub(super) fn scroll_page(&mut self, id: &str, points: f32, ctx: &Ctx) {
        let Some((review, i)) = find(id, ctx) else {
            return;
        };
        let split = self.split(review, i, ctx);
        if split.there && !self.open.words {
            self.open.pane.scroll(points, ctx.width, split.diff, ctx.mono);
        } else {
            self.scroll_words(points, &split);
        }
    }
}
