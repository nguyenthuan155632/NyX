//! The Pull requests section: the repository's pull requests on GitHub by
//! filter (Open, Mine, Review requested, Draft, Merged), filtered further
//! by the `/` field, read a page at a time; ↩ opens one (`pull`).
//!
//! Lists come through `gh`. Each list is kept on disk with every page
//! read, shown while GitHub is read, and with a banner when GitHub cannot
//! be reached. Without `gh`, signed out,
//! or off GitHub, the section says so and what to do.

use std::time::{Instant, SystemTime};

use nyx_git::Error;
use nyx_git::github::{Cached, CheckState, GitHub, PrCounts, PrFilter, PrPage, PrSort, PrState, PullRequest, ReviewSummary, filter_prs};

use super::github::{Access, CACHE_LANE, COUNTS_LANE, LIST_LANE};
use super::list::Page;
use super::pointing::{Frame, Shown};
use super::pull::{self, Pull};
use super::create::{self, Create};
use super::review::{self, Review};
use super::screen::{self, BANNER, Command, Ctx, Reply, Screen};
use super::shared::{ago, epoch, short_age};
use super::touch::{self, Patch, Touches};
use super::worker::{Done, Job};
use super::{Key, Mods};
use crate::ui::git::popover::{PopRow, Popover};
use crate::ui::git::pr::{Cell, FilterChip, Head, Line, Row};
use crate::ui::git::{BannerView, Block, BlockView, Body, ButtonKind, ButtonView, Hint, Icon, NoticeView, RowView, ScreenView, Span, Tone};

/// The index `action` gets for a click on filter chip `k`.
pub const CHIP: u8 = 10;
/// The sort button over the list: its menu (`s`).
pub const SORT: u8 = 20;
/// The sort menu's entries (`Hit::GitItem`), from this on.
pub const SORT_ITEM: u32 = 1;
/// New pull request (`n`), on the list.
pub const NEW: u8 = 21;
/// A list's first page is read again after this long when the section
/// shows again (or the store read GitHub again).
const FRESH: std::time::Duration = std::time::Duration::from_secs(60);
/// Rows left under the selection when the next page is asked for.
const AHEAD: usize = 6;
/// From this many changed files a row says how many.
const LARGE: u32 = 20;

/// A list as read: its rows, how many there are in all, the cursor of the
/// next page, when it was read, and why it is old (offline).
#[derive(Clone, Debug, Default)]
struct Listed {
    prs: Vec<PullRequest>,
    total: u32,
    next: Option<String>,
    /// Seconds since the epoch.
    fetched_at: i64,
    /// GitHub could not be reached: the rows are the cached ones.
    offline: Option<String>,
    /// The rows kept on disk, shown while GitHub is read.
    kept: bool,
}

/// What was kept on disk of a filter's list and of the counts.
struct Kept {
    filter: PrFilter,
    sort: PrSort,
    list: Option<Cached<PrPage>>,
    counts: Option<PrCounts>,
}

/// The cache file of the chips' counts (`GitHub::save_value`).
const COUNTS_KEY: &str = "counts";

/// The answer of a list read.
pub(crate) struct Listing {
    filter: PrFilter,
    /// The order it was read in: an answer of another order is dropped.
    sort: PrSort,
    page: PrPage,
    /// It is the page after the rows shown.
    more: bool,
    /// The read of the first page it follows (`Pulls::reads`): a page
    /// after the rows of an older read is dropped.
    read: u64,
    fetched_at: i64,
    offline: Option<String>,
}

/// What a write here changed on pull request `n`, laid over every read
/// that comes `until` it is over (`touch::WINDOW`): GitHub's search answers
/// from before the write for a few seconds.
struct Expect {
    n: u32,
    patch: Patch,
    until: Instant,
    /// The chips' counts before it and after it: counts read meanwhile
    /// that are still the ones before are taken as the ones after.
    counts: Option<(PrCounts, PrCounts)>,
}

#[derive(Default)]
pub struct Pulls {
    filter: Filter,
    /// The order the lists are read in, and what was chosen in each
    /// repository this session (by its root).
    sort: PrSort,
    sorts: std::collections::HashMap<std::path::PathBuf, PrSort>,
    /// The sort menu is open over the list, and the entry its keys are on.
    sorting: bool,
    sort_at: usize,
    lists: [Option<Listed>; 5],
    /// A write changed what the lists show since they were read: each is
    /// read again when it shows.
    stale: [bool; 5],
    /// When to read the lists once more after a write (a pull request
    /// opened, a review submitted): `touch::RECHECKS`.
    rechecks: Vec<Instant>,
    /// What writes here changed, until GitHub's reads have it.
    expects: Vec<Expect>,
    /// A read of each filter's list is out.
    reading: [bool; 5],
    /// The next page of the shown list is being read.
    more: bool,
    /// Each filter's first page reads so far: the next page asked after a
    /// read is for that read's rows.
    reads: [u64; 5],
    /// The last read of each list failed with this, and nothing older is
    /// shown in its place but what `lists` keeps.
    errors: [Option<Error>; 5],
    counts: Option<PrCounts>,
    /// What was kept on disk of each filter's list was asked for.
    kept: [bool; 5],
    /// The section was shown in this repository: its lists are read.
    seen: bool,
    /// The store's round the lists were last read for.
    round: u64,
    /// When the shown list was last asked for.
    asked: Option<Instant>,
    /// A checkout runs (of this number), or failed (why).
    checkout: Option<u32>,
    checkout_failed: Option<String>,
    /// The page of one pull request.
    pull: Pull,
    /// The review of the pull request open (`N:review`).
    review: Review,
    /// The form of a new pull request (`new:BRANCH`).
    create: Create,
}

/// The filter shown, `Open` at first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Filter(PrFilter);

impl Default for Filter {
    fn default() -> Self {
        Filter(PrFilter::Open)
    }
}

fn index(f: PrFilter) -> usize {
    PrFilter::ALL.iter().position(|&x| x == f).unwrap_or(0)
}

fn list_tag(f: PrFilter) -> &'static str {
    match f {
        PrFilter::Open => "prs-open",
        PrFilter::Mine => "prs-mine",
        PrFilter::ReviewRequested => "prs-review",
        PrFilter::Draft => "prs-draft",
        PrFilter::Merged => "prs-merged",
    }
}

/// The icon and tone of a pull request's state.
pub fn state_icon(state: PrState) -> (Icon, Tone) {
    match state {
        PrState::Open => (Icon::PullRequest, Tone::Mint),
        PrState::Draft => (Icon::Draft, Tone::Dim),
        PrState::Merged => (Icon::Merge, Tone::Purple),
        PrState::Closed => (Icon::PullRequest, Tone::Danger),
    }
}

/// The checks column: passed of all, with the icon and tone of how they
/// stand; a dim dash without checks.
pub fn checks_cell(pr: &PullRequest) -> Cell {
    let c = &pr.checks;
    // A count only of what needs eyes: "✗ 17" failing, "● 5" pending; all
    // passed is the mark alone.
    match c.state {
        None => Cell { icon: None, tone: Tone::Dim, text: "—".into(), mono: true },
        // Skipped and cancelled runs (one a newer run replaced) fail nothing.
        Some(CheckState::Passed | CheckState::Skipped | CheckState::Cancelled) => Cell { icon: Some(Icon::Check), tone: Tone::Mint, text: String::new(), mono: true },
        Some(CheckState::Failed) => Cell { icon: Some(Icon::Cross), tone: Tone::Danger, text: c.failed.max(1).to_string(), mono: true },
        Some(CheckState::Pending) => Cell { icon: None, tone: Tone::Amber, text: format!("● {}", c.pending.max(1)), mono: true },
    }
}

