//! The words after `nyx web` that are about runs and sessions, and not about
//! a page.

use super::handle::{MAX_NAME, valid_name};
use super::{JOBS, MOST_OPEN, Storage};
use crate::browsing::Engine;

/// What such words ask for. Handles are as they were given: whether they name
/// something is for `Swarm` to say.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Engines,
    Start { name: String, jobs: usize },
    Create { run: String, name: String, engine: Option<Engine>, storage: Storage },
    CloseSession { session: String },
    Status { run: String },
    CancelTask { run: String, task: String },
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
        "swarm" => &["engines", "start", "status", "cancel", "close"],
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
    let mut words = Words { of: &of, rest: rest.to_vec() };
    let json = words.flag("--json")?;
    let command = match of.as_str() {
        "swarm engines" => Command::Engines,
        "swarm start" => {
            let name = words.name("--name")?;
            let jobs = match words.option("--jobs")? {
                None => JOBS,
                Some(n) => {
                    let n = Some(n).filter(|n| n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok());
                    n.filter(|n| (1..=MOST_OPEN).contains(n)).ok_or_else(|| format!("--jobs takes a number from 1 to {MOST_OPEN}"))?
                }
            };
            Command::Start { name, jobs }
        }
        "session create" => {
            let run = words.needs("--swarm", "the handle of a run, from nyx web swarm start")?;
            let name = words.name("--name")?;
            let engine = match words.option("--engine")?.as_deref() {
                None => None,
                Some("webkit") => Some(Engine::WebKit),
                Some("chrome") => Some(Engine::Chrome),
                Some(_) => return Err("--engine takes webkit or chrome".into()),
            };
            // Isolated is what a session is anyway: the option only says so.
            let storage = match (words.flag("--isolated")?, words.flag("--shared-auth")?) {
                (true, true) => return Err("--isolated and --shared-auth do not go together: a session has its logins alone or shares them".into()),
                (_, false) => Storage::Isolated,
                (false, true) => Storage::SharedAuth,
            };
            Command::Create { run, name, engine, storage }
        }
        "session close" => Command::CloseSession { session: words.handle("a session")? },
        "swarm status" => Command::Status { run: words.handle("a run")? },
        "swarm cancel" => {
            let task = words.name("--task")?;
            Command::CancelTask { run: words.handle("a run")?, task }
        }
        _ => Command::CloseRun { run: words.handle("a run")? },
    };
    words.end()?;
    Ok(Order { command, json })
}

/// The words that are left of those after `of`.
struct Words<'a> {
    of: &'a str,
    rest: Vec<String>,
}

impl Words<'_> {
    /// Takes `flag` out, and says whether it was there.
    fn flag(&mut self, flag: &str) -> Result<bool, String> {
        let before = self.rest.len();
        self.rest.retain(|w| w != flag);
        if before - self.rest.len() > 1 { Err(self.twice(flag)) } else { Ok(before != self.rest.len()) }
    }

    /// Takes `option` and what it is given out, as `--name x` or `--name=x`.
    fn option(&mut self, option: &str) -> Result<Option<String>, String> {
        let joined = format!("{option}=");
        let is = |w: &String| w == option || w.starts_with(&joined);
        let Some(at) = self.rest.iter().position(is) else {
            return Ok(None);
        };
        let word = self.rest.remove(at);
        let value = match word.strip_prefix(&joined) {
            Some(value) => value.to_string(),
            None if at < self.rest.len() && !self.rest[at].starts_with("--") => self.rest.remove(at),
            None => return Err(format!("{option} needs a word after it")),
        };
        if self.rest.iter().any(is) { Err(self.twice(option)) } else { Ok(Some(value)) }
    }

    fn needs(&mut self, option: &str, what: &str) -> Result<String, String> {
        self.option(option)?.filter(|v| !v.is_empty()).ok_or_else(|| format!("{} needs {option} and {what}", self.of))
    }

    fn name(&mut self, option: &str) -> Result<String, String> {
        let name = self.needs(option, "a name")?;
        let says = || format!("{option} takes up to {MAX_NAME} of a-z, 0-9, _ and -, the first a letter or a number");
        if valid_name(&name) { Ok(name) } else { Err(says()) }
    }

    /// Takes the one word that is no option. It is never repeated in an error:
    /// it is a secret.
    fn handle(&mut self, of: &str) -> Result<String, String> {
        let at = self.rest.iter().position(|w| !w.starts_with("--")).ok_or_else(|| format!("{} needs the handle of {of}", self.of))?;
        Ok(self.rest.remove(at))
    }

    /// Nothing is left.
    fn end(self) -> Result<(), String> {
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
        assert_eq!(is("swarm start --name checkout-suite"), Command::Start { name: "checkout-suite".into(), jobs: JOBS });
        assert_eq!(is("swarm start --jobs=4 --name a"), Command::Start { name: "a".into(), jobs: 4 });
        let create = |engine, storage| Command::Create { run: "run_1-x".into(), name: "login".into(), engine, storage };
        assert_eq!(is("session create --swarm run_1-x --name login"), create(None, Storage::Isolated));
        assert_eq!(is("session create --isolated --name=login --engine chrome --swarm=run_1-x"), create(Some(Engine::Chrome), Storage::Isolated));
        assert_eq!(is("session create --swarm run_1-x --name login --engine webkit"), create(Some(Engine::WebKit), Storage::Isolated));
        assert_eq!(is("session create --swarm run_1-x --shared-auth --name login"), create(None, Storage::SharedAuth));
        assert_eq!(is("swarm engines"), Command::Engines);
        assert_eq!(is("session close s_a-x"), Command::CloseSession { session: "s_a-x".into() });
        assert_eq!(is("swarm status run_1-x"), Command::Status { run: "run_1-x".into() });
        assert_eq!(is("swarm cancel run_1-x --task login"), Command::CancelTask { run: "run_1-x".into(), task: "login".into() });
        assert_eq!(is("swarm cancel --task login run_1-x"), Command::CancelTask { run: "run_1-x".into(), task: "login".into() });
        assert_eq!(is("swarm close run_1-x"), Command::CloseRun { run: "run_1-x".into() });
        for (line, json) in [("swarm status --json run_1-x", true), ("swarm status run_1-x", false), ("swarm start --name a --json", true)] {
            assert_eq!(read(line).unwrap().unwrap().json, json, "{line}");
        }
    }

    #[test]
    fn what_is_wrong_is_said_and_a_handle_is_not() {
        for (line, why) in [
            ("swarm", "swarm takes one of engines, start, status, cancel, close"),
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
