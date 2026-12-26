//! The words after `nyx web` that are about runs and sessions, and not about
//! a page.

use super::handle::{MAX_NAME, valid_name};
use super::scenario::{self, MOST_JOBS, MOST_QUEUE};
use super::{Plan, Scenario, Size, Storage};
use crate::browsing::Engine;

/// What a session is in that names no engine. The engine that the configuration has
/// for the single page of an agent does not count: several at once take much more
/// memory in Chrome, and nobody is asked about anything there. So it is only for who
/// asked for it.
pub(super) const USUAL: Engine = Engine::WebKit;

/// What such words ask for. Handles are as they were given: whether they name
/// something is for `Swarm` to say.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Engines,
    Start { name: String, plan: Plan },
    Create { run: String, name: String, engine: Engine, storage: Storage, viewport: Option<Size>, scenario: Scenario },
    CloseSession { session: String },
    Status { run: String },
    CancelTask { run: String, task: String },
    /// `build`: what is tested by now, when it was built anew.
    Retry { run: String, task: String, build: Option<String> },
    Results { run: String },
    /// No task of it begins until it is resumed.
    Pause { run: String, pause: bool },
    CloseRun { run: String },
}

/// A command, and how its reply is to be written.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub command: Command,
    pub json: bool,
}

/// What `args` ask for; `None` when they are for a page. An error says what is
/// wrong with them.
pub fn parse(args: &[String]) -> Option<Result<Order, String>> {
    let (group, rest) = args.split_first()?;
    let verbs: &[&str] = match group.as_str() {
        "swarm" => &["engines", "start", "status", "results", "retry", "pause", "resume", "cancel", "close"],
        "session" => &["create", "close"],
        _ => return None,
    };
    let Some((verb, rest)) = rest.split_first().filter(|(verb, _)| verbs.contains(&verb.as_str())) else {
        return Some(Err(format!("{group} takes one of {}", verbs.join(", "))));
    };
    Some(order(group, verb, rest))
}

/// Whether the reply to `args` is to be JSON, also when they are wrong.
pub fn wants_json(args: &[String]) -> bool {
    args.iter().any(|w| w == "--json")
}

fn order(group: &str, verb: &str, rest: &[String]) -> Result<Order, String> {
    let of = format!("{group} {verb}");
    let mut words = Words::new(&of, rest);
    let json = words.flag("--json")?;
    let command = match of.as_str() {
        "swarm engines" => Command::Engines,
        "swarm start" => {
            let name = words.name("--name")?;
            let mut plan = Plan::default();
            plan.jobs = words.number("--jobs", MOST_JOBS)?.unwrap_or(plan.jobs);
            plan.queue = words.number("--queue", MOST_QUEUE)?.unwrap_or(plan.queue);
            plan.time = words.option("--deadline")?.map_or(Ok(plan.time), |n| scenario::time(&n))?;
            plan.seed = match words.option("--seed")? {
                None => None,
                Some(n) => Some(n.parse().map_err(|_| "--seed takes a whole number from 0 on")?),
            };
            plan.suite = words.option("--suite")?.map(|text| scenario::label("--suite", text)).transpose()?;
            plan.build = words.option("--build")?.map(|text| scenario::label("--build", text)).transpose()?;
            Command::Start { name, plan }
        }
        "session create" => {
            let run = words.needs("--swarm", "the handle of a run, from nyx web swarm start")?;
            let name = words.name("--name")?;
            let engine = match words.option("--engine")?.as_deref() {
                None => USUAL,
                Some("webkit") => Engine::WebKit,
                Some("chrome") => Engine::Chrome,
                Some(_) => return Err("--engine takes webkit or chrome".into()),
            };
            // Isolated is what a session is anyway: the option only says so.
            let storage = match (words.flag("--isolated")?, words.flag("--shared-auth")?) {
                (true, true) => return Err("--isolated and --shared-auth do not go together: a session has its logins alone or shares them".into()),
                (_, false) => Storage::Isolated,
                (false, true) => Storage::SharedAuth,
            };
            let viewport = words.option("--viewport")?.map(|text| scenario::viewport(&text)).transpose()?;
            let scenario = Scenario {
                after: scenario::after(words.options("--after")?)?,
                goal: words.option("--goal")?.map(scenario::goal).transpose()?,
                data: scenario::data(words.options("--data")?)?,
                asserts: scenario::asserts(words.options("--assert")?)?,
                time: words.option("--deadline")?.map(|n| scenario::time(&n)).transpose()?,
                build: None,
            };
            Command::Create { run, name, engine, storage, viewport, scenario }
        }
        "session close" => Command::CloseSession { session: words.handle("a session")? },
        "swarm status" => Command::Status { run: words.handle("a run")? },
        "swarm results" => Command::Results { run: words.handle("a run")? },
        "swarm retry" => {
            let task = words.name("--task")?;
            let build = words.option("--build")?.map(|text| scenario::label("--build", text)).transpose()?;
            Command::Retry { run: words.handle("a run")?, task, build }
        }
        "swarm cancel" => {
            let task = words.name("--task")?;
            Command::CancelTask { run: words.handle("a run")?, task }
        }
        "swarm pause" => Command::Pause { run: words.handle("a run")?, pause: true },
        "swarm resume" => Command::Pause { run: words.handle("a run")?, pause: false },
        _ => Command::CloseRun { run: words.handle("a run")? },
    };
    words.end()?;
    Ok(Order { command, json })
}

