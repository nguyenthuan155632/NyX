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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Start { base: Option<String>, title: Option<String>, agent: Option<String>, json: bool },
    Add { review: ReviewId, from: Input },
    List { review: ReviewId, json: bool },
    Finish { review: ReviewId },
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

fn start(args: &[&OsString]) -> Result<Command, String> {
    let (mut base, mut title, mut agent, mut json) = (None, None, None, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let word = arg.to_str().ok_or_else(|| format!("{}: not UTF-8 text", arg.to_string_lossy()))?;
        if word == "--json" {
            json = true;
            continue;
        }
        let (name, value) = match word.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (word, None),
        };
        let to = match name {
            "--base" => &mut base,
            "--title" => &mut title,
            "--agent" => &mut agent,
            _ => return Err(format!("unknown option {word}\nusage: nyx review start [--base REF] [--title TEXT] [--agent NAME] [--json]")),
        };
        let value = match value {
            Some(value) => value,
            None => args.next().and_then(|v| v.to_str()).map(String::from).ok_or_else(|| format!("{name} needs a value"))?,
        };
        if value.trim().is_empty() {
            return Err(format!("{name} needs a value"));
        }
        *to = Some(value);
    }
    Ok(Command::Start { base, title, agent, json })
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
        let start = |base: Option<&str>, title: Option<&str>, agent: Option<&str>, json| Command::Start { base: base.map(Into::into), title: title.map(Into::into), agent: agent.map(Into::into), json };
        for (words, want) in [
            ("", Command::Help),
            ("help", Command::Help),
            ("add --help", Command::Help),
            ("start", start(None, None, None, false)),
            ("start --base main --title=Checkout --agent perf --json", start(Some("main"), Some("Checkout"), Some("perf"), true)),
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
