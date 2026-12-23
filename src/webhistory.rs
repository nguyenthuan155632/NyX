//! The pages visited in web panes, by the person and by agents, and what the address field
//! suggests from them and from the bookmarks (see `bookmarks`). Not the
//! history of shell commands: that is `history`.
//!
//! Stored in history.json in NyX's data folder. A missing or unreadable
//! file is an empty history. Times are seconds since the epoch and are
//! passed in, so everything here can be tested without a clock.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::bookmarks::{Bookmark, Bookmarks};
use crate::browsing;
use crate::history::civil;

/// Most pages kept, the ones visited longest ago dropped first.
pub const CAP: usize = 20_000;
/// Most characters of an address. A longer one is not kept at all: cut, it
/// would lead somewhere else.
const URL: usize = 2_048;
/// Most characters of a title. A longer one is cut.
const TITLE: usize = 300;
const DAY: i64 = 24 * 60 * 60;

/// One page, however often it was visited.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub url: String,
    #[serde(default)]
    pub title: String,
    /// When it was last visited.
    pub time: u64,
    #[serde(default)]
    pub visits: u32,
    /// Only agents were there, never the person.
    #[serde(default)]
    pub agent: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct History {
    /// By time, the oldest first, each address once.
    entries: Vec<Entry>,
    /// Changed since it was loaded or saved.
    #[serde(skip)]
    dirty: bool,
}

/// The pages of one day, the newest first.
#[derive(Debug, PartialEq)]
pub struct Day<'a> {
    /// "Today", "Yesterday", or the date: "12 Dec 2026".
    pub name: String,
    pub entries: Vec<&'a Entry>,
}

impl History {
    /// The history saved at `path`, empty when there is none to read.
    pub fn load(path: &Path) -> History {
        let read = std::fs::read(path).ok().and_then(|text| serde_json::from_slice(&text).ok());
        let mut history: History = read.unwrap_or_default();
        // The file may have been edited: what `visit` promises is made
        // true again.
        let entries = &mut history.entries;
        entries.sort_by_key(|e| std::cmp::Reverse(e.time));
        let mut seen = HashSet::new();
        entries.retain(|e| kept(&e.url) && seen.insert(e.url.clone()));
        entries.truncate(CAP);
        entries.reverse();
        for e in entries {
            e.title = title(&e.title);
            e.visits = e.visits.max(1);
        }
        history
    }

    /// Writes the history to `path`. It stays `dirty` when that fails.
    pub fn save(&mut self, path: &Path) -> std::io::Result<()> {
        write(path, serde_json::to_string(self)?)?;
        self.dirty = false;
        Ok(())
    }

    /// Whether there is something to save.
    pub fn dirty(&self) -> bool {
        self.dirty
    }

    /// The page at `url` was opened at `now`, by an agent's page if `agent`.
    /// Only http and https pages are kept. An empty title leaves the one
    /// known from before. A page the person visited stays the person's,
    /// though an agent's visit counts like any other.
    pub fn visit(&mut self, url: &str, name: &str, now: u64, agent: bool) {
        if !kept(url) {
            return;
        }
        let name = title(name);
        let entry = match self.position(url) {
            Some(i) => {
                let mut e = self.entries.remove(i);
                e.visits = e.visits.saturating_add(1);
                e.time = now;
                e.agent &= agent;
                if !name.is_empty() {
                    e.title = name;
                }
                e
            }
            None => Entry { url: url.to_string(), title: name, time: now, visits: 1, agent },
        };
        // At the end, unless the clock was set back since.
        let at = self.entries.partition_point(|e| e.time <= now);
        self.entries.insert(at, entry);
        if self.entries.len() > CAP {
            self.entries.remove(0);
        }
        self.dirty = true;
    }

    /// The title of a page already visited became known, or changed: no
    /// visit of its own. Whether that changed anything.
    pub fn retitle(&mut self, url: &str, name: &str) -> bool {
        let name = title(name);
        if let Some(i) = self.position(url)
            && !name.is_empty()
            && self.entries[i].title != name
        {
            self.entries[i].title = name;
            self.dirty = true;
            return true;
        }
        false
    }

