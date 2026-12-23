//! The sidebar (⌘B): the file tree of the focused pane's project, on the
//! left of the window.
//!
//! The root is the git root of the focused pane's directory, else that
//! directory. Directories are read only when they are expanded, one level
//! at a time, on a background thread that wakes the event loop when it is
//! done; the UI thread never touches the disk for the tree. Listings honour
//! .gitignore, .ignore and the global git excludes (ignored files are left
//! out), hide `.git` and show other dotfiles. Expanded state, selection and
//! scroll are kept per root, so going back to a project finds it as it was.
//!
//! While the sidebar is shown, expanded directories whose modification time
//! changed are read again every few seconds (`REFRESH`), so files created
//! or deleted show up without collapsing anything.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as Atomic};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use ignore::WalkBuilder;

use crate::git::Change;
use crate::sidebar_menu::{Field, FieldKind, Menu};
use crate::ui;

/// Width in points when first opened, narrowest and widest it can be
/// dragged (the widest is also at most half the window).
pub const DEFAULT_WIDTH: f32 = 240.0;
pub const MIN_WIDTH: f32 = 160.0;
pub const MAX_WIDTH: f32 = 640.0;
/// Narrowest the panes get beside the sidebar: below that it hides itself
/// until the window is wide enough again.
pub const MIN_PANES: f32 = 360.0;
/// How often a shown sidebar checks its expanded directories for changes.
pub const REFRESH: Duration = Duration::from_secs(2);
/// Keys typed closer together than this search as one word.
const TYPE_AHEAD: Duration = Duration::from_millis(900);
/// Most entries read from one directory.
const MAX_ENTRIES: usize = 100_000;
/// Most roots whose trees are kept, the current one included.
const MAX_TREES: usize = 32;
/// Most roots whose expanded folders are kept once their tree is dropped.
const MAX_KEPT: usize = 256;

/// Width the sidebar takes in a window `window` points wide: 0 when it is
/// closed or the window is too narrow for it and the panes.
pub fn shown_width(open: bool, width: f32, window: f32) -> f32 {
    if !open {
        return 0.0;
    }
    let w = clamp_width(width, window);
    if window - w < MIN_PANES { 0.0 } else { w }
}

/// `width` within the limits, for a window `window` points wide: at most
/// half of it, and leaving the panes `MIN_PANES` when it can.
pub fn clamp_width(width: f32, window: f32) -> f32 {
    let w = if width.is_finite() { width } else { DEFAULT_WIDTH };
    w.min(MAX_WIDTH).min(window / 2.0).min(window - MIN_PANES).max(MIN_WIDTH)
}

/// The project `dir` belongs to: its git root, else `dir`. A repository
/// at the home directory or at `/` (dotfiles) counts only for that
/// directory itself.
pub fn project_root(dir: &Path) -> PathBuf {
    let home = dirs::home_dir();
    for at in dir.ancestors() {
        if at.join(".git").exists() {
            let broad = at.parent().is_none() || home.as_deref() == Some(at);
            if broad && at != dir {
                break;
            }
            return at.to_path_buf();
        }
    }
    dir.to_path_buf()
}

/// `a` against `b` ignoring case, with runs of digits compared by value:
/// "file2" before "file10".
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        let (c, d) = match (x.peek(), y.peek()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&c), Some(&d)) => (c, d),
        };
        if c.is_ascii_digit() && d.is_ascii_digit() {
            let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                let mut n = String::new();
                while let Some(&c) = it.peek().filter(|c| c.is_ascii_digit()) {
                    n.push(c);
                    it.next();
                }
                n
            };
            let (m, n) = (take(&mut x), take(&mut y));
            let (m, n) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
            let ord = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
            if ord != Ordering::Equal {
                return ord;
            }
            continue;
        }
        let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
        let ord = lower(c).cmp(&lower(d));
        if ord != Ordering::Equal {
            return ord;
        }
        x.next();
        y.next();
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    /// The name on disk is not UTF-8: `name` is not quite it.
    pub lossy: bool,
}

/// What is in one directory, sorted: directories first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// The directory's modification time when it was read.
    pub mtime: Option<SystemTime>,
}

fn mtime(dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(dir).and_then(|m| m.modified()).ok()
}

/// Reads directory `rel` under `root`, leaving out what the ignore files
/// leave out, and `.git`. Unreadable or gone: empty.
pub fn read_listing(root: &Path, rel: &Path) -> Listing {
    let dir = root.join(rel);
    let stamp = mtime(&dir);
    let walker = walker(&dir).filter_entry(|e| e.file_name() != ".git").build();
    let mut entries = Vec::new();
    for entry in walker.flatten() {
        if entry.depth() == 0 {
            continue;
        }
        let Some(kind) = entry.file_type() else {
            continue;
        };
        // A symlink to a directory opens like one.
        let dir = kind.is_dir() || (kind.is_symlink() && std::fs::metadata(entry.path()).is_ok_and(|m| m.is_dir()));
        let lossy = entry.file_name().to_str().is_none();
        entries.push(Entry { name: entry.file_name().to_string_lossy().into_owned(), dir, lossy });
        if entries.len() >= MAX_ENTRIES {
            break;
        }
    }
    entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| natural_cmp(&a.name, &b.name)));
    Listing { entries, mtime: stamp }
}

/// Whether a listing of directory `rel` under `root` has `name`: the
/// ignore rules may leave it out. Reads the directory.
pub fn shows(root: &Path, rel: &Path, name: &str) -> bool {
    let want = std::ffi::OsString::from(name);
    let at_top = want.clone();
    let walker = walker(&root.join(rel)).filter_entry(move |e| e.depth() == 0 || e.file_name() == at_top).build();
    name != ".git" && walker.flatten().any(|e| e.depth() == 1 && e.file_name() == want)
}

/// A walk of `dir`'s entries as the sidebar lists them.
fn walker(dir: &Path) -> WalkBuilder {
    let mut walk = WalkBuilder::new(dir);
    walk.max_depth(Some(1))
        .hidden(false)
        .parents(true)
        .ignore(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        // .gitignore applies outside git repositories too, as in the finder.
        .require_git(false)
        .follow_links(false);
    walk
}

/// One line of the tree as shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Relative to the root.
    pub path: PathBuf,
    pub name: String,
    pub depth: u16,
    pub dir: bool,
    pub expanded: bool,
    /// Expanded, and its listing is still being read.
    pub loading: bool,
    /// Its name, or a folder's it is in, is not UTF-8 on disk.
    pub lossy: bool,
}

/// The tree of one root: what was read, what is expanded, the rows shown.
pub struct Tree {
    pub root: PathBuf,
    /// Listings by directory relative to the root ("" for the root).
    dirs: HashMap<PathBuf, Listing>,
    expanded: HashSet<PathBuf>,
    /// Directories asked for and not read yet.
    pending: HashSet<PathBuf>,
    rows: Vec<Row>,
    selected: Option<PathBuf>,
    /// Index of `selected` in `rows`.
    sel: Option<usize>,
    /// First row in view.
    pub first: usize,
    /// Trackpad scrolling not yet worth a whole row, in pixels.
    pub scroll_px: f64,
    /// Rows in view when last scrolled, to keep the last page full.
    visible: usize,
    typed: String,
    typed_at: Option<Instant>,
    /// How many times the sidebar changed each directory's listing itself:
    /// a read asked for before the last change is out of date.
    changes: HashMap<PathBuf, u64>,
}

impl Tree {
    pub fn new(root: PathBuf) -> Self {
        Tree {
            root,
            dirs: HashMap::new(),
            expanded: HashSet::from([PathBuf::new()]),
            pending: HashSet::new(),
            rows: Vec::new(),
            selected: None,
            sel: None,
            first: 0,
            scroll_px: 0.0,
            visible: 1,
            typed: String::new(),
            typed_at: None,
            changes: HashMap::new(),
        }
    }

    /// The count of the sidebar's own changes to `dir`'s listing.
    pub fn changes_of(&self, dir: &Path) -> u64 {
        self.changes.get(dir).copied().unwrap_or(0)
    }

