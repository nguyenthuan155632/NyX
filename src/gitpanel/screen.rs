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
use std::time::{Instant, SystemTime};

use super::dialog::{Confirm, Dialog};
use super::findings::Lit;
use super::list::Page;
use super::pointing::{Frame, Shown};
use super::shared::Shared;
use super::worker::{Done, Job};
use super::{Key, Mods, Section};
use crate::ui::git::{ActionView, BannerView, Body, ButtonKind, ButtonView, Hint, Icon, NoticeView, ScreenView, Span, Tone};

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
    pub filter: &'a str,
    /// The panel is at its narrow width (below 1180 points of window):
    /// rows drop their less needed columns.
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
    pub now: SystemTime,
    /// GitHub: sign-in, "Needs your attention", each branch's pull
    /// request (`github::Store::branch_pr`).
    pub github: &'a super::github::Store,
    /// ⇧ is held for the click being handled.
    pub shift: bool,
    /// For a turn of the wheel: how far the pointer is from the panel's
    /// right edge, in points (a screen with two columns scrolls the one
    /// under it).
    pub wheel: Option<f32>,
    /// What agents found in the repository, the newest review first.
    pub reviews: &'a [std::sync::Arc<nyx_review::Review>],
    /// The screen shows: the panel is open on its section.
    pub here: bool,
    /// What the editors said of the findings' lines they were asked to show.
    pub in_editor: &'a [super::findings::InEditor],
    /// The terminals that reviews were started in, as far as that is known.
    pub terminals: &'a [super::findings::Terminal],
}

/// How far into a page the person was, to come back to it there.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    /// The place of a finding that showed, when it was not its first.
    pub at: Option<usize>,
    /// Its words took all of the page, scrolled this far.
    pub words: bool,
    pub top: f32,
    /// How far down the view the marked lines of its diff started.
    pub down: Option<f32>,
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
    /// The same for a text of many lines, and tell what it was.
    CopyLines(String, String),
    /// Type a command at the focused pane's prompt without running it
    /// (`gh auth login`); the keys go back to the panes.
    TypeAtPrompt(String),
    /// Show `page` of another section (a pull request from the Overview).
    Show(Section, Page),
    /// Back to the page under this one, as Esc goes (a ← button).
    Back,
    /// What only the app does with a review (the editor, dismissing it).
    Review(super::findings::Ask),
}

