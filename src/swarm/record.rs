//! What an attempt at a task reported, and what that makes of it. Nothing that
//! is not there is ever taken for good.

use std::cmp::Reverse;
use std::path::PathBuf;

use super::handle;
use super::scenario::{self, MOST_ASSERTS, Scenario};
use crate::browsing::Cut;

/// Most steps, assertions and pieces of evidence of an attempt.
const MOST_STEPS: usize = 100;
const MOST_REPORTED: usize = 2 * MOST_ASSERTS;
pub const MOST_EVIDENCE: usize = 20;
const MOST_BUILDS: usize = 4;
/// Most reports of a failure that were not taken and are told one by one.
const MOST_LOST: usize = 4;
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
/// What stands around a text in a result: the name of its field and more.
const AROUND: usize = 20;
/// Most characters of why an attempt ended, and most bytes of it once its run
/// keeps no more text.
const WHY: usize = 1000;
const SHORT: usize = 80;
/// What a failure is said to be of when that was left empty.
const NOTHING: &str = "(nothing)";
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
    /// The reports of a failure that were not taken, and why: nothing else has what
    /// they found. The last one says when there were more.
    pub lost: Vec<String>,
    /// The assertions of which a report was not taken that did not say whether it
    /// holds, until one is: by name, or by what was expected where that is no
    /// name. `None` for one that has neither, which nothing settles.
    unsure: Vec<Option<String>>,
}

/// How much text a run keeps.
#[derive(Debug, Default)]
pub struct Kept(usize);

impl Kept {
    /// `texts` are kept too. `notes`: they are of less weight than what a task
    /// found.
    pub fn takes(&mut self, texts: &[&str], notes: bool) -> Result<(), String> {
        // As JSON has them, a line break takes two.
        let size: usize = texts.iter().map(|text| AROUND + serde_json::to_string(text).map_or(text.len(), |json| json.len())).sum();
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
    let text: String = text.trim().chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    // Handles first: a secret can be a word of one, and it would be none then.
    let mut text = handle::hide(&text, HIDDEN);
    let mut secrets: Vec<String> = scenario.secrets().map(|s| handle::hide(s.trim(), HIDDEN)).filter(|s| s.chars().count() >= TELLING).collect();
    // One can begin with another, and what is left of it would stay.
    secrets.sort_by_key(|s| Reverse(s.len()));
    for secret in &secrets {
        text = text.replace(secret.as_str(), HIDDEN);
    }
    text
}

/// Why an attempt ended, no longer than that takes.
pub fn reason(why: &str, scenario: &Scenario) -> String {
    let why = clean(why, scenario);
    let end = why.char_indices().nth(WHY).map(|(at, _)| at);
    end.map_or_else(|| why.clone(), |end| format!("{}…", &why[..end]))
}

/// The beginning of `text`, where there is room for no more.
pub fn short(text: &str) -> String {
    if text.len() <= SHORT { text.into() } else { format!("{}…", &text[..text.floor_char_boundary(SHORT)]) }
}

/// A text of an assertion, cut where it is too long. One of a failure is never
/// refused for what it is.
fn told(what: &str, text: String, fails: bool) -> Result<String, String> {
    if text.is_empty() {
        return if fails { Ok(NOTHING.into()) } else { Err(format!("{what} is empty")) };
    }
    let end = text.char_indices().nth(FOUND).map(|(at, _)| at);
    Ok(end.map_or_else(|| text.clone(), |end| format!("{}… (cut, it was longer)", &text[..end])))
}

/// `text` as it is kept, if it is not too long.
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
    /// back. One that was reported otherwise before stays too. That one was not
    /// taken is remembered when it may have been a failure (see `outcome`).
    pub fn assertion(&mut self, id: &str, (expected, actual): (&str, &str), verdict: Option<bool>, viewport: Option<Size>, scenario: &Scenario, kept: &mut Kept) -> Result<Took, String> {
        // As they were sent: cut, or without their secrets, two can look the same.
        let same = expected.trim() == actual.trim() && !clean(actual, scenario).is_empty();
        let verdict = verdict.or(same.then_some(true));
        let took = self.keeps(id, (clean(expected, scenario), clean(actual, scenario)), verdict, viewport, scenario, kept);
        match &took {
            Ok(_) => self.unsure.retain(|known| known.as_deref().is_none_or(|known| known != id && known != expected.trim())),
            Err(why) => self.not_taken((Some(id), verdict), why, scenario, kept),
        }
        took
    }

