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
    let walker = WalkBuilder::new(&dir)
        .max_depth(Some(1))
        .hidden(false)
        .parents(true)
        .ignore(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        // .gitignore applies outside git repositories too, as in the finder.
        .require_git(false)
        .follow_links(false)
        .filter_entry(|e| e.file_name() != ".git")
        .build();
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
        entries.push(Entry { name: entry.file_name().to_string_lossy().into_owned(), dir });
        if entries.len() >= MAX_ENTRIES {
            break;
        }
    }
    entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| natural_cmp(&a.name, &b.name)));
    Listing { entries, mtime: stamp }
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
    typed: String,
    typed_at: Option<Instant>,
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
            typed: String::new(),
            typed_at: None,
        }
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
            .filter(|d| !self.dirs.contains_key(*d) && !self.pending.contains(*d) && self.reachable(d))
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
            .filter(|(d, _)| self.expanded.contains(*d) && self.reachable(d))
            .map(|(d, l)| (d.clone(), l.mtime))
            .collect();
        dirs.sort();
        dirs
    }

    /// Every parent of `dir` is expanded.
    fn reachable(&self, dir: &Path) -> bool {
        dir.ancestors().skip(1).all(|p| self.expanded.contains(p))
    }

    /// A listing of `dir` was read. Returns whether the rows changed.
    pub fn apply(&mut self, dir: PathBuf, listing: Listing) -> bool {
        self.pending.remove(&dir);
        if self.dirs.get(&dir) == Some(&listing) {
            return false;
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
        let mut stack: Vec<(PathBuf, u16, usize)> = vec![(PathBuf::new(), 0, 0)];
        while let Some((dir, depth, next)) = stack.pop() {
            let Some(listing) = self.dirs.get(&dir) else {
                continue;
            };
            let Some(entry) = listing.entries.get(next) else {
                continue;
            };
            stack.push((dir.clone(), depth, next + 1));
            let path = dir.join(&entry.name);
            let expanded = entry.dir && self.expanded.contains(&path);
            let loading = expanded && !self.dirs.contains_key(&path);
            rows.push(Row { path: path.clone(), name: entry.name.clone(), depth, dir: entry.dir, expanded, loading });
            if expanded && !loading {
                stack.push((path, depth + 1, 0));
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
        self.first = self.first.min(self.rows.len().saturating_sub(1));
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
        let max = self.rows.len().saturating_sub(visible);
        self.first = self.first.saturating_add_signed(lines).min(max);
    }

    /// Scroll so the selection is in view, and no further than needed.
    pub fn reveal(&mut self, visible: usize) {
        let visible = visible.max(1);
        if let Some(i) = self.sel {
            if i < self.first {
                self.first = i;
            } else if i >= self.first + visible {
                self.first = i + 1 - visible;
            }
        }
        self.first = self.first.min(self.rows.len().saturating_sub(visible));
    }
}

/// A listing read in the background.
struct Loaded {
    root: PathBuf,
    dir: PathBuf,
    listing: Listing,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// One window's sidebar.
pub struct Sidebar {
    pub open: bool,
    /// Width in points as chosen; see `shown_width` for what it takes.
    pub width: f32,
    /// Keys go to the tree.
    pub focused: bool,
    trees: HashMap<PathBuf, Tree>,
    root: Option<PathBuf>,
    /// Directory to project root, so following focus does not look at the
    /// disk again.
    roots: HashMap<PathBuf, PathBuf>,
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
}

impl Sidebar {
    /// `wake` is called from a background thread when listings are ready.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Sidebar {
            open: false,
            width: DEFAULT_WIDTH,
            focused: false,
            trees: HashMap::new(),
            root: None,
            roots: HashMap::new(),
            inbox: Arc::default(),
            wake: Arc::new(wake),
            refreshing: Arc::default(),
            refresh_at: None,
            marks: Marks::default(),
            marks_of: None,
            repo: false,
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
        let root = match self.roots.get(dir) {
            Some(root) => root.clone(),
            None => {
                let root = project_root(dir);
                if self.roots.len() > 256 {
                    self.roots.clear();
                }
                self.roots.insert(dir.to_path_buf(), root.clone());
                root
            }
        };
        if self.root.as_ref() != Some(&root) {
            self.trees.entry(root.clone()).or_insert_with(|| Tree::new(root.clone()));
            self.repo = root.join(".git").exists();
            self.root = Some(root);
            // What changed while it was not shown.
            self.refresh_at = Some(Instant::now());
        }
        self.load();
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
        self.spawn(root, want.into_iter().map(|d| (d, None)).collect(), None);
    }

    /// Read again the shown directories that changed since they were read.
    pub fn refresh(&mut self) {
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
        self.refreshing.store(true, Atomic::Relaxed);
        let busy = self.refreshing.clone();
        self.spawn(root, dirs.into_iter().map(|(d, t)| (d, Some(t))).collect(), Some(busy));
    }

    /// Reads `dirs` under `root` on a thread of its own. A directory with a
    /// known time (`Some`) is read only if its time changed.
    fn spawn(&self, root: PathBuf, dirs: Vec<(PathBuf, Option<Option<SystemTime>>)>, busy: Option<Arc<AtomicBool>>) {
        let (inbox, wake) = (self.inbox.clone(), self.wake.clone());
        let done = busy.clone();
        let run = move || {
            for (dir, known) in dirs {
                if let Some(known) = known
                    && known.is_some()
                    && mtime(&root.join(&dir)) == known
                {
                    continue;
                }
                let listing = read_listing(&root, &dir);
                if let Ok(mut inbox) = inbox.lock() {
                    inbox.push(Loaded { root: root.clone(), dir, listing });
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
                changed |= tree.apply(l.dir, l.listing) && self.root.as_ref() == Some(&l.root);
            }
        }
        // Directories that were expanded inside one just read.
        self.load();
        changed
    }

    /// The git changes of the shown root, as the focused pane's status
    /// found them (paths relative to the repository's root).
    pub fn set_git(&mut self, files: Option<&Arc<Vec<(String, Change)>>>) {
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
    pub fn view(&self, rows: usize, current: Option<&Path>, width: f32) -> ui::SidebarView {
        let name = |p: &Path| p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
        let Some(tree) = self.tree() else {
            return ui::SidebarView {
                width,
                root: String::new(),
                rows: Vec::new(),
                first: 0,
                total: 0,
                focused: self.focused,
                loading: false,
            };
        };
        let current = current.and_then(|c| c.strip_prefix(&tree.root).ok());
        let items = tree
            .rows
            .iter()
            .enumerate()
            .skip(tree.first)
            .take(rows)
            .map(|(i, r)| ui::SidebarRow {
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
            })
            .collect();
        ui::SidebarView {
            width,
            root: name(&tree.root),
            rows: items,
            first: tree.first,
            total: tree.rows.len(),
            focused: self.focused,
            loading: !tree.loaded(),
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
            .map(|n| Entry { name: n.trim_end_matches('/').into(), dir: n.ends_with('/') })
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
}
