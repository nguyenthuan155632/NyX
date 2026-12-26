//! What each command of `nyx review` does, and the exit status that says how
//! it went: an agent acts on that number, so each has one meaning.

use std::ffi::OsString;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nyx_git::Repo;
use nyx_git::github::PrEnds;
use nyx_review::document::Document;
use nyx_review::limits::{MAX_DOCUMENT, MAX_REVIEW};
use nyx_review::source::What;
use nyx_review::wire::{self, Added, Dismissed, Entry, Finished, Page, Request, Started};
use nyx_review::{Comparison, Finding, Header, Item, NewReview, Origin, Pane, Published, Resolution, ReviewId, State, source};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::HELP;
use super::parse::{Command, Compare, Input};
use crate::instance;

/// Why a command did not do what it says. Its number is the exit status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    /// Git, or a file.
    Failed = 1,
    /// The command or its JSON.
    Invalid = 2,
    /// No NyX to talk to.
    Unreachable = 3,
    /// NyX said no.
    Refused = 4,
}

type Outcome<T> = Result<T, (Status, String)>;

fn failed(why: impl ToString) -> (Status, String) {
    (Status::Failed, why.to_string())
}

fn invalid(why: impl ToString) -> (Status, String) {
    (Status::Invalid, why.to_string())
}

/// Run `command`; `env` reads an environment variable. Returns the exit
/// status.
pub fn run(command: Command, env: impl Fn(&str) -> Option<OsString>) -> i32 {
    let done = match command {
        Command::Help => Ok(HELP.trim_end().to_string()),
        Command::Start { what, title, agent, json } => start(&env, what, title, agent, json),
        Command::Add { review, from } => add(&env, review, &from),
        Command::List { review, json } => list(&env, review, json),
        Command::Finish { review } => finish(&env, review),
        Command::Dismiss { review } => dismiss(&env, review),
        Command::Export { review, to } => export(&env, review, to.as_deref()),
        Command::Import { from } => import(&env, &from),
    };
    match done {
        Ok(text) => {
            if !text.is_empty() {
                // A reader that stopped early (`| head -1`) is not an error.
                let mut out = std::io::stdout();
                let _ = writeln!(out, "{text}").and_then(|()| out.flush());
            }
            0
        }
        Err((status, why)) => {
            eprintln!("nyx review: {why}");
            status as i32
        }
    }
}

fn warn(why: &str) {
    eprintln!("nyx review: warning: {why}");
}

/// The NyX whose pane this runs in.
struct Client {
    pane: Pane,
    socket: PathBuf,
}

impl Client {
    fn new(env: impl Fn(&str) -> Option<OsString>) -> Outcome<Client> {
        let pane = env("NYX_PANE").and_then(|p| Pane::parse(p.to_str()?));
        match (pane, env("NYX_SOCKET")) {
            (Some(pane), Some(socket)) => Ok(Client { pane, socket: socket.into() }),
            _ => Err((Status::Unreachable, "run it in a NyX pane".into())),
        }
    }

    fn ask<T: DeserializeOwned>(&self, request: &Request) -> Outcome<T> {
        let bytes = wire::encode(self.pane, request).map_err(invalid)?;
        let gone = |why: &str| (Status::Unreachable, why.to_string());
        match instance::ask(&self.socket, &bytes) {
            // Another app has the socket now: this shell outlived its own.
            Ok(answer) if answer.is_empty() => Err(gone("the NyX this shell was started in is no longer running")),
            Ok(answer) => wire::answer(&answer).map_err(|why| gone(&why)),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Err(gone(instance::BUSY)),
            // Only a reason the app gave has this kind.
            Err(e) if e.kind() == ErrorKind::Other => {
                let why = e.to_string();
                let status = if [instance::BUSY, instance::QUITTING].contains(&why.as_str()) { Status::Unreachable } else { Status::Refused };
                Err((status, why))
            }
            Err(e) => Err(gone(&e.to_string())),
        }
    }

    /// All of a review, page after page.
    fn read(&self, review: &ReviewId) -> Outcome<Page> {
        let mut all: Page = self.ask(&Request::Read { review: review.clone(), from: 0 })?;
        while let Some(from) = all.next {
            let page: Page = self.ask(&Request::Read { review: review.clone(), from })?;
            // Never the same page again, whatever is answered.
            all.next = page.next.filter(|&next| next > from);
            all.findings.extend(page.findings);
            all.moved.extend(page.moved);
        }
        Ok(all)
    }
}

/// The repository this runs in.
fn here() -> Outcome<Repo> {
    let dir = crate::cli::current_dir().map_err(failed)?;
    Repo::open(&dir).map_err(|e| failed(format!("{}: {e}", dir.display())))
}

