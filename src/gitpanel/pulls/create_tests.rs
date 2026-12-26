//! A new pull request: the form read from a real repository, pushed first
//! when GitHub lacks the branch, created through the fake `gh`, and the
//! new page opened after. Nothing reaches GitHub.

use std::time::SystemTime;

use nyx_git::github::{MergeMethods, Person, RepoInfo};
use nyx_git::{Commit, Error, Repo};

use super::super::branches::tests::{commit, git, quiet};
use super::super::create::{self, Prep, Pushed};
use super::super::github::WRITE_LANE;
use super::super::list::Page;
use super::super::shared::epoch;
use super::super::worker::{READ, REMOTE};
use super::super::{Key, Mods, Panel, Section};
use super::tests::{cmd, give, key, listed, page, waiting};
use crate::gitpanel::github::tests::Temp;
use crate::ui::git::pr::{Dock, ItemControl, PullKind};

fn info() -> RepoInfo {
    RepoInfo {
        id: "R_nyx".into(),
        viewer: Person { login: "you-dev".into(), ..Person::default() },
        name_with_owner: "nyx-term/nyx".into(),
        url: "https://github.com/nyx-term/nyx".into(),
        default_branch: Some("main".into()),
        merge_methods: MergeMethods::default(),
        delete_branch_on_merge: false,
        required_approvals: None,
        viewer_can_push: true,
        archived: false,
        parent: None,
    }
}

fn commit_of(subject: &str, body: &str) -> Commit {
    Commit {
        sha: format!("{subject:0>40}"),
        short_sha: "abc1234".into(),
        parents: Vec::new(),
        subject: subject.into(),
        body: body.into(),
        author_name: "Zoë".into(),
        author_email: "zoe@example.invalid".into(),
        author_time: 0,
        refs: Vec::new(),
    }
}

fn prep(pushed: Pushed, commits: Vec<Commit>, template: Option<&str>) -> Prep {
    Prep {
        head: "feat/history-palette".into(),
        base: "main".into(),
        commits,
        bases: vec!["main".into(), "release/1.0".into()],
        pushed,
        remote: "origin/feat/history-palette".into(),
        template: template.map(str::to_string),
    }
}

/// The form, open from the list's `n`, its read answered.
fn form(t: &Temp, p0: Prep) -> Panel {
    let mut p = listed(t);
    p.env.github.info = Some(info());
    super::tests::drop_tasks(&mut p);
    key(&mut p, "n");
    assert_eq!(p.stacks[1].top().page, Page::Detail("new:feat/history-palette".into()));
    assert_eq!(waiting(&p), [(READ, "pr-new-prep")]);
    give(&mut p, READ, "pr-new-prep", Ok(("feat/history-palette".to_string(), Ok::<Prep, Error>(p0))));
    p
}

fn field(p: &Panel) -> (String, Option<String>, String, bool) {
    let Some(Dock::Reply(r)) = page(p).dock else { panic!("{:?}", page(p).dock) };
    let b = r.field.button.unwrap();
    (r.field.area.lines.join("\n"), r.field.note, b.button.label, b.button.disabled)
}

/// The lines of plain text of the form, in order.
fn texts(p: &Panel) -> Vec<String> {
    page(p).rows.into_iter().filter_map(|(_, r)| if let PullKind::Text { spans, .. } = r.kind { Some(spans.into_iter().map(|s| s.text).collect()) } else { None }).collect()
}

fn note_button(p: &Panel, label: &str) -> Option<u8> {
    page(p).rows.into_iter().find_map(|(_, r)| match r.kind {
        PullKind::Note { buttons, .. } => buttons.into_iter().find(|b| b.button.label == label).map(|b| b.action),
        _ => None,
    })
}

