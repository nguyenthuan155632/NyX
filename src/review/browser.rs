//! The commands of `nyx review` about runs of browser tests: their failures as
//! findings, the code somebody suspects, what was changed since, whether a
//! repair holds, and the report of all that. They read files, git and the
//! review, and never a browser: the run can be long over.

use std::ffi::OsString;

use nyx_git::Repo;
use nyx_review::limits::{MAX_RESULTS, MAX_TITLE};
use nyx_review::source::What;
use nyx_review::swarm::Results;
use nyx_review::wire::{Added, Attempts, Dismissed, Kept, Request, Said, Started, Tried};
use nyx_review::{Binding, Comparison, Finding, Location, NewReview, Origin, Published, Review, ReviewId, Source, Token, changes, limits, report, source};

use super::client::{Client, Outcome, Status, failed, invalid};
use super::parse::Input;
use super::run::{here, read};

/// What whoever suspects a cause says is no more than that.
const CAUSE: &str = "Suspected cause, which nobody has proved: ";

fn note(what: &str) {
    eprintln!("nyx review: {what}");
}

/// Give the attempts of the results in `from`, and a finding for each
/// assertion that failed and is none yet, to the review `to`, or to the one
/// that has this suite, or to a new one. The same results again change
/// nothing.
pub fn import(env: impl Fn(&str) -> Option<OsString>, from: &Input, to: Option<ReviewId>, title: Option<String>) -> Outcome<String> {
    let mut results = Results::parse(&read(from, MAX_RESULTS)?).map_err(invalid)?;
    let client = Client::new(env)?;
    let known = match to {
        Some(review) => Some(review),
        None => {
            let (suite, run) = results.of();
            let root = source::root(&here()?).map_err(failed)?;
            client.ask::<Kept>(&Request::Kept { root, suite: suite.map(Into::into), run: run.into() })?.review
        }
    };
    let Some(review) = known else {
        let repo = here()?;
        let (comparison, snapshot) = source::begin(&repo, &What::Working).map_err(failed)?;
        let title = title.unwrap_or_else(|| limits::cut(&format!("Failures of {}", results.label()), MAX_TITLE).into());
        let new = NewReview { root: source::root(&repo).map_err(failed)?, title, agent: Some(results.name().into()), comparison, snapshot, origin: Origin::Run(results.label()) };
        new.check().map_err(invalid)?;
        let Started { review } = client.ask(&Request::Start { new })?;
        fill(&client, &review, &mut results).map_err(|(status, why)| match client.ask::<Dismissed>(&Request::Dismiss { review: review.clone() }) {
            Ok(_) => (status, format!("{why}; nothing of the results is kept")),
            Err(_) => (status, format!("{why}; {review} has only a part of them")),
        })?;
        return Ok(review.to_string());
    };
    if title.is_some() {
        note(&format!("{review} is there already, and keeps its title"));
    }
    fill(&client, &review, &mut results).map_err(|(status, why)| (status, format!("{why}; {review} may have a part of these results: import them again once that is put right")))?;
    Ok(review.to_string())
}

