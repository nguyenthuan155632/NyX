//! What a run of browser tests tried, one attempt at one scenario after the
//! other: where it ran, on which build, what it was to assert and what came of
//! that. A review keeps these beside its findings, so that what failed first
//! can still be seen once it was tried again, and so that whether a repair
//! holds is read from what ran and not from what somebody says
//! ([`proof`](crate::proof)).
//!
//! An attempt is known by its run, its scenario and its number, and never
//! changes: the same one again is the same. No handle, page or pane is in it,
//! so it gives no right over a browser, and is as good days later.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::limits::{self, MAX_DOCUMENT, MAX_ID, MAX_TEXT};

/// Longest name of a scenario or an assertion.
const MAX_NAME: usize = 32;
/// Most assertions one attempt reports, and is still to report.
const MAX_ASSERTED: usize = 100;

/// How an attempt ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Passed,
    Failed,
    /// It could not be done.
    Blocked,
    TimedOut,
    Cancelled,
    /// It ended, and did not say all it was to say.
    Incomplete,
}

impl Outcome {
    pub const ALL: [Outcome; 6] = [Outcome::Passed, Outcome::Failed, Outcome::Blocked, Outcome::TimedOut, Outcome::Cancelled, Outcome::Incomplete];

    /// As a result has it: `timed-out`.
    pub fn name(self) -> &'static str {
        match self {
            Outcome::Passed => "passed",
            Outcome::Failed => "failed",
            Outcome::Blocked => "blocked",
            Outcome::TimedOut => "timed-out",
            Outcome::Cancelled => "cancelled",
            Outcome::Incomplete => "incomplete",
        }
    }

    pub fn parse(word: &str) -> Option<Outcome> {
        Outcome::ALL.into_iter().find(|o| o.name() == word)
    }

    /// It went to its end. Of any other nothing that holds is taken for sure.
    pub fn is_whole(self) -> bool {
        matches!(self, Outcome::Passed | Outcome::Failed)
    }
}

/// Which attempt: the same in every NyX, and in a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttemptId {
    pub run: String,
    pub task: String,
    /// From 1.
    pub attempt: u32,
}

impl fmt::Display for AttemptId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "attempt {} at {} in {}", self.attempt, self.task, self.run)
    }
}

/// What an attempt reported of one assertion.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asserted {
    pub id: String,
    /// What it means, as who planned the run said it; `None` when the run was
    /// not to report it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub says: Option<String>,
    pub expected: String,
    pub actual: String,
    pub passed: bool,
}

/// The command an attempt was cut off at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    pub command: String,
    /// Whether it had reached the page: `yes`, `no` or `unsure`.
    pub sent: String,
}

/// See the module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attempt {
    /// What the run is known by for good, such as `run_1.3f9ab2c4d5e6`.
    pub run: String,
    /// When the run began, in ms since 1970.
    pub began: u64,
    /// The scenario.
    pub task: String,
    pub attempt: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker: Option<String>,
    pub engine: String,
    pub outcome: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suite: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// The size the page was to have, in its own px.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport: Option<(u32, u32)>,
    /// What it was to test, as who planned it said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    /// What the server said that it serves; `None` when it was not asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub served: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asserted: Vec<Asserted>,
    /// The assertions it was to report and did not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<Cut>,
    /// When it had its page and when it ended, in ms from the start of the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<u64>,
}

impl Attempt {
    pub fn id(&self) -> AttemptId {
        AttemptId { run: self.run.clone(), task: self.task.clone(), attempt: self.attempt }
    }

    pub fn is(&self, id: &AttemptId) -> bool {
        self.run == id.run && self.task == id.task && self.attempt == id.attempt
    }

    /// What it ran on: the server knows that better than who planned it.
    pub fn tested(&self) -> Option<&str> {
        self.served.as_deref().or(self.build.as_deref())
    }

    /// What it was to test and what the server said, when these are not the
    /// same: then it says nothing of either.
    pub fn elsewhere(&self) -> Option<(&str, &str)> {
        self.build.as_deref().zip(self.served.as_deref()).filter(|(build, served)| build != served)
    }

