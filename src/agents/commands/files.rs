//! The files of commands and skills. Nothing outside of the folder they are in is read:
//! of what a link leads to there, only its name is told.

use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use nyx_agents::commands::{Front, is_name, is_skill};
use nyx_remote::{AgentCommand, CommandSource};

/// Most of a file that is read for what it says of itself.
const START: u64 = 64 * 1024;
/// Most of all of them for one agent. Of the others only the name is told.
const BYTES: usize = 16 * 1024 * 1024;
/// Most entries of folders that are looked at for one agent.
const ENTRIES: usize = 3000;
/// How deep the folders of commands may be.
pub(super) const DEEP: usize = 6;

/// What was found.
pub struct Walk {
    /// What is typed before their names.
    sign: char,
    all: Vec<AgentCommand>,
    names: Vec<String>,
    seen: HashSet<String>,
    left: usize,
    bytes: usize,
}

/// Where the way of an entry leads.
pub(super) enum Leads {
    Within(PathBuf),
    /// Out of the folder.
    Away(PathBuf),
}

impl Walk {
    pub fn new(sign: char) -> Self {
        Self { sign, all: Vec::new(), names: Vec::new(), seen: HashSet::new(), left: ENTRIES, bytes: BYTES }
    }

    pub fn done(self) -> (Vec<AgentCommand>, Vec<String>) {
        (self.all, self.names)
    }

    /// The commands in `folder` and the folders in it, each of which is a part of their
    /// names. With `within` the folder is none that a link has outside of that.
    pub fn commands(&mut self, folder: &Path, within: Option<&Path>, prefix: &str, source: CommandSource) {
        if let Some(root) = root(folder, within) {
            self.commands_in(&root, &root, prefix, source, DEEP);
        }
    }

    fn commands_in(&mut self, root: &Path, folder: &Path, prefix: &str, source: CommandSource, deep: usize) {
        for (name, path) in self.entries(folder) {
            let Some(leads) = leads(root, &path) else { continue };
            match (name.strip_suffix(".md"), leads) {
                (Some(name), Leads::Within(path)) if !path.is_dir() => {
                    let front = self.front(&path);
                    self.add(format!("{prefix}{name}"), front, source);
                }
                (Some(name), Leads::Away(_)) if path.is_file() => self.add(format!("{prefix}{name}"), Some(Front::default()), source),
                // Not one that has this one in it: that would go around.
                (None, Leads::Within(path)) if deep > 0 && is_name(&name) && path.is_dir() && !folder.starts_with(&path) => self.commands_in(root, &path, &format!("{prefix}{name}:"), source, deep - 1),
                _ => {}
            }
        }
    }

    /// The skills in `folder`, each a folder with a `SKILL.md`.
    pub fn skills(&mut self, folder: &Path, within: Option<&Path>, prefix: &str, source: CommandSource) {
        let Some(root) = root(folder, within) else { return };
        for (name, path) in self.entries(&root) {
            let file = path.join("SKILL.md");
            match leads(&root, &file) {
                Some(Leads::Within(file)) => {
                    let front = self.front(&file);
                    self.add(format!("{prefix}{name}"), front, source);
                }
                Some(Leads::Away(_)) if file.is_file() => self.add(format!("{prefix}{name}"), Some(Front::default()), source),
                _ => {}
            }
        }
    }

    /// What the file says of itself, of which no more than its start is read. `None` when it
    /// cannot be read.
    fn front(&mut self, path: &Path) -> Option<Front> {
        let start = start(path, START.min(self.bytes as u64))?;
        self.bytes -= start.len();
        Some(Front::of(&String::from_utf8_lossy(&start)))
    }

    /// As much of the start of a file as is read of one. `None` when it cannot be read, or is
    /// no text.
    pub(super) fn text(&mut self, path: &Path) -> Option<String> {
        let most = START.min(self.bytes as u64);
        let start = start(path, most)?;
        self.bytes -= start.len();
        let is_cut = start.len() as u64 == most;
        match std::str::from_utf8(&start) {
            Ok(text) => Some(text.into()),
            // It ends in the middle of a letter.
            Err(error) if is_cut && error.error_len().is_none() => std::str::from_utf8(&start[..error.valid_up_to()]).ok().map(Into::into),
            Err(_) => None,
        }
    }

    /// Of several with one name the first is told.
    fn add(&mut self, name: String, front: Option<Front>, source: CommandSource) {
        let can_be_typed = if self.sign == '$' { is_skill(&name) } else { is_name(&name) };
        let Some(front) = front.filter(|_| can_be_typed) else { return };
        if !self.seen.insert(name.clone()) {
            return;
        }
        if !front.hidden {
            self.all.push(AgentCommand { name: format!("{}{name}", self.sign), aliases: Vec::new(), about: front.description, args: front.argument_hint, source, opens: None });
        }
        self.names.push(name);
    }

    /// The names in `folder` and where they are, in their order.
    pub(super) fn entries(&mut self, folder: &Path) -> Vec<(String, PathBuf)> {
        let Ok(entries) = folder.read_dir() else { return Vec::new() };
        let entries: Vec<_> = entries.take(self.left).flatten().collect();
        self.left -= entries.len().min(self.left);
        let mut named: Vec<_> = entries.into_iter().filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path()))).filter(|(name, _)| !name.starts_with('.')).collect();
        named.sort();
        named
    }

    /// Whether as much was read as may be.
    pub(super) fn is_full(&self) -> bool {
        self.bytes == 0
    }

    /// A skill with this whole name.
    pub(super) fn skill(&mut self, name: String, about: Option<String>) {
        self.add(name, Some(Front { description: about, ..Front::default() }), CommandSource::Skill);
    }
}

/// `folder` without links in its path.
pub(super) fn root(folder: &Path, within: Option<&Path>) -> Option<PathBuf> {
    let real = folder.canonicalize().ok()?;
    let inside = |within: &Path| within.canonicalize().is_ok_and(|within| real.starts_with(within));
    within.is_none_or(inside).then_some(real)
}

/// `None` when it leads to nothing.
pub(super) fn leads(root: &Path, path: &Path) -> Option<Leads> {
    let real = path.canonicalize().ok()?;
    Some(if real.starts_with(root) { Leads::Within(real) } else { Leads::Away(real) })
}

/// At most `most` bytes from the start of a file that is no link, and no pipe that would
/// have NyX wait.
pub(super) fn start(path: &Path, most: u64) -> Option<Vec<u8>> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(most).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}
