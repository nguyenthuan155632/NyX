//! A picture as it is sent.
//!
//! Nothing here makes a picture smaller: that is for the host. What is too
//! large is refused.

use serde::{Deserialize, Serialize};

use crate::base64;
use crate::clip;
use crate::limits::{MAX_NAME, MAX_PICTURE, MAX_PICTURE_SIDE};

/// What kind of file the bytes of a picture are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mime {
    #[serde(rename = "image/jpeg")]
    Jpeg,
    #[serde(rename = "image/png")]
    Png,
    #[serde(rename = "image/webp")]
    Webp,
    /// Only of a picture that was one before. A shot never is.
    #[serde(rename = "image/gif")]
    Gif,
}

impl Mime {
    /// As it is written in a message.
    pub fn text(self) -> &'static str {
        match self {
            Mime::Jpeg => "image/jpeg",
            Mime::Png => "image/png",
            Mime::Webp => "image/webp",
            Mime::Gif => "image/gif",
        }
    }
}

/// A width and a height, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// A picture, scaled for the phone that asked for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub mime: Mime,
    /// The file, at most [`MAX_PICTURE`] bytes. In a message it is base64.
    #[serde(with = "base64")]
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The kind of picture that a phone calls `text`.
pub(crate) fn mime(text: &str) -> Result<Mime, String> {
    let known = [Mime::Png, Mime::Jpeg, Mime::Webp, Mime::Gif].into_iter().find(|mime| mime.text() == text);
    known.ok_or_else(|| {
        let mut said = text.to_owned();
        clip::text(&mut said, MAX_NAME);
        format!("a picture is image/png, image/jpeg, image/webp or image/gif, not {said:?}")
    })
}

/// Whether so many bytes may be sent, and else the words in which that is
/// refused.
pub(crate) fn fits(bytes: usize) -> Result<(), String> {
    if bytes <= MAX_PICTURE { Ok(()) } else { Err(format!("the picture is too large to send: {bytes} bytes, and {MAX_PICTURE} at most")) }
}

/// Whether a phone may ask for a picture whose longest side is `max`.
pub(crate) fn side(max: u32) -> Result<(), String> {
    if (1..=MAX_PICTURE_SIDE).contains(&max) { Ok(()) } else { Err(format!("the longest side of a picture is from 1 to {MAX_PICTURE_SIDE} pixels, not {max}")) }
}
