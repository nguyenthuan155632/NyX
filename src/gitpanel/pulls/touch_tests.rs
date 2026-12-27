//! What a write of the panel changes shows everywhere without `r`: on the
//! page where it was made, on the pages beneath it and in the other
//! sections, at once and after GitHub's late reads (`touch`). Answers are
//! given as the worker would; nothing is written to GitHub.

use std::time::{Duration, Instant, SystemTime};

use nyx_git::Error;
use nyx_git::github::{Attention, AttentionReason, Person, PrCounts, PrFilter, PrPage, PrState, PullRequestDetail, ReviewEvent, ReviewState, Reviewer, TimelineItem, Watch};

use super::super::github::{COUNTS_LANE, LANE, LIST_LANE, PULL_LANE, WRITE_LANE};
use super::super::list::Page;
use super::super::touch::{self, Patch, Touches};
use super::super::worker::{self, To};
use super::super::{Key, Mods, Section};
use super::review_tests::{review, reviewing};
use super::tests::{all_rows, back_to_list, cmd, counts, detail, drop_tasks, give, head, key, listing, open_page, opened, panel, pr_rows, waiting};
use crate::gitpanel::github::tests::{Temp, answer};
use crate::gitpanel::shared::epoch;
use crate::ui::git::pr::{FieldItem, PullKind};

/// #418 as someone else's pull request whose review is asked of the
/// viewer (you-dev).
fn asked_of_viewer(t: &Temp) -> PullRequestDetail {
    let mut d = detail(t);
    d.summary.viewer_is_author = false;
    d.summary.author = Person { login: "ana-dev".into(), name: Some("Ana Dev".into()) };
    d.summary.review_requested = true;
    d.reviewers.push(Reviewer { who: Person { login: "you-dev".into(), name: Some("You Dev".into()) }, team: false, state: ReviewState::Pending, requested: true, handle: "you-dev".into() });
    d
}

/// The reviewers of the page shown, by name, with what each says.
fn reviewers(p: &mut crate::gitpanel::Panel) -> Vec<(String, String)> {
    all_rows(p)
        .iter()
        .flat_map(|r| match &r.kind {
            PullKind::Field { items, .. } => items.clone(),
            _ => Vec::new(),
        })
        .filter_map(|i| match i {
            FieldItem::Person { name, word, .. } => Some((name, word)),
            FieldItem::Label { .. } => None,
        })
        .collect()
}

fn events(p: &mut crate::gitpanel::Panel) -> Vec<String> {
    all_rows(p)
        .iter()
        .filter_map(|r| match &r.kind {
            PullKind::Event { text, .. } => Some(text.iter().map(|s| s.text.as_str()).collect()),
            _ => None,
        })
        .collect()
}

/// The Review requested list's answer: the open list's #418.
fn for_review(t: &Temp) -> PrPage {
    let mut page = open_page(t);
    page.prs.retain(|p| p.number == 418);
    page.total = 1;
    page
}

