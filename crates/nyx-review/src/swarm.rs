//! The results of a run of browser tests (`nyx web swarm results RUN --json`),
//! as a review takes them: each attempt that is over ([`Attempt`]), and a
//! finding for each assertion that failed. It is a [`Source`], and all it has
//! is the file: no browser, no page and no NyX that ran it is asked, so it is
//! as good days later.
//!
//! A finding is called by its scenario and its assertion, and is of the first
//! attempt in which that failed; the later ones are attempts beside it. Two
//! that failed in the same words are two. One that was blocked, or too slow, or
//! ended early is no finding: it says nothing of what was tested, and the
//! report of the review counts it apart. So it does with one that failed only
//! because a report of a failure was not taken: which assertion that was of is
//! not kept, so there is nothing that could be seen to hold later. Which code is to blame no run knows,
//! so a finding comes with no place in it.

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::attempt::{Asserted, Attempt, Cut, Outcome, finding_id};
use crate::finding::{Category, Confidence, Finding, Severity, VERSION};
use crate::limits::{self, MAX_DOCUMENT, MAX_EVIDENCE, MAX_RESULTS, MAX_STEP, MAX_STEPS, MAX_TEXT, MAX_TITLE};
use crate::origin::Source;

/// Of the form of an attempt that is read.
const RESULTS: u64 = 1;
/// The name shown as the reviewer.
const NAME: &str = "browser-swarm";
/// What stands for the secret of a handle.
const HIDDEN: &str = "•••";
/// Digits of that secret.
const SECRET: usize = 24;

/// An attempt as `nyx web swarm results` has it. A field that is not known is
/// one that a later NyX has: that is no reason to refuse the others.
#[derive(Deserialize)]
struct Row {
    version: u64,
    run_id: Option<String>,
    run_began_ms: Option<u64>,
    task: String,
    attempt: u32,
    worker: Option<String>,
    engine: String,
    outcome: String,
    why: Option<String>,
    suite: Option<String>,
    seed: Option<u64>,
    viewport: Option<(u32, u32)>,
    asked_viewport: Option<(u32, u32)>,
    build: Option<String>,
    served: Option<String>,
    #[serde(default)]
    steps: Vec<String>,
    #[serde(default)]
    evidence: Vec<Shown>,
    #[serde(default)]
    assertions: Vec<Assertion>,
    #[serde(default)]
    missing: Vec<String>,
    interrupted: Option<Interrupted>,
    storage: Option<String>,
    #[serde(default)]
    after: Vec<String>,
    #[serde(default)]
    data: Map<String, Value>,
    started_ms: Option<u64>,
    ended_ms: Option<u64>,
    /// Not in the results of an older NyX.
    started_at_ms: Option<u64>,
    ended_at_ms: Option<u64>,
}

