//! The seam between the Git panel and its sections. A section is a
//! `Screen`: it says what to draw as a view model (`ScreenView`, plain
//! data), and gets the keys the panel's own routing leaves (its letters,
//! its ⌘ keys), ↩ on a row, clicks on its buttons and the answer of a
//! confirmation it asked for. The panel owns the navigation stack, the
//! list's selection and scroll, the `/` field and the dialog, the same for
//! every section.
//!
//! The four states every screen shows the same way (loading, empty, error,
//! confirm) are made here, as view models.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::SystemTime;

use super::dialog::{Confirm, Dialog};
use super::list::Page;
use super::shared::Shared;
use super::worker::{Done, Job};
use super::{Key, Mods, Section};
use crate::ui::git::{BannerView, Body, ButtonKind, ButtonView, Hint, Icon, NoticeView, ScreenView, Span, Tone};

/// The repository of the focused pane, as the panel knows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Repo {
    /// Where the focused pane is, when known.
    pub dir: Option<PathBuf>,
    /// The root of its git repository, or `None` outside one.
    pub root: Option<PathBuf>,
    /// The branch the status bar shows.
    pub branch: Option<String>,
}

impl Repo {
    /// The repository's name, or the directory's outside one.
    pub fn name(&self) -> String {
        let at = self.root.as_ref().or(self.dir.as_ref());
        at.map(|p| p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())).unwrap_or_default()
    }

    /// The directory as shown, `~` for the home directory.
    pub fn shown_dir(&self) -> String {
        let Some(d) = self.dir.as_deref() else {
            return String::new();
        };
        match crate::tabs::home().and_then(|h| d.strip_prefix(h).ok()) {
            Some(rest) if rest.as_os_str().is_empty() => "~".into(),
            Some(rest) => format!("~/{}", rest.display()),
            None => d.display().to_string(),
        }
    }
}

/// What a screen sees besides its own data.
pub struct Ctx<'a> {
    pub repo: &'a Repo,
    /// What the screen's `/` field holds.
    // The Overview has no filter, and lays out the same at both widths:
    // `filter`, `narrow` and `now` are for the list screens to come
    // (pull requests, commits, branches); only tests read them yet.
    #[allow(dead_code)]
    pub filter: &'a str,
    /// The panel is at its narrow width (below 1180 points of window):
    /// rows drop their less needed columns.
    #[allow(dead_code)]
    pub narrow: bool,
    /// The repository's status and what runs, shared by every screen.
    pub git: &'a Shared,
    /// Jobs asked with `run`, submitted by the panel after the call.
    pub jobs: &'a RefCell<Vec<Job>>,
    /// How far the list of the page shown is scrolled, in points (the
    /// selected row comes with the calls that need it).
    pub top: f32,
    /// The selected row of the page shown, for a view that shows what
    /// the selection can do (the Branches screen's action bar).
    pub selected: Option<usize>,
    /// The body's room inside its padding, in points: what a list, a
    /// banner and a diff share.
    pub width: f32,
    pub room: f32,
    /// The mono font's advance as a fraction of its size (0.6 for most),
    /// for laying out text by columns before drawing it.
    pub mono: f32,
    /// When the call is made, for "2h ago".
    #[allow(dead_code)]
    pub now: SystemTime,
    /// GitHub: sign-in, "Needs your attention", each branch's pull
    /// request (`github::Store::branch_pr`).
    pub github: &'a super::github::Store,
}

impl Ctx<'_> {
    /// Run `job` off the main thread; its answer comes to this screen's
    /// `Screen::done`. Answers for another repository, or older than the
    /// last of a coalesced job, never come.
    pub fn run(&self, job: Job) {
        self.jobs.borrow_mut().push(job);
    }
}

/// What a screen asks of the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// "git init" in the directory that is not a repository.
    InitRepo,
    /// Read the status again (`r`, Retry).
    Retry,
    /// Open a web page in the browser (a pull request, a check's log).
    OpenUrl(String),
    /// Put text on the clipboard (a link).
    Copy(String),
    /// Type a command at the focused pane's prompt without running it
    /// (`gh auth login`); the keys go back to the panes.
    TypeAtPrompt(String),
    /// Show `page` of another section (a pull request from the Overview).
    Show(Section, Page),
    /// Back to the page under this one, as Esc goes (a ← button).
    Back,
}

