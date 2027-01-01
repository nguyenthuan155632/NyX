//! What NyX keeps for the new sessions of a phone, over a restart: the folders with
//! projects that phones added, the models that agents ran with, and the folders in which a
//! phone began a session. One file in the state directory has all of it, and only the NyX
//! that has the phones reads and writes it.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use nyx_agents::Agent;
use serde::{Deserialize, Serialize};

use super::models::{self, Models};
use super::repos::id;
use super::workspaces::{FULL, GONE, MOST, THERE};

/// The file, in the state directory.
pub const FILE: &str = "remote-choices.json";
/// Most folders of sessions that are remembered.
const USED: usize = 50;

#[derive(Debug, Default)]
pub struct Choices {
    /// Where it is kept. Without one nothing is.
    file: Option<PathBuf>,
    /// The file was looked at.
    pub loaded: bool,
    parents: Vec<PathBuf>,
    models: Models,
    /// The last one first, with when that was in seconds since 1970.
    used: Vec<(PathBuf, u64)>,
}

/// As it is written. What an older NyX did not write is not there.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct File {
    workspaces: Vec<String>,
    models: Vec<models::Stored>,
    used: Vec<Used>,
}

#[derive(Serialize, Deserialize)]
struct Used {
    folder: String,
    at: u64,
}

/// A path that is no text cannot be written, and nobody can have typed it.
fn text(path: &Path) -> Option<String> {
    path.to_str().map(Into::into)
}

impl Choices {
    /// What `file` has. One that is broken is set aside; one that cannot be read is left
    /// alone, and nothing is kept then. A folder with projects that is in `config` by now is
    /// one of the config file alone: it takes no room of those from phones.
    pub fn load(file: PathBuf, now: u64, config: &[PathBuf]) -> Self {
        let read = match std::fs::read(&file) {
            Ok(read) => read,
            Err(error) if error.kind() == ErrorKind::NotFound => return Self { file: Some(file), loaded: true, ..Self::default() },
            Err(error) => {
                eprintln!("nyx: cannot read {}: {error}", file.display());
                return Self { loaded: true, ..Self::default() };
            }
        };
        let stored: File = match serde_json::from_slice(&read) {
            Ok(stored) => stored,
            Err(error) => {
                eprintln!("nyx: {} is broken: {error}", file.display());
                let aside = file.with_extension("json.broken");
                return Self { file: std::fs::rename(&file, aside).is_ok().then_some(file), loaded: true, ..Self::default() };
            }
        };
        let mut parents: Vec<PathBuf> = Vec::new();
        for path in stored.workspaces.into_iter().map(PathBuf::from) {
            if path.is_absolute() && !config.contains(&path) && !parents.contains(&path) && parents.len() < MOST {
                parents.push(path);
            }
        }
        let used = stored.used.into_iter().take(USED).map(|used| (used.folder.into(), used.at)).collect();
        Self { file: Some(file), loaded: true, parents, models: Models::read(stored.models, now), used }
    }

    pub fn save(&mut self) -> Result<(), String> {
        let file = self.file.as_ref().ok_or("its file cannot be used")?;
        let used = self.used.iter().filter_map(|(folder, at)| Some(Used { folder: text(folder)?, at: *at })).collect();
        let stored = File { workspaces: self.parents.iter().filter_map(|path| text(path)).collect(), models: self.models.stored(), used };
        let written = serde_json::to_vec_pretty(&stored).map_err(|error| error.to_string())?;
        crate::files::write(file, written).map_err(|error| error.to_string())
    }

    /// The folders with projects that phones added, in the order in which they did.
    pub fn parents(&self) -> &[PathBuf] {
        &self.parents
    }

    pub fn models(&self) -> &Models {
        &self.models
    }

    pub fn used(&self) -> &[(PathBuf, u64)] {
        &self.used
    }

    /// Adds the folder at `path`, which was looked at, or says why not.
    pub fn add_parent(&mut self, path: PathBuf) -> Result<(), String> {
        if self.parents.contains(&path) {
            return Err(THERE.into());
        }
        if self.parents.len() >= MOST {
            return Err(FULL.into());
        }
        self.change(|parents| parents.push(path))
    }

    /// Takes out the one with this id.
    pub fn remove_parent(&mut self, which: &str) -> Result<(), String> {
        let at = self.parents.iter().position(|path| id(path) == which).ok_or(GONE)?;
        self.change(|parents| drop(parents.remove(at)))
    }