/// The review column.
pub fn review_cell(pr: &PullRequest) -> Cell {
    if pr.state == PrState::Draft {
        return Cell { icon: Some(Icon::Draft), tone: Tone::Dim, text: "Draft".into(), mono: false };
    }
    let (icon, tone) = match pr.review {
        ReviewSummary::YourReview => (Some(Icon::Comment), Tone::Blue),
        ReviewSummary::Approved => (Some(Icon::Check), Tone::Mint),
        ReviewSummary::ChangesRequested => (Some(Icon::Pencil), Tone::Orange),
        ReviewSummary::Pending => (Some(Icon::Clock), Tone::Dim),
        ReviewSummary::None => (None, Tone::Dim),
    };
    Cell { icon, tone, text: pr.review.label().into(), mono: false }
}

/// The row of `pr`: the comment count goes when the panel is narrow, the
/// author's name too when the body is narrower still (the avatar stays).
pub fn row(pr: &PullRequest, ctx: &Ctx) -> Row {
    let (icon, tone) = state_icon(pr.state);
    let name = pr.author.display_name().to_string();
    Row {
        icon,
        tone,
        title: pr.title.clone(),
        number: format!("#{}", pr.number),
        age: short_age(pr.updated_at, ctx.now),
        draft: pr.state == PrState::Draft,
        avatar: name.clone(),
        author: (!ctx.narrow || ctx.width >= 470.0).then_some(name),
        // The head; "→ base" unless it is the repository's default branch.
        branches: if pr.from_fork { format!("fork:{}", pr.head) } else { pr.head.clone() },
        base: if ctx.github.info.as_ref().and_then(|i| i.default_branch.as_deref()) == Some(pr.base.as_str()) { String::new() } else { format!("→ {}", pr.base) },
        files: (pr.changed_files >= LARGE).then(|| format!("{} files", pr.changed_files)),
        checks: checks_cell(pr),
        review: review_cell(pr),
        // No comments: no column, rather than a "0".
        comments_column: !ctx.narrow,
        comments: (!ctx.narrow && pr.comments > 0).then(|| Cell { icon: Some(Icon::Comment), tone: Tone::Dim, text: pr.comments.to_string(), mono: true }),
    }
}

/// What a filter shows when it has nothing: a title and a line.
fn nothing(f: PrFilter, repo: &str) -> (String, String) {
    match f {
        PrFilter::Open => ("No open pull requests".into(), format!("Pull requests opened on {repo} show up here.")),
        PrFilter::Mine => ("No pull requests of yours".into(), "Pull requests you open show up here.".into()),
        PrFilter::ReviewRequested => ("No reviews requested".into(), "Pull requests that ask for your review show up here.".into()),
        PrFilter::Draft => ("No draft pull requests".into(), format!("Drafts that anyone opens on {repo} show up here.")),
        PrFilter::Merged => ("No merged pull requests".into(), "Merged pull requests show up here.".into()),
    }
}

fn retry() -> ButtonView {
    ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: Some("r".into()), disabled: false }
}

/// The section's notice when GitHub cannot be used, if it cannot.
pub fn access_notice(access: &Access) -> Option<Body> {
    let (what, lower) = ("Pull requests", "pull requests");
    match access {
        Access::Unknown | Access::Checking | Access::Ready | Access::Offline(_) => None,
        Access::NotGitHub => Some(screen::empty(
            Icon::Repo,
            Tone::Text2,
            "Not on GitHub",
            vec![Span::plain(&format!("No remote of this repository is on GitHub, so it has no {lower} to show. Commits and branches work as they are."))],
            Vec::new(),
        )),
        Access::GhMissing => Some(Body::Notice(NoticeView {
            icon: Icon::Warning,
            tone: Tone::Amber,
            title: "The GitHub CLI is not installed".into(),
            text: vec![
                Span::plain(&format!("NyX reads {lower} through the ")),
                Span::mono("gh"),
                Span::plain(" command. Install it with "),
                Span::mono("brew install gh"),
                Span::plain(", sign in with "),
                Span::mono("gh auth login"),
                Span::plain(", then retry. Commits and branches work without it."),
            ],
            actions: vec![retry()],
            note: Vec::new(),
        })),
        Access::NotSignedIn(_) => Some(not_signed_in(what)),
        Access::Failed(why) => Some(screen::empty(Icon::Warning, Tone::Danger, "Could not reach GitHub", vec![Span::plain(why)], vec![retry()])),
    }
}

/// Signed out of GitHub: the button puts `gh auth login` at the terminal's
/// prompt, to run there.
pub fn not_signed_in(what: &str) -> Body {
    let text = vec![
        Span::plain(&format!("{what} and reviews come from GitHub through the ")),
        Span::mono("gh"),
        Span::plain(" command, which is not signed in. Commits and branches work without signing in."),
    ];
    let actions = vec![ButtonView { label: "Sign in with gh auth login".into(), kind: ButtonKind::Primary, icon: None, keys: Some("↩".into()), disabled: false }];
    Body::Notice(NoticeView {
        icon: Icon::Lock,
        tone: Tone::Text2,
        title: format!("Sign in to see {}", what.to_lowercase()),
        text,
        actions,
        note: vec![Span::plain("Puts "), Span::mono("gh auth login"), Span::plain(" at the terminal's prompt; it runs when you press Return there.")],
    })
}

/// GitHub answers, or its lists can come from the cache.
fn reachable(ctx: &Ctx) -> bool {
    ctx.github.offline_handle().is_some()
}

/// The command the sign-in button types.
pub const SIGN_IN: &str = "gh auth login";

impl Pulls {
    fn current(&self) -> Option<&Listed> {
        self.lists[index(self.filter.0)].as_ref()
    }

