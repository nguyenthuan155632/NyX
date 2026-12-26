//! The page of one finding: its words over the diff, scrolled to the lines
//! it is about, which are marked. Where those lines are not what they were
//! there is no diff, as any lines of it would be the wrong ones: the page
//! says so and has them as they were when they were found.

use nyx_review::{Binding, Category, Location, Side};

use super::super::markdown::{self, ParaKind};
use super::super::{BANNER_H, FILTER_H, GAP, screen};
use super::rows::{confidence, severity, state};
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
/// The most of a page the words take while there is a diff under them.
const WORDS: f32 = 0.45;

/// A page laid out: its words, and how the words and the diff share it.
pub(super) struct Split {
    rows: Vec<(f32, PullRow)>,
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
        self.rows.push((self.y, PullRow { height, indent, kind, ..PullRow::default() }));
        self.y += height;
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

    /// Lines of code with their numbers, in a box; long ones go on under
    /// themselves.
    fn code(&mut self, lines: Vec<(String, String)>, width: f32, mono: f32) {
        let cols = (((width - CODE_ROOM) / (mono.max(0.1) * 12.0)) as usize).max(8);
        let mut out: Vec<(String, String)> = Vec::new();
        for (number, line) in lines {
            for (k, (range, col)) in diff::wrap(&line, cols).into_iter().enumerate() {
                out.push((if k == 0 { number.clone() } else { String::new() }, diff::piece(&line, range, col, &[]).0));
            }
        }
        let n = out.len();
        for (k, (number, text)) in out.into_iter().enumerate() {
            self.push(CODE_LINE, 0.0, PullKind::Code { number, text, kind: Kind::Context, lit: false, first: k == 0, last: k + 1 == n });
        }
    }

    fn part(&mut self, title: &str, text: Option<&str>, width: f32, mono: f32) {
        let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
            return;
        };
        self.push(26.0, 0.0, PullKind::Heading { title: title.into(), note: String::new() });
        self.text(text, width, mono);
    }

    fn note(&mut self, icon: Icon, tone: Tone, text: &str) {
        self.push(26.0, 0.0, PullKind::Note { icon, tone, text: text.into(), button: None });
    }
}

fn category(c: Category) -> &'static str {
    match c {
        Category::Correctness => "correctness",
        Category::Performance => "performance",
        Category::Reliability => "reliability",
        Category::Maintainability => "maintainability",
        Category::Improvement => "improvement",
    }
}

/// A location on a line of its own: the path, its lines, what became of it.
fn place(l: &Location, now: Option<&Resolution>) -> PullKind {
    let chips = state(now).map(|(text, tone)| ChipView { text, tone, style: ChipStyle::Pill, ..ChipView::default() });
    let note = match l.side() {
        Some(Side::Old) => "before the change",
        Some(Side::New) => "",
        None => "in the file",
    };
    let path = l.path().to_string();
    PullKind::Place { line: l.label()[path.len()..].into(), path, chips: chips.into_iter().collect(), folded: false, note: note.into(), controls: Vec::new() }
}

impl Findings {
    /// The words of finding `i`, over a diff or alone.
    fn words(&self, review: &Review, i: usize, width: f32, mono: f32) -> Rows {
        let item = &review.items[i];
        let f = &item.finding;
        let places = self.places(review, i);
        let mut v = Rows::default();
        for text in markdown::wrap_plain(&f.title, 18.0, width * 0.96) {
            v.push(24.0, 0.0, PullKind::Title { text, number: None });
        }
        v.space(6.0);
        let (icon, tone, word) = severity(f.severity);
        let chip = ChipView { text: word.into(), tone, icon: Some(icon), style: ChipStyle::Pill, ..ChipView::default() };
        let agent = review.agent(item).unwrap_or("Agent");
        let text = vec![Span::plain(&format!("{agent} · {} · {}", category(f.category), confidence(f.confidence))).tone(Tone::Text2)];
        v.push(22.0, 0.0, PullKind::State { chip, avatar: agent.into(), text });
        v.space(4.0);
        for (k, l) in f.locations.iter().enumerate() {
            v.push(22.0, 0.0, place(l, places.and_then(|p| p.get(k))));
        }
        v.space(4.0);
        // What became of the lines, before anything that is about them.
        let primary = f.primary().and_then(|k| Some((&f.locations[k], item.bindings.get(k)?, places.and_then(|p| p.get(k)))));
        match primary {
            Some((.., Some(Resolution::Stale))) => v.note(Icon::Warning, Tone::Amber, "These lines have changed since. They are below as they were."),
            Some((.., Some(Resolution::Unavailable(why)))) => {
                v.note(Icon::Warning, Tone::Dim, "There are no such lines to show:");
                v.text(why, width, mono);
            }
            _ => {}
        }
        v.text(&f.impact, width, mono);
        v.part("Evidence", Some(&f.evidence), width, mono);
        let steps = f.reproduce.iter().enumerate().map(|(k, s)| format!("{}. {}", k + 1, s.replace('\n', " "))).collect::<Vec<_>>().join("\n");
        v.part("To reproduce", Some(&steps), width, mono);
        v.part("Expected", f.expected.as_deref(), width, mono);
        v.part("Actual", f.actual.as_deref(), width, mono);
        v.part("Suggestion", f.suggestion.as_deref(), width, mono);
        if let Some((l, Binding::Bound(anchor), now)) = primary
            && !self.there(review, i)
            && !anchor.text.is_empty()
        {
            let title = if matches!(now, Some(Resolution::Stale)) { "The lines, as they were" } else { "The lines" };
            v.push(26.0, 0.0, PullKind::Heading { title: title.into(), note: l.label() });
            let numbers = l.range().0..;
            v.code(numbers.zip(anchor.text.lines()).map(|(n, t)| (n.to_string(), t.to_string())).collect(), width, mono);
        }
        v
    }

