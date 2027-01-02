//! The `[remote]` table: whether phones can reach NyX, and where.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::{path, save_to, with_keys};
use crate::remote::{models::MODELS, workspaces::MOST as WORKSPACES};

/// Where phones look for a Mac that says nothing else.
pub const PORT: u16 = 47600;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Remote {
    /// Unset until the person opens the pairing for the first time, which turns
    /// it on: nothing listens on a Mac whose owner never asked for it. Once it
    /// says `false`, only the person turns it on again.
    pub enabled: Option<bool>,
    pub port: u16,
    /// Phones get pictures of the pages and windows of NyX.
    pub show_pages: bool,
    /// And of a whole screen, with whatever else is on it: only the person turns
    /// that on.
    pub show_screen: bool,
    /// Phones send pictures and other files, for an agent or a terminal.
    pub take_pictures: bool,
    /// For a phone that wants to know how much of their limits the agents have used, NyX
    /// asks their vendors, with the login that each agent keeps on the Mac. Whatever else than
    /// `true` the file says is no: see `forbids_asking`.
    pub ask_usage: bool,
    /// The folders whose projects phones can begin a session in, such as `~/workspaces`.
    /// Whole paths once they were checked.
    pub workspaces: Vec<PathBuf>,
    /// Models that are offered for one before the others.
    pub models: OwnModels,
}

/// Those of the person, by the agent that takes them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OwnModels {
    pub claude: Vec<String>,
    pub codex: Vec<String>,
}

impl Default for Remote {
    fn default() -> Self {
        Self { enabled: None, port: PORT, show_pages: true, show_screen: false, take_pictures: true, ask_usage: true, workspaces: Vec::new(), models: OwnModels::default() }
    }
}

impl Remote {
    pub fn on(&self) -> bool {
        self.enabled == Some(true)
    }

    pub(super) fn check(&mut self, warnings: &mut Vec<String>) {
        if self.port == 0 {
            self.port = PORT;
            warnings.push(format!("remote.port: 0 is no port; using {PORT}"));
        }
        self.workspaces = folders(std::mem::take(&mut self.workspaces), dirs::home_dir().as_deref(), warnings);
        for (agent, models) in [("claude", &mut self.models.claude), ("codex", &mut self.models.codex)] {
            models.retain(|id| {
                let is = nyx_agents::offer::is_model(id);
                if !is {
                    warnings.push(format!("remote.models.{agent}: {id:?} is no id of a model; skipped"));
                }
                is
            });
            at_most(models, MODELS, &format!("remote.models.{agent}"), warnings);
        }
    }
}

/// Whether `text`, a config file with a mistake in it, says something else than `true` for
/// `ask_usage`. Whoever wrote `"false"`, `0` or `no` there wants no login to be read, and the
/// default would read it. It is looked for in the lines, as the file may be no TOML.
pub(super) fn forbids_asking(text: &str) -> bool {
    text.lines().any(|line| {
        let code = line.split('#').next().unwrap_or_default();
        let Some((_, rest)) = code.split_once("ask_usage") else { return false };
        let value = rest.trim_start_matches(['"', '\'', ' ', '\t']).strip_prefix('=');
        let word = value.map(|value| value.split([',', '}']).next().unwrap_or_default().trim());
        word != Some("true")
    })
}

/// `listed` as whole paths, each once. Nobody looks here whether they are there: that may
/// take long, and they can come later.
fn folders(listed: Vec<PathBuf>, home: Option<&Path>, warnings: &mut Vec<String>) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    for given in listed {
        let whole: PathBuf = match (given.strip_prefix("~"), home) {
            (Ok(rest), Some(home)) => home.components().chain(rest.components()).collect(),
            _ => given.components().collect(),
        };
        if !whole.is_absolute() {
            warnings.push(format!("remote.workspaces: {given:?} does not begin with ~/ or /; skipped"));
        } else if !folders.contains(&whole) {
            folders.push(whole);
        }
    }
    at_most(&mut folders, WORKSPACES, "remote.workspaces", warnings);
    folders
}

