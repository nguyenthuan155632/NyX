//! What a helper says of its own task: `nyx web --session HANDLE report …` and
//! `brief`. They are for its session, and never for the page.

use std::path::PathBuf;

use super::command::{Words, wants_json};
use super::handle::{MAX_NAME, valid_name};
use super::record::{Drove, Kept, Of, Outcome, Size, Took};
use super::{Member, Refused, Reply, Session, SessionId, State, Swarm, scenario};

#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    Step(String),
    /// `holds`: what it says itself. It has to where the two differ.
    Assert { id: String, expected: String, actual: String, holds: Option<bool> },
    Text(String),
    /// What the server it tests says that it serves.
    Build(String),
    /// A picture of the page.
    Shot,
    Finish { blocked: Option<String> },
    /// No report: what it is to do.
    Brief,
}

/// What `args` report, and whether the answer is to be JSON; `None` when they are
/// for the page.
pub fn parse(args: &[String]) -> Option<Result<(Report, bool), String>> {
    let (word, rest) = args.split_first()?;
    match word.as_str() {
        "brief" => {
            let mut words = Words::new("brief", rest);
            Some(words.flag("--json").and_then(|json| words.end().map(|()| (Report::Brief, json))))
        }
        "report" => {
            let verbs = ["step", "assert", "evidence", "build", "finish"];
            let Some((verb, rest)) = rest.split_first().filter(|(verb, _)| verbs.contains(&verb.as_str())) else {
                return Some(Err(format!("report takes one of {}", verbs.join(", "))));
            };
            Some(report(verb, rest))
        }
        _ => None,
    }
}

fn report(verb: &str, rest: &[String]) -> Result<(Report, bool), String> {
    let of = format!("report {verb}");
    let mut words = Words::new(&of, rest);
    let json = words.flag("--json")?;
    let report = match verb {
        "step" => Report::Step(words.text("what was done, in quotes")?),
        "assert" => {
            // Either may be empty here: what fails is taken all the same.
            let mut given = |option: &str, what: &str| words.option(option)?.ok_or_else(|| format!("{of} needs {option} and {what}"));
            let expected = given("--expected", "what is to be there")?;
            let actual = given("--actual", "what is there")?;
            let holds = match (words.flag("--pass")?, words.flag("--fail")?) {
                (true, true) => return Err("--pass and --fail do not go together".into()),
                (true, _) => Some(true),
                (_, true) => Some(false),
                _ => None,
            };
            let id = words.text("the ID of an assertion")?;
            if !valid_name(&id) {
                return Err(format!("the ID of an assertion is up to {MAX_NAME} of a-z, 0-9, _ and -"));
            }
            Report::Assert { id, expected, actual, holds }
        }
        "evidence" => match (words.option("--text")?, words.flag("--shot")?) {
            (Some(text), false) => Report::Text(text),
            (None, true) => Report::Shot,
            _ => return Err("report evidence takes --text TEXT, or --shot for a picture of the page".into()),
        },
        "build" => Report::Build(scenario::label("the build", words.text("what the server says it serves")?)?),
        _ => Report::Finish { blocked: words.option("--blocked")? },
    };
    words.end()?;
    Ok((report, json))
}

/// The answer to `args` when nothing was done, for `why`. Only what is said here
/// can be JSON: a page answers in text.
pub fn error(args: &[String], why: impl ToString) -> String {
    let here = args.first().is_some_and(|word| word == "brief" || word == "report");
    Reply::error(why).print(here && wants_json(args))
}

/// What `args` say of an assertion, whatever else is wrong with them: which one, and
/// whether it holds. `None` when they are no report of one.
pub(super) fn unread(args: &[String]) -> Option<(Of, Option<bool>)> {
    let rest = args.strip_prefix(&["report".to_string()])?;
    let mut words = Words::new("report", rest);
    let mut text = |option: &str| words.options(option).ok().and_then(|mut all| all.pop()).filter(|text| !text.trim().is_empty());
    let (expected, actual) = (text("--expected"), text("--actual"));
    let mut said = |flag: &str| words.flag(flag) != Ok(false);
    let verdict = match (said("--pass"), said("--fail")) {
        (false, false) => expected.as_ref().zip(actual.as_ref()).filter(|(a, b)| a.trim() == b.trim()).map(|_| true),
        (pass, fail) => (pass != fail).then_some(pass),
    };
    let asserts = words.text("a verb").is_ok_and(|verb| verb == "assert");
    let name = words.text("a name").ok().filter(|name| asserts && valid_name(name));
    let trimmed = |text: String| text.trim().to_string();
    let of = match (name, expected) {
        (Some(name), _) => Of::Named(name),
        (_, Some(expected)) => Of::Told(trimmed(expected), actual.map(trimmed)),
        _ => Of::Unknown,
    };
    (asserts || verdict == Some(false)).then_some((of, verdict))
}

