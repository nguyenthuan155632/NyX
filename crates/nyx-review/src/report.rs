//! What a review has to say of the browser tests it keeps: how each scenario
//! stands, how often it was tried, what is still to be looked at, and which
//! repairs were seen to hold. Scenarios and attempts are counted apart: one
//! that failed and then passed is one scenario and two attempts, and the first
//! of them still failed. All of it is read from the review, so it is the same
//! without a browser, without the NyX that ran the tests, and in a file.

use std::fmt::Write;

use serde_json::{Value, json};

use crate::attempt::{Attempt, Outcome};
use crate::item::Item;
use crate::proof::Check;
use crate::review::Review;
use crate::standing::{self, Status};

/// Of the form of the JSON. A field that is added does not change it.
const VERSION: u32 = 1;

/// How a scenario stands, by its last attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    Passed,
    Failed,
    /// Nothing is known of it: it was blocked, too slow, cancelled, ended
    /// early, or ran on another build than it was to test.
    Incomplete,
}

impl Stands {
    pub fn name(self) -> &'static str {
        match self {
            Stands::Passed => "passed",
            Stands::Failed => "failed",
            Stands::Incomplete => "incomplete",
        }
    }
}

/// A scenario in one engine, with one seed and one size of the page.
#[derive(Clone, Debug)]
pub struct Scenario<'a> {
    pub stands: Stands,
    /// The first one first; never empty.
    pub attempts: Vec<&'a Attempt>,
}

impl<'a> Scenario<'a> {
    pub fn last(&self) -> &'a Attempt {
        self.attempts[self.attempts.len() - 1]
    }

    /// Whether it failed last and no assertion says so, so that no finding has
    /// it.
    fn failed_unsaid(&self) -> bool {
        self.stands == Stands::Failed && self.last().failed_unsaid()
    }

    /// Why nothing is known of it, or what failed when nothing else says that.
    fn why(&self) -> Option<String> {
        let last = self.last();
        if let Some((build, served)) = last.elsewhere() {
            return Some(format!("it was to test {build}, and the server said that it serves {served}"));
        }
        let cut = last.cut.as_ref().map(|c| format!("; cut off at {} (sent: {})", c.command, c.sent)).unwrap_or_default();
        let missing = if last.missing.is_empty() { String::new() } else { format!("; not reported: {}", last.missing.join(", ")) };
        (self.stands == Stands::Incomplete || self.failed_unsaid()).then(|| format!("{}{}{cut}{missing}", last.outcome.name(), last.why.as_deref().map(|w| format!(": {w}")).unwrap_or_default()))
    }
}

fn stands(a: &Attempt) -> Stands {
    match a.outcome {
        _ if a.elsewhere().is_some() => Stands::Incomplete,
        Outcome::Passed => Stands::Passed,
        Outcome::Failed => Stands::Failed,
        _ => Stands::Incomplete,
    }
}

/// How a finding stands to what was tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    /// It was looked at again, and is gone.
    Verified,
    /// Somebody says that it is gone, and nothing shows it: nobody looked again,
    /// or, of what a run found, no attempt did.
    Unproven,
    Unresolved,
    /// The person wants nothing done about it.
    Dismissed,
}

impl Fix {
    pub fn name(self) -> &'static str {
        match self {
            Fix::Verified => "verified",
            Fix::Unproven => "unproven",
            Fix::Unresolved => "unresolved",
            Fix::Dismissed => "dismissed",
        }
    }

    /// `of_run`: it is what a run found.
    fn of(item: &Item, of_run: bool) -> Fix {
        match (item.status(), item.verification.as_ref()) {
            (Status::Dismissed, _) => Fix::Dismissed,
            (_, Some(v)) if v.passed => if of_run && v.attempt.is_none() { Fix::Unproven } else { Fix::Verified },
            (Status::Resolved, None) => Fix::Unproven,
            _ => Fix::Unresolved,
        }
    }
}

/// How much sooner a run was done than the same tests one after the other.
#[derive(Clone, Debug, PartialEq)]
pub struct Speedup {
    pub run: String,
    pub run_ms: u64,
    pub baseline: String,
    pub baseline_ms: u64,
}

