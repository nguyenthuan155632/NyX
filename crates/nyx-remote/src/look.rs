//! Pictures of what is on the Mac: what can be looked at, a shot of it, and
//! what a phone does to a page that it looks at.
//!
//! As in [`model`](crate::Workspace), the names of the fields are the protocol.

use serde::{Deserialize, Serialize};

use crate::base64;
use crate::clip;
use crate::key::TermKey;
use crate::limits::{MAX_LINE, MAX_OFFERS};
use crate::look_hand::{LookButton, LookMods, LookPlace};
use crate::picture::{Mime, Size};

/// Something to look at, as a phone names it: one of those that
/// [`Host::look_targets`](crate::Host::look_targets) gave, or one that was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LookTarget {
    #[serde(rename = "type")]
    pub kind: LookKind,
    pub id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LookKind {
    /// What a pane shows. The id is that of the pane.
    Pane,
    /// A window of NyX, by its id in the workspace.
    Window,
    /// All that is on one screen of the Mac.
    Screen,
}

/// Something that can be looked at now, with what a person knows it by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum LookOffer {
    /// `kind` is `web` for a page, which can be tapped, `terminal`, or another
    /// word that a phone may not know. `url` is where the page is, without its
    /// query and fragment, which may have secrets in them.
    Pane {
        id: u64,
        title: String,
        kind: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
    /// With `acts` this phone can click and type in it now.
    Window {
        id: u64,
        title: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        acts: bool,
    },
    /// `width` and `height` are in pixels, and `acts` is as for a window.
    Screen {
        id: u64,
        name: String,
        width: u32,
        height: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        acts: bool,
    },
}

/// A picture of something at one moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shot {
    pub mime: Mime,
    /// The file, at most [`MAX_PICTURE`](crate::limits::MAX_PICTURE) bytes. In a
    /// message it is base64.
    #[serde(with = "base64")]
    pub data: Vec<u8>,
    /// Of this picture, in pixels.
    pub width: u32,
    pub height: u32,
    /// When it was taken, in milliseconds since 1970.
    pub taken: u64,
    /// How large that is which it is a picture of, before it was scaled.
    pub of: Size,
}

/// What a phone does to what it looks at. Places and ways are parts of the shot: 1
/// is all of its width, or of its height. A page takes a tap, a scroll, a text, a few
/// of the keys and what is in [`LookNav`], each without anything held down. A window
/// and a screen take all but that last one.
#[derive(Clone, Debug, PartialEq)]
pub enum LookAct {
    /// A click, `x` from the left and `y` from the top, each from 0 to 1.
    Tap { x: f64, y: f64, mods: LookMods },
    /// Scroll on by `dx` to the right and `dy` down, or back when they are less
    /// than 0. Each is at most [`MAX_SCROLL`](crate::limits::MAX_SCROLL).
    Scroll { dx: f64, dy: f64 },
    /// Text for what has the focus, at most
    /// [`MAX_TYPED`](crate::limits::MAX_TYPED) bytes.
    Text(String),
    Key(LookKey, LookMods),
    Nav(LookNav),
    /// Click with a button, `count` times in a row, from 1 to 3.
    Press { x: f64, y: f64, button: LookButton, count: u8, mods: LookMods },
    /// Hold the left button down at `from` and let it go at `to`, `ms` milliseconds
    /// later: at most [`MAX_DRAG`](crate::limits::MAX_DRAG).
    Drag { from: LookPlace, to: LookPlace, ms: u32 },
    /// Have the pointer there, with no button down.
    Move { x: f64, y: f64 },
}

/// The same keys as those of a terminal. A page takes only `Enter`, `Backspace`,
/// `Tab`, `Esc` and the arrows.
pub type LookKey = TermKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LookNav {
    Back,
    Forward,
    Reload,
}

impl LookTarget {
    pub fn pane(id: u64) -> Self {
        Self { kind: LookKind::Pane, id }
    }

    pub fn window(id: u64) -> Self {
        Self { kind: LookKind::Window, id }
    }

    pub fn screen(id: u64) -> Self {
        Self { kind: LookKind::Screen, id }
    }
}

impl Shot {
    /// Whether it shows the same as `other`, whenever each was taken.
    pub(crate) fn shows(&self, other: &Self) -> bool {
        (self.mime, self.width, self.height, self.of) == (other.mime, other.width, other.height, other.of) && self.data == other.data
    }
}

pub(crate) fn tidy_offers(mut offers: Vec<LookOffer>) -> Vec<LookOffer> {
    offers.truncate(MAX_OFFERS);
    for offer in &mut offers {
        match offer {
            LookOffer::Pane { title, kind, url, .. } => {
                clip::text(title, MAX_LINE);
                clip::text(kind, MAX_LINE);
                clip::maybe(url, MAX_LINE);
            }
            LookOffer::Window { title, .. } | LookOffer::Screen { name: title, .. } => {
                clip::text(title, MAX_LINE);
            }
        }
    }
    offers
}
