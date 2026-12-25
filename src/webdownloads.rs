//! Files downloaded in web panes: what a site's file is called on disk, the
//! downloads under way, and the list of those that are over. Plain state, so
//! it can be tested without a window; the transfers themselves are WebKit's
//! (see `webview::browser`).
//!
//! The list is stored in downloads.json in NyX's data folder. A missing or
//! unreadable file is an empty list. Times are seconds since the epoch and
//! are passed in.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::files::write;
use crate::ui::webextras::{self, DownloadState};
use crate::webhistory::Query;

/// Most downloads kept in the list, the oldest dropped first.
pub const CAP: usize = 1_000;
/// Most bytes of a file's name. The system takes 255; what is left is for
/// the number of a name that is taken.
const NAME: usize = 200;
/// The longest ending that is kept when a name is cut.
const ENDING: usize = 20;
/// Names tried for a file when its own is taken.
const TRIES: usize = 1_000;
/// How often a download under way is looked at.
const LOOK: Duration = Duration::from_millis(250);
/// The name of a file whose site gave none that can be used.
const NAMELESS: &str = "download";

// Names ---------------------------------------------------------------------

/// The name a file is saved under, from what the site calls it: one name and
/// never a path, not hidden, with nothing in it that shows as nothing or
/// turns the text around it.
pub fn file_name(name: &str) -> String {
    let unseen = |c: char| {
        c.is_control()
            || matches!(c as u32, 0x00AD | 0x034F | 0x061C | 0x180E | 0x200B | 0x200C | 0x200E | 0x200F | 0x2028..=0x202E | 0x2060..=0x2069)
            || matches!(c as u32, 0x2800 | 0x3164 | 0xFEFF | 0xE0000..=0xE007F)
    };
    // Finder shows a ':' on disk as '/'.
    let name: String = name.chars().filter(|&c| !unseen(c)).map(|c| if matches!(c, '/' | '\\' | ':') { '_' } else { c }).collect();
    let name = name.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if name.is_empty() {
        return NAMELESS.to_string();
    }
    if name.len() <= NAME {
        return name.to_string();
    }
    // The end says what kind of file it is.
    let (stem, ending) = split(name);
    let ending = if ending.len() <= ENDING { ending } else { "" };
    let stem = &stem[..stem.floor_char_boundary(NAME - ending.len())];
    format!("{}{ending}", stem.trim_end())
}

/// A name before its ending, and the ending with its dot.
fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < name.len() => name.split_at(dot),
        _ => (name, ""),
    }
}

/// `name`, then `name (2)` and so on, before its ending.
pub fn names(name: &str) -> impl Iterator<Item = String> {
    let (stem, ending) = split(name);
    std::iter::once(name.to_string()).chain((2..=TRIES).map(move |n| format!("{stem} ({n}){ending}")))
}

/// What became of the download to `path` when NyX quits. `stopped`: it was
/// still under way, and its piece goes, as WebKit would remove it only when
/// NyX is gone; nothing had this name when the download got it. Else it ended
/// a moment ago, and the file is there unless it failed.
pub fn at_quit(path: &Path, stopped: bool) -> Result<u64, String> {
    if stopped {
        let _ = std::fs::remove_file(path);
    } else if let Ok(file) = path.symlink_metadata() {
        return Ok(file.len());
    }
    Err("NyX quit before it was done".into())
}

// Under way -----------------------------------------------------------------

/// A download that asks where to go.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub id: u64,
    pub pane: u64,
    /// As it will be saved.
    pub name: String,
    pub host: String,
    pub private: bool,
}

/// One that goes to `path`, or went there.
#[derive(Debug)]
struct Item {
    offer: Offer,
    path: PathBuf,
    state: DownloadState,
    /// Not in the band: it was cleared while this went on.
    hidden: bool,
}

/// The downloads of all panes since NyX started, until they are cleared: they
/// go on when their pane closes, so they are no pane's.
#[derive(Debug, Default)]
pub struct Tray {
    offers: Vec<Offer>,
    /// The newest first.
    items: Vec<Item>,
    shown: webextras::Downloads,
    /// The items the rows of `shown` are, by number.
    rows: Vec<u64>,
    /// When those under way are looked at next.
    due: Option<Instant>,
}

/// What a click on a row acts on.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: u64,
    pub pane: u64,
    pub path: PathBuf,
}

impl Tray {
    pub fn offer(&mut self, offer: Offer) {
        self.offers.push(offer);
    }

    /// Takes the offer `id` off: it starts, or nothing comes of it.
    pub fn take_offer(&mut self, id: u64) -> Option<Offer> {
        let at = self.offers.iter().position(|o| o.id == id)?;
        Some(self.offers.remove(at))
    }