    /// Whether the page at `url` was visited.
    pub fn has(&self, url: &str) -> bool {
        self.position(url).is_some()
    }

    /// Forgets the page at `url`; whether it was there.
    pub fn remove(&mut self, url: &str) -> bool {
        let Some(i) = self.position(url) else {
            return false;
        };
        self.entries.remove(i);
        self.dirty = true;
        true
    }

    pub fn clear(&mut self) {
        self.dirty |= !self.entries.is_empty();
        self.entries.clear();
    }

    /// All pages, the newest first.
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = &Entry> {
        self.entries.iter().rev()
    }

    /// The pages with every word of `text` in their address or title, case
    /// ignored, the newest first; all of them when `text` has no word.
    pub fn filter(&self, text: &str) -> Vec<&Entry> {
        match Query::new(text) {
            Some(mut query) => self.entries().filter(|e| query.look(&e.url, &e.title, "").is_some()).collect(),
            None => self.entries().collect(),
        }
    }

    /// Where the page at `url` is. From the newest: a page visited again
    /// is mostly one of the last.
    fn position(&self, url: &str) -> Option<usize> {
        self.entries.iter().rposition(|e| e.url == url)
    }
}

/// `entries`, the newest first, grouped by the day of their last visit.
/// `offset` is the local time's offset from UTC in seconds (see
/// `history::local_offset`), taken to be the same on every day.
pub fn by_day<'a>(entries: impl IntoIterator<Item = &'a Entry>, now: u64, offset: i64) -> Vec<Day<'a>> {
    let day = |time: u64| i64::try_from(time).unwrap_or(i64::MAX).saturating_add(offset).div_euclid(DAY);
    let today = day(now);
    let mut days: Vec<Day> = Vec::new();
    let mut last = None;
    for e in entries {
        let on = day(e.time);
        if last != Some(on) {
            last = Some(on);
            days.push(Day { name: day_name(on, today), entries: Vec::new() });
        }
        if let Some(d) = days.last_mut() {
            d.entries.push(e);
        }
    }
    days
}

/// What a list calls day `on` when it is `today`, both counted from
/// 1970-01-01.
pub fn day_name(on: i64, today: i64) -> String {
    match today - on {
        0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        _ => date(on),
    }
}

/// Day `days` since 1970-01-01 as "12 Dec 2026".
fn date(days: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (year, month, day) = civil(days);
    format!("{day} {} {year}", MONTHS[(month - 1) as usize])
}

// Suggestions ---------------------------------------------------------------

/// Where a suggestion is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Bookmark,
    History,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub url: String,
    pub title: String,
    pub from: Source,
}

/// How well a page fits, compared field by field, more is better: its
/// address starts with what is typed, its visits, its last visit (or when
/// it was bookmarked, if never visited), and that it is a bookmark.
type Rank = (bool, u32, u64, bool);

/// The up to `max` best pages for what is typed in the address field: those
/// with every typed word in their address or title. A page that is both
/// visited and bookmarked is one suggestion, a bookmark with its visits.
///
/// Runs on every key press over the whole history. Each entry is lowered
/// into one buffer used again and again, and only the best `max` are kept
/// while going through, so no entry costs an allocation and nothing is
/// sorted; the strings are copied for the pages returned only.
pub fn suggest(typed: &str, history: &History, bookmarks: &Bookmarks, max: usize) -> Vec<Suggestion> {
    let Some(mut query) = Query::new(typed) else {
        return Vec::new();
    };
    let mut best: Vec<(Rank, &str, &str)> = Vec::with_capacity(max.min(CAP));
    let mut offer = |rank: Rank, url, title| {
        let at = best.partition_point(|b| b.0 >= rank);
        if at < max {
            if best.len() == max {
                best.pop();
            }
            best.insert(at, (rank, url, title));
        }
    };
    // The bookmarks not met in the history yet.
    let mut marks: HashMap<&str, &Bookmark> = bookmarks.list().iter().map(|b| (b.url.as_str(), b)).collect();
    for e in history.entries() {
        let mark = marks.remove(e.url.as_str());
        let named = mark.map_or("", |b| b.title.as_str());
        if let Some(starts) = query.look(&e.url, &e.title, named) {
            let title = if named.is_empty() { e.title.as_str() } else { named };
            offer((starts, e.visits, e.time, mark.is_some()), &e.url, title);
        }
    }
    // In the order of the list, so that equals do not change places.
    for b in bookmarks.list().iter().filter(|b| marks.contains_key(b.url.as_str())) {
        if let Some(starts) = query.look(&b.url, &b.title, "") {
            offer((starts, 0, b.added, true), &b.url, &b.title);
        }
    }
    best.into_iter()
        .map(|(rank, url, title)| Suggestion {
            url: url.to_string(),
            title: title.to_string(),
            from: if rank.3 { Source::Bookmark } else { Source::History },
        })
        .collect()
}