    /// A listing of `dir` read for change count `stamp` arrived: older than
    /// the sidebar's last change to it, it is dropped (it may not have the
    /// change yet).
    pub fn apply_read(&mut self, dir: PathBuf, listing: Listing, stamp: u64) -> bool {
        if stamp < self.changes_of(&dir) {
            self.pending.remove(&dir);
            return false;
        }
        self.apply(dir, listing)
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn selected(&self) -> Option<usize> {
        self.sel
    }

    pub fn loaded(&self) -> bool {
        self.dirs.contains_key(Path::new(""))
    }

    /// Expanded directories in view (every parent expanded too) not read
    /// yet nor asked for; they count as asked for from now on.
    pub fn wanted(&mut self) -> Vec<PathBuf> {
        let mut want: Vec<PathBuf> = self
            .expanded
            .iter()
            .filter(|d| {
                !self.dirs.contains_key(*d) && !self.pending.contains(*d) && self.reachable(d) && !self.unlisted(d)
            })
            .cloned()
            .collect();
        want.sort();
        self.pending.extend(want.iter().cloned());
        want
    }

    /// Read directories in view, with when they were read: what a refresh
    /// looks at.
    pub fn shown_dirs(&self) -> Vec<(PathBuf, Option<SystemTime>)> {
        let mut dirs: Vec<_> = self
            .dirs
            .iter()
            .filter(|(d, _)| self.expanded.contains(*d) && self.reachable(d) && self.listed(d))
            .map(|(d, l)| (d.clone(), l.mtime))
            .collect();
        dirs.sort();
        dirs
    }

    /// Every parent of `dir` is expanded.
    fn reachable(&self, dir: &Path) -> bool {
        dir.ancestors().skip(1).all(|p| self.expanded.contains(p))
    }

    /// `dir` is the root, or every parent's listing has it as a directory.
    fn listed(&self, dir: &Path) -> bool {
        let mut at = dir;
        while let (Some(parent), Some(name)) = (at.parent(), at.file_name()) {
            let has = self.dirs.get(parent).is_some_and(|l| l.entries.iter().any(|e| e.dir && *e.name == *name));
            if !has {
                return false;
            }
            at = parent;
        }
        true
    }

    /// The listing of `dir`'s parent was read and has no directory by its name.
    fn unlisted(&self, dir: &Path) -> bool {
        match (dir.parent(), dir.file_name()) {
            (Some(parent), Some(name)) => self
                .dirs
                .get(parent)
                .is_some_and(|l| !l.entries.iter().any(|e| e.dir && *e.name == *name)),
            _ => false,
        }
    }

    /// A listing of `dir` was read. Returns whether the rows changed.
    pub fn apply(&mut self, dir: PathBuf, listing: Listing) -> bool {
        self.pending.remove(&dir);
        // Its parent no longer has it: gone while it was being read.
        if self.unlisted(&dir) {
            return false;
        }
        if self.dirs.get(&dir) == Some(&listing) {
            return false;
        }
        // Directories it no longer holds are forgotten, with all inside.
        let gone: HashSet<PathBuf> = self
            .dirs
            .keys()
            .chain(self.expanded.iter())
            .filter(|d| {
                d.parent() == Some(dir.as_path())
                    && !listing.entries.iter().any(|e| e.dir && d.file_name() == Some(e.name.as_ref()))
            })
            .cloned()
            .collect();
        if !gone.is_empty() {
            let inside = |d: &Path| gone.iter().any(|g| d.starts_with(g));
            self.dirs.retain(|d, _| !inside(d));
            self.expanded.retain(|d| !inside(d));
        }
        self.dirs.insert(dir, listing);
        self.rebuild();
        true
    }

    /// Flatten the expanded directories into rows, keeping the selection
    /// (or the nearest row left of where it was) and the scroll.
    fn rebuild(&mut self) {
        let mut rows = Vec::with_capacity(self.rows.len());
        // Depth-first, without recursion: a stack of (directory, depth, next).
        let mut stack: Vec<(PathBuf, u16, usize, bool)> = vec![(PathBuf::new(), 0, 0, false)];
        while let Some((dir, depth, next, lossy)) = stack.pop() {
            let Some(listing) = self.dirs.get(&dir) else {
                continue;
            };
            let Some(entry) = listing.entries.get(next) else {
                continue;
            };
            stack.push((dir.clone(), depth, next + 1, lossy));
            let path = dir.join(&entry.name);
            let expanded = entry.dir && self.expanded.contains(&path);
            let loading = expanded && !self.dirs.contains_key(&path);
            let lossy = lossy || entry.lossy;
            rows.push(Row { path: path.clone(), name: entry.name.clone(), depth, dir: entry.dir, expanded, loading, lossy });
            if expanded && !loading {
                stack.push((path, depth + 1, 0, lossy));
            }
        }
        let old = self.sel;
        self.rows = rows;
        self.sel = self.selected.as_ref().and_then(|p| self.rows.iter().position(|r| r.path == *p));
        // Only once its directory was read and it is not there: while that
        // is being read, or collapsed, the selection waits.
        let gone = self.selected.as_ref().is_some_and(|p| {
            let parent = p.parent().unwrap_or(Path::new(""));
            self.expanded.contains(parent) && self.reachable(parent) && self.dirs.contains_key(parent)
        });
        if self.sel.is_none() && gone {
            // Gone: its nearest shown parent, else the row where it was.
            let parent = self.selected.as_ref().and_then(|p| {
                p.ancestors().skip(1).find_map(|a| self.rows.iter().position(|r| r.path == a))
            });
            self.sel = parent.or(old.map(|i| i.min(self.rows.len().saturating_sub(1)))).filter(|_| !self.rows.is_empty());
            self.selected = self.sel.map(|i| self.rows[i].path.clone());
        }
        self.first = self.first.min(self.rows.len().saturating_sub(self.visible.max(1)));
    }

    /// Expand or collapse directory row `i`. Collapsing keeps what is
    /// expanded inside it.
    pub fn toggle(&mut self, i: usize) {
        let Some(row) = self.rows.get(i).filter(|r| r.dir) else {
            return;
        };
        let path = row.path.clone();
        if !self.expanded.remove(&path) {
            self.expanded.insert(path);
        }
        self.rebuild();
    }

    pub fn select(&mut self, i: usize) {
        if let Some(row) = self.rows.get(i) {
            self.selected = Some(row.path.clone());
            self.sel = Some(i);
        }
    }

    /// Move the selection by `delta` rows and keep it in view.
    pub fn step(&mut self, delta: isize, visible: usize) {
        if self.rows.is_empty() {
            return;
        }
        let i = match self.sel {
            Some(i) => i.saturating_add_signed(delta).min(self.rows.len() - 1),
            None if delta < 0 => self.rows.len() - 1,
            None => 0,
        };
        self.select(i);
        self.reveal(visible);
    }

    /// →: expands a collapsed directory, or moves into an expanded one.
    pub fn right(&mut self, visible: usize) {
        let Some(i) = self.sel else {
            return self.step(1, visible);
        };
        let row = &self.rows[i];
        if !row.dir {
            return;
        }
        if !row.expanded {
            self.toggle(i);
        } else if self.rows.get(i + 1).is_some_and(|r| r.depth > self.rows[i].depth) {
            self.select(i + 1);
        }
        self.reveal(visible);
    }

    /// ←: collapses an expanded directory, or moves to the parent.
    pub fn left(&mut self, visible: usize) {
        let Some(i) = self.sel else {
            return self.step(1, visible);
        };
        let row = &self.rows[i];
        if row.dir && row.expanded {
            self.toggle(i);
        } else if row.depth > 0 {
            let depth = row.depth;
            if let Some(p) = (0..i).rev().find(|&j| self.rows[j].depth < depth) {
                self.select(p);
            }
        }
        self.reveal(visible);
    }

    /// Jump to the next row whose name starts with what was typed lately.
    /// Typing one letter again and again goes through the rows starting
    /// with it.
    pub fn type_ahead(&mut self, text: &str, now: Instant, visible: usize) -> bool {
        if text.is_empty() || self.rows.is_empty() {
            return false;
        }
        let more = self.typed_at.is_some_and(|at| now.duration_since(at) < TYPE_AHEAD);
        if !more {
            self.typed.clear();
        }
        self.typed.push_str(&text.to_lowercase());
        self.typed_at = Some(now);
        let n = self.rows.len();
        let starts = |i: usize, needle: &str| self.rows[i].name.to_lowercase().starts_with(needle);
        // Going on with a word, the selected row may still match it.
        let from = self.sel.map_or(0, |i| if more { i } else { i + 1 });
        let mut found = (0..n).map(|k| (from + k) % n).find(|&i| starts(i, &self.typed));
        let mut chars = self.typed.chars();
        let first = chars.next();
        if found.is_none() && more && chars.all(|c| Some(c) == first) {
            let one = first.map(String::from).unwrap_or_default();
            let from = self.sel.map_or(0, |i| i + 1);
            found = (0..n).map(|k| (from + k) % n).find(|&i| starts(i, &one));
        }
        match found {
            Some(i) => {
                self.select(i);
                self.reveal(visible);
                true
            }
            None => false,
        }
    }

    /// Scroll by `lines` rows, `visible` rows being in view.
    pub fn scroll_by(&mut self, lines: isize, visible: usize) {
        self.visible = visible.max(1);
        let max = self.rows.len().saturating_sub(visible);
        self.first = self.first.saturating_add_signed(lines).min(max);
    }

    /// Scroll so the selection is in view, and no further than needed.
    pub fn reveal(&mut self, visible: usize) {
        let visible = visible.max(1);
        self.visible = visible;
        if let Some(i) = self.sel {
            if i < self.first {
                self.first = i;
            } else if i >= self.first + visible {
                self.first = i + 1 - visible;
            }
        }
        self.first = self.first.min(self.rows.len().saturating_sub(visible));
    }

    /// The row of `rel`, when it shows.
    pub fn index_of(&self, rel: &Path) -> Option<usize> {
        self.rows.iter().position(|r| r.path == rel)
    }

    /// Select `rel`, now if it shows, else once its folder's listing has
    /// it (as after a create or rename, before the folder is read again).
    pub fn select_path(&mut self, rel: &Path, visible: usize) {
        self.selected = Some(rel.to_path_buf());
        self.sel = self.index_of(rel);
        self.reveal(visible);
    }

    /// Expand folder `dir` (the root always is).
    pub fn expand(&mut self, dir: &Path) {
        if !dir.as_os_str().is_empty() && self.expanded.insert(dir.to_path_buf()) {
            self.rebuild();
        }
    }

    /// Change the listing of `dir` as an operation in it did, until it is
    /// read again: what the sidebar did shows at once. Nothing when it was
    /// not read.
    pub fn change_listing(&mut self, dir: &Path, change: impl FnOnce(&mut Vec<Entry>)) {
        let Some(old) = self.dirs.get(dir) else {
            return;
        };
        let mut entries = old.entries.clone();
        change(&mut entries);
        entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| natural_cmp(&a.name, &b.name)));
        entries.dedup_by(|a, b| a.name == b.name);
        *self.changes.entry(dir.to_path_buf()).or_default() += 1;
        // No time: the next refresh reads it whatever its time.
        self.apply(dir.to_path_buf(), Listing { entries, mtime: None });
    }

    /// `from` was renamed to `to`: what was read, expanded and selected in
    /// it goes with it. Call before its folder's listing has the new name
    /// (`change_listing`), which shows the rows again.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        let re = |p: &Path| p.strip_prefix(from).ok().map(|rest| if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) });
        self.dirs = std::mem::take(&mut self.dirs).into_iter().map(|(d, l)| (re(&d).unwrap_or(d), l)).collect();
        self.expanded = std::mem::take(&mut self.expanded).into_iter().map(|d| re(&d).unwrap_or(d)).collect();
        self.changes = std::mem::take(&mut self.changes).into_iter().map(|(d, g)| (re(&d).unwrap_or(d), g)).collect();
        if let Some(sel) = self.selected.as_ref().and_then(|p| re(p)) {
            self.selected = Some(sel);
        }
    }
}

