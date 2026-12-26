//! What a run and each of its tasks are to do, as the agent that plans them
//! says it. A task's name is its scenario's: it stays the same from attempt to
//! attempt, and from run to run.

use std::time::Duration;

use super::handle::{MAX_NAME, session_name, valid_name};

/// How many tasks of a run go on at once unless it says so, and at most: each
/// has a page, which is a process of its own or two. What each number gives and costs
/// is in docs/browser-swarm-benchmark.md.
pub const JOBS: usize = 4;
pub const MOST_JOBS: usize = 8;
/// How many tasks of a run may wait unless it says so, and at most.
pub const QUEUE: usize = 32;
pub const MOST_QUEUE: usize = 128;
/// How long a run may take unless it says so, and at most.
pub const RUN_TIME: Duration = Duration::from_secs(3600);
/// The same of a task, from when it has its slot.
pub const TASK_TIME: Duration = Duration::from_secs(600);
pub const MOST_TIME: Duration = Duration::from_secs(24 * 3600);
/// Most things one task waits for, is given, or is to report.
pub const MOST_AFTER: usize = 16;
pub const MOST_DATA: usize = 32;
pub const MOST_ASSERTS: usize = 32;
/// Most characters of a goal, of a value, and of a name for results.
const GOAL: usize = 4000;
const VALUE: usize = 1000;
const LABEL: usize = 80;
/// Narrowest and widest a page is made, in px of the page.
const SIDES: std::ops::RangeInclusive<u32> = 200..=4000;

/// A run: how much of it goes on at once, and what its results are called.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub jobs: usize,
    pub queue: usize,
    /// For all of it, from its start.
    pub time: Duration,
    /// The version of the tests, the seed of their data and what is tested, for
    /// who runs them again.
    pub suite: Option<String>,
    pub seed: Option<u64>,
    pub build: Option<String>,
}

impl Default for Plan {
    fn default() -> Plan {
        Plan { jobs: JOBS, queue: QUEUE, time: RUN_TIME, suite: None, seed: None, build: None }
    }
}

/// A task, as the one who does it is told.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scenario {
    /// The tasks that have to pass first.
    pub after: Vec<String>,
    pub goal: Option<String>,
    /// The account, the cart or the records it has for itself.
    pub data: Vec<(String, String)>,
    /// What it has to report, by name, and what each means.
    pub asserts: Vec<(String, String)>,
    /// How long it may take once it has a slot.
    pub time: Option<Duration>,
    /// What is tested, when that is not what the run began with: a task is
    /// tried again on what was built since.
    pub build: Option<String>,
}

impl Scenario {
    /// Its values that are secrets, going by their names.
    pub fn secrets(&self) -> impl Iterator<Item = &str> {
        self.data.iter().filter(|(key, _)| secret(key)).map(|(_, value)| value.as_str())
    }
}

/// Whether the value called `key` is one that no result may show.
pub fn secret(key: &str) -> bool {
    let key: String = key.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    // Short ones are one only as the whole name: `shipping` has a pin in it.
    ["pin", "otp", "pwd", "pass"].contains(&key.as_str())
        || ["password", "passwd", "passcode", "passphrase", "accesscode", "token", "secret", "credential", "apikey", "accesskey", "privatekey", "cookie"].iter().any(|word| key.contains(word))
}

// Reading what is given ------------------------------------------------------

fn one_line(what: &str, text: String, most: usize) -> Result<String, String> {
    if text.trim().is_empty() {
        Err(format!("{what} is empty"))
    } else if text.chars().count() > most {
        Err(format!("{what} takes up to {most} characters"))
    } else if text.contains(|c: char| c.is_control()) {
        Err(format!("{what} takes one line of text"))
    } else {
        Ok(text)
    }
}

/// `--suite` and `--build`.
pub fn label(option: &str, text: String) -> Result<String, String> {
    one_line(option, text, LABEL)
}

/// `--goal`, which may have several lines.
pub fn goal(text: String) -> Result<String, String> {
    if text.trim().is_empty() || text.chars().count() > GOAL {
        return Err(format!("--goal takes a text of up to {GOAL} characters"));
    }
    Ok(text)
}