impl Swarm {
    /// Nothing was done for `args`, which the helper of `session` sent, for `why`.
    /// If they reported a failure, or perhaps one, that is not forgotten.
    pub fn not_done(&mut self, session: SessionId, args: &[String], why: &str) {
        if self.too_late(session).is_none()
            && let Some((of, verdict)) = unread(args)
            && let Some((session, kept)) = self.with_kept(session)
        {
            session.record.not_taken((of, verdict), why, &session.scenario, kept);
        }
    }

    /// Why the helper of `session` can report nothing more. What it says is late,
    /// or said twice, and changes nothing.
    pub fn too_late(&self, session: SessionId) -> Option<Reply> {
        let (_, _, task, at) = self.find(session)?;
        let member = self.member(session)?;
        if at + 1 < task.attempts.len() {
            return Some(Reply::unchanged(&member, &format!("{}; this changed nothing", Refused::Stale(member.to_string()))));
        }
        let State::Over(end) = &task.attempts[at].state else { return None };
        Some(Reply::unchanged(&member, &format!("{member} has ended as {} already, in attempt {}: this changed nothing", end.outcome.word(), member.attempt)))
    }

    /// Takes a step, an assertion or a text that the helper of `session` reports.
    /// `viewport`: how large its page is now.
    pub fn takes(&mut self, session: SessionId, report: &Report, viewport: Option<Size>) -> Result<Reply, String> {
        if let Some(late) = self.too_late(session) {
            return Ok(late);
        }
        let member = self.member(session).ok_or("unknown session")?;
        let (it, kept) = self.with_kept(session).ok_or("unknown session")?;
        let (record, scenario) = (&mut it.record, &it.scenario);
        let took = match report {
            Report::Step(text) => record.step(text, scenario, kept)?,
            Report::Text(text) => record.text(text, scenario, kept)?,
            Report::Build(build) => record.build(build, scenario, kept)?,
            Report::Assert { id, expected, actual, holds } => record.assertion(id, (expected, actual), *holds, viewport, scenario, kept)?,
            Report::Shot | Report::Finish { .. } | Report::Brief => return Err("this is no report that is only noted".into()),
        };
        if took == Took::Again {
            return Ok(Reply::unchanged(&member, "this was reported before, and counts once"));
        }
        Ok(match (report, record.assertions.last()) {
            (Report::Assert { .. }, Some(last)) => Reply::asserted(&member, last, &record.missing(scenario).collect::<Vec<_>>()),
            _ => Reply::noted(&member),
        })
    }

    /// Whether another picture goes with `session`.
    pub fn has_room(&self, session: SessionId) -> Result<(), String> {
        self.found(session).map_or(Ok(()), |s| s.record.has_room())
    }

    /// The picture its helper asked for is in `file`, with so many `bytes`. An
    /// error when it is not kept: the file is to go then.
    pub fn pictured(&mut self, session: SessionId, file: PathBuf, bytes: u64, viewport: Option<Size>) -> Result<Member, String> {
        let member = self.live(session).map_err(|why| why.to_string())?;
        let (it, kept) = self.with_kept(session).ok_or("unknown session")?;
        it.record.picture(file, bytes, viewport, kept)?;
        Ok(member)
    }

    /// `session`, and how much text its run keeps.
    pub(super) fn with_kept(&mut self, session: SessionId) -> Option<(&mut Session, &mut Kept)> {
        self.changes += 1;
        let mut runs = self.runs.values_mut();
        runs.find_map(|run| run.tasks.iter_mut().flat_map(|t| &mut t.attempts).find(|s| s.id == session).map(|s| (s, &mut run.kept)))
    }

