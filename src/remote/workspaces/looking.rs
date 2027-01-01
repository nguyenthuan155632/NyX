//! What is in the folders with projects, and whether the folders that are open are there. No
//! disk is trusted to answer (see `looks`): what does not within [`WAITS`] is passed over,
//! and nobody asks it a second time meanwhile.

use std::io::ErrorKind;
use std::os::macos::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::looks::{self, Look, Looks};
use super::{OUTSIDE, Parent, allowed};
use crate::remote::sessions::FOLDERS;

/// How long folders may take to say what is in them, all together.
const WAITS: Duration = Duration::from_secs(2);
/// Most folders with projects that are looked at at once, those that never answer among
/// them, and most that are open.
const AT_ONCE: usize = 64;
/// Most that phones want to add. Nobody knows yet whether these answer, so they have no part
/// in the room of those that are in the list.
const ASKED: usize = 8;
/// Most names that are read in one: more is no folder of projects.
const NAMES: usize = 20_000;
/// The flag of a folder that the Finder does not show.
const HIDDEN: u32 = 0x8000;

const MISSING: &str = "there is no such folder on the Mac, and NyX does not make one";
const NO_FOLDER: &str = "this is not a folder";
const CLOSED: &str = "NyX may not look into this folder: the settings of macOS or of the folder do not let it";
pub const SLOW: &str = "this folder does not answer: see whether the Mac shows a question about it, then try again";
pub const BROKEN: &str = "NyX cannot read this folder";
const CROWD: &str = "NyX still waits for other folders that do not answer: try again later";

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
pub type Seen = looks::Seen<Found>;

/// A folder that is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stands {
    /// As the pane calls it.
    pub path: PathBuf,
    /// Where it is, without links.
    pub real: PathBuf,
}

/// An open folder and the top of its repository, as far as they are there.
pub type Around = looks::Seen<Vec<Stands>>;

pub struct Looking {
    parents: Looks<Parent, Found>,
    asked: Looks<Parent, Found>,
    open: Looks<PathBuf, Vec<Stands>>,
    waits: Duration,
}

impl Default for Looking {
    fn default() -> Self {
        Self { parents: Looks::new(AT_ONCE), asked: Looks::new(ASKED), open: Looks::new(AT_ONCE), waits: WAITS }
    }
}

fn came<T>(look: Option<Arc<Look<T>>>, until: Instant) -> looks::Seen<T> {
    look.map_or(Err(SLOW), |look| look.wait(until))
}

impl Looking {
    /// What is in each of `parents`, and what there is of each of the `open` folders, in
    /// their order. `home` is that of the person.
    pub fn look(&self, parents: &[Parent], open: &[PathBuf], home: &Path) -> (Vec<Seen>, Vec<Around>) {
        let until = Instant::now() + self.waits;
        let parents = self.begin(parents, home);
        // More than there is room for may be open, so these wait for each other.
        let open: Vec<_> = open.iter().map(|folder| {
            let path = folder.clone();
            self.open.begin(folder, until, move || around(&path))
        }).collect();
        (parents.into_iter().map(|look| came(look, until)).collect(), open.into_iter().map(|look| came(look, until)).collect())
    }

    /// What is in `new`, which a phone wants to add to `parents`, and in each of these.
    pub fn look_at_new(&self, new: &Parent, parents: &[Parent], home: &Path) -> (Seen, Vec<Seen>) {
        let until = Instant::now() + self.waits;
        let (path, of) = (new.clone(), home.to_path_buf());
        let Some(new) = self.ask(new, move || find(&path, &of)) else { return (Err(CROWD), Vec::new()) };
        let parents = self.begin(parents, home);
        (new.wait(until), parents.into_iter().map(|look| came(look, until)).collect())
    }

    fn ask(&self, new: &Parent, work: impl FnOnce() -> Seen + Send + 'static) -> Option<Arc<Look<Found>>> {
        self.asked.begin(new, Instant::now(), work)
    }

    fn begin(&self, parents: &[Parent], home: &Path) -> Vec<Option<Arc<Look<Found>>>> {
        let begin = |parent: &Parent| {
            let (path, home) = (parent.clone(), home.to_path_buf());
            self.parents.begin(parent, Instant::now(), move || find(&path, &home))
        };
        parents.iter().map(begin).collect()
    }
}

/// `folder`, which is open, and the top of its repository.
fn around(folder: &Path) -> Around {
    let both = [Some(folder.to_path_buf()), crate::gitpanel::root_of(folder)].into_iter().flatten();
    let stands = both.filter(|path| path.is_dir()).filter_map(|path| Some(Stands { real: path.canonicalize().ok()?, path }));
    Ok(Arc::new(stands.collect()))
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
impl Looking {
    /// Makes the disks of these folders hang until what is returned is dropped, and nobody
    /// wait for them as long as else: `asked` are those that phones want to add.
    pub fn hang(&mut self, parents: &[Parent], asked: &[Parent], open: &[PathBuf]) -> std::sync::mpsc::Sender<()> {
        self.waits = Duration::from_secs(1);
        let (ends, hangs) = std::sync::mpsc::channel();
        let hangs = Arc::new(std::sync::Mutex::new(hangs));
        let hang = || {
            let hangs = hangs.clone();
            move || drop(hangs.lock().map(|hangs| hangs.recv()))
        };
        for parent in parents {
            let hang = hang();
            self.parents.begin(parent, Instant::now(), move || {
                hang();
                Err(BROKEN)
            });
        }
        for new in asked {
            let hang = hang();
            self.ask(new, move || {
                hang();
                Err(BROKEN)
            });
        }
        for folder in open {
            let hang = hang();
            self.open.begin(folder, Instant::now(), move || {
                hang();
                Err(BROKEN)
            });
        }
        ends
    }
}
