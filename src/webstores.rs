//! What NyX remembers of web pages between runs, together: the history, the
//! bookmarks, the downloads, what was settled for each site, and where each web pane was
//! (its back/forward list and scroll, as WebKit gives them, a file each in
//! web-state). All of it is in NyX's data folder.
//!
//! Several NyX can run, and the files are written whole: only the one that
//! owns the session writes them. Another reads them and keeps its changes to
//! itself.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::bookmarks::Bookmarks;
use crate::sitesettings::Sites;
use crate::webdownloads::Downloads;
use crate::webhistory::{History, write};

/// How long after a change the files are written: a page visited is mostly
/// followed by its title, and by another page.
const DELAY: Duration = Duration::from_secs(4);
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
    /// Counts the changes of the history, the bookmarks and the downloads,
    /// for the lists made of them.
    rev: u64,
    unsaved: Unsaved,
    due: Option<Instant>,
}

/// The files that are behind (the history knows by itself).
#[derive(Debug, Default)]
struct Unsaved {
    bookmarks: bool,
    sites: bool,
    downloads: bool,
}

impl WebStores {
    /// What is in `dir`. `owner`: this NyX may write there.
    pub fn load(dir: Option<PathBuf>, owner: bool) -> WebStores {
        let Some(dir) = dir else {
            return WebStores::default();
        };
        let marks = dir.join(BOOKMARKS);
        WebStores {
            history: History::load(&dir.join(HISTORY)),
            // Loading may set a broken file aside, which is a change too.
            bookmarks: if owner { Bookmarks::load(&marks) } else { Bookmarks::glance(&marks) },
            sites: Sites::load(&dir.join(SITES)),
            downloads: Downloads::load(&dir.join(DOWNLOADS)),
            dir: owner.then_some(dir),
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
        self.unsaved.bookmarks = true;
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

    /// When `save` is due.
    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// Writes what changed. What cannot be written is tried again after the
    /// next change.
    pub fn save(&mut self) {
        self.due = None;
        let Some(dir) = &self.dir else {
            return;
        };
        let told = |what: &str, done: std::io::Result<()>| match done {
            Ok(()) => true,
            Err(err) => {
                eprintln!("nyx: cannot save {what}: {err}");
                false
            }
        };
        if self.history.dirty() {
            told("the web history", self.history.save(&dir.join(HISTORY)));
        }
        if self.unsaved.bookmarks {
            self.unsaved.bookmarks = !told("the bookmarks", self.bookmarks.save(&dir.join(BOOKMARKS)));
        }
        if self.unsaved.sites {
            self.unsaved.sites = !told("the settings of web sites", self.sites.save(&dir.join(SITES)));
        }
        if self.unsaved.downloads {
            self.unsaved.downloads = !told("the list of downloads", self.downloads.save(&dir.join(DOWNLOADS)));
        }
    }

    /// Where the web pane `key` was, as `keep_state` wrote it.
    pub fn state(&self, key: &str) -> Option<Vec<u8>> {
        let path = self.state_path(key)?;
        std::fs::metadata(&path).ok().filter(|m| m.is_file() && m.len() <= MOST_STATE)?;
        std::fs::read(path).ok()
    }

    /// One that is too big is not kept, nor is the one before it: that says
    /// where the pane no longer is.
    pub fn keep_state(&self, key: &str, bytes: &[u8]) {
        if bytes.len() as u64 > MOST_STATE {
            self.drop_state(key);
        } else if let Some(path) = self.state_path(key)
            && let Err(err) = write(&path, bytes)
        {
            eprintln!("nyx: cannot save where a web page was: {err}");
        }
    }

    /// Nothing is known any more of where the web pane `key` is.
    pub fn drop_state(&self, key: &str) {
        if let Some(path) = self.state_path(key)
            && let Err(err) = std::fs::remove_file(&path)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("nyx: cannot remove where a web page was: {err}");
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
        s.save();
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
        owner.save();
        std::fs::write(dir.join(BOOKMARKS), "not a list").unwrap();
        let key = new_key();
        owner.keep_state(&key, b"here");
        let mut guest = WebStores::load(Some(dir.clone()), false);
        assert_eq!(guest.history.entries().count(), 1);
        guest.history.visit("https://b.test/", "", 6, false);
        guest.visited(Instant::now());
        guest.bookmarks.toggle("https://b.test/", "", 6);
        guest.bookmarked(Instant::now());
        guest.downloaded(Instant::now());
        assert_eq!(guest.due(), None);
        guest.save();
        guest.keep_state(&new_key(), b"there");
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

    #[test]
    fn a_state_is_kept_for_its_pane_until_it_is_swept() {
        let dir = folder("state");
        let s = WebStores::load(Some(dir.clone()), true);
        let (a, b) = (new_key(), new_key());
        assert_ne!(a, b);
        s.keep_state(&a, &[0, 159, 146, 150]);
        s.keep_state(&b, b"b");
        assert_eq!(mode(&dir.join(STATES).join(&a)), 0o600);
        assert_eq!(s.state(&a).as_deref(), Some(&[0, 159, 146, 150][..]));
        s.sweep_states(&HashSet::from([a.as_str()]));
        assert!(s.state(&a).is_some() && s.state(&b).is_none());
        s.sweep_states(&HashSet::new());
        assert_eq!(s.state(&a), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_state_too_big_to_keep_leaves_no_older_one() {
        let dir = folder("big");
        let s = WebStores::load(Some(dir.clone()), true);
        let (a, b) = (new_key(), new_key());
        s.keep_state(&a, b"before");
        s.keep_state(&b, b"b");
        let most = vec![7; MOST_STATE as usize];
        s.keep_state(&a, &most);
        assert_eq!(s.state(&a), Some(most));
        s.keep_state(&a, &vec![7; MOST_STATE as usize + 1]);
        assert_eq!(s.state(&a), None);
        assert!(!dir.join(STATES).join(&a).exists() && s.state(&b).is_some());
        s.drop_state(&a);
        // One that only reads removes nothing.
        WebStores::load(Some(dir.clone()), false).drop_state(&b);
        assert!(s.state(&b).is_some());
        s.drop_state(&b);
        assert_eq!(s.state(&b), None);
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
        s.keep_state("../history.json", b"x");
        assert!(!dir.join(HISTORY).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
