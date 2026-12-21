//! What the panel read last, kept on disk, so a screen shows it at once
//! (and offline: "Showing pull requests from 12 min ago") while it is read
//! again. The app picks the folder; one JSON file per repository and
//! value, written atomically.
//!
//! Values there can be many of (each pull request's detail, its diff at
//! each head) are kept in groups with a [`Bound`]: the most recently used
//! few, none older than a month, none too big.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::GitHub;
use super::list::{PrFilter, PrPage, PrSort};
use crate::error::{Error, Result};

/// The file format's version. A file of another version is ignored.
const FORMAT: u32 = 1;

/// A value with the time it was fetched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cached<T> {
    /// The value.
    pub value: T,
    /// When it was fetched, in seconds since the Unix epoch.
    pub fetched_at: i64,
}

/// What a cache file holds.
#[derive(Serialize, Deserialize)]
struct File<T> {
    format: u32,
    repo: String,
    #[serde(flatten)]
    cached: Cached<T>,
}

/// A file-name-safe form: letters, digits, `.`, `-` and `_` kept, anything
/// else as `_`.
fn safe(part: &str) -> String {
    part.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect()
}

/// What a file holds when written, borrowing the value.
#[derive(Serialize)]
struct FileRef<'a, T> {
    format: u32,
    repo: &'a str,
    value: &'a T,
    fetched_at: i64,
}

/// Writes `value` to `path` through a temporary file in the same folder
/// and a rename, so a reader never sees half a file.
fn save<T: Serialize>(path: &Path, repo: &str, cached: &Cached<T>) -> Result<()> {
    save_within(path, repo, cached, usize::MAX).map(drop)
}

/// `save`, unless the file would be bigger than `max` bytes: then it is
/// not written, and an older one of the same name goes (`Ok(false)`).
fn save_within<T: Serialize>(path: &Path, repo: &str, cached: &Cached<T>, max: usize) -> Result<bool> {
    let file = FileRef { format: FORMAT, repo, value: &cached.value, fetched_at: cached.fetched_at };
    let bytes = serde_json::to_vec(&file).map_err(|e| Error::Other(format!("Could not save {}: {e}", path.display())))?;
    if bytes.len() > max {
        let _ = std::fs::remove_file(path);
        return Ok(false);
    }
    write_atomically(path, &bytes)?;
    Ok(true)
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().ok_or_else(|| Error::Other("No folder for the cache".into()))?;
    let fail = |e: std::io::Error| Error::Other(format!("Could not save {}: {e}", path.display()));
    std::fs::create_dir_all(dir).map_err(fail)?;
    let tmp = temp_path(path);
    let written = std::fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    if let Err(e) = written.and_then(|()| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(fail(e));
    }
    Ok(())
}

/// A temporary file name next to `path`, different for every call: two
/// threads saving the same list each write their own file, so the rename
/// always publishes a whole one.
fn temp_path(path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}

/// Reads a cache file; `None` when it is missing, unreadable, of another
/// format version, for another repository, or not valid.
fn load<T: DeserializeOwned>(path: &Path, repo: &str) -> Option<Cached<T>> {
    let bytes = std::fs::read(path).ok()?;
    let file: File<T> = serde_json::from_slice(&bytes).ok()?;
    (file.format == FORMAT && file.repo == repo).then_some(file.cached)
}

/// How many values of a group are kept on disk, for how long, and how big
/// one may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bound {
    /// The most recently saved or read this many; older ones go.
    pub keep: usize,
    /// None older than this.
    pub max_age: Duration,
    /// A value whose file would be bigger is not saved.
    pub max_bytes: usize,
}

impl Bound {
    /// A month, and files of at most `max_bytes`: the `keep` last used.
    pub const fn month(keep: usize, max_bytes: usize) -> Bound {
        Bound { keep, max_age: Duration::from_secs(30 * 24 * 3600), max_bytes }
    }
}

