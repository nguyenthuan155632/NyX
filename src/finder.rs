//! The file finder (⌘P): the files under a directory, listed on background
//! threads, and a fuzzy match of the query against their paths. In text
//! mode (⌘⇧F) it searches the files' contents instead (see `search`).
//!
//! Listing honours .gitignore, .ignore and the global git excludes (the
//! `ignore` crate, ripgrep's walker), skips `.git` and does not follow
//! symlinks. Only regular files are listed, and symlinks to them. Matching is a subsequence match scored the way fzf does:
//! bonuses at the start of a path segment, after `_ - .`, at camelCase
//! humps and for runs of consecutive characters, a small one for each
//! character in the file name, and penalties for gaps. Case is ignored,
//! so `DatacheckScript` finds `datacheck_script.rb`; an uppercase letter
//! of the query that meets the same letter counts a little more.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use crate::search;

mod listing;
mod matching;

pub use listing::*;
pub use matching::*;

/// First visible row so that `selected` is inside a window of `rows` rows.
pub fn scroll_to(selected: usize, scroll: usize, rows: usize) -> usize {
    if selected < scroll {
        selected
    } else if selected >= scroll + rows {
        selected + 1 - rows
    } else {
        scroll
    }
}

/// What the finder looks for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    /// Files by name (⌘P).
    #[default]
    Files,
    /// Text in the files (⌘⇧F).
    Text,
}

/// Bonus of a recently opened file over the plain score, by how recent it
/// is: enough to win ties and near ties, not to beat a clearly better match.
fn recent_bonus(rank: usize) -> i32 {
    (8 - rank as i32 / 4).max(2)
}

/// `files` without repeats, first place kept, as many as `ranks` can
/// count.
fn unique(files: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    files.iter().filter(|f| seen.insert(f.as_str())).take(u8::MAX as usize - 1).cloned().collect()
}

/// The search in files of the finder.
#[derive(Default)]
struct Text {
    search: Option<search::Search>,
    /// What `lines` are for.
    searched: Option<(String, search::Options)>,
    lines: Vec<search::Line>,
    /// Files with matches, matches capped, a bad pattern.
    files: usize,
    capped: bool,
    error: Option<String>,
    /// The search waits for the listing to end, to search what it lists.
    waiting: bool,
}