/// What a screen did with a key, a row or a button.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// Not its key: the panel goes on with it (⌘ keys run as shortcuts).
    Ignored,
    /// Done, draw again.
    Handled,
    /// Open a page over the current one (list to detail). The Overview
    /// opens its pages with `Screen::open`; no screen pushes one from a
    /// key yet.
    #[allow(dead_code)]
    Push(Page),
    /// Ask first; the answer comes back to `Screen::confirmed`.
    Confirm(Dialog),
    Command(Command),
    /// ⌘V in a field of the screen: the clipboard's text comes with
    /// `Screen::insert`.
    Paste,
    /// Select this row of the section's list (its first page): a list
    /// read on the worker picks its row when the rows come.
    Select(usize),
}

/// One section of the panel. Only `view` is required: the rest default to
/// doing nothing, so a screen grows one key at a time.
pub trait Screen {
    /// What to draw for `page`, the page on top of the section's stack.
    /// For `Body::Rows`, the panel takes the rows' heights from here for
    /// moving the selection and scrolling.
    fn view(&self, page: &Page, ctx: &Ctx) -> ScreenView;

    /// ↩ or a double-click on row `row` of `page`: the page to open.
    fn open(&mut self, _page: &Page, _row: usize, _ctx: &Ctx) -> Option<Page> {
        None
    }

    /// A key the panel did not take, with the selected row of `page`.
    /// Letters come here only while no text field has focus.
    fn key(&mut self, _page: &Page, _row: Option<usize>, _key: &Key, _mods: Mods, _ctx: &Ctx) -> Reply {
        Reply::Ignored
    }

    /// A click on button `index` of the view: the notice's buttons in
    /// order, `BANNER` for the banner's.
    fn action(&mut self, _page: &Page, _index: u8, _ctx: &Ctx) -> Reply {
        Reply::Ignored
    }

    /// The dialog tagged `tag` this screen asked for was confirmed.
    fn confirmed(&mut self, _tag: &str, _check: bool, _radio: usize, _ctx: &Ctx) -> Reply {
        Reply::Handled
    }

    /// The answer to a job this screen ran (`Ctx::run`).
    fn done(&mut self, _done: Done, _ctx: &Ctx) -> Reply {
        Reply::Handled
    }

    /// The panel opened, or the user asked to read again: read what
    /// `page` shows (the status is the panel's).
    fn reload(&mut self, _page: &Page, _ctx: &Ctx) {}

    /// A new status came (`ctx.git`): follow it on `page`.
    fn changed(&mut self, _page: &Page, _ctx: &Ctx) {}

    /// The panel is on another repository now: drop what was of the old
    /// one. The stacks are back on their lists.
    fn forget(&mut self) {}

    /// An id for row `row` of `page` that stays with the item when the
    /// rows change (a file's path, a commit's SHA): the panel keeps the
    /// selection on it across reads with `row_of`.
    fn row_id(&self, _page: &Page, _row: usize, _ctx: &Ctx) -> Option<String> {
        None
    }

    /// Where the item `id` of `row_id` is now.
    fn row_of(&self, _page: &Page, _id: &str, _ctx: &Ctx) -> Option<usize> {
        None
    }

    /// The wheel over a body that is not a list (a diff): `points` down.
    fn scroll(&mut self, _page: &Page, _points: f32, _ctx: &Ctx) -> bool {
        false
    }

    /// A text field of the screen has the keys: every key comes to `key`
    /// (but the dialog's and the app's ⌘ shortcuts it ignores), and text
    /// to `insert` and `preedit`.
    fn editing(&self, _page: &Page) -> bool {
        false
    }

    /// Text typed, pasted or committed by an input method in the field.
    fn insert(&mut self, _text: &str, _ctx: &Ctx) {}

    /// What an input method is composing in the field.
    fn preedit(&mut self, _text: String, _ctx: &Ctx) {}

