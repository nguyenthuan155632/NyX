//! What NyX remembers of web pages between runs, together: the history, the
//! bookmarks, the downloads, what was settled for each site, and where each web pane was
//! (its back/forward list and scroll, as WebKit gives them, a file each in
//! web-state). All of it is in NyX's data folder.
//!
//! Several NyX can run, and the files are written whole: only the one that
//! owns the session writes them. Another reads them and keeps its changes to
//! itself.

mod writer;

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::bookmarks::{self, Bookmarks, Io};
use crate::files::write;
use crate::sitesettings::Sites;
use crate::webdownloads::Downloads;
use crate::webhistory::History;
use writer::{Writer, Written};

/// How long after a change the files are written: a page visited is mostly
/// followed by its title, and by another page.
const DELAY: Duration = Duration::from_secs(4);
/// How long NyX waits for the history to be written, at quit and when it is
/// cleared. That takes milliseconds; a disk that hangs is not waited for.
pub const WAITS: Duration = Duration::from_secs(5);
/// A page can put as much as it likes in its state; more is not kept.
const MOST_STATE: u64 = 8 << 20;

#[derive(Debug, Default)]
pub struct WebStores {
    pub history: History,
    pub bookmarks: Bookmarks,
    pub sites: Sites,
    pub downloads: Downloads,
    /// Where they are written; `None`: nowhere.
    dir: Option<PathBuf>,
    /// The files are there, and another NyX writes them.
    guest: bool,
    /// Writes the history there.
    writer: Option<Writer>,
    /// Counts the changes of the history, the bookmarks and the downloads,
    /// for the lists made of them.
    rev: u64,
    unsaved: Unsaved,
    due: Option<Instant>,
    /// What the person is to be told.
    says: Option<String>,
    io: Io,
}

/// The files that are behind (of the history the writer knows).
#[derive(Debug, Default)]
struct Unsaved {
    bookmarks: bool,
    /// The person was not told yet that they are.
    untold: bool,
    sites: bool,
    downloads: bool,
}

impl WebStores {
    /// What is in `dir`. `owner`: this NyX may write there.
    pub fn load(dir: Option<PathBuf>, owner: bool) -> WebStores {
        WebStores::load_with(dir, owner, Io::default())
    }

    fn load_with(dir: Option<PathBuf>, owner: bool, io: Io) -> WebStores {
        let Some(dir) = dir else {
            return WebStores::default();
        };
        let marks = dir.join(BOOKMARKS);
        // Loading may set a broken file aside, which is a change too.
        let (bookmarks, read) = if owner { Bookmarks::load(&marks, &io) } else { (Bookmarks::glance(&marks), Ok(())) };
        WebStores {
            history: History::load(&dir.join(HISTORY)),
            bookmarks,
            sites: Sites::load(&dir.join(SITES)),
            downloads: Downloads::load(&dir.join(DOWNLOADS)),
            writer: owner.then(|| Writer::new(dir.join(HISTORY), writer::Io::default())),
            dir: owner.then_some(dir),
            guest: !owner,
            says: read.err().map(|err| {
                eprintln!("nyx: cannot load the bookmarks: {err}");
                not_saved(&err)
            }),
            io,
            ..WebStores::default()
        }
    }

    /// The history changed.
    pub fn visited(&mut self, now: Instant) {
        self.rev += 1;
        self.wait(now);
    }

    pub fn bookmarked(&mut self, now: Instant) {
        self.rev += 1;
        (self.unsaved.bookmarks, self.unsaved.untold) = (true, true);
        self.wait(now);
    }

    /// The list of downloads changed.
    pub fn downloaded(&mut self, now: Instant) {
        self.rev += 1;
        self.unsaved.downloads = true;
        self.wait(now);
    }

    /// The lists are to be made again, though nothing of these changed: a
    /// file one names is gone.
    pub fn look_again(&mut self) {
        self.rev += 1;
    }

    /// A site's settings changed.
    pub fn settled(&mut self, now: Instant) {
        self.unsaved.sites = true;
        self.wait(now);
    }

