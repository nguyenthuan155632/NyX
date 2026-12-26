//! A new pull request, as GitHub's "Open a pull request" page: the branch
//! to merge into (the base) and the one to merge (the head), the title and
//! the description in one field (the first line is the title, as in a
//! commit message), Draft, and Create. The description starts from the
//! repository's template, else from the commits. A head that is not on
//! GitHub yet, or has commits it lacks, is pushed first, on a click or `p`.
//! After it is created, its page opens.

use std::path::Path;

use nyx_git::github::{BranchPr, NewPullRequest, PrState};
use nyx_git::{Commit, Error, LogQuery, LogScope, Repo};

use super::github::{Access, WRITE_LANE};
use super::list::Page;
use super::screen::{self, Command, Ctx, Reply};
use super::textarea::{Edit, TextArea};
use super::worker::{Done, Job, READ, REMOTE};
use super::{Key, Mods, Section};
use crate::ui::git::cards::FieldView;
use crate::ui::git::popover::{PopRow, Popover};
use crate::ui::git::pr::{Dock, ItemControl, PullKind, PullRow, PullView, ReplyView};
use crate::ui::git::{ActionView, Body, ButtonKind, ButtonView, Hint, Icon, ScreenView, Span, Tone};

/// ← Pull requests.
pub const BACK: u8 = 40;
/// Create pull request (⌘↩).
pub const CREATE: u8 = 41;
/// The field: a click gives it the keys.
pub const FIELD: u8 = 42;
/// Push the head first (`p`).
pub const PUSH: u8 = 43;
/// The head's pull request, when it has one.
pub const OPEN: u8 = 44;
/// The base's menu (`b`).
pub const BASE: u8 = 45;
/// Draft (`d`).
pub const DRAFT: u8 = 46;
/// Esc of the field: lets it go, keeps the text.
pub const CANCEL: u8 = 47;
/// An entry of the base's menu: `MENU + i` (`Hit::GitItem`).
pub const MENU: u32 = 0xFE00_0000;

/// The page's id in Pull requests: "new:feat/x".
pub fn page(head: &str) -> Page {
    Page::Detail(format!("new:{head}"))
}

/// The head of a page id of this page.
pub fn head_of(id: &str) -> Option<&str> {
    id.strip_prefix("new:").filter(|h| !h.is_empty())
}

/// Where the head stands against its branch on GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pushed {
    /// GitHub has every commit of it (and maybe more: `behind`).
    Yes { behind: u32 },
    /// Not on the remote yet.
    No,
    /// Commits GitHub does not have yet.
    Ahead(u32),
    /// Both sides have commits the other lacks.
    Diverged { ahead: u32, behind: u32 },
}

/// What the form is made from, read from the repository.
#[derive(Clone, Debug, PartialEq)]
pub struct Prep {
    pub head: String,
    pub base: String,
    /// The commits of `head` that `base` lacks, newest first.
    pub commits: Vec<Commit>,
    /// The branches on origin it may go into, the default first.
    pub bases: Vec<String>,
    pub pushed: Pushed,
    /// The remote branch pushed to ("origin/feat/x").
    pub remote: String,
    /// The repository's pull request template.
    pub template: Option<String>,
}

/// Where GitHub looks for a pull request template, in its order.
const TEMPLATES: &[&str] = &[".github/pull_request_template.md", "pull_request_template.md", "docs/pull_request_template.md"];

/// The template of the repository at `root`, case aside, capped.
fn template(root: &Path) -> Option<String> {
    for want in TEMPLATES {
        let (dir, name) = want.rsplit_once('/').unwrap_or(("", want));
        let Ok(entries) = std::fs::read_dir(root.join(dir)) else {
            continue;
        };
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().eq_ignore_ascii_case(name) {
                let text = std::fs::read(e.path()).ok()?;
                let text = String::from_utf8_lossy(&text[..text.len().min(64 * 1024)]).into_owned();
                return Some(text.trim().to_string()).filter(|t| !t.is_empty());
            }
        }
    }
    None
}

