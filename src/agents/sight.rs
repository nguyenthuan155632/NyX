//! What is seen of an agent from outside: which process it is, and the file
//! Claude Code keeps of each session that runs. Read on the thread that looks.

use std::path::{Path, PathBuf};

use nyx_agents::Agent;
use nyx_agents::transcript::claude_transcript;
use serde_json::Value;

use super::of_kind;
use crate::instance::agent::Process;
use crate::pilot::destination::Job;

/// Longest file of a session that is read.
const MAX: u64 = 256 * 1024;

/// What was seen of an agent in front.
#[derive(Clone, Debug, PartialEq)]
pub struct Sight {
    pub agent: Agent,
    pub process: Process,
    /// The file Claude Code keeps of its session.
    pub file: Option<String>,
    /// The session in it, and where its transcript should be.
    pub transcript: Option<(String, PathBuf)>,
}

/// The folder of `agent`.
pub(super) fn config(agent: Agent) -> Option<PathBuf> {
    let (named, usual) = match agent {
        Agent::Claude => ("CLAUDE_CONFIG_DIR", ".claude"),
        Agent::Codex => ("CODEX_HOME", ".codex"),
    };
    std::env::var_os(named).filter(|dir| !dir.is_empty()).map(PathBuf::from).or_else(|| Some(dirs::home_dir()?.join(usual)))
}

pub fn of(job: Job) -> Sight {
    let reader = job.reader();
    let agent = of_kind(job.kind);
    let config = config(agent).filter(|_| agent == Agent::Claude);
    let file = config.as_deref().and_then(|config| session_file(config, reader.pid));
    let transcript = config.as_deref().zip(file.as_deref()).and_then(|(config, file)| transcript(config, file));
    Sight { agent, process: Process { pid: reader.pid, started: reader.started }, file, transcript }
}

fn session_file(config: &Path, pid: i32) -> Option<String> {
    let path = config.join("sessions").join(format!("{pid}.json"));
    let small = std::fs::metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() <= MAX);
    small.then(|| std::fs::read_to_string(&path).ok()).flatten()
}

fn transcript(config: &Path, file: &str) -> Option<(String, PathBuf)> {
    let file: Value = serde_json::from_str(file).ok()?;
    let text = |key: &str| file.get(key)?.as_str();
    let id = text("sessionId")?;
    Some((id.into(), claude_transcript(config, Path::new(text("cwd")?), id)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_of_a_session_says_where_its_transcript_is() {
        let config = std::env::temp_dir().join(format!("nyx-sight-{}", std::process::id()));
        std::fs::create_dir_all(config.join("sessions")).unwrap();
        std::fs::write(config.join("sessions/12.json"), r#"{"pid":12,"sessionId":"a-1","cwd":"/w/my.app","status":"idle"}"#).unwrap();
        let file = session_file(&config, 12).unwrap();
        assert_eq!(transcript(&config, &file), Some(("a-1".into(), config.join("projects/-w-my-app/a-1.jsonl"))));
        assert_eq!((session_file(&config, 13), transcript(&config, "{}")), (None, None));
        std::fs::remove_dir_all(config).unwrap();
    }
}