    fn wait(&mut self, now: Instant) {
        // Counted from the first change: one page after another must not
        // put it off for ever.
        if self.dir.is_some() && self.due.is_none() {
            self.due = Some(now + DELAY);
        }
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// What the person is to be told, once.
    pub fn says(&mut self) -> Option<String> {
        self.says.take()
    }

    /// When `save` is due.
    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// Writes what changed, and has the history written by a thread. What
    /// cannot be written is tried again after the next change.
    pub fn save(&mut self) {
        self.due = None;
        let Some(dir) = &self.dir else {
            return;
        };
        if let Some(writer) = &self.writer {
            writer.save(&self.history);
        }
        let told = |what: &str, done: std::io::Result<()>| match done {
            Ok(()) => true,
            Err(err) => {
                eprintln!("nyx: cannot save {what}: {err}");
                false
            }
        };
        let mut says = Vec::new();
        if self.unsaved.bookmarks {
            let held = self.bookmarks.held();
            let done = self.bookmarks.save(&dir.join(BOOKMARKS), &self.io);
            if held && !self.bookmarks.held() {
                // Those of the file came to those added here.
                self.rev += 1;
                let count = self.bookmarks.list().len();
                if count > bookmarks::CAP {
                    says.push(format!("You have {count} bookmarks, and there is room for {}: all are kept, but no more are added", bookmarks::CAP));
                }
            }
            // Once for each change, not with each page visited after it.
            if let Err(err) = &done
                && std::mem::take(&mut self.unsaved.untold)
            {
                says.push(not_saved(err));
            }
            self.unsaved.bookmarks = !told("the bookmarks", done);
        }
        if self.unsaved.sites {
            self.unsaved.sites = !told("the settings of web sites", self.sites.save(&dir.join(SITES)));
        }
        if self.unsaved.downloads {
            self.unsaved.downloads = !told("the list of downloads", self.downloads.save(&dir.join(DOWNLOADS)));
        }
        for what in says {
            self.tell(what);
        }
    }

    /// `save`, and waits until the history is written too, for `most` at the
    /// longest, and tells what became of it. Where nothing is written that is
    /// `Saved`.
    pub fn save_now(&mut self, most: Duration) -> Written {
        self.save();
        let written = self.writer.as_ref().map_or(Written::Saved, |w| w.save_now(&self.history, most));
        if written == Written::TimedOut {
            eprintln!("nyx: cannot save the web history: {TOO_LONG}");
        }
        written
    }

    /// Forgets the pages visited, here and on disk. Whoever clears them wants
    /// them gone: when they are not gone from the disk the person is told, and
    /// it is tried again soon, with each change and at quit.
    pub fn clear_history(&mut self, now: Instant, most: Duration) {
        self.history.clear();
        self.visited(now);
        if self.guest {
            return self.tell("The history is cleared in this NyX only: the one opened first keeps it".into());
        }
        // Not in a while: it is to be gone now, and an older history that is
        // being written must not come after it.
        let why = match self.save_now(most) {
            Written::Saved => return,
            // A full disk takes no new file, but the old one can go.
            Written::Failed(why) => match self.dir.as_ref().map(|dir| std::fs::remove_file(dir.join(HISTORY))) {
                Some(Err(err)) if err.kind() != std::io::ErrorKind::NotFound => why,
                _ => return,
            },
            Written::TimedOut => TOO_LONG.into(),
        };
        self.wait(now);
        self.tell(format!("Your history is not cleared on disk yet: {why}"));
    }

    fn tell(&mut self, what: String) {
        self.says = Some(match self.says.take() {
            Some(before) => format!("{before}. {what}"),
            None => what,
        });
    }

    /// Where the web pane `key` was, as `keep_state` wrote it.
    pub fn state(&self, key: &str) -> Option<Vec<u8>> {
        let path = self.state_path(key)?;
        std::fs::metadata(&path).ok().filter(|m| m.is_file() && m.len() <= MOST_STATE)?;
        std::fs::read(path).ok()
    }

    /// Brings the file of the web pane `key` up to `state`, where its page is
    /// now. `None`: it cannot tell, so what was kept says where it no longer
    /// is, unless it only crashed there (`dead`). `disk` changes only with the
    /// file: what fails is done the next time.
    pub fn keep_state(&self, key: &str, state: Option<&[u8]>, dead: bool, disk: &mut OnDisk) {
        let Some(path) = self.state_path(key) else {
            return;
        };
        // One that is too big is not kept, nor is the one before it.
        if let Some(bytes) = state.filter(|b| b.len() as u64 <= MOST_STATE) {
            let now = OnDisk::State(hash(bytes));
            if *disk != now {
                match write(&path, bytes) {
                    Ok(()) => *disk = now,
                    Err(err) => eprintln!("nyx: cannot save where a web page was: {err}"),
                }
            }
            return;
        }
        let remove = match disk {
            OnDisk::Unknown => state.is_some(),
            OnDisk::State(_) => state.is_some() || !dead,
            OnDisk::Stale => true,
            OnDisk::Nothing => false,
        };
        if remove {
            *disk = match std::fs::remove_file(&path) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                    eprintln!("nyx: cannot remove where a web page was: {err}");
                    OnDisk::Stale
                }
                _ => OnDisk::Nothing,
            };
        }
    }

    /// Removes the states of all panes but those of `keys`.
    pub fn sweep_states(&self, keys: &HashSet<&str>) {
        let Some(files) = self.dir.as_ref().and_then(|d| std::fs::read_dir(d.join(STATES)).ok()) else {
            return;
        };
        for file in files.flatten() {
            if file.file_name().to_str().is_none_or(|name| !keys.contains(name)) {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }

    fn state_path(&self, key: &str) -> Option<PathBuf> {
        Some(self.dir.as_deref()?.join(STATES).join(Path::new(state_key(key)?)))
    }
}

/// What is on disk of where a web pane was, as far as this run knows: what
/// was done there, not what was tried.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnDisk {
    /// Nothing was done yet: there may be a file of the run before.
    #[default]
    Unknown,
    /// The state with this hash.
    State(u64),
    /// Nothing.
    Nothing,
    /// A state from where the pane no longer is, which could not be removed.
    Stale,
}