    /// Changes the list, or nothing when that cannot be written.
    fn change(&mut self, change: impl FnOnce(&mut Vec<PathBuf>)) -> Result<(), String> {
        let before = self.parents.clone();
        change(&mut self.parents);
        self.save().map_err(|why| {
            self.parents = before;
            format!("NyX could not save the list: {why}")
        })
    }

    /// `agent` runs with the model `id`. Whether that is to be saved.
    pub fn saw(&mut self, agent: Agent, id: &str, now: u64) -> bool {
        self.models.saw(agent, id, now)
    }

    /// What transcripts say of agents. Whether that is to be saved.
    pub fn read(&mut self, models: Vec<(Agent, String)>, now: u64) -> bool {
        self.models.add(models, now)
    }

    /// A phone began a session in `folder`.
    pub fn began(&mut self, folder: PathBuf, now: u64) {
        self.used.retain(|(known, _)| *known != folder);
        self.used.insert(0, (folder, now));
        self.used.truncate(USED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("nyx-choices-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn load(&self) -> Choices {
            Choices::load(self.0.join(FILE), NOW, &[])
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn all_of_it_is_there_after_a_restart() {
        let dir = Dir::new("restart");
        let mut choices = dir.load();
        choices.add_parent("/Users/me/b".into()).unwrap();
        choices.add_parent("/Users/me/a".into()).unwrap();
        assert!(choices.saw(Agent::Claude, "claude-opus-5-6", NOW));
        for folder in ["/one", "/two", "/one"] {
            choices.began(folder.into(), NOW);
        }
        choices.save().unwrap();
        let mut again = dir.load();
        assert_eq!(again.parents(), [PathBuf::from("/Users/me/b"), "/Users/me/a".into()]);
        assert_eq!(again.models().of(Agent::Claude).collect::<Vec<_>>(), ["claude-opus-5-6"]);
        assert_eq!(again.used(), [("/one".into(), NOW), ("/two".into(), NOW)]);
        again.remove_parent(&id(Path::new("/Users/me/b"))).unwrap();
        assert_eq!(again.remove_parent(&id(Path::new("/Users/me/b"))), Err(GONE.into()));
        assert_eq!(dir.load().parents(), [PathBuf::from("/Users/me/a")]);
    }

    #[test]
    fn a_folder_is_in_the_list_once_and_there_are_not_too_many() {
        let dir = Dir::new("bounds");
        let mut choices = dir.load();
        for n in 0..MOST {
            choices.add_parent(format!("/Users/me/{n}").into()).unwrap();
        }
        assert_eq!(choices.add_parent("/Users/me/0".into()), Err(THERE.into()));
        assert_eq!(choices.add_parent("/Users/me/more".into()), Err(FULL.into()));
        for n in 0..USED + 5 {
            choices.began(format!("/{n}").into(), NOW);
        }
        assert_eq!((choices.used().len(), &choices.used()[0].0), (USED, &PathBuf::from("/54")));
    }

    #[test]
    fn a_list_that_cannot_be_written_stays_as_it_was() {
        let dir = Dir::new("write");
        let mut choices = dir.load();
        choices.add_parent("/Users/me/a".into()).unwrap();
        // A folder has its name.
        std::fs::remove_file(dir.0.join(FILE)).unwrap();
        std::fs::create_dir_all(dir.0.join(FILE).join("theirs")).unwrap();
        assert!(choices.add_parent("/Users/me/b".into()).unwrap_err().starts_with("NyX could not save the list: "));
        assert_eq!(choices.parents(), [PathBuf::from("/Users/me/a")]);
        // And one that cannot be read is not replaced.
        assert!(dir.load().add_parent("/Users/me/b".into()).is_err());
        assert!(dir.0.join(FILE).join("theirs").exists());
    }

    #[test]
    fn a_broken_file_is_set_aside_and_what_is_wrong_in_it_passed_over() {
        let dir = Dir::new("broken");
        std::fs::write(dir.0.join(FILE), "no list").unwrap();
        dir.load().add_parent("/Users/me/a".into()).unwrap();
        assert_eq!(std::fs::read(dir.0.join("remote-choices.json.broken")).unwrap(), b"no list");
        std::fs::write(dir.0.join(FILE), r#"{"workspaces":["work","/a","/a"],"new":1}"#).unwrap();
        assert_eq!(dir.load().parents(), [PathBuf::from("/a")]);
    }
}
