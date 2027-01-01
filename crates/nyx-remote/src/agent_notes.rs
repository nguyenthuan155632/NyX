//! The notes of a conversation: what the agent thought, and what its terminal says
//! beside it. They came after the first apps, which do not understand them. For those
//! they are taken out here, so that they get what they always got.

use crate::agent::{AgentChange, AgentItem, AgentNotice, AgentNoticeKind, AgentPage, AgentView};
use crate::limits::MAX_AGENT_ITEMS;

impl AgentItem {
    /// Whether only a phone that knows [`AGENT_NOTES`](crate::feature::AGENT_NOTES) is
    /// sent this.
    pub fn is_note(&self) -> bool {
        match self {
            AgentItem::Thought { .. } => true,
            AgentItem::Notice(notice) => notice.kind != AgentNoticeKind::Error,
            _ => false,
        }
    }
}

/// What is left of a notice is an error, which those phones know as something the agent says.
fn plain(items: Vec<AgentItem>) -> Vec<AgentItem> {
    let said = |item| match item {
        AgentItem::Notice(AgentNotice { id, title, text, .. }) => AgentItem::Message { id, markdown: text.or(title).unwrap_or_default() },
        other => other,
    };
    items.into_iter().filter(|item| !item.is_note()).map(said).collect()
}

impl AgentView {
    pub(crate) fn plain(self) -> Self {
        Self { items: plain(self.items), ..self }
    }
}

impl AgentChange {
    pub(crate) fn plain(self) -> Self {
        Self { upserts: plain(self.upserts), ..self }
    }
}

/// The `count` items before the one with the id `before` that are not notes, or some
/// more. `read` gives all there are. It is asked until there are enough, as a phone
/// takes an empty page for the beginning.
pub(crate) fn plain_page(before: &str, count: u32, read: impl Fn(&str, u32) -> Result<AgentPage, String>) -> Result<AgentPage, String> {
    let mut page = read(before, count)?;
    let mut items = Vec::new();
    loop {
        let first = page.items.first().map(|item| item.id().to_owned());
        items.splice(..0, plain(page.items));
        let Some(first) = first.filter(|_| page.more && items.len() < count as usize) else {
            return Ok(AgentPage { items, more: page.more });
        };
        page = match read(&first, MAX_AGENT_ITEMS as u32) {
            Ok(page) => page,
            // What was read is good. The phone asks for the rest when it gets there.
            Err(_) if !items.is_empty() => return Ok(AgentPage { items, more: true }),
            Err(error) => return Err(error),
        };
    }
}
