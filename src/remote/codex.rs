//! The models that the files of Codex name: its settings, the list it keeps of those that
//! it offers itself, and what its last sessions ran with. Codex is not run for it, and
//! nothing else of these files is used.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use nyx_agents::offer;
use serde_json::Value;

use super::models::{MODELS, Named};
use super::saying::clean;

/// A settings file or a list that is larger is not read.
const LARGEST: u64 = 4 << 20;
/// How many of the last sessions are looked at, and how much of each: the model is said
/// near the beginning, after the instructions.
const SESSIONS: usize = 8;
const HEAD: u64 = 512 << 10;
/// How many folders are looked into for them: there is one for each day.
const DAYS: usize = 40;
/// Longest name that is shown, in characters.
const NAME: usize = 60;

/// The folder of Codex.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME").filter(|dir| !dir.is_empty()).map(PathBuf::from).or_else(|| Some(dirs::home_dir()?.join(".codex")))
}

/// The models, each once: that of the settings, those of the profiles, those of the list
/// in its order, and those of the last sessions but the ones in `kept`, which a phone does
/// not learn of.
pub fn models(home: &Path, kept: &[String]) -> Vec<Named> {
    let listed = small(&home.join("models_cache.json")).map(|text| listed(&text)).unwrap_or_default();
    let set = small(&home.join("config.toml")).map(|text| set(&text)).unwrap_or_default();
    let name = |id: &str| listed.iter().find(|model| model.id == id).and_then(|model| model.name.clone());
    let set: Vec<Named> = set.into_iter().map(|id| Named { name: name(&id), id }).collect();
    let ran = last(&home.join("sessions"), kept).iter().filter_map(|path| ran_with(path)).map(|id| Named { name: name(&id), id }).collect::<Vec<_>>();
    let mut models: Vec<Named> = Vec::new();
    for model in set.into_iter().chain(listed).chain(ran) {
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

/// The files of the last sessions, the newest first: `2027/01/31/rollout-….jsonl`.
fn last(sessions: &Path, kept: &[String]) -> Vec<PathBuf> {
    let (mut files, mut days) = (Vec::new(), DAYS);
    for day in newest(sessions).iter().flat_map(|year| newest(year)).flat_map(|month| newest(&month)) {
        if files.len() >= SESSIONS || days == 0 {
            break;
        }
        days -= 1;
        let is = |path: &PathBuf| path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with("rollout-") && name.ends_with(".jsonl") && !kept.iter().any(|id| name.contains(id.as_str())));
        files.extend(newest(&day).into_iter().filter(is));
    }
    files.truncate(SESSIONS);
    files
}

/// What is in `folder`, the last by its name first.
fn newest(folder: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    all
}

/// What the session in this file began with.
fn ran_with(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let says = |line: &Vec<u8>| line.windows(14).any(|word| word == b"\"turn_context\"");
    let lines = BufReader::new(file.take(HEAD)).split(b'\n').map_while(Result::ok).filter(says);
    lines.filter_map(|line| serde_json::from_slice::<Value>(&line).ok()).filter(|line| line["type"] == "turn_context").find_map(|line| Some(line["payload"]["model"].as_str()?.to_string()))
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

        fn ids(&self, kept: &[&str]) -> Vec<String> {
            let kept: Vec<String> = kept.iter().map(|id| id.to_string()).collect();
            models(&self.0, &kept).into_iter().map(|model| model.id).collect()
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn turn(model: &str) -> String {
        // The word is also in what was said before.
        format!("{{\"type\":\"response_item\",\"payload\":\"a \\\"turn_context\\\"\"}}\nno json \"turn_context\"\n{{\"type\":\"turn_context\",\"payload\":{{\"model\":\"{model}\"}}}}\n")
    }

    #[test]
    fn its_settings_its_list_and_its_sessions_are_read() {
        let home = Home::new("all");
        assert!(home.ids(&[]).is_empty());
        home.put("config.toml", "model = \"gpt-set\"\n[profiles.fast]\nmodel = \"gpt-fast\"\n[profiles.bare]\n[profiles.odd]\nmodel = 3\n");
        let list = r#"{"identity":"x","models":[
            {"slug":"gpt-2","display_name":"GPT\n\u0007 2","visibility":"list","priority":2},
            {"slug":"gpt-hidden","visibility":"hide","priority":0},
            {"slug":"gpt-set","display_name":"GPT Set","visibility":"list","priority":1},
            {"slug":"--resume","visibility":"list","priority":1},
            {"slug":"gpt-last","display_name":" ","visibility":"list"}, 7]}"#;
        home.put("models_cache.json", list);
        home.put("sessions/2026/12/31/rollout-2026-12-31T10-00-00-aaa.jsonl", &turn("gpt-old"));
        home.put("sessions/2027/01/01/rollout-2027-01-01T10-00-00-bbb.jsonl", &turn("gpt-new"));
        home.put("sessions/2027/01/01/rollout-2027-01-01T11-00-00-ccc.jsonl", &turn("gpt-private"));
        home.put("sessions/2027/01/01/notes.txt", &turn("gpt-notes"));
        assert_eq!(home.ids(&["ccc"]), ["gpt-set", "gpt-fast", "gpt-2", "gpt-last", "gpt-new", "gpt-old"]);
        let names: Vec<_> = models(&home.0, &["ccc".into()]).into_iter().map(|model| model.name).collect();
        assert_eq!(names[..4], [Some("GPT Set".into()), None, Some("GPT 2".into()), None]);
    }

    #[test]
    fn only_a_part_is_read_of_what_is_there() {
        let home = Home::new("bounds");
        for n in 10..10 + SESSIONS + 3 {
            home.put(&format!("sessions/2027/01/{n}/rollout-{n}.jsonl"), &turn(&format!("gpt-{n}")));
        }
        let ids = home.ids(&[]);
        assert_eq!((ids.len(), ids[0].as_str()), (SESSIONS, "gpt-20"));
        home.put("sessions/2027/01/31/rollout-31.jsonl", &format!("{}\n{}", "x".repeat(HEAD as usize), turn("gpt-far")));
        assert!(!home.ids(&[]).contains(&"gpt-far".to_string()));
        let many: Vec<String> = (0..MODELS + 9).map(|n| format!(r#"{{"slug":"m{n}","visibility":"list"}}"#)).collect();
        home.put("models_cache.json", &format!(r#"{{"models":[{}]}}"#, many.join(",")));
        assert_eq!(home.ids(&[]).len(), MODELS);
        home.put("models_cache.json", &format!(r#"{{"models":[{}]}}{}"#, many.join(","), " ".repeat(LARGEST as usize)));
        assert!(home.ids(&[])[0].starts_with("gpt-"), "it is too large");
    }
}
