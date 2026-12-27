//! The Commits section: the history as a list with its graph, the ref
//! chips on the commits they point at, and the selected commit's detail
//! (its files and its diff) stacked under the list, so the graph stays in
//! view while a diff is read. ↩ gives the diff the keys; Esc gives them
//! back to the list.
//!
//! The log is read in pages on the worker: a first page, then more as the
//! selection or the view comes near the end, the graph's layout carried
//! from page to page by one `nyx_git::Graph`. Only the rows near the view
//! are made, so a history of 100,000 commits scrolls as one of 100. The
//! detail of the selected commit is read on its own lane, coalesced, so
//! holding `j` reads the commit it stops on, not every one it passed.

mod pointing;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nyx_git::{Commit, CommitDetail, Diff, DiffLimits, Error, FileChange, Graph, GraphRow, LogQuery, LogScope, RefKind, Status};

use super::diffpane::DiffPane;
use super::input::Input;
use super::list::Page;
use super::pointing::{Frame, Shown};
use super::screen::{self, Command, Ctx, Reply, Screen};
use super::shared::{self, short_sha as short};
use super::worker::{Done, INDEX, Job, READ};
use super::{BANNER, Key, Mods};
use crate::ui::git::commits::{self as cv, CommitRow, CommitsView, DetailBody, DetailView, FileLine, NameFieldView, PITCH, ROW_H, RefChip, RefStyle};
use crate::ui::git::diff::Part;
use crate::ui::git::graph::{self, GraphCell};
use crate::ui::git::{
    ActionView, BannerView, Body, ButtonKind, ButtonView, ChipStyle, ChipView, Hint, Icon, Inline, Lead, NoticeView, OneLine, RowView, ScreenView, Span, Status as Letter, Tone,
};

/// The lane of the log's pages, and of a commit's detail.
pub const LOG: &str = "log";
pub const COMMIT: &str = "commit";

/// The first page, and the most a later page or a read again takes. Pages
/// grow with the list (each as long as what is loaded), so a long history
/// is read in a few runs of `git log`, not hundreds.
pub const PAGE: usize = 200;
pub const MAX_PAGE: usize = 5_000;
pub const MAX_RELOAD: usize = 20_000;
/// More is read when the selection or the view's bottom is this many rows
/// from the end of what is loaded.
pub const NEAR_END: usize = 60;

/// What a click on the screen's buttons is (`Screen::action`); a file of
/// the detail is `ACT_FILE` and its index.
pub const ACT_NOTICE: u8 = 0;
pub const ACT_SCOPE: u8 = 1;
pub const ACT_COPY: u8 = 2;
pub const ACT_BRANCH: u8 = 3;
pub const ACT_TAG: u8 = 4;
pub const ACT_FIELD: u8 = 5;
/// The scope's ▾: the branch picker (`⇧B`).
pub const ACT_PICK: u8 = 6;
/// The commit's page: back to the list.
pub const ACT_BACK: u8 = 7;

/// The page that picks whose history the log shows.
pub const PICK: &str = "@branch";

fn is_pick(page: &Page) -> bool {
    matches!(page, Page::Detail(id) if id == PICK)
}

/// A choice of the branch picker.
#[derive(Clone, Debug, PartialEq)]
enum Choice {
    All,
    /// The current branch, whichever it is.
    Head,
    /// A local or remote branch by name.
    Rev(String, bool),
}
pub const ACT_FILE: u8 = 16;

/// The list's share of the height it and the detail have (in whole rows,
/// at least `LIST_MIN_ROWS`); with less than `DETAIL_MIN` points left under
/// it, the list takes it all and there is no detail.
pub const LIST_SHARE: f32 = 0.42;
pub const LIST_MIN_ROWS: usize = 4;
pub const DETAIL_MIN: f32 = 150.0;

/// The list's and the detail's heights in `avail` points: whole rows for
/// the list, the rest (the gap over the card included) for the detail.
pub fn split(avail: f32) -> (f32, f32) {
    let rows = ((avail * LIST_SHARE + super::ROW_GAP) / PITCH).floor().max(LIST_MIN_ROWS as f32);
    let list = (rows * PITCH - super::ROW_GAP).min(avail).max(0.0);
    let below = avail - list;
    if below < DETAIL_MIN { (avail.max(0.0), 0.0) } else { (list, below) }
}

/// The rows to make for a list scrolled to `top` with `room` points: a
/// view's worth either side, so a step or a page has its rows.
pub fn window(top: f32, room: f32, n: usize) -> (usize, usize) {
    let first = ((top - room) / PITCH).floor().max(0.0) as usize;
    let end = (((top + 2.0 * room) / PITCH).ceil().max(0.0) as usize + 1).min(n);
    (first.min(end), end)
}

fn time_of(secs: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs.max(0) as u64)
}

/// A commit's ref chips: HEAD, the current branch, other branches, remote
/// branches, tags (the order nyx-git gives them in).
pub fn chips(refs: &[nyx_git::RefLabel]) -> Vec<RefChip> {
    refs.iter()
        .map(|r| {
            let style = match r.kind {
                RefKind::Head => RefStyle::Head,
                RefKind::Branch if r.current => RefStyle::Current,
                RefKind::Branch => RefStyle::Branch,
                RefKind::RemoteBranch => RefStyle::Remote,
                RefKind::Tag => RefStyle::Tag,
            };
            RefChip { style, name: r.name.clone() }
        })
        .collect()
}

/// A file of the detail.
pub fn file_line(f: &FileChange) -> FileLine {
    let path = f.display_path();
    let (dir, name) = shared::split_path(&path);
    let (dir, name) = (dir.to_string(), name.to_string());
    let counts = if f.binary { None } else { Some(f.lines.map_or((0, 0), |l| (l.added, l.removed))) };
    FileLine { status: Letter::of(f.status), dir, name, counts }
}

/// One loaded commit and its row of the graph.
struct Entry {
    commit: Commit,
    graph: GraphRow,
}

/// The answer to a read of the log: for which list (`round`) and from where.
pub struct LogAnswer {
    round: u64,
    skip: usize,
    limit: usize,
    commits: Vec<Commit>,
}

/// The first read of the log, answering `commits` (tests of other
/// modules give it as the worker would).
#[cfg(test)]
impl LogAnswer {
    pub fn for_tests(commits: Vec<Commit>) -> LogAnswer {
        LogAnswer { round: 1, skip: 0, limit: PAGE, commits }
    }
}

/// The answer to a commit's detail.
pub struct DetailAnswer {
    sha: String,
    detail: CommitDetail,
}

/// What the name field makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameKind {
    Branch,
    Tag,
}

impl NameKind {
    fn word(self) -> &'static str {
        match self {
            NameKind::Branch => "branch",
            NameKind::Tag => "tag",
        }
    }

    fn tag(self) -> &'static str {
        match self {
            NameKind::Branch => "branch_here",
            NameKind::Tag => "tag_here",
        }
    }
}

/// The field of `b` and `t`: the name of a branch or tag to make at `sha`.
struct NameField {
    kind: NameKind,
    sha: String,
    input: Input,
    error: Option<String>,
    focused: bool,
    /// Asked; the answer has not come.
    busy: bool,
}

/// The selected commit's files and diff, once read.
#[derive(Default)]
struct Detail {
    sha: Option<String>,
    files: Option<Vec<FileChange>>,
    diff: Option<Arc<Diff>>,
    pane: Option<DiffPane>,
    error: Option<Error>,
}

/// What of the status means the log may be other when it changes: HEAD
/// and its branch, the upstream's place (a push or a pull moves it), the
/// last fetch (remote branches moved).
type Sig = (Option<String>, Option<String>, Option<(String, u32, u32, bool)>, Option<SystemTime>);

fn sig(st: &Status) -> Sig {
    let up = st.upstream.as_ref().map(|u| (u.name.clone(), u.ahead, u.behind, u.gone));
    (st.head.sha().map(str::to_string), st.head.branch().map(str::to_string), up, st.last_fetch)
}

#[derive(Default)]
pub struct Commits {
    /// Whose history: HEAD's, every branch's, or one branch's.
    scope: LogScope,
    /// The branches the picker lists, local then remote (remote ones
    /// flagged), once read; why they could not be.
    names: Option<Result<Vec<(String, bool)>, Error>>,
    /// Goes up with each read from the start: pages of an older list are
    /// dropped.
    round: u64,
    rows: Vec<Entry>,
    /// Row of each SHA loaded.
    index: HashMap<String, usize>,
    /// The layout after the last row, for the next page.
    graph: Graph,
    /// Most lanes a loaded row uses.
    widest: usize,
    /// Colour ids of HEAD's line and of the base branch's.
    head_color: Option<usize>,
    main_color: Option<usize>,
    /// The filter the rows are read with (or being read with).
    filter: String,
    /// The first answer came; a read from the start, a page, are out.
    loaded: bool,
    loading: bool,
    paging: bool,
    /// The last page was full: there may be more.
    more: bool,
    error: Option<Error>,
    sig: Option<Sig>,
    /// The base branch (`main`), whose line is blue.
    base: Option<String>,
    /// The selected commit, and how far the list was scrolled (kept for
    /// the page where the diff has the keys).
    selected: Option<String>,
    top: f32,
    detail: Detail,
    field: Option<NameField>,
    /// A word in the footer after `y` or a name made: its key and text.
    note: Option<(&'static str, String)>,
    /// The section was shown since the panel opened on this repository:
    /// the log is read only once it is, and kept up after.
    seen: bool,
    /// What the log shows changed while the section was not seen.
    dirty: bool,
    /// The branches were read again after a write to see whether the
    /// branch the log is of is still one.
    check_scope: bool,
    /// The rows are the log kept on disk from last time, shown while it
    /// is read.
    kept: bool,
    /// The log kept on disk was asked for, in this repository.
    kept_asked: bool,
    /// The first page last saved to disk, by its name: an unchanged one
    /// is not written again.
    saved: Option<(String, Vec<Commit>)>,
}

/// The name the first page of the log of `scope` is kept on disk under:
/// HEAD's and every branch's only (one branch's is picked for a moment).
fn kept_key(scope: &LogScope) -> Option<String> {
    match scope {
        LogScope::Head => Some("log-head".into()),
        LogScope::All => Some("log-all".into()),
        LogScope::Rev(_) => None,
    }
}

impl Commits {
    fn query(&self, skip: usize, limit: usize) -> LogQuery {
        let scope = self.scope.clone();
        let filter = (!self.filter.is_empty()).then(|| self.filter.clone());
        LogQuery { scope, skip, after: None, limit, filter }
    }