    /// Drop what an input method composes; whether there was any.
    fn end_composition(&mut self) -> bool {
        false
    }

    /// The field lets go of the keys (a click elsewhere, the panel hidden).
    fn leave_field(&mut self) {}

    /// ↩ before the panel opens the selected row: a page whose rows are
    /// not pages to open (a check's log, a merge box) takes it here.
    fn enter(&mut self, _page: &Page, _row: Option<usize>, _ctx: &Ctx) -> Reply {
        Reply::Ignored
    }

    /// The selection of `page`'s list moved (to `row`): a list read in
    /// pages asks for the next one as the selection nears its end.
    fn moved(&mut self, _page: &Page, _row: Option<usize>, _ctx: &Ctx) {}

    /// The section came into view (gone to, or the panel opened on it):
    /// what it reads only while seen is read now.
    fn shown(&mut self, _page: &Page, _ctx: &Ctx) {}

    /// This screen's group of the shortcuts sheet: keys and what they do.
    fn shortcuts(&self) -> Vec<(Vec<String>, String)> {
        Vec::new()
    }

    /// Groups of the sheet after this screen's own (a page's keys under
    /// its title): each a title and its rows.
    fn more_shortcuts(&self) -> Vec<(String, Shortcuts)> {
        Vec::new()
    }
}

/// Rows of the shortcuts sheet: keys and what they do.
pub type Shortcuts = Vec<(Vec<String>, String)>;

/// The index `Screen::action` gets for the banner's button.
pub const BANNER: u8 = u8::MAX;

/// A screen before its data is wired: it waits for the repository, or
/// says the directory is not one.
// Every section has its screen now; kept for a section to come.
#[allow(dead_code)]
pub struct Placeholder {
    pub section: Section,
}

#[allow(dead_code)]
impl Placeholder {
    fn waiting(&self) -> &'static str {
        match self.section {
            Section::Overview => "Reading the working tree…",
            Section::PullRequests => "Fetching pull requests…",
            Section::Commits => "Reading commits…",
            Section::Branches => "Reading branches…",
        }
    }
}

impl Screen for Placeholder {
    fn view(&self, _page: &Page, ctx: &Ctx) -> ScreenView {
        let body = match (&ctx.repo.dir, &ctx.repo.root) {
            (Some(_), None) => not_a_repo(&ctx.repo.shown_dir()),
            _ => loading(self.waiting(), self.section.icon()),
        };
        ScreenView { body, footer: section_hints(), ..ScreenView::default() }
    }

    fn key(&mut self, _page: &Page, _row: Option<usize>, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        if ctx.repo.dir.is_none() || ctx.repo.root.is_some() || !m.cmd || m.shift || m.alt || m.ctrl {
            return Reply::Ignored;
        }
        match key {
            Key::Enter => Reply::Command(Command::InitRepo),
            _ => Reply::Ignored,
        }
    }

    fn action(&mut self, _page: &Page, index: u8, ctx: &Ctx) -> Reply {
        match (index, ctx.repo.root.is_none() && ctx.repo.dir.is_some()) {
            (0, true) => Reply::Command(Command::InitRepo),
            _ => Reply::Ignored,
        }
    }
}

/// The footer of a screen with no list of its own yet.
pub fn section_hints() -> Vec<Hint> {
    vec![Hint::new(&["g"], "go to section"), Hint::new(&["⌘K"], "command"), Hint::new(&["?"], "shortcuts"), Hint::new(&["Esc"], "terminal")]
}

/// The footer of a list: move, open, filter, shortcuts.
// For the list screens to come (pull requests, commits, branches): only
// tests call it yet.
#[allow(dead_code)]
pub fn list_hints() -> Vec<Hint> {
    vec![Hint::new(&["j", "k"], "move"), Hint::new(&["↩"], "open"), Hint::new(&["/"], "filter"), Hint::new(&["?"], "shortcuts")]
}

/// Loading: skeleton rows under a line saying what is being read.
pub fn loading(text: &str, icon: Icon) -> Body {
    Body::Loading { text: text.into(), icon }
}

