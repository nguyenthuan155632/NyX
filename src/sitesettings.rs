//! What the person settled for a site: what it may always use (the camera,
//! the microphone, the location), whether its ads are let through, and how
//! far its pages are zoomed.
//!
//! Stored in site-permissions.json in NyX's data folder. A missing or
//! unreadable file is no settings: every site asks, and ads are blocked.
//! Only "always" is stored: what was allowed once, or refused, is the page's
//! to remember. A site is forgotten by taking it out of the file while NyX is
//! not running.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::browsing;
use crate::webhistory::write;

/// What a site asks to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Camera,
    Microphone,
    Location,
}

/// The one answer that is stored. None means the person is asked.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Allow {
    Always,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Site {
    #[serde(skip_serializing_if = "Option::is_none")]
    camera: Option<Allow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    microphone: Option<Allow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    location: Option<Allow>,
    /// Blocking is turned off for the site.
    ads_allowed: bool,
    /// How far its pages are zoomed; `None` is 100%.
    #[serde(skip_serializing_if = "Option::is_none")]
    zoom: Option<f64>,
}

/// The zooms a page can have. What a file says beyond them is not used.
const ZOOM: std::ops::RangeInclusive<f64> = 0.25..=5.0;

impl Site {
    fn answer(&self, kind: Kind) -> Option<Allow> {
        match kind {
            Kind::Camera => self.camera,
            Kind::Microphone => self.microphone,
            Kind::Location => self.location,
        }
    }

    fn answer_mut(&mut self, kind: Kind) -> &mut Option<Allow> {
        match kind {
            Kind::Camera => &mut self.camera,
            Kind::Microphone => &mut self.microphone,
            Kind::Location => &mut self.location,
        }
    }
}

/// The settings of all sites. Each function takes a host, not a URL, in any
/// form (see `key`).
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sites {
    /// By host, as `key` gives it.
    sites: BTreeMap<String, Site>,
}

impl Sites {
    /// The settings saved at `path`, none when there are none to read.
    pub fn load(path: &Path) -> Sites {
        let read = std::fs::read(path).ok().and_then(|text| serde_json::from_slice(&text).ok());
        let mut sites: Sites = read.unwrap_or_default();
        for site in sites.sites.values_mut() {
            site.zoom.take_if(|z| !ZOOM.contains(z));
        }
        // A host written another way would never be found, nor forgotten.
        sites.sites.retain(|host, site| key(host).as_ref() == Some(host) && *site != Site::default());
        sites
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write(path, serde_json::to_string_pretty(self)?)
    }

    /// Whether `host` may always use `kind`; if not, the person is asked.
    pub fn allowed(&self, host: &str, kind: Kind) -> bool {
        self.site(host).is_some_and(|s| s.answer(kind) == Some(Allow::Always))
    }

    /// `host` may always use `kind` from now on.
    pub fn allow(&mut self, host: &str, kind: Kind) {
        if let Some(host) = key(host) {
            *self.sites.entry(host).or_default().answer_mut(kind) = Some(Allow::Always);
        }
    }

    /// Whether ad blocking is turned off for `host`.
    pub fn ads_off(&self, host: &str) -> bool {
        self.site(host).is_some_and(|s| s.ads_allowed)
    }

    /// Turns ad blocking off for `host` (`true`), or on again.
    pub fn set_ads_off(&mut self, host: &str, off: bool) {
        self.settle(host, |site| site.ads_allowed = off);
    }

    /// How far the pages of `host` are zoomed: 1 unless it was set.
    pub fn zoom(&self, host: &str) -> f64 {
        self.site(host).and_then(|s| s.zoom).unwrap_or(1.0)
    }

    /// Remembers the zoom of `host`; whether that changed anything.
    pub fn set_zoom(&mut self, host: &str, zoom: f64) -> bool {
        let before = self.zoom(host);
        let zoom = Some(zoom).filter(|z| ZOOM.contains(z) && *z != 1.0);
        self.settle(host, |site| site.zoom = zoom);
        self.zoom(host) != before
    }

    fn settle(&mut self, host: &str, change: impl FnOnce(&mut Site)) {
        let Some(host) = key(host) else {
            return;
        };
        let site = self.sites.entry(host.clone()).or_default();
        change(site);
        if *site == Site::default() {
            self.sites.remove(&host);
        }
    }

    fn site(&self, host: &str) -> Option<&Site> {
        self.sites.get(&key(host)?)
    }
}

