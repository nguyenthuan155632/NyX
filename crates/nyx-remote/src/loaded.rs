//! Something that the app on the phone shows as it was read last.

use serde::{Deserialize, Serialize};

use crate::agent::is_false;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Loaded<T> {
    /// It is being read. The Mac never says so: it sends what there is.
    Loading,
    Ready {
        value: T,
        /// The Mac could not be asked again since. Only the app on the phone
        /// says this, to itself.
        #[serde(default, skip_serializing_if = "is_false")]
        stale: bool,
        /// When it was read, in seconds since 1970.
        #[serde(default, rename = "readAt", skip_serializing_if = "Option::is_none")]
        read_at: Option<u64>,
    },
    /// It could not be read, and why, in words for the person.
    Failed { message: String },
}

impl<T: PartialEq> Loaded<T> {
    /// What was read `at` some time, or why nothing was.
    pub(crate) fn new(read: Result<T, String>, at: u64) -> Self {
        match read {
            Ok(value) => Loaded::Ready { value, stale: false, read_at: Some(at) },
            Err(message) => Loaded::Failed { message },
        }
    }

    /// Whether `other` says the same, whenever it was read.
    pub(crate) fn says(&self, other: &Self) -> bool {
        match (self, other) {
            (Loaded::Ready { value, .. }, Loaded::Ready { value: other, .. }) => value == other,
            _ => self == other,
        }
    }
}