    /// Pane `pane` is gone, and what it was asked with it.
    pub fn pane_gone(&mut self, pane: u64) {
        self.offers.retain(|o| o.pane != pane);
    }

    /// Whether a download goes to `path`: nothing may be there yet. The disk
    /// mostly takes two names that differ only in case for one.
    pub fn writes(&self, path: &Path) -> bool {
        let same = |p: &Path| p.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase();
        self.items.iter().any(|i| matches!(i.state, DownloadState::Going { .. }) && same(&i.path))
    }

    pub fn start(&mut self, offer: Offer, path: PathBuf, now: Instant) {
        self.items.insert(0, Item { offer, path, state: DownloadState::Going { done: 0, total: None }, hidden: false });
        self.due.get_or_insert(now + LOOK);
        self.show();
    }

    /// Download `id` is over: with the file's size, or why not. What the list
    /// keeps of it; a private one is not kept. `None` for one that is not
    /// here.
    pub fn end(&mut self, id: u64, result: Result<u64, String>, now: u64) -> Option<Option<Record>> {
        let item = self.items.iter_mut().find(|i| i.offer.id == id)?;
        let (size, failed) = match &result {
            Ok(size) => (Some(*size), None),
            Err(why) => (None, Some(why.clone())),
        };
        item.state = match result {
            Ok(size) => DownloadState::Done { size },
            Err(why) => DownloadState::Failed(why),
        };
        // Also one whose band was cleared: that it is there is news.
        item.hidden = false;
        let record = Record {
            id: 0,
            name: item.path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            path: item.path.clone(),
            host: item.offer.host.clone(),
            size,
            time: now,
            failed,
        };
        let kept = (!item.offer.private).then_some(record);
        self.show();
        Some(kept)
    }

    /// Download `id` was cancelled: nothing is kept of it.
    pub fn drop(&mut self, id: u64) {
        self.items.retain(|i| i.offer.id != id);
        self.show();
    }

    /// Empties the band. What is under way goes on, out of it.
    pub fn clear(&mut self) {
        self.items.retain(|i| matches!(i.state, DownloadState::Going { .. }));
        for item in &mut self.items {
            item.hidden = true;
        }
        self.show();
    }

    /// The private tabs are closed: their files that are here are not named
    /// any more. Whether there was one.
    pub fn forget_private(&mut self) -> bool {
        let before = self.items.len();
        self.items.retain(|i| !i.offer.private || matches!(i.state, DownloadState::Going { .. }));
        let gone = self.items.len() != before;
        if gone {
            self.show();
        }
        gone
    }

    /// When `look` is due, while anything is under way.
    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// Reads how far each is with `progress`, by number; whether the band
    /// shows something else then.
    pub fn look(&mut self, now: Instant, progress: impl Fn(u64) -> Option<(u64, Option<u64>)>) -> bool {
        let (mut going, mut changed) = (false, false);
        for item in &mut self.items {
            let DownloadState::Going { done, total } = &mut item.state else {
                continue;
            };
            going = true;
            if let Some((d, t)) = progress(item.offer.id)
                && (*done, *total) != (d, t)
            {
                (*done, *total) = (d, t);
                changed |= !item.hidden;
            }
        }
        self.due = going.then(|| now + LOOK);
        if changed {
            self.show();
        }
        changed
    }

    /// Those still under way.
    pub fn going(&self) -> Vec<Row> {
        let row = |i: &Item| Row { id: i.offer.id, pane: i.offer.pane, path: i.path.clone() };
        self.items.iter().filter(|i| matches!(i.state, DownloadState::Going { .. })).map(row).collect()
    }

    /// The band's rows; `None` when it is empty.
    pub fn band(&self) -> Option<&webextras::Downloads> {
        Some(&self.shown).filter(|d| !d.rows.is_empty())
    }

    /// What row `row` of the band is.
    pub fn row(&self, row: usize) -> Option<Row> {
        let item = self.items.iter().find(|i| Some(&i.offer.id) == self.rows.get(row))?;
        Some(Row { id: item.offer.id, pane: item.offer.pane, path: item.path.clone() })
    }

    /// Makes the band's rows: those under way first, as the others can wait.
    fn show(&mut self) {
        let mut items: Vec<&Item> = self.items.iter().filter(|i| !i.hidden).collect();
        items.sort_by_key(|i| !matches!(i.state, DownloadState::Going { .. }));
        self.rows = items.iter().map(|i| i.offer.id).collect();
        let name = |i: &Item| i.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.shown.rows = items.into_iter().map(|i| webextras::Download { name: name(i), state: i.state.clone() }).collect();
    }
}

// The list ------------------------------------------------------------------

