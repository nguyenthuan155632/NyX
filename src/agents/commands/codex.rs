//! The skills of Codex: where Codex 0.180.0 looks for them, which was tried with its own
//! list of them. Each is called by the name in its file, and one without a description is none.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use nyx_agents::commands::is_name;
use serde_json::Value as Json;
use toml::{Table, Value};

use super::files::{DEEP, Leads, Walk, leads, root, start};
use super::{Place, project};

/// Those for everybody at this Mac.
const FOR_ALL: &str = "/etc/codex/skills";
/// Longest settings and manifest that are read.
const LONGEST: u64 = 1024 * 1024;
/// Longest name that Codex takes.
const NAME: usize = 64;
/// Most plugins that are looked at.
const PLUGINS: usize = 100;
/// It comes with Codex, which has it only while a feature is on that is being tried.
const ON_TRIAL: &str = "match-settings-to-the-task";

/// A folder that is to be looked through.
struct Folder {
    /// What nothing leads out of.
    root: PathBuf,
    path: PathBuf,
    prefix: String,
    /// How many more folders may be in one another.
    deep: usize,
}

pub fn read(walk: &mut Walk, place: &Place) {
    let settings = place.config.as_deref().map(Settings::read).unwrap_or_default();
    let mut folders = VecDeque::new();
    let mut add = |path: PathBuf, within: Option<&Path>, prefix: &str, deep| {
        folders.extend(root(&path, within).map(|root| Folder { path: root.clone(), root, prefix: prefix.into(), deep }));
    };
    // Of several with one name Codex takes the first: of the project, then of the person.
    let (top, dirs) = place.cwd.as_deref().map(project).unwrap_or_default();
    for dir in dirs.iter().rev() {
        add(dir.join(".agents/skills"), Some(&top), "", DEEP);
        add(dir.join(".codex/skills"), Some(&top), "", DEEP);
    }
    if let Some(home) = &place.home {
        add(home.join(".agents/skills"), None, "", DEEP);
    }
    if let Some(config) = &place.config {
        add(config.join("skills"), None, "", DEEP);
        let cache = config.join("plugins/cache");
        for plugin in settings.plugins.iter().take(PLUGINS) {
            for (path, prefix) in plugin_skills(&cache, plugin) {
                add(path, Some(&cache), &prefix, DEEP);
            }
        }
        if settings.bundled {
            add(config.join("skills/.system"), None, "", 1);
        }
    }
    add(FOR_ALL.into(), None, "", DEEP);

    // All that are at the top of their folder come before what is deep in another one, as
    // there is an end to how many are looked at.
    let mut elsewhere = Vec::new();
    while let Some(folder) = folders.pop_front() {
        skill(walk, &folder, &settings, &mut elsewhere);
        if folder.deep == 0 {
            continue;
        }
        for (_, path) in walk.entries(&folder.path) {
            match leads(&folder.root, &path) {
                // Not one that has this one in it: that would go around.
                Some(Leads::Within(path)) if path.is_dir() && !folder.path.starts_with(&path) => {
                    folders.push_back(Folder { root: folder.root.clone(), path, prefix: folder.prefix.clone(), deep: folder.deep - 1 });
                }
                Some(Leads::Away(path)) if path.is_dir() => skill(walk, &Folder { path, deep: 0, root: folder.root.clone(), prefix: folder.prefix.clone() }, &settings, &mut elsewhere),
                _ => {}
            }
        }
    }
    // What one says of itself where it may be read comes before its bare name.
    elsewhere.into_iter().for_each(|name| walk.skill(name, None));
}

/// The skill that `folder` is, if it is one.
fn skill(walk: &mut Walk, folder: &Folder, settings: &Settings, elsewhere: &mut Vec<String>) {
    let file = folder.path.join("SKILL.md");
    // Codex takes none that is a link itself.
    if !file.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
        return;
    }
    let Some(called) = folder.path.file_name().and_then(|name| name.to_str()) else { return };
    let named = |name: &str| format!("{}{name}", folder.prefix);
    if !folder.path.starts_with(&folder.root) {
        if settings.has(&named(called), &file) {
            elsewhere.push(named(called));
        }
        return;
    }
    if walk.is_full() {
        return elsewhere.push(named(called));
    }
    let Some(front) = walk.front(&file) else { return };
    let name = front.name.as_deref().unwrap_or(called);
    if front.description.is_some() && name.chars().count() <= NAME && name != ON_TRIAL && settings.has(&named(name), &file) {
        walk.skill(named(name), front.description);
    }
}