/// Empty: an icon in a tile, a title, a line or two, and what to do about it.
pub fn empty(icon: Icon, tone: Tone, title: &str, text: Vec<Span>, actions: Vec<ButtonView>) -> Body {
    Body::Notice(NoticeView { icon, tone, title: title.into(), text, actions, note: Vec::new() })
}

/// The directory `dir` (as shown) is not in a Git repository: start one
/// there (button 0, or ⌘↩), or `cd` into one in the pane. NyX has no
/// "open folder" action, so the design's "Open folder…" is left out.
pub fn not_a_repo(dir: &str) -> Body {
    let text = vec![
        Span::mono(dir),
        Span::plain(" has no "),
        Span::mono(".git"),
        Span::plain(" folder. Go to a repository in the terminal, or start one here."),
    ];
    let actions = vec![ButtonView { label: "git init".into(), kind: ButtonKind::Primary, icon: None, keys: Some("⌘↩".into()), disabled: false }];
    empty(Icon::Repo, Tone::Text2, "Not a Git repository", text, actions)
}

/// `git` cannot be run: what to do about it, and Retry (button 0).
pub fn git_missing() -> Body {
    let text = vec![
        Span::plain("NyX reads repositories with the "),
        Span::mono("git"),
        Span::plain(" command, which is not installed. Install the Command Line Tools with "),
        Span::mono("xcode-select --install"),
        Span::plain(", then retry."),
    ];
    let actions = vec![ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: Some("r".into()), disabled: false }];
    empty(Icon::Warning, Tone::Amber, "Git is not installed", text, actions)
}

/// The repository could not be read and nothing was read before: why, and
/// Retry (button 0).
pub fn read_failed(why: &str) -> Body {
    let actions = vec![ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: Some("r".into()), disabled: false }];
    empty(Icon::Warning, Tone::Danger, "Could not read the repository", vec![Span::plain(why)], actions)
}

/// Not signed in to the forge: what needs it, what works without, and how.
// For the Pull requests screen, which has no data yet.
#[allow(dead_code)]
pub fn not_signed_in(what: &str) -> Body {
    let text = vec![Span::plain(&format!("{what} come from GitHub. Commits and branches work without signing in."))];
    let actions = vec![ButtonView { label: "Sign in with GitHub".into(), kind: ButtonKind::Primary, icon: None, keys: Some("↩".into()), disabled: false }];
    Body::Notice(NoticeView {
        icon: Icon::Lock,
        tone: Tone::Text2,
        title: format!("Sign in to see {}", what.to_lowercase()),
        text,
        actions,
        note: vec![Span::plain("or reuse "), Span::mono("gh auth token")],
    })
}

/// The amber banner over cached content: offline since `age`.
// For the Pull requests screen, which has no data yet.
#[allow(dead_code)]
pub fn offline(what: &str, age: &str) -> BannerView {
    BannerView {
        strong: "Offline.".into(),
        text: format!("Showing {what} from {age}."),
        action: Some(ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: Some("r".into()), disabled: false }),
    }
}

/// Ask before deleting `branch`; `lost` says what goes with it.
// For the Branches screen, which has no data yet; tests call it.
#[allow(dead_code)]
pub fn confirm_delete(tag: &str, branch: &str, lost: &str, remote: Option<&str>) -> Dialog {
    let d = Dialog::new(tag, vec![Span::plain("Delete "), Span::mono(branch), Span::plain("?")], vec![Span::plain(lost)], "Delete", Confirm::CmdBackspace);
    match remote {
        Some(r) => d.with_check(&format!("Also delete {r}"), false),
        None => d,
    }
}

/// Ask before a force push of `branch`, with or without a lease.
pub fn confirm_force_push(tag: &str, branch: &str, text: Vec<Span>) -> Dialog {
    Dialog::new(tag, vec![Span::plain("Force push "), Span::mono(branch), Span::plain("?")], text, "Force push", Confirm::AltCmdP).with_radios(
        vec![("With lease".into(), Some("Stops if origin changed since your last fetch.".into())), ("Force".into(), None)],
        0,
    )
}