    /// The rows the `/` field lets through.
    fn visible<'a>(&'a self, ctx: &Ctx) -> Vec<&'a PullRequest> {
        self.current().map(|l| filter_prs(&l.prs, ctx.filter.trim())).unwrap_or_default()
    }

    /// The pull request of list row `row` (row 0 is the chips).
    fn at(&self, row: usize, ctx: &Ctx) -> Option<&PullRequest> {
        row.checked_sub(1).and_then(|i| self.visible(ctx).get(i).copied())
    }

    /// The order chosen in this repository, if it is not the one the
    /// lists are of: they are dropped, to be read in it.
    fn sync_sort(&mut self, ctx: &Ctx) {
        let want = ctx.repo.root.as_ref().and_then(|r| self.sorts.get(r)).copied().unwrap_or_default();
        if want != self.sort {
            self.sort = want;
            self.lists = Default::default();
            self.kept = [false; 5];
            self.errors = Default::default();
            self.reading = [false; 5];
            self.more = false;
            self.asked = None;
            for r in &mut self.reads {
                *r += 1;
            }
        }
    }

    /// Read the lists in the order `sort` from now on, in this repository.
    fn set_sort(&mut self, sort: PrSort, ctx: &Ctx) {
        if let Some(root) = &ctx.repo.root {
            self.sorts.insert(root.clone(), sort);
        }
        if sort == self.sort {
            return;
        }
        self.sync_sort(ctx);
        self.load_kept(ctx);
        if reachable(ctx) {
            self.load(ctx);
        }
    }

    /// The sort menu, open or shut (`s`, the sort button); open, its
    /// current entry is selected.
    fn toggle_sorting(&mut self) -> Reply {
        self.sorting = !self.sorting;
        self.sort_at = PrSort::ALL.iter().position(|&s| s == self.sort).unwrap_or(0);
        Reply::Handled
    }

    /// The sort menu over the list, under its button: an entry per order,
    /// the current one ticked.
    fn sort_popover(&self) -> Popover {
        let rows = PrSort::ALL
            .iter()
            .enumerate()
            .map(|(i, &s)| PopRow::Item { label: s.label().into(), keys: (i == self.sort_at).then(|| "↩".to_string()), note: None, selected: i == self.sort_at, off: false, danger: false, current: s == self.sort, hit: crate::ui::Hit::GitItem(SORT_ITEM + i as u32) })
            .collect();
        Popover { anchor: crate::ui::Hit::GitAction(SORT), rows, width: 200.0 }
    }

    /// Sort by entry `i` of the menu, and close it.
    fn sort_by(&mut self, i: usize, ctx: &Ctx) -> Reply {
        self.sorting = false;
        if let Some(&s) = PrSort::ALL.get(i) {
            self.set_sort(s, ctx);
        }
        Reply::Handled
    }

    /// Read the counts and the shown list's first page.
    fn load(&mut self, ctx: &Ctx) {
        let Some(gh) = ctx.github.offline_handle().cloned() else {
            return;
        };
        self.round = ctx.github.round;
        self.asked = Some(Instant::now());
        let f = self.filter.0;
        self.reading[index(f)] = true;
        self.stale[index(f)] = false;
        self.reads[index(f)] += 1;
        let read = self.reads[index(f)];
        self.more = false;
        let cache = ctx.github.cache().map(std::path::Path::to_path_buf);
        let sort = self.sort;
        let (counts, dir) = (gh.clone(), cache.clone());
        ctx.run(
            Job::new(COUNTS_LANE, "prs-counts", move |_| {
                let c = counts.pr_counts()?;
                if let Some(dir) = dir {
                    let _ = counts.save_value(&dir, COUNTS_KEY, &Cached { value: c, fetched_at: epoch(SystemTime::now()) });
                }
                Ok(c)
            })
            .coalesced(),
        );
        ctx.run(Job::new(LIST_LANE, list_tag(f), move |_| read_list(&gh, f, sort, cache.as_deref(), read)).coalesced());
    }

    /// Show the shown filter's list as it was last read, kept on disk,
    /// while GitHub is read (or before it is known who is signed in): read
    /// once per filter, off the main thread, on a lane of its own.
    fn load_kept(&mut self, ctx: &Ctx) {
        let i = index(self.filter.0);
        let (Some(gh), Some(dir)) = (ctx.github.located().cloned(), ctx.github.cache().map(std::path::Path::to_path_buf)) else {
            return;
        };
        if self.kept[i] || self.lists[i].is_some() {
            return;
        }
        self.kept[i] = true;
        let (f, sort, counts) = (self.filter.0, self.sort, self.counts.is_none());
        ctx.run(Job::new(CACHE_LANE, "prs-kept", move |_| {
            Ok::<_, Error>(Kept { filter: f, sort, list: gh.load_list(&dir, f, sort), counts: if counts { gh.load_value(&dir, COUNTS_KEY).map(|c| c.value) } else { None } })
        }));
    }

    /// Read the shown list if it was never read, or not lately.
    fn load_if_old(&mut self, ctx: &Ctx) {
        let old = self.asked.is_none_or(|t| t.elapsed() > FRESH) || self.current().is_none() || self.stale[index(self.filter.0)];
        if reachable(ctx) && old && !self.reading[index(self.filter.0)] {
            self.load(ctx);
        }
    }

    fn set_filter(&mut self, f: PrFilter, ctx: &Ctx) {
        if self.filter.0 == f {
            return;
        }
        self.filter = Filter(f);
        self.more = false;
        self.load_kept(ctx);
        if reachable(ctx) && (self.current().is_none() || self.stale[index(f)] || self.asked.is_none_or(|t| t.elapsed() > FRESH)) {
            self.load(ctx);
        }
    }

    /// The next page, when the selection nears the end of what was read.
    fn more(&mut self, row: Option<usize>, ctx: &Ctx) {
        let n = self.visible(ctx).len();
        let Some(next) = self.current().and_then(|l| l.next.clone()) else {
            return;
        };
        let Some(gh) = ctx.github.handle().cloned() else {
            return;
        };
        if self.more || self.sorting || row.is_none_or(|r| r + AHEAD < n + 1) || !ctx.filter.trim().is_empty() {
            return;
        }
        self.more = true;
        let (f, sort) = (self.filter.0, self.sort);
        let read = self.reads[index(f)];
        ctx.run(Job::new(LIST_LANE, "prs-more", move |_| {
            let page = gh.pull_requests(f, sort, Some(&next))?;
            Ok(Listing { filter: f, sort, page, more: true, read, fetched_at: epoch(SystemTime::now()), offline: None })
        }));
    }

    fn banner(&self, ctx: &Ctx) -> Option<BannerView> {
        if let Some(n) = self.checkout {
            return Some(BannerView { strong: "Checking out".into(), text: format!("#{n}…"), action: None });
        }
        if let Some(why) = &self.checkout_failed {
            return Some(BannerView { strong: "Checkout failed.".into(), text: why.clone(), action: None });
        }
        let l = self.current()?;
        if l.offline.is_some() {
            let age = ago((epoch(ctx.now) - l.fetched_at).max(0) as u64);
            let age = if age == "just now" { "a moment ago".to_string() } else { age };
            return Some(screen::offline("pull requests", &age));
        }
        match &self.errors[index(self.filter.0)] {
            Some(Error::RateLimited(m)) => Some(BannerView { strong: "Rate limited.".into(), text: m.clone(), action: Some(retry()) }),
            Some(e) => Some(BannerView { strong: "Not updated.".into(), text: e.to_string(), action: Some(retry()) }),
            None => None,
        }
    }

    fn head(&self, ctx: &Ctx) -> Head {
        let chips = PrFilter::ALL
            .iter()
            .enumerate()
            .map(|(k, &f)| FilterChip {
                label: f.label().into(),
                short: if f == PrFilter::ReviewRequested { "Review".into() } else { String::new() },
                // In the narrow panel too: the chips make room for them
                // (`pr::CHIP_FITS`), keys and long labels going first.
                count: self.counts.map(|c| c.get(f)),
                key: (k + 1).to_string(),
                selected: f == self.filter.0,
                action: CHIP + k as u8,
            })
            .collect();
        let mut meta = Vec::new();
        if let Some(l) = self.current() {
            let age = ago((epoch(ctx.now) - l.fetched_at).max(0) as u64);
            meta.push(Span::plain(&format!("Updated {age} · ")).tone(Tone::Dim));
            // Kept from before and GitHub not answered yet: while the
            // sign-in is being checked only, never for good when it fails.
            if self.reading[index(self.filter.0)] || (l.kept && matches!(ctx.github.access, Access::Unknown | Access::Checking)) {
                meta.push(Span::plain("refreshing… · ").tone(Tone::Dim));
            }
            let what = match self.filter.0 {
                PrFilter::Merged => "merged",
                PrFilter::Draft => "drafts",
                PrFilter::ReviewRequested => "for your review",
                PrFilter::Mine => "yours",
                PrFilter::Open => "open",
            };
            meta.push(Span::plain(&format!("{} {what} · ", l.total)).tone(Tone::Dim));
        }
        if let Some(name) = ctx.github.name_with_owner() {
            meta.push(Span::mono(&name).tone(Tone::Dim));
            meta.push(Span::plain(" on GitHub").tone(Tone::Dim));
        }
        let sort = ButtonView { label: self.sort.short().into(), kind: ButtonKind::Ghost, icon: Some(Icon::ChevronDown), keys: Some("s".into()), disabled: false };
        Head { chips, meta, sort: Some(crate::ui::git::RowButton { button: sort, action: SORT }) }
    }

    fn list_view(&self, ctx: &Ctx) -> ScreenView {
        let footer = vec![
            Hint::new(&["j", "k"], "move"),
            Hint::new(&["↩"], "open"),
            Hint::new(&["c"], "checkout"),
            Hint::new(&["o"], "open on GitHub"),
            Hint::new(&["1–5"], "filters"),
            Hint::new(&["/"], "filter"),
        ];
        // New pull request, of the branch checked out.
        let new = ButtonView { label: "New pull request".into(), kind: ButtonKind::Default, icon: Some(Icon::Plus), keys: Some("n".into()), disabled: self.new_head(ctx).is_none() };
        let tools = vec![crate::ui::git::ActionView { button: new, action: NEW }];
        let base = ScreenView { footer: footer.clone(), tools, ..ScreenView::default() };
        if ctx.repo.root.is_none() {
            let body = match &ctx.repo.dir {
                Some(_) => screen::not_a_repo(&ctx.repo.shown_dir()),
                None => screen::loading("Fetching pull requests from GitHub…", Icon::PullRequest),
            };
            return ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() };
        }
        let access = &ctx.github.access;
        let cached = self.current().is_some();
        if let Some(body) = access_notice(access) {
            return ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() };
        }
        let i = index(self.filter.0);
        // Another filter was read: its chips stay while this one loads.
        if !cached && self.errors[i].is_none() && self.reading[i] && self.lists.iter().any(Option::is_some) {
            let what = format!("Fetching {} pull requests…", self.filter.0.label().to_lowercase());
            let rows = vec![RowView::Pr(Line::Head(self.head(ctx))), RowView::Pr(Line::More(what))];
            return ScreenView { filter: Some("Filter by title, author, branch or #number".into()), body: Body::Rows(rows), ..base };
        }
        if !cached {
            let body = match (access, &self.errors[i]) {
                (Access::Offline(why), _) | (_, Some(Error::Offline(why))) => {
                    screen::empty(Icon::Offline, Tone::Amber, "GitHub can't be reached", vec![Span::plain(&format!("{why}. Commits, branches and the working tree still work."))], vec![
                        retry(),
                    ])
                }
                (_, Some(Error::RateLimited(m))) => screen::empty(Icon::Clock, Tone::Amber, "GitHub's rate limit was reached", vec![Span::plain(m)], vec![retry()]),
                (_, Some(e)) => screen::empty(Icon::Warning, Tone::Danger, "Could not read pull requests", vec![Span::plain(&e.to_string())], vec![retry()]),
                _ => screen::loading("Fetching pull requests from GitHub…", Icon::PullRequest),
            };
            return ScreenView { body, ..base };
        }
        let mut rows = vec![RowView::Pr(Line::Head(self.head(ctx)))];
        let base = if self.sorting {
            let footer = vec![Hint::new(&["j", "k"], "move"), Hint::new(&["↩"], "sort by it"), Hint::new(&["s"], "close"), Hint::new(&["Esc"], "close")];
            ScreenView { footer, popover: Some(self.sort_popover()), ..base }
        } else {
            base
        };
        let shown = self.visible(ctx);
        for pr in &shown {
            rows.push(RowView::Pr(Line::Row(row(pr, ctx))));
        }
        if shown.is_empty() {
            let filtering = !ctx.filter.trim().is_empty();
            let repo = ctx.github.info.as_ref().map_or_else(|| ctx.repo.name(), |i| i.name_with_owner.rsplit('/').next().unwrap_or_default().to_string());
            let (title, text) = if filtering {
                ("Nothing matches".to_string(), format!("No {} pull request matches “{}”.", self.filter.0.label().to_lowercase(), ctx.filter.trim()))
            } else {
                nothing(self.filter.0, &repo)
            };
            let actions = match self.filter.0 {
                PrFilter::Open => Vec::new(),
                _ if filtering => Vec::new(),
                _ => vec![ButtonView { label: "Show open".into(), kind: ButtonKind::Default, icon: None, keys: Some("1".into()), disabled: false }],
            };
            let n = NoticeView { icon: Icon::PullRequest, tone: Tone::Text2, title, text: vec![Span::plain(&text)], actions, note: Vec::new() };
            rows.push(RowView::Block(BlockView { height: 220.0, card: None, kind: Block::Notice(n) }));
        } else if self.current().is_some_and(|l| l.next.is_some()) && ctx.filter.trim().is_empty() {
            let text = if self.more { "Loading more…" } else { "More below" };
            rows.push(RowView::Pr(Line::More(text.into())));
        }
        let l = self.current();
        let offline = l.is_some_and(|l| l.offline.is_some());
        ScreenView {
            filter: Some("Filter by title, author, branch or #number".into()),
            banner: self.banner(ctx),
            body: Body::Rows(rows),
            stale: offline,
            footnote: offline.then(|| "Commits, branches and the working tree still work. Push, pull and merge wait until you’re back online.".into()),
            ..base
        }
    }

    fn checkout(&mut self, number: u32, ctx: &Ctx) -> Reply {
        let Some(gh) = ctx.github.handle().cloned() else {
            return Reply::Handled;
        };
        if self.checkout.is_some() {
            return Reply::Handled;
        }
        self.checkout = Some(number);
        self.checkout_failed = None;
        ctx.run(pull::checkout_job(gh, number));
        Reply::Handled
    }

    /// `r`: GitHub again, and what this section shows.
    fn refresh(&mut self, ctx: &Ctx) {
        ctx.github.refresh();
        self.checkout_failed = None;
        if ctx.github.access == Access::Ready {
            self.load(ctx);
        }
    }

    fn list_key(&mut self, row: Option<usize>, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        // The sort menu has the moving keys while it is open.
        if self.sorting && !m.cmd && !m.alt {
            let n = PrSort::ALL.len();
            let step = match key {
                Key::Down => Some(1),
                Key::Up => Some(n - 1),
                Key::Char(c) if c == "j" || (m.ctrl && c.eq_ignore_ascii_case("n")) => Some(1),
                Key::Char(c) if c == "k" || (m.ctrl && c.eq_ignore_ascii_case("p")) => Some(n - 1),
                Key::Home => Some(n - self.sort_at),
                Key::End => Some(n - 1 - self.sort_at),
                Key::Char(c) if c == "G" => Some(n - 1 - self.sort_at),
                _ => None,
            };
            if let Some(by) = step {
                self.sort_at = (self.sort_at + by) % n;
                return Reply::Handled;
            }
        }
        // Not a repository: ⌘↩ starts one, as the notice's button does.
        if *key == Key::Enter && m.cmd && !m.shift && !m.alt && !m.ctrl && ctx.repo.root.is_none() && ctx.repo.dir.is_some() {
            return Reply::Command(Command::InitRepo);
        }
        if m.cmd || m.ctrl || m.alt {
            return Reply::Ignored;
        }
        let Key::Char(c) = key else {
            return Reply::Ignored;
        };
        let signed_out = matches!(ctx.github.access, Access::NotSignedIn(_));
        match c.as_str() {
            "r" => {
                self.refresh(ctx);
                Reply::Handled
            }
            "s" if !signed_out && ctx.repo.root.is_some() => self.toggle_sorting(),
            "n" if !signed_out => self.new_pr(ctx),
            d if d.len() == 1 && ("1"..="5").contains(&d) => {
                let k = d.parse::<usize>().unwrap_or(1) - 1;
                self.set_filter(PrFilter::ALL[k], ctx);
                Reply::Handled
            }
            _ if signed_out => Reply::Ignored,
            "c" | "o" | "y" => {
                let Some(pr) = row.and_then(|r| self.at(r, ctx)) else {
                    return Reply::Handled;
                };
                let (n, url) = (pr.number, pr.url.clone());
                match c.as_str() {
                    "c" => self.checkout(n, ctx),
                    "o" => Reply::Command(Command::OpenUrl(url)),
                    _ => Reply::Command(Command::Copy(url)),
                }
            }
            _ => Reply::Ignored,
        }
    }

    /// The store or a list moved on: read what shows again if the section
    /// was seen and its lists are old.
    fn follow_store(&mut self, page: &Page, ctx: &Ctx) {
        if !self.seen || !reachable(ctx) || ctx.github.round == self.round {
            return;
        }
        self.round = ctx.github.round;
        self.load_if_old(ctx);
        if let Page::Detail(_) = page {
            self.pull.load_if_old(ctx);
        }
    }

    /// Show the page of `page` when it is another pull request than the
    /// one loaded (from the Overview).
    fn sync_page(&mut self, page: &Page, ctx: &Ctx) {
        if let Page::Detail(id) = page
            && let Some(head) = create::head_of(id)
        {
            self.create.open(head, ctx);
            return;
        }
        if let Page::Detail(id) = page
            && let Ok(n) = id.split(':').next().unwrap_or_default().parse::<u32>()
        {
            if self.pull.number() != Some(n) {
                let summary = self.lists.iter().flatten().flat_map(|l| l.prs.iter()).find(|p| p.number == n).cloned();
                let summary = summary.or_else(|| ctx.github.attention.iter().flatten().find(|a| a.pr.number == n).map(|a| a.pr.clone()));
                self.pull.open(n, summary, ctx);
            }
            if is_review(id) && self.review.number() != Some(n) {
                self.review.open(n, None, self.pull.detail_ref(), self.pull.files_of(), ctx);
            }
        }
    }

    /// The branch a new pull request is of: the one checked out.
    fn new_head(&self, ctx: &Ctx) -> Option<String> {
        if ctx.repo.root.is_none() || matches!(ctx.github.access, Access::NotSignedIn(_) | Access::GhMissing) {
            return None;
        }
        ctx.git.status.as_ref()?.head.branch().map(str::to_string)
    }

    /// `n`, or New pull request: the form for the branch checked out.
    fn new_pr(&mut self, ctx: &Ctx) -> Reply {
        let Some(head) = self.new_head(ctx) else {
            return Reply::Handled;
        };
        self.create.open(&head, ctx);
        Reply::Push(create::page(&head))
    }

    /// A `#123` of a body was followed: the page of that pull request
    /// when it is one this repository's lists or "Needs your attention"
    /// read, over this one (Esc comes back); else GitHub's page of it,
    /// which goes on to a pull request when it is one.
    fn take_jump(&mut self, reply: Reply, ctx: &Ctx) -> Reply {
        let Some(n) = self.pull.take_jump() else {
            return reply;
        };
        let summary = self.lists.iter().flatten().flat_map(|l| l.prs.iter()).find(|p| p.number == n).cloned();
        let summary = summary.or_else(|| ctx.github.attention.iter().flatten().find(|a| a.pr.number == n).map(|a| a.pr.clone()));
        if let Some(pr) = summary {
            self.pull.open(n, Some(pr), ctx);
            return Reply::Push(Page::Detail(n.to_string()));
        }
        match self.pull.summary().and_then(|p| pull::resolve_link(&format!("#{n}"), &p.url, &p.base)) {
            Some(url) => Reply::Command(Command::OpenUrl(url)),
            None => reply,
        }
    }

    /// The pull request's page asked for its review: open it.
    fn take_review(&mut self, ctx: &Ctx) {
        // A write shown at once (a comment sent, a delete confirmed).
        self.follow_pull(ctx);
        if let Some(at) = self.pull.take_review()
            && let Some(n) = self.pull.number()
        {
            self.review.open(n, at, self.pull.detail_ref(), self.pull.files_of(), ctx);
        }
        // The ⋯ menu's Check out branch.
        if self.pull.take_checkout()
            && let Some(n) = self.pull.number()
        {
            self.checkout(n, ctx);
        }
    }

    /// The review wrote to GitHub: the pull request's detail reads again
    /// (threads, the pending review); a review submitted shows at once on
    /// its page, in the lists and in "Needs your attention" (the reads
    /// after it are the panel's, `touched`).
    fn follow_review(&mut self, ctx: &Ctx) {
        if self.review.take_reload() {
            self.pull.reload(ctx);
        }
        self.review.flush(ctx);
        for (n, sub) in self.review.take_submitted() {
            let viewer = self.pull.detail_ref().filter(|d| d.summary.number == n).map(|d| d.viewer.clone()).filter(|v| !v.is_empty()).or_else(|| ctx.github.login.clone());
            if let Some(viewer) = viewer {
                self.expect(n, Patch::Reviewed { viewer, event: sub.event, body: sub.body, pending: sub.pending, at: epoch(SystemTime::now()) }, ctx);
            }
        }
    }

    /// What the pull request's page changed (a merge, a state, a title).
    fn follow_pull(&mut self, ctx: &Ctx) {
        for (n, p) in self.pull.take_patches() {
            self.expect(n, p, ctx);
        }
        // A write shown before its answer failed: what it showed is laid
        // no more, and what other writes changed is laid again over the
        // page put back.
        let withdrawn = self.pull.take_withdrawn();
        if !withdrawn.is_empty() {
            for (n, p) in &withdrawn {
                self.expects.retain(|e| !(e.n == *n && e.patch == *p));
                ctx.github.unpatch(*n, p);
            }
            self.relay_detail();
        }
        // What shows, kept on disk as it shows.
        self.pull.flush(ctx);
    }

    /// Pull request `n` changed so (`p`): it shows at once on its page, in
    /// the lists and their counts, in "Needs your attention" and on the
    /// branch chips, and is laid over the reads that come before GitHub
    /// has it, for `touch::WINDOW`.
    fn expect(&mut self, n: u32, p: Patch, ctx: &Ctx) {
        let now = Instant::now();
        self.expects.retain(|e| e.until > now);
        self.pull.patch(n, &p);
        let was = self.lists.iter().flatten().flat_map(|l| l.prs.iter()).find(|r| r.number == n).cloned();
        let listed = self.lists[index(PrFilter::ReviewRequested)].as_ref().is_some_and(|l| l.prs.iter().any(|r| r.number == n));
        let counts = self.counts.map(|c| (c, p.counts(c, was.as_ref(), listed)));
        if let Some((_, after)) = counts {
            self.counts = Some(after);
        }
        ctx.github.patch(n, p.clone());
        self.expects.push(Expect { n, patch: p, until: now + touch::WINDOW, counts });
        for i in 0..self.lists.len() {
            self.relay(i);
        }
        self.pull.flush(ctx);
    }

    /// Lay what writes changed over list `i` as read.
    fn relay(&mut self, i: usize) {
        let now = Instant::now();
        let Some(l) = self.lists[i].as_mut() else {
            return;
        };
        let f = PrFilter::ALL[i];
        for e in self.expects.iter().filter(|e| e.until > now) {
            let before = l.prs.len();
            l.prs.retain(|pr| pr.number != e.n || e.patch.belongs(f, pr) != Some(false));
            l.total = l.total.saturating_sub((before - l.prs.len()) as u32);
            for pr in l.prs.iter_mut().filter(|pr| pr.number == e.n) {
                e.patch.row(pr);
            }
        }
    }

    /// Lay what writes changed over the detail of the pull request shown.
    fn relay_detail(&mut self) {
        let now = Instant::now();
        let shown = self.pull.number();
        for e in self.expects.iter().filter(|e| e.until > now && Some(e.n) == shown) {
            self.pull.patch(e.n, &e.patch);
        }
    }

    /// Counts read: those still as before a write are taken as after it.
    fn relay_counts(&mut self, c: PrCounts) -> PrCounts {
        let now = Instant::now();
        let mut c = c;
        for e in self.expects.iter().filter(|e| e.until > now) {
            if let Some((before, after)) = e.counts
                && c == before
            {
                c = after;
            }
        }
        c
    }

    /// ⌃R (or the header's ↻) on a pull request's page or its review:
    /// everything it shows is read from GitHub again, never from what
    /// this session holds.
    pub(crate) fn read_again(&mut self, page: &Page, ctx: &Ctx) {
        ctx.github.refresh();
        self.pull.reload(ctx);
        if let Page::Detail(id) = page
            && is_review(id)
        {
            self.review.read_again(ctx);
        }
        if ctx.github.access == Access::Ready {
            self.stale = [true; 5];
            self.load(ctx);
        }
    }
}