    /// A command goes to the page of `session`.
    pub fn drove(&mut self, session: SessionId, what: Drove) {
        if let Some(session) = self.session_mut(session) {
            session.record.drove(what);
        }
    }

    /// The same if its session is closed before its helper said it had finished:
    /// never as passed.
    pub fn closed_early(&self, session: SessionId) -> (Outcome, Option<String>) {
        let failed = self.outcome(session, None).filter(|(outcome, _)| *outcome == Outcome::Failed);
        failed.unwrap_or((Outcome::Incomplete, Some("its session was closed before it finished".into())))
    }

    /// What `session` has come to if it ends now by itself.
    pub fn outcome(&self, session: SessionId, blocked: Option<String>) -> Option<(Outcome, Option<String>)> {
        let it = self.found(session)?;
        Some(it.record.outcome(&it.scenario, blocked, matches!(it.state, State::Running(_))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(words: &[&str]) -> Option<Result<(Report, bool), String>> {
        parse(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn words_for_the_page_are_no_report() {
        for words in [&["read"][..], &["type", "e4", "report"], &["open", "brief"], &["reports"], &[]] {
            assert_eq!(read(words), None, "{words:?}");
        }
    }

    #[test]
    fn each_report_is_read() {
        let is = |words: &[&str]| read(words).unwrap().unwrap();
        assert_eq!(is(&["brief"]), (Report::Brief, false));
        assert_eq!(is(&["brief", "--json"]), (Report::Brief, true));
        assert_eq!(is(&["report", "step", "Add an item"]), (Report::Step("Add an item".into()), false));
        let found = |holds| Report::Assert { id: "one-order".into(), expected: "1".into(), actual: "2 orders".into(), holds };
        assert_eq!(is(&["report", "assert", "one-order", "--expected", "1", "--actual", "2 orders"]), (found(None), false));
        assert_eq!(is(&["report", "assert", "--actual=2 orders", "--expected", "1", "--pass", "one-order", "--json"]), (found(Some(true)), true));
        assert_eq!(is(&["report", "assert", "one-order", "--expected", "1", "--actual", "2 orders", "--fail"]), (found(Some(false)), false));
        assert_eq!(is(&["report", "evidence", "--text", "order_count = 2"]), (Report::Text("order_count = 2".into()), false));
        assert_eq!(is(&["report", "evidence", "--text", "--timeout=3 was ignored"]), (Report::Text("--timeout=3 was ignored".into()), false));
        assert_eq!(is(&["report", "step", "-- a line --"]), (Report::Step("-- a line --".into()), false));
        assert_eq!(is(&["report", "evidence", "--shot"]), (Report::Shot, false));
        assert_eq!(is(&["report", "finish"]), (Report::Finish { blocked: None }, false));
        assert_eq!(is(&["report", "finish", "--blocked", "the shop is down"]), (Report::Finish { blocked: Some("the shop is down".into()) }, false));
    }

    #[test]
    fn what_is_wrong_with_a_report_is_said() {
        for (words, why) in [
            (&["report"][..], "report takes one of step, assert, evidence, build, finish"),
            (&["report", "passed"], "report takes one of"),
            (&["report", "step"], "report step needs what was done"),
            (&["report", "step", "Add", "item"], "report step has a word too many"),
            (&["report", "assert", "one-order"], "report assert needs --expected"),
            (&["report", "assert", "one-order", "--expected", "1"], "report assert needs --actual"),
            (&["report", "assert", "--expected", "1", "--actual", "1"], "report assert needs the ID"),
            (&["report", "assert", "One order", "--expected", "1", "--actual", "1"], "the ID of an assertion is up to 32"),
            (&["report", "assert", "a", "--expected", "1", "--actual", "1", "--pass", "--fail"], "--pass and --fail do not go together"),
            (&["report", "evidence"], "report evidence takes --text TEXT"),
            (&["report", "evidence", "--shot", "--text", "a"], "report evidence takes --text TEXT"),
            (&["report", "assert", "a", "--expected", "1", "--actual", "--fail"], "--actual needs a word"),
            (&["report", "finish", "--passed"], "report finish has no option \"--passed\""),
            (&["report", "finish", "--blocked"], "--blocked needs a word"),
            (&["brief", "all"], "brief has a word too many"),
        ] {
            let said = read(words).unwrap().unwrap_err();
            assert!(said.starts_with(why), "{words:?}: {said}");
        }
    }

    #[test]
    fn a_text_can_be_empty_so_that_a_failure_is_taken() {
        let found = |actual: &str, holds| Report::Assert { id: "a".into(), expected: "1".into(), actual: actual.into(), holds };
        assert_eq!(read(&["report", "assert", "a", "--expected", "1", "--actual", "", "--fail"]), Some(Ok((found("", Some(false)), false))));
        assert_eq!(read(&["report", "assert", "a", "--expected=1", "--actual=", "--pass"]), Some(Ok((found("", Some(true)), false))));
    }

    #[test]
    fn a_report_that_went_wrong_still_says_whether_it_was_of_a_failure() {
        let is = |words: &[&str]| unread(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>());
        let of = |name: &str, verdict| Some((Of::Named(name.into()), verdict));
        let told = |expected: &str, actual: Option<&str>, verdict| Some((Of::Told(expected.into(), actual.map(String::from)), verdict));
        for (words, said) in [
            (&["report", "assert", "a", "--expected", "1", "--actual", "--fail"][..], of("a", Some(false))),
            (&["report", "assert", "a", "--fail"], of("a", Some(false))),
            (&["report", "assert", "a", "--actual=2", "--fail", "--fail", "--expected", "1", "--expected", "1"], of("a", Some(false))),
            (&["report", "assert", "One order", "--expected", "1 order", "--actual", " 2", "--fail"], told("1 order", Some("2"), Some(false))),
            (&["report", "assert", "One order", "--expected", "1 order"], told("1 order", None, None)),
            (&["report", "--fail", "assert", "a", "--now"], of("a", Some(false))),
            (&["report", "finish", "--fail"], Some((Of::Unknown, Some(false)))),
            (&["report", "assert", "a", "--expected", "1", "--actual", "2", "--now"], of("a", None)),
            (&["report", "assert", "a", "--expected", "1", "--actual", "1", "--now"], of("a", Some(true))),
            (&["report", "assert", "a", "--expected", "1", "--actual", "1", "--fail", "--now"], of("a", Some(false))),
            (&["report", "assert", "a", "--pass"], of("a", Some(true))),
            (&["report", "assert", "a", "--pass", "--fail"], of("a", None)),
            (&["report", "assert", "a"], of("a", None)),
            (&["report", "assert"], Some((Of::Unknown, None))),
            // What a text says is no flag.
            (&["report", "step", "it was no --fail"], None),
            (&["report", "finish", "--passed"], None),
            (&["report", "evidence", "--shot"], None),
            (&["report"], None),
            (&["brief", "--fail"], None),
            (&["click", "e1", "--fail"], None),
            (&[], None),
        ] {
            assert_eq!(is(words), said, "{words:?}");
        }
    }

    #[test]
    fn what_a_page_did_not_do_is_an_error_in_json_and_stays_as_it_is_in_text() {
        for (said, why) in [("error  the page has gone", "the page has gone"), ("cancelled  the task has ended", "cancelled  the task has ended")] {
            let reply = Reply::not_done(said.into());
            assert_eq!((reply.print(false), &reply.json), (said.to_string(), &serde_json::json!({ "ok": false, "error": why })));
        }
    }

    #[test]
    fn an_error_of_a_report_is_json_when_that_was_asked_for() {
        let said = |words: &[&str]| error(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>(), Refused::UnknownSession);
        let json = r#"{"error":"unknown session: none has this handle","ok":false}"#;
        for (words, expected) in [
            (&["brief", "--json"][..], json),
            (&["report", "assert", "--json"], json),
            (&["report", "--json", "nothing"], json),
            (&["brief"], "error  unknown session: none has this handle"),
            (&["type", "e4", "--json"], "error  unknown session: none has this handle"),
        ] {
            let told = said(words);
            if expected == json {
                assert_eq!(serde_json::from_str::<serde_json::Value>(&told).unwrap(), serde_json::from_str::<serde_json::Value>(json).unwrap(), "{words:?}");
            } else {
                assert_eq!(told, expected, "{words:?}");
            }
        }
    }
}
