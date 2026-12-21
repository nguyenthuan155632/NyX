//! The Pull requests section and a pull request's page, through the
//! panel: answers made from nyx-git's GitHub fixtures with a fake `gh`
//! (no network), given to the screen as the worker would.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use nyx_git::github::{Attention, BranchPr, CheckState, MergeState, Mergeable, PrCounts, PrFilter, PrPage, PullRequestDetail, ReviewState, merge_box};
use nyx_git::{Head, Status};

use super::super::github::tests::{Temp, answer, fake_gh, handle, parsed};
use super::super::github::{Access, FILES_LANE, LIST_LANE, PULL_LANE, WRITE_LANE};
use super::super::shared::Loaded;
use super::super::worker::To;
use super::super::{Field, Outcome, Panel, Repo, Section};
use super::*;
use crate::ui::git::pr::{Dock, FieldItem, PullKind, PullRow};
use crate::ui::git::{Block, RowView};

const PR: To = To::Screen(Section::PullRequests);

pub(super) fn status() -> Status {
    Status {
        head: Head::Branch { name: "feat/history-palette".into(), sha: Some("7be0d14".into()) },
        upstream: None,
        base: Some("main".into()),
        last_fetch: None,
        operation: None,
        staged: Vec::new(),
        unstaged: Vec::new(),
        untracked: Vec::new(),
    }
}

/// An open, focused panel on a repository (not read from disk), signed in
/// to GitHub through a gh that answers `fixture`.
pub(super) fn panel(t: &Temp, fixture: &str) -> Panel {
    let mut p = Panel::default();
    p.set_window(1440.0, 900.0);
    let root = PathBuf::from("/nonexistent/nyx-pulls-test");
    p.env.repo = Repo { dir: Some(root.clone()), root: Some(root.clone()), branch: None };
    p.hub.set_place(Some(root));
    p.open = true;
    p.focused = true;
    p.env.git.loaded(Ok(Loaded { status: status(), has_remote: true }));
    p.env.github = super::super::github::Store::new(None);
    p.env.github.set_ready(handle(fake_gh(t, fixture)), "you-dev");
    p
}

/// The answer to the job `lane`/`tag` the hub started, as the worker would
/// give it: the lane is free after it, and a stale one is dropped.
pub(super) fn give<T: std::any::Any + Send>(p: &mut Panel, lane: &'static str, tag: &'static str, v: Result<T, Error>) {
    let task = {
        let mut ts = p.manual.tasks.lock().unwrap();
        ts.iter().position(|t| t.lane() == lane && t.tag() == tag).map(|i| ts.remove(i))
    };
    let mut d = answer(PR, lane, tag, v);
    match task {
        Some(t) => {
            d.stamp = t.stamp;
            d.to = t.to;
            if let Some(d) = p.hub.receive(d) {
                p.deliver(d);
            }
        }
        None => p.deliver(d),
    }
}

/// Forget the jobs started (never run), their lanes freed.
pub(super) fn drop_tasks(p: &mut Panel) {
    loop {
        let tasks: Vec<_> = std::mem::take(&mut *p.manual.tasks.lock().unwrap());
        if tasks.is_empty() {
            return;
        }
        for t in tasks {
            let _ = p.hub.receive(t.failed(Error::Other("not run".into())));
        }
    }
}

pub(super) fn key(p: &mut Panel, k: &str) -> Outcome {
    p.key(&Key::Char(k.into()), Mods::default())
}

pub(super) fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

/// The open list, read from the fixture.
pub(super) fn open_page(_t: &Temp) -> PrPage {
    parsed("list-open.json", |gh| gh.pull_requests(PrFilter::Open, PrSort::Updated, None).unwrap())
}

pub(super) fn counts(_t: &Temp) -> PrCounts {
    parsed("counts.json", |gh| gh.pr_counts().unwrap())
}

pub(super) fn listing(filter: PrFilter, page: PrPage, offline: Option<String>, fetched_at: i64) -> Listing {
    Listing { filter, sort: PrSort::Updated, page, more: false, read: 0, fetched_at, offline }
}

/// The panel on Pull requests with the open list and the counts read.
pub(super) fn listed(t: &Temp) -> Panel {
    let mut p = panel(t, "");
    p.go(Section::PullRequests);
    let now = epoch(SystemTime::now());
    give(&mut p, super::super::github::COUNTS_LANE, "prs-counts", Ok(counts(t)));
    give(&mut p, LIST_LANE, "prs-open", Ok(listing(PrFilter::Open, open_page(t), None, now - 120)));
    p
}

fn rows(p: &Panel) -> Vec<RowView> {
    match p.view(1.0).screen.body {
        Body::Rows(r) => r,
        other => panic!("{other:?}"),
    }
}

pub(super) fn pr_rows(p: &Panel) -> Vec<Row> {
    rows(p)
        .into_iter()
        .filter_map(|r| match r {
            RowView::Pr(Line::Row(r)) => Some(r),
            _ => None,
        })
        .collect()
}

pub(super) fn head(p: &Panel) -> Head2 {
    match rows(p).into_iter().next() {
        Some(RowView::Pr(Line::Head(h))) => h,
        other => panic!("{other:?}"),
    }
}

type Head2 = crate::ui::git::pr::Head;

pub(super) fn waiting(p: &Panel) -> Vec<(&'static str, &'static str)> {
    p.manual.waiting()
}

#[test]
fn going_to_the_section_reads_its_list_once() {
    let t = Temp::new("go");
    let mut p = panel(&t, "");
    assert!(waiting(&p).iter().all(|(lane, _)| *lane != LIST_LANE));
    p.go(Section::PullRequests);
    let w = waiting(&p);
    assert!(w.contains(&(super::super::github::COUNTS_LANE, "prs-counts")) && w.contains(&(LIST_LANE, "prs-open")), "{w:?}");
    // Before the answer: the skeleton and what is read.
    assert_eq!(p.view(1.0).screen.body, Body::Loading { text: "Fetching pull requests from GitHub…".into(), icon: Icon::PullRequest });
    // Back and forth soon after: not read again.
    drop_tasks(&mut p);
    p.go(Section::Overview);
    p.go(Section::PullRequests);
    assert!(!waiting(&p).contains(&(LIST_LANE, "prs-open")));
}

/// Run the waiting job `lane`/`tag` for real and give its answer.
fn run_job(p: &mut Panel, lane: &str, tag: &str) {
    let task = {
        let mut ts = p.manual.tasks.lock().unwrap();
        let i = ts.iter().position(|t| t.lane() == lane && t.tag() == tag).unwrap_or_else(|| panic!("no {lane}/{tag}"));
        ts.remove(i)
    };
    if let Some(d) = p.hub.receive(task.run()) {
        p.deliver(d);
    }
}

/// The list as last read shows at once from disk, before gh has said who
/// is signed in and while GitHub is read; GitHub's answer replaces it.
#[test]
fn the_kept_list_shows_before_github_answers() {
    let t = Temp::new("kept");
    let gh = handle(fake_gh(&t, ""));
    let dir = t.0.join("cache");
    let page = open_page(&t);
    gh.save_list(&dir, PrFilter::Open, PrSort::Updated, &nyx_git::github::Cached { value: page.clone(), fetched_at: epoch(SystemTime::now()) - 600 }).unwrap();
    gh.save_value(&dir, "counts", &nyx_git::github::Cached { value: counts(&t), fetched_at: 1 }).unwrap();
    let mut p = panel(&t, "");
    p.env.github = super::super::github::Store::new(Some(dir));
    p.env.github.set_located(gh.clone());
    p.go(Section::PullRequests);
    let w = waiting(&p);
    assert!(w.contains(&(super::super::github::CACHE_LANE, "prs-kept")), "{w:?}");
    assert!(!w.contains(&(LIST_LANE, "prs-open")), "GitHub waits for the check");
    run_job(&mut p, super::super::github::CACHE_LANE, "prs-kept");
    assert_eq!(pr_rows(&p).len(), page.prs.len(), "the kept rows, at once");
    let h = head(&p);
    assert_eq!(h.chips[0].count, Some(7), "and the kept counts");
    let meta: String = h.meta.iter().map(|s| s.text.as_str()).collect();
    assert!(meta.starts_with("Updated 10m ago · refreshing… · "), "{meta}");
    assert_eq!(p.view(1.0).screen.banner, None, "not an error, not offline");
    // Signed in: GitHub is read, the kept rows stay until it answers.
    p.env.github.set_ready(gh, "you-dev");
    key(&mut p, "r");
    assert!(waiting(&p).contains(&(LIST_LANE, "prs-open")));
    assert_eq!(pr_rows(&p).len(), page.prs.len());
    let mut fresh = page.clone();
    fresh.prs.truncate(1);
    give(&mut p, LIST_LANE, "prs-open", Ok(listing(PrFilter::Open, fresh, None, epoch(SystemTime::now()))));
    assert_eq!(pr_rows(&p).len(), 1);
    let meta: String = head(&p).meta.iter().map(|s| s.text.as_str()).collect();
    assert!(!meta.contains("refreshing"), "{meta}");
    // A late answer from disk never hides GitHub's.
    give(&mut p, super::super::github::CACHE_LANE, "prs-kept", Ok(Kept { filter: PrFilter::Open, sort: PrSort::Updated, list: Some(nyx_git::github::Cached { value: page, fetched_at: 0 }), counts: None }));
    assert_eq!(pr_rows(&p).len(), 1);
}

