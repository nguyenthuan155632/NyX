//! What an attempt at a task reported, and what that makes of it. Nothing that
//! is not there is ever taken for good.

use std::path::PathBuf;

use super::handle;
use super::scenario::{self, MOST_ASSERTS, Scenario};
use crate::browsing::Cut;

/// Most steps, assertions and pieces of evidence of an attempt.
const MOST_STEPS: usize = 100;
const MOST_REPORTED: usize = 2 * MOST_ASSERTS;
pub const MOST_EVIDENCE: usize = 20;
const MOST_BUILDS: usize = 4;
/// Most characters of a step, of what was expected or found, and of a text kept
/// as evidence.
const STEP: usize = 300;
const FOUND: usize = 1000;
const EVIDENCE: usize = 8000;
/// Most bytes the pictures of an attempt have together.
pub const PICTURES: u64 = 20 * 1024 * 1024;
/// Most bytes of text a run keeps: all its results have to fit in one reply
/// (see `instance::MAX_ANSWER`), with what stands around it. Notes stop first, so
/// that what a task found is still taken when they are many.
const NOTES: usize = 350 * 1024;
const ALL: usize = 600 * 1024;
/// Most characters of why an attempt ended.
const WHY: usize = 1000;
/// What stands for a secret.
pub const HIDDEN: &str = "•••";
/// A secret shorter than this could be part of any word.
const TELLING: usize = 4;

/// What becomes of an attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    pub fn word(self) -> &'static str {
        match self {
            Outcome::Passed => "passed",
            Outcome::Failed => "failed",
            Outcome::Blocked => "blocked",
            Outcome::TimedOut => "timed-out",
            Outcome::Cancelled => "cancelled",
            Outcome::Incomplete => "incomplete",
        }
    }

    /// It found something wrong, or was too slow to tell.
    pub fn failed(self) -> bool {
        matches!(self, Outcome::Failed | Outcome::TimedOut)
    }
}

/// How large a page was, in its own px.
pub type Size = (u32, u32);

#[derive(Clone, Debug, PartialEq)]
pub struct Assertion {
    pub id: String,
    pub expected: String,
    pub actual: String,
    pub passed: bool,
    /// The task was to report it.
    pub declared: bool,
    pub viewport: Option<Size>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Evidence {
    Text(String),
    /// A picture of the page, in this file.
    Picture(PathBuf, Option<Size>),
}

/// What a command does, going by its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drove {
    /// It only opened or looked at a page.
    Looks,
    Acts,
    /// A step of a saved flow.
    Flow,
}

#[derive(Debug, Default)]
pub struct Record {
    pub steps: Vec<String>,
    pub assertions: Vec<Assertion>,
    pub evidence: Vec<Evidence>,
    /// Bytes of the pictures.
    pictures: u64,
    /// How many commands its page was sent, how many of them acted, and how
    /// many were steps of a flow.
    pub commands: usize,
    acts: usize,
    flows: usize,
    /// The step that was cut off when it ended.
    pub cut: Option<Cut>,
    /// What its server said that it serves, once for each answer.
    served: Vec<String>,
    pub viewport: Option<Size>,
}

/// How much text a run keeps.
#[derive(Debug, Default)]
pub struct Kept(usize);

impl Kept {
    /// `texts` are kept too. `notes`: they are of less weight than what a task
    /// found.
    pub fn takes(&mut self, texts: &[&str], notes: bool) -> Result<(), String> {
        // As JSON has them, a line break takes two.
        let size: usize = texts.iter().map(|text| serde_json::to_string(text).map_or(text.len(), |json| json.len())).sum();
        let most = if notes { NOTES } else { ALL };
        if self.0 + size > most {
            return Err(format!("this run has kept {} KB of text, and no more goes: what was reported before is all there", most / 1024));
        }
        self.0 += size;
        Ok(())
    }
}

