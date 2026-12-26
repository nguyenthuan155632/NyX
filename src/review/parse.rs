//! The words after `nyx review`.

use std::ffi::OsString;
use std::path::PathBuf;

use nyx_review::ReviewId;

/// Where a document is read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Stdin,
    File(PathBuf),
}

/// What `start` compares. Without any of its options: the working tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compare {
    Working,
    Staged,
    Base(String),
    Commit(String),
    Pull(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Start { what: Compare, title: Option<String>, agent: Option<String>, json: bool },
    Add { review: ReviewId, from: Input },
    List { review: ReviewId, json: bool },
    Finish { review: ReviewId },
    Dismiss { review: ReviewId },
    /// Without a file: to standard output.
    Export { review: ReviewId, to: Option<PathBuf> },
    Import { from: Input },
}

/// Parse `args`, the words after `review`.
pub fn parse(args: &[&OsString]) -> Result<Command, String> {
    let Some((verb, rest)) = args.split_first() else { return Ok(Command::Help) };
    if args.iter().any(|a| matches!(a.to_str(), Some("-h" | "--help"))) {
        return Ok(Command::Help);
    }
    match verb.to_str() {
        Some("help") => Ok(Command::Help),
        Some("start") => start(rest),
        Some("add") => match rest {
            [review, json, from] | [json, from, review] if json.to_str() == Some("--json") => Ok(Command::Add { review: id(review)?, from: input(from)? }),
            _ => Err("usage: nyx review add REVIEW --json -|FILE".into()),
        },
        Some("list") => match rest {
            [review] => Ok(Command::List { review: id(review)?, json: false }),
            [review, json] | [json, review] if json.to_str() == Some("--json") => Ok(Command::List { review: id(review)?, json: true }),
            _ => Err("usage: nyx review list REVIEW [--json]".into()),
        },
        Some("finish") => match rest {
            [review] => Ok(Command::Finish { review: id(review)? }),
            _ => Err("usage: nyx review finish REVIEW".into()),
        },
        Some("dismiss") => match rest {
            [review] => Ok(Command::Dismiss { review: id(review)? }),
            _ => Err("usage: nyx review dismiss REVIEW".into()),
        },
        Some("export") => match rest {
            [review] => Ok(Command::Export { review: id(review)?, to: None }),
            [review, to] => Ok(Command::Export { review: id(review)?, to: match input(to)? { Input::Stdin => None, Input::File(file) => Some(file) } }),
            _ => Err("usage: nyx review export REVIEW [FILE]".into()),
        },
        Some("import") => match rest {
            [from] => Ok(Command::Import { from: input(from)? }),
            _ => Err("usage: nyx review import FILE|-".into()),
        },
        _ => Err(format!("there is no command {:?} of nyx review; nyx review help lists them", verb.to_string_lossy())),
    }
}

const START: &str = "usage: nyx review start [--base REF | --staged | --commit REV | --pr NUMBER] [--title TEXT] [--agent NAME] [--json]";

fn start(args: &[&OsString]) -> Result<Command, String> {
    let (mut what, mut title, mut agent, mut json) = (None, None, None, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let word = arg.to_str().ok_or_else(|| format!("{}: not UTF-8 text", arg.to_string_lossy()))?;
        let (name, given) = match word.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (word, None),
        };
        let mut value = || {
            let value = given.clone().or_else(|| args.next().and_then(|v| v.to_str()).map(String::from));
            value.filter(|v| !v.trim().is_empty()).ok_or_else(|| format!("{name} needs a value"))
        };
        let compare = match word {
            "--json" => {
                json = true;
                continue;
            }
            "--staged" => Compare::Staged,
            _ => match name {
                "--base" => Compare::Base(value()?),
                "--commit" => Compare::Commit(value()?),
                "--pr" => Compare::Pull(number(&value()?)?),
                "--title" => {
                    title = Some(value()?);
                    continue;
                }
                "--agent" => {
                    agent = Some(value()?);
                    continue;
                }
                _ => return Err(format!("unknown option {word}\n{START}")),
            },
        };
        if what.replace(compare).is_some() {
            return Err(format!("a review compares one thing: only one of --base, --staged, --commit and --pr\n{START}"));
        }
    }
    Ok(Command::Start { what: what.unwrap_or(Compare::Working), title, agent, json })
}