/// ⌃R: read the pull request's page (or its review) from GitHub again.
/// Not ⌘R, the app's Reload, nor ⇧⌘R, its Rename Tab; ⇧R is the review.
pub fn reread_key(key: &Key, m: Mods) -> bool {
    m.ctrl && !m.cmd && !m.shift && !m.alt && matches!(key, Key::Char(c) if c.eq_ignore_ascii_case("r") || c == "\u{12}")
}

/// The open list's answer of `page`, read `fetched_at` (tests of other
/// sections give it as the worker would).
#[cfg(test)]
pub(crate) fn open_listing(page: PrPage, fetched_at: i64) -> Listing {
    Listing { filter: PrFilter::Open, sort: PrSort::Updated, page, more: false, read: 0, fetched_at, offline: None }
}

/// The first page of filter `f` in the order `sort`, cached in `cache`
/// when read, and read from it when GitHub cannot be reached.
fn read_list(gh: &GitHub, f: PrFilter, sort: PrSort, cache: Option<&std::path::Path>, read: u64) -> Result<Listing, Error> {
    match gh.pull_requests(f, sort, None) {
        Ok(page) => {
            let fetched_at = epoch(SystemTime::now());
            if let Some(dir) = cache {
                // A cache that cannot be written is only a loss offline.
                let _ = gh.save_list(dir, f, sort, &Cached { value: page.clone(), fetched_at });
            }
            Ok(Listing { filter: f, sort, page, more: false, read, fetched_at, offline: None })
        }
        Err(e @ (Error::Offline(_) | Error::TimedOut)) => match cache.and_then(|dir| gh.load_list(dir, f, sort)) {
            Some(c) => Ok(Listing { filter: f, sort, page: c.value, more: false, read, fetched_at: c.fetched_at, offline: Some(e.to_string()) }),
            None => Err(e),
        },
        Err(e) => Err(e),
    }
}