    /// Read the log from the start; with `keep`, as many rows as are loaded
    /// (the selection may be deep), else a first page.
    fn load(&mut self, ctx: &Ctx, keep: bool) {
        if ctx.repo.root.is_none() {
            return;
        }
        self.round += 1;
        self.loading = true;
        self.paging = false;
        let limit = if keep { self.rows.len().clamp(PAGE, MAX_RELOAD) } else { PAGE };
        let (q, round) = (self.query(0, limit), self.round);
        ctx.run(Job::on_repo(LOG, "log", move |r| r.log(&q).map(|commits| LogAnswer { round, skip: 0, limit, commits })).coalesced());
        // The first time in a repository, the log as it was last time
        // shows while it is read.
        if !self.loaded
            && self.filter.is_empty()
            && !std::mem::replace(&mut self.kept_asked, true)
            && let Some(job) = kept_key(&self.scope).and_then(|k| shared::load_local::<Vec<Commit>>(ctx.repo.root.as_deref(), ctx.github.local(), "log-kept", k))
        {
            ctx.run(job);
        }
    }

    /// Keep `commits`, the first rows of the log just read from the
    /// start, on disk for the next time.
    fn keep(&mut self, commits: &[Commit], ctx: &Ctx) {
        let Some(key) = kept_key(&self.scope).filter(|_| self.filter.is_empty()) else {
            return;
        };
        let first = &commits[..commits.len().min(PAGE)];
        if self.saved.as_ref().is_some_and(|(k, c)| *k == key && c.as_slice() == first) {
            return;
        }
        if let Some(job) = shared::save_local(ctx.repo.root.as_deref(), ctx.github.local(), key.clone(), first.to_vec()) {
            self.saved = Some((key, first.to_vec()));
            ctx.run(job);
        }
    }

    /// Read the next page, unless one is out or there is no more.
    fn load_page(&mut self, ctx: &Ctx) {
        if !self.loaded || self.loading || self.paging || !self.more {
            return;
        }
        self.paging = true;
        let skip = self.rows.len();
        let limit = skip.clamp(PAGE, MAX_PAGE);
        let (q, round) = (self.query(skip, limit), self.round);
        ctx.run(Job::on_repo(LOG, "log_page", move |r| r.log(&q).map(|commits| LogAnswer { round, skip, limit, commits })));
    }

    /// Put `commits` in the list, after what is there or in its place.
    fn take(&mut self, commits: Vec<Commit>, append: bool) {
        if !append {
            self.rows.clear();
            self.index.clear();
            self.graph = Graph::new();
            self.widest = 0;
        }
        self.rows.reserve(commits.len());
        for mut c in commits {
            if self.index.contains_key(&c.sha) {
                continue;
            }
            // The list never shows the body; the detail reads it again.
            c.body = String::new();
            let row = self.graph.row(&c.sha, &c.parents);
            self.widest = self.widest.max(row.width);
            self.index.insert(c.sha.clone(), self.rows.len());
            self.rows.push(Entry { commit: c, graph: row });
        }
        self.colors();
    }

    /// Which lines are HEAD's and the base branch's.
    fn colors(&mut self) {
        let has = |e: &&Entry, f: &dyn Fn(&nyx_git::RefLabel) -> bool| e.commit.refs.iter().any(f);
        self.head_color = self.rows.iter().find(|e| has(e, &|r| r.kind == RefKind::Head)).map(|e| e.graph.color);
        self.main_color = self.base.as_deref().and_then(|b| {
            let is_base = |r: &nyx_git::RefLabel| match r.kind {
                RefKind::Branch => r.name == b,
                RefKind::RemoteBranch => r.name.split_once('/').is_some_and(|(_, n)| n == b),
                _ => false,
            };
            self.rows.iter().find(|e| has(e, &is_base)).map(|e| e.graph.color)
        });
    }

    fn palette(&self, id: usize) -> usize {
        graph::palette(id, self.head_color, self.main_color)
    }

    /// The commit of row `row`, or of the page's id.
    fn target(&self, page: &Page, row: Option<usize>) -> Option<&Commit> {
        let at = match page {
            Page::Detail(sha) => self.index.get(sha).copied(),
            Page::List => row.or_else(|| self.selected.as_ref().and_then(|s| self.index.get(s).copied())),
        };
        at.and_then(|i| self.rows.get(i)).map(|e| &e.commit)
    }

    /// Row `row` is selected: its detail is read, unless it is shown.
    fn select(&mut self, row: usize, ctx: &Ctx) {
        let Some(sha) = self.rows.get(row).map(|e| e.commit.sha.clone()) else {
            return;
        };
        if self.selected.as_deref() != Some(&sha) {
            self.selected = Some(sha);
            self.note = None;
            if self.field.as_ref().is_some_and(|f| !f.busy) {
                self.field = None;
            }
        }
        if self.detail.sha != self.selected {
            self.load_detail(ctx);
        }
    }

    /// Read the selected commit's files and diff.
    fn load_detail(&mut self, ctx: &Ctx) {
        let Some(sha) = self.selected.clone() else {
            return;
        };
        self.detail = Detail { sha: Some(sha.clone()), ..Detail::default() };
        ctx.run(Job::on_repo(COMMIT, "commit_detail", move |r| r.commit_detail(&sha, DiffLimits::default()).map(|detail| DetailAnswer { sha, detail })).coalesced());
    }

    /// The list's and the detail's heights for the page as drawn now.
    fn split(&self, ctx: &Ctx) -> (f32, f32) {
        let banner = if self.banner().is_some() { super::BANNER_H + super::GAP } else { 0.0 };
        let avail = (ctx.room - super::FILTER_H - super::GAP - banner).max(0.0);
        let (list, below) = split(avail);
        // A filter's few results: the card right under them, not under a
        // blank stretch of list.
        let need = self.rows.len() as f32 * PITCH - super::ROW_GAP;
        if !self.filter.is_empty() && below > 0.0 && !self.rows.is_empty() && need < list { (need, avail - need) } else { (list, below) }
    }

    /// Rows the detail's file list takes.
    fn file_rows(&self) -> usize {
        self.detail.files.as_ref().map_or(0, |f| {
            let (shown, more) = cv::file_rows(f.len());
            shown + usize::from(more > 0)
        })
    }

    /// The diff part's width and height.
    fn diff_size(&self, ctx: &Ctx) -> (f32, f32) {
        let below = self.split(ctx).1;
        let (field, error) = self.field.as_ref().map_or((false, false), |f| (true, f.error.is_some()));
        cv::diff_size(ctx.width, below, self.file_rows(), field, error)
    }

    /// The file of the list whose diff is at the top of the diff part.
    fn current_file(&self, w: f32, mono: f32) -> Option<usize> {
        let (pane, diff, files) = (self.detail.pane.as_ref()?, self.detail.diff.as_ref()?, self.detail.files.as_ref()?);
        let l = pane.layout(w, mono);
        let i = l.tops.partition_point(|&t| t <= pane.top + 0.5).checked_sub(1)?;
        let f = diff.files.get(l.rows.get(i)?.file)?;
        let path = f.new_path.as_ref().or(f.old_path.as_ref())?;
        files.iter().position(|c| &c.path == path)
    }

    /// Scroll the diff to file `i` of the list.
    fn show_file(&mut self, i: usize, ctx: &Ctx) {
        let (w, h) = self.diff_size(ctx);
        let (Some(files), Some(diff)) = (self.detail.files.as_ref(), self.detail.diff.as_ref()) else {
            return;
        };
        let Some(path) = files.get(i).map(|f| f.path.clone()) else {
            return;
        };
        let at = diff.files.iter().position(|f| f.new_path.as_ref() == Some(&path) || f.old_path.as_ref() == Some(&path)).unwrap_or(i);
        if let Some(pane) = self.detail.pane.as_mut() {
            let l = pane.layout(w, ctx.mono);
            if let Some(k) = l.rows.iter().position(|r| r.file == at && r.part == Part::File) {
                pane.top = l.clamp(l.tops[k], h);
            }
        }
    }

    fn banner(&self) -> Option<BannerView> {
        let e = self.error.as_ref().filter(|_| self.loaded)?;
        let retry = ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: Some("r".into()), disabled: false };
        Some(BannerView { strong: "Could not read the history.".into(), text: format!("{e} Showing what was read before."), action: Some(retry) })
    }

    /// What the scope button says for the current branch.
    fn branch_name(ctx: &Ctx) -> String {
        match ctx.git.status.as_ref().map(|s| &s.head) {
            Some(nyx_git::Head::Branch { name, .. }) => name.clone(),
            Some(nyx_git::Head::Detached { sha }) => format!("HEAD {}", short(sha)),
            None => ctx.repo.branch.clone().unwrap_or_else(|| "HEAD".into()),
        }
    }

    /// `a`: every branch, or back to the current one.
    fn toggle_scope(&mut self, ctx: &Ctx) -> Reply {
        let to = if self.scope == LogScope::All { LogScope::Head } else { LogScope::All };
        self.set_scope(to, ctx);
        Reply::Handled
    }

    fn set_scope(&mut self, to: LogScope, ctx: &Ctx) {
        if self.scope != to {
            self.scope = to;
            self.load(ctx, false);
        }
    }

