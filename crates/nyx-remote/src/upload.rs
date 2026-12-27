//! A picture, or another file, that a phone sends to the Mac. It comes in parts, as one message
//! has an end: `upload_begin`, an `upload_chunk` for each part, `upload_end`.
//! What it is good for then is said with the word in [`Uploaded`].

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::id::{hex, unhex};
use crate::limits::{MAX_UPLOAD, MAX_UPLOAD_FILE};

/// What is uploaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UploadKind {
    /// One of the pictures in [`Mime`](crate::Mime), which the Mac looks into.
    #[serde(rename = "image")]
    Image,
    /// Any file. Nobody looks into it, so it may be a picture too. Only with
    /// [`feature::UPLOAD_FILES`](crate::feature::UPLOAD_FILES).
    #[serde(rename = "file")]
    File,
}

impl UploadKind {
    /// As a refusal calls it.
    pub(crate) fn noun(self) -> &'static str {
        match self {
            UploadKind::Image => "picture",
            UploadKind::File => "file",
        }
    }

    /// Most bytes of one.
    pub fn most(self) -> usize {
        match self {
            UploadKind::Image => MAX_UPLOAD,
            UploadKind::File => MAX_UPLOAD_FILE,
        }
    }
}

/// The reply to `upload_begin`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadBegun {
    /// What the other requests about it name. It means nothing on another
    /// connection.
    pub upload: String,
}

/// The reply to `upload_end`. Of a picture it has how large that is, and of
/// another file its name, its size and its kind.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uploaded {
    /// The word for the file, for `agent_reply` and `term_paste_file`. It says
    /// nothing of where that is.
    pub file: String,
    /// How large the picture is, in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// What it is shown as: the name that the phone gave, cleaned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// In bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<UploadKind>,
}

/// The SHA-256 of what comes part by part.
#[derive(Clone, Default)]
pub(crate) struct Sum(Sha256);

impl Sum {
    pub(crate) fn add(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    pub(crate) fn is(self, sum: &[u8; 32]) -> bool {
        self.0.finalize()[..] == sum[..]
    }
}

/// The SHA-256 of `bytes` as it is written in a message.
pub(crate) fn sum(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// What `text` says, when it is one.
pub(crate) fn read_sum(text: &str) -> Option<[u8; 32]> {
    unhex(text)
}