pub fn after(names: Vec<String>) -> Result<Vec<String>, String> {
    if names.len() > MOST_AFTER {
        return Err(format!("a task waits for up to {MOST_AFTER} others"));
    }
    let mut all: Vec<String> = Vec::new();
    for name in names {
        if !valid_name(&name) {
            return Err(format!("--after takes the name of a task: up to {MAX_NAME} of a-z, 0-9, _ and -"));
        }
        if !all.contains(&name) {
            all.push(name);
        }
    }
    Ok(all)
}

/// `KEY=VALUE`. A value that is wrong is not repeated: it may be a secret.
pub fn data(given: Vec<String>) -> Result<Vec<(String, String)>, String> {
    if given.len() > MOST_DATA {
        return Err(format!("a task is given up to {MOST_DATA} values"));
    }
    let mut all: Vec<(String, String)> = Vec::new();
    for pair in given {
        let (key, value) = pair.split_once('=').ok_or("--data takes KEY=VALUE")?;
        let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.');
        if key.is_empty() || key.len() > MAX_NAME || !key.bytes().all(plain) {
            return Err(format!("--data takes KEY=VALUE, the key up to {MAX_NAME} letters, digits, _, - and ."));
        }
        if all.iter().any(|(k, _)| k == key) {
            return Err(format!("--data has {key} twice"));
        }
        all.push((key.into(), one_line(&format!("the value of {key}"), value.into(), VALUE)?));
    }
    Ok(all)
}

/// `ID=TEXT`, or the ID alone.
pub fn asserts(given: Vec<String>) -> Result<Vec<(String, String)>, String> {
    if given.len() > MOST_ASSERTS {
        return Err(format!("a task has up to {MOST_ASSERTS} assertions"));
    }
    let mut all: Vec<(String, String)> = Vec::new();
    for pair in given {
        let (id, text) = pair.split_once('=').unwrap_or((&pair, ""));
        if !valid_name(id) {
            return Err(format!("--assert takes ID=TEXT, the ID up to {MAX_NAME} of a-z, 0-9, _ and -"));
        }
        if all.iter().any(|(known, _)| known == id) {
            return Err(format!("--assert has {id} twice"));
        }
        let text = if text.is_empty() { String::new() } else { one_line(&format!("the text of {id}"), text.into(), VALUE)? };
        all.push((id.into(), text));
    }
    Ok(all)
}

/// `--deadline`, in seconds.
pub fn time(text: &str) -> Result<Duration, String> {
    let seconds = Some(text).filter(|n| n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok()).map(Duration::from_secs);
    seconds.filter(|t| (Duration::from_secs(1)..=MOST_TIME).contains(t)).ok_or_else(|| format!("--deadline takes a number of seconds from 1 to {}", MOST_TIME.as_secs()))
}

/// `390x844`: how large the page is, in its own px.
pub fn viewport(text: &str) -> Result<(u32, u32), String> {
    let side = |n: &str| Some(n).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok()).filter(|n| SIDES.contains(n));
    let sides = text.split_once('x').and_then(|(w, h)| Some((side(w)?, side(h)?)));
    sides.ok_or_else(|| format!("--viewport takes WIDTHxHEIGHT, such as 390x844, each from {} to {}", SIDES.start(), SIDES.end()))
}

// Prerequisites --------------------------------------------------------------

/// The tasks in a circle that `name` closes when it is to come after `after`:
/// `a after b after a`. `others` has what each other task waits for. One that is
/// not made yet waits for nothing so far.
pub fn circle<'a>(name: &'a str, after: &'a [String], others: impl Fn(&str) -> &'a [String]) -> Option<String> {
    // Each way from `name` on, the one looked at last.
    let mut ways: Vec<Vec<&str>> = vec![vec![name]];
    let mut seen: Vec<&str> = Vec::new();
    while let Some(way) = ways.pop() {
        let at = way[way.len() - 1];
        let next = if at == name { after } else { others(at) };
        for next in next {
            if next == name {
                return Some(way.iter().chain([&name]).map(|n| session_name(n)).collect::<Vec<_>>().join(" after "));
            }
            if !seen.contains(&next.as_str()) {
                seen.push(next);
                ways.push(way.iter().copied().chain([next.as_str()]).collect());
            }
        }
    }
    None
}