/// `text` without what is not to be in a result: the secrets of `scenario`, the
/// secret of a handle, and what is no text.
pub fn clean(text: &str, scenario: &Scenario) -> String {
    let mut text: String = text.trim().chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    for secret in scenario.secrets().filter(|s| s.chars().count() >= TELLING) {
        text = text.replace(secret, HIDDEN);
    }
    handle::hide(&text, HIDDEN)
}

/// Why an attempt ended, no longer than that takes.
pub fn reason(why: &str, scenario: &Scenario) -> String {
    let why = clean(why, scenario);
    let end = why.char_indices().nth(WHY).map(|(at, _)| at);
    end.map_or_else(|| why.clone(), |end| format!("{}…", &why[..end]))
}

/// The same, if it is not too long.
fn fits(what: &str, text: &str, most: usize, scenario: &Scenario) -> Result<String, String> {
    let text = clean(text, scenario);
    match text.chars().count() {
        0 => Err(format!("{what} is empty")),
        n if n > most => Err(format!("{what} has {n} characters, and takes up to {most}")),
        _ => Ok(text),
    }
}

/// What a report did.
#[derive(Clone, Debug, PartialEq)]
pub enum Took {
    New,
    /// It was reported before, word for word: that counts once.
    Again,
}

impl Record {
    pub fn step(&mut self, text: &str, scenario: &Scenario, kept: &mut Kept) -> Result<Took, String> {
        let text = fits("the step", text, STEP, scenario)?;
        if self.steps.last() == Some(&text) {
            return Ok(Took::Again);
        }
        if self.steps.len() >= MOST_STEPS {
            return Err(format!("{MOST_STEPS} steps are kept, and no more go"));
        }
        kept.takes(&[&text], true)?;
        self.steps.push(text);
        Ok(Took::New)
    }

    /// `verdict`: whether it holds. Without one both have to be the same: whether
    /// two wordings mean the same is not guessed, as nothing that failed is taken
    /// back. One that was reported otherwise before stays too.
    pub fn assertion(&mut self, id: &str, (expected, actual): (&str, &str), verdict: Option<bool>, viewport: Option<Size>, scenario: &Scenario, kept: &mut Kept) -> Result<Took, String> {
        let (expected, actual) = (fits("what was expected", expected, FOUND, scenario)?, fits("what was found", actual, FOUND, scenario)?);
        let passed = verdict.or((expected == actual).then_some(true)).ok_or("the two texts differ, and nothing was noted: say it again with --pass if it holds all the same, or with --fail")?;
        if self.assertions.iter().any(|a| a.id == id && a.passed == passed && a.expected == expected && a.actual == actual) {
            return Ok(Took::Again);
        }
        if self.assertions.len() >= MOST_REPORTED {
            return Err(format!("{MOST_REPORTED} assertions are kept, and no more go"));
        }
        let says = scenario.asserts.iter().find(|(known, _)| known == id).map(|(_, says)| says.as_str());
        // A result has them up to three times: in the list of assertions, as what
        // tells most, and as why it failed.
        kept.takes(&[&expected, &actual, &expected, &actual, &expected, &actual, says.unwrap_or_default()], false)?;
        let declared = says.is_some();
        self.viewport = viewport.or(self.viewport);
        self.assertions.push(Assertion { id: id.into(), expected, actual, passed, declared, viewport });
        Ok(Took::New)
    }

    pub fn text(&mut self, text: &str, scenario: &Scenario, kept: &mut Kept) -> Result<Took, String> {
        let text = fits("the evidence", text, EVIDENCE, scenario)?;
        if self.evidence.contains(&Evidence::Text(text.clone())) {
            return Ok(Took::Again);
        }
        self.has_room()?;
        kept.takes(&[&text], true)?;
        self.evidence.push(Evidence::Text(text));
        Ok(Took::New)
    }