/// A listing read in the background.
struct Loaded {
    root: PathBuf,
    dir: PathBuf,
    listing: Listing,
    /// The tree's change count of `dir` when the read was asked for.
    stamp: u64,
}

/// A directory to read: relative to the root, its known time (`Some`:
/// read only if it changed), the tree's change count of it.
type Read = (PathBuf, Option<Option<SystemTime>>, u64);

type Wake = Arc<dyn Fn() + Send + Sync>;

/// One window's sidebar.
pub struct Sidebar {
    pub open: bool,
    /// Width in points as chosen; see `shown_width` for what it takes.
    pub width: f32,
    /// Keys go to the tree.
    pub focused: bool,
    trees: HashMap<PathBuf, Tree>,
    /// Roots of `trees`, most recently shown last.
    used: Vec<PathBuf>,
    root: Option<PathBuf>,
    /// Directory to project root, so following focus does not look at the
    /// disk again; forgotten at each refresh, so a `git init` above shows.
    roots: HashMap<PathBuf, PathBuf>,
    /// The expanded folders and selection of roots whose trees were
    /// dropped, to show them as they were when they come back (a project
    /// still open in another tab, say).
    kept: HashMap<PathBuf, (HashSet<PathBuf>, Option<PathBuf>)>,
    inbox: Arc<Mutex<Vec<Loaded>>>,
    wake: Wake,
    /// A refresh is reading.
    refreshing: Arc<AtomicBool>,
    /// When the next refresh is due.
    pub refresh_at: Option<Instant>,
    /// Git changes of the root, by path relative to it.
    marks: Marks,
    marks_of: Option<Arc<Vec<(String, Change)>>>,
    /// The root is a repository's (git's paths are relative to it).
    repo: bool,
    /// The right-click menu, while it is open.
    pub menu: Option<Menu>,
    /// The inline field naming a new or renamed entry.
    pub edit: Option<Field>,
    /// Why something the menu did failed, and until when it shows.
    pub note: Option<(String, Instant)>,
}

/// How long a note shows.
pub const NOTE: Duration = Duration::from_secs(8);

impl Sidebar {
    /// `wake` is called from a background thread when listings are ready.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Sidebar {
            open: false,
            width: DEFAULT_WIDTH,
            focused: false,
            trees: HashMap::new(),
            used: Vec::new(),
            root: None,
            roots: HashMap::new(),
            kept: HashMap::new(),
            inbox: Arc::default(),
            wake: Arc::new(wake),
            refreshing: Arc::default(),
            refresh_at: None,
            marks: Marks::default(),
            marks_of: None,
            repo: false,
            menu: None,
            edit: None,
            note: None,
        }
    }

    pub fn tree(&self) -> Option<&Tree> {
        self.trees.get(self.root.as_ref()?)
    }

    pub fn tree_mut(&mut self) -> Option<&mut Tree> {
        self.trees.get_mut(self.root.as_ref()?)
    }

    /// Show the project of `dir` (the focused pane's directory).
    pub fn follow(&mut self, dir: Option<&Path>) {
        let Some(dir) = dir else {
            return;
        };
        let root = self.root_of(dir);
        if self.root.as_ref() != Some(&root) {
            if !self.trees.contains_key(&root) {
                let mut tree = Tree::new(root.clone());
                if let Some((expanded, selected)) = self.kept.remove(&root) {
                    tree.expanded = expanded;
                    tree.selected = selected;
                }
                self.trees.insert(root.clone(), tree);
            }
            self.used.retain(|r| *r != root);
            self.used.push(root.clone());
            // The least recently shown go, keeping what was expanded in
            // them; the current one is last.
            while self.used.len() > MAX_TREES {
                let old = self.used.remove(0);
                if let Some(tree) = self.trees.remove(&old) {
                    if self.kept.len() >= MAX_KEPT {
                        self.kept.clear();
                    }
                    self.kept.insert(old, (tree.expanded, tree.selected));
                }
            }
            self.repo = root.join(".git").exists();
            // What was asked of the last root is not asked of this one; the
            // field goes through the window (`App::sync_sidebar`), which ends
            // its composition.
            self.menu = None;
            self.marks = Marks::default();
            self.marks_of = None;
            self.root = Some(root);
            // What changed while it was not shown.
            self.refresh_at = Some(Instant::now());
        }
        self.load();
    }

    /// The project root of `dir`, looked up once.
    fn root_of(&mut self, dir: &Path) -> PathBuf {
        match self.roots.get(dir) {
            Some(root) => root.clone(),
            None => {
                let root = project_root(dir);
                if self.roots.len() > 256 {
                    self.roots.clear();
                }
                self.roots.insert(dir.to_path_buf(), root.clone());
                root
            }
        }
    }

    /// Read what the tree shows expanded and has not read yet.
    pub fn load(&mut self) {
        let Some(tree) = self.tree_mut() else {
            return;
        };
        let want = tree.wanted();
        if want.is_empty() {
            return;
        }
        let root = tree.root.clone();
        let reads = want.into_iter().map(|d| (tree.changes_of(&d), d)).map(|(g, d)| (d, None, g)).collect();
        self.spawn(root, reads, None);
    }

    /// Read directory `dir` of the shown root again now, whatever its time.
    pub fn reread(&self, dir: &Path) {
        if let Some(tree) = self.tree() {
            self.spawn(tree.root.clone(), vec![(dir.to_path_buf(), None, tree.changes_of(dir))], None);
        }
    }

    /// Read again the shown directories that changed since they were read.
    pub fn refresh(&mut self) {
        // A repository made or removed above a directory moves its root:
        // looked up again at the next `follow`.
        self.roots.clear();
        if self.refreshing.load(Atomic::Relaxed) {
            return;
        }
        let Some(tree) = self.tree() else {
            return;
        };
        let (root, dirs) = (tree.root.clone(), tree.shown_dirs());
        if dirs.is_empty() {
            return;
        }
        let reads = dirs.into_iter().map(|(d, t)| (tree.changes_of(&d), d, t)).map(|(g, d, t)| (d, Some(t), g)).collect();
        self.refreshing.store(true, Atomic::Relaxed);
        let busy = self.refreshing.clone();
        self.spawn(root, reads, Some(busy));
    }

    /// Reads `dirs` under `root` on a thread of its own. A directory with a
    /// known time (`Some`) is read only if its time changed.
    fn spawn(&self, root: PathBuf, dirs: Vec<Read>, busy: Option<Arc<AtomicBool>>) {
        let (inbox, wake) = (self.inbox.clone(), self.wake.clone());
        let done = busy.clone();
        let run = move || {
            for (dir, known, stamp) in dirs {
                if let Some(known) = known
                    && known.is_some()
                    && mtime(&root.join(&dir)) == known
                {
                    continue;
                }
                let listing = read_listing(&root, &dir);
                if let Ok(mut inbox) = inbox.lock() {
                    inbox.push(Loaded { root: root.clone(), dir, listing, stamp });
                }
                wake();
            }
            if let Some(busy) = done {
                busy.store(false, Atomic::Relaxed);
            }
        };
        if std::thread::Builder::new().name("nyx-sidebar".into()).spawn(run).is_err()
            && let Some(busy) = busy
        {
            busy.store(false, Atomic::Relaxed);
        }
    }

    /// Take in what the background reads found. True when the rows changed.
    pub fn poll(&mut self) -> bool {
        let loaded = match self.inbox.lock() {
            Ok(mut inbox) => std::mem::take(&mut *inbox),
            Err(_) => return false,
        };
        let mut changed = false;
        for l in loaded {
            if let Some(tree) = self.trees.get_mut(&l.root) {
                changed |= tree.apply_read(l.dir, l.listing, l.stamp) && self.root.as_ref() == Some(&l.root);
            }
        }
        // Directories that were expanded inside one just read.
        self.load();
        changed
    }

    /// The git changes of the shown root, as the focused pane's status
    /// found them in `dir` (paths relative to the repository's root). A
    /// status of another project than the one shown is left out.
    pub fn set_git(&mut self, files: Option<&Arc<Vec<(String, Change)>>>, dir: Option<&Path>) {
        let ours = match dir {
            Some(dir) => {
                let root = self.root_of(dir);
                self.root.as_ref() == Some(&root)
            }
            None => false,
        };
        let files = files.filter(|_| ours);
        let new = files.is_some_and(|f| self.marks_of.as_ref().is_none_or(|b| !Arc::ptr_eq(f, b)));
        if new && !self.repo {
            // `git init` since the root was first shown.
            self.repo = self.root.as_ref().is_some_and(|r| r.join(".git").exists());
        }
        let files = files.filter(|_| self.repo);
        let same = match (files, &self.marks_of) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.marks = files.map(|f| Marks::new(f)).unwrap_or_default();
            self.marks_of = files.cloned();
        }
    }

    /// What `ui` draws: `rows` rows from the first in view; `current` is
    /// the file open in the focused pane's editor; `width` in pixels.
    /// The field is open, but what it names is no longer in the tree
    /// shown: the entry renamed, or the folder a new one goes in, is gone,
    /// or another root shows.
    pub fn field_lost(&self) -> bool {
        let Some(f) = &self.edit else {
            return false;
        };
        let Some(tree) = self.tree().filter(|t| t.root == f.root) else {
            return true;
        };
        match &f.kind {
            FieldKind::New { parent, .. } => !parent.as_os_str().is_empty() && tree.index_of(parent).is_none(),
            FieldKind::Rename { rel, .. } => tree.index_of(rel).is_none(),
        }
    }

    pub fn view(&self, rows: usize, current: Option<&Path>, width: f32) -> ui::SidebarView {
        let name = |p: &Path| p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
        let note = self.note.as_ref().map(|(n, _)| n.clone());
        let menu = self.menu.as_ref().map(|m| ui::MenuView {
            kind: m.target.kind,
            name: m.target.name(),
            entries: m.entries.clone(),
            highlight: m.highlight,
            at: m.at,
            top: m.top,
            by_hand: m.by_hand,
        });
        let Some(tree) = self.tree() else {
            return ui::SidebarView {
                width,
                root: String::new(),
                rows: Vec::new(),
                first: 0,
                total: 0,
                focused: self.focused,
                loading: false,
                field: None,
                menu,
                note,
            };
        };
        let current = current.and_then(|c| c.strip_prefix(&tree.root).ok());
        // The field: on the row renamed, or on a new row as the first entry
        // of its folder (`new`, the place of that row among the rows).
        let field = self.edit.as_ref().filter(|f| f.root == tree.root);
        let (new, at, depth) = match field.map(|f| &f.kind) {
            Some(FieldKind::New { parent, .. }) if parent.as_os_str().is_empty() => (Some(0), Some(0), 0),
            Some(FieldKind::New { parent, .. }) => match tree.index_of(parent) {
                Some(p) => (Some(p + 1), Some(p + 1), tree.rows[p].depth + 1),
                None => (None, None, 0),
            },
            Some(FieldKind::Rename { rel, .. }) => (None, tree.index_of(rel), 0),
            None => (None, None, 0),
        };
        let field = field.filter(|_| at.is_some());
        let total = tree.rows.len() + new.is_some() as usize;
        // A taller window than when it was last scrolled: the last page
        // full. The field is always in view.
        let mut first = tree.first.min(total.saturating_sub(rows.max(1)));
        // Scrolled to the end of the tree: the new row does not push its
        // last row out of view.
        if new.is_some() && tree.first >= tree.rows.len().saturating_sub(rows.max(1)) {
            first = total.saturating_sub(rows.max(1));
        }
        if let Some(at) = at {
            if at < first {
                first = at;
            } else if at >= first + rows.max(1) {
                first = at + 1 - rows.max(1);
            }
        }
        let items = (first..total.min(first + rows))
            .map(|j| {
                if Some(j) == new {
                    return ui::SidebarRow {
                        index: usize::MAX,
                        name: String::new(),
                        depth,
                        dir: field.is_some_and(Field::dir),
                        expanded: false,
                        loading: false,
                        selected: false,
                        current: false,
                        tint: ui::Tint::None,
                        edit: true,
                    };
                }
                let i = j - new.is_some_and(|n| n <= j) as usize;
                let r = &tree.rows[i];
                ui::SidebarRow {
                    index: i,
                    name: r.name.clone(),
                    depth: r.depth,
                    dir: r.dir,
                    expanded: r.expanded,
                    loading: r.loading,
                    selected: tree.sel == Some(i),
                    current: current == Some(r.path.as_path()),
                    tint: match self.marks.of(&r.path, r.dir) {
                        Some(Change::Untracked | Change::Added) => ui::Tint::Added,
                        Some(Change::Modified | Change::Deleted) => ui::Tint::Modified,
                        None => ui::Tint::None,
                    },
                    edit: new.is_none() && Some(j) == at,
                }
            })
            .collect();
        ui::SidebarView {
            width,
            root: name(&tree.root),
            rows: items,
            first,
            total,
            focused: self.focused,
            loading: !tree.loaded(),
            field: field.map(Field::view),
            menu,
            note,
        }
    }
}

