//! Who takes what a phone has an agent do in a repository, and the commit
//! message that an agent answers with.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use nyx_remote::{AgentGone, AgentItem, AgentStatus, AgentView};

use super::prompts;

/// The agent in a pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taker {
    pub pane: u64,
    pub name: String,
    pub folder: Option<PathBuf>,
    pub does: Does,
    /// A phone reads its conversation, and so does NyX for it.
    pub read: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// It has nothing to do.
    Rests,
    Works,
    /// It asks the person something.
    Waits,
    /// Its pane is kept on the Mac, so no phone has it do anything.
    Kept,
}

const NOBODY: &str = "no agent runs in this repository: start one in a tab there";
pub const WAITS: &str = "the agent waits for an answer: answer it first";
pub const NOT_READ: &str = "the agent was asked, but NyX cannot read what it answers: look in its pane (nyx setup lets NyX read it)";
const IS_KEPT: &str = "the agent here is kept on the Mac: ask it there";
const NO_ANSWER: &str = "the agent stopped without a message: look at its conversation";
const ENDED: &str = "the agent ended before it answered";
const TOO_LONG: &str = "the agent is not done yet: its message will be in its conversation";

pub fn works(name: &str) -> String {
    format!("{name} is at work: ask again when it is done")
}

/// The first of `takers` that has nothing to do, or why there is none.
pub fn choose<'a>(takers: impl IntoIterator<Item = &'a Taker>) -> Result<&'a Taker, String> {
    let mut why = NOBODY.to_string();
    for taker in takers {
        match taker.does {
            Does::Rests => return Ok(taker),
            Does::Works => why = works(&taker.name),
            Does::Waits if why == NOBODY || why == IS_KEPT => why = WAITS.into(),
            Does::Kept if why == NOBODY => why = IS_KEPT.into(),
            Does::Waits | Does::Kept => {}
        }
    }
    Err(why)
}

/// How often the conversation is looked at.
const LOOKS: Duration = Duration::from_millis(300);
/// How long the hooks and the transcript of an agent may take to say that it
/// began, or that it said something before it stopped.
const SETTLES: Duration = Duration::from_secs(20);

/// Waits for the commit message an agent was asked for.
pub struct Wait {
    /// The items that were there before it was asked.
    before: HashSet<String>,
    /// The request is in the conversation.
    asked: bool,
    said: Option<String>,
    began: Instant,
    /// Since when it has rested.
    rests: Option<Instant>,
}

impl Wait {
    /// `view` is the conversation before the agent is asked.
    pub fn new(view: &Result<AgentView, AgentGone>, now: Instant) -> Self {
        let before = view.iter().flat_map(|view| &view.items).map(|item| id(item).to_string()).collect();
        Self { before, asked: false, said: None, began: now, rests: None }
    }

    /// How it is with it `now`: the message, once the agent is done.
    pub fn look(&mut self, view: Result<AgentView, AgentGone>, now: Instant) -> Option<Result<String, String>> {
        let Ok(view) = view else { return Some(Err(ENDED.into())) };
        for item in view.items.iter().filter(|item| !self.before.contains(id(item))) {
            match item {
                AgentItem::Prompt { text, .. } if text.contains(prompts::MESSAGE) => (self.asked, self.said) = (true, None),
                AgentItem::Message { markdown, .. } if self.asked => self.said = Some(markdown.clone()),
                _ => {}
            }
        }
        match view.status {
            AgentStatus::Unavailable => return (now.duration_since(self.began) >= SETTLES).then(|| Err(NOT_READ.into())),
            AgentStatus::Stopped { .. } => return Some(Err(ENDED.into())),
            AgentStatus::Finished | AgentStatus::Ready => {}
            _ => {
                self.rests = None;
                return None;
            }
        }
        let since = now.duration_since(*self.rests.get_or_insert(now));
        match self.said.as_deref().and_then(prompts::message_in) {
            // Not between two things it says.
            Some(message) if since >= LOOKS * 2 => Some(Ok(message)),
            None if since >= SETTLES => Some(Err(if self.asked { NO_ANSWER } else { NOT_READ }.into())),
            _ => None,
        }
    }

    /// Looks until it is there, for at most `limit`.
    pub fn answer(mut self, limit: Duration, over: impl Fn() -> bool, view: impl Fn() -> Result<AgentView, AgentGone>) -> Result<String, String> {
        loop {
            if over() {
                return Err(crate::instance::QUITTING.into());
            }
            if let Some(answer) = self.look(view(), Instant::now()) {
                return answer;
            }
            if self.began.elapsed() >= limit {
                return Err(TOO_LONG.into());
            }
            std::thread::sleep(LOOKS);
        }
    }
}

