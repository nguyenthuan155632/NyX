//! Another agent like one that is there, in a tab of its own: what is typed into the
//! shell of that tab, and when. The tab is opened in `app::remote::like`.

use std::path::PathBuf;
use std::time::Duration;

use nyx_agents::{Agent, Info, start};

use crate::agents::{KEPT, NOBODY};

/// How often it is seen whether the shell of the new tab reads what is typed.
pub const LOOKS: Duration = Duration::from_millis(50);
/// How long a shell may take to say so. One that never does gets the command then.
const SAYS: Duration = Duration::from_secs(5);
/// How long its files may run something else before it is given up.
const WAITS: Duration = Duration::from_secs(30);

const NO_FOLDER: &str = "it is not known in which folder this agent works";

/// An agent that is to be started.
#[derive(Debug, PartialEq, Eq)]
pub struct Start {
    pub folder: PathBuf,
    /// For the shell, without the Return.
    pub line: String,
}

/// One like `agent`, which is the one in a pane if there is any, or why there is none.
/// `kept`: that pane is kept on the Mac.
pub fn like(kept: bool, agent: Option<Agent>, info: &Info, folder: Option<PathBuf>) -> Result<Start, String> {
    if kept {
        return Err(KEPT.into());
    }
    let agent = agent.ok_or(NOBODY)?;
    let folder = info.cwd.clone().or(folder).ok_or(NO_FOLDER)?;
    if !folder.is_dir() {
        return Err(format!("the folder of this agent is gone: {}", folder.display()));
    }
    Ok(Start { folder, line: start::like(agent, info) })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Wait,
    Type,
    GiveUp,
}

/// What to do with the command `since` the tab was opened. `front`: its shell has the
/// terminal, and not a program that its files run. `edits`: it asked for pasted text to be
/// marked, as a shell does once it reads a line. What is typed before that may be lost, or
/// shows twice.
pub fn next(front: bool, edits: bool, since: Duration) -> Next {
    match (front, edits) {
        (true, true) => Next::Type,
        (true, false) if since >= SAYS => Next::Type,
        (false, _) if since >= WAITS => Next::GiveUp,
        _ => Next::Wait,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here() -> Option<PathBuf> {
        Some(std::env::temp_dir())
    }

    #[test]
    fn it_starts_in_the_folder_where_the_other_works() {
        let odd = std::env::temp_dir().join(format!("nyx like it's \"{}\"", std::process::id()));
        std::fs::create_dir_all(&odd).unwrap();
        let info = Info { cwd: Some(odd.clone()), mode: Some("plan".into()), ..Info::default() };
        // The tab opens there, so the line does not name it.
        assert_eq!(like(false, Some(Agent::Claude), &info, here()), Ok(Start { folder: odd.clone(), line: "claude --permission-mode plan".into() }));
        std::fs::remove_dir(&odd).unwrap();
        assert!(like(false, Some(Agent::Claude), &info, here()).unwrap_err().contains("is gone"));
        // One without hooks says no folder: it is that of its pane.
        assert_eq!(like(false, Some(Agent::Codex), &Info::default(), here()), Ok(Start { folder: here().unwrap(), line: "codex".into() }));
    }

    #[test]
    fn what_cannot_be_started_is_refused() {
        let none = Info::default();
        assert_eq!(like(true, Some(Agent::Claude), &none, here()), Err(KEPT.into()));
        assert_eq!(like(false, None, &none, here()), Err(NOBODY.into()));
        assert_eq!(like(false, Some(Agent::Claude), &none, None), Err(NO_FOLDER.into()));
    }

    #[test]
    fn it_is_typed_once_the_shell_reads_it() {
        let after = |front, edits, secs| next(front, edits, Duration::from_secs(secs));
        assert_eq!((after(true, false, 0), after(true, true, 0), after(true, false, 5)), (Next::Wait, Next::Type, Next::Type));
        // A program would get it.
        assert_eq!((after(false, true, 6), after(false, true, 30)), (Next::Wait, Next::GiveUp));
    }
}
