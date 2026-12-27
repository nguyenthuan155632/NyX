//! Pictures of the Mac for a phone: made here, on a thread of the server, of
//! what the thread of the windows gave for them (see `app::remote::look`).

pub mod screen;

use std::sync::mpsc::Receiver;
use std::time::{Duration, SystemTime};

use nyx_remote::{Picture, Shot, Size};

use crate::picture::{self, Image};
use crate::render::Readback;
use crate::scene::Rect;
use crate::webview::browser::{NO_PICTURE, Taken};

pub const PAGES_OFF: &str = "Phones may not see NyX's pages and windows: turn on “Let phones see NyX's pages and windows” in the Phone panel on the Mac";
pub const SCREEN_OFF: &str = "Phones may not see the whole screen: turn on “Let phones see the whole screen” in the Phone panel on the Mac";
pub const PRIVATE: &str = "This page is private: phones do not see it";
pub const PRIVATE_IN: &str = "A private page is open in this window: close it, and it can be seen";
pub const PRIVATE_ON: &str = "A private page is open in NyX: close it, and the screen can be seen";
pub const KEPT_IN: &str = "A pane that is kept on the Mac is in this window: phones do not see it";
pub const KEPT_ON: &str = "A pane that is kept on the Mac is open in NyX: phones do not see the screen meanwhile";
pub const CODE_IN: &str = "The Phone panel shows a code that pairs a phone in this window: close it, and the window can be seen";
pub const CODE_ON: &str = "The Phone panel of NyX shows a code that pairs a phone: close it, and the screen can be seen";
pub const PAGE_TAKES: &str = "A page takes a tap, a scroll, text and a few keys from a phone, and nothing held down with them";
pub const NOT_THERE: &str = "This is not open any more";

/// A picture of a page, which the page is asked for; nothing comes when it is
/// not to be seen after all.
pub type Coming = Receiver<Option<Taken>>;

/// What a picture is made of.
pub enum Sight {
    /// How large the page is, in points.
    Page { size: (f64, f64), picture: Coming },
    /// What NyX drew, and the pages that lie over it, each in its place in
    /// pixels.
    Window { drawn: Readback, pages: Vec<(Rect, Coming)> },
    /// macOS is asked for it.
    Screen { id: u32, width: u32, height: u32 },
}

/// Where a phone does something to a window or a screen, and how.
pub struct Reach {
    pub steps: Vec<super::hands::Step>,
    /// That of the phone, and that of what it does now.
    pub permits: [super::control::Permit; 2],
}

/// How long a page may take for its picture.
const PATIENCE: Duration = Duration::from_secs(3);

/// The picture of `sight`, with at most `max` pixels on its longest side.
pub fn shot(sight: Sight, max: u32) -> Result<Shot, String> {
    let (picture, width, height) = match sight {
        Sight::Page { size: (width, height), picture } => {
            let image = came(&picture)?;
            (picture::jpeg(&image, max)?, width.round() as u32, height.round() as u32)
        }
        Sight::Window { drawn, pages } => {
            let drawn = drawn.read().and_then(|pixels| Image::drawn(&pixels)).ok_or("NyX could not draw this window")?;
            // One that gives no picture is a patch.
            let pages: Vec<_> = pages.into_iter().map(|(place, coming)| (place, came(&coming).ok())).collect();
            (picture::together(&drawn, &pages, max)?, drawn.width(), drawn.height())
        }
        Sight::Screen { id, width, height } => {
            let (w, h) = picture::small(width, height, max);
            (picture::jpeg(&screen::take(id, w, h)?, max)?, width, height)
        }
    };
    let taken = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let Picture { mime, data, width: w, height: h } = picture;
    Ok(Shot { mime, data, width: w, height: h, taken, of: Size { width, height } })
}

fn came(picture: &Coming) -> Result<Image, String> {
    use std::sync::mpsc::RecvTimeoutError::*;
    match picture.recv_timeout(PATIENCE) {
        Ok(taken) => taken.and_then(|taken| taken.drawn()).ok_or_else(|| NO_PICTURE.into()),
        Err(Timeout) => Err("the page gave no picture in time".into()),
        Err(Disconnected) => Err(PRIVATE.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::panel::{SEE_PAGES, SEE_SCREEN};

    #[test]
    fn a_refusal_names_its_switch() {
        assert!(PAGES_OFF.contains(SEE_PAGES) && SCREEN_OFF.contains(SEE_SCREEN));
    }

    #[test]
    fn a_page_says_how_large_it_is_and_one_that_became_private_is_not_sent() {
        let (send, picture) = std::sync::mpsc::sync_channel(1);
        let mut png = nyx_sight::Image { width: 200, height: 100, rgb: vec![9; 200 * 100 * 3] };
        png.rgb[0] = 0;
        send.send(Some(Taken::Png(png.to_png().unwrap().into()))).unwrap();
        // Two pixels a point.
        let shot = shot(Sight::Page { size: (100.0, 50.0), picture }, 80).unwrap();
        assert_eq!((shot.width, shot.height, shot.of), (80, 40, Size { width: 100, height: 50 }));
        assert!(shot.taken > 0 && shot.data.starts_with(&[0xff, 0xd8]));
        let (send, picture) = std::sync::mpsc::sync_channel::<Option<Taken>>(1);
        drop(send);
        assert_eq!(super::shot(Sight::Page { size: (100.0, 50.0), picture }, 80).err(), Some(PRIVATE.into()));
    }
}
