//! The person's bookmarks: a flat list of web pages, in the order they were
//! added.
//!
//! Stored in bookmarks.json in NyX's data folder. A missing file is an empty
//! list. Nobody can visit the bookmarks back into being, so a file that is not
//! a list is set aside before a new one takes its place, and one that cannot be
//! read stays where it is: until it can be, nothing is written.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::files::{rename_new, write};
use crate::webhistory::{Query, kept, title};

/// How many bookmarks there is room for. When it is full no more are added:
/// none is dropped that the person did not remove, so there are more when some
/// were added while the file could not be read, or the file has more.
pub const CAP: usize = 5_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub url: String,
    #[serde(default)]
    pub title: String,
    /// When it was added, in seconds since the epoch.
    #[serde(default)]
    pub added: u64,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bookmarks {
    /// Each address once.
    bookmarks: Vec<Bookmark>,
    /// There may be a file with bookmarks that are not known here, which
    /// nothing may replace (see `settle`).
    #[serde(skip)]
    held: bool,
}

/// How the file is read, and renamed when the new name is free. Tests have
/// these fail.
#[derive(Clone, Copy, Debug)]
pub struct Io {
    pub read: fn(&Path) -> io::Result<Vec<u8>>,
    pub rename: fn(&Path, &Path) -> io::Result<()>,
}

impl Default for Io {
    fn default() -> Io {
        Io { read: |path| std::fs::read(path), rename: rename_new }
    }
}

impl Bookmarks {
    /// The bookmarks saved at `path`, and what went wrong: then there are
    /// none, and the file is left as it is (see `settle`).
    pub fn load(path: &Path, io: &Io) -> (Bookmarks, io::Result<()>) {
        let mut b = Bookmarks { held: true, ..Bookmarks::default() };
        let done = b.settle(path, io);
        (b, done)
    }

    /// Finds out what is at `path`, so that it may be replaced. The bookmarks
    /// there come before those added since the start; what is no list is set
    /// aside. While a file can be neither read nor set aside, writing would
    /// lose it, and the list is `held`. That is tried again at each `save` and
    /// at the next start: writing goes on once the file was read or set aside,
    /// or is gone.
    fn settle(&mut self, path: &Path, io: &Io) -> io::Result<()> {
        let list = match (io.read)(path) {
            Ok(text) => Bookmarks::parse(&text),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Some(Bookmarks::default()),
            Err(err) => return Err(io::Error::other(format!("their file cannot be read: {err}"))),
        };
        match list {
            Some(list) => {
                let new = std::mem::replace(&mut self.bookmarks, list.bookmarks);
                let there: HashSet<String> = self.bookmarks.iter().map(|b| b.url.clone()).collect();
                self.bookmarks.extend(new.into_iter().filter(|b| !there.contains(&b.url)));
            }
            None => {
                let to = set_aside(path, io).map_err(|err| io::Error::other(format!("their file is broken and cannot be set aside: {err}")))?;
                eprintln!("nyx: the file of the bookmarks is broken: it is now {}", to.display());
            }
        }
        self.held = false;
        Ok(())
    }

    /// Whether changes are not saved, for a file that is in the way.
    pub fn held(&self) -> bool {
        self.held
    }

    /// The same for one who may only look: nothing is renamed.
    pub fn glance(path: &Path) -> Bookmarks {
        std::fs::read(path).ok().and_then(|text| Bookmarks::parse(&text)).unwrap_or_default()
    }

    /// `None` when `text` is not a list of bookmarks.
    fn parse(text: &[u8]) -> Option<Bookmarks> {
        let mut list = serde_json::from_slice::<Bookmarks>(text).ok()?;
        let mut seen = HashSet::new();
        list.bookmarks.retain(|b| kept(&b.url) && seen.insert(b.url.clone()));
        for b in &mut list.bookmarks {
            b.title = title(&b.title);
        }
        Some(list)
    }

    /// Writes the bookmarks to `path`, unless what is there would be lost.
    pub fn save(&mut self, path: &Path, io: &Io) -> io::Result<()> {
        if self.held {
            self.settle(path, io)?;
        }
        write(path, serde_json::to_string_pretty(self)?)
    }

    /// Adds the page at `url`, or removes it when it is there; true when it
    /// was added. A page that cannot be kept (not http or https, too long an
    /// address) is not, nor is any when the list is full.
    pub fn toggle(&mut self, url: &str, name: &str, now: u64) -> bool {
        if self.remove(url) || self.bookmarks.len() >= CAP || !kept(url) {
            return false;
        }
        self.bookmarks.push(Bookmark { url: url.to_string(), title: title(name), added: now });
        true
    }

    pub fn has(&self, url: &str) -> bool {
        self.bookmarks.iter().any(|b| b.url == url)
    }

