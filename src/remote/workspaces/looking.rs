//! What is in the folders with projects. A disk that sleeps, a network that is gone or a
//! question of macOS on the screen can hold up whoever lists a folder, for as long as it
//! likes: so each is looked at on a thread of its own, for which nobody waits too long, and
//! of which there is never a second one for the same folder.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::os::macos::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::{OUTSIDE, Parent, allowed};
use crate::remote::sessions::FOLDERS;

/// How long folders may take to say what is in them, all together.
const WAITS: Duration = Duration::from_secs(2);
/// Most of them that are looked at at once, those that never answer among them.
const AT_ONCE: usize = 64;
/// Most names that are read in one: more is no folder of projects.
const NAMES: usize = 20_000;
/// The flag of a folder that the Finder does not show.
const HIDDEN: u32 = 0x8000;

const MISSING: &str = "there is no such folder on the Mac, and NyX does not make one";
const NO_FOLDER: &str = "this is not a folder";
const CLOSED: &str = "NyX may not look into this folder: the settings of macOS or of the folder do not let it";
const SLOW: &str = "this folder does not answer: see whether the Mac shows a question about it, then try again";
const BROKEN: &str = "NyX cannot read this folder";

/// What was found in a folder.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    /// Where it is, without links.
    pub real: PathBuf,
    /// The folders in it, sorted for a person.
    pub names: Vec<std::ffi::OsString>,
    /// There are more than that.
    pub more: bool,
}

/// That, or why not, in words for the person.
pub type Seen = Result<Arc<Found>, &'static str>;

/// A look that is under way: what came of it, once it did.
#[derive(Default)]
struct Look {
    seen: Mutex<Option<Seen>>,
    done: Condvar,
}

#[derive(Clone, Default)]
pub struct Looking(Arc<Mutex<HashMap<Parent, Arc<Look>>>>);

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Looking {
    /// What is in each of `parents`, in their order. `home` is that of the person.
    pub fn look(&self, parents: &[Parent], home: &Path) -> Vec<Seen> {
        self.look_with(parents, WAITS, |parent| {
            let (parent, home) = (parent.clone(), home.to_path_buf());
            move || find(&parent, &home)
        })
    }

    fn look_with<W: FnOnce() -> Seen + Send + 'static>(&self, parents: &[Parent], waits: Duration, work: impl Fn(&Parent) -> W) -> Vec<Seen> {
        let until = Instant::now() + waits;
        let looks: Vec<Option<Arc<Look>>> = parents.iter().map(|parent| self.begin(parent, work(parent))).collect();
        looks.into_iter().map(|look| look.map_or(Err(SLOW), |look| look.wait(until))).collect()
    }

    /// The look at `parent` that is under way, or a new one with `work`.
    fn begin(&self, parent: &Parent, work: impl FnOnce() -> Seen + Send + 'static) -> Option<Arc<Look>> {
        let mut all = lock(&self.0);
        if let Some(look) = all.get(parent) {
            return Some(look.clone());
        }
        if all.len() >= AT_ONCE {
            return None;
        }
        let look = Arc::new(Look::default());
        let (ends, over, key) = (look.clone(), self.clone(), parent.clone());
        let thread = std::thread::Builder::new().name("remote folders".into()).spawn(move || {
            let seen = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(Err(BROKEN));
            lock(&over.0).remove(&key);
            *lock(&ends.seen) = Some(seen);
            ends.done.notify_all();
        });
        thread.ok()?;
        all.insert(parent.clone(), look.clone());
        Some(look)
    }
}

impl Look {
    fn wait(&self, until: Instant) -> Seen {
        let left = until.saturating_duration_since(Instant::now());
        let (seen, _) = self.done.wait_timeout_while(lock(&self.seen), left, |seen| seen.is_none()).unwrap_or_else(PoisonError::into_inner);
        seen.clone().unwrap_or(Err(SLOW))
    }
}

