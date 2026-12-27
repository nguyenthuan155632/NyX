//! Clicks on the panel as the window gives them: the panel's view laid
//! out by `ui::build`, the hit at the centre of each control found by
//! the lookup the window uses (`Layout::hit`, the last hit pushed wins),
//! and given to `Panel::press` as `main.rs` gives it. Every screen at the
//! panel's two widths, 640 pt and 520 pt.

use std::path::{Path, PathBuf};
use std::time::Instant;

use nyx_git::github::{PrFilter, PrSort};
use nyx_git::{Head, Status};

use super::branches::tests::{commit, git, real_repo};
use super::github::tests::{Temp, fake_gh, handle, parsed};
use super::github::{COUNTS_LANE, DIFF_LANE, FILES_LANE, LIST_LANE, PULL_LANE};
use super::list::Page;
use super::screen::Repo;
use super::shared::Loaded;
use super::{Control, Key, Mods, Outcome, Panel, Section};
use crate::scene::{Prim, Rect};
use crate::ui::pilotbar::PilotView;
use crate::ui::{Hit, Layout, StatusInfo, UiState, build};

use crate::scene::FakeMeasure as Fake;

/// Window widths (points) that give the docked panel its two widths.
const WINDOWS: [(f32, f32); 2] = [(1440.0, super::WIDTH), (1100.0, super::NARROW_WIDTH)];
const SCALE: f32 = 2.0;

pub(super) fn layout_with(p: &Panel, hover: Hit) -> Layout {
    layout_under(p, hover, None)
}

/// The same with Pilot open.
pub(super) fn layout_under(p: &Panel, hover: Hit, pilot: Option<&PilotView>) -> Layout {
    let v = p.view(SCALE);
    let status = StatusInfo::default();
    let st = UiState {
        width: p.window.0 * SCALE,
        height: p.window.1 * SCALE,
        scale: SCALE,
        window_focused: true,
        tabs: &[],
        status: &status,
        panes: &[],
        finder: None,
        history: None,
        glass: None,
        find: None,
        workers: None,
        phone: None,
        controlled: None,
        watermark: false,
        sidebar: None,
        git: Some(&v),
        hover,
        tab_scroll: 0,
        reveal_active: true,
        recent: Default::default(),
        web: Some(false),
        review: None,
        popup: None,
        tip: None,
        pilot,
        found: None,
    };
    build(&st, &mut Fake)
}

