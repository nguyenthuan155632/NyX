//! Whether what a run of browser tests found is gone, by what ran since. A
//! check has passed only when the very assertion that failed was tried again,
//! in the same engine, with the same seed and the same size of the page, on
//! the build that is asked about, and held. An assertion that is another, was
//! skipped or timed out, a build that is an older one, or a result that is not
//! there leaves the finding as it was, and says why.
//!
//! What one attempt shows is told in one place ([`Check::fails`],
//! [`Check::shows`]), for whoever asks about a build, for what comes in later
//! and may open a finding again, and for a file that says what was checked. A
//! build on which it failed once has not got the repair: that it holds there
//! another time proves nothing, and that it fails there another time is
//! nothing new.

use std::fmt::Write;

use crate::attempt::{Asserted, Attempt, Outcome};
use crate::item::Item;
use crate::limits::{self, MAX_NOTE};
use crate::review::Review;
use crate::standing::Verification;

/// What a finding of a run is of.
#[derive(Clone, Debug)]
pub struct Check<'a> {
    pub task: &'a str,
    pub assertion: &'a str,
    /// The attempt in which it failed first.
    pub first: &'a Attempt,
    /// All attempts at the scenario, the first one first.
    tried: Vec<&'a Attempt>,
}

/// What the attempts say of a finding on one build.
#[derive(Clone, Debug)]
pub enum Proof<'a> {
    Passed(&'a Attempt),
    Failed(&'a Attempt),
    /// They do not say, and why.
    Incomplete(String),
}

impl Review {
    /// Its attempts, the first one first.
    pub fn tried(&self) -> Vec<&Attempt> {
        let mut all: Vec<&Attempt> = self.attempts.iter().map(|a| a.as_ref()).collect();
        all.sort_by_key(|a| a.order());
        all
    }

    /// Which assertion `item` is the failure of, when it is of a run.
    pub fn check_of<'a>(&'a self, item: &'a Item) -> Option<Check<'a>> {
        Check::of(item, self.attempts.iter().map(|a| a.as_ref()))
    }

    /// What the attempts say of `item` on `build`; `None` when it is not of a
    /// run.
    pub fn proof<'a>(&'a self, item: &'a Item, build: &str) -> Option<Proof<'a>> {
        self.check_of(item).map(|check| check.on(build))
    }

    /// Why `checked`, by which an attempt showed that `item` is gone, does not
    /// stand any more; `None` when it does, or is no such check.
    pub fn lapsed(&self, item: &Item, checked: &Verification) -> Option<String> {
        self.check_of(item)?.lapsed(checked)
    }
}

impl<'a> Check<'a> {
    /// What `item` is of, by its id ([`finding_id`](crate::attempt::finding_id)),
    /// when one of `attempts` shows that it failed.
    pub(crate) fn of(item: &'a Item, attempts: impl IntoIterator<Item = &'a Attempt>) -> Option<Check<'a>> {
        let (task, assertion) = item.finding.id.split_once('.').filter(|_| item.by == 0)?;
        let mut tried: Vec<&Attempt> = attempts.into_iter().filter(|a| a.task == task).collect();
        tried.sort_by_key(|a| a.order());
        let first = tried.iter().copied().find(|a| a.verdict(assertion) == Some(false))?;
        Some(Check { task, assertion, first, tried })
    }

    /// Whether `a` shows that it happens on the build that `a` was to test. One
    /// that ran on another says nothing of either.
    fn fails(&self, a: &Attempt) -> bool {
        a.task == self.task && a.elsewhere().is_none() && a.verdict(self.assertion) == Some(false)
    }

    /// The first attempt that showed it to happen on the build of `a`, which
    /// can be `a`.
    fn known(&self, a: &Attempt) -> Option<&'a Attempt> {
        let build = a.tested()?;
        self.tried.iter().copied().find(|f| f.tested() == Some(build) && self.fails(f))
    }

    /// Whether `a` shows that it is gone: it holds in an attempt that passed, at
    /// the test in which it had failed before, and on no build on which it had
    /// failed before. One that did not pass can have found that it fails too,
    /// in a report that was not taken.
    fn shows(&self, a: &Attempt) -> bool {
        let same = |f: &Attempt| f.of(self.assertion).zip(a.of(self.assertion)).is_some_and(|(was, is)| was.is_same(is));
        let failed = |f: &&Attempt| f.order() < a.order() && f.is_like(a) && f.verdict(self.assertion) == Some(false) && same(f);
        let holds = a.elsewhere().is_none() && a.outcome == Outcome::Passed && a.verdict(self.assertion) == Some(true);
        holds && self.known(a).is_none_or(|f| f.order() > a.order()) && self.tried.iter().copied().any(|f| failed(&f))
    }

    /// What the attempts say of it on `build`.
    fn on(&self, build: &str) -> Proof<'a> {
        if self.first.tested() == Some(build) {
            return Proof::Incomplete(format!("{build} is the build it failed on: say which one has the repair"));
        }
        // It can have failed in two engines: then it is gone when it is in
        // neither, and is there when it is in one, whatever is not known of the
        // other.
        let mut firsts: Vec<&'a Attempt> = Vec::new();
        for a in self.tried.iter().copied().filter(|a| a.verdict(self.assertion) == Some(false)) {
            if !firsts.iter().any(|f| f.is_like(a)) {
                firsts.push(a);
            }
        }
        let mut unknown = None;
        let mut passed = None;
        for first in firsts {
            match self.again(first, build) {
                Proof::Failed(a) => return Proof::Failed(a),
                Proof::Passed(a) => passed = Some(a),
                Proof::Incomplete(why) if first.is_like(self.first) => unknown = unknown.or(Some(why)),
                Proof::Incomplete(why) => unknown = unknown.or_else(|| Some(format!("it failed in another test too ({}), and {why}", differs(self.first, first)))),
            }
        }
        match (unknown, passed) {
            (None, Some(a)) => Proof::Passed(a),
            (why, _) => Proof::Incomplete(why.unwrap_or_default()),
        }
    }

    /// What came of it on `build` in attempts like `first`, the one of them in
    /// which it failed first.
    fn again(&self, first: &Attempt, build: &str) -> Proof<'a> {
        let no = |why: String| Proof::Incomplete(why);
        let on = |a: &&Attempt| a.elsewhere().is_none() && a.tested() == Some(build);
        let since = |a: &&Attempt| a.order() >= first.order();
        let Some(a) = self.tried.iter().rev().copied().filter(since).filter(on).find(|a| a.is_like(first)) else {
            let later: Vec<&Attempt> = self.tried.iter().copied().filter(|a| a.order() > first.order()).collect();
            let Some(last) = later.last() else {
                return no(format!("{} was not tried again since {}", first.task, first.id()));
            };
            let of = last.id();
            return no(match (later.iter().rev().copied().find(on), last.elsewhere(), last.tested()) {
                (Some(other), ..) => format!("{} was another test: {}", other.id(), differs(first, other)),
                (_, Some((build, served)), _) => format!("{of} was to test {build}, and the server said that it serves {served}"),
                (.., Some(ran)) => format!("{of} ran on {ran}, not on {build}"),
                (.., None) => format!("{of} does not say which build it ran on"),
            });
        };
        let assertion = self.assertion;
        let Some(said) = a.of(assertion) else {
            return no(format!("{} did not report {assertion}: it {}", a.id(), ended(a)));
        };
        if !first.of(assertion).is_some_and(|was| was.is_same(said)) {
            return no(format!("in {} {assertion} means something else than when it failed", a.id()));
        }
        if !said.passed {
            return Proof::Failed(a);
        }
        if a.outcome != Outcome::Passed {
            return no(format!("{assertion} holds in {}, and that proves nothing, as the attempt {}", a.id(), ended(a)));
        }
        if let Some(f) = self.known(a) {
            return no(format!("it failed on {build} too, in {}: say which build has the repair, by a name of its own", f.id()));
        }
        // It may be there again since, on a build that came after.
        let news = |f: &&Attempt| f.order() > a.order() && f.is_like(a) && self.fails(f) && !self.is_first_build(f) && self.known(f).is_none_or(|k| k.order() > a.order());
        if let Some(f) = self.tried.iter().copied().find(news) {
            let there = f.tested().map(|b| format!(" on {b}")).unwrap_or_default();
            return no(format!("it held in {}, and failed again after that, in {}{there}", a.id(), f.id()));
        }
        Proof::Passed(a)
    }

    /// Whether `a` ran on the build it failed on first.
    fn is_first_build(&self, a: &Attempt) -> bool {
        a.tested().is_some() && a.tested() == self.first.tested()
    }

    /// Whether `a`, which came in now, says that a repair does not hold, which
    /// was taken for one or is `checked`. What does not:
    ///
    /// - that it fails on a build it was known to fail on before it was gone,
    ///   the first one above all;
    /// - what is older than an attempt that shows that it is gone, or than the
    ///   person's own look.
    pub(crate) fn undoes(&self, a: &Attempt, checked: Option<&Verification>) -> bool {
        if checked.is_some_and(|v| v.passed && v.attempt.is_some() && !self.named(v).is_some_and(|p| self.shows(p))) {
            // It failed on that very build before, and that came in only now.
            return true;
        }
        if !self.fails(a) || a.order() <= self.first.order() || self.is_first_build(a) {
            return false;
        }
        let since = checked.and_then(|v| self.named(v));
        if since.is_some_and(|s| self.fails(s) && a.order() < s.order()) {
            return false;
        }
        let known = self.known(a).unwrap_or(a);
        if checked.and_then(|v| v.at).is_some_and(|at| known.over() <= at) {
            return false;
        }
        let gone = |p: &&Attempt| p.order() > known.order() && (p.is_like(a) || since.is_some_and(|s| s.order() == p.order())) && self.shows(p);
        !self.tried.iter().copied().any(|p| gone(&p))
    }

    /// The attempt that `v` names.
    fn named(&self, v: &Verification) -> Option<&'a Attempt> {
        let id = v.attempt.as_ref()?;
        self.tried.iter().copied().find(|a| a.is(id))
    }

    /// Whether the attempt that `v` names shows what `v` says. That it is gone
    /// has to be what all the attempts say of that build, as when it was asked
    /// for: one that came in since can show that it was in another engine too.
    pub(crate) fn bears(&self, v: &Verification) -> bool {
        self.named(v).is_some_and(|a| if v.passed { self.shows(a) && a.tested().is_some_and(|build| matches!(self.on(build), Proof::Passed(_))) } else { self.fails(a) })
    }

    /// See [`Review::lapsed`].
    pub(crate) fn lapsed(&self, v: &Verification) -> Option<String> {
        let id = v.attempt.as_ref().filter(|_| v.passed && !self.bears(v))?;
        let build = self.named(v).and_then(|a| a.tested());
        Some(match build.map(|build| (build, self.on(build))) {
            Some((_, Proof::Incomplete(why))) => why,
            Some((build, Proof::Failed(a))) => format!("it failed on {build} too, in {}", a.id()),
            _ => format!("{id} does not show it"),
        })
    }
}

