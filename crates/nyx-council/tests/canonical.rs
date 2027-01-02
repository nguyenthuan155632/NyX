//! The same plan has the same hash, in whatever order and form it was written.

mod common;

use common::*;
use nyx_council::*;

fn order<const N: usize>(turned: bool, mut all: [&str; N]) -> [&str; N] {
    if turned {
        all.reverse();
    }
    all
}

/// A plan whose lists are in this order or the other, in one form of letters or
/// the other.
fn plan(turned: bool) -> Lab {
    let mut lab = Lab::talking(Mode::Build);
    // `é` as one letter, or as a letter and a mark; and `ệ` with its two marks.
    let form = |one: &str, apart: &str| if turned { apart } else { one }.to_owned();
    lab.add("One", &[]);
    lab.add("Two", &[]);
    let rests_on = order(turned, ["d1", "d2"]).into_iter().map(d).collect();
    let text = form("Caf\u{e9}, vi\u{1ec7}c", "Cafe\u{301}, vie\u{323}\u{302}c");
    let point = Point {
        title: "Three".into(),
        wording: Some(Wording::of(text)),
        rests_on,
        ..Point::default()
    };
    lab.person(Do::Add(point)).unwrap();
    for id in ["d1", "d2", "d3"] {
        lab.agree(id);
    }
    lab.task("first", &["d1"], &[], A, "src/a");
    lab.task("second", &["d2"], &[], B, "src/b");
    let task = Task {
        title: "third".into(),
        carries_out: order(turned, ["d3", "d1"]).into_iter().map(d).collect(),
        needs: order(turned, ["t1", "t2"]).into_iter().map(t).collect(),
        owner: Some(A),
        area: order(turned, ["src/c", "docs"]).into_iter().map(str::to_owned).collect(),
        ..Task::default()
    };
    lab.person(Do::AddTask(task)).unwrap();
    lab
}

#[test]
fn the_same_plan_has_the_same_hash() {
    let (one, mut other) = (plan(false), plan(true));
    assert_eq!(one.standing().now.parts(), other.standing().now.parts());
    assert_eq!(one.standing().id, other.standing().id);

    // An approval holds for it, and for nothing else.
    let id = one.standing().id;
    other.person(Do::Approve { plan: id, without: Default::default() }).unwrap();
    assert!(other.standing().is_valid());
    other.reword(A, "d3", "Cafe").unwrap();
    assert_ne!(one.standing().id, other.standing().id);
}

/// If this fails the form of a part was changed: every approval that somebody
/// has would end. Then the version number of the form is to be counted up.
#[test]
fn the_form_is_as_it_was_when_people_approved() {
    let hash = plan(false).standing().id;
    assert_eq!(hash.0, "b6e638c41acc39304edc169441ee1592585f7a78fbb11ce1d97027d4a55e50d1");
}