/// A download that is over.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// Tells it from the others while NyX runs; not saved.
    #[serde(skip)]
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    #[serde(default)]
    pub host: String,
    /// In bytes, when it is all there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// When it was over.
    #[serde(default)]
    pub time: u64,
    /// Why it is not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Downloads {
    /// The newest last.
    downloads: Vec<Record>,
    #[serde(skip)]
    last: u64,
}

impl Downloads {
    /// The list saved at `path`, empty when there is none to read.
    pub fn load(path: &Path) -> Downloads {
        let read = std::fs::read(path).ok().and_then(|text| serde_json::from_slice::<Downloads>(&text).ok());
        let mut list = Downloads::default();
        for record in read.unwrap_or_default().downloads {
            list.add(record);
        }
        list
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write(path, serde_json::to_string_pretty(self)?)
    }

    pub fn add(&mut self, record: Record) {
        self.last += 1;
        self.downloads.push(Record { id: self.last, ..record });
        if self.downloads.len() > CAP {
            self.downloads.remove(0);
        }
    }

    pub fn get(&self, id: u64) -> Option<&Record> {
        self.downloads.iter().find(|r| r.id == id)
    }

    /// Forgets download `id`, not its file; whether it was there.
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.downloads.len();
        self.downloads.retain(|r| r.id != id);
        self.downloads.len() != before
    }

    pub fn clear(&mut self) {
        self.downloads.clear();
    }

    /// Those with every word of `text` in their name or host, case ignored,
    /// the newest first; all of them when `text` has no word.
    pub fn filter(&self, text: &str) -> Vec<&Record> {
        match Query::new(text) {
            Some(mut query) => self.downloads.iter().rev().filter(|r| query.look(&r.host, &r.name, "").is_some()).collect(),
            None => self.downloads.iter().rev().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(id: u64, private: bool) -> Offer {
        Offer { id, pane: 7, name: format!("{id}.pdf"), host: "files.test".into(), private }
    }

    fn started(ids: &[u64]) -> (Tray, Instant) {
        let (mut t, now) = (Tray::default(), Instant::now());
        for &id in ids {
            t.start(offer(id, false), format!("/d/{id}.pdf").into(), now);
        }
        (t, now)
    }

    fn record(name: &str, time: u64) -> Record {
        Record { id: 0, name: name.into(), path: format!("/d/{name}").into(), host: "files.test".into(), size: Some(5), time, failed: None }
    }

    #[test]
    fn a_sites_name_becomes_one_plain_file_name() {
        for (from, to) in [
            ("report.pdf", "report.pdf"),
            ("../../.ssh/authorized_keys", "_.._.ssh_authorized_keys"),
            ("/etc/passwd", "_etc_passwd"),
            ("a\\b:c.txt", "a_b_c.txt"),
            (".zshrc", "zshrc"),
            (" . .hidden. ", "hidden"),
            ("report\u{202e}fdp.app", "reportfdp.app"),
            ("a\0b\nc\u{200b}.txt", "abc.txt"),
            ("báo cáo.pdf", "báo cáo.pdf"),
            ("", "download"),
            ("..", "download"),
            ("\u{202e}\n", "download"),
        ] {
            assert_eq!(file_name(from), to, "{from:?}");
        }
    }

    #[test]
    fn a_long_name_is_cut_before_its_ending() {
        let long = file_name(&format!("{}.pdf", "ệ".repeat(300)));
        assert!(long.len() <= NAME && long.ends_with("ệ.pdf"), "{long}");
        // An ending that is none.
        let odd = file_name(&format!("a.{}", "b".repeat(400)));
        assert_eq!(odd, "a");
        assert!(file_name(&"c".repeat(400)).len() <= NAME);
        // With its number it is a name the system still takes.
        assert!(names(&long).last().unwrap().len() <= 255);
    }

    #[test]
    fn a_taken_name_gets_a_number_before_its_ending() {
        let first = |name: &str| names(name).take(3).collect::<Vec<_>>();
        assert_eq!(first("a.pdf"), ["a.pdf", "a (2).pdf", "a (3).pdf"]);
        assert_eq!(first("a.b.zip"), ["a.b.zip", "a.b (2).zip", "a.b (3).zip"]);
        assert_eq!(first("Makefile"), ["Makefile", "Makefile (2)", "Makefile (3)"]);
        assert_eq!(names("a").count(), TRIES, "it ends");
    }

    #[test]
    fn the_band_has_those_under_way_first() {
        let (mut t, now) = started(&[1, 2, 3]);
        assert!(t.writes(Path::new("/d/2.PDF")) && !t.writes(Path::new("/d/4.pdf")));
        let kept = t.end(3, Ok(9), 50).unwrap().unwrap();
        assert_eq!((kept.name.as_str(), kept.size, kept.time, kept.failed), ("3.pdf", Some(9), 50, None));
        let names = |t: &Tray| t.band().map(|b| b.rows.iter().map(|r| r.name.clone()).collect::<Vec<_>>());
        assert_eq!(names(&t).unwrap(), ["2.pdf", "1.pdf", "3.pdf"]);
        assert_eq!(t.row(2), Some(Row { id: 3, pane: 7, path: "/d/3.pdf".into() }));
        assert_eq!(t.row(3), None);
        // Cleared: what goes on is out of the band until it is over.
        t.clear();
        assert_eq!((names(&t), t.going().len()), (None, 2));
        assert!(!t.look(now, |_| Some((5, None))), "nothing of it shows");
        assert_eq!(t.end(1, Err("The network went".into()), 60).unwrap().unwrap().failed.as_deref(), Some("The network went"));
        assert_eq!(names(&t).unwrap(), ["1.pdf"]);
        assert!(!t.writes(Path::new("/d/1.pdf")));
        t.drop(2);
        assert!(t.going().is_empty());
        assert_eq!(t.end(2, Ok(1), 70), None, "it was cancelled");
    }

    #[test]
    fn a_download_that_just_ended_is_kept_when_nyx_quits() {
        let path = std::env::temp_dir().join(format!("nyx-at-quit-{}", std::process::id()));
        std::fs::write(&path, "whole").unwrap();
        assert_eq!(at_quit(&path, false), Ok(5));
        assert!(path.exists());
        assert!(at_quit(&path, true).is_err() && !path.exists(), "a piece");
        assert!(at_quit(&path, false).is_err(), "it failed");
    }

    #[test]
    fn progress_is_looked_at_while_something_is_under_way() {
        let (mut t, now) = started(&[1]);
        assert_eq!(t.due(), Some(now + LOOK));
        assert!(t.look(now, |_| Some((5, Some(10)))));
        assert!(!t.look(now, |_| Some((5, Some(10)))), "no news");
        assert!(!t.look(now, |_| None));
        assert_eq!(t.band().unwrap().rows[0].state, DownloadState::Going { done: 5, total: Some(10) });
        t.end(1, Ok(10), 1);
        assert!(!t.look(now, |_| panic!("it is over")));
        assert_eq!(t.due(), None);
    }

    #[test]
    fn a_private_download_is_not_kept() {
        let (mut t, now) = started(&[]);
        t.start(offer(1, true), "/d/1.pdf".into(), now);
        t.start(offer(2, true), "/d/2.pdf".into(), now);
        assert_eq!(t.end(1, Ok(5), 1), Some(None));
        assert_eq!(t.band().unwrap().rows.len(), 2, "shown while the private tab is there");
        assert!(t.forget_private());
        assert_eq!(t.going().len(), 1, "the file is still wanted");
        assert!(!t.forget_private());
    }

    #[test]
    fn an_offer_goes_with_its_pane() {
        let mut t = Tray::default();
        t.offer(offer(1, false));
        t.offer(offer(2, false));
        assert_eq!(t.take_offer(1).map(|o| o.id), Some(1));
        assert_eq!(t.take_offer(1), None);
        assert!(t.band().is_none());
        t.pane_gone(7);
        assert_eq!(t.take_offer(2), None);
    }

    #[test]
    fn the_list_is_saved_and_read_back() {
        let dir = std::env::temp_dir().join(format!("nyx-webdownloads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("downloads.json");
        assert!(Downloads::load(&path).filter("").is_empty());
        let mut d = Downloads::default();
        d.add(record("a.pdf", 1));
        d.add(Record { size: None, failed: Some("No".into()), ..record("b.zip", 2) });
        d.save(&path).unwrap();
        let again = Downloads::load(&path);
        assert_eq!(again.filter(""), d.filter(""));
        assert_eq!(again.filter("")[0].name, "b.zip", "the newest first");
        assert_eq!(again.filter("A.PDF files").len(), 1);
        assert_eq!(again.filter("nowhere").len(), 0);
        std::fs::write(&path, "[").unwrap();
        assert!(Downloads::load(&path).filter("").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_list_forgets_entries_and_keeps_so_many() {
        let mut d = Downloads::default();
        for n in 0..CAP as u64 + 3 {
            d.add(record(&format!("{n}.pdf"), n));
        }
        assert_eq!(d.filter("").len(), CAP);
        let (first, last) = (d.filter("")[0].clone(), d.filter("")[CAP - 1].name.clone());
        assert_eq!(last, "3.pdf");
        assert_eq!(d.get(first.id), Some(&first));
        assert!(d.remove(first.id) && !d.remove(first.id));
        assert_eq!(d.get(first.id), None);
        d.clear();
        assert!(d.filter("").is_empty());
    }
}
