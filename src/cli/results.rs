//! `nyx web swarm results RUN --out FILE`: the results of a run, in a file. It
//! is written here and not by the app, so it is where this shell is and can
//! write.

use std::path::{Path, PathBuf};

use super::normalize;

/// `words` as the app takes them, and the file that is to have the answer. Other
/// commands stay as they are.
pub fn to_file(mut words: Vec<String>, cwd: impl Fn() -> Result<PathBuf, String>) -> Result<(Vec<String>, Option<PathBuf>), String> {
    let ours = matches!(&words[..], [group, verb, ..] if group == "swarm" && verb == "results");
    let Some(at) = words.iter().position(|w| w == "--out" || w.starts_with("--out=")).filter(|_| ours) else {
        return Ok((words, None));
    };
    let word = words.remove(at);
    let file = match word.strip_prefix("--out=") {
        Some(file) => file.to_string(),
        None if at < words.len() && !words[at].starts_with("--") => words.remove(at),
        None => String::new(),
    };
    if file.is_empty() {
        return Err("--out takes a file".into());
    }
    if !words.iter().any(|w| w == "--json") {
        words.push("--json".into());
    }
    Ok((words, Some(normalize(&cwd()?, Path::new(&file)))))
}

/// What is printed: `reply`, or that it was written to `file`.
pub fn written(reply: String, file: Option<&Path>) -> String {
    let Some(file) = file else { return reply };
    let attempts = match serde_json::from_str(&reply) {
        Ok(serde_json::Value::Array(attempts)) => attempts,
        // It is an error in the form that was not asked for.
        Ok(other) => return format!("error  {}", other["error"].as_str().unwrap_or("this is no list of results")),
        Err(_) if reply.starts_with('[') => return "error  the results came cut off: nothing was written".into(),
        Err(_) => return reply,
    };
    let text = serde_json::to_string_pretty(&attempts).unwrap_or(reply);
    match std::fs::write(file, text + "\n") {
        Ok(()) => format!("ok  {} written to {}", if attempts.len() == 1 { "1 attempt".into() } else { format!("{} attempts", attempts.len()) }, file.display()),
        Err(why) => format!("error  {}: {why}", file.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(given: &[&str]) -> Vec<String> {
        given.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn only_results_go_to_a_file() {
        let read = |given: &[&str]| to_file(words(given), || Ok("/work".into()));
        let file = Some(PathBuf::from("/work/out/run.json"));
        assert_eq!(read(&["swarm", "results", "run_1-ab", "--out", "out/run.json"]), Ok((words(&["swarm", "results", "run_1-ab", "--json"]), file.clone())));
        assert_eq!(read(&["swarm", "results", "--json", "--out=out/run.json", "run_1-ab"]), Ok((words(&["swarm", "results", "--json", "run_1-ab"]), file)));
        for given in [&["type", "e4", "--out", "x"][..], &["swarm", "status", "run_1-ab", "--out", "x"], &["swarm", "results", "run_1-ab"]] {
            assert_eq!(read(given), Ok((words(given), None)));
        }
        for given in [&["swarm", "results", "run_1-ab", "--out"][..], &["swarm", "results", "--out", "--json", "run_1-ab"], &["swarm", "results", "--out="]] {
            assert_eq!(read(given), Err("--out takes a file".into()));
        }
    }

    #[test]
    fn what_was_written_is_said_and_nothing_else_is_written() {
        let file = std::env::temp_dir().join(format!("nyx-results-{}.json", std::process::id()));
        assert_eq!(written("ok  2 attempts of run_1".into(), None), "ok  2 attempts of run_1");
        for (reply, said) in [
            (r#"{"ok":false,"error":"unknown run: none"}"#, "error  unknown run: none"),
            ("error  NyX is busy", "error  NyX is busy"),
            (r#"[{"task":"login""#, "error  the results came cut off: nothing was written"),
        ] {
            assert_eq!(written(reply.into(), Some(&file)), said);
            assert!(!file.exists());
        }
        assert_eq!(written(r#"[{"version":1,"task":"login"}]"#.into(), Some(&file)), format!("ok  1 attempt written to {}", file.display()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[\n  {\n    \"version\": 1,\n    \"task\": \"login\"\n  }\n]\n");
        std::fs::remove_file(&file).unwrap();
        assert!(written("[]".into(), Some(Path::new("/nonexistent/run.json"))).starts_with("error  /nonexistent/run.json: "));
    }
}