    /// Removes the page at `url`; whether it was there.
    pub fn remove(&mut self, url: &str) -> bool {
        let before = self.bookmarks.len();
        self.bookmarks.retain(|b| b.url != url);
        self.bookmarks.len() != before
    }

    /// Those with every word of `text` in their address or title, case
    /// ignored, in their order; all of them when `text` has no word.
    pub fn filter(&self, text: &str) -> Vec<&Bookmark> {
        match Query::new(text) {
            Some(mut query) => self.bookmarks.iter().filter(|b| query.look(&b.url, &b.title, "").is_some()).collect(),
            None => self.bookmarks.iter().collect(),
        }
    }

    /// All of them, the first added first.
    pub fn list(&self) -> &[Bookmark] {
        &self.bookmarks
    }
}

/// Renames a file that is no list of bookmarks, and tells to what:
/// bookmarks.json.broken beside it, or else bookmarks.json.broken-2 and so on.
/// Each may be the only copy of somebody's bookmarks, so none is replaced.
fn set_aside(path: &Path, io: &Io) -> io::Result<PathBuf> {
    let mut n = 1;
    loop {
        let mut name = path.as_os_str().to_owned();
        name.push(if n == 1 { ".broken".to_string() } else { format!(".broken-{n}") });
        let to = PathBuf::from(name);
        match (io.rename)(path, &to) {
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => n += 1,
            done => return done.map(|()| to),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(b: &Bookmarks) -> Vec<&str> {
        b.list().iter().map(|b| b.url.as_str()).collect()
    }

    /// The bookmarks at `path`, with which nothing is wrong.
    fn load(path: &Path) -> Bookmarks {
        let (list, done) = Bookmarks::load(path, &Io::default());
        done.unwrap();
        list
    }

    fn save(list: &mut Bookmarks, path: &Path) {
        list.save(path, &Io::default()).unwrap();
    }

    /// An empty folder of the test's own.
    fn folder(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-bookmarks-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn toggled_on_and_off_in_order() {
        let mut b = Bookmarks::default();
        assert!(b.toggle("https://b.test/", "B", 1));
        assert!(b.toggle("https://a.test/", " A ", 2));
        assert!(b.toggle("https://c.test/", "C", 3));
        assert_eq!(urls(&b), ["https://b.test/", "https://a.test/", "https://c.test/"]);
        assert_eq!(b.list()[1], Bookmark { url: "https://a.test/".into(), title: "A".into(), added: 2 });
        assert!(b.has("https://a.test/"));
        assert!(!b.toggle("https://a.test/", "A", 4));
        assert!(!b.has("https://a.test/"));
        assert!(b.remove("https://b.test/"));
        assert!(!b.remove("https://b.test/"));
        assert_eq!(urls(&b), ["https://c.test/"]);
    }

    #[test]
    fn only_web_pages_and_no_more_than_fit() {
        let mut b = Bookmarks::default();
        for url in ["about:blank", "file:///etc/passwd", "javascript:alert(1)", ""] {
            assert!(!b.toggle(url, "no", 1), "{url}");
        }
        assert!(!b.toggle(&format!("https://a.test/{}", "x".repeat(2_048)), "too long", 1));
        assert!(b.list().is_empty());
        assert!(b.toggle("https://a.test/", &"é".repeat(400), 1));
        assert_eq!(b.list()[0].title.chars().count(), 300);

        let mark = |i: usize| Bookmark { url: format!("https://a.test/{i}"), title: String::new(), added: 0 };
        let mut full = Bookmarks { bookmarks: (0..CAP).map(mark).collect(), held: false };
        assert!(!full.toggle("https://new.test/", "", 1));
        assert!(!full.has("https://new.test/"));
        assert_eq!(full.list().len(), CAP);
        // One can still be taken away, which makes room.
        assert!(!full.toggle("https://a.test/0", "", 1));
        assert!(full.toggle("https://new.test/", "", 1));
        assert_eq!(full.list().len(), CAP);

        // A file with more loses none, and gets no other.
        let dir = folder("cap");
        let path = dir.join("bookmarks.json");
        save(&mut Bookmarks { bookmarks: (0..CAP + 5).map(mark).collect(), held: false }, &path);
        let mut back = load(&path);
        assert_eq!(back.list().len(), CAP + 5);
        assert!(!back.toggle("https://new.test/", "", 1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_and_read_back() {
        let dir = folder("save");
        let path = dir.join("bookmarks.json");
        assert_eq!(load(&path), Bookmarks::default());
        let mut b = Bookmarks::default();
        b.toggle("https://b.test/", "Đường \"B\"", 1);
        b.toggle("https://a.test/", "A", 2);
        save(&mut b, &path);
        assert_eq!(load(&path), b);
        b.remove("https://b.test/");
        save(&mut b, &path);
        assert_eq!(load(&path), b);
        // Nothing is left beside it.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_file_is_set_aside() {
        let dir = folder("broken");
        let path = dir.join("bookmarks.json");
        // Names that are taken, by anything, are left alone.
        std::fs::create_dir(dir.join("bookmarks.json.broken-2")).unwrap();
        std::os::unix::fs::symlink("nowhere", dir.join("bookmarks.json.broken-4")).unwrap();
        let bad = [&b""[..], b"{", b"{\"bookmarks\": 3}", b"{\"bookmarks\": [{\"title\": \"no address\"}]}", b"\xff\xfe"];
        for text in bad {
            std::fs::write(&path, text).unwrap();
            assert_eq!(load(&path), Bookmarks::default(), "{text:?}");
            assert!(!path.exists());
        }
        let names = ["bookmarks.json.broken", "bookmarks.json.broken-3", "bookmarks.json.broken-5", "bookmarks.json.broken-6", "bookmarks.json.broken-7"];
        for (name, text) in names.iter().zip(bad) {
            assert_eq!(std::fs::read(dir.join(name)).unwrap(), text, "{name}");
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 7);
        // One that was edited loses only what cannot be kept.
        let text = r#"{"bookmarks": [
            {"url": "https://a.test/", "title": "first"},
            {"url": "file:///etc/passwd"},
            {"url": "https://a.test/", "title": "second"},
            {"url": "https://b.test/"}
        ]}"#;
        std::fs::write(&path, text).unwrap();
        let b = load(&path);
        assert_eq!(urls(&b), ["https://a.test/", "https://b.test/"]);
        assert_eq!(b.list()[0].title, "first");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_cannot_be_read_stays_where_it_is() {
        let dir = folder("unread");
        let path = dir.join("bookmarks.json");
        // A folder, and a link that leads to itself: neither is a file that
        // is missing, nor one that is broken.
        std::fs::create_dir(&path).unwrap();
        let (mut b, done) = Bookmarks::load(&path, &Io::default());
        assert!(done.is_err() && b.held());
        b.toggle("https://new.test/", "", 1);
        assert!(b.save(&path, &Io::default()).is_err() && path.is_dir());
        std::fs::remove_dir(&path).unwrap();
        std::os::unix::fs::symlink(&path, &path).unwrap();
        assert!(b.save(&path, &Io::default()).is_err() && path.is_symlink());
        // It is gone: nothing is lost by writing now.
        std::fs::remove_file(&path).unwrap();
        save(&mut b, &path);
        assert_eq!(urls(&load(&path)), ["https://new.test/"]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bookmarks_added_while_a_full_file_could_not_be_read_are_kept() {
        let dir = folder("late-full");
        let path = dir.join("bookmarks.json");
        let mark = |i: usize| Bookmark { url: format!("https://a.test/{i}"), title: String::new(), added: 0 };
        for (old, new, all) in [(CAP, 1, CAP + 1), (CAP - 1, 2, CAP + 1), (CAP - 2, 2, CAP)] {
            save(&mut Bookmarks { bookmarks: (0..old).map(mark).collect(), held: false }, &path);
            let (mut b, _) = Bookmarks::load(&path, &Io { read: |_| Err(io::ErrorKind::TimedOut.into()), ..Io::default() });
            for i in 0..new {
                assert!(b.toggle(&format!("https://new.test/{i}"), "", 1));
            }
            // One that is in the file too is not another one.
            assert!(b.toggle("https://a.test/0", "", 1));
            save(&mut b, &path);
            // Also for the next start.
            for b in [&b, &load(&path)] {
                assert_eq!(b.list().len(), all, "{old} and {new}");
                assert!((0..new).all(|i| b.has(&format!("https://new.test/{i}"))), "{old} and {new}");
            }
            assert_eq!(b.toggle("https://more.test/", "", 1), all < CAP);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bookmarks_read_late_come_before_those_added_meanwhile() {
        let dir = folder("late");
        let path = dir.join("bookmarks.json");
        let mut old = Bookmarks::default();
        old.toggle("https://a.test/", "A", 1);
        old.toggle("https://b.test/", "B", 2);
        save(&mut old, &path);
        let (mut b, _) = Bookmarks::load(&path, &Io { read: |_| Err(io::ErrorKind::TimedOut.into()), ..Io::default() });
        assert!(b.held() && b.list().is_empty());
        for url in ["https://c.test/", "https://b.test/"] {
            assert!(b.toggle(url, "again", 3));
        }
        save(&mut b, &path);
        assert!(!b.held());
        assert_eq!(urls(&b), ["https://a.test/", "https://b.test/", "https://c.test/"]);
        assert_eq!((b.list()[1].title.as_str(), load(&path) == b), ("B", true));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