#[test]
fn rows_say_state_checks_review_and_comments() {
    let t = Temp::new("rows");
    let p = listed(&t);
    let rs = pr_rows(&p);
    assert_eq!(rs.iter().map(|r| r.number.as_str()).collect::<Vec<_>>(), ["#418", "#412", "#409", "#407", "#405"]);
    let r = &rs[0];
    assert_eq!(r.title, "Add fuzzy history palette (⌃R) with per-directory ranking");
    assert_eq!((r.icon, r.tone), (Icon::PullRequest, Tone::Mint));
    // The head, and "→ base" kept apart (whole, after the head cut in its
    // middle); none when the base is the default branch.
    assert_eq!((r.branches.as_str(), r.base.as_str()), ("feat/history-palette", "→ main"));
    // What needs eyes, counted: one failing.
    assert_eq!(r.checks, Cell { icon: Some(Icon::Cross), tone: Tone::Danger, text: "1".into(), mono: true });
    assert_eq!(r.review.text, "Review pending");
    assert_eq!(r.comments.as_ref().map(|c| c.text.as_str()), Some("6"));
    assert_eq!(r.files, None);
    assert_eq!(r.author.as_deref(), Some("You Dev"));
    // Large ones say how many files; your review is blue.
    assert_eq!(rs[1].files.as_deref(), Some("43 files"));
    assert_eq!((rs[1].review.text.as_str(), rs[1].review.tone), ("Your review", Tone::Blue));
    // Checks still running are amber; a draft has its chip and no checks.
    assert_eq!(rs[2].checks.tone, Tone::Amber);
    assert!(rs[2].checks.text.starts_with("● "), "pending: a dot and how many");
    assert!(rs[3].draft);
    assert_eq!(rs[3].checks.text, "—");
    assert_eq!(rs[3].review.text, "Draft");
    assert_eq!(rs[4].review.tone, Tone::Orange);
    // The chips with their counts and keys, and the line under them.
    let h = head(&p);
    assert_eq!(h.chips.iter().map(|c| (c.label.as_str(), c.count, c.key.as_str(), c.selected)).collect::<Vec<_>>(), [
        ("Open", Some(7), "1", true),
        ("Mine", Some(2), "2", false),
        ("Review requested", Some(1), "3", false),
        ("Draft", Some(1), "4", false),
        ("Merged", Some(128), "5", false),
    ]);
    let meta: String = h.meta.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(meta, "Updated 2m ago · 7 open · nyx-term/nyx on GitHub");
    // More to read: the last row says so.
    assert_eq!(rows(&p).last(), Some(&RowView::Pr(Line::More("More below".into()))));
}

#[test]
fn narrow_drops_comments_then_the_authors_name() {
    let t = Temp::new("narrow");
    let mut p = listed(&t);
    p.set_window(1100.0, 900.0);
    let r = &pr_rows(&p)[0];
    assert_eq!(r.comments, None);
    assert_eq!(r.author, None);
    // The avatar stays, and so do the checks and the review.
    assert_eq!(r.avatar, "You Dev");
    assert_eq!(r.review.text, "Review pending");
    // Counts on the chips go too.
    assert!(head(&p).chips.iter().all(|c| c.count.is_none()));
}

#[test]
fn digits_and_chips_switch_filters() {
    let t = Temp::new("chips");
    let mut p = listed(&t);
    drop_tasks(&mut p);
    key(&mut p, "4");
    assert!(head(&p).chips[3].selected);
    assert!(waiting(&p).contains(&(LIST_LANE, "prs-draft")));
    // Nothing there: the filter's own empty state, and a way back.
    let empty = PrPage { prs: Vec::new(), total: 0, next: None };
    give(&mut p, LIST_LANE, "prs-draft", Ok(listing(PrFilter::Draft, empty, None, epoch(SystemTime::now()))));
    let rs = rows(&p);
    let Some(RowView::Block(BlockView { kind: Block::Notice(n), .. })) = rs.get(1) else { panic!("{rs:?}") };
    assert_eq!(n.title, "No draft pull requests");
    assert_eq!(n.actions[0].label, "Show open");
    assert_eq!(p.click_action(0), Outcome::Handled);
    assert!(head(&p).chips[0].selected);
    // A click on a chip, as on its key.
    p.click_action(CHIP + 4);
    assert!(head(&p).chips[4].selected);
    assert!(waiting(&p).contains(&(LIST_LANE, "prs-merged")));
}

#[test]
fn the_filter_field_filters_what_was_read() {
    let t = Temp::new("filter");
    let mut p = listed(&t);
    assert_eq!(p.view(1.0).screen.filter.as_deref(), Some("Filter by title, author, branch or #number"));
    key(&mut p, "/");
    assert_eq!(p.field(), Some(Field::Filter));
    p.commit("palette");
    assert_eq!(pr_rows(&p).iter().map(|r| r.number.as_str()).collect::<Vec<_>>(), ["#418"]);
    // A filter that matches nothing says so, without reading GitHub.
    drop_tasks(&mut p);
    p.commit("zzz");
    let rs = rows(&p);
    assert!(matches!(&rs[1], RowView::Block(BlockView { kind: Block::Notice(n), .. }) if n.title == "Nothing matches"));
    assert!(waiting(&p).is_empty());
}

#[test]
fn keys_on_a_row_open_copy_and_check_out() {
    let t = Temp::new("keys");
    let mut p = listed(&t);
    key(&mut p, "j");
    assert_eq!(p.stacks[1].top().list.selected, Some(1));
    assert_eq!(key(&mut p, "o"), Outcome::OpenUrl("https://github.com/nyx-term/nyx/pull/418".into()));
    assert_eq!(key(&mut p, "y"), Outcome::Copy("https://github.com/nyx-term/nyx/pull/418".into()));
    drop_tasks(&mut p);
    key(&mut p, "c");
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-checkout")]);
    assert_eq!(p.view(1.0).screen.banner.map(|b| b.text), Some("#418…".into()));
    // Never run here; its failure is a banner.
    drop_tasks(&mut p);
    give::<()>(&mut p, WRITE_LANE, "pr-checkout", Err(Error::Conflict("Your local changes would be overwritten".into())));
    let b = p.view(1.0).screen.banner.unwrap();
    assert_eq!((b.strong.as_str(), b.text.as_str()), ("Checkout failed.", "Your local changes would be overwritten"));
}

#[test]
fn signed_out_gh_missing_and_off_github() {
    let t = Temp::new("access");
    let mut p = panel(&t, "");
    p.go(Section::PullRequests);
    p.env.github.access = Access::NotSignedIn("github.com".into());
    let Body::Notice(n) = p.view(1.0).screen.body else { panic!() };
    assert_eq!(n.title, "Sign in to see pull requests");
    assert_eq!(n.actions[0].label, "Sign in with gh auth login");
    // ↩ types the command at the prompt, not run, and the keys go back.
    assert_eq!(p.key(&Key::Enter, Mods::default()), Outcome::TypeAtPrompt("gh auth login".into()));
    assert!(!p.focused);
    p.focused = true;
    assert_eq!(p.click_action(0), Outcome::TypeAtPrompt("gh auth login".into()));
    p.focused = true;
    p.env.github.access = Access::GhMissing;
    let Body::Notice(n) = p.view(1.0).screen.body else { panic!() };
    assert_eq!(n.title, "The GitHub CLI is not installed");
    assert!(n.text.iter().any(|s| s.mono && s.text == "brew install gh"));
    p.env.github.access = Access::NotGitHub;
    let Body::Notice(n) = p.view(1.0).screen.body else { panic!() };
    assert_eq!(n.title, "Not on GitHub");
    assert!(n.actions.is_empty());
}