impl Speedup {
    pub fn times(&self) -> f64 {
        self.baseline_ms as f64 / self.run_ms.max(1) as f64
    }
}

/// See the module.
#[derive(Clone, Debug)]
pub struct Report<'a> {
    review: &'a Review,
    /// In the order they were first tried.
    pub scenarios: Vec<Scenario<'a>>,
    pub attempts: usize,
    /// How much sooner, or why that cannot be told; `None` when nobody asked.
    pub speedup: Option<Result<Speedup, String>>,
}

impl<'a> Report<'a> {
    /// The report of `review`. `baseline`: the attempts of a run that did the
    /// same one after the other.
    pub fn new(review: &'a Review, baseline: Option<&[Attempt]>) -> Report<'a> {
        let tried = review.tried();
        let mut scenarios: Vec<Scenario> = Vec::new();
        for a in &tried {
            match scenarios.iter_mut().find(|s| s.last().is_like(a)) {
                Some(s) => s.attempts.push(a),
                None => scenarios.push(Scenario { stands: Stands::Incomplete, attempts: vec![a] }),
            }
        }
        scenarios.iter_mut().for_each(|s| s.stands = stands(s.last()));
        Report { review, scenarios, attempts: tried.len(), speedup: baseline.map(|b| speedup(&tried, b)) }
    }

    /// How many scenarios stand so.
    pub fn count(&self, stands: Stands) -> usize {
        self.scenarios.iter().filter(|s| s.stands == stands).count()
    }

    /// How many of those that failed no finding tells of.
    fn unsaid(&self) -> usize {
        self.scenarios.iter().filter(|s| s.failed_unsaid()).count()
    }

    fn outcomes(&self) -> impl Iterator<Item = (Outcome, usize)> {
        let count = |o| self.scenarios.iter().flat_map(|s| &s.attempts).filter(|a| a.outcome == o).count();
        Outcome::ALL.into_iter().map(move |o| (o, count(o)))
    }

    /// For how many ms at least one attempt went on, and how many ms all of
    /// them took together. What somebody did between them is in neither.
    fn time(&self) -> (u64, u64) {
        let mut spans: Vec<(u64, u64)> = self.scenarios.iter().flat_map(|s| &s.attempts).filter_map(|a| span(a)).collect();
        spans.sort_unstable();
        let (mut going, mut until) = (0, 0);
        for &(from, to) in &spans {
            going += to.saturating_sub(from.max(until));
            until = until.max(to);
        }
        (going, spans.iter().map(|(from, to)| to - from).sum())
    }

    /// Of the assertions of the last attempts: how many hold, how many do not,
    /// and how many were not reported.
    fn coverage(&self) -> (usize, usize, usize) {
        let mut all = (0, 0, 0);
        for a in self.scenarios.iter().map(Scenario::last) {
            let mut ids: Vec<&str> = a.asserted.iter().map(|s| s.id.as_str()).collect();
            ids.sort_unstable();
            ids.dedup();
            let held = ids.iter().filter(|id| a.verdict(id) == Some(true)).count();
            all = (all.0 + held, all.1 + ids.len() - held, all.2 + a.missing.len());
        }
        all
    }

    fn findings(&self) -> impl Iterator<Item = (&'a Item, Fix, Option<Check<'a>>)> {
        let review = self.review;
        review.items.iter().map(move |item| {
            let check = review.check_of(item);
            (&**item, Fix::of(item, check.is_some()), check)
        })
    }

    /// What is still to be looked at: the scenarios of which nothing is known,
    /// those that failed, and the findings that are not seen to be gone. A
    /// scenario whose failures are all findings that are named here, or that
    /// the person dismissed, is not named beside them.
    fn left(&self) -> Vec<&'a str> {
        let findings: Vec<_> = self.findings().collect();
        let open = |fix: Fix| matches!(fix, Fix::Unresolved | Fix::Unproven);
        let told = |task: &str, assertion: &str| findings.iter().any(|(_, fix, check)| (open(*fix) || *fix == Fix::Dismissed) && check.as_ref().is_some_and(|c| c.task == task && c.assertion == assertion));
        let is_left = |s: &&Scenario| {
            let last = s.last();
            let failed: Vec<&str> = last.asserted.iter().filter(|a| !a.passed).map(|a| a.id.as_str()).collect();
            s.stands == Stands::Incomplete || (s.stands == Stands::Failed && (s.failed_unsaid() || !failed.iter().all(|id| told(&last.task, id))))
        };
        let scenarios = self.scenarios.iter().filter(is_left).map(|s| s.last().task.as_str());
        scenarios.chain(findings.iter().filter(|(_, fix, _)| open(*fix)).map(|(item, ..)| item.finding.id.as_str())).collect()
    }

