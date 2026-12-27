//! The commands and skills of the plugins of Claude Code that are turned on. Only those in
//! the usual folders of a plugin: one can name others in its manifest, which is not read.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use nyx_agents::commands::is_name;
use nyx_remote::CommandSource;
use serde_json::Value;

use super::files::{Walk, start};

/// Longest file that is read for which there are.
const LONGEST: u64 = 1024 * 1024;
/// Most plugins that are looked at.
const MOST: usize = 100;

/// `own` are the `.claude` folders of the project, the nearest first.
pub fn read(walk: &mut Walk, config: &Path, own: &[PathBuf], cwd: Option<&Path>) {
    let folder = config.join("plugins");
    let Some(all) = json(&folder.join("installed_plugins.json")) else { return };
    let on = turned_on(config, own);
    let installed = all.get("plugins").and_then(Value::as_object).into_iter().flatten();
    for (key, places) in installed.filter(|(key, _)| on.get(*key) == Some(&true)).take(MOST) {
        let name = key.split('@').next().unwrap_or_default();
        let place = places.as_array().into_iter().flatten().find(|place| is_for(place, cwd));
        let Some(path) = place.and_then(|place| place.get("installPath")?.as_str()).map(Path::new).filter(|_| is_name(name)) else { continue };
        let prefix = format!("{name}:");
        walk.commands(&path.join("commands"), Some(&folder), &prefix, CommandSource::Plugin);
        walk.skills(&path.join("skills"), Some(&folder), &prefix, CommandSource::Plugin);
    }
}

/// Whether what was installed at `place` is for whoever works in `cwd`.
fn is_for(place: &Value, cwd: Option<&Path>) -> bool {
    match place.get("projectPath").and_then(Value::as_str) {
        Some(project) => cwd.is_some_and(|cwd| cwd.starts_with(project)),
        None => true,
    }
}

/// Which are turned on or off: what the project says comes after what the person says.
fn turned_on(config: &Path, own: &[PathBuf]) -> HashMap<String, bool> {
    let project = own.iter().rev().flat_map(|dir| [dir.join("settings.json"), dir.join("settings.local.json")]);
    let mut on = HashMap::new();
    for settings in std::iter::once(config.join("settings.json")).chain(project).filter_map(|path| json(&path)) {
        let these = settings.get("enabledPlugins").and_then(Value::as_object).into_iter().flatten();
        on.extend(these.filter_map(|(key, is)| Some((key.clone(), is.as_bool()?))));
    }
    on
}

fn json(path: &Path) -> Option<Value> {
    // The settings are a link where somebody keeps them with other such files.
    serde_json::from_slice(&start(&path.canonicalize().ok()?, LONGEST)?).ok()
}