#[derive(Deserialize)]
struct Assertion {
    id: String,
    says: Option<String>,
    expected: String,
    actual: String,
    passed: bool,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Shown {
    Text { text: String },
    Picture { file: String, viewport: Option<(u32, u32)> },
}

#[derive(Deserialize)]
struct Interrupted {
    command: String,
    sent: String,
    #[serde(default)]
    what: String,
}

/// See the module.
#[derive(Clone, Debug)]
pub struct Results {
    /// The first one first.
    pub attempts: Vec<Attempt>,
    /// How many were not over yet, and are left out.
    pub going: usize,
    findings: Vec<Finding>,
}

impl Results {
    /// What is in `json`, all of it checked.
    pub fn parse(json: &[u8]) -> Result<Results, String> {
        if json.len() > MAX_RESULTS {
            return Err(format!("the results have {} bytes; at most {MAX_RESULTS} are taken", json.len()));
        }
        let rows: Vec<Value> = serde_json::from_slice(json).map_err(|e| format!("these are no results of nyx web swarm results --json: {e}"))?;
        let mut all = Vec::new();
        let mut going = 0;
        for (i, row) in rows.into_iter().enumerate() {
            let wrong = |why: String| format!("results[{i}]: {why}");
            match row.get("version").and_then(Value::as_u64) {
                Some(RESULTS) => {}
                Some(v) => return Err(wrong(format!("it has version {v}; this NyX reads version {RESULTS}"))),
                None => return Err(wrong("it has no version, so it is no result of a run".into())),
            }
            let row: Row = serde_json::from_value(row).map_err(|e| wrong(e.to_string()))?;
            debug_assert_eq!(row.version, RESULTS);
            if row.ended_ms.is_none() {
                going += 1;
                continue;
            }
            let attempt = attempt(&row).map_err(wrong)?;
            all.push((attempt, row));
        }
        let Some((one, _)) = all.first() else {
            return Err(if going > 0 { format!("none of its {going} attempts is over yet") } else { "there is no attempt in it".into() });
        };
        if let Some((other, _)) = all.iter().find(|(a, _)| !a.is_of(one.suite.as_deref(), &one.run)) {
            return Err(format!("{} is of another suite than {}: import each of them on its own", other.id(), one.id()));
        }
        all.sort_by(|(a, _), (b, _)| a.order().cmp(&b.order()));
        let mut findings: Vec<Finding> = Vec::new();
        for (attempt, row) in &all {
            for failed in attempt.asserted.iter().filter(|a| !a.passed) {
                let id = finding_id(&attempt.task, &failed.id);
                if !findings.iter().any(|f| f.id == id) {
                    findings.push(finding(id, attempt, row, failed)?);
                }
            }
        }
        Ok(Results { attempts: all.into_iter().map(|(attempt, _)| attempt).collect(), going, findings })
    }

    /// The suite, and the run they are of.
    pub fn of(&self) -> (Option<&str>, &str) {
        self.attempts.first().map_or((None, ""), |a| (a.suite.as_deref(), &a.run))
    }
}

impl Source for Results {
    fn name(&self) -> &str {
        NAME
    }

    fn label(&self) -> String {
        let (suite, run) = self.of();
        limits::cut(&format!("browser tests, {}", suite.unwrap_or(run)), MAX_TITLE).into()
    }

