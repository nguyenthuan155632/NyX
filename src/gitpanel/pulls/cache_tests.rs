//! What the Pull requests section keeps on disk: a pull request's page
//! and its review show at once from what was read last time, and are
//! read again all the same; a diff at a head is never read twice. Answers
//! are given as the worker would; the jobs that only read or write the
//! cache folder (a temporary one) run for real; gh is a fake that writes
//! down what it was asked, never the network.

use std::path::PathBuf;
use std::time::SystemTime;

use nyx_git::github::{Cached, GitHub, Person, PullRequestDetail, ReviewState, Reviewer};
use nyx_git::{Diff, DiffLimits, parse_diff};

use super::super::github::tests::{Temp, fake_gh, handle};
use super::super::github::{CACHE_LANE, COUNTS_LANE, DETAIL_BOUND, DETAIL_GROUP, DIFF_BOUND, DIFF_GROUP, DIFF_LANE, FILES_LANE, LIST_LANE, PULL_LANE, Store, WRITE_LANE};
use super::super::{Key, Mods, Panel, Section};
use super::tests::{cmd, counts, detail, drop_tasks, give, listing, open_page, panel, waiting};
use super::*;
use crate::ui::git::pr::PullKind;

/// An open panel signed in through a fake gh, keeping what it reads under
/// a folder of `t`; the handle and the folder.
fn kept_panel(t: &Temp) -> (Panel, GitHub, PathBuf) {
    let mut p = panel(t, "");
    let gh = handle(fake_gh(t, ""));
    let dir = t.0.join("cache");
    p.env.github = Store::new(Some(dir.clone()));
    p.env.github.set_ready(gh.clone(), "you-dev");
    (p, gh, dir)
}

/// The list read, then ↩ on #418: its page asked for.
fn open_418(p: &mut Panel, t: &Temp) {
    p.go(Section::PullRequests);
    give(p, COUNTS_LANE, "prs-counts", Ok(counts(t)));
    give(p, LIST_LANE, "prs-open", Ok(listing(PrFilter::Open, open_page(t), None, epoch(SystemTime::now()))));
    super::tests::key(p, "j");
    drop_tasks(p);
    p.key(&Key::Enter, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::Detail("418".into()));
}

/// Run every waiting job `lane`/`tag` for real, and give their answers;
/// on the cache's lane, every job waiting behind them too (one runs at a
/// time). How many ran of `tag`.
fn run(p: &mut Panel, lane: &str, tag: &str) -> usize {
    let mut n = 0;
    loop {
        let tasks: Vec<_> = {
            let mut ts = p.manual.tasks.lock().unwrap();
            let (mine, rest) = std::mem::take(&mut *ts).into_iter().partition(|t| t.lane() == lane && (t.tag() == tag || lane == CACHE_LANE));
            *ts = rest;
            mine
        };
        if tasks.is_empty() {
            return n;
        }
        for task in tasks {
            n += usize::from(task.tag() == tag);
            if let Some(d) = p.hub.receive(task.run()) {
                p.deliver(d);
            }
        }
    }
}

/// The page's title is (the start of) `want`: a long one wraps.
fn shows(p: &Panel, want: &str) -> bool {
    title(p).is_some_and(|t| !t.is_empty() && want.starts_with(&t))
}

fn title(p: &Panel) -> Option<String> {
    match p.view(1.0).screen.body {
        Body::Pull(v) => v.rows.into_iter().find_map(|(_, r)| if let PullKind::Title { text, .. } = r.kind { Some(text) } else { None }),
        _ => None,
    }
}