    /// What the scope button says: "All branches", the current branch, or
    /// the branch picked.
    fn scope_label(&self, ctx: &Ctx) -> String {
        match &self.scope {
            LogScope::All => "All branches".into(),
            LogScope::Head => Self::branch_name(ctx),
            LogScope::Rev(r) => r.clone(),
        }
    }

    /// `⇧B`, the ▾: the picker, its branches read again.
    fn open_pick(&mut self, ctx: &Ctx) -> Reply {
        self.read_names(ctx);
        Reply::Push(Page::Detail(PICK.into()))
    }

    /// Read the branches the picker lists (again).
    fn read_names(&mut self, ctx: &Ctx) {
        if self.names.as_ref().is_none_or(|n| n.is_err()) {
            self.names = None;
        }
        ctx.run(
            Job::on_repo(READ, "scope_branches", |r| {
                let b = r.branches(super::shared::epoch(SystemTime::now()))?;
                let local = b.local.into_iter().map(|b| (b.name, false));
                let remote = b.remotes.into_iter().flat_map(|r| r.branches).map(|b| (b.name(), true));
                Ok(local.chain(remote).collect::<Vec<_>>())
            })
            .coalesced(),
        );
    }

    /// The picker's choices that hold `filter`: every branch, the current
    /// one, then the others, local before remote.
    fn choices(&self, filter: &str, ctx: &Ctx) -> Vec<Choice> {
        let f = filter.trim().to_lowercase();
        let holds = |s: &str| f.is_empty() || s.to_lowercase().contains(&f);
        let current = ctx.git.status.as_ref().and_then(|s| s.head.branch().map(str::to_string));
        let mut v = Vec::new();
        if holds("All branches") {
            v.push(Choice::All);
        }
        if holds(&Self::branch_name(ctx)) {
            v.push(Choice::Head);
        }
        if let Some(Ok(names)) = &self.names {
            v.extend(names.iter().filter(|(n, remote)| (*remote || current.as_deref() != Some(n)) && holds(n)).map(|(n, remote)| Choice::Rev(n.clone(), *remote)));
        }
        v
    }

