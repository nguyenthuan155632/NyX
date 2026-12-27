//! What a Mac says of the uploads it takes as it says hello, so that a phone can
//! refuse what is too large before any of it is sent.

use serde::{Deserialize, Serialize};

use crate::limits::{MAX_REPLY_FILES, MAX_UPLOAD, MAX_UPLOAD_FILE, MAX_UPLOADS};
use crate::wire::feature;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadLimits {
    /// Most bytes of a picture.
    pub picture: u64,
    /// Most bytes of any other file. `None` from a Mac that takes pictures only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<u64>,
    /// Most of both that go with one text for an agent.
    pub reply_files: u32,
    /// Most that one connection sends at once.
    pub uploads: u32,
}

impl UploadLimits {
    /// Those of a Mac with these `features`, if it takes any upload.
    pub(crate) fn of(features: &[&str]) -> Option<Self> {
        features.contains(&feature::UPLOAD).then(|| Self {
            picture: MAX_UPLOAD as u64,
            file: features.contains(&feature::UPLOAD_FILES).then_some(MAX_UPLOAD_FILE as u64),
            reply_files: MAX_REPLY_FILES as u32,
            uploads: MAX_UPLOADS as u32,
        })
    }
}