/// What is typed, ready to be looked for in many pages.
pub struct Query {
    /// Lower case, without the scheme and `www.` in front.
    typed: String,
    words: Vec<String>,
    /// The page looked at, lower case.
    page: String,
}

impl Query {
    /// `None` when there is nothing to look for.
    pub fn new(typed: &str) -> Option<Query> {
        let mut lower = String::new();
        push_lower(&mut lower, typed.trim());
        let typed = bare(&lower).to_string();
        let words: Vec<String> = typed.split_whitespace().map(str::to_string).collect();
        (!words.is_empty()).then(|| Query { typed, words, page: String::new() })
    }

    /// `None` when a word is in neither the address nor a title; else
    /// whether the address starts with what is typed.
    pub fn look(&mut self, url: &str, title: &str, other: &str) -> Option<bool> {
        self.page.clear();
        push_lower(&mut self.page, url);
        let end = self.page.len();
        // No word holds a line break, so none is found across two parts.
        for part in [title, other] {
            self.page.push('\n');
            push_lower(&mut self.page, part);
        }
        let page = self.page.as_str();
        self.words.iter().all(|w| page.contains(w.as_str())).then(|| bare(&page[..end]).starts_with(&self.typed))
    }
}

/// Adds `text` to `to`, lower case.
fn push_lower(to: &mut String, text: &str) {
    if text.is_ascii() {
        // Nearly every address, and much faster.
        let at = to.len();
        to.push_str(text);
        to[at..].make_ascii_lowercase();
    } else {
        to.extend(text.chars().flat_map(char::to_lowercase));
    }
}

/// A lower-case address without its scheme and `www.`, which people leave
/// out when they type one.
fn bare(url: &str) -> &str {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
    rest.strip_prefix("www.").unwrap_or(rest)
}

// Shared with the bookmarks and the site settings ----------------------------

/// Whether a page's address may be kept: http or https, with a host, and
/// not too long.
pub fn kept(url: &str) -> bool {
    url.chars().nth(URL).is_none() && browsing::host(url).is_some()
}

/// A page's title as it is kept.
pub fn title(text: &str) -> String {
    text.trim().chars().take(TITLE).collect()
}

