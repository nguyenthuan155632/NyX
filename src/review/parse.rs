//! The words after `nyx review`.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use nyx_review::{Location, ReviewId, Standing, Status, Token};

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

/// A `token` is the one of `--as`; a finding is named as
/// `Review::reference` has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Start { what: Compare, title: Option<String>, agent: Option<String>, json: bool },
    Contributor { review: ReviewId, name: String, role: Option<String>, json: bool },
    Add { review: ReviewId, token: Option<Token>, from: Input },
    List { review: ReviewId, json: bool },
    Status { review: ReviewId, finding: String, token: Option<Token>, standing: Standing },
    Verify { review: ReviewId, finding: String, token: Option<Token>, passed: bool, note: Option<String> },
    /// Whether the attempts of the review show that it is gone on `build`.
    Prove { review: ReviewId, finding: String, token: Option<Token>, build: String },
    /// Where in the code it may come from, and why somebody thinks so.
    Locate { review: ReviewId, finding: String, token: Option<Token>, at: Location, cause: Option<String> },
    Changes { review: ReviewId, finding: String, token: Option<Token>, json: bool },
    Report { review: ReviewId, baseline: Option<Input>, json: bool },
    /// Without findings: all there is something to do about.
    Request { review: ReviewId, findings: Vec<String>, token: Option<Token> },
    Finish { review: ReviewId },
    Dismiss { review: ReviewId },
    /// Without a file: to standard output.
    Export { review: ReviewId, to: Option<PathBuf> },
    Import { from: Input },
    /// The results of a run of browser tests.
    ImportRun { from: Input, to: Option<ReviewId>, title: Option<String> },
}

const START: &str = "usage: nyx review start [--base REF | --staged | --commit REV | --pr NUMBER] [--title TEXT] [--agent NAME] [--json]";
const CONTRIBUTOR: &str = "usage: nyx review contributor REVIEW --name NAME [--role TEXT] [--json]";
const ADD: &str = "usage: nyx review add REVIEW [--as TOKEN] --json -|FILE";
const LIST: &str = "usage: nyx review list REVIEW [--json]";
const STATUS: &str = "usage: nyx review status REVIEW FINDING open|assigned|resolved [--to NAME] [--note TEXT] [--as TOKEN]";
const VERIFY: &str = "usage: nyx review verify REVIEW FINDING --result passed|failed [--note TEXT] [--as TOKEN]\n       nyx review verify REVIEW FINDING --build BUILD [--as TOKEN]";
const LOCATE: &str = "usage: nyx review locate REVIEW FINDING PATH:LINE[-LINE] [--cause TEXT] [--as TOKEN]";
const CHANGES: &str = "usage: nyx review changes REVIEW FINDING [--as TOKEN] [--json]";
const REPORT: &str = "usage: nyx review report REVIEW [--baseline FILE] [--json]";
const REQUEST: &str = "usage: nyx review request REVIEW [FINDING...] [--as TOKEN]";
const FINISH: &str = "usage: nyx review finish REVIEW";
const DISMISS: &str = "usage: nyx review dismiss REVIEW";
const EXPORT: &str = "usage: nyx review export REVIEW [FILE]";
const IMPORT: &str = "usage: nyx review import FILE|-\n       nyx review import --from swarm [--to REVIEW] [--title TEXT] FILE|-";