impl Screen for Pulls {
    fn diff(&self, page: &Page, frame: &Frame, ctx: &Ctx) -> Option<Shown> {
        self.full(page).then(|| self.review.shown_diff(self.pull.detail_ref(), frame, ctx))?
    }

    fn view(&self, page: &Page, ctx: &Ctx) -> ScreenView {
        match page {
            Page::List => self.list_view(ctx),
            Page::Detail(id) if is_new(id) => self.create.view(ctx),
            Page::Detail(id) if is_review(id) => self.review.view(self.pull.detail_ref(), self.pull.summary(), ctx),
            Page::Detail(_) => {
                let extra = self.banner(ctx).filter(|_| self.checkout.is_some() || self.checkout_failed.is_some());
                self.pull.view(ctx, extra)
            }
        }
    }

    fn open(&mut self, page: &Page, row: usize, ctx: &Ctx) -> Option<Page> {
        if *page != Page::List {
            return None;
        }
        let pr = self.at(row, ctx)?.clone();
        let n = pr.number;
        self.pull.open(n, Some(pr), ctx);
        Some(Page::Detail(n.to_string()))
    }

    fn enter(&mut self, page: &Page, _row: Option<usize>, ctx: &Ctx) -> Reply {
        match page {
            Page::Detail(id) if is_new(id) => self.create.enter(ctx),
            Page::Detail(id) if is_review(id) => self.review.enter(),
            Page::Detail(_) => {
                let reply = self.pull.enter(ctx);
                self.take_review(ctx);
                self.take_jump(reply, ctx)
            }
            // The sort menu: ↩ sorts by the entry lit.
            Page::List if self.sorting => self.sort_by(self.sort_at, ctx),
            // Signed out, ↩ is the notice's button.
            Page::List if matches!(ctx.github.access, Access::NotSignedIn(_)) && ctx.repo.root.is_some() => {
                Reply::Command(Command::TypeAtPrompt(SIGN_IN.into()))
            }
            Page::List => Reply::Ignored,
        }
    }