/// What `from` holds, at most one byte more than `max` of it: enough to see
/// that it is too much.
fn read(from: &Input, max: usize) -> Outcome<Vec<u8>> {
    let mut bytes = Vec::new();
    let most = max as u64 + 1;
    let (name, got) = match from {
        Input::Stdin => ("standard input".into(), std::io::stdin().take(most).read_to_end(&mut bytes)),
        Input::File(path) => (path.display().to_string(), std::fs::File::open(path).and_then(|f| f.take(most).read_to_end(&mut bytes))),
    };
    got.map_err(|e| failed(format!("cannot read {name}: {e}")))?;
    if bytes.len() > max {
        return Err(invalid(format!("{name} has more than the {max} bytes that are taken")));
    }
    Ok(bytes)
}

fn start(env: impl Fn(&str) -> Option<OsString>, what: Compare, title: Option<String>, agent: Option<String>, json: bool) -> Outcome<String> {
    let client = Client::new(env)?;
    let repo = here()?;
    let what = match what {
        Compare::Working => What::Working,
        Compare::Staged => What::Staged,
        Compare::Base(name) => What::Base(name),
        Compare::Commit(name) => What::Commit(name),
        Compare::Pull(number) => What::Pull(number, source::pull(&repo, number).map_err(failed)?),
    };
    let (comparison, snapshot) = source::begin(&repo, &what).map_err(failed)?;
    if let (Comparison::Branch { base }, true) = (&comparison, snapshot.head == snapshot.merge_base) {
        warn(&format!("HEAD has no commit that {base} has not, so there is nothing to review; without --base it is the working tree"));
    }
    let title = title.unwrap_or_else(|| format!("Review of {}", comparison.label(&snapshot)).chars().take(100).collect());
    let new = NewReview { root: source::root(&repo).map_err(failed)?, title, agent, comparison, snapshot, origin: Origin::Agent };
    // Said here, it is the command that is wrong, not NyX that refuses.
    new.check().map_err(invalid)?;
    let Started { review } = client.ask(&Request::Start { new: new.clone() })?;
    if !json {
        return Ok(review.to_string());
    }
    let mut said = serde_json::to_value(&new).map_err(failed)?;
    said["review"] = json!(review);
    Ok(said.to_string())
}

fn add(env: impl Fn(&str) -> Option<OsString>, review: ReviewId, from: &Input) -> Outcome<String> {
    let finding = Finding::parse(&read(from, MAX_DOCUMENT)?).map_err(invalid)?;
    let client = Client::new(env)?;
    let about: Header = client.ask(&Request::Describe { review: review.clone() })?;
    // The review's repository, wherever the agent went meanwhile.
    let repo = Repo::open(&about.root).map_err(|e| failed(format!("{}: {e}", about.root)))?;
    let bound = source::bind(&repo, &about.comparison, &about.snapshot, &finding).map_err(failed)?;
    let id = finding.id.clone();
    let Added { result } = client.ask(&Request::Add { review, finding, bindings: bound.bindings })?;
    if result != Published::Unchanged {
        bound.warnings.iter().for_each(|w| warn(w));
    }
    let word = match result {
        Published::Added => "added",
        Published::Updated => "updated",
        Published::Unchanged => "unchanged",
    };
    Ok(format!("{word} {id}"))
}

fn list(env: impl Fn(&str) -> Option<OsString>, review: ReviewId, json: bool) -> Outcome<String> {
    let Page { review: about, findings, moved, .. } = Client::new(env)?.read(&review)?;
    let mut items: Vec<Item> = findings.into_iter().map(|e| Item::new(e.finding, e.bindings, 0)).collect();
    for m in moved {
        items.get_mut(m.finding).into_iter().for_each(|item| item.moved.push(m.place.clone()));
    }
    let items: Vec<Arc<Item>> = items.into_iter().map(Arc::new).collect();
    let checked = Repo::open(&about.root).map_err(|e| e.to_string()).and_then(|repo| {
        let pull = pull_now(&repo, &about.comparison);
        source::check(&repo, &about.comparison, &about.snapshot, pull.as_ref(), &items)
    });
    let places = match checked {
        Ok(checked) => checked.places,
        // They can be read all the same.
        Err(why) => {
            warn(&format!("cannot tell where the findings are now: {why}"));
            items.iter().map(|i| vec![Resolution::Unavailable(why.clone()); i.bindings.len()]).collect()
        }
    };
    if json { listed_json(&about, &items, &places) } else { Ok(listed(&about, &items, &places)) }
}