    /// The picker's page: its rows, or why there are none.
    fn pick_view(&self, ctx: &Ctx) -> ScreenView {
        let footer = vec![Hint::new(&["j", "k"], "move"), Hint::new(&["↩"], "show its history"), Hint::new(&["/"], "filter"), Hint::new(&["Esc"], "back")];
        let mut v = ScreenView { filter: Some("Filter branches".into()), footer, ..ScreenView::default() };
        let rows: Vec<RowView> = self
            .choices(ctx.filter, ctx)
            .into_iter()
            .map(|c| {
                let (name, word) = match &c {
                    Choice::All => ("All branches".to_string(), None),
                    Choice::Head => (Self::branch_name(ctx), Some("current")),
                    Choice::Rev(n, remote) => (n.clone(), remote.then_some("remote")),
                };
                let on = match (&c, &self.scope) {
                    (Choice::All, LogScope::All) | (Choice::Head, LogScope::Head) => true,
                    (Choice::Rev(n, _), LogScope::Rev(r)) => n == r,
                    _ => false,
                };
                let mut right = Vec::new();
                match word {
                    Some("current") => right.push(Inline::Chip(super::branches::current_chip())),
                    Some(w) => right.push(Inline::Chip(ChipView { text: w.into(), style: ChipStyle::Pill, tone: Tone::Dim, ..ChipView::default() })),
                    None => {}
                }
                if on {
                    right.push(Inline::Chip(ChipView { text: "shown".into(), style: ChipStyle::Pill, tone: Tone::Blue, icon: Some(Icon::Check), ..ChipView::default() }));
                }
                let text = if c == Choice::All { vec![Span::plain(&name)] } else { vec![Span::mono(&name)] };
                RowView::One(OneLine { lead: Lead::None, text, right, hints: vec![Hint::new(&["↩"], "show")], keep_last: true, buttons: Vec::new() })
            })
            .collect();
        v.body = match &self.names {
            Some(Err(e)) if rows.len() <= 2 && ctx.filter.trim().is_empty() => {
                v.banner = Some(BannerView { strong: "Could not read the branches.".into(), text: e.to_string(), action: Some(ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: Some("r".into()), disabled: false }) });
                Body::Rows(rows)
            }
            None if rows.len() <= 2 => screen::loading("Reading branches…", Icon::Branch),
            _ if rows.is_empty() => {
                let text = vec![Span::plain("No branch has “"), Span::mono(ctx.filter.trim()), Span::plain("” in its name.")];
                screen::empty(Icon::Search, Tone::Text2, "No branches match", text, Vec::new())
            }
            _ => Body::Rows(rows),
        };
        v
    }

    /// ↩ on the picker's row `row`: the log of that choice, back on the
    /// list.
    fn pick(&mut self, row: Option<usize>, ctx: &Ctx) -> Reply {
        let Some(c) = row.and_then(|r| self.choices(ctx.filter, ctx).into_iter().nth(r)) else {
            return Reply::Handled;
        };
        let to = match c {
            Choice::All => LogScope::All,
            Choice::Head => LogScope::Head,
            Choice::Rev(n, _) => LogScope::Rev(n),
        };
        self.set_scope(to, ctx);
        Reply::Command(Command::Back)
    }

    fn copy(&mut self, sha: String) -> Reply {
        self.note = Some(("y", format!("copied {}", short(&sha))));
        Reply::Command(Command::Copy(sha))
    }

    fn open_field(&mut self, kind: NameKind, sha: String) -> Reply {
        if self.field.as_ref().is_some_and(|f| f.busy) {
            return Reply::Handled;
        }
        self.note = None;
        self.field = Some(NameField { kind, sha, input: Input::default(), error: None, focused: true, busy: false });
        Reply::Handled
    }

    /// ↩ in the name field: make the branch (not checked out) or the tag.
    fn submit(&mut self, ctx: &Ctx) {
        let Some(f) = self.field.as_mut().filter(|f| !f.busy) else {
            return;
        };
        let name = f.input.text.trim().to_string();
        if name.is_empty() {
            f.error = Some(format!("Type the new {}’s name", f.kind.word()));
            return;
        }
        f.busy = true;
        f.error = None;
        let (sha, kind) = (f.sha.clone(), f.kind);
        let job = match kind {
            NameKind::Branch => Job::on_repo(INDEX, kind.tag(), move |r| r.create_branch(&name, Some(&sha), false)),
            NameKind::Tag => Job::on_repo(INDEX, kind.tag(), move |r| r.create_tag(&name, &sha, None)),
        };
        ctx.run(job.changing());
    }

    /// A key while the name field has the keys.
    fn field_key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        let Some(f) = self.field.as_mut() else {
            return Reply::Ignored;
        };
        let input = &mut f.input;
        if m.cmd {
            let only = !m.shift && !m.alt && !m.ctrl;
            match key {
                Key::Left => input.home(),
                Key::Right => input.end(),
                Key::Backspace => input.delete_to_start(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("a") => input.select_all(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("v") => return Reply::Paste,
                // Editing keys stay with the field.
                Key::Char(c) if only && ["c", "x", "z"].iter().any(|k| c.eq_ignore_ascii_case(k)) => {}
                _ => return Reply::Ignored,
            }
            f.error = None;
            return Reply::Handled;
        }
        match key {
            Key::Escape => {
                if !f.busy {
                    self.field = None;
                }
                return Reply::Handled;
            }
            Key::Enter => {
                self.submit(ctx);
                return Reply::Handled;
            }
            Key::Left => input.left(),
            Key::Right => input.right(),
            Key::Home | Key::Up => input.home(),
            Key::End | Key::Down => input.end(),
            Key::Backspace if m.alt => input.delete_word(),
            Key::Backspace => input.backspace(),
            Key::Delete => input.delete(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("a") => input.home(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("e") => input.end(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("u") => input.delete_to_start(),
            Key::Char(c) if !m.ctrl && !f.busy => input.insert(c),
            _ => return Reply::Handled,
        }
        f.error = None;
        Reply::Handled
    }

    fn footer(&self, page: &Page) -> Vec<Hint> {
        if self.field.as_ref().is_some_and(|f| f.focused) {
            let word = self.field.as_ref().map_or("create", |f| if f.kind == NameKind::Branch { "make the branch" } else { "make the tag" });
            return vec![Hint::new(&["↩"], word), Hint::new(&["Esc"], "cancel")];
        }
        let mut v = match page {
            Page::List => vec![
                Hint::new(&["j", "k"], "move"),
                Hint::new(&["↩"], "show diff"),
                Hint::new(&["y"], "copy SHA"),
                Hint::new(&["b"], "branch here"),
                Hint::new(&["/"], "search"),
                Hint::new(&["Esc"], "back"),
            ],
            Page::Detail(_) => vec![
                Hint::new(&["j", "k"], "scroll"),
                Hint::new(&["y"], "copy SHA"),
                Hint::new(&["b"], "branch here"),
                Hint::new(&["t"], "tag here"),
                Hint::new(&["Esc"], "back to the list"),
            ],
        };
        if let Some((key, word)) = &self.note {
            v.insert(0, Hint::new(&[key], word));
        }
        v
    }

    /// Row `i` as drawn, with the graph or without.
    fn row(&self, i: usize, with_graph: bool, now: SystemTime) -> CommitRow {
        let e = &self.rows[i];
        let c = &e.commit;
        let graph = with_graph.then(|| GraphCell {
            lane: e.graph.lane,
            color: self.palette(e.graph.color),
            merge: e.graph.merge,
            head: c.refs.iter().any(|r| r.kind == RefKind::Head),
            edges: e.graph.edges.iter().map(|d| (d.from, d.to, self.palette(d.color))).collect(),
        });
        CommitRow {
            graph,
            refs: chips(&c.refs),
            subject: c.subject.clone(),
            merge: c.is_merge(),
            author: c.author_name.clone(),
            sha: c.short_sha.clone(),
            age: shared::short_secs(shared::age(time_of(c.author_time), now)),
        }
    }

    /// The detail of the selected commit, `below` points under the list.
    fn detail_view(&self, page: &Page, ctx: &Ctx, below: f32) -> Option<DetailView> {
        let sha = self.selected.as_ref()?;
        let c = &self.rows.get(*self.index.get(sha)?)?.commit;
        let mine = self.detail.sha.as_ref() == Some(sha);
        let files = self.detail.files.as_ref().filter(|_| mine);
        let (shown, more) = files.map_or((0, 0), |f| cv::file_rows(f.len()));
        let (added, removed) = files.map_or((0, 0), |f| f.iter().filter_map(|f| f.lines).fold((0, 0), |(a, r), l| (a + l.added, r + l.removed)));
        let summary = files.map_or_else(String::new, |f| format!("{} file{}", f.len(), if f.len() == 1 { "" } else { "s" }));
        let field = self.field.as_ref().map(|f| {
            let placeholder = match f.kind {
                NameKind::Branch => format!("New branch at {} (it is not checked out)", short(&f.sha)),
                NameKind::Tag => format!("New tag at {}", short(&f.sha)),
            };
            let error = if f.busy { Some(format!("Making the {}…", f.kind.word())) } else { f.error.clone() };
            NameFieldView { input: f.input.view(f.focused, &placeholder), error, action: ACT_FIELD }
        });
        let error = field.as_ref().is_some_and(|f| f.error.is_some());
        let rows = shown + usize::from(more > 0);
        let (w, h) = cv::diff_size(ctx.width, below, rows, field.is_some(), error);
        let body = match (&self.detail.error, &self.detail.pane) {
            (Some(e), _) if mine => DetailBody::Failed(format!("Could not read the commit: {e}")),
            // A merge's diff is against its first parent.
            (_, Some(p)) if mine && p.is_empty() && c.is_merge() => DetailBody::Empty("No changes against the first parent".into()),
            (_, Some(p)) if mine && p.is_empty() => DetailBody::Empty("No changes in this commit".into()),
            (_, Some(p)) if mine => DetailBody::Diff(p.view(w, h, ctx.mono)),
            _ => DetailBody::Loading,
        };
        let ghost = |label: &str, icon: Option<Icon>, keys: &str, action: u8| ActionView {
            button: ButtonView { label: label.into(), kind: ButtonKind::Ghost, icon, keys: Some(keys.into()), disabled: false },
            action,
        };
        Some(DetailView {
            subject: c.subject.clone(),
            buttons: vec![ghost("Copy SHA", None, "y", ACT_COPY), ghost("Branch here", Some(Icon::Branch), "b", ACT_BRANCH)],
            author: c.author_name.clone(),
            when: format!("committed {}", shared::ago(shared::age(time_of(c.author_time), ctx.now))),
            sha: c.short_sha.clone(),
            parents: cv::parents_text(&c.parents),
            summary,
            added,
            removed,
            files: files.map_or_else(Vec::new, |f| f[..shown].iter().map(file_line).collect()),
            more,
            file_action: ACT_FILE,
            current: if mine { self.current_file(w, ctx.mono).filter(|&i| i < shown) } else { None },
            field,
            body,
            focused: *page != Page::List,
        })
    }

    /// The list and the detail.
    fn split_view(&self, page: &Page, ctx: &Ctx) -> ScreenView {
        let back = matches!(page, Page::Detail(_)).then(|| screen::back_button("← Commits", ACT_BACK));
        let mut v = ScreenView { filter: Some("Message, author or SHA".into()), banner: self.banner(), footer: self.footer(page), stale: self.loading || self.kept, back, ..ScreenView::default() };
        let (list_h, below) = self.split(ctx);
        let on_list = *page == Page::List;
        let top = if on_list { ctx.top } else { self.top };
        let n = self.rows.len();
        let (first, end) = window(top, list_h, n);
        // The graph column is as wide as the lanes of the rows in view: a
        // linear stretch of history has no empty lanes beside it.
        let end_seen = (((top + list_h) / PITCH).ceil().max(1.0) as usize).min(n);
        let seen = ((top / PITCH).floor().max(0.0) as usize).min(end_seen.saturating_sub(1))..end_seen;
        let in_view = self.rows.get(seen).map_or(0, |r| r.iter().map(|e| e.graph.width).max().unwrap_or(0));
        let lanes = if self.filter.is_empty() { in_view.min(self.widest).min(graph::lanes_in(ctx.width * 0.4)) } else { 0 };
        let rows = (first..end).map(|i| self.row(i, lanes > 0, ctx.now)).collect();
        let selected = self.selected.as_ref().and_then(|s| self.index.get(s).copied());
        let empty = (n == 0).then(|| {
            let scope = if self.scope == LogScope::All { "any branch".to_string() } else { self.scope_label(ctx) };
            let text = vec![Span::plain("No commit on "), Span::mono(&scope), Span::plain(" has “"), Span::mono(&self.filter), Span::plain("” in its message, author or SHA.")];
            NoticeView { icon: Icon::Search, tone: Tone::Text2, title: "No commits match".into(), text, actions: Vec::new(), note: Vec::new() }
        });
        let scope = ActionView { button: cv::scope_button(&self.scope_label(ctx)), action: ACT_SCOPE };
        let pick = ActionView { button: cv::pick_button(), action: ACT_PICK };
        let detail = if below > 0.0 { self.detail_view(page, ctx, below) } else { None };
        v.body = Body::Commits(Box::new(CommitsView {
            scope,
            pick,
            heights: vec![ROW_H; n],
            stops: vec![true; n],
            first,
            rows,
            lanes,
            empty,
            below,
            list_keys: on_list,
            selected: if on_list { None } else { selected },
            top: (!on_list).then_some(self.top),
            detail,
        }));
        v
    }
}

impl Screen for Commits {
    fn diff(&self, _page: &Page, frame: &Frame, ctx: &Ctx) -> Option<Shown> {
        self.shown_diff(frame, ctx)
    }

    fn view(&self, page: &Page, ctx: &Ctx) -> ScreenView {
        if is_pick(page) && ctx.repo.root.is_some() {
            return self.pick_view(ctx);
        }
        let repo = ctx.repo;
        let body = if repo.dir.is_none() {
            screen::loading("Reading commits…", Icon::Commit)
        } else if repo.root.is_none() {
            screen::not_a_repo(&repo.shown_dir())
        } else if !self.loaded {
            match &self.error {
                Some(Error::GitMissing) => screen::git_missing(),
                Some(e) => screen::read_failed(&e.to_string()),
                None => screen::loading("Reading commits…", Icon::Commit),
            }
        } else if self.rows.is_empty() && self.filter.is_empty() {
            let text = vec![Span::plain("This repository has no commits yet. Stage files and commit them in the Overview ("), Span::mono("g o"), Span::plain(").")];
            screen::empty(Icon::Commit, Tone::Text2, "No commits yet", text, Vec::new())
        } else {
            return self.split_view(page, ctx);
        };
        ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() }
    }

    fn own_filter(&self, page: &Page) -> bool {
        is_pick(page)
    }

    /// The branch picker's rows are chosen by one click.
    fn click_chooses(&self, page: &Page, _row: usize) -> bool {
        is_pick(page)
    }

    fn enter(&mut self, page: &Page, row: Option<usize>, ctx: &Ctx) -> Reply {
        if is_pick(page) { self.pick(row, ctx) } else { Reply::Ignored }
    }

    fn open(&mut self, page: &Page, row: usize, ctx: &Ctx) -> Option<Page> {
        if *page != Page::List || self.split(ctx).1 <= 0.0 {
            return None;
        }
        self.top = ctx.top;
        self.select(row, ctx);
        self.selected.clone().map(Page::Detail)
    }

    fn key(&mut self, page: &Page, row: Option<usize>, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        if self.field.as_ref().is_some_and(|f| f.focused) {
            return self.field_key(key, m, ctx);
        }
        let repo = ctx.repo;
        if repo.root.is_none() {
            return match key {
                Key::Enter if m.cmd && !m.shift && !m.alt && !m.ctrl && repo.dir.is_some() => Reply::Command(Command::InitRepo),
                _ => Reply::Ignored,
            };
        }
        if m.cmd || m.ctrl || m.alt {
            return Reply::Ignored;
        }
        if is_pick(page) {
            if *key == Key::Char("r".into()) {
                self.read_names(ctx);
            }
            return Reply::Handled;
        }
        if let Page::Detail(_) = page {
            let (w, h) = self.diff_size(ctx);
            if let Some(p) = self.detail.pane.as_mut()
                && p.key(key, m, w, h, ctx.mono)
            {
                return Reply::Handled;
            }
        }
        let Key::Char(c) = key else {
            return Reply::Handled;
        };
        let sha = self.target(page, row).map(|c| c.sha.clone());
        match (c.as_str(), sha) {
            ("y", Some(sha)) => self.copy(sha),
            ("b", Some(sha)) => self.open_field(NameKind::Branch, sha),
            ("t", Some(sha)) => self.open_field(NameKind::Tag, sha),
            ("a", _) => self.toggle_scope(ctx),
            ("B", _) => self.open_pick(ctx),
            ("r", _) => {
                self.error = None;
                self.load(ctx, true);
                if self.detail.error.is_some() || self.detail.pane.is_none() {
                    self.load_detail(ctx);
                }
                Reply::Command(Command::Retry)
            }
            _ => Reply::Handled,
        }
    }

    fn action(&mut self, page: &Page, index: u8, ctx: &Ctx) -> Reply {
        if ctx.repo.root.is_none() {
            return if index == ACT_NOTICE && ctx.repo.dir.is_some() { Reply::Command(Command::InitRepo) } else { Reply::Ignored };
        }
        if is_pick(page) {
            // The banner's Retry: the branches read again.
            if index == BANNER {
                self.read_names(ctx);
            }
            return Reply::Handled;
        }
        if index == ACT_BACK {
            return Reply::Command(Command::Back);
        }
        let sha = self.target(page, None).map(|c| c.sha.clone());
        match (index, sha) {
            (BANNER, _) | (ACT_NOTICE, _) => {
                self.error = None;
                self.load(ctx, true);
                Reply::Handled
            }
            (ACT_SCOPE, _) => self.toggle_scope(ctx),
            (ACT_PICK, _) => self.open_pick(ctx),
            (ACT_COPY, Some(sha)) => self.copy(sha),
            (ACT_BRANCH, Some(sha)) => self.open_field(NameKind::Branch, sha),
            (ACT_TAG, Some(sha)) => self.open_field(NameKind::Tag, sha),
            (ACT_FIELD, _) => {
                if let Some(f) = self.field.as_mut() {
                    f.focused = true;
                }
                Reply::Handled
            }
            (i, _) if i >= ACT_FILE => {
                self.show_file(usize::from(i - ACT_FILE), ctx);
                Reply::Handled
            }
            _ => Reply::Ignored,
        }
    }

    fn done(&mut self, done: Done, ctx: &Ctx) -> Reply {
        match done.tag {
            "scope_branches" => {
                let names = done.take::<Vec<(String, bool)>>();
                // The branch the log is of was deleted or renamed: the log
                // goes back to HEAD's rather than show an error.
                if std::mem::take(&mut self.check_scope)
                    && let (LogScope::Rev(r), Some(Ok(old)), Ok(new)) = (&self.scope, &self.names, &names)
                    && old.iter().any(|(b, _)| b == r)
                    && !new.iter().any(|(b, _)| b == r)
                {
                    self.note = Some(("⇧B", format!("{r} is gone: showing {}", Self::branch_name(ctx))));
                    self.names = Some(names);
                    self.set_scope(LogScope::Head, ctx);
                    return Reply::Handled;
                }
                self.names = Some(names);
                Reply::Handled
            }
            // From disk: only until the log is read, and for the scope
            // shown.
            "log-kept" => {
                if let Ok(Some(c)) = done.take::<Option<nyx_git::github::Cached<Vec<Commit>>>>()
                    && !self.loaded
                    && self.rows.is_empty()
                    && self.filter.is_empty()
                {
                    self.take(c.value, false);
                    self.loaded = true;
                    self.kept = true;
                    self.more = false;
                }
                Reply::Handled
            }
            "local-save" => Reply::Handled,
            "log" | "log_page" => {
                let page = done.tag == "log_page";
                let a = match done.take::<LogAnswer>() {
                    Ok(a) => a,
                    Err(e) => {
                        if page {
                            self.paging = false;
                        } else {
                            self.loading = false;
                        }
                        self.error = Some(e);
                        return Reply::Handled;
                    }
                };
                // An answer for a list read since from the start, or for a
                // page that is not the next one, is dropped.
                if a.round != self.round || (page && a.skip != self.rows.len()) {
                    return Reply::Handled;
                }
                self.error = None;
                self.more = a.commits.len() >= a.limit;
                if page {
                    self.paging = false;
                    self.take(a.commits, true);
                    return Reply::Handled;
                }
                self.loading = false;
                self.loaded = true;
                self.kept = false;
                self.keep(&a.commits, ctx);
                self.take(a.commits, false);
                // The selection stays on its commit, else the first row.
                let at = self.selected.as_ref().and_then(|s| self.index.get(s).copied()).or((!self.rows.is_empty()).then_some(0));
                match at {
                    Some(row) => {
                        self.select(row, ctx);
                        Reply::Select(row)
                    }
                    None => {
                        self.selected = None;
                        self.detail = Detail::default();
                        Reply::Handled
                    }
                }
            }
            "commit_detail" => {
                match done.take::<DetailAnswer>() {
                    Ok(a) if self.detail.sha.as_ref() == Some(&a.sha) => {
                        let diff = Arc::new(a.detail.diff);
                        self.detail.files = Some(a.detail.files);
                        self.detail.pane = Some(DiffPane::new(Arc::clone(&diff)));
                        self.detail.diff = Some(diff);
                        self.detail.error = None;
                    }
                    Ok(_) => {}
                    Err(e) => self.detail.error = Some(e),
                }
                Reply::Handled
            }
            "branch_here" | "tag_here" => {
                let result = done.result.map(drop);
                let Some(f) = self.field.as_mut() else {
                    return Reply::Handled;
                };
                match result {
                    Ok(()) => {
                        let (key, word) = if f.kind == NameKind::Branch { ("b", "made branch") } else { ("t", "made tag") };
                        self.note = Some((key, format!("{word} {} at {}", f.input.text.trim(), short(&f.sha))));
                        self.field = None;
                        // The new chip shows once the log is read again.
                        self.load(ctx, true);
                    }
                    Err(e) => {
                        f.busy = false;
                        f.focused = true;
                        f.error = Some(e.to_string());
                    }
                }
                Reply::Handled
            }
            _ => Reply::Handled,
        }
    }

    fn reload(&mut self, _page: &Page, ctx: &Ctx) {
        if !self.seen {
            self.dirty = true;
            return;
        }
        self.load(ctx, true);
        if self.selected.is_some() && self.detail.pane.is_none() {
            self.load_detail(ctx);
        }
    }

    fn shown(&mut self, page: &Page, ctx: &Ctx) {
        self.seen = true;
        // A commit's page opened from elsewhere (a pull request's commit):
        // its detail, whether the log shows it or not.
        if let Page::Detail(sha) = page
            && !is_pick(page)
            && self.selected.as_deref() != Some(sha.as_str())
        {
            self.selected = Some(sha.clone());
            self.note = None;
            self.load_detail(ctx);
        }
        if (!self.loaded && !self.loading) || std::mem::take(&mut self.dirty) {
            self.dirty = false;
            self.reload(page, ctx);
        }
    }

    fn changed(&mut self, _page: &Page, ctx: &Ctx) {
        let Some(st) = ctx.git.status.as_ref() else {
            return;
        };
        if st.base != self.base {
            self.base = st.base.clone();
            self.colors();
        }
        let now = sig(st);
        if self.sig.as_ref() != Some(&now) {
            // The first status only starts the log if nothing read it yet.
            let first = self.sig.is_none();
            self.sig = Some(now);
            if !self.seen {
                self.dirty |= !first;
            } else if !first || (!self.loaded && !self.loading) {
                self.load(ctx, true);
            }
        }
    }

    fn touched(&mut self, t: &super::touch::Touches, _page: &Page, ctx: &Ctx) {
        if !t.refs {
            return;
        }
        // A branch or tag made, deleted or moved without HEAD moving (the
        // status does not say so): the log's refs are read again, now if
        // the section was seen, else when it shows.
        if !self.seen {
            self.dirty = true;
            return;
        }
        if matches!(self.scope, LogScope::Rev(_)) {
            self.check_scope = true;
            self.read_names(ctx);
        }
        if !self.loading {
            self.load(ctx, true);
        }
    }

    fn forget(&mut self) {
        // Another repository: a branch picked here may not be one there.
        let scope = if self.scope == LogScope::All { LogScope::All } else { LogScope::Head };
        *self = Commits { scope, ..Commits::default() };
    }

    fn row_id(&self, page: &Page, row: usize, _ctx: &Ctx) -> Option<String> {
        (*page == Page::List).then(|| self.rows.get(row).map(|e| e.commit.sha.clone()))?
    }

    fn row_of(&self, page: &Page, id: &str, _ctx: &Ctx) -> Option<usize> {
        (*page == Page::List).then(|| self.index.get(id).copied())?
    }

    /// The list opens on HEAD.
    fn first_row(&self, page: &Page, ctx: &Ctx) -> Option<usize> {
        let head = ctx.git.status.as_ref()?.head.sha()?;
        (*page == Page::List).then(|| self.index.get(head).copied())?
    }

    fn moved(&mut self, page: &Page, row: Option<usize>, ctx: &Ctx) {
        if *page != Page::List || ctx.repo.root.is_none() {
            return;
        }
        self.top = ctx.top;
        let filter = ctx.filter.trim();
        if filter != self.filter {
            // Read with the new filter; while it runs the rows are the old
            // ones (faded), and a filter typed meanwhile replaces it.
            self.filter = filter.to_string();
            self.load(ctx, false);
            return;
        }
        if let Some(r) = row {
            self.select(r, ctx);
        }
        let n = self.rows.len();
        let bottom = ((ctx.top + ctx.room) / PITCH).ceil() as usize;
        if row.is_some_and(|r| r + NEAR_END >= n) || bottom + NEAR_END >= n {
            self.load_page(ctx);
        }
    }

    fn scroll(&mut self, page: &Page, points: f32, ctx: &Ctx) -> bool {
        if *page == Page::List {
            return false;
        }
        let (w, h) = self.diff_size(ctx);
        if let Some(p) = self.detail.pane.as_mut() {
            p.scroll(points, w, h, ctx.mono);
        }
        true
    }

    fn editing(&self, _page: &Page) -> bool {
        self.field.as_ref().is_some_and(|f| f.focused)
    }

    fn insert(&mut self, text: &str, _ctx: &Ctx) {
        if let Some(f) = self.field.as_mut().filter(|f| !f.busy) {
            f.input.preedit.clear();
            f.input.insert(crate::tabs::first_line(text));
            f.error = None;
        }
    }

    fn preedit(&mut self, text: String, _ctx: &Ctx) {
        if let Some(f) = self.field.as_mut() {
            f.input.preedit = text;
        }
    }

    fn end_composition(&mut self) -> bool {
        self.field.as_mut().is_some_and(|f| !std::mem::take(&mut f.input.preedit).is_empty())
    }

    fn leave_field(&mut self) {
        if let Some(f) = self.field.as_mut() {
            f.focused = false;
            f.input.preedit.clear();
            if f.input.text.is_empty() && !f.busy {
                self.field = None;
            }
        }
    }

    fn shortcuts(&self) -> Vec<(Vec<String>, String)> {
        let k = |keys: &[&str], what: &str| (keys.iter().map(|s| s.to_string()).collect(), what.to_string());
        vec![
            k(&["↩"], "Show diff"),
            k(&["y"], "Copy SHA"),
            k(&["b"], "New branch here"),
            k(&["t"], "New tag here"),
            k(&["a"], "All branches, or the current one"),
            k(&["⇧B"], "Choose the branch…"),
            k(&["r"], "Refresh, or retry"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitpanel::screen::Repo;
    use crate::gitpanel::shared::{Loaded, Shared};
    use crate::gitpanel::worker::{Stamp, To};
    use crate::gitpanel::{Outcome, Panel, Section};
    use nyx_git::RefLabel;
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};

    const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };

    fn ch(c: &str) -> Key {
        Key::Char(c.into())
    }

    fn sha(i: usize) -> String {
        format!("{i:040x}")
    }

    fn commit(i: usize, parents: &[usize]) -> Commit {
        Commit {
            sha: sha(i),
            short_sha: sha(i)[33..].to_string(),
            parents: parents.iter().map(|&p| sha(p)).collect(),
            subject: format!("Commit {i}"),
            body: "body".into(),
            author_name: "Zoë Ångström".into(),
            author_email: "z@example.invalid".into(),
            author_time: 1_700_000_000 - i as i64,
            refs: Vec::new(),
        }
    }

    /// `n` commits, newest first, each the parent of the one before; every
    /// tenth a merge of a side commit (numbered past `n`) made just before.
    fn history(n: usize) -> Vec<Commit> {
        let mut v = Vec::new();
        for i in 0..n {
            let next = (i + 1 < n).then_some(i + 1);
            if i % 10 == 5 && next.is_some() {
                v.push(commit(i, &[i + 1, n + i]));
                v.push(commit(n + i, &[i + 1]));
            } else {
                v.push(commit(i, next.as_slice()));
            }
        }
        v
    }

    struct Env {
        repo: Repo,
        git: Shared,
        jobs: RefCell<Vec<Job>>,
        github: crate::gitpanel::github::Store,
    }

    fn env() -> Env {
        let root = PathBuf::from("/nonexistent/nyx-commits-test");
        Env { repo: Repo { dir: Some(root.clone()), root: Some(root), branch: Some("main".into()) }, git: Shared::default(), jobs: RefCell::default(), github: crate::gitpanel::github::Store::idle() }
    }

    fn ctx<'a>(e: &'a Env, filter: &'a str, top: f32) -> Ctx<'a> {
        Ctx {
            repo: &e.repo,
            filter,
            narrow: false,
            git: &e.git,
            jobs: &e.jobs,
            top,
            selected: None,
            width: 640.0,
            room: 760.0,
            mono: 0.6,
            now: time_of(1_700_000_000),
            github: &e.github,
            shift: false,
            wheel: None,
            reviews: &[],
            here: true,
            in_editor: &[],
            terminals: &[],
        }
    }

    fn tags(e: &Env) -> Vec<&'static str> {
        e.jobs.borrow().iter().map(|j| j.tag).collect()
    }

    fn answer<T: Send + 'static>(tag: &'static str, lane: &'static str, value: T) -> Done {
        let stamp = Stamp { generation: 0, seq: 0 };
        Done { to: To::Screen(Section::Commits), lane, tag, coalesce: false, changes: false, stamp, result: Ok(Box::new(value)) }
    }

    fn commits_view(v: &ScreenView) -> &CommitsView {
        match &v.body {
            Body::Commits(c) => c,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_list_and_the_detail_share_the_height() {
        let (list, below) = split(700.0);
        assert_eq!((list + super::super::ROW_GAP) % PITCH, 0.0, "whole rows");
        assert!(list >= LIST_MIN_ROWS as f32 * PITCH - super::super::ROW_GAP);
        assert!((list - 700.0 * LIST_SHARE).abs() < PITCH);
        assert_eq!(list + below, 700.0);
        // Too short for a detail: the list takes it all.
        assert_eq!(split(200.0), (200.0, 0.0));
        assert_eq!(split(0.0), (0.0, 0.0));
    }

    #[test]
    fn only_the_rows_near_the_view_are_made() {
        assert_eq!(window(0.0, 280.0, 100_000), (0, 21));
        let (first, end) = window(28_000.0 * 100.0, 280.0, 100_000);
        assert!(first > 99_000 && end - first < 40, "{first}..{end}");
        assert_eq!(window(0.0, 280.0, 3), (0, 3));
        assert_eq!(window(10_000.0, 280.0, 3), (3, 3));
    }

    #[test]
    fn ages_in_their_column() {
        let short_age = shared::short_secs;
        assert_eq!(short_age(5), "now");
        assert_eq!(short_age(120), "2m");
        assert_eq!(short_age(2 * 3600), "2h");
        assert_eq!(short_age(3 * 86_400), "3d");
        assert_eq!(short_age(14 * 86_400), "2w", "as the branches and pull requests say it");
        assert_eq!(short_age(70 * 86_400), "2mo");
        assert_eq!(short_age(800 * 86_400), "2y");
    }

    #[test]
    fn chips_in_their_styles() {
        let r = |kind, name: &str, current| RefLabel { kind, name: name.into(), current };
        let refs = [r(RefKind::Head, "HEAD", false), r(RefKind::Branch, "feat/x", true), r(RefKind::Branch, "main", false), r(RefKind::RemoteBranch, "origin/main", false), r(RefKind::Tag, "v1.0", false)];
        let styles: Vec<RefStyle> = chips(&refs).iter().map(|c| c.style).collect();
        assert_eq!(styles, [RefStyle::Head, RefStyle::Current, RefStyle::Branch, RefStyle::Remote, RefStyle::Tag]);
    }

    /// Pages read one after another lay out the graph as one read would.
    #[test]
    fn the_graph_carries_across_pages() {
        let all = history(120);
        let mut one = Commits::default();
        one.take(all.clone(), false);
        let mut paged = Commits::default();
        paged.take(all[..37].to_vec(), false);
        paged.take(all[37..90].to_vec(), true);
        // A page that starts again where one ended adds nothing twice.
        paged.take(all[85..].to_vec(), true);
        assert_eq!(paged.rows.len(), all.len());
        for (a, b) in one.rows.iter().zip(&paged.rows) {
            assert_eq!(a.commit.sha, b.commit.sha);
            assert_eq!(a.graph, b.graph, "{}", a.commit.subject);
        }
        assert!(paged.widest >= 2, "the merges open a second lane");
        assert!(paged.rows.iter().all(|e| e.commit.body.is_empty()), "the list keeps no bodies");
        assert_eq!(paged.index[&sha(50)], one.index[&sha(50)]);
    }

    /// 100,000 commits: the view makes a screenful of rows, wherever it is
    /// scrolled.
    #[test]
    fn a_long_history_makes_few_rows() {
        let e = env();
        let mut c = Commits::default();
        c.take((0..100_000).map(|i| commit(i, &[i + 1])).collect(), false);
        c.loaded = true;
        c.selected = Some(sha(0));
        for top in [0.0, 1_400_000.0, 100_000.0 * PITCH] {
            let v = c.view(&Page::List, &ctx(&e, "", top));
            let cv = commits_view(&v);
            assert_eq!(cv.heights.len(), 100_000);
            assert!(cv.rows.len() < 60, "{} rows at {top}", cv.rows.len());
            assert!(cv.first + cv.rows.len() <= 100_000);
            assert_eq!(cv.lanes, 1);
        }
    }

    #[test]
    fn stale_pages_and_lists_are_dropped() {
        let e = env();
        let cx = ctx(&e, "", 0.0);
        let mut c = Commits::default();
        c.load(&cx, false);
        let first = c.round;
        // Read again before the first answer came: the first is dropped.
        c.load(&cx, false);
        c.done(answer("log", LOG, LogAnswer { round: first, skip: 0, limit: PAGE, commits: history(5) }), &cx);
        assert!(!c.loaded && c.rows.is_empty());
        let full: Vec<Commit> = (0..PAGE).map(|i| commit(i, &[i + 1])).collect();
        let r = c.done(answer("log", LOG, LogAnswer { round: c.round, skip: 0, limit: PAGE, commits: full }), &cx);
        assert_eq!(r, Reply::Select(0));
        assert!(c.loaded && c.more);
        assert_eq!(c.selected, Some(sha(0)));
        assert!(tags(&e).contains(&"commit_detail"), "the first commit's detail is read");
        // A page from where the list no longer ends is dropped.
        c.paging = true;
        c.done(answer("log_page", LOG, LogAnswer { round: c.round, skip: 7, limit: PAGE, commits: vec![commit(900, &[])] }), &cx);
        assert_eq!(c.rows.len(), PAGE);
        // The next page goes on, and it was the last.
        c.paging = true;
        let more = vec![commit(PAGE, &[PAGE + 1]), commit(PAGE + 1, &[])];
        c.done(answer("log_page", LOG, LogAnswer { round: c.round, skip: PAGE, limit: PAGE, commits: more }), &cx);
        assert_eq!(c.rows.len(), PAGE + 2);
        assert!(!c.more && !c.paging);
    }

    /// The selection nearing the end of what is read asks for the next
    /// page, once; a page grows with the list.
    #[test]
    fn pages_come_as_the_selection_nears_the_end() {
        let e = env();
        let mut c = Commits::default();
        c.take((0..PAGE).map(|i| commit(i, &[i + 1])).collect(), false);
        (c.loaded, c.more, c.seen) = (true, true, true);
        c.moved(&Page::List, Some(3), &ctx(&e, "", 0.0));
        assert!(!tags(&e).contains(&"log_page"));
        c.moved(&Page::List, Some(PAGE - 10), &ctx(&e, "", 0.0));
        c.moved(&Page::List, Some(PAGE - 9), &ctx(&e, "", 0.0));
        assert_eq!(tags(&e).iter().filter(|t| **t == "log_page").count(), 1);
        assert_eq!(c.query(c.rows.len(), c.rows.len().clamp(PAGE, MAX_PAGE)).skip, PAGE);
        // A filter typed reads from the start, without the graph.
        e.jobs.borrow_mut().clear();
        c.moved(&Page::List, Some(0), &ctx(&e, " fix ", 0.0));
        assert_eq!(c.filter, "fix");
        assert_eq!(tags(&e), ["log"]);
        assert_eq!(c.query(0, PAGE).filter.as_deref(), Some("fix"));
        let v = c.view(&Page::List, &ctx(&e, "fix", 0.0));
        assert_eq!(commits_view(&v).lanes, 0);
        assert!(v.stale, "the old rows fade while the filter is read");
    }

    #[test]
    fn keys_of_the_list() {
        let e = env();
        let cx = ctx(&e, "", 0.0);
        let mut c = Commits::default();
        c.take(history(3), false);
        (c.loaded, c.seen) = (true, true);
        c.select(1, &cx);
        assert_eq!(c.key(&Page::List, Some(1), &ch("y"), NONE, &cx), Reply::Command(Command::Copy(sha(1))));
        assert_eq!(c.footer(&Page::List)[0].word, format!("copied {}", &sha(1)[..7]));
        assert_eq!(c.key(&Page::List, Some(1), &ch("b"), NONE, &cx), Reply::Handled);
        assert!(c.editing(&Page::List));
        let f = c.field.as_ref().unwrap();
        assert_eq!((f.kind, f.sha.as_str()), (NameKind::Branch, sha(1).as_str()));
        assert!(c.view(&Page::List, &cx).footer.iter().any(|h| h.word == "cancel"));
        // An empty name is refused here; Esc closes the field.
        c.key(&Page::List, Some(1), &Key::Enter, NONE, &cx);
        assert!(c.field.as_ref().unwrap().error.is_some());
        assert!(e.jobs.borrow().iter().all(|j| j.tag != "branch_here"));
        c.key(&Page::List, Some(1), &Key::Escape, NONE, &cx);
        assert!(c.field.is_none());
        c.key(&Page::List, Some(1), &ch("t"), NONE, &cx);
        c.insert("v1.0\nignored", &cx);
        assert_eq!(c.field.as_ref().unwrap().input.text, "v1.0");
        c.key(&Page::List, Some(1), &Key::Enter, NONE, &cx);
        assert!(c.field.as_ref().unwrap().busy);
        assert!(tags(&e).contains(&"tag_here"));
        // `a` reads every branch.
        c.field = None;
        c.key(&Page::List, Some(1), &ch("a"), NONE, &cx);
        assert!(c.scope == LogScope::All && c.query(0, 1).scope == LogScope::All);
        assert_eq!(c.shortcuts()[0], (vec!["↩".to_string()], "Show diff".to_string()));
    }

    #[test]
    fn the_status_changing_reads_the_log_again() {
        let mut e = env();
        let mut c = Commits::default();
        let st = |sha: &str| Status { head: nyx_git::Head::Branch { name: "main".into(), sha: Some(sha.into()) }, upstream: None, base: Some("main".into()), last_fetch: None, operation: None, staged: Vec::new(), unstaged: Vec::new(), untracked: Vec::new() };
        e.git.loaded(Ok(Loaded { status: st("a"), has_remote: false }));
        c.changed(&Page::List, &ctx(&e, "", 0.0));
        assert!(tags(&e).is_empty(), "nothing is read before the section shows");
        c.shown(&Page::List, &ctx(&e, "", 0.0));
        assert_eq!(tags(&e), ["log"]);
        e.jobs.borrow_mut().clear();
        c.changed(&Page::List, &ctx(&e, "", 0.0));
        assert!(tags(&e).is_empty(), "the same status");
        e.git.loaded(Ok(Loaded { status: st("b"), has_remote: false }));
        c.changed(&Page::List, &ctx(&e, "", 0.0));
        assert_eq!(tags(&e), ["log"], "HEAD moved");
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git").arg("-C").arg(dir).args(args).stdin(std::process::Stdio::null()).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn commit_file(dir: &Path, name: &str, text: &str, message: &str) {
        std::fs::write(dir.join(name), text).unwrap();
        git(dir, &["add", name]);
        git(dir, &["commit", "-q", "-m", message]);
    }

    fn selected(p: &Panel) -> Option<usize> {
        p.stacks[Section::Commits.index()].frames()[0].list.selected
    }

    fn screen(p: &Panel) -> ScreenView {
        p.view(1.0).screen
    }

    /// A commit that changes nothing, and a merge that kept its first
    /// parent's tree, say so instead of showing an empty diff box.
    #[test]
    fn a_commit_without_changes_says_so() {
        // A folder of its own, and git without the user's or the system's
        // config, a fixed date, no hooks: the history is the same every run.
        let dir = std::env::temp_dir().join(format!("nyx-commits-empty-{}-{}", std::process::id(), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let run = |args: &[&str]| -> String {
            let mut cmd = std::process::Command::new("git");
            cmd.arg("-C").arg(&dir).args(["-c", "user.name=Panel Test", "-c", "user.email=panel@example.invalid", "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"]);
            for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_COMMON_DIR"] {
                cmd.env_remove(name);
            }
            let out = cmd
                .args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_AUTHOR_DATE", "2024-01-01T00:00:00Z")
                .env("GIT_COMMITTER_DATE", "2024-01-01T00:00:00Z")
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        run(&["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        run(&["add", "a.txt"]);
        run(&["commit", "-q", "-m", "Root"]);
        let root = run(&["rev-parse", "HEAD"]);
        // A side commit, merged with main's tree kept (as `merge -s ours`),
        // then an empty commit: plumbing only, nothing checked out.
        std::fs::write(dir.join("b.txt"), "side\n").unwrap();
        run(&["add", "b.txt"]);
        let side_tree = run(&["write-tree"]);
        let side = run(&["commit-tree", &side_tree, "-p", &root, "-m", "Side work"]);
        run(&["rm", "-q", "--cached", "b.txt"]);
        std::fs::remove_file(dir.join("b.txt")).unwrap();
        let merge = run(&["commit-tree", "HEAD^{tree}", "-p", "HEAD", "-p", &side, "-m", "Merge side, keeping main"]);
        let empty = run(&["commit-tree", "HEAD^{tree}", "-p", &merge, "-m", "Nothing"]);
        run(&["update-ref", "refs/heads/main", &empty]);

        let mut p = Panel::default();
        p.set_window(1440.0, 900.0);
        p.toggle();
        p.follow(Some(&dir), None);
        p.run_jobs();
        p.go(Section::Commits);
        p.run_jobs();
        // A read that failed (git slow on a loaded machine) is read again
        // with `r`, as a person would.
        for _ in 0..5 {
            if matches!(screen(&p).body, Body::Commits(_)) {
                break;
            }
            p.key(&ch("r"), NONE);
            p.run_jobs();
        }
        let body = |p: &Panel| commits_view(&screen(p)).detail.as_ref().expect("a detail").body.clone();
        let subjects: Vec<String> = commits_view(&screen(&p)).rows.iter().map(|r| r.subject.clone()).collect();
        assert_eq!(subjects[0], "Nothing", "{subjects:?}");
        assert_eq!(body(&p), DetailBody::Empty("No changes in this commit".into()));
        p.key(&ch("j"), NONE);
        p.run_jobs();
        assert_eq!(subjects[1], "Merge side, keeping main", "{subjects:?}");
        assert_eq!(body(&p), DetailBody::Empty("No changes against the first parent".into()));
        // A commit with changes shows its diff.
        let at = subjects.iter().position(|s| s == "Root").unwrap();
        for _ in 0..subjects.len() {
            if p.stacks[Section::Commits.index()].frames()[0].list.selected == Some(at) {
                break;
            }
            p.key(&ch("j"), NONE);
        }
        p.run_jobs();
        assert!(matches!(body(&p), DetailBody::Diff(_)), "{:?}", body(&p));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The branch picker (`⇧B`, the ▾): every branch, the current one, and
    /// each local and remote branch by name, filtered as typed; ↩ or a
    /// click shows that branch's history. `a` stays the quick
    /// toggle between every branch and the current one.
    #[test]
    fn the_branch_picker_picks_whose_history() {
        let dir = std::env::temp_dir().join(format!("nyx-commits-pick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        git(&dir, &["config", "user.name", "Panel Test"]);
        git(&dir, &["config", "user.email", "panel@example.invalid"]);
        git(&dir, &["config", "commit.gpgsign", "false"]);
        git(&dir, &["config", "core.hooksPath", dir.join(".git/no-hooks").to_str().unwrap()]);
        commit_file(&dir, "a.txt", "one\n", "Root");
        git(&dir, &["checkout", "-q", "-b", "side"]);
        commit_file(&dir, "b.txt", "side\n", "Side work");
        git(&dir, &["checkout", "-q", "main"]);
        commit_file(&dir, "a.txt", "one\ntwo\n", "Main work");

        let mut p = Panel::default();
        p.set_window(1440.0, 900.0);
        p.toggle();
        p.follow(Some(&dir), None);
        p.run_jobs();
        p.go(Section::Commits);
        p.run_jobs();
        let subjects = |p: &Panel| commits_view(&screen(p)).rows.iter().map(|r| r.subject.clone()).collect::<Vec<_>>();
        assert_eq!(subjects(&p), ["Main work", "Root"]);
        let labels = |p: &Panel| commits_view(&screen(p)).scope.button.label.clone();
        assert_eq!(labels(&p), "main");
        // ⇧B opens the picker on the list's rows of branches.
        p.key(&ch("B"), NONE);
        assert_eq!(p.stacks[Section::Commits.index()].top().page, Page::Detail(PICK.into()));
        p.run_jobs();
        let names = |p: &Panel| match screen(p).body {
            Body::Rows(rows) => rows
                .iter()
                .map(|r| match r {
                    RowView::One(o) => o.text.iter().map(|s| s.text.clone()).collect::<String>(),
                    other => panic!("{other:?}"),
                })
                .collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        assert_eq!(names(&p), ["All branches", "main", "side"]);
        // Filtered as typed, at once (the picker opens typing into its
        // own filter): the log's is left as it was.
        for k in ["s", "i"] {
            p.key(&ch(k), NONE);
        }
        assert_eq!(names(&p), ["side"]);
        assert_eq!(p.stacks[Section::Commits.index()].depth(), 2, "typing keeps the picker");
        assert_eq!(p.key(&Key::Enter, NONE), Outcome::Handled);
        assert_eq!(p.stacks[Section::Commits.index()].depth(), 1, "↩ picks and goes back");
        assert!(p.filters[Section::Commits.index()].text.is_empty(), "the log's filter is untouched");
        p.run_jobs();
        assert_eq!(subjects(&p), ["Side work", "Root"]);
        assert_eq!(labels(&p), "side");
        // `a`: every branch; `a` again: the current one.
        p.key(&ch("a"), NONE);
        p.run_jobs();
        assert_eq!((labels(&p).as_str(), subjects(&p).len()), ("All branches", 3));
        p.key(&ch("a"), NONE);
        p.run_jobs();
        assert_eq!(labels(&p), "main");
        // By mouse: the ▾, then a double-click on a row.
        assert_eq!(p.click_action(ACT_PICK), Outcome::Handled);
        p.run_jobs();
        assert_eq!(names(&p), ["All branches", "main", "side"], "the filter starts empty again");
        let t = std::time::Instant::now();
        p.click_row(0, t);
        assert_eq!(p.stacks[Section::Commits.index()].depth(), 1, "one click chooses");
        p.run_jobs();
        assert_eq!(labels(&p), "All branches");
        // Esc leaves the picker as it was.
        p.key(&ch("B"), NONE);
        p.key(&Key::Escape, NONE);
        assert_eq!((p.stacks[Section::Commits.index()].depth(), labels(&p).as_str()), (1, "All branches"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A repository with a root commit, a side branch merged back and a
    /// tag, in a folder of its own, read through the panel: the merge's
    /// detail, the root's, `y`, `b` with a refused name then a good one,
    /// ↩ into the diff and back, the selection kept across a read.
    #[test]
    fn a_real_history_through_the_panel() {
        let dir = std::env::temp_dir().join(format!("nyx-commits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        git(&dir, &["config", "user.name", "Panel Test"]);
        git(&dir, &["config", "user.email", "panel@example.invalid"]);
        git(&dir, &["config", "commit.gpgsign", "false"]);
        git(&dir, &["config", "tag.gpgsign", "false"]);
        git(&dir, &["config", "core.hooksPath", dir.join(".git/no-hooks").to_str().unwrap()]);
        commit_file(&dir, "a.txt", "one\n", "Root");
        git(&dir, &["tag", "v0.1"]);
        git(&dir, &["checkout", "-q", "-b", "side"]);
        commit_file(&dir, "b.txt", "side\n", "Side work");
        git(&dir, &["checkout", "-q", "main"]);
        commit_file(&dir, "a.txt", "one\ntwo\n", "Main work");
        git(&dir, &["merge", "-q", "--no-ff", "-m", "Merge side", "side"]);
        let root = git(&dir, &["rev-parse", "v0.1"]);

        let mut p = Panel::default();
        p.set_window(1440.0, 900.0);
        p.toggle();
        p.follow(Some(&dir), None);
        p.run_jobs();
        p.go(Section::Commits);
        p.run_jobs();
        let v = screen(&p);
        let cv = commits_view(&v);
        assert_eq!(cv.heights.len(), 4);
        assert_eq!(cv.rows[0].subject, "Merge side");
        assert!(cv.rows[0].merge && cv.rows[0].graph.as_ref().unwrap().merge);
        assert_eq!(cv.rows[0].refs.iter().map(|r| r.style).collect::<Vec<_>>(), [RefStyle::Head, RefStyle::Current]);
        assert!(cv.rows.iter().any(|r| r.subject == "Side work" && r.refs == [RefChip { style: RefStyle::Branch, name: "side".into() }]));
        assert_eq!(cv.lanes, 2);
        assert_eq!(selected(&p), Some(0), "the newest commit is selected");
        // The merge is diffed against its first parent, and says so.
        let d = cv.detail.as_ref().expect("a detail under the list");
        assert!(d.parents.starts_with("merge of ") && d.parents.contains("diff against"), "{}", d.parents);
        assert_eq!(d.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["b.txt"]);
        assert!(matches!(d.body, DetailBody::Diff(_)));
        // `y` copies the full SHA.
        let head = git(&dir, &["rev-parse", "HEAD"]);
        assert_eq!(p.key(&ch("y"), NONE), Outcome::Copy(head.clone()));
        // The root commit.
        p.key(&ch("G"), Mods { shift: true, ..NONE });
        p.run_jobs();
        let v = screen(&p);
        let d = commits_view(&v).detail.clone().unwrap();
        assert_eq!((d.subject.as_str(), d.parents.as_str()), ("Root", "root commit"));
        assert_eq!(d.files.len(), 1);
        assert_eq!(commits_view(&v).rows[3].refs.iter().map(|r| r.style).collect::<Vec<_>>(), [RefStyle::Tag]);
        // `b` with a name git refuses, then a good one: made, not checked out.
        p.key(&ch("b"), NONE);
        p.commit("bad..name");
        p.key(&Key::Enter, NONE);
        p.run_jobs();
        let v = screen(&p);
        let f = commits_view(&v).detail.as_ref().unwrap().field.clone().expect("the field stays");
        assert!(f.error.is_some(), "the refusal shows under the field");
        p.key(&Key::Backspace, Mods { cmd: true, ..NONE });
        p.commit("from-root");
        p.key(&Key::Enter, NONE);
        p.run_jobs();
        assert_eq!(git(&dir, &["rev-parse", "from-root"]), root);
        assert_eq!(git(&dir, &["branch", "--show-current"]), "main", "not checked out");
        let v = screen(&p);
        assert!(v.footer[0].word.contains("from-root"), "{:?}", v.footer);
        assert!(commits_view(&v).rows[3].refs.iter().any(|r| r.name == "from-root"), "read again with its chip");
        assert_eq!(selected(&p), Some(3), "the selection stays on its commit");
        // ↩ gives the diff the keys; Esc gives them back.
        p.key(&Key::Enter, NONE);
        let v = screen(&p);
        let cv = commits_view(&v);
        assert!(!cv.list_keys && cv.detail.as_ref().unwrap().focused);
        assert_eq!(cv.selected, Some(3), "the list still shows its selection");
        assert_eq!(p.key(&ch("j"), NONE), Outcome::Handled);
        assert_eq!(selected(&p), Some(3), "j scrolls the diff, not the list");
        p.key(&Key::Escape, NONE);
        assert!(commits_view(&screen(&p)).list_keys);
        // A commit made elsewhere: `r` reads it; the selection stays.
        commit_file(&dir, "c.txt", "three\n", "Later");
        p.key(&ch("r"), NONE);
        p.run_jobs();
        let v = screen(&p);
        assert_eq!(commits_view(&v).heights.len(), 5);
        assert_eq!(selected(&p), Some(4));
        assert_eq!(commits_view(&v).detail.as_ref().unwrap().subject, "Root");
        // A filter that matches nothing.
        p.key(&ch("/"), NONE);
        p.commit("no such thing");
        p.run_jobs();
        let v = screen(&p);
        let cv = commits_view(&v);
        assert!(cv.heights.is_empty() && cv.empty.as_ref().is_some_and(|n| n.title == "No commits match"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_repository_says_so() {
        let dir = std::env::temp_dir().join(format!("nyx-commits-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        let mut p = Panel::default();
        p.set_window(1440.0, 900.0);
        p.toggle();
        p.follow(Some(&dir), None);
        p.go(Section::Commits);
        assert!(matches!(screen(&p).body, Body::Loading { .. }), "a skeleton first");
        p.run_jobs();
        assert!(matches!(screen(&p).body, Body::Notice(n) if n.title == "No commits yet"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A branch made, renamed or deleted from the panel reads the log
    /// again (HEAD did not move); the branch the log is of deleted, the log
    /// goes back to HEAD's and says so.
    #[test]
    fn a_branch_written_reads_the_log_again_and_a_gone_one_leaves_its_scope() {
        let e = env();
        let mut c = Commits { seen: true, ..Commits::default() };
        let touched = crate::gitpanel::touch::of("delete").unwrap();
        c.touched(&touched, &Page::List, &ctx(&e, "", 0.0));
        assert_eq!(tags(&e), ["log"]);
        e.jobs.borrow_mut().clear();
        c.loading = false;
        // The log of feat/x, a branch.
        c.scope = LogScope::Rev("feat/x".into());
        c.names = Some(Ok(vec![("main".into(), false), ("feat/x".into(), false)]));
        c.touched(&touched, &Page::List, &ctx(&e, "", 0.0));
        assert_eq!(tags(&e), ["scope_branches", "log"]);
        e.jobs.borrow_mut().clear();
        c.done(answer("scope_branches", READ, vec![("main".to_string(), false)]), &ctx(&e, "", 0.0));
        assert_eq!(c.scope, LogScope::Head);
        assert_eq!(tags(&e), ["log"]);
        assert!(c.note.as_ref().is_some_and(|(_, w)| w.starts_with("feat/x is gone")), "{:?}", c.note);
        // Not seen yet: read when it shows.
        let mut c = Commits::default();
        c.touched(&touched, &Page::List, &ctx(&e, "", 0.0));
        assert!(c.dirty);
        // A write that moves no branch changes nothing here.
        let mut c = Commits { seen: true, ..Commits::default() };
        e.jobs.borrow_mut().clear();
        c.touched(&crate::gitpanel::touch::of("stage").unwrap(), &Page::List, &ctx(&e, "", 0.0));
        assert!(tags(&e).is_empty());
    }
}