    fn key(&mut self, page: &Page, row: Option<usize>, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        // ⌃R on a pull request's page or its review (`r` writes there; ⌘R
        // is the app's own Reload, ⇧⌘R its Rename Tab, ⇧R the review).
        if matches!(page, Page::Detail(id) if !is_new(id)) && reread_key(key, m) && !self.editing(page) {
            self.read_again(page, ctx);
            return Reply::Handled;
        }
        match page {
            Page::List => self.list_key(row, key, m, ctx),
            Page::Detail(id) if is_new(id) => self.create.key(key, m, ctx),
            Page::Detail(id) if is_review(id) => {
                let reply = self.review.key(key, m, self.pull.detail_ref(), ctx);
                self.follow_review(ctx);
                reply
            }
            Page::Detail(_) => {
                // A plain `c` only: ⌃C, ⌥C, ⌘C are not a checkout.
                if !self.pull.editing() && !m.cmd && !m.ctrl && !m.alt && *key == Key::Char("c".into()) {
                    return match self.pull.number() {
                        Some(n) => self.checkout(n, ctx),
                        None => Reply::Handled,
                    };
                }
                let reply = self.pull.key(key, m, ctx);
                self.take_review(ctx);
                self.take_jump(reply, ctx)
            }
        }
    }

    fn action(&mut self, page: &Page, index: u8, ctx: &Ctx) -> Reply {
        if let Page::Detail(id) = page {
            if is_new(id) {
                return self.create.action(index, ctx);
            }
            if is_review(id) {
                let reply = self.review.action(index, self.pull.detail_ref(), ctx);
                self.follow_review(ctx);
                return reply;
            }
            if index == pull::CHECKOUT {
                return match self.pull.number() {
                    Some(n) => self.checkout(n, ctx),
                    None => Reply::Handled,
                };
            }
            if index == pull::REFRESH {
                self.read_again(page, ctx);
                return Reply::Handled;
            }
            let reply = self.pull.action(index, ctx);
            self.take_review(ctx);
            return reply;
        }
        match index {
            BANNER => {
                self.refresh(ctx);
                Reply::Handled
            }
            i if (CHIP..CHIP + 5).contains(&i) => {
                self.set_filter(PrFilter::ALL[(i - CHIP) as usize], ctx);
                Reply::Handled
            }
            SORT => self.toggle_sorting(),
            NEW => self.new_pr(ctx),
            0 => match &ctx.github.access {
                Access::NotSignedIn(_) => Reply::Command(Command::TypeAtPrompt(SIGN_IN.into())),
                _ if ctx.repo.root.is_none() && ctx.repo.dir.is_some() => Reply::Command(Command::InitRepo),
                _ if self.current().is_some() && self.visible(ctx).is_empty() && ctx.filter.trim().is_empty() => {
                    self.set_filter(PrFilter::Open, ctx);
                    Reply::Handled
                }
                _ => {
                    self.refresh(ctx);
                    Reply::Handled
                }
            },
            _ => Reply::Ignored,
        }
    }