fn layout(p: &Panel) -> Layout {
    layout_with(p, Hit::None)
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn rect_of(l: &Layout, hit: Hit) -> Option<Rect> {
    l.hits.iter().rev().find(|(_, h)| *h == hit).map(|(r, _)| *r)
}

/// The text drawn inside `r`, to name a control in a message.
pub(super) fn words_in(l: &Layout, r: Rect) -> String {
    l.under
        .iter()
        .chain(&l.over)
        .filter_map(|p| if let Prim::Label(t) = p { Some(t) } else { None })
        .filter(|t| r.contains(t.x + 1.0, t.y))
        .map(|t| t.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_control(h: Hit) -> bool {
    matches!(h, Hit::GitSection(_) | Hit::GitHelp | Hit::GitExpand | Hit::GitFetch | Hit::GitField(_) | Hit::GitRow(_) | Hit::GitRowAction(..) | Hit::GitAction(_) | Hit::GitItem(_) | Hit::GitLink(_) | Hit::GitDialog(_))
}

/// Every control of the panel takes a click at its centre (a row, at
/// its left end, as its buttons lie over the rest): nothing drawn after
/// it lies over it.
fn assert_reachable(l: &Layout, what: &str) -> usize {
    // What a sheet or a dialog lies over is theirs: not reachable, rightly.
    let cover = l.hits.iter().find(|(_, h)| matches!(h, Hit::GitSheet | Hit::GitScrim)).map(|(r, _)| *r);
    let mut n = 0;
    for &(r, h) in l.hits.iter().filter(|(r, h)| is_control(*h) && r.w > 0.5 && r.h > 0.5) {
        let (x, y) = if matches!(h, Hit::GitRow(_)) { (r.x + 2.0, r.y + r.h / 2.0) } else { centre(r) };
        if !matches!(h, Hit::GitDialog(_)) && cover.is_some_and(|c| c.contains(x, y)) {
            continue;
        }
        assert_eq!(l.hit(x, y), h, "{what}: {h:?} \"{}\" is under another hit", words_in(l, r));
        n += 1;
    }
    n
}

/// The buttons, chips, tabs and fields of `l` (`GitAction`), once each.
fn actions(l: &Layout) -> Vec<(u8, Rect)> {
    let mut seen = Vec::new();
    for &(r, h) in l.hits.iter().rev() {
        if let Hit::GitAction(a) = h
            && r.w > 0.5
            && r.h > 0.5
            && !seen.iter().any(|&(b, _)| b == a)
        {
            seen.push((a, r));
        }
    }
    seen.sort_by_key(|&(a, _)| a);
    seen
}

/// A click at the centre of `hit`'s rect, through the window's lookup.
fn click(p: &mut Panel, hit: Hit) -> Outcome {
    let l = layout(p);
    let r = rect_of(&l, hit).unwrap_or_else(|| panic!("{hit:?} is not drawn"));
    let (x, y) = centre(r);
    let found = l.hit(x, y);
    assert_eq!(found, hit, "a click on \"{}\" finds {found:?}", words_in(&l, r));
    p.press(found, Instant::now())
}

/// The action of the control drawn with `words`.
fn action_named(p: &Panel, words: &str) -> u8 {
    let l = layout(p);
    actions(&l).into_iter().find(|&(_, r)| words_in(&l, r).contains(words)).map(|(a, _)| a).unwrap_or_else(|| panic!("no control \"{words}\": {:?}", actions(&l).iter().map(|&(a, r)| (a, words_in(&l, r))).collect::<Vec<_>>()))
}

fn click_named(p: &mut Panel, words: &str) -> Outcome {
    let a = action_named(p, words);
    click(p, Hit::GitAction(a))
}

/// Each control of the panel `make` gives (a fresh one per click): it is
/// reachable, and the screen acts on a click on each of its buttons
/// (`except`: those that may rightly do nothing there, by their words).
fn audit(what: &str, make: &dyn Fn() -> Panel, except: &[&str]) -> Vec<String> {
    let p = make();
    let l = layout(&p);
    assert!(assert_reachable(&l, what) > 0, "{what}: no controls");
    let mut seen = Vec::new();
    for (a, r) in actions(&l) {
        let words = words_in(&l, r);
        let mut p = make();
        let out = click(&mut p, Hit::GitAction(a));
        let quiet = p.click_ignored && !except.iter().any(|e| words.contains(e));
        assert!(!quiet, "{what}: a click on action {a} \"{words}\" does nothing ({out:?})");
        seen.push(format!("{a} {words}"));
    }
    seen
}

// --- A repository on disk: Overview, Commits, Branches. ---

/// A repository with a remote: one commit not pushed, a file changed,
/// one new, a second branch.
fn repo(name: &str) -> (PathBuf, PathBuf) {
    let (top, _origin, work) = real_repo(&format!("clicks-{name}"));
    commit(&work, "b.txt", "b\n", "Second");
    git(&work, &["branch", "feat"]);
    std::fs::write(work.join("a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(work.join("new.txt"), "new\n").unwrap();
    (top, work)
}

pub(super) fn on_disk(work: &Path, window: f32, section: Section) -> Panel {
    let mut p = Panel::default();
    p.set_window(window, 900.0);
    p.toggle();
    p.follow(Some(work), None);
    p.go(section);
    p.run_jobs();
    p
}

fn status_of(p: &Panel) -> Status {
    Status::clone(p.env.git.status.as_ref().expect("read"))
}

/// The Overview's card buttons sit on rows of the list: a click on them
/// once found the row under them (its hit was pushed after the row was
/// drawn), so Stage all, Commit…, Push and Pull did nothing.
#[test]
fn overview_buttons_take_their_clicks() {
    let (top, work) = repo("overview");
    for (window, width) in WINDOWS {
        let what = format!("Overview at {width} pt");
        let seen = audit(&what, &|| on_disk(&work, window, Section::Overview), &[]);
        for b in ["Pull", "Push", "Stage all", "Commit"] {
            assert!(seen.iter().any(|s| s.contains(b)), "{what}: no {b} in {seen:?}");
        }
        // Stage all stages everything, as ⇧S.
        let mut p = on_disk(&work, window, Section::Overview);
        assert!(!status_of(&p).unstaged.is_empty() && !status_of(&p).untracked.is_empty());
        let stage = action_named(&p, "Stage all");
        assert_eq!(stage, super::overview::ACT_STAGE_ALL);
        click(&mut p, Hit::GitAction(stage));
        p.run_jobs();
        let st = status_of(&p);
        assert!(st.unstaged.is_empty() && st.untracked.is_empty() && st.staged.len() == 2, "{what}: {st:?}");
        git(&work, &["reset", "--quiet"]);
        // Commit… opens the message field, as c.
        let mut p = on_disk(&work, window, Section::Overview);
        click_named(&mut p, "Commit");
        assert!(p.editing(), "{what}: Commit… opens the field");
        // Push and Pull start their job, as P and ⇧P do (never run here).
        for (b, tag) in [("Push", "push"), ("Pull", "pull")] {
            let mut p = on_disk(&work, window, Section::Overview);
            click_named(&mut p, b);
            let w = p.manual.waiting();
            assert!(w.iter().any(|(_, t)| t.contains(tag)), "{what}: {b} started nothing: {w:?}");
        }
    }
    let _ = std::fs::remove_dir_all(top);
}

#[test]
fn commits_and_branches_controls_take_their_clicks() {
    let (top, work) = repo("lists");
    for (window, width) in WINDOWS {
        audit(&format!("Commits at {width} pt"), &|| on_disk(&work, window, Section::Commits), &[]);
        // A commit's page: its buttons and files.
        let detail = || {
            let mut p = on_disk(&work, window, Section::Commits);
            p.key(&Key::Enter, Mods::default());
            p.run_jobs();
            assert_ne!(p.stacks[Section::Commits.index()].top().page, Page::List, "a commit's page");
            p
        };
        audit(&format!("a commit at {width} pt"), &detail, &[]);
        audit(&format!("Branches at {width} pt"), &|| on_disk(&work, window, Section::Branches), &[]);
    }
    let _ = std::fs::remove_dir_all(top);
}

/// The Review section: Show, under the pointer, opens its own row and not
/// the one selected; the page's buttons act.
#[test]
fn review_controls_take_their_clicks() {
    use super::findings::{ACT_SHOW, tests::World};
    let mut w = World::new("clicks");
    let (review, _) = w.start("Checkout");
    w.add(&review, "price", (12, 12));
    w.add_with(&review, "submit", (200, 201), 1, &"It was sent twice.\n\n".repeat(40));
    w.add(&review, "last", (201, 201));
    for (window, width) in WINDOWS {
        let what = format!("Review at {width} pt");
        assert_reachable(&layout(&w.panel(window)), &what);
        let opened = || {
            let mut p = w.panel(window);
            let row = p.view(SCALE).selected.expect("the first finding") + 1;
            let l = layout_with(&p, Hit::GitRow(row));
            let show = Hit::GitRowAction(row, ACT_SHOW);
            let (x, y) = centre(rect_of(&l, show).unwrap_or_else(|| panic!("{what}: no Show")));
            assert_eq!(l.hit(x, y), show, "{what}");
            p.press(show, Instant::now());
            assert_eq!(p.stacks[Section::Review.index()].top().page, Page::Detail(format!("{review}/0/submit")), "{what}");
            p.run_jobs();
            p
        };
        let seen = audit(&format!("a finding at {width} pt"), &opened, &[]);
        for b in ["Review", "Whole text", "Open in editor"] {
            assert!(seen.iter().any(|s| s.contains(b)), "{what}: no {b} in {seen:?}");
        }
        let mut p = opened();
        click_named(&mut p, "Whole text");
        click_named(&mut p, "Show diff");
        click_named(&mut p, "Review");
        assert_eq!(p.stacks[Section::Review.index()].top().page, Page::List, "{what}");
    }
}

/// Where two reviewers found the same: the other one's row on the page, the
/// menu of statuses there and in the list, and the bar of the rows marked.
#[test]
fn what_is_said_of_findings_takes_its_clicks() {
    use super::findings::{ACT_COPY, ACT_REVIEWER, ACT_STATUS, tests::World};
    let mut w = World::new("status-clicks");
    let (review, _) = w.start("Checkout");
    w.add(&review, "submit", (200, 201));
    w.add(&review, "price", (12, 12));
    let perf = w.join(&review, "perf");
    let mut json = serde_json::to_value(&w.service.reviews()[0].items[0].finding).unwrap();
    json["severity"] = "low".into();
    w.found(&review, Some(&perf), &json);
    for (window, width) in WINDOWS {
        let what = format!("Review at {width} pt");
        let marked = || {
            let mut p = w.panel(window);
            for key in [" ", "j", " "] {
                p.key(&Key::Char(key.into()), Mods::default());
            }
            p
        };
        assert_reachable(&layout(&marked()), &what);
        let copied = marked().press(Hit::GitAction(ACT_COPY), Instant::now());
        assert!(matches!(copied, Outcome::Copy(text) if text.starts_with("# Repair 3 findings")), "{what}");
        for from_bar in [true, false] {
            let mut p = marked();
            if from_bar {
                click(&mut p, Hit::GitAction(ACT_STATUS));
            } else {
                p.key(&Key::Escape, Mods::default());
                p.key(&Key::Char("s".into()), Mods::default());
            }
            menu_takes_clicks(&p, &what);
        }
        let page = || {
            let mut p = w.panel(window);
            p.key(&Key::Enter, Mods::default());
            p.run_jobs();
            p
        };
        audit(&format!("a finding of two at {width} pt"), &page, &[]);
        let mut p = page();
        click(&mut p, Hit::GitAction(ACT_REVIEWER + 1));
        assert_eq!(p.stacks[Section::Review.index()].top().page, Page::Detail(format!("{review}/1/submit")), "{what}");
        click(&mut p, Hit::GitAction(ACT_STATUS));
        menu_takes_clicks(&p, &what);
    }
}

/// Each entry of the menu open in `p` is where a click on it lands, and in
/// the window.
fn menu_takes_clicks(p: &Panel, what: &str) {
    let l = layout(p);
    let entries: Vec<_> = l.hits.iter().filter(|(_, h)| matches!(h, Hit::GitItem(_))).collect();
    let menu: Vec<_> = p.view(SCALE).screen.popover.expect("a menu").rows;
    for row in &menu {
        let super::super::ui::git::popover::PopRow::Item { hit, label, .. } = row else { continue };
        let (r, _) = entries.iter().find(|(_, h)| h == hit).unwrap_or_else(|| panic!("{what}: {label} is not drawn"));
        assert_eq!(l.hit(centre(*r).0, centre(*r).1), *hit, "{what}: {label}");
    }
}

/// The rail, `?`, the expand button and the fields, on every section.
#[test]
fn the_frame_takes_its_clicks() {
    let (top, work) = repo("frame");
    for (window, width) in WINDOWS {
        let mut p = on_disk(&work, window, Section::Overview);
        for s in Section::ALL {
            click(&mut p, Hit::GitSection(s));
            assert_eq!(p.section, s, "{width} pt");
            p.run_jobs();
            assert_reachable(&layout(&p), &format!("{s:?} at {width} pt"));
        }
        // The sheet: `?` opens it, it swallows clicks, the rail closes it.
        click(&mut p, Hit::GitHelp);
        assert!(p.sheet.is_some());
        let l = layout(&p);
        assert_reachable(&l, &format!("the sheet at {width} pt"));
        let body = rect_of(&l, Hit::GitSheet).unwrap();
        assert!(!l.hits.iter().any(|(r, h)| matches!(h, Hit::GitRow(_) | Hit::GitAction(_)) && l.hit(centre(*r).0, centre(*r).1) == *h && body.contains(centre(*r).0, centre(*r).1)), "nothing under the sheet takes a click");
        click(&mut p, Hit::GitHelp);
        assert!(p.sheet.is_none(), "? again closes it");
        click(&mut p, Hit::GitExpand);
        assert!(p.expanded);
        click(&mut p, Hit::GitExpand);
        assert!(!p.expanded);
    }
    let _ = std::fs::remove_dir_all(top);
}

/// A click never goes through a dialog to what is under it; its own
/// controls act, and it opens on Cancel.
#[test]
fn a_dialog_takes_every_click_on_the_panel() {
    let (top, work) = repo("dialog");
    for (window, width) in WINDOWS {
        let mut p = on_disk(&work, window, Section::Overview);
        let under = layout(&p);
        let push = action_named(&p, "Push");
        p.dialog = Some(super::screen::confirm_delete("d", "feat", "Loses one commit.", Some("origin/feat")));
        assert_eq!(p.dialog.as_ref().unwrap().focused(), Control::Cancel, "it opens on Cancel");
        let l = layout(&p);
        assert_reachable(&l, &format!("the dialog at {width} pt"));
        // Where Push was, the scrim takes the click.
        let (x, y) = centre(rect_of(&under, Hit::GitAction(push)).unwrap());
        assert_eq!(l.hit(x, y), Hit::GitScrim, "{width} pt");
        for &(r, h) in &under.hits {
            if is_control(h) && !matches!(h, Hit::GitDialog(_)) && rect_of(&l, Hit::Git).is_some_and(|g| g.contains(centre(r).0, centre(r).1)) {
                let (x, y) = centre(r);
                assert!(matches!(l.hit(x, y), Hit::GitScrim | Hit::GitDialog(_)), "{width} pt: {h:?} under the dialog takes a click");
            }
        }
        // Even given a hit from under it, the panel does nothing.
        assert_eq!(p.press(Hit::GitAction(push), Instant::now()), Outcome::Handled);
        assert!(p.manual.waiting().iter().all(|(_, t)| !t.contains("push")), "no push through the dialog");
        assert!(p.dialog.is_some());
        p.press(Hit::GitRow(0), Instant::now());
        assert!(p.dialog.is_some());
        click(&mut p, Hit::GitDialog(Control::Cancel));
        assert!(p.dialog.is_none(), "Cancel closes it");
    }
    let _ = std::fs::remove_dir_all(top);
}

// --- GitHub through a gh that answers fixtures: Pull requests, a pull
// request's page, its review. ---

/// Give the waiting job `lane`/`tag` answer `v`, as the worker would:
/// a fixture read once per test run (`parsed`) instead of a gh started
/// for each panel the audits make.
fn give<T: std::any::Any + Send>(p: &mut Panel, to: Section, lane: &'static str, tag: &'static str, v: T) {
    let task = {
        let mut ts = p.manual.tasks.lock().unwrap();
        let i = ts.iter().position(|t| t.lane() == lane && t.tag() == tag).unwrap_or_else(|| panic!("no {lane}/{tag} in {:?}", ts.iter().map(|t| (t.lane(), t.tag())).collect::<Vec<_>>()));
        ts.remove(i)
    };
    let mut d = super::github::tests::answer(super::worker::To::Screen(to), lane, tag, Ok::<T, nyx_git::Error>(v));
    d.stamp = task.stamp;
    d.to = task.to;
    if let Some(d) = p.hub.receive(d) {
        p.deliver(d);
    }
}

/// Forget the jobs started (never run), their lanes freed.
fn drop_tasks(p: &mut Panel) {
    loop {
        let tasks: Vec<_> = std::mem::take(&mut *p.manual.tasks.lock().unwrap());
        if tasks.is_empty() {
            return;
        }
        for t in tasks {
            let _ = p.hub.receive(t.failed(nyx_git::Error::Other("not run".into())));
        }
    }
}

fn gh_status() -> Status {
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

/// The Pull requests list of the fixtures, at `window` points.
fn pulls(t: &Temp, window: f32) -> Panel {
    let mut p = Panel::default();
    p.set_window(window, 900.0);
    let root = PathBuf::from("/nonexistent/nyx-clicks-test");
    p.env.repo = Repo { dir: Some(root.clone()), root: Some(root.clone()), branch: None };
    p.hub.set_place(Some(root));
    p.open = true;
    p.focused = true;
    p.env.git.loaded(Ok(Loaded { status: gh_status(), has_remote: true }));
    p.env.github = super::github::Store::new(None);
    p.env.github.set_ready(handle(fake_gh(t, "counts.json")), "you-dev");
    p.go(Section::PullRequests);
    let counts = parsed("counts.json", |gh| gh.pr_counts().unwrap());
    give(&mut p, Section::PullRequests, COUNTS_LANE, "prs-counts", counts);
    let page = parsed("list-open.json", |gh| gh.pull_requests(PrFilter::Open, PrSort::Updated, None).unwrap());
    give(&mut p, Section::PullRequests, LIST_LANE, "prs-open", super::pulls::open_listing(page, super::shared::epoch(std::time::SystemTime::now()) - 120));
    drop_tasks(&mut p);
    let _ = t;
    p
}

/// #418's page.
fn pull_page(t: &Temp, window: f32) -> Panel {
    let mut p = pulls(t, window);
    p.key(&Key::Char("j".into()), Mods::default());
    p.key(&Key::Enter, Mods::default());
    let detail = parsed("pr-418.json", |gh| gh.pull_request(418).unwrap());
    give(&mut p, Section::PullRequests, PULL_LANE, "pr-detail", (418u32, detail));
    drop_tasks(&mut p);
    assert_eq!(p.stacks[Section::PullRequests.index()].top().page, Page::Detail("418".into()));
    p
}

const DIFF: &str = "\
diff --git a/crates/nyx-term/src/grid/cell.rs b/crates/nyx-term/src/grid/cell.rs
index 2222222..3333333 100644
--- a/crates/nyx-term/src/grid/cell.rs
+++ b/crates/nyx-term/src/grid/cell.rs
@@ -28,4 +28,4 @@ impl Cell {
     pub fn width(&self) -> u8 {
-        self.flags & 1
+        let wide = self.flags & WIDE != 0;
     }
";

/// #418's review, its files and diff read.
fn reviewing(t: &Temp, window: f32) -> Panel {
    let mut p = pull_page(t, window);
    p.key(&Key::Char("R".into()), Mods { shift: true, ..Mods::default() });
    let files = parsed("files-412.json", |gh| gh.pull_request_files(418).unwrap());
    give(&mut p, Section::PullRequests, FILES_LANE, "rv-files", (418u32, None::<String>, files));
    let diff = std::sync::Arc::new(nyx_git::parse_diff(DIFF.as_bytes(), nyx_git::DiffLimits::default()));
    give(&mut p, Section::PullRequests, DIFF_LANE, "rv-diff", (418u32, None::<String>, diff));
    drop_tasks(&mut p);
    p
}

#[test]
fn pull_request_chips_take_their_clicks() {
    let t = Temp::new("clicks-chips");
    for (window, width) in WINDOWS {
        let what = format!("Pull requests at {width} pt");
        let seen = audit(&what, &|| pulls(&t, window), &[]);
        assert!(seen.len() >= 5, "{what}: {seen:?}");
        // Mine, as 2: the filter changes and its list is read.
        let mut p = pulls(&t, window);
        let mine = action_named(&p, "Mine");
        assert_eq!(mine, super::pulls::CHIP + 1);
        click(&mut p, Hit::GitAction(mine));
        assert!(p.manual.waiting().contains(&(LIST_LANE, "prs-mine")), "{what}: {:?}", p.manual.waiting());
        let l = layout(&p);
        let chip = rect_of(&l, Hit::GitAction(mine)).unwrap();
        assert!(words_in(&l, chip).contains("Mine"));
        // Each chip, by its words.
        for (k, name) in ["Open", "Mine", "Review", "Draft", "Merged"].into_iter().enumerate() {
            let mut p = pulls(&t, window);
            let a = action_named(&p, name);
            assert_eq!(a, super::pulls::CHIP + k as u8, "{what}: {name}");
            click(&mut p, Hit::GitAction(a));
            assert!(!p.click_ignored, "{what}: {name}");
        }
    }
}

#[test]
fn a_pull_requests_page_and_review_take_their_clicks() {
    let t = Temp::new("clicks-page");
    for (window, width) in WINDOWS {
        let seen = audit(&format!("#418 at {width} pt"), &|| pull_page(&t, window), &[]);
        // The narrow panel keeps Review and shows GitHub as its mark alone.
        let wide = width == super::WIDTH;
        for b in ["Pull requests", "Review", "Checkout", "GitHub", "Conversation", "Commits", "Checks", "Files"].into_iter().filter(|&b| wide || b != "GitHub") {
            assert!(seen.iter().any(|s| s.contains(b)), "#418 at {width} pt: no {b} in {seen:?}");
        }
        // A tab, as ]: the Files tab shows and its files are read.
        let mut p = pull_page(&t, window);
        click_named(&mut p, "Files");
        assert!(p.manual.waiting().iter().any(|&(l, _)| l == FILES_LANE), "{width} pt: {:?}", p.manual.waiting());
        // GitHub opens the page (the window opens only GitHub's https).
        let github = action_named(&pull_page(&t, 1440.0), "GitHub");
        let mut p = pull_page(&t, window);
        assert!(rect_of(&layout(&p), Hit::GitAction(github)).is_some(), "{width} pt");
        let out = click(&mut p, Hit::GitAction(github));
        assert!(matches!(&out, Outcome::OpenUrl(u) if u.starts_with("https://github.com/")), "{out:?}");
        audit(&format!("the review at {width} pt"), &|| reviewing(&t, window), &[]);
    }
}

/// #418's page with the viewer allowed to react to, edit and delete
/// every comment: each has its ☺ and its head's buttons.
fn page_of_yours(t: &Temp, window: f32) -> Panel {
    let mut p = pulls(t, window);
    p.key(&Key::Char("j".into()), Mods::default());
    p.key(&Key::Enter, Mods::default());
    let mut d = parsed("pr-418.json", |gh| gh.pull_request(418).unwrap());
    let allow = |m: &mut nyx_git::github::CommentMeta| {
        m.can_react = true;
        m.can_update = true;
        m.can_delete = true;
    };
    allow(&mut d.body_meta);
    for t in &mut d.threads {
        t.comments.iter_mut().for_each(|c| allow(&mut c.meta));
    }
    for item in &mut d.timeline {
        match item {
            nyx_git::github::TimelineItem::Comment(c) => allow(&mut c.meta),
            nyx_git::github::TimelineItem::Review(r) => allow(&mut r.meta),
            nyx_git::github::TimelineItem::Thread(t) => t.comments.iter_mut().for_each(|c| allow(&mut c.meta)),
            _ => {}
        }
    }
    give(&mut p, Section::PullRequests, PULL_LANE, "pr-detail", (418u32, d));
    drop_tasks(&mut p);
    p
}

/// The point a pointer clicks a control at: a row at its left end (its
/// buttons lie over the rest), else its centre.
fn point_of(r: Rect, h: Hit) -> (f32, f32) {
    if matches!(h, Hit::GitRow(_)) { (r.x + 2.0, r.y + r.h / 2.0) } else { centre(r) }
}

/// Every item control of the page `make` gives, scrolled down a screen
/// at a time, including those shown only while their row is selected or
/// under the pointer: drawn while the pointer is on it, the window's
/// lookup at its centre finds it, and a press on it is taken. Returns
/// the codes seen.
fn items_act(what: &str, make: &dyn Fn() -> Panel) -> Vec<u32> {
    let mut seen: Vec<u32> = Vec::new();
    let mut last = Vec::new();
    for step in 0..60 {
        let at = |p: &mut Panel| p.scroll(step as f32 * 400.0);
        let mut p = make();
        at(&mut p);
        let l = layout(&p);
        let sig: Vec<(Rect, Hit)> = l.hits.clone();
        if step > 0 && sig == last {
            break;
        }
        last = sig;
        // The pointer on nothing, then on each row (or box) of the page.
        let hovers: Vec<Hit> = std::iter::once(Hit::None).chain(l.hits.iter().filter(|(_, h)| matches!(h, Hit::GitAction(_) | Hit::GitRow(_))).map(|&(_, h)| h)).collect();
        for hover in hovers {
            let lh = layout_with(&p, hover);
            for &(r, h) in lh.hits.iter().filter(|(r, h)| matches!(h, Hit::GitItem(_)) && r.w > 0.5 && r.h > 0.5) {
                let Hit::GitItem(code) = h else { continue };
                if seen.contains(&code) {
                    continue;
                }
                let (x, y) = point_of(r, h);
                // The pointer on it: the frame drawn then is what the press
                // looks up.
                let on = layout_with(&p, h);
                assert_eq!(on.hit(x, y), h, "{what}: item {code:#x} \"{}\" at ({x}, {y}), under the pointer, is not what a click finds", words_in(&on, r));
                let mut q = make();
                at(&mut q);
                let out = q.press(h, Instant::now());
                assert!(!q.click_ignored, "{what}: item {code:#x} \"{}\" does nothing ({out:?})", words_in(&on, r));
                if code & 0xFF == super::pull::C_PICK && code < super::pull::PICK_CODE {
                    // The picker shows by the ☺, wherever the ☺ is: once it
                    // opened under the comment, out of view near the bottom.
                    let after = layout(&q);
                    let pop = rect_of(&after, Hit::GitPopover).unwrap_or_else(|| panic!("{what}: ☺ {code:#x} opened no picker"));
                    let body = rect_of(&after, Hit::Git).unwrap();
                    assert!(pop.y >= body.y && pop.y + pop.h <= body.y + body.h && pop.x >= body.x && pop.x + pop.w <= body.x + body.w + 0.5, "{what}: the picker {pop:?} is out of the panel {body:?}");
                    // Its own hits, pushed after its body's: each on top.
                    let from = after.hits.iter().rposition(|(_, h)| *h == Hit::GitPopover).unwrap();
                    let own = &after.hits[from + 1..];
                    assert_eq!(own.iter().filter(|(_, h)| matches!(h, Hit::GitItem(c) if c & 0xFF >= super::pull::C_REACT)).count(), 8, "{what}: the picker's eight reactions");
                    for &(r, h) in own {
                        assert!(pop.contains(centre(r).0, centre(r).1), "{what}: {h:?} out of the picker");
                        assert_eq!(after.hit(centre(r).0, centre(r).1), h, "{what}: a reaction under another hit");
                    }
                    // Its body takes the clicks between them, not the page.
                    assert_eq!(after.hit(pop.x + 2.0, pop.y + 2.0), Hit::GitPopover);
                }
                seen.push(code);
            }
        }
    }
    seen
}

/// The add-reaction button, Quote reply, Edit and Delete of every comment
/// of a page (shown on the comment under the pointer), and the pickers
/// they open, take their clicks where they are drawn.
#[test]
fn a_pages_comment_controls_take_their_clicks() {
    let t = Temp::new("clicks-items");
    for (window, width) in WINDOWS {
        let what = format!("#418 at {width} pt");
        let seen = items_act(&what, &|| page_of_yours(&t, window));
        let picks = seen.iter().filter(|&&c| c & 0xFF == super::pull::C_PICK && c < super::pull::PICK_CODE).count();
        assert!(picks >= 2, "{what}: ☺ on the description and the comments: {seen:x?}");
        for c in [super::pull::C_EDIT, super::pull::C_QUOTE, super::pull::C_DELETE] {
            assert!(seen.iter().any(|&s| s & 0xFF == c && s < super::pull::PICK_CODE), "{what}: no control {c} in {seen:x?}");
        }
    }
}

/// A tab of a pull request's page is lit under the pointer, as rows and
/// buttons are.
#[test]
fn tabs_light_under_the_pointer() {
    let t = Temp::new("clicks-hover");
    let p = pull_page(&t, 1440.0);
    let files = action_named(&p, "Files");
    let text = |l: &Layout| {
        let r = rect_of(l, Hit::GitAction(files)).unwrap();
        l.under.iter().find_map(|q| if let Prim::Label(t) = q { (t.text == "Files" && r.contains(t.x + 1.0, t.y)).then_some(t.color) } else { None }).unwrap()
    };
    assert_ne!(text(&layout(&p)), text(&layout_with(&p, Hit::GitAction(files))));
}

/// A notice on a pull request's page lies under its row of buttons, not
/// over them: they stay to be clicked.
#[test]
fn a_notice_leaves_the_page_buttons_clear() {
    let t = Temp::new("clicks-notice-below");
    for (window, _) in WINDOWS {
        let mut p = pull_page(&t, window);
        p.screens[Section::PullRequests.index()].dismiss();
        p.key(&Key::Char("A".into()), Mods { shift: true, ..Mods::default() });
        assert!(p.view(1.0).screen.notice.is_some(), "{window}: refused, said");
        let l = layout(&p);
        let notice = l.hits.iter().rev().find(|(_, h)| *h == Hit::GitPopover).expect("the notice").0;
        let refresh = rect_of(&l, Hit::GitAction(super::pull::REFRESH)).expect("↻");
        assert!(notice.y >= refresh.y + refresh.h, "{window}: the notice {notice:?} over ↻ {refresh:?}");
        let (x, y) = centre(refresh);
        assert_eq!(l.hit(x, y), Hit::GitAction(super::pull::REFRESH), "{window}");
    }
}

/// A page scrolled past its header pins a compact one over the rows: ←,
/// the number and title, the tabs; its controls take their clicks (the
/// rows under it are cut to below it), and a tab clicked there switches
/// the page's tab as the full header's does.
#[test]
fn the_pinned_strip_takes_its_clicks() {
    use crate::ui::git::Body;
    use crate::ui::git::pr::PIN_H;
    let t = Temp::new("clicks-pinned");
    for (window, _) in WINDOWS {
        let mut p = pull_page(&t, window);
        p.set_window(window, 520.0);
        let pinned = |p: &Panel| matches!(&p.view(1.0).screen.body, Body::Pull(v) if v.pinned.is_some());
        assert!(!pinned(&p), "{window}: the header shows: nothing pinned");
        p.scroll(400.0);
        assert!(pinned(&p), "{window}: scrolled past the header");
        let l = layout(&p);
        // The strip: the ← and the tabs on one line, at the top of the rows.
        let back = rect_of(&l, Hit::GitAction(super::pull::BACK)).expect("the strip's ←");
        let tab = super::pull::TAB + 1;
        let r = rect_of(&l, Hit::GitAction(tab)).expect("the strip's Commits tab");
        let cy = back.y + back.h / 2.0;
        assert!((r.y + r.h / 2.0 - cy).abs() < 1.0 && r.h <= PIN_H * SCALE + 0.5, "{window}: {r:?} beside ← {back:?}");
        let strip_bottom = cy + PIN_H * SCALE / 2.0;
        // Nothing of a row under the strip takes a click there.
        for (q, h) in &l.hits {
            if matches!(h, Hit::GitItem(_) | Hit::GitLink(_)) || matches!(h, Hit::GitAction(a) if *a >= super::pull::ITEM) {
                assert!(q.y >= strip_bottom - 0.5, "{window}: {h:?} at {q:?} under the strip");
            }
        }
        let (found, _) = press_at(&mut p, r.x + r.w / 2.0, r.y + r.h / 2.0);
        assert_eq!(found, Hit::GitAction(tab), "{window}");
        let Body::Pull(v) = p.view(1.0).screen.body else { panic!("the page") };
        let tabs = v.rows.iter().find_map(|(_, r)| if let crate::ui::git::pr::PullKind::Tabs(t) = &r.kind { Some(t.clone()) } else { None }).expect("the full header again, at the top");
        assert!(tabs[1].2, "{window}: Commits chosen: {tabs:?}");
    }
}

/// A press at `(x, y)` as the window gives it: the pointer moved there
/// first, each frame drawn with what the last one found under it, until
/// what is under it stays; then the press on what the window finds there.
fn press_at(p: &mut Panel, x: f32, y: f32) -> (Hit, Outcome) {
    let mut hover = Hit::None;
    for _ in 0..6 {
        let found = layout_with(p, hover).hit(x, y);
        if found == hover {
            break;
        }
        hover = found;
    }
    let found = layout_with(p, hover).hit(x, y);
    (found, p.press(found, Instant::now()))
}

/// The sort button of the Pull requests list opens its menu on a click
/// where it is drawn, the pointer on it, as `s` does; a second click
/// shuts it.
#[test]
fn the_sort_button_opens_its_menu_where_it_is_clicked() {
    let t = Temp::new("clicks-sort");
    for (window, width) in WINDOWS {
        let mut p = pulls(&t, window);
        let sort = Hit::GitAction(super::pulls::SORT);
        let r = rect_of(&layout(&p), sort).unwrap_or_else(|| panic!("{width} pt: no sort button"));
        let (x, y) = centre(r);
        let (found, _) = press_at(&mut p, x, y);
        assert_eq!(found, sort, "{width} pt: a click on the sort button finds {found:?}");
        let after = layout_with(&p, sort);
        assert!(rect_of(&after, Hit::GitPopover).is_some(), "{width} pt: the sort menu is not drawn");
        assert!(!p.click_ignored, "{width} pt");
        let (again, _) = press_at(&mut p, x, y);
        assert_eq!(again, sort, "{width} pt: the open menu lies over its button");
        assert!(rect_of(&layout(&p), Hit::GitPopover).is_none(), "{width} pt: a second click shuts it");
    }
}

/// The ☺ `code` is a thread comment's: its row is indented in the box.
fn in_thread(p: &Panel, code: u32) -> bool {
    use crate::ui::git::CardPart;
    use crate::ui::git::pr::{ItemControl, PullKind};
    let crate::ui::git::Body::Pull(v) = p.view(1.0).screen.body else { return false };
    let has = |cs: &[ItemControl]| cs.iter().any(|c| matches!(c, ItemControl::React { hit } if *hit == code));
    // In its reactions' row, indented in the thread's box; with none yet,
    // in its head strip, inside the box (not a box's own top).
    v.rows.iter().any(|(_, r)| match &r.kind {
        PullKind::Controls { left, .. } => r.indent > 0.0 && has(left),
        PullKind::Event { controls, .. } => r.card == Some(CardPart::Middle) && has(controls),
        _ => false,
    })
}

/// The ☺ of a comment inside a review thread opens the reaction picker on
/// the first click where it is drawn (the pointer on the comment, then on
/// the ☺), on the panel as it is after that click (not a fresh one), and
/// after the comment was selected by a click on its text.
#[test]
fn a_threads_comment_opens_its_picker_where_its_smiley_is_clicked() {
    let t = Temp::new("clicks-thread-smiley");
    for (window, width) in WINDOWS {
        let make = || page_of_yours(&t, window);
        let mut done = 0;
        for step in 0..60 {
            let mut p = make();
            p.scroll(step as f32 * 300.0);
            // Each thread comment shown: its box is a stop whose ☺ is drawn
            // while the pointer is on the box.
            let l = layout(&p);
            let boxes: Vec<(Rect, Hit)> = l.hits.iter().filter(|(r, h)| matches!(h, Hit::GitAction(a) if *a >= super::pull::ITEM) && r.w > 0.5 && r.h > 20.0).copied().collect();
            for (br, bh) in boxes {
                let on_box = layout_with(&p, bh);
                let smiley = on_box.hits.iter().rev().find(|(r, h)| matches!(h, Hit::GitItem(c) if c & 0xFF == super::pull::C_PICK && *c < super::pull::PICK_CODE) && br.contains(centre(*r).0, centre(*r).1)).copied();
                let Some((sr, Hit::GitItem(code))) = smiley else { continue };
                if !in_thread(&p, code) {
                    continue;
                }
                // The first click, on the ☺.
                let mut q = make();
                q.scroll(step as f32 * 300.0);
                let (x, y) = centre(sr);
                let (found, _) = press_at(&mut q, x, y);
                assert_eq!(found, Hit::GitItem(code), "{width} pt: a click on the ☺ finds {found:?}");
                let after = layout(&q);
                assert!(rect_of(&after, Hit::GitPopover).is_some(), "{width} pt: the first click on a thread comment's ☺ opens no picker");
                // A click on the comment's text first, then on the ☺.
                let mut q = make();
                q.scroll(step as f32 * 300.0);
                // On its head strip (its first row), left of its buttons:
                // the comment, nothing else.
                let head = l.hits.iter().filter(|(_, h)| *h == bh).map(|(r, _)| *r).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or(br);
                let (first, _) = press_at(&mut q, head.x + 40.0, head.y + 6.0);
                assert_eq!(first, bh, "{width} pt: a click on the comment's head finds {first:?}");
                let l = layout(&q);
                if let Some(r) = rect_of(&l, Hit::GitItem(code)) {
                    let (x, y) = centre(r);
                    let (found, _) = press_at(&mut q, x, y);
                    assert_eq!(found, Hit::GitItem(code), "{width} pt: after a click on the comment, a click on its ☺ finds {found:?}");
                    assert!(rect_of(&layout(&q), Hit::GitPopover).is_some(), "{width} pt: after a click on the comment, its ☺ opens no picker");
                }
                done += 1;
            }
            if done >= 2 {
                break;
            }
        }
        assert!(done > 0, "{width} pt: no thread comment with a ☺ was found");
    }
}

/// A left click at `(x, y)` replayed as the window gives it, and what
/// follows it in the app before the next look (`main.rs`): the pointer
/// moves there and each frame is drawn with what the last one found under
/// it (`cursor_moved`, `refresh_hover`); the press goes to what the frame
/// shows there (`mouse_input`, `chrome_click`, `git_click`: ⇧ read, then
/// `Panel::press`); the release, the chrome's, is swallowed; a window at
/// the back gets the focus and may lose it again at once
/// (`WindowEvent::Focused`, `Panel::window_focus`); answers are taken
/// (`Watched::poll`) and the next frame is drawn; the pointer moves by a
/// point. What the frame then shows under the pointer.
fn app_click(p: &mut Panel, x: f32, y: f32) -> (Hit, Layout) {
    p.set_shift(false);
    let (found, _) = press_at(p, x, y);
    p.window_focus(true);
    p.window_focus(false);
    p.window_focus(true);
    p.poll();
    drop_tasks(p);
    let frame = layout_with(p, found);
    let hover = frame.hit(x + 1.0, y);
    (found, layout_with(p, hover))
}

/// Click `hit` where it is drawn, as the app does (`app_click`); its
/// popover must show after.
fn opens_popover(p: &mut Panel, hit: Hit, what: &str) {
    let l = layout_with(p, hit);
    let r = rect_of(&l, hit).unwrap_or_else(|| panic!("{what}: {hit:?} is not drawn"));
    let (x, y) = centre(r);
    let (found, after) = app_click(p, x, y);
    assert_eq!(found, hit, "{what}: a click on it finds {found:?}");
    assert!(rect_of(&after, Hit::GitPopover).is_some(), "{what}: a click opens nothing");
}

/// The pull request's merge box, open or folded.
fn merge_open(p: &Panel) -> Option<bool> {
    use crate::ui::git::pr::Dock;
    let crate::ui::git::Body::Pull(v) = p.view(1.0).screen.body else { return None };
    match v.dock {
        Some(Dock::Merge(m)) => Some(m.open),
        _ => None,
    }
}

/// Every button that opens a popover (or the merge box) opens it on a
/// click as the app replays it, the focus of a window at the back coming
/// and going included: ☺ on a thread comment and on a top-level comment,
/// ⋯, the list's sort, the reviewer picker's button, the new pull
/// request's base, the merge bar's ▾.
#[test]
fn a_click_as_the_app_gives_it_opens_each_popover() {
    let t = Temp::new("clicks-app");
    for (window, width) in WINDOWS {
        // The list's sort.
        let mut p = pulls(&t, window);
        opens_popover(&mut p, Hit::GitAction(super::pulls::SORT), &format!("sort at {width} pt"));
        // ⋯ of the page.
        let mut p = page_of_yours(&t, window);
        opens_popover(&mut p, Hit::GitAction(super::pull::MORE), &format!("⋯ at {width} pt"));
        // ☺ of comments: in a thread and not, wherever on the page.
        let (mut thread, mut top) = (false, false);
        for step in 0..60 {
            if thread && top {
                break;
            }
            let mut p = page_of_yours(&t, window);
            p.scroll(step as f32 * 300.0);
            let l = layout(&p);
            let boxes: Vec<(Rect, Hit)> = l.hits.iter().filter(|(r, h)| matches!(h, Hit::GitAction(a) if *a >= super::pull::ITEM) && r.w > 0.5 && r.h > 20.0).copied().collect();
            for (br, bh) in boxes {
                let on_box = layout_with(&p, bh);
                let smiley = on_box.hits.iter().rev().find(|(r, h)| matches!(h, Hit::GitItem(c) if c & 0xFF == super::pull::C_PICK && *c < super::pull::PICK_CODE) && br.contains(centre(*r).0, centre(*r).1)).copied();
                let Some((_, Hit::GitItem(code))) = smiley else { continue };
                let inside = in_thread(&p, code);
                if (inside && thread) || (!inside && top) {
                    continue;
                }
                let mut q = page_of_yours(&t, window);
                q.scroll(step as f32 * 300.0);
                opens_popover(&mut q, Hit::GitItem(code), &format!("☺ {} at {width} pt", if inside { "in a thread" } else { "of a comment" }));
                if inside {
                    thread = true;
                } else {
                    top = true;
                }
            }
        }
        assert!(thread && top, "{width} pt: ☺ in a thread {thread}, of a comment {top}");
        // The reviewer picker's button, for a viewer who may ask.
        let mut p = pulls(&t, window);
        p.key(&Key::Char("j".into()), Mods::default());
        p.key(&Key::Enter, Mods::default());
        let mut d = parsed("pr-418.json", |gh| gh.pull_request(418).unwrap());
        d.viewer_can_triage = true;
        give(&mut p, Section::PullRequests, PULL_LANE, "pr-detail", (418u32, d));
        drop_tasks(&mut p);
        for _ in 0..40 {
            if rect_of(&layout(&p), Hit::GitItem(super::pull::ASK_CODE)).is_some() {
                break;
            }
            p.scroll(300.0);
        }
        opens_popover(&mut p, Hit::GitItem(super::pull::ASK_CODE), &format!("the reviewer picker at {width} pt"));
        // The merge bar's ▾ opens the box.
        let mut p = page_of_yours(&t, window);
        if let Some(Hit::GitAction(a)) = layout(&p).hits.iter().map(|&(_, h)| h).find(|h| *h == Hit::GitAction(super::pull::EXPAND)) {
            let r = rect_of(&layout(&p), Hit::GitAction(a)).unwrap();
            let (x, y) = centre(r);
            let (found, _) = app_click(&mut p, x, y);
            assert_eq!(found, Hit::GitAction(a));
            assert_eq!(merge_open(&p), Some(true), "{width} pt: the merge bar's ▾ opens no box");
        }
        // The new pull request's base.
        let mut p = pulls(&t, window);
        p.env.github.info = Some(nyx_git::github::RepoInfo {
            id: "R_nyx".into(),
            viewer: nyx_git::github::Person { login: "you-dev".into(), ..Default::default() },
            name_with_owner: "nyx-term/nyx".into(),
            url: "https://github.com/nyx-term/nyx".into(),
            default_branch: Some("main".into()),
            merge_methods: Default::default(),
            delete_branch_on_merge: false,
            required_approvals: None,
            viewer_can_push: true,
            archived: false,
            parent: None,
        });
        drop_tasks(&mut p);
        p.key(&Key::Char("n".into()), Mods::default());
        let prep = super::create::Prep {
            head: "feat/history-palette".into(),
            base: "main".into(),
            commits: Vec::new(),
            bases: vec!["main".into(), "release/1.0".into()],
            pushed: super::create::Pushed::Yes { behind: 0 },
            remote: "origin/feat/history-palette".into(),
            template: None,
        };
        give(&mut p, Section::PullRequests, super::worker::READ, "pr-new-prep", ("feat/history-palette".to_string(), Ok::<super::create::Prep, nyx_git::Error>(prep)));
        drop_tasks(&mut p);
        p.key(&Key::Escape, Mods::default());
        opens_popover(&mut p, Hit::GitItem(super::create::BASE as u32), &format!("the base at {width} pt"));
    }
}

/// The keys stay in the panel while it has something to close: Esc that
/// closes a menu (opened by a click on a window at the back) or puts a
/// notice away is the panel's, and so is what is typed after; a notice
/// timing out or an answer coming changes nothing of who has the keys.
/// Only Esc at the list, the documented way out, gives them to the
/// terminal. `Panel::keys` is what the app routes keys by (`Win::git_keys`).
#[test]
fn esc_that_closes_a_menu_or_a_notice_keeps_the_keys() {
    let t = Temp::new("keys-esc");
    let none = Mods::default();
    let mut p = pulls(&t, 1440.0);
    opens_popover(&mut p, Hit::GitAction(super::pulls::SORT), "sort");
    assert!(p.keys());
    assert_eq!(p.key(&Key::Escape, none), Outcome::Handled);
    assert!(p.keys(), "Esc closing the sort menu gave the keys away");
    assert!(rect_of(&layout(&p), Hit::GitPopover).is_none(), "Esc closes the menu");
    // "/4852": the filter, typed into.
    assert_eq!(p.key(&Key::Char("/".into()), none), Outcome::Handled);
    for c in ["4", "8", "5", "2"] {
        assert_eq!(p.key(&Key::Char(c.into()), none), Outcome::Handled);
    }
    assert!(p.keys());
    assert_eq!(p.key(&Key::Escape, none), Outcome::Handled, "Esc leaves the field");
    assert!(p.keys());
    // A notice: Esc puts it away, nothing more.
    p.notify("Copied", "a line");
    assert_eq!(p.key(&Key::Escape, none), Outcome::Handled);
    assert!(p.keys(), "Esc on a notice gave the keys away");
    assert!(p.notice.is_none());
    // A notice going by itself, an answer: the keys stay.
    p.notify("Copied", "a line");
    let (gone, _) = p.due(Instant::now() + std::time::Duration::from_secs(30));
    assert!(gone && p.notice.is_none());
    p.window_focus(false);
    p.poll();
    p.window_focus(true);
    drop_tasks(&mut p);
    assert!(p.keys(), "a timer or an answer moved the keys");
    for c in ["A", "j"] {
        p.key(&Key::Char(c.into()), Mods { shift: c == "A", ..none });
        assert!(p.keys(), "{c} after a notice went to the terminal");
    }
    // Esc at the list: the way out.
    assert_eq!(p.key(&Key::Escape, none), Outcome::ToPanes);
}
