//! What an agent shall not look at while an envelope is closed: the folder of the other,
//! the transcripts of the agents, and the Councils themselves. It is a help against a
//! mistake, and no wall: a script can read all of it.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use super::desk::Key;
use super::held::Held;

/// Places that belong to others.
pub struct Places {
    folders: Vec<PathBuf>,
}

/// Parts of a command that only make sense to look there.
const WORDS: [&str; 6] = [".claude/projects", ".codex/sessions", "Nyx/councils", "codex queue", "git log --all", "git log --branches"];
/// Fields of a tool that name a file or a folder.
const PATHS: [&str; 4] = ["file_path", "path", "notebook_path", "pattern"];

impl Places {
    pub fn of(held: &Held, key: &Key, councils: &Path) -> Self {
        let seats = held.now.state(&key.0).map(|state| state.seats.as_slice()).unwrap_or_default();
        let folder = |seat: &nyx_council::Seat| seat.occupant().map(|occupant| PathBuf::from(&occupant.folder)).filter(|folder| folder.is_absolute());
        let own = seats.iter().find(|seat| seat.id == key.1).and_then(folder);
        let others = seats.iter().filter(|seat| seat.id != key.1).filter_map(folder);
        // In one folder nothing can be kept apart.
        let apart = |folder: &PathBuf| own.as_ref().is_none_or(|own| !own.starts_with(folder));
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let transcripts = home.into_iter().flat_map(|home| [home.join(".claude/projects"), home.join(".codex/sessions")]);
        Self { folders: others.filter(apart).chain(transcripts).chain([councils.to_path_buf()]).collect() }
    }

    fn has(&self, path: &str, cwd: Option<&Path>) -> bool {
        let home = || std::env::var_os("HOME").map(PathBuf::from);
        let path = match path.strip_prefix("~/") {
            Some(rest) => home().map(|home| home.join(rest)).unwrap_or_default(),
            None => cwd.unwrap_or(Path::new("/")).join(path),
        };
        let path = plain(&path);
        self.folders.iter().any(|folder| path.starts_with(folder))
    }
}

/// Without `.` and `..`, and without asking the disk.
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(out.pop()),
            Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

/// The command in what a tool was given, as one line.
fn command(input: &Value) -> Option<String> {
    match input.get("command").or_else(|| input.get("cmd"))? {
        Value::String(line) => Some(line.clone()),
        Value::Array(words) => Some(words.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
        _ => None,
    }
}

/// If it is a command that speaks to the Council.
pub fn speaks(input: &Value) -> bool {
    command(input).is_some_and(|line| line.contains("council"))
}

/// If a tool looks where it should not.
pub fn stops(tool: &str, input: &Value, cwd: Option<&Path>, places: &Places) -> bool {
    if let Some(line) = command(input) {
        // A patch names its files in the same field.
        let named = || places.folders.iter().filter_map(|folder| folder.to_str()).any(|folder| line.contains(folder));
        return WORDS.iter().any(|word| line.contains(word)) || named();
    }
    if tool.starts_with("mcp__") {
        return false;
    }
    PATHS.iter().filter_map(|key| input.get(key)?.as_str()).any(|path| places.has(path, cwd))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn places() -> Places {
        Places { folders: ["/w/b", "/Users/x/.codex/sessions", "/data/councils"].map(PathBuf::from).to_vec() }
    }

    fn stops(tool: &str, input: Value) -> bool {
        super::stops(tool, &input, Some(Path::new("/w/a")), &places())
    }

    #[test]
    fn a_file_tool_stays_out_of_the_folder_of_the_other() {
        for (tool, input) in [
            ("Read", json!({ "file_path": "/w/b/src/x.rs" })),
            ("Read", json!({ "file_path": "../b/src/x.rs" })),
            ("Grep", json!({ "pattern": "fn", "path": "/w/a/../b" })),
            ("Glob", json!({ "pattern": "/w/b/**/*.rs" })),
            ("Read", json!({ "file_path": "/Users/x/.codex/sessions/2026/a.jsonl" })),
            ("Read", json!({ "file_path": "/data/councils/cn_1/sealed/x.json" })),
        ] {
            assert!(stops(tool, input.clone()), "{input}");
        }
        for (tool, input) in [
            ("Read", json!({ "file_path": "/w/a/src/x.rs" })),
            ("Read", json!({ "file_path": "/w/bc/x.rs" })),
            ("Read", json!({ "file_path": "b/x.rs" })),
            ("Grep", json!({ "pattern": "council" })),
            ("Task", json!({ "prompt": "read /w/b" })),
            ("mcp__db__read", json!({ "path": "/w/b" })),
            ("Read", json!({})),
        ] {
            assert!(!stops(tool, input.clone()), "{input}");
        }
    }

    #[test]
    fn a_command_that_names_such_a_place_is_stopped() {
        for line in ["cat /w/b/x", "ls ~/.claude/projects", "codex queue --thread t", "git log --all", "rg x '$HOME/.codex/sessions'"] {
            assert!(stops("Bash", json!({ "command": line })), "{line}");
            assert!(stops("shell", json!({ "command": ["bash", "-lc", line] })), "{line}");
        }
        for line in ["cargo test", "git log -3", "nyx council inbox"] {
            assert!(!stops("Bash", json!({ "command": line })), "{line}");
        }
        assert!(speaks(&json!({ "command": "nyx council stand d1@1#abcdef agree" })));
        assert!(!speaks(&json!({ "command": "ls" })) && !speaks(&json!({ "file_path": "council" })));
    }
}
