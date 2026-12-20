//! Files opened from the finder, most recent first, per directory the
//! finder was opened on.
//!
//! Stored in ~/Library/Application Support/Nyx/recent.json. A missing or
//! unreadable file is an empty list; files that are gone are dropped when
//! a finished listing no longer has them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// Files kept for each directory.
pub const PER_ROOT: usize = 50;
/// Directories kept, the least recently used dropped first.
pub const ROOTS: usize = 200;

const VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Root {
    root: String,
    /// Paths relative to `root`, most recent first.
    files: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    version: u32,
    /// Most recently used first.
    roots: Vec<Root>,
}

impl Recent {
    /// The list in `text`; empty when it is not one.
    pub fn parse(text: &str) -> Recent {
        let mut r: Recent = match serde_json::from_str(text) {
            Ok(r) => r,
            Err(_) => return Recent::default(),
        };
        if r.version != VERSION {
            return Recent::default();
        }
        r.roots.retain(|x| !x.root.is_empty());
        r.roots.truncate(ROOTS);
        for x in &mut r.roots {
            x.files.retain(|f| usable(f));
            x.files.truncate(PER_ROOT);
        }
        r
    }

    pub fn to_text(&self) -> String {
        let r = Recent { version: VERSION, roots: self.roots.clone() };
        serde_json::to_string_pretty(&r).unwrap_or_default()
    }

    /// The files opened under `root`, most recent first.
    pub fn files(&self, root: &Path) -> Vec<String> {
        let Some(root) = root.to_str() else {
            return Vec::new();
        };
        self.roots.iter().find(|x| x.root == root).map(|x| x.files.clone()).unwrap_or_default()
    }

    /// `file` (relative to `root`) was opened just now.
    pub fn add(&mut self, root: &Path, file: &str) {
        let Some(root) = root.to_str() else {
            return;
        };
        if !usable(file) {
            return;
        }
        let mut entry = match self.roots.iter().position(|x| x.root == root) {
            Some(i) => self.roots.remove(i),
            None => Root { root: root.to_string(), files: Vec::new() },
        };
        entry.files.retain(|f| f != file);
        entry.files.insert(0, file.to_string());
        entry.files.truncate(PER_ROOT);
        self.roots.insert(0, entry);
        self.roots.truncate(ROOTS);
    }

    /// Drops `gone` from the files of `root`; true when any was there.
    pub fn forget(&mut self, root: &Path, gone: &[String]) -> bool {
        let Some(x) = root.to_str().and_then(|r| self.roots.iter_mut().find(|x| x.root == r)) else {
            return false;
        };
        let before = x.files.len();
        x.files.retain(|f| !gone.contains(f));
        let changed = x.files.len() != before;
        self.roots.retain(|x| !x.files.is_empty());
        changed
    }
}

/// A relative path that stays under the root.
fn usable(file: &str) -> bool {
    !file.is_empty() && !file.starts_with('/') && !file.split('/').any(|c| c == "..") && !file.contains('\0')
}

pub fn path() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("Nyx/recent.json"))
}

/// The saved list, empty when there is none.
pub fn load() -> Recent {
    path().and_then(|p| std::fs::read_to_string(p).ok()).map_or_else(Recent::default, |t| Recent::parse(&t))
}

/// Writes `recent` on a background thread, replacing the file in one step.
/// Of lists stored one after the other, the last one stays, whatever order
/// the threads run in.
pub fn store(recent: &Recent) {
    let Some(path) = path() else {
        return;
    };
    store_at(path, recent);
}

fn store_at(path: PathBuf, recent: &Recent) -> Option<std::thread::JoinHandle<()>> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    // Numbered on the caller's thread, in the order of the calls.
    let seq = SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let text = recent.to_text();
    std::thread::Builder::new()
        .name("nyx-recent".into())
        .spawn(move || {
            if let Err(err) = write_newer(&path, &text, seq) {
                eprintln!("nyx: cannot save recent files: {err}");
            }
        })
        .ok()
}

/// `text` as the file at `path` unless a list numbered after `seq` was
/// written there already.
fn write_newer(path: &Path, text: &str, seq: u64) -> std::io::Result<()> {
    // One write at a time; the number of the last one written, by path.
    static LAST: Mutex<Option<HashMap<PathBuf, u64>>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let written = last.get_or_insert_with(HashMap::new).entry(path.to_path_buf()).or_insert(0);
    if *written > seq {
        return Ok(());
    }
    *written = seq;
    write(path, text)
}