/// The host as `browsing::host` has it (lower case, without `www.`), so that
/// a site is the same here as where the person allows an agent to go. `None`
/// for what is not a host: nothing is allowed there and nothing is stored.
fn key(host: &str) -> Option<String> {
    // Part of a URL would be read as another host.
    if host.contains(['/', '\\', '?', '#', '@']) {
        return None;
    }
    // WebKit may give an IPv6 address without its brackets.
    if host.matches(':').count() > 1 && !host.starts_with('[') {
        return browsing::host(&format!("https://[{host}]"));
    }
    browsing::host(&format!("https://{host}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [Kind; 3] = [Kind::Camera, Kind::Microphone, Kind::Location];

    /// An empty folder of the test's own.
    fn folder(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-sitesettings-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn each_kind_is_allowed_by_itself() {
        for kind in KINDS {
            let mut s = Sites::default();
            assert!(!s.allowed("meet.test", kind));
            s.allow("meet.test", kind);
            for other in KINDS {
                assert_eq!(s.allowed("meet.test", other), other == kind, "{kind:?} {other:?}");
            }
            assert!(!s.allowed("other.test", kind));
            assert!(!s.ads_off("meet.test"));
        }
    }

    #[test]
    fn a_host_is_the_same_however_it_is_written() {
        let mut s = Sites::default();
        s.allow("WWW.Meet.Test", Kind::Camera);
        for host in ["meet.test", "www.meet.test", "MEET.test.", "meet.test:8443"] {
            assert!(s.allowed(host, Kind::Camera), "{host}");
        }
        // Another site, or no host at all.
        for host in ["a.meet.test", "meet.test.evil.test", "notmeet.test", "test", "", "https://meet.test", "x@meet.test", "meet.test/", "meet%2etest"] {
            assert!(!s.allowed(host, Kind::Camera), "{host}");
        }
        s.allow("::1", Kind::Location);
        assert!(s.allowed("[::1]", Kind::Location));
        // What is not a host is not stored.
        let mut none = Sites::default();
        for host in ["", "https://meet.test/", "a b"] {
            none.allow(host, Kind::Camera);
            none.set_ads_off(host, true);
        }
        assert_eq!(none, Sites::default());
    }

    #[test]
    fn ads_turned_on_again() {
        let mut s = Sites::default();
        s.set_ads_off("www.news.test", true);
        assert!(s.ads_off("news.test"));
        assert!(!s.allowed("news.test", Kind::Camera));
        s.set_ads_off("news.test", false);
        // Nothing is kept of a site with nothing settled.
        assert_eq!(s, Sites::default());
        s.allow("news.test", Kind::Camera);
        s.set_ads_off("news.test", true);
        s.set_ads_off("news.test", false);
        assert!(s.allowed("news.test", Kind::Camera));
    }

    #[test]
    fn saved_and_read_back() {
        let dir = folder("save");
        let path = dir.join("site-permissions.json");
        let mut s = Sites::default();
        s.allow("meet.test", Kind::Camera);
        s.allow("meet.test", Kind::Microphone);
        s.set_ads_off("news.test", true);
        s.save(&path).unwrap();
        assert_eq!(Sites::load(&path), s);
        s.set_ads_off("news.test", false);
        s.save(&path).unwrap();
        assert_eq!(Sites::load(&path), s);
        // Nothing is left beside it.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_zoom_is_kept_by_host() {
        let dir = folder("zoom");
        let path = dir.join("site-permissions.json");
        let mut s = Sites::default();
        assert_eq!(s.zoom("news.test"), 1.0);
        assert!(s.set_zoom("www.news.test", 1.5));
        assert!(!s.set_zoom("news.test", 1.5));
        assert!(!s.set_zoom("not a host", 1.5));
        assert_eq!((s.zoom("news.test"), s.zoom("other.test")), (1.5, 1.0));
        s.save(&path).unwrap();
        assert_eq!(Sites::load(&path), s);
        // Back at 100% nothing is kept of the site.
        assert!(s.set_zoom("news.test", 1.0));
        assert_eq!(s, Sites::default());
        // By hand: a zoom no page can have is none, the rest stays. A file
        // from before zooms were kept is read as it is.
        std::fs::write(&path, r#"{"sites": {"a.test": {"ads_allowed": true, "zoom": 900.0}, "b.test": {"zoom": -1.0}, "c.test": {"ads_allowed": true}}}"#).unwrap();
        let mut want = Sites::default();
        want.set_ads_off("a.test", true);
        want.set_ads_off("c.test", true);
        assert_eq!(Sites::load(&path), want);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_or_broken_file_allows_nothing() {
        let dir = folder("broken");
        let path = dir.join("site-permissions.json");
        assert_eq!(Sites::load(&path), Sites::default());
        for text in [&b""[..], b"{", b"{\"sites\": 1}", b"{\"sites\": {\"a.test\": {\"camera\": \"maybe\"}}}", b"\xff\xfe"] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(Sites::load(&path), Sites::default(), "{text:?}");
        }
        // By hand: hosts that are none are dropped, unknown fields let be.
        let text = r#"{"sites": {
            "a.test": {"camera": "always", "later": 1},
            "https://b.test/": {"camera": "always"},
            "c.test": {}
        }}"#;
        std::fs::write(&path, text).unwrap();
        let mut want = Sites::default();
        want.allow("a.test", Kind::Camera);
        assert_eq!(Sites::load(&path), want);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
