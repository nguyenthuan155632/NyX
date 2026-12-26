//! On repositories made with git in temporary folders.

use std::path::PathBuf;

use nyx_git::github::PrEnds;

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

    fn git(&self, args: &[&str]) -> String {
        let out = std::process::Command::new("git").arg("-C").arg(&self.0).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().into()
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
    let item = Item::new(finding, bindings, 0);
    item.check(1).unwrap();
    (Arc::new(item), warnings)
}

/// What there is to ask about `item`: its locations and their new places.
fn offers(repo: &Repo, (comparison, at): &(Comparison, Snapshot), item: &Arc<Item>) -> Vec<(usize, Location)> {
    let checked = check(repo, comparison, at, None, std::slice::from_ref(item)).unwrap();
    checked.offers.into_iter().map(|o| (o.location, o.to)).collect()
}

fn names(places: &[Resolution]) -> Vec<&'static str> {
    places.iter().map(Resolution::name).collect()
}

fn places(repo: &Repo, (comparison, at): &(Comparison, Snapshot), item: &Arc<Item>) -> Vec<Resolution> {
    check(repo, comparison, at, None, std::slice::from_ref(item)).unwrap().places.remove(0)
}

#[test]
fn a_branch_is_reviewed_as_it_was_and_checked_as_it_is() {
    let w = Work::new("branch");
    w.commit("src/pay.rs", &text(60, &[]));
    w.commit("other.rs", "a\nb\n");
    w.git(&["switch", "-q", "-c", "feat"]);
    w.commit("src/pay.rs", &text(60, &[(10, "ten"), (40, "forty")]));
    let repo = w.repo();
    let review = begin(&repo, &What::Base("main".into())).unwrap();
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
    let review = begin(&repo, &What::Working).unwrap();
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
    let review = begin(&repo, &What::Working).unwrap();
    let (item, warnings) = bound(
        &repo,
        &review,
        vec![diff("b.rs", Side::New, 1, 1), diff("a.rs", Side::New, 8, 40), diff("bin", Side::Old, 1, 1), file("a.rs", 60, 61), file("none.rs", 1, 1), file("bin", 1, 1)],
    );
    assert_eq!(
        warnings,
        [
            "b.rs:1 is unavailable: the diff has no such file",
            "a.rs:8-40 is unavailable: the diff does not show all of these lines in one piece; it shows 7-13, 37-43",
            "bin:1 is unavailable: the diff has no such file",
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
    assert!(begin(&w.repo(), &What::Base("main".into())).unwrap_err().contains("no commit yet"));
    w.write("a.rs", "a\n");
    let review = begin(&w.repo(), &What::Working).unwrap();
    assert_eq!(review.1.head, None);
    let (item, _) = bound(&w.repo(), &review, vec![diff("a.rs", Side::New, 1, 1)]);
    assert_eq!(places(&w.repo(), &review, &item)[0].name(), "resolved", "before the first commit all is added");
    w.commit("a.rs", "a\n");
    assert!(begin(&w.repo(), &What::Base("nowhere".into())).unwrap_err().contains("no revision \"nowhere\""));
    assert!(begin(&w.repo(), &What::Base("--all".into())).is_err());
    assert!(begin(&w.repo(), &What::Commit("nowhere".into())).unwrap_err().contains("no commit \"nowhere\""));
    assert!(begin(&w.repo(), &What::Commit("--all".into())).is_err());
    assert!(root(&w.repo()).unwrap().starts_with('/'));
}

#[test]
fn what_is_staged_is_reviewed_without_what_is_not() {
    let w = Work::new("staged");
    w.commit("a.rs", &text(20, &[]));
    w.write("a.rs", &text(20, &[(5, "five")]));
    w.git(&["add", "--all"]);
    // Not staged: the line has yet another text in the working tree.
    w.write("a.rs", &text(20, &[(5, "5"), (15, "fifteen")]));
    let repo = w.repo();
    let review = begin(&repo, &What::Staged).unwrap();
    assert_eq!((&review.0, review.0.label(&review.1)), (&Comparison::Staged, "staged changes".into()));
    let (item, warnings) = bound(&repo, &review, vec![diff("a.rs", Side::New, 5, 5), diff("a.rs", Side::Old, 5, 5), diff("a.rs", Side::New, 15, 15), file("a.rs", 15, 15)]);
    assert_eq!(warnings, ["a.rs:15 is unavailable: the diff does not show all of these lines in one piece; it shows 2-8"]);
    let anchors: Vec<Option<&str>> = (0..4).map(|i| item.anchor(i).map(|a| a.text.as_str())).collect();
    assert_eq!(anchors, [Some("five"), Some("line 5"), None, Some("line 15")]);
    assert_eq!(names(&places(&repo, &review, &item)), ["resolved", "resolved", "unavailable", "stale"], "a file is shown as it is on disk");
    // Staging more changes it, and unstaging takes it away.
    w.git(&["add", "--all"]);
    assert_eq!(names(&places(&repo, &review, &item))[..2], ["stale", "resolved"]);
    let (_, warnings) = bound(&repo, &review, vec![diff("a.rs", Side::New, 5, 5)]);
    assert_eq!(warnings, ["what is staged has changed since the review began; the lines are taken as they are now"]);
    w.git(&["reset", "-q"]);
    assert_eq!(names(&places(&repo, &review, &item))[..2], ["stale", "stale"]);
}

#[test]
fn a_commit_is_reviewed_against_its_parent_whatever_comes_after() {
    let w = Work::new("commit");
    w.commit("a.rs", "one\ntwo\nthree\n");
    w.commit("a.rs", "one\nthree\nfour\n");
    let repo = w.repo();
    let review = begin(&repo, &What::Commit("HEAD".into())).unwrap();
    let Comparison::Commit { commit } = &review.0 else { panic!("{review:?}") };
    assert_eq!((commit.len(), review.0.label(&review.1)), (40, format!("commit {}", &commit[..7])));
    review.0.check(&review.1).unwrap();
    let (item, warnings) = bound(&repo, &review, vec![diff("a.rs", Side::Old, 2, 2), diff("a.rs", Side::New, 3, 3), file("a.rs", 1, 1)]);
    assert_eq!((warnings.len(), item.anchor(0).unwrap().text.as_str()), (0, "two"));
    w.commit("a.rs", "zero\n");
    assert_eq!(names(&places(&repo, &review, &item)), ["resolved", "resolved", "stale"]);
    // The first commit has no parent: all of it is new.
    let first = begin(&repo, &What::Commit("HEAD~2".into())).unwrap();
    assert_eq!(first.1.merge_base, None);
    let (item, _) = bound(&repo, &first, vec![diff("a.rs", Side::New, 1, 3), diff("a.rs", Side::Old, 1, 1)]);
    assert_eq!(names(&places(&repo, &first, &item)), ["resolved", "unavailable"]);
}

#[test]
fn a_pull_request_is_what_it_is_on_github_once_that_is_fetched() {
    let w = Work::new("pull");
    w.commit("a.rs", &text(20, &[]));
    w.git(&["switch", "-q", "-c", "feat"]);
    w.commit("a.rs", &text(20, &[(5, "five")]));
    let (base, head) = (w.git(&["rev-parse", "main"]), w.git(&["rev-parse", "feat"]));
    let ends = |head: &str| PrEnds { base: "main".into(), base_sha: base.clone(), head: "feat".into(), head_sha: head.into() };
    // Whatever is checked out: a pull request is not of the working tree.
    w.git(&["switch", "-q", "main"]);
    let repo = w.repo();
    let review = begin(&repo, &What::Pull(418, ends(&head))).unwrap();
    assert_eq!((review.0.label(&review.1), review.1.branch.as_deref(), review.1.head.as_ref()), ("#418".into(), Some("feat"), Some(&head)));
    review.0.check(&review.1).unwrap();
    let (item, warnings) = bound(&repo, &review, vec![diff("a.rs", Side::New, 5, 5)]);
    assert_eq!(warnings, [""; 0]);
    let now = |ends: &PrEnds| check(&repo, &review.0, &review.1, Some(ends), std::slice::from_ref(&item));
    assert_eq!(names(&now(&ends(&head)).unwrap().places[0]), ["resolved"]);
    // Pushed to: not here yet, which is said, and then here.
    let away = "a".repeat(40);
    let missing = "commit aaaaaaa of #418 is not in this repository; get it first, as with git fetch origin pull/418/head";
    assert_eq!(now(&ends(&away)).unwrap_err(), missing);
    assert_eq!(begin(&repo, &What::Pull(418, ends(&away))).unwrap_err(), missing);
    w.git(&["switch", "-q", "feat"]);
    w.commit("a.rs", &format!("zero\n{}", text(20, &[(5, "five")])));
    let pushed = now(&ends(&w.git(&["rev-parse", "HEAD"]))).unwrap();
    assert_eq!(names(&pushed.places[0]), ["stale"]);
    assert_eq!(pushed.offers, [Offer { item: 0, location: 0, to: diff("a.rs", Side::New, 6, 6) }]);
}

#[test]
fn a_renamed_file_is_one_file_and_a_removed_line_is_on_its_old_side() {
    let w = Work::new("renamed");
    w.commit("old.rs", &text(20, &[]));
    w.commit("gone.rs", "g\n");
    w.git(&["switch", "-q", "-c", "feat"]);
    w.git(&["mv", "old.rs", "new.rs"]);
    w.git(&["rm", "-q", "gone.rs"]);
    w.commit("new.rs", &text(20, &[(5, "five")]).replace("line 9\n", ""));
    let repo = w.repo();
    let review = begin(&repo, &What::Base("main".into())).unwrap();
    let locations = vec![diff("old.rs", Side::New, 5, 5), diff("new.rs", Side::Old, 5, 5), diff("new.rs", Side::Old, 9, 9), diff("gone.rs", Side::Old, 1, 1)];
    let (item, warnings) = bound(&repo, &review, locations);
    assert_eq!(warnings, [""; 0]);
    let anchors: Vec<&str> = (0..4).map(|i| item.anchor(i).unwrap().text.as_str()).collect();
    assert_eq!(anchors, ["five", "line 5", "line 9", "g"]);
    let now = check(&repo, &review.0, &review.1, None, std::slice::from_ref(&item)).unwrap();
    let files: Vec<&str> = now.places[0]
        .iter()
        .map(|p| match p {
            Resolution::Resolved(Place::Diff(p)) => anchor::path_on(&now.diff.files[p.file], Side::Old).unwrap(),
            p => panic!("{p:?}"),
        })
        .collect();
    assert_eq!(files, ["old.rs", "old.rs", "old.rs", "gone.rs"]);
}

#[test]
fn lines_that_moved_are_asked_about_only_when_there_is_one_place_for_them() {
    let w = Work::new("moved");
    w.commit("a.rs", &text(40, &[]));
    w.write("a.rs", &text(40, &[(10, "save();"), (30, "send();")]));
    let repo = w.repo();
    let review = begin(&repo, &What::Working).unwrap();
    let (item, _) = bound(&repo, &review, vec![diff("a.rs", Side::New, 10, 10), diff("a.rs", Side::New, 30, 30), file("a.rs", 1, 2)]);
    assert_eq!(offers(&repo, &review, &item), [], "all are where they were");
    // Two lines more at the top, and the first text twice: only the second
    // one has a place, and the first has none though its number has one.
    w.write("a.rs", &format!("a\nb\n{}save();\n", text(40, &[(10, "save();"), (30, "send();")])));
    assert_eq!(names(&places(&repo, &review, &item)), ["stale"; 3]);
    assert_eq!(offers(&repo, &review, &item), [(1, diff("a.rs", Side::New, 32, 32)), (2, file("a.rs", 3, 4))]);
    // Committed, the diff has nothing of it any more, but the file does.
    w.git(&["commit", "-q", "-a", "-m", "Save"]);
    assert_eq!(offers(&repo, &review, &item), [(1, file("a.rs", 32, 32)), (2, file("a.rs", 3, 4))]);
    let mut moved = Item::clone(&item);
    moved.rebind(1, file("a.rs", 32, 32)).unwrap();
    let moved = Arc::new(moved);
    assert_eq!(names(&places(&repo, &review, &moved)), ["stale", "resolved", "stale"]);
    assert_eq!(moved.finding, item.finding, "what the agent said stays");
    // Gone, there is nothing to ask.
    std::fs::remove_file(w.0.join("a.rs")).unwrap();
    assert_eq!(offers(&repo, &review, &moved), []);
}

#[test]
fn a_link_out_of_the_repository_leads_nowhere() {
    let w = Work::new("outside");
    let out = std::env::temp_dir().join(format!("nyx-review-secret-{}", std::process::id()));
    std::fs::write(&out, "secret\n").unwrap();
    w.commit("a.rs", "a\n");
    std::os::unix::fs::symlink(&out, w.0.join("link")).unwrap();
    std::os::unix::fs::symlink("a.rs", w.0.join("near")).unwrap();
    let repo = w.repo();
    let review = begin(&repo, &What::Working).unwrap();
    let (item, warnings) = bound(&repo, &review, vec![file("link", 1, 1), file("near", 1, 1), file("a.rs", 1, 1)]);
    assert_eq!(warnings, ["link:1 is unavailable: it leads out of the repository"]);
    assert_eq!(names(&places(&repo, &review, &item)), ["unavailable", "resolved", "resolved"]);
    // One that was a file and is a link by now is not followed either.
    std::fs::remove_file(w.0.join("a.rs")).unwrap();
    std::os::unix::fs::symlink(&out, w.0.join("a.rs")).unwrap();
    assert_eq!(places(&repo, &review, &item)[2], Resolution::Unavailable("it leads out of the repository".into()));
    let held = format!("{item:?}{:?}", check(&repo, &review.0, &review.1, None, std::slice::from_ref(&item)).unwrap());
    assert!(!held.contains("secret\\n") && !held.contains("\"secret\""), "{held}");
    assert_eq!(inside(&w.0, "link"), Err(OUTSIDE));
    assert_eq!(inside(&w.0, "none"), Err(NONE));
    std::fs::remove_file(&out).unwrap();
}