    fn item(&mut self, page: &Page, code: u32, ctx: &Ctx) -> Reply {
        match page {
            Page::List if (SORT_ITEM..SORT_ITEM + PrSort::ALL.len() as u32).contains(&code) => self.sort_by((code - SORT_ITEM) as usize, ctx),
            Page::Detail(id) if is_new(id) => self.create.item(code, ctx),
            Page::Detail(id) if !is_review(id) => {
                let reply = self.pull.item(code, ctx);
                self.take_review(ctx);
                reply
            }
            _ => Reply::Ignored,
        }
    }

    fn link(&mut self, page: &Page, index: u32, ctx: &Ctx) -> Reply {
        match page {
            Page::Detail(id) if is_review(id) => {
                let reply = self.review.link(index, self.pull.detail_ref(), ctx);
                self.follow_review(ctx);
                reply
            }
            Page::Detail(_) => {
                let reply = self.pull.link(index, ctx);
                self.take_jump(reply, ctx)
            }
            Page::List => Reply::Ignored,
        }
    }

    fn confirmed(&mut self, tag: &str, check: bool, _radio: usize, text: &str, ctx: &Ctx) -> Reply {
        if tag.starts_with("rv-") {
            let reply = self.review.confirmed(tag, text, self.pull.detail_ref(), ctx);
            self.follow_review(ctx);
            return reply;
        }
        let reply = self.pull.confirmed(tag, check, text, ctx);
        // A delete shows at once.
        self.follow_pull(ctx);
        reply
    }

    fn done(&mut self, d: Done, ctx: &Ctx) -> Reply {
        match d.tag {
            "prs-kept" => {
                if let Ok(k) = d.take::<Kept>().map_err(drop).and_then(|k| if k.sort == self.sort { Ok(k) } else { Err(()) }) {
                    let i = index(k.filter);
                    // Only until GitHub answered: what it said wins.
                    if self.lists[i].is_none()
                        && let Some(c) = k.list
                    {
                        self.lists[i] = Some(Listed { prs: c.value.prs, total: c.value.total, next: c.value.next, fetched_at: c.fetched_at, offline: None, kept: true });
                        self.relay(i);
                    }
                    if self.counts.is_none() {
                        self.counts = k.counts.map(|c| self.relay_counts(c));
                    }
                }
                Reply::Handled
            }
            "prs-save" => Reply::Handled,
            "prs-counts" => {
                if let Ok(c) = d.take::<PrCounts>() {
                    self.counts = Some(self.relay_counts(c));
                }
                Reply::Handled
            }
            "prs-open" | "prs-mine" | "prs-review" | "prs-draft" | "prs-merged" | "prs-more" => {
                let tag = d.tag;
                let r = d.take::<Listing>();
                // Read in another order than the one shown now: dropped
                // (the read in this order is out).
                if let Some(l) = r.as_ref().ok().filter(|l| l.sort != self.sort) {
                    // The last read of its list all the same: that list
                    // is not being read any more.
                    if tag != "prs-more" && l.read == self.reads[index(l.filter)] {
                        self.reading[index(l.filter)] = false;
                    }
                    return Reply::Handled;
                }
                if tag == "prs-more" {
                    // A page after the rows of an older read is dropped (the
                    // list was read again since it was asked); a newer one
                    // may be on its way.
                    if let Ok(l) = &r
                        && l.read != self.reads[index(l.filter)]
                    {
                        return Reply::Handled;
                    }
                    self.more = false;
                } else if let Some(&f) = PrFilter::ALL.iter().find(|&&f| list_tag(f) == tag) {
                    self.reading[index(f)] = false;
                    if let Err(e) = &r {
                        self.errors[index(f)] = Some(e.clone());
                    }
                }
                let Ok(l) = r else {
                    return Reply::Handled;
                };
                let i = index(l.filter);
                self.errors[i] = None;
                if l.more {
                    if let Some(cur) = self.lists[i].as_mut() {
                        for pr in l.page.prs {
                            if !cur.prs.iter().any(|p| p.number == pr.number) {
                                cur.prs.push(pr);
                            }
                        }
                        cur.next = l.page.next;
                        cur.total = l.page.total;
                        // Every page read so far, kept for the next time
                        // the list shows before GitHub answers.
                        if cur.offline.is_none()
                            && let Some((gh, dir)) = ctx.github.kept()
                        {
                            let (f, sort) = (l.filter, l.sort);
                            let list = Cached { value: PrPage { prs: cur.prs.clone(), total: cur.total, next: cur.next.clone() }, fetched_at: cur.fetched_at };
                            ctx.run(Job::new(CACHE_LANE, "prs-save", move |_| {
                                let _ = gh.save_list(&dir, f, sort, &list);
                                Ok::<_, Error>(())
                            }));
                        }
                    }
                } else {
                    self.lists[i] = Some(Listed { prs: l.page.prs, total: l.page.total, next: l.page.next, fetched_at: l.fetched_at, offline: l.offline, kept: false });
                }
                // What was just written, if GitHub's search does not have it yet.
                self.relay(i);
                Reply::Handled
            }
            "pr-checkout" => {
                self.checkout = None;
                if let Err(e) = d.take::<()>() {
                    self.checkout_failed = Some(e.to_string());
                }
                ctx.github.refresh();
                Reply::Handled
            }
            // The lists are read again after a new pull request, now and
            // once more shortly, by the panel (`touched`).
            t if t.starts_with("pr-new-") => self.create.done(d, ctx),
            t if t.starts_with("rv-") => {
                let reply = self.review.done(d, self.pull.detail_ref(), ctx);
                self.follow_review(ctx);
                reply
            }
            _ => {
                let detail = matches!(d.tag, "pr-detail" | "pr-kept");
                let reply = self.pull.done(d, ctx);
                if detail {
                    // A read from before a write GitHub has not caught up
                    // with: what the write changed stays.
                    self.relay_detail();
                    self.review.on_detail(self.pull.detail_ref(), ctx);
                }
                // Merged, closed, retitled: the lists and the store too
                // (they are read again by the panel, `touched`).
                self.follow_pull(ctx);
                reply
            }
        }
    }

    fn reload(&mut self, _page: &Page, _ctx: &Ctx) {
        // Read again when shown; the panel opened on this section reads
        // at once (`shown`).
        self.asked = None;
    }

    fn changed(&mut self, page: &Page, ctx: &Ctx) {
        if self.seen {
            self.load_kept(ctx);
        }
        self.follow_store(page, ctx);
    }

    fn shown(&mut self, page: &Page, ctx: &Ctx) {
        self.seen = true;
        self.sync_sort(ctx);
        // Signed in since, gh installed, back online: checked again; and a
        // read of the store that failed is tried again (never by itself).
        if matches!(ctx.github.access, Access::NotSignedIn(_) | Access::GhMissing | Access::Offline(_) | Access::Failed(_)) || ctx.github.error.is_some() {
            ctx.github.refresh();
        }
        self.sync_page(page, ctx);
        self.load_kept(ctx);
        if reachable(ctx) {
            self.round = ctx.github.round;
            self.load_if_old(ctx);
            if let Page::Detail(_) = page {
                self.pull.load_if_old(ctx);
            }
        }
    }

