//! The `[remote]` table: whether phones can reach NyX, and where.

use std::path::PathBuf;

use serde::Deserialize;

use super::{path, save_to, with_keys};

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
}

impl Default for Remote {
    fn default() -> Self {
        Self { enabled: None, port: PORT }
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
    }
}

/// Writes to the config file whether phones can reach NyX.
pub fn save_remote(on: bool) -> Result<(), String> {
    save_to_file(path().ok_or("no home directory")?, on)
}

fn save_to_file(path: PathBuf, on: bool) -> Result<(), String> {
    save_to(path, "remote", |text| with_keys(text, "remote", &[("enabled", on.to_string())]))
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
        for bad in ["port = 0", "port = 70000", "enabled = \"yes\"", "host = \"x\""] {
            let (cfg, warnings) = parse(&format!("cols = 90\n[remote]\n{bad}\n"));
            assert_eq!((cfg.cols, cfg.remote), (90, Remote::default()), "{bad}");
            assert!(warnings.len() == 1 && warnings[0].contains("remote."), "{warnings:?}");
        }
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
        assert_eq!(parse(&read()).0.remote, Remote { enabled: Some(false), port: 5000 });
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