/// Git changes by path, for tinting rows.
#[derive(Default)]
struct Marks {
    files: HashMap<PathBuf, Change>,
    /// Directories with changes inside.
    dirs: HashMap<PathBuf, Change>,
    /// Untracked directories, listed by git as a whole.
    untracked: HashSet<PathBuf>,
}

impl Marks {
    fn new(files: &[(String, Change)]) -> Self {
        let mut m = Marks::default();
        for (path, change) in files {
            let p = PathBuf::from(path.trim_end_matches('/'));
            if path.ends_with('/') {
                m.untracked.insert(p.clone());
            } else {
                m.files.insert(p.clone(), *change);
            }
            for dir in p.ancestors().skip(1).filter(|d| !d.as_os_str().is_empty()) {
                let e = m.dirs.entry(dir.to_path_buf()).or_insert(*change);
                // A directory with anything modified inside reads as modified.
                if *change != Change::Untracked && *change != Change::Added {
                    *e = Change::Modified;
                }
            }
        }
        m
    }

    fn of(&self, path: &Path, dir: bool) -> Option<Change> {
        if !self.untracked.is_empty() && path.ancestors().any(|a| self.untracked.contains(a)) {
            return Some(Change::Untracked);
        }
        if dir { self.dirs.get(path).copied() } else { self.files.get(path).copied() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(names: &[&str]) -> Listing {
        let mut entries: Vec<Entry> = names
            .iter()
            .map(|n| Entry { name: n.trim_end_matches('/').into(), dir: n.ends_with('/'), lossy: false })
            .collect();
        entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| natural_cmp(&a.name, &b.name)));
        Listing { entries, mtime: None }
    }

    fn names(t: &Tree) -> Vec<String> {
        t.rows().iter().map(|r| format!("{}{}", "  ".repeat(r.depth as usize), r.name)).collect()
    }

    /// A tree with src/ (holding ui/ and main.rs), docs/ and two files.
    fn sample() -> Tree {
        let mut t = Tree::new(PathBuf::from("/p"));
        assert_eq!(t.wanted(), [PathBuf::new()]);
        assert!(t.wanted().is_empty(), "asked once");
        t.apply(PathBuf::new(), listing(&["README.md", "src/", "Cargo.toml", "docs/"]));
        t
    }

    #[test]
    fn natural_order_ignores_case() {
        let mut v = vec!["file10", "File2", "file1", "b", "A", "a", "file02", "x9y", "x10y"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["A", "a", "b", "file1", "File2", "file02", "file10", "x9y", "x10y"]);
    }

    #[test]
    fn directories_come_first() {
        let t = sample();
        assert_eq!(names(&t), ["docs", "src", "Cargo.toml", "README.md"]);
    }

    #[test]
    fn expand_collapse_and_flatten() {
        let mut t = sample();
        t.toggle(1);
        assert!(t.rows()[1].expanded && t.rows()[1].loading);
        assert_eq!(t.wanted(), [PathBuf::from("src")]);
        t.apply("src".into(), listing(&["main.rs", "ui/"]));
        assert_eq!(names(&t), ["docs", "src", "  ui", "  main.rs", "Cargo.toml", "README.md"]);
        t.toggle(2);
        t.apply("src/ui".into(), listing(&["a.rs"]));
        assert_eq!(names(&t), ["docs", "src", "  ui", "    a.rs", "  main.rs", "Cargo.toml", "README.md"]);
        // Collapsing src keeps ui expanded for next time.
        t.toggle(1);
        assert_eq!(names(&t), ["docs", "src", "Cargo.toml", "README.md"]);
        t.toggle(1);
        assert_eq!(t.rows().len(), 7);
        assert!(t.wanted().is_empty(), "already read");
        // Toggling a file does nothing.
        t.toggle(6);
        assert_eq!(t.rows().len(), 7);
    }

    #[test]
    fn hidden_parents_are_not_read() {
        let mut t = sample();
        t.toggle(1);
        assert_eq!(t.wanted(), [PathBuf::from("src")]);
        // Collapsed again before it was read: nothing more is asked.
        t.toggle(1);
        assert!(t.wanted().is_empty());
        t.apply("src".into(), listing(&["ui/"]));
        t.toggle(1);
        t.toggle(2);
        t.toggle(1);
        assert!(t.wanted().is_empty(), "src/ui is inside a collapsed directory");
        t.toggle(1);
        assert_eq!(t.wanted(), [PathBuf::from("src/ui")]);
    }

