//! What the command line does with the words about runs before it sends them, and
//! with the answer. The rest of `swarm` is in the app.

use super::command::wants_json;
use super::report::{self, Report};
use super::Reply;

/// Most words of a report that are sent: one that can be read has nine.
const WORDS: usize = 32;

/// `args`, which are too long for a request of `most` bytes, so that they fit: when
/// they say how an assertion or a task ended. Of such texts only the beginning is
/// kept anyway, and NyX has to hear of a failure however much is said of it. `None`
/// for all others: nothing is lost with them but what they say.
pub fn shortened(args: &[String], most: usize) -> Option<Vec<String>> {
    let mut words: Vec<String> = args.iter().take(WORDS).cloned().collect();
    match report::parse(args)? {
        Ok((Report::Assert { id, expected, actual, holds: None }, json)) => {
            let (expected, actual) = (expected.trim(), actual.trim());
            if expected == actual && !actual.is_empty() {
                words.push("--pass".into());
            } else {
                // They may differ only in what is cut. NyX asks for the verdict in
                // any case, and keeps nothing of either.
                words = ["report", "assert", &id, "--expected=this", "--actual=that"].map(String::from).to_vec();
                words.extend(json.then(|| "--json".into()));
            }
        }
        Ok((Report::Assert { .. } | Report::Finish { .. }, _)) => {}
        Ok(_) => return None,
        Err(_) => {
            report::unread(args)?;
            let flags = args.iter().skip(WORDS).filter(|w| matches!(w.as_str(), "--pass" | "--fail" | "--json"));
            words.extend(flags.take(WORDS).cloned());
        }
    }
    // Two parts more for what stands around them.
    let each = most / (words.len() + 2);
    words.iter_mut().for_each(|word| cut(word, each));
    Some(words)
}

/// Cuts `word` to about `most` bytes, as JSON has it.
fn cut(word: &mut String, most: usize) {
    let mut size = 0;
    let end = word.char_indices().find(|(_, c)| {
        size += match c {
            '"' | '\\' | '\n' | '\t' => 2,
            c if c.is_control() => 6,
            c => c.len_utf8(),
        };
        size > most
    });
    if let Some((at, _)) = end {
        word.truncate(at);
        word.push('…');
    }
}

/// What is printed for `args`, which were answered with `said`. When they ask for
/// JSON that is an answer in JSON, also where NyX was too busy for one, a wait was
/// over or a page said that it was stopped.
pub fn printed(args: &[String], said: String) -> String {
    let ours = args.first().is_some_and(|word| matches!(word.as_str(), "swarm" | "session" | "brief" | "report"));
    let text = !said.starts_with(['{', '[']) && !said.starts_with("ok");
    if ours && text && wants_json(args) { Reply::not_done(said.trim_end().into()).print(true) } else { said }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const MOST: usize = 64 * 1024;

    fn words(line: &[&str]) -> Vec<String> {
        line.iter().map(|w| w.to_string()).collect()
    }

    fn short(line: &[&str]) -> Option<Vec<String>> {
        let short = shortened(&words(line), MOST);
        assert!(short.iter().all(|s| serde_json::to_string(s).unwrap().len() < MOST - 500), "it fits, with what is before it");
        short
    }

    fn read(line: &[&str]) -> Report {
        report::parse(&short(line).unwrap()).unwrap().unwrap().0
    }

    #[test]
    fn a_failure_told_at_length_is_sent_and_its_texts_begin_as_they_did() {
        for unit in ["x", "é", "🦀", "\"", "\n", "\u{1}a"] {
            let long = unit.repeat(MOST);
            let Report::Assert { id, expected, actual, holds } = read(&["report", "assert", "order", "--expected", "one order", "--actual", &long, "--fail", "--json"]) else { panic!() };
            assert_eq!((id.as_str(), expected.as_str(), holds), ("order", "one order", Some(false)));
            let kept = actual.strip_suffix('…').unwrap();
            assert!(long.starts_with(kept) && kept.chars().count() > 1000, "{unit:?}: {}", kept.chars().count());
            let Report::Assert { expected, .. } = read(&["report", "assert", "order", &format!("--expected={long}"), &format!("--actual={long}"), "--fail"]) else { panic!() };
            assert!(expected.chars().count() > 1000);
        }
        let Report::Finish { blocked } = read(&["report", "finish", "--blocked", &"x".repeat(MOST)]) else { panic!() };
        assert!(blocked.unwrap().starts_with("xxx"));
    }

    #[test]
    fn two_texts_that_differ_after_the_cut_are_not_the_same() {
        let long = |end: &str| format!("{}{end}", "x".repeat(MOST));
        let Report::Assert { id, expected, actual, holds } = read(&["report", "assert", "order", "--expected", &long("a"), "--actual", &long("b")]) else { panic!() };
        assert!(id == "order" && expected != actual && holds.is_none());
        let Report::Assert { holds, .. } = read(&["report", "assert", "order", "--expected", &long("a"), "--actual", &long("a ")]) else { panic!() };
        assert_eq!(holds, Some(true));
    }

    #[test]
    fn what_cannot_be_read_is_sent_only_when_it_may_be_a_failure() {
        let long = "x".repeat(MOST);
        let many: Vec<&str> = ["report", "assert"].into_iter().chain(std::iter::repeat_n(long.as_str(), 200)).chain(["--fail"]).collect();
        for line in [&["report", "assert", &long, "--expected", "1", "--actual", "2", "--fail"][..], &["report", "assert", "order", "--now", &long, "--fail"], &["report", "finish", &long, "--fail"], &many] {
            let sent = short(line).unwrap();
            assert!(report::parse(&sent).unwrap().is_err(), "it is as wrong as it was");
            assert_eq!(report::unread(&sent).unwrap().1, Some(false));
        }
        for line in [&["report", "step", &long][..], &["report", "evidence", "--text", &long], &["report", "build", &long], &["type", "e4", &long], &["swarm", &long]] {
            assert_eq!(short(line), None, "{:?}", &line[..2]);
        }
    }

    #[test]
    fn who_asks_for_json_gets_it_whoever_answers() {
        let said = |line: &[&str], said: &str| printed(&words(line), said.into());
        let shot = ["report", "evidence", "--shot", "--json"];
        for (text, error) in [
            ("cancelled  the task has ended\nnote  it was stopped\n", "cancelled  the task has ended\nnote  it was stopped"),
            ("error  NyX is busy", "NyX is busy"),
            ("timed-out  no answer yet", "timed-out  no answer yet"),
        ] {
            let told: serde_json::Value = serde_json::from_str(&said(&shot, text)).unwrap();
            assert_eq!(told, json!({ "ok": false, "error": error }));
            for other in [&shot[..3], &["read", "--json"]] {
                assert_eq!(said(other, text), text);
            }
        }
        // What is JSON already stays as it is.
        for json in [r#"{"ok":true}"#, "[]"] {
            assert_eq!(said(&["swarm", "results", "run_1-x", "--json"], json), json);
        }
    }
}
