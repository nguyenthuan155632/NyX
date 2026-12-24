use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;

/// What is at a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    Missing,
}

/// A path found to exist, to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    pub dir: bool,
    pub line: Option<usize>,
    pub col: Option<usize>,
    /// The characters to underline.
    pub range: Range<usize>,
}

/// How many lookups may wait on the file system at once; more are put
/// off until one returns.
pub(super) const MAX_BUSY: usize = 4;

/// A lookup that has not answered after this long is taken for hung (a
/// volume whose server is gone): it no longer counts among the busy ones,
/// and the volume it waits on (the path, on the system's own volume) is
/// not asked about again until it answers.
const HUNG: Duration = Duration::from_secs(3);

/// Most hung lookups let be; past it no more are started.
const MAX_HUNG: usize = 8;

/// The mount point a path is on and whether it is local.
type MountOf = Arc<dyn Fn(&Path) -> Option<(PathBuf, bool)> + Send + Sync>;
/// What is at a path, its last component not followed, asked of the file
/// system.
type Lstat = Arc<dyn Fn(&Path) -> Meta + Send + Sync>;

/// What `lstat` finds at a path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Meta {
    Missing,
    File,
    Dir,
    /// A symbolic link to this.
    Link(PathBuf),
}

/// Told each path about to be asked about, with its mount: whether it may be.
type Ask<'a> = &'a mut dyn FnMut(&Path, Option<&(PathBuf, bool)>) -> bool;

/// Most symbolic links followed for one path.
const MAX_LINKS: usize = 32;

/// Results of lookups for one line of text in one directory.
#[derive(Default)]
pub(super) struct Known {
    generation: u64,
    kinds: HashMap<PathBuf, Kind>,
    /// The root of the git repository the directory is in, once known.
    pub(super) root: Option<Option<PathBuf>>,
}

/// Lookups under way.
#[derive(Default)]
pub(super) struct Lookups {
    next: u64,
    pub(super) running: HashMap<u64, Running>,
    /// Mount points a lookup hangs on, and paths on the system's own
    /// volume whose lookup hangs: nothing under them is asked about.
    pub(super) hung: Vec<PathBuf>,
}

pub(super) struct Running {
    started: Instant,
    /// What is disabled if it hangs: the mount point of the path it asks
    /// about, or the path itself on the system's own volume.
    key: Option<PathBuf>,
    hung: bool,
}

impl Lookups {
    /// Takes lookups running for longer than `hung_after` for hung, and
    /// counts those still busy and those hung.
    fn sweep(&mut self, now: Instant, hung_after: Duration) -> (usize, usize) {
        let (mut busy, mut hung) = (0, 0);
        for r in self.running.values_mut() {
            if !r.hung && now.saturating_duration_since(r.started) >= hung_after {
                r.hung = true;
                if let Some(m) = &r.key
                    && !self.hung.contains(m)
                {
                    self.hung.push(m.clone());
                }
            }
            if r.hung {
                hung += 1;
            } else {
                busy += 1;
            }
        }
        (busy, hung)
    }

    /// Lookup `id` is done: a volume it hung on answers again.
    fn done(&mut self, id: u64) {
        if let Some(r) = self.running.remove(&id)
            && r.hung
            && let Some(m) = r.key
        {
            self.hung.retain(|h| *h != m);
        }
    }
}

/// Whether paths exist, asked on threads of their own: the answer for a
/// line under the pointer comes back as `wake` is called, and is kept
/// while the pointer stays on that line (with the same directory), so
/// moving over it asks nothing more. Paths on volumes that are not local
/// are not asked about, also through a symbolic link: a stat there can
/// block for good.
pub struct Prober {
    key: Option<(Vec<char>, Option<PathBuf>)>,
    generation: u64,
    pub(super) known: Arc<Mutex<Known>>,
    asked: HashSet<PathBuf>,
    asked_root: bool,
    pub(super) lookups: Arc<Mutex<Lookups>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    home: Option<PathBuf>,
    pub(super) mount_of: MountOf,
    pub(super) lstat: Lstat,
    pub(super) hung_after: Duration,
}

pub(super) fn lstat(path: &Path) -> Meta {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => std::fs::read_link(path).map_or(Meta::Missing, Meta::Link),
        Ok(m) if m.is_dir() => Meta::Dir,
        Ok(_) => Meta::File,
        Err(_) => Meta::Missing,
    }
}