    #[test]
    fn arrows_move_expand_and_collapse() {
        let mut t = sample();
        t.step(1, 10);
        assert_eq!(t.selected(), Some(0));
        t.step(1, 10);
        assert_eq!(t.selected(), Some(1));
        // → expands src, → again moves into it once it is read.
        t.right(10);
        assert!(t.rows()[1].expanded);
        t.right(10);
        assert_eq!(t.selected(), Some(1), "nothing inside yet");
        t.apply("src".into(), listing(&["main.rs", "ui/"]));
        t.right(10);
        assert_eq!(t.rows()[t.selected().unwrap()].name, "ui");
        t.step(1, 10);
        assert_eq!(t.rows()[t.selected().unwrap()].name, "main.rs");
        // ← on a file goes to its parent, on an expanded directory collapses it.
        t.left(10);
        assert_eq!(t.selected(), Some(1));
        t.left(10);
        assert!(!t.rows()[1].expanded);
        assert_eq!(t.selected(), Some(1));
        // ← at the top level stays.
        t.left(10);
        assert_eq!(t.selected(), Some(1));
        t.step(-5, 10);
        assert_eq!(t.selected(), Some(0));
        t.step(50, 10);
        assert_eq!(t.selected(), Some(3));
    }

    #[test]
    fn type_ahead_jumps_and_cycles() {
        let mut t = Tree::new(PathBuf::from("/p"));
        t.apply(PathBuf::new(), listing(&["cargo.lock", "Cargo.toml", "src/", "scripts/", "README.md"]));
        let now = Instant::now();
        assert!(t.type_ahead("s", now, 10));
        assert_eq!(t.rows()[t.selected().unwrap()].name, "scripts");
        assert!(t.type_ahead("r", now + Duration::from_millis(100), 10));
        assert_eq!(t.rows()[t.selected().unwrap()].name, "src");
        // A pause starts a new word, from after the selection.
        assert!(t.type_ahead("c", now + Duration::from_secs(3), 10));
        assert_eq!(t.rows()[t.selected().unwrap()].name, "cargo.lock");
        // The same letter again goes to the next row starting with it.
        assert!(t.type_ahead("c", now + Duration::from_millis(3100), 10));
        assert_eq!(t.rows()[t.selected().unwrap()].name, "Cargo.toml");
        assert!(!t.type_ahead("z", now + Duration::from_secs(9), 10));
        assert_eq!(t.rows()[t.selected().unwrap()].name, "Cargo.toml");
    }

    #[test]
    fn scrolling_shows_a_window_of_rows() {
        let mut t = Tree::new(PathBuf::from("/p"));
        let many: Vec<String> = (0..50_000).map(|i| format!("f{i}")).collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        t.apply(PathBuf::new(), listing(&refs));
        assert_eq!(t.rows().len(), 50_000);
        t.scroll_by(100, 30);
        assert_eq!(t.first, 100);
        t.scroll_by(1_000_000, 30);
        assert_eq!(t.first, 50_000 - 30);
        t.scroll_by(-1_000_000, 30);
        assert_eq!(t.first, 0);
        // The selection is kept in view, no further than needed.
        t.select(45);
        t.reveal(30);
        assert_eq!(t.first, 16);
        t.step(-40, 30);
        assert_eq!(t.first, 5);

        let mut sb = Sidebar::new(|| {});
        sb.root = Some(t.root.clone());
        sb.trees.insert(t.root.clone(), t);
        let v = sb.view(30, None, 400.0);
        assert_eq!((v.first, v.rows.len(), v.total), (5, 30, 50_000));
        assert_eq!(v.rows[0].name, "f5");
        assert!(v.rows[0].selected);
    }

    #[test]
    fn refresh_keeps_expansion_selection_and_scroll() {
        let mut t = sample();
        t.toggle(1);
        t.apply("src".into(), listing(&["main.rs", "ui/"]));
        t.select(3);
        t.first = 1;
        // A file appears at the top level and one inside src.
        let changed = t.apply(PathBuf::new(), listing(&["README.md", "src/", "Cargo.toml", "docs/", "build.rs"]));
        assert!(changed);
        t.apply("src".into(), listing(&["main.rs", "ui/", "lib.rs"]));
        assert_eq!(names(&t), ["docs", "src", "  ui", "  lib.rs", "  main.rs", "build.rs", "Cargo.toml", "README.md"]);
        assert_eq!(t.rows()[t.selected().unwrap()].name, "main.rs");
        assert_eq!(t.first, 1);
        // Unchanged listings change nothing.
        assert!(!t.apply("src".into(), listing(&["main.rs", "ui/", "lib.rs"])));
        // The selected file goes: the selection stays near.
        t.apply("src".into(), listing(&["ui/"]));
        assert_eq!(t.rows()[t.selected().unwrap()].name, "src");
        assert_eq!(t.shown_dirs().len(), 2);
    }

    #[test]
    fn selection_waits_for_its_directory() {
        let mut t = Tree::new(PathBuf::from("/p"));
        t.expanded.insert("src".into());
        t.selected = Some("src/main.rs".into());
        t.apply(PathBuf::new(), listing(&["src/", "a.md"]));
        assert_eq!(t.selected(), None);
        t.apply("src".into(), listing(&["main.rs"]));
        assert_eq!(t.rows()[t.selected().unwrap()].name, "main.rs");
    }

    fn with_tree(t: Tree) -> Sidebar {
        Sidebar { root: Some(t.root.clone()), trees: HashMap::from([(t.root.clone(), t)]), ..Sidebar::new(|| {}) }
    }

    /// A new entry's field is a row of its own, first in its folder; a
    /// rename's is on the row; both stay in view.
    #[test]
    fn the_field_has_a_row_in_view() {
        let mut t = sample();
        t.toggle(1);
        t.apply("src".into(), listing(&["main.rs", "ui/"]));
        let mut sb = with_tree(t);
        sb.edit = Some(Field::new_entry("/p".into(), "src".into(), false));
        let v = sb.view(10, None, 400.0);
        let shown: Vec<(String, bool, u16)> = v.rows.iter().map(|r| (r.name.clone(), r.edit, r.depth)).collect();
        assert_eq!(shown[1], ("src".into(), false, 0));
        assert_eq!(shown[2], (String::new(), true, 1));
        assert_eq!(shown[3].0, "ui");
        assert_eq!(v.total, 7);
        assert_eq!(v.rows[3].index, 2, "rows after it keep their index");
        assert!(v.field.is_some());
        // At the root: the very first row.
        sb.edit = Some(Field::new_entry("/p".into(), PathBuf::new(), true));
        let v = sb.view(10, None, 400.0);
        assert!(v.rows[0].edit && v.rows[0].dir && v.rows[1].name == "docs");
        // A rename: on its row, scrolled into view.
        sb.edit = Some(Field::rename("/p".into(), "README.md".into(), false));
        let v = sb.view(2, None, 400.0);
        assert_eq!(v.rows.iter().map(|r| (r.name.as_str(), r.edit)).collect::<Vec<_>>(), [("Cargo.toml", false), ("README.md", true)]);
        // Another root's field is not shown.
        sb.edit = Some(Field::rename("/q".into(), "README.md".into(), false));
        let v = sb.view(10, None, 400.0);
        assert!(v.field.is_none() && v.rows.iter().all(|r| !r.edit));
    }

    /// A create or rename shows at once, selected, before the folder is
    /// read again; a renamed folder keeps what was open in it.
    #[test]
    fn changes_show_before_the_folder_is_read_again() {
        let mut t = sample();
        t.toggle(1);
        t.apply("src".into(), listing(&["main.rs", "ui/"]));
        t.toggle(2);
        t.apply("src/ui".into(), listing(&["a.rs"]));
        t.select(3);
        t.change_listing(Path::new("src"), |e| e.push(Entry { name: "lib.rs".into(), dir: false, lossy: false }));
        t.select_path(Path::new("src/lib.rs"), 10);
        assert_eq!(names(&t), ["docs", "src", "  ui", "    a.rs", "  lib.rs", "  main.rs", "Cargo.toml", "README.md"]);
        assert_eq!(t.rows()[t.selected().unwrap()].name, "lib.rs");
        // src renamed to core: ui stays open in it.
        t.moved(Path::new("src"), Path::new("core"));
        t.change_listing(Path::new(""), |e| e.iter_mut().filter(|e| e.name == "src").for_each(|e| e.name = "core".into()));
        t.select_path(Path::new("core"), 10);
        let shown = names(&t);
        assert_eq!(shown, ["core", "  ui", "    a.rs", "  lib.rs", "  main.rs", "docs", "Cargo.toml", "README.md"]);
        assert_eq!(t.selected(), Some(0));
        // The next refresh reads it whatever its time.
        assert!(t.shown_dirs().iter().any(|(d, at)| d.as_os_str().is_empty() && at.is_none()));
        // Gone to the Trash: the row goes, the selection stays near.
        t.select(3);
        t.change_listing(Path::new("core"), |e| e.retain(|e| e.name != "lib.rs"));
        assert_eq!(t.rows().len(), 7);
        assert!(t.selected().is_some());
    }