fn why(error: &std::io::Error) -> &'static str {
    match error.kind() {
        ErrorKind::NotFound => MISSING,
        ErrorKind::PermissionDenied => CLOSED,
        ErrorKind::NotADirectory => NO_FOLDER,
        _ => BROKEN,
    }
}

/// Looks at `parent`, and into it only when it is where it may be.
fn find(parent: &Parent, home: &Path) -> Seen {
    let real = parent.path.canonicalize().map_err(|error| why(&error))?;
    if parent.phone && !allowed(&real, home) && !home.canonicalize().is_ok_and(|home| allowed(&real, &home)) {
        return Err(OUTSIDE);
    }
    if !std::fs::metadata(&real).map_err(|error| why(&error))?.is_dir() {
        return Err(NO_FOLDER);
    }
    // Written into a file and sent to phones: so it has to be text.
    if real.to_str().is_none() {
        return Err(BROKEN);
    }
    let (mut names, mut more) = (Vec::new(), false);
    for (n, entry) in std::fs::read_dir(&real).map_err(|error| why(&error))?.enumerate() {
        if n == NAMES {
            more = true;
            break;
        }
        let Ok(entry) = entry else { continue };
        let name = entry.file_name();
        // Of a link this says that it is one, not what it leads to.
        let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if is_folder && name.to_str().is_some_and(|name| !name.starts_with('.')) && entry.metadata().is_ok_and(|meta| meta.st_flags() & HIDDEN == 0) {
            names.push(name);
        }
    }
    names.sort_by_cached_key(|name| (name.to_string_lossy().to_lowercase(), name.clone()));
    more |= names.len() > FOLDERS;
    names.truncate(FOLDERS);
    Ok(Arc::new(Found { real, names, more }))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use super::*;

    fn parent(path: &str) -> Parent {
        Parent { path: path.into(), phone: false }
    }

    fn found(path: &str) -> Seen {
        Ok(Arc::new(Found { real: path.into(), names: Vec::new(), more: false }))
    }

    /// A folder of a server that is gone: nobody waits for it, and nobody asks it twice.
    #[test]
    fn a_folder_that_does_not_answer_holds_up_nobody() {
        let (looking, begun) = (Looking::default(), Arc::new(AtomicUsize::new(0)));
        let (answer, waits) = mpsc::channel::<()>();
        let waits = Arc::new(Mutex::new(waits));
        let look = || {
            looking.look_with(&[parent("/gone"), parent("/here")], Duration::from_millis(300), |parent| {
                let (path, begun, waits) = (parent.path.clone(), begun.clone(), waits.clone());
                move || {
                    if path == Path::new("/gone") {
                        begun.fetch_add(1, Ordering::SeqCst);
                        let _ = lock(&waits).recv();
                    }
                    found(path.to_str().unwrap())
                }
            })
        };
        for _ in 0..3 {
            assert_eq!(look(), [Err(SLOW), found("/here")]);
        }
        assert_eq!(begun.load(Ordering::SeqCst), 1);
        // It is there again.
        answer.send(()).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while !lock(&looking.0).is_empty() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        answer.send(()).unwrap();
        assert_eq!(look(), [found("/gone"), found("/here")]);
    }

    #[test]
    fn there_are_not_more_looks_than_may_be() {
        let looking = Looking::default();
        let all: Vec<Parent> = (0..AT_ONCE + 1).map(|n| parent(&n.to_string())).collect();
        let (answer, waits) = mpsc::channel::<()>();
        let waits = Arc::new(Mutex::new(waits));
        let seen = looking.look_with(&all, Duration::from_millis(50), |_| {
            let waits = waits.clone();
            move || {
                let _ = lock(&waits).recv();
                found("/")
            }
        });
        assert!(seen.iter().all(|seen| *seen == Err(SLOW)));
        assert_eq!(lock(&looking.0).len(), AT_ONCE);
        drop(answer);
    }
}
