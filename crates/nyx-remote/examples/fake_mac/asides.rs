//! What the agent thinks and what its terminal says beside the conversation: one of
//! each kind, for a phone to show.

use nyx_remote::{AgentItem, AgentNotice, AgentNoticeKind};

pub fn thought(id: String, text: Option<&str>, seconds: u32) -> AgentItem {
    AgentItem::Thought { id, text: text.map(Into::into), seconds: Some(seconds) }
}

pub fn notice(id: String, kind: AgentNoticeKind, title: Option<&str>, text: Option<&str>) -> AgentItem {
    AgentItem::Notice(AgentNotice { id, kind, title: title.map(Into::into), text: text.map(Into::into) })
}

/// Those at the end of the conversation from before.
pub fn old() -> Vec<AgentItem> {
    use AgentNoticeKind::*;
    let thoughts = [(Some("The tests fail only at night, so it is **the time zone**.\n\nI'll look at how the end is written down."), 12), (None, 3)];
    let notices = [
        (Interrupted, Some("Request interrupted by user"), None),
        (Compacted, Some("Conversation compacted"), None),
        (Summary, None, Some("This session goes on from one that ran out of context.\n\n1. **The request**: fix the login.\n2. **What is done**: the session is read from the cookie.")),
        (Recap, None, Some("The login is fixed. Next is the timeout, which has no test yet.")),
        (Info, Some("Settings were saved"), None),
        (Task, Some("Agent \"Read the cart\" finished"), Some("The cart has **three** places that keep a price:\n\n- `cart.ts`\n- `line.ts`\n- `total.ts`")),
        (Agent, Some("Explore"), Some("Should I read the tests too?")),
        (Scheduled, Some("Running the check that was planned for 9:00"), None),
        (Info, Some("Read docs/login.md (48 lines)"), None),
        (Error, Some("API Error: the limit of this session is reached"), None),
        (Worked, Some("Worked for 2m 3s"), None),
    ];
    let thoughts = thoughts.into_iter().enumerate().map(|(n, (text, seconds))| thought(format!("t{n}"), text, seconds));
    thoughts.chain(notices.into_iter().enumerate().map(|(n, (kind, title, text))| notice(format!("n{n}"), kind, title, text))).collect()
}
