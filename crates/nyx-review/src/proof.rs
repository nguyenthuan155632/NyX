//! Whether what a run of browser tests found is gone, by what ran since. A
//! check has passed only when the very assertion that failed was tried again,
//! in the same engine, with the same seed and the same size of the page, on
//! the build that is asked about, and held. An assertion that is another, was
//! skipped or timed out, a build that is an older one, or a result that is not
//! there leaves the finding as it was, and says why.

use std::fmt::Write;

use crate::attempt::{Asserted, Attempt};
use crate::item::Item;
use crate::limits::{self, MAX_NOTE};
use crate::review::Review;

/// What a finding of a run is of.
#[derive(Clone, Copy, Debug)]
pub struct Check<'a> {
    pub task: &'a str,
    pub assertion: &'a str,
    /// The attempt in which it failed first.
    pub first: &'a Attempt,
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

    /// Which assertion `item` is the failure of, when it is of a run: its id
    /// says that ([`finding_id`](crate::attempt::finding_id)), and an attempt
    /// in which it failed has to be there.
    pub fn check_of<'a>(&'a self, item: &'a Item) -> Option<Check<'a>> {
        let (task, assertion) = item.finding.id.split_once('.').filter(|_| item.by == 0)?;
        let failed = |a: &&Attempt| a.task == task && a.verdict(assertion) == Some(false);
        let first = self.tried().into_iter().find(failed)?;
        Some(Check { task, assertion, first })
    }

    /// What the attempts say of `item` on `build`; `None` when it is not of a
    /// run.
    pub fn proof<'a>(&'a self, item: &'a Item, build: &str) -> Option<Proof<'a>> {
        let Check { task, assertion, .. } = self.check_of(item)?;
        let all: Vec<&Attempt> = self.tried().into_iter().filter(|a| a.task == task).collect();
        // It can have failed in two engines: then it is gone when it is in
        // neither.
        let mut firsts: Vec<&Attempt> = Vec::new();
        for a in all.iter().filter(|a| a.verdict(assertion) == Some(false)) {
            if !firsts.iter().any(|f| f.is_like(a)) {
                firsts.push(a);
            }
        }
        let mut passed = None;
        for first in firsts {
            match again(first, assertion, &all, build) {
                Proof::Passed(a) => passed = Some(a),
                other => return Some(other),
            }
        }
        passed.map(Proof::Passed)
    }
}

/// What came of `assertion` on `build` after it failed in `first`.
fn again<'a>(first: &'a Attempt, assertion: &str, all: &[&'a Attempt], build: &str) -> Proof<'a> {
    let no = |why: String| Proof::Incomplete(why);
    if first.tested() == Some(build) {
        return no(format!("{build} is the build it failed on: say which one has the repair"));
    }
    let later: Vec<&Attempt> = all.iter().copied().filter(|a| a.order() > first.order()).collect();
    let Some(last) = later.last() else {
        return no(format!("{} was not tried again since {}", first.task, first.id()));
    };
    let on = |a: &&Attempt| a.elsewhere().is_none() && a.tested() == Some(build);
    let Some(a) = later.iter().rev().copied().filter(on).find(|a| a.is_like(first)) else {
        let of = last.id();
        return no(match (later.iter().rev().copied().find(on), last.elsewhere(), last.tested()) {
            (Some(other), ..) => format!("{} was another test: {}", other.id(), differs(first, other)),
            (_, Some((build, served)), _) => format!("{of} was to test {build}, and the server said that it serves {served}"),
            (.., Some(ran)) => format!("{of} ran on {ran}, not on {build}"),
            (.., None) => format!("{of} does not say which build it ran on"),
        });
    };
    let Some(said) = a.of(assertion) else {
        return no(format!("{} did not report {assertion}: it {}", a.id(), ended(a)));
    };
    if first.of(assertion).is_some_and(|was| was.says.is_some() && was.says != said.says) {
        return no(format!("in {} {assertion} means something else than when it failed", a.id()));
    }
    match a.verdict(assertion) {
        Some(false) => Proof::Failed(a),
        _ if !a.outcome.is_whole() => no(format!("{} did not go to its end: it {}", a.id(), ended(a))),
        _ => Proof::Passed(a),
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

/// Whether `a`, in which `check` failed, says that a repair does not hold.
/// That the build it failed on fails again says nothing new, and neither does
/// an attempt from before `since`, which showed that it was gone.
pub(crate) fn undoes(check: &Check, a: &Attempt, since: Option<&Attempt>) -> bool {
    let newer = a.order() > since.unwrap_or(check.first).order();
    let other = a.tested() != check.first.tested() || a.tested().is_none();
    a.task == check.task && a.verdict(check.assertion) == Some(false) && newer && other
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
    let Check { task, assertion, first } = review.check_of(item)?;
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
        // Another assertion of it failed: this one held all the same.
        let mut other = attempt(RUN, "checkout", 2, "shop-2", Failed, &[("single-order", true), ("total", false)]);
        other.served = Some("shop-2".into());
        assert_eq!(proof(vec![first.clone(), other], "shop-2"), "passed 2");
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
        assert_eq!(again(&|a| a.outcome = Cancelled), "attempt 2 at checkout in run_1.ab did not go to its end: it ended as cancelled");
        // That it failed is so whatever became of the attempt.
        let failed = again(&|a| (a.outcome, a.asserted[0].passed) = (TimedOut, false));
        assert_eq!(failed, "failed 2");
    }

    #[test]
    fn what_failed_in_two_engines_is_gone_when_it_is_in_neither() {
        let chrome = |mut a: Attempt| {
            a.engine = "chrome".into();
            a
        };
        let both = vec![order(RUN, 1, "shop-1", Failed, false), chrome(order(LATER, 1, "shop-1", Failed, false)), order(LATER, 2, "shop-2", Passed, true)];
        assert_eq!(proof(both.clone(), "shop-2"), "attempt 2 at checkout in run_1.cd was another test: webkit, not chrome");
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
