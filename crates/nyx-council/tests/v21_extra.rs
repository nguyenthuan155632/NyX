//! The three checks of the last review of the design (`check-v21-extra.cjs`),
//! under the same names.

mod common;

use common::*;
use nyx_council::*;

/// One wake total across branches
#[test]
fn one_wake_total_across_branches() {
    let mut lab = Lab::chain();
    lab.wake(None, Some(1)).unwrap();
    let f1 = lab.forked();
    let calls = [lab.ring(&[A], "main").is_ok(), lab.ring(&[B], &f1).is_ok()];
    assert_eq!(calls, [true, false]);
}

/// Budget change requires renewed approval before starting a task
#[test]
fn budget_change_requires_renewed_approval_before_starting_a_task() {
    let mut lab = Lab::chain();
    lab.wake(None, Some(40)).unwrap();
    assert!(lab.take("t1").is_err());
    assert!(!lab.standing().is_valid());
    assert_eq!(lab.states()[0], TaskState::Ready);
}

/// Revoking wake consent also affects existing branch
#[test]
fn revoking_wake_consent_also_affects_existing_branch() {
    let mut lab = Lab::chain();
    let f1 = lab.forked();
    lab.wake(Some(false), None).unwrap();
    assert!(lab.ring(&[B], &f1).is_err());
    assert!(lab.c.wakes.used.is_empty());
}
