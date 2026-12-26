//! What an attempt at a task reported, and what that makes of it. Nothing that
//! is not there is ever taken for good.

use std::path::PathBuf;

use super::handle;
use super::scenario::{self, MOST_ASSERTS, Scenario};
use crate::blot;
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
    /// holds, until one is.
    unsure: Vec<Of>,
}

/// Which assertion a report is of, as far as that could be read.
#[derive(Clone, Debug, PartialEq)]
pub enum Of {
    Named(String),
    /// What it gave for a name is none: what was expected, and what was found where
    /// it said so.
    Told(String, Option<String>),
    /// Nothing settles it.
    Unknown,
}

impl Of {
    /// How a result calls it.
    fn words(&self, scenario: &Scenario) -> String {
        let words = match self {
            Of::Named(words) | Of::Told(words, _) => short(&clean(words, scenario)),
            Of::Unknown => String::new(),
        };
        if words.is_empty() || tells(&words, scenario) { "an assertion".into() } else { words }
    }

    /// Whether it is the one that was taken as `id` with these texts. What one
    /// assertion is called may be what is expected of another.
    fn is(&self, id: &str, (expected, actual): (&str, &str)) -> bool {
        match self {
            Of::Named(name) => name == id,
            Of::Told(wanted, found) => wanted == expected.trim() && found.as_ref().is_none_or(|found| found == actual.trim()),
            Of::Unknown => false,
        }
    }

    /// The same, unless it takes more room than a text of an assertion.
    fn bounded(self) -> Of {
        match &self {
            Of::Told(wanted, found) if wanted.len() + found.as_ref().map_or(0, String::len) > 2 * FOUND => Of::Unknown,
            _ => self,
        }
    }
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

/// `text` without what is no text.
fn plain(text: &str) -> String {
    text.trim().chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

/// `text` without what is not to be in a result: the secrets of `scenario`, also as
/// an address, JSON or a page has them, the secret of a handle, and what is no text.
pub fn clean(text: &str, scenario: &Scenario) -> String {
    // Handles first: a secret can be a word of one, and it would be none then.
    let text = handle::hide(&plain(text), HIDDEN);
    blot::out(&text, telling(scenario).map(|s| handle::hide(s, HIDDEN)), false, HIDDEN)
}

/// The secrets of `scenario` that are no part of any word.
fn telling(scenario: &Scenario) -> impl Iterator<Item = &str> {
    scenario.secrets().map(str::trim).filter(|s| s.chars().count() >= TELLING)
}

/// `name` without the secrets of `scenario`, in small or capital letters. A secret of
/// letters alone is a word like any other in a name: `admin-login` gives nothing away.
fn without_secrets(name: &str, scenario: &Scenario) -> String {
    let secrets = telling(scenario).filter(|s| !s.chars().all(char::is_alphabetic));
    blot::out(name, secrets.map(String::from), true, HIDDEN)
}

/// Whether `name` has a secret of `scenario` in it, or one of a handle. Names are told
/// as they are, as they say what is what.
pub fn tells(name: &str, scenario: &Scenario) -> bool {
    handle::is_in(&name.to_lowercase()) || without_secrets(name, scenario) != name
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
            Ok(_) => self.unsure.retain(|of| !of.is(id, (expected, actual))),
            Err(why) => self.not_taken((Of::Named(id.into()), verdict), why, scenario, kept),
        }
        took
    }

    fn keeps(&mut self, id: &str, (expected, actual): (String, String), verdict: Option<bool>, viewport: Option<Size>, scenario: &Scenario, kept: &mut Kept) -> Result<Took, String> {
        if tells(id, scenario) {
            return Err("the ID has a secret of the task in it, and is told as it is: take another".into());
        }
        let fails = verdict == Some(false);
        let (expected, actual) = (told("what was expected", expected, fails)?, told("what was found", actual, fails)?);
        let passed = verdict.ok_or("the two texts differ, and nothing was noted: say it again with --pass if it holds all the same, or with --fail")?;
        if self.assertions.iter().any(|a| a.id == id && a.passed == passed && a.expected == expected && a.actual == actual) {
            return Ok(Took::Again);
        }
        if self.assertions.len() >= MOST_REPORTED {
            return Err(format!("{MOST_REPORTED} assertions are kept, and no more go"));
        }
        let says = means(id, scenario);
        // A result has them up to twice: in the list of assertions, and as what
        // tells most. Why it failed is counted once it ends.
        kept.takes(&[id, &expected, &actual, id, &expected, &actual, says.as_deref().unwrap_or_default()], false)?;
        let declared = says.is_some();
        self.viewport = viewport.or(self.viewport);
        self.assertions.push(Assertion { id: id.into(), expected, actual, passed, declared, viewport });
        Ok(Took::New)
    }

    /// A report was not taken, for `why`. `verdict`: whether it was to hold. One
    /// that was needs nothing: it is missing, or was not asked for.
    pub fn not_taken(&mut self, (of, verdict): (Of, Option<bool>), why: &str, scenario: &Scenario, kept: &mut Kept) {
        match verdict {
            Some(true) => {}
            Some(false) => {
                let of = of.words(scenario);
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
            // No report is taken by that ID, so none would settle it.
            None if matches!(&of, Of::Named(id) if tells(id, scenario)) => {}
            None => {
                let of = if self.unsure.len() < MOST_ASSERTS { of.bounded() } else { Of::Unknown };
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
    /// kept too: then what was found is of neither. It is a name, and told as the one
    /// that was to be tested, which is compared with it. That one has no secret in it.
    pub fn build(&mut self, build: &str, scenario: &Scenario, kept: &mut Kept) -> Result<Took, String> {
        let build = if tells(build, scenario) { clean(&without_secrets(build, scenario), scenario) } else { plain(build) };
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
            let of = unsure.words(scenario);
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

/// The data of `scenario` as a result shows it. A value can have another one in it,
/// such as an address with a token.
pub fn shown(scenario: &Scenario) -> impl Iterator<Item = (&str, String)> {
    scenario.data.iter().map(|(key, value)| (key.as_str(), if scenario::secret(key) { HIDDEN.into() } else { clean(value, scenario) }))
}

/// What the assertion `id` of `scenario` means, as a result has it.
pub fn means(id: &str, scenario: &Scenario) -> Option<String> {
    scenario.asserts.iter().find(|(known, _)| known == id).map(|(_, says)| clean(says, scenario))
}
