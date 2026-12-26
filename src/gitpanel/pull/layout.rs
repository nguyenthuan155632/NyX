use super::*;

/// "Kenji Mori author approved": the name first (drawn bold), a dim tag
/// ("bot", or "author" for the pull request's author other than you),
/// then what was done in `tone` (dim for a plain comment).
pub(super) fn said(d: &PullRequestDetail, p: &nyx_git::github::Person, bot: bool, verb: &str, tone: Tone) -> Vec<Span> {
    let me = p.login == d.viewer;
    let mut spans = vec![Span::plain(if me { "you" } else { p.display_name() })];
    if bot {
        spans.push(Span::plain(" bot").tone(Tone::Dim));
    } else if !me && p.login == d.summary.author.login {
        spans.push(Span::plain(" author").tone(Tone::Dim));
    }
    if !verb.is_empty() {
        let tone = if tone == Tone::Text2 { Tone::Dim } else { tone };
        spans.push(Span::plain(&format!(" {verb}")).tone(tone));
    }
    spans
}

/// A comment's age, "edited · " before it when it was.
pub(super) fn edited_age(meta: &CommentMeta, age: String) -> String {
    if meta.edited { format!("edited · {age}") } else { age }
}

/// Whether the page's header keeps its Checkout button in a body `w`
/// points wide, as `top_fit` lays the header out (its buttons' widths by
/// estimate): keycaps go first, then GitHub's word, then Checkout. Where
/// it goes, the ⋯ menu has Check out branch.
pub fn header_keeps_checkout(w: f32) -> bool {
    let text = |t: &str| markdown::width(t, 13.0, None);
    // Ghost (the back button) 7 points of padding a side, others 10.
    let back = 14.0 + text("← Pull requests");
    let buttons = [20.0 + text("Review"), 20.0 + text("Checkout"), 12.0 + 22.0, 20.0 + text("↻"), 20.0 + text("⋯")];
    back + buttons.iter().map(|b| b + 8.0).sum::<f32>() <= w
}

pub(super) fn review_icon(state: ReviewState) -> (Icon, Tone) {
    match state {
        ReviewState::Approved => (Icon::Check, Tone::Mint),
        ReviewState::ChangesRequested => (Icon::Pencil, Tone::Orange),
        ReviewState::Commented => (Icon::Comment, Tone::Text2),
        ReviewState::Pending => (Icon::Clock, Tone::Dim),
        ReviewState::Dismissed => (Icon::Cross, Tone::Dim),
    }
}

/// A GitHub label's colour as the nearest tone of the panel.
fn label_tone(hex: &str) -> Tone {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x8D93A3);
    let (r, g, b) = (((v >> 16) & 255) as i32, ((v >> 8) & 255) as i32, (v & 255) as i32);
    let tones = [
        (Tone::Mint, (0x7F, 0xD6, 0xB0)),
        (Tone::Blue, (0x8A, 0xB4, 0xF8)),
        (Tone::Purple, (0xB5, 0x9C, 0xF0)),
        (Tone::Amber, (0xF0, 0xC6, 0x74)),
        (Tone::Orange, (0xE8, 0x95, 0x6B)),
        (Tone::Danger, (0xFF, 0x8A, 0x7A)),
    ];
    // By hue: grey labels stay dim.
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max - min < 24 {
        return Tone::Dim;
    }
    tones.iter().min_by_key(|(_, (tr, tg, tb))| (r - tr).pow(2) + (g - tg).pow(2) + (b - tb).pow(2)).map_or(Tone::Dim, |t| t.0)
}

/// Rows of a page, stacked: each added under the last; the links and
/// folds of the bodies in them, and the anchors of their comments.
#[derive(Default)]
pub(super) struct Stack {
    pub(super) rows: Vec<(f32, PullRow)>,
    y: f32,
    inner: Vec<InnerStop>,
    pub(super) anchors: Vec<(String, usize)>,
    /// Folds opened or closed by hand (comment, fold), and the hidden
    /// comments shown.
    folds: HashMap<(String, usize), bool>,
    unhidden: HashSet<String>,
    /// The comment box being stacked: its stop (each row's `group`) and
    /// the hit its rows share, so a click anywhere in it selects it and
    /// the pointer over it lights it whole.
    boxed: Option<(usize, Option<u8>)>,
}

