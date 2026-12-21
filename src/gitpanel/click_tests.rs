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
use crate::ui::{Hit, Layout, StatusInfo, UiState, build};

use crate::scene::FakeMeasure as Fake;

/// Window widths (points) that give the docked panel its two widths.
const WINDOWS: [(f32, f32); 2] = [(1440.0, super::WIDTH), (1100.0, super::NARROW_WIDTH)];
const SCALE: f32 = 2.0;

fn layout_with(p: &Panel, hover: Hit) -> Layout {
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
        watermark: false,
        sidebar: None,
        git: Some(&v),
        hover,
        tab_scroll: 0,
        reveal_active: true,
        recent: [None; 2],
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
fn words_in(l: &Layout, r: Rect) -> String {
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

fn on_disk(work: &Path, window: f32, section: Section) -> Panel {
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