/// Parse `args`, the words after `review`.
pub fn parse(args: &[&OsString]) -> Result<Command, String> {
    let Some((verb, rest)) = args.split_first() else { return Ok(Command::Help) };
    if args.iter().any(|a| matches!(a.to_str(), Some("-h" | "--help"))) {
        return Ok(Command::Help);
    }
    match verb.to_str() {
        Some("help") => Ok(Command::Help),
        Some("start") => start(rest),
        Some("contributor") => {
            let mut w = Words::new(rest, &["--name", "--role"], &["--json"], CONTRIBUTOR)?;
            let (name, role, json) = (w.needed("--name")?, w.text("--role")?, w.flag("--json"));
            let [review] = w.plain()?;
            Ok(Command::Contributor { review: id(review)?, name, role, json })
        }
        Some("add") => {
            let mut w = Words::new(rest, &["--as", "--json"], &[], ADD)?;
            let (token, from) = (w.token()?, w.value("--json").ok_or(ADD)?);
            let [review] = w.plain()?;
            Ok(Command::Add { review: id(review)?, token, from: input(from)? })
        }
        Some("list") => {
            let w = Words::new(rest, &[], &["--json"], LIST)?;
            let json = w.flag("--json");
            let [review] = w.plain()?;
            Ok(Command::List { review: id(review)?, json })
        }
        Some("status") => {
            let mut w = Words::new(rest, &["--to", "--note", "--as"], &[], STATUS)?;
            let (to, note, token) = (w.text("--to")?, w.text("--note")?, w.token()?);
            let [review, finding, status] = w.plain()?;
            let standing = Standing { status: standing(status)?, to, by: None, note };
            Ok(Command::Status { review: id(review)?, finding: text(finding)?, token, standing })
        }
        Some("verify") => {
            let mut w = Words::new(rest, &["--result", "--note", "--as", "--build"], &[], VERIFY)?;
            if let Some(build) = w.text("--build")? {
                if w.has("--result") || w.has("--note") {
                    return Err(format!("with --build it is the attempts that say what came of it, so there is no --result and no --note\n{VERIFY}"));
                }
                let token = w.token()?;
                let [review, finding] = w.plain()?;
                return Ok(Command::Prove { review: id(review)?, finding: text(finding)?, token, build });
            }
            let (result, note, token) = (w.needed("--result")?, w.text("--note")?, w.token()?);
            let passed = match result.as_str() {
                "passed" => true,
                "failed" => false,
                other => return Err(format!("--result is passed or failed, not {other:?}")),
            };
            let [review, finding] = w.plain()?;
            Ok(Command::Verify { review: id(review)?, finding: text(finding)?, token, passed, note })
        }
        Some("locate") => {
            let mut w = Words::new(rest, &["--cause", "--as"], &[], LOCATE)?;
            let (cause, token) = (w.text("--cause")?, w.token()?);
            let [review, finding, at] = w.plain()?;
            Ok(Command::Locate { review: id(review)?, finding: text(finding)?, token, at: place(&text(at)?)?, cause })
        }
        Some("changes") => {
            let mut w = Words::new(rest, &["--as"], &["--json"], CHANGES)?;
            let (token, json) = (w.token()?, w.flag("--json"));
            let [review, finding] = w.plain()?;
            Ok(Command::Changes { review: id(review)?, finding: text(finding)?, token, json })
        }
        Some("report") => {
            let mut w = Words::new(rest, &["--baseline"], &["--json"], REPORT)?;
            let (baseline, json) = (w.value("--baseline").map(input).transpose()?, w.flag("--json"));
            let [review] = w.plain()?;
            Ok(Command::Report { review: id(review)?, baseline, json })
        }
        Some("request") => {
            let mut w = Words::new(rest, &["--as"], &[], REQUEST)?;
            let token = w.token()?;
            let words = w.any()?;
            let (review, findings) = words.split_first().ok_or(REQUEST)?;
            Ok(Command::Request { review: id(review)?, findings: findings.iter().map(|f| text(f)).collect::<Result<_, _>>()?, token })
        }
        Some("finish") => {
            let [review] = Words::new(rest, &[], &[], FINISH)?.plain()?;
            Ok(Command::Finish { review: id(review)? })
        }
        Some("dismiss") => {
            let [review] = Words::new(rest, &[], &[], DISMISS)?.plain()?;
            Ok(Command::Dismiss { review: id(review)? })
        }
        Some("export") => {
            let w = Words::new(rest, &[], &[], EXPORT)?;
            let (review, to) = match w.plain.as_slice() {
                [review] => (review, None),
                [review, to] => (review, Some(to)),
                _ => return Err(EXPORT.into()),
            };
            let to = to.map(input).transpose()?;
            Ok(Command::Export { review: id(review)?, to: to.and_then(|to| if let Input::File(file) = to { Some(file) } else { None }) })
        }
        Some("import") => {
            let mut w = Words::new(rest, &["--from", "--to", "--title", "--json"], &[], IMPORT)?;
            let Some(source) = w.text("--from")? else {
                if ["--to", "--title", "--json"].iter().any(|option| w.has(option)) {
                    return Err(format!("--to, --title and --json go with --from swarm\n{IMPORT}"));
                }
                let [from] = w.plain()?;
                return Ok(Command::Import { from: input(from)? });
            };
            if source != "swarm" {
                return Err(format!("--from takes swarm, not {source:?}\n{IMPORT}"));
            }
            let to = w.text("--to")?.map(|r| ReviewId::parse(&r)).transpose()?;
            let title = w.text("--title")?;
            // `add` has its document after --json, so that is taken here too.
            let from = match w.value("--json") {
                Some(from) => {
                    let [] = w.plain()?;
                    input(from)?
                }
                None => {
                    let [from] = w.plain()?;
                    input(from)?
                }
            };
            Ok(Command::ImportRun { from, to, title })
        }
        _ => Err(format!("there is no command {:?} of nyx review; nyx review help lists them", verb.to_string_lossy())),
    }
}