/// The finder open in a window.
pub struct Finder {
    pub root: PathBuf,
    pub query: String,
    /// IME composition, matched as if typed after the query.
    pub preedit: String,
    pub mode: Mode,
    /// The toggles of text mode.
    pub options: search::Options,
    index: Arc<Index>,
    /// Lists the files: into `index`, or into `fresh` when `index` came
    /// from a cache and the scan brings it up to date.
    scan: Option<Scan>,
    fresh: Option<Index>,
    capped: bool,
    /// Every match of `matched_for` among the first `matched_upto` paths.
    matches: Vec<Hit>,
    matched_for: Option<String>,
    matched_upto: usize,
    /// The best matches, in order.
    pub top: Vec<Hit>,
    pub selected: usize,
    /// The selection was moved by hand: it stays on its file while the
    /// list grows, instead of on the best match.
    moved: bool,
    pub scroll: usize,
    /// Trackpad scrolling not yet worth a whole row, in pixels.
    pub scroll_px: f64,
    /// Changes whenever what the list shows changes, apart from the
    /// selection and the scroll position.
    pub rev: u64,
    /// Files opened from here before, by how recently (0 the last one).
    recent: HashMap<String, usize>,
    /// For each path of the listing, 1 + its rank among the recent files,
    /// 0 for others; empty without recent files.
    ranks: Vec<u8>,
    grep: Text,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Finder {
    /// Opens on `root`, showing `cached` (a listing of it from before, and
    /// whether it stopped at `MAX_FILES`) at once while a new scan brings
    /// it up to date.
    #[cfg(test)]
    pub fn new(root: PathBuf, cached: Option<(Arc<Index>, bool)>, wake: impl Fn() + Send + Sync + 'static) -> Finder {
        Finder::with_recent(root, cached, &[], wake)
    }

    /// The same, with the files opened from here before (see
    /// `set_recent`). Without a cached listing, those the scan will list
    /// lead at once, before it has found them: the scan checks them first.
    pub fn with_recent(root: PathBuf, cached: Option<(Arc<Index>, bool)>, recent: &[String], wake: impl Fn() + Send + Sync + 'static) -> Finder {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let seeds = if cached.is_none() { unique(recent) } else { Vec::new() };
        let scan = Scan::start(root.clone(), seeds, {
            let wake = wake.clone();
            move || wake()
        });
        let fresh = cached.is_some().then(Index::default);
        let (index, capped) = cached.unwrap_or_default();
        let mut f = Finder {
            root,
            query: String::new(),
            preedit: String::new(),
            mode: Mode::Files,
            options: search::Options::default(),
            index,
            scan: Some(scan),
            fresh,
            capped,
            matches: Vec::new(),
            matched_for: None,
            matched_upto: 0,
            top: Vec::new(),
            selected: 0,
            moved: false,
            scroll: 0,
            scroll_px: 0.0,
            rev: 0,
            recent: HashMap::new(),
            ranks: Vec::new(),
            grep: Text::default(),
            wake,
        };
        f.set_recent(recent);
        f
    }

    /// Files opened from here before, most recent first: they lead the
    /// list while the query is empty and rank a little higher otherwise.
    /// A file listed twice keeps its first place.
    pub fn set_recent(&mut self, files: &[String]) {
        self.recent = unique(files).into_iter().enumerate().map(|(i, f)| (f, i)).collect();
        self.ranks.clear();
        self.matched_for = None;
        self.refilter();
    }

    pub fn is_recent(&self, path: &str) -> bool {
        self.recent.contains_key(path)
    }

    /// Recent files the finished listing does not have: gone, or ignored
    /// now. None while listing or when the listing stopped at its limit.
    pub fn gone_recent(&self) -> Vec<String> {
        if self.scan.is_some() || self.capped || self.recent.is_empty() {
            return Vec::new();
        }
        let mut left: HashMap<&str, ()> = self.recent.keys().map(|k| (k.as_str(), ())).collect();
        for i in 0..self.index.len() {
            if left.remove(self.index.path(i)).is_some() && left.is_empty() {
                break;
            }
        }
        left.into_keys().map(str::to_string).collect()
    }

    /// Brings `ranks` up to the listing: each path is looked up once.
    fn rank(&mut self) {
        if self.recent.is_empty() {
            return;
        }
        for i in self.ranks.len()..self.index.len() {
            let rank = self.recent.get(self.index.path(i)).map_or(0, |&r| r as u8 + 1);
            self.ranks.push(rank);
        }
    }

    /// Adds the recent files' bonus to `hits`. With an empty query they
    /// come first, most recent first.
    fn boost(&self, hits: &mut [Hit], empty: bool) {
        if self.recent.is_empty() {
            return;
        }
        for h in hits {
            if let Some(&r) = self.ranks.get(h.index as usize)
                && r > 0
            {
                let rank = r as usize - 1;
                h.score += if empty { 1_000_000 - rank as i32 } else { recent_bonus(rank) };
            }
        }
    }

    /// Selects the row of `path` again after the list changed under it,
    /// else the row at `selected` or the last; the selection keeps its
    /// place in view.
    fn reselect(&mut self, path: Option<String>, selected: usize, scroll: usize) {
        let n = self.len();
        let row = path.and_then(|p| (0..n).find(|&r| self.path(r) == Some(p.as_str())));
        self.selected = row.unwrap_or(selected.min(n.saturating_sub(1)));
        let at = selected.saturating_sub(scroll);
        self.scroll = self.selected.saturating_sub(at).min(self.selected);
    }

    /// Switch between files and text, keeping the query.
    pub fn set_mode(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.selected = 0;
        self.moved = false;
        self.scroll = 0;
        self.scroll_px = 0.0;
        self.matched_for = None;
        self.refilter();
        self.rev += 1;
    }

    /// Flip a toggle of text mode with `f`, and search again.
    pub fn toggle(&mut self, f: impl FnOnce(&mut search::Options)) {
        f(&mut self.options);
        self.refilter();
        self.rev += 1;
    }

    /// Rows in the list.
    pub fn len(&self) -> usize {
        match self.mode {
            Mode::Files => self.top.len(),
            Mode::Text => self.grep.lines.len(),
        }
    }

    /// The matching lines of text mode.
    pub fn lines(&self) -> &[search::Line] {
        &self.grep.lines
    }

    /// Text mode is searching, or waiting for the listing to search it.
    pub fn searching(&self) -> bool {
        self.grep.search.is_some() || self.grep.waiting
    }

    /// Files with matches in text mode; its matches stopped at the limit.
    pub fn text_files(&self) -> usize {
        self.grep.files
    }

    pub fn text_capped(&self) -> bool {
        self.grep.capped
    }

    /// Why text mode's query is not a pattern.
    pub fn text_error(&self) -> Option<&str> {
        self.grep.error.as_deref()
    }

    /// Search again when the text or the toggles changed. A short query
    /// shows nothing.
    fn research(&mut self) {
        let text = self.text();
        let key = (text.clone(), self.options);
        if self.grep.searched.as_ref() == Some(&key) {
            return;
        }
        // Dropping the running search stops it.
        self.grep = Text { searched: Some(key), ..Text::default() };
        self.selected = 0;
        self.moved = false;
        self.scroll = 0;
        self.rev += 1;
        if text.chars().count() < search::MIN_QUERY {
            return;
        }
        // The files listed: those of the first scan once it ends (a walk
        // of their own would be a second one), of the cache meanwhile.
        if self.scan.is_some() && self.fresh.is_none() {
            if let Err(e) = search::matcher(&text, self.options) {
                self.grep.error = Some(e);
            } else {
                self.grep.waiting = true;
            }
            return;
        }
        match search::Search::start(self.root.clone(), &text, self.options, self.index.clone(), self.wake.clone()) {
            Ok(s) => self.grep.search = Some(s),
            Err(e) => self.grep.error = Some(e),
        }
    }

    /// Takes the lines the search found since the last call.
    fn poll_text(&mut self) {
        let Some(s) = self.grep.search.as_ref() else {
            return;
        };
        let done = s.done();
        if s.take(&mut self.grep.lines) || done {
            self.grep.files = s.files();
            self.grep.capped = s.capped();
            self.rev += 1;
        }
        if done {
            self.grep.search = None;
        }
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    /// Paths listed so far.
    pub fn total(&self) -> usize {
        self.index.len()
    }

    /// Paths that match.
    pub fn matched(&self) -> usize {
        self.matches.len()
    }

    pub fn scanning(&self) -> bool {
        self.scan.is_some()
    }

    pub fn capped(&self) -> bool {
        self.capped
    }

    /// The text matched: the query and the composition.
    pub fn text(&self) -> String {
        format!("{}{}", self.query, self.preedit)
    }

    /// Takes what the scan found since the last call. Returns the listing
    /// when the scan has just finished, for the next open to start from,
    /// with whether it stopped at `MAX_FILES`.
    pub fn poll(&mut self) -> Option<(Arc<Index>, bool)> {
        self.poll_text();
        let scan = self.scan.as_ref()?;
        let done = scan.done();
        let grew = match self.fresh.as_mut() {
            Some(fresh) => {
                scan.take(fresh);
                false
            }
            None => scan.take(Arc::make_mut(&mut self.index)),
        };
        let capped = scan.capped();
        // Recent files put first that the whole listing does not have are
        // gone or ignored now: they go. A listing that stopped at its
        // limit keeps them: they were checked as the walk lists files.
        let unlisted = if done && !capped { scan.unwalked() } else { HashSet::new() };
        if grew {
            self.refilter();
        }
        if !done {
            return None;
        }
        self.capped = capped;
        self.scan = None;
        let fresh = match self.fresh.take() {
            Some(fresh) => Some(fresh),
            None if !unlisted.is_empty() && !capped => {
                let mut kept = Index::default();
                (0..self.index.len()).map(|i| self.index.path(i)).filter(|p| !unlisted.contains(*p)).for_each(|p| kept.push(p));
                Some(kept)
            }
            None => None,
        };
        if let Some(fresh) = fresh {
            let (path, selected, scroll, moved) = (self.path(self.selected).map(str::to_string), self.selected, self.scroll, self.moved);
            self.index = Arc::new(fresh);
            self.ranks.clear();
            self.matched_for = None;
            self.refilter();
            if self.mode == Mode::Files && moved {
                self.reselect(path, selected, scroll);
                self.moved = true;
            }
        }
        if self.grep.waiting {
            self.grep.searched = None;
            self.refilter();
        }
        self.rev += 1;
        Some((self.index.clone(), self.capped))
    }

    /// Matches the text again where it or the listing changed, or, in
    /// text mode, searches again when the text changed.
    pub fn refilter(&mut self) {
        if self.mode == Mode::Text {
            self.research();
            return;
        }
        let text = self.text();
        let query = Query::new(&text);
        let len = self.index.len();
        let same = self.matched_for.as_deref().map(Query::new) == Some(query.clone());
        if same && self.matched_upto == len {
            // Spaces match nothing but show in the field.
            if self.matched_for.as_deref() != Some(text.as_str()) {
                self.matched_for = Some(text);
                self.rev += 1;
            }
            return;
        }
        self.rank();
        let empty = query.is_empty();
        let mut added = match_range(&query, &self.index, self.matched_upto.min(len)..len);
        self.boost(&mut added, empty);
        if same {
            // Only new paths: merge their best with the best so far. A
            // selection moved by hand stays on its file, else it stays on
            // the best match.
            let (path, selected, scroll) = (self.path(self.selected).map(str::to_string), self.selected, self.scroll);
            self.matches.extend_from_slice(&added);
            added.extend_from_slice(&self.top);
            self.top = best(&self.index, &mut added, LIMIT);
            if self.moved {
                self.reselect(path, selected, scroll);
            } else {
                self.selected = 0;
            }
        } else {
            let index = &*self.index;
            let narrower = self
                .matched_for
                .as_deref()
                .is_some_and(|old| !old.trim().is_empty() && text.starts_with(old));
            self.matches = if narrower {
                let mut kept = rematch(&query, index, &self.matches);
                self.boost(&mut kept, empty);
                kept.append(&mut added);
                kept
            } else {
                let mut all = match_range(&query, index, 0..len);
                self.boost(&mut all, empty);
                all
            };
            self.top = best(index, &mut self.matches, LIMIT);
            self.selected = 0;
            self.moved = false;
            self.scroll = 0;
        }
        self.matched_for = Some(text);
        self.matched_upto = len;
        self.rev += 1;
    }

    pub fn push(&mut self, text: &str) {
        self.query.extend(text.chars().filter(|c| !c.is_control()));
        self.refilter();
    }

    /// Removes the last character as seen: a whole grapheme cluster.
    pub fn pop(&mut self) {
        use unicode_segmentation::UnicodeSegmentation;
        let end = self.query.grapheme_indices(true).next_back().map_or(0, |(i, _)| i);
        self.query.truncate(end);
        self.refilter();
    }

    /// Move the selection; `rows` is how many rows the list shows.
    pub fn step(&mut self, delta: isize, rows: usize) {
        let n = self.len() as isize;
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
        self.moved = true;
        self.reveal(rows);
    }

    /// Scroll so the selection is in view, without empty rows at the end.
    pub fn reveal(&mut self, rows: usize) {
        let max = self.len().saturating_sub(rows);
        self.scroll = scroll_to(self.selected, self.scroll, rows).min(max);
    }

    /// Scroll the list by whole rows (positive: towards the end); the
    /// selection stays where it is.
    pub fn scroll_by(&mut self, rows_delta: i32, rows: usize) {
        let max = self.len().saturating_sub(rows) as i64;
        self.scroll = (self.scroll as i64 + rows_delta as i64).clamp(0, max) as usize;
    }

    /// Move the selection a page (`pages` of `rows` rows), stopping at the
    /// ends.
    pub fn page(&mut self, pages: isize, rows: usize) {
        let n = self.len();
        if n == 0 {
            return;
        }
        let to = self.selected as isize + pages * rows.max(1) as isize;
        self.selected = to.clamp(0, n as isize - 1) as usize;
        self.moved = true;
        self.reveal(rows);
    }

    /// Path of result `row`, relative to the root.
    pub fn path(&self, row: usize) -> Option<&str> {
        match self.mode {
            Mode::Files => self.top.get(row).map(|h| self.index.path(h.index as usize)),
            Mode::Text => self.grep.lines.get(row).map(|l| &*l.file),
        }
    }

    /// What result `row` opens: its path, and in text mode the line and
    /// column of the match.
    pub fn target(&self, row: usize) -> Option<(String, Option<(usize, usize)>)> {
        let path = self.path(row)?.to_string();
        let at = match self.mode {
            Mode::Files => None,
            Mode::Text => self.grep.lines.get(row).map(|l| (l.line, l.col)),
        };
        Some((path, at))
    }
}

#[cfg(test)]
mod tests;
