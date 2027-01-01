//! The models that the files of Codex name: its settings, and the list it keeps of those
//! that it offers itself. Codex is not run for it, and nothing else of these files is used.
//!
//! Its sessions are not looked at. A phone does not learn of one in a pane that is kept on
//! the Mac, and their files do not say which these are: NyX may not know the session of a
//! pane, and knows nothing of one that is closed.

use std::path::{Path, PathBuf};

use nyx_agents::offer;
use serde_json::Value;

use super::models::{MODELS, Named};
use super::saying::clean;

/// A settings file or a list that is larger is not read.
const LARGEST: u64 = 4 << 20;
/// Longest name that is shown, in characters.
const NAME: usize = 60;

/// The folder of Codex.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME").filter(|dir| !dir.is_empty()).map(PathBuf::from).or_else(|| Some(dirs::home_dir()?.join(".codex")))
}

/// The models, each once: that of the settings, those of the profiles, and those of the
/// list in its order.
pub fn models(home: &Path) -> Vec<Named> {
    let listed = small(&home.join("models_cache.json")).map(|text| listed(&text)).unwrap_or_default();
    let set = small(&home.join("config.toml")).map(|text| set(&text)).unwrap_or_default();
    let name = |id: &str| listed.iter().find(|model| model.id == id).and_then(|model| model.name.clone());
    let set: Vec<Named> = set.into_iter().map(|id| Named { name: name(&id), id }).collect();
    let mut models: Vec<Named> = Vec::new();
    for model in set.into_iter().chain(listed) {
        if offer::is_model(&model.id) && models.iter().all(|known| known.id != model.id) {
            models.push(model);
        }
    }
    models.truncate(MODELS);
    models
}

fn small(path: &Path) -> Option<String> {
    let fits = std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= LARGEST);
    fits.then(|| std::fs::read_to_string(path).ok()).flatten()
}

fn set(text: &str) -> Vec<String> {
    let Ok(table) = text.parse::<toml::Table>() else { return Vec::new() };
    let model = |table: &toml::Table| Some(table.get("model")?.as_str()?.to_string());
    let profiles = table.get("profiles").and_then(toml::Value::as_table);
    let profiles = profiles.into_iter().flat_map(|all| all.values()).filter_map(toml::Value::as_table);
    std::iter::once(&table).chain(profiles).filter_map(model).collect()
}

/// Those that Codex shows itself, the first ones first.
fn listed(text: &str) -> Vec<Named> {
    let Ok(all) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let mut shown: Vec<(i64, Named)> = Vec::new();
    for model in all["models"].as_array().into_iter().flatten().filter(|model| model["visibility"] == "list") {
        let Some(id) = model["slug"].as_str() else { continue };
        let name = model["display_name"].as_str().map(|name| clean(name).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(NAME).collect::<String>());
        shown.push((model["priority"].as_i64().unwrap_or(i64::MAX), Named { id: id.into(), name: name.filter(|name| !name.is_empty()) }));
    }
    shown.sort_by_key(|(priority, _)| *priority);
    shown.into_iter().map(|(_, model)| model).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("nyx-codex-models-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn put(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn ids(&self) -> Vec<String> {
            models(&self.0).into_iter().map(|model| model.id).collect()
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn its_settings_and_its_list_are_read() {
        let home = Home::new("all");
        assert!(home.ids().is_empty());
        home.put("config.toml", "model = \"gpt-set\"\n[profiles.fast]\nmodel = \"gpt-fast\"\n[profiles.bare]\n[profiles.odd]\nmodel = 3\n");
        let list = r#"{"identity":"x","models":[
            {"slug":"gpt-2","display_name":"GPT\n\u0007 2","visibility":"list","priority":2},
            {"slug":"gpt-hidden","visibility":"hide","priority":0},
            {"slug":"gpt-set","display_name":"GPT Set","visibility":"list","priority":1},
            {"slug":"--resume","visibility":"list","priority":1},
            {"slug":"gpt-last","display_name":" ","visibility":"list"}, 7]}"#;
        home.put("models_cache.json", list);
        assert_eq!(home.ids(), ["gpt-set", "gpt-fast", "gpt-2", "gpt-last"]);
        let names: Vec<_> = models(&home.0).into_iter().map(|model| model.name).collect();
        assert_eq!(names, [Some("GPT Set".into()), None, Some("GPT 2".into()), None]);
    }

    #[test]
    fn only_a_part_is_read_of_what_is_there() {
        let home = Home::new("bounds");
        let many: Vec<String> = (0..MODELS + 9).map(|n| format!(r#"{{"slug":"m{n}","visibility":"list"}}"#)).collect();
        home.put("models_cache.json", &format!(r#"{{"models":[{}]}}"#, many.join(",")));
        assert_eq!(home.ids().len(), MODELS);
        home.put("models_cache.json", &format!(r#"{{"models":[{}]}}{}"#, many.join(","), " ".repeat(LARGEST as usize)));
        assert!(home.ids().is_empty(), "it is too large");
    }

    /// Its pane may be kept on the Mac, or have been before it was closed.
    #[test]
    fn what_a_session_ran_with_is_not_said() {
        let home = Home::new("sessions");
        home.put("config.toml", "model = \"gpt-set\"\n");
        home.put("sessions/2027/01/01/rollout-2027-01-01T10-00-00-aaa.jsonl", "{\"type\":\"turn_context\",\"payload\":{\"model\":\"gpt-private\"}}\n");
        assert_eq!(home.ids(), ["gpt-set"]);
    }
}
