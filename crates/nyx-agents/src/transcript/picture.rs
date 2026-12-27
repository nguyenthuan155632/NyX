//! The pictures of a conversation. A transcript has most of them in it, as
//! base64, and some only by the name of a file. Only where one is is kept, and
//! its bytes are read when somebody wants to see it.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::{DetailRef, base64, limits};
use crate::text::file_name;

/// A picture that belongs to an item, by its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// No other picture of the conversation has it.
    pub id: String,
    pub source: PictureSource,
    /// The name of the file it was read from.
    pub title: Option<String>,
    /// As the transcript calls it, such as `image/png`. Of a file it is what
    /// its name says, and `image/*` when that says nothing.
    pub media_type: String,
    pub place: PicturePlace,
}

/// How a picture came into the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureSource {
    /// The person put it into a prompt.
    Prompt,
    /// The agent read a file.
    Read,
    /// A tool gave it back.
    Tool,
    /// The same, and it is of a screen or a page.
    Screenshot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PicturePlace {
    /// Its base64 in the transcript, without the quotes around it.
    Inline(DetailRef),
    /// The transcript only names the file. It may be another one by now.
    File(PathBuf),
}

/// A picture, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureBytes {
    /// As the bytes say, and as [`Picture::media_type`] when they say nothing.
    pub media_type: String,
    pub bytes: Vec<u8>,
}

impl Picture {
    pub(super) fn file(id: String, source: PictureSource, path: &str) -> Self {
        let end = path.rsplit_once('.').map(|(_, end)| end.to_ascii_lowercase()).unwrap_or_default();
        let media_type = match end.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            _ => "image/*",
        };
        Self { id, source, title: Some(file_name(path).into()), media_type: media_type.into(), place: PicturePlace::File(path.into()) }
    }

    /// The line it was found in starts at `offset` of the file.
    pub(super) fn shift(&mut self, offset: u64) {
        if let PicturePlace::Inline(place) = &mut self.place {
            place.offset += offset;
        }
    }
}

/// The picture whose base64 is `data`, which was read out of `line`. `None`
/// when it is not in there letter by letter.
pub(super) fn inline(id: String, source: PictureSource, media_type: Option<&str>, data: &str, line: &str) -> Option<Picture> {
    let place = DetailRef { offset: line.find(data)? as u64, len: data.len() as u64 };
    Some(Picture { id, source, title: None, media_type: media_type.unwrap_or("image/*").into(), place: PicturePlace::Inline(place) })
}

fn invalid(why: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.into())
}

fn small_enough(bytes: u64) -> io::Result<()> {
    const MIB: u64 = 1024 * 1024;
    let most = limits::PICTURE as u64;
    if bytes <= most { Ok(()) } else { Err(invalid(format!("the picture is too large: {} MiB, and {} MiB at most", bytes.div_ceil(MIB), most / MIB))) }
}

/// The bytes of `picture`, which is of the transcript at `path`. Nothing
/// larger than [`limits::PICTURE`] is read, and of a file nothing that is no
/// picture: what a transcript names may be anything.
pub fn read_picture(path: &Path, picture: &Picture) -> io::Result<PictureBytes> {
    let bytes = match &picture.place {
        PicturePlace::Inline(place) => {
            small_enough((place.len / 4).saturating_mul(3))?;
            let mut file = super::tail::open(path)?;
            let mut text = vec![0; place.len as usize];
            file.seek(SeekFrom::Start(place.offset))?;
            file.read_exact(&mut text)?;
            base64::decode(&text).ok_or_else(|| invalid("the transcript does not have the picture there any more"))?
        }
        PicturePlace::File(file) => {
            // Anything else could have no end, or never begin.
            if !file.is_absolute() || !std::fs::metadata(file)?.is_file() {
                return Err(invalid("the picture is no file"));
            }
            let mut bytes = Vec::new();
            File::open(file)?.take(limits::PICTURE as u64 + 1).read_to_end(&mut bytes)?;
            small_enough(bytes.len() as u64)?;
            if media_type(&bytes).is_none() {
                return Err(invalid("the file is no picture"));
            }
            bytes
        }
    };
    let media_type = media_type(&bytes).unwrap_or(&picture.media_type).into();
    Ok(PictureBytes { media_type, bytes })
}

/// What `bytes` begin as.
fn media_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}
