//! What each engine can do for a session on this Mac now. The app finds it out;
//! here it is only told.

use serde_json::json;

use super::Reply;
use super::replies::word;
use crate::browsing::Engine;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Able {
    pub engine: Engine,
    /// It can open a page, or why not.
    pub ready: Result<(), String>,
    /// A page can have cookies and logins apart from all others, or why not. To
    /// share them within a run is no more than two pages with the same ones.
    pub apart: Result<(), String>,
}

impl Able {
    /// Whether a session can have a page, whoever shares its logins, or why not.
    pub fn can(&self) -> Result<(), String> {
        self.ready.clone().and_then(|()| self.apart.clone())
    }
}

impl Reply {
    /// `usual`: the engine of a session that names none.
    pub fn engines(all: &[Able], usual: Engine) -> Reply {
        let good = all.iter().filter(|able| able.can().is_ok()).count();
        let mut text = format!("ok  {good} of {} engines can be used for sessions", all.len());
        let mut rows = Vec::new();
        for able in all {
            let sessions = able.can().is_ok();
            let says = match (&able.ready, &able.apart) {
                (Err(why), _) => format!("not available: {why}"),
                (_, Err(why)) => format!("no sessions of their own: {why}"),
                _ => "available, with isolated sessions and shared auth".into(),
            };
            text.push_str(&format!("\n{}  {says}{}", able.engine.name(), if able.engine == usual { "  used without --engine" } else { "" }));
            rows.push(json!({
                "engine": word(able.engine),
                "available": able.ready.is_ok(),
                "isolated": sessions,
                "shared_auth": sessions,
                "why": able.can().err(),
            }));
        }
        Reply { text, json: json!({ "ok": true, "engines": rows, "default": word(usual) }) }
    }
}