    /// Whether `assertion` holds; `None` when it was not reported. One that
    /// failed once is not taken back by the same attempt.
    pub fn verdict(&self, assertion: &str) -> Option<bool> {
        let mut said = self.asserted.iter().filter(|a| a.id == assertion).peekable();
        said.peek()?;
        Some(said.all(|a| a.passed))
    }

    /// What it reported of `assertion`: that it failed, when it did.
    pub fn of(&self, assertion: &str) -> Option<&Asserted> {
        let said = || self.asserted.iter().filter(|a| a.id == assertion);
        said().find(|a| !a.passed).or_else(|| said().next())
    }

    /// Whether these two are attempts at the same thing: at one scenario, in
    /// one engine, with one seed and one size of the page.
    pub fn is_like(&self, other: &Attempt) -> bool {
        self.task == other.task && self.engine == other.engine && self.seed == other.seed && self.viewport == other.viewport
    }

    /// Whether these two are of one suite, or of one run when it has no suite:
    /// what a scenario or an assertion is called means the same only there.
    pub fn is_of(&self, suite: Option<&str>, run: &str) -> bool {
        match (self.suite.as_deref(), suite) {
            (None, None) => self.run == run,
            (mine, other) => mine == other,
        }
    }

    /// Which came first. Within a run the number says so, and that is right
    /// also when a clock was set.
    pub fn order(&self) -> (u64, &str, u32) {
        (self.began, &self.run, self.attempt)
    }

    /// How many bytes it takes.
    pub(crate) fn size(&self) -> usize {
        serde_json::to_vec(self).map_or(usize::MAX, |json| json.len())
    }

    /// The same, its texts cut until it is no longer than a document may be.
    pub(crate) fn fitted(mut self) -> Attempt {
        let mut most = MAX_TEXT;
        while self.size() > MAX_DOCUMENT && most > 16 {
            most /= 2;
            let short = |text: &mut String| {
                if text.len() > most {
                    *text = format!("{}…", limits::cut(text, most));
                }
            };
            for a in &mut self.asserted {
                short(&mut a.expected);
                short(&mut a.actual);
                a.says.iter_mut().for_each(short);
            }
            self.why.iter_mut().for_each(short);
        }
        self
    }

    /// Whether every part is within its bounds.
    pub fn check(&self) -> Result<(), String> {
        limits::id(&self.run).map_err(|_| format!("run {:?} is not what a run is known by", limits::cut(&self.run, MAX_ID)))?;
        name("task", &self.task)?;
        if self.attempt == 0 {
            return Err("attempt is 0; attempts count from 1".into());
        }
        limits::line("engine", &self.engine, MAX_NAME)?;
        for (what, value) in [("worker", &self.worker), ("suite", &self.suite), ("build", &self.build), ("served", &self.served)] {
            value.iter().try_for_each(|v| limits::line(what, v, MAX_LABEL))?;
        }
        self.why.iter().try_for_each(|why| limits::text("why", why, MAX_TEXT + 3, false))?;
        if self.asserted.len() > MAX_ASSERTED || self.missing.len() > MAX_ASSERTED {
            return Err(format!("the attempt has more than {MAX_ASSERTED} assertions"));
        }
        for a in &self.asserted {
            name("the id of an assertion", &a.id)?;
            limits::text("says", a.says.as_deref().unwrap_or_default(), MAX_TEXT + 3, false)?;
            limits::text("expected", &a.expected, MAX_TEXT + 3, false)?;
            limits::text("actual", &a.actual, MAX_TEXT + 3, false)?;
        }
        self.missing.iter().try_for_each(|id| name("the id of an assertion", id))?;
        if let Some(cut) = &self.cut {
            limits::line("the command it was cut off at", &cut.command, MAX_TEXT)?;
            if !["yes", "no", "unsure"].contains(&cut.sent.as_str()) {
                return Err("whether that was sent is yes, no or unsure".into());
            }
        }
        if self.started.zip(self.ended).is_some_and(|(from, to)| to < from) {
            return Err("the attempt ended before it started".into());
        }
        let size = self.size();
        if size > MAX_DOCUMENT { Err(format!("the attempt has {size} bytes; at most {MAX_DOCUMENT} are taken")) } else { Ok(()) }
    }
}

/// Longest name of a suite or a build: a server can have said four builds, of 80
/// letters each.
const MAX_LABEL: usize = 1400;