/// Read what the form needs for `head` into `base` (the default branch
/// when `None`): on the worker.
pub fn prep(r: &Repo, head: &str, base: Option<&str>, now: i64) -> Result<Prep, Error> {
    let all = r.branches(now)?;
    let local = all.local.iter().find(|b| b.name == head).ok_or_else(|| Error::Other(format!("{head} is not a branch here.")))?;
    let origin = all.remotes.iter().find(|x| x.name == "origin").or(all.remotes.first());
    let mut bases: Vec<String> = origin.map(|o| o.branches.iter().map(|b| b.branch.clone()).filter(|b| b != head && b != "HEAD").collect()).unwrap_or_default();
    let default = all.base.clone();
    if let Some(d) = &default
        && let Some(i) = bases.iter().position(|b| b == d)
    {
        let d = bases.remove(i);
        bases.insert(0, d);
    }
    bases.truncate(30);
    let base = base.map(str::to_string).or(default).or_else(|| bases.first().cloned()).ok_or_else(|| Error::Other("No branch on GitHub to merge into.".into()))?;
    let remote = origin.map(|o| o.name.clone()).unwrap_or_else(|| "origin".into());
    // Compare with the base as GitHub has it, when fetched.
    let base_rev = if origin.is_some_and(|o| o.branches.iter().any(|b| b.branch == base)) { format!("{remote}/{base}") } else { base.clone() };
    let commits = r.log(&LogQuery { scope: LogScope::Rev(format!("{base_rev}..refs/heads/{head}")), limit: 100, ..LogQuery::default() })?;
    let target = r.push_target(head)?;
    let pushed = match (&target.tracking, &local.upstream, &local.upstream_remote) {
        (None, _, _) => Pushed::No,
        (Some(_), Some(u), Some(_)) if u.name == format!("{}/{}", target.remote, target.branch) => match (u.ahead, u.behind) {
            (0, behind) => Pushed::Yes { behind },
            (ahead, 0) => Pushed::Ahead(ahead),
            (ahead, behind) => Pushed::Diverged { ahead, behind },
        },
        (Some(t), _, _) => {
            if r.resolve(t).ok().as_deref() == Some(local.sha.as_str()) {
                Pushed::Yes { behind: 0 }
            } else {
                Pushed::Ahead(0)
            }
        }
    };
    Ok(Prep { head: head.into(), base, commits, bases, pushed, remote: format!("{}/{}", target.remote, target.branch), template: template(r.root()) })
}

