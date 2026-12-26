//! What each command of `nyx review` does.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::Path;

use nyx_git::Repo;
use nyx_git::github::PrEnds;
use nyx_review::document::Document;
use nyx_review::limits::{MAX_DOCUMENT, MAX_REVIEW};
use nyx_review::repair::{self, Pick};
use nyx_review::source::What;
use nyx_review::wire::{Added, Dismissed, Finished, Joined, Request, Said, Started};
use nyx_review::{Comparison, Finding, Header, Item, NewReview, Origin, Published, Resolution, Review, ReviewId, Reviewer, Standing, State, Token, source, standing};
use serde_json::json;

use super::client::{Client, Outcome, Status, failed, invalid};
use super::parse::{Command, Compare, Input};
use super::{HELP, listed};

/// Run `command`; `env` reads an environment variable. Returns the exit
/// status.
pub fn run(command: Command, env: impl Fn(&str) -> Option<OsString>) -> i32 {
    let done = match command {
        Command::Help => Ok(HELP.trim_end().to_string()),
        Command::Start { what, title, agent, json } => start(&env, what, title, agent, json),
        Command::Contributor { review, name, role, json } => contributor(&env, review, (name, role), json),
        Command::Add { review, token, from } => add(&env, review, token, &from),
        Command::List { review, json } => list(&env, &review, json),
        Command::Status { review, finding, token, standing } => status(&env, review, finding, token, standing),
        Command::Verify { review, finding, token, passed, note } => verify(&env, review, finding, token, (passed, note)),
        Command::Request { review, findings } => request(&env, &review, &findings),
        Command::Finish { review } => finish(&env, review),
        Command::Dismiss { review } => dismiss(&env, review),
        Command::Export { review, to } => export(&env, &review, to.as_deref()),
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

fn contributor(env: impl Fn(&str) -> Option<OsString>, review: ReviewId, (name, role): (String, Option<String>), json: bool) -> Outcome<String> {
    let who = Reviewer { name: Some(name.clone()), role: role.clone() };
    who.check().map_err(invalid)?;
    let joined: Joined = Client::new(env)?.ask(&Request::Contributor { review, name, role })?;
    if json { serde_json::to_string(&joined).map_err(failed) } else { Ok(joined.token.as_str().into()) }
}

fn add(env: impl Fn(&str) -> Option<OsString>, review: ReviewId, token: Option<Token>, from: &Input) -> Outcome<String> {
    let finding = Finding::parse(&read(from, MAX_DOCUMENT)?).map_err(invalid)?;
    let client = Client::new(env)?;
    let about: Header = client.ask(&Request::Describe { review: review.clone() })?;
    // The review's repository, wherever the agent went meanwhile.
    let repo = Repo::open(&about.root).map_err(|e| failed(format!("{}: {e}", about.root)))?;
    let bound = source::bind(&repo, &about.comparison, &about.snapshot, &finding).map_err(failed)?;
    let id = finding.id.clone();
    let Added { result } = client.ask(&Request::Add { review, token, finding, bindings: bound.bindings })?;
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

/// Where the findings of `review` are now. They can be read all the same when
/// that cannot be told.
fn places(review: &Review) -> Vec<Vec<Resolution>> {
    let checked = Repo::open(&review.root).map_err(|e| e.to_string()).and_then(|repo| {
        let pull = pull_now(&repo, &review.comparison);
        source::check(&repo, &review.comparison, &review.snapshot, pull.as_ref(), &review.items)
    });
    match checked {
        Ok(checked) => checked.places,
        Err(why) => {
            warn(&format!("cannot tell where the findings are now: {why}"));
            review.items.iter().map(|i| vec![Resolution::Unavailable(why.clone()); i.bindings.len()]).collect()
        }
    }
}

/// The commits a pull request compares by now. When GitHub does not say, the
/// findings are looked for in what it was, and that is told.
fn pull_now(repo: &Repo, comparison: &Comparison) -> Option<PrEnds> {
    let Comparison::PullRequest { number } = comparison else { return None };
    let ends = u32::try_from(*number).map_err(|e| e.to_string()).and_then(|n| source::pull(repo, n));
    ends.inspect_err(|why| warn(&format!("{why}; the findings are looked for in it as it was when the review began"))).ok()
}

fn list(env: impl Fn(&str) -> Option<OsString>, review: &ReviewId, json: bool) -> Outcome<String> {
    let review = Client::new(env)?.read(review)?;
    let places = places(&review);
    if json { listed::json(&review, &places).map_err(failed) } else { Ok(listed::lines(&review, &places)) }
}

fn status(env: impl Fn(&str) -> Option<OsString>, review: ReviewId, finding: String, token: Option<Token>, standing: Standing) -> Outcome<String> {
    standing.check().map_err(invalid)?;
    let Standing { status, to, note, .. } = standing;
    let Said { finding, status, verification } = Client::new(env)?.ask(&Request::Status { review, token, finding, status, to, note })?;
    Ok(format!("{finding} is {}, {verification}", status.name()))
}

fn verify(env: impl Fn(&str) -> Option<OsString>, review: ReviewId, finding: String, token: Option<Token>, (passed, note): (bool, Option<String>)) -> Outcome<String> {
    standing::check_note(note.as_deref()).map_err(invalid)?;
    let Said { finding, status, verification } = Client::new(env)?.ask(&Request::Verify { review, token, finding, passed, note })?;
    Ok(format!("{finding} is {}, {verification}", status.name()))
}

/// The request to repair `findings`, or all there is something to do about.
fn request(env: impl Fn(&str) -> Option<OsString>, review: &ReviewId, findings: &[String]) -> Outcome<String> {
    let review = Client::new(env)?.read(review)?;
    let mut which = findings.iter().map(|name| review.named(name, 0)).collect::<Result<Vec<_>, _>>().map_err(|why| (Status::Refused, why))?;
    if findings.is_empty() {
        which = repair::to_do(&review);
        if which.is_empty() {
            warn(&format!("{} has nothing to repair: every finding is resolved or dismissed", review.id));
            return Ok(String::new());
        }
    }
    let places = places(&review);
    let picks: Vec<Pick> = which.iter().map(|&item| Pick { review: &review, item, places: places.get(item).map(Vec::as_slice) }).collect();
    Ok(repair::request(&picks).text.trim_end().to_string())
}

fn finish(env: impl Fn(&str) -> Option<OsString>, review: ReviewId) -> Outcome<String> {
    let Finished { findings } = Client::new(env)?.ask(&Request::Finish { review: review.clone() })?;
    Ok(format!("finished {review} with {findings} finding{}", if findings == 1 { "" } else { "s" }))
}

fn dismiss(env: impl Fn(&str) -> Option<OsString>, review: ReviewId) -> Outcome<String> {
    let Dismissed { review } = Client::new(env)?.ask(&Request::Dismiss { review })?;
    Ok(format!("dismissed {review}"))
}

fn export(env: impl Fn(&str) -> Option<OsString>, review: &ReviewId, to: Option<&Path>) -> Outcome<String> {
    let review = Client::new(env)?.read(review)?;
    let findings = review.items.iter().map(|item| Item::clone(item)).collect();
    let text = serde_json::to_string_pretty(&Document::new(review.header(), findings)).map_err(failed)?;
    let Some(path) = to else { return Ok(text) };
    // Never over a file that is there: nothing says it is an older export.
    let written = std::fs::File::create_new(path).and_then(|mut f| f.write_all(text.as_bytes()).and_then(|()| f.write_all(b"\n")));
    written.map_err(|e| failed(format!("cannot write {}: {e}", path.display())))?;
    Ok(String::new())
}

/// A review from a file is started, added to and finished like any other, so
/// that NyX has one way in, and no review is too long for a request. Nobody
/// gets the tokens of its contributors: they are not here.
fn import(env: impl Fn(&str) -> Option<OsString>, from: &Input) -> Outcome<String> {
    let document = Document::parse(&read(from, MAX_REVIEW)?).map_err(invalid)?;
    let client = Client::new(env)?;
    let new = document.review(&source::root(&here()?).map_err(failed)?);
    let Started { review } = client.ask(&Request::Start { new })?;
    for Reviewer { name, role } in document.reviewers.into_iter().skip(1) {
        let _: Joined = client.ask(&Request::Contributor { review: review.clone(), name: name.unwrap_or_default(), role })?;
    }
    for (i, item) in document.findings.into_iter().enumerate() {
        let _: Added = client
            .ask(&Request::Import { review: review.clone(), item })
            .map_err(|(status, why)| (status, format!("{review} has only the first {i} findings: {why}")))?;
    }
    if document.state == State::Finished {
        let _: Finished = client.ask(&Request::Finish { review: review.clone() })?;
    }
    Ok(review.to_string())
}