    fn moved(&mut self, page: &Page, row: Option<usize>, ctx: &Ctx) {
        if *page == Page::List {
            self.more(row, ctx);
        }
    }

    fn forget(&mut self) {
        // The order chosen in each repository stays for the session.
        *self = Pulls { sorts: std::mem::take(&mut self.sorts), ..Pulls::default() };
    }

    fn due(&mut self, now: Instant, ctx: &Ctx) -> (bool, Option<Instant>) {
        let mut asked = false;
        // The lists again a little after a write here (a pull request
        // opened, a review submitted): GitHub's search has it only after
        // a moment.
        if self.rechecks.first().is_some_and(|&t| t <= now) {
            self.rechecks.retain(|&t| t > now);
            // The other filters' lists are read when chosen.
            self.stale = [true; 5];
            if self.seen && ctx.github.access == Access::Ready {
                self.load(ctx);
                asked = true;
            }
        }
        self.expects.retain(|e| e.until > now);
        let (pulled, next) = self.pull.due(now, ctx);
        let next = match (self.rechecks.first().copied(), next) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        (asked || pulled, next)
    }

    fn touched(&mut self, t: &Touches, page: &Page, ctx: &Ctx) {
        let now = Instant::now();
        // The pull request shown, whether its page is in view or under the
        // review, or the list is on top with the page left behind.
        if t.pr || t.files {
            self.pull.touched(t, now, ctx);
        }
        if t.lists {
            self.stale = [true; 5];
            self.rechecks = touch::RECHECKS.iter().map(|d| now + *d).collect();
            if self.seen && ctx.github.access == Access::Ready {
                self.load(ctx);
            }
        }
        // The form of a new pull request: its commits and whether its
        // branch is pushed.
        if (t.status || t.refs) && matches!(page, Page::Detail(id) if is_new(id)) {
            self.create.touched(ctx);
        }
    }

    fn back(&mut self, page: &Page, ctx: &Ctx) {
        if !reachable(ctx) {
            return;
        }
        match page {
            Page::List => {
                if self.asked.is_none_or(|t| t.elapsed().as_secs() > super::BACK_AFTER) && !self.reading[index(self.filter.0)] {
                    self.load(ctx);
                }
            }
            Page::Detail(id) if is_new(id) => {}
            Page::Detail(_) => self.pull.back(ctx),
        }
    }

    fn menu_open(&self, page: &Page) -> bool {
        match page {
            Page::List => self.sorting,
            Page::Detail(id) if is_new(id) => self.create.menu_open(),
            Page::Detail(id) if is_review(id) => false,
            Page::Detail(_) => self.pull.menu_open(),
        }
    }

    fn menu_owns(&self, page: &Page, hit: &crate::ui::Hit) -> bool {
        use crate::ui::Hit;
        match page {
            // The sort menu's entries; the sort button closes it.
            Page::List => matches!(*hit, Hit::GitItem(c) if (SORT_ITEM..SORT_ITEM + PrSort::ALL.len() as u32).contains(&c)) || *hit == Hit::GitAction(SORT),
            Page::Detail(id) if is_new(id) => self.create.menu_owns(hit),
            Page::Detail(id) if is_review(id) => false,
            Page::Detail(_) => self.pull.menu_owns(hit),
        }
    }

    fn close_menu(&mut self) {
        self.sorting = false;
        self.create.close_menu();
        self.pull.close_menu();
    }

    fn dismiss(&mut self) {
        self.pull.dismiss();
    }

    fn expire(&mut self, now: Instant) -> (bool, Option<Instant>) {
        self.pull.expire(now)
    }

    fn escape(&mut self, page: &Page) -> bool {
        if *page == Page::List && self.sorting {
            self.sorting = false;
            return true;
        }
        match page {
            Page::Detail(id) if is_new(id) => self.create.escape(),
            Page::Detail(id) if is_review(id) => self.review.escape(),
            Page::Detail(_) => self.pull.escape(),
            Page::List => false,
        }
    }

    fn row_id(&self, page: &Page, row: usize, ctx: &Ctx) -> Option<String> {
        match page {
            Page::List => self.at(row, ctx).map(|p| p.number.to_string()),
            Page::Detail(_) => None,
        }
    }

    fn row_of(&self, page: &Page, id: &str, ctx: &Ctx) -> Option<usize> {
        match page {
            Page::List => self.visible(ctx).iter().position(|p| p.number.to_string() == id).map(|i| i + 1),
            Page::Detail(_) => None,
        }
    }

    fn scroll(&mut self, page: &Page, points: f32, ctx: &Ctx) -> bool {
        match page {
            Page::Detail(id) if is_new(id) => self.create.scroll(points, ctx),
            Page::Detail(id) if is_review(id) => self.review.scroll(points, self.pull.detail_ref(), ctx),
            Page::Detail(_) => self.pull.scroll(points, ctx),
            Page::List => false,
        }
    }

    fn editing(&self, page: &Page) -> bool {
        match page {
            Page::Detail(id) if is_new(id) => self.create.editing(),
            Page::Detail(id) if is_review(id) => self.review.editing(),
            Page::Detail(_) => self.pull.editing(),
            Page::List => false,
        }
    }

    fn insert(&mut self, text: &str, ctx: &Ctx) {
        if self.create.editing() {
            self.create.insert(text);
        } else if self.review.editing() {
            self.review.insert(text);
        } else {
            self.pull.insert(text, ctx);
        }
    }

    fn preedit(&mut self, text: String, ctx: &Ctx) {
        if self.create.editing() {
            self.create.preedit(text);
        } else if self.review.editing() {
            self.review.preedit(text);
        } else {
            self.pull.preedit(text, ctx);
        }
    }

    fn end_composition(&mut self) -> bool {
        self.review.end_composition() | self.pull.end_composition()
    }

    fn leave_field(&mut self) {
        self.create.leave_field();
        self.review.leave_field();
        self.pull.leave_field();
    }

    fn full(&self, page: &Page) -> bool {
        matches!(page, Page::Detail(id) if is_review(id))
    }

    fn shortcuts(&self) -> Vec<(Vec<String>, String)> {
        let k = |keys: &[&str], what: &str| (keys.iter().map(|s| s.to_string()).collect(), what.to_string());
        vec![
            k(&["1–5"], "Switch filter"),
            k(&["s"], "Sort…"),
            k(&["n"], "New pull request, of the branch checked out"),
            k(&["c"], "Check out branch"),
            k(&["o"], "Open on GitHub"),
            k(&["y"], "Copy link"),
            k(&["r"], "Read again from GitHub"),
        ]
    }

    fn sheet_first(&self, page: &Page) -> Option<String> {
        match page {
            Page::Detail(id) if is_new(id) => Some("New pull request".into()),
            Page::Detail(id) if is_review(id) => Some("Review".into()),
            Page::Detail(_) => Some("Pull request".into()),
            _ => None,
        }
    }

    fn more_shortcuts(&self) -> Vec<(String, screen::Shortcuts)> {
        vec![("Pull request".into(), pull::shortcuts()), ("Review".into(), review::shortcuts()), ("New pull request".into(), create::shortcuts())]
    }
}

/// The form of a new pull request ("new:feat/x").
fn is_new(id: &str) -> bool {
    create::head_of(id).is_some()
}

/// The review of a pull request ("418:review").
fn is_review(id: &str) -> bool {
    id.ends_with(":review")
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(super) mod review_tests;
#[cfg(test)]
mod conversation_tests;
#[cfg(test)]
mod create_tests;
#[cfg(test)]
mod merge_tests;
#[cfg(test)]
mod rich_tests;
#[cfg(test)]
mod touch_tests;
#[cfg(test)]
mod cache_tests;
