//! The sidebar's right-click menu and what its items do: the items for a
//! file, a folder or the root, moving the highlight, the keys that run an
//! item, where the menu goes in the window, the inline field that names a
//! new or renamed entry, and the file operations behind them.
//!
//! Creating, renaming and checking a name are single quick calls and run
//! where they are asked for. Moving to the Trash, opening with the default
//! app and revealing in the Finder go through AppKit and can wait on a
//! slow volume: `Job::run` is meant for a thread of its own.

use std::path::{Path, PathBuf};

use unicode_segmentation::UnicodeSegmentation;

use crate::tabs::{next_boundary, prev_boundary};

/// One item of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Open,
    OpenWith,
    NewTerminal,
    NewFile,
    NewFolder,
    Reveal,
    CopyPath,
    CopyRelative,
    CopyName,
    Rename,
    Trash,
}

/// How an item is coloured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    /// New Terminal Tab Here.
    Mint,
    /// Move to Trash.
    Danger,
}

impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Item::Open => "Open",
            Item::OpenWith => "Open with Default App",
            Item::NewTerminal => "New Terminal Tab Here",
            Item::NewFile => "New File…",
            Item::NewFolder => "New Folder…",
            Item::Reveal => "Reveal in Finder",
            Item::CopyPath => "Copy Path",
            Item::CopyRelative => "Copy Relative Path",
            Item::CopyName => "Copy Name",
            Item::Rename => "Rename…",
            Item::Trash => "Move to Trash",
        }
    }

    /// The keys shown at the right of the item.
    pub fn shortcut(self) -> Option<&'static str> {
        Some(match self {
            Item::Open => "↵",
            Item::NewTerminal => "⌘T",
            Item::NewFile => "⌘N",
            Item::NewFolder => "⇧⌘N",
            Item::Reveal => "⌥⌘R",
            Item::CopyPath => "⌥⌘C",
            Item::CopyRelative => "⇧⌥⌘C",
            Item::Rename => "F2",
            Item::Trash => "⌘⌫",
            Item::OpenWith | Item::CopyName => return None,
        })
    }

    pub fn tone(self) -> Tone {
        match self {
            Item::NewTerminal => Tone::Mint,
            Item::Trash => Tone::Danger,
            _ => Tone::Plain,
        }
    }
}

/// What the menu is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    /// The sidebar's root, from a right-click on its empty part.
    Root,
}

impl Kind {
    /// The word the header starts with.
    pub fn word(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Folder | Kind::Root => "folder",
        }
    }
}

/// The menu's entries after its header, `None` being a separator.
pub fn entries(kind: Kind) -> Vec<Option<Item>> {
    use Item::*;
    let mut v = match kind {
        Kind::File => vec![None, Some(Open), Some(OpenWith), None, Some(Reveal)],
        Kind::Folder | Kind::Root => vec![None, Some(NewTerminal), None, Some(NewFile), Some(NewFolder), None, Some(Reveal)],
    };
    v.extend([None, Some(CopyPath), Some(CopyRelative), Some(CopyName)]);
    if kind != Kind::Root {
        v.extend([None, Some(Rename), None, Some(Trash)]);
    }
    v
}

/// A row of a menu, for where it goes and how the highlight moves: also of
/// the menus that are not the sidebar's (see `popup`).
pub trait Row {
    /// In points.
    fn height(&self) -> f32;
    /// The highlight stops on it, and it can be run.
    fn chosen(&self) -> bool;
}

impl Row for Option<Item> {
    fn height(&self) -> f32 {
        if self.is_some() { ITEM_H } else { SEP_H }
    }

    fn chosen(&self) -> bool {
        self.is_some()
    }
}

/// The first item: highlighted when the menu opens.
pub fn first<R: Row>(entries: &[R]) -> usize {
    entries.iter().position(R::chosen).unwrap_or(0)
}

/// The item `delta` items from `from`, over the separators, going round
/// at the ends as the finder's list does.
pub fn step<R: Row>(entries: &[R], from: usize, delta: isize) -> usize {
    let items: Vec<usize> = (0..entries.len()).filter(|&i| entries[i].chosen()).collect();
    if items.is_empty() {
        return from;
    }
    // From a row that is none, the first step is to the next one that way.
    let at = match items.binary_search(&from) {
        Ok(at) => at as isize,
        Err(next) => next as isize - isize::from(delta > 0),
    };
    items[(at + delta).rem_euclid(items.len() as isize) as usize]
}

/// A key as the menu's shortcuts see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press<'a> {
    Enter,
    F2,
    Backspace,
    /// The key of a ⌘ shortcut (see `input::shortcut_key`).
    Char(&'a str),
}

/// Modifiers held, as booleans.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

/// The item whose shortcut `press` with `mods` is, exactly those modifiers.
pub fn shortcut(press: Press, m: Mods) -> Option<Item> {
    let only = |cmd: bool, shift: bool, alt: bool| m == Mods { cmd, shift, alt, ctrl: false };
    match press {
        Press::Enter if only(false, false, false) => Some(Item::Open),
        Press::F2 if only(false, false, false) => Some(Item::Rename),
        Press::Backspace if only(true, false, false) => Some(Item::Trash),
        Press::Char(c) => match c.to_ascii_lowercase().as_str() {
            "t" if only(true, false, false) => Some(Item::NewTerminal),
            "n" if only(true, false, false) => Some(Item::NewFile),
            "n" if only(true, true, false) => Some(Item::NewFolder),
            "r" if only(true, false, true) => Some(Item::Reveal),
            "c" if only(true, false, true) => Some(Item::CopyPath),
            "c" if only(true, true, true) => Some(Item::CopyRelative),
            _ => None,
        },
        _ => None,
    }
}

/// Whether the shortcut of `item` works on a selected row without the
/// menu, the sidebar having the keys: Return already opens a row, and ⌘T
/// opens a terminal only in a folder (on a file it is a new tab as ever).
pub fn without_menu(item: Item, dir: bool) -> bool {
    match item {
        Item::Open | Item::OpenWith | Item::CopyName => false,
        Item::NewTerminal => dir,
        _ => true,
    }
}