/// The commits a pull request compares by now. When GitHub does not say, the
/// findings are looked for in what it was, and that is told.
fn pull_now(repo: &Repo, comparison: &Comparison) -> Option<PrEnds> {
    let Comparison::PullRequest { number } = comparison else { return None };
    let ends = u32::try_from(*number).map_err(|e| e.to_string()).and_then(|n| source::pull(repo, n));
    ends.inspect_err(|why| warn(&format!("{why}; the findings are looked for in it as it was when the review began"))).ok()
}

fn listed(about: &Header, items: &[Arc<Item>], places: &[Vec<Resolution>]) -> String {
    let state = if about.state == State::Open { "open" } else { "finished" };
    let mut lines = vec![format!("{}\t{}\t{state}\t{}\t{}", about.review, about.title, about.comparison.label(&about.snapshot), about.findings)];
    for (item, places) in items.iter().zip(places) {
        let f = &item.finding;
        let (at, place) = match f.primary().and_then(|i| Some((item.location(i)?, places.get(i)?))) {
            Some((location, place)) => (location.label(), place.name()),
            None => ("-".into(), "-"),
        };
        lines.push(format!("{}\t{}\t{place}\t{at}\t{}", f.id, word(&f.severity), f.title));
    }
    lines.join("\n")
}

/// How JSON writes a value of an enum.
fn word(value: &impl serde::Serialize) -> String {
    serde_json::to_value(value).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

fn listed_json(about: &Header, items: &[Arc<Item>], places: &[Vec<Resolution>]) -> Outcome<String> {
    let mut findings = Vec::new();
    for (item, places) in items.iter().zip(places) {
        let mut finding = serde_json::to_value(&item.finding).map_err(failed)?;
        for (i, (location, place)) in finding.get_mut("locations").and_then(Value::as_array_mut).into_iter().flatten().zip(places).enumerate() {
            location["state"] = json!(place.name());
            // Where the person said its lines are now.
            if let Some(moved) = item.moved.iter().find(|m| m.location == i) {
                location["moved"] = json!(moved.to);
            }
            if let Resolution::Unavailable(why) = place {
                location["reason"] = json!(why);
            }
        }
        findings.push(finding);
    }
    let mut said = serde_json::to_value(about).map_err(failed)?;
    said["findings"] = Value::Array(findings);
    serde_json::to_string_pretty(&said).map_err(failed)
}

fn finish(env: impl Fn(&str) -> Option<OsString>, review: ReviewId) -> Outcome<String> {
    let Finished { findings } = Client::new(env)?.ask(&Request::Finish { review: review.clone() })?;
    Ok(format!("finished {review} with {findings} finding{}", if findings == 1 { "" } else { "s" }))
}

fn dismiss(env: impl Fn(&str) -> Option<OsString>, review: ReviewId) -> Outcome<String> {
    let Dismissed { review } = Client::new(env)?.ask(&Request::Dismiss { review })?;
    Ok(format!("dismissed {review}"))
}

fn export(env: impl Fn(&str) -> Option<OsString>, review: ReviewId, to: Option<&Path>) -> Outcome<String> {
    let Page { review: about, findings, .. } = Client::new(env)?.read(&review)?;
    let text = serde_json::to_string_pretty(&Document::new(about, findings)).map_err(failed)?;
    let Some(path) = to else { return Ok(text) };
    // Never over a file that is there: nothing says it is an older export.
    let written = std::fs::File::create_new(path).and_then(|mut f| f.write_all(text.as_bytes()).and_then(|()| f.write_all(b"\n")));
    written.map_err(|e| failed(format!("cannot write {}: {e}", path.display())))?;
    Ok(String::new())
}

/// A review from a file is started, added to and finished like any other, so
/// that NyX has one way in, and no review is too long for a request.
fn import(env: impl Fn(&str) -> Option<OsString>, from: &Input) -> Outcome<String> {
    let document = Document::parse(&read(from, MAX_REVIEW)?).map_err(invalid)?;
    let client = Client::new(env)?;
    let new = document.review(&source::root(&here()?).map_err(failed)?);
    let Started { review } = client.ask(&Request::Start { new })?;
    for (i, Entry { finding, bindings }) in document.findings.into_iter().enumerate() {
        let _: Added = client
            .ask(&Request::Add { review: review.clone(), finding, bindings })
            .map_err(|(status, why)| (status, format!("{review} has only the first {i} findings: {why}")))?;
    }
    if document.state == State::Finished {
        let _: Finished = client.ask(&Request::Finish { review: review.clone() })?;
    }
    Ok(review.to_string())
}