/// The mount points of the system's own volumes: a hang there disables the
/// path, not the volume (every user file is on it).
fn system_volume(mount: &Path) -> bool {
    mount == Path::new("/") || mount == Path::new("/System/Volumes/Data")
}

/// What is at absolute `path`, found one component at a time with its
/// symbolic links followed, so that the volume each component is on is
/// known before it is asked about: `ask` is told each path about to be
/// asked about with its mount, and says whether it may be. `seen` keeps
/// what was learnt for the next path.
pub(super) fn walk(
    path: &Path,
    mount_of: &dyn Fn(&Path) -> Option<(PathBuf, bool)>,
    lstat: &dyn Fn(&Path) -> Meta,
    ask: Ask,
    seen: &mut HashMap<PathBuf, Meta>,
) -> Kind {
    use std::path::Component;
    if !path.is_absolute() {
        return Kind::Missing;
    }
    let mut todo: Vec<std::ffi::OsString> = Vec::new();
    let push = |todo: &mut Vec<std::ffi::OsString>, p: &Path| {
        for c in p.components().rev() {
            match c {
                Component::Normal(n) => todo.push(n.to_os_string()),
                Component::ParentDir => todo.push("..".into()),
                Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
            }
        }
    };
    push(&mut todo, path);
    let mut real = PathBuf::from("/");
    let mut kind = Kind::Dir;
    let mut links = 0;
    while let Some(name) = todo.pop() {
        if kind != Kind::Dir {
            return Kind::Missing;
        }
        if name == ".." {
            real.pop();
            continue;
        }
        let next = real.join(&name);
        let meta = match seen.get(&next) {
            Some(m) => m.clone(),
            None => {
                let mount = mount_of(&next);
                if mount.as_ref().is_some_and(|(_, local)| !local) || !ask(&next, mount.as_ref()) {
                    return Kind::Missing;
                }
                let m = lstat(&next);
                seen.insert(next.clone(), m.clone());
                m
            }
        };
        match meta {
            Meta::Missing => return Kind::Missing,
            Meta::File => kind = Kind::File,
            Meta::Dir => kind = Kind::Dir,
            Meta::Link(target) => {
                links += 1;
                if links > MAX_LINKS {
                    return Kind::Missing;
                }
                if target.is_absolute() {
                    real = PathBuf::from("/");
                }
                push(&mut todo, &target);
                continue;
            }
        }
        real = next;
    }
    kind
}

