//! Saved session: the windows, tabs, splits and working directories that
//! were open, so the next start can bring them back. Running programs and
//! scrollback are not saved, except NyX's own editor in a pane NyX opened
//! on a file: it comes back editing the file at the same place (unsaved
//! changes are not kept). A shell in which `nyx edit` was typed comes back
//! as a shell in its directory.
//!
//! Stored in ~/Library/Application Support/Nyx/session.toml. A missing,
//! unreadable or older-format file is ignored. A value in it that does not
//! fit costs only that value, or the tab or window it is in.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::panes::{Split, Tree, Walk};

/// Format version; a file with any other version is ignored.
pub const VERSION: u32 = 1;

/// Smallest window restored, in points: the smallest a window gets.
const MIN_WIDTH: f64 = crate::MIN_WINDOW.0;
const MIN_HEIGHT: f64 = crate::MIN_WINDOW.1;
/// How much of a window's top edge (where the title bar is) must be on a
/// screen for its position to be kept, in points.
const TITLE_BAR: f64 = 28.0;
const MIN_VISIBLE: f64 = 80.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub version: u32,
    #[serde(default, deserialize_with = "each")]
    pub windows: Vec<WindowState>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    /// Outer position and inner size, in points.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "table")]
    pub frame: Option<Frame>,
    /// The sidebar: shown or not, and how wide.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "table")]
    pub sidebar: Option<SidebarState>,
    /// The Git panel: shown or not.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "table")]
    pub git: Option<GitState>,
    /// Index of the active tab.
    #[serde(default, deserialize_with = "index")]
    pub active: usize,
    #[serde(default, deserialize_with = "each")]
    pub tabs: Vec<TabState>,
}

/// A window's sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SidebarState {
    #[serde(default)]
    pub open: bool,
    /// In points.
    #[serde(default = "sidebar_width")]
    pub width: f32,
}

/// A window's Git panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GitState {
    #[serde(default)]
    pub open: bool,
    /// The section shown, by its letter after `g` ("o", "p", "c", "b", "r");
    /// none, or one not known, is the Overview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<char>,
    /// Expanded over the panes (⇧⌘\).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub expanded: bool,
}

fn sidebar_width() -> f32 {
    crate::sidebar::DEFAULT_WIDTH
}

/// A rectangle in points: a window frame or a screen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabState {
    /// The name the tab was given, if any.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub name: Option<String>,
    /// Index of the focused pane, in reading order.
    #[serde(default, deserialize_with = "index")]
    pub focus: usize,
    /// The panes whose conversation with an agent stays on the Mac, in reading
    /// order. One more than there are means nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "each")]
    pub kept: Vec<usize>,
    /// The split tree in preorder: a split is followed by its two children.
    /// Empty, so the tab is dropped, when one of them does not parse.
    #[serde(default, deserialize_with = "nodes")]
    pub panes: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Node {
    Split {
        split: SplitDir,
        ratio: f32,
    },
    Pane {
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
        cwd: Option<PathBuf>,
        /// The file NyX's editor had open in the pane.
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "table")]
        edit: Option<Edit>,
    },
    /// A web pane.
    Web {
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
        cwd: Option<PathBuf>,
        #[serde(flatten)]
        page: WebPage,
    },
}

/// The page of a web pane.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebPage {
    /// Its address; empty for an empty page.
    #[serde(default, deserialize_with = "text")]
    pub url: String,
    /// An agent opened it: it comes back with the agents' cookies, not the
    /// person's.
    #[serde(default, skip_serializing_if = "no", deserialize_with = "flag")]
    pub agent: bool,
    /// Chrome draws it, with a profile and rules of its own.
    #[serde(default, skip_serializing_if = "no", deserialize_with = "flag")]
    pub chrome: bool,
    /// The name of the file with its history and scroll (see
    /// `webstores::state_key`); empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty", deserialize_with = "text")]
    pub state: String,
}

/// The panes of a tab that are saved, and the one of them with the focus:
/// all but those `left_out`, whose room the others take. `None` when none
/// is left. For private pages, of which nothing is kept.
pub fn saved_panes(tree: &Tree, focus: u64, left_out: impl Fn(u64) -> bool) -> Option<(Tree, u64)> {
    let (gone, kept): (Vec<u64>, Vec<u64>) = tree.ids().into_iter().partition(|&id| left_out(id));
    let first = *kept.first()?;
    let mut tree = tree.clone();
    for id in gone {
        tree.remove(id);
    }
    Some((tree, if kept.contains(&focus) { focus } else { first }))
}

/// The active tab among those that are saved (`kept`, for each tab): itself,
/// or the last one before it.
pub fn saved_active(kept: &[bool], active: usize) -> usize {
    kept.iter().take(active + 1).filter(|k| **k).count().saturating_sub(1)
}

/// What is saved of a pane, beside its working directory: the file its
/// editor has open, or its page.
pub enum Saved {
    Pane(Option<PathBuf>, Option<Edit>),
    Web(Option<PathBuf>, WebPage),
}

impl From<(Option<PathBuf>, Option<Edit>)> for Saved {
    fn from((cwd, edit): (Option<PathBuf>, Option<Edit>)) -> Self {
        Saved::Pane(cwd, edit)
    }
}

/// A text: empty when it is not one.
fn text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let value = toml::Value::deserialize(d)?;
    Ok(value.as_str().unwrap_or_default().to_string())
}

/// A file open in NyX's editor and the cursor in it, line and column
/// from 1 (the column in characters); or an image NyX showed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub file: PathBuf,
    #[serde(default = "first", deserialize_with = "position")]
    pub line: usize,
    #[serde(default = "first", deserialize_with = "position")]
    pub col: usize,
    /// The file's preview was shown over the editor.
    #[serde(default, skip_serializing_if = "no", deserialize_with = "flag")]
    pub preview: bool,
    /// An image shown by `nyx view` (always as a preview), not an editor.
    #[serde(default, skip_serializing_if = "no", deserialize_with = "flag")]
    pub view: bool,
}

fn first() -> usize {
    1
}

fn no(flag: &bool) -> bool {
    !flag
}

/// A flag: false when it is not `true`.
fn flag<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    let value = toml::Value::deserialize(d)?;
    Ok(value.as_bool().unwrap_or(false))
}

/// An optional value that does not fit is left out, rather than making the
/// whole file unreadable.
fn lenient<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = toml::Value::deserialize(d)?;
    Ok(T::deserialize(value).ok())
}

/// `lenient` for a value written as a table: one that is not (a list of
/// the fields in order, say) is left out too.
fn table<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = toml::Value::deserialize(d)?;
    Ok(value.is_table().then(|| T::deserialize(value).ok()).flatten())
}

/// The entries of a list that fit; nothing when it is not a list.
fn each<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = toml::Value::deserialize(d)?;
    let toml::Value::Array(items) = value else {
        return Ok(Vec::new());
    };
    Ok(items.into_iter().filter_map(|v| T::deserialize(v).ok()).collect())
}

/// A tab's nodes: all of them, or none when one does not fit (the tree
/// cannot be rebuilt without it).
fn nodes<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Node>, D::Error> {
    let value = toml::Value::deserialize(d)?;
    let toml::Value::Array(items) = value else {
        return Ok(Vec::new());
    };
    Ok(items.into_iter().map(Node::deserialize).collect::<Result<_, _>>().unwrap_or_default())
}

/// An index: 0 when it is not a number from 0 (clamped to the list later).
fn index<'de, D: serde::Deserializer<'de>>(d: D) -> Result<usize, D::Error> {
    let value = toml::Value::deserialize(d)?;
    Ok(value.as_integer().and_then(|n| usize::try_from(n).ok()).unwrap_or(0))
}