/// The height (points) of a reviewer's or the labels' row of the summary.
const FIELD_ROW: f32 = 26.0;

impl Stack {
    pub(super) fn push(&mut self, mut row: PullRow) -> usize {
        if let Some((group, hit)) = self.boxed
            && row.card.is_some()
        {
            row.group = Some(group);
            if row.hit.is_none() {
                row.hit = hit;
            }
            if row.fill == Fill::Card {
                row.fill = Fill::Box;
            }
        }
        let h = row.height;
        self.rows.push((self.y, row));
        self.y += h;
        self.rows.len() - 1
    }

    pub(super) fn space(&mut self, h: f32, card: Option<CardPart>, rail: Rail) {
        self.push(PullRow { height: h, card, rail, ..PullRow::default() });
    }

    /// Lines of `spans` wrapped to `width`, each a row.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, spans: &[Span], width: f32, mono: f32, indent: f32, card: Option<CardPart>, rail: Rail, bold: bool) {
        for line in wrap(spans, TEXT, width.max(40.0), mono) {
            self.push(PullRow { height: LINE, indent, card, rail, kind: PullKind::Text { spans: line, size: TEXT, bold }, ..PullRow::default() });
        }
    }

    /// Body `md` of comment `key` (in entry `owner`) as GitHub renders
    /// it, `width` wide: its lines each a row, its links and folds stops
    /// of the page; a dim "No text" when nothing of it shows (only images
    /// or markup), so the entry is still seen and can be opened on GitHub.
    #[allow(clippy::too_many_arguments)]
    fn rich(&mut self, md: &str, key: &str, owner: Option<usize>, width: f32, mono: f32, indent: f32, card: Option<CardPart>, rail: Rail) {
        let blocks = rich::parse(md);
        let f = {
            let folds = &self.folds;
            let open = |n: usize, start: bool| folds.get(&(key.to_string(), n)).copied().unwrap_or(start);
            flow::lay_out(&blocks, &flow::Opts { width: width.max(40.0), mono, open: &open })
        };
        if f.lines.is_empty() {
            self.text(&[Span::plain("No text").tone(Tone::Dim)], width, mono, indent, card, rail, false);
            return;
        }
        let base = self.inner.len();
        let mut first: Vec<Option<usize>> = vec![None; f.stops.len()];
        let mut shown: Vec<bool> = vec![false; f.stops.len()];
        for mut line in f.lines {
            let row = self.rows.len();
            for r in line.runs() {
                if let Some(s) = r.stop {
                    first[s as usize].get_or_insert(row);
                    // A fold's mark says whether it shows open.
                    if r.text == "▼" {
                        shown[s as usize] = true;
                    }
                }
            }
            line.offset(base as u32);
            self.push(PullRow { height: line.height, indent, card, rail, kind: PullKind::Rich { line, focus: None }, ..PullRow::default() });
        }
        let last = self.rows.len() - 1;
        for (k, act) in f.stops.into_iter().enumerate() {
            let act = match act {
                Act::Link(l) => Inner::Link(l),
                Act::Fold(n) => Inner::Fold(key.to_string(), n, shown[k]),
            };
            self.inner.push(InnerStop { act, row: first[k].unwrap_or(last), owner });
        }
    }

    /// Comment `key`'s body (in entry `owner`). One GitHub hides
    /// (`minimized`, why) is a dim line saying so, as GitHub folds it,
    /// with Show (and Hide) to read it anyway.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn body(&mut self, md: &str, minimized: Option<&str>, key: &str, owner: Option<usize>, width: f32, mono: f32, indent: f32, card: Option<CardPart>, rail: Rail) {
        use crate::ui::git::rich::{Cell, RichLine, Run};
        let Some(why) = minimized else {
            self.rich(md, key, owner, width, mono, indent, card, rail);
            return;
        };
        let open = self.unhidden.contains(key);
        let text = if why == "hidden" { "Hidden on GitHub.".to_string() } else { format!("Hidden on GitHub as {why}.") };
        let stop = self.inner.len() as u32;
        let runs = vec![
            Run { text: format!("{text} "), size: TEXT, tone: Tone::Dim, ..Run::default() },
            Run { text: if open { "Hide".into() } else { "Show".into() }, size: TEXT, tone: Tone::Blue, stop: Some(stop), ..Run::default() },
        ];
        let line = RichLine { height: LINE, frames: Vec::new(), cells: vec![Cell { x: 0.0, w: width.max(40.0), runs, ..Cell::default() }] };
        let row = self.push(PullRow { height: LINE, indent, card, rail, kind: PullKind::Rich { line, focus: None }, ..PullRow::default() });
        self.inner.push(InnerStop { act: Inner::Unhide(key.to_string(), open), row, owner });
        if open {
            self.space(6.0, card, rail);
            self.rich(md, key, owner, width, mono, indent, card, rail);
        }
    }

    /// Stack the rows `f` adds as comment box `group`'s: they share its
    /// selection and its hit.
    pub(super) fn in_box(&mut self, group: usize, hit: Option<u8>, f: impl FnOnce(&mut Stack)) {
        let (outermost, start) = (self.boxed.is_none(), self.rows.len());
        let was = self.boxed.replace((group, hit));
        f(self);
        self.boxed = was;
        // The stops of the outermost box: the pointer on any lights it.
        if outermost {
            let last = self.rows[start..].iter().filter_map(|(_, r)| r.group).max().unwrap_or(group);
            for (_, r) in &mut self.rows[start..] {
                if r.card.is_some() {
                    r.outer = Some((group, last));
                }
            }
        }
    }
}