impl Prober {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Prober {
            key: None,
            generation: 0,
            known: Arc::default(),
            asked: HashSet::new(),
            asked_root: false,
            lookups: Arc::default(),
            wake: Arc::new(wake),
            home: dirs::home_dir(),
            mount_of: Arc::new(crate::git::mount_of),
            lstat: Arc::new(lstat),
            hung_after: HUNG,
        }
    }

    /// Forget what was learnt (⌘ was let go).
    pub fn forget(&mut self) {
        if self.key.is_some() {
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.key = None;
        self.asked.clear();
        self.asked_root = false;
        self.generation += 1;
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        known.generation = self.generation;
        known.kinds.clear();
        known.root = None;
    }

    /// The path under character `at` of `text`, a line of a pane in `cwd`,
    /// if it is known to exist. `None` too while that is not known yet:
    /// it is asked, and `wake` called once the answer is in. A relative
    /// path not in `cwd` is looked for in the root of its git repository
    /// too, when it is named from there (`a/x` of `git diff`, or a line of
    /// a diff or of `--stat`).
    pub fn find(&mut self, text: &[char], at: usize, cwd: Option<&Path>) -> Option<Target> {
        if self.key.as_ref().is_none_or(|(t, d)| t != text || d.as_deref() != cwd) {
            self.reset();
            self.key = Some((text.to_vec(), cwd.map(Path::to_path_buf)));
        }
        let mut ask = Vec::new();
        let mut ask_root = false;
        let mut found = None;
        // A likelier candidate not known yet comes first: wait for it.
        let mut waiting = false;
        let diff = diff_like(text);
        {
            let known = self.known.lock().unwrap_or_else(|e| e.into_inner());
            'candidates: for c in candidates(text, at) {
                let mut paths: Vec<PathBuf> = resolve(&c.path, cwd, self.home.as_deref()).into_iter().collect();
                let relative = !c.path.starts_with('~') && Path::new(&c.path).is_relative() && (c.root_relative || diff);
                if relative && let Some(cwd) = cwd {
                    match &known.root {
                        Some(Some(root)) if root != cwd => paths.push(root.join(&c.path)),
                        Some(_) => {}
                        None => ask_root = true,
                    }
                }
                for path in paths {
                    match known.kinds.get(&path) {
                        Some(Kind::Missing) => {}
                        Some(&kind) => {
                            if !waiting {
                                found = Some(Target { path, dir: kind == Kind::Dir, line: c.line, col: c.col, range: c.range });
                            }
                            break 'candidates;
                        }
                        None => {
                            waiting = true;
                            if !self.asked.contains(&path) {
                                ask.push(path);
                            }
                        }
                    }
                }
                // Not looked for in the repository's root yet.
                waiting |= relative && cwd.is_some() && known.root.is_none();
            }
        }
        let root_of = (ask_root && !self.asked_root).then(|| cwd.map(Path::to_path_buf)).flatten();
        if !ask.is_empty() || root_of.is_some() {
            self.ask(ask, root_of);
        }
        found
    }

    fn ask(&mut self, paths: Vec<PathBuf>, root_of: Option<PathBuf>) {
        let now = Instant::now();
        let id = {
            let mut lookups = self.lookups.lock().unwrap_or_else(|e| e.into_inner());
            let (busy, hung) = lookups.sweep(now, self.hung_after);
            if busy >= MAX_BUSY || hung >= MAX_HUNG {
                return;
            }
            let id = lookups.next;
            lookups.next += 1;
            lookups.running.insert(id, Running { started: now, key: None, hung: false });
            id
        };
        self.asked.extend(paths.iter().cloned());
        self.asked_root |= root_of.is_some();
        let (known, lookups, wake, generation) = (self.known.clone(), self.lookups.clone(), self.wake.clone(), self.generation);
        let (mount_of, lstat, home) = (self.mount_of.clone(), self.lstat.clone(), self.home.clone());
        let spawned = std::thread::Builder::new().name("nyx-paths".into()).spawn(move || {
            // Each path asked about: not under what a lookup hangs on, and
            // what this one would hang on is noted.
            let mut ask = |path: &Path, mount: Option<&(PathBuf, bool)>| -> bool {
                let mut l = lookups.lock().unwrap_or_else(|e| e.into_inner());
                if l.hung.iter().any(|h| path.starts_with(h)) {
                    return false;
                }
                let key = match mount {
                    Some((at, _)) if !system_volume(at) => at.clone(),
                    _ => path.to_path_buf(),
                };
                if let Some(r) = l.running.get_mut(&id) {
                    r.key = Some(key);
                }
                true
            };
            let mut seen = HashMap::new();
            let mut look = |path: &Path| walk(path, &*mount_of, &*lstat, &mut ask, &mut seen);
            if let Some(dir) = root_of {
                // Not the home directory or above: a dotfiles repository
                // there is no project.
                let root = dir
                    .ancestors()
                    .take_while(|d| home.as_deref().is_none_or(|h| !h.starts_with(d)))
                    .find(|d| look(&d.join(".git")) != Kind::Missing)
                    .map(Path::to_path_buf);
                let mut known = known.lock().unwrap_or_else(|e| e.into_inner());
                if known.generation == generation {
                    known.root = Some(root);
                }
            }
            for path in paths {
                let kind = look(&path);
                let mut known = known.lock().unwrap_or_else(|e| e.into_inner());
                if known.generation != generation {
                    break;
                }
                known.kinds.insert(path, kind);
            }
            lookups.lock().unwrap_or_else(|e| e.into_inner()).done(id);
            wake();
        });
        if spawned.is_err() {
            self.lookups.lock().unwrap_or_else(|e| e.into_inner()).done(id);
        }
    }
}

/// The existing file or directory named in the text at `point` of
/// `term` (a pane in `cwd`), as far as `prober` knows yet, and its first
/// and last cells. The logical line is read whole, so a path the terminal
/// wrapped onto the next row is found whole too.
pub fn link_at(
    prober: &mut Prober,
    term: &nyx_vt::Terminal,
    point: nyx_vt::Point,
    cwd: Option<&Path>,
) -> Option<(Target, nyx_vt::Point, nyx_vt::Point)> {
    let (chars, at) = term.line_chars(point)?;
    let text: Vec<char> = chars.iter().map(|c| c.0).collect();
    // A guard against a panic in the parser: no link rather than no app.
    let target = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| prober.find(&text, at, cwd))).ok()??;
    let start = chars.get(target.range.start)?.1;
    let end = chars.get(target.range.end.checked_sub(1)?)?.1;
    Some((target, start, end))
}