/// The number of a pull request, also written `#418`.
fn number(word: &str) -> Result<u32, String> {
    let digits = word.strip_prefix('#').unwrap_or(word);
    let number = digits.bytes().all(|b| b.is_ascii_digit()).then(|| digits.parse().ok()).flatten();
    number.filter(|&n| n > 0).ok_or_else(|| format!("{word:?} is not the number of a pull request"))
}

fn id(word: &OsString) -> Result<ReviewId, String> {
    ReviewId::parse(&word.to_string_lossy())
}

fn input(word: &OsString) -> Result<Input, String> {
    match word.to_str() {
        Some("-") => Ok(Input::Stdin),
        Some("") => Err("no file is named".into()),
        Some(option) if option.starts_with('-') => Err(format!("unknown option {option}")),
        _ => Ok(Input::File(word.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(words: &str) -> Result<Command, String> {
        let words: Vec<OsString> = words.split(' ').filter(|w| !w.is_empty()).map(OsString::from).collect();
        parse(&words.iter().collect::<Vec<_>>())
    }

    #[test]
    fn every_command_is_read() {
        let review = ReviewId::parse("r_42").unwrap();
        let start = |what: Compare, title: Option<&str>, agent: Option<&str>, json| Command::Start { what, title: title.map(Into::into), agent: agent.map(Into::into), json };
        for (words, want) in [
            ("", Command::Help),
            ("help", Command::Help),
            ("add --help", Command::Help),
            ("start", start(Compare::Working, None, None, false)),
            ("start --base main --title=Checkout --agent perf --json", start(Compare::Base("main".into()), Some("Checkout"), Some("perf"), true)),
            ("start --staged", start(Compare::Staged, None, None, false)),
            ("start --commit=HEAD~2 --json", start(Compare::Commit("HEAD~2".into()), None, None, true)),
            ("start --pr 418", start(Compare::Pull(418), None, None, false)),
            ("start --pr=#418", start(Compare::Pull(418), None, None, false)),
            ("dismiss r_42", Command::Dismiss { review: review.clone() }),
            ("add r_42 --json -", Command::Add { review: review.clone(), from: Input::Stdin }),
            ("add --json f.json r_42", Command::Add { review: review.clone(), from: Input::File("f.json".into()) }),
            ("list r_42", Command::List { review: review.clone(), json: false }),
            ("list --json r_42", Command::List { review: review.clone(), json: true }),
            ("finish r_42", Command::Finish { review: review.clone() }),
            ("export r_42", Command::Export { review: review.clone(), to: None }),
            ("export r_42 -", Command::Export { review: review.clone(), to: None }),
            ("export r_42 out.json", Command::Export { review, to: Some("out.json".into()) }),
            ("import -", Command::Import { from: Input::Stdin }),
            ("import out.json", Command::Import { from: Input::File("out.json".into()) }),
        ] {
            assert_eq!(p(words), Ok(want), "{words}");
        }
    }

    #[test]
    fn anything_else_is_an_error() {
        for (words, want) in [
            ("publish", "there is no command \"publish\""),
            ("start --base", "--base needs a value"),
            ("start --title=", "--title needs a value"),
            ("start main", "unknown option main"),
            ("start --staged=yes", "unknown option --staged=yes"),
            ("start --staged --base main", "only one of --base, --staged"),
            ("start --base a --base b", "only one of --base, --staged"),
            ("start --pr", "--pr needs a value"),
            ("start --pr 0", "\"0\" is not the number of a pull request"),
            ("start --pr main", "is not the number of a pull request"),
            ("dismiss", "usage: nyx review dismiss"),
            ("add r_42", "usage: nyx review add"),
            ("add 42 --json -", "\"42\" is not a review; one looks like r_1"),
            ("add r_42 --json --force", "unknown option --force"),
            ("list", "usage: nyx review list"),
            ("finish r_", "is not a review"),
            ("import", "usage: nyx review import"),
        ] {
            let err = p(words).unwrap_err();
            assert!(err.contains(want), "{words}: {err}");
        }
    }
}