/// The page shows what was read last time at once; GitHub is read all
/// the same and its answer replaces it, and is what is kept after.
#[test]
fn a_pull_request_shows_from_disk_then_from_github() {
    let t = Temp::new("kept-detail");
    let (mut p, gh, dir) = kept_panel(&t);
    let mut old = detail(&t);
    old.summary.title = "As it was an hour ago".into();
    gh.save_in_group(&dir, DETAIL_GROUP, "418", &Cached { value: old.clone(), fetched_at: epoch(SystemTime::now()) - 3600 }, DETAIL_BOUND).unwrap();
    open_418(&mut p, &t);
    let w = waiting(&p);
    assert!(w.contains(&(CACHE_LANE, "pr-kept")), "{w:?}");
    assert!(w.contains(&(PULL_LANE, "pr-detail")), "a copy on disk is no reason not to read: {w:?}");
    assert_eq!(run(&mut p, CACHE_LANE, "pr-kept"), 1);
    assert!(shows(&p, "As it was an hour ago"), "at once, before GitHub answers: {:?}", title(&p));
    assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")), "still read");
    let fresh = detail(&t);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, fresh.clone())));
    assert!(shows(&p, &fresh.summary.title), "{:?}", title(&p));
    assert!(!p.view(1.0).screen.stale);
    // What GitHub said is kept for next time.
    assert_eq!(run(&mut p, CACHE_LANE, "pr-save"), 1);
    assert!(gh.load_in_group::<PullRequestDetail>(&dir, DETAIL_GROUP, "418").is_some_and(|c| c.value == fresh));
    // A copy from disk that comes late never hides GitHub's.
    give(&mut p, CACHE_LANE, "pr-kept", Ok((418u32, Some(Cached { value: old, fetched_at: 0 }))));
    assert!(shows(&p, &fresh.summary.title), "{:?}", title(&p));
    // Back to the list and in again: no Loading, nothing asked of the disk.
    p.key(&Key::Escape, Mods::default());
    drop_tasks(&mut p);
    p.key(&Key::Enter, Mods::default());
    assert!(title(&p).is_some());
    assert!(!waiting(&p).contains(&(CACHE_LANE, "pr-kept")));
}

/// Another repository's copy of #418 is never shown, nor one that cannot
/// be read (an older shape): the page waits for GitHub as before.
#[test]
fn a_copy_of_another_repository_or_unreadable_is_ignored() {
    let t = Temp::new("kept-other");
    let (mut p, gh, dir) = kept_panel(&t);
    let other = GitHub::new("github.com", "someone", "else").unwrap();
    other.save_in_group(&dir, DETAIL_GROUP, "418", &Cached { value: detail(&t), fetched_at: 1 }, DETAIL_BOUND).unwrap();
    open_418(&mut p, &t);
    run(&mut p, CACHE_LANE, "pr-kept");
    assert_eq!(title(&p), None);
    assert!(matches!(p.view(1.0).screen.body, Body::Loading { .. }));
    // An unreadable file: the same, and GitHub's answer writes over it.
    let path = dir.join("github.com_nyx-term_nyx_pr-418.value.json");
    std::fs::write(&path, r#"{"format":1,"repo":"github.com/nyx-term/nyx","value":{"older":true},"fetched_at":1}"#).unwrap();
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, detail(&t))));
    assert_eq!(run(&mut p, CACHE_LANE, "pr-save"), 1);
    assert!(gh.load_in_group::<PullRequestDetail>(&dir, DETAIL_GROUP, "418").is_some_and(|c| c.value == detail(&t)));
}

/// An approval shows at once and is kept on disk as shown; a read GitHub
/// answers from before it neither takes it back on the page nor on disk.
#[test]
fn a_write_is_kept_and_an_older_read_does_not_undo_it() {
    let t = Temp::new("kept-approve");
    let (mut p, gh, dir) = kept_panel(&t);
    let mut d = detail(&t);
    d.summary.viewer_is_author = false;
    d.summary.author = Person { login: "ana-dev".into(), name: Some("Ana Dev".into()) };
    d.summary.review_requested = true;
    d.reviewers.push(Reviewer { who: Person { login: "you-dev".into(), name: Some("You Dev".into()) }, team: false, state: ReviewState::Pending, requested: true, handle: "you-dev".into() });
    open_418(&mut p, &t);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d.clone())));
    drop_tasks(&mut p);
    p.key(&Key::Char("R".into()), Mods { shift: true, ..Mods::default() });
    drop_tasks(&mut p);
    p.key(&Key::Enter, cmd());
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "rv-submit")]);
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "rv-submit", Ok((418u32, Ok::<_, Error>(()))));
    let you = |d: &PullRequestDetail| d.reviewers.iter().find(|r| r.who.login == "you-dev").map(|r| r.state);
    // GitHub answers the read from before the approval.
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d.clone())));
    assert!(run(&mut p, CACHE_LANE, "pr-save") >= 1);
    let kept = gh.load_in_group::<PullRequestDetail>(&dir, DETAIL_GROUP, "418").unwrap().value;
    assert_eq!(you(&kept), Some(ReviewState::Approved), "the copy on disk has the approval");
}

const DIFF_TEXT: &str = "\
diff --git a/src/a.rs b/src/a.rs
index 2222222..3333333 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,2 +1,2 @@
 fn a() {}
-fn b() {}
+fn c() {}
";

fn a_diff() -> Diff {
    parse_diff(DIFF_TEXT.as_bytes(), DiffLimits::default())
}

/// What the fake gh was asked, one argument a line.
fn asked(t: &Temp) -> String {
    std::fs::read_to_string(t.0.join("args")).unwrap_or_default()
}