/// What a screen did with a key, a row or a button.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// Not its key: the panel goes on with it (⌘ keys run as shortcuts).
    Ignored,
    /// Done, draw again.
    Handled,
    /// Open a page over the current one (a pull request's review).
    Push(Page),
    /// Show this page in place of the current one (the next finding), the
    /// list under it on its row.
    Turn(Page),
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

    /// The diff that `page` shows, with where its lines are as `frame` has
    /// it drawn, to point at them (see `pointing`). `None` while there is
    /// none.
    fn diff(&self, _page: &Page, _frame: &Frame, _ctx: &Ctx) -> Option<Shown> {
        None
    }

    /// The place that `page` is about, with where its lines are as `frame` has
    /// it drawn, for the mark on them. `None` for a page about no place.
    fn lit(&self, _page: &Page, _frame: &Frame, _ctx: &Ctx) -> Option<Lit> {
        None
    }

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

    /// Esc on `page` with no field open: whether the page closed
    /// something of its own (a menu, a picker) rather than going back.
    fn escape(&mut self, _page: &Page) -> bool {
        false
    }

    /// A menu or a picker of the screen is open (sort, ⋯, base, branch,
    /// reactions, reviewers).
    fn menu_open(&self, _page: &Page) -> bool {
        false
    }

    /// Whether a click on `hit` is on the open menu: one of its entries,
    /// or what opened it (which closes it itself). A click anywhere else
    /// closes it first (`close_menu`).
    fn menu_owns(&self, _page: &Page, _hit: &crate::ui::Hit) -> bool {
        false
    }

    /// Close every menu and picker of the screen: a click outside, the
    /// keys leaving the panel, another section or page shown. No menu
    /// stays open out of sight to take keys later.
    fn close_menu(&mut self) {}

    /// The title of the group of `more_shortcuts` for `page`, which the
    /// shortcuts sheet shows first: the page on top before its list.
    fn sheet_first(&self, _page: &Page) -> Option<String> {
        None
    }

    /// A key or a click came: a notice of the screen (why the last one did
    /// nothing, what a write said) goes.
    fn dismiss(&mut self) {}

    /// A read of its own to ask again at a time (a pull request GitHub is
    /// still checking, a list just changed): asked when `now` is past it.
    /// Whether one was asked, and when the next is due. Called while the
    /// panel shows in a focused window.
    fn due(&mut self, _now: Instant, _ctx: &Ctx) -> (bool, Option<Instant>) {
        (false, None)
    }

    /// A notice of the screen said for a moment goes when `now` is past
    /// its time: whether one went (draw again), and when the next goes.
    /// Called in every window the panel shows in, focused or not: it
    /// reads nothing.
    fn expire(&mut self, _now: Instant) -> (bool, Option<Instant>) {
        (false, None)
    }

    /// The row a list opens on, when nothing is selected yet (the current
    /// branch, HEAD); None: nothing until a key or a click.
    fn first_row(&self, _page: &Page, _ctx: &Ctx) -> Option<usize> {
        None
    }

    /// A single click on row `row` of the list chooses it, as ↩ does (the
    /// rows of a menu shown as the list), rather than only selecting it.
    fn click_chooses(&self, _page: &Page, _row: usize) -> bool {
        false
    }

    /// A click on control `code` of an item of the view (`Hit::GitItem`):
    /// a code the screen put in its view.
    fn item(&mut self, _page: &Page, _code: u32, _ctx: &Ctx) -> Reply {
        Reply::Ignored
    }

    /// A click on link or fold `index` of a body in the view
    /// (`Hit::GitLink`): a number the screen put in its view.
    fn link(&mut self, _page: &Page, _index: u32, _ctx: &Ctx) -> Reply {
        Reply::Ignored
    }

    /// The dialog tagged `tag` this screen asked for was confirmed, with
    /// its box, its option and what its field holds.
    fn confirmed(&mut self, _tag: &str, _check: bool, _radio: usize, _text: &str, _ctx: &Ctx) -> Reply {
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

    /// A write of the panel (any screen's) answered: what it `touches`
    /// changed. Whether `page` is in view or not, what it holds of that is
    /// read again now when it shows, else marked stale and read when it
    /// shows again (`shown`).
    fn touched(&mut self, _touches: &super::touch::Touches, _page: &Page, _ctx: &Ctx) {}

    /// The window came back to the front with the panel on this section:
    /// what `page` shows from GitHub is read again if it was read a while
    /// ago (changes made on github.com meanwhile).
    fn back(&mut self, _page: &Page, _ctx: &Ctx) {}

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

    /// The filter's text changed, and with it the rows of the list: the one
    /// to select, for a screen that keeps to an item by its id; `None` keeps
    /// the row's number.
    fn refiltered(&mut self, _ctx: &Ctx) -> Option<usize> {
        None
    }

    /// How far into `page` the person is, for `see` to come back to.
    fn seen(&self, _page: &Page, _ctx: &Ctx) -> Option<Seen> {
        None
    }

    /// `page` shows again after the person was elsewhere, as it was `seen`.
    fn see(&mut self, _page: &Page, _seen: &Seen, _ctx: &Ctx) {}

    /// It is known that the lines of a finding's place are not there now, so
    /// no editor should have them marked.
    fn lost(&self, _at: &super::findings::At, _ctx: &Ctx) -> bool {
        false
    }

    /// What asks for a repair of these findings and what they are, as both would
    /// be made now; `None` when that is not known.
    fn ask_again(&self, _of: &super::findings::Repairs, _ctx: &Ctx) -> Option<(String, String)> {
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

    /// The selection of `page`'s list moved (to `row`), or the list shows
    /// again after a page over it: a list read in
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

    /// `page` takes the whole window while it shows (a pull request's
    /// review): the panel expands for it and goes back after.
    fn full(&self, _page: &Page) -> bool {
        false
    }

    /// `page` has a `/` filter of its own (a picker over the list), not
    /// the list's: its text is the page's while it shows (`Ctx::filter`),
    /// and typing in it leaves the page where it is.
    fn own_filter(&self, _page: &Page) -> bool {
        false
    }
}

/// Rows of the shortcuts sheet: keys and what they do.
pub type Shortcuts = Vec<(Vec<String>, String)>;

/// The index `Screen::action` gets for the banner's button.
pub const BANNER: u8 = u8::MAX;

/// A page's way back, as the pull request's page has it: a ghost button,
/// "← Overview", with its key.
pub fn back_button(label: &str, action: u8) -> ActionView {
    ActionView { button: ButtonView { label: label.into(), kind: ButtonKind::Ghost, icon: None, keys: Some("Esc".into()), disabled: false }, action }
}

/// The footer of a screen with no list of its own yet.
pub fn section_hints() -> Vec<Hint> {
    vec![Hint::new(&["g"], "go to section"), Hint::new(&["?"], "shortcuts"), Hint::new(&["Esc"], "terminal")]
}

/// The footer of a list: move, open, filter, shortcuts (tests).
#[cfg(test)]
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

/// The amber banner over cached content: offline since `age`.
pub fn offline(what: &str, age: &str) -> BannerView {
    BannerView {
        strong: "Offline.".into(),
        text: format!("Showing {what} from {age}."),
        action: Some(ButtonView { label: "Retry".into(), kind: ButtonKind::Default, icon: None, keys: Some("r".into()), disabled: false }),
    }
}

/// Ask before deleting `branch`; `lost` says what goes with it.
pub fn confirm_delete(tag: &str, branch: &str, lost: &str, remote: Option<&str>) -> Dialog {
    let d = Dialog::new(tag, vec![Span::plain("Delete "), Span::mono(branch), Span::plain("?")], vec![Span::plain(lost)], "Delete", Confirm::CmdBackspace);
    match remote {
        Some(r) => d.with_check(&format!("Also delete {r}"), false),
        None => d,
    }
}

/// Ask before a force push of `branch`, with or without a lease; `lease`
/// says when the lease stops it, for the remote branch it writes.
pub fn confirm_force_push(tag: &str, branch: &str, text: Vec<Span>, lease: &str) -> Dialog {
    Dialog::new(tag, vec![Span::plain("Force push "), Span::mono(branch), Span::plain("?")], text, "Force push", Confirm::AltCmdP).with_radios(vec![("With lease".into(), Some(lease.into())), ("Force".into(), None)], 0)
}