    /// The attempts in which what `check` is of failed.
    fn seen(&self, check: &Check) -> Vec<&'a Attempt> {
        self.review.tried().into_iter().filter(|a| a.task == check.task && a.verdict(check.assertion) == Some(false)).collect()
    }

    pub fn json(&self) -> Value {
        let id = |a: &Attempt| json!({ "run": a.run, "task": a.task, "attempt": a.attempt });
        let attempt = |a: &&Attempt| {
            json!({
                "run": a.run, "attempt": a.attempt, "worker": a.worker, "outcome": a.outcome.name(), "why": a.why,
                "build": a.build, "served": a.served, "elapsed_ms": span(a).map(|(from, to)| to - from),
            })
        };
        let scenario = |s: &Scenario| {
            let last = s.last();
            json!({
                "task": last.task, "engine": last.engine, "seed": last.seed, "viewport": last.viewport,
                "state": s.stands.name(), "why": s.why(), "build": last.tested(), "missing": last.missing,
                "interrupted": last.cut, "attempts": s.attempts.iter().map(attempt).collect::<Vec<_>>(),
            })
        };
        let finding = |(item, fix, check): (&Item, Fix, Option<Check>)| {
            let v = item.verification.as_ref();
            json!({
                "ref": self.review.reference(item), "title": item.finding.title, "state": fix.name(), "status": item.status().name(),
                "verification": standing::verified(v), "verified_by": v.and_then(|v| v.attempt.as_ref()), "verification_note": v.and_then(|v| v.note.as_ref()),
                "assertion_id": check.as_ref().map(|c| c.assertion), "first": check.as_ref().map(|c| id(c.first)),
                "seen_in": check.as_ref().map(|c| self.seen(c).into_iter().map(id).collect::<Vec<_>>()),
            })
        };
        let (held, failed, missing) = self.coverage();
        let (going, work) = self.time();
        let outcomes: serde_json::Map<String, Value> = self.outcomes().map(|(o, n)| (o.name().into(), json!(n))).collect();
        let findings: Vec<_> = self.findings().collect();
        let of = |fix: Fix| findings.iter().filter(|(_, f, _)| *f == fix).count();
        json!({
            "version": VERSION,
            "review": self.review.id,
            "suite": self.scenarios.first().and_then(|s| s.last().suite.as_ref()),
            "scenarios": { "total": self.scenarios.len(), "passed": self.count(Stands::Passed), "failed": self.count(Stands::Failed), "incomplete": self.count(Stands::Incomplete), "failed_without_finding": self.unsaid() },
            "attempts": { "total": self.attempts, "outcomes": outcomes },
            "assertions": { "total": held + failed + missing, "passed": held, "failed": failed, "missing": missing },
            "findings": { "total": findings.len(), "verified": of(Fix::Verified), "unproven": of(Fix::Unproven), "unresolved": of(Fix::Unresolved), "dismissed": of(Fix::Dismissed) },
            "elapsed_ms": going,
            "work_ms": work,
            "speedup": self.speedup.as_ref().and_then(|s| s.as_ref().ok()).map(|s| json!({ "times": (s.times() * 100.0).round() / 100.0, "run": s.run, "run_ms": s.run_ms, "baseline": s.baseline, "baseline_ms": s.baseline_ms })),
            "speedup_why": self.speedup.as_ref().and_then(|s| s.as_ref().err()),
            "each_scenario": self.scenarios.iter().map(scenario).collect::<Vec<_>>(),
            "each_finding": findings.into_iter().map(finding).collect::<Vec<_>>(),
        })
    }

    /// A few lines to read, then one for each scenario and each finding, its
    /// columns split by tabs.
    pub fn text(&self) -> String {
        let told = |all: &[(&str, usize)]| all.iter().filter(|(_, n)| *n > 0).map(|(what, n)| format!("{n} {what}")).collect::<Vec<_>>().join(", ");
        let several = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
        let states = [Stands::Passed, Stands::Failed, Stands::Incomplete].map(|s| (s.name(), self.count(s)));
        let outcomes: Vec<_> = self.outcomes().map(|(o, n)| (o.name(), n)).collect();
        let mut t = format!("{}  {}\n", self.review.id, self.review.title);
        if self.attempts == 0 {
            return t + "no browser test was tried for it";
        }
        let _ = writeln!(t, "{}: {}", several(self.scenarios.len(), "scenario"), told(&states));
        let _ = writeln!(t, "{}: {}", several(self.attempts, "attempt"), told(&outcomes));
        let (held, failed, missing) = self.coverage();
        let _ = writeln!(t, "{} to report: {}", several(held + failed + missing, "assertion"), told(&[("hold", held), ("do not", failed), ("not reported", missing)]));
        if self.unsaid() > 0 {
            let _ = writeln!(t, "{} failed without a finding: the report of what failed was not taken", several(self.unsaid(), "scenario"));
        }
        let (going, work) = self.time();
        let _ = writeln!(t, "{} with a test going, {} of tests in all", seconds(going), seconds(work));
        match &self.speedup {
            None => {}
            Some(Ok(s)) => _ = writeln!(t, "{:.1} times as fast as one after the other ({} in {}, {} in {})", s.times(), seconds(s.run_ms), s.run, seconds(s.baseline_ms), s.baseline),
            Some(Err(why)) => _ = writeln!(t, "how much sooner that is than one after the other cannot be told: {why}"),
        }
        for s in &self.scenarios {
            let last = s.last();
            let _ = write!(t, "\nscenario\t{}\t{}\t{}\t{}\t{}", last.task, s.stands.name(), last.engine, last.tested().unwrap_or("-"), several(s.attempts.len(), "attempt"));
            if let Some(why) = s.why() {
                let _ = write!(t, "\t{}", why.split_whitespace().collect::<Vec<_>>().join(" "));
            }
        }
        for (item, fix, check) in self.findings() {
            let _ = write!(t, "\nfinding\t{}\t{}\t{}", self.review.reference(item), fix.name(), item.finding.title);
            if let Some(check) = check {
                let _ = write!(t, "\tfirst in {}", check.first.id());
            }
        }
        let left = self.left();
        let _ = write!(t, "\n\n{}", if left.is_empty() { "nothing is left to look at".into() } else { format!("still to look at: {}", left.join(", ")) });
        t
    }
}

