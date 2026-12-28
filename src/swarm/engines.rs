//! What each engine can do for a session on this Mac now. The app finds it out;
//! here it is only told.

use serde_json::json;

use super::command::USUAL;
use super::replies::word;
use super::{Reply, Storage};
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
    /// Whether a session with this `storage` can have a page, or why not.
    pub fn can(&self, storage: Storage) -> Result<(), String> {
        self.ready.clone().and_then(|()| if storage == Storage::Profile { Ok(()) } else { self.apart.clone() })
    }
}

impl Reply {
    pub fn engines(all: &[Able]) -> Reply {
        let good = all.iter().filter(|able| able.ready.is_ok()).count();
        let mut text = format!("ok  {good} of {} engines can be used for sessions", all.len());
        let mut rows = Vec::new();
        for able in all {
            let apart = able.can(Storage::Isolated);
            let says = match (&able.ready, &able.apart) {
                (Err(why), _) => format!("not available: {why}"),
                (_, Err(why)) => format!("available, with the profile only: {why}"),
                _ => "available, with the profile, isolated or with shared auth".into(),
            };
            text.push_str(&format!("\n{}  {says}{}", able.engine.name(), if able.engine == USUAL { "  used without --engine" } else { "" }));
            rows.push(json!({
                "engine": word(able.engine),
                "available": able.ready.is_ok(),
                "profile": able.ready.is_ok(),
                "isolated": apart.is_ok(),
                "shared_auth": apart.is_ok(),
                "why": apart.err(),
            }));
        }
        Reply { text, json: json!({ "ok": true, "engines": rows, "default": word(USUAL) }) }
    }
}
