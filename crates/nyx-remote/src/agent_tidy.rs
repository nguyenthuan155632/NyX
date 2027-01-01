//! A conversation as it is sent: nothing in it longer than it may be.
//!
//! What has an id that is too long is left out, as an id cannot be cut.

use crate::agent::{AgentAsk, AgentInfo, AgentItem, AgentPage, AgentPicture, AgentStatus, AskedBy, EditKind, EditLine, StepDetail, SubAgent};
use crate::clip;
use crate::limits::{MAX_AGENT_BYTES, MAX_AGENT_ITEMS, MAX_DIFF_BYTES, MAX_DIFF_LINES, MAX_ID, MAX_ITEM_PICTURES, MAX_LINE, MAX_OPTIONS, MAX_OUTPUT, MAX_SAID};

impl AgentStatus {
    pub(crate) fn tidy(mut self) -> Self {
        if let AgentStatus::Working { activity: words } | AgentStatus::Stopped { reason: words } = &mut self {
            clip::maybe(words, MAX_LINE);
        }
        self
    }
}

impl AgentInfo {
    pub(crate) fn tidy(mut self) -> Self {
        for words in [&mut self.model, &mut self.effort, &mut self.cost, &mut self.mode, &mut self.cwd, &mut self.branch] {
            clip::maybe(words, MAX_LINE);
        }
        self.context_pct = self.context_pct.map(|used| used.min(100));
        self
    }
}

impl AgentItem {
    pub fn id(&self) -> &str {
        match self {
            AgentItem::Prompt { id, .. } | AgentItem::Message { id, .. } | AgentItem::Thought { id, .. } => id,
            AgentItem::Step(step) => &step.id,
            AgentItem::Notice(notice) => &notice.id,
        }
    }

    pub(crate) fn tidy(mut self) -> Option<Self> {
        match &mut self {
            AgentItem::Prompt { text, pictures, files, .. } => {
                clip::text(text, MAX_SAID);
                tidy_pictures(pictures);
                files.truncate(MAX_ITEM_PICTURES);
                for file in files {
                    clip::text(&mut file.name, MAX_LINE);
                }
            }
            AgentItem::Message { markdown, .. } => {
                clip::text(markdown, MAX_SAID);
            }
            AgentItem::Step(step) => {
                step.detail = None;
                clip::text(&mut step.title, MAX_LINE);
                clip::maybe(&mut step.note, MAX_LINE);
                clip::maybe(&mut step.result, MAX_LINE);
                clip::maybe(&mut step.excerpt, MAX_SAID);
                tidy_pictures(&mut step.pictures);
                step.agent = step.agent.take().map(SubAgent::tidy);
            }
            AgentItem::Thought { text, .. } => {
                clip::maybe(text, MAX_SAID);
            }
            AgentItem::Notice(notice) => {
                clip::maybe(&mut notice.title, MAX_LINE);
                clip::maybe(&mut notice.text, MAX_SAID);
            }
        }
        (self.id().len() <= MAX_ID).then_some(self)
    }
}

fn tidy_pictures(pictures: &mut Vec<AgentPicture>) {
    pictures.retain(|picture| picture.id.len() <= MAX_ID);
    pictures.truncate(MAX_ITEM_PICTURES);
    for picture in pictures {
        clip::maybe(&mut picture.title, MAX_LINE);
    }
}

impl SubAgent {
    fn tidy(mut self) -> Self {
        clip::text(&mut self.name, MAX_LINE);
        clip::maybe(&mut self.agent_type, MAX_LINE);
        clip::maybe(&mut self.model, MAX_LINE);
        self.id = self.id.filter(|id| id.len() <= MAX_ID);
        self
    }
}

impl AskedBy {
    fn tidy(mut self) -> Self {
        clip::text(&mut self.name, MAX_LINE);
        clip::maybe(&mut self.agent_type, MAX_LINE);
        self.item = self.item.filter(|item| item.len() <= MAX_ID);
        self
    }
}

impl AgentAsk {
    pub fn id(&self) -> &str {
        match self {
            AgentAsk::Permission(ask) => &ask.id,
            AgentAsk::Choice(ask) => &ask.id,
        }
    }

    pub(crate) fn tidy(mut self) -> Option<Self> {
        match &mut self {
            AgentAsk::Permission(ask) => {
                clip::text(&mut ask.question, MAX_SAID);
                clip::text(&mut ask.tool, MAX_LINE);
                clip::maybe(&mut ask.command, MAX_SAID);
                clip::maybe(&mut ask.folder, MAX_LINE);
                clip::maybe(&mut ask.branch, MAX_LINE);
                ask.agent = ask.agent.take().map(AskedBy::tidy);
            }
            AgentAsk::Choice(ask) => {
                clip::text(&mut ask.question, MAX_SAID);
                ask.options.truncate(MAX_OPTIONS);
                ask.agent = ask.agent.take().map(AskedBy::tidy);
                for option in &mut ask.options {
                    clip::text(&mut option.label, MAX_LINE);
                    clip::maybe(&mut option.note, MAX_LINE);
                }
            }
        }
        (self.id().len() <= MAX_ID).then_some(self)
    }
}

impl AgentPage {
    /// At most `count` items, the last ones.
    pub(crate) fn tidy(self, count: usize) -> Self {
        let mut items: Vec<AgentItem> = self.items.into_iter().filter_map(AgentItem::tidy).collect();
        let cut = clip::last(&mut items, count.min(MAX_AGENT_ITEMS), MAX_AGENT_BYTES);
        Self { items, more: self.more || cut }
    }
}

impl StepDetail {
    /// The end of what was printed, or the beginning of a diff with a gap after
    /// it.
    pub(crate) fn tidy(mut self) -> Self {
        match &mut self {
            StepDetail::Diff { lines } => {
                for line in lines.iter_mut() {
                    clip::text(&mut line.text, MAX_LINE);
                }
                if clip::first(lines, MAX_DIFF_LINES, MAX_DIFF_BYTES) {
                    lines.push(EditLine { kind: EditKind::Gap, text: String::new(), number: None });
                }
            }
            StepDetail::Output { text } => clip::end(text, MAX_OUTPUT),
        }
        self
    }
}