/// What an item acts on: the root joined with a path relative to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub root: PathBuf,
    /// "" for the root itself.
    pub rel: PathBuf,
    pub kind: Kind,
    /// Its name, or a folder's it is in, is not UTF-8 on disk: the name
    /// shown is not the real one, so nothing is done to the path but copy
    /// it (see `on_disk`).
    pub lossy: bool,
}

impl Target {
    pub fn path(&self) -> PathBuf {
        if self.rel.as_os_str().is_empty() { self.root.clone() } else { self.root.join(&self.rel) }
    }

    /// The name as the header shows it, with a `/` after a folder's.
    pub fn name(&self) -> String {
        let p = self.path();
        let name = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
        if self.kind == Kind::File || name.ends_with('/') { name } else { format!("{name}/") }
    }

    /// The bare name, as Copy Name copies it.
    pub fn bare_name(&self) -> String {
        let p = self.path();
        p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
    }

    /// The folder new entries go in: the folder itself, or a file's.
    pub fn folder(&self) -> PathBuf {
        match self.kind {
            Kind::File => self.rel.parent().map(Path::to_path_buf).unwrap_or_default(),
            _ => self.rel.clone(),
        }
    }
}

/// Whether `item` acts on the file or folder on disk, rather than only
/// copying its name or path.
pub fn on_disk(item: Item) -> bool {
    !matches!(item, Item::CopyPath | Item::CopyRelative | Item::CopyName)
}

/// The note for a name that is not UTF-8 on disk, when asked to act on it.
pub fn not_utf8(name: &str) -> String {
    format!("“{name}” is not named in UTF-8, so it can only be copied from here")
}

/// Why `item` is not done to `target`, said in the note before any
/// question or field opens: a name not in UTF-8, or the root (or a folder
/// it is in) seen through a symlinked folder. `Job::run` and the rename
/// check the root again.
pub fn refusal(target: &Target, item: Item) -> Option<String> {
    if target.lossy && on_disk(item) {
        return Some(not_utf8(&target.bare_name()));
    }
    if matches!(item, Item::Rename | Item::Trash) && target.kind != Kind::Root {
        return not_the_root(&target.root, &target.rel).err();
    }
    None
}

/// The entries for `target`: those of its kind, or only the copies for a
/// name that is not UTF-8.
pub fn entries_for(target: &Target) -> Vec<Option<Item>> {
    let all = entries(target.kind);
    if !target.lossy {
        return all;
    }
    let mut v = vec![None];
    v.extend(all.into_iter().flatten().filter(|&i| !on_disk(i)).map(Some));
    v
}

/// The path relative to the sidebar's root, as Copy Relative Path gives
/// it: `.` for the root.
pub fn relative(rel: &Path) -> String {
    if rel.as_os_str().is_empty() { ".".into() } else { rel.to_string_lossy().into_owned() }
}

/// The open menu: the sidebar's, or with other rows one of `popup`'s.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu<T = Target, R = Option<Item>> {
    pub target: T,
    pub entries: Vec<R>,
    /// Index in `entries` of the item under the pointer or chosen with
    /// the arrows.
    pub highlight: usize,
    /// Where it was opened, in pixels.
    pub at: (f32, f32),
    /// The first entry shown, when the window is too short for all of
    /// them and they scroll.
    pub top: usize,
    /// It was scrolled by hand since the highlight last moved: it stays
    /// there, wherever the highlight is.
    pub by_hand: bool,
    /// Trackpad scrolling not yet worth a whole entry, in pixels.
    pub scroll_px: f64,
}

impl Menu {
    pub fn new(target: Target, at: (f32, f32)) -> Self {
        let entries = entries_for(&target);
        Menu { highlight: first(&entries), target, entries, at, top: 0, by_hand: false, scroll_px: 0.0 }
    }

    pub fn has(&self, item: Item) -> bool {
        self.entries.contains(&Some(item))
    }
}

impl<T, R: Row> Menu<T, R> {
    /// Move the highlight, and scroll it into view in a window `height`
    /// points tall.
    pub fn step(&mut self, delta: isize, height: f32) {
        self.highlight = step(&self.entries, self.highlight, delta);
        self.top = match body(&self.entries, height) {
            Some(room) => scroll_to(&self.entries, self.top, self.highlight, room),
            None => 0,
        };
        self.by_hand = false;
    }

    /// Scroll by `delta` entries in a window `height` points tall; whether
    /// they moved. The highlight stays on an item in view, and with none
    /// there on a row that does nothing: nothing out of sight is run.
    pub fn scroll(&mut self, delta: isize, height: f32) -> bool {
        let Some(room) = body(&self.entries, height) else {
            self.top = 0;
            return false;
        };
        let top = shown_top(&self.entries, self.top, self.highlight, self.by_hand, room);
        let to = (top as isize + delta).clamp(0, last_top(&self.entries, room) as isize) as usize;
        if to == top {
            return false;
        }
        (self.top, self.by_hand) = (to, true);
        let end = shown_end(&self.entries, self.top, room);
        if self.highlight < self.top || self.highlight >= end {
            let mut inside = (self.top..end).filter(|&i| self.entries[i].chosen());
            let near = if self.highlight < self.top { inside.next() } else { inside.next_back() };
            self.highlight = near.unwrap_or(self.top);
        }
        true
    }
}

// Sizes in points, multiplied by the scale where they are drawn.
pub const WIDTH: f32 = 280.0;
pub const PAD: f32 = 6.0;
pub const BORDER: f32 = 1.0;
pub const HEADER_H: f32 = 28.0;
pub const ITEM_H: f32 = 30.0;
/// A separator's line and the space above and below it.
pub const SEP_H: f32 = 1.0 + 2.0 * 4.0;
/// Between the menu and the window's edges.
pub const MARGIN: f32 = 4.0;
/// The strips above and below entries that scroll, with a chevron when
/// there are more that way.
pub const CUE_H: f32 = 14.0;

/// The room for the entries, in points, in an area `height` points tall
/// (the window under its title bar and above the status bar) that is too
/// short for them all: they then scroll between two cue strips under the
/// fixed header. `None` when they all fit.
pub fn body<R: Row>(entries: &[R], height: f32) -> Option<f32> {
    let max = height - 2.0 * MARGIN;
    if size(entries).1 <= max {
        return None;
    }
    Some((max - 2.0 * (BORDER + PAD) - HEADER_H - 2.0 * CUE_H).max(ITEM_H))
}

