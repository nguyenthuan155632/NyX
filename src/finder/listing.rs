use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as Atomic};
use std::sync::{Arc, Mutex};

use ignore::{WalkBuilder, WalkState};

/// Most files listed; the scan stops there.
pub const MAX_FILES: usize = 500_000;
/// Best matches kept in order; the list scrolls through these.
pub const LIMIT: usize = 300;

/// Paths relative to the root, packed into one string.
#[derive(Clone, Default)]
pub struct Index {
    text: String,
    /// End of each path in `text`; each starts where the one before ends.
    ends: Vec<u32>,
    /// Where the file name starts, from the start of the path.
    names: Vec<u32>,
}

impl Index {
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn path(&self, i: usize) -> &str {
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.text[start..self.ends[i] as usize]
    }

    /// Byte offset of the file name in `path(i)`.
    pub fn name_start(&self, i: usize) -> usize {
        self.names[i] as usize
    }

    pub fn push(&mut self, path: &str) {
        let name = path.rfind('/').map_or(0, |i| i + 1);
        self.text.push_str(path);
        self.ends.push(self.text.len() as u32);
        self.names.push(name as u32);
    }
}

/// What the scan threads share with the finder.
#[derive(Default)]
struct Shared {
    found: Mutex<Vec<String>>,
    count: AtomicUsize,
    cancel: AtomicBool,
    done: AtomicBool,
    capped: AtomicBool,
    /// A wake-up was sent and `take` has not run since.
    woken: AtomicBool,
    /// Recent files put first, before the walk began.
    seeds: Mutex<Vec<String>>,
    /// Those of them the walk came to.
    walked: Mutex<Vec<String>>,
}

/// A running scan of a directory. Dropping it stops the scan.
pub struct Scan {
    shared: Arc<Shared>,
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.shared.cancel.store(true, Atomic::Relaxed);
    }
}

/// One scan thread's paths, handed over in batches.
struct Batch {
    paths: Vec<String>,
    shared: Arc<Shared>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Batch {
    fn flush(&mut self) {
        if self.paths.is_empty() {
            return;
        }
        self.shared.found.lock().unwrap().append(&mut self.paths);
        if !self.shared.woken.swap(true, Atomic::AcqRel) {
            (self.wake)();
        }
    }
}

impl Drop for Batch {
    fn drop(&mut self) {
        self.flush();
    }
}

impl Scan {
    /// Lists the files under `root` on background threads. Those of
    /// `recent` the walk would list come first, before the walk begins,
    /// and are not listed again. `wake` is called when found paths are
    /// waiting for `take`, and once more when the scan is done.
    pub fn start(root: PathBuf, recent: Vec<String>, wake: impl Fn() + Send + Sync + 'static) -> Scan {
        let shared = Arc::new(Shared::default());
        let scan = Scan { shared: shared.clone() };
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let spawned = std::thread::Builder::new().name("nyx-finder".into()).spawn({
            let wake = wake.clone();
            let shared = shared.clone();
            move || {
                let seeds = if recent.is_empty() { Vec::new() } else { listed_among(&root, &recent, &shared.cancel) };
                if !seeds.is_empty() {
                    shared.count.store(seeds.len(), Atomic::Relaxed);
                    shared.found.lock().unwrap().extend(seeds.iter().cloned());
                    *shared.seeds.lock().unwrap() = seeds.clone();
                    if !shared.woken.swap(true, Atomic::AcqRel) {
                        wake();
                    }
                }
                let skip: HashSet<String> = seeds.into_iter().collect();
                walk(&root, &shared, &wake, &skip);
                shared.done.store(true, Atomic::Release);
                shared.woken.store(true, Atomic::Release);
                wake();
            }
        });
        if spawned.is_err() {
            // Nothing will be listed: say so, or the finder waits forever.
            shared.done.store(true, Atomic::Release);
            shared.woken.store(true, Atomic::Release);
            wake();
        }
        scan
    }

    /// Moves the paths found since the last call into `index`; true when
    /// there were any.
    pub fn take(&self, index: &mut Index) -> bool {
        self.shared.woken.store(false, Atomic::Release);
        let found = std::mem::take(&mut *self.shared.found.lock().unwrap());
        for path in &found {
            index.push(path);
        }
        !found.is_empty()
    }

    /// Recent files put first that the walk did not come to: gone or
    /// ignored since, unless the walk stopped at `MAX_FILES`.
    pub(super) fn unwalked(&self) -> HashSet<String> {
        let walked = self.shared.walked.lock().unwrap();
        self.shared.seeds.lock().unwrap().iter().filter(|p| !walked.contains(p)).cloned().collect()
    }