fn fill(client: &Client, review: &ReviewId, results: &mut Results) -> Outcome<()> {
    let (mut fresh, mut undone, mut unsaid) = (0, Vec::new(), Vec::new());
    let (had, _) = client.read(review, None)?;
    // First, as a finding of a run is one that an attempt shows. The newest of
    // them goes first: what came of a test by now is known before what came of
    // it earlier could open a finding again.
    for attempt in results.attempts.iter().rev().cloned() {
        let lost = attempt.failed_unsaid().then(|| format!("{} ({})", attempt.task, attempt.why.as_deref().unwrap_or("it does not say why").split_whitespace().collect::<Vec<_>>().join(" ")));
        let tried: Tried = client.ask(&Request::Attempt { review: review.clone(), attempt: attempt.into() })?;
        if tried.result == Published::Added {
            fresh += 1;
            unsaid.extend(lost);
        }
        undone.extend(tried.undone);
    }
    let (have, _) = client.read(review, None)?;
    let mut found = Vec::new();
    for finding in results.findings() {
        // One that is there has its later attempts beside it, and may say
        // more by now than a run does.
        if have.items.iter().any(|item| item.by == 0 && item.finding.id == finding.id) {
            continue;
        }
        found.push(finding.id.clone());
        let _: Added = client.ask(&Request::Add { review: review.clone(), token: None, finding, bindings: Vec::new() })?;
    }
    let several = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
    let names = |all: &[String]| if all.is_empty() { String::new() } else { format!(": {}", all.join(", ")) };
    note(&format!("{}, {fresh} of them new; {}{}", several(results.attempts.len(), "attempt"), several(found.len(), "new finding"), names(&found)));
    if !unsaid.is_empty() {
        unsaid.reverse();
        note(&format!("{} failed and made no finding, as the report of what failed was not taken; look at it and try it again{}", several(unsaid.len(), "attempt"), names(&unsaid)));
    }
    for status in nyx_review::Status::ALL {
        let is_so = |name: &&String| have.items.iter().any(|item| item.status() == status && have.reference(item) == **name);
        let so: Vec<String> = undone.iter().filter(is_so).cloned().collect();
        if !so.is_empty() {
            note(&format!("failed again, and {}{}", again(status), names(&so)));
        }
    }
    for item in &had.items {
        let name = had.reference(item);
        let Some(was) = item.verification.as_ref().filter(|_| have.items.iter().any(|now| have.reference(now) == name && now.verification.is_none())) else { continue };
        if let Some(why) = have.lapsed(item, was) {
            note(&format!("no longer verified: {name}: {why}"));
        } else if let Some(build) = was.attempt.as_ref().and_then(|id| have.attempts.iter().find(|a| a.is(id))?.tested()) {
            // Only a part of the results took the ground from it, and all of
            // them give it back.
            let _: Said = client.ask(&Request::Prove { review: review.clone(), token: None, finding: name, build: build.into() })?;
        }
    }
    if results.going > 0 {
        note(&format!("{} not over yet and left out: import the results again once the run is done", several(results.going, "attempt")));
    }
    Ok(())
}

/// How a finding stands that failed again and is `status` now. What the person
/// said stays, or is so again.
fn again(status: nyx_review::Status) -> &'static str {
    use nyx_review::Status::*;
    match status {
        Open => "open again",
        Acknowledged => "acknowledged, as the person said",
        Assigned => "assigned, as before",
        Resolved => "still said to be resolved, which only the person takes back",
        Dismissed => "dismissed, as the person said",
    }
}

/// The code at `at` is what somebody takes for the place of `finding`, and
/// `cause` why. Only lines that are there, in what the review is of.
pub fn locate(env: impl Fn(&str) -> Option<OsString>, review: &ReviewId, name: &str, token: Option<Token>, (at, cause): (Location, Option<String>)) -> Outcome<String> {
    let client = Client::new(env)?;
    let (review, you) = client.read(review, token.as_ref())?;
    let item = &review.items[review.named(name, you).map_err(refused)?];
    if item.by != you {
        return Err(refused(format!("{} is of another reviewer, who alone changes it", review.reference(item))));
    }
    let repo = Repo::open(&review.root).map_err(|e| failed(format!("{}: {e}", review.root)))?;
    let mut finding = item.finding.clone();
    let mut bindings = item.bindings.clone();
    if !finding.locations.contains(&at) {
        bindings.push(lines(&repo, &review, &finding, &at)?);
        finding.locations.push(at);
    }
    if let Some(cause) = cause {
        let cause = format!("{CAUSE}{cause}");
        match &mut finding.suggestion {
            Some(has) if has_paragraph(has, &cause) => {}
            Some(has) => *has = format!("{has}\n\n{cause}"),
            none => *none = Some(cause),
        }
    }
    let name = review.reference(item);
    if finding == item.finding {
        return Ok(format!("unchanged {name}"));
    }
    finding.sequence = finding.sequence.checked_add(1).ok_or_else(|| invalid("the finding cannot be changed any more"))?;
    finding.check().map_err(invalid)?;
    let _: Added = client.ask(&Request::Add { review: review.id.clone(), token, finding, bindings })?;
    if item.verification.is_some() {
        note(&format!("what was checked of {name} was of the finding before: check it again"));
    }
    Ok(format!("updated {name}"))
}

