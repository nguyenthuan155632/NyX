//! Whose conversation it is.

/// The agent in a pane, or a subagent of it. All of what follows a conversation
/// is the same for both.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Whose {
    pub pane: u64,
    /// The step that started the subagent.
    pub sub: Option<String>,
}

impl Whose {
    pub(crate) fn sub(pane: u64, item: impl Into<String>) -> Self {
        Self { pane, sub: Some(item.into()) }
    }
}

/// The agent itself.
impl From<u64> for Whose {
    fn from(pane: u64) -> Self {
        Self { pane, sub: None }
    }
}
