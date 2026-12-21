//! The page of one pull request (↩ on a row of Pull requests): its title
//! and state, the tabs Conversation, Commits, Checks and Files, and the
//! merge box pinned at the bottom.
//!
//! The page is laid out here, row by row, so it scrolls by points and `j`
//! / `k` move between what can be acted on (a check, a review thread, a
//! commit, a file). Text is wrapped by an estimate of its width
//! (`markdown::wrap`).
//!
//! Merging is real and cannot be undone: it takes ⌘↩ or a click on the
//! button, then a confirmation; never plain Return, and never while GitHub
//! says it is blocked. Comments and replies are sent with ⌘↩ or a click.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use nyx_git::github::{
    Check, CheckState, GitHub, MergeMethod, MergeOptions, PrFiles, PrState, PullRequest, PullRequestDetail, ReviewState, ReviewThread, TimelineItem, merge_box,
};
use nyx_git::{Error, LineKind};

use super::dialog::{Confirm, Dialog};
use super::github::{Access, FILES_LANE, PULL_LANE, WRITE_LANE};
use super::markdown::{self, ParaKind, wrap, wrap_plain};
use super::list::Page;
use super::pulls::{access_notice, epoch, short_age, state_icon};
use super::screen::{self, Command, Ctx, Reply};
use super::textarea::TextArea;
use super::worker::{Done, Job};
use super::{BANNER_H, GAP, Key, Mods};
use crate::ui::git::cards::FieldView;
use crate::ui::git::diff::Kind;
use crate::ui::git::pr::{Dock, FieldItem, MergeView, MethodView, PullKind, PullRow, PullView, RAIL_W, Rail, ReplyView};
use crate::ui::git::{ActionView, BannerView, Body, ButtonKind, ButtonView, CardPart, ChipStyle, ChipView, Hint, Icon, ScreenView, Span, Status, Tone};

/// `Screen::action` indices of the page's controls.
pub const BACK: u8 = 0;
pub const CHECKOUT: u8 = 1;
pub const GITHUB: u8 = 2;
pub const REVIEW: u8 = 3;
/// The tabs, from this on.
pub const TAB: u8 = 4;
/// The merge methods, from this on.
pub const METHOD: u8 = 8;
pub const MERGE: u8 = 11;
pub const SEND: u8 = 12;
pub const FIELD: u8 = 13;
pub const RETRY: u8 = 14;
/// What `j` and `k` stop on, from this on.
pub const ITEM: u8 = 20;

/// How far `j` and `k` scroll where nothing is to stop on.
const STEP: f32 = 40.0;
/// Lines of the reply field.
const FIELD_MIN: usize = 3;
const FIELD_MAX: usize = 8;
/// Body text size and line height.
const TEXT: f32 = 13.0;
const LINE: f32 = 20.0;

/// The tabs of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Conversation,
    Commits,
    Checks,
    Files,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Conversation, Tab::Commits, Tab::Checks, Tab::Files];

    fn label(self) -> &'static str {
        match self {
            Tab::Conversation => "Conversation",
            Tab::Commits => "Commits",
            Tab::Checks => "Checks",
            Tab::Files => "Files",
        }
    }

    fn index(self) -> usize {
        Tab::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }
}

/// What `j` / `k` stop on and ↩ acts on.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    /// A check: its name, and its page when it has one.
    Check { name: String, url: Option<String> },
    /// A review thread: its id, whether it is resolved, the first author
    /// and its path, for a reply.
    Thread { id: String, resolved: bool, who: String, path: String },
    Commit(String),
    File(String),
}

impl Stop {
    /// The same thing on the page, read again: a thread by its id (it may
    /// have been resolved since), a check by its name.
    fn same(&self, other: &Stop) -> bool {
        match (self, other) {
            (Stop::Check { name: a, .. }, Stop::Check { name: b, .. }) => a == b,
            (Stop::Thread { id: a, .. }, Stop::Thread { id: b, .. }) => a == b,
            (Stop::Commit(a), Stop::Commit(b)) | (Stop::File(a), Stop::File(b)) => a == b,
            _ => false,
        }
    }
}

/// What a reply goes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A comment on the pull request.
    Comment,
    /// A reply in a review thread.
    Thread { id: String, who: String, path: String },
}

impl Target {
    fn key(&self) -> String {
        match self {
            Target::Comment => String::new(),
            Target::Thread { id, .. } => id.clone(),
        }
    }
}

/// What a merge confirmation is for, carried in the dialog's tag: the pull
/// request, the head and the method shown when it opened. The merge is of
/// that head, that way, or none.
#[derive(Clone, Debug, PartialEq)]
struct MergeAsk {
    number: u32,
    head: String,
    method: MergeMethod,
}

impl MergeAsk {
    fn tag(&self) -> String {
        let m = match self.method {
            MergeMethod::Squash => "squash",
            MergeMethod::Merge => "merge",
            MergeMethod::Rebase => "rebase",
        };
        format!("merge:{}:{m}:{}", self.number, self.head)
    }

    fn parse(tag: &str) -> Option<MergeAsk> {
        let mut it = tag.splitn(4, ':');
        if it.next()? != "merge" {
            return None;
        }
        let number = it.next()?.parse().ok()?;
        let method = match it.next()? {
            "squash" => MergeMethod::Squash,
            "merge" => MergeMethod::Merge,
            "rebase" => MergeMethod::Rebase,
            _ => return None,
        };
        let head = it.next().filter(|h| !h.is_empty())?.to_string();
        Some(MergeAsk { number, head, method })
    }
}

/// What the page was laid out for: the detail, the tab, what else it
/// shows (`Pull::rev`), the width, the mono advance and the minute (the
/// ages in it).
type LaidKey = (usize, Tab, u64, u32, u32, i64);

/// The page laid out: its rows with their tops, and the stops.
struct Laid {
    rows: Vec<(f32, PullRow)>,
    height: f32,
    /// Each stop and the row it is on.
    stops: Vec<(Stop, usize)>,
}

/// A detail as read, and when.
#[derive(Clone)]
struct Loaded {
    detail: Arc<PullRequestDetail>,
    at: SystemTime,
}

#[derive(Default)]
pub struct Pull {
    number: Option<u32>,
    /// The list's row, shown while the detail loads.
    summary: Option<PullRequest>,
    /// Details read this session, by number: what shows offline.
    details: HashMap<u32, Loaded>,
    loading: bool,
    /// The last read failed (what was read before still shows).
    error: Option<Error>,
    files: HashMap<u32, PrFiles>,
    /// The files of this pull request are being read.
    files_loading: Option<u32>,
    /// Reading the files of this pull request failed.
    files_error: Option<(u32, Error)>,
    /// The review was asked for (↩ on a file, ⇧R): at this file, or at
    /// the first not viewed. Taken by `Pulls`, which holds the review.
    review: Option<Option<String>>,
    tab: Tab,
    scroll: f32,
    stop: Option<usize>,
    method: Option<MergeMethod>,
    /// `m`: ←/→ change the method.
    merge_focus: bool,
    /// The pull requests being merged.
    merging: HashSet<u32>,
    /// A merge, a comment or a resolve on this pull request failed: why.
    failed: Option<(u32, String, String)>,
    /// Drafts of replies, by pull request and target (`Target::key`).
    drafts: HashMap<(u32, String), TextArea>,
    /// The reply being written, and whether its field has the keys.
    reply: Option<Target>,
    typing: bool,
    /// Comments and replies on their way, by pull request and target: one
    /// at a time each.
    sending: HashSet<(u32, String)>,
    /// Threads being resolved or reopened, by id.
    resolving: HashSet<String>,
    /// GitHub changed by an action here: the list reads again.
    changed: bool,
    asked: Option<Instant>,
    /// Bumped when what the page shows changes other than its detail: the
    /// files read, or not.
    rev: u64,
    /// The page as last laid out, and for what.
    laid: RefCell<Option<(LaidKey, Rc<Laid>)>>,
}