/// The end (exclusive) of the entries shown from `top` in `room` points:
/// at least one.
pub fn shown_end<R: Row>(entries: &[R], top: usize, room: f32) -> usize {
    let mut used = 0.0;
    let mut end = top;
    while end < entries.len() && (end == top || used + entries[end].height() <= room + 0.01) {
        used += entries[end].height();
        end += 1;
    }
    end
}

/// The last `top` that is needed: from it, every entry to the end shows.
pub fn last_top<R: Row>(entries: &[R], room: f32) -> usize {
    (0..entries.len()).find(|&t| shown_end(entries, t, room) == entries.len()).unwrap_or(0)
}

/// `top` moved no further than needed for entry `i` to show. With only
/// separators (or others the highlight does not stop on) before `i` it is 0, and with only separators after it the
/// last top: the first item shows the menu as it opened, the last its end.
pub fn scroll_to<R: Row>(entries: &[R], top: usize, i: usize, room: f32) -> usize {
    let last = last_top(entries, room);
    let mut top = top.min(last);
    if i < top {
        top = i;
    }
    while top < i && shown_end(entries, top, room) <= i {
        top += 1;
    }
    let quiet = |rows: &[R]| !rows.iter().any(R::chosen);
    if quiet(&entries[..i.min(entries.len())]) && shown_end(entries, 0, room) > i {
        return 0;
    }
    if last <= i && entries.get(i + 1..).is_some_and(quiet) {
        return last;
    }
    top
}

/// The first entry drawn of a menu whose own is `top`.
pub fn shown_top<R: Row>(entries: &[R], top: usize, highlight: usize, by_hand: bool, room: f32) -> usize {
    if by_hand { top.min(last_top(entries, room)) } else { scroll_to(entries, top, highlight, room) }
}

/// The menu's width and height in points.
pub fn size<R: Row>(entries: &[R]) -> (f32, f32) {
    let body: f32 = entries.iter().map(R::height).sum();
    (WIDTH, 2.0 * (BORDER + PAD) + HEADER_H + body)
}

/// Where a menu of `size` opened at `at` goes in `bounds` (all in the same
/// units): its top-left corner at the pointer, or flipped to the pointer's
/// left or above it when it would cross the right or bottom edge, and
/// moved in when even that does not fit. A menu taller than the window
/// starts at its top.
pub fn place(at: (f32, f32), size: (f32, f32), bounds: crate::scene::Rect, margin: f32) -> (f32, f32) {
    let axis = |p: f32, len: f32, lo: f32, extent: f32| {
        let hi = lo + extent - margin;
        let lo = lo + margin;
        let v = if p + len <= hi { p } else if p - len >= lo { p - len } else { hi - len };
        v.min(hi - len).max(lo)
    };
    (axis(at.0, size.0, bounds.x, bounds.w), axis(at.1, size.1, bounds.y, bounds.h))
}

/// What the inline field names.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldKind {
    /// The entry at `rel`.
    Rename { rel: PathBuf, dir: bool },
    /// A new file or folder in `parent`.
    New { parent: PathBuf, dir: bool },
}

/// The text field in the tree, on the row renamed or on a new row.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub root: PathBuf,
    pub kind: FieldKind,
    pub text: String,
    /// Byte offset of the caret in `text`.
    pub cursor: usize,
    /// The other end of the selection; the same as `cursor` when nothing
    /// is selected.
    pub anchor: usize,
    /// What an input method is composing, shown at the caret.
    pub preedit: String,
    /// Why the name was refused, until the text changes.
    pub error: Option<String>,
}

/// Longest name in bytes (`NAME_MAX`).
const MAX_NAME: usize = 255;

impl Field {
    pub fn rename(root: PathBuf, rel: PathBuf, dir: bool) -> Self {
        let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let end = stem_end(&name, dir);
        Field { root, kind: FieldKind::Rename { rel, dir }, cursor: end, anchor: 0, text: name, preedit: String::new(), error: None }
    }

    pub fn new_entry(root: PathBuf, parent: PathBuf, dir: bool) -> Self {
        Field { root, kind: FieldKind::New { parent, dir }, text: String::new(), cursor: 0, anchor: 0, preedit: String::new(), error: None }
    }

    /// The folder the name is in, relative to the root.
    pub fn folder(&self) -> PathBuf {
        match &self.kind {
            FieldKind::Rename { rel, .. } => rel.parent().map(Path::to_path_buf).unwrap_or_default(),
            FieldKind::New { parent, .. } => parent.clone(),
        }
    }

    pub fn dir(&self) -> bool {
        match self.kind {
            FieldKind::Rename { dir, .. } | FieldKind::New { dir, .. } => dir,
        }
    }

    fn selection(&self) -> (usize, usize) {
        (self.anchor.min(self.cursor), self.anchor.max(self.cursor))
    }

    /// Delete the selection; true if there was one.
    fn take_selection(&mut self) -> bool {
        let (a, b) = self.selection();
        if a == b {
            return false;
        }
        self.text.replace_range(a..b, "");
        self.cursor = a;
        self.anchor = a;
        true
    }

    fn changed(&mut self) {
        self.error = None;
        // What was typed can join the text after it into one character.
        if self.cursor < self.text.len() && !self.text.grapheme_indices(true).any(|(i, _)| i == self.cursor) {
            self.cursor = next_boundary(&self.text, self.cursor).unwrap_or(self.text.len());
        }
        self.anchor = self.cursor;
    }

    /// Type `s` at the caret, or in place of the selection. Control
    /// characters and line breaks are left out; the name stops at 255
    /// bytes.
    pub fn insert(&mut self, s: &str) {
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        if s.is_empty() {
            return;
        }
        self.take_selection();
        let room = MAX_NAME.saturating_sub(self.text.len());
        let mut end = s.len().min(room);
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        self.text.insert_str(self.cursor, &s[..end]);
        self.cursor += end;
        self.changed();
    }