fn start(args: &[&OsString]) -> Result<Command, String> {
    let mut w = Words::new(args, &["--base", "--commit", "--pr", "--title", "--agent"], &["--staged", "--json"], START)?;
    let mut what: Vec<Compare> = Vec::new();
    if w.flag("--staged") {
        what.push(Compare::Staged);
    }
    while let Some(base) = w.text("--base")? {
        what.push(Compare::Base(base));
    }
    while let Some(rev) = w.text("--commit")? {
        what.push(Compare::Commit(rev));
    }
    while let Some(number) = w.text("--pr")? {
        what.push(Compare::Pull(pull(&number)?));
    }
    let (title, agent, json) = (w.text("--title")?, w.text("--agent")?, w.flag("--json"));
    let [] = w.plain()?;
    if what.len() > 1 {
        return Err(format!("a review compares one thing: only one of --base, --staged, --commit and --pr\n{START}"));
    }
    Ok(Command::Start { what: what.pop().unwrap_or(Compare::Working), title, agent, json })
}

/// The words of a command: its options taken out, and what is left in order.
struct Words<'a> {
    options: Vec<(&'static str, OsString)>,
    flags: Vec<&'static str>,
    plain: Vec<&'a OsStr>,
    usage: &'static str,
}

impl<'a> Words<'a> {
    /// `valued` are the options a value goes with, as the next word or after
    /// a `=`; `flags` have none. No other option is known.
    fn new(args: &[&'a OsString], valued: &[&'static str], flags: &[&'static str], usage: &'static str) -> Result<Words<'a>, String> {
        let mut w = Words { options: Vec::new(), flags: Vec::new(), plain: Vec::new(), usage };
        let mut args = args.iter().copied();
        while let Some(arg) = args.next() {
            let word = arg.to_string_lossy();
            if !word.starts_with('-') || word == "-" {
                w.plain.push(arg);
                continue;
            }
            let (name, given) = word.split_once('=').map_or((&*word, None), |(name, value)| (name, Some(OsString::from(value))));
            if let Some(flag) = flags.iter().find(|f| **f == word) {
                w.flags.push(flag);
            } else if let Some(name) = valued.iter().find(|v| **v == name) {
                let value = given.or_else(|| args.next().cloned()).filter(|v| !v.to_string_lossy().trim().is_empty());
                w.options.push((name, value.ok_or_else(|| format!("{name} needs a value"))?));
            } else {
                return Err(format!("unknown option {word}\n{usage}"));
            }
        }
        Ok(w)
    }

    fn flag(&self, name: &str) -> bool {
        self.flags.contains(&name)
    }

    /// Takes the first value of `name` that is left.
    fn value(&mut self, name: &str) -> Option<OsString> {
        let at = self.options.iter().position(|(n, _)| *n == name)?;
        Some(self.options.remove(at).1)
    }

    fn has(&self, name: &str) -> bool {
        self.options.iter().any(|(n, _)| *n == name)
    }

    fn text(&mut self, name: &str) -> Result<Option<String>, String> {
        self.value(name).map(|v| text(&v)).transpose()
    }

    fn needed(&mut self, name: &str) -> Result<String, String> {
        self.text(name)?.ok_or_else(|| format!("{name} is missing\n{}", self.usage))
    }

    fn token(&mut self) -> Result<Option<Token>, String> {
        Ok(self.text("--as")?.map(|t| Token::given(&t)))
    }