fn ended(a: &Attempt) -> String {
    let why = a.why.as_deref().map(|why| format!(": {why}")).unwrap_or_default();
    format!("ended as {}{why}", a.outcome.name())
}

/// How `other` is not the test that `first` was.
fn differs(first: &Attempt, other: &Attempt) -> String {
    let size = |a: &Attempt| a.viewport.map_or("a page of any size".to_string(), |(w, h)| format!("{w} x {h} px"));
    let seed = |a: &Attempt| a.seed.map_or("no seed".to_string(), |n| format!("seed {n}"));
    let all = [(first.engine.clone(), other.engine.clone()), (seed(first), seed(other)), (size(first), size(other))];
    let said: Vec<String> = all.into_iter().filter(|(was, is)| was != is).map(|(was, is)| format!("{is}, not {was}")).collect();
    said.join("; ")
}

/// What `a` found of `assertion`, as the note of a check.
pub(crate) fn note(a: &Attempt, assertion: &str) -> String {
    let mut text = a.id().to_string();
    if let Some(build) = a.tested() {
        let _ = write!(text, " on {build}{}", if a.served.is_none() { " (the server was not asked)" } else { "" });
    }
    if let Some(Asserted { expected, actual, passed, .. }) = a.of(assertion) {
        let _ = if *passed { write!(text, ": found {actual}") } else { write!(text, ": expected {expected}, found {actual}") };
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    limits::cut(&text, MAX_NOTE).trim_end().into()
}

/// How `item` is tried again, for who repairs it; `None` when it is not of a
/// run. The commands name no handle: who has it knows it.
pub(crate) fn how(review: &Review, item: &Item) -> Option<String> {
    let Check { task, assertion, first, .. } = review.check_of(item)?;
    let (id, name) = (&review.id, &item.finding.id);
    let size = first.viewport.map(|(w, h)| format!(", a page of {w} x {h} px")).unwrap_or_default();
    let seed = first.seed.map(|n| format!(", seed {n}")).unwrap_or_default();
    let was = first.tested().map(|b| format!(" It failed on {b}: give what you built another name.")).unwrap_or_default();
    Some(format!(
        "- The same assertion, {assertion} of {task}, is tried again on a build with the repair and holds ({}{seed}{size}).{was}\n  \
           A commit is no proof that the server serves it: have the test ask the server, and report that.\n  \
           `nyx web swarm retry RUN --task {task} --build BUILD`, and once it has ended\n  \
           `nyx web swarm results RUN --out FILE`, `nyx review import --from swarm --to {id} FILE`\n\
         - It is checked by that attempt: `nyx review verify {id} {name} --build BUILD`\n",
        first.engine,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attempt::Outcome::{self, *};
    use crate::attempt::tests::attempt;
    use crate::store::tests::{ME, finding, new};
    use crate::{FindingId, Item, Store};
    use std::sync::Arc;

    const RUN: (&str, u64) = ("run_1.ab", 1000);
    const LATER: (&str, u64) = ("run_1.cd", 9000);

    fn review(attempts: Vec<Attempt>) -> Review {
        let mut store = Store::default();
        let id = store.start(ME, new()).unwrap();
        let (f, bindings) = finding("checkout.single-order", 1, "Two clicks make two orders");
        store.publish(ME, &id, f, bindings).unwrap();
        let mut review = Review::clone(store.get(&id).unwrap());
        review.attempts = attempts.into_iter().map(Arc::new).collect();
        review
    }

    fn order(run: (&str, u64), n: u32, build: &str, outcome: Outcome, holds: bool) -> Attempt {
        attempt(run, "checkout", n, build, outcome, &[("single-order", holds)])
    }

    /// `passed 2`, `failed 3`, or why it is neither.
    fn proof(attempts: Vec<Attempt>, build: &str) -> String {
        let review = review(attempts);
        match review.proof(&review.items[0], build).unwrap() {
            Proof::Passed(a) => format!("passed {}", a.attempt),
            Proof::Failed(a) => format!("failed {}", a.attempt),
            Proof::Incomplete(why) => why,
        }
    }

    #[test]
    fn a_check_passes_when_the_same_assertion_holds_on_the_new_build() {
        let first = order(RUN, 1, "shop-1", Failed, false);
        assert_eq!(proof(vec![first.clone(), order(RUN, 2, "shop-2", Passed, true)], "shop-2"), "passed 2");
        assert_eq!(proof(vec![first.clone(), order(RUN, 2, "shop-2", Failed, false)], "shop-2"), "failed 2");
        // In another run, whatever its attempts are numbered, and whichever came in first.
        assert_eq!(proof(vec![order(LATER, 1, "shop-2", Passed, true), first.clone()], "shop-2"), "passed 1");
        // The last one on that build counts.
        assert_eq!(proof(vec![first.clone(), order(RUN, 2, "shop-2", Passed, true), order(RUN, 3, "shop-2", Failed, false)], "shop-2"), "failed 3");
        assert_eq!(proof(vec![first, order(RUN, 2, "shop-2", Passed, true), order(RUN, 3, "shop-1", Failed, false)], "shop-2"), "passed 2");
    }

    #[test]
    fn whatever_is_not_that_leaves_it_open_and_says_why() {
        let again = |change: &dyn Fn(&mut Attempt)| {
            let mut second = order(RUN, 2, "shop-2", Passed, true);
            change(&mut second);
            proof(vec![order(RUN, 1, "shop-1", Failed, false), second], "shop-2")
        };
        assert_eq!(proof(vec![order(RUN, 1, "shop-1", Failed, false)], "shop-2"), "checkout was not tried again since attempt 1 at checkout in run_1.ab");
        assert_eq!(proof(vec![order(RUN, 1, "shop-1", Failed, false), order(RUN, 2, "shop-1", Passed, true)], "shop-1"), "shop-1 is the build it failed on: say which one has the repair");
        assert_eq!(again(&|a| a.build = Some("shop-1".into())), "attempt 2 at checkout in run_1.ab ran on shop-1, not on shop-2");
        assert_eq!(again(&|a| a.build = None), "attempt 2 at checkout in run_1.ab does not say which build it ran on");
        assert_eq!(again(&|a| a.served = Some("shop-1".into())), "attempt 2 at checkout in run_1.ab was to test shop-2, and the server said that it serves shop-1");
        assert_eq!(again(&|a| a.engine = "chrome".into()), "attempt 2 at checkout in run_1.ab was another test: chrome, not webkit");
        assert_eq!(again(&|a| (a.seed, a.viewport) = (Some(48), Some((390, 844)))), "attempt 2 at checkout in run_1.ab was another test: seed 48, not seed 47; 390 x 844 px, not a page of any size");
        assert_eq!(again(&|a| a.asserted[0].says = Some("Something easier".into())), "in attempt 2 at checkout in run_1.ab single-order means something else than when it failed");
        assert_eq!(again(&|a| a.asserted[0].id = "other".into()), "attempt 2 at checkout in run_1.ab did not report single-order: it ended as passed");
        let late = again(&|a| {
            (a.outcome, a.why) = (TimedOut, Some("its 2 s are over".into()));
            a.asserted.clear();
        });
        assert_eq!(late, "attempt 2 at checkout in run_1.ab did not report single-order: it ended as timed-out: its 2 s are over");
        assert_eq!(again(&|a| a.outcome = Cancelled), "single-order holds in attempt 2 at checkout in run_1.ab, and that proves nothing, as the attempt ended as cancelled");
        // That it failed is so whatever became of the attempt.
        let failed = again(&|a| (a.outcome, a.asserted[0].passed) = (TimedOut, false));
        assert_eq!(failed, "failed 2");
    }

    /// NyX did not take a report that it fails, and one that it holds: which of
    /// them came first the results do not say. When something else failed too,
    /// they do not even say that there was such a report.
    #[test]
    fn an_attempt_that_did_not_pass_is_no_proof_of_what_holds_in_it() {
        let why = "single-order: a report that it failed was not taken: no more go";
        let refused = |outcome| Attempt { why: Some(why.into()), ..order(RUN, 2, "shop-2", outcome, true) };
        for (outcome, name) in [(Failed, "failed"), (Incomplete, "incomplete"), (Blocked, "blocked")] {
            let said = proof(vec![order(RUN, 1, "shop-1", Failed, false), refused(outcome)], "shop-2");
            assert_eq!(said, format!("single-order holds in attempt 2 at checkout in run_1.ab, and that proves nothing, as the attempt ended as {name}: {why}"));
        }
        let mut other = order(RUN, 2, "shop-2", Failed, true);
        other.asserted.push(Asserted { id: "total".into(), passed: false, ..other.asserted[0].clone() });
        assert!(proof(vec![order(RUN, 1, "shop-1", Failed, false), other], "shop-2").contains("proves nothing, as the attempt ended as failed"));
        assert_eq!(proof(vec![order(RUN, 1, "shop-1", Failed, false), refused(Failed), order(RUN, 3, "shop-2", Passed, true)], "shop-2"), "passed 3");
    }

    fn chrome(a: Attempt) -> Attempt {
        Attempt { engine: "chrome".into(), ..a }
    }

    /// It holds on the build asked about, and one that came after has it again.
    #[test]
    fn a_failure_since_is_not_passed_over() {
        let first = || vec![order(RUN, 1, "shop-1", Failed, false), order(RUN, 2, "shop-2", Passed, true)];
        let and = |more: Vec<Attempt>| proof([first(), more].concat(), "shop-2");
        let again = "it held in attempt 2 at checkout in run_1.ab, and failed again after that, in attempt 3 at checkout in run_1.ab";
        assert_eq!(and(vec![order(RUN, 3, "shop-3", Failed, false)]), format!("{again} on shop-3"));
        assert_eq!(and(vec![Attempt { build: None, ..order(RUN, 3, "", Failed, false) }]), again);
        assert_eq!(and(vec![order(RUN, 3, "shop-3", Failed, false), order(RUN, 4, "shop-4", Passed, true)]), format!("{again} on shop-3"), "shop-4 is the one to ask about");
        // Which build that was nobody knows, and shop-1 failed all along.
        assert_eq!(and(vec![Attempt { served: Some("shop-1".into()), ..order(RUN, 3, "shop-3", Failed, false) }]), "passed 2");
        assert_eq!(and(vec![order(RUN, 3, "shop-1", Failed, false)]), "passed 2");
        // A repair that did not work, tried again after one that did.
        let all = vec![order(RUN, 1, "shop-1", Failed, false), order(RUN, 2, "shop-2", Failed, false), order(RUN, 3, "shop-3", Passed, true), order(RUN, 4, "shop-2", Failed, false)];
        assert_eq!(proof(all, "shop-3"), "passed 3");
    }

    /// A run is tried again after a later one began.
    #[test]
    fn what_ran_last_counts_and_not_the_run_that_began_last() {
        let late = |build, outcome, holds| Attempt { started: Some(20_000), ended: Some(21_000), ..order(RUN, 2, build, outcome, holds) };
        let (first, held) = (order(RUN, 1, "shop-1", Failed, false), order(LATER, 1, "shop-2", Passed, true));
        assert_eq!(proof(vec![first.clone(), held.clone(), late("shop-2", Failed, false)], "shop-2"), "failed 2");
        assert!(proof(vec![first, held, late("shop-3", Failed, false)], "shop-2").contains("failed again after that, in attempt 2 at checkout in run_1.ab on shop-3"));
        assert_eq!(proof(vec![order(LATER, 1, "shop-1", Failed, false), late("shop-2", Passed, true)], "shop-2"), "passed 2");
    }

    #[test]
    fn a_build_that_failed_once_is_no_repair_when_it_holds_another_time() {
        let all = vec![order(RUN, 1, "shop-1", Failed, false), order(RUN, 2, "shop-2", Failed, false), order(RUN, 3, "shop-2", Passed, true)];
        assert_eq!(proof(all.clone(), "shop-2"), "it failed on shop-2 too, in attempt 2 at checkout in run_1.ab: say which build has the repair, by a name of its own");
        assert_eq!(proof([all, vec![order(RUN, 4, "shop-3", Passed, true)]].concat(), "shop-3"), "passed 4");
    }

    #[test]
    fn without_words_it_is_what_is_expected_that_has_to_be_the_same() {
        let plain = |mut a: Attempt, expected: &str| {
            (a.asserted[0].says, a.asserted[0].expected) = (None, expected.into());
            a
        };
        let on = |expected| proof(vec![plain(order(RUN, 1, "shop-1", Failed, false), "one order"), plain(order(RUN, 2, "shop-2", Passed, true), expected)], "shop-2");
        assert_eq!((on("one order").as_str(), on("any number of orders").as_str()), ("passed 2", "in attempt 2 at checkout in run_1.ab single-order means something else than when it failed"));
    }

    #[test]
    fn what_fails_in_one_engine_fails_whatever_is_not_known_of_the_other() {
        let both = vec![order(RUN, 1, "shop-1", Failed, false), chrome(order(LATER, 1, "shop-1", Failed, false)), chrome(order(LATER, 2, "shop-2", Failed, false))];
        assert_eq!(proof(both, "shop-2"), "failed 2");
        // Also when that is the first time it does so in that one.
        let both = vec![order(RUN, 1, "shop-1", Failed, false), order(RUN, 2, "shop-2", Passed, true), chrome(order(LATER, 3, "shop-2", Failed, false))];
        assert_eq!(proof(both, "shop-2"), "failed 3");
    }

    #[test]
    fn what_failed_in_two_engines_is_gone_when_it_is_in_neither() {
        let both = vec![order(RUN, 1, "shop-1", Failed, false), chrome(order(LATER, 1, "shop-1", Failed, false)), order(LATER, 2, "shop-2", Passed, true)];
        assert_eq!(proof(both.clone(), "shop-2"), "it failed in another test too (chrome, not webkit), and attempt 2 at checkout in run_1.cd was another test: webkit, not chrome");
        assert_eq!(proof([both, vec![chrome(order(LATER, 3, "shop-2", Passed, true))]].concat(), "shop-2"), "passed 3");
    }

    #[test]
    fn a_finding_is_of_a_run_only_when_an_attempt_shows_it() {
        let mut r = review(vec![order(RUN, 1, "shop-1", Passed, true)]);
        assert!(r.check_of(&r.items[0]).is_none(), "it did not fail there");
        r.attempts = vec![Arc::new(order(RUN, 1, "shop-1", Failed, false))];
        let check = r.check_of(&r.items[0]).unwrap();
        assert_eq!((check.task, check.assertion, check.first.attempt), ("checkout", "single-order", 1));
        let theirs = Item { by: 1, ..Item::clone(&r.items[0]) };
        assert!(r.check_of(&theirs).is_none(), "a contributor may call its own findings what it likes");
        assert!(r.item(&FindingId::new(0, "checkout.single-order")).is_some());
        let how = how(&r, &r.items[0]).unwrap();
        assert!(how.contains("(webkit, seed 47). It failed on shop-1") && how.contains("nyx review verify r_1 checkout.single-order --build BUILD"), "{how}");
    }

    #[test]
    fn a_note_is_one_short_line() {
        let mut a = order(RUN, 2, "shop-2", Failed, false);
        assert_eq!(note(&a, "single-order"), "attempt 2 at checkout in run_1.ab on shop-2 (the server was not asked): expected order_count = 1, found order_count = 2");
        a.served = Some("shop-2".into());
        a.asserted[0].actual = "one\ntwo ".repeat(200);
        let note = note(&a, "single-order");
        assert!(note.len() <= MAX_NOTE && !note.contains('\n') && note.contains(" on shop-2: expected"), "{note}");
    }
}
