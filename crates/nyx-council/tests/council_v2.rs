//! The six checks of the review of the design (`check-council-v2.cjs`), under
//! the same names.

mod common;

use common::*;
use nyx_council::*;

/// A <- B <- C and D, decided by the person, with a task on C and one on D.
fn fixture() -> Lab {
    let mut lab = Lab::talking(Mode::Build);
    for (name, on) in [("A", &[][..]), ("B", &["d1"]), ("C", &["d2"]), ("D", &[])] {
        let id = lab.add(name, on);
        lab.rule(id.as_str(), true).unwrap();
    }
    lab.task("TC", &["d3"], &[], A, "c");
    lab.task("TD", &["d4"], &[], A, "d");
    lab.approve().unwrap();
    lab
}

/// Unchanged plan
#[test]
fn unchanged_plan() {
    assert!(fixture().standing().is_valid());
}

/// New objective invalidates approval
#[test]
fn new_objective_invalidates_approval() {
    let mut lab = fixture();
    lab.person(Do::Objective { text: "Another".into() }).unwrap();
    assert!(!lab.standing().is_valid());
}

fn with_another_a() -> Lab {
    let mut lab = fixture();
    let revision = lab.rev("d1");
    lab.person(Do::Reword {
        decision: d("d1"),
        revision,
        wording: Wording::of("updated A"),
        title: None,
        parents: Vec::new(),
        idea: None,
    })
    .unwrap();
    lab
}

/// Direct dependency B is stale
#[test]
fn direct_dependency_b_is_stale() {
    let lab = with_another_a();
    assert!(!lab.standing().is_good("d2"));
    assert!(lab.changed().contains(&"d2".to_owned()));
}

/// A -> B -> C holds task C
#[test]
fn a_b_c_holds_task_c() {
    assert!(with_another_a().held().contains(&"t1".to_owned()));
}

/// Unrelated task D continues
#[test]
fn unrelated_task_d_continues() {
    let mut lab = with_another_a();
    assert!(!lab.held().contains(&"t2".to_owned()));
    lab.take("t2").unwrap();
}

/// Abstention is not unanimous agreement
#[test]
fn abstention_is_not_unanimous_agreement() {
    let mut lab = Lab::talking(Mode::Build);
    lab.add("r", &[]);
    lab.stand(A, "d1", Say::Agree).unwrap();
    lab.stand(B, "d1", Say::Abstain).unwrap();
    assert!(!matches!(lab.word("d1"), Word::Agreed { .. }), "{:?}", lab.word("d1"));
}