#[test]
fn the_title_and_description_start_from_the_commits_or_the_template() {
    let one = prep(Pushed::Yes { behind: 0 }, vec![commit_of("Add the history palette", "It ranks by directory.\n")], None);
    assert_eq!(create::prefill(&one), "Add the history palette\n\nIt ranks by directory.");
    let two = prep(Pushed::Yes { behind: 0 }, vec![commit_of("Second", ""), commit_of("First", "")], None);
    assert_eq!(create::prefill(&two), "History palette\n\n- First\n- Second");
    let templated = prep(Pushed::Yes { behind: 0 }, vec![commit_of("One", "body")], Some("## Why\n\n## How"));
    assert_eq!(create::prefill(&templated), "One\n\n## Why\n\n## How");
    assert_eq!(create::split("\n  Title here \n\nBody\nmore\n"), ("Title here".to_string(), "Body\nmore".to_string()));
    assert_eq!(create::split("Only"), ("Only".to_string(), String::new()));
}

/// From the list: the form of the branch checked out; not on GitHub yet,
/// Create is off and says why, Push first pushes (once) and reads again;
/// pushed, ⌘↩ creates it as the field and Draft say, and its page opens.
#[test]
fn a_new_pull_request_is_pushed_first_then_created_and_opened() {
    let t = Temp::new("new-pr");
    let mut p = form(&t, prep(Pushed::No, vec![commit_of("Add the history palette", "")], Some("## Why")));
    let (text, why, label, off) = field(&p);
    assert_eq!(text, "Add the history palette\n\n## Why");
    assert!(off && label == "Create pull request");
    // Beside the button, in a few words; over the field, whole.
    assert_eq!(why.as_deref(), Some("Push first (p)"));
    assert_eq!(texts(&p).last().map(String::as_str), Some("feat/history-palette is not on GitHub yet: push it first."));
    // ⌘↩ while blocked: not created, and why.
    p.key(&Key::Enter, cmd());
    assert!(!waiting(&p).contains(&(WRITE_LANE, "pr-new-create")));
    // Push first.
    let push = note_button(&p, "Push first").expect("Push first");
    p.click_action(push);
    assert_eq!(waiting(&p), [(REMOTE, "pr-new-push")]);
    p.click_action(push);
    assert_eq!(waiting(&p), [(REMOTE, "pr-new-push")], "once");
    give(&mut p, REMOTE, "pr-new-push", Ok(("feat/history-palette".to_string(), Ok::<(), Error>(()))));
    assert!(waiting(&p).contains(&(READ, "pr-new-prep")), "read again after the push");
    super::tests::drop_tasks(&mut p);
    // Typed text stays across the read.
    p.click_action(create::FIELD);
    p.key(&Key::End, Mods::default());
    key(&mut p, "!");
    p.key(&Key::Escape, Mods::default());
    key(&mut p, "r");
    give(&mut p, READ, "pr-new-prep", Ok(("feat/history-palette".to_string(), Ok::<Prep, Error>(prep(Pushed::Yes { behind: 0 }, vec![commit_of("Add the history palette", "")], Some("## Why"))))));
    let (text, why, _, off) = field(&p);
    assert!(text.starts_with("Add the history palette!"), "{text}");
    assert!(!off && why.is_none(), "{why:?}");
    // Draft, by its key and its box.
    key(&mut p, "d");
    let draft = page(&p).rows.into_iter().find_map(|(_, r)| match r.kind {
        PullKind::Controls { left, .. } => left.into_iter().find_map(|c| if let ItemControl::Button { button, .. } = c { button.label.contains("Draft").then_some(button.label) } else { None }),
        _ => None,
    });
    assert_eq!(draft.as_deref(), Some("☑ Draft"));
    assert_eq!(field(&p).2, "Create draft pull request");
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-new-create")]);
    assert_eq!(field(&p).2, "Creating…");
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "pr-new-create")], "once");
    give(&mut p, WRITE_LANE, "pr-new-create", Ok(("feat/history-palette".to_string(), Ok::<u32, Error>(431))));
    // The new one's page, over the list (Esc goes to the list).
    assert_eq!(p.stacks[1].top().page, Page::Detail("431".into()));
    assert_eq!(p.stacks[1].depth(), 2);
    assert!(waiting(&p).contains(&(super::super::github::PULL_LANE, "pr-detail")), "{:?}", waiting(&p));
}