/// A line or column: from 1, and 1 when it is not a number.
fn position<'de, D: serde::Deserializer<'de>>(d: D) -> Result<usize, D::Error> {
    let value = toml::Value::deserialize(d)?;
    Ok(value.as_integer().map_or(1, |n| usize::try_from(n).unwrap_or(1).max(1)))
}

/// The user variables (OSC 1337 SetUserVar) `nyx edit` reports its file
/// with (an absolute path, cleared when it exits) and its cursor
/// (`LINE:COL`, when it rests and as it exits).
pub const FILE_VAR: &str = "nyx_edit_file";
pub const POS_VAR: &str = "nyx_edit_pos";
/// And whether the file has unsaved changes (`1`, or empty), for the dot
/// on its tab.
pub const MODIFIED_VAR: &str = "nyx_edit_modified";

/// Whether a pane's report of an editor variable (`FILE_VAR`, `POS_VAR`,
/// `MODIFIED_VAR`) is taken: from NyX's own editor while its mode is on
/// (`editing`, `own`); clearing one, from any program.
pub fn edit_var_taken(value: &str, editing: bool, own: bool) -> bool {
    value.is_empty() || (editing && own)
}

/// `LINE:COL` as `POS_VAR` gives it.
pub fn parse_pos(value: &str) -> Option<(usize, usize)> {
    let (line, col) = value.split_once(':')?;
    let number = |s: &str| s.parse::<usize>().ok().filter(|&n| n > 0 && s.bytes().all(|b| b.is_ascii_digit()));
    Some((number(line)?, number(col)?))
}

impl Edit {
    /// What a pane saves of its editor: the file it reported, while the
    /// editor runs (`editing`: the pane is in the editor mode), in a pane
    /// NyX `opened` on the file. A shell in which `nyx edit` was typed
    /// saves none: it comes back as a shell, a session's tab, rather than
    /// as an editor on the file in the files group.
    pub fn of(editing: bool, opened: bool, file: Option<&Path>, pos: Option<(usize, usize)>) -> Option<Edit> {
        let file = file.filter(|f| editing && opened && f.is_absolute() && f.to_str().is_some())?;
        let (line, col) = pos.unwrap_or((1, 1));
        Some(Edit { file: file.to_path_buf(), line, col, preview: false, view: false })
    }

    /// What a pane holding `nyx view` on `file` saves.
    pub fn view(file: &Path) -> Option<Edit> {
        let file = Some(file).filter(|f| f.is_absolute() && f.to_str().is_some())?;
        Some(Edit { file: file.to_path_buf(), line: 1, col: 1, preview: true, view: true })
    }
}

/// How a saved pane starts: in `cwd`, and when it had a file open in the
/// editor (still there, see `forget_missing_files`), editing it again:
/// the file as text and the line and column. An editor's pane without a
/// directory starts in the file's.
pub fn plan(cwd: Option<PathBuf>, edit: Option<Edit>) -> (Option<PathBuf>, Option<(String, usize, usize)>) {
    let Some(edit) = edit else {
        return (cwd, None);
    };
    let dir = cwd.or_else(|| edit.file.parent().map(Path::to_path_buf));
    match edit.file.to_str() {
        Some(file) => (dir, Some((file.to_string(), edit.line, edit.col))),
        None => (dir, None),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitDir {
    Right,
    Down,
}

/// A tab rebuilt from its saved state, with fresh pane ids.
pub struct Restored {
    pub tree: Tree,
    /// Every pane in reading order, with the directory to start it in and
    /// the file its editor had open.
    pub panes: Vec<(u64, Option<PathBuf>, Option<Edit>)>,
    /// The pages of those that are web panes.
    pub pages: Vec<(u64, WebPage)>,
    pub focus: u64,
}

impl TabState {
    /// Saved form of a tab; `pane` gives each pane's working directory and
    /// the file its editor has open, or its page.
    pub fn capture<S: Into<Saved>>(
        tree: &Tree,
        focus: u64,
        name: Option<&str>,
        mut pane: impl FnMut(u64) -> S,
    ) -> Self {
        let panes = tree
            .walk()
            .into_iter()
            .map(|item| match item {
                // Only paths TOML can hold as text.
                Walk::Leaf(id) => match pane(id).into() {
                    Saved::Pane(cwd, edit) => Node::Pane {
                        cwd: cwd.filter(|p| p.to_str().is_some()),
                        edit: edit.filter(|e| e.file.to_str().is_some()),
                    },
                    Saved::Web(cwd, page) => Node::Web { cwd: cwd.filter(|p| p.to_str().is_some()), page },
                },
                Walk::Split(split, ratio) => Node::Split {
                    split: match split {
                        Split::Right => SplitDir::Right,
                        Split::Down => SplitDir::Down,
                    },
                    ratio,
                },
            })
            .collect();
        Self {
            name: name.map(str::to_string),
            focus: tree.ids().iter().position(|&id| id == focus).unwrap_or(0),
            panes,
            kept: Vec::new(),
        }
    }

    /// With the panes of `tree`, which it was captured from, that are `kept`.
    pub fn keeping(self, tree: &Tree, kept: impl Fn(u64) -> bool) -> Self {
        Self { kept: tree.ids().iter().enumerate().filter(|(_, id)| kept(**id)).map(|(at, _)| at).collect(), ..self }
    }

    /// The tab's tree with pane ids from `next_id`, which is told whether
    /// the pane is an editor's or a web pane rather than a shell's. `None` when the saved nodes do not form a
    /// tree.
    pub fn build(&self, mut next_id: impl FnMut(bool) -> u64) -> Option<Restored> {
        let mut panes = Vec::new();
        let mut pages = Vec::new();
        let items: Vec<Walk> = self
            .panes
            .iter()
            .map(|node| match node {
                Node::Pane { cwd, edit } => {
                    let id = next_id(edit.is_some());
                    panes.push((id, cwd.clone(), edit.clone()));
                    Walk::Leaf(id)
                }
                Node::Web { cwd, page } => {
                    let id = next_id(true);
                    panes.push((id, cwd.clone(), None));
                    pages.push((id, page.clone()));
                    Walk::Leaf(id)
                }
                Node::Split { split, ratio } => Walk::Split(
                    match split {
                        SplitDir::Right => Split::Right,
                        SplitDir::Down => Split::Down,
                    },
                    *ratio,
                ),
            })
            .collect();
        let tree = Tree::from_walk(&items)?;
        let focus = panes.get(self.focus).unwrap_or(&panes[0]).0;
        Some(Restored { tree, panes, pages, focus })
    }
}

impl Frame {
    fn valid(&self) -> bool {
        [self.x, self.y, self.width, self.height].iter().all(|v| v.is_finite())
            && self.width > 0.0
            && self.height > 0.0
    }
}

impl Session {
    pub fn new(windows: Vec<WindowState>) -> Self {
        Self {
            version: VERSION,
            windows,
        }
    }

    /// Parse and validate a saved session. `None` when the text is not a
    /// session of this version or holds no usable window. Tabs whose panes
    /// do not form a tree are dropped; indexes and frames are made safe.
    pub fn parse(text: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }
        let header: Header = toml::from_str(text).ok()?;
        if header.version != VERSION {
            return None;
        }
        let mut session: Session = toml::from_str(text).ok()?;
        for win in &mut session.windows {
            win.tabs.retain(|tab| tab.build(|_| 0).is_some());
            win.active = win.active.min(win.tabs.len().saturating_sub(1));
            for tab in &mut win.tabs {
                let count = tab.panes.iter().filter(|n| !matches!(n, Node::Split { .. })).count();
                tab.focus = tab.focus.min(count - 1);
            }
            win.frame = win.frame.filter(Frame::valid);
        }
        session.windows.retain(|w| !w.tabs.is_empty());
        (!session.windows.is_empty()).then_some(session)
    }

    /// The names of the files that hold where its web pages were.
    pub fn web_states(&self) -> impl Iterator<Item = &str> {
        let nodes = self.windows.iter().flat_map(|w| &w.tabs).flat_map(|t| &t.panes);
        nodes.filter_map(|node| match node {
            Node::Web { page, .. } if !page.state.is_empty() => Some(page.state.as_str()),
            _ => None,
        })
    }

    pub fn to_text(&self) -> Option<String> {
        toml::to_string(self).ok()
    }

    /// Forget directories for which `is_dir` is false; those panes start in
    /// the default directory.
    pub fn forget_missing_dirs(&mut self, is_dir: impl Fn(&Path) -> bool) {
        for tab in self.windows.iter_mut().flat_map(|w| w.tabs.iter_mut()) {
            for node in &mut tab.panes {
                if let Node::Pane { cwd, .. } | Node::Web { cwd, .. } = node {
                    cwd.take_if(|dir| !is_dir(dir));
                }
            }
        }
    }

    /// Forget files for which `is_file` is false; those panes start a
    /// shell in their directory instead of the editor.
    pub fn forget_missing_files(&mut self, is_file: impl Fn(&Path) -> bool) {
        for tab in self.windows.iter_mut().flat_map(|w| w.tabs.iter_mut()) {
            for node in &mut tab.panes {
                if let Node::Pane { cwd, edit } = node
                    && let Some(gone) = edit.take_if(|e| !is_file(&e.file))
                    && cwd.is_none()
                {
                    *cwd = gone.file.parent().map(Path::to_path_buf);
                }
            }
        }
    }

    /// Directory of the first shell that will be restored: the first pane
    /// of the first tab, or, when it is an editor's or a web pane, the
    /// first pane after it that is neither (the shell started early is for that one).
    pub fn first_cwd(&self) -> Option<PathBuf> {
        let tab = self.windows.first()?.tabs.first()?;
        tab.panes.iter().find_map(|node| match node {
            Node::Pane { cwd, edit: None } => Some(cwd.clone()),
            Node::Pane { .. } | Node::Web { .. } | Node::Split { .. } => None,
        })?
    }
}

/// Where a restored window goes, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// `None` lets the system choose.
    pub position: Option<(f64, f64)>,
    pub size: (f64, f64),
}