    /// The words that are no options, when no option was said twice.
    fn any(self) -> Result<Vec<&'a OsStr>, String> {
        if let Some((name, _)) = self.options.first() {
            return Err(format!("{name} is there twice\n{}", self.usage));
        }
        Ok(self.plain)
    }

    /// The same, when there are `N`.
    fn plain<const N: usize>(self) -> Result<[&'a OsStr; N], String> {
        let usage = self.usage;
        self.any()?.try_into().map_err(|_| usage.into())
    }
}

fn text(word: &OsStr) -> Result<String, String> {
    word.to_str().map(String::from).ok_or_else(|| format!("{}: not UTF-8 text", word.to_string_lossy()))
}

/// How a finding stands. Those that only the person says are words too: that
/// it is NyX that refuses them tells why.
fn standing(word: &OsStr) -> Result<Status, String> {
    let word = word.to_string_lossy();
    Status::parse(&word).ok_or_else(|| format!("{word:?} is no status; there is open, assigned and resolved"))
}

/// The number of a pull request, also written `#418`.
fn pull(word: &str) -> Result<u32, String> {
    let digits = word.strip_prefix('#').unwrap_or(word);
    let number = digits.bytes().all(|b| b.is_ascii_digit()).then(|| digits.parse().ok()).flatten();
    number.filter(|&n| n > 0).ok_or_else(|| format!("{word:?} is not the number of a pull request"))
}

/// `src/shop.ts:41-45`, or `:41` for one line.
fn place(word: &str) -> Result<Location, String> {
    let line = |n: &str| Some(n).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse::<u32>().ok()).filter(|&n| n > 0);
    let read = || {
        let (path, lines) = word.rsplit_once(':').filter(|(path, _)| !path.is_empty())?;
        let (start, end) = lines.split_once('-').unwrap_or((lines, lines));
        Some(Location::File { path: path.into(), start: line(start)?, end: line(end)? })
    };
    read().ok_or_else(|| format!("{word:?} is no place in the code; one looks like src/shop.ts:41-45"))
}

fn id(word: &OsStr) -> Result<ReviewId, String> {
    ReviewId::parse(&word.to_string_lossy())
}