fn id(item: &AgentItem) -> &str {
    match item {
        AgentItem::Prompt { id, .. } | AgentItem::Message { id, .. } => id,
        AgentItem::Step(step) => &step.id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taker(pane: u64, does: Does) -> Taker {
        Taker { pane, name: "claude".into(), folder: None, does, read: true }
    }

    #[test]
    fn only_an_agent_with_nothing_to_do_is_asked() {
        let of = |does: &[Does]| {
            let takers: Vec<Taker> = does.iter().enumerate().map(|(pane, does)| taker(pane as u64, *does)).collect();
            choose(&takers).map(|taker| taker.pane)
        };
        assert_eq!(of(&[Does::Waits, Does::Works, Does::Rests]), Ok(2));
        assert_eq!(of(&[Does::Works, Does::Waits]), Err("claude is at work: ask again when it is done".into()));
        assert_eq!(of(&[Does::Waits]), Err(WAITS.into()));
        assert_eq!(of(&[]), Err(NOBODY.into()));
        assert_eq!((of(&[Does::Kept]), of(&[Does::Kept, Does::Waits]), of(&[Does::Kept, Does::Rests])), (Err(IS_KEPT.into()), Err(WAITS.into()), Ok(1)));
    }

    fn prompt(id: &str, text: &str) -> AgentItem {
        AgentItem::Prompt { id: id.into(), text: text.into(), pictures: Vec::new(), files: Vec::new(), queued: false }
    }

    fn says(id: &str, text: &str) -> AgentItem {
        AgentItem::Message { id: id.into(), markdown: text.into() }
    }

    fn view(status: AgentStatus, items: &[AgentItem]) -> Result<AgentView, AgentGone> {
        Ok(AgentView { status, items: items.to_vec(), ask: None, info: None, agents_running: 0 })
    }

    #[test]
    fn the_message_is_what_it_says_last_once_it_is_done() {
        let now = Instant::now();
        let after = |ms| now + Duration::from_millis(ms);
        let old = [prompt("a", &prompts::message("/shop")), says("b", "```\nOld\n```")];
        let mut wait = Wait::new(&view(AgentStatus::Finished, &old), now);
        // It has not begun yet: what is there is of before.
        assert_eq!(wait.look(view(AgentStatus::Finished, &old), after(700)), None);
        let mut items = old.to_vec();
        items.extend([prompt("c", &prompts::message("/shop")), says("d", "I read the diff.")]);
        assert_eq!(wait.look(view(AgentStatus::Working { activity: None }, &items), after(1000)), None);
        items.push(says("e", "Here it is:\n\n```text\nAdd a cart\n\nIt keeps two things.\n```\n"));
        assert_eq!(wait.look(view(AgentStatus::Waiting, &items), after(2000)), None);
        assert_eq!(wait.look(view(AgentStatus::Finished, &items), after(3000)), None, "it may say more");
        assert_eq!(wait.look(view(AgentStatus::Finished, &items), after(3700)), Some(Ok("Add a cart\n\nIt keeps two things.".into())));
    }

    #[test]
    fn one_that_gives_no_message_is_not_waited_for() {
        let (now, late) = (Instant::now(), Instant::now() + SETTLES);
        let ask = [prompt("c", &prompts::message("/shop"))];
        let new = || Wait::new(&view(AgentStatus::Ready, &[]), now);
        assert_eq!(new().look(Err(AgentGone::Closed), now), Some(Err(ENDED.into())));
        assert_eq!(new().look(view(AgentStatus::Unavailable, &[]), now), None);
        assert_eq!(new().look(view(AgentStatus::Unavailable, &[]), late), Some(Err(NOT_READ.into())));
        let mut wait = new();
        assert_eq!(wait.look(view(AgentStatus::Ready, &ask), now), None);
        assert_eq!(wait.look(view(AgentStatus::Ready, &ask), late), Some(Err(NO_ANSWER.into())));
        assert_eq!(new().answer(Duration::ZERO, || false, || view(AgentStatus::Working { activity: None }, &[])), Err(TOO_LONG.into()));
        assert_eq!(new().answer(Duration::ZERO, || true, || view(AgentStatus::Ready, &[])), Err(crate::instance::QUITTING.into()));
    }
}