impl Pull {
    /// The whole page, laid out for a body `ctx.width` wide.
    pub(super) fn lay_out(&self, d: &PullRequestDetail, ctx: &Ctx) -> Laid {
        let w = ctx.width;
        let mono = ctx.mono;
        let pr = &d.summary;
        // Folds are kept by the number the page is open at (`act`).
        let n = self.number.unwrap_or(pr.number);
        let folds = self.folds.iter().filter(|((m, _, _), _)| *m == n).map(|((_, k, f), v)| ((k.clone(), *f), *v)).collect();
        let unhidden = self.unhidden.iter().filter(|(m, _)| *m == n).map(|(_, k)| k.clone()).collect();
        let mut st = Stack { folds, unhidden, ..Stack::default() };
        let mut stops: Vec<(Stop, usize)> = Vec::new();
        let top = PullKind::Top {
            back: ActionView { button: ButtonView { icon: None, ..button("← Pull requests", Some("Esc"), ButtonKind::Ghost) }, action: BACK },
            buttons: vec![
                ActionView { button: button("Review", Some("⇧R"), ButtonKind::Default), action: REVIEW },
                ActionView { button: button("Checkout", Some("c"), ButtonKind::Default), action: CHECKOUT },
                ActionView { button: ButtonView { icon: Some(Icon::Repo), ..button("GitHub", Some("o"), ButtonKind::Default) }, action: GITHUB },
                // Read it again from GitHub (⌃R); while it reads, it is dim,
                // as wide as ever: the buttons keep their keycaps and place.
                if self.loading {
                    ActionView { button: ButtonView { disabled: true, ..button("↻", None, ButtonKind::Default) }, action: REFRESH }
                } else {
                    ActionView { button: button("↻", None, ButtonKind::Default), action: REFRESH }
                },
                ActionView { button: button("⋯", None, if self.menu.is_some() { ButtonKind::Primary } else { ButtonKind::Default }), action: MORE },
            ],
        };
        st.push(PullRow { height: 28.0, kind: top, ..PullRow::default() });
        st.space(12.0, None, Rail::None);
        // The title, its number after its last line.
        let number = format!("#{}", pr.number);
        let lines = wrap_plain(&pr.title, 18.0 * 1.04, (w - markdown::width(&number, 15.0, Some(mono)) - 8.0).max(80.0));
        let n = lines.len();
        for (k, line) in lines.into_iter().enumerate() {
            st.push(PullRow { height: 24.0, kind: PullKind::Title { text: line, number: (k + 1 == n).then(|| number.clone()) }, ..PullRow::default() });
        }
        st.space(8.0, None, Rail::None);
        let (icon, tone) = state_icon(pr.state);
        let chip = ChipView {
            text: pr.state.label()[..1].to_uppercase() + &pr.state.label()[1..],
            // In the state's own colour (`state_icon`): a selected chip is
            // mint whatever its tone, which made a closed one green.
            style: if pr.state == PrState::Draft { ChipStyle::Dashed } else { ChipStyle::Word },
            icon: Some(icon),
            tone,
            ..ChipView::default()
        };
        let who = if pr.viewer_is_author { "you".to_string() } else { pr.author.display_name().to_string() };
        let commits = if d.commit_count == 1 { "1 commit".to_string() } else { format!("{} commits", d.commit_count) };
        let verb = match (pr.state, pr.viewer_is_author) {
            (PrState::Merged, _) => "merged",
            (PrState::Closed, _) => "wanted to merge",
            (_, true) => "want to merge",
            _ => "wants to merge",
        };
        let text = vec![
            Span::plain(&format!("{who} {verb} {commits} into ")).tone(Tone::Text2),
            Span::mono(&pr.base).tone(Tone::Blue),
            Span::plain(" from ").tone(Tone::Text2),
            Span::mono(&pr.head).tone(Tone::Blue),
        ];
        st.push(PullRow { height: 22.0, kind: PullKind::State { chip, avatar: pr.author.display_name().into(), text }, ..PullRow::default() });
        st.space(12.0, None, Rail::None);
        let counts = d.tab_counts();
        let tabs = Tab::ALL
            .iter()
            .enumerate()
            .map(|(k, &t)| {
                let count = match t {
                    Tab::Conversation => Some(counts.conversation),
                    Tab::Commits => Some(counts.commits),
                    Tab::Checks => Some(counts.checks),
                    Tab::Files => Some(counts.files),
                };
                (t.label().to_string(), count, t == self.tab, TAB + k as u8)
            })
            .collect();
        st.push(PullRow { height: 32.0, kind: PullKind::Tabs(tabs), ..PullRow::default() });
        let head = st.y;
        st.space(12.0, None, Rail::None);
        let card_w = w - 24.0;
        match self.tab {
            Tab::Conversation => {
                // The description, under who opened it, with its
                // reactions and Edit; an empty one only where it can be
                // written.
                if !d.body.trim().is_empty() || d.body_meta.can_update {
                    let k = stops.len();
                    stops.push((Stop::Comment { id: pr.id.clone(), kind: None, thread: None }, st.rows.len()));
                    let mut text = said(d, &pr.author, false, "opened this", Tone::Dim);
                    // The author is the one opening it: no tag for that.
                    text.retain(|s| s.text != " author");
                    let head = (pr.author.display_name().to_string(), text, edited_age(&d.body_meta, short_age(pr.created_at, ctx.now)));
                    if d.body.trim().is_empty() {
                        // Nothing to render: the box says so, dim.
                        st.in_box(k, item_hit(k), |st| {
                            let (avatar, text, age) = head;
                            let controls = self.head_controls(k, &pr.id, &d.body_meta);
                            st.push(PullRow { height: BOX_HEAD, card: Some(CardPart::Top), fill: Fill::Strip, kind: PullKind::Event { avatar: Some(avatar), text, age, controls }, ..PullRow::default() });
                            st.space(CARD_PAD, Some(CardPart::Middle), Rail::None);
                            st.text(&[Span::plain("No description provided.").tone(Tone::Dim)], card_w, mono, 0.0, Some(CardPart::Middle), Rail::None, false);
                            self.reaction_rows(st, k, &pr.id, &d.body_meta, (0.0, Some(CardPart::Middle), Rail::None));
                            st.space(CARD_PAD, Some(CardPart::Bottom), Rail::None);
                        });
                    } else {
                        self.comment_box(&mut st, k, head, (&d.body, None, &pr.id), &d.body_meta, (w, mono), Rail::None);
                    }
                    st.space(SECTION_GAP, None, Rail::None);
                }
                if !d.checks.is_empty() {
                    self.checks_card(d, &mut st, &mut stops, false);
                    st.space(SECTION_GAP, None, Rail::None);
                }
                let asks = d.viewer_can_triage && d.summary.state.is_open();
                if !d.reviewers.is_empty() || !d.labels.is_empty() || asks {
                    // One compact summary, as GitHub's sidebar: reviewers a
                    // list, a row each, no room between them; a reviewer's
                    // controls are at the right of its row, shown while it is
                    // selected or under the pointer.
                    st.space(8.0, Some(CardPart::Top), Rail::None);
                    for (i, r) in d.reviewers.iter().enumerate() {
                        let (icon, tone) = review_icon(r.state);
                        let item = FieldItem::Person { name: r.who.display_name().into(), icon, tone, word: r.state.label().into() };
                        let label = (i == 0).then(|| "Reviewers".to_string());
                        let hit = if r.handle.is_empty() {
                            None
                        } else {
                            stops.push((Stop::Reviewer(r.handle.clone()), st.rows.len()));
                            item_hit(stops.len() - 1)
                        };
                        let mut controls = Vec::new();
                        if let (true, Some(_)) = (asks, hit) {
                            let k = stops.len() - 1;
                            let busy = self.requesting.contains(&r.handle);
                            if r.requested {
                                controls.push(ItemControl::Button { button: ButtonView { disabled: busy, ..button("Remove request", None, ButtonKind::Ghost) }, hit: item_code(k, C_UNREQUEST) });
                            } else if r.state != ReviewState::Pending {
                                let label = if busy { "Requesting…" } else { "Re-request review" };
                                controls.push(ItemControl::Button { button: ButtonView { disabled: busy, ..button(label, None, ButtonKind::Ghost) }, hit: item_code(k, C_REREQUEST) });
                            }
                        }
                        st.push(PullRow { height: FIELD_ROW, card: Some(CardPart::Middle), hit, kind: PullKind::Field { label, items: vec![item], controls }, ..PullRow::default() });
                    }
                    if asks {
                        if !d.reviewers.is_empty() {
                            st.space(4.0, Some(CardPart::Middle), Rail::None);
                        }
                        self.ask_rows(&mut st);
                    }
                    if !d.labels.is_empty() {
                        if !d.reviewers.is_empty() || asks {
                            st.space(6.0, Some(CardPart::Middle), Rail::None);
                        }
                        let items = d.labels.iter().map(|l| FieldItem::Label { name: l.name.clone(), tone: label_tone(&l.color) }).collect();
                        st.push(PullRow { height: FIELD_ROW, card: Some(CardPart::Middle), kind: PullKind::Field { label: Some("Labels".into()), items, controls: Vec::new() }, ..PullRow::default() });
                    }
                    st.space(8.0, Some(CardPart::Bottom), Rail::None);
                    st.space(16.0, None, Rail::None);
                }
                self.timeline(d, ctx, &mut st, &mut stops);
                // Room for a new comment, as GitHub ends the conversation;
                // not while the composer for one is open under it.
                if !matches!(self.reply, Some(Target::Comment)) {
                    st.space(12.0, None, Rail::None);
                    let b = ActionView { button: button("Write a comment", Some("r"), ButtonKind::Primary), action: COMPOSE };
                    let kind = PullKind::Note { icon: Icon::Comment, tone: Tone::Text2, text: "Add to the conversation".into(), buttons: vec![b] };
                    st.push(PullRow { height: 32.0, kind, ..PullRow::default() });
                }
            }
            Tab::Commits => {
                // The checks ran on the head commit: its mark.
                let head_ci = if d.checks.iter().any(|c| c.state == CheckState::Failed) {
                    Some(Tone::Danger)
                } else if d.checks.iter().any(|c| c.state == CheckState::Pending) {
                    Some(Tone::Amber)
                } else if d.checks.iter().any(|c| c.state == CheckState::Passed) {
                    Some(Tone::Mint)
                } else {
                    None
                };
                let last = d.commits.len().saturating_sub(1);
                for (i, c) in d.commits.iter().enumerate() {
                    stops.push((Stop::Commit(c.sha.clone()), st.rows.len()));
                    let ci = if i == last && (d.head_sha.is_empty() || d.head_sha == c.sha) { head_ci } else { None };
                    let kind = PullKind::Commit { sha: short_sha(&c.sha).to_string(), subject: c.subject.clone(), age: Some(short_age(c.time, ctx.now)), avatar: Some(c.author.display_name().to_string()), ci };
                    let hit = item_hit(stops.len() - 1);
                    st.push(PullRow { height: 28.0, hit, kind, ..PullRow::default() });
                }
                if d.commits.is_empty() {
                    st.push(PullRow { height: 28.0, kind: note(Icon::Commit, Tone::Dim, "No commits."), ..PullRow::default() });
                }
            }
            Tab::Checks => {
                if d.checks.is_empty() {
                    st.push(PullRow { height: 28.0, kind: note(Icon::Check, Tone::Dim, "No checks ran on the last commit."), ..PullRow::default() });
                } else {
                    self.checks_card(d, &mut st, &mut stops, true);
                }
            }
            Tab::Files => match (self.number.and_then(|n| self.files.get(&n)), self.files_error.as_ref().filter(|e| Some(e.0) == self.number).map(|e| &e.1)) {
                (Some(files), _) => {
                    for f in &files.files {
                        stops.push((Stop::File(f.path.clone()), st.rows.len()));
                        let status = Status::of(f.status);
                        let kind = PullKind::File { letter: status.letter().into(), tone: status.tone(), path: f.path.clone(), added: f.additions, removed: f.deletions };
                        let hit = item_hit(stops.len() - 1);
                        st.push(PullRow { height: 28.0, hit, kind, ..PullRow::default() });
                    }
                }
                (None, Some(e)) => {
                    let retry = ActionView { button: button("Retry", None, ButtonKind::Default), action: RETRY };
                    st.push(PullRow { height: 28.0, kind: PullKind::Note { icon: Icon::Warning, tone: Tone::Danger, text: e.to_string(), buttons: vec![retry] }, ..PullRow::default() });
                }
                (None, None) => {
                    st.push(PullRow { height: 28.0, kind: note(Icon::Clock, Tone::Dim, "Reading the changed files…"), ..PullRow::default() });
                }
            },
        }
        #[cfg(test)]
        LAYOUTS.with(|n| n.set(n.get() + 1));
        // Room under the last row, so it scrolls clear of the dock.
        let height = st.y + SECTION_GAP;
        Laid { rows: st.rows, height, head, stops, inner: st.inner, anchors: st.anchors }
    }
}

/// The hit of stop `k`: past what a `u8` holds, a stop is not clickable
/// (`j` and `k` still reach it).
pub(super) fn item_hit(k: usize) -> Option<u8> {
    u8::try_from(k).ok().and_then(|k| ITEM.checked_add(k)).filter(|&h| h < u8::MAX)
}

pub(super) fn note(icon: Icon, tone: Tone, text: &str) -> PullKind {
    PullKind::Note { icon, tone, text: text.into(), buttons: Vec::new() }
}