fn hash(bytes: &[u8]) -> u64 {
    let mut hash = DefaultHasher::new();
    bytes.hash(&mut hash);
    hash.finish()
}

/// What the person is told of bookmarks that could not be saved, or will not
/// be.
fn not_saved(err: &std::io::Error) -> String {
    format!("Changes to your bookmarks are not saved: {err}")
}

const TOO_LONG: &str = "the disk takes too long";

const HISTORY: &str = "history.json";
const BOOKMARKS: &str = "bookmarks.json";
const DOWNLOADS: &str = "downloads.json";
const SITES: &str = "site-permissions.json";
const STATES: &str = "web-state";

/// `key` when it is one `new_key` makes. It names a file, and comes from the
/// session file, which anyone may have edited.
pub fn state_key(key: &str) -> Option<&str> {
    (key.len() == 32 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))).then_some(key)
}

/// A name for the state of a new web pane, never used before.
pub fn new_key() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let count = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{time:016x}{:08x}{:08x}", std::process::id(), count as u32)
}

#[cfg(test)]
mod save_speed;

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// An empty folder of the test's own.
    fn folder(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-webstores-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn changes_are_written_a_while_after_the_first() {
        let dir = folder("save");
        let mut s = WebStores::load(Some(dir.clone()), true);
        let now = Instant::now();
        assert_eq!(s.due(), None);
        s.history.visit("https://a.test/", "A", 5, false);
        s.visited(now);
        s.bookmarks.toggle("https://b.test/", "B", 6);
        s.bookmarked(now + Duration::from_secs(1));
        s.sites.set_zoom("c.test", 1.5);
        s.settled(now + Duration::from_secs(2));
        s.downloads.add(crate::webdownloads::Record {
            id: 0,
            name: "a.pdf".into(),
            path: "/d/a.pdf".into(),
            host: "a.test".into(),
            size: Some(5),
            time: 7,
            failed: None,
        });
        s.downloaded(now + Duration::from_secs(3));
        assert_eq!((s.due(), s.rev()), (Some(now + DELAY), 3));
        s.save_now(Duration::MAX);
        assert_eq!(s.due(), None);
        for file in [HISTORY, BOOKMARKS, SITES, DOWNLOADS] {
            assert_eq!(mode(&dir.join(file)), 0o600, "{file}: the person's alone");
        }
        let again = WebStores::load(Some(dir.clone()), true);
        assert_eq!(again.history.entries().count(), 1);
        assert!(again.bookmarks.has("https://b.test/"));
        assert_eq!(again.sites.zoom("c.test"), 1.5);
        assert_eq!(again.downloads.filter("").len(), 1);
        // Nothing changed: nothing is written.
        std::fs::remove_file(dir.join(BOOKMARKS)).unwrap();
        s.save();
        assert!(!dir.join(BOOKMARKS).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_guest_reads_and_writes_nothing() {
        let dir = folder("guest");
        let mut owner = WebStores::load(Some(dir.clone()), true);
        owner.history.visit("https://a.test/", "", 5, false);
        owner.save_now(Duration::MAX);
        std::fs::write(dir.join(BOOKMARKS), "not a list").unwrap();
        let key = new_key();
        keep(&owner, &key, b"here");
        let mut guest = WebStores::load(Some(dir.clone()), false);
        assert_eq!(guest.history.entries().count(), 1);
        guest.history.visit("https://b.test/", "", 6, false);
        guest.visited(Instant::now());
        guest.bookmarks.toggle("https://b.test/", "", 6);
        guest.bookmarked(Instant::now());
        guest.downloaded(Instant::now());
        assert_eq!(guest.due(), None);
        assert!(guest.writer.is_none());
        guest.save();
        guest.history.clear();
        guest.save_now(Duration::MAX);
        let mut disk = OnDisk::default();
        guest.keep_state(&new_key(), Some(b"there"), false, &mut disk);
        guest.keep_state(&key, Some(&vec![7; MOST_STATE as usize + 1]), false, &mut disk);
        assert_eq!(disk, OnDisk::Unknown, "nothing was done");
        guest.sweep_states(&HashSet::new());
        assert_eq!(WebStores::load(Some(dir.clone()), false).history.entries().count(), 1);
        assert_eq!(std::fs::read(dir.join(BOOKMARKS)).unwrap(), b"not a list", "not set aside either");
        assert_eq!(owner.state(&key).as_deref(), Some(&b"here"[..]));
        assert_eq!(std::fs::read_dir(dir.join(STATES)).unwrap().count(), 1);
        // Without a folder there is nothing, and nothing goes wrong.
        let mut none = WebStores::load(None, true);
        none.bookmarked(Instant::now());
        none.save();
        assert_eq!(none.state(&key), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn refuses<T>() -> std::io::Result<T> {
        Err(std::io::ErrorKind::PermissionDenied.into())
    }

    /// Adds a bookmark and visits a page, and saves both.
    fn edit(s: &mut WebStores, url: &str) {
        s.bookmarks.toggle(url, "", 1);
        s.bookmarked(Instant::now());
        s.history.visit(url, "", 1, false);
        s.visited(Instant::now());
        s.save_now(Duration::MAX);
    }

    fn marked(s: &WebStores) -> Vec<&str> {
        s.bookmarks.list().iter().map(|b| b.url.as_str()).collect()
    }

    #[test]
    fn bookmarks_that_could_not_be_read_are_never_replaced() {
        let dir = folder("unread");
        let path = dir.join(BOOKMARKS);
        let text = br#"{"bookmarks": [{"url": "https://old.test/"}]}"#;
        std::fs::write(&path, text).unwrap();
        let mut s = WebStores::load_with(Some(dir.clone()), true, Io { read: |_| refuses(), ..Io::default() });
        assert!(s.says().is_some_and(|w| w.starts_with("Changes to your bookmarks are not saved: ")));
        for (n, url) in ["https://a.test/", "https://b.test/"].into_iter().enumerate() {
            edit(&mut s, url);
            assert_eq!(std::fs::read(&path).unwrap(), text);
            assert_eq!(marked(&s).len(), n + 1, "what was added stays, here");
            assert!(s.says().is_some(), "and the person knows");
            assert_eq!(History::load(&dir.join(HISTORY)).entries().count(), n + 1, "the rest is saved");
        }
        // Tried again with whatever is saved next, but told once.
        s.visited(Instant::now());
        s.save();
        assert_eq!((std::fs::read(&path).unwrap(), s.says()), (text.to_vec(), None));
        // It can be read again: nothing is lost, of neither.
        s.io = Io::default();
        let rev = s.rev();
        s.save();
        assert!(s.rev() > rev, "the lists show those of the file too");
        let all = ["https://old.test/", "https://a.test/", "https://b.test/"];
        assert_eq!(marked(&s), all);
        assert_eq!(s.says(), None);
        assert_eq!(marked(&WebStores::load(Some(dir.clone()), true)), all);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bookmarks_that_do_not_fit_beside_those_of_the_file_are_kept_and_told() {
        let dir = folder("many");
        let path = dir.join(BOOKMARKS);
        let old: Vec<_> = (0..bookmarks::CAP).map(|i| serde_json::json!({ "url": format!("https://old.test/{i}") })).collect();
        std::fs::write(&path, serde_json::json!({ "bookmarks": old }).to_string()).unwrap();
        let mut s = WebStores::load_with(Some(dir.clone()), true, Io { read: |_| refuses(), ..Io::default() });
        edit(&mut s, "https://new.test/");
        assert!(s.says().is_some());
        s.io = Io::default();
        s.save();
        assert!(s.says().is_some_and(|w| w.starts_with("You have 5001 bookmarks, and there is room for 5000: all are kept")));
        for s in [&s, &WebStores::load(Some(dir.clone()), true)] {
            assert_eq!(marked(s).len(), bookmarks::CAP + 1);
            assert_eq!(marked(s).last(), Some(&"https://new.test/"));
        }
        // Told once.
        s.bookmarks.remove("https://old.test/0");
        s.bookmarked(Instant::now());
        s.save();
        assert_eq!((s.says(), marked(&s).len()), (None, bookmarks::CAP));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_bookmarks_that_could_not_be_set_aside_are_never_replaced() {
        let dir = folder("stuck");
        let (path, copy) = (dir.join(BOOKMARKS), dir.join("bookmarks.json.broken"));
        std::fs::write(&path, "broken").unwrap();
        std::fs::write(&copy, "broken before").unwrap();
        let mut s = WebStores::load_with(Some(dir.clone()), true, Io { rename: |_, _| refuses(), ..Io::default() });
        assert!(s.says().is_some());
        edit(&mut s, "https://a.test/");
        edit(&mut s, "https://b.test/");
        assert_eq!(std::fs::read(&path).unwrap(), b"broken");
        assert!(s.says().is_some() && marked(&s).len() == 2);
        s.io = Io::default();
        s.save();
        assert_eq!(std::fs::read(&copy).unwrap(), b"broken before");
        assert_eq!(std::fs::read(dir.join("bookmarks.json.broken-2")).unwrap(), b"broken");
        assert_eq!(marked(&WebStores::load(Some(dir.clone()), true)), ["https://a.test/", "https://b.test/"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bookmarks_are_saved_as_ever_after_a_broken_file_was_set_aside() {
        let dir = folder("aside");
        for text in ["one", "two"] {
            std::fs::write(dir.join(BOOKMARKS), text).unwrap();
            let mut s = WebStores::load(Some(dir.clone()), true);
            edit(&mut s, "https://a.test/");
            edit(&mut s, "https://b.test/");
            assert_eq!(s.says(), None);
            assert_eq!(marked(&WebStores::load(Some(dir.clone()), true)), ["https://a.test/", "https://b.test/"]);
        }
        assert_eq!(std::fs::read(dir.join("bookmarks.json.broken")).unwrap(), b"one");
        assert_eq!(std::fs::read(dir.join("bookmarks.json.broken-2")).unwrap(), b"two");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_guest_only_looks_at_the_bookmarks() {
        let dir = folder("looks");
        std::fs::write(dir.join(BOOKMARKS), "broken").unwrap();
        let io = Io { rename: |_, _| panic!("a guest renames nothing"), ..Io::default() };
        let mut guest = WebStores::load_with(Some(dir.clone()), false, io);
        edit(&mut guest, "https://a.test/");
        assert_eq!(marked(&guest), ["https://a.test/"]);
        assert_eq!(guest.says(), None);
        assert_eq!(std::fs::read(dir.join(BOOKMARKS)).unwrap(), b"broken");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Keeps `bytes` for a pane of which nothing was kept yet.
    fn keep(s: &WebStores, key: &str, bytes: &[u8]) -> OnDisk {
        let mut disk = OnDisk::default();
        s.keep_state(key, Some(bytes), false, &mut disk);
        disk
    }

    /// Does `act` while nothing can be written to the states in `dir`, nor
    /// removed: a file has their folder's place.
    fn out_of_reach(dir: &Path, act: impl FnOnce()) {
        let (states, away) = (dir.join(STATES), dir.join("away"));
        std::fs::create_dir_all(&states).unwrap();
        std::fs::rename(&states, &away).unwrap();
        std::fs::write(&states, "in the way").unwrap();
        act();
        std::fs::remove_file(&states).unwrap();
        std::fs::rename(&away, &states).unwrap();
    }

    #[test]
    fn a_state_is_kept_for_its_pane_until_it_is_swept() {
        let dir = folder("state");
        let s = WebStores::load(Some(dir.clone()), true);
        let (a, b) = (new_key(), new_key());
        assert_ne!(a, b);
        keep(&s, &a, &[0, 159, 146, 150]);
        keep(&s, &b, b"b");
        assert_eq!(mode(&dir.join(STATES).join(&a)), 0o600);
        assert_eq!(s.state(&a).as_deref(), Some(&[0, 159, 146, 150][..]));
        s.sweep_states(&HashSet::from([a.as_str()]));
        assert!(s.state(&a).is_some() && s.state(&b).is_none());
        s.sweep_states(&HashSet::new());
        assert_eq!(s.state(&a), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_state_that_could_not_be_written_is_written_the_next_time() {
        let dir = folder("write");
        let s = WebStores::load(Some(dir.clone()), true);
        let key = new_key();
        let mut disk = OnDisk::default();
        let mut save = |state: &[u8]| s.keep_state(&key, Some(state), false, &mut disk);
        out_of_reach(&dir, || save(b"one"));
        assert_eq!(s.state(&key), None);
        save(b"one");
        assert_eq!(s.state(&key).as_deref(), Some(&b"one"[..]));
        // Kept now: not written a third time.
        std::fs::remove_file(dir.join(STATES).join(&key)).unwrap();
        save(b"one");
        assert_eq!(s.state(&key), None);
        // One that is there stays when the next cannot take its place.
        save(b"two");
        out_of_reach(&dir, || save(b"three"));
        assert_eq!(s.state(&key).as_deref(), Some(&b"two"[..]));
        save(b"three");
        assert_eq!(s.state(&key).as_deref(), Some(&b"three"[..]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_state_that_could_not_be_removed_is_removed_the_next_time() {
        let dir = folder("remove");
        let s = WebStores::load(Some(dir.clone()), true);
        let key = new_key();
        let mut disk = keep(&s, &key, b"one");
        let mut save = |state: Option<&[u8]>, dead| s.keep_state(&key, state, dead, &mut disk);
        out_of_reach(&dir, || save(None, false));
        assert!(s.state(&key).is_some());
        save(None, false);
        assert_eq!(s.state(&key), None);
        // The page is back where it was: that is written again.
        save(Some(b"one"), false);
        assert_eq!(s.state(&key).as_deref(), Some(&b"one"[..]));
        // It left, and crashed since: it did not crash where the file says.
        out_of_reach(&dir, || save(None, false));
        save(None, true);
        assert_eq!(s.state(&key), None);
        // One that somebody else removed is removed.
        save(Some(b"one"), false);
        std::fs::remove_file(dir.join(STATES).join(&key)).unwrap();
        save(None, false);
        assert_eq!(disk, OnDisk::Nothing);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_page_that_crashed_is_kept_where_it_was() {
        let dir = folder("dead");
        let s = WebStores::load(Some(dir.clone()), true);
        let key = new_key();
        let mut disk = keep(&s, &key, b"one");
        s.keep_state(&key, None, true, &mut disk);
        assert!(s.state(&key).is_some());
        // What came after could not be written: the last known still counts.
        out_of_reach(&dir, || s.keep_state(&key, Some(b"two"), false, &mut disk));
        s.keep_state(&key, None, true, &mut disk);
        assert_eq!(s.state(&key).as_deref(), Some(&b"one"[..]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_state_too_big_to_keep_leaves_no_older_one() {
        let dir = folder("big");
        let s = WebStores::load(Some(dir.clone()), true);
        let (a, b) = (new_key(), new_key());
        let mut disk = keep(&s, &a, b"before");
        keep(&s, &b, b"b");
        let most = vec![7; MOST_STATE as usize];
        let more = vec![7; MOST_STATE as usize + 1];
        s.keep_state(&a, Some(&most), false, &mut disk);
        assert_eq!(s.state(&a), Some(most));
        let path = dir.join(STATES).join(&a);
        out_of_reach(&dir, || s.keep_state(&a, Some(&more), false, &mut disk));
        assert!(path.exists());
        s.keep_state(&a, Some(&more), false, &mut disk);
        assert!(!path.exists() && s.state(&b).is_some());
        // Small enough again, and the same as before.
        s.keep_state(&a, Some(b"before"), false, &mut disk);
        assert_eq!(s.state(&a).as_deref(), Some(&b"before"[..]));
        s.keep_state(&a, Some(&more), false, &mut disk);
        s.keep_state(&a, Some(b"before"), false, &mut disk);
        assert_eq!(s.state(&a).as_deref(), Some(&b"before"[..]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_state_of_the_run_before_is_there_until_its_page_has_moved_on() {
        let dir = folder("before");
        let s = WebStores::load(Some(dir.clone()), true);
        let key = new_key();
        let restored = || {
            keep(&s, &key, b"before");
            OnDisk::default()
        };
        // Its page did not come yet, or crashed at once.
        let mut disk = restored();
        s.keep_state(&key, None, false, &mut disk);
        s.keep_state(&key, None, true, &mut disk);
        assert!(s.state(&key).is_some());
        // It has too much to keep: the file is removed though this run did
        // not write it, and one that stays is not forgotten.
        let more = vec![7; MOST_STATE as usize + 1];
        out_of_reach(&dir, || s.keep_state(&key, Some(&more), false, &mut disk));
        assert!(s.state(&key).is_some());
        s.keep_state(&key, None, false, &mut disk);
        assert_eq!(s.state(&key), None);
        disk = restored();
        s.keep_state(&key, Some(&more), false, &mut disk);
        assert_eq!(s.state(&key), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_state_never_leaves_its_folder() {
        assert!(state_key(&new_key()).is_some());
        let long = "a".repeat(33);
        for key in ["", "..", "../session.toml", "/etc/passwd", &long, "ABCDEFABCDEFABCDEFABCDEFABCDEFAB", "0123456789abcdef0123456789abcde/"] {
            assert_eq!(state_key(key), None, "{key:?}");
        }
        let dir = folder("outside");
        let s = WebStores::load(Some(dir.clone()), true);
        keep(&s, "../history.json", b"x");
        assert!(!dir.join(HISTORY).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