#[cfg(test)]
thread_local! {
    static LAYOUTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times a page was laid out on this thread (tests).
#[cfg(test)]
pub fn layouts() -> usize {
    LAYOUTS.with(|n| n.get())
}

/// Check out pull request `number` with gh (in the list and on the page).
pub fn checkout_job(gh: GitHub, number: u32) -> Job {
    Job::new(WRITE_LANE, "pr-checkout", move |_| gh.checkout(number)).changing()
}

fn button(label: &str, keys: Option<&str>, kind: ButtonKind) -> ButtonView {
    ButtonView { label: label.into(), kind, icon: None, keys: keys.map(str::to_string), disabled: false }
}

/// "1m 48s", "3m 12s", "40s".
fn duration(secs: i64) -> String {
    match secs {
        ..60 => format!("{}s", secs.max(0)),
        60..3_600 => format!("{}m {}s", secs / 60, secs % 60),
        _ => format!("{}h {}m", secs / 3_600, secs % 3_600 / 60),
    }
}

fn check_icon(state: CheckState) -> (Icon, Tone) {
    match state {
        CheckState::Passed => (Icon::Check, Tone::Mint),
        CheckState::Failed => (Icon::Cross, Tone::Danger),
        CheckState::Pending => (Icon::Clock, Tone::Amber),
        CheckState::Skipped => (Icon::Check, Tone::Dim),
    }
}

/// "after 1m 48s · error…", "in 3m 12s · 214 tests".
fn check_note(c: &Check) -> String {
    let time = c.duration.map(|d| match c.state {
        CheckState::Failed => format!("after {}", duration(d)),
        _ => format!("in {}", duration(d)),
    });
    [time, c.summary.clone().map(|s| s.lines().next().unwrap_or_default().to_string())].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn review_icon(state: ReviewState) -> (Icon, Tone) {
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

/// Rows of a page, stacked: each added under the last.
struct Stack {
    rows: Vec<(f32, PullRow)>,
    y: f32,
}

impl Stack {
    fn push(&mut self, row: PullRow) -> usize {
        let h = row.height;
        self.rows.push((self.y, row));
        self.y += h;
        self.rows.len() - 1
    }

    fn space(&mut self, h: f32, card: Option<CardPart>, rail: Rail) {
        self.push(PullRow { height: h, card, rail, ..PullRow::default() });
    }

    /// Lines of `spans` wrapped to `width`, each a row.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, spans: &[Span], width: f32, mono: f32, indent: f32, card: Option<CardPart>, rail: Rail, bold: bool) {
        for line in wrap(spans, TEXT, width.max(40.0), mono) {
            self.push(PullRow { height: LINE, indent, card, rail, kind: PullKind::Text { spans: line, size: TEXT, bold }, ..PullRow::default() });
        }
    }

    /// Markdown `md` wrapped to `width`, paragraphs 8 apart; a dim "No
    /// text" when it reduces to nothing (only images or markup), so the
    /// entry is still seen and can be opened on GitHub.
    #[allow(clippy::too_many_arguments)]
    fn markdown(&mut self, md: &str, width: f32, mono: f32, indent: f32, card: Option<CardPart>, rail: Rail) {
        let paras = markdown::reduce(md);
        if paras.is_empty() {
            self.text(&[Span::plain("No text").tone(Tone::Dim)], width, mono, indent, card, rail, false);
        }
        for (k, p) in paras.iter().enumerate() {
            if k > 0 && !(p.kind == ParaKind::Code && paras[k - 1].kind == ParaKind::Code) {
                let tight = matches!((paras[k - 1].kind, p.kind), (ParaKind::Item(_), ParaKind::Item(_)));
                self.space(if tight { 2.0 } else { 8.0 }, card, rail);
            }
            let (extra, bold) = match p.kind {
                ParaKind::Item(d) => (16.0 * (d.saturating_sub(1)) as f32, false),
                ParaKind::Quote => (12.0, false),
                ParaKind::Heading => (0.0, true),
                ParaKind::Text | ParaKind::Code => (0.0, false),
            };
            self.text(&p.spans, width - extra, mono, indent + extra, card, rail, bold);
        }
    }

    /// A comment's body; folded to a dim line when GitHub hides it
    /// (`minimized`, why), as GitHub folds it.
    fn body(&mut self, md: &str, minimized: Option<&str>, width: f32, mono: f32, indent: f32, rail: Rail) {
        match minimized {
            Some("hidden") => self.text(&[Span::plain("Hidden on GitHub.").tone(Tone::Dim)], width, mono, indent, None, rail, false),
            Some(why) => self.text(&[Span::plain(&format!("Hidden on GitHub as {why}.")).tone(Tone::Dim)], width, mono, indent, None, rail, false),
            None => self.markdown(md, width, mono, indent, None, rail),
        }
    }
}

impl Pull {
    pub fn number(&self) -> Option<u32> {
        self.number
    }

    fn detail(&self) -> Option<&Arc<PullRequestDetail>> {
        self.number.and_then(|n| self.details.get(&n)).map(|l| &l.detail)
    }

    fn pr(&self) -> Option<&PullRequest> {
        self.detail().map(|d| &d.summary).or(self.summary.as_ref())
    }

    /// Show pull request `number` (`summary` is its row, while it loads).
    pub fn open(&mut self, number: u32, summary: Option<PullRequest>, ctx: &Ctx) {
        if self.number != Some(number) {
            self.tab = Tab::Conversation;
            self.scroll = 0.0;
            self.stop = None;
            self.method = None;
            self.merge_focus = false;
            // The reply, the selection and the method were for the other
            // one; its drafts, sends and merges stay its own (keyed by
            // number), and so does why one of them failed.
            self.reply = None;
            self.typing = false;
            self.review = None;
            self.error = None;
        }
        self.number = Some(number);
        self.summary = summary;
        self.load(ctx);
    }

    fn load(&mut self, ctx: &Ctx) {
        let (Some(n), Some(gh)) = (self.number, ctx.github.handle().cloned()) else {
            return;
        };
        self.loading = true;
        self.asked = Some(Instant::now());
        ctx.run(Job::new(PULL_LANE, "pr-detail", move |_| gh.pull_request(n).map(|d| (n, d))).coalesced());
        if self.tab == Tab::Files {
            self.load_files(ctx);
        }
    }

    /// Read again now (the review wrote to GitHub).
    pub fn reload(&mut self, ctx: &Ctx) {
        if self.number.is_some() {
            self.load(ctx);
        }
    }

    /// Read again when not read lately (the store read GitHub again).
    pub fn load_if_old(&mut self, ctx: &Ctx) {
        if self.number.is_some() && !self.loading && self.asked.is_none_or(|t| t.elapsed().as_secs() > 60) {
            self.load(ctx);
        }
    }

    fn load_files(&mut self, ctx: &Ctx) {
        let (Some(n), Some(gh)) = (self.number, ctx.github.handle().cloned()) else {
            return;
        };
        // Being read for this one. A read for another is replaced: its
        // answer, older than this ask, is dropped by the worker.
        if self.files_loading == Some(n) {
            return;
        }
        self.files_loading = Some(n);
        ctx.run(Job::new(FILES_LANE, "pr-files", move |_| gh.pull_request_files(n).map(|f| (n, f))).coalesced());
    }

    /// An action here changed GitHub (taken once).
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub fn editing(&self) -> bool {
        self.reply.is_some() && self.typing
    }

    /// The draft's key: this pull request and the reply's target.
    fn draft_key(&self) -> Option<(u32, String)> {
        Some((self.number?, self.reply.as_ref()?.key()))
    }

    fn draft(&self) -> Option<&TextArea> {
        self.draft_key().and_then(|k| self.drafts.get(&k))
    }

    fn draft_mut(&mut self) -> Option<&mut TextArea> {
        let key = self.draft_key()?;
        Some(self.drafts.entry(key).or_default())
    }

    /// The reply being written is on its way.
    fn sending_this(&self) -> bool {
        self.draft_key().is_some_and(|k| self.sending.contains(&k))
    }

    fn merging_this(&self) -> bool {
        self.number.is_some_and(|n| self.merging.contains(&n))
    }

    fn field_rows(&self) -> usize {
        self.draft().map_or(1, TextArea::line_count).clamp(FIELD_MIN, FIELD_MAX)
    }

    /// The box at the bottom: the reply being written, else the merge box
    /// of an open pull request.
    fn dock(&self, ctx: &Ctx) -> Option<Dock> {
        if let Some(t) = &self.reply {
            let rows = self.field_rows();
            let blank = self.draft().is_none_or(TextArea::is_blank);
            let title = match t {
                Target::Comment => format!("Comment on #{}", self.number.unwrap_or_default()),
                Target::Thread { who, path, .. } => format!("Reply to {who} on {}", path.rsplit('/').next().unwrap_or(path)),
            };
            let sending = self.sending_this();
            let label = if sending { "Sending…" } else { "Send" };
            let field = FieldView {
                area: self.draft().map(|d| d.view(rows)).unwrap_or_else(|| TextArea::default().view(rows)),
                placeholder: "Write a reply. ⌘↩ sends it; Esc keeps the draft.".into(),
                focused: self.typing,
                rows,
                action: FIELD,
                button: Some(ActionView { button: ButtonView { disabled: blank || sending, ..button(label, Some("⌘↩"), ButtonKind::Primary) }, action: SEND }),
                note: None,
                hints: Vec::new(),
            };
            return Some(Dock::Reply(ReplyView { title, field }));
        }
        let d = self.detail()?;
        if !d.summary.state.is_open() {
            return None;
        }
        let mb = merge_box(d);
        let chosen = self.method.or(mb.default).unwrap_or(MergeMethod::Squash);
        let methods = mb
            .methods
            .iter()
            .enumerate()
            .map(|(k, m)| MethodView {
                label: m.method.label().into(),
                selected: m.method == chosen,
                available: m.available,
                reason: m.reason.as_ref().map(|r| format!("Off: {r}")),
                action: METHOD + k as u8,
            })
            .collect();
        let available = mb.methods.iter().any(|m| m.method == chosen && m.available);
        let merging = self.merging_this();
        let label = if merging { "Merging…".to_string() } else { chosen.label().to_string() };
        let b = ButtonView { disabled: mb.blocked || !available || merging, ..button(&label, Some("⌘↩"), ButtonKind::Primary) };
        let message = if mb.message.is_empty() { "This branch can be merged.".to_string() } else { mb.message.clone() };
        // The sentence beside the button, after "Blocked." on its first line.
        let room = (ctx.width - 2.0 * 12.0 - 25.0 - 190.0).max(120.0);
        let lines = wrap_plain(&format!("Blocked. {message}"), 12.5, room);
        let mut lines: Vec<String> = lines;
        if let Some(first) = lines.first_mut() {
            *first = first.trim_start_matches("Blocked.").trim_start().to_string();
        }
        Some(Dock::Merge(MergeView {
            methods,
            blocked: mb.blocked,
            height: MergeView::height_for(lines.len()),
            message: lines,
            button: ActionView { button: b, action: MERGE },
            focused: self.merge_focus,
        }))
    }

    /// The rows' room: the body less the banner and the dock.
    fn room(&self, ctx: &Ctx, banner: bool) -> f32 {
        let dock = self.dock(ctx).map_or(0.0, |d| d.height() + GAP);
        (ctx.room - dock - if banner { BANNER_H + GAP } else { 0.0 }).max(0.0)
    }

    fn banner(&self, ctx: &Ctx) -> Option<BannerView> {
        if let Some((_, strong, why)) = self.failed.as_ref().filter(|f| Some(f.0) == self.number) {
            return Some(BannerView { strong: strong.clone(), text: why.clone(), action: None });
        }
        let loaded = self.number.and_then(|n| self.details.get(&n))?;
        match &self.error {
            Some(Error::Offline(_) | Error::TimedOut) => {
                let age = super::shared::ago(super::shared::age(loaded.at, ctx.now));
                Some(screen::offline("this pull request", if age == "just now" { "a moment ago" } else { &age }))
            }
            Some(Error::RateLimited(m)) => Some(BannerView { strong: "Rate limited.".into(), text: m.clone(), action: Some(button("Retry", Some("r"), ButtonKind::Default)) }),
            Some(e) => Some(BannerView { strong: "Not updated.".into(), text: e.to_string(), action: None }),
            None => None,
        }
    }

    /// The whole page, laid out for a body `ctx.width` wide.
    fn lay_out(&self, d: &PullRequestDetail, ctx: &Ctx) -> Laid {
        let w = ctx.width;
        let mono = ctx.mono;
        let pr = &d.summary;
        let mut st = Stack { rows: Vec::new(), y: 0.0 };
        let mut stops: Vec<(Stop, usize)> = Vec::new();
        let top = PullKind::Top {
            back: ActionView { button: ButtonView { icon: None, ..button("← Pull requests", Some("Esc"), ButtonKind::Ghost) }, action: BACK },
            buttons: vec![
                ActionView { button: button("Review", Some("⇧R"), ButtonKind::Default), action: REVIEW },
                ActionView { button: button("Checkout", Some("c"), ButtonKind::Default), action: CHECKOUT },
                ActionView { button: button("GitHub", Some("o"), ButtonKind::Default), action: GITHUB },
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
            style: if pr.state == PrState::Draft { ChipStyle::Dashed } else { ChipStyle::Selected },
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
            Span::mono(&pr.base),
            Span::plain(" from ").tone(Tone::Text2),
            Span::mono(&pr.head).tone(Tone::Mint),
        ];
        st.push(PullRow { height: 22.0, kind: PullKind::State { chip, avatar: pr.author.display_name().into(), text }, ..PullRow::default() });
        st.space(12.0, None, Rail::None);
        let counts = d.tab_counts();
        let tabs = Tab::ALL
            .iter()
            .enumerate()
            .map(|(k, &t)| {
                let count = match t {
                    Tab::Conversation => None,
                    Tab::Commits => Some(counts.commits),
                    Tab::Checks => Some(counts.checks),
                    Tab::Files => Some(counts.files),
                };
                (t.label().to_string(), count, t == self.tab, TAB + k as u8)
            })
            .collect();
        st.push(PullRow { height: 32.0, kind: PullKind::Tabs(tabs), ..PullRow::default() });
        st.space(12.0, None, Rail::None);
        let card_w = w - 24.0;
        match self.tab {
            Tab::Conversation => {
                // The description.
                if !d.body.trim().is_empty() {
                    st.space(12.0, Some(CardPart::Top), Rail::None);
                    st.markdown(&d.body, card_w, mono, 0.0, Some(CardPart::Middle), Rail::None);
                    st.space(12.0, Some(CardPart::Bottom), Rail::None);
                    st.space(12.0, None, Rail::None);
                }
                if !d.checks.is_empty() {
                    self.checks_card(d, &mut st, &mut stops);
                    st.space(12.0, None, Rail::None);
                }
                if !d.reviewers.is_empty() || !d.labels.is_empty() {
                    st.space(12.0, Some(CardPart::Top), Rail::None);
                    for (k, r) in d.reviewers.iter().enumerate() {
                        let (icon, tone) = review_icon(r.state);
                        let item = FieldItem::Person { name: r.who.display_name().into(), icon, tone, word: r.state.label().into() };
                        let label = (k == 0).then(|| "Reviewers".to_string());
                        st.push(PullRow { height: 24.0, card: Some(CardPart::Middle), kind: PullKind::Field { label, items: vec![item] }, ..PullRow::default() });
                    }
                    if !d.labels.is_empty() {
                        if !d.reviewers.is_empty() {
                            st.space(8.0, Some(CardPart::Middle), Rail::None);
                        }
                        let items = d.labels.iter().map(|l| FieldItem::Label { name: l.name.clone(), tone: label_tone(&l.color) }).collect();
                        st.push(PullRow { height: 24.0, card: Some(CardPart::Middle), kind: PullKind::Field { label: Some("Labels".into()), items }, ..PullRow::default() });
                    }
                    st.space(12.0, Some(CardPart::Bottom), Rail::None);
                    st.space(16.0, None, Rail::None);
                }
                self.timeline(d, ctx, &mut st, &mut stops);
            }
            Tab::Commits => {
                for c in &d.commits {
                    stops.push((Stop::Commit(c.sha.clone()), st.rows.len()));
                    let kind = PullKind::Commit { sha: c.sha.chars().take(7).collect(), subject: c.subject.clone(), age: Some(short_age(c.time, ctx.now)) };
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
                    self.checks_card(d, &mut st, &mut stops);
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
                    st.push(PullRow { height: 28.0, kind: PullKind::Note { icon: Icon::Warning, tone: Tone::Danger, text: e.to_string(), button: Some(retry) }, ..PullRow::default() });
                }
                (None, None) => {
                    st.push(PullRow { height: 28.0, kind: note(Icon::Clock, Tone::Dim, "Reading the changed files…"), ..PullRow::default() });
                }
            },
        }
        #[cfg(test)]
        LAYOUTS.with(|n| n.set(n.get() + 1));
        let height = st.y;
        Laid { rows: st.rows, height, stops }
    }

    fn checks_card(&self, d: &PullRequestDetail, st: &mut Stack, stops: &mut Vec<(Stop, usize)>) {
        st.space(12.0, Some(CardPart::Top), Rail::None);
        st.push(PullRow { height: 24.0, card: Some(CardPart::Middle), kind: PullKind::Heading { title: "Checks".into(), note: d.checks_line() }, ..PullRow::default() });
        for c in &d.checks {
            let (icon, tone) = check_icon(c.state);
            stops.push((Stop::Check { name: c.name.clone(), url: c.url.clone() }, st.rows.len()));
            let hit = item_hit(stops.len() - 1);
            let kind = PullKind::Check { icon, tone, name: c.name.clone(), word: c.state.label().into(), note: check_note(c), details: c.url.is_some() };
            st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), hit, kind, ..PullRow::default() });
        }
        st.space(12.0, Some(CardPart::Bottom), Rail::None);
    }

    /// The conversation: pushes, reviews, comments and review threads, a
    /// rail down their left.
    fn timeline(&self, d: &PullRequestDetail, ctx: &Ctx, st: &mut Stack, stops: &mut Vec<(Stop, usize)>) {
        let w = ctx.width - RAIL_W;
        let mono = ctx.mono;
        let name = |p: &nyx_git::github::Person| if p.login == d.viewer { "you".to_string() } else { p.display_name().to_string() };
        let event = |avatar: Option<String>, text: Vec<Span>, age: String, rail: Rail| PullRow {
            height: 24.0,
            indent: RAIL_W,
            rail,
            kind: PullKind::Event { avatar, text, age },
            ..PullRow::default()
        };
        // "github-actions bot commented": an app's login, a dim "bot" after it.
        let said = |p: &nyx_git::github::Person, bot: bool, what: &str| {
            let mut spans = vec![Span::plain(&name(p))];
            if bot {
                spans.push(Span::plain(" bot").tone(Tone::Dim));
            }
            spans.push(Span::plain(&format!(" {what}")));
            spans
        };
        let n = d.timeline.len();
        for (k, item) in d.timeline.iter().enumerate() {
            let age = short_age(item.time(), ctx.now);
            match item {
                TimelineItem::Commits { author, commits } => {
                    let what = if commits.len() == 1 { "1 commit".to_string() } else { format!("{} commits", commits.len()) };
                    st.push(event(None, vec![Span::plain(&format!("{} pushed {what}", name(author))).tone(Tone::Text2)], age, Rail::Dot(Icon::Commit, Tone::Dim)));
                    st.space(4.0, None, Rail::Line);
                    for c in commits {
                        let kind = PullKind::Commit { sha: c.sha.chars().take(7).collect(), subject: c.subject.clone(), age: None };
                        st.push(PullRow { height: 22.0, indent: RAIL_W, rail: Rail::Line, kind, ..PullRow::default() });
                    }
                }
                TimelineItem::Review(r) => {
                    let (icon, tone) = review_icon(r.state);
                    let verb = match r.state {
                        ReviewState::Approved => "approved",
                        ReviewState::ChangesRequested => "requested changes",
                        ReviewState::Dismissed => "reviewed (dismissed)",
                        ReviewState::Pending => "started a review",
                        ReviewState::Commented => "reviewed",
                    };
                    st.push(event(Some(r.author.display_name().into()), said(&r.author, r.bot, verb), age, Rail::Dot(icon, tone)));
                    if !r.body.trim().is_empty() || r.minimized.is_some() {
                        st.space(4.0, None, Rail::Line);
                        st.body(&r.body, r.minimized.as_deref(), w, mono, RAIL_W, Rail::Line);
                    }
                }
                TimelineItem::Comment(c) => {
                    st.push(event(Some(c.author.display_name().into()), said(&c.author, c.bot, "commented"), age, Rail::Dot(Icon::Comment, Tone::Text2)));
                    st.space(4.0, None, Rail::Line);
                    st.body(&c.body, c.minimized.as_deref(), w, mono, RAIL_W, Rail::Line);
                }
                TimelineItem::Thread(t) => self.thread(t, d, ctx, st, stops),
                // Entries between the first hundred and the last hundred.
                TimelineItem::Gap(gap) => {
                    let text = if *gap == 1 { "1 more entry is on GitHub (o).".to_string() } else { format!("{gap} more entries are on GitHub (o).") };
                    st.push(event(None, vec![Span::plain(&text).tone(Tone::Dim)], String::new(), Rail::Dot(Icon::Clock, Tone::Dim)));
                }
            }
            // Room under the item; the rail goes on to the next.
            st.space(14.0, None, if k + 1 < n { Rail::Line } else { Rail::None });
        }
    }

    fn thread(&self, t: &ReviewThread, d: &PullRequestDetail, ctx: &Ctx, st: &mut Stack, stops: &mut Vec<(Stop, usize)>) {
        let w = ctx.width - RAIL_W;
        let who = t.comments.first().map(|c| c.author.display_name().to_string()).unwrap_or_default();
        stops.push((Stop::Thread { id: t.id.clone(), resolved: t.resolved, who, path: t.path.clone() }, st.rows.len()));
        let hit = item_hit(stops.len() - 1);
        let line = match (t.start_line, t.line.or(t.original_line)) {
            (Some(a), Some(b)) if a != b => format!("lines {a}–{b}"),
            (_, Some(l)) => format!("line {l}"),
            _ => String::new(),
        };
        let mut chips = Vec::new();
        if t.resolved {
            chips.push(ChipView { text: "Resolved".into(), style: ChipStyle::Plain, icon: Some(Icon::Check), tone: Tone::Mint, ..ChipView::default() });
        }
        if t.outdated {
            chips.push(ChipView { text: "Outdated".into(), style: ChipStyle::Plain, tone: Tone::Dim, ..ChipView::default() });
        }
        let tone = if t.resolved { Tone::Dim } else { Tone::Text2 };
        st.push(PullRow {
            height: 24.0,
            indent: RAIL_W,
            rail: Rail::Dot(Icon::Comment, tone),
            hit,
            kind: PullKind::Place { path: t.path.clone(), line, chips },
            ..PullRow::default()
        });
        // A resolved thread shows its place only, like GitHub folds it.
        if t.resolved {
            return;
        }
        if !t.context.is_empty() {
            st.space(6.0, None, Rail::Line);
            let n = t.context.len();
            for (k, l) in t.context.iter().enumerate() {
                let kind = match l.kind {
                    LineKind::Added => Kind::Added,
                    LineKind::Removed => Kind::Removed,
                    LineKind::Context => Kind::Context,
                };
                let number = l.new_line.or(l.old_line).map(|n| n.to_string()).unwrap_or_default();
                let code = PullKind::Code { number, text: l.text.replace('\t', "    "), kind, first: k == 0, last: k + 1 == n };
                st.push(PullRow { height: 20.0, indent: RAIL_W, rail: Rail::Line, kind: code, ..PullRow::default() });
            }
        }
        for c in &t.comments {
            st.space(8.0, None, Rail::Line);
            let who = if c.author.login == d.viewer { "you".to_string() } else { c.author.display_name().to_string() };
            let mut text = vec![Span::plain(&who)];
            if c.bot {
                text.push(Span::plain(" bot").tone(Tone::Dim));
            }
            let row = PullRow {
                height: 22.0,
                indent: RAIL_W,
                rail: Rail::Line,
                kind: PullKind::Event { avatar: Some(c.author.display_name().into()), text, age: short_age(c.created_at, ctx.now) },
                ..PullRow::default()
            };
            st.push(row);
            st.body(&c.body, c.minimized.as_deref(), w - 26.0, ctx.mono, RAIL_W + 26.0, Rail::Line);
        }
    }

    /// The page as laid out: made again only when the detail, the tab,
    /// the files, the width or the minute changed, not on every view, key
    /// and scroll.
    fn laid(&self, ctx: &Ctx) -> Option<Rc<Laid>> {
        let d = self.detail()?;
        let key: LaidKey = (Arc::as_ptr(d) as usize, self.tab, self.rev, ctx.width.to_bits(), ctx.mono.to_bits(), epoch(ctx.now).div_euclid(60));
        let mut slot = self.laid.borrow_mut();
        if let Some((k, l)) = slot.as_ref()
            && *k == key
        {
            return Some(Rc::clone(l));
        }
        let l = Rc::new(self.lay_out(d, ctx));
        *slot = Some((key, Rc::clone(&l)));
        Some(l)
    }

    pub fn view(&self, ctx: &Ctx, extra: Option<BannerView>) -> ScreenView {
        let footer = if self.editing() {
            vec![Hint::new(&["⌘↩"], "send"), Hint::new(&["Esc"], "keep draft")]
        } else {
            // A merged or closed pull request has no merge box for `m`; a
            // comment on it is still taken (`r`), as GitHub takes it.
            let open = self.detail().is_none_or(|d| d.summary.state.is_open());
            [
                Some(Hint::new(&["j", "k"], "scroll")),
                Some(Hint::new(&["[", "]"], "tabs")),
                open.then(|| Hint::new(&["m"], "merge box")),
                Some(Hint::new(&["r"], "reply")),
                Some(Hint::new(&["c"], "checkout")),
                Some(Hint::new(&["Esc"], "back to list")),
            ]
            .into_iter()
            .flatten()
            .collect()
        };
        if let Some(body) = access_notice(&ctx.github.access, "Pull requests") {
            return ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() };
        }
        let Some(laid) = self.laid(ctx) else {
            let n = self.number.unwrap_or_default();
            let body = match &self.error {
                Some(Error::NotFound(_)) => screen::empty(
                    Icon::PullRequest,
                    Tone::Text2,
                    &format!("#{n} was not found"),
                    vec![Span::plain("It may have been deleted, or this account cannot see it.")],
                    vec![button("Back to the list", Some("Esc"), ButtonKind::Default)],
                ),
                Some(Error::Offline(why)) => screen::empty(Icon::Offline, Tone::Amber, "GitHub can't be reached", vec![Span::plain(why)], vec![button("Retry", Some("r"), ButtonKind::Default)]),
                Some(e) => screen::empty(Icon::Warning, Tone::Danger, &format!("Could not read #{n}"), vec![Span::plain(&e.to_string())], vec![button("Retry", Some("r"), ButtonKind::Default)]),
                None => screen::loading(&format!("Fetching #{n} from GitHub…"), Icon::PullRequest),
            };
            return ScreenView { banner: extra, body, footer, ..ScreenView::default() };
        };
        let banner = extra.or_else(|| self.banner(ctx));
        let room = self.room(ctx, banner.is_some());
        let top = self.scroll.clamp(0.0, (laid.height - room).max(0.0));
        // The stop's row shows it is selected.
        let selected = self.stop.and_then(|k| laid.stops.get(k)).map(|s| s.1);
        let rows = laid
            .rows
            .iter()
            .enumerate()
            .filter(|(_, (y, r))| *y >= top - 0.5 && y + r.height <= top + room + 0.5)
            .map(|(i, (y, r))| (y - top, PullRow { selected: Some(i) == selected, ..r.clone() }))
            .collect();
        let body = Body::Pull(PullView { rows, dock: self.dock(ctx), room });
        let stale = matches!(self.error, Some(Error::Offline(_) | Error::TimedOut));
        ScreenView { banner, body, footer, stale, ..ScreenView::default() }
    }

    /// Scroll so that row `r` of `laid` shows whole.
    fn reveal(&mut self, laid: &Laid, r: usize, room: f32) {
        let (y, row) = &laid.rows[r];
        if y + row.height > self.scroll + room {
            self.scroll = y + row.height - room;
        }
        if *y < self.scroll {
            self.scroll = *y;
        }
        self.clamp(laid, room);
    }

    fn clamp(&mut self, laid: &Laid, room: f32) {
        self.scroll = self.scroll.clamp(0.0, (laid.height - room).max(0.0));
    }

    pub fn scroll(&mut self, points: f32, ctx: &Ctx) -> bool {
        let Some(laid) = self.laid(ctx) else {
            return false;
        };
        let room = self.room(ctx, self.banner(ctx).is_some());
        self.scroll += points;
        self.clamp(&laid, room);
        true
    }

    /// `j` (`dir` 1) or `k` (-1): to the next stop when it is in view or
    /// right under it, else a step of scrolling.
    fn step(&mut self, dir: i32, ctx: &Ctx) {
        let Some(laid) = self.laid(ctx) else {
            return;
        };
        let room = self.room(ctx, self.banner(ctx).is_some());
        let next = match (self.stop, dir > 0) {
            (None, true) => laid.stops.iter().position(|(_, r)| laid.rows[*r].0 + laid.rows[*r].1.height > self.scroll),
            (None, false) => laid.stops.iter().rposition(|(_, r)| laid.rows[*r].0 < self.scroll + room),
            (Some(k), true) => (k + 1 < laid.stops.len()).then_some(k + 1),
            (Some(k), false) => k.checked_sub(1),
        };
        let near = |k: usize, top: f32| {
            let (y, row) = &laid.rows[laid.stops[k].1];
            *y < top + room + STEP && y + row.height > top - STEP
        };
        match next {
            Some(k) if near(k, self.scroll) => {
                self.stop = Some(k);
                self.reveal(&laid, laid.stops[k].1, room);
            }
            _ => {
                self.scroll += STEP * dir as f32;
                self.clamp(&laid, room);
                // A stop scrolled out of view lets go.
                if let Some(k) = self.stop
                    && !near(k, self.scroll)
                {
                    self.stop = None;
                }
            }
        }
    }

    fn set_tab(&mut self, tab: Tab, ctx: &Ctx) {
        if self.tab != tab {
            self.tab = tab;
            self.scroll = 0.0;
            self.stop = None;
        }
        if tab == Tab::Files && self.number.is_some_and(|n| !self.files.contains_key(&n)) {
            self.load_files(ctx);
        }
    }

    fn stop_at(&self, ctx: &Ctx) -> Option<Stop> {
        let laid = self.laid(ctx)?;
        self.stop.and_then(|k| laid.stops.get(k)).map(|(s, _)| s.clone())
    }

    /// ↩: what the selected stop opens.
    pub fn enter(&mut self, ctx: &Ctx) -> Reply {
        if self.detail().is_none() {
            return Reply::Handled;
        }
        match self.stop_at(ctx) {
            Some(Stop::Check { url: Some(url), .. }) => Reply::Command(Command::OpenUrl(url)),
            Some(Stop::File(path)) => self.open_file(path),
            Some(Stop::Thread { id, who, path, .. }) => self.compose(Target::Thread { id, who, path }),
            _ => Reply::Handled,
        }
    }

    /// ↩ on a changed file: the review, at that file.
    fn open_file(&mut self, path: String) -> Reply {
        self.open_review(Some(path))
    }

    /// The review of this pull request, over the whole window.
    fn open_review(&mut self, at: Option<String>) -> Reply {
        let Some(n) = self.number else {
            return Reply::Handled;
        };
        self.review = Some(at);
        self.typing = false;
        Reply::Push(Page::Detail(format!("{n}:review")))
    }

    /// The review asked for, once.
    pub fn take_review(&mut self) -> Option<Option<String>> {
        self.review.take()
    }

    /// The detail read, its row while it loads, the files read.
    pub fn detail_ref(&self) -> Option<&PullRequestDetail> {
        self.detail().map(|d| &**d)
    }

    pub fn summary(&self) -> Option<&PullRequest> {
        self.pr()
    }

    pub fn files_of(&self) -> Option<&PrFiles> {
        self.number.and_then(|n| self.files.get(&n))
    }

    /// Write a reply to `target`: its draft comes back if there is one.
    fn compose(&mut self, target: Target) -> Reply {
        if self.detail().is_none() {
            return Reply::Handled;
        }
        self.merge_focus = false;
        self.reply = Some(target);
        self.typing = true;
        self.clear_failed();
        Reply::Handled
    }

    /// Ask before merging; nothing while blocked. The dialog is for the
    /// head and the method it shows (`MergeAsk`), whatever is read after.
    fn ask_merge(&mut self) -> Reply {
        let Some(d) = self.detail() else {
            return Reply::Handled;
        };
        let mb = merge_box(d);
        let chosen = self.method.or(mb.default).unwrap_or(MergeMethod::Squash);
        let available = mb.methods.iter().any(|m| m.method == chosen && m.available);
        // The reply box hides the merge box: nothing to confirm from.
        if !d.summary.state.is_open() || mb.blocked || !available || self.merging_this() || d.head_sha.is_empty() || self.reply.is_some() {
            return Reply::Handled;
        }
        let ask = MergeAsk { number: d.summary.number, head: d.head_sha.clone(), method: chosen };
        let pr = &d.summary;
        let title = vec![Span::plain("Merge "), Span::mono(&format!("#{}", pr.number)), Span::plain("?")];
        let how = match chosen {
            MergeMethod::Squash => "Its commits are squashed into one on ",
            MergeMethod::Merge => "A merge commit joins its commits to ",
            MergeMethod::Rebase => "Its commits are rebased onto ",
        };
        let text = vec![
            Span::plain(&format!("“{}”. {how}", pr.title)),
            Span::mono(&pr.base),
            Span::plain(" on GitHub. This cannot be undone from NyX."),
        ];
        Reply::Confirm(Dialog::new(&ask.tag(), title, text, chosen.label(), Confirm::CmdEnter))
    }

    fn method_step(&mut self, by: isize) {
        let Some(d) = self.detail() else {
            return;
        };
        let mb = merge_box(d);
        let n = mb.methods.len() as isize;
        if n == 0 {
            return;
        }
        let chosen = self.method.or(mb.default).unwrap_or(MergeMethod::Squash);
        let at = mb.methods.iter().position(|m| m.method == chosen).unwrap_or(0) as isize;
        self.method = Some(mb.methods[(at + by).rem_euclid(n) as usize].method);
    }

    /// Forget why something failed, if it was on this pull request.
    fn clear_failed(&mut self) {
        if self.failed.as_ref().is_some_and(|f| Some(f.0) == self.number) {
            self.failed = None;
        }
    }

    fn fail(&mut self, n: u32, strong: &str, why: String) {
        self.failed = Some((n, strong.into(), why));
    }

    /// ⌘↩ or Send: the reply to this pull request's target, once; its
    /// answer says which pull request and target it was for.
    fn send(&mut self, ctx: &Ctx) -> Reply {
        let (Some(target), Some(gh), Some(d), Some(key)) = (self.reply.clone(), ctx.github.handle().cloned(), self.detail().cloned(), self.draft_key()) else {
            return Reply::Handled;
        };
        let Some(body) = self.draft().map(|a| a.text.trim().to_string()).filter(|t| !t.is_empty()) else {
            return Reply::Handled;
        };
        if !self.sending.insert(key.clone()) {
            return Reply::Handled;
        }
        self.clear_failed();
        let job = match target {
            Target::Comment => Job::new(WRITE_LANE, "pr-comment", move |_| Ok::<_, Error>((key.0, key.1.clone(), gh.comment(&d.summary.id, &body)))),
            Target::Thread { id, .. } => Job::new(WRITE_LANE, "pr-reply", move |_| Ok::<_, Error>((key.0, key.1.clone(), gh.reply(&id, &body)))),
        };
        ctx.run(job);
        Reply::Handled
    }

    fn field_key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        if m.cmd {
            let only = !m.shift && !m.alt && !m.ctrl;
            if *key == Key::Enter {
                return self.send(ctx);
            }
            let Some(d) = self.draft_mut() else {
                return Reply::Ignored;
            };
            match key {
                Key::Left => d.home(),
                Key::Right => d.end(),
                Key::Up => {
                    d.cursor = 0;
                    d.all = false;
                }
                Key::Down => {
                    d.cursor = d.text.len();
                    d.all = false;
                }
                Key::Backspace => d.delete_to_line_start(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("a") => d.select_all(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("v") => return Reply::Paste,
                Key::Char(c) if only && ["c", "x", "z"].iter().any(|k| c.eq_ignore_ascii_case(k)) => {}
                _ => return Reply::Ignored,
            }
            return Reply::Handled;
        }
        if *key == Key::Escape {
            // The draft stays for the next `r`.
            self.typing = false;
            if self.draft().is_none_or(TextArea::is_blank) {
                self.reply = None;
            }
            return Reply::Handled;
        }
        let Some(d) = self.draft_mut() else {
            return Reply::Handled;
        };
        match key {
            // Return is a new line: only ⌘↩ sends.
            Key::Enter => d.newline(),
            Key::Left => d.left(),
            Key::Right => d.right(),
            Key::Up => d.up(),
            Key::Down => d.down(),
            Key::Home => d.home(),
            Key::End => d.end(),
            Key::Backspace if m.alt => d.delete_word(),
            Key::Backspace => d.backspace(),
            Key::Delete => d.delete(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("a") => d.home(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("e") => d.end(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("u") => d.delete_to_line_start(),
            Key::Char(_) if m.ctrl => {}
            Key::Char(c) => d.insert(c),
            _ => {}
        }
        Reply::Handled
    }

    pub fn key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        if self.editing() {
            return self.field_key(key, m, ctx);
        }
        if m.cmd {
            if *key != Key::Enter || m.shift || m.alt || m.ctrl {
                return Reply::Ignored;
            }
            // While the reply box shows (its draft kept by Esc), ⌘↩ is its
            // Send, as its button says: the merge box is not even on
            // screen. Else ⌘↩ asks to merge; never plain Return.
            return if self.reply.is_some() { self.send(ctx) } else { self.ask_merge() };
        }
        if m.alt || m.ctrl {
            return Reply::Ignored;
        }
        if *key == Key::Char("R".into()) {
            return self.open_review(None);
        }
        let room = || self.room(ctx, self.banner(ctx).is_some());
        match key {
            Key::Left | Key::Right | Key::Tab if self.merge_focus => {
                self.method_step(if *key == Key::Left || (*key == Key::Tab && m.shift) { -1 } else { 1 });
                Reply::Handled
            }
            Key::Down => {
                self.step(1, ctx);
                Reply::Handled
            }
            Key::Up => {
                self.step(-1, ctx);
                Reply::Handled
            }
            Key::PageDown | Key::PageUp => {
                let r = room();
                self.scroll(if *key == Key::PageDown { r - STEP } else { STEP - r }, ctx);
                Reply::Handled
            }
            Key::Home => {
                self.scroll = 0.0;
                self.stop = None;
                Reply::Handled
            }
            Key::End => {
                self.scroll = f32::MAX;
                self.scroll(0.0, ctx);
                self.stop = None;
                Reply::Handled
            }
            Key::Char(c) => match c.as_str() {
                "j" => {
                    self.step(1, ctx);
                    Reply::Handled
                }
                "k" => {
                    self.step(-1, ctx);
                    Reply::Handled
                }
                " " => {
                    let r = room();
                    self.scroll(r - STEP, ctx);
                    Reply::Handled
                }
                "G" => self.key(&Key::End, Mods::default(), ctx),
                "]" | "[" => {
                    let at = self.tab.index() as isize + if c == "]" { 1 } else { -1 };
                    self.set_tab(Tab::ALL[at.rem_euclid(4) as usize], ctx);
                    Reply::Handled
                }
                "m" => {
                    self.merge_focus = !self.merge_focus && self.detail().is_some_and(|d| d.summary.state.is_open());
                    Reply::Handled
                }
                "r" => {
                    if self.detail().is_none() {
                        self.clear_failed();
                        self.load(ctx);
                        return Reply::Handled;
                    }
                    let target = match self.stop_at(ctx) {
                        Some(Stop::Thread { id, who, path, resolved: false }) => Target::Thread { id, who, path },
                        _ => Target::Comment,
                    };
                    self.compose(target)
                }
                "x" => self.resolve(ctx),
                "o" | "y" => {
                    let Some(url) = self.pr().map(|p| p.url.clone()) else {
                        return Reply::Handled;
                    };
                    Reply::Command(if c == "o" { Command::OpenUrl(url) } else { Command::Copy(url) })
                }
                _ => Reply::Ignored,
            },
            _ => Reply::Ignored,
        }
    }

    /// `x`: resolve the selected thread, or unresolve it; once while it is
    /// on its way.
    fn resolve(&mut self, ctx: &Ctx) -> Reply {
        let (Some(Stop::Thread { id, resolved, .. }), Some(gh), Some(n)) = (self.stop_at(ctx), ctx.github.handle().cloned(), self.number) else {
            return Reply::Handled;
        };
        if !self.resolving.insert(id.clone()) {
            return Reply::Handled;
        }
        self.clear_failed();
        ctx.run(Job::new(WRITE_LANE, "pr-resolve", move |_| Ok::<_, Error>((n, id.clone(), gh.resolve_thread(&id, !resolved)))));
        Reply::Handled
    }

    pub fn action(&mut self, index: u8, ctx: &Ctx) -> Reply {
        if self.detail().is_none() {
            // The notice's one button: back when not found, else Retry.
            return match &self.error {
                Some(Error::NotFound(_)) => Reply::Command(Command::Back),
                _ => {
                    self.load(ctx);
                    Reply::Handled
                }
            };
        }
        match index {
            BACK => Reply::Command(Command::Back),
            REVIEW => self.open_review(None),
            GITHUB => match self.pr() {
                Some(p) => Reply::Command(Command::OpenUrl(p.url.clone())),
                None => Reply::Handled,
            },
            i if (TAB..TAB + 4).contains(&i) => {
                self.set_tab(Tab::ALL[(i - TAB) as usize], ctx);
                Reply::Handled
            }
            i if (METHOD..METHOD + 3).contains(&i) => {
                if let Some(m) = self.detail().map(|d| merge_box(d)).and_then(|mb| mb.methods.get((i - METHOD) as usize).cloned())
                    && m.available
                {
                    self.method = Some(m.method);
                }
                self.merge_focus = true;
                Reply::Handled
            }
            MERGE => self.ask_merge(),
            SEND => self.send(ctx),
            FIELD => {
                self.typing = true;
                Reply::Handled
            }
            RETRY => {
                if self.files_error.as_ref().is_some_and(|e| Some(e.0) == self.number) {
                    self.files_error = None;
                    self.rev += 1;
                }
                self.load_files(ctx);
                Reply::Handled
            }
            screen::BANNER => {
                self.load(ctx);
                Reply::Handled
            }
            i if i >= ITEM => {
                self.stop = Some((i - ITEM) as usize);
                if let Some(laid) = self.laid(ctx) {
                    let room = self.room(ctx, self.banner(ctx).is_some());
                    if let Some(&(_, r)) = laid.stops.get((i - ITEM) as usize) {
                        self.reveal(&laid, r, room);
                    }
                }
                match self.stop_at(ctx) {
                    Some(Stop::Check { url: Some(_), .. } | Stop::File(_)) => self.enter(ctx),
                    _ => Reply::Handled,
                }
            }
            _ => Reply::Ignored,
        }
    }

    /// The merge dialog was confirmed: the pull request, head and method
    /// it showed are merged, or nothing is. A head that moved under the
    /// dialog (a push read since) is refused with a banner and read again:
    /// GitHub would merge it, and those commits were never shown.
    pub fn confirmed(&mut self, tag: &str, ctx: &Ctx) -> Reply {
        let Some(ask) = MergeAsk::parse(tag) else {
            return Reply::Handled;
        };
        let n = ask.number;
        if self.number != Some(n) || self.merging.contains(&n) {
            return Reply::Handled;
        }
        let Some(gh) = ctx.github.handle().cloned() else {
            self.fail(n, "Not merged.", "GitHub can't be reached from here now.".into());
            return Reply::Handled;
        };
        let Some(d) = self.details.get(&n).map(|l| Arc::clone(&l.detail)) else {
            return Reply::Handled;
        };
        if d.head_sha != ask.head {
            let short: String = d.head_sha.chars().take(7).collect();
            self.fail(n, "Not merged.", format!("#{n} has new commits since you asked (its head is {short} now). Look them over, then merge again."));
            self.load(ctx);
            return Reply::Handled;
        }
        let mb = merge_box(&d);
        if mb.blocked || !mb.methods.iter().any(|m| m.method == ask.method && m.available) {
            let why = if mb.message.is_empty() { format!("GitHub no longer allows {}.", ask.method.label().to_lowercase()) } else { mb.message.clone() };
            self.fail(n, "Not merged.", why);
            return Reply::Handled;
        }
        self.merging.insert(n);
        self.clear_failed();
        self.merge_focus = false;
        let mut opts = MergeOptions::new(ask.method);
        // GitHub refuses the merge if the branch moved since the dialog.
        opts.expected_head = Some(ask.head);
        ctx.run(Job::new(WRITE_LANE, "pr-merge", move |_| Ok::<_, Error>((n, gh.merge(&d.summary.id, d.head_ref_id.as_deref(), &opts)))).changing());
        Reply::Handled
    }

    pub fn done(&mut self, d: Done, ctx: &Ctx) -> Reply {
        match d.tag {
            "pr-detail" => {
                self.loading = false;
                match d.take::<(u32, PullRequestDetail)>() {
                    Ok((n, detail)) => {
                        // What was selected, found again by what it is: a
                        // thread or check added above it moves its index.
                        let before = if Some(n) == self.number { self.stop_at(ctx) } else { None };
                        self.details.insert(n, Loaded { detail: Arc::new(detail), at: SystemTime::now() });
                        self.rev += 1;
                        if Some(n) == self.number {
                            self.error = None;
                            self.stop = match (before, self.laid(ctx)) {
                                (Some(s), Some(laid)) => laid.stops.iter().position(|(t, _)| t.same(&s)),
                                _ => None,
                            };
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            "pr-files" => {
                self.rev += 1;
                match d.take::<(u32, PrFiles)>() {
                    Ok((n, f)) => {
                        self.files.insert(n, f);
                        if self.files_loading == Some(n) {
                            self.files_loading = None;
                        }
                        if self.files_error.as_ref().is_some_and(|e| e.0 == n) {
                            self.files_error = None;
                        }
                    }
                    // The read out was for this number: a read for another
                    // one asked after it is dropped by the worker.
                    Err(e) => {
                        if let Some(n) = self.files_loading.take() {
                            self.files_error = Some((n, e));
                        }
                    }
                }
            }
            "pr-merge" => match d.take::<(u32, Result<(), Error>)>() {
                Ok((n, r)) => {
                    self.merging.remove(&n);
                    match r {
                        Ok(()) => {
                            self.changed = true;
                            if Some(n) == self.number {
                                self.method = None;
                                self.load(ctx);
                            }
                        }
                        Err(e) => self.fail(n, "Merge failed.", e.to_string()),
                    }
                }
                Err(e) => {
                    // Not run: which one is not said; only one is ever out.
                    let mine = self.merging_this();
                    self.merging.clear();
                    if let (true, Some(n)) = (mine, self.number) {
                        self.fail(n, "Merge failed.", e.to_string());
                    }
                }
            },
            "pr-comment" | "pr-reply" => match d.take::<(u32, String, Result<(), Error>)>() {
                Ok((n, target, r)) => {
                    let key = (n, target);
                    self.sending.remove(&key);
                    match r {
                        Ok(()) => {
                            self.drafts.remove(&key);
                            // The field closes only if it is that reply, on
                            // that pull request.
                            if self.draft_key().as_ref() == Some(&key) {
                                self.reply = None;
                                self.typing = false;
                            }
                            self.changed = true;
                            if Some(n) == self.number {
                                self.load(ctx);
                            }
                        }
                        Err(e) => self.fail(n, "Not sent.", format!("{e}. The draft is kept.")),
                    }
                }
                Err(e) => {
                    let mine = self.sending_this();
                    self.sending.clear();
                    if let (true, Some(n)) = (mine, self.number) {
                        self.fail(n, "Not sent.", format!("{e}. The draft is kept."));
                    }
                }
            },
            "pr-resolve" => match d.take::<(u32, String, Result<(), Error>)>() {
                Ok((n, id, r)) => {
                    self.resolving.remove(&id);
                    match r {
                        Ok(()) if Some(n) == self.number => self.load(ctx),
                        Ok(()) => {}
                        Err(e) => self.fail(n, "Not changed.", e.to_string()),
                    }
                }
                Err(_) => self.resolving.clear(),
            },
            _ => return Reply::Ignored,
        }
        // Access lost on the way: the store checks again.
        if matches!(self.error, Some(ref e) if matches!(Access::of(e), Some(Access::NotSignedIn(_)) | Some(Access::GhMissing))) {
            ctx.github.refresh();
        }
        Reply::Handled
    }

    pub fn insert(&mut self, text: &str, _ctx: &Ctx) {
        if self.editing()
            && let Some(d) = self.draft_mut()
        {
            d.preedit.clear();
            d.insert(text);
        }
    }

    pub fn preedit(&mut self, text: String, _ctx: &Ctx) {
        if self.editing()
            && let Some(d) = self.draft_mut()
        {
            d.preedit = text;
        }
    }

    pub fn end_composition(&mut self) -> bool {
        match self.draft_mut() {
            Some(d) if !d.preedit.is_empty() => {
                d.preedit.clear();
                true
            }
            _ => false,
        }
    }

    pub fn leave_field(&mut self) {
        self.typing = false;
        if let Some(d) = self.draft_mut() {
            d.preedit.clear();
        }
    }
}

/// The hit of stop `k`: past what a `u8` holds, a stop is not clickable
/// (`j` and `k` still reach it).
fn item_hit(k: usize) -> Option<u8> {
    u8::try_from(k).ok().and_then(|k| ITEM.checked_add(k)).filter(|&h| h < u8::MAX)
}

fn note(icon: Icon, tone: Tone, text: &str) -> PullKind {
    PullKind::Note { icon, tone, text: text.into(), button: None }
}

/// The keys of a pull request's page, for the shortcuts sheet.
pub fn shortcuts() -> Vec<(Vec<String>, String)> {
    let k = |keys: &[&str], what: &str| (keys.iter().map(|s| s.to_string()).collect(), what.to_string());
    vec![
        k(&["j", "k"], "Scroll, stopping on checks, threads, commits and files"),
        k(&["[", "]"], "Previous / next tab"),
        k(&["↩"], "Open the check's page, review the file, or reply in the thread"),
        k(&["⇧R"], "Review the changes"),
        k(&["m"], "Go to merge box  (← → choose how)"),
        k(&["⌘↩"], "Merge (asks first)"),
        k(&["r"], "Reply  (⌘↩ sends, Esc keeps the draft)"),
        k(&["x"], "Resolve or unresolve the thread"),
        k(&["c"], "Check out branch"),
        k(&["o"], "Open on GitHub"),
        k(&["y"], "Copy link"),
    ]
}