    /// The scan has ended; paths it found may still wait for `take`.
    pub fn done(&self) -> bool {
        self.shared.done.load(Atomic::Acquire)
    }

    /// It stopped at `MAX_FILES`.
    pub fn capped(&self) -> bool {
        self.shared.capped.load(Atomic::Acquire)
    }
}

/// The walk the finder and the search in files make of `root`.
pub fn walker(root: &Path) -> WalkBuilder {
    walker_keeping(root, |_| true)
}

/// The same walk, going only into the entries `keep` takes.
fn walker_keeping(root: &Path, keep: impl Fn(&ignore::DirEntry) -> bool + Send + Sync + 'static) -> WalkBuilder {
    // Scanning the home directory would go through ~/Library: hundreds of
    // thousands of files nobody opens in an editor, behind privacy prompts.
    let home = dirs::home_dir().is_some_and(|h| h == root);
    let mut b = WalkBuilder::new(root);
    b.hidden(false)
        .parents(true)
        .ignore(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        // .gitignore applies outside git repositories too.
        .require_git(false)
        .follow_links(false)
        .filter_entry(move |e| {
            let name = e.file_name();
            name != ".git" && !(home && e.depth() == 1 && name == "Library") && keep(e)
        });
    b
}

/// What the walk lists: regular files, and symlinks that lead to one; not
/// FIFOs, sockets or devices, which could block whoever opens them. Its
/// path relative to `root`, which must be UTF-8 to be opened by name
/// again.
fn listable<'a>(entry: &'a ignore::DirEntry, root: &Path) -> Option<&'a str> {
    let kind = entry.file_type()?;
    if !kind.is_file() && !(kind.is_symlink() && std::fs::metadata(entry.path()).is_ok_and(|m| m.is_file())) {
        return None;
    }
    entry.path().strip_prefix(root).ok().and_then(Path::to_str).filter(|rel| !rel.is_empty())
}

/// Those of `files` (relative to `root`) that the walk of `root` lists, in
/// their order: it reads only the directories on their way.
fn listed_among(root: &Path, files: &[String], cancel: &AtomicBool) -> Vec<String> {
    let wanted: HashSet<String> = files.iter().cloned().collect();
    let mut dirs: HashSet<String> = HashSet::new();
    for f in files {
        let mut p = f.as_str();
        while let Some(i) = p.rfind('/') {
            p = &p[..i];
            if !dirs.insert(p.to_string()) {
                break;
            }
        }
    }
    let base = root.to_path_buf();
    let keep = move |e: &ignore::DirEntry| {
        e.depth() == 0 || e.path().strip_prefix(&base).ok().and_then(Path::to_str).is_some_and(|rel| dirs.contains(rel) || wanted.contains(rel))
    };
    let mut listed = HashSet::new();
    for entry in walker_keeping(root, keep).build() {
        if cancel.load(Atomic::Relaxed) {
            return Vec::new();
        }
        if let Ok(entry) = entry
            && let Some(rel) = listable(&entry, root)
        {
            listed.insert(rel.to_string());
        }
    }
    let mut out = Vec::new();
    for f in files {
        if listed.remove(f) {
            out.push(f.clone());
        }
    }
    out
}

fn walk(root: &Path, shared: &Arc<Shared>, wake: &Arc<dyn Fn() + Send + Sync>, skip: &HashSet<String>) {
    let walker = walker(root).build_parallel();
    walker.run(|| {
        let mut batch = Batch { paths: Vec::new(), shared: shared.clone(), wake: wake.clone() };
        Box::new(move |entry| {
            if batch.shared.cancel.load(Atomic::Relaxed) {
                return WalkState::Quit;
            }
            let Ok(entry) = entry else {
                return WalkState::Continue;
            };
            let Some(rel) = listable(&entry, root) else {
                return WalkState::Continue;
            };
            // Listed first already.
            if !skip.is_empty() && skip.contains(rel) {
                batch.shared.walked.lock().unwrap().push(rel.to_owned());
                return WalkState::Continue;
            }
            batch.paths.push(rel.to_owned());
            let n = batch.shared.count.fetch_add(1, Atomic::Relaxed) + 1;
            // Small batches at first, so the list fills at once.
            let size = if n < 2048 { 32 } else { 1024 };
            if batch.paths.len() >= size {
                batch.flush();
            }
            if n >= MAX_FILES {
                batch.shared.capped.store(true, Atomic::Release);
                batch.shared.cancel.store(true, Atomic::Relaxed);
                return WalkState::Quit;
            }
            WalkState::Continue
        })
    });
}