fn input(word: impl AsRef<OsStr>) -> Result<Input, String> {
    let word = word.as_ref();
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
        let r = || ReviewId::parse("r_42").unwrap();
        let at = |path: &str, start, end| Location::File { path: path.into(), start, end };
        let review = r();
        let start = |what: Compare, title: Option<&str>, agent: Option<&str>, json| Command::Start { what, title: title.map(Into::into), agent: agent.map(Into::into), json };
        let stands = |status, to: Option<&str>, note: Option<&str>| Standing { status, to: to.map(Into::into), by: None, note: note.map(Into::into) };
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
            ("add r_42 --json -", Command::Add { review: review.clone(), token: None, from: Input::Stdin }),
            ("add --json f.json r_42", Command::Add { review: review.clone(), token: None, from: Input::File("f.json".into()) }),
            ("add r_42 --as c_1 --json -", Command::Add { review: review.clone(), token: Some(Token::given("c_1")), from: Input::Stdin }),
            ("contributor r_42 --name perf", Command::Contributor { review: review.clone(), name: "perf".into(), role: None, json: false }),
            ("contributor --json --name=perf --role speed r_42", Command::Contributor { review: review.clone(), name: "perf".into(), role: Some("speed".into()), json: true }),
            ("status r_42 perf/a resolved --note=done", Command::Status { review: review.clone(), finding: "perf/a".into(), token: None, standing: stands(Status::Resolved, None, Some("done")) }),
            ("status r_42 a assigned --to Kim --as c_1", Command::Status { review: review.clone(), finding: "a".into(), token: Some(Token::given("c_1")), standing: stands(Status::Assigned, Some("Kim"), None) }),
            ("status r_42 a dismissed", Command::Status { review: review.clone(), finding: "a".into(), token: None, standing: stands(Status::Dismissed, None, None) }),
            ("verify r_42 a --result passed", Command::Verify { review: review.clone(), finding: "a".into(), token: None, passed: true, note: None }),
            ("verify r_42 a --result=failed --note no", Command::Verify { review: review.clone(), finding: "a".into(), token: None, passed: false, note: Some("no".into()) }),
            ("request r_42", Command::Request { review: review.clone(), findings: Vec::new(), token: None }),
            ("request r_42 a perf/b", Command::Request { review: review.clone(), findings: vec!["a".into(), "perf/b".into()], token: None }),
            ("request r_42 a --as c_1", Command::Request { review: review.clone(), findings: vec!["a".into()], token: Some(Token::given("c_1")) }),
            ("list r_42", Command::List { review: review.clone(), json: false }),
            ("list --json r_42", Command::List { review: review.clone(), json: true }),
            ("finish r_42", Command::Finish { review: review.clone() }),
            ("export r_42", Command::Export { review: review.clone(), to: None }),
            ("export r_42 -", Command::Export { review: review.clone(), to: None }),
            ("export r_42 out.json", Command::Export { review, to: Some("out.json".into()) }),
            ("import -", Command::Import { from: Input::Stdin }),
            ("import out.json", Command::Import { from: Input::File("out.json".into()) }),
            ("import --from swarm -", Command::ImportRun { from: Input::Stdin, to: None, title: None }),
            ("import --from=swarm --json - --title Shop", Command::ImportRun { from: Input::Stdin, to: None, title: Some("Shop".into()) }),
            ("import run.json --from swarm --to r_42", Command::ImportRun { from: Input::File("run.json".into()), to: Some(r()), title: None }),
            ("verify r_42 a.b --build shop-2", Command::Prove { review: r(), finding: "a.b".into(), token: None, build: "shop-2".into() }),
            ("locate r_42 a.b src/a:b.ts:41-45 --cause twice", Command::Locate { review: r(), finding: "a.b".into(), token: None, at: at("src/a:b.ts", 41, 45), cause: Some("twice".into()) }),
            ("locate r_42 a.b shop.py:7 --as c_1", Command::Locate { review: r(), finding: "a.b".into(), token: Some(Token::given("c_1")), at: at("shop.py", 7, 7), cause: None }),
            ("changes r_42 a.b --json", Command::Changes { review: r(), finding: "a.b".into(), token: None, json: true }),
            ("report r_42", Command::Report { review: r(), baseline: None, json: false }),
            ("report r_42 --baseline one.json --json", Command::Report { review: r(), baseline: Some(Input::File("one.json".into())), json: true }),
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
            ("start main", "usage: nyx review start"),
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
            ("add r_42 --as c_1", "usage: nyx review add"),
            ("add r_42 --as c_1 --as c_2 --json -", "--as is there twice"),
            ("contributor r_42", "--name is missing"),
            ("contributor r_42 --name perf --force", "unknown option --force"),
            ("status r_42 a", "usage: nyx review status"),
            ("status r_42 a closed", "\"closed\" is no status"),
            ("verify r_42 a", "--result is missing"),
            ("verify r_42 a --result yes", "--result is passed or failed, not \"yes\""),
            ("verify r_42 --result passed", "usage: nyx review verify"),
            ("request", "usage: nyx review request"),
            ("request r_42 --as c_1 --as c_2", "--as is there twice"),
            ("list", "usage: nyx review list"),
            ("finish r_", "is not a review"),
            ("import", "usage: nyx review import"),
            ("import --json a.json", "--to, --title and --json go with --from swarm"),
            ("import --from swarm", "usage: nyx review import"),
            ("import --from ci a.json", "--from takes swarm, not \"ci\""),
            ("import --from swarm --to 1 a.json", "\"1\" is not a review"),
            ("verify r_42 a --build b --result passed", "with --build it is the attempts that say"),
            ("verify r_42 a --build", "--build needs a value"),
            ("locate r_42 a", "usage: nyx review locate"),
            ("locate r_42 a shop.py", "\"shop.py\" is no place in the code"),
            ("locate r_42 a shop.py:0", "is no place in the code"),
            ("locate r_42 a shop.py:4-x", "is no place in the code"),
            ("changes r_42", "usage: nyx review changes"),
            ("report", "usage: nyx review report"),
        ] {
            let err = p(words).unwrap_err();
            assert!(err.contains(want), "{words}: {err}");
        }
    }
}
