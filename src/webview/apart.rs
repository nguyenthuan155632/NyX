//! Where what sites keep of a page goes: cookies and logins, storage, caches.

use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;

use super::browser::Profile;
use super::chrome::Context;

/// Where a page keeps it.
#[derive(Clone)]
pub enum Store {
    /// With the other pages of a profile.
    Of(Profile),
    /// Apart from all of them.
    Apart(Apart),
}

/// A place that only those pages have that are given it, or a clone of it. It
/// is in memory only, is made with the first page and goes with the last that
/// holds it. Each engine has its own: none hands a login to the other.
#[derive(Clone, Default)]
pub struct Apart(Rc<Places>);

#[derive(Default)]
struct Places {
    /// A `WKWebsiteDataStore`.
    webkit: OnceCell<Retained<AnyObject>>,
    chrome: Arc<Context>,
}

impl Apart {
    /// WebKit's store, as `make` makes it the first time.
    pub(super) fn webkit(&self, make: impl FnOnce() -> Option<Retained<AnyObject>>) -> Option<Retained<AnyObject>> {
        if let Some(store) = self.0.webkit.get() {
            return Some(store.clone());
        }
        let store = make()?;
        Some(self.0.webkit.get_or_init(|| store).clone())
    }

    /// The part of Chrome its pages are in.
    pub fn chrome(&self) -> Arc<Context> {
        self.0.chrome.clone()
    }

    /// Whether both are the same place.
    #[cfg(test)]
    pub fn is(&self, other: &Apart) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
