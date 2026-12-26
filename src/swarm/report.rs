//! What a helper says of its own task: `nyx web --session HANDLE report …` and
//! `brief`. They are for its session, and never for the page.

use std::path::PathBuf;

use super::command::Words;
use super::handle::{MAX_NAME, valid_name};
use super::record::{Drove, Kept, Outcome, Size, Took};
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
            let expected = words.needs("--expected", "what is to be there")?;
            let actual = words.needs("--actual", "what is there")?;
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

impl Swarm {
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
    fn with_kept(&mut self, session: SessionId) -> Option<(&mut Session, &mut Kept)> {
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
            (&["report", "finish", "--passed"], "report finish has no option \"--passed\""),
            (&["report", "finish", "--blocked"], "--blocked needs a word"),
            (&["brief", "all"], "brief has a word too many"),
        ] {
            let said = read(words).unwrap().unwrap_err();
            assert!(said.starts_with(why), "{words:?}: {said}");
        }
    }
}