#[test]
fn offline_shows_the_cached_list_with_a_banner() {
    let t = Temp::new("offline");
    let cache = Temp::new("cache");
    let gh = handle(fake_gh(&t, ""));
    let then = epoch(SystemTime::now()) - 12 * 60;
    gh.save_list(&cache.0, PrFilter::Open, PrSort::Updated, &Cached { value: open_page(&t), fetched_at: then }).unwrap();
    // A gh that cannot reach GitHub.
    let script = t.0.join("gh-offline");
    std::fs::write(&script, "#!/bin/sh\necho 'error connecting to api.github.com' >&2\nexit 1\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let offline = handle(script);
    let l = read_list(&offline, PrFilter::Open, PrSort::Updated, Some(&cache.0), 1).unwrap();
    assert!(l.offline.is_some());
    assert_eq!(l.fetched_at, then);
    // Without a cache it is the error.
    assert!(matches!(read_list(&offline, PrFilter::Open, PrSort::Updated, None, 1), Err(Error::Offline(_))));
    let mut p = panel(&t, "");
    p.go(Section::PullRequests);
    give(&mut p, LIST_LANE, "prs-open", Ok(l));
    let v = p.view(1.0).screen;
    let b = v.banner.unwrap();
    assert_eq!((b.strong.as_str(), b.text.as_str()), ("Offline.", "Showing pull requests from 12m ago."));
    assert!(v.stale);
    assert!(v.footnote.unwrap().starts_with("Commits, branches and the working tree still work."));
    assert_eq!(pr_rows(&p).len(), 5);
    // Retry reads again.
    drop_tasks(&mut p);
    p.click_action(BANNER);
    assert!(waiting(&p).contains(&(LIST_LANE, "prs-open")));
}

#[test]
fn offline_from_the_start_reads_the_cache() {
    let t = Temp::new("offline-start");
    let mut p = panel(&t, "");
    // The check found the repository but not GitHub: the handle is kept.
    let gh = p.env.github.handle().cloned().unwrap();
    p.env.github = super::super::github::Store::new(None);
    p.env.github.done(answer(To::Panel, super::super::github::LANE, "gh-access", Ok(super::super::github::tests::checked(gh, Err(Error::Offline("no network".into()))))), Instant::now());
    assert_eq!(p.env.github.access, Access::Offline("no network".into()));
    assert!(p.env.github.handle().is_none() && p.env.github.offline_handle().is_some());
    p.go(Section::PullRequests);
    assert!(waiting(&p).contains(&(LIST_LANE, "prs-open")));
}

#[test]
fn errors_without_rows_and_rate_limits() {
    let t = Temp::new("errors");
    let mut p = panel(&t, "");
    p.go(Section::PullRequests);
    give::<Listing>(&mut p, LIST_LANE, "prs-open", Err(Error::RateLimited("API rate limit exceeded; resets at 14:05".into())));
    let Body::Notice(n) = p.view(1.0).screen.body else { panic!() };
    assert_eq!(n.title, "GitHub's rate limit was reached");
    assert_eq!(n.text[0].text, "API rate limit exceeded; resets at 14:05");
    // With rows: a banner over them.
    give(&mut p, LIST_LANE, "prs-open", Ok(listing(PrFilter::Open, open_page(&t), None, epoch(SystemTime::now()))));
    give::<Listing>(&mut p, LIST_LANE, "prs-open", Err(Error::RateLimited("API rate limit exceeded".into())));
    assert_eq!(p.view(1.0).screen.banner.map(|b| b.strong), Some("Rate limited.".into()));
    assert_eq!(pr_rows(&p).len(), 5);
}

#[test]
fn the_next_page_comes_as_the_selection_nears_the_end() {
    let t = Temp::new("more");
    let mut p = listed(&t);
    drop_tasks(&mut p);
    key(&mut p, "j");
    assert!(waiting(&p).contains(&(LIST_LANE, "prs-more")), "the list is short: its end is near at once");
    assert_eq!(rows(&p).last(), Some(&RowView::Pr(Line::More("Loading more…".into()))));
    // Asked once.
    drop_tasks(&mut p);
    key(&mut p, "j");
    assert!(waiting(&p).is_empty());
    let mut next = open_page(&t);
    for pr in &mut next.prs {
        pr.number += 1000;
    }
    next.next = None;
    give(&mut p, LIST_LANE, "prs-more", Ok(Listing { filter: PrFilter::Open, sort: PrSort::Updated, page: next, more: true, read: 1, fetched_at: 0, offline: None }));
    assert_eq!(pr_rows(&p).len(), 10);
    assert!(!matches!(rows(&p).last(), Some(RowView::Pr(Line::More(_)))));
}

#[test]
fn stale_answers_are_dropped() {
    let t = Temp::new("stale");
    let mut p = panel(&t, "");
    p.go(Section::PullRequests);
    drop_tasks(&mut p);
    // Asked twice: the first answer, older than the last ask, is dropped.
    key(&mut p, "r");
    key(&mut p, "r");
    let mut fresh = Vec::new();
    loop {
        let answers: Vec<_> = std::mem::take(&mut *p.manual.tasks.lock().unwrap()).into_iter().map(|t| t.failed(Error::Other("not run".into()))).collect();
        if answers.is_empty() {
            break;
        }
        fresh.extend(answers.into_iter().filter_map(|d| p.hub.receive(d)).map(|d| d.tag).filter(|t| *t == "prs-open"));
    }
    assert_eq!(fresh, ["prs-open"]);
    // Another repository: nothing of the old one comes.
    key(&mut p, "r");
    let answers: Vec<_> = std::mem::take(&mut *p.manual.tasks.lock().unwrap()).into_iter().map(|t| t.failed(Error::Other("not run".into()))).collect();
    assert!(!answers.is_empty());
    p.hub.set_place(Some(PathBuf::from("/nonexistent/other")));
    assert!(answers.into_iter().all(|d| p.hub.receive(d).is_none()));
}

/// pr-418.json read by the fake gh.
pub(super) fn detail(_t: &Temp) -> PullRequestDetail {
    parsed("pr-418.json", |gh| gh.pull_request(418).unwrap())
}

/// The page of #418, its detail read.
pub(super) fn opened(t: &Temp) -> Panel {
    let mut p = listed(t);
    key(&mut p, "j");
    drop_tasks(&mut p);
    assert_eq!(p.key(&Key::Enter, Mods::default()), Outcome::Handled);
    assert_eq!(p.stacks[1].top().page, Page::Detail("418".into()));
    assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")));
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, detail(t))));
    p
}

pub(super) fn page(p: &Panel) -> crate::ui::git::pr::PullView {
    match p.view(1.0).screen.body {
        Body::Pull(v) => v,
        other => panic!("{other:?}"),
    }
}

/// The entries of the menu open over the page: label, lit, why it is off.
pub(super) fn pop_items(p: &Panel) -> Vec<(String, bool, Option<String>)> {
    use crate::ui::git::popover::PopRow;
    p.view(1.0).screen.popover.map(|pop| pop.rows.into_iter().filter_map(|r| if let PopRow::Item { label, selected, note, .. } = r { Some((label, selected, note)) } else { None }).collect()).unwrap_or_default()
}

/// The reactions of the picker open over the page: emoji, key.
pub(super) fn pop_reactions(p: &Panel) -> Vec<(String, String)> {
    use crate::ui::git::popover::PopRow;
    p.view(1.0).screen.popover.map(|pop| pop.rows.into_iter().flat_map(|r| if let PopRow::Reactions(v) = r { v.into_iter().map(|(e, _, k, _)| (e, k)).collect() } else { Vec::new() }).collect()).unwrap_or_default()
}

fn kinds(p: &Panel) -> Vec<PullKind> {
    page(p).rows.into_iter().map(|(_, r)| r.kind).collect()
}

/// Every row of the page: the window is tall enough for all of them.
pub(super) fn all_rows(p: &mut Panel) -> Vec<PullRow> {
    p.set_window(1440.0, 20_000.0);
    let rows = page(p).rows.into_iter().map(|(_, r)| r).collect();
    p.set_window(1440.0, 900.0);
    rows
}

#[test]
fn the_page_shows_the_pull_request() {
    let t = Temp::new("detail");
    let p = opened(&t);
    let ks = kinds(&p);
    assert!(matches!(&ks[0], PullKind::Top { back, buttons } if back.button.label == "← Pull requests" && buttons.iter().map(|b| b.button.label.as_str()).collect::<Vec<_>>() == ["Review", "Checkout", "GitHub", "↻", "⋯"]));
    assert!(ks.iter().any(|k| matches!(k, PullKind::Title { number: Some(n), .. } if n == "#418")));
    let PullKind::State { chip, text, .. } = ks.iter().find(|k| matches!(k, PullKind::State { .. })).unwrap() else { unreachable!() };
    assert_eq!(chip.text, "Open");
    assert_eq!(text.iter().map(|s| s.text.as_str()).collect::<String>(), "you want to merge 4 commits into main from feat/history-palette");
    let PullKind::Tabs(tabs) = ks.iter().find(|k| matches!(k, PullKind::Tabs(_))).unwrap() else { unreachable!() };
    assert_eq!(tabs.iter().map(|t| (t.0.as_str(), t.1, t.2)).collect::<Vec<_>>(), [
        ("Conversation", Some(6), true),
        ("Commits", Some(4), false),
        ("Checks", Some(2), false),
        ("Files", Some(9), false)
    ]);
    // The merge box: blocked, why, and the button off.
    let Some(Dock::Merge(m)) = page(&p).dock else { panic!() };
    assert!(m.blocked);
    assert_eq!(m.message.join(" "), "Build NyX.app is failing, and Kenji Mori’s review is still pending (2 approvals required).");
    assert_eq!(m.button.button.label, "Squash and merge");
    // Off, so without its keys: ⌘↩ does nothing here.
    assert_eq!(m.button.button.keys.as_deref(), None);
    assert!(m.button.button.disabled);
    assert_eq!(m.methods.iter().map(|x| (x.label.as_str(), x.selected, x.available)).collect::<Vec<_>>(), [
        ("Squash and merge", true, true),
        ("Merge commit", false, true),
        ("Rebase and merge", false, false)
    ]);
    assert_eq!(m.methods[2].reason.as_deref(), Some("Off: cannot be rebased cleanly"));
}