/// Approve from the review (⌘↩, then ⌘↩ in the dialog): the page under
/// it, the lists, their counts and "Needs your attention" say so as soon
/// as GitHub took it, with no key pressed, and a read GitHub answers from
/// before the approval does not take it back.
#[test]
fn an_approval_shows_everywhere_at_once_and_stays() {
    let t = Temp::new("touch-approve");
    let d = asked_of_viewer(&t);
    let mut p = reviewing(&t, d.clone());
    // Asked of the viewer: in "Needs your attention", in the Review
    // requested list, counted on its chip.
    let row = open_page(&t).prs.into_iter().find(|r| r.number == 418).unwrap();
    p.env.github.attention = Some(vec![Attention { pr: row, reason: AttentionReason::ReviewRequested }]);
    let now = epoch(SystemTime::now());
    give(&mut p, LIST_LANE, "prs-review", Ok(listing(PrFilter::ReviewRequested, for_review(&t), None, now)));
    let before = counts(&t);
    drop_tasks(&mut p);
    // ⌘↩ asks, ⌘↩ approves.
    p.key(&Key::Enter, cmd());
    assert!(p.dialog.is_some());
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "rv-submit")]);
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "rv-submit", Ok((418u32, Ok::<_, Error>(()))));
    // Read again at once: the detail, the list shown, the counts and the
    // store; and twice more shortly (the store and the lists).
    let w = waiting(&p);
    for job in [(PULL_LANE, "pr-detail"), (LIST_LANE, "prs-open"), (COUNTS_LANE, "prs-counts")] {
        assert!(w.contains(&job), "{job:?} in {w:?}");
    }
    assert!(p.env.github.wanted() || w.contains(&(LANE, "gh-watch")), "{w:?}");
    assert_eq!(p.env.github.rechecks().len(), touch::RECHECKS.len());
    // The page under the review, before any read came: Approved, and the
    // review in the Conversation.
    // The review's bar, at once: the approval stands, so its button is off
    // and ⌘↩ asks nothing.
    let bar = review(&p).bar.unwrap();
    let approve = bar.buttons.last().unwrap();
    assert!(approve.button.disabled && approve.button.label == "Approved", "{approve:?}");
    assert!(bar.text.starts_with("You approved"), "{}", bar.text);
    p.key(&Key::Enter, cmd());
    assert!(p.dialog.is_none() && !waiting(&p).contains(&(WRITE_LANE, "rv-submit")));
    p.key(&Key::Escape, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::Detail("418".into()));
    let you = |p: &mut crate::gitpanel::Panel| reviewers(p).into_iter().find(|(n, _)| n == "You Dev").map(|(_, w)| w);
    assert_eq!(you(&mut p).as_deref(), Some("Approved"));
    assert!(events(&mut p).iter().any(|e| e == "You Dev approved" || e == "you approved"), "{:?}", events(&mut p));
    // "Needs your attention" no longer asks for the review.
    assert!(p.env.github.attention.as_ref().unwrap().iter().all(|a| a.pr.number != 418));
    // GitHub answers the read from before the approval: it stays.
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d.clone())));
    assert_eq!(you(&mut p).as_deref(), Some("Approved"), "a stale read does not undo it");
    give(&mut p, COUNTS_LANE, "prs-counts", Ok(before));
    // The lists: the row's review column, the Review requested chip and
    // list, the stale list read again included.
    back_to_list(&mut p);
    let r418 = pr_rows(&p).into_iter().find(|r| r.number == "#418").unwrap();
    assert_ne!(r418.review.text, "Your review");
    assert_eq!(r418.review.text, "Approved");
    assert_eq!(head(&p).chips[2].count, Some(before.review_requested - 1));
    give(&mut p, LIST_LANE, "prs-review", Ok(listing(PrFilter::ReviewRequested, for_review(&t), None, now)));
    key(&mut p, "3");
    assert!(pr_rows(&p).iter().all(|r| r.number != "#418"), "no longer asked of the viewer");
    // A watch read from before the approval: still not asked.
    let row = open_page(&t).prs.into_iter().find(|r| r.number == 418).unwrap();
    p.env.github.attention = None;
    let mut watched = answer(To::Panel, LANE, "gh-watch", Ok(Watch { attention: vec![Attention { pr: row, reason: AttentionReason::ReviewRequested }], branches: Vec::new() }));
    watched.stamp.generation = p.hub.generation();
    p.deliver(watched);
    assert!(p.env.github.attention.as_ref().unwrap().iter().all(|a| a.pr.number != 418));
    // The rechecks: the lists and the page are read again shortly, on
    // their own.
    drop_tasks(&mut p);
    p.github_due(Instant::now() + touch::RECHECKS[0] + Duration::from_millis(100), true);
    let w = waiting(&p);
    assert!(w.contains(&(LIST_LANE, "prs-review")), "{w:?}");
    assert!(w.contains(&(PULL_LANE, "pr-detail")), "{w:?}");
}

