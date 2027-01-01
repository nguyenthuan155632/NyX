//! What a phone does with the tabs, checked before the host is asked.

use serde_json::Value;

use super::shared::Shared;
use super::terminal::{Outcome, value};
use crate::agent::AgentStarted;
use crate::clip::check;
use crate::closing::Closing;
use crate::limits::{MAX_ID, MAX_LINE, MAX_REPLY};
use crate::tabs::NewSession;

pub(crate) const NO_SESSIONS: &str = "this NyX does not start sessions";
pub(crate) const NO_TAB_MENU: &str = "this NyX does not rename or close tabs";

pub(crate) fn options(shared: &Shared) -> Outcome {
    value(shared.host.session_options()?.tidy())
}

/// What is not among the options is for the host to refuse: only it knows them.
pub(crate) fn start(shared: &Shared, new: &NewSession) -> Outcome {
    let words = [("name of the folder", Some(&new.folder)), ("name of the program", Some(&new.program)), ("name of the model", new.model.as_ref()), ("effort", new.effort.as_ref()), ("mode", new.mode.as_ref())];
    words.into_iter().filter_map(|(what, word)| Some((what, word?))).try_for_each(|(what, word)| check(what, word, MAX_ID))?;
    new.prompt.as_ref().map_or(Ok(()), |prompt| check("text", prompt, MAX_REPLY))?;
    value(AgentStarted { pane: shared.host.new_session(new)? })
}

pub(crate) fn rename(shared: &Shared, tab: u64, name: &str) -> Outcome {
    check("name", name, MAX_LINE)?;
    shared.host.rename_tab(tab, name).map(Value::from)
}

pub(crate) fn close(shared: &Shared, tab: u64, force: bool, listed: Option<&str>) -> Outcome {
    listed.map_or(Ok(()), |listed| check("listed", listed, MAX_ID))?;
    let Closing { answer, listed } = shared.host.close_tab(tab, force, listed)?;
    value(Closing { answer: answer.tidy(), listed })
}