    /// A listing read before the sidebar's own last change to that folder
    /// is out of date: a renamed folder keeps what was open in it.
    #[test]
    fn an_older_listing_does_not_undo_a_change() {
        let mut t = sample();
        t.toggle(1);
        t.apply("src".into(), listing(&["ui/"]));
        t.toggle(1 + 1);
        t.apply("src/ui".into(), listing(&["a.rs"]));
        let asked = t.changes_of(Path::new(""));
        t.moved(Path::new("src"), Path::new("core"));
        t.change_listing(Path::new(""), |e| e.iter_mut().filter(|e| e.name == "src").for_each(|e| e.name = "core".into()));
        // The read asked for before the rename arrives: it has `src`.
        assert!(!t.apply_read(PathBuf::new(), listing(&["docs/", "src/", "Cargo.toml", "README.md"]), asked));
        assert_eq!(names(&t), ["core", "  ui", "    a.rs", "docs", "Cargo.toml", "README.md"]);
        // One asked for after it is taken.
        let now = t.changes_of(Path::new(""));
        assert!(t.apply_read(PathBuf::new(), listing(&["docs/", "core/", "Cargo.toml", "README.md", "new.md"]), now));
        assert_eq!(names(&t), ["core", "  ui", "    a.rs", "docs", "Cargo.toml", "new.md", "README.md"]);
    }

    /// With a new entry's row in the tree, scrolling still reaches the
    /// tree's last row.
    #[test]
    fn the_new_row_does_not_hide_the_last_row() {
        let mut t = sample();
        t.toggle(1);
        t.apply("src".into(), listing(&["main.rs", "ui/"]));
        // docs, src, ui, main.rs, Cargo.toml, README.md: 4 in view, at the end.
        let total = t.rows().len();
        t.first = total - 4;
        let mut sb = with_tree(t);
        sb.edit = Some(Field::new_entry("/p".into(), "src/ui".into(), false));
        let v = sb.view(4, None, 400.0);
        assert_eq!(v.total, total + 1);
        let shown: Vec<(&str, bool)> = v.rows.iter().map(|r| (r.name.as_str(), r.edit)).collect();
        assert_eq!(shown, [("", true), ("main.rs", false), ("Cargo.toml", false), ("README.md", false)]);
        // A field far above is brought into view all the same.
        sb.edit = Some(Field::new_entry("/p".into(), "docs".into(), false));
        let v = sb.view(4, None, 400.0);
        assert!(v.rows.iter().any(|r| r.edit));
    }

    /// The field goes once what it names is no longer in the tree.
    #[test]
    fn the_field_is_lost_with_its_row() {
        let mut t = sample();
        t.toggle(1);
        t.apply("src".into(), listing(&["main.rs"]));
        let mut sb = with_tree(t);
        assert!(!sb.field_lost());
        sb.edit = Some(Field::rename("/p".into(), "src/main.rs".into(), false));
        assert!(!sb.field_lost());
        sb.tree_mut().unwrap().apply("src".into(), listing(&["lib.rs"]));
        assert!(sb.field_lost(), "renamed away from under it");
        sb.edit = Some(Field::new_entry("/p".into(), "src".into(), true));
        assert!(!sb.field_lost());
        sb.tree_mut().unwrap().apply(PathBuf::new(), listing(&["docs/", "README.md"]));
        assert!(sb.field_lost(), "its folder is gone");
        sb.edit = Some(Field::new_entry("/p".into(), PathBuf::new(), false));
        assert!(!sb.field_lost(), "the root is always there");
        sb.edit = Some(Field::new_entry("/q".into(), PathBuf::new(), false));
        assert!(sb.field_lost(), "another root");
    }

    /// A row whose name, or a folder's above it, is not UTF-8 is marked.
    #[test]
    fn names_not_in_utf8_are_marked() {
        use std::os::unix::ffi::OsStrExt;
        let t = Temp::new("lossy");
        let odd = std::ffi::OsStr::from_bytes(b"a\xFF");
        t.file("plain.rs", "");
        let root = match std::fs::create_dir(t.0.join(odd)) {
            // APFS takes only UTF-8 names; other volumes (shares, FAT) take any.
            Err(e) if e.raw_os_error() == Some(libc::EILSEQ) => {
                let entry = |name: &str, dir, lossy| Entry { name: name.into(), dir, lossy };
                Listing { entries: vec![entry("a\u{FFFD}", true, true), entry("plain.rs", false, false)], mtime: None }
            }
            made => {
                made.unwrap();
                let root = read_listing(&t.0, Path::new(""));
                let marks: Vec<(String, bool)> = root.entries.iter().map(|e| (e.name.clone(), e.lossy)).collect();
                assert_eq!(marks, [("a\u{FFFD}".to_string(), true), ("plain.rs".to_string(), false)]);
                root
            }
        };
        let mut tree = Tree::new(t.0.clone());
        tree.apply(PathBuf::new(), root);
        tree.toggle(0);
        tree.apply("a\u{FFFD}".into(), Listing { entries: vec![Entry { name: "in.rs".into(), dir: false, lossy: false }], mtime: None });
        let rows: Vec<(String, bool)> = tree.rows().iter().map(|r| (r.name.clone(), r.lossy)).collect();
        assert_eq!(rows, [("a\u{FFFD}".into(), true), ("in.rs".into(), true), ("plain.rs".into(), false)]);
    }

    /// Whether a name would show is asked of the same ignore rules.
    #[test]
    fn a_hidden_name_is_known_before_it_is_listed() {
        let t = Temp::new("shows");
        std::fs::create_dir_all(t.0.join(".git")).unwrap();
        t.file(".gitignore", "*.log\nout/\n");
        t.file("src/a.log", "");
        t.file("src/a.rs", "");
        std::fs::create_dir_all(t.0.join("src/out")).unwrap();
        assert!(!shows(&t.0, Path::new("src"), "a.log"));
        assert!(!shows(&t.0, Path::new("src"), "out"));
        assert!(shows(&t.0, Path::new("src"), "a.rs"));
        assert!(!shows(&t.0, Path::new(""), ".git"));
        assert!(!shows(&t.0, Path::new("src"), "missing.rs"));
        assert!(shows(&t.0, Path::new(""), ".gitignore"));
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("nyx-sidebar-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
        fn file(&self, rel: &str, text: &str) {
            let p = self.0.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn listings_follow_ignore_rules() {
        let t = Temp::new("ignore");
        std::fs::create_dir_all(t.0.join(".git")).unwrap();
        t.file(".gitignore", "target/\n*.log\n/build\n");
        t.file("src/main.rs", "");
        t.file("src/debug.log", "");
        t.file("src/build/x.rs", "");
        t.file("target/out", "");
        t.file("build/out", "");
        t.file(".env", "");
        t.file("a.log", "");
        t.file("Z.md", "");
        let names = |rel: &str| -> Vec<String> {
            read_listing(&t.0, Path::new(rel)).entries.iter().map(|e| format!("{}{}", e.name, if e.dir { "/" } else { "" })).collect()
        };
        assert_eq!(names(""), ["src/", ".env", ".gitignore", "Z.md"]);
        // The root's rules apply in a directory read on its own; `/build`
        // only at the root.
        assert_eq!(names("src"), ["build/", "main.rs"]);
        assert!(read_listing(&t.0, Path::new("gone")).entries.is_empty());
        assert!(read_listing(&t.0, Path::new("")).mtime.is_some());
    }

    #[test]
    fn root_is_the_git_root_or_the_directory() {
        let t = Temp::new("root");
        t.file("repo/src/deep/x.rs", "");
        t.file("plain/sub/y", "");
        std::fs::create_dir_all(t.0.join("repo/.git")).unwrap();
        assert_eq!(project_root(&t.0.join("repo/src/deep")), t.0.join("repo"));
        assert_eq!(project_root(&t.0.join("repo")), t.0.join("repo"));
        assert_eq!(project_root(&t.0.join("plain/sub")), t.0.join("plain/sub"));
        // A worktree's .git is a file.
        t.file("wt/.git", "gitdir: elsewhere");
        t.file("wt/a/b", "");
        assert_eq!(project_root(&t.0.join("wt/a")), t.0.join("wt"));
    }

    #[test]
    fn background_reads_arrive_through_wake() {
        let t = Temp::new("load");
        t.file("src/main.rs", "");
        t.file("b.txt", "");
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let mut sb = Sidebar::new(move || {
            let _ = tx.lock().unwrap().send(());
        });
        sb.follow(Some(&t.0));
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(sb.poll());
        let rows: Vec<String> = sb.tree().unwrap().rows().iter().map(|r| r.name.clone()).collect();
        assert_eq!(rows, ["src", "b.txt"]);
        sb.tree_mut().unwrap().toggle(0);
        sb.load();
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(sb.poll());
        assert_eq!(sb.tree().unwrap().rows().len(), 3);
        // A refresh reads only what changed: a new file in src.
        std::thread::sleep(Duration::from_millis(20));
        t.file("src/lib.rs", "");
        sb.refresh();
        let mut ok = false;
        let until = Instant::now() + Duration::from_secs(5);
        while !ok && Instant::now() < until {
            let _ = rx.recv_timeout(Duration::from_millis(100));
            ok = sb.poll();
        }
        assert_eq!(sb.tree().unwrap().rows().len(), 4);
        assert!(sb.tree().unwrap().rows()[0].expanded);
    }

    #[test]
    fn git_changes_tint_files_and_their_directories() {
        let files = Arc::new(vec![
            ("src/main.rs".to_string(), Change::Modified),
            ("new/".to_string(), Change::Untracked),
            ("docs/a.md".to_string(), Change::Added),
        ]);
        let m = Marks::new(&files);
        assert_eq!(m.of(Path::new("src/main.rs"), false), Some(Change::Modified));
        assert_eq!(m.of(Path::new("src"), true), Some(Change::Modified));
        assert_eq!(m.of(Path::new("src/ui.rs"), false), None);
        assert_eq!(m.of(Path::new("new"), true), Some(Change::Untracked));
        assert_eq!(m.of(Path::new("new/x/y.rs"), false), Some(Change::Untracked));
        assert_eq!(m.of(Path::new("docs"), true), Some(Change::Added));
        assert_eq!(m.of(Path::new("docs/a.md"), false), Some(Change::Added));
    }

    #[test]
    fn width_limits_and_narrow_windows() {
        assert_eq!(shown_width(false, 240.0, 1200.0), 0.0);
        assert_eq!(shown_width(true, 240.0, 1200.0), 240.0);
        assert_eq!(shown_width(true, 10.0, 1200.0), MIN_WIDTH);
        assert_eq!(shown_width(true, 2000.0, 1000.0), 500.0);
        assert_eq!(shown_width(true, f32::NAN, 1200.0), DEFAULT_WIDTH);
        // Narrower to leave the panes room, and hidden when even the
        // narrowest does not.
        assert_eq!(shown_width(true, 240.0, 590.0), 230.0);
        assert_eq!(shown_width(true, 240.0, 520.0), MIN_WIDTH);
        assert_eq!(shown_width(true, 240.0, 519.0), 0.0);
    }

    use std::collections::BTreeMap;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n.max(1) as u64) as usize
        }
    }

