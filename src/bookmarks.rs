//! The person's bookmarks: a flat list of web pages, in the order they were
//! added.
//!
//! Stored in bookmarks.json in NyX's data folder. A missing or unreadable
//! file is an empty list. Nobody can visit the bookmarks back into being, so
//! a file that is not a list, or cannot be read, is set aside before a new one
//! takes its place.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::webhistory::{Query, kept, title, write};

/// Most bookmarks kept. When it is full no more are added: none is dropped
/// that the person did not remove.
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
}

impl Bookmarks {
    /// The bookmarks saved at `path`, none when there are none to read. A
    /// file that is something else, or that cannot be read, is renamed (see
    /// `aside`).
    pub fn load(path: &Path) -> Bookmarks {
        match std::fs::read(path).map(|text| Bookmarks::parse(&text)) {
            Ok(Some(list)) => list,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Bookmarks::default(),
            Ok(None) | Err(_) => {
                let _ = std::fs::rename(path, aside(path));
                Bookmarks::default()
            }
        }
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
        list.bookmarks.truncate(CAP);
        for b in &mut list.bookmarks {
            b.title = title(&b.title);
        }
        Some(list)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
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

/// Where a file that gives no list of bookmarks goes: beside it, as
/// bookmarks.json.broken.
fn aside(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".broken");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(b: &Bookmarks) -> Vec<&str> {
        b.list().iter().map(|b| b.url.as_str()).collect()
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
        let mut full = Bookmarks { bookmarks: (0..CAP).map(mark).collect() };
        assert!(!full.toggle("https://new.test/", "", 1));
        assert!(!full.has("https://new.test/"));
        assert_eq!(full.list().len(), CAP);
        // One can still be taken away, which makes room.
        assert!(!full.toggle("https://a.test/0", "", 1));
        assert!(full.toggle("https://new.test/", "", 1));
        assert_eq!(full.list().len(), CAP);

        // A file with too many.
        let dir = folder("cap");
        let path = dir.join("bookmarks.json");
        Bookmarks { bookmarks: (0..CAP + 5).map(mark).collect() }.save(&path).unwrap();
        let back = Bookmarks::load(&path);
        assert_eq!(back.list().len(), CAP);
        assert!(back.has("https://a.test/0"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_and_read_back() {
        let dir = folder("save");
        let path = dir.join("bookmarks.json");
        assert_eq!(Bookmarks::load(&path), Bookmarks::default());
        let mut b = Bookmarks::default();
        b.toggle("https://b.test/", "Đường \"B\"", 1);
        b.toggle("https://a.test/", "A", 2);
        b.save(&path).unwrap();
        assert_eq!(Bookmarks::load(&path), b);
        b.remove("https://b.test/");
        b.save(&path).unwrap();
        assert_eq!(Bookmarks::load(&path), b);
        // Nothing is left beside it.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_file_is_set_aside() {
        let dir = folder("broken");
        let path = dir.join("bookmarks.json");
        for text in [&b""[..], b"{", b"{\"bookmarks\": 3}", b"{\"bookmarks\": [{\"title\": \"no address\"}]}", b"\xff\xfe"] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(Bookmarks::load(&path), Bookmarks::default(), "{text:?}");
            assert!(!path.exists());
            assert_eq!(std::fs::read(dir.join("bookmarks.json.broken")).unwrap(), text);
        }
        // Nor is one lost that cannot be read.
        std::fs::write(&path, "theirs").unwrap();
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o200)).unwrap();
        assert_eq!(Bookmarks::load(&path), Bookmarks::default());
        assert!(!path.exists());
        let kept = dir.join("bookmarks.json.broken");
        std::fs::set_permissions(&kept, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
        assert_eq!(std::fs::read(&kept).unwrap(), b"theirs");
        // One that was edited loses only what cannot be kept.
        let text = r#"{"bookmarks": [
            {"url": "https://a.test/", "title": "first"},
            {"url": "file:///etc/passwd"},
            {"url": "https://a.test/", "title": "second"},
            {"url": "https://b.test/"}
        ]}"#;
        std::fs::write(&path, text).unwrap();
        let b = Bookmarks::load(&path);
        assert_eq!(urls(&b), ["https://a.test/", "https://b.test/"]);
        assert_eq!(b.list()[0].title, "first");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
