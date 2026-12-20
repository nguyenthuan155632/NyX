//! Files opened from the finder, most recent first, per directory the
//! finder was opened on.
//!
//! Stored in ~/Library/Application Support/Nyx/recent.json. A missing or
//! unreadable file is an empty list; files that are gone are dropped when
//! a finished listing no longer has them. Several NyX processes share the
//! file: each saves only what it added and forgot, on top of what the file
//! holds then, under a lock. A file of another version is left alone.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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

/// A change made to the list since it was loaded, to save on top of the
/// file as it is then.
#[derive(Clone, Debug, PartialEq)]
enum Op {
    Add(String, String),
    Forget(String, Vec<String>),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Recent {
    version: u32,
    /// Most recently used first.
    roots: Vec<Root>,
    /// Not saved yet.
    #[serde(skip)]
    ops: Vec<Op>,
}

impl PartialEq for Recent {
    fn eq(&self, other: &Recent) -> bool {
        self.version == other.version && self.roots == other.roots
    }
}

impl Recent {
    /// The list in `text`; empty when it is not one.
    pub fn parse(text: &str) -> Recent {
        read(text).unwrap_or_default()
    }

    pub fn to_text(&self) -> String {
        let r = Recent { version: VERSION, roots: self.roots.clone(), ops: Vec::new() };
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
        if self.apply_add(root, file) {
            self.ops.push(Op::Add(root.to_string(), file.to_string()));
        }
    }