    fn lst(entries: &[(String, bool)]) -> Listing {
        let mut entries: Vec<Entry> = entries.iter().map(|(n, d)| Entry { name: n.clone(), dir: *d, lossy: false }).collect();
        entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| natural_cmp(&a.name, &b.name)));
        Listing { entries, mtime: None }
    }

    // ---------------------------------------------------------------- natural_cmp

    fn random_name(r: &mut Rng) -> String {
        const PARTS: &[&str] = &[
            "", "0", "00", "007", "7", "10", "a", "A", "b", "B", "é", "É", "e\u{301}", "ß", "SS", "İ", "i", "K", "\u{212A}",
            "-", ".", " ", "_", "18446744073709551616", "99999999999999999999999", "ǅ", "ǆ", "Ǆ", "z",
        ];
        let n = r.below(5);
        (0..n).map(|_| PARTS[r.below(PARTS.len())]).collect()
    }

    #[test]
    fn natural_order_is_a_total_order() {
        let mut r = Rng(0x9E37_79B9_7F4A_7C15);
        let names: Vec<String> = (0..400).map(|_| random_name(&mut r)).collect();
        for a in &names {
            assert_eq!(natural_cmp(a, a), Ordering::Equal);
            for b in &names {
                let ab = natural_cmp(a, b);
                assert_eq!(ab, natural_cmp(b, a).reverse(), "antisymmetry {a:?} {b:?}");
                if ab == Ordering::Equal {
                    assert_eq!(a, b, "equal only when identical");
                }
            }
        }
        for _ in 0..200_000 {
            let (a, b, c) = (&names[r.below(400)], &names[r.below(400)], &names[r.below(400)]);
            if natural_cmp(a, b) != Ordering::Greater && natural_cmp(b, c) != Ordering::Greater {
                assert_ne!(natural_cmp(a, c), Ordering::Greater, "transitivity {a:?} {b:?} {c:?}");
            }
        }
        let mut v = names.clone();
        v.sort_by(|a, b| natural_cmp(a, b));
    }

    // ---------------------------------------------------------------- Tree model

    /// What rows the tree should show: depth-first over the read listings of
    /// expanded directories.
    fn reference(dirs: &HashMap<PathBuf, Listing>, expanded: &HashSet<PathBuf>) -> Vec<(PathBuf, u16, bool, bool)> {
        fn walk(
            dirs: &HashMap<PathBuf, Listing>,
            expanded: &HashSet<PathBuf>,
            dir: &Path,
            depth: u16,
            out: &mut Vec<(PathBuf, u16, bool, bool)>,
        ) {
            let Some(l) = dirs.get(dir) else { return };
            for e in &l.entries {
                let p = dir.join(&e.name);
                let open = e.dir && expanded.contains(&p);
                out.push((p.clone(), depth, e.dir, open));
                if open {
                    walk(dirs, expanded, &p, depth + 1, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(dirs, expanded, Path::new(""), 0, &mut out);
        out
    }

    /// A random file system: directory -> entries.
    fn random_fs(r: &mut Rng) -> BTreeMap<PathBuf, Vec<(String, bool)>> {
        let mut fs = BTreeMap::new();
        fn fill(r: &mut Rng, fs: &mut BTreeMap<PathBuf, Vec<(String, bool)>>, dir: PathBuf, depth: usize) {
            let n = r.below(6);
            let mut entries: Vec<(String, bool)> = Vec::new();
            for k in 0..n {
                let dir_entry = depth < 3 && r.below(2) == 0;
                let name = format!("{}{}", ["a", "B", "c", "d10", "d9", "é"][r.below(6)], k);
                entries.push((name.clone(), dir_entry));
                if dir_entry {
                    fill(r, fs, dir.join(&name), depth + 1);
                }
            }
            fs.insert(dir, entries);
        }
        fill(r, &mut fs, PathBuf::new(), 0);
        fs
    }

    fn check(t: &Tree, visible: usize, what: &str) {
        let want = reference(&t.dirs, &t.expanded);
        let got: Vec<_> = t.rows.iter().map(|r| (r.path.clone(), r.depth, r.dir, r.expanded)).collect();
        assert_eq!(got, want, "{what}: rows");
        let mut seen = HashSet::new();
        for r in &t.rows {
            assert!(seen.insert(r.path.clone()), "{what}: duplicate {:?}", r.path);
            assert_eq!(r.depth as usize + 1, r.path.components().count(), "{what}: depth");
        }
        if let Some(i) = t.sel {
            assert!(i < t.rows.len(), "{what}: selection out of range");
            assert_eq!(t.selected.as_ref(), Some(&t.rows[i].path), "{what}: selection index and path agree");
        }
        let max = t.rows.len().saturating_sub(visible.max(1));
        assert!(t.first <= max, "{what}: first {} beyond the last full page ({max}), {} rows, {visible} visible", t.first, t.rows.len());
    }

    #[test]
    fn tree_matches_a_reference_model() {
        for seed in 1..300u64 {
            let mut r = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1);
            let mut fs = random_fs(&mut r);
            let mut t = Tree::new(PathBuf::from("/p"));
            let mut visible = 1 + r.below(12);
            let mut inflight: Vec<(PathBuf, Listing)> = Vec::new();
            let now = Instant::now();
            let mut ms = 0u64;
            for step in 0..120 {
                let what = format!("seed {seed} step {step}");
                for d in t.wanted() {
                    let l = lst(fs.get(&d).map(Vec::as_slice).unwrap_or(&[]));
                    inflight.push((d, l));
                }
                match r.below(14) {
                    // A read arrives, in any order.
                    0..=2 if !inflight.is_empty() => {
                        let k = r.below(inflight.len());
                        let (d, l) = inflight.swap_remove(k);
                        t.apply(d, l);
                    }
                    3 if !t.rows.is_empty() => {
                        let i = r.below(t.rows.len());
                        t.toggle(i);
                    }
                    4 => t.step([-1, 1, -(visible as isize), visible as isize, isize::MIN / 2, isize::MAX / 2][r.below(6)], visible),
                    5 => t.right(visible),
                    6 => t.left(visible),
                    7 => {
                        ms += [50, 100, 2000][r.below(3)];
                        let c = ["a", "b", "c", "d", "é", "1", "A"][r.below(7)];
                        t.type_ahead(c, now + Duration::from_millis(ms), visible);
                    }
                    8 => t.scroll_by([-3, 3, -100, 100][r.below(4)], visible),
                    9 => visible = 1 + r.below(12),
                    10 if !t.rows.is_empty() => {
                        let i = r.below(t.rows.len());
                        t.select(i);
                    }
                    // The disk changes: an entry goes, comes, or turns from file to directory.
                    11 | 12 => {
                        let dirs: Vec<PathBuf> = fs.keys().cloned().collect();
                        let d = dirs[r.below(dirs.len())].clone();
                        let entries = fs.get_mut(&d).unwrap();
                        match r.below(3) {
                            0 if !entries.is_empty() => {
                                let k = r.below(entries.len());
                                entries.remove(k);
                            }
                            1 if !entries.is_empty() => {
                                let k = r.below(entries.len());
                                entries[k].1 = !entries[k].1;
                                let p = d.join(&entries[k].0);
                                fs.entry(p).or_default();
                            }
                            _ => {
                                let name = format!("n{}", r.below(50));
                                if !entries.iter().any(|e| e.0 == name) {
                                    entries.push((name, false));
                                }
                            }
                        }
                        // A refresh reads it again.
                        if t.dirs.contains_key(&d) {
                            inflight.push((d.clone(), lst(fs.get(&d).map(Vec::as_slice).unwrap_or(&[]))));
                        }
                    }
                    _ => {}
                }
                // Selection, scroll and rows are as they should be after every
                // step but a change of window height (which the UI clamps when
                // it next scrolls).
                let _ = &what;
                check_rows(&t, &what);
            }
            // All reads arrive: nothing stays loading.
            loop {
                for d in t.wanted() {
                    let l = lst(fs.get(&d).map(Vec::as_slice).unwrap_or(&[]));
                    inflight.push((d, l));
                }
                let Some((d, l)) = inflight.pop() else { break };
                t.apply(d, l);
            }
            assert!(t.rows.iter().all(|r| !r.loading), "seed {seed}: a row stays loading");
        }
    }

    fn check_rows(t: &Tree, what: &str) {
        let want = reference(&t.dirs, &t.expanded);
        let got: Vec<_> = t.rows.iter().map(|r| (r.path.clone(), r.depth, r.dir, r.expanded)).collect();
        assert_eq!(got, want, "{what}: rows");
        if let Some(i) = t.sel {
            assert!(i < t.rows.len(), "{what}");
            assert_eq!(t.selected.as_ref(), Some(&t.rows[i].path), "{what}");
        }
        assert!(t.first < t.rows.len().max(1), "{what}");
    }

    /// Collapsing a big folder by clicking it (`toggle`, as `sidebar_open`
    /// does) scrolls back so the last page is full.
    #[test]
    fn collapsing_keeps_the_last_page_full() {
        let mut t = Tree::new(PathBuf::from("/p"));
        t.apply(PathBuf::new(), lst(&[("big".into(), true), ("a.txt".into(), false), ("b.txt".into(), false)]));
        t.toggle(0);
        let many: Vec<(String, bool)> = (0..200).map(|i| (format!("f{i}"), false)).collect();
        t.apply("big".into(), lst(&many));
        let visible = 30;
        t.scroll_by(1_000, visible);
        assert_eq!(t.first, 203 - 30);
        // Click on "big" to close it: the click selects row 0 and toggles it.
        t.select(0);
        t.toggle(0);
        assert_eq!(t.rows().len(), 3);
        check(&t, visible, "after collapsing by click");
    }

    #[test]
    fn a_shrinking_refresh_keeps_the_last_page_full() {
        let mut t = Tree::new(PathBuf::from("/p"));
        let many: Vec<(String, bool)> = (0..200).map(|i| (format!("f{i}"), false)).collect();
        t.apply(PathBuf::new(), lst(&many));
        t.scroll_by(1_000, 30);
        // `git clean` / a build cleaning its output: 180 files go.
        t.apply(PathBuf::new(), lst(&many[..20]));
        let shown = Sidebar { root: Some(t.root.clone()), trees: HashMap::from([(t.root.clone(), t)], ), ..Sidebar::new(|| {}) }
            .view(30, None, 400.0);
        assert_eq!((shown.rows.len(), shown.first), (20, 0));
    }

    /// A taller window than when it was scrolled shows a full last page.
    #[test]
    fn a_taller_window_shows_a_full_last_page() {
        let mut t = Tree::new(PathBuf::from("/p"));
        let many: Vec<(String, bool)> = (0..100).map(|i| (format!("f{i}"), false)).collect();
        t.apply(PathBuf::new(), lst(&many));
        t.scroll_by(1_000, 10);
        assert_eq!(t.first, 90);
        let sb = Sidebar { root: Some(t.root.clone()), trees: HashMap::from([(t.root.clone(), t)]), ..Sidebar::new(|| {}) };
        let v = sb.view(40, None, 400.0);
        assert_eq!((v.first, v.rows.len()), (60, 40));
    }

    /// A folder deleted on disk while expanded is no longer read at each
    /// refresh, nor remembered as expanded.
    #[test]
    fn a_deleted_expanded_folder_is_forgotten() {
        let mut t = Tree::new(PathBuf::from("/p"));
        t.apply(PathBuf::new(), lst(&[("build".into(), true), ("a".into(), false)]));
        t.toggle(0);
        t.apply("build".into(), lst(&[("x".into(), false)]));
        // `rm -rf build`: the root is read again, build is gone; its own read
        // finds nothing and no time.
        t.apply(PathBuf::new(), lst(&[("a".into(), false)]));
        t.apply("build".into(), Listing::default());
        let refreshed: Vec<_> = t.shown_dirs().into_iter().map(|(d, _)| d).collect();
        assert_eq!(refreshed, [PathBuf::new()], "a refresh looks only at folders that are shown");
        assert!(!t.expanded.contains(Path::new("build")));
        assert!(t.wanted().is_empty());
        // Made again: it shows collapsed.
        t.apply(PathBuf::new(), lst(&[("build".into(), true), ("a".into(), false)]));
        assert!(!t.rows()[0].expanded);
    }

    /// 50k entries in one folder: how long flattening takes (each listing
    /// arrival, each expand/collapse, each refresh that changes anything).
    #[test]
    fn rebuild_cost_of_50k_rows() {
        let mut t = Tree::new(PathBuf::from("/p"));
        let mut many: Vec<(String, bool)> = (0..50_000).map(|i| (format!("file-{i}.rs"), false)).collect();
        many.push(("zz".into(), true));
        t.apply(PathBuf::new(), lst(&many));
        let start = Instant::now();
        const N: u32 = 20;
        for _ in 0..N {
            t.toggle(0);
        }
        let per = start.elapsed() / N;
        eprintln!("rebuild of 50k rows: {per:?}");
        let start = Instant::now();
        let mut sb = Sidebar::new(|| {});
        sb.root = Some(t.root.clone());
        sb.trees.insert(t.root.clone(), t);
        for _ in 0..1000 {
            std::hint::black_box(sb.view(60, None, 400.0));
            std::hint::black_box(sb.tree_mut().unwrap().wanted());
        }
        eprintln!("view + wanted per frame: {:?}", start.elapsed() / 1000);
    }

    /// `cd` through many directories outside a repository keeps the trees of
    /// the most recently shown roots only, the current one among them.
    #[test]
    fn only_recent_roots_keep_their_trees() {
        let base = std::env::temp_dir().join(format!("nyx-sidebar-roots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for i in 0..300 {
            std::fs::create_dir_all(base.join(format!("d{i}"))).unwrap();
        }
        let mut sb = Sidebar::new(|| {});
        for i in 0..300 {
            sb.follow(Some(&base.join(format!("d{i}"))));
        }
        let kept = sb.trees.len();
        let current = sb.tree().map(|t| t.root.clone());
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(kept, MAX_TREES);
        assert_eq!(current, Some(base.join("d299")));
    }

    // ---------------------------------------------------------------- git tints

    /// Names git would quote (spaces, ` -> `, quotes, tabs) and renames are
    /// tinted, from what `git status --porcelain=v1 -z` prints.
    #[test]
    fn odd_names_are_tinted() {
        let out = "## main\0R  new -> name\0sp ace\0?? a -> b\0?? q\"uote\0?? tab\tx\0";
        let files = crate::git::changed_files(out).unwrap();
        let m = Marks::new(&files);
        for name in ["new -> name", "a -> b", "q\"uote", "tab\tx"] {
            assert!(m.of(Path::new(name), false).is_some(), "{name:?} untinted; parsed as {:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>());
        }
    }

    // ---------------------------------------------------------------- roots

    /// `git init` in the parent of the shown directory: the directory now
    /// belongs to that project. The root found before is looked up again
    /// at the sidebar's next refresh (every `REFRESH`, or as soon as a
    /// command changed files), not at every frame.
    #[test]
    fn git_init_in_a_parent_moves_the_root() {
        let base = std::env::temp_dir().join(format!("nyx-sidebar-init-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("proj/src")).unwrap();
        let mut sb = Sidebar::new(|| {});
        sb.follow(Some(&base.join("proj/src")));
        let before = sb.tree().map(|t| t.root.clone());
        std::fs::create_dir_all(base.join("proj/.git")).unwrap();
        // Frames before the refresh keep the root found.
        sb.follow(Some(&base.join("proj/src")));
        let cached = sb.tree().map(|t| t.root.clone());
        sb.refresh();
        sb.follow(Some(&base.join("proj/src")));
        let after = sb.tree().map(|t| t.root.clone());
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(before, Some(base.join("proj/src")));
        assert_eq!(cached, before);
        assert_eq!(after, Some(base.join("proj")), "the root of the new repository");
    }

    /// Two tabs, one in each of two projects, the user going back and forth
    /// between them, while a third tab `cd`s through many directories: the
    /// tree of a project dropped with the least recently shown ones comes
    /// back with its folders expanded as they were.
    #[test]
    fn a_project_open_in_a_tab_keeps_its_tree() {
        let base = std::env::temp_dir().join(format!("nyx-sidebar-evict-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for i in 0..40 {
            std::fs::create_dir_all(base.join(format!("d{i}"))).unwrap();
        }
        std::fs::create_dir_all(base.join("app/.git")).unwrap();
        std::fs::create_dir_all(base.join("app/src")).unwrap();
        let mut sb = Sidebar::new(|| {});
        sb.follow(Some(&base.join("app")));
        let t = sb.tree_mut().unwrap();
        t.apply(PathBuf::new(), lst(&[("src".into(), true)]));
        t.toggle(0);
        assert!(t.expanded.contains(Path::new("src")));
        // The other tab: `cd` into 40 directories, one after another.
        for i in 0..40 {
            sb.follow(Some(&base.join(format!("d{i}"))));
        }
        let dropped = !sb.trees.contains_key(&base.join("app"));
        // Back to the tab in app.
        sb.follow(Some(&base.join("app")));
        let kept = sb.tree().unwrap().expanded.contains(Path::new("src"));
        let _ = std::fs::remove_dir_all(&base);
        assert!(dropped, "more roots than MAX_TREES were shown");
        assert!(kept, "app/src was expanded and app is still open in a tab");
    }
}