/// Where to put a restored window on the screens there are now. The position is kept only
/// if enough of the title bar is on some screen, so a window from a monitor
/// that is gone does not open out of sight. The size is kept within the
/// largest screen.
pub fn place(frame: Frame, screens: &[Frame]) -> Placement {
    let max_w = screens.iter().map(|s| s.width).fold(0.0, f64::max);
    let max_h = screens.iter().map(|s| s.height).fold(0.0, f64::max);
    let fit = |v: f64, max: f64, min: f64| if max > 0.0 { v.min(max) } else { v }.max(min);
    let w = fit(frame.width, max_w, MIN_WIDTH);
    let h = fit(frame.height, max_h, MIN_HEIGHT);
    let on_screen = screens.iter().any(|s| {
        let across = (frame.x + w).min(s.x + s.width) - frame.x.max(s.x);
        let down = (frame.y + TITLE_BAR).min(s.y + s.height) - frame.y.max(s.y);
        across >= MIN_VISIBLE.min(w) && down >= TITLE_BAR / 2.0
    });
    Placement {
        position: on_screen.then_some((frame.x, frame.y)),
        size: (w, h),
    }
}

pub fn path() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("Nyx/session.toml"))
}

/// The saved session, if there is a usable one.
pub fn load() -> Option<Session> {
    let text = std::fs::read_to_string(path()?).ok()?;
    let mut session = Session::parse(&text)?;
    session.forget_missing_dirs(|dir| keep_dir(dir, crate::git::is_local, Path::is_dir));
    session.forget_missing_files(|file| keep_dir(file, crate::git::is_local, Path::is_file));
    Some(session)
}

/// Whether a saved directory is kept at startup. One on a volume that is
/// not local is kept unchecked: a stat there can block for long when the
/// server is gone, before any window shows. A pane that cannot enter it
/// starts in the home directory.
fn keep_dir(dir: &Path, is_local: impl Fn(&Path) -> bool, is_dir: impl Fn(&Path) -> bool) -> bool {
    !is_local(dir) || is_dir(dir)
}

/// Write `text` as the saved session, or remove the file when `None`. The
/// file is replaced in one step, so a crash never leaves half of it, and only
/// the person may read it: it names pages and folders.
pub fn store(text: Option<&str>) -> std::io::Result<()> {
    store_at(&path().ok_or_else(|| std::io::Error::other("no data directory"))?, text)
}