/// The words that are left of those after `of`.
pub(super) struct Words<'a> {
    of: &'a str,
    rest: Vec<String>,
}

/// Whether `word` is one, and not a text that only begins like it.
fn is_option(word: &str) -> bool {
    word.starts_with("--") && !word.contains(char::is_whitespace)
}

impl<'a> Words<'a> {
    pub(super) fn new(of: &'a str, rest: &[String]) -> Words<'a> {
        Words { of, rest: rest.to_vec() }
    }

    /// Takes `flag` out, and says whether it was there.
    pub(super) fn flag(&mut self, flag: &str) -> Result<bool, String> {
        let before = self.rest.len();
        self.rest.retain(|w| w != flag);
        if before - self.rest.len() > 1 { Err(self.twice(flag)) } else { Ok(before != self.rest.len()) }
    }

    /// Takes `option` and what it is given out, as `--name x` or `--name=x`.
    pub(super) fn option(&mut self, option: &str) -> Result<Option<String>, String> {
        let mut values = self.options(option)?;
        if values.len() > 1 { Err(self.twice(option)) } else { Ok(values.pop()) }
    }

    /// The same for one that can be there several times.
    pub(super) fn options(&mut self, option: &str) -> Result<Vec<String>, String> {
        let joined = format!("{option}=");
        let mut values = Vec::new();
        while let Some(at) = self.rest.iter().position(|w| w == option || w.starts_with(&joined)) {
            let word = self.rest.remove(at);
            values.push(match word.strip_prefix(&joined) {
                Some(value) => value.to_string(),
                None if self.rest.get(at).is_some_and(|w| !is_option(w)) => self.rest.remove(at),
                None => return Err(format!("{option} needs a word after it")),
            });
        }
        Ok(values)
    }

    /// A number from 1 to `most`.
    fn number(&mut self, option: &str, most: usize) -> Result<Option<usize>, String> {
        let Some(n) = self.option(option)? else { return Ok(None) };
        let n = Some(n).filter(|n| n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok());
        n.filter(|n| (1..=most).contains(n)).map(Some).ok_or_else(|| format!("{option} takes a number from 1 to {most}"))
    }

    pub(super) fn needs(&mut self, option: &str, what: &str) -> Result<String, String> {
        self.option(option)?.filter(|v| !v.is_empty()).ok_or_else(|| format!("{} needs {option} and {what}", self.of))
    }

    fn name(&mut self, option: &str) -> Result<String, String> {
        let name = self.needs(option, "a name")?;
        let says = || format!("{option} takes up to {MAX_NAME} of a-z, 0-9, _ and -, the first a letter or a number");
        if valid_name(&name) { Ok(name) } else { Err(says()) }
    }

    /// Takes the one word that is no option, a text.
    pub(super) fn text(&mut self, what: &str) -> Result<String, String> {
        let at = self.rest.iter().position(|w| !is_option(w)).ok_or_else(|| format!("{} needs {what}", self.of))?;
        Ok(self.rest.remove(at))
    }

    /// Takes the one word that is no option. It is never repeated in an error:
    /// it is a secret.
    fn handle(&mut self, of: &str) -> Result<String, String> {
        let at = self.rest.iter().position(|w| !w.starts_with("--")).ok_or_else(|| format!("{} needs the handle of {of}", self.of))?;
        Ok(self.rest.remove(at))
    }

    /// Nothing is left.
    pub(super) fn end(self) -> Result<(), String> {
        match self.rest.first() {
            None => Ok(()),
            Some(word) if word.starts_with("--") => {
                let option = word.split('=').next().unwrap_or_default();
                Err(format!("{} has no option {option:?}", self.of))
            }
            // Perhaps a handle that was given twice.
            Some(_) => Err(format!("{} has a word too many", self.of)),
        }
    }

    fn twice(&self, option: &str) -> String {
        format!("{option} is there twice")
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn read(line: &str) -> Option<Result<Order, String>> {
        parse(&line.split(' ').map(String::from).collect::<Vec<_>>())
    }

    fn is(line: &str) -> Command {
        read(line).unwrap().unwrap().command
    }

    #[test]
    fn words_for_a_page_are_none_of_these() {
        for line in ["open swarm", "read", "type e4 session", "cancel", "swarms start", "result 7", "batch swarm"] {
            assert_eq!(read(line), None, "{line}");
        }
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn each_command_is_read_with_its_options_in_any_order() {
        assert_eq!(is("swarm start --name checkout-suite"), Command::Start { name: "checkout-suite".into(), plan: Plan::default() });
        assert_eq!(is("swarm start --jobs=4 --name a"), Command::Start { name: "a".into(), plan: Plan { jobs: 4, ..Plan::default() } });
        let plan = Plan { jobs: 3, queue: 9, time: Duration::from_secs(90), suite: Some("orders-v1".into()), seed: Some(47), build: Some("a1b2".into()) };
        assert_eq!(is("swarm start --suite orders-v1 --seed 47 --build a1b2 --deadline 90 --queue 9 --jobs 3 --name a"), Command::Start { name: "a".into(), plan });
        let create = |engine, storage| Command::Create { run: "run_1-x".into(), name: "login".into(), engine, storage, viewport: None, scenario: Scenario::default() };
        assert_eq!(is("session create --swarm run_1-x --name login"), create(Engine::WebKit, Storage::Isolated));
        assert_eq!(is("session create --isolated --name=login --engine chrome --swarm=run_1-x"), create(Engine::Chrome, Storage::Isolated));
        assert_eq!(is("session create --swarm run_1-x --name login --engine webkit"), create(Engine::WebKit, Storage::Isolated));
        assert_eq!(is("session create --swarm run_1-x --shared-auth --name login"), create(Engine::WebKit, Storage::SharedAuth));
        assert_eq!(is("swarm engines"), Command::Engines);
        assert_eq!(is("swarm results --json run_1-x"), Command::Results { run: "run_1-x".into() });
        assert_eq!(is("swarm retry run_1-x --task login"), Command::Retry { run: "run_1-x".into(), task: "login".into(), build: None });
        assert_eq!(is("swarm retry run_1-x --task login --build v2"), Command::Retry { run: "run_1-x".into(), task: "login".into(), build: Some("v2".into()) });
        assert_eq!(is("session close s_a-x"), Command::CloseSession { session: "s_a-x".into() });
        assert_eq!(is("swarm status run_1-x"), Command::Status { run: "run_1-x".into() });
        assert_eq!(is("swarm cancel run_1-x --task login"), Command::CancelTask { run: "run_1-x".into(), task: "login".into() });
        assert_eq!(is("swarm cancel --task login run_1-x"), Command::CancelTask { run: "run_1-x".into(), task: "login".into() });
        assert_eq!(is("swarm pause run_1-x"), Command::Pause { run: "run_1-x".into(), pause: true });
        assert_eq!(is("swarm resume --json run_1-x"), Command::Pause { run: "run_1-x".into(), pause: false });
        assert_eq!(is("swarm close run_1-x"), Command::CloseRun { run: "run_1-x".into() });
        for (line, json) in [("swarm status --json run_1-x", true), ("swarm status run_1-x", false), ("swarm start --name a --json", true)] {
            assert_eq!(read(line).unwrap().unwrap().json, json, "{line}");
        }
    }

    #[test]
    fn a_scenario_is_read_whole() {
        let words = [
            "session", "create", "--swarm", "run_1-x", "--name", "pay", "--after", "login", "--after=cart", "--after", "login", "--goal", "Pay twice\nand look", "--data", "user=ada",
            "--data=note=a=b", "--assert", "single-order=One order exists", "--assert", "total", "--deadline", "30", "--viewport", "390x844",
        ];
        let Command::Create { viewport, scenario, .. } = parse(&words.map(String::from)).unwrap().unwrap().command else { panic!() };
        assert_eq!(viewport, Some((390, 844)));
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        let expected = Scenario {
            after: vec!["login".into(), "cart".into()],
            goal: Some("Pay twice\nand look".into()),
            data: vec![pair("user", "ada"), pair("note", "a=b")],
            asserts: vec![pair("single-order", "One order exists"), pair("total", "")],
            time: Some(Duration::from_secs(30)),
            build: None,
        };
        assert_eq!(scenario, expected);
    }

    #[test]
    fn what_is_wrong_is_said_and_a_handle_is_not() {
        for (line, why) in [
            ("swarm", "swarm takes one of engines, start, status, results, retry, pause, resume, cancel, close"),
            ("swarm engines webkit", "swarm engines has a word too many"),
            ("swarm go", "swarm takes one of"),
            ("session status s_a-x", "session takes one of create, close"),
            ("swarm start", "swarm start needs --name"),
            ("swarm start --name", "--name needs a word"),
            ("swarm start --name --json", "--name needs a word"),
            ("swarm start --name=", "swarm start needs --name"),
            ("swarm start --name Login", "--name takes up to 32"),
            ("swarm start --name a --name b", "--name is there twice"),
            ("swarm start --name a --jobs 0", "--jobs takes a number from 1 to"),
            ("swarm start --name a --jobs +2", "--jobs takes a number"),
            ("swarm start --name a --jobs 1000", "--jobs takes a number"),
            ("swarm start --name a --jobs 9", "--jobs takes a number from 1 to 8"),
            ("swarm start --name a --queue 0", "--queue takes a number from 1 to 128"),
            ("swarm start --name a --seed -4", "--seed takes a whole number"),
            ("swarm start --name a --deadline 0", "--deadline takes a number of seconds"),
            ("swarm start --name a --suite=", "--suite is empty"),
            ("swarm retry run_1-secret", "swarm retry needs --task"),
            ("session create --swarm run_1-x --name a --after B", "--after takes the name of a task"),
            ("session create --swarm run_1-x --name a --data secret", "--data takes KEY=VALUE"),
            ("session create --swarm run_1-x --name a --data =secret", "--data takes KEY=VALUE"),
            ("session create --swarm run_1-x --name a --data k=1 --data k=secret", "--data has k twice"),
            ("session create --swarm run_1-x --name a --assert One=x", "--assert takes ID=TEXT"),
            ("session create --swarm run_1-x --name a --assert a=x --assert a=y", "--assert has a twice"),
            ("session create --swarm run_1-x --name a --deadline soon", "--deadline takes a number of seconds"),
            ("session create --swarm run_1-x --name a --viewport 390", "--viewport takes WIDTHxHEIGHT"),
            ("session create --swarm run_1-x --name a --viewport 10x844", "--viewport takes WIDTHxHEIGHT"),
            ("swarm start --name a --fast", "swarm start has no option \"--fast\""),
            ("session create --name a", "session create needs --swarm"),
            ("session create --swarm run_1-x --name a --engine servo", "--engine takes webkit or chrome"),
            ("session create --swarm run_1-x --name a --isolated --shared-auth", "--isolated and --shared-auth do not go together"),
            ("session create --swarm run_1-x --name a --shared-auth=yes", "session create has no option \"--shared-auth\""),
            ("session close", "session close needs the handle of a session"),
            ("swarm status", "swarm status needs the handle of a run"),
            ("swarm status run_1-secret run_2-secret", "swarm status has a word too many"),
            ("swarm cancel run_1-secret", "swarm cancel needs --task"),
            ("swarm close run_1-x --json --json", "--json is there twice"),
        ] {
            let said = read(line).unwrap().unwrap_err();
            assert!(said.starts_with(why) && !said.contains("secret"), "{line}: {said}");
        }
    }
}