#[test]
fn the_conversation_has_checks_reviewers_labels_and_threads() {
    let t = Temp::new("conversation");
    let mut p = opened(&t);
    let all = all_rows(&mut p);
    let text = |r: &PullRow| match &r.kind {
        PullKind::Text { spans, .. } => spans.iter().map(|s| s.text.as_str()).collect::<String>(),
        PullKind::Rich { line, .. } => line.text(),
        _ => String::new(),
    };
    // The description, with its inline code in mono.
    let mono = |r: &crate::ui::git::rich::Run| r.font == crate::ui::git::rich::RunFont::Mono && r.text == "cargo test -p nyx-ui";
    assert!(all.iter().any(|r| matches!(&r.kind, PullKind::Rich { line, .. } if line.runs().any(mono))));
    assert!(all.iter().all(|r| !text(r).contains('`')));
    let checks: Vec<(String, String, String, bool)> = all
        .iter()
        .filter_map(|r| match &r.kind {
            PullKind::Check { name, word, note, details, required, .. } => Some((name.clone(), word.clone(), format!("{}{note}", if *required { "Required · " } else { "" }), *details)),
            _ => None,
        })
        .collect();
    // Named as GitHub names it, with its workflow; branch protection needs it.
    assert_eq!(checks[0], ("CI / Build NyX.app".into(), "Failed".into(), "Required · after 1m 48s · error[E0432]: unresolved import `nyx_ui::palette::Ranker`".into(), true));
    // The Conversation shows what needs eyes; the rest behind "Show all".
    assert_eq!(checks.len(), 1);
    assert!(all.iter().any(|r| matches!(&r.kind, PullKind::Heading { note, .. } if note == "1 failing, 1 passed")));
    let people: Vec<(String, String)> = all
        .iter()
        .flat_map(|r| match &r.kind {
            PullKind::Field { items, .. } => items.clone(),
            _ => Vec::new(),
        })
        .filter_map(|i| match i {
            FieldItem::Person { name, word, .. } => Some((name, word)),
            FieldItem::Label { .. } => None,
        })
        .collect();
    assert_eq!(people, [("Zoë Ångström".to_string(), "Approved".to_string()), ("Kenji Mori".to_string(), "Review pending".to_string())]);
    let labels = all.iter().find_map(|r| match &r.kind {
        PullKind::Field { label: Some(l), items, .. } if l == "Labels" => Some(items.len()),
        _ => None,
    });
    assert_eq!(labels, Some(3));
    // The timeline: pushes with their commits, the review, the thread
    // with its place and code.
    let events: Vec<String> = all
        .iter()
        .filter_map(|r| match &r.kind {
            PullKind::Event { text, .. } => Some(text.iter().map(|s| s.text.as_str()).collect()),
            _ => None,
        })
        .collect();
    assert!(events.iter().any(|e| e == "you pushed 2 commits"), "{events:?}");
    assert!(events.iter().any(|e| e == "Zoë Ångström approved"), "{events:?}");
    assert!(all.iter().any(|r| text(r) == "Ranking reads well. One question about the bonus weight inline."));
    let place = all.iter().find_map(|r| match &r.kind {
        PullKind::Place { path, line, .. } => Some((path.clone(), line.clone())),
        _ => None,
    });
    assert_eq!(place, Some(("crates/nyx-ui/src/palette/rank.rs".into(), ":18".into())));
    let code: Vec<String> = all
        .iter()
        .filter_map(|r| match &r.kind {
            PullKind::Code { number, .. } => Some(number.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(code, ["15", "16", "17", "18"]);
    // The resolved thread shows its place only.
    assert!(all.iter().any(|r| matches!(&r.kind, PullKind::Place { chips, .. } if chips.iter().any(|c| c.text == "Resolved"))));
    // Rows never overlap the dock: each is in the room, the one at its
    // edge cut there when drawn.
    let v = page(&p);
    assert!(v.rows.iter().all(|(y, r)| y + r.height > 0.0 && *y < v.room));
}

#[test]
fn j_and_k_stop_on_checks_and_threads_and_enter_opens_a_check() {
    let t = Temp::new("stops");
    let mut p = opened(&t);
    let selected = |p: &Panel| page(p).rows.into_iter().find(|(_, r)| r.selected).map(|(_, r)| r.kind);
    // Down past the description until the first check is selected.
    for _ in 0..30 {
        if matches!(selected(&p), Some(PullKind::Check { .. })) {
            break;
        }
        key(&mut p, "j");
    }
    assert!(matches!(selected(&p), Some(PullKind::Check { name, .. }) if name == "CI / Build NyX.app"));
    assert_eq!(p.key(&Key::Enter, Mods::default()), Outcome::OpenUrl("https://github.com/nyx-term/nyx/actions/runs/1/job/11".into()));
    // A passing check that is not required waits behind "Show all".
    key(&mut p, "j");
    let say = |k: Option<PullKind>| match k {
        Some(PullKind::Text { spans, .. }) => spans.iter().map(|s| s.text.as_str()).collect::<String>(),
        _ => String::new(),
    };
    assert_eq!(say(selected(&p)), "Show all 2 checks");
    assert_eq!(p.key(&Key::Enter, Mods::default()), Outcome::Handled);
    assert_eq!(say(selected(&p)), "Show fewer checks", "the selection stays on it");
    key(&mut p, "k");
    assert!(matches!(selected(&p), Some(PullKind::Check { name, .. }) if name == "CI / Test"));
    key(&mut p, "k");
    assert!(matches!(selected(&p), Some(PullKind::Check { name, .. }) if name == "CI / Build NyX.app"));
    // `]` goes to Commits, where commits are the stops.
    key(&mut p, "]");
    assert!(matches!(&kinds(&p)[..], [.., PullKind::Commit { .. }]));
    key(&mut p, "j");
    assert!(matches!(selected(&p), Some(PullKind::Commit { .. })));
    // `[` back; Files reads the files.
    drop_tasks(&mut p);
    key(&mut p, "]");
    key(&mut p, "]");
    assert!(waiting(&p).contains(&(FILES_LANE, "pr-files")));
    // Esc goes back to the list.
    p.key(&Key::Escape, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::List);
}

#[test]
fn files_list_and_a_files_review() {
    let t = Temp::new("files");
    let mut p = opened(&t);
    key(&mut p, "]");
    key(&mut p, "]");
    key(&mut p, "]");
    let files = parsed("files-412.json", |gh| gh.pull_request_files(412).unwrap());
    let first = files.files[0].path.clone();
    give(&mut p, FILES_LANE, "pr-files", Ok((418u32, files)));
    assert!(kinds(&p).iter().any(|k| matches!(k, PullKind::File { path, .. } if *path == first)));
    key(&mut p, "j");
    drop_tasks(&mut p);
    p.key(&Key::Enter, Mods::default());
    // The review, at that file, its diff being read.
    assert_eq!(p.stacks[1].top().page, Page::Detail("418:review".into()));
    assert!(waiting(&p).contains(&(super::super::github::DIFF_LANE, "rv-diff")));
    let Body::Review(v) = p.view(1.0).screen.body else { panic!() };
    assert!(matches!(v.diff, crate::ui::git::review::DiffPart::Loading(_)), "the diff is being read");
    p.key(&Key::Escape, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::Detail("418".into()));
}

/// #418 as if it could be merged.
pub(super) fn mergeable(t: &Temp) -> PullRequestDetail {
    let mut d = detail(t);
    for c in &mut d.checks {
        c.state = CheckState::Passed;
    }
    for r in &mut d.reviewers {
        r.state = ReviewState::Approved;
    }
    d.summary.checks.failed = 0;
    d.summary.checks.passed = d.summary.checks.total;
    d.summary.checks.state = Some(CheckState::Passed);
    d.merge_state = MergeState::Clean;
    d.mergeable = Mergeable::Mergeable;
    d.required_approvals = None;
    d
}

#[test]
fn plain_return_never_merges_and_blocked_never_asks() {
    let t = Temp::new("blocked");
    let mut p = opened(&t);
    drop_tasks(&mut p);
    // Blocked: ⌘↩, `m` then ⌘↩, and a click on the button do nothing.
    p.key(&Key::Enter, cmd());
    key(&mut p, "m");
    p.key(&Key::Enter, cmd());
    p.click_action(super::pull::MERGE);
    assert!(p.dialog.is_none());
    assert!(waiting(&p).is_empty());
    // Mergeable: plain Return still never merges.
    let d = mergeable(&t);
    assert!(!merge_box(&d).blocked, "{:?}", merge_box(&d));
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_none());
    // ⌘↩ asks, naming the pull request, the method and the base; Return
    // on the dialog presses Cancel.
    p.key(&Key::Enter, cmd());
    let dv = p.dialog.as_ref().unwrap().view();
    assert_eq!(dv.title.iter().map(|s| s.text.as_str()).collect::<String>(), "Merge #418?");
    let text: String = dv.text.iter().map(|s| s.text.as_str()).collect();
    assert!(text.contains("squashed") && text.contains("main"), "{text}");
    assert_eq!(dv.confirm.label, "Squash and merge");
    assert_eq!(dv.confirm.keys.as_deref(), Some("⌘↩"));
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_none());
    assert!(waiting(&p).is_empty());
    // ← → change the method in the box (`m` put the keys there above);
    // then ⌘↩ twice merges that way.
    p.key(&Key::Right, Mods::default());
    let Some(Dock::Merge(m)) = page(&p).dock else { panic!() };
    assert!(m.focused && m.methods[1].selected);
    assert_eq!(m.button.button.label, "Merge commit");
    p.key(&Key::Enter, cmd());
    p.key(&Key::Enter, cmd());
    assert!(p.dialog.is_none());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-merge")]);
    // Its answer: the page, the list and GitHub are read again.
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-merge", Ok((418u32, Ok::<(), Error>(()))));
    let w = waiting(&p);
    assert!(w.contains(&(PULL_LANE, "pr-detail")) && w.contains(&(LIST_LANE, "prs-open")), "{w:?}");
}

#[test]
fn replies_send_only_with_cmd_return_and_keep_their_draft() {
    let t = Temp::new("reply");
    let mut p = opened(&t);
    drop_tasks(&mut p);
    key(&mut p, "r");
    assert!(p.editing());
    let Some(Dock::Reply(r)) = page(&p).dock else { panic!() };
    assert_eq!(r.title, "Comment on #418");
    for c in ["o", "k"] {
        key(&mut p, c);
    }
    // Return is a new line.
    p.key(&Key::Enter, Mods::default());
    assert!(waiting(&p).is_empty());
    // Esc keeps the draft; `r` brings it back.
    p.key(&Key::Escape, Mods::default());
    assert!(!p.editing());
    assert_eq!(p.stacks[1].top().page, Page::Detail("418".into()));
    key(&mut p, "r");
    let Some(Dock::Reply(r)) = page(&p).dock else { panic!() };
    assert_eq!(r.field.area.lines, ["ok", ""]);
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-comment")]);
    // Sent: the draft goes, the page is read again.
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-comment", Ok((418u32, String::new(), Ok::<(), Error>(()))));
    assert!(!p.editing());
    assert!(page(&p).dock.is_some_and(|d| matches!(d, Dock::Merge(_))));
    assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")));
}

#[test]
fn a_thread_is_replied_to_and_resolved() {
    let t = Temp::new("thread");
    let mut p = opened(&t);
    // To the open thread.
    for _ in 0..60 {
        if page(&p).rows.iter().any(|(_, r)| r.selected && matches!(&r.kind, PullKind::Place { path, .. } if path.ends_with("rank.rs"))) {
            break;
        }
        key(&mut p, "j");
    }
    drop_tasks(&mut p);
    key(&mut p, "x");
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-resolve")]);
    key(&mut p, "r");
    let Some(Dock::Reply(r)) = page(&p).dock else { panic!() };
    assert_eq!(r.title, "Reply to Zoë Ångström on rank.rs");
}

#[test]
fn not_found_and_offline_detail() {
    let t = Temp::new("gone");
    let mut p = listed(&t);
    key(&mut p, "j");
    p.key(&Key::Enter, Mods::default());
    give::<(u32, PullRequestDetail)>(&mut p, PULL_LANE, "pr-detail", Err(Error::NotFound("Could not resolve to a PullRequest".into())));
    let Body::Notice(n) = p.view(1.0).screen.body else { panic!() };
    assert_eq!(n.title, "#418 was not found");
    // Its button goes back.
    p.click_action(0);
    assert_eq!(p.stacks[1].top().page, Page::List);
    // Read once, then offline: the page stays, with a banner.
    key(&mut p, "j");
    let mut p = opened(&t);
    give::<(u32, PullRequestDetail)>(&mut p, PULL_LANE, "pr-detail", Err(Error::Offline("error connecting to api.github.com".into())));
    let v = p.view(1.0).screen;
    assert_eq!(v.banner.map(|b| b.strong), Some("Offline.".into()));
    assert!(matches!(v.body, Body::Pull(_)));
}

#[test]
fn attention_card_and_branch_chips_on_the_overview() {
    let t = Temp::new("attention");
    let mut p = panel(&t, "");
    let attention: Vec<Attention> = parsed("watch.json", |gh| gh.watch().unwrap()).attention;
    let branches: Vec<BranchPr> = parsed("watch.json", |gh| gh.watch().unwrap()).branches;
    p.env.github.attention = Some(attention);
    p.env.github.branch_prs = branches;
    let st = p.env.git.status.clone().unwrap();
    let all = super::super::overview::items_with(&st, false, 3);
    use super::super::overview::Item;
    assert_eq!(all[..6], [Item::Branch, Item::AttentionHead, Item::Attention(0), Item::Attention(1), Item::Attention(2), Item::AttentionEnd]);
    let Body::Window(w) = p.view(1.0).screen.body else { panic!() };
    let card = w.rows.iter().find_map(|r| match r {
        RowView::Block(BlockView { kind: Block::Branch(c), .. }) => Some(c.clone()),
        _ => None,
    });
    let chips: Vec<String> = card.unwrap().github.iter().map(|c| c.text.clone()).collect();
    assert_eq!(chips, ["#418 open", "Build NyX.app failing"]);
    let reasons: Vec<(String, Tone, String)> = w
        .rows
        .iter()
        .filter_map(|r| match r {
            RowView::InCard { row, .. } => match &**row {
                RowView::Pr(Line::Attention(a)) => Some((a.number.clone(), a.tone, a.reason.text.clone())),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(reasons, [
        ("#418".to_string(), Tone::Danger, "Build NyX.app failed".to_string()),
        ("#412".to_string(), Tone::Blue, "Your review requested".to_string()),
        ("#405".to_string(), Tone::Orange, "Changes requested by Kenji Mori".to_string())
    ]);
    // ↩ on a row opens its pull request in Pull requests.
    key(&mut p, "j");
    assert_eq!(p.stacks[0].top().list.selected, Some(2));
    drop_tasks(&mut p);
    p.key(&Key::Enter, Mods::default());
    assert_eq!(p.section, Section::PullRequests);
    assert_eq!(p.stacks[1].top().page, Page::Detail("418".into()));
    assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")));
    // Signed out: no card.
    p.env.github.access = Access::NotSignedIn(String::new());
    assert_eq!(super::super::overview::items_with(&st, false, 0).len(), super::super::overview::items(&st, false).len());
    let _ = Duration::ZERO;
}

#[test]
fn the_sheet_has_both_groups() {
    let p = Panel::default();
    let groups = p.sheet_groups();
    let titles: Vec<&str> = groups.iter().map(|g| g.title.as_str()).collect();
    assert!(titles.contains(&"Pull requests") && titles.contains(&"Pull request"), "{titles:?}");
    let pr = groups.iter().find(|g| g.title == "Pull request").unwrap();
    assert!(pr.rows.iter().any(|(k, w)| k == &["⌘↩".to_string()] && w.starts_with("Merge")));
    assert!(pr.rows.iter().any(|(k, _)| k == &["x".to_string()]));
}

/// The panel on #418's page, its detail mergeable.
pub(super) fn mergeable_page(t: &Temp) -> Panel {
    let mut p = opened(t);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, mergeable(t))));
    drop_tasks(&mut p);
    p
}

/// A merged or closed pull request's footer offers no merge box (`m`
/// does nothing there: its bar says what became of it, in its tone), and
/// keeps `r`, which still writes a comment.
#[test]
fn a_finished_pull_requests_footer_offers_what_works() {
    let t = Temp::new("finished");
    let mut p = mergeable_page(&t);
    let words = |p: &Panel| p.view(1.0).footer.iter().map(|h| h.word.clone()).collect::<Vec<_>>();
    assert!(words(&p).contains(&"merge box".to_string()), "open: {:?}", words(&p));
    for state in [nyx_git::github::PrState::Merged, nyx_git::github::PrState::Closed] {
        let mut d = mergeable(&t);
        d.summary.state = state;
        give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
        drop_tasks(&mut p);
        let w = words(&p);
        assert!(!w.contains(&"merge box".to_string()), "{state:?}: {w:?}");
        assert!(w.contains(&"reply".to_string()), "{state:?}: {w:?}");
        key(&mut p, "m");
        let Some(Dock::Merge(m)) = page(&p).dock else { panic!("{state:?}: its bar") };
        assert!(!m.open && m.methods.is_empty() && m.state.is_some(), "{state:?}: no merge box to go to");
        assert_eq!(m.height, crate::ui::git::pr::BAR_H);
    }
    key(&mut p, "r");
    assert!(matches!(page(&p).dock, Some(Dock::Reply(_))), "a comment on a closed pull request is still written");
}

/// What the page says over it: why a key, click or write did nothing
/// (its notice), else its banner.
fn banner(p: &Panel) -> Option<(String, String)> {
    let v = p.view(1.0).screen;
    v.notice.or(v.banner).map(|b| (b.strong, b.text))
}

#[test]
fn a_merge_is_of_the_head_and_method_the_dialog_showed() {
    let t = Temp::new("merge-head");
    let mut p = mergeable_page(&t);
    let seen = mergeable(&t).head_sha;
    p.key(&Key::Enter, cmd());
    assert_eq!(p.dialog.as_ref().unwrap().tag, format!("merge:418:squash:{seen}"));
    // The author pushes; the store's read brings the new head in while
    // the dialog is open, and GitHub now prefers merge commits.
    let mut pushed = mergeable(&t);
    pushed.head_sha = "c0ffee0000000000000000000000000000000000".into();
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, pushed)));
    drop_tasks(&mut p);
    p.key(&Key::Enter, cmd());
    assert!(p.dialog.is_none());
    // Not merged: said why, and the page read again.
    assert!(!waiting(&p).contains(&(WRITE_LANE, "pr-merge")), "{:?}", waiting(&p));
    let (strong, text) = banner(&p).unwrap();
    assert_eq!(strong, "Not merged.");
    assert!(text.contains("new commits") && text.contains("c0ffee0"), "{text}");
    assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")));
    // Asked again: the dialog is for the head now shown, and merges it.
    drop_tasks(&mut p);
    p.key(&Key::Enter, cmd());
    assert_eq!(p.dialog.as_ref().unwrap().tag, "merge:418:squash:c0ffee0000000000000000000000000000000000");
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-merge")]);
    assert_eq!(banner(&p), None);
    // On its way: the button says so and ⌘↩ asks nothing.
    let Some(Dock::Merge(m)) = page(&p).dock else { panic!() };
    assert!(m.button.button.disabled && m.button.button.label == "Merging…");
    p.key(&Key::Enter, cmd());
    assert!(p.dialog.is_none());
}