/// The review's diff at a head read before comes from disk, gh never
/// asked; at another head, or on ⌃R, it is read from GitHub.
#[test]
fn a_diff_at_a_head_is_read_once() {
    let t = Temp::new("kept-diff");
    let (mut p, gh, dir) = kept_panel(&t);
    let d = detail(&t);
    let head = d.head_sha.clone();
    gh.save_in_group(&dir, DIFF_GROUP, &format!("418-{head}"), &Cached { value: a_diff(), fetched_at: 1 }, DIFF_BOUND).unwrap();
    open_418(&mut p, &t);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d.clone())));
    drop_tasks(&mut p);
    p.key(&Key::Char("R".into()), Mods { shift: true, ..Mods::default() });
    assert!(waiting(&p).contains(&(DIFF_LANE, "rv-diff")));
    run(&mut p, DIFF_LANE, "rv-diff");
    assert!(!asked(&t).contains("diff"), "gh was not asked: {}", asked(&t));
    give(&mut p, FILES_LANE, "rv-files", Ok((418u32, Some(head.clone()), nyx_git::github::PrFiles { files: Vec::new() })));
    let Body::Review(v) = p.view(1.0).screen.body else { panic!() };
    assert!(!matches!(v.diff, crate::ui::git::review::DiffPart::Loading(_)), "the diff shows");
    // ⌃R: read from GitHub whatever was kept.
    drop_tasks(&mut p);
    p.key(&Key::Char("r".into()), Mods { ctrl: true, ..Mods::default() });
    run(&mut p, DIFF_LANE, "rv-diff");
    assert!(asked(&t).contains("diff"), "{}", asked(&t));
    // Another head: not the copy of this one.
    let _ = std::fs::remove_file(t.0.join("args"));
    let mut moved = d.clone();
    moved.head_sha = "f".repeat(40);
    drop_tasks(&mut p);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, moved)));
    run(&mut p, DIFF_LANE, "rv-diff");
    assert!(asked(&t).contains("diff"), "a new head is read: {}", asked(&t));
}

/// A diff held this session is not read again, even from disk, when the
/// review of its pull request opens again at the same head, after another
/// pull request's review.
#[test]
fn a_diff_held_is_shown_again_without_a_read() {
    let t = Temp::new("held-diff");
    let (mut p, _gh, _dir) = kept_panel(&t);
    let d = detail(&t);
    let shift = Mods { shift: true, ..Mods::default() };
    open_418(&mut p, &t);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d.clone())));
    drop_tasks(&mut p);
    p.key(&Key::Char("R".into()), shift);
    give(&mut p, DIFF_LANE, "rv-diff", Ok((418u32, Some(d.head_sha.clone()), std::sync::Arc::new(a_diff()))));
    // #412's review.
    super::tests::back_to_list(&mut p);
    super::tests::key(&mut p, "j");
    p.key(&Key::Enter, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::Detail("412".into()));
    let mut other = d.clone();
    other.summary.number = 412;
    other.head_sha = "e".repeat(40);
    give(&mut p, PULL_LANE, "pr-detail", Ok((412u32, other.clone())));
    drop_tasks(&mut p);
    p.key(&Key::Char("R".into()), shift);
    assert!(waiting(&p).contains(&(DIFF_LANE, "rv-diff")), "{:?}", waiting(&p));
    give(&mut p, DIFF_LANE, "rv-diff", Ok((412u32, Some(other.head_sha.clone()), std::sync::Arc::new(Diff::default()))));
    // #418's again: its diff at once, nothing read.
    super::tests::back_to_list(&mut p);
    super::tests::key(&mut p, "k");
    drop_tasks(&mut p);
    p.key(&Key::Enter, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::Detail("418".into()));
    drop_tasks(&mut p);
    p.key(&Key::Char("R".into()), shift);
    assert_eq!(p.stacks[1].top().page, Page::Detail("418:review".into()));
    assert!(!waiting(&p).contains(&(DIFF_LANE, "rv-diff")), "{:?}", waiting(&p));
    let files = nyx_git::github::PrFiles { files: vec![nyx_git::github::PrFile { path: "src/a.rs".into(), status: nyx_git::FileStatus::Modified, additions: 1, deletions: 1, viewed: nyx_git::github::FileViewed::Unviewed }] };
    give(&mut p, FILES_LANE, "rv-files", Ok((418u32, Some(d.head_sha.clone()), files)));
    let Body::Review(v) = p.view(1.0).screen.body else { panic!() };
    assert!(matches!(v.diff, crate::ui::git::review::DiffPart::Diff(_)), "the diff held shows");
}