/// What the finding of `assertion` of the scenario `task` is called. Neither
/// has a dot in it, so no two have the same.
pub fn finding_id(task: &str, assertion: &str) -> String {
    format!("{task}.{assertion}")
}

/// `value` as the name of a scenario or an assertion, as a run takes them.
fn name(what: &str, value: &str) -> Result<(), String> {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_';
    let good = value.len() <= MAX_NAME && value.bytes().all(plain) && value.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric());
    if good { Ok(()) } else { Err(format!("{what} is up to {MAX_NAME} of a-z, 0-9, _ and -")) }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Attempt `n` at `task` in the run `run`, on `build`, which reported
    /// `asserted` as (id, holds).
    pub(crate) fn attempt((run, began): (&str, u64), task: &str, n: u32, build: &str, outcome: Outcome, asserted: &[(&str, bool)]) -> Attempt {
        let asserted = asserted.iter().map(|&(id, passed)| Asserted {
            id: id.into(),
            says: Some(format!("what {id} means")),
            expected: "order_count = 1".into(),
            actual: if passed { "order_count = 1" } else { "order_count = 2" }.into(),
            passed,
        });
        Attempt {
            run: run.into(),
            began,
            task: task.into(),
            attempt: n,
            worker: Some(format!("w{n}")),
            engine: "webkit".into(),
            outcome,
            why: None,
            suite: Some("shop-demo".into()),
            seed: Some(47),
            viewport: None,
            build: Some(build.into()),
            served: None,
            asserted: asserted.collect(),
            missing: Vec::new(),
            cut: None,
            started: Some(1000 * u64::from(n)),
            ended: Some(1000 * u64::from(n) + 500),
        }
    }

    #[test]
    fn an_attempt_is_read_as_it_was_written_and_nothing_else_is_taken() {
        let a = attempt(("run_1.ab", 5), "checkout", 1, "shop-1", Outcome::TimedOut, &[("single-order", false)]);
        a.check().unwrap();
        let mut json = serde_json::to_value(&a).unwrap();
        assert_eq!(json["outcome"], "timed-out");
        assert_eq!(serde_json::from_value::<Attempt>(json.clone()).unwrap(), a);
        json["handle"] = "s_checkout-1".into();
        assert!(serde_json::from_value::<Attempt>(json).unwrap_err().to_string().contains("unknown field `handle`"));
        type Change = fn(&mut Attempt);
        let wrong: [(Change, &str); 8] = [
            (|a| a.run = "a b".into(), "not what a run is known by"),
            (|a| a.task = "a.b".into(), "task is up to 32"),
            (|a| a.task = "-a".into(), "task is up to 32"),
            (|a| a.attempt = 0, "count from 1"),
            (|a| a.build = Some("a\nb".into()), "build has to be one line"),
            (|a| a.asserted[0].actual = "\u{1b}[2J".into(), "actual has a control character"),
            (|a| a.missing = vec!["single-order".into(); 101], "more than 100"),
            (|a| a.ended = Some(1), "ended before it started"),
        ];
        for (change, why) in wrong {
            let mut a = a.clone();
            change(&mut a);
            assert!(a.check().unwrap_err().contains(why), "{why}: {:?}", a.check());
        }
    }

    #[test]
    fn what_failed_once_is_not_taken_back_by_the_same_attempt() {
        let a = attempt(("run_1.ab", 5), "checkout", 1, "shop-1", Outcome::Failed, &[("a", true), ("b", false), ("b", true)]);
        assert_eq!((a.verdict("a"), a.verdict("b"), a.verdict("c")), (Some(true), Some(false), None));
        assert_eq!(a.of("b").map(|b| b.passed), Some(false));
    }

    #[test]
    fn one_that_says_too_much_is_cut_until_it_fits() {
        let mut a = attempt(("run_1.ab", 5), "checkout", 1, "shop-1", Outcome::Failed, &[("a", false); 64]);
        a.asserted.iter_mut().for_each(|a| (a.expected, a.actual) = ("é".repeat(1000), "\"".repeat(1000)));
        assert!(a.check().unwrap_err().contains("at most 32768"));
        let a = a.fitted();
        a.check().unwrap();
        assert!(a.asserted.len() == 64 && a.asserted[0].expected.ends_with('…'));
    }
}