/// The base's menu: `b` or a click, `j`/`k` and ↩ choose, the form reads
/// again for that base; Esc closes the menu before the page. A failed
/// create says why and keeps the text.
#[test]
fn the_base_is_chosen_from_a_menu_and_a_refusal_keeps_the_text() {
    let t = Temp::new("new-pr-base");
    let mut p = form(&t, prep(Pushed::Yes { behind: 0 }, vec![commit_of("One", "")], None));
    p.key(&Key::Escape, Mods::default());
    key(&mut p, "b");
    let entries: Vec<(String, bool)> = super::tests::pop_items(&p).into_iter().map(|e| (e.0, e.1)).collect();
    assert_eq!(entries, [("main".to_string(), true), ("release/1.0".to_string(), false)]);
    p.key(&Key::Escape, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::Detail("new:feat/history-palette".into()), "Esc closed the menu only");
    key(&mut p, "b");
    key(&mut p, "j");
    p.key(&Key::Enter, Mods::default());
    assert_eq!(waiting(&p), [(READ, "pr-new-prep")]);
    p.click_item(create::MENU + 1);
    // GitHub refuses: why, and the text stays.
    let mut q = form(&t, prep(Pushed::Yes { behind: 0 }, vec![commit_of("One", "")], None));
    q.key(&Key::Enter, cmd());
    give(&mut q, WRITE_LANE, "pr-new-create", Ok(("feat/history-palette".to_string(), Err::<u32, Error>(Error::Other("A pull request already exists for nyx-term:feat/history-palette.".into())))));
    let v = q.view(1.0).screen;
    assert_eq!(v.banner.map(|b| (b.strong, b.text)), Some(("Not created.".to_string(), "A pull request already exists for nyx-term:feat/history-palette.".to_string())));
    assert_eq!(field(&q).0, "One");
    assert_eq!(q.stacks[1].top().page, Page::Detail("new:feat/history-palette".into()));
}

/// A short window at 518 points: the field leaves the form little room,
/// so the rows scroll; the base's menu scrolls into view as it opens and
/// a click on an entry chooses it; the commits, Push first and why Create
/// is off are all there, wrapped, not cut; a long description wraps.
#[test]
fn the_form_scrolls_and_wraps_at_a_narrow_width() {
    let t = Temp::new("new-pr-narrow");
    let commits: Vec<Commit> = (0..12).map(|i| commit_of(&format!("Commit number {i}"), "")).collect();
    let mut p = form(&t, prep(Pushed::No, commits, None));
    // The narrow panel (520 points) of a window under 1180 points wide.
    p.set_window(1000.0, 520.0);
    p.key(&Key::Escape, Mods::default());
    let shown = |p: &Panel| page(p).rows.into_iter().map(|(_, r)| r.kind).collect::<Vec<_>>();
    // Push first is a button in view.
    assert!(note_button(&p, "Push first").is_some());
    // The reason is wrapped over lines, every word of it there (the
    // wheel brings them in).
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..30 {
        for l in texts(&p) {
            if !seen.contains(&l) {
                seen.push(l);
            }
        }
        p.scroll(20.0);
    }
    for _ in 0..30 {
        p.scroll(-20.0);
    }
    let why = seen.into_iter().skip(1).collect::<Vec<_>>().join(" ");
    assert_eq!(why.split_whitespace().collect::<Vec<_>>().join(" "), "feat/history-palette is not on GitHub yet: push it first.");
    // The commits are below: the wheel brings them.
    let commit_rows = |p: &Panel| shown(p).into_iter().filter(|k| matches!(k, PullKind::Commit { .. })).count();
    for _ in 0..40 {
        p.scroll(60.0);
    }
    assert!(commit_rows(&p) > 0, "{:?}", shown(&p));
    assert!(shown(&p).iter().any(|k| matches!(k, PullKind::Commit { subject, .. } if subject == "Commit number 11")), "the last commit is reached");
    // Back up; `b` opens the menu and it is in view.
    for _ in 0..40 {
        p.scroll(-60.0);
    }
    for _ in 0..40 {
        p.scroll(60.0);
    }
    key(&mut p, "b");
    let entries: Vec<String> = super::tests::pop_items(&p).into_iter().map(|e| e.0).collect();
    assert_eq!(entries, ["main", "release/1.0"], "the menu shows");
    assert!(shown(&p).iter().any(|k| matches!(k, PullKind::Controls { left, .. } if left.iter().any(|c| matches!(c, crate::ui::git::pr::ItemControl::Button { hit, .. } if *hit == create::BASE as u32)))), "its button is in view");
    // A click on an entry chooses it (the form reads again for it).
    super::tests::drop_tasks(&mut p);
    p.click_item(create::MENU + 1);
    assert_eq!(waiting(&p), [(READ, "pr-new-prep")]);
    // A long description line wraps in the field rather than being cut.
    let mut q = form(&t, prep(Pushed::Yes { behind: 0 }, vec![commit_of("One", "")], None));
    q.set_window(1000.0, 900.0);
    q.click_action(create::FIELD);
    q.key(&Key::Down, cmd());
    q.paste(&"word ".repeat(40));
    let (text, ..) = field(&q);
    assert!(!text.contains('…'), "{text}");
    assert!(text.lines().count() >= 3, "{text}");
    assert!(text.lines().all(|l| l.chars().count() <= 80), "{text}");
}