    fn findings(&mut self) -> Vec<Finding> {
        std::mem::take(&mut self.findings)
    }
}

fn attempt(row: &Row) -> Result<Attempt, String> {
    let known = "an older NyX wrote it: write it again with this one";
    let outcome = Outcome::parse(&row.outcome).ok_or_else(|| format!("{:?} is no outcome", row.outcome))?;
    let line = |text: &Option<String>| text.as_deref().map(one_line).filter(|t| !t.is_empty());
    let asserted = |a: &Assertion| Asserted {
        id: a.id.clone(),
        says: a.says.as_deref().map(|s| fits(s, MAX_TEXT)).filter(|s| !s.is_empty()),
        expected: fits(&a.expected, MAX_TEXT),
        actual: fits(&a.actual, MAX_TEXT),
        passed: a.passed,
    };
    let attempt = Attempt {
        run: row.run_id.clone().ok_or_else(|| format!("it has no run_id; {known}"))?,
        began: row.run_began_ms.ok_or_else(|| format!("it has no run_began_ms; {known}"))?,
        task: row.task.clone(),
        attempt: row.attempt,
        worker: line(&row.worker),
        engine: one_line(&row.engine),
        outcome,
        why: row.why.as_deref().map(|w| fits(w, MAX_TEXT)),
        suite: line(&row.suite),
        seed: row.seed,
        viewport: row.asked_viewport,
        build: line(&row.build),
        served: line(&row.served),
        asserted: row.assertions.iter().map(asserted).collect(),
        missing: row.missing.clone(),
        cut: row.interrupted.as_ref().map(|cut| Cut { command: fits(&one_line(&cut.command), MAX_TITLE), sent: cut.sent.clone() }),
        started: row.started_ms,
        ended: row.ended_ms,
        started_at: row.started_at_ms,
        ended_at: row.ended_at_ms,
    }
    .fitted();
    attempt.check()?;
    Ok(attempt)
}

/// The finding `id`: that `failed` in `attempt`, which `row` is.
fn finding(id: String, attempt: &Attempt, row: &Row, failed: &Asserted) -> Result<Finding, String> {
    let says = failed.says.as_deref().map(one_line).unwrap_or_else(|| failed.id.clone());
    let on = attempt.tested().map(|b| format!(" on {b}")).unwrap_or_default();
    let of = attempt.suite.as_deref().map(|s| format!(" of {s}")).unwrap_or_default();
    let mut finding = Finding {
        version: VERSION,
        id,
        sequence: 1,
        // A run does not know how bad that is: who reads it does.
        severity: Severity::Medium,
        category: Category::Correctness,
        confidence: Confidence::Reproduced,
        title: fits(&format!("{}: not so: {says}", attempt.task), MAX_TITLE),
        impact: fits(&format!("The scenario {}{of} does not hold in {}{on}. Its run does not say what that means to a person.", attempt.task, attempt.engine), MAX_TEXT),
        evidence: fits(&evidence(attempt, row, failed), MAX_EVIDENCE),
        reproduce: steps(attempt, row),
        expected: Some(failed.expected.clone()),
        actual: Some(failed.actual.clone()),
        locations: Vec::new(),
        suggestion: None,
    };
    // Each text can fit and all of them not: what shows it is the longest.
    let mut most = MAX_EVIDENCE;
    while most > 1024 && serde_json::to_vec(&finding).map_or(0, |json| json.len()) > MAX_DOCUMENT {
        most /= 2;
        finding.evidence = fits(&finding.evidence, most);
    }
    finding.check()?;
    Ok(finding)
}

/// Where it was seen, and what the attempt kept of it.
fn evidence(a: &Attempt, row: &Row, failed: &Asserted) -> String {
    let size = |(w, h): (u32, u32)| format!("{w} x {h} px");
    let mut lines = vec![format!("{}, by {} in {}", a.id(), a.worker.as_deref().unwrap_or("a helper"), a.engine)];
    lines.push(match (a.build.as_deref(), a.served.as_deref()) {
        (_, Some(served)) if a.elsewhere().is_none() => format!("Build: {served}, as the server says"),
        (Some(build), Some(served)) => format!("Build: {served}, as the server says; the run was to test {build}"),
        (Some(build), None) => format!("Build: {build}, as who planned the run says; the server was not asked"),
        _ => "Build: not said".into(),
    });
    lines.extend(a.suite.as_ref().map(|s| format!("Suite: {s}")));
    lines.extend(a.seed.map(|n| format!("Seed: {n}")));
    lines.extend(row.viewport.or(a.viewport).map(|at| format!("Page: {}", size(at))));
    lines.push(format!("Assertion {}: expected {}, found {}", failed.id, one_line(&failed.expected), one_line(&failed.actual)));
    lines.push(format!("The attempt ended as {}{}", a.outcome.name(), a.why.as_deref().map(|w| format!(": {}", one_line(w))).unwrap_or_default()));
    if let Some(cut) = &row.interrupted {
        lines.push(format!("It was cut off at {} (sent: {}). {} Look what became of that before you do it again.", one_line(&cut.command), cut.sent, one_line(&cut.what)).replace(".  ", ". "));
    }
    for shown in &row.evidence {
        lines.push(match shown {
            Shown::Text { text } => format!("\nIt kept this text:\n{}", text.trim()),
            Shown::Picture { file, viewport } => format!("\nIt kept a picture, for a week: {}{}", one_line(file), viewport.map(|at| format!(" ({})", size(at))).unwrap_or_default()),
        });
    }
    lines.join("\n")
}

/// What makes it happen: what is there before, and each step that was
/// reported. Of too many the first and the last are kept.
fn steps(a: &Attempt, row: &Row) -> Vec<String> {
    let mut before = vec![format!("Have scenario {} on {}, in {}", a.task, a.tested().unwrap_or("the build that is tested"), a.engine)];
    before.extend(a.viewport.map(|(w, h)| format!("a page of {w} x {h} px")));
    before.extend(a.seed.map(|n| format!("data made with seed {n}")));
    before.extend((!row.after.is_empty()).then(|| format!("after {}", row.after.join(", "))));
    before.extend(row.storage.as_ref().map(|s| format!("storage {s}")));
    let shown = |(key, value): (&String, &Value)| format!("{key}={}", value.as_str().map_or_else(|| value.to_string(), one_line));
    before.extend((!row.data.is_empty()).then(|| format!("given {}", row.data.iter().map(shown).collect::<Vec<_>>().join(", "))));
    let all: Vec<&String> = row.steps.iter().filter(|s| !s.trim().is_empty()).collect();
    let mut steps = vec![before.join("; ")];
    let room = MAX_STEPS - 1;
    if all.len() <= room {
        steps.extend(all.into_iter().cloned());
    } else {
        let (first, last) = (room / 2, room - 1 - room / 2);
        steps.extend(all[..first].iter().map(|s| s.to_string()));
        steps.push(format!("({} more steps, which the results of the run have)", all.len() - first - last));
        steps.extend(all[all.len() - last..].iter().map(|s| s.to_string()));
    }
    steps.iter().map(|s| fits(s, MAX_STEP)).collect()
}

/// `text` in at most `max` bytes, without what is no text and without the
/// secret of a handle: results have neither, but this is a file that anybody
/// can have written.
fn fits(text: &str, max: usize) -> String {
    let text: String = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    let text = hide(text.trim());
    if text.len() <= max { text } else { format!("{}…", limits::cut(&text, max - '…'.len_utf8())) }
}

/// `text` on one line, with one space where there were several: how the name of
/// a build is kept.
pub(crate) fn one_line(text: &str) -> String {
    fits(&text.split_whitespace().collect::<Vec<_>>().join(" "), MAX_TEXT)
}

/// `run_7-<24 digits>` and `s_login-<24 digits>` are handles: whoever has one
/// may use what it names. Also one that has something else right before or
/// after it, as when what stood between them was no text.
fn hide(text: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    let mut out = String::with_capacity(text.len());
    for part in text.split_inclusive(|c| !word(c)) {
        let mut rest = part;
        while let Some(at) = rest.find('-') {
            let (name, mark) = rest.split_at(at + 1);
            let digits = mark.bytes().take_while(u8::is_ascii_hexdigit).count();
            out.push_str(name);
            // The name of a task can have a dash too, so all of the word counts.
            rest = if digits >= SECRET && (part.contains("run_") || part.contains("s_")) {
                out.push_str(HIDDEN);
                &mark[SECRET..]
            } else {
                mark
            };
        }
        out.push_str(rest);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// What `nyx web swarm results` wrote of a run of four scenarios: two that
    /// passed, one that failed and one that was too slow.
    pub(crate) const FIRST: &str = include_str!("../tests/swarm/first.json");

    /// The same run once checkout was tried again on what was built since.
    pub(crate) const SECOND: &str = include_str!("../tests/swarm/second.json");

    fn with(change: impl FnOnce(&mut Value)) -> Result<Results, String> {
        let mut json: Value = serde_json::from_str(FIRST).unwrap();
        change(&mut json);
        Results::parse(json.to_string().as_bytes())
    }

    #[test]
    fn each_failed_assertion_is_a_finding_and_nothing_else_is() {
        let mut results = with(|_| {}).unwrap();
        let ended: Vec<_> = results.attempts.iter().map(|a| (a.task.as_str(), a.outcome.name())).collect();
        assert_eq!(ended, [("login", "passed"), ("layout", "passed"), ("checkout", "failed"), ("search", "timed-out")]);
        assert_eq!((results.of(), results.label().as_str(), results.going), ((Some("shop-demo"), "run_1.3f9ab2c4d5e6"), "browser tests, shop-demo", 0));
        let findings = results.findings();
        assert!(results.findings().is_empty(), "since the last call");
        let [f] = &findings[..] else { panic!("{findings:#?}") };
        assert_eq!((f.id.as_str(), f.title.as_str()), ("checkout.single-order", "checkout: not so: Two clicks make one order"));
        assert_eq!((f.expected.as_deref(), f.actual.as_deref()), (Some("order_count = 1"), Some("order_count = 2")));
        assert_eq!((f.confidence, f.locations.len(), &f.suggestion), (Confidence::Reproduced, 0, &None), "no run knows the code");
        for has in [
            "attempt 1 at checkout in run_1.3f9ab2c4d5e6, by w3 in webkit",
            "Build: shop-1, as the server says",
            "Seed: 47",
            "Page: 1280 x 760 px",
            "Assertion single-order: expected order_count = 1, found order_count = 2",
            "POST api/orders 200\nPOST api/orders 200",
            "/checkout-1-1.png (1280 x 760 px)",
        ] {
            assert!(f.evidence.contains(has), "{has}: {}", f.evidence);
        }
        assert_eq!(f.reproduce[0], "Have scenario checkout on shop-1, in webkit; data made with seed 47; storage isolated; given user=grace, access-code=•••");
        assert_eq!(f.reproduce[1..], ["Signed in as grace", "Clicked Place order twice before the first reply"]);
    }

    #[test]
    fn the_same_words_of_two_assertions_are_two_findings_and_a_second_attempt_is_none() {
        let results = with(|v| {
            let mut second = v[2].clone();
            second["attempt"] = 2.into();
            second["assertions"][0]["actual"] = "order_count = 3".into();
            v.as_array_mut().unwrap().push(second);
            v[0]["assertions"][0]["passed"] = false.into();
            v[1]["assertions"][0]["passed"] = false.into();
            for i in [0, 1] {
                v[i]["assertions"][0]["expected"] = "yes".into();
                v[i]["assertions"][0]["actual"] = "no".into();
            }
        });
        let mut results = results.unwrap();
        let ids: Vec<_> = results.findings().into_iter().map(|f| (f.id, f.actual.unwrap())).collect();
        assert_eq!(ids, [("login.account".to_string(), "no".to_string()), ("layout.footer".into(), "no".into()), ("checkout.single-order".into(), "order_count = 2".into())]);
        assert_eq!(results.attempts.len(), 5);
    }

    #[test]
    fn what_went_on_is_left_out_and_counted() {
        let results = with(|v| (v[3]["outcome"], v[3]["ended_ms"]) = ("running".into(), Value::Null)).unwrap();
        assert_eq!((results.attempts.len(), results.going), (3, 1));
        let none = with(|v| v.as_array_mut().unwrap().iter_mut().for_each(|a| a["ended_ms"] = Value::Null));
        assert_eq!(none.unwrap_err(), "none of its 4 attempts is over yet");
    }

    /// The times on the clock of the day say which came first; the results of an
    /// older NyX have none, and are read as they were.
    #[test]
    fn what_came_first_is_told_by_the_clock_of_the_day_where_results_have_it() {
        let order = |change: fn(&mut Value)| with(change).unwrap().attempts.iter().map(|a| a.task.clone()).collect::<Vec<_>>();
        // The Mac slept for an hour before the first of them had its page.
        let slept: fn(&mut Value) = |v| (v[0]["started_at_ms"], v[0]["ended_at_ms"]) = (1_798_297_201_000_u64.into(), 1_798_297_209_000_u64.into());
        assert_eq!(order(slept), ["layout", "checkout", "search", "login"]);
        let old: fn(&mut Value) = |v| v.as_array_mut().unwrap().iter_mut().for_each(|a| ["started_at_ms", "ended_at_ms"].iter().for_each(|new| drop(a.as_object_mut().unwrap().remove(*new).unwrap())));
        assert_eq!(order(old), ["login", "layout", "checkout", "search"]);
    }

    #[test]
    fn what_is_no_result_is_refused_and_a_field_that_is_new_is_not() {
        assert!(with(|v| v[0]["later"] = "field".into()).is_ok());
        for (change, why) in [
            ((|v| v[1]["version"] = 2.into()) as fn(&mut Value), "results[1]: it has version 2; this NyX reads version 1"),
            (|v| *v = serde_json::json!([{"id": "a"}]), "results[0]: it has no version"),
            (|v| *v = serde_json::json!({"ok": false}), "these are no results"),
            (|v| *v = serde_json::json!([]), "there is no attempt in it"),
            (|v| v[0]["run_id"] = Value::Null, "results[0]: it has no run_id; an older NyX wrote it"),
            (|v| v[0]["outcome"] = "fine".into(), "results[0]: \"fine\" is no outcome"),
            (|v| v[0]["task"] = "Log in".into(), "results[0]: task is up to 32"),
            (|v| v[3]["suite"] = "other".into(), "is of another suite than"),
        ] {
            let said = with(change).unwrap_err();
            assert!(said.contains(why), "{why}: {said}");
        }
    }

    #[test]
    fn no_handle_and_nothing_that_drives_a_terminal_gets_in() {
        let (session, run) = ("s_check-out-0123456789abcdef01234567", "run_1-89abcdef0123456789abcdef");
        let mut results = with(|v| {
            let said = format!("\u{1b}[2J{session} {run}, and s_checkout-short");
            v[2]["evidence"][0]["text"] = said.clone().into();
            v[2]["steps"][0] = said.clone().into();
            v[2]["why"] = said.clone().into();
            v[2]["build"] = said.clone().into();
            v[2]["data"]["url"] = said.clone().into();
            for part in ["says", "expected", "actual"] {
                v[2]["assertions"][0][part] = said.clone().into();
            }
        })
        .unwrap();
        let text = serde_json::to_string(&(&results.attempts, results.clone().findings())).unwrap();
        for secret in ["0123456789abcdef01234567", "89abcdef0123456789abcdef", "\\u001b"] {
            assert!(!text.contains(secret), "{text}");
        }
        assert!(results.findings()[0].evidence.contains("[2Js_check-out-••• run_1-•••, and s_checkout-short"));
    }

    #[test]
    fn however_much_was_reported_it_is_a_finding_that_nyx_takes() {
        let mut results = with(|v| {
            let one = v[2]["evidence"][0].clone();
            v[2]["evidence"] = vec![one; 20].into();
            v[2]["evidence"].as_array_mut().unwrap().iter_mut().enumerate().for_each(|(i, e)| e["text"] = format!("{i} {}", "\"\n".repeat(4000)).into());
            v[2]["steps"] = (0..100).map(|i| format!("step {i} {}", "é".repeat(290))).collect::<Vec<_>>().into();
            (v[2]["assertions"][0]["expected"], v[2]["assertions"][0]["actual"]) = ("語".repeat(1000).into(), "\"".repeat(1000).into());
        })
        .unwrap();
        let f = &results.findings()[0];
        f.check().unwrap();
        assert_eq!(f.reproduce.len(), MAX_STEPS);
        assert!(f.reproduce[1].starts_with("step 0 ") && f.reproduce[10].starts_with("(82 more steps") && f.reproduce[19].starts_with("step 99 "), "{:?}", f.reproduce);
        assert!(f.evidence.starts_with("attempt 1 at checkout") && f.evidence.ends_with('…'));
    }
}