#[test]
fn cmd_return_on_a_kept_draft_sends_it_and_never_asks_to_merge() {
    let t = Temp::new("merge-draft");
    let mut p = mergeable_page(&t);
    key(&mut p, "r");
    for c in ["o", "k"] {
        key(&mut p, c);
    }
    // Esc keeps the draft: its box stays, with "Send ⌘↩", the merge box
    // hidden.
    p.key(&Key::Escape, Mods::default());
    assert!(!p.editing());
    let Some(Dock::Reply(r)) = page(&p).dock else { panic!() };
    assert_eq!(r.field.button.as_ref().unwrap().button.keys.as_deref(), Some("⌘↩"));
    p.key(&Key::Enter, cmd());
    assert!(p.dialog.is_none(), "⌘↩ is the box's Send, not a merge");
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-comment")]);
    // Again while it is on its way (no answer yet): not sent twice, and
    // still no merge.
    drop_tasks(&mut p);
    p.key(&Key::Enter, cmd());
    p.click_action(super::pull::MERGE);
    assert!(p.dialog.is_none());
    assert!(waiting(&p).is_empty(), "{:?}", waiting(&p));
}

/// Esc until the list shows (out of a field, a review, a page).
pub(super) fn back_to_list(p: &mut Panel) {
    for _ in 0..4 {
        if p.stacks[1].top().page == Page::List {
            return;
        }
        p.key(&Key::Escape, Mods::default());
    }
    assert_eq!(p.stacks[1].top().page, Page::List);
}