    /// What the server says that it serves. That it says something else later is
    /// kept too: then what was found is of neither.
    pub fn build(&mut self, build: &str, scenario: &Scenario, kept: &mut Kept) -> Result<Took, String> {
        let build = clean(build, scenario);
        if build.is_empty() {
            return Err("the build is empty".into());
        }
        if self.served.contains(&build) {
            return Ok(Took::Again);
        }
        if self.served.len() >= MOST_BUILDS {
            return Err(format!("the server said {MOST_BUILDS} builds already, and no more are kept"));
        }
        kept.takes(&[&build], false)?;
        self.served.push(build);
        Ok(Took::New)
    }

    /// The same in a line; `None` when nobody asked it.
    pub fn served(&self) -> Option<String> {
        (!self.served.is_empty()).then(|| self.served.join(", then "))
    }

    /// Whether another piece of evidence goes.
    pub fn has_room(&self) -> Result<(), String> {
        if self.evidence.len() >= MOST_EVIDENCE { Err(format!("{MOST_EVIDENCE} pieces of evidence are kept, and no more go")) } else { Ok(()) }
    }

    /// A picture that is in `file` now, with so many `bytes`. An error when it is
    /// not kept: the file is to go then.
    pub fn picture(&mut self, file: PathBuf, bytes: u64, viewport: Option<Size>, kept: &mut Kept) -> Result<(), String> {
        self.has_room()?;
        if self.pictures + bytes > PICTURES {
            return Err(format!("the pictures of an attempt take up to {} MB, and this one is over that", PICTURES / 1024 / 1024));
        }
        kept.takes(&[&file.to_string_lossy()], true)?;
        self.pictures += bytes;
        self.evidence.push(Evidence::Picture(file, viewport));
        Ok(())
    }

    pub fn drove(&mut self, what: Drove) {
        self.commands += 1;
        match what {
            Drove::Looks => {}
            Drove::Acts => self.acts += 1,
            Drove::Flow => self.flows += 1,
        }
    }

    /// `flow` when all that acted in the page were steps of saved flows. Who sent
    /// single commands nobody knows here: a helper, a script or a person.
    pub fn mode(&self) -> &'static str {
        match (self.acts, self.flows) {
            (_, 0) => "direct",
            (0, _) => "flow",
            _ => "mixed",
        }
    }

    /// The assertion that says most of the outcome: the first that failed, else
    /// the first.
    pub fn telling(&self) -> Option<&Assertion> {
        self.assertions.iter().find(|a| !a.passed).or(self.assertions.first())
    }

    /// The names of those that were to be reported and are not.
    pub fn missing<'a>(&'a self, scenario: &'a Scenario) -> impl Iterator<Item = &'a str> {
        scenario.asserts.iter().map(|(id, _)| id.as_str()).filter(|id| !self.assertions.iter().any(|a| a.id == *id))
    }

    /// What an attempt that ends by itself has come to, and why. `blocked`: it
    /// says that it could not go on. `ran`: it had a page.
    pub fn outcome(&self, scenario: &Scenario, blocked: Option<String>, ran: bool) -> (Outcome, Option<String>) {
        if let Some(failed) = self.assertions.iter().find(|a| !a.passed) {
            return (Outcome::Failed, Some(format!("{}: expected {}, found {}", failed.id, failed.expected, failed.actual)));
        }
        if blocked.is_some() {
            return (Outcome::Blocked, blocked);
        }
        let missing: Vec<&str> = self.missing(scenario).collect();
        if !missing.is_empty() {
            return (Outcome::Incomplete, Some(format!("not reported: {}", missing.join(", "))));
        }
        if self.assertions.is_empty() {
            return (Outcome::Incomplete, Some("no assertion was reported".into()));
        }
        if !ran {
            return (Outcome::Incomplete, Some("it opened no page, so what it reported is not of one".into()));
        }
        (Outcome::Passed, None)
    }
}

/// `data` as a result shows it.
pub fn shown(data: &[(String, String)]) -> impl Iterator<Item = (&str, &str)> {
    data.iter().map(|(key, value)| (key.as_str(), if scenario::secret(key) { HIDDEN } else { value.as_str() }))
}