/// Removes the files in `dir` whose names start with `prefix` and end with
/// `.value.json` beyond the `bound.keep` most recently changed, and those
/// older than `bound.max_age` at `now`. A file that cannot be removed
/// stays; the next save tries again.
fn prune(dir: &Path, prefix: &str, bound: Bound, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(prefix) && n.ends_with(".value.json")))
        .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH), e.path()))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (k, (at, path)) in files.iter().enumerate() {
        let old = now.duration_since(*at).is_ok_and(|age| age > bound.max_age);
        if k >= bound.keep || old {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// `load`, marking the file as used now: the group's bound keeps the most
/// recently used.
fn load_used<T: DeserializeOwned>(path: &Path, repo: &str) -> Option<Cached<T>> {
    let c = load(path, repo)?;
    if let Ok(f) = std::fs::File::options().append(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
    Some(c)
}

impl GitHub {
    /// The start of the names of this repository's files of `group`.
    fn group_prefix(&self, group: &str) -> String {
        format!("{}_{}_{}_{}", safe(&self.host), safe(&self.owner), safe(&self.name), safe(group))
    }

    /// Saves `value` as `id` of `group` (`pr-` and `418`) under `dir`, as
    /// [`GitHub::save_value`] does, and keeps the group within `bound`.
    /// `Ok(false)` when it is too big to keep: nothing is saved, and an
    /// older copy of it goes.
    pub fn save_in_group<T: Serialize>(&self, dir: &Path, group: &str, id: &str, value: &Cached<T>, bound: Bound) -> Result<bool> {
        let saved = save_within(&self.value_path(dir, &format!("{group}{id}")), &self.repo_arg(), value, bound.max_bytes)?;
        prune(dir, &self.group_prefix(group), bound, SystemTime::now());
        Ok(saved)
    }

    /// `id` of `group` saved under `dir`, as [`GitHub::load_value`] reads
    /// it; read, it counts as used now.
    pub fn load_in_group<T: DeserializeOwned>(&self, dir: &Path, group: &str, id: &str) -> Option<Cached<T>> {
        load_used(&self.value_path(dir, &format!("{group}{id}")), &self.repo_arg())
    }
}

/// 64-bit FNV-1a: the same for the same bytes on every run and build.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// What a repository's local values (its status, branches, log) are
/// kept under, whether it is on GitHub or not: the root of its working
/// tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalRepo {
    /// The root as given, which a file must name to be read.
    root: String,
    /// The start of its files' names: the folder's name and a hash of the
    /// whole path, so two checkouts of one name never share a file.
    prefix: String,
}

impl LocalRepo {
    pub fn new(root: &Path) -> LocalRepo {
        let whole = root.to_string_lossy().into_owned();
        let name = root.file_name().map(|n| safe(&n.to_string_lossy())).unwrap_or_default();
        LocalRepo { prefix: format!("local_{name}_{:016x}", fnv(whole.as_bytes())), root: whole }
    }

    /// The file `key` of this repository is kept in, under `dir`.
    pub fn path(&self, dir: &Path, key: &str) -> PathBuf {
        dir.join(format!("{}_{}.value.json", self.prefix, safe(key)))
    }

    /// Saves `value` as this repository's `key` under `dir`, atomically.
    pub fn save<T: Serialize>(&self, dir: &Path, key: &str, value: &Cached<T>) -> Result<()> {
        save(&self.path(dir, key), &self.root, value)
    }

    /// This repository's `key` saved under `dir`; `None` when there is
    /// none, or it is unreadable, of an older format, of another
    /// repository, or not a `T`.
    pub fn load<T: DeserializeOwned>(&self, dir: &Path, key: &str) -> Option<Cached<T>> {
        load_used(&self.path(dir, key), &self.root)
    }

    /// Keeps every repository's local files under `dir` within `bound`
    /// (`keep` counts files, a few per repository).
    pub fn prune_all(dir: &Path, bound: Bound) {
        prune(dir, "local_", bound, SystemTime::now());
    }
}

impl GitHub {
    /// The file the list for `filter` in the order `sort` is cached in,
    /// under `dir` (the default order's keeps the name it always had).
    pub(crate) fn cache_path(&self, dir: &Path, filter: PrFilter, sort: PrSort) -> PathBuf {
        let order = if sort == PrSort::Updated { String::new() } else { format!("_{}", sort.key()) };
        dir.join(format!("{}_{}_{}_{}{order}.json", safe(&self.host), safe(&self.owner), safe(&self.name), filter.key()))
    }

    /// Saves the list for `filter` in the order `sort` under `dir`,
    /// replacing the last one atomically. The folder is created if needed.
    pub fn save_list(&self, dir: &Path, filter: PrFilter, sort: PrSort, list: &Cached<PrPage>) -> Result<()> {
        save(&self.cache_path(dir, filter, sort), &self.repo_arg(), list)
    }

    /// The list for `filter` in the order `sort` saved under `dir`; `None`
    /// when there is none or the file is corrupt, of an older format, or
    /// for another repository.
    pub fn load_list(&self, dir: &Path, filter: PrFilter, sort: PrSort) -> Option<Cached<PrPage>> {
        load(&self.cache_path(dir, filter, sort), &self.repo_arg())
    }

    /// The file another value of this repository (`key`: `counts`,
    /// `watch`) is cached in, under `dir`. Never the file of a list.
    pub(crate) fn value_path(&self, dir: &Path, key: &str) -> PathBuf {
        dir.join(format!("{}_{}_{}_{}.value.json", safe(&self.host), safe(&self.owner), safe(&self.name), safe(key)))
    }

    /// Saves `value` as this repository's `key` under `dir`, as
    /// [`GitHub::save_list`] does a list.
    pub fn save_value<T: Serialize + Clone>(&self, dir: &Path, key: &str, value: &Cached<T>) -> Result<()> {
        save(&self.value_path(dir, key), &self.repo_arg(), value)
    }

    /// This repository's `key` saved under `dir`; `None` as for
    /// [`GitHub::load_list`], and when it does not read as a `T`.
    pub fn load_value<T: DeserializeOwned>(&self, dir: &Path, key: &str) -> Option<Cached<T>> {
        load(&self.value_path(dir, key), &self.repo_arg())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::list::tests::fixture;
    use crate::github::list::{PrFilter, parse_page};

    /// A temporary folder removed at the end of the test.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let dir = std::env::temp_dir().join(format!("nyx-git-cache-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            Temp(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn list() -> Cached<PrPage> {
        Cached { value: parse_page(&fixture("list-open.json"), PrFilter::Open).unwrap(), fetched_at: 1_800_000_000 }
    }

    #[test]
    fn round_trip_per_repository_and_filter() {
        let t = Temp::new("round-trip");
        let gh = crate::github::tests::gh();
        let dir = t.0.join("nested/folder");
        assert_eq!(gh.load_list(&dir, PrFilter::Open, PrSort::Updated), None);
        gh.save_list(&dir, PrFilter::Open, PrSort::Updated, &list()).unwrap();
        assert_eq!(gh.load_list(&dir, PrFilter::Open, PrSort::Updated), Some(list()));
        assert_eq!(gh.load_list(&dir, PrFilter::Mine, PrSort::Updated), None, "per filter");
        assert_eq!(gh.load_list(&dir, PrFilter::Open, PrSort::Oldest), None, "per order");
        let other = crate::github::GitHub::new("github.com", "someone", "else").unwrap();
        assert_eq!(other.load_list(&dir, PrFilter::Open, PrSort::Updated), None, "per repository");

        let mut newer = list();
        newer.value.prs.truncate(1);
        newer.fetched_at += 60;
        gh.save_list(&dir, PrFilter::Open, PrSort::Updated, &newer).unwrap();
        assert_eq!(gh.load_list(&dir, PrFilter::Open, PrSort::Updated), Some(newer));
        let names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["github.com_nyx-term_nyx_open.json"], "no temporary file is left behind");
    }

    #[test]
    fn bad_files_read_as_nothing() {
        let t = Temp::new("bad");
        let gh = crate::github::tests::gh();
        std::fs::create_dir_all(&t.0).unwrap();
        let path = gh.cache_path(&t.0, PrFilter::Draft, PrSort::Updated);
        for content in ["", "{", "[]", r#"{"format":0,"repo":"github.com/nyx-term/nyx","value":{"prs":[],"total":0,"next":null},"fetched_at":1}"#, r#"{"format":1,"repo":"github.com/nyx-term/nyx","value":{"rows":[]},"fetched_at":1}"#] {
            std::fs::write(&path, content).unwrap();
            assert_eq!(gh.load_list(&t.0, PrFilter::Draft, PrSort::Updated), None, "{content}");
        }
        std::fs::write(&path, r#"{"format":1,"repo":"github.com/nyx-term/nyx","value":{"prs":[],"total":0,"next":null},"fetched_at":5}"#).unwrap();
        assert_eq!(gh.load_list(&t.0, PrFilter::Draft, PrSort::Updated), Some(Cached { value: PrPage { prs: vec![], total: 0, next: None }, fetched_at: 5 }));
    }

    #[test]
    fn concurrent_saves_each_write_their_own_file() {
        let path = Path::new("/c/github.com_a_b_open.json");
        let (a, b) = (temp_path(path), temp_path(path));
        assert_ne!(a, b, "one temporary file per save");
        assert_eq!(a.parent(), path.parent(), "next to the file, for the rename");

        let t = Temp::new("concurrent");
        let gh = crate::github::tests::gh();
        let lists: Vec<Cached<PrPage>> = (0..8)
            .map(|i| {
                let mut l = list();
                l.value.prs.truncate(i % 3);
                l.fetched_at += i as i64;
                l
            })
            .collect();
        std::thread::scope(|s| {
            for l in &lists {
                let (gh, dir) = (&gh, &t.0);
                s.spawn(move || {
                    for _ in 0..20 {
                        gh.save_list(dir, PrFilter::Open, PrSort::Updated, l).unwrap();
                    }
                });
            }
        });
        let loaded = gh.load_list(&t.0, PrFilter::Open, PrSort::Updated).expect("a whole file");
        assert!(lists.contains(&loaded));
        assert_eq!(std::fs::read_dir(&t.0).unwrap().count(), 1, "no temporary file is left behind");
    }

    #[test]
    fn values_round_trip_beside_the_lists() {
        let t = Temp::new("values");
        let gh = crate::github::tests::gh();
        let counts = Cached { value: crate::github::PrCounts { open: 3, mine: 1, review_requested: 2, draft: 0, merged: 9 }, fetched_at: 7 };
        assert_eq!(gh.load_value::<crate::github::PrCounts>(&t.0, "counts"), None);
        gh.save_value(&t.0, "counts", &counts).unwrap();
        gh.save_list(&t.0, PrFilter::Open, PrSort::Updated, &list()).unwrap();
        assert_eq!(gh.load_value(&t.0, "counts"), Some(counts));
        assert_eq!(gh.load_value::<PrPage>(&t.0, "open"), None, "a value never reads a list's file");
        assert_eq!(gh.load_value::<crate::github::Watch>(&t.0, "counts"), None, "nor another type");
        let other = crate::github::GitHub::new("github.com", "someone", "else").unwrap();
        assert_eq!(other.load_value::<crate::github::PrCounts>(&t.0, "counts"), None, "per repository");
    }

    /// The names of the files in `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    /// Sets when `name` under `dir` was last changed: `secs` ago.
    fn age(dir: &Path, name: &str, secs: u64) {
        let f = std::fs::File::options().append(true).open(dir.join(name)).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(secs)).unwrap();
    }

    #[test]
    fn groups_keep_the_most_recently_used() {
        let t = Temp::new("groups");
        let gh = crate::github::tests::gh();
        let bound = Bound::month(3, 1 << 20);
        for n in 1..=3 {
            assert!(gh.save_in_group(&t.0, "pr-", &n.to_string(), &Cached { value: n, fetched_at: n as i64 }, bound).unwrap());
        }
        // #1 is the oldest written, but read last: #2 goes when #4 comes.
        for (k, n) in [(3, 1), (2, 2), (1, 3)] {
            age(&t.0, &format!("github.com_nyx-term_nyx_pr-{n}.value.json"), 100 * k);
        }
        assert_eq!(gh.load_in_group::<u32>(&t.0, "pr-", "1").map(|c| c.value), Some(1));
        gh.save_in_group(&t.0, "pr-", "4", &Cached { value: 4u32, fetched_at: 4 }, bound).unwrap();
        assert_eq!(names(&t.0), ["github.com_nyx-term_nyx_pr-1.value.json", "github.com_nyx-term_nyx_pr-3.value.json", "github.com_nyx-term_nyx_pr-4.value.json"]);
        // Another group and another repository count apart, and stay.
        gh.save_value(&t.0, "counts", &Cached { value: 1u32, fetched_at: 1 }).unwrap();
        let other = crate::github::GitHub::new("github.com", "someone", "else").unwrap();
        other.save_in_group(&t.0, "pr-", "1", &Cached { value: 9u32, fetched_at: 1 }, Bound::month(1, 1 << 20)).unwrap();
        gh.save_in_group(&t.0, "diff-", "4-abc", &Cached { value: 1u32, fetched_at: 1 }, Bound::month(1, 1 << 20)).unwrap();
        assert_eq!(names(&t.0).len(), 6);
        assert_eq!(other.load_in_group::<u32>(&t.0, "pr-", "1").map(|c| c.value), Some(9), "per repository");
        assert_eq!(gh.load_in_group::<u32>(&t.0, "pr-", "1").map(|c| c.value), Some(1));
    }

    #[test]
    fn groups_drop_what_is_old_or_too_big() {
        let t = Temp::new("expiry");
        let gh = crate::github::tests::gh();
        let bound = Bound::month(50, 200);
        gh.save_in_group(&t.0, "diff-", "1-a", &Cached { value: "x".to_string(), fetched_at: 1 }, bound).unwrap();
        age(&t.0, "github.com_nyx-term_nyx_diff-1-a.value.json", 31 * 24 * 3600);
        gh.save_in_group(&t.0, "diff-", "2-b", &Cached { value: "y".to_string(), fetched_at: 1 }, bound).unwrap();
        assert_eq!(names(&t.0), ["github.com_nyx-term_nyx_diff-2-b.value.json"], "a month old goes");
        // Too big: not saved, and the older copy of it goes too.
        assert!(!gh.save_in_group(&t.0, "diff-", "2-b", &Cached { value: "z".repeat(300), fetched_at: 2 }, bound).unwrap());
        assert_eq!(gh.load_in_group::<String>(&t.0, "diff-", "2-b"), None);
        assert!(names(&t.0).is_empty());
    }

    #[test]
    fn unreadable_group_files_read_as_nothing_and_are_written_over() {
        let t = Temp::new("group-bad");
        let gh = crate::github::tests::gh();
        std::fs::create_dir_all(&t.0).unwrap();
        let path = gh.value_path(&t.0, "pr-7");
        for content in ["", "{", r#"{"format":1,"repo":"github.com/nyx-term/nyx","value":{"older":"shape"},"fetched_at":1}"#] {
            std::fs::write(&path, content).unwrap();
            assert_eq!(gh.load_in_group::<Vec<u32>>(&t.0, "pr-", "7"), None, "{content}");
        }
        gh.save_in_group(&t.0, "pr-", "7", &Cached { value: vec![1u32], fetched_at: 3 }, Bound::month(5, 1 << 20)).unwrap();
        assert_eq!(gh.load_in_group(&t.0, "pr-", "7"), Some(Cached { value: vec![1u32], fetched_at: 3 }));
    }

    #[test]
    fn local_values_are_per_root() {
        let t = Temp::new("local");
        let a = LocalRepo::new(Path::new("/work/a/nyx"));
        let b = LocalRepo::new(Path::new("/work/b/nyx"));
        assert_ne!(a.path(&t.0, "status"), b.path(&t.0, "status"), "two checkouts of one name");
        assert_eq!(a.path(Path::new("/c"), "status"), LocalRepo::new(Path::new("/work/a/nyx")).path(Path::new("/c"), "status"), "the same name every run");
        a.save(&t.0, "status", &Cached { value: 1u32, fetched_at: 1 }).unwrap();
        assert_eq!(a.load::<u32>(&t.0, "status").map(|c| c.value), Some(1));
        assert_eq!(b.load::<u32>(&t.0, "status"), None);
        assert_eq!(a.load::<String>(&t.0, "status"), None, "another type");
        // A file renamed onto another root's name is not read for it.
        std::fs::rename(a.path(&t.0, "status"), b.path(&t.0, "status")).unwrap();
        assert_eq!(b.load::<u32>(&t.0, "status"), None);
        // Local files are bounded like a group.
        for (k, r) in ["/x/1", "/x/2", "/x/3"].iter().enumerate() {
            LocalRepo::new(Path::new(r)).save(&t.0, "log", &Cached { value: k, fetched_at: 1 }).unwrap();
        }
        LocalRepo::prune_all(&t.0, Bound::month(2, usize::MAX));
        assert_eq!(names(&t.0).len(), 2);
    }

    #[test]
    fn a_detail_round_trips() {
        let t = Temp::new("detail");
        let gh = crate::github::tests::gh();
        let d = crate::github::tests::detail();
        gh.save_in_group(&t.0, "pr-", "418", &Cached { value: d.clone(), fetched_at: 5 }, Bound::month(5, 8 << 20)).unwrap();
        assert_eq!(gh.load_in_group(&t.0, "pr-", "418"), Some(Cached { value: d, fetched_at: 5 }));
    }

    #[test]
    fn unwritable_folder_is_an_error() {
        let gh = crate::github::tests::gh();
        assert!(gh.save_list(Path::new("/dev/null/x"), PrFilter::Open, PrSort::Updated, &list()).is_err());
    }

    #[test]
    fn names_are_file_safe() {
        assert_eq!(safe("ghe.example.com:8443"), "ghe.example.com_8443");
        let gh = crate::github::GitHub::new("ghe.example.com:8443", "a", "b").unwrap();
        assert_eq!(gh.cache_path(Path::new("/c"), PrFilter::ReviewRequested, PrSort::Updated), Path::new("/c/ghe.example.com_8443_a_b_review-requested.json"));
        // Another order is kept apart; the default keeps the old name.
        assert_eq!(gh.cache_path(Path::new("/c"), PrFilter::Open, PrSort::Oldest), Path::new("/c/ghe.example.com_8443_a_b_open_oldest.json"));
    }
}