/// The panel on #412's page (pr-418.json as #412), from #418's.
fn to_412(p: &mut Panel, t: &Temp) {
    back_to_list(p);
    key(p, "j");
    p.key(&Key::Enter, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::Detail("412".into()));
    let mut d = mergeable(t);
    d.summary.number = 412;
    d.summary.id = "PR_412".into();
    give(p, PULL_LANE, "pr-detail", Ok((412u32, d)));
}

fn reply_lines(p: &Panel) -> Vec<String> {
    match page(p).dock {
        Some(Dock::Reply(r)) => r.field.area.lines,
        other => panic!("{other:?}"),
    }
}

#[test]
fn drafts_sends_and_their_answers_belong_to_their_pull_request() {
    let t = Temp::new("drafts");
    let mut p = mergeable_page(&t);
    // A draft on #418, sent; and one more kept.
    key(&mut p, "r");
    key(&mut p, "a");
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-comment")]);
    // On #412 while it is on its way: its own empty draft, not #418's.
    to_412(&mut p, &t);
    key(&mut p, "r");
    assert_eq!(reply_lines(&p).concat(), "");
    let Some(Dock::Reply(r)) = page(&p).dock else { panic!() };
    assert_eq!(r.title, "Comment on #412");
    assert!(!r.field.button.unwrap().button.label.starts_with("Sending"), "#418's send is not #412's");
    key(&mut p, "b");
    // #418's answer: #412's field and draft stay as they are.
    give(&mut p, WRITE_LANE, "pr-comment", Ok((418u32, String::new(), Ok::<(), Error>(()))));
    assert!(p.editing());
    assert_eq!(reply_lines(&p).concat(), "b");
    // A failure for #418 is not said on #412.
    give(&mut p, WRITE_LANE, "pr-comment", Ok((418u32, String::new(), Err::<(), Error>(Error::Other("boom".into())))));
    assert_eq!(banner(&p), None);
    assert_eq!(reply_lines(&p).concat(), "b");
    // #412's own send goes once, however often ⌘↩ is pressed before its
    // answer.
    drop_tasks(&mut p);
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-comment")]);
    drop_tasks(&mut p);
    p.key(&Key::Enter, cmd());
    p.click_action(super::pull::SEND);
    assert!(waiting(&p).is_empty(), "{:?}", waiting(&p));
    // Its failure is said here, with the draft kept.
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "pr-comment", Ok((412u32, String::new(), Err::<(), Error>(Error::Other("boom".into())))));
    assert_eq!(banner(&p).map(|b| b.0), Some("Not sent.".into()));
    assert_eq!(reply_lines(&p).concat(), "b");
}

#[test]
fn a_merge_of_one_pull_request_is_not_another_ones() {
    let t = Temp::new("merging");
    let mut p = mergeable_page(&t);
    p.key(&Key::Enter, cmd());
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-merge")]);
    to_412(&mut p, &t);
    // #412 can be merged while #418's merge is out.
    let Some(Dock::Merge(m)) = page(&p).dock else { panic!() };
    assert_eq!(m.button.button.label, "Squash and merge");
    assert!(!m.button.button.disabled);
    // #418's failure is not #412's banner.
    give(&mut p, WRITE_LANE, "pr-merge", Ok((418u32, Err::<(), Error>(Error::Other("Head branch was modified".into())))));
    assert_eq!(banner(&p), None);
}

#[test]
fn the_thread_selected_stays_selected_when_the_page_is_read_again() {
    let t = Temp::new("stop-identity");
    let mut p = opened(&t);
    let on_thread = |p: &mut Panel| all_rows(p).iter().any(|r| r.selected && matches!(&r.kind, PullKind::Place { path, .. } if path.ends_with("rank.rs")));
    for _ in 0..60 {
        if on_thread(&mut p) {
            break;
        }
        key(&mut p, "j");
    }
    assert!(on_thread(&mut p));
    // A check added above it: the thread is the same, its index is not.
    let mut d = detail(&t);
    let mut extra = d.checks[0].clone();
    extra.name = "Lint".into();
    d.checks.insert(0, extra);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    assert!(on_thread(&mut p), "the selection followed the thread");
    // `x` acts on it; twice while on its way is once.
    drop_tasks(&mut p);
    key(&mut p, "x");
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-resolve")]);
    drop_tasks(&mut p);
    key(&mut p, "x");
    assert!(waiting(&p).is_empty(), "{:?}", waiting(&p));
    // A thread gone: nothing selected.
    let mut d = detail(&t);
    d.threads.clear();
    d.timeline.retain(|i| !matches!(i, nyx_git::github::TimelineItem::Thread(_)));
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    assert!(all_rows(&mut p).iter().all(|r| !r.selected));
}