    fn apply_add(&mut self, root: &str, file: &str) -> bool {
        if !usable(file) {
            return false;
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
        true
    }

    /// Drops `gone` from the files of `root`; true when any was there.
    pub fn forget(&mut self, root: &Path, gone: &[String]) -> bool {
        let Some(root) = root.to_str() else {
            return false;
        };
        let changed = self.apply_forget(root, gone);
        if changed {
            self.ops.push(Op::Forget(root.to_string(), gone.to_vec()));
        }
        changed
    }

    fn apply_forget(&mut self, root: &str, gone: &[String]) -> bool {
        let Some(x) = self.roots.iter_mut().find(|x| x.root == root) else {
            return false;
        };
        let before = x.files.len();
        x.files.retain(|f| !gone.contains(f));
        let changed = x.files.len() != before;
        self.roots.retain(|x| !x.files.is_empty());
        changed
    }

    fn apply(&mut self, op: &Op) {
        match op {
            Op::Add(root, file) => {
                self.apply_add(root, file);
            }
            Op::Forget(root, gone) => {
                self.apply_forget(root, gone);
            }
        }
    }
}

/// The list in `text`, cleaned up: `None` when it is not one, or one of
/// another version.
fn read(text: &str) -> Option<Recent> {
    let mut r: Recent = serde_json::from_str(text).ok()?;
    if r.version != VERSION {
        return None;
    }
    r.roots.retain(|x| !x.root.is_empty());
    r.roots.truncate(ROOTS);
    for x in &mut r.roots {
        let mut seen = HashSet::new();
        x.files.retain(|f| usable(f) && seen.insert(f.clone()));
        x.files.truncate(PER_ROOT);
    }
    r.roots.retain(|x| !x.files.is_empty());
    Some(r)
}

/// The file holds a list another version of NyX wrote.
fn other_version(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|v| v.get("version").and_then(serde_json::Value::as_u64))
        .is_some_and(|v| v != VERSION as u64)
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

/// Saves what was added to and forgotten from `recent` since the last call,
/// on a background thread, on top of the file as it is then.
pub fn store(recent: &mut Recent) {
    let Some(path) = path() else {
        return;
    };
    store_at(path, recent);
}

/// Changes waiting to be saved, by file, in the order they were made.
static PENDING: Mutex<Option<HashMap<PathBuf, Vec<Op>>>> = Mutex::new(None);

fn store_at(path: PathBuf, recent: &mut Recent) -> Option<std::thread::JoinHandle<()>> {
    if recent.ops.is_empty() {
        return None;
    }
    // Queued on the caller's thread, in the order of the calls; whichever
    // thread writes first saves them all.
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).entry(path.clone()).or_default().append(&mut recent.ops);
    std::thread::Builder::new()
        .name("nyx-recent".into())
        .spawn(move || {
            if let Err(err) = save(&path) {
                eprintln!("nyx: cannot save recent files: {err}");
            }
        })
        .ok()
}

/// Applies the changes waiting for `path` to the list it holds, under a
/// lock that other processes take too.
fn save(path: &Path) -> std::io::Result<()> {
    // One save at a time in this process, so changes land in order.
    static WRITING: Mutex<()> = Mutex::new(());
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let ops = PENDING.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|p| p.remove(path)).unwrap_or_default();
    if ops.is_empty() {
        return Ok(());
    }
    let dir = path.parent().ok_or_else(|| std::io::Error::other("no directory"))?;
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("recent.json");
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(format!(".{name}.lock")))?;
    lock.lock()?;
    let mut text = String::new();
    match std::fs::File::open(path) {
        Ok(mut f) => {
            f.read_to_string(&mut text)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    if other_version(&text) {
        return Err(std::io::Error::other("recent.json is of another version; left as it is"));
    }
    let mut list = Recent::parse(&text);
    for op in &ops {
        list.apply(op);
    }
    write(path, &list.to_text())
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
                handles.extend(store_at(path.clone(), &mut r));
            }
            for h in handles {
                h.join().unwrap();
            }
            let back = Recent::parse(&std::fs::read_to_string(&path).unwrap());
            assert_eq!(back.files(Path::new("/root")).first(), Some(&format!("f{round}-3.rs")), "round {round}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Stores `recent`'s changes at `path` and waits for the write.
    fn store_now(path: &Path, recent: &mut Recent) {
        if let Some(h) = store_at(path.to_path_buf(), recent) {
            h.join().unwrap();
        }
    }

    #[test]
    fn a_second_process_does_not_drop_what_the_first_one_added() {
        let dir = std::env::temp_dir().join(format!("nyx-recent-two-{}", std::process::id()));
        let path = dir.join("recent.json");
        let mut base = Recent::default();
        base.add(Path::new("/root"), "old.rs");
        base.add(Path::new("/root"), "stale.rs");
        store_now(&path, &mut base);
        // Each process loads the file once, at its first ⌘P.
        let mut a = Recent::parse(&std::fs::read_to_string(&path).unwrap());
        let mut b = Recent::parse(&std::fs::read_to_string(&path).unwrap());
        a.add(Path::new("/root"), "from-a.rs");
        store_now(&path, &mut a);
        b.add(Path::new("/root"), "from-b.rs");
        b.forget(Path::new("/root"), &["stale.rs".into()]);
        store_now(&path, &mut b);
        // Nothing left to save: no write.
        assert!(store_at(path.clone(), &mut b).is_none());
        let back = Recent::parse(&std::fs::read_to_string(&path).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(back.files(Path::new("/root")), ["from-b.rs", "from-a.rs", "old.rs"]);
    }

    #[test]
    fn a_list_of_another_version_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("nyx-recent-version-{}", std::process::id()));
        let path = dir.join("recent.json");
        std::fs::create_dir_all(&dir).unwrap();
        let theirs = r#"{"version":2,"roots":[{"root":"/r","files":["a.rs"]}],"more":true}"#;
        std::fs::write(&path, theirs).unwrap();
        let mut r = Recent::parse(&std::fs::read_to_string(&path).unwrap());
        assert_eq!(r, Recent::default());
        r.add(Path::new("/r"), "b.rs");
        assert!(save_now_err(&path, &mut r));
        let left = std::fs::read_to_string(&path).unwrap();
        // A broken file is replaced, as a missing one.
        std::fs::write(&path, "{not json").unwrap();
        r.add(Path::new("/r"), "c.rs");
        store_now(&path, &mut r);
        let back = Recent::parse(&std::fs::read_to_string(&path).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(left, theirs);
        assert_eq!(back.files(Path::new("/r")), ["c.rs"]);
    }

    /// Saves `recent`'s changes at `path` on this thread; true when it
    /// failed.
    fn save_now_err(path: &Path, recent: &mut Recent) -> bool {
        PENDING.lock().unwrap().get_or_insert_with(HashMap::new).entry(path.to_path_buf()).or_default().append(&mut recent.ops);
        save(path).is_err()
    }

    #[test]
    fn parse_drops_duplicate_files() {
        let text = r#"{"version":1,"roots":[{"root":"/r","files":["a.rs","b.rs","a.rs"]}]}"#;
        assert_eq!(Recent::parse(text).files(Path::new("/r")), ["a.rs", "b.rs"]);
    }

    /// Any run of add and forget keeps each root's files unique, at most
    /// `PER_ROOT`, the last added first, and survives a round trip.
    #[test]
    fn add_and_forget_keep_the_list_well_formed() {
        let mut seed: u64 = 0xdead_beef_cafe_f00d;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let mut r = Recent::default();
        // The same changes replayed on an empty list give the same list.
        let mut replayed = Recent::default();
        for _ in 0..20_000 {
            let root = PathBuf::from(format!("/r{}", rnd(8)));
            let file = format!("d{}/f{}.rs", rnd(3), rnd(80));
            if rnd(5) == 0 {
                r.forget(&root, &[file]);
            } else {
                r.add(&root, &file);
                assert_eq!(r.files(&root).first(), Some(&file));
            }
            for x in &r.roots {
                let unique: HashSet<&String> = x.files.iter().collect();
                assert_eq!(unique.len(), x.files.len());
                assert!(x.files.len() <= PER_ROOT && !x.files.is_empty());
            }
            assert!(r.roots.len() <= ROOTS);
        }
        for op in &r.ops {
            replayed.apply(op);
        }
        assert_eq!(replayed.roots, r.roots);
        assert_eq!(Recent::parse(&r.to_text()), Recent { version: VERSION, ..r });
    }
}
