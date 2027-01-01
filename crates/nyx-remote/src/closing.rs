//! What the person is sure of when a phone closes something by force: what was listed to
//! them, and not what has come up since.

use serde::{Deserialize, Serialize};

/// What came of closing a pane or a tab, with a word for what it says still runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Closing<A> {
    #[serde(flatten)]
    pub answer: A,
    /// Stands for all that `answer` lists. Sent back with `force` it closes only as long as
    /// the list is still the same. A Mac from before there was one leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<String>,
}

impl<A> From<A> for Closing<A> {
    fn from(answer: A) -> Self {
        Self { answer, listed: None }
    }
}