#[test]
fn files_are_read_for_the_pull_request_shown() {
    let t = Temp::new("files-number");
    let mut p = opened(&t);
    for _ in 0..3 {
        key(&mut p, "]");
    }
    assert!(waiting(&p).contains(&(FILES_LANE, "pr-files")));
    // #418's files never come; #412's Files tab reads #412's.
    drop_tasks(&mut p);
    to_412(&mut p, &t);
    drop_tasks(&mut p);
    for _ in 0..3 {
        key(&mut p, "]");
    }
    assert!(waiting(&p).contains(&(FILES_LANE, "pr-files")), "{:?}", waiting(&p));
    assert!(kinds(&p).iter().any(|k| matches!(k, PullKind::Note { text, .. } if text == "Reading the changed files…")));
}

/// The files are read beside the detail, not after it: both run at once.
#[test]
fn files_do_not_wait_for_the_detail() {
    let t = Temp::new("files-beside");
    let mut p = listed(&t);
    drop_tasks(&mut p);
    key(&mut p, "j");
    p.key(&Key::Enter, Mods::default());
    for _ in 0..3 {
        key(&mut p, "]");
    }
    let w = waiting(&p);
    assert!(w.contains(&(PULL_LANE, "pr-detail")) && w.contains(&(FILES_LANE, "pr-files")), "{w:?}");
}

#[test]
fn only_a_plain_c_checks_out_from_the_page() {
    let t = Temp::new("ctrl-c");
    let mut p = opened(&t);
    drop_tasks(&mut p);
    for m in [Mods { ctrl: true, ..Mods::default() }, Mods { alt: true, ..Mods::default() }, cmd()] {
        p.key(&Key::Char("c".into()), m);
    }
    assert!(waiting(&p).is_empty(), "{:?}", waiting(&p));
    key(&mut p, "c");
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-checkout")]);
}

#[test]
fn a_next_page_of_an_older_read_is_dropped() {
    let t = Temp::new("more-stale");
    let mut p = listed(&t);
    drop_tasks(&mut p);
    key(&mut p, "j");
    assert!(waiting(&p).contains(&(LIST_LANE, "prs-more")));
    drop_tasks(&mut p);
    // Read again (`r`) before the page came: the first page is new.
    key(&mut p, "r");
    give(&mut p, LIST_LANE, "prs-open", Ok(listing(PrFilter::Open, open_page(&t), None, epoch(SystemTime::now()))));
    let mut next = open_page(&t);
    for pr in &mut next.prs {
        pr.number += 1000;
    }
    next.next = None;
    give(&mut p, LIST_LANE, "prs-more", Ok(Listing { filter: PrFilter::Open, sort: PrSort::Updated, page: next, more: true, read: 1, fetched_at: 0, offline: None }));
    assert_eq!(pr_rows(&p).len(), 5, "the old read's next page is not added");
    // Nor its cursor kept (it had none): the new read's next page is still
    // to come.
    assert!(matches!(rows(&p).last(), Some(RowView::Pr(Line::More(_)))), "{:?}", rows(&p).last());
}

#[test]
fn the_page_is_laid_out_once_not_on_every_view_and_key() {
    let t = Temp::new("laid-once");
    let mut p = opened(&t);
    // A comment with a 65,000-character token, as bots write them.
    let mut d = detail(&t);
    d.body = format!("{}\n\nok", "x".repeat(65_000));
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    let _ = page(&p);
    let before = super::pull::layouts();
    for _ in 0..5 {
        let _ = page(&p);
        key(&mut p, "j");
        key(&mut p, "k");
        p.scroll(40.0);
    }
    assert_eq!(super::pull::layouts(), before, "nothing it shows changed");
    // Another tab: laid out again, once.
    key(&mut p, "]");
    let _ = page(&p);
    let _ = page(&p);
    assert_eq!(super::pull::layouts(), before + 1);
}

/// Bots' comments and reviews (pr-bots.json, read from public pull
/// requests) on the page: each with its login and a dim "bot", its body
/// as text even when it is mostly HTML; one of only markup says "No
/// text", a hidden one why, and entries not read are counted.
#[test]
fn bots_comments_show_on_the_page() {
    use nyx_git::github::TimelineItem;
    let t = Temp::new("bots");
    let mut p = listed(&t);
    key(&mut p, "j");
    drop_tasks(&mut p);
    assert_eq!(p.key(&Key::Enter, Mods::default()), Outcome::Handled);
    let mut d = parsed("pr-bots.json", |gh| gh.pull_request(418).unwrap());
    let mut comments = d.timeline.iter_mut().filter_map(|i| if let TimelineItem::Comment(c) = i { Some(c) } else { None });
    comments.next().unwrap().body = "<!-- marker -->\n<img src=\"https://x.y/a.png\" alt=\"\">".into();
    comments.next().unwrap().minimized = Some("outdated".into());
    drop(comments);
    d.timeline.insert(4, TimelineItem::Gap(104));
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    let all = all_rows(&mut p);
    let text = |r: &PullRow| match &r.kind {
        PullKind::Text { spans, .. } | PullKind::Event { text: spans, .. } => spans.iter().map(|s| s.text.as_str()).collect::<String>(),
        PullKind::Rich { line, .. } => line.text(),
        _ => String::new(),
    };
    let texts: Vec<String> = all.iter().map(text).filter(|t| !t.is_empty()).collect();
    for who in ["vs-code-issue-moderation bot commented", "chatgpt-codex-connector bot commented", "codecov bot commented", "coderabbitai bot commented", "github-actions bot commented", "copilot-pull-request-reviewer bot reviewed"] {
        assert!(texts.iter().any(|t| t == who), "{who} in {texts:#?}");
    }
    // The "bot" is dim, the login is not.
    let bot = all.iter().find_map(|r| match &r.kind {
        PullKind::Event { text, .. } if text.first().is_some_and(|s| s.text == "codecov") => Some(text.clone()),
        _ => None,
    });
    assert_eq!(bot.map(|t| (t[0].tone, t[1].text.clone(), t[1].tone)), Some((Tone::Text, " bot".to_string(), Tone::Dim)));
    let after = |who: &str| texts.iter().position(|t| t == who).map(|i| texts[i + 1].clone()).unwrap();
    assert_eq!(after("vs-code-issue-moderation bot commented"), "No text");
    assert_eq!(after("chatgpt-codex-connector bot commented"), "Hidden on GitHub as outdated. Show");
    // HTML bodies show as GitHub shows them: Codecov's fold, CodeRabbit's
    // alert.
    assert!(after("codecov bot commented").contains("Codecov") && after("codecov bot commented").contains("Report"), "{texts:#?}");
    assert!(texts.iter().any(|t| t.starts_with('▶') && t.contains("Additional details and impacted files")), "{texts:#?}");
    assert!(texts.iter().any(|t| t == "Important"), "{texts:#?}");
    assert!(texts.iter().any(|t| t == "104 more entries are on GitHub (o)."), "{texts:#?}");
    // Nothing of a tag or a comment shows.
    assert!(texts.iter().all(|t| !t.contains("<details") && !t.contains("<!--") && !t.contains("</")), "{texts:#?}");
}

/// A commit on a pull request's page: ↩ opens it in Commits, `y` copies
/// its SHA.
#[test]
fn a_commit_on_the_page_opens_in_commits() {
    let t = Temp::new("commit-stop");
    let mut p = opened(&t);
    let selected = |p: &Panel| page(p).rows.into_iter().find(|(_, r)| r.selected).map(|(_, r)| r.kind);
    key(&mut p, "]");
    key(&mut p, "j");
    let Some(PullKind::Commit { sha: short, .. }) = selected(&p) else { panic!("{:?}", selected(&p)) };
    let Outcome::Copy(sha) = key(&mut p, "y") else { panic!("y copies") };
    assert!(sha.starts_with(&short) && sha.len() > short.len(), "{sha} is the whole SHA of {short}");
    drop_tasks(&mut p);
    assert_eq!(p.key(&Key::Enter, Mods::default()), Outcome::Handled);
    assert_eq!(p.section, Section::Commits);
    assert_eq!(p.stacks[Section::Commits.index()].top().page, Page::Detail(sha.clone()));
    assert!(waiting(&p).contains(&("commit", "commit_detail")), "{:?}", waiting(&p));
}

