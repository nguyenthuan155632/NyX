//! What `nyx review list` prints of a review: lines for a person or a script
//! to cut, or JSON with everything there is to know of each finding.

use nyx_review::{By, Groups, Item, Resolution, Review, State, standing};
use serde_json::{Value, json};

/// The review, then a line for each finding, its columns split by tabs.
pub fn lines(review: &Review, places: &[Vec<Resolution>]) -> String {
    let state = if review.state == State::Open { "open" } else { "finished" };
    let mut lines = vec![format!("{}\t{}\t{state}\t{}\t{}", review.id, review.title, review.comparison.label(&review.snapshot), review.items.len())];
    for (item, places) in review.items.iter().zip(places) {
        let f = &item.finding;
        let (at, place) = match f.primary().and_then(|i| Some((item.location(i)?, places.get(i)?))) {
            Some((location, place)) => (location.label(), place.name()),
            None => ("-".into(), "-"),
        };
        let verified = standing::verified(item.verification.as_ref());
        lines.push(format!("{}\t{}\t{}\t{verified}\t{place}\t{at}\t{}", review.reference(item), f.severity.name(), item.status().name(), f.title));
    }
    lines.join("\n")
}

/// All of it. Each finding is as its reviewer wrote it, with what became of
/// it beside that.
pub fn json(review: &Review, places: &[Vec<Resolution>]) -> Result<String, serde_json::Error> {
    let groups = Groups::new(review);
    let mut findings = Vec::new();
    for (n, (item, places)) in review.items.iter().zip(places).enumerate() {
        let mut finding = serde_json::to_value(&item.finding)?;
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
        for (name, value) in became(review, item) {
            finding[name] = value;
        }
        finding["duplicates"] = groups.of(n).iter().filter(|&&m| m != n).map(|&m| json!(review.reference(&review.items[m]))).collect();
        findings.push(finding);
    }
    let mut said = serde_json::to_value(review.header())?;
    said["findings"] = Value::Array(findings);
    serde_json::to_string_pretty(&said)
}

/// Whose `item` is and how it stands. What nobody said is left out.
fn became(review: &Review, item: &Item) -> impl Iterator<Item = (&'static str, Value)> {
    let (standing, check) = (&item.standing, item.verification.as_ref());
    let who = |by: By| json!(review.name(by));
    [
        ("ref", Some(json!(review.reference(item)))),
        ("reviewer", Some(who(By::Reviewer(item.by)))),
        ("status", Some(json!(item.status().name()))),
        ("assigned_to", standing.to.as_ref().map(|to| json!(to))),
        ("status_by", standing.by.map(who)),
        ("status_note", standing.note.as_ref().map(|n| json!(n))),
        ("verification", Some(json!(standing::verified(check)))),
        ("verification_by", check.map(|v| who(v.by))),
        // Of what a run found: the attempt that showed it.
        ("verification_attempt", check.and_then(|v| v.attempt.as_ref()).map(|a| json!(a))),
        ("verification_note", check.and_then(|v| v.note.as_ref()).map(|n| json!(n))),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name, value?)))
}