/// The field's first text: the title (the commit's subject for one commit,
/// else the branch's name in words), a blank line, the template or what
/// the commits say.
pub fn prefill(p: &Prep) -> String {
    let title = match p.commits.as_slice() {
        [one] => one.subject.clone(),
        _ => {
            let name = p.head.rsplit('/').next().unwrap_or(&p.head).replace(['-', '_'], " ");
            let mut c = name.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    };
    let body = match (&p.template, p.commits.as_slice()) {
        (Some(t), _) => t.clone(),
        (None, [one]) => one.body.trim().to_string(),
        (None, many) => many.iter().rev().map(|c| format!("- {}", c.subject)).collect::<Vec<_>>().join("\n"),
    };
    if body.is_empty() { title } else { format!("{title}\n\n{body}") }
}

/// Title (the first line) and description (the rest) of the field.
pub fn split(text: &str) -> (String, String) {
    let text = text.trim_start_matches(['\n', ' ']);
    let (title, body) = text.split_once('\n').unwrap_or((text, ""));
    (title.trim().to_string(), body.trim().to_string())
}

#[derive(Default)]
pub struct Create {
    head: Option<String>,
    /// The base chosen; `None` until the read says the default.
    base: Option<String>,
    prep: Option<Result<Prep, String>>,
    reading: bool,
    text: TextArea,
    /// The field was typed in: a new read keeps it.
    touched: bool,
    typing: bool,
    draft: bool,
    /// The base's menu is open, its keys' selection here.
    menu: Option<usize>,
    /// The form's rows scrolled this far (points): on a small window the
    /// field leaves them little room, and the commits, the base's menu and
    /// Push first are reached by the wheel.
    scroll: f32,
    pushing: bool,
    creating: bool,
    /// Why the last push or create failed.
    failed: Option<(String, String)>,
}

impl Create {
    /// Show the form for `head`; a form for another head starts afresh.
    pub fn open(&mut self, head: &str, ctx: &Ctx) {
        if self.head.as_deref() != Some(head) {
            *self = Create { head: Some(head.into()), typing: true, ..Create::default() };
        }
        if self.prep.is_none() && !self.reading {
            self.read(ctx);
        }
    }

    /// A write changed the repository (a commit, a push, from any
    /// screen): the commits and whether the branch is pushed are read
    /// again, the text typed stays.
    pub fn touched(&mut self, ctx: &Ctx) {
        if self.head.is_some() && !self.reading && !self.pushing {
            self.read(ctx);
        }
    }

    fn read(&mut self, ctx: &Ctx) {
        let Some(head) = self.head.clone() else {
            return;
        };
        self.reading = true;
        let base = self.base.clone();
        let now = super::shared::epoch(ctx.now);
        ctx.run(Job::on_repo(READ, "pr-new-prep", move |r| Ok::<_, Error>((head.clone(), prep(r, &head, base.as_deref(), now)))));
    }

    pub fn editing(&self) -> bool {
        self.typing && self.prep.as_ref().is_some_and(Result::is_ok)
    }

    pub fn insert(&mut self, text: &str) {
        if self.editing() {
            self.text.insert(text);
            self.touched = true;
        }
    }

    pub fn preedit(&mut self, text: String) {
        if self.editing() {
            self.text.preedit = text;
        }
    }

    pub fn leave_field(&mut self) {
        self.typing = false;
    }

    fn prepared(&self) -> Option<&Prep> {
        self.prep.as_ref().and_then(|p| p.as_ref().ok())
    }

    /// The head's pull request on GitHub, open or draft.
    fn existing<'a>(&self, ctx: &'a Ctx) -> Option<&'a BranchPr> {
        ctx.github.branch_pull_request(self.head.as_deref()?).filter(|p| matches!(p.state, PrState::Open | PrState::Draft))
    }

    /// Why Create is off, if it is.
    fn blocked(&self, ctx: &Ctx) -> Option<String> {
        self.why_not(ctx).map(|(_, long)| long)
    }

    /// Why Create is off: in a few words (beside the button, which leaves
    /// a line little room), and in full (over the field, wrapped).
    fn why_not(&self, ctx: &Ctx) -> Option<(&'static str, String)> {
        let p = self.prepared()?;
        if let Some(pr) = self.existing(ctx) {
            return Some(("Already open", format!("{} already has #{} open.", p.head, pr.number)));
        }
        if ctx.github.access != Access::Ready || ctx.github.info.is_none() {
            return Some(("GitHub not read yet", "GitHub is not read yet.".into()));
        }
        if p.head == p.base {
            return Some(("Choose another base", "Choose another branch to merge into.".into()));
        }
        match p.pushed {
            Pushed::No => return Some(("Push first (p)", format!("{} is not on GitHub yet: push it first.", p.head))),
            Pushed::Ahead(_) => return Some(("Push first (p)", format!("{} has commits GitHub does not have: push them first.", p.head))),
            Pushed::Diverged { .. } => return Some(("Pull, then push", format!("{} and {} have each moved: pull, then push.", p.head, p.remote))),
            Pushed::Yes { .. } => {}
        }
        if p.commits.is_empty() {
            return Some(("Nothing to merge", format!("{} has no commits that {} lacks.", p.head, p.base)));
        }
        if split(&self.text.text).0.is_empty() {
            return Some(("Write a title", "The first line is the title: write one.".into()));
        }
        None
    }

    /// Characters a line of the field holds at `width` points of body: it
    /// wraps there (the interface font, 12.5 points, in the dock's padding).
    fn field_cols(ctx: &Ctx) -> super::textarea::Wrap {
        super::textarea::ui_wrap(ctx.width - 2.0 * 12.0, 12.5)
    }

    /// Rows of the field: its text's, wrapped, between 3 and as many as
    /// leave half the body to the form above it.
    fn field_rows(&self, ctx: &Ctx) -> usize {
        let most = (3..=14).rev().find(|&r| ReplyView::height_for(r) <= ctx.room * 0.5).unwrap_or(3);
        self.text.rows_wrapped(Self::field_cols(ctx)).clamp(3, most)
    }

    fn can_push(&self) -> bool {
        self.prepared().is_some_and(|p| matches!(p.pushed, Pushed::No | Pushed::Ahead(_)))
    }

    pub fn view(&self, ctx: &Ctx) -> ScreenView {
        let head = self.head.clone().unwrap_or_default();
        let footer = if self.editing() {
            vec![Hint::new(&["⌘↩"], "create"), Hint::new(&["Esc"], "leave the field")]
        } else if self.menu.is_some() {
            vec![Hint::new(&["j", "k"], "move"), Hint::new(&["↩"], "choose"), Hint::new(&["Esc"], "close")]
        } else {
            [
                Some(Hint::new(&["⌘↩"], "create")),
                Some(Hint::new(&["↩"], "write")),
                Some(Hint::new(&["b"], "base")),
                Some(Hint::new(&["d"], "draft")),
                self.can_push().then(|| Hint::new(&["p"], "push")),
                Some(Hint::new(&["Esc"], "back")),
            ]
            .into_iter()
            .flatten()
            .collect()
        };
        let p = match &self.prep {
            None => return ScreenView { body: screen::loading(&format!("Reading {head}…"), Icon::PullRequest), footer, ..ScreenView::default() },
            Some(Err(e)) => {
                let body = screen::empty(Icon::Warning, Tone::Danger, &format!("Could not read {head}"), vec![Span::plain(e)], vec![btn("Back", Some("Esc"), ButtonKind::Default)]);
                return ScreenView { body, footer, ..ScreenView::default() };
            }
            Some(Ok(p)) => p,
        };
        let (rows, dock, room, _) = self.laid(p, ctx);
        let top = self.top(&rows, room);
        let mut y = 0.0;
        let rows = rows
            .into_iter()
            .filter_map(|r| {
                let at = y - top;
                y += r.height;
                // Rows partly in view too: the drawing cuts them.
                (at + r.height > 0.5 && at < room - 0.5).then_some((at, r))
            })
            .collect();
        let banner = self.failed.as_ref().map(|(strong, text)| crate::ui::git::BannerView { strong: strong.clone(), text: text.clone(), action: None });
        let popover = self.menu.map(|sel| {
            let rows = p
                .bases
                .iter()
                .enumerate()
                .map(|(i, b)| PopRow::Item { label: b.clone(), keys: None, note: None, selected: i == sel, off: false, danger: false, current: *b == p.base, hit: crate::ui::Hit::GitItem(MENU + i as u32) })
                .collect();
            Popover { anchor: crate::ui::Hit::GitItem(BASE as u32), rows, width: 200.0 }
        });
        ScreenView { banner, body: Body::Pull(PullView { rows, dock: Some(dock), room, pinned: None }), footer, popover, ..ScreenView::default() }
    }

    /// The scroll, inside the rows.
    fn top(&self, rows: &[PullRow], room: f32) -> f32 {
        within(self.scroll, rows, room)
    }

    /// The form of `p`: its rows, the field's dock, the room the rows have
    /// above it, and where the base's button is in them while its menu
    /// is open (top, bottom).
    fn laid(&self, p: &Prep, ctx: &Ctx) -> (Vec<PullRow>, Dock, f32, Option<(f32, f32)>) {
        let head = self.head.clone().unwrap_or_default();
        let mut rows: Vec<PullRow> = Vec::new();
        let back = ActionView { button: btn("Pull requests", Some("Esc"), ButtonKind::Ghost), action: BACK };
        rows.push(PullRow { height: 40.0, kind: PullKind::Top { back, buttons: Vec::new() }, ..PullRow::default() });
        rows.push(PullRow { height: 30.0, kind: PullKind::Title { text: "Open a pull request".into(), number: None }, ..PullRow::default() });
        let mut text = vec![Span::plain("Merge "), Span::mono(&p.commits.len().to_string()), Span::plain(if p.commits.len() == 1 { " commit into " } else { " commits into " })];
        text.push(Span::mono(&p.base));
        text.push(Span::plain(" from "));
        text.push(Span::mono(&p.head));
        rows.push(PullRow { height: 26.0, kind: PullKind::Text { spans: text, size: 13.0, bold: false }, ..PullRow::default() });
        // Base and Draft, as buttons; the base's menu right under them.
        let base = ItemControl::Button { button: btn(&format!("base: {} ▾", p.base), Some("b"), ButtonKind::Default), hit: BASE as u32 };
        let draft = ItemControl::Button { button: btn(if self.draft { "☑ Draft" } else { "☐ Draft" }, Some("d"), ButtonKind::Ghost), hit: DRAFT as u32 };
        let at: f32 = rows.iter().map(|r| r.height).sum();
        rows.push(PullRow { height: 32.0, kind: PullKind::Controls { left: vec![base, draft], right: Vec::new() }, ..PullRow::default() });
        // The base's menu opens over the form, under its button.
        let menu = self.menu.map(|_| (at, at + 32.0));
        // Where the head stands on GitHub, with Push first.
        let push_button = |label: &str| Some(ActionView { button: ButtonView { disabled: self.pushing, ..btn(if self.pushing { "Pushing…" } else { label }, Some("p"), ButtonKind::Primary) }, action: PUSH });
        let (icon, tone, said, button) = match &p.pushed {
            Pushed::No => (Icon::Push, Tone::Amber, "Not on GitHub yet.".to_string(), push_button("Push first")),
            Pushed::Ahead(0) => (Icon::Push, Tone::Amber, format!("Has commits {} does not.", p.remote), push_button("Push first")),
            Pushed::Ahead(n) => (Icon::Push, Tone::Amber, format!("{n} commit{} {} does not have.", if *n == 1 { "" } else { "s" }, p.remote), push_button("Push first")),
            Pushed::Diverged { ahead, behind } => (Icon::Warning, Tone::Danger, format!("{ahead} ahead and {behind} behind {}: pull, then push.", p.remote), None),
            Pushed::Yes { behind: 0 } => (Icon::Check, Tone::Mint, format!("{} is on GitHub.", p.remote), None),
            Pushed::Yes { behind } => (Icon::Pull, Tone::Amber, format!("{} has {behind} commit{} you have not pulled; they go in too.", p.remote, if *behind == 1 { "" } else { "s" }), None),
        };
        rows.push(PullRow { height: 30.0, kind: PullKind::Note { icon, tone, text: said, buttons: button.into_iter().collect() }, ..PullRow::default() });
        // Why Create is off, whole: wrapped, not cut beside the button.
        let why = self.why_not(ctx);
        if let Some((_, long)) = &why {
            for line in super::markdown::wrap_plain(long, 12.5, (ctx.width - 8.0).max(120.0)) {
                rows.push(PullRow { height: 20.0, kind: PullKind::Text { spans: vec![Span::plain(&line).tone(Tone::Dim)], size: 12.5, bold: false }, ..PullRow::default() });
            }
        }
        if let Some(pr) = self.existing(ctx) {
            let open = ActionView { button: btn(&format!("Open #{}", pr.number), Some("o"), ButtonKind::Default), action: OPEN };
            rows.push(PullRow { height: 30.0, kind: PullKind::Note { icon: Icon::PullRequest, tone: Tone::Text2, text: format!("#{} is open.", pr.number), buttons: vec![open] }, ..PullRow::default() });
        }
        if p.template.is_some() {
            rows.push(PullRow { height: 24.0, kind: PullKind::Note { icon: Icon::Comment, tone: Tone::Dim, text: "The description starts from the repository's template.".into(), buttons: Vec::new() }, ..PullRow::default() });
        }
        // The commits, as the form on GitHub lists them.
        if !p.commits.is_empty() {
            rows.push(PullRow { height: 26.0, kind: PullKind::Heading { title: "Commits".into(), note: p.commits.len().to_string() }, ..PullRow::default() });
            for c in &p.commits {
                rows.push(PullRow { height: 24.0, kind: PullKind::Commit { sha: c.short_sha.clone(), subject: c.subject.clone(), age: None, avatar: None, ci: None }, ..PullRow::default() });
            }
        }
        let label = match (self.creating, self.draft) {
            (true, _) => "Creating…",
            (false, true) => "Create draft pull request",
            (false, false) => "Create pull request",
        };
        let rows_n = self.field_rows(ctx);
        let field = FieldView {
            area: self.text.view_wrapped(rows_n, Self::field_cols(ctx)),
            placeholder: "Title on the first line, then a blank line and the description.".into(),
            focused: self.editing(),
            rows: rows_n,
            action: FIELD,
            button: Some(ActionView { button: ButtonView { disabled: why.is_some() || self.creating, ..btn(label, Some("⌘↩"), ButtonKind::Primary) }, action: CREATE }),
            note: why.map(|(short, _)| short.to_string()),
            hints: Vec::new(),
            mono: false,
        };
        let cancel = self.editing().then(|| ActionView { button: btn("Done", Some("Esc"), ButtonKind::Ghost), action: CANCEL });
        let dock = Dock::Reply(ReplyView { title: format!("Title and description of {head}"), field, cancel });
        let room = (ctx.room - dock.height()).max(0.0);
        (rows, dock, room, menu)
    }

    /// The wheel over the form: its rows scroll.
    pub fn scroll(&mut self, points: f32, ctx: &Ctx) -> bool {
        let Some(p) = self.prepared() else {
            return false;
        };
        let (rows, _, room, _) = self.laid(p, ctx);
        self.scroll = within(self.top(&rows, room) + points, rows.as_slice(), room);
        true
    }

    /// Scroll so the base's button shows, as its menu opens under it.
    fn reveal_menu(&mut self, ctx: &Ctx) {
        let Some(p) = self.prepared() else {
            return;
        };
        let (rows, _, room, menu) = self.laid(p, ctx);
        let Some((a, b)) = menu else {
            return;
        };
        if b > self.scroll + room {
            self.scroll = b - room;
        }
        if a < self.scroll {
            self.scroll = a;
        }
        self.scroll = self.top(&rows, room);
    }

    /// ⌘↩ or Create: the pull request, as the field and the buttons say.
    fn create(&mut self, ctx: &Ctx) -> Reply {
        if self.creating {
            return Reply::Handled;
        }
        if let Some(why) = self.blocked(ctx) {
            self.failed = Some(("Not created.".into(), why));
            return Reply::Handled;
        }
        let (Some(p), Some(info), Some(gh)) = (self.prepared().cloned(), ctx.github.info.clone(), ctx.github.handle().cloned()) else {
            return Reply::Handled;
        };
        let (title, body) = split(&self.text.text);
        let new = NewPullRequest { base: p.base, head: p.head.clone(), title, body, draft: self.draft };
        self.creating = true;
        self.typing = false;
        self.failed = None;
        let head = p.head;
        ctx.run(Job::new(WRITE_LANE, "pr-new-create", move |_| Ok::<_, Error>((head.clone(), gh.create_pull_request(&info.id, &new)))));
        Reply::Handled
    }

    fn push(&mut self, ctx: &Ctx) -> Reply {
        if !self.can_push() || self.pushing {
            return Reply::Handled;
        }
        let Some(head) = self.head.clone() else {
            return Reply::Handled;
        };
        if ctx.git.running(REMOTE).is_some() {
            self.failed = Some(("Not pushed.".into(), "Another push, pull or fetch is running.".into()));
            return Reply::Handled;
        }
        self.pushing = true;
        self.failed = None;
        ctx.run(Job::on_repo(REMOTE, "pr-new-push", move |r| Ok::<_, Error>((head.clone(), r.push_branch(&head, nyx_git::PushMode::Normal)))));
        Reply::Handled
    }

    fn choose_base(&mut self, i: usize, ctx: &Ctx) -> Reply {
        self.menu = None;
        let Some(b) = self.prepared().and_then(|p| p.bases.get(i)).cloned() else {
            return Reply::Handled;
        };
        if self.prepared().is_some_and(|p| p.base == b) {
            return Reply::Handled;
        }
        self.base = Some(b);
        self.read(ctx);
        Reply::Handled
    }

    fn toggle_menu(&mut self) {
        self.menu = match self.menu {
            Some(_) => None,
            None => self.prepared().filter(|p| !p.bases.is_empty()).map(|p| p.bases.iter().position(|b| *b == p.base).unwrap_or(0)),
        };
    }

    pub fn action(&mut self, index: u8, ctx: &Ctx) -> Reply {
        match index {
            BACK => Reply::Command(Command::Back),
            CREATE => self.create(ctx),
            FIELD => {
                self.typing = self.prepared().is_some();
                self.menu = None;
                Reply::Handled
            }
            CANCEL => {
                self.typing = false;
                Reply::Handled
            }
            PUSH => self.push(ctx),
            OPEN => match self.existing(ctx) {
                Some(pr) => Reply::Command(Command::Show(Section::PullRequests, Page::Detail(pr.number.to_string()))),
                None => Reply::Handled,
            },
            _ => Reply::Ignored,
        }
    }

    pub fn item(&mut self, code: u32, ctx: &Ctx) -> Reply {
        match code {
            c if c >= MENU => self.choose_base((c - MENU) as usize, ctx),
            c if c == BASE as u32 => {
                self.toggle_menu();
                self.reveal_menu(ctx);
                Reply::Handled
            }
            c if c == DRAFT as u32 => {
                self.draft = !self.draft;
                Reply::Handled
            }
            _ => Reply::Ignored,
        }
    }

    /// The base's menu is open.
    pub fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// A click on `hit` is on the base's menu: an entry, or the base's
    /// button (which closes it).
    pub fn menu_owns(&self, hit: &crate::ui::Hit) -> bool {
        matches!(*hit, crate::ui::Hit::GitItem(c) if c >= MENU || c == BASE as u32)
    }

    pub fn close_menu(&mut self) {
        self.menu = None;
    }

    /// Esc: the menu, then the field, close before the page.
    pub fn escape(&mut self) -> bool {
        if self.menu.is_some() {
            self.menu = None;
            return true;
        }
        false
    }

    pub fn enter(&mut self, ctx: &Ctx) -> Reply {
        if let Some(i) = self.menu {
            return self.choose_base(i, ctx);
        }
        self.typing = self.prepared().is_some();
        Reply::Handled
    }

    pub fn key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        if m.cmd && *key == Key::Enter && !m.shift && !m.alt && !m.ctrl {
            return self.create(ctx);
        }
        if self.editing() {
            if *key == Key::Escape {
                self.typing = false;
                return Reply::Handled;
            }
            self.text.wrap = Self::field_cols(ctx);
            return match self.text.key(key, m) {
                Edit::Paste => Reply::Paste,
                Edit::Ignored => Reply::Ignored,
                _ => {
                    self.touched = true;
                    Reply::Handled
                }
            };
        }
        if m.cmd || m.ctrl || m.alt {
            return Reply::Ignored;
        }
        if let Some(sel) = self.menu {
            let n = self.prepared().map_or(0, |p| p.bases.len()).max(1);
            let step = match key {
                Key::Down => 1,
                Key::Up => -1,
                Key::Char(c) if c == "j" => 1,
                Key::Char(c) if c == "k" => -1,
                Key::Char(c) if c == "b" => {
                    self.menu = None;
                    return Reply::Handled;
                }
                _ => return Reply::Handled,
            };
            self.menu = Some((sel as isize + step).rem_euclid(n as isize) as usize);
            return Reply::Handled;
        }
        if let Key::Char(c) = key {
            match c.as_str() {
                "b" => {
                    self.toggle_menu();
                    self.reveal_menu(ctx);
                }
                "d" => self.draft = !self.draft,
                "p" => return self.push(ctx),
                "e" => self.typing = self.prepared().is_some(),
                "o" => return self.action(OPEN, ctx),
                "r" if !self.reading => self.read(ctx),
                _ => {}
            }
        }
        Reply::Handled
    }

    /// The answer of a job of this page.
    pub fn done(&mut self, d: Done, ctx: &Ctx) -> Reply {
        match d.tag {
            "pr-new-prep" => {
                if let Ok((head, r)) = d.take::<(String, Result<Prep, Error>)>()
                    && self.head.as_deref() == Some(head.as_str())
                {
                    self.reading = false;
                    if let Ok(p) = &r
                        && !self.touched
                    {
                        let text = prefill(p);
                        self.text = TextArea { cursor: text.find('\n').unwrap_or(text.len()), text, ..TextArea::default() };
                    }
                    if let Ok(p) = &r {
                        self.base = Some(p.base.clone());
                    }
                    self.prep = Some(r.map_err(|e| e.to_string()));
                }
                Reply::Handled
            }
            "pr-new-push" => {
                self.pushing = false;
                match d.take::<(String, Result<(), Error>)>() {
                    Ok((head, r)) if self.head.as_deref() == Some(head.as_str()) => {
                        if let Err(e) = r {
                            self.failed = Some(("Not pushed.".into(), e.to_string()));
                        }
                        self.read(ctx);
                    }
                    Err(e) => self.failed = Some(("Not pushed.".into(), e.to_string())),
                    _ => {}
                }
                ctx.github.refresh();
                Reply::Handled
            }
            "pr-new-create" => {
                self.creating = false;
                match d.take::<(String, Result<u32, Error>)>() {
                    Ok((head, Ok(n))) => {
                        ctx.github.refresh();
                        if self.head.as_deref() == Some(head.as_str()) {
                            // The form is done with: its page goes, the new one shows.
                            *self = Create::default();
                        }
                        Reply::Command(Command::Show(Section::PullRequests, Page::Detail(n.to_string())))
                    }
                    Ok((_, Err(e))) | Err(e) => {
                        self.failed = Some(("Not created.".into(), e.to_string()));
                        Reply::Handled
                    }
                }
            }
            _ => Reply::Ignored,
        }
    }
}

/// `top` inside rows `rows` shown `room` points high.
fn within(top: f32, rows: &[PullRow], room: f32) -> f32 {
    let total: f32 = rows.iter().map(|r| r.height).sum();
    top.clamp(0.0, (total - room).max(0.0))
}

fn btn(label: &str, keys: Option<&str>, kind: ButtonKind) -> ButtonView {
    ButtonView { label: label.into(), kind, icon: None, keys: keys.map(str::to_string), disabled: false }
}

/// The keys of the form, for the shortcuts sheet.
pub fn shortcuts() -> screen::Shortcuts {
    let k = |keys: &[&str], what: &str| (keys.iter().map(|s| s.to_string()).collect(), what.to_string());
    vec![
        k(&["⌘↩"], "Create the pull request"),
        k(&["↩", "e"], "Write the title and description"),
        k(&["b"], "Choose the branch to merge into"),
        k(&["d"], "Draft or not"),
        k(&["p"], "Push the branch first"),
        k(&["o"], "Open the branch's pull request, when it has one"),
        k(&["Esc"], "Leave the field, then the form"),
    ]
}