/// `text` as the file at `path`, whose folder is made if needed. The file is
/// replaced in one step, so a crash never leaves half of it. Only the person
/// may read it: it says where they were.
pub fn write(path: &Path, text: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let bad = || std::io::Error::other("not the path of a file");
    let dir = path.parent().ok_or_else(bad)?;
    let name = path.file_name().ok_or_else(bad)?.to_string_lossy();
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    // One left by a crash may have other permissions, which opening it keeps.
    let _ = std::fs::remove_file(&tmp);
    let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp);
    file.and_then(|mut f| f.write_all(text.as_ref())).and_then(|()| std::fs::rename(&tmp, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Vec<&'a str> {
        entries.into_iter().map(|e| e.url.as_str()).collect()
    }

    fn suggested(typed: &str, history: &History, bookmarks: &Bookmarks) -> Vec<String> {
        suggest(typed, history, bookmarks, 6).into_iter().map(|s| s.url).collect()
    }

    /// An empty folder of the test's own.
    fn folder(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-webhistory-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_page_visited_again_is_counted_and_comes_first() {
        let mut h = History::default();
        assert!(!h.dirty());
        h.visit("https://a.test/", "A", 10, false);
        h.visit("https://b.test/", "B", 20, false);
        h.visit("https://a.test/", "A two", 30, false);
        assert!(h.dirty());
        assert_eq!(urls(h.entries()), ["https://a.test/", "https://b.test/"]);
        let a = h.entries().next().unwrap();
        assert_eq!((a.title.as_str(), a.time, a.visits), ("A two", 30, 2));
        // The title is not known yet: the old one stays.
        h.visit("https://a.test/", "", 40, false);
        assert_eq!(h.entries().next().unwrap().title, "A two");
        // It comes later, and is no visit.
        h.retitle("https://a.test/", "A three");
        h.retitle("https://unknown.test/", "No");
        let a = h.entries().next().unwrap();
        assert_eq!((a.title.as_str(), a.visits), ("A three", 3));
        assert_eq!(h.entries().count(), 2);
        // The clock was set back: still in the order of the times.
        h.visit("https://c.test/", "C", 25, false);
        assert_eq!(urls(h.entries()), ["https://a.test/", "https://c.test/", "https://b.test/"]);
    }

    #[test]
    fn a_page_is_an_agents_until_the_person_visits_it() {
        let mut h = History::default();
        let first = |h: &History| h.entries().next().map(|e| (e.agent, e.visits, e.time));
        h.visit("https://a.test/", "A", 1, true);
        h.visit("https://a.test/", "A", 2, true);
        assert_eq!(first(&h), Some((true, 2, 2)));
        // Suggested like any other.
        assert_eq!(suggested("a.test", &h, &Bookmarks::default()), ["https://a.test/"]);
        // It is still an agent's when read back.
        let dir = folder("agent");
        let path = dir.join("history.json");
        h.save(&path).unwrap();
        assert_eq!(first(&History::load(&path)), Some((true, 2, 2)));
        let _ = std::fs::remove_dir_all(&dir);
        h.visit("https://a.test/", "A", 3, false);
        assert_eq!(first(&h), Some((false, 3, 3)));
        h.visit("https://a.test/", "A", 4, true);
        assert_eq!(first(&h), Some((false, 4, 4)));
    }

    #[test]
    fn only_web_pages_of_a_sane_length_are_kept() {
        let mut h = History::default();
        for url in ["about:blank", "file:///etc/passwd", "javascript:alert(1)", "data:text/html,x", "nyx://history", "https://", ""] {
            h.visit(url, "no", 1, false);
        }
        let base = "https://a.test/";
        h.visit(&format!("{base}{}", "x".repeat(2_049 - base.len())), "too long", 1, false);
        assert_eq!(h.entries().count(), 0);
        assert!(!h.dirty());
        h.visit(&format!("{base}{}", "x".repeat(2_048 - base.len())), &"é".repeat(400), 1, false);
        h.visit("http://localhost:3000/", "plain http", 2, false);
        assert_eq!(h.entries().count(), 2);
        assert_eq!(h.entries().next_back().unwrap().title.chars().count(), 300);
    }

    #[test]
    fn the_oldest_goes_when_it_is_full() {
        // Filled directly: `visit` looks through all entries each time.
        let entry = |i: usize| Entry { url: format!("https://a.test/{i}"), title: String::new(), time: i as u64, visits: 1, agent: false };
        let mut h = History { entries: (0..CAP).map(entry).collect(), dirty: false };
        h.visit("https://new.test/", "", CAP as u64, false);
        assert_eq!(h.entries().count(), CAP);
        assert_eq!(h.entries().next().unwrap().url, "https://new.test/");
        assert_eq!(h.entries().next_back().unwrap().url, "https://a.test/1");
        // One that was there takes no other's place.
        h.visit("https://a.test/1", "", CAP as u64 + 1, false);
        assert_eq!(h.entries().count(), CAP);
        assert_eq!(h.entries().next_back().unwrap().url, "https://a.test/2");
        // A file with too many.
        let dir = folder("cap");
        let path = dir.join("history.json");
        let mut big = History { entries: (0..CAP + 5).map(entry).collect(), dirty: true };
        big.save(&path).unwrap();
        let h = History::load(&path);
        assert_eq!(h.entries().count(), CAP);
        assert_eq!(h.entries().next_back().unwrap().url, "https://a.test/5");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pages_are_forgotten() {
        let mut h = History::default();
        h.clear();
        assert!(!h.dirty());
        h.visit("https://a.test/", "A", 1, false);
        h.visit("https://b.test/", "B", 2, false);
        assert!(h.remove("https://a.test/"));
        assert!(!h.remove("https://a.test/"));
        assert_eq!(urls(h.entries()), ["https://b.test/"]);
        h.clear();
        assert_eq!(h.entries().count(), 0);
        assert!(h.dirty());
    }

    #[test]
    fn saved_and_read_back() {
        let dir = folder("save");
        // The folder is made too.
        let path = dir.join("deeper/history.json");
        let mut h = History::default();
        h.visit("https://a.test/", "Đường \"A\"", 1, false);
        h.visit("https://b.test/", "B", 2, false);
        h.visit("https://a.test/", "", 3, false);
        h.save(&path).unwrap();
        assert!(!h.dirty());
        let back = History::load(&path);
        assert!(!back.dirty());
        assert!(back.entries().eq(h.entries()));
        // Over the old file, with nothing left beside it.
        h.clear();
        h.save(&path).unwrap();
        assert_eq!(History::load(&path).entries().count(), 0);
        assert_eq!(std::fs::read_dir(dir.join("deeper")).unwrap().count(), 1);
        // One that cannot be written is still to be saved.
        h.visit("https://a.test/", "", 4, false);
        assert!(h.save(&path.join("under-a-file.json")).is_err());
        assert!(h.dirty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_or_broken_file_is_an_empty_history() {
        let dir = folder("broken");
        let path = dir.join("history.json");
        assert_eq!(History::load(&path).entries().count(), 0);
        for text in [&b""[..], b"{", b"[]", b"null", b"{\"entries\": 3}", b"{\"entries\": [{\"url\": 1}]}", b"\xff\xfe"] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(History::load(&path).entries().count(), 0, "{text:?}");
        }
        // One that was edited is put in order.
        let text = r#"{"entries": [
            {"url": "https://a.test/", "title": "new", "time": 9, "visits": 4},
            {"url": "file:///etc/passwd", "time": 8, "visits": 1},
            {"url": "https://a.test/", "title": "old", "time": 1, "visits": 1},
            {"url": "https://b.test/", "time": 5}
        ]}"#;
        std::fs::write(&path, text).unwrap();
        let h = History::load(&path);
        assert_eq!(urls(h.entries()), ["https://a.test/", "https://b.test/"]);
        assert_eq!(h.entries().map(|e| e.visits).collect::<Vec<_>>(), [4, 1]);
        assert_eq!(h.entries().next().unwrap().title, "new");
        // Written before agents' visits were marked: the person's.
        assert!(h.entries().all(|e| !e.agent));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn days_change_at_local_midnight() {
        // 22 Dec 2025 begins, seven hours east of UTC.
        let east = 7 * 3_600;
        let midnight = 20_444 * 86_400 - 7 * 3_600;
        let mut h = History::default();
        h.visit("https://older.test/", "", midnight - 86_401, false);
        h.visit("https://yesterday-first.test/", "", midnight - 86_400, false);
        h.visit("https://yesterday-last.test/", "", midnight - 1, false);
        h.visit("https://today.test/", "", midnight, false);
        let names = |days: &[Day]| days.iter().map(|d| format!("{}: {}", d.name, d.entries.len())).collect::<Vec<_>>();
        let days = by_day(h.entries(), midnight + 60, east);
        assert_eq!(names(&days), ["Today: 1", "Yesterday: 2", "20 Dec 2025: 1"]);
        assert_eq!(urls(days[1].entries.iter().copied()), ["https://yesterday-last.test/", "https://yesterday-first.test/"]);
        // In UTC it is still the 21st.
        assert_eq!(names(&by_day(h.entries(), midnight + 60, 0)), ["Today: 2", "Yesterday: 2"]);
        // What the filter leaves is grouped the same way.
        assert_eq!(names(&by_day(h.filter("today"), midnight + 60, east)), ["Today: 1"]);
        assert!(by_day(History::default().entries(), midnight, east).is_empty());
        // Times no clock gives.
        let mut odd = History::default();
        odd.visit("https://a.test/", "", u64::MAX, false);
        odd.visit("https://b.test/", "", 0, false);
        assert_eq!(by_day(odd.entries(), midnight, -east).len(), 2);
        assert_eq!(date(0), "1 Jan 1970");
        assert_eq!(date(-1), "31 Dec 1969");
        assert_eq!(date(11_016), "29 Feb 2000");
    }

    #[test]
    fn the_filter_wants_every_word() {
        let mut h = History::default();
        h.visit("https://docs.test/Rust", "The Book", 1, false);
        h.visit("https://b.test/", "Đường Phố", 2, false);
        assert_eq!(urls(h.filter("RUST book")), ["https://docs.test/Rust"]);
        assert_eq!(urls(h.filter("đường")), ["https://b.test/"]);
        assert!(h.filter("rust phố").is_empty());
        assert_eq!(h.filter("  ").len(), 2);
        // Not across the end of the address.
        assert!(h.filter("rustthe").is_empty());
    }

    #[test]
    fn suggestions_are_ranked() {
        let mut h = History::default();
        let none = Bookmarks::default();
        for t in 0..5 {
            h.visit("https://news.test/github", "Often", t, false);
        }
        h.visit("https://github.test/old", "", 10, false);
        h.visit("http://www.github.test/new", "", 20, false);
        h.visit("https://github.test/twice", "", 5, false);
        h.visit("https://github.test/twice", "", 6, false);
        h.visit("https://other.test/", "About GitHub", 30, false);
        h.visit("https://nothing.test/", "", 40, false);
        let want = [
            // Starts with it: by visits, then the latest.
            "https://github.test/twice",
            "http://www.github.test/new",
            "https://github.test/old",
            // Only holds it.
            "https://news.test/github",
            "https://other.test/",
        ];
        for typed in ["github", " GitHub ", "https://github", "www.github"] {
            assert_eq!(suggested(typed, &h, &none), want, "{typed}");
        }
        assert_eq!(suggested("github about", &h, &none), ["https://other.test/"]);
        assert!(suggested("github missing", &h, &none).is_empty());
        for typed in ["", "  ", "https://"] {
            assert!(suggested(typed, &h, &none).is_empty(), "{typed:?}");
        }
        let two: Vec<_> = suggest("github", &h, &none, 2).into_iter().map(|s| s.url).collect();
        assert_eq!(two, want[..2]);
        assert!(suggest("github", &h, &none, 0).is_empty());
    }

    #[test]
    fn bookmarks_are_suggested_once_and_first_among_equals() {
        let mut h = History::default();
        let mut b = Bookmarks::default();
        h.visit("https://a.test/plain", "", 10, false);
        h.visit("https://a.test/marked", "Page", 10, false);
        b.toggle("https://a.test/marked", "My name for it", 3);
        b.toggle("https://a.test/never-visited", "Bank", 5);
        let all = suggest("a.test", &h, &b, 6);
        assert_eq!(
            all.iter().map(|s| (s.url.as_str(), s.from)).collect::<Vec<_>>(),
            [
                ("https://a.test/marked", Source::Bookmark),
                ("https://a.test/plain", Source::History),
                ("https://a.test/never-visited", Source::Bookmark),
            ]
        );
        assert_eq!(all[0].title, "My name for it");
        // Found by either title.
        assert_eq!(suggested("page", &h, &b), ["https://a.test/marked"]);
        assert_eq!(suggested("my name", &h, &b), ["https://a.test/marked"]);
        assert_eq!(suggested("bank", &h, &b), ["https://a.test/never-visited"]);
        // More visits still win over a bookmark.
        h.visit("https://a.test/plain", "", 11, false);
        assert_eq!(suggested("a.test", &h, &b)[0], "https://a.test/plain");
    }
}