/// Whether `text` has all of `paragraph`, and not only as a part of another.
fn has_paragraph(text: &str, paragraph: &str) -> bool {
    format!("\n\n{text}\n\n").contains(&format!("\n\n{paragraph}\n\n"))
}

/// The lines at `at`, when they are those that `review` is of.
fn lines(repo: &Repo, review: &Review, finding: &Finding, at: &Location) -> Outcome<Binding> {
    // The files of a working tree are those of the commit that is checked out.
    if matches!(review.comparison, Comparison::Working | Comparison::Staged) {
        let now = repo.head_commit().map_err(failed)?;
        if now != review.snapshot.head {
            let short = |sha: &Option<String>| sha.as_deref().map_or("no commit".to_string(), |s| s.chars().take(7).collect());
            return Err(invalid(format!("{} began at {}, and {} is checked out now: its lines may be others", review.id, short(&review.snapshot.head), short(&now))));
        }
    }
    let one = Finding { locations: vec![at.clone()], ..finding.clone() };
    one.check().map_err(invalid)?;
    let bound = source::bind(repo, &review.comparison, &review.snapshot, &one).map_err(failed)?;
    match bound.bindings.into_iter().next() {
        Some(Binding::Unavailable { reason }) => Err(invalid(format!("{} is no place to point at: {reason}", at.label()))),
        Some(bound) => Ok(bound),
        None => Err(failed("the lines could not be looked up")),
    }
}

/// What was changed since the review began, from one of its findings.
pub fn changed(env: impl Fn(&str) -> Option<OsString>, review: &ReviewId, name: &str, token: Option<Token>, json: bool) -> Outcome<String> {
    let (review, you) = Client::new(env)?.read(review, token.as_ref())?;
    let item = &review.items[review.named(name, you).map_err(refused)?];
    let repo = Repo::open(&review.root).map_err(|e| failed(format!("{}: {e}", review.root)))?;
    let changes = changes::since(&repo, &review, item).map_err(failed)?;
    if json { serde_json::to_string_pretty(&changes.json()).map_err(failed) } else { Ok(changes.text()) }
}

/// Whether the attempts of the review show that `finding` is gone on `build`.
pub fn prove(env: impl Fn(&str) -> Option<OsString>, review: ReviewId, finding: String, token: Option<Token>, build: String) -> Outcome<String> {
    let Said { finding, status, verification } = Client::new(env)?.ask(&Request::Prove { review, token, finding, build })?;
    Ok(format!("{finding} is {}, {verification}", status.name()))
}

pub fn report(env: impl Fn(&str) -> Option<OsString>, review: &ReviewId, baseline: Option<&Input>, json: bool) -> Outcome<String> {
    let baseline = baseline.map(|from| Results::parse(&read(from, MAX_RESULTS)?).map_err(|why| invalid(format!("the baseline: {why}")))).transpose()?;
    let (review, _) = Client::new(env)?.read(review, None)?;
    let report = report::Report::new(&review, baseline.as_ref().map(|b| b.attempts.as_slice()));
    if json { serde_json::to_string_pretty(&report.json()).map_err(failed) } else { Ok(report.text()) }
}

/// All the attempts of `review`.
pub fn attempts(client: &Client, review: &ReviewId) -> Outcome<Vec<nyx_review::Attempt>> {
    let mut all = Vec::new();
    let mut from = Some(0);
    while let Some(at) = from {
        let page: Attempts = client.ask(&Request::Attempts { review: review.clone(), from: at })?;
        all.extend(page.attempts);
        // Never the same page again, whatever is answered.
        from = page.next.filter(|&next| next > at);
    }
    Ok(all)
}

fn refused(why: String) -> (Status, String) {
    (Status::Refused, why)
}