/// `store` for the session file `path`.
pub fn store_at(path: &Path, text: Option<&str>) -> std::io::Result<()> {
    let Some(text) = text else {
        return match std::fs::remove_file(path) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        };
    };
    crate::files::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1 | (2 over 3), with ratios set, focus on 3.
    fn tab() -> TabState {
        let mut tree = Tree::new(1);
        tree.split(1, 2, Split::Right);
        tree.split(2, 3, Split::Down);
        tree.set_ratio(&[], 0.3);
        tree.set_ratio(&[true], 0.75);
        TabState::capture(&tree, 3, None, |id| (Some(PathBuf::from(format!("/work/{id}"))), None))
    }

    fn session() -> Session {
        Session::new(vec![
            WindowState {
                frame: Some(Frame {
                    x: 100.0,
                    y: 50.0,
                    width: 900.0,
                    height: 600.0,
                }),
                sidebar: None,
                git: None,
                active: 1,
                tabs: vec![
                    TabState {
                        name: Some("build \"x\" 日本".into()),
                        focus: 0,
                        panes: vec![Node::Pane { cwd: None, edit: None }],
                        kept: Vec::new(),
                    },
                    tab(),
                ],
            },
            WindowState {
                frame: None,
                sidebar: None,
                git: None,
                active: 0,
                tabs: vec![tab()],
            },
        ])
    }

    #[test]
    fn round_trip() {
        let saved = session();
        let text = saved.to_text().unwrap();
        assert!(text.starts_with("version = 1\n"), "{text}");
        assert_eq!(Session::parse(&text), Some(saved));
    }

    #[test]
    fn the_panes_that_keep_their_conversation_are_known_again() {
        let mut tree = Tree::new(5);
        tree.split(5, 9, Split::Right);
        let kept = TabState::capture(&tree, 5, None, |_| (None, None)).keeping(&tree, |id| id == 9);
        assert_eq!(kept.kept, [1]);
        let mut saved = session();
        saved.windows[1].tabs = vec![kept];
        let text = saved.to_text().unwrap();
        assert_eq!(Session::parse(&text), Some(saved));
        assert!(!session().to_text().unwrap().contains("kept"), "nothing is said of the others");
    }

    #[test]
    fn sidebar_is_kept_per_window() {
        let mut saved = session();
        saved.windows[0].sidebar = Some(SidebarState { open: true, width: 312.0 });
        let text = saved.to_text().unwrap();
        let loaded = Session::parse(&text).unwrap();
        assert_eq!(loaded.windows[0].sidebar, Some(SidebarState { open: true, width: 312.0 }));
        assert_eq!(loaded.windows[1].sidebar, None);
        // Parts left out take their defaults.
        let part = text.replace("width = 312.0\n", "");
        let loaded = Session::parse(&part).unwrap();
        assert_eq!(loaded.windows[0].sidebar, Some(SidebarState { open: true, width: crate::sidebar::DEFAULT_WIDTH }));
    }

    /// The Git panel is kept open per window, as the sidebar is.
    #[test]
    fn git_panel_is_kept_per_window() {
        let mut saved = session();
        saved.windows[1].git = Some(GitState { open: true, ..GitState::default() });
        let text = saved.to_text().unwrap();
        let loaded = Session::parse(&text).unwrap();
        assert_eq!((loaded.windows[0].git, loaded.windows[1].git), (None, Some(GitState { open: true, ..GitState::default() })));
        let bad = text.replace("[windows.git]\nopen = true\n", "git = \"open\"\n");
        assert_ne!(bad, text);
        assert_eq!(Session::parse(&bad).unwrap().windows[1].git, None);
        // The section and the expanded panel come back too; a session of
        // before them reads as the Overview, not expanded.
        saved.windows[1].git = Some(GitState { open: true, section: Some('p'), expanded: true });
        let loaded = Session::parse(&saved.to_text().unwrap()).unwrap();
        assert_eq!(loaded.windows[1].git, Some(GitState { open: true, section: Some('p'), expanded: true }));
        assert!(text.contains("[windows.git]\nopen = true\n") && !text.contains("section"), "{text}");
    }

    #[test]
    fn tab_names_are_kept_and_optional() {
        let text = session().to_text().unwrap();
        let loaded = Session::parse(&text).unwrap();
        assert_eq!(loaded.windows[0].tabs[0].name.as_deref(), Some("build \"x\" 日本"));
        assert_eq!(loaded.windows[0].tabs[1].name, None);
        // A tab without a name writes none.
        assert_eq!(text.matches("name =").count(), 1, "{text}");
        // Files from before names load as tabs without one.
        let old = "version = 1\n[[windows]]\n[[windows.tabs]]\nfocus = 0\npanes = [{ kind = \"pane\", cwd = \"/tmp\" }]\n";
        let loaded = Session::parse(old).unwrap();
        assert_eq!(loaded.windows[0].tabs[0].name, None);
        assert_eq!(loaded.windows[0].sidebar, None);
        assert_eq!(loaded.first_cwd(), Some(PathBuf::from("/tmp")));
    }

    #[test]
    fn nested_splits_focus_and_active_tab() {
        let text = session().to_text().unwrap();
        let loaded = Session::parse(&text).unwrap();
        let win = &loaded.windows[0];
        assert_eq!(win.active, 1);
        let mut next = 10;
        let restored = win.tabs[1]
            .build(|_| {
                next += 1;
                next
            })
            .unwrap();
        assert_eq!(restored.tree.ids(), vec![11, 12, 13]);
        assert_eq!(restored.focus, 13);
        assert_eq!(
            restored.tree.walk(),
            vec![
                Walk::Split(Split::Right, 0.3),
                Walk::Leaf(11),
                Walk::Split(Split::Down, 0.75),
                Walk::Leaf(12),
                Walk::Leaf(13),
            ]
        );
        let dirs: Vec<_> = restored.panes.iter().map(|(_, d, _)| d.clone().unwrap()).collect();
        assert_eq!(dirs, ["/work/1", "/work/2", "/work/3"].map(PathBuf::from));
        assert_eq!(loaded.first_cwd(), None);
        assert_eq!(Session::new(vec![loaded.windows[1].clone()]).first_cwd(), Some("/work/1".into()));
    }

    #[test]
    fn corrupt_input_is_ignored() {
        let text = session().to_text().unwrap();
        for bad in [
            "",
            "not toml [",
            "windows = []\n",
            "version = \"1\"\n",
            &text.replace("kind = \"pane\"", "kind = \"window\""),
        ] {
            assert_eq!(Session::parse(bad), None, "{bad:?}");
        }
        // Cut short: what is whole is kept, a tab cut in its panes is not.
        let half = Session::parse(&text[..text.len() / 2]).unwrap();
        assert_eq!(half.windows.len(), 1);
        assert_eq!(half.windows[0].tabs, session().windows[0].tabs[..1]);
        // No windows: nothing to restore.
        assert_eq!(Session::parse("version = 1\n"), None);
    }

    #[test]
    fn unknown_version_is_ignored() {
        let text = session().to_text().unwrap();
        assert_eq!(Session::parse(&text.replacen("version = 1", "version = 2", 1)), None);
        assert_eq!(Session::parse(&text.replacen("version = 1", "version = 0", 1)), None);
    }

    /// One editor entry with a value that does not fit (a hand edit, or a
    /// line number written as -1) costs that pane its editor, not the whole
    /// session.
    #[test]
    fn one_bad_editor_entry_does_not_lose_the_whole_session() {
        let text = "version = 1\n\
            [[windows]]\n[[windows.tabs]]\npanes = [{ kind = \"pane\", cwd = \"/tmp\" }]\n\
            [[windows.tabs]]\npanes = [{ kind = \"pane\", cwd = \"/tmp\", edit = { file = \"/tmp/a.rs\", line = -1 } }]\n";
        let s = Session::parse(text).expect("the shell tab is lost with the bad editor entry");
        assert_eq!(s.windows[0].tabs.len(), 2);
        // A line or column out of range is the first one.
        let pane = |edit: &str| -> Node {
            let text = format!("version = 1\n[[windows]]\n[[windows.tabs]]\npanes = [{{ kind = \"pane\", edit = {edit} }}]\n");
            Session::parse(&text).expect(edit).windows[0].tabs[0].panes[0].clone()
        };
        let edit = |e: Option<Edit>| Node::Pane { cwd: None, edit: e };
        assert_eq!(pane("{ file = \"/a.rs\", line = -1 }"), edit(Some(at("/a.rs", 1, 1))));
        assert_eq!(pane("{ file = \"/a.rs\", line = 0, col = 0 }"), edit(Some(at("/a.rs", 1, 1))));
        assert_eq!(pane("{ file = \"/a.rs\", line = \"x\", col = 1.5 }"), edit(Some(at("/a.rs", 1, 1))));
        assert_eq!(pane("{ file = \"/a.rs\", line = 9223372036854775807 }"), edit(Some(at("/a.rs", i64::MAX as usize, 1))));
        // An entry that names no file: no editor, the pane stays.
        assert_eq!(pane("{ line = 3 }"), edit(None));
        assert_eq!(pane("{ file = 7 }"), edit(None));
        assert_eq!(pane("\"/a.rs\""), edit(None));
    }

    #[test]
    fn a_bad_optional_value_costs_only_that_value() {
        let text = "version = 1\n\
            [[windows]]\nsidebar = \"wide\"\n[[windows.tabs]]\nname = 7\npanes = [{ kind = \"pane\" }]\n\
            [[windows]]\nsidebar = { open = \"yes\" }\n[[windows.tabs]]\nname = \"ok\"\npanes = [{ kind = \"pane\" }]\n";
        let s = Session::parse(text).expect("lost the session");
        assert_eq!(s.windows.len(), 2);
        assert_eq!((s.windows[0].sidebar, s.windows[0].tabs[0].name.as_deref()), (None, None));
        assert_eq!((s.windows[1].sidebar, s.windows[1].tabs[0].name.as_deref()), (None, Some("ok")));
    }

    #[test]
    fn positions_parse_safely() {
        assert_eq!(parse_pos("99999999999999999999999:1"), None);
        assert_eq!(parse_pos("1:1\n"), None);
        assert_eq!(parse_pos(" 1:1"), None);
        assert_eq!(parse_pos("１:1"), None);
    }

    #[test]
    fn bad_parts_are_dropped_or_clamped() {
        let text = "version = 1\n\
            [[windows]]\nactive = 7\nframe = { x = 0, y = 0, width = -5, height = 10 }\n\
            [[windows.tabs]]\nfocus = 9\npanes = [{ kind = \"pane\" }]\n\
            [[windows.tabs]]\npanes = [{ kind = \"split\", split = \"down\", ratio = 0.5 }, { kind = \"pane\" }]\n\
            [[windows]]\n[[windows.tabs]]\npanes = []\n";
        let s = Session::parse(text).unwrap();
        assert_eq!(s.windows.len(), 1);
        let win = &s.windows[0];
        assert_eq!((win.active, win.tabs.len(), win.frame), (0, 1, None));
        assert_eq!(win.tabs[0].focus, 0);
    }

    #[test]
    fn missing_directories_fall_back() {
        let mut s = session();
        s.forget_missing_dirs(|dir| dir != Path::new("/work/2"));
        let built = s.windows[1].tabs[0].build(|_| 1).unwrap();
        let dirs: Vec<_> = built.panes.into_iter().map(|(_, d, _)| d).collect();
        assert_eq!(dirs, [Some("/work/1".into()), None, Some("/work/3".into())]);
    }

    #[test]
    fn windows_stay_on_screen() {
        let main = Frame {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        };
        let right = Frame {
            x: 1440.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let frame = |x, y, width, height| Frame { x, y, width, height };
        // On a screen: kept as it is.
        let placed = place(frame(100.0, 50.0, 800.0, 600.0), &[main]);
        assert_eq!((placed.position, placed.size), (Some((100.0, 50.0)), (800.0, 600.0)));
        // On the second monitor, which is still there.
        assert_eq!(place(frame(2000.0, 100.0, 800.0, 600.0), &[main, right]).position, Some((2000.0, 100.0)));
        // That monitor was unplugged: the system picks the position.
        assert_eq!(place(frame(2000.0, 100.0, 800.0, 600.0), &[main]).position, None);
        // Title bar above or below every screen.
        assert_eq!(place(frame(100.0, -500.0, 800.0, 600.0), &[main]).position, None);
        assert_eq!(place(frame(100.0, 895.0, 800.0, 600.0), &[main]).position, None);
        // Only a sliver on screen.
        assert_eq!(place(frame(1400.0, 100.0, 800.0, 600.0), &[main]).position, None);
        // Too big for the screens there are now, or too small.
        assert_eq!(place(frame(0.0, 0.0, 3000.0, 2000.0), &[main]).size, (1440.0, 900.0));
        assert_eq!(place(frame(0.0, 0.0, 10.0, 10.0), &[main]).size, (MIN_WIDTH, MIN_HEIGHT));
        // No screen information: size kept, position left to the system.
        let placed = place(frame(10.0, 10.0, 800.0, 600.0), &[]);
        assert_eq!((placed.position, placed.size), (None, (800.0, 600.0)));
    }

    /// Directories on volumes that are not local are kept without a stat;
    /// local ones are kept only if they exist.
    #[test]
    fn startup_checks_only_local_directories() {
        let local = |d: &Path| !d.starts_with("/Volumes/share");
        let stat = |d: &Path| {
            assert!(local(d), "stat on a network volume: {d:?}");
            d == Path::new("/work/here")
        };
        assert!(keep_dir(Path::new("/work/here"), local, stat));
        assert!(!keep_dir(Path::new("/work/gone"), local, stat));
        assert!(keep_dir(Path::new("/Volumes/share/project"), local, stat));
    }

    fn at(file: &str, line: usize, col: usize) -> Edit {
        Edit { file: file.into(), line, col, preview: false, view: false }
    }

    #[test]
    fn previews_and_images_round_trip_and_read_leniently() {
        let mut tree = Tree::new(1);
        tree.split(1, 2, Split::Right);
        let shown = Edit { preview: true, ..at("/w/README.md", 3, 1) };
        let image = Edit::view(Path::new("/w/a b#.png")).unwrap();
        assert!(image.view && image.preview);
        assert_eq!(Edit::view(Path::new("a.png")), None);
        let tab = TabState::capture(&tree, 1, None, |id| match id {
            1 => (Some("/w".into()), Some(shown.clone())),
            _ => (Some("/w".into()), Some(image.clone())),
        });
        let saved = Session::new(vec![WindowState { frame: None, active: 0, tabs: vec![tab], sidebar: None, git: None }]);
        let text = saved.to_text().unwrap();
        assert!(text.contains("preview = true") && text.contains("view = true"), "{text}");
        // A plain editor writes neither.
        assert!(!editing_tab_text().contains("preview") && !editing_tab_text().contains("view ="));
        assert_eq!(Session::parse(&text).unwrap(), saved);
        // Values that do not fit are false; the rest of the pane stays.
        for bad in ["preview = 1", "preview = \"yes\"", "view = [true]", "view = {}"] {
            let text = format!("version = 1\n[[windows]]\n[[windows.tabs]]\npanes = [{{ kind = \"pane\", edit = {{ file = \"/a.md\", {bad} }} }}]\n");
            let loaded = Session::parse(&text).expect(bad);
            assert_eq!(loaded.windows[0].tabs[0].panes, [Node::Pane { cwd: None, edit: Some(at("/a.md", 1, 1)) }], "{bad}");
        }
    }

    fn editing_tab_text() -> String {
        Session::new(vec![WindowState { frame: None, active: 0, tabs: vec![editing_tab()], sidebar: None, git: None }]).to_text().unwrap()
    }

    /// A tab of a shell beside an editor, as saved.
    fn editing_tab() -> TabState {
        let mut tree = Tree::new(1);
        tree.split(1, 2, Split::Right);
        TabState::capture(&tree, 2, Some("notes"), |id| match id {
            2 => (Some("/work".into()), Some(at("/work/src/a b.rs", 12, 5))),
            _ => (Some("/work".into()), None),
        })
    }

    #[test]
    fn editor_panes_round_trip_with_their_file_and_place() {
        let saved = Session::new(vec![WindowState { frame: None, active: 0, tabs: vec![editing_tab()], sidebar: None, git: None }]);
        let text = saved.to_text().unwrap();
        assert!(text.contains("file = \"/work/src/a b.rs\""), "{text}");
        let loaded = Session::parse(&text).unwrap();
        assert_eq!(loaded, saved);
        let mut editors = Vec::new();
        let built = loaded.windows[0].tabs[0]
            .build(|editor| {
                editors.push(editor);
                editors.len() as u64
            })
            .unwrap();
        assert_eq!(editors, [false, true]);
        assert_eq!(built.panes[0], (1, Some("/work".into()), None));
        assert_eq!(built.panes[1], (2, Some("/work".into()), Some(at("/work/src/a b.rs", 12, 5))));
        // Files from before editors were saved load as shells; a position
        // left out is the start.
        let old = "version = 1\n[[windows]]\n[[windows.tabs]]\npanes = [{ kind = \"pane\", cwd = \"/tmp\" }]\n";
        let loaded = Session::parse(old).unwrap();
        assert_eq!(loaded.windows[0].tabs[0].panes, [Node::Pane { cwd: Some("/tmp".into()), edit: None }]);
        let short = "version = 1\n[[windows]]\n[[windows.tabs]]\npanes = [{ kind = \"pane\", edit = { file = \"/a.rs\" } }]\n";
        let loaded = Session::parse(short).unwrap();
        assert_eq!(loaded.windows[0].tabs[0].panes, [Node::Pane { cwd: None, edit: Some(at("/a.rs", 1, 1)) }]);
    }

    /// A saved window keeps its sessions before its files; one saved
    /// before the groups, its tabs mixed, reopens sorted, each group in
    /// its order, the active tab still active.
    #[test]
    fn tab_groups_round_trip_and_old_sessions_sort() {
        trait IsFile {
            fn is_file(&self) -> bool;
        }
        // A tab reopens as a file's when its first pane reopens in the
        // editor, as `groups::kind` has it.
        impl IsFile for TabState {
            fn is_file(&self) -> bool {
                let first = self.panes.iter().find_map(|n| match n {
                    Node::Pane { edit: Some(_), .. } => Some(crate::groups::Kind::File),
                    Node::Pane { edit: None, .. } => Some(crate::groups::Kind::Session),
                    Node::Web { .. } => Some(crate::groups::Kind::Web),
                    Node::Split { .. } => None,
                });
                crate::groups::kind(first) == crate::groups::Kind::File
            }
        }
        let shell = |dir: &str| TabState { name: None, focus: 0, panes: vec![Node::Pane { cwd: Some(dir.into()), edit: None }], kept: Vec::new() };
        let file = |f: &str| TabState { name: None, focus: 0, panes: vec![Node::Pane { cwd: Some("/w".into()), edit: Some(at(f, 1, 1)) }], kept: Vec::new() };
        assert!(!shell("/a").is_file());
        assert!(file("/w/a.rs").is_file());
        // A shell on the left of the editor: a session's tab. The
        // editor on the left, a shell split beside it: still a file's.
        assert!(editing_tab().panes.len() > 1 && !editing_tab().is_file());
        let mut split = file("/w/b.rs");
        split.panes.insert(0, Node::Split { split: SplitDir::Right, ratio: 0.5 });
        split.panes.push(Node::Pane { cwd: None, edit: None });
        assert!(split.is_file());

        let sorted = vec![shell("/a"), shell("/b"), file("/w/a.rs"), split.clone()];
        let saved = Session::new(vec![WindowState { frame: None, active: 2, tabs: sorted.clone(), sidebar: None, git: None }]);
        let loaded = Session::parse(&saved.to_text().unwrap()).unwrap();
        assert_eq!(loaded.windows[0].tabs, sorted);

        let mut old = vec![file("/w/a.rs"), shell("/a"), split, shell("/b")];
        let mut active = 2;
        assert!(crate::groups::regroup(&mut old, &mut active, |t| if t.is_file() { crate::groups::Kind::File } else { crate::groups::Kind::Session }));
        let cwd = |t: &TabState| match &t.panes[0] {
            Node::Pane { cwd, edit } => edit.as_ref().map(|e| e.file.clone()).or(cwd.clone()),
            Node::Web { .. } | Node::Split { .. } => None,
        };
        let order: Vec<_> = old.iter().map(cwd).collect();
        assert_eq!(order, [Some("/a".into()), Some("/b".into()), Some("/w/a.rs".into()), None]);
        assert_eq!(active, 3);
    }

    /// The editor's variables are taken from NyX's own editor in its
    /// mode; anyone may clear them.
    #[test]
    fn editor_variables_trust_only_our_editor() {
        assert!(edit_var_taken("1", true, true));
        assert!(!edit_var_taken("1", true, false));
        assert!(!edit_var_taken("1", false, true));
        assert!(!edit_var_taken("/etc/passwd", false, false));
        for (editing, own) in [(false, false), (true, false), (false, true), (true, true)] {
            assert!(edit_var_taken("", editing, own));
        }
    }

    #[test]
    fn what_a_pane_saves_of_its_editor() {
        let file = Path::new("/work/a.rs");
        assert_eq!(Edit::of(true, true, Some(file), Some((3, 4))), Some(at("/work/a.rs", 3, 4)));
        assert_eq!(Edit::of(true, true, Some(file), None), Some(at("/work/a.rs", 1, 1)));
        // The editor has left (a shell again), or never said which file.
        assert_eq!(Edit::of(false, true, Some(file), Some((3, 4))), None);
        assert_eq!(Edit::of(true, true, None, Some((3, 4))), None);
        assert_eq!(Edit::of(true, true, Some(Path::new("a.rs")), None), None);
        // Typed in a shell: the shell comes back.
        assert_eq!(Edit::of(true, false, Some(file), Some((3, 4))), None);
        assert_eq!(parse_pos("12:5"), Some((12, 5)));
        for bad in ["", "12", "0:1", "1:0", "a:1", "1:+2", "-1:2", "1:2:3"] {
            assert_eq!(parse_pos(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn an_editor_comes_back_only_while_its_file_is_there() {
        let mut s = Session::new(vec![WindowState { frame: None, active: 0, tabs: vec![editing_tab()], sidebar: None, git: None }]);
        // The file is there: the pane edits it again, at the same place.
        assert_eq!(s.first_cwd(), Some("/work".into()));
        let mut kept = s.clone();
        kept.forget_missing_files(|f| f == Path::new("/work/src/a b.rs"));
        let Node::Pane { cwd, edit } = kept.windows[0].tabs[0].panes[2].clone() else { panic!() };
        assert_eq!(plan(cwd, edit), (Some("/work".into()), Some(("/work/src/a b.rs".into(), 12, 5))));
        // Gone: a shell in the pane's directory, or else the file's.
        s.forget_missing_files(|_| false);
        let Node::Pane { cwd, edit } = s.windows[0].tabs[0].panes[2].clone() else { panic!() };
        assert_eq!(plan(cwd, edit), (Some("/work".into()), None));
        let mut s = Session::new(vec![WindowState {
            frame: None,
            active: 0,
            tabs: vec![TabState { name: None, focus: 0, panes: vec![Node::Pane { cwd: None, edit: Some(at("/w/x/a.rs", 2, 1)) }], kept: Vec::new() }],
            sidebar: None,
            git: None,
        }]);
        assert_eq!(plan(None, Some(at("/w/x/a.rs", 2, 1))), (Some("/w/x".into()), Some(("/w/x/a.rs".into(), 2, 1))));
        // The early shell is not for an editor.
        assert_eq!(s.first_cwd(), None);
        s.forget_missing_files(|_| false);
        assert_eq!(s.windows[0].tabs[0].panes, [Node::Pane { cwd: Some("/w/x".into()), edit: None }]);
        assert_eq!(s.first_cwd(), Some("/w/x".into()));
    }

    /// A session with two tabs, the second one carrying `bad` in its pane
    /// (or at tab level, see the callers).
    fn two_tabs(window_extra: &str, tab_extra: &str, pane_extra: &str) -> String {
        format!(
            "version = 1\n[[windows]]\n{window_extra}\n\
             [[windows.tabs]]\npanes = [{{ kind = \"pane\", cwd = \"/tmp\" }}]\n\
             [[windows.tabs]]\n{tab_extra}\npanes = [{{ kind = \"pane\", cwd = \"/tmp\"{pane_extra} }}]\n"
        )
    }

    /// A `frame` that does not fit (a hand edit, an older build that wrote
    /// it as a list) loses only the window's place.
    #[test]
    fn a_bad_frame_costs_only_the_frame() {
        for frame in ["frame = \"big\"", "frame = [0, 0, 800, 600]", "frame = { x = 0, y = 0, width = 800 }"] {
            let s = Session::parse(&two_tabs(frame, "", "")).unwrap_or_else(|| panic!("whole session lost over {frame}"));
            assert_eq!(s.windows[0].tabs.len(), 2);
            assert_eq!(s.windows[0].frame, None);
        }
    }

    /// The same for a pane's directory: a `cwd` that is not a string loses
    /// only that pane's directory.
    #[test]
    fn a_bad_cwd_costs_only_the_cwd() {
        let text = two_tabs("", "", "").replacen("cwd = \"/tmp\" }]\n", "cwd = 7 }]\n", 1);
        let s = Session::parse(&text).expect("whole session lost over cwd = 7");
        assert_eq!(s.windows[0].tabs.len(), 2);
        assert_eq!(s.windows[0].tabs[0].panes, [Node::Pane { cwd: None, edit: None }]);
    }

    /// `active` and `focus` that are negative or not whole numbers are the
    /// first tab and pane, as ones too big are clamped.
    #[test]
    fn a_bad_index_is_clamped_not_fatal() {
        for (win, tab) in [("active = -1", ""), ("active = \"2\"", ""), ("", "focus = -1"), ("", "focus = 1.5")] {
            let s = Session::parse(&two_tabs(win, tab, "")).unwrap_or_else(|| panic!("whole session lost over {win}{tab}"));
            assert_eq!(s.windows[0].tabs.len(), 2);
            assert_eq!((s.windows[0].active, s.windows[0].tabs[1].focus), (0, 0));
        }
    }

    /// A tab with a node that does not parse (an unknown kind, a ratio
    /// written as a string or left out, a split direction a newer build
    /// added) is dropped like one whose tree does not fit; the other tabs
    /// and windows stay. So does a tab or window that is not a table, or a
    /// tab without panes.
    #[test]
    fn one_bad_node_costs_only_its_tab() {
        let good = "[[windows]]\n[[windows.tabs]]\npanes = [{ kind = \"pane\", cwd = \"/tmp\" }]\n";
        for bad in [
            "{ kind = \"browser\" }",
            "{ kind = \"split\", split = \"right\", ratio = \"half\" }, { kind = \"pane\" }, { kind = \"pane\" }",
            "{ kind = \"split\", split = \"diagonal\", ratio = 0.5 }, { kind = \"pane\" }, { kind = \"pane\" }",
            "{ kind = \"split\", split = \"right\" }, { kind = \"pane\" }, { kind = \"pane\" }",
        ] {
            let text = format!("version = 1\n{good}[[windows]]\n[[windows.tabs]]\npanes = [{bad}]\n");
            let s = Session::parse(&text).unwrap_or_else(|| panic!("the good window is lost over {bad}"));
            assert_eq!(s.windows.len(), 1, "{bad}");
            // In the same window as a good tab: that one stays.
            let text = format!("version = 1\n{good}[[windows.tabs]]\npanes = [{bad}]\n");
            let s = Session::parse(&text).unwrap_or_else(|| panic!("the good tab is lost over {bad}"));
            assert_eq!(s.windows[0].tabs.len(), 1, "{bad}");
        }
        let text = format!("version = 1\n{good}[[windows.tabs]]\nname = \"no panes\"\n");
        assert_eq!(Session::parse(&text).map(|s| s.windows[0].tabs.len()), Some(1));
        for odd in ["windows = [7, { tabs = [{ panes = [{ kind = \"pane\" }] }] }]", "windows = [{ tabs = [\"x\", { panes = [{ kind = \"pane\" }] }] }]"] {
            let s = Session::parse(&format!("version = 1\n{odd}\n")).expect(odd);
            assert_eq!((s.windows.len(), s.windows[0].tabs.len()), (1, 1), "{odd}");
        }
    }

    /// Whatever the file holds, `parse` does not panic, and what it returns
    /// writes out and reads back the same.
    /// Values of every type are put in every place of a full session.
    #[test]
    fn parse_never_panics_and_round_trips() {
        let base = "version = 1\n[[windows]]\nactive = 1\nframe = { x = 10.0, y = 20.0, width = 800.0, height = 600.0 }\n\
            sidebar = { open = true, width = 240.0 }\n[[windows.tabs]]\nname = \"a\"\nfocus = 1\n\
            panes = [{ kind = \"split\", split = \"right\", ratio = 0.5 }, { kind = \"pane\", cwd = \"/tmp\" }, \
            { kind = \"pane\", cwd = \"/tmp\", edit = { file = \"/tmp/a.rs\", line = 3, col = 4 } }]\n\
            [[windows.tabs]]\npanes = [{ kind = \"pane\" }]\n";
        let values = [
            "0", "-1", "1", "9223372036854775807", "-9223372036854775808", "1.5", "nan", "inf", "-inf", "-0.0", "true",
            "\"\"", "\"x\"", "\"/\"", "[]", "[1]", "{}", "{ a = 1 }", "1979-05-27T07:32:00Z", "\"right\"", "\"down\"",
            "\"pane\"", "\"split\"",
        ];
        // Every `= value` in the base, replaced by every value in turn.
        let spots: Vec<(usize, usize)> = {
            let mut out = Vec::new();
            let b = base.as_bytes();
            let mut i = 0;
            while let Some(off) = base[i..].find("= ") {
                let start = i + off + 2;
                // The value ends at `,`, ` }`, or the line's end, but a
                // nested table or list is replaced as a whole.
                let mut depth = 0i32;
                let mut end = start;
                let mut in_str = false;
                while end < b.len() {
                    let c = b[end];
                    if in_str {
                        if c == b'"' {
                            in_str = false;
                        }
                    } else if c == b'"' {
                        in_str = true;
                    } else if c == b'{' || c == b'[' {
                        depth += 1;
                    } else if c == b'}' || c == b']' {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                    } else if (c == b',' || c == b'\n') && depth == 0 {
                        break;
                    }
                    end += 1;
                }
                let value_end = base[start..end].trim_end().len() + start;
                out.push((start, value_end));
                i = start;
            }
            out
        };
        assert!(spots.len() > 15, "{spots:?}");
        let mut parsed = 0;
        for &(a, z) in &spots {
            for v in values {
                let text = format!("{}{}{}", &base[..a], v, &base[z..]);
                let got = std::panic::catch_unwind(|| Session::parse(&text));
                let got = got.unwrap_or_else(|_| panic!("parse panicked on:\n{text}"));
                if let Some(s) = got {
                    parsed += 1;
                    let out = s.to_text().unwrap_or_else(|| panic!("cannot write back:\n{text}\n{s:?}"));
                    let again = Session::parse(&out).unwrap_or_else(|| panic!("cannot read back:\n{out}"));
                    // NaN never equals itself: compare the text.
                    assert_eq!(again.to_text().as_deref(), Some(out.as_str()), "{text}");
                }
            }
        }
        assert!(parsed > 0);
        // Random byte damage: no panic.
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut rnd = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for _ in 0..3000 {
            let mut bytes = base.as_bytes().to_vec();
            for _ in 0..1 + rnd(4) {
                let i = rnd(bytes.len());
                match rnd(3) {
                    0 => {
                        let set = b" =\"{}[],.0123456789-abcxyz\n";
                        bytes[i] = set[rnd(set.len())];
                    }
                    1 => {
                        bytes.remove(i);
                    }
                    _ => {
                        let set = b"=\"{}[],0-9";
                        bytes.insert(i, set[rnd(set.len())]);
                    }
                }
            }
            let text = String::from_utf8_lossy(&bytes).into_owned();
            if std::panic::catch_unwind(|| Session::parse(&text)).is_err() {
                panic!("parse panicked on:\n{text}");
            }
        }
    }

    /// A shell in which `nyx edit` was typed is a session: it comes back as
    /// its shell, not as an editor on the file in the files group. A pane
    /// NyX opened on the file comes back in the editor.
    #[test]
    fn a_shell_running_nyx_edit_reopens_as_a_session() {
        let edit = |opened| Edit::of(true, opened, Some(Path::new("/w/a.rs")), Some((3, 1)));
        let typed = TabState::capture(&Tree::new(1), 1, None, |_| (Some("/w".into()), edit(false)));
        let opened = TabState::capture(&Tree::new(7), 7, None, |_| (Some("/w".into()), edit(true)));
        let reopened = |t: &TabState| {
            let first = t.panes.iter().find_map(|n| match n {
                Node::Pane { edit: Some(_), .. } => Some(crate::groups::Kind::File),
                Node::Pane { edit: None, .. } => Some(crate::groups::Kind::Session),
                Node::Web { .. } => Some(crate::groups::Kind::Web),
                Node::Split { .. } => None,
            });
            crate::groups::kind(first)
        };
        assert_eq!(reopened(&opened), crate::groups::Kind::File);
        assert_ne!(typed, opened);
        assert_eq!(reopened(&typed), crate::groups::Kind::Session);
        assert_eq!(typed.panes, [Node::Pane { cwd: Some("/w".into()), edit: None }]);
        // Sessions saved before: a pane with a file still opens the editor.
        let old = "version = 1\n[[windows]]\n[[windows.tabs]]\npanes = [{ kind = \"pane\", cwd = \"/w\", edit = { file = \"/w/a.rs\", line = 3 } }]\n";
        assert_eq!(reopened(&Session::parse(old).unwrap().windows[0].tabs[0]), crate::groups::Kind::File);
    }

    /// A tab of a shell and the page an agent opened beside it, then one of
    /// the person's own.
    fn web_tabs() -> Vec<TabState> {
        let mut tree = Tree::new(1);
        tree.split(1, 2, Split::Right);
        let page = |url: &str, agent| WebPage { url: url.into(), agent, chrome: false, state: String::new() };
        let beside = TabState::capture(&tree, 2, None, |id| match id {
            1 => Saved::Pane(Some("/work".into()), None),
            _ => Saved::Web(Some("/work".into()), page("https://docs.nyx.test/a?b=\"c\"", true)),
        });
        let own = TabState::capture(&Tree::new(3), 3, None, |_| Saved::Web(None, page("", false)));
        vec![beside, own]
    }

    #[test]
    fn web_panes_come_back_with_their_pages() {
        let tabs = web_tabs();
        let saved = Session::new(vec![WindowState { frame: None, active: 0, tabs: tabs.clone(), sidebar: None, git: None }]);
        let loaded = Session::parse(&saved.to_text().unwrap()).unwrap();
        assert_eq!(loaded.windows[0].tabs, tabs);
        let mut next = 10;
        let mut shells = Vec::new();
        let built = loaded.windows[0].tabs[0]
            .build(|other| {
                next += 1;
                shells.push(!other);
                next
            })
            .unwrap();
        assert_eq!(shells, [true, false], "a web pane does not take the shell started early");
        assert_eq!(built.panes, [(11, Some("/work".into()), None), (12, Some("/work".into()), None)]);
        assert_eq!(built.pages, [(12, WebPage { url: "https://docs.nyx.test/a?b=\"c\"".into(), agent: true, chrome: false, state: String::new() })]);
        assert_eq!(built.focus, 12);
        assert_eq!(loaded.windows[0].tabs[1].build(|_| 1).unwrap().pages, [(1, WebPage { url: String::new(), agent: false, chrome: false, state: String::new() })]);
    }

    #[test]
    fn the_first_shell_is_not_started_for_a_web_pane() {
        let mut tabs = web_tabs();
        let session = |tabs| Session::new(vec![WindowState { frame: None, active: 0, tabs, sidebar: None, git: None }]);
        assert_eq!(session(tabs.clone()).first_cwd(), Some("/work".into()));
        tabs.remove(0);
        assert_eq!(session(tabs).first_cwd(), None);
    }

    #[test]
    fn a_saved_page_that_does_not_fit_is_an_empty_one() {
        let text = "version = 1\n[[windows]]\n[[windows.tabs]]\npanes = [{ kind = \"web\", cwd = 3, url = 4, agent = \"yes\" }]\n";
        let mut session = Session::parse(text).unwrap();
        assert_eq!(session.windows[0].tabs[0].panes, [Node::Web { cwd: None, page: WebPage { url: String::new(), agent: false, chrome: false, state: String::new() } }]);
        session.windows[0].tabs = web_tabs();
        session.forget_missing_dirs(|_| false);
        assert!(session.windows[0].tabs[0].panes.iter().all(|n| !matches!(n, Node::Pane { cwd: Some(_), .. } | Node::Web { cwd: Some(_), .. })));
    }

    #[test]
    fn a_web_page_names_the_file_with_where_it_was() {
        let page = |state: &str| WebPage { url: "https://a.test/".into(), agent: false, chrome: false, state: state.into() };
        let tab = |state: &str| TabState { name: None, focus: 0, panes: vec![Node::Web { cwd: None, page: page(state) }], kept: Vec::new() };
        let window = WindowState { frame: None, sidebar: None, git: None, active: 0, tabs: vec![tab("00ff"), tab("")] };
        let text = Session::new(vec![window]).to_text().unwrap();
        assert_eq!(text.matches("state").count(), 1, "none is not written: {text}");
        let back = Session::parse(&text).unwrap();
        assert_eq!(back.web_states().collect::<Vec<_>>(), ["00ff"]);
        // By hand: what is no text is none, and the page still opens.
        let back = Session::parse(&text.replace("\"00ff\"", "7")).unwrap();
        assert_eq!((back.windows[0].tabs.len(), back.web_states().count()), (2, 0));
    }

    #[test]
    fn private_panes_are_not_saved() {
        let mut tree = Tree::new(1);
        tree.split(1, 2, Split::Right);
        tree.split(2, 3, Split::Down);
        let saved = |focus, gone: &'static [u64]| saved_panes(&tree, focus, move |id| gone.contains(&id)).map(|(t, f)| (t.ids(), f));
        assert_eq!(saved(2, &[]), Some((vec![1, 2, 3], 2)));
        assert_eq!(saved(2, &[2]), Some((vec![1, 3], 1)));
        assert_eq!(saved(3, &[1, 2]), Some((vec![3], 3)));
        assert_eq!(saved(1, &[1, 2, 3]), None);
        assert_eq!(saved_active(&[true, false, true], 2), 1);
        assert_eq!(saved_active(&[true, false, true], 1), 0);
        assert_eq!(saved_active(&[false, true], 0), 0);
        assert_eq!(saved_active(&[], 0), 0);
    }

    /// It names pages and folders: nobody else is to read it, however it
    /// comes to be there.
    #[test]
    fn the_file_is_the_persons_alone_and_whole() {
        use std::io::Read;
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nyx-session-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (path, tmp) = (dir.join("session.toml"), dir.join(".session.toml.tmp"));
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let open = |path: &Path| std::fs::set_permissions(path, PermissionsExt::from_mode(0o644)).unwrap();
        let holds = |text: &str| {
            assert_eq!((std::fs::read_to_string(&path).unwrap().as_str(), mode(&path)), (text, 0o600));
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing is left beside it");
        };
        store_at(&path, Some("one")).unwrap();
        holds("one");
        // An older NyX let everybody read it, and what it left in a crash.
        open(&path);
        std::fs::write(&tmp, "left").unwrap();
        open(&tmp);
        let mut reader = std::fs::File::open(&tmp).unwrap();
        store_at(&path, Some("two")).unwrap();
        holds("two");
        let mut seen = String::new();
        reader.read_to_string(&mut seen).unwrap();
        assert_eq!(seen, "left", "who had that open does not see the new one");
        // A link there leads nowhere.
        let other = dir.with_extension("other");
        std::fs::write(&other, "theirs").unwrap();
        std::os::unix::fs::symlink(&other, &tmp).unwrap();
        store_at(&path, Some("three")).unwrap();
        holds("three");
        assert_eq!(std::fs::read(&other).unwrap(), b"theirs");
        // What cannot be written leaves the one before.
        std::fs::create_dir(&tmp).unwrap();
        assert!(store_at(&path, Some("four")).is_err());
        std::fs::remove_dir(&tmp).unwrap();
        holds("three");
        store_at(&path, None).unwrap();
        store_at(&path, None).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_file(&other);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