    pub fn backspace(&mut self) {
        if !self.take_selection()
            && let Some(prev) = prev_boundary(&self.text, self.cursor)
        {
            self.text.replace_range(prev..self.cursor, "");
            self.cursor = prev;
        }
        self.changed();
    }

    pub fn delete(&mut self) {
        if !self.take_selection()
            && let Some(next) = next_boundary(&self.text, self.cursor)
        {
            self.text.replace_range(self.cursor..next, "");
        }
        self.changed();
    }

    /// ⌥⌫: the word before the caret, with what separates it from the
    /// caret (`.`, `-`, `_`, spaces).
    pub fn delete_word(&mut self) {
        if !self.take_selection() {
            let before = &self.text[..self.cursor];
            let word = |c: char| c.is_alphanumeric();
            let trimmed = before.trim_end_matches(|c: char| !word(c));
            let start = trimmed.trim_end_matches(word).len();
            self.text.replace_range(start..self.cursor, "");
            self.cursor = start;
        }
        self.changed();
    }

    /// ⌘⌫: from the start to the caret.
    pub fn delete_to_start(&mut self) {
        if !self.take_selection() {
            self.text.replace_range(..self.cursor, "");
            self.cursor = 0;
        }
        self.changed();
    }

    pub fn left(&mut self) {
        let (a, b) = self.selection();
        self.cursor = if a != b { a } else { prev_boundary(&self.text, self.cursor).unwrap_or(0) };
        self.anchor = self.cursor;
    }

    pub fn right(&mut self) {
        let (a, b) = self.selection();
        self.cursor = if a != b { b } else { next_boundary(&self.text, self.cursor).unwrap_or(self.text.len()) };
        self.anchor = self.cursor;
    }

    pub fn home(&mut self) {
        self.cursor = 0;
        self.anchor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.text.len();
        self.anchor = self.cursor;
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    /// What the tree draws: the text with the composition in it, the
    /// caret, the selection and the composition as byte ranges of it.
    pub fn view(&self) -> crate::ui::FieldView {
        let mut text = self.text.clone();
        text.insert_str(self.cursor, &self.preedit);
        let p = self.preedit.len();
        let (a, b) = self.selection();
        let shift = |i: usize| if i >= self.cursor && p > 0 { i + p } else { i };
        crate::ui::FieldView {
            text,
            caret: self.cursor + p,
            selection: (a != b && p == 0).then(|| (shift(a), shift(b))),
            preedit: (p > 0).then(|| (self.cursor, self.cursor + p)),
            error: self.error.clone(),
            dir: self.dir(),
        }
    }
}

/// Where the name ends without its extension, as the Finder selects it
/// for a rename: all of a folder's name, and of a dotfile's (`.gitignore`).
pub fn stem_end(name: &str, dir: bool) -> usize {
    if dir {
        return name.len();
    }
    match name.rfind('.') {
        Some(i) if i > 0 => i,
        _ => name.len(),
    }
}

/// Why `name` cannot name an entry, if it cannot.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Type a name".into());
    }
    if name.contains('/') {
        return Err("A name cannot contain “/”".into());
    }
    if name.contains('\0') {
        return Err("A name cannot contain a NUL character".into());
    }
    if name == "." || name == ".." {
        return Err(format!("“{name}” is not a name you can use"));
    }
    if name.len() > MAX_NAME {
        return Err("The name is too long".into());
    }
    Ok(())
}

/// An error as said to the user: its text without the OS's error number.
pub fn reason(err: &std::io::Error) -> String {
    let text = err.to_string();
    match text.find(" (os error") {
        Some(i) => text[..i].to_string(),
        None => text,
    }
}

/// Whether `a` and `b` are one entry on disk (a case-only rename on a
/// volume that ignores case), not following symlinks.
fn same_entry(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::symlink_metadata(a), std::fs::symlink_metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

/// Refuses `name` in `dir` when something is there by that name already,
/// a symlink included; `renaming` is the entry being renamed, which may
/// take its own name in another case.
fn free(dir: &Path, name: &str, renaming: Option<&str>) -> Result<(), String> {
    let to = dir.join(name);
    match std::fs::symlink_metadata(&to) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(reason(&e)),
        Ok(_) if renaming.is_some_and(|old| alias(dir, old, name)) => Ok(()),
        Ok(_) => Err(format!("“{name}” already exists here")),
    }
}

/// Refuses to act on `rel` under `root` when it is the root itself or a
/// folder above it, reached through a symlinked folder (`up -> ..`). Only
/// the parent is resolved, so a symlink row still means the link itself.
pub fn not_the_root(root: &Path, rel: &Path) -> Result<(), String> {
    let refused = || Err("That is the sidebar's root, or a folder it is in".to_string());
    let path = root.join(rel);
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return refused();
    };
    if rel.as_os_str().is_empty() {
        return refused();
    }
    let parent = std::fs::canonicalize(parent).map_err(|e| reason(&e))?;
    let root = std::fs::canonicalize(root).map_err(|e| reason(&e))?;
    if root.starts_with(parent.join(name)) {
        return refused();
    }
    Ok(())
}

/// Whether `dir` lists an entry spelled exactly `name`, byte for byte.
fn listed_exactly(dir: &Path, name: &str) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| entries.flatten().any(|e| e.file_name() == name))
}

/// Make an empty file `name` in `dir`, never over an existing one.
pub fn create_file(dir: &Path, name: &str) -> Result<(), String> {
    check_name(name)?;
    free(dir, name, None)?;
    std::fs::OpenOptions::new().write(true).create_new(true).open(dir.join(name)).map(drop).map_err(|e| exists_or(e, name))
}

/// Make folder `name` in `dir`.
pub fn create_dir(dir: &Path, name: &str) -> Result<(), String> {
    check_name(name)?;
    free(dir, name, None)?;
    std::fs::create_dir(dir.join(name)).map_err(|e| exists_or(e, name))
}

fn exists_or(e: std::io::Error, name: &str) -> String {
    if e.kind() == std::io::ErrorKind::AlreadyExists { format!("“{name}” already exists here") } else { reason(&e) }
}

