//! The last pull request lists kept on disk, so the panel can show them
//! offline ("Showing pull requests from 12 min ago"). The app picks the
//! folder; one JSON file per repository and filter, written atomically.

use std::io::Write;
use std::path::{Path, PathBuf};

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

/// Writes `value` to `path` through a temporary file in the same folder
/// and a rename, so a reader never sees half a file.
fn save<T: Serialize + Clone>(path: &Path, repo: &str, cached: &Cached<T>) -> Result<()> {
    let dir = path.parent().ok_or_else(|| Error::Other("No folder for the cache".into()))?;
    let fail = |e: std::io::Error| Error::Other(format!("Could not save {}: {e}", path.display()));
    std::fs::create_dir_all(dir).map_err(fail)?;
    let file = File { format: FORMAT, repo: repo.to_string(), cached: cached.clone() };
    let bytes = serde_json::to_vec(&file).map_err(|e| Error::Other(format!("Could not save {}: {e}", path.display())))?;
    let tmp = temp_path(path);
    let written = std::fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(&bytes)?;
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