/// `text` as the file at `path`, through a temporary file and a rename.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().ok_or_else(|| std::io::Error::other("no directory"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".recent.json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn most_recent_first_without_duplicates() {
        let mut r = Recent::default();
        let root = Path::new("/src/nyx");
        r.add(root, "a.rs");
        r.add(root, "b.rs");
        r.add(root, "a.rs");
        assert_eq!(r.files(root), ["a.rs", "b.rs"]);
        assert!(r.files(Path::new("/elsewhere")).is_empty());
    }

    #[test]
    fn roots_are_kept_apart_and_capped() {
        let mut r = Recent::default();
        r.add(Path::new("/one"), "x.rs");
        r.add(Path::new("/two"), "y.rs");
        assert_eq!(r.files(Path::new("/one")), ["x.rs"]);
        assert_eq!(r.files(Path::new("/two")), ["y.rs"]);
        for i in 0..PER_ROOT + 10 {
            r.add(Path::new("/one"), &format!("f{i}.rs"));
        }
        let files = r.files(Path::new("/one"));
        assert_eq!(files.len(), PER_ROOT);
        assert_eq!(files[0], format!("f{}.rs", PER_ROOT + 9));
        for i in 0..ROOTS + 5 {
            r.add(&PathBuf::from(format!("/root{i}")), "a");
        }
        assert_eq!(r.roots.len(), ROOTS);
        // The least recently used went first.
        assert!(r.files(Path::new("/two")).is_empty());
        assert_eq!(r.files(Path::new(&format!("/root{}", ROOTS + 4))), ["a"]);
    }

    #[test]
    fn round_trip_and_bad_input() {
        let mut r = Recent::default();
        r.add(Path::new("/src/nyx"), "src/main.rs");
        r.add(Path::new("/src/nyx"), "with space \"q\".md");
        r.add(Path::new("/tmp"), "x");
        let back = Recent::parse(&r.to_text());
        assert_eq!(back.files(Path::new("/src/nyx")), ["with space \"q\".md", "src/main.rs"]);
        assert_eq!(back.files(Path::new("/tmp")), ["x"]);
        for bad in ["", "{", "[]", "null", "{\"version\": 99, \"roots\": []}", "\u{0}\u{1}garbage"] {
            assert_eq!(Recent::parse(bad), Recent::default(), "{bad:?}");
        }
        // Paths that leave the root are dropped on the way in and out.
        let text = r#"{"version":1,"roots":[{"root":"/r","files":["../x","/etc/passwd","ok.rs",""]}]}"#;
        assert_eq!(Recent::parse(text).files(Path::new("/r")), ["ok.rs"]);
        r.add(Path::new("/r"), "../up");
        assert!(r.files(Path::new("/r")).is_empty());
    }

    #[test]
    fn gone_files_are_forgotten() {
        let mut r = Recent::default();
        let root = Path::new("/src/nyx");
        r.add(root, "a.rs");
        r.add(root, "b.rs");
        assert!(!r.forget(root, &["zzz".into()]));
        assert!(r.forget(root, &["a.rs".into()]));
        assert_eq!(r.files(root), ["b.rs"]);
        assert!(r.forget(root, &["b.rs".into()]));
        assert!(r.roots.is_empty());
        assert!(!r.forget(Path::new("/none"), &["b.rs".into()]));
    }

    #[test]
    fn written_in_one_step() {
        let dir = std::env::temp_dir().join(format!("nyx-recent-{}", std::process::id()));
        let path = dir.join("sub/recent.json");
        let mut r = Recent::default();
        r.add(Path::new("/x"), "y");
        write(&path, &r.to_text()).unwrap();
        let back = Recent::parse(&std::fs::read_to_string(&path).unwrap());
        assert_eq!(back, Recent { version: VERSION, ..r });
        let left: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["recent.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_last_list_stored_stays() {
        let dir = std::env::temp_dir().join(format!("nyx-recent-last-{}", std::process::id()));
        let path = dir.join("recent.json");
        for round in 0..200 {
            let mut r = Recent::default();
            let mut handles = Vec::new();
            for k in 0..4 {
                r.add(Path::new("/root"), &format!("f{round}-{k}.rs"));
                handles.extend(store_at(path.clone(), &r));
            }
            for h in handles {
                h.join().unwrap();
            }
            let back = Recent::parse(&std::fs::read_to_string(&path).unwrap());
            assert_eq!(back.files(Path::new("/root")).first(), Some(&format!("f{round}-3.rs")), "round {round}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