/// The pull request chip on the Overview's branch card is a link to its
/// page; `v` there goes to it too.
#[test]
fn the_branch_cards_pull_request_opens_its_page() {
    use super::super::overview::ACT_OPEN_PR;
    let t = Temp::new("card-pr");
    let mut p = panel(&t, "");
    let branches: Vec<BranchPr> = parsed("watch.json", |gh| gh.watch().unwrap()).branches;
    p.env.github.branch_prs = branches;
    let card = |p: &Panel| {
        let Body::Window(w) = p.view(1.0).screen.body else { panic!() };
        w.rows.iter().find_map(|r| match r {
            RowView::Block(BlockView { kind: Block::Branch(c), .. }) => Some(c.clone()),
            _ => None,
        })
    };
    assert_eq!(card(&p).unwrap().pr_action, Some(ACT_OPEN_PR));
    assert_eq!(p.press(crate::ui::Hit::GitAction(ACT_OPEN_PR), Instant::now()), Outcome::Handled);
    assert_eq!((p.section, p.stacks[1].top().page.clone()), (Section::PullRequests, Page::Detail("418".into())));
    p.go(Section::Overview);
    p.stacks[1] = Default::default();
    key(&mut p, "v");
    assert_eq!((p.section, p.stacks[1].top().page.clone()), (Section::PullRequests, Page::Detail("418".into())));
    // Signed out: no chip, no link.
    p.go(Section::Overview);
    p.env.github.access = Access::NotSignedIn(String::new());
    assert_eq!(card(&p).unwrap().pr_action, None);
}

/// `s` (or the sort button) opens the order menu on the current order;
/// ↩ on another reads the list again in it, and the order stays for the
/// repository through a reload; Esc shuts the menu.
#[test]
fn the_list_sorts_by_the_order_chosen() {
    let t = Temp::new("sort");
    let mut p = listed(&t);
    drop_tasks(&mut p);
    assert_eq!(head(&p).sort.as_ref().map(|b| b.button.label.clone()), Some("Updated".into()));
    assert_eq!(p.click_action(SORT), Outcome::Handled);
    let items = pop_items(&p);
    let labels: Vec<&str> = items.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(labels, ["Recently updated", "Newest", "Oldest", "Most commented", "Least recently updated"]);
    assert!(items[0].1, "on the current order: {items:?}");
    assert!(!pr_rows(&p).is_empty(), "the list stays under it");
    p.key(&Key::Escape, Mods::default());
    assert!(pop_items(&p).is_empty(), "Esc shuts the menu");
    key(&mut p, "s");
    key(&mut p, "j");
    key(&mut p, "j");
    p.key(&Key::Enter, Mods::default());
    assert!(waiting(&p).contains(&(LIST_LANE, "prs-open")), "{:?}", waiting(&p));
    let loading = |p: &Panel| matches!(p.view(1.0).screen.body, Body::Loading { .. });
    assert!(loading(&p), "the rows of the other order are dropped");
    // An answer of the old order, late, is not shown.
    give(&mut p, LIST_LANE, "prs-open", Ok(listing(PrFilter::Open, open_page(&t), None, epoch(SystemTime::now()))));
    assert!(loading(&p));
    let mut l = listing(PrFilter::Open, open_page(&t), None, epoch(SystemTime::now()));
    l.sort = PrSort::Oldest;
    give(&mut p, LIST_LANE, "prs-open", Ok(l));
    assert!(!pr_rows(&p).is_empty());
    assert_eq!(head(&p).sort.as_ref().map(|b| b.button.label.clone()), Some("Oldest".into()));
    // Another repository forgets the lists, not the order chosen here.
    let mut s = Pulls::default();
    s.sorts.insert(PathBuf::from("/r"), PrSort::Oldest);
    s.sort = PrSort::Oldest;
    s.forget();
    assert_eq!((s.sort, s.sorts.get(&PathBuf::from("/r")).copied()), (PrSort::Updated, Some(PrSort::Oldest)));
}

/// The keys a shortcut sheet row names, as the window gives them.
fn sheet_keys(token: &str) -> Vec<(Key, Mods)> {
    let ch = |c: &str| Key::Char(c.into());
    if let Some((a, b)) = token.split_once('–') {
        let (a, b): (u32, u32) = (a.parse().unwrap(), b.parse().unwrap());
        return (a..=b).map(|d| (ch(&d.to_string()), Mods::default())).collect();
    }
    let mut m = Mods::default();
    let mut rest = token;
    loop {
        if let Some(r) = rest.strip_prefix('⇧') {
            m.shift = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix('⌘') {
            m.cmd = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix('⌥') {
            m.alt = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix('⌃') {
            m.ctrl = true;
            rest = r;
        } else {
            break;
        }
    }
    let key = match rest {
        "↩" => Key::Enter,
        "Esc" => Key::Escape,
        "Tab" => Key::Tab,
        "⌫" => Key::Backspace,
        "Space" => ch(" "),
        "←" => Key::Left,
        "→" => Key::Right,
        "↑" => Key::Up,
        "↓" => Key::Down,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        c if m.ctrl => ch(&c.to_lowercase()),
        c => ch(c),
    };
    vec![(key, m)]
}

/// Every key a section's own group of the sheet names is taken there, in
/// the section as it opens (a list read, nothing selected but the first
/// row): none is listed that its screen ignores.
#[test]
fn the_sheet_lists_only_keys_the_sections_take() {
    let t = Temp::new("sheet-keys");
    let mut ignored = Vec::new();
    for s in Section::ALL {
        let rows = listed(&t).screens[s.index()].shortcuts();
        for (keys, what) in rows {
            for token in &keys {
                for (key, m) in sheet_keys(token) {
                    let mut p = listed(&t);
                    p.go(s);
                    p.key(&key, m);
                    // The commit field's keys want the field; the
                    // branches' keys want the branches, not read here.
                    let wants = (s == Section::Overview && what.contains("in message field")) || (s == Section::Branches && token != "f");
                    if p.key_ignored && !wants {
                        ignored.push(format!("{s:?}: {token} ({what})"));
                    }
                }
            }
        }
    }
    assert!(ignored.is_empty(), "{ignored:#?}");
}

/// Every menu: a click on an entry chooses it; a click elsewhere, Esc,
/// leaving the section and the panel losing the keys close it, and typing
/// then goes where it would without the menu.
#[test]
fn a_menu_chooses_by_click_and_closes_when_left() {
    use crate::ui::Hit;
    let t = Temp::new("menus");
    let mut p = listed(&t);
    drop_tasks(&mut p);
    // The menu opens over the list, which stays.
    let sorting = |p: &Panel| !pop_items(p).is_empty() && !pr_rows(p).is_empty();
    // A click on an entry chooses it, at once.
    p.click_action(SORT);
    assert!(sorting(&p));
    assert_eq!(pop_items(&p).iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), PrSort::ALL.iter().map(|s| s.label()).collect::<Vec<_>>());
    p.press(Hit::GitItem(super::SORT_ITEM + 2), Instant::now());
    assert!(waiting(&p).contains(&(LIST_LANE, "prs-open")), "{:?}", waiting(&p));
    let mut l = listing(PrFilter::Open, open_page(&t), None, epoch(SystemTime::now()));
    l.sort = PrSort::Oldest;
    give(&mut p, LIST_LANE, "prs-open", Ok(l));
    assert!(!sorting(&p) && pop_items(&p).is_empty(), "chosen and closed");
    assert_eq!(head(&p).sort.as_ref().map(|b| b.button.label.clone()), Some("Oldest".into()));
    drop_tasks(&mut p);
    // A click outside (a filter chip) closes it and does what it does.
    p.click_action(SORT);
    assert!(sorting(&p));
    p.press(Hit::GitAction(CHIP + 1), Instant::now());
    assert!(pop_items(&p).is_empty(), "closed");
    drop_tasks(&mut p);
    // The panel losing the keys closes it.
    p.click_action(SORT);
    p.blur();
    assert!(!p.screens[1].menu_open(&Page::List));
    // So does leaving the section, and coming back finds it closed.
    p.focused = true;
    p.click_action(SORT);
    p.go(Section::Overview);
    p.go(Section::PullRequests);
    assert!(!p.screens[1].menu_open(&Page::List));
}

/// The delete dialog quotes the comment's own words (not the text it
/// quotes), with who wrote it and when.
#[test]
fn the_excerpt_is_the_comments_own_words() {
    use super::super::pull::excerpt;
    assert_eq!(excerpt("> Should this rank by recency?\n\nYes, and by directory first."), "Yes, and by directory first.");
    assert_eq!(excerpt("> only a quote"), "only a quote");
    assert_eq!(excerpt(&"long ".repeat(30)).chars().count(), 81);
    assert_eq!(excerpt(""), "");
}