/// Rename entry `old` in `dir` to `new`, the entry itself (a symlink, not
/// what it points to), never over another one. The same name does
/// nothing; another case of it renames on a volume that ignores case.
pub fn rename(dir: &Path, old: &str, new: &str) -> Result<(), String> {
    check_name(new)?;
    if old == new {
        return Ok(());
    }
    free(dir, new, Some(old))?;
    let (from, to) = (dir.join(old), dir.join(new));
    if alias(dir, old, new) {
        // Only the case or the Unicode spelling differs, on a volume that
        // ignores it.
        return std::fs::rename(&from, &to).map_err(|e| reason(&e));
    }
    rename_new(&from, &to).map_err(|e| exists_or(e, new))
}

/// Whether `new` in `dir` is only another spelling of entry `old` (case,
/// Unicode normalisation) on a volume that takes both as one: the same
/// entry is found under it, and no entry is listed with that exact name.
/// Two hard links to one file are two entries, so not that.
fn alias(dir: &Path, old: &str, new: &str) -> bool {
    old != new && same_entry(&dir.join(old), &dir.join(new)) && !listed_exactly(dir, new)
}

/// `rename`, failing when `to` exists.
fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let (a, b) = (std::ffi::CString::new(from.as_os_str().as_bytes())?, std::ffi::CString::new(to.as_os_str().as_bytes())?);
    // SAFETY: two NUL-terminated paths.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) } == 0 {
        return Ok(());
    }
    let err = std::io::Error::last_os_error();
    // A volume that cannot rename exclusively: look, then rename.
    if matches!(err.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) {
        if std::fs::symlink_metadata(to).is_ok() {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        return std::fs::rename(from, to);
    }
    Err(err)
}

/// Work done through AppKit, on a thread of its own: it can wait on a
/// slow or gone volume.
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    /// Move the entry at `rel` under `root` to the Trash.
    Trash { root: PathBuf, rel: PathBuf },
    /// Open with the app the system picks.
    Open(PathBuf),
    /// Select in a Finder window.
    Reveal(PathBuf),
}

impl Job {
    /// Do it; the reason when it failed.
    pub fn run(&self) -> Result<(), String> {
        objc2::rc::autoreleasepool(|_| match self {
            Job::Trash { root, rel } => {
                not_the_root(root, rel)?;
                appkit::trash(&root.join(rel))
            }
            Job::Open(path) => appkit::open(path),
            Job::Reveal(path) => appkit::reveal(path),
        })
    }

    /// What the note says when it failed.
    pub fn failed(&self, why: &str) -> String {
        let name = |p: &Path| p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
        match self {
            Job::Trash { rel, .. } => format!("Could not move “{}” to the Trash: {why}", name(rel)),
            Job::Open(p) => format!("Could not open “{}”: {why}", name(p)),
            Job::Reveal(p) => format!("Could not show “{}” in the Finder: {why}", name(p)),
        }
    }
}