fn seconds(ms: u64) -> String {
    format!("{:.1} s", ms as f64 / 1000.0)
}

/// When `a` had its page, without the time that the Mac slept: how long it took,
/// and how far it is from others of its run. Which of two runs came first
/// [`Attempt::order`] says.
fn span(a: &Attempt) -> Option<(u64, u64)> {
    let (from, to) = a.started.zip(a.ended)?;
    Some((a.began.saturating_add(from), a.began.saturating_add(to)))
}

/// How much sooner the last run among `tried` that is like `baseline` was
/// done. That is only told of the same work: the same suite and seed, on the
/// same build, the same scenarios with the same outcome, each tried once, and
/// one after the other in the baseline.
fn speedup(tried: &[&Attempt], baseline: &[Attempt]) -> Result<Speedup, String> {
    let once = |of: Vec<&Attempt>| -> Vec<Attempt> { of.into_iter().filter(|a| a.attempt == 1).cloned().collect() };
    let base = once(baseline.iter().collect());
    let Some(one) = base.first() else { return Err("the baseline has no attempt".into()) };
    if base.iter().any(|a| a.run != one.run) {
        return Err("the baseline is of several runs".into());
    }
    let whole = |of: &[Attempt]| -> Option<u64> {
        let spans = of.iter().map(span).collect::<Option<Vec<_>>>()?;
        Some(spans.iter().map(|s| s.1).max()? - spans.iter().map(|s| s.0).min()?)
    };
    let mut spans: Vec<_> = base.iter().filter_map(span).collect();
    spans.sort_unstable();
    if spans.windows(2).any(|w| w[1].0 < w[0].1) {
        return Err(format!("in {} several tests went on at once, so it is no baseline", one.run));
    }
    let mut runs: Vec<&str> = Vec::new();
    for a in tried.iter().rev() {
        if !runs.contains(&a.run.as_str()) && a.run != one.run {
            runs.push(&a.run);
        }
    }
    let mut why = "this review has no other run than the baseline".to_string();
    for run in runs {
        let mine = once(tried.iter().copied().filter(|a| a.run == run).collect());
        let same = |a: &Attempt, b: &Attempt| a.is_like(b) && a.suite == b.suite && a.tested() == b.tested() && a.outcome == b.outcome;
        if mine.len() != base.len() || !mine.iter().all(|a| base.iter().any(|b| same(a, b))) {
            why = format!("{} did not do the same as {run}: other scenarios, another build, engine or seed, or another outcome", one.run);
            continue;
        }
        let (Some(run_ms), Some(baseline_ms)) = (whole(&mine), whole(&base)) else {
            why = format!("not every scenario of {run} and {} got a page", one.run);
            continue;
        };
        return Ok(Speedup { run: run.into(), run_ms, baseline: one.run.clone(), baseline_ms });
    }
    Err(why)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::{ME, new};
    use crate::swarm::Results;
    use crate::swarm::tests::{FIRST, SECOND};
    use crate::{NewReview, Origin, ReviewId, Source, Store};

    /// Give `store` what `json` has, as `nyx review import --from swarm` does.
    fn import(store: &mut Store, id: &ReviewId, json: &str) -> usize {
        let mut results = Results::parse(json.as_bytes()).unwrap();
        for a in results.attempts.clone() {
            store.attempt(ME, id, a).unwrap();
        }
        let have: Vec<String> = store.get(id).unwrap().items.iter().map(|i| i.finding.id.clone()).collect();
        let fresh: Vec<_> = results.findings().into_iter().filter(|f| !have.contains(&f.id)).collect();
        let n = fresh.len();
        fresh.into_iter().for_each(|f| _ = store.publish(ME, id, f, Vec::new()).unwrap());
        n
    }

    fn started() -> (Store, ReviewId) {
        let mut store = Store::default();
        let id = store.start(ME, NewReview { origin: Origin::Run("browser tests, shop-demo".into()), ..new() }).unwrap();
        (store, id)
    }

    fn counts(report: &Report) -> [usize; 5] {
        [report.scenarios.len(), report.attempts, report.count(Stands::Passed), report.count(Stands::Failed), report.count(Stands::Incomplete)]
    }

    /// The demonstration of the guide, by its files alone.
    #[test]
    fn a_failure_is_found_repaired_and_seen_to_be_gone() {
        let (mut store, id) = started();
        assert_eq!(import(&mut store, &id, FIRST), 1);
        let review = store.get(&id).unwrap().clone();
        let report = Report::new(&review, None);
        assert_eq!(counts(&report), [4, 4, 2, 1, 1]);
        assert_eq!(
            report.text(),
            "r_1  Checkout review\n\
             4 scenarios: 2 passed, 1 failed, 1 incomplete\n\
             4 attempts: 2 passed, 1 failed, 1 timed-out\n\
             4 assertions to report: 2 hold, 1 do not, 1 not reported\n\
             13.0 s with a test going, 37.0 s of tests in all\n\
             \nscenario\tlogin\tpassed\twebkit\tshop-1\t1 attempt\
             \nscenario\tlayout\tpassed\twebkit\tshop-1\t1 attempt\
             \nscenario\tcheckout\tfailed\twebkit\tshop-1\t1 attempt\
             \nscenario\tsearch\tincomplete\twebkit\tshop-1\t1 attempt\ttimed-out: its 5 s are over; cut off at open http://127.0.0.1:8123/search/ (sent: yes); not reported: found\
             \nfinding\tcheckout.single-order\tunresolved\tcheckout: not so: Two clicks make one order\tfirst in attempt 1 at checkout in run_1.3f9ab2c4d5e6\n\
             \nstill to look at: search, checkout.single-order"
        );

        // The same again changes nothing, and with a second attempt that is all that is new.
        assert_eq!((import(&mut store, &id, FIRST), import(&mut store, &id, SECOND)), (0, 0));
        assert_eq!(store.get(&id).unwrap().items.len(), 1);
        store.prove(ME, &id, "checkout.single-order", "shop-2").unwrap();
        let review = store.get(&id).unwrap().clone();
        let report = Report::new(&review, None);
        assert_eq!(counts(&report), [4, 5, 3, 0, 1]);
        let json = report.json();
        assert_eq!((&json["findings"]["verified"], &json["findings"]["unresolved"]), (&json!(1), &json!(0)));
        assert_eq!(json["each_finding"][0]["verified_by"], json!({ "run": "run_1.3f9ab2c4d5e6", "task": "checkout", "attempt": 2 }));
        assert_eq!(json["each_finding"][0]["seen_in"], json!([{ "run": "run_1.3f9ab2c4d5e6", "task": "checkout", "attempt": 1 }]));
        let checkout = &json["each_scenario"][2];
        assert_eq!((&checkout["attempts"][0]["outcome"], &checkout["attempts"][1]["outcome"]), (&json!("failed"), &json!("passed")), "the first one still failed");
        assert_eq!((&json["elapsed_ms"], &json["work_ms"]), (&json!(24900), &json!(48870)), "without what was between the two");
        assert!(report.text().ends_with("\n\nstill to look at: search"), "{}", report.text());
    }

    /// Whoever says so, what a run found is gone when a run did not find it.
    #[test]
    fn what_is_only_said_is_told_apart_from_what_was_seen() {
        let (mut store, id) = started();
        import(&mut store, &id, FIRST);
        store.stand(ME, &id, "checkout.single-order", (Status::Resolved, None, None)).unwrap();
        let fix = |store: &Store| Report::new(store.get(&id).unwrap(), None).json()["each_finding"][0]["state"].as_str().unwrap().to_string();
        assert_eq!(fix(&store), "unproven");
        store.verify(ME, &id, "checkout.single-order", (true, None)).unwrap();
        assert_eq!(fix(&store), "unproven");
        import(&mut store, &id, SECOND);
        store.prove(ME, &id, "checkout.single-order", "shop-2").unwrap();
        assert_eq!(fix(&store), "verified");
        let finding = [crate::FindingId::new(0, "checkout.single-order")];
        store.say(&id, &finding, Status::Dismissed, None).unwrap();
        assert_eq!(fix(&store), "dismissed");
    }

    #[test]
    fn one_that_ran_on_another_build_than_it_was_to_says_nothing() {
        let (mut store, id) = started();
        import(&mut store, &id, &SECOND.replacen("\"served\": \"shop-2\"", "\"served\": \"shop-1\"", 1));
        let review = store.get(&id).unwrap();
        let report = Report::new(review, None);
        assert_eq!(counts(&report), [4, 5, 2, 0, 2]);
        assert!(report.text().contains("\nscenario\tcheckout\tincomplete\twebkit\tshop-1\t2 attempts\tit was to test shop-2, and the server said that it serves shop-1"));
        assert!(store.prove(ME, &id, "checkout.single-order", "shop-2").unwrap_err().to_string().contains("the server said that it serves shop-1"));
    }

    #[test]
    fn how_much_sooner_is_told_only_of_the_same_work() {
        let (mut store, id) = started();
        import(&mut store, &id, SECOND);
        let review = store.get(&id).unwrap();
        // The same four, one after the other in another run.
        let mut at = 0;
        let mut base: Vec<Attempt> = review.tried().into_iter().filter(|a| a.attempt == 1).cloned().collect();
        for a in &mut base {
            let took = a.ended.unwrap() - a.started.unwrap();
            (a.run, a.started, a.ended) = ("run_2.00".into(), Some(at), Some(at + took));
            at += took;
        }
        let told = |base: &[Attempt]| Report::new(review, Some(base)).speedup.unwrap();
        let s = told(&base).unwrap();
        assert_eq!((s.run_ms, s.baseline_ms, s.run.as_str(), s.baseline.as_str()), (13_000, 36_970, "run_1.3f9ab2c4d5e6", "run_2.00"));
        assert!(Report::new(review, Some(&base)).text().contains("\n2.8 times as fast as one after the other (13.0 s in run_1.3f9ab2c4d5e6, 37.0 s in run_2.00)\n"));
        let not = |change: &dyn Fn(&mut Vec<Attempt>)| {
            let mut base = base.clone();
            change(&mut base);
            told(&base).unwrap_err()
        };
        assert!(not(&|b| b[1].started = Some(10)).contains("several tests went on at once"));
        assert!(not(&|b| b[0].engine = "chrome".into()).contains("did not do the same"));
        assert!(not(&|b| _ = b.pop()).contains("did not do the same"));
        assert!(not(&|b| b[2].served = Some("shop-9".into())).contains("did not do the same"));
        assert!(not(&|b| b[2].outcome = Outcome::Passed).contains("another outcome"));
        assert!(not(&|b| b.iter_mut().for_each(|a| a.run = "run_1.3f9ab2c4d5e6".into())).contains("no other run"));
        assert_eq!(not(&|b| b.clear()), "the baseline has no attempt");
        assert!(Report::new(review, None).json()["speedup"].is_null());
    }

    /// A report of a failure that NyX did not take: there is no assertion to
    /// make a finding of, and it is no pass.
    #[test]
    fn a_failure_that_no_finding_has_is_counted_apart() {
        let (mut store, id) = started();
        let mut rows: Vec<Value> = serde_json::from_str(FIRST).unwrap();
        let why = "single-order: a report that it failed was not taken: no more go";
        (rows[2]["why"], rows[2]["assertions"][0]["passed"]) = (why.into(), true.into());
        assert_eq!(import(&mut store, &id, &Value::from(rows).to_string()), 0);
        let report = Report::new(store.get(&id).unwrap(), None);
        assert_eq!(counts(&report), [4, 4, 2, 1, 1]);
        let (text, json) = (report.text(), report.json());
        assert!(text.contains("\n1 scenario failed without a finding: the report of what failed was not taken\n"), "{text}");
        assert!(text.contains(&format!("\nscenario\tcheckout\tfailed\twebkit\tshop-1\t1 attempt\tfailed: {why}\n")), "{text}");
        assert!(text.ends_with("still to look at: checkout, search"), "{text}");
        assert_eq!((&json["scenarios"]["failed_without_finding"], &json["each_scenario"][2]["why"]), (&json!(1), &json!(format!("failed: {why}"))));
    }

    /// The build it was found on fails still when it is tried after the repair:
    /// the finding is gone, and the scenario stands as failed.
    #[test]
    fn a_scenario_that_failed_last_is_left_to_look_at() {
        let (mut store, id) = started();
        import(&mut store, &id, SECOND);
        store.prove(ME, &id, "checkout.single-order", "shop-2").unwrap();
        let mut last = store.get(&id).unwrap().tried().into_iter().find(|a| a.task == "checkout").unwrap().clone();
        (last.attempt, last.started, last.ended) = (3, Some(700_000), Some(710_000));
        (last.started_at, last.ended_at) = (Some(last.began + 700_000), Some(last.began + 710_000));
        assert_eq!(store.attempt(ME, &id, last).unwrap().1, []);
        let told = |store: &Store| Report::new(store.get(&id).unwrap(), None).text();
        assert!(told(&store).contains("\nscenario\tcheckout\tfailed") && told(&store).contains("\nfinding\tcheckout.single-order\tverified"), "{}", told(&store));
        assert!(told(&store).ends_with("\n\nstill to look at: checkout, search"), "{}", told(&store));
        store.say(&id, &[crate::FindingId::new(0, "checkout.single-order")], Status::Dismissed, None).unwrap();
        assert!(told(&store).ends_with("\n\nstill to look at: search"), "{}", told(&store));
    }

    #[test]
    fn a_review_without_tests_says_so() {
        let (store, id) = started();
        let report = Report::new(store.get(&id).unwrap(), None);
        assert_eq!((counts(&report), report.text().as_str()), ([0; 5], "r_1  Checkout review\nno browser test was tried for it"));
    }
}
