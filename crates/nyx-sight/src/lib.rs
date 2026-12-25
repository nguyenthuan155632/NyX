//! Watches a Chromium page continuously and reports only what changed.
//!
//! The parts, each usable without the next:
//!
//! - [`browser`], [`cdp`] and [`page`] start a browser of our own and talk to
//!   it over a pair of pipes. No port is opened, and the person's own browser
//!   and profile are never touched.
//! - [`capture`] keeps the newest frames of a page, as the browser draws them.
//! - [`diff`] finds the tiles in which two frames differ.
//! - [`observe`] decides which changes are worth reporting and when: nothing
//!   for a still page or a blinking caret, the changed parts for a small
//!   change, the whole page made smaller for a large one.
//! - [`rest`] waits for one change and its end, for who asks once.
//! - [`coords`] leads from a pixel of a reported image back to the page.
//! - [`tokens`] estimates what an image costs a vision model.
//! - [`watch`] runs all of it on threads of its own.
//!
//! ```no_run
//! use std::time::Duration;
//! use nyx_sight::{Browser, LaunchOptions, Viewport, Watch};
//!
//! let browser = Browser::launch(&LaunchOptions::default())?;
//! let page = browser.new_page(Viewport::default())?;
//! let watch = Watch::start(&page, Default::default(), Default::default())?;
//! page.set_content("<button>Send</button>")?;
//! while let Some(sight) = watch.next(Duration::from_secs(2))? {
//!     for view in &sight.observation.views {
//!         println!("{:?}: {} bytes", view.map.part, view.to_png()?.len());
//!     }
//! }
//! # Ok::<(), nyx_sight::Error>(())
//! ```

mod activity;
pub mod base64;
pub mod browser;
pub mod capture;
pub mod cdp;
pub mod coords;
pub mod diff;
pub mod error;
pub mod image;
pub mod observe;
mod pace;
pub mod page;
mod regions;
pub mod rest;
pub mod tokens;
pub mod watch;

pub use browser::{Browser, LaunchOptions, find_browser};
pub use capture::{Capture, CaptureOptions};
pub use error::{Error, Result};
pub use image::Image;
pub use observe::{Cause, Observation, ObserveOptions, Observer, Since, View, since};
pub use pace::Gaps;
pub use page::{Encoding, Page, Viewport};
pub use rest::{Moved, Rest};
pub use watch::{Sight, Watch};