    /// The diff goes under the words of finding `i`: its lines are in it, or
    /// that is not known yet.
    fn there(&self, review: &Review, i: usize) -> bool {
        let of_a_diff = review.items[i].primary().is_some_and(|(l, b)| l.side().is_some() && matches!(b, Binding::Bound(_)));
        of_a_diff && self.error(review).is_none() && matches!(self.primary(review, i), None | Some(Resolution::Resolved(_)))
    }

    /// Finding `i` of `review` laid out in the page.
    pub(super) fn split(&self, review: &Review, i: usize, ctx: &Ctx) -> Split {
        let banner = if self.error(review).is_some() { BANNER_H + GAP } else { 0.0 };
        let room = (ctx.room - FILTER_H - GAP - banner).max(0.0);
        let Rows { rows, y: total } = self.words(review, i, ctx.width, ctx.mono);
        let words = total.min((room * WORDS).round());
        Split { rows, total, words, diff: (room - words - SPLIT_GAP).max(0.0), room, there: self.there(review, i) }
    }

    pub(super) fn page_view(&self, id: &str, ctx: &Ctx) -> ScreenView {
        let back = Some(screen::back_button("← Review", ACT_BACK));
        let button = |label: &str, kind: ButtonKind, keys: &str| ButtonView { label: label.into(), kind, icon: None, keys: Some(keys.into()), disabled: false };
        let Some((review, i)) = find(id, ctx) else {
            let text = vec![Span::plain("NyX keeps the last reviews only, and this one is not among them any more.")];
            let body = screen::empty(Icon::Search, Tone::Text2, "This finding is gone", text, Vec::new());
            return ScreenView { body, back, footer: vec![Hint::new(&["Esc"], "back")], ..ScreenView::default() };
        };
        let split = self.split(review, i, ctx);
        let mut footer = vec![Hint::new(&["j", "k"], "scroll")];
        let mut tools = Vec::new();
        let whole = self.open.words && split.there;
        if whole || split.cut() {
            let label = if whole { "Show diff" } else { "Whole text" };
            tools.push(ActionView { button: button(label, ButtonKind::Ghost, "e"), action: ACT_WORDS });
            footer.push(Hint::new(&["e"], &label.to_lowercase()));
        }
        footer.push(Hint::new(&["Esc"], "back"));
        let banner = self.error(review).map(|why| BannerView {
            strong: "Could not read the diff.".into(),
            text: why.into(),
            action: Some(button("Retry", ButtonKind::Default, "r")),
        });
        let over = split.there && !whole;
        let room = if over { split.words } else { split.room };
        let top = if over { 0.0 } else { self.open.top.clamp(0.0, (split.total - room).max(0.0)) };
        let words = split.rows.into_iter().map(|(y, r)| (y - top, r)).filter(|(y, r)| y + r.height > 0.0 && *y < room).collect();
        let read = self.primary(review, i).is_some() && self.reads.get(&review.id).is_some_and(|r| r.diff.is_some());
        let under = over.then(|| if read { Under::Diff(self.open.pane.view(ctx.width, split.diff, ctx.mono)) } else { Under::Reading });
        ScreenView { body: Body::Finding(Box::new(FindingView { words, room, under })), banner, back, tools, footer, ..ScreenView::default() }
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
