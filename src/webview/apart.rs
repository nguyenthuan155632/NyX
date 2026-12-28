//! Where what sites keep of a page goes: cookies and logins, storage, caches.

use std::cell::{Cell, OnceCell};
use std::rc::Rc;
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;

use super::browser::Profile;
use super::chrome::Context;

/// Where a page keeps it.
#[derive(Clone)]
pub enum Store {
    /// With the other pages of a profile, those of sessions too.
    Of(Profile),
    /// Apart from all of them, for a session that asked for it.
    Apart(Apart),
}

/// A place that only those pages have that are given it, or a clone of it. It
/// is in memory only, is made with the first page and goes with the last that
/// holds it. Each engine has its own: none hands a login to the other.
#[derive(Clone, Default)]
pub struct Apart(Rc<Places>);

struct Places {
    /// A `WKWebsiteDataStore`.
    webkit: OnceCell<Retained<AnyObject>>,
    chrome: Arc<Context>,
}

thread_local! {
    /// How many there are. Only the main thread has any.
    static THERE: Cell<usize> = const { Cell::new(0) };
}

impl Default for Places {
    fn default() -> Places {
        THERE.set(THERE.get() + 1);
        Places { webkit: OnceCell::new(), chrome: Arc::default() }
    }
}

impl Drop for Places {
    fn drop(&mut self) {
        THERE.set(THERE.get() - 1);
    }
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

    /// How many places there are, of all pages.
    pub fn there() -> usize {
        THERE.get()
    }

    /// Whether both are the same place.
    #[cfg(test)]
    pub fn is(&self, other: &Apart) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