/// NSFileManager and NSWorkspace, by message.
pub(crate) mod appkit {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send, msg_send_id};

    /// A `file:` NSURL for `path` as it is: a symlink stays the link.
    fn url(path: &Path) -> Result<Retained<AnyObject>, String> {
        let bytes = CString::new(path.as_os_str().as_bytes()).map_err(|_| "The path has a NUL character".to_string())?;
        let dir = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
        // SAFETY: a NUL-terminated path; NSURL copies it.
        let url: Option<Retained<AnyObject>> = unsafe {
            msg_send_id![
                class!(NSURL),
                fileURLWithFileSystemRepresentation: bytes.as_ptr(),
                isDirectory: Bool::new(dir),
                relativeToURL: std::ptr::null::<AnyObject>()
            ]
        };
        url.ok_or_else(|| "The path cannot be named to the system".to_string())
    }

    fn text(object: *mut AnyObject) -> Option<String> {
        if object.is_null() {
            return None;
        }
        // SAFETY: an NSError; its localized description is an NSString.
        unsafe {
            let desc: *mut AnyObject = msg_send![object, localizedDescription];
            if desc.is_null() {
                return None;
            }
            let c: *const std::ffi::c_char = msg_send![desc, UTF8String];
            (!c.is_null()).then(|| std::ffi::CStr::from_ptr(c).to_string_lossy().into_owned())
        }
    }

    pub fn trash(path: &Path) -> Result<(), String> {
        let url = url(path)?;
        let mut error: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: NSFileManager's documented method; it may be used from
        // any thread. The error comes back autoreleased, in the pool the
        // caller set up.
        let ok: Bool = unsafe {
            let manager: Retained<AnyObject> = msg_send_id![class!(NSFileManager), new];
            msg_send![
                &manager,
                trashItemAtURL: &*url,
                resultingItemURL: std::ptr::null_mut::<*mut AnyObject>(),
                error: &mut error
            ]
        };
        if ok.as_bool() { Ok(()) } else { Err(text(error).unwrap_or_else(|| "The system did not say why".into())) }
    }

    fn workspace() -> Retained<AnyObject> {
        // SAFETY: NSWorkspace is safe to use from any thread.
        unsafe { msg_send_id![class!(NSWorkspace), sharedWorkspace] }
    }

    pub fn open(path: &Path) -> Result<(), String> {
        let url = url(path)?;
        // SAFETY: NSWorkspace's documented method.
        let ok: Bool = unsafe { msg_send![&workspace(), openURL: &*url] };
        if ok.as_bool() { Ok(()) } else { Err("No app opens it".into()) }
    }

    pub fn reveal(path: &Path) -> Result<(), String> {
        if std::fs::symlink_metadata(path).is_err() {
            return Err("It is not there any more".into());
        }
        let url = url(path)?;
        // SAFETY: NSArray of one NSURL, and NSWorkspace's documented method.
        unsafe {
            let urls: Retained<AnyObject> = msg_send_id![class!(NSArray), arrayWithObject: &*url];
            let _: () = msg_send![&workspace(), activateFileViewerSelectingURLs: &*urls];
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Rect;

    fn labels(kind: Kind) -> Vec<&'static str> {
        entries(kind).iter().map(|e| e.map_or("—", Item::label)).collect()
    }

    #[test]
    fn items_for_a_file_a_folder_and_the_root() {
        assert_eq!(
            labels(Kind::File),
            ["—", "Open", "Open with Default App", "—", "Reveal in Finder", "—", "Copy Path", "Copy Relative Path", "Copy Name", "—", "Rename…", "—", "Move to Trash"]
        );
        assert_eq!(
            labels(Kind::Folder),
            ["—", "New Terminal Tab Here", "—", "New File…", "New Folder…", "—", "Reveal in Finder", "—", "Copy Path", "Copy Relative Path", "Copy Name", "—", "Rename…", "—", "Move to Trash"]
        );
        assert_eq!(
            labels(Kind::Root),
            ["—", "New Terminal Tab Here", "—", "New File…", "New Folder…", "—", "Reveal in Finder", "—", "Copy Path", "Copy Relative Path", "Copy Name"]
        );
        // Move to Trash is last, apart; only two items are coloured.
        for kind in [Kind::File, Kind::Folder] {
            let e = entries(kind);
            assert_eq!(e[e.len() - 1], Some(Item::Trash));
            assert_eq!(e[e.len() - 2], None);
        }
        assert_eq!(Item::Trash.tone(), Tone::Danger);
        assert_eq!(Item::NewTerminal.tone(), Tone::Mint);
        assert_eq!(Item::Open.shortcut(), Some("↵"));
        assert_eq!(Item::CopyName.shortcut(), None);
        assert_eq!(Kind::Root.word(), "folder");
    }

    #[test]
    fn the_highlight_skips_separators_and_goes_round() {
        let e = entries(Kind::File);
        let mut at = first(&e);
        assert_eq!(e[at], Some(Item::Open));
        let mut seen = Vec::new();
        for _ in 0..8 {
            at = step(&e, at, 1);
            seen.push(e[at].unwrap());
        }
        use Item::*;
        assert_eq!(seen, [OpenWith, Reveal, CopyPath, CopyRelative, CopyName, Rename, Trash, Open]);
        assert_eq!(e[step(&e, first(&e), -1)], Some(Trash));
        assert_eq!(step(&[None, None], 1, 1), 1, "nothing to step to");
        // From a row that is no item, to the next one that way.
        assert_eq!((e[step(&e, 0, 1)], e[step(&e, 0, -1)]), (Some(Open), Some(Trash)));
    }

    #[test]
    fn shortcuts_need_their_exact_modifiers() {
        let m = |cmd, shift, alt| Mods { cmd, shift, alt, ctrl: false };
        assert_eq!(shortcut(Press::F2, Mods::default()), Some(Item::Rename));
        assert_eq!(shortcut(Press::Enter, Mods::default()), Some(Item::Open));
        assert_eq!(shortcut(Press::Backspace, m(true, false, false)), Some(Item::Trash));
        assert_eq!(shortcut(Press::Backspace, m(false, false, false)), None);
        assert_eq!(shortcut(Press::Backspace, m(true, false, true)), None);
        assert_eq!(shortcut(Press::Char("t"), m(true, false, false)), Some(Item::NewTerminal));
        assert_eq!(shortcut(Press::Char("n"), m(true, false, false)), Some(Item::NewFile));
        assert_eq!(shortcut(Press::Char("N"), m(true, true, false)), Some(Item::NewFolder));
        assert_eq!(shortcut(Press::Char("r"), m(true, false, true)), Some(Item::Reveal));
        assert_eq!(shortcut(Press::Char("r"), m(true, false, false)), None, "⌘R reloads a preview");
        assert_eq!(shortcut(Press::Char("c"), m(true, false, true)), Some(Item::CopyPath));
        assert_eq!(shortcut(Press::Char("c"), m(true, true, true)), Some(Item::CopyRelative));
        assert_eq!(shortcut(Press::Char("c"), m(true, false, false)), None, "⌘C copies");
        assert_eq!(shortcut(Press::Char("t"), Mods { cmd: true, ctrl: true, ..Mods::default() }), None);
        assert!(without_menu(Item::NewTerminal, true));
        assert!(!without_menu(Item::NewTerminal, false), "⌘T on a file is a new tab");
        assert!(without_menu(Item::NewFile, false) && without_menu(Item::Rename, false) && without_menu(Item::Trash, true));
        assert!(!without_menu(Item::Open, false), "Return opens the row already");
    }

    #[test]
    fn targets_name_paths_and_folders() {
        let t = |rel: &str, kind| Target { root: PathBuf::from("/p/nyx"), rel: PathBuf::from(rel), kind, lossy: false };
        assert_eq!(t("src/main.rs", Kind::File).path(), PathBuf::from("/p/nyx/src/main.rs"));
        assert_eq!(t("", Kind::Root).path(), PathBuf::from("/p/nyx"));
        assert_eq!(t("tests", Kind::Folder).name(), "tests/");
        assert_eq!(t("", Kind::Root).name(), "nyx/");
        assert_eq!(t("", Kind::Root).bare_name(), "nyx");
        assert_eq!(t("a/b.rs", Kind::File).name(), "b.rs");
        assert_eq!(t("a/b.rs", Kind::File).folder(), PathBuf::from("a"));
        assert_eq!(t("b.rs", Kind::File).folder(), PathBuf::new());
        assert_eq!(t("a/c", Kind::Folder).folder(), PathBuf::from("a/c"));
        assert_eq!(relative(Path::new("")), ".");
        assert_eq!(relative(Path::new("src/ui/menu.rs")), "src/ui/menu.rs");
    }

    #[test]
    fn rename_selects_the_name_without_its_extension() {
        assert_eq!(stem_end("event_loop.rs", false), "event_loop".len());
        assert_eq!(stem_end("archive.tar.gz", false), "archive.tar".len());
        assert_eq!(stem_end(".gitignore", false), ".gitignore".len());
        assert_eq!(stem_end("Makefile", false), "Makefile".len());
        assert_eq!(stem_end("my.folder", true), "my.folder".len());
        let f = Field::rename("/p".into(), "src/main.rs".into(), false);
        let v = f.view();
        assert_eq!((v.text.as_str(), v.caret, v.selection), ("main.rs", 4, Some((0, 4))));
    }

    #[test]
    fn the_field_edits_like_a_text_field() {
        let mut f = Field::rename("/p".into(), "main.rs".into(), false);
        f.insert("lib");
        assert_eq!((f.text.as_str(), f.cursor), ("lib.rs", 3));
        f.select_all();
        f.insert("a b-c.txt");
        f.delete_word();
        assert_eq!(f.text, "a b-c.");
        f.delete_word();
        assert_eq!(f.text, "a b-");
        f.left();
        f.left();
        f.backspace();
        assert_eq!((f.text.as_str(), f.cursor), ("ab-", 1));
        f.delete();
        assert_eq!(f.text, "a-");
        f.end();
        f.insert("\n\tz");
        assert_eq!(f.text, "a-z");
        f.home();
        f.right();
        f.delete_to_start();
        assert_eq!((f.text.as_str(), f.cursor), ("-z", 0));
        // A selection collapses to its ends with ← and →.
        f.select_all();
        f.left();
        assert_eq!((f.cursor, f.anchor), (0, 0));
        f.select_all();
        f.right();
        assert_eq!(f.cursor, 2);
        // At most 255 bytes, cut at a character.
        f.select_all();
        f.insert(&"é".repeat(200));
        assert_eq!(f.text.len(), 254);
        f.error = Some("no".into());
        f.backspace();
        assert_eq!(f.error, None, "editing drops the reason");
        // The composition sits at the caret, the selection after it moves.
        let mut f = Field::new_entry("/p".into(), "".into(), true);
        f.insert("ab");
        f.home();
        f.preedit = "に".into();
        let v = f.view();
        assert_eq!((v.text.as_str(), v.caret, v.preedit), ("にab", 3, Some((0, 3))));
        assert!(v.dir);
    }

    #[test]
    fn names_that_are_refused() {
        assert!(check_name("").is_err());
        assert!(check_name("  ").is_err());
        assert!(check_name("a/b").is_err());
        assert!(check_name("a\0b").is_err());
        assert!(check_name(".").is_err());
        assert!(check_name("..").is_err());
        assert!(check_name(&"x".repeat(256)).is_err());
        assert!(check_name("...").is_ok());
        assert!(check_name(".env").is_ok());
        assert!(check_name("a:b").is_ok());
    }

    #[test]
    fn the_menu_stays_in_the_window() {
        let e = entries(Kind::Folder);
        let (w, h) = size(&e);
        assert_eq!(w, 280.0);
        assert_eq!(h, 2.0 * 7.0 + 28.0 + 9.0 * 30.0 + 6.0 * 9.0);
        let b = Rect::new(0.0, 0.0, 1200.0, 800.0);
        // Room: at the pointer.
        assert_eq!(place((100.0, 50.0), (w, h), b, 4.0), (100.0, 50.0));
        // Near the right edge: to the pointer's left; near the bottom: above.
        assert_eq!(place((1100.0, 700.0), (w, h), b, 4.0), (1100.0 - w, 700.0 - h));
        // Neither side fits: moved in.
        let narrow = Rect::new(0.0, 0.0, 400.0, 400.0);
        let (x, y) = place((200.0, 200.0), (w, h), narrow, 4.0);
        assert_eq!((x, y), (400.0 - 4.0 - w, 400.0 - 4.0 - h));
        // Taller than the window: from its top.
        assert_eq!(place((10.0, 100.0), (w, 900.0), b, 4.0).1, 4.0);
        for (px, py) in [(0.0, 0.0), (1200.0, 0.0), (0.0, 800.0), (1200.0, 800.0), (600.0, 400.0)] {
            let (x, y) = place((px, py), (w, h), b, 4.0);
            assert!(x >= 4.0 && x + w <= 1196.0 && y >= 4.0 && y + h <= 796.0, "at ({px}, {py})");
        }
    }

    #[test]
    fn a_name_not_in_utf8_is_only_copied() {
        let t = Target { root: "/p".into(), rel: "a\u{FFFD}".into(), kind: Kind::Folder, lossy: true };
        let m = Menu::new(t, (0.0, 0.0));
        let items: Vec<Item> = m.entries.iter().flatten().copied().collect();
        assert_eq!(items, [Item::CopyPath, Item::CopyRelative, Item::CopyName]);
        assert_eq!(m.highlight, 1);
        assert!(on_disk(Item::Trash) && on_disk(Item::Rename) && on_disk(Item::Open) && on_disk(Item::OpenWith));
        assert!(!on_disk(Item::CopyName));
    }

    #[test]
    fn a_menu_in_a_short_window_scrolls() {
        let target = |kind| Target { root: "/p".into(), rel: "a".into(), kind, lossy: false };
        for kind in [Kind::File, Kind::Folder, Kind::Root] {
            // The smallest window: 240 points tall.
            let height = 240.0;
            let mut m = Menu::new(target(kind), (0.0, 0.0));
            let room = body(&m.entries, height).expect("too short for all");
            let all = m.entries.clone();
            let used = |top: usize, end: usize| all[top..end].iter().map(Row::height).sum::<f32>();
            assert!(2.0 * (BORDER + PAD) + HEADER_H + 2.0 * CUE_H + room <= height - 2.0 * MARGIN + 0.01);
            let items = m.entries.iter().flatten().count();
            let mut seen = std::collections::HashSet::new();
            // Down past the end and round, then up.
            for delta in std::iter::repeat_n(1, items + 2).chain(std::iter::repeat_n(-1, items + 2)) {
                m.step(delta, height);
                let end = shown_end(&m.entries, m.top, room);
                assert!((m.top..end).contains(&m.highlight), "{kind:?}: {} not in {}..{end}", m.highlight, m.top);
                assert!(used(m.top, end) <= room + 0.01);
                seen.insert(m.highlight);
            }
            assert_eq!(seen.len(), items, "{kind:?}: every item reached");
            // The wheel scrolls, and the highlight stays on an item shown.
            m.step(-(items as isize), height);
            m.scroll(100, height);
            assert_eq!(m.top, last_top(&m.entries, room));
            let end = shown_end(&m.entries, m.top, room);
            assert_eq!(end, m.entries.len());
            assert!((m.top..end).contains(&m.highlight) && m.entries[m.highlight].is_some());
            m.scroll(-100, height);
            assert_eq!(m.top, 0);
            assert!(m.highlight < shown_end(&m.entries, 0, room));
        }
        // Tall enough: nothing scrolls.
        let mut m = Menu::new(target(Kind::Folder), (0.0, 0.0));
        assert_eq!(body(&m.entries, 800.0), None);
        m.step(-1, 800.0);
        m.scroll(3, 800.0);
        assert_eq!(m.top, 0);
    }

    #[test]
    fn the_root_is_not_reached_through_a_symlink() {
        let t = Temp::new("root");
        let root = t.0.join("proj");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "").unwrap();
        std::os::unix::fs::symlink("..", root.join("up")).unwrap();
        std::os::unix::fs::symlink("../..", root.join("src/up2")).unwrap();
        std::os::unix::fs::symlink("src", root.join("link")).unwrap();
        // `up/proj` and `src/up2/proj` are the root.
        assert!(not_the_root(&root, Path::new("up/proj")).is_err());
        assert!(not_the_root(&root, Path::new("src/up2/proj")).is_err());
        assert!(not_the_root(&root, Path::new("")).is_err());
        // The links themselves are only links, and what is under a link to
        // a folder inside the root is fine.
        assert!(not_the_root(&root, Path::new("up")).is_ok(), "the link itself");
        assert!(not_the_root(&root, Path::new("link")).is_ok());
        assert!(not_the_root(&root, Path::new("src/a.rs")).is_ok());
        assert!(not_the_root(&root, Path::new("link/a.rs")).is_ok());
        // A folder above the root, by a link one level up.
        let above = t.0.file_name().unwrap().to_string_lossy().into_owned();
        assert!(not_the_root(&root, &Path::new("up/proj/up/..").join(&above)).is_err());
        let trash = Job::Trash { root: root.clone(), rel: "up/proj".into() };
        assert!(trash.run().is_err());
        // Refused when chosen, before the question or the field.
        let target = |rel: &str| Target { root: root.clone(), rel: rel.into(), kind: Kind::Folder, lossy: false };
        for item in [Item::Trash, Item::Rename] {
            assert!(refusal(&target("up/proj"), item).is_some_and(|w| w.contains("root")), "{item:?}");
            assert_eq!(refusal(&target("src"), item), None, "{item:?}");
        }
        for item in [Item::NewFile, Item::NewFolder, Item::CopyPath, Item::Reveal] {
            assert_eq!(refusal(&target("up/proj"), item), None, "{item:?}");
        }
        assert!(root.join("src/a.rs").exists());
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("nyx-menu-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn files_and_folders_are_made_never_over_others() {
        let t = Temp::new("create");
        let d = &t.0;
        create_file(d, "a.txt").unwrap();
        assert!(d.join("a.txt").is_file());
        std::fs::write(d.join("a.txt"), "kept").unwrap();
        assert!(create_file(d, "a.txt").unwrap_err().contains("already exists"));
        assert!(create_dir(d, "a.txt").is_err());
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "kept");
        create_dir(d, "sub").unwrap();
        assert!(d.join("sub").is_dir());
        assert!(create_file(d, "sub").is_err());
        assert!(create_file(d, "x/y").is_err());
        assert!(create_file(d, "..").is_err());
        // A dangling symlink is something there too.
        std::os::unix::fs::symlink(d.join("nowhere"), d.join("link")).unwrap();
        assert!(create_file(d, "link").is_err());
        assert!(!d.join("nowhere").exists(), "nothing made through the link");
        assert!(create_file(&d.join("gone"), "z").is_err());
    }

    #[test]
    fn renames_refuse_to_overwrite() {
        let t = Temp::new("rename");
        let d = &t.0;
        std::fs::write(d.join("a.rs"), "a").unwrap();
        std::fs::write(d.join("b.rs"), "b").unwrap();
        assert!(rename(d, "a.rs", "b.rs").unwrap_err().contains("already exists"));
        assert_eq!(std::fs::read_to_string(d.join("b.rs")).unwrap(), "b");
        rename(d, "a.rs", "c.rs").unwrap();
        assert!(!d.join("a.rs").exists() && d.join("c.rs").exists());
        rename(d, "c.rs", "c.rs").unwrap();
        assert!(rename(d, "c.rs", "").is_err());
        assert!(rename(d, "missing", "m").is_err());
        // A symlink is renamed itself, not what it points to.
        std::os::unix::fs::symlink(d.join("b.rs"), d.join("l")).unwrap();
        rename(d, "l", "l2").unwrap();
        assert!(std::fs::symlink_metadata(d.join("l2")).unwrap().file_type().is_symlink());
        assert!(d.join("b.rs").exists());
        // A folder, with what is inside.
        std::fs::create_dir(d.join("f")).unwrap();
        std::fs::write(d.join("f/x"), "").unwrap();
        rename(d, "f", "g").unwrap();
        assert!(d.join("g/x").exists());
    }

    #[test]
    fn a_rename_may_change_only_the_case() {
        let t = Temp::new("case");
        let d = &t.0;
        std::fs::write(d.join("readme.md"), "r").unwrap();
        // On a volume that ignores case the new name is the same file; on
        // one that does not, it is free. Either way the rename goes ahead.
        rename(d, "readme.md", "README.md").unwrap();
        let names: Vec<String> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["README.md"]);
    }

    #[test]
    fn a_rename_onto_a_hard_link_is_refused() {
        let t = Temp::new("hardlink");
        let d = &t.0;
        std::fs::write(d.join("a"), "a").unwrap();
        std::fs::hard_link(d.join("a"), d.join("B")).unwrap();
        // Same inode, but two entries: not a change of case.
        assert!(rename(d, "a", "B").unwrap_err().contains("already exists"));
        assert!(d.join("a").exists() && d.join("B").exists());
        assert!(free(d, "B", Some("a")).is_err());
    }

    #[test]
    fn os_errors_read_plainly() {
        let e = std::io::Error::from_raw_os_error(libc::EACCES);
        assert_eq!(reason(&e), "Permission denied");
        assert_eq!(Job::Open("/a/b.txt".into()).failed("No app opens it"), "Could not open “b.txt”: No app opens it");
        let trash = Job::Trash { root: "/a".into(), rel: PathBuf::new() };
        assert!(trash.run().is_err(), "never the root");
    }
}
