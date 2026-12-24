use super::*;
use crate::gitpanel::screen::Repo;
use crate::gitpanel::shared::Loaded;
use crate::gitpanel::worker::{self, Stamp, To};
use crate::gitpanel::{Control, Outcome, Panel, Section};
use crate::ui::git::bar::BarKind;
use nyx_git::{Remote, RemoteUrl, Upstream};
use std::path::{Path, PathBuf};

mod real;

const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };
const CMD: Mods = Mods { cmd: true, shift: false, alt: false, ctrl: false };
const ALT_CMD: Mods = Mods { cmd: true, shift: false, alt: true, ctrl: false };
/// Ages are from the panel's clock.
fn now() -> i64 {
    epoch(std::time::SystemTime::now())
}
const HOUR: i64 = 3_600;
const DAY: i64 = 86_400;
const IME: &str = "feature/ime-composition-overlay-respects-cursor-shape-and-wide-glyphs-in-cjk-locales";

fn ch(c: &str) -> Key {
    Key::Char(c.into())
}

fn up(name: &str, ahead: u32, behind: u32) -> Option<Upstream> {
    Some(Upstream { name: name.into(), ahead, behind, gone: false })
}

fn local(name: &str, current: bool, upstream: Option<Upstream>, ago: i64, subject: &str) -> Branch {
    // As git says it: an upstream named origin/… is on origin.
    let on = upstream.as_ref().and_then(|u| u.name.strip_prefix("origin/")).map(str::to_string);
    let upstream_remote = on.as_ref().map(|_| "origin".to_string());
    Branch { name: name.into(), sha: format!("{:040}", 1), current, upstream, upstream_remote, upstream_branch: on, subject: subject.into(), time: now() - ago, merged: false, stale: false }
}

#[test]
fn the_lease_names_the_remote_branch_pushed_to() {
    let mut t = target("feat/x", true);
    t.remote = "upstream".into();
    t.branch = "feat/x-remote".into();
    let d = force_dialog("feat/x", &t, &[], false);
    assert_eq!(d.radios, [("With lease".to_string(), Some("Stops if upstream/feat/x-remote changed since your last fetch.".to_string())), ("Force".to_string(), None)]);
    t.tracking = None;
    let d = force_dialog("feat/x", &t, &[], false);
    assert_eq!(d.radios[0].1.as_deref(), Some("Stops if upstream/feat/x-remote exists: you have not fetched it."));
    assert!(d.radios.iter().all(|(label, note)| !label.contains("origin") && !note.as_deref().unwrap_or("").contains("origin")));
    // Whoever asks says which remote branch it is about.
    let d = screen::confirm_force_push("t", "main", Vec::new(), "Stops if fork/main changed since your last fetch.");
    assert_eq!(d.radios[0].1.as_deref(), Some("Stops if fork/main changed since your last fetch."));
}

