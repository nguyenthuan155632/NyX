//! On repositories made with git in temporary folders.

use std::path::PathBuf;

use super::*;
use crate::anchor::{DiffPlace, Place};
use crate::store::tests::finding;

/// A repository in a temporary folder, removed at the end.
struct Work(PathBuf);

impl Work {
    fn new(name: &str) -> Work {
        let dir = std::env::temp_dir().join(format!("nyx-review-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let w = Work(dir.canonicalize().unwrap());
        w.git(&["init", "--quiet"]);
        w.git(&["symbolic-ref", "HEAD", "refs/heads/main"]);
        for (key, value) in [("user.name", "Review Test"), ("user.email", "review@example.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "/nonexistent")] {
            w.git(&["config", key, value]);
        }
        w
    }

    fn git(&self, args: &[&str]) {
        let out = std::process::Command::new("git").arg("-C").arg(&self.0).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    fn write(&self, path: &str, text: &str) {
        std::fs::create_dir_all(self.0.join(path).parent().unwrap()).unwrap();
        std::fs::write(self.0.join(path), text).unwrap();
    }

    fn commit(&self, path: &str, text: &str) {
        self.write(path, text);
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "-m", path]);
    }

    fn repo(&self) -> Repo {
        Repo::open(&self.0).unwrap()
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Lines `line 1` to `line n`, those in `changed` with other words.
fn text(n: u32, changed: &[(u32, &str)]) -> String {
    (1..=n).map(|i| changed.iter().find(|(at, _)| *at == i).map_or(format!("line {i}\n"), |(_, t)| format!("{t}\n"))).collect()
}

fn diff(path: &str, side: Side, start: u32, end: u32) -> Location {
    Location::Diff { path: path.into(), side, start, end }
}

fn file(path: &str, start: u32, end: u32) -> Location {
    Location::File { path: path.into(), start, end }
}

/// A finding with `locations`, bound in `repo`.
fn bound(repo: &Repo, (comparison, at): &(Comparison, Snapshot), locations: Vec<Location>) -> (Arc<Item>, Vec<String>) {
    let finding = Finding { locations, ..finding("a", 1, "A").0 };
    finding.check().unwrap();
    let Bound { bindings, warnings } = bind(repo, comparison, at, &finding).unwrap();
    let item = Item { finding, bindings, by: 0 };
    item.check().unwrap();
    (Arc::new(item), warnings)
}

fn places(repo: &Repo, (comparison, at): &(Comparison, Snapshot), item: &Arc<Item>) -> Vec<Resolution> {
    check(repo, comparison, at, std::slice::from_ref(item)).unwrap().places.remove(0)
}

#[test]
fn a_branch_is_reviewed_as_it_was_and_checked_as_it_is() {
    let w = Work::new("branch");
    w.commit("src/pay.rs", &text(60, &[]));
    w.commit("other.rs", "a\nb\n");
    w.git(&["switch", "-q", "-c", "feat"]);
    w.commit("src/pay.rs", &text(60, &[(10, "ten"), (40, "forty")]));
    let repo = w.repo();
    let review = begin(&repo, Some("main")).unwrap();
    assert_eq!(review.0.label(&review.1), "feat against main");
    assert_eq!(review.1.base, review.1.merge_base, "main did not go on");
    // What is not committed is not in it.
    w.write("src/pay.rs", &text(60, &[(1, "one"), (10, "ten"), (40, "forty")]));
    let (item, warnings) = bound(&repo, &review, vec![diff("src/pay.rs", Side::New, 39, 41), diff("src/pay.rs", Side::Old, 10, 10), file("other.rs", 2, 2)]);
    assert_eq!(warnings, [""; 0]);
    let at = |hunk, lines, side, start, end| Resolution::Resolved(Place::Diff(DiffPlace { file: 0, hunk, lines, side, start, end }));
    let found = [at(1, 2..6, Side::New, 39, 41), at(0, 3..4, Side::Old, 10, 10), Resolution::Resolved(Place::File)];
    assert_eq!(places(&repo, &review, &item), found);
    // A commit that adds a line at the top moves the new side down by one:
    // the old side is where it was, the new one is not looked for.
    w.git(&["checkout", "-q", "--", "."]);
    w.commit("src/pay.rs", &format!("zero\n{}", text(60, &[(10, "ten"), (40, "forty")])));
    let now = places(&repo, &review, &item);
    assert_eq!((now[0].name(), now[1].name(), now[2].name()), ("stale", "resolved", "resolved"));
    // The agent still adds to what it began with.
    let (again, warnings) = bound(&repo, &review, vec![diff("src/pay.rs", Side::New, 40, 40)]);
    assert_eq!((warnings.len(), &again.bindings[0]), (0, &Binding::Bound(Anchor::new((Some("src/pay.rs".into()), Some("src/pay.rs".into())), &["forty"]))));
    // The base is gone: it starts where it did.
    w.git(&["branch", "-q", "-D", "main"]);
    assert_eq!(places(&repo, &review, &item)[1].name(), "resolved");
}

#[test]
fn the_working_tree_is_reviewed_with_what_git_does_not_track_yet() {
    let w = Work::new("working");
    w.commit("a.rs", &text(20, &[]));
    w.write("a.rs", &text(20, &[(5, "five")]));
    w.write("new.rs", "x\ny\nz\n");
    let repo = w.repo();
    let review = begin(&repo, None).unwrap();
    assert_eq!(review.0, Comparison::Working);
    let (item, warnings) = bound(&repo, &review, vec![diff("a.rs", Side::New, 5, 5), diff("new.rs", Side::New, 2, 3), file("a.rs", 20, 20)]);
    assert_eq!(warnings, [""; 0]);
    let names = |item: &Arc<Item>| places(&repo, &review, item).iter().map(Resolution::name).collect::<Vec<_>>();
    assert_eq!(names(&item), ["resolved"; 3]);
    // Staged, it is the same change.
    w.git(&["add", "--all"]);
    assert_eq!(names(&item), ["resolved"; 3]);
    w.write("a.rs", &text(20, &[(5, "5"), (20, "end")]));
    std::fs::remove_file(w.0.join("new.rs")).unwrap();
    assert_eq!(names(&item), ["stale"; 3]);
    let (_, warnings) = bound(&repo, &review, vec![diff("a.rs", Side::New, 5, 5)]);
    assert!(warnings[0].contains("has changed since the review began"), "{warnings:?}");
    // Reverted: nothing is left of it.
    w.git(&["reset", "-q", "--hard"]);
    assert_eq!(names(&item), ["stale", "stale", "resolved"]);
}

#[test]
fn a_location_that_is_not_there_says_so_and_is_nowhere() {
    let w = Work::new("missing");
    w.commit("a.rs", &text(60, &[]));
    std::fs::write(w.0.join("bin"), b"\0\x01").unwrap();
    w.write("a.rs", &text(60, &[(10, "ten"), (40, "forty")]));
    let repo = w.repo();
    let review = begin(&repo, None).unwrap();
    let (item, warnings) = bound(
        &repo,
        &review,
        vec![diff("b.rs", Side::New, 1, 1), diff("a.rs", Side::New, 8, 40), diff("bin", Side::Old, 1, 1), file("a.rs", 60, 61), file("none.rs", 1, 1), file("bin", 1, 1)],
    );
    assert_eq!(
        warnings,
        [
            "b.rs:1 is unavailable: the diff has no such file on that side",
            "a.rs:8-40 is unavailable: the diff does not show all of these lines in one piece; it shows 7-13, 37-43",
            "bin:1 is unavailable: the diff has no such file on that side",
            "a.rs:60-61 is unavailable: it has only 60 lines",
            "none.rs:1 is unavailable: there is no such file",
            "bin:1 is unavailable: it is not a text file",
        ]
    );
    assert!(places(&repo, &review, &item).iter().all(|p| matches!(p, Resolution::Unavailable(_))));
}

#[test]
fn a_review_that_cannot_begin_says_why() {
    let w = Work::new("begin");
    assert!(begin(&w.repo(), Some("main")).unwrap_err().contains("no commit yet"));
    w.write("a.rs", "a\n");
    let review = begin(&w.repo(), None).unwrap();
    assert_eq!(review.1.head, None);
    let (item, _) = bound(&w.repo(), &review, vec![diff("a.rs", Side::New, 1, 1)]);
    assert_eq!(places(&w.repo(), &review, &item)[0].name(), "resolved", "before the first commit all is added");
    w.commit("a.rs", "a\n");
    assert!(begin(&w.repo(), Some("nowhere")).unwrap_err().contains("no revision \"nowhere\""));
    assert!(begin(&w.repo(), Some("--all")).is_err());
    let staged = check(&w.repo(), &Comparison::Staged, &review.1, &[]).unwrap_err();
    assert_eq!(staged, "NyX cannot read a review of staged changes yet");
    assert!(root(&w.repo()).unwrap().starts_with('/'));
}