/// The Overview's branch card and the Branches screen offer it for a
/// branch without a pull request; `v` opens the form there too.
#[test]
fn the_overview_and_branches_open_the_form() {
    let t = Temp::new("new-pr-entry");
    let mut p = listed(&t);
    p.env.github.branch_prs.clear();
    // The list's New pull request, with its key.
    let tools: Vec<(String, Option<String>, bool)> = p.view(1.0).screen.tools.into_iter().map(|t| (t.button.label, t.button.keys, t.button.disabled)).collect();
    assert_eq!(tools, [("New pull request".to_string(), Some("n".to_string()), false)]);
    p.go(Section::Overview);
    super::tests::drop_tasks(&mut p);
    key(&mut p, "v");
    assert_eq!(p.section, Section::PullRequests);
    assert_eq!(p.stacks[1].top().page, Page::Detail("new:feat/history-palette".into()));
    assert!(waiting(&p).contains(&(READ, "pr-new-prep")));
}

/// What the form reads from a real repository: the commits the base
/// lacks, whether GitHub (here a bare origin) has the branch, the template
/// whatever its case.
#[test]
fn the_form_is_read_from_the_repository() {
    let t = Temp::new("new-pr-repo");
    let (origin, work) = (t.0.join("origin.git"), t.0.join("work"));
    git(&t.0, &["init", "--quiet", "--bare", "-b", "main", origin.to_str().unwrap()]);
    git(&t.0, &["init", "--quiet", "-b", "main", work.to_str().unwrap()]);
    quiet(&work);
    commit(&work, "a.txt", "a", "Start");
    git(&work, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&work, &["push", "--quiet", "-u", "origin", "main"]);
    git(&work, &["checkout", "--quiet", "-b", "feat/x"]);
    std::fs::create_dir_all(work.join(".github")).unwrap();
    commit(&work, ".github/PULL_REQUEST_TEMPLATE.md", "## Why\n", "Add the template");
    commit(&work, "b.txt", "b", "Add b");
    let now = epoch(SystemTime::now());
    let r = Repo::open(&work).unwrap();
    let read = create::prep(&r, "feat/x", None, now).unwrap();
    assert_eq!(read.base, "main");
    assert_eq!(read.commits.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["Add b", "Add the template"]);
    assert_eq!(read.pushed, Pushed::No);
    assert_eq!(read.template.as_deref(), Some("## Why"));
    git(&work, &["push", "--quiet", "-u", "origin", "feat/x"]);
    assert_eq!(create::prep(&r, "feat/x", None, now).unwrap().pushed, Pushed::Yes { behind: 0 });
    commit(&work, "c.txt", "c", "Add c");
    assert_eq!(create::prep(&r, "feat/x", None, now).unwrap().pushed, Pushed::Ahead(1));
    assert!(create::prep(&r, "nope", None, now).is_err());
}