/// What each write touches, as a table of its own (a write added
/// without a row here fails), and the reads touch nothing.
#[test]
fn every_write_says_what_it_touches() {
    let all = |pr, files, lists, hub, status, refs| Touches { pr, files, lists, hub, status, refs };
    let (y, n) = (true, false);
    let want: &[(&str, Touches)] = &[
        ("rv-submit", all(y, n, y, y, n, n)),
        ("rv-discard", all(y, n, n, n, n, n)),
        ("rv-comment", all(y, n, n, n, n, n)),
        ("rv-reply", all(y, n, y, n, n, n)),
        ("rv-resolve", all(y, n, n, n, n, n)),
        ("rv-viewed", all(n, y, n, n, n, n)),
        ("pr-comment", all(y, n, y, n, n, n)),
        ("pr-reply", all(y, n, y, n, n, n)),
        ("pr-edit", all(y, n, y, y, n, n)),
        ("pr-delete", all(y, n, y, n, n, n)),
        ("pr-react", all(y, n, n, n, n, n)),
        ("pr-resolve", all(y, n, n, n, n, n)),
        ("pr-request", all(y, n, y, y, n, n)),
        ("pr-rerun", all(y, n, y, y, n, n)),
        ("pr-state", all(y, n, y, y, n, n)),
        ("pr-merge", all(y, n, y, y, y, y)),
        ("pr-auto", all(y, n, y, n, n, n)),
        ("pr-checkout", all(n, n, n, y, y, y)),
        ("pr-new-create", all(n, n, y, y, n, n)),
        ("pr-new-push", all(y, n, y, y, y, y)),
        ("stage", all(n, n, n, n, y, n)),
        ("unstage", all(n, n, n, n, y, n)),
        ("stage_all", all(n, n, n, n, y, n)),
        ("discard", all(n, n, n, n, y, n)),
        ("undo_discard", all(n, n, n, n, y, n)),
        ("commit", all(n, n, n, n, y, y)),
        ("checkout", all(n, n, n, n, y, y)),
        ("fetch", all(n, n, n, n, y, y)),
        ("pull", all(n, n, n, n, y, y)),
        ("push", all(y, n, y, y, y, y)),
        ("force_push", all(y, n, y, y, y, y)),
        ("delete_remote", all(y, n, y, y, y, y)),
        ("create", all(n, n, n, n, y, y)),
        ("rename", all(n, n, n, y, y, y)),
        ("delete", all(n, n, n, y, y, y)),
        ("branch_here", all(n, n, n, n, y, y)),
        ("tag_here", all(n, n, n, n, n, y)),
    ];
    assert_eq!(touch::WRITES.len(), want.len(), "a write with no row in this table");
    for (tag, t) in want {
        assert_eq!(touch::of(tag), Some(*t), "{tag}");
    }
    for read in ["pr-detail", "pr-files", "prs-open", "prs-counts", "prs-kept", "rv-files", "rv-diff", "status", "log", "branches", "gh-watch", "pr-new-prep", "scope_branches"] {
        assert_eq!(touch::of(read), None, "{read}");
    }
}

/// The section a write's answer goes to.
fn section_of(tag: &str) -> Section {
    match tag {
        t if t.starts_with("rv-") || t.starts_with("pr-") => Section::PullRequests,
        "create" | "rename" | "delete" | "checkout" | "delete_remote" => Section::Branches,
        "branch_here" | "tag_here" => Section::Commits,
        _ => Section::Overview,
    }
}

/// The seam: every write's answer, from whichever section, makes each
/// store it touches read again: the pull request shown (its page is under
/// the list), the lists, GitHub's shared data, the status; and nothing
/// it does not touch. A failed answer too (a write that timed out may
/// still have been made).
#[test]
fn each_write_reads_again_what_it_touches() {
    let t = Temp::new("touch-seam");
    let d = detail(&t);
    let mut p = opened(&t);
    for (tag, touches) in touch::WRITES {
        drop_tasks(&mut p);
        // The page reads nothing now; GitHub's shared data is not asked.
        give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d.clone())));
        drop_tasks(&mut p);
        let started = Instant::now();
        let mut done = answer(To::Screen(section_of(tag)), worker::INDEX, tag, Err::<(), _>(Error::Other("not run".into())));
        done.stamp.generation = p.hub.generation();
        p.deliver(done);
        let w = waiting(&p);
        assert_eq!(w.contains(&(PULL_LANE, "pr-detail")), touches.pr, "{tag}: the page, {w:?}");
        assert_eq!(w.contains(&(LIST_LANE, "prs-open")), touches.lists, "{tag}: the list, {w:?}");
        assert_eq!(w.contains(&(worker::INDEX, "status")), touches.status, "{tag}: the status, {w:?}");
        let rechecked = p.env.github.rechecks().first().is_some_and(|&at| at >= started + touch::RECHECKS[0]);
        assert_eq!(rechecked, touches.hub, "{tag}: GitHub's shared data");
        // The first recheck is the event loop's deadline (with no key it
        // still comes), once the reads out now have answered.
        if touches.pr || touches.lists {
            give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d.clone())));
            let now = Instant::now();
            let at = p.github_due(now, true);
            assert!(at.is_some_and(|at| at > now && at <= now + touch::RECHECKS[0]), "{tag}: the wake-up {:?}", at.map(|a| a - now));
        }
    }
}