/// What `config.toml` says of skills and plugins.
struct Settings {
    /// Those that come with Codex.
    bundled: bool,
    /// Which are turned on or off by their name or their file, the last one counts.
    rules: Vec<(Which, bool)>,
    /// `name@market` of those that are turned on.
    plugins: Vec<String>,
}

enum Which {
    Name(String),
    File(PathBuf),
}

impl Default for Settings {
    fn default() -> Self {
        Self { bundled: true, rules: Vec::new(), plugins: Vec::new() }
    }
}

impl Settings {
    fn read(config: &Path) -> Self {
        // It is a link where somebody keeps it with other such files.
        let file = config.join("config.toml").canonicalize().ok().and_then(|path| start(&path, LONGEST));
        file.and_then(|file| String::from_utf8(file).ok()?.parse().ok()).map(|table| Self::of(&table)).unwrap_or_default()
    }

    fn of(table: &Table) -> Self {
        let skills = table.get("skills");
        let rules = skills.and_then(|skills| skills.get("config")?.as_array()).into_iter().flatten().filter_map(|rule| {
            let text = |key: &str| rule.get(key).and_then(Value::as_str);
            let which = match (text("name"), text("path")) {
                (Some(name), None) => Which::Name(name.trim().into()),
                (None, Some(path)) => Which::File(Path::new(path).canonicalize().ok()?),
                _ => return None,
            };
            Some((which, rule.get("enabled")?.as_bool()?))
        });
        let is_on = |of: Option<&Value>| of.and_then(|of| of.get("enabled")?.as_bool()).unwrap_or(true);
        let plugins = table.get("plugins").and_then(Value::as_table).into_iter().flatten();
        Self {
            bundled: is_on(skills.and_then(|skills| skills.get("bundled"))),
            rules: rules.collect(),
            plugins: plugins.filter(|(_, plugin)| is_on(Some(plugin))).map(|(key, _)| key.clone()).collect(),
        }
    }

    /// Whether the skill with this name and file is turned on.
    fn has(&self, name: &str, file: &Path) -> bool {
        let is = |which: &Which| match which {
            Which::Name(other) => other == name,
            Which::File(other) => other == file,
        };
        self.rules.iter().rev().find(|(which, _)| is(which)).is_none_or(|(_, on)| *on)
    }
}

/// The folders with the skills of the plugin `key`, and what is before their names.
fn plugin_skills(cache: &Path, key: &str) -> Vec<(PathBuf, String)> {
    let Some((name, market)) = key.split_once('@').filter(|(name, market)| is_name(name) && is_name(market)) else { return Vec::new() };
    let Some(path) = newest(&cache.join(market).join(name)) else { return Vec::new() };
    // No link there leads out of the folder of the plugins.
    let inside = path.canonicalize().is_ok_and(|real| cache.canonicalize().is_ok_and(|cache| real.starts_with(cache)));
    let file = [".codex-plugin", ".claude-plugin", ".cursor-plugin"].iter().map(|folder| path.join(folder)).find(|folder| inside && folder.symlink_metadata().is_ok_and(|meta| meta.is_dir()));
    let manifest = file.and_then(|folder| serde_json::from_slice::<Json>(&start(&folder.join("plugin.json"), LONGEST)?).ok());
    let Some(manifest) = manifest else { return Vec::new() };
    let Some(prefix) = manifest.get("name").and_then(Json::as_str).map(|name| format!("{name}:")) else { return Vec::new() };
    let places = match manifest.get("skills") {
        Some(Json::String(one)) => vec![one.as_str()],
        Some(Json::Array(all)) => all.iter().filter_map(Json::as_str).collect(),
        _ => Vec::new(),
    };
    let named = places.into_iter().filter_map(|place| place.strip_prefix("./")).filter(|place| !place.is_empty() && !place.split('/').any(|part| part == ".."));
    let mut named: Vec<PathBuf> = named.map(|place| path.join(place)).collect();
    if named.is_empty() {
        named.push(path.join("skills"));
    }
    named.into_iter().map(|path| (path, prefix.clone())).collect()
}

/// The version of a plugin in `folder` that Codex uses.
fn newest(folder: &Path) -> Option<PathBuf> {
    let versions = folder.read_dir().ok()?.take(PLUGINS).flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    let versions = versions.filter_map(|entry| entry.file_name().into_string().ok()).filter(|name| !name.starts_with('.'));
    let order = |version: &str| {
        let (release, trial) = version.split_once('-').map_or((version, false), |(release, _)| (release, true));
        let numbers: Vec<u64> = release.split(['.', '+']).map_while(|part| part.parse().ok()).collect();
        (version == "local", numbers, !trial, version.to_owned())
    };
    Some(folder.join(versions.max_by_key(|version| order(version))?))
}