    fn keeps(&mut self, id: &str, (expected, actual): (String, String), verdict: Option<bool>, viewport: Option<Size>, scenario: &Scenario, kept: &mut Kept) -> Result<Took, String> {
        let fails = verdict == Some(false);
        let (expected, actual) = (told("what was expected", expected, fails)?, told("what was found", actual, fails)?);
        let passed = verdict.ok_or("the two texts differ, and nothing was noted: say it again with --pass if it holds all the same, or with --fail")?;
        if self.assertions.iter().any(|a| a.id == id && a.passed == passed && a.expected == expected && a.actual == actual) {
            return Ok(Took::Again);
        }
        if self.assertions.len() >= MOST_REPORTED {
            return Err(format!("{MOST_REPORTED} assertions are kept, and no more go"));
        }
        let says = scenario.asserts.iter().find(|(known, _)| known == id).map(|(_, says)| says.as_str());
        // A result has them up to twice: in the list of assertions, and as what
        // tells most. Why it failed is counted once it ends.
        kept.takes(&[id, &expected, &actual, id, &expected, &actual, says.unwrap_or_default()], false)?;
        let declared = says.is_some();
        self.viewport = viewport.or(self.viewport);
        self.assertions.push(Assertion { id: id.into(), expected, actual, passed, declared, viewport });
        Ok(Took::New)
    }

    /// A report was not taken, for `why`. `of`: the name of the assertion, or what
    /// was expected where that is no name. `verdict`: whether it was to hold. One
    /// that was needs nothing: it is missing, or was not asked for.
    pub fn not_taken(&mut self, (of, verdict): (Option<&str>, Option<bool>), why: &str, scenario: &Scenario, kept: &mut Kept) {
        match verdict {
            Some(true) => {}
            Some(false) => {
                let of = of.map_or("an assertion".into(), |of| short(&clean(of, scenario)));
                let text = reason(&format!("{of}: a report that it failed was not taken: {why}"), scenario);
                let less = short(&text);
                if self.lost.contains(&text) || self.lost.contains(&less) || self.lost.len() > MOST_LOST {
                    return;
                }
                // As with why it ended: in any case, and shorter when the run has no
                // room left.
                self.lost.push(match self.lost.len() {
                    MOST_LOST => "and more".into(),
                    _ if kept.takes(&[&text], false).is_ok() => text,
                    _ => less,
                });
            }
            None => {
                let of = of.filter(|of| of.len() <= FOUND && self.unsure.len() < MOST_ASSERTS).map(String::from);
                if !self.unsure.contains(&of) {
                    self.unsure.push(of);
                }
            }
        }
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
    /// the first. None when what failed is not there: one that holds is not why.
    pub fn telling(&self) -> Option<&Assertion> {
        self.assertions.iter().find(|a| !a.passed).or(self.assertions.first().filter(|_| self.lost.is_empty()))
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
        if let Some(lost) = self.lost.first() {
            return (Outcome::Failed, Some(lost.clone()));
        }
        if blocked.is_some() {
            return (Outcome::Blocked, blocked);
        }
        if let Some(unsure) = self.unsure.first() {
            let of = unsure.as_deref().unwrap_or("an assertion");
            return (Outcome::Incomplete, Some(format!("{of}: a report was not taken that did not say whether it holds")));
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