/// `r` on the Overview reads GitHub's shared data again (the attention
/// rows, the branch chips), not only the status; ⌃R on a pull request's
/// page reads the page and the lists from GitHub, not from memory.
#[test]
fn reading_again_reads_github() {
    let t = Temp::new("touch-r");
    let mut p = panel(&t, "");
    p.go(Section::Overview);
    drop_tasks(&mut p);
    // The store's first read answered: none is out.
    let mut watched = answer(To::Panel, LANE, "gh-watch", Ok(Watch { attention: Vec::new(), branches: Vec::new() }));
    watched.stamp.generation = p.hub.generation();
    p.deliver(watched);
    drop_tasks(&mut p);
    key(&mut p, "r");
    let w = waiting(&p);
    assert!(w.contains(&(LANE, "gh-watch")) && w.contains(&(worker::INDEX, "status")), "{w:?}");
    let mut p = opened(&t);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, detail(&t))));
    drop_tasks(&mut p);
    // ⌘R is the app's Reload: the panel leaves it alone.
    assert_eq!(p.key(&Key::Char("r".into()), cmd()), super::super::Outcome::Unhandled);
    p.key(&Key::Char("r".into()), Mods { ctrl: true, ..Mods::default() });
    let w = waiting(&p);
    assert!(w.contains(&(PULL_LANE, "pr-detail")) && w.contains(&(LIST_LANE, "prs-open")), "{w:?}");
    assert!(p.dialog.is_none() && !p.screens[1].editing(&p.stacks[1].top().page), "⌃R opens no reply");
    // The header's ↻ does the same.
    drop_tasks(&mut p);
    p.click_action(super::super::pull::REFRESH);
    assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")));
    // The window back to the front: the status; the page just read is
    // not read again (it is after `BACK_AFTER` seconds).
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, detail(&t))));
    drop_tasks(&mut p);
    p.came_back();
    let w = waiting(&p);
    assert!(w.contains(&(worker::INDEX, "status")) && !w.contains(&(PULL_LANE, "pr-detail")), "{w:?}");
}

/// The patches themselves: what each changes, and when a read says so.
#[test]
fn patches_change_what_they_say() {
    let t = Temp::new("touch-patch");
    let d = asked_of_viewer(&t);
    let pending = d.pending_review.as_ref().map(|p| p.id.clone());
    let approve = Patch::Reviewed { viewer: "you-dev".into(), event: ReviewEvent::Approve, body: "LGTM".into(), pending: pending.clone(), at: 1_700_000_000 };
    assert!(!approve.reflected(&d));
    let mut a = d.clone();
    approve.detail(&mut a);
    assert!(approve.reflected(&a));
    let you = a.reviewers.iter().find(|r| r.handle == "you-dev").unwrap();
    assert_eq!((you.state, you.requested), (ReviewState::Approved, false));
    assert!(a.pending_review.is_none() && a.threads.iter().all(|t| !t.pending()));
    assert!(matches!(a.timeline.last(), Some(TimelineItem::Review(r)) if r.state == ReviewState::Approved && r.body == "LGTM"));
    assert!(!a.summary.review_requested && a.summary.approved_by.iter().any(|p| p.login == "you-dev"));
    // A pending review started since (another id) stays pending.
    let mut b = d.clone();
    b.pending_review.as_mut().unwrap().id = "PRR_started_since".into();
    approve.detail(&mut b);
    assert!(b.pending_review.is_some());
    // Laid twice, it is there once.
    approve.detail(&mut a);
    assert_eq!(a.timeline.iter().filter(|i| matches!(i, TimelineItem::Review(r) if r.body == "LGTM")).count(), 1);
    // A comment leaves an approval as it was.
    let comment = Patch::Reviewed { viewer: "you-dev".into(), event: ReviewEvent::Comment, body: String::new(), pending: None, at: 1_700_000_100 };
    comment.detail(&mut a);
    assert_eq!(a.reviewers.iter().find(|r| r.handle == "you-dev").unwrap().state, ReviewState::Approved);
    // Lists: a review leaves Review requested; a close leaves the open
    // lists; a merge counts.
    let row = d.summary.clone();
    assert_eq!(approve.belongs(PrFilter::ReviewRequested, &row), Some(false));
    assert_eq!(approve.belongs(PrFilter::Open, &row), None);
    let close = Patch::State(PrState::Closed);
    for f in [PrFilter::Open, PrFilter::Mine, PrFilter::ReviewRequested, PrFilter::Draft] {
        assert_eq!(close.belongs(f, &row), Some(false), "{f:?}");
    }
    let c = PrCounts { open: 5, mine: 2, review_requested: 1, draft: 1, merged: 9 };
    let mut mine = row.clone();
    mine.viewer_is_author = true;
    mine.state = PrState::Open;
    assert_eq!(Patch::State(PrState::Merged).counts(c, Some(&mine), true), PrCounts { open: 4, mine: 1, review_requested: 0, draft: 1, merged: 10 });
    mine.state = PrState::Draft;
    assert_eq!(Patch::State(PrState::Open).counts(c, Some(&mine), false), PrCounts { draft: 0, ..c });
    assert_eq!(approve.counts(c, Some(&d.summary), false), PrCounts { review_requested: 0, ..c });
    let mut titled = d.clone();
    Patch::Title("New title".into()).detail(&mut titled);
    assert_eq!(titled.summary.title, "New title");
}