fn at_most<T>(list: &mut Vec<T>, most: usize, key: &str, warnings: &mut Vec<String>) {
    if list.len() > most {
        warnings.push(format!("{key}: only the first {most} are used"));
        list.truncate(most);
    }
}

/// Writes to the config file whether phones can reach NyX.
pub fn save_remote(on: bool) -> Result<(), String> {
    save_to_file(path().ok_or("no home directory")?, on)
}

/// Writes to it whether phones see the pages and windows, and the screen, and
/// whether they send pictures and files.
pub fn save_shown(pages: bool, screen: bool, pictures: bool) -> Result<(), String> {
    write(path().ok_or("no home directory")?, &[("show_pages", pages), ("show_screen", screen), ("take_pictures", pictures)])
}

fn save_to_file(path: PathBuf, on: bool) -> Result<(), String> {
    write(path, &[("enabled", on)])
}

fn write(path: PathBuf, values: &[(&str, bool)]) -> Result<(), String> {
    let values: Vec<_> = values.iter().map(|(key, on)| (*key, on.to_string())).collect();
    save_to(path, "remote", |text| with_keys(text, "remote", &values))
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    #[test]
    fn remote_table() {
        let (cfg, warnings) = parse("");
        assert_eq!((cfg.remote.on(), cfg.remote.enabled, cfg.remote.port, warnings.len()), (false, None, 47600, 0));
        let (cfg, warnings) = parse("[remote]\nenabled = true\nport = 5000\n");
        assert_eq!((cfg.remote.on(), cfg.remote.port, warnings.len()), (true, 5000, 0));
        assert_eq!((cfg.remote.show_pages, cfg.remote.show_screen), (true, false), "a whole screen only once it was turned on");
        let (cfg, warnings) = parse("[remote]\nshow_pages = false\nshow_screen = true\n");
        assert_eq!((cfg.remote.show_pages, cfg.remote.show_screen, warnings.len()), (false, true, 0));
        assert!(cfg.remote.take_pictures && !parse("[remote]\ntake_pictures = false\n").0.remote.take_pictures);
        assert!(cfg.remote.ask_usage && !parse("[remote]\nask_usage = false\n").0.remote.ask_usage);
        for bad in ["port = 0", "port = 70000", "enabled = \"yes\"", "host = \"x\""] {
            let (cfg, warnings) = parse(&format!("cols = 90\n[remote]\n{bad}\n"));
            assert_eq!((cfg.cols, cfg.remote), (90, Remote::default()), "{bad}");
            assert!(warnings.len() == 1 && warnings[0].contains("remote."), "{warnings:?}");
        }
    }

    /// Somebody who wrote anything else than `true` wants no login to be read.
    #[test]
    fn a_mistake_in_asking_for_the_usage_is_a_no() {
        for no in ["\"false\"", "0", "\"true\"", "[true]", "no", "False", "", "true\nask_usage = false", "true false"] {
            let (cfg, warnings) = parse(&format!("[remote]\nport = 5000\nask_usage = {no}\n"));
            assert!(!cfg.remote.ask_usage && !warnings.is_empty(), "{no}: {warnings:?}");
        }
        for no in ["remote = { ask_usage = 0, port = 5000 }", "remote.ask_usage = 0", "[remote]\n\"ask_usage\" = 0", "[[remote]]\nask_usage = false", "[remote.ask_usage]\nx = 1", "[remote]\nask_usage = false\nport = ="] {
            let (cfg, warnings) = parse(no);
            assert!(!cfg.remote.ask_usage && !warnings.is_empty(), "{no}: {warnings:?}");
        }
        let (cfg, warnings) = parse("[remote]\nport = 5000\nask_usage = \"false\"\n");
        assert_eq!((cfg.remote, warnings.len()), (Remote { port: 5000, ask_usage: false, ..Remote::default() }, 1));
        assert!(warnings[0].starts_with("remote.ask_usage: "), "{warnings:?}");
        // One in another place changes nothing of it.
        for yes in ["", "ask_usage = true # false", "ask_usage=true", "# ask_usage = false"] {
            for other in ["port = 0", "show_pages = \"no\"", "x = 1", "port = ="] {
                let (cfg, warnings) = parse(&format!("[remote]\n{yes}\n{other}\n"));
                assert!(cfg.remote.ask_usage && warnings.len() == 1, "{yes} {other}: {warnings:?}");
            }
        }
        assert!(parse("remote = { ask_usage = true, port = 0 }").0.remote.ask_usage);
    }

    #[test]
    fn folders_with_projects_are_whole_paths() {
        let home = dirs::home_dir().unwrap();
        let (cfg, warnings) = parse("[remote]\nworkspaces = [\"~/workspaces\", \"/Volumes/Work/\", \"~\", \"~/workspaces/\", \"work\", \"~other/x\"]\n");
        assert_eq!(cfg.remote.workspaces, [home.join("workspaces"), "/Volumes/Work".into(), home]);
        assert!(!cfg.remote.workspaces[1].as_os_str().to_string_lossy().ends_with('/'), "a phone is told its id, which is of these letters");
        assert!(warnings.len() == 2 && warnings.iter().all(|warning| warning.contains("does not begin with ~/ or /")), "{warnings:?}");
        let many: Vec<String> = (0..WORKSPACES + 1).map(|n| format!("\"/{n}\"")).collect();
        let (cfg, warnings) = parse(&format!("[remote]\nworkspaces = [{}]\n", many.join(",")));
        assert_eq!((cfg.remote.workspaces.len(), warnings), (WORKSPACES, vec!["remote.workspaces: only the first 16 are used".to_string()]));
        // One of another kind takes nothing else with it.
        let (cfg, warnings) = parse("[remote]\nport = 5000\nworkspaces = \"~/workspaces\"\n");
        assert_eq!((cfg.remote, warnings.len()), (Remote { port: 5000, ..Remote::default() }, 1));
    }

    #[test]
    fn models_of_the_person_are_ids_of_models() {
        let (cfg, warnings) = parse("[remote.models]\nclaude = [\"opus[1m]\", \"--resume\"]\ncodex = [\"gpt-6.2-sol\"]\n");
        assert_eq!(cfg.remote.models, OwnModels { claude: vec!["opus[1m]".into()], codex: vec!["gpt-6.2-sol".into()] });
        assert_eq!(warnings, ["remote.models.claude: \"--resume\" is no id of a model; skipped"]);
        let (cfg, warnings) = parse("[remote]\nport = 5000\nmodels = { bash = [\"x\"] }\n");
        assert_eq!((cfg.remote, warnings.len()), (Remote { port: 5000, ..Remote::default() }, 1));
    }

    #[test]
    fn turning_it_on_changes_nothing_else() {
        let dir = std::env::temp_dir().join(format!("nyx-config-{}-remote", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        let read = || std::fs::read_to_string(&path).unwrap();
        save_to_file(path.clone(), true).unwrap();
        assert!(parse(&read()).0.remote.on());
        std::fs::write(&path, "cols = 90 # wide\n[remote]\nport = 5000\n").unwrap();
        save_to_file(path.clone(), true).unwrap();
        assert!(read().contains("cols = 90 # wide") && read().contains("port = 5000"), "{}", read());
        save_to_file(path.clone(), false).unwrap();
        assert_eq!(parse(&read()).0.remote, Remote { enabled: Some(false), port: 5000, ..Remote::default() });
        write(path.clone(), &[("show_pages", false), ("show_screen", true), ("take_pictures", false)]).unwrap();
        assert_eq!(parse(&read()).0.remote, Remote { enabled: Some(false), port: 5000, show_pages: false, show_screen: true, take_pictures: false, ..Remote::default() });
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
