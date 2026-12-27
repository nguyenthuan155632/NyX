//! A picture that a phone sends to the Mac. It comes in parts, as one message
//! has an end: `upload_begin`, an `upload_chunk` for each part, `upload_end`.
//! What it is good for then is said with the word in [`Uploaded`].

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::id::{hex, unhex};

/// What is uploaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UploadKind {
    #[serde(rename = "image")]
    Image,
}

/// The reply to `upload_begin`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadBegun {
    /// What the other requests about it name. It means nothing on another
    /// connection.
    pub upload: String,
}

/// The reply to `upload_end`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uploaded {
    /// The word for the file, for `agent_reply` and `term_paste_file`. It says
    /// nothing of where that is.
    pub file: String,
    /// How large the picture is, in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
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