/// Where a push of `branch` writes in a repository of its own with
/// `origin` as its remote, which has the branch as of the last fetch
/// when `fetched`.
pub(crate) fn target(branch: &str, fetched: bool) -> PushTarget {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("nyx-target-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "--quiet"]);
    quiet(&dir);
    git(&dir, &["remote", "add", "origin", "/nonexistent/origin.git"]);
    if fetched {
        commit(&dir, "a.txt", "a\n", "First");
        git(&dir, &["update-ref", &format!("refs/remotes/origin/{branch}"), "HEAD"]);
    }
    let t = nyx_git::Repo::open(&dir).unwrap().push_target(branch).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    t
}

/// The answer of the counting job for `name`.
fn unique(name: &str, local_only: u32, with_upstream: u32) -> worker::Payload {
    Box::new((name.to_string(), Ok::<_, Error>(UniqueCommits { local_only, with_upstream })))
}

/// The answer of the force push read for `branch`.
fn force_answer(branch: &str, lost: Vec<Commit>) -> worker::Payload {
    let a: ForceAnswer = (branch.to_string(), Ok((target(branch, true), lost)));
    Box::new(a)
}

fn remote(branch: &str, ago: i64, subject: &str) -> RemoteBranch {
    RemoteBranch { remote: "origin".into(), branch: branch.into(), sha: format!("{:040}", 2), subject: subject.into(), time: now() - ago }
}

/// The mockup's branches, in the order nyx-git gives them.
fn data() -> Data {
    let o = |b: &str| format!("origin/{b}");
    Data {
        local: vec![
            local("feat/history-palette", true, up(&o("feat/history-palette"), 2, 1), 2 * HOUR, "Rank history entries by directory before recency"),
            local("main", false, up("origin/main", 0, 0), DAY, "Release 0.14.2"),
            local("perf/glyph-atlas-batching", false, up(&o("perf/glyph-atlas-batching"), 1, 8), 2 * DAY, "Upload atlas pages in one queue submit"),
            local("fix/csv-columns", false, up(&o("fix/csv-columns"), 0, 0), DAY, "Pin CSV columns on reflow"),
            local(IME, false, up(&o(IME), 0, 5), 7 * DAY, "Track composition range per wide glyph"),
            Branch { merged: true, ..local("fix/scrollback-clamp", false, up(&o("fix/scrollback-clamp"), 0, 3), 2 * DAY, "Clamp scrollback to 100k lines by default") },
            Branch { stale: true, ..local("spike/metal-direct", false, None, 120 * DAY, "WIP: draw glyphs with Metal directly") },
        ],
        remotes: vec![Remote {
            name: "origin".into(),
            url: Some("git@github.com:nyx-term/nyx.git".into()),
            location: Some(RemoteUrl { host: "github.com".into(), owner: "nyx-term".into(), repo: "nyx".into() }),
            branches: vec![
                remote("main", DAY, "Release 0.14.2"),
                remote("feat/history-palette", 3 * HOUR, "Add ⌃R binding and palette view"),
                remote("fix/csv-columns", DAY, "Pin CSV columns on reflow"),
                remote("perf/pty-ring-buffer", 3 * HOUR, "Move PTY reads off the main thread"),
                remote("feat/sixel-graphics", 4 * DAY, "Decode sixel bands into an RGBA atlas page"),
            ],
        }],
        base: Some("main".into()),
    }
}

fn on(name: &str) -> Head {
    Head::Branch { name: name.into(), sha: Some("c41d0aa0123456789".into()) }
}

fn status(head: Head) -> Status {
    Status { head, upstream: None, base: Some("main".into()), last_fetch: None, operation: None, staged: Vec::new(), unstaged: Vec::new(), untracked: Vec::new() }
}

fn deliver(p: &mut Panel, lane: &'static str, tag: &'static str, result: Result<worker::Payload, Error>) {
    p.deliver(Done { to: To::Screen(Section::Branches), lane, tag, coalesce: false, changes: false, stamp: Stamp { generation: 0, seq: 0 }, result });
}

/// An open, focused panel on the Branches of a repository at a path
/// that is not read, with `d` as its branches.
fn panel_with(d: Data, head: Head, width: f32) -> Panel {
    let mut p = Panel::default();
    p.set_window(width, 900.0);
    let root = PathBuf::from("/nonexistent/nyx-branches-test");
    p.env.repo = Repo { dir: Some(root.clone()), root: Some(root.clone()), branch: None };
    p.hub.set_place(Some(root));
    p.open = true;
    p.focused = true;
    p.env.git.loaded(Ok(Loaded { status: status(head), has_remote: !d.remotes.is_empty() }));
    p.go(Section::Branches);
    deliver(&mut p, LIST, "branches", Ok(Box::new(d)));
    clear(&p);
    p
}

fn panel() -> Panel {
    panel_with(data(), on("feat/history-palette"), 1440.0)
}

fn view(p: &Panel) -> ScreenView {
    p.view(1.0).screen
}

fn lines(p: &Panel) -> Vec<Line> {
    match view(p).body {
        Body::Window(w) => w.rows.into_iter().map(|r| if let RowView::Branch(l) = r { l } else { panic!("{r:?}") }).collect(),
        other => panic!("{other:?}"),
    }
}

fn row_named(p: &Panel, name: &str) -> BranchRow {
    lines(p).into_iter().find_map(|l| if let Line::Branch(b) = l { (b.name == name).then_some(b) } else { None }).unwrap_or_else(|| panic!("{name}"))
}

fn waiting(p: &Panel) -> Vec<(&'static str, &'static str)> {
    p.manual.waiting()
}

fn clear(p: &Panel) {
    p.manual.tasks.lock().unwrap().clear();
}

fn with_ctx<R>(p: &Panel, f: impl FnOnce(&dyn Screen, &Ctx) -> R) -> R {
    let i = Section::Branches.index();
    let frame = p.stacks[i].top();
    let c = crate::gitpanel::ctx(&p.env, &p.filters[i].text, p.narrow(), &frame.list, p.body_size());
    f(p.screens[i].as_ref(), &c)
}

fn select(p: &mut Panel, id: &str) {
    let row = with_ctx(p, |s, c| s.row_of(&Page::List, id, c)).unwrap_or_else(|| panic!("{id}"));
    p.on_list(1, |l, h, v| l.select(row, h, v));
}

fn selected_id(p: &Panel) -> Option<String> {
    let row = p.stacks[Section::Branches.index()].top().list.selected?;
    with_ctx(p, |s, c| s.row_id(&Page::List, row, c))
}

fn bar_buttons(p: &Panel) -> Vec<(String, bool)> {
    match view(p).bar.expect("the bar").kind {
        BarKind::Item { buttons, .. } | BarKind::Field { buttons, .. } => buttons.into_iter().map(|b| (b.button.label, b.button.disabled)).collect(),
    }
}

fn line_text(p: &Panel) -> String {
    view(p)
        .bar
        .expect("the bar")
        .line
        .into_iter()
        .filter_map(|i| match i {
            LineItem::Text(s) => Some(s.text),
            LineItem::Chip(c) => Some(c.text),
            LineItem::Icon(..) => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn ages_are_short() {
    let t = |s: i64| short_secs(s as u64);
    assert_eq!([t(5), t(5 * 60), t(2 * HOUR), t(DAY), t(7 * DAY), t(120 * DAY), t(800 * DAY)], ["now", "5m", "2h", "1d", "1w", "4mo", "2y"]);
}

/// The rows of the mockup: sections with counts, the columns of each
/// branch, chips with their own icons, and the remote's line.
#[test]
fn the_rows_of_the_mockup() {
    let p = panel();
    let all = lines(&p);
    assert_eq!(all[0], Line::Label { text: "Local".into(), count: 7, note: String::new() });
    assert_eq!(all[9], Line::Label { text: "Remote".into(), count: 5, note: "origin · github.com/nyx-term/nyx".into() });
    assert_eq!(all[8], Line::Gap(GAP_H));
    let cur = row_named(&p, "feat/history-palette");
    assert_eq!((cur.bold, cur.name_tone, cur.sync.clone(), cur.age.as_str()), (true, Tone::Mint, SyncCell::Counts(2, 1), "2h"));
    assert_eq!(cur.chip.as_ref().map(|c| (c.text.as_str(), c.style)), Some(("current", ChipStyle::Pill)));
    assert_eq!(cur.subject.as_deref(), Some("Rank history entries by directory before recency"));
    assert_eq!(cur.pr, None, "the pull request slot waits for its data");
    let merged = row_named(&p, "fix/scrollback-clamp");
    assert_eq!((merged.icon, merged.name_tone, merged.chip.as_ref().map(|c| (c.text.as_str(), c.style, c.icon))), (Icon::Merge, Tone::Dim, Some(("merged", ChipStyle::Pill, Some(Icon::Merge)))));
    let stale = row_named(&p, "spike/metal-direct");
    assert_eq!((stale.icon, stale.subject_tone, stale.age.as_str()), (Icon::Clock, Tone::Dim, "4mo"));
    assert_eq!(stale.chip.map(|c| (c.text, c.style)), Some(("stale".into(), ChipStyle::Pill)), "a word in a pill, not colour alone");
    assert_eq!(stale.sync, SyncCell::Text("—".into(), Tone::Dim));
    // The long name whole in the row: drawing cuts it to the column.
    assert_eq!(row_named(&p, IME).age, "1w");
    let r = row_named(&p, "origin/feat/sixel-graphics");
    assert_eq!((r.sync, r.chip), (SyncCell::Text("—".into(), Tone::Dim), None));
    // The heights of the sections.
    let Body::Window(w) = view(&p).body else { unreachable!() };
    assert_eq!(w.heights.len(), 1 + 7 + 1 + 1 + 5);
    assert_eq!(w.stops.iter().filter(|s| **s).count(), 12, "only branches take the selection");
    assert_eq!(view(&p).filter.as_deref(), Some("Filter branches"));
    let tools: Vec<String> = view(&p).tools.into_iter().map(|t| t.button.label).collect();
    assert_eq!(tools, ["Fetch", "New branch"]);
    assert!(line_text(&p).contains("in main, safe to delete"), "the legend");
}

/// A branch's pull request number is a link to its page, and `v` on the
/// row goes there too.
#[test]
fn a_rows_pull_request_opens_its_page() {
    use crate::gitpanel::list::Page as P;
    use crate::ui::Hit;
    use nyx_git::github::{BranchPr, PrState};
    let mut p = panel();
    let pr = BranchPr { number: 418, state: PrState::Open, branch: "feat/history-palette".into(), from_fork: false, updated_at: 0, url: String::new() };
    p.env.github.branch_prs = vec![pr];
    assert_eq!(row_named(&p, "feat/history-palette").pr_action, Some(ACT_OPEN_PR));
    assert_eq!(row_named(&p, "main").pr_action, None, "no pull request, no link");
    let row = |p: &Panel, name: &str| match view(p).body {
        Body::Window(w) => w.first + w.rows.iter().position(|r| matches!(r, RowView::Branch(Line::Branch(b)) if b.name == name)).unwrap(),
        other => panic!("{other:?}"),
    };
    let i = row(&p, "origin/feat/history-palette");
    assert_eq!(p.press(Hit::GitRowAction(i, ACT_OPEN_PR), std::time::Instant::now()), Outcome::Handled);
    assert_eq!((p.section, p.stacks[Section::PullRequests.index()].top().page.clone()), (Section::PullRequests, P::Detail("418".into())));
    // `v` on the row.
    let mut p = panel();
    p.env.github.branch_prs = p.env.github.branch_prs.iter().cloned().chain([BranchPr { number: 7, state: PrState::Draft, branch: "feat/history-palette".into(), from_fork: false, updated_at: 0, url: String::new() }]).collect();
    select(&mut p, &local_id("feat/history-palette"));
    p.key(&ch("v"), NONE);
    assert_eq!((p.section, p.stacks[Section::PullRequests.index()].top().page.clone()), (Section::PullRequests, P::Detail("7".into())));
    // On a branch without one, nothing.
    let mut p = panel();
    select(&mut p, &local_id("main"));
    p.key(&ch("v"), NONE);
    assert_eq!(p.section, Section::Branches);
}

/// Below 1180 points of window the subject column goes; the pull
/// request slot shows GitHub's pull request of the branch, with its
/// checks when the store has them.
#[test]
fn narrow_rows_and_the_pull_request_slot() {
    use nyx_git::github::{BranchPr, CheckState, PrState};
    let mut p = panel_with(data(), on("feat/history-palette"), 1100.0);
    assert_eq!(row_named(&p, "main").subject, None);
    let pr = BranchPr { number: 418, state: PrState::Open, branch: "feat/history-palette".into(), from_fork: false, updated_at: 0, url: String::new() };
    p.env.github.branch_prs = vec![pr];
    assert_eq!(row_named(&p, "feat/history-palette").pr, Some((418, PrMark::Open)));
    let mut attention: Vec<nyx_git::github::Attention> = crate::gitpanel::github::tests::parsed("watch.json", |gh| gh.watch().unwrap()).attention;
    attention.retain(|a| a.pr.number == 418);
    assert_eq!(attention[0].pr.checks.state, Some(CheckState::Failed));
    p.env.github.attention = Some(attention);
    assert_eq!(row_named(&p, "feat/history-palette").pr, Some((418, PrMark::Failing)));
    assert_eq!(row_named(&p, "origin/feat/history-palette").pr, Some((418, PrMark::Failing)));
    assert_eq!(row_named(&p, "main").pr, None);
    assert_eq!(PrMark::Merged.icon(), (Icon::Merge, Tone::Purple));
    assert_eq!(PrMark::with_checks(PrState::Merged, Some(CheckState::Failed)), PrMark::Merged);
    assert_eq!(PrMark::with_checks(PrState::Open, Some(CheckState::Pending)), PrMark::Pending);
    assert_eq!(PrMark::with_checks(PrState::Open, Some(CheckState::Passed)), PrMark::Passing);
}

#[test]
fn disabled_reasons() {
    let d = data();
    let st = status(on("feat/history-palette"));
    let t = |name: &str| Target::Local(d.local.iter().find(|b| b.name == name).unwrap().clone());
    let a = actions(&t("feat/history-palette"), &d, Some(&st), true, None);
    assert!(a.checkout.unwrap_err().contains("Already checked out"));
    assert!(a.delete.unwrap_err().contains("can't be deleted"));
    assert!(a.rename.is_ok() && a.pull.is_ok() && a.push.is_ok());
    let a = actions(&t("spike/metal-direct"), &d, Some(&st), true, None);
    assert!(a.pull.unwrap_err().contains("No upstream"), "no upstream: Pull is off");
    assert!(a.push.is_ok(), "Push sets the upstream");
    assert!(a.checkout.is_ok() && a.delete.is_ok());
    let a = actions(&t("main"), &d, Some(&st), false, None);
    assert!(a.push.unwrap_err().contains("no remote") && a.pull.is_err());
    let a = actions(&t("main"), &d, Some(&st), true, Some("fetch"));
    assert!(a.push.unwrap_err().contains("Wait for the fetch"));
    let gone = Branch { upstream: Some(Upstream { gone: true, ..up("origin/x", 0, 0).unwrap() }), ..t("main").into_local() };
    assert!(actions(&Target::Local(gone), &d, Some(&st), true, None).pull.unwrap_err().contains("gone"));
    // A remote branch: checkout makes a tracking branch, delete deletes
    // it on the remote; the rest is for local branches.
    let r = Target::Remote(remote("perf/pty-ring-buffer", 0, ""));
    let a = actions(&r, &d, Some(&st), true, None);
    assert!(a.checkout.is_ok() && a.delete.is_ok());
    assert!(a.rename.is_err() && a.pull.is_err() && a.push.is_err());
    let a = actions(&Target::Remote(remote("main", 0, "")), &d, Some(&st), true, None);
    assert!(a.checkout.is_ok(), "main tracks it: its checkout is main's");
    let a = actions(&Target::Remote(remote("feat/history-palette", 0, "")), &d, Some(&st), true, None);
    assert!(a.checkout.unwrap_err().contains("Already checked out"));
    assert!(fetch_state(false, None).unwrap_err().contains("no remote"));
    assert!(fetch_state(true, Some("push")).is_err() && fetch_state(true, None).is_ok());
    // Names before git sees them.
    let taken = |n: &str| n == "main";
    assert!(check_name("feat/x", taken).is_ok());
    for bad in ["", "a b", "-x", "a..b", "x/", "x.lock", "a:b", ".x", "a/.b", "HEAD", "x~1"] {
        assert!(check_name(bad, taken).is_err(), "{bad:?}");
    }
    assert!(check_name("main", taken).unwrap_err().contains("already exists"));
}

impl Target {
    fn into_local(self) -> Branch {
        match self {
            Target::Local(b) => b,
            Target::Remote(_) => panic!("a remote branch"),
        }
    }
}

/// The Delete dialog's words come from the commits only the branch has.
#[test]
fn dialog_text_from_unique_commits() {
    let d = data();
    let perf = d.local[2].clone();
    let u = |local_only, with_upstream| UniqueCommits { local_only, with_upstream };
    assert_eq!(delete_text(&perf, u(1, 1), Some("main")), "1 commit on this branch is not on any other branch. Deleting it loses that commit.");
    assert_eq!(delete_text(&perf, u(3, 3), Some("main")), "3 commits on this branch are not on any other branch. Deleting it loses those commits.");
    let merged = d.local[5].clone();
    assert_eq!(delete_text(&merged, u(0, 0), Some("main")), "It is merged into main: deleting it loses no commit.");
    assert_eq!(
        delete_text(&d.local[3], u(0, 2), Some("main")),
        "Every commit on it is on another branch or tag: deleting it loses none. Deleting origin/fix/csv-columns as well loses 2 commits."
    );
    let c = Commit {
        sha: "c41d0aa0".into(),
        short_sha: "c41d0aa".into(),
        parents: Vec::new(),
        subject: "Fix".into(),
        body: String::new(),
        author_name: "Zoë Ångström".into(),
        author_email: String::new(),
        author_time: 0,
        refs: Vec::new(),
    };
    let t = target("feat/x", true);
    let words = |lost: &[Commit], refused: bool, t: &PushTarget| force_text(t, lost, refused).into_iter().map(|s| s.text).collect::<String>();
    assert_eq!(words(std::slice::from_ref(&c), false, &t), "origin/feat/x has 1 commit you don’t have: c41d0aa by Zoë Ångström. A force push removes it from origin.");
    let many = words(&vec![c; 5], false, &t);
    assert!(many.starts_with("origin/feat/x has 5 commits") && many.contains("and 2 more"));
    assert_eq!(words(&[], false, &t), "origin/feat/x has no commits you don’t have, as of your last fetch. A force push replaces it with yours.");
    assert!(words(&[], true, &t).contains("has commits you have not fetched"), "refused with nothing known: never 'nothing lost'");
    let never = target("feat/x", false);
    assert!(words(&[], false, &never).starts_with("origin had no branch feat/x"));
    assert!(words(&[], true, &never).starts_with("origin has a branch feat/x you have not fetched"));
    // A local upstream is no branch on a remote: never offered, never
    // said to lose anything.
    let tracks_main = Branch { upstream_remote: None, upstream_branch: None, ..local("feat", false, up("main", 2, 0), 0, "") };
    assert_eq!(remote_upstream(&tracks_main), None);
    assert_eq!(delete_text(&tracks_main, u(2, 5), Some("main")), "2 commits on this branch are not on any other branch. Deleting it loses those commits.");
    // A remote's branch of another name, by its own name.
    let other = Branch { upstream_branch: Some("theirs".into()), ..local("mine", false, up("origin/theirs", 0, 0), 0, "") };
    assert_eq!(remote_upstream(&other), Some(("origin".into(), "theirs".into())));
    assert_eq!(wait_for("delete_remote"), "Wait for the remote branch to be deleted");
    assert_eq!(wait_for("force_push"), "Wait for the force push to finish");
}

/// The dialogs ask first: plain Return never deletes or force pushes,
/// the box shows only with an upstream, the action runs with its keys.
#[test]
fn plain_return_never_deletes_or_force_pushes() {
    let mut p = panel();
    select(&mut p, &local_id("perf/glyph-atlas-batching"));
    p.key(&Key::Backspace, NONE);
    assert_eq!(waiting(&p), [("read", "unique")]);
    clear(&p);
    deliver(&mut p, READ, "unique", Ok(unique("perf/glyph-atlas-batching", 1, 1)));
    let d = p.view(1.0).dialog.expect("the delete dialog");
    assert_eq!(d.text.iter().map(|s| s.text.as_str()).collect::<String>(), "1 commit on this branch is not on any other branch. Deleting it loses that commit.");
    assert_eq!(d.check, Some(("Also delete origin/perf/glyph-atlas-batching".into(), false)));
    assert_eq!(d.focus, Control::Cancel, "Cancel has the focus");
    p.key(&Key::Tab, NONE);
    assert_eq!(p.key(&Key::Enter, NONE), Outcome::Handled);
    assert!(p.view(1.0).dialog.is_some() && waiting(&p).is_empty(), "Return on Delete does nothing");
    p.key(&Key::Backspace, CMD);
    assert_eq!(waiting(&p), [("index", "delete")]);
    // No upstream, no box.
    let mut p = panel();
    select(&mut p, &local_id("spike/metal-direct"));
    p.key(&Key::Backspace, NONE);
    deliver(&mut p, READ, "unique", Ok(unique("spike/metal-direct", 4, 4)));
    assert_eq!(p.view(1.0).dialog.unwrap().check, None);
    p.key(&Key::Enter, NONE);
    assert!(p.view(1.0).dialog.is_none(), "Return cancels");
    // ⌥⌘P: what the force push removes, then the dialog.
    let mut p = panel();
    clear(&p);
    p.key(&ch("p"), ALT_CMD);
    assert_eq!(waiting(&p), [("read", "remote_only")]);
    clear(&p);
    deliver(&mut p, READ, "remote_only", Ok(force_answer("feat/history-palette", Vec::new())));
    let d = p.view(1.0).dialog.expect("the force push dialog");
    assert_eq!(d.radios[0], ("With lease".into(), Some("Stops if origin/feat/history-palette changed since your last fetch.".into())));
    assert_eq!(d.radio, 0, "with lease first");
    assert!(d.text[0].text.starts_with("origin/feat/history-palette has"));
    p.key(&Key::Enter, NONE);
    assert!(waiting(&p).is_empty() && p.view(1.0).dialog.is_none());
    p.key(&ch("p"), ALT_CMD);
    deliver(&mut p, READ, "remote_only", Ok(force_answer("feat/history-palette", Vec::new())));
    clear(&p);
    p.key(&Key::Tab, NONE);
    p.key(&Key::Tab, NONE);
    p.key(&Key::Tab, NONE);
    assert_eq!(p.key(&Key::Enter, NONE), Outcome::Handled);
    assert!(waiting(&p).is_empty(), "Return on Force push does nothing");
    p.key(&ch("p"), ALT_CMD);
    assert_eq!(waiting(&p), [("remote", "force_push")]);
    // A push refused asks the same.
    let mut p = panel();
    p.key(&ch("p"), NONE);
    clear(&p);
    deliver(&mut p, REMOTE, "push", Err(Error::Rejected("non-fast-forward".into())));
    assert!(waiting(&p).contains(&("read", "remote_only")));
    assert!(view(&p).banner.is_none(), "a refused push asks, it is no failure");
}

#[test]
fn keys_map_to_actions() {
    let mut p = panel();
    // The list opens on the current branch, and the bar is its.
    assert_eq!(selected_id(&p), Some(local_id("feat/history-palette")), "the current branch, selected");
    let b = bar_buttons(&p);
    assert_eq!(b.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Checkout", "Rename", "Pull", "Push", "Delete"]);
    assert_eq!(b.iter().map(|x| x.1).collect::<Vec<_>>(), [true, false, false, false, true]);
    // ⌫ on the current branch: why not, no job.
    p.key(&Key::Backspace, NONE);
    assert!(waiting(&p).is_empty());
    assert!(line_text(&p).contains("can't be deleted"));
    p.key(&ch("j"), NONE);
    assert!(!line_text(&p).contains("can't be deleted"), "the next key clears it");
    for (k, want) in [(ch("p"), ("remote", "push")), (ch("P"), ("remote", "pull")), (Key::Enter, ("index", "checkout"))] {
        let mut p = panel();
        select(&mut p, &local_id("main"));
        clear(&p);
        p.key(&k, NONE);
        assert_eq!(waiting(&p), [want], "{k:?}");
    }
    let mut p = panel();
    p.key(&ch("f"), NONE);
    assert_eq!(waiting(&p), [("remote", "fetch")]);
    p.env.git.running.insert(REMOTE, "fetch");
    assert_eq!(view(&p).tools[0].button.label, "Fetching…");
    assert!(view(&p).tools[0].button.disabled, "off while a remote job runs");
    // `n`: the name field, from the selected branch; Esc closes it.
    let mut p = panel();
    select(&mut p, &local_id("main"));
    p.key(&ch("n"), NONE);
    assert!(p.editing());
    assert!(line_text(&p).contains("New branch from main"));
    p.commit("feat new");
    assert!(line_text(&p).contains("no spaces"), "checked as typed");
    assert!(bar_buttons(&p)[0].1, "Create is off");
    p.key(&Key::Enter, NONE);
    assert!(waiting(&p).is_empty());
    p.key(&Key::Escape, NONE);
    assert!(!p.editing() && view(&p).bar.is_some_and(|b| matches!(b.kind, BarKind::Item { .. })));
    p.key(&ch("n"), NONE);
    p.commit("feat/new");
    p.key(&Key::Enter, NONE);
    assert_eq!(waiting(&p), [("index", "create")]);
    // `r`: prefilled, all selected; a remote branch says why not.
    let mut p = panel();
    select(&mut p, &local_id("fix/csv-columns"));
    p.key(&ch("r"), NONE);
    let Some(BarKind::Field { input, .. }) = view(&p).bar.map(|b| b.kind) else { panic!() };
    assert_eq!((input.text.as_str(), input.selection), ("fix/csv-columns", Some((0, 15))));
    assert_eq!(p.key(&ch("v"), CMD), Outcome::Paste);
    p.key(&Key::Escape, NONE);
    select(&mut p, &remote_id("origin", "perf/pty-ring-buffer"));
    p.key(&ch("r"), NONE);
    assert!(!p.editing() && line_text(&p).contains("renamed on the remote"));
    // ↩ on a remote branch makes a branch tracking it.
    clear(&p);
    p.key(&Key::Enter, NONE);
    assert_eq!(waiting(&p), [("index", "checkout")]);
    // Git's word on a name shows in the field, which stays.
    let mut p = panel();
    p.key(&ch("n"), NONE);
    p.commit("ok");
    p.key(&Key::Enter, NONE);
    deliver(&mut p, INDEX, "create", Err(Error::InvalidName("“ok” is not a valid branch name".into())));
    assert!(p.editing() && line_text(&p).contains("not a valid branch name"));
    // A checkout refused keeps everything, and says why.
    let mut p = panel();
    deliver(&mut p, INDEX, "checkout", Err(Error::Conflict("Your local changes to the following files would be overwritten by checkout: a.txt".into())));
    let b = view(&p).banner.unwrap();
    assert_eq!(b.strong, "Not checked out.");
    assert!(b.text.ends_with("Nothing was changed."));
    let sheet = p.screens[Section::Branches.index()].shortcuts();
    assert_eq!(sheet[0], (vec!["↩".to_string()], "Check out".to_string()));
    assert!(sheet.iter().any(|(k, w)| k == &["⌥⌘P".to_string()] && w == "Force push…"));
}

#[test]
fn banners_say_what_failed() {
    assert_eq!(problem(Op::Fetch, &Error::Offline("x".into())).strong, "Offline.");
    assert_eq!(problem(Op::Push, &Error::Auth("denied".into())).strong, "Not allowed.");
    assert_eq!(problem(Op::Pull, &Error::TimedOut).strong, "Timed out.");
    assert_eq!(problem(Op::Pull, &Error::Diverged("x".into())).strong, "Diverged.");
    assert_eq!(problem(Op::Delete, &Error::Rejected("not fully merged".into())).strong, "Not deleted.");
    assert_eq!(problem(Op::Rename, &Error::InvalidName("bad".into())).strong, "Not a valid name.");
    assert_eq!(problem(Op::Create, &Error::Other("exists".into())).strong, "Creating the branch failed.");
    let mut p = panel();
    p.key(&ch("f"), NONE);
    deliver(&mut p, REMOTE, "fetch", Err(Error::Offline("no route".into())));
    let b = view(&p).banner.unwrap();
    assert_eq!(b.strong, "Offline.");
    assert!(b.action.is_some(), "Retry");
    clear(&p);
    p.click_action(BANNER);
    assert!(waiting(&p).contains(&("remote", "fetch")) || p.hub.pending("remote", "fetch"), "Retry fetches again");
}

/// The selection stays on its branch across reads, follows a rename
/// and goes to the branch beside one deleted.
#[test]
fn the_selection_follows_rename_and_delete() {
    let mut p = panel();
    select(&mut p, &local_id("fix/csv-columns"));
    // A new list in another order: still on it.
    let mut d = data();
    d.local.swap(1, 3);
    deliver(&mut p, LIST, "branches", Ok(Box::new(d.clone())));
    assert_eq!(selected_id(&p), Some(local_id("fix/csv-columns")));
    // Renamed: on the new name.
    p.key(&ch("r"), NONE);
    p.commit("fix/csv-reflow");
    p.key(&Key::Enter, NONE);
    assert!(waiting(&p).contains(&("index", "rename")));
    deliver(&mut p, INDEX, "rename", Ok(Box::new(())));
    assert!(!p.editing(), "the field closes");
    d.local[1].name = "fix/csv-reflow".into();
    d.local.swap(0, 1);
    deliver(&mut p, LIST, "branches", Ok(Box::new(d.clone())));
    assert_eq!(selected_id(&p), Some(local_id("fix/csv-reflow")));
    // Deleted: on the branch after it.
    select(&mut p, &local_id("main"));
    p.key(&Key::Backspace, NONE);
    deliver(&mut p, READ, "unique", Ok(unique("main", 0, 0)));
    p.key(&Key::Backspace, CMD);
    d.local.retain(|b| b.name != "main");
    deliver(&mut p, LIST, "branches", Ok(Box::new(d.clone())));
    assert_eq!(selected_id(&p), Some(local_id(IME)));
    // The last local one: on the one before.
    select(&mut p, &local_id("spike/metal-direct"));
    p.key(&Key::Backspace, NONE);
    deliver(&mut p, READ, "unique", Ok(unique("spike/metal-direct", 0, 0)));
    p.key(&Key::Backspace, CMD);
    d.local.pop();
    deliver(&mut p, LIST, "branches", Ok(Box::new(d)));
    assert_eq!(selected_id(&p), Some(local_id("fix/scrollback-clamp")));
}

#[test]
fn the_states() {
    // The first read waits.
    let mut p = panel();
    p.set_screen(Section::Branches, Box::<Branches>::default());
    assert!(matches!(view(&p).body, Body::Loading { .. }));
    // A failed read later keeps the list, under a banner.
    let mut p = panel();
    deliver(&mut p, LIST, "branches", Err(Error::Other("index.lock".into())));
    assert!(matches!(view(&p).body, Body::Window(_)));
    assert!(view(&p).banner.unwrap().text.contains("index.lock"));
    // No commits: no branches yet.
    let empty = Data { local: Vec::new(), remotes: Vec::new(), base: None };
    let p = panel_with(empty, Head::Branch { name: "main".into(), sha: None }, 1440.0);
    let Body::Notice(n) = view(&p).body else { panic!() };
    assert_eq!(n.title, "No branches yet");
    assert!(view(&p).filter.is_none());
    // A filter that keeps nothing.
    let mut p = panel();
    p.key(&ch("/"), NONE);
    p.commit("zzz");
    let Body::Notice(n) = view(&p).body else { panic!() };
    assert_eq!(n.title, "No branches match");
    assert!(view(&p).bar.is_none());
    p.key(&Key::Escape, NONE);
    p.key(&ch("/"), NONE);
    p.key(&Key::Backspace, CMD);
    p.commit("CSV");
    let names: Vec<String> = lines(&p).into_iter().filter_map(|l| if let Line::Branch(b) = l { Some(b.name) } else { None }).collect();
    assert_eq!(names, ["fix/csv-columns", "origin/fix/csv-columns"], "over names, in any case");
    // No remotes: no Remote section, Fetch off with why.
    let mut d = data();
    d.remotes.clear();
    let mut p = panel_with(d, on("feat/history-palette"), 1440.0);
    assert!(!lines(&p).iter().any(|l| matches!(l, Line::Label { text, .. } if text == "Remote")));
    assert!(view(&p).tools[0].button.disabled);
    p.key(&ch("f"), NONE);
    assert!(waiting(&p).is_empty() && line_text(&p).contains("no remote to fetch"));
    // Detached: said above Local, no branch is current.
    let mut d = data();
    d.local[0].current = false;
    let p = panel_with(d, Head::Detached { sha: "c41d0aa0123".into() }, 1440.0);
    let all = lines(&p);
    let Line::Note(spans) = &all[0] else { panic!("{:?}", all[0]) };
    assert_eq!(spans.iter().map(|s| s.text.as_str()).collect::<String>(), "detached at c41d0aa");
    assert!(matches!(all[1], Line::Label { .. }));
    assert!(!row_named(&p, "feat/history-palette").bold);
}

// Real repositories ------------------------------------------------

/// Git for building fixtures, without the user's global and system
/// configuration.
pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// What the panel's own git runs need from the repository's config:
/// who commits, and no signing or hooks of the user's.
pub(crate) fn quiet(dir: &Path) {
    git(dir, &["config", "user.name", "Panel Test"]);
    git(dir, &["config", "user.email", "panel@example.invalid"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(dir, &["config", "push.gpgsign", "false"]);
    git(dir, &["config", "core.hooksPath", dir.join("no-hooks").to_str().unwrap()]);
}

pub(crate) fn commit(dir: &Path, file: &str, text: &str, msg: &str) {
    std::fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "--quiet", "-m", msg]);
}

fn names(p: &Panel) -> Vec<String> {
    lines_all(p).into_iter().filter_map(|l| if let Line::Branch(b) = l { Some(b.name) } else { None }).collect()
}

/// Every line, not only those near the view.
fn lines_all(p: &Panel) -> Vec<Line> {
    let i = Section::Branches.index();
    let frame = p.stacks[i].top();
    let c = crate::gitpanel::ctx(&p.env, &p.filters[i].text, false, &frame.list, (10_000.0, 100_000.0));
    match p.screens[i].view(&Page::List, &c).body {
        Body::Window(w) => w.rows.into_iter().filter_map(|r| if let RowView::Branch(l) = r { Some(l) } else { None }).collect(),
        other => panic!("{other:?}"),
    }
}

fn current(p: &Panel) -> Option<String> {
    p.env.git.status.as_ref().and_then(|s| s.head.branch().map(str::to_string))
}

/// A repository in a folder of its own, with a bare origin and `main`
/// pushed to it, read by an open panel on Branches.
pub(crate) fn real_repo(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let top = std::env::temp_dir().join(format!("nyx-branches-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    std::fs::create_dir_all(&top).unwrap();
    let top = top.canonicalize().unwrap();
    let (origin, work) = (top.join("origin.git"), top.join("work"));
    std::fs::create_dir_all(&work).unwrap();
    git(&top, &["init", "--quiet", "--bare", origin.to_str().unwrap()]);
    git(&origin, &["config", "core.hooksPath", origin.join("no-hooks").to_str().unwrap()]);
    git(&work, &["init", "--quiet"]);
    git(&work, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    quiet(&work);
    commit(&work, "a.txt", "one\n", "First");
    git(&work, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&work, &["push", "--quiet", "-u", "origin", "main"]);
    (top, origin, work)
}

fn real_panel(work: &Path) -> Panel {
    let mut p = Panel::default();
    p.set_window(1440.0, 900.0);
    p.toggle();
    p.follow(Some(work), None);
    p.go(Section::Branches);
    p.run_jobs();
    p
}

pub(crate) fn sha(dir: &Path, rev: &str) -> String {
    git(dir, &["rev-parse", rev]).trim().to_string()
}

pub(crate) fn dialog_words(p: &Panel) -> (String, String) {
    let d = p.view(1.0).dialog.expect("a dialog");
    (d.title.iter().map(|s| s.text.as_str()).collect(), d.text.iter().map(|s| s.text.as_str()).collect())
}

fn row_named_all(p: &Panel, name: &str) -> BranchRow {
    lines_all(p).into_iter().find_map(|l| if let Line::Branch(b) = l { (b.name == name).then_some(b) } else { None }).unwrap_or_else(|| panic!("{name}"))
}
