use super::*;
use crate::gitpanel::shared::Loaded;
use crate::gitpanel::screen::Repo;
use crate::gitpanel::worker::{self, Stamp, To};
use crate::gitpanel::{Outcome, Panel, Section};
use crate::gitpanel::branches::tests::target;
use nyx_git::{FileStatus, LineCounts, Upstream};
use std::ffi::OsStr;
use std::path::Path;

const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };
const CMD: Mods = Mods { cmd: true, shift: false, alt: false, ctrl: false };

fn ch(c: &str) -> Key {
    Key::Char(c.into())
}

fn change(path: &str, status: FileStatus) -> FileChange {
    let lines = (status != FileStatus::Untracked).then_some(LineCounts { added: 3, removed: 1 });
    FileChange { path: path.into(), orig_path: None, status, lines, binary: false, conflicted: false, submodule: false }
}

fn branch(name: &str) -> Head {
    Head::Branch { name: name.into(), sha: Some("0123456789abcdef".into()) }
}

/// The mockup's working tree: 2 staged, 2 unstaged, 1 untracked, 2
/// ahead and 1 behind.
fn status() -> Status {
    Status {
        head: branch("feat/history-palette"),
        upstream: Some(Upstream { name: "origin/feat/history-palette".into(), ahead: 2, behind: 1, gone: false }),
        base: Some("main".into()),
        last_fetch: None,
        operation: None,
        staged: vec![change("src/palette/history.rs", FileStatus::Modified), change("src/palette/fuzzy.rs", FileStatus::Added)],
        unstaged: vec![change("src/palette/mod.rs", FileStatus::Modified), change("README.md", FileStatus::Modified)],
        untracked: vec![change("notes/palette.md", FileStatus::Untracked)],
    }
}

fn clean() -> Status {
    Status { staged: Vec::new(), unstaged: Vec::new(), untracked: Vec::new(), ..status() }
}

/// An open, focused panel on the Overview of a repository at `root`
/// (not read from disk) with `st` as its status.
fn panel(st: Status, has_remote: bool) -> Panel {
    let mut p = Panel::default();
    p.set_window(1440.0, 900.0);
    let root = PathBuf::from("/nonexistent/nyx-overview-test");
    p.env.repo = Repo { dir: Some(root.clone()), root: Some(root.clone()), branch: None };
    p.hub.set_place(Some(root));
    p.open = true;
    p.focused = true;
    p.env.git.loaded(Ok(Loaded { status: st, has_remote }));
    p
}

fn view(p: &Panel) -> ScreenView {
    p.view(1.0).screen
}

fn window(p: &Panel) -> RowWindow {
    match view(p).body {
        Body::Window(w) => w,
        other => panic!("{other:?}"),
    }
}

fn selected(p: &Panel) -> Option<usize> {
    p.stacks[0].top().list.selected
}

/// The selected row's file: group and path.
fn selected_file(p: &Panel) -> Option<(Group, String)> {
    let st = p.env.git.status.clone()?;
    match items(&st, false).get(selected(p)?)? {
        Item::File(g, i) => Some((*g, files(&st, *g)[*i].display_path())),
        _ => None,
    }
}

fn waiting(p: &Panel) -> Vec<(&'static str, &'static str)> {
    p.manual.waiting()
}

fn done(p: &mut Panel, lane: &'static str, tag: &'static str, result: Result<worker::Payload, Error>) {
    let stamp = Stamp { generation: 0, seq: 0 };
    p.deliver(Done { to: To::Screen(Section::Overview), lane, tag, coalesce: false, changes: false, stamp, result });
}

/// The diff page's read came back (an empty diff).
fn give_diff(p: &mut Panel) {
    done(p, "diff", "file_diff", Ok(Box::new(Arc::new(Diff::default()))));
}

#[test]
fn rows_from_a_status() {
    let st = status();
    let all = items(&st, false);
    assert_eq!(all[..3], [Item::Branch, Item::Head, Item::Label(Group::Staged)]);
    assert_eq!(all.iter().filter(|i| matches!(i, Item::File(..))).count(), 5);
    assert_eq!(all.last(), Some(&Item::End));
    assert_eq!(items(&st, true)[2], Item::Field);
    assert_eq!(summary(&st), "2 staged · 2 unstaged · 1 untracked");
    let c = clean();
    assert_eq!(items(&c, false), [Item::Branch, Item::Head, Item::Clean, Item::End]);
    assert_eq!(summary(&c), "nothing to commit");
    let card = branch_card(&st, true, None);
    assert_eq!((card.name.as_str(), card.ahead, card.behind), ("feat/history-palette", Some(2), Some(1)));
    assert_eq!(card.upstream, [Span::mono("origin/feat/history-palette")]);
    assert_eq!(card.base.as_deref(), Some("main"));
    assert!(card.github.is_empty(), "GitHub's part waits for its data");
    assert!(card.buttons.iter().all(|b| !b.button.disabled));
    assert_eq!(card.buttons.iter().map(|b| (b.button.label.as_str(), b.action)).collect::<Vec<_>>(), [("Pull", ACT_PULL), ("Push", ACT_PUSH)]);
}

#[test]
fn file_rows_keep_the_name_and_the_real_bytes() {
    let f = change("a/very/long/directory/path/that/goes/on/file.rs", FileStatus::Modified);
    let row = file_row(Group::Unstaged, &f);
    assert_eq!(row.text.last().unwrap().text, "file.rs");
    assert_eq!(row.text[0].tone, Tone::Dim);
    assert!(row.keep_last, "a long folder is cut, not the name");
    assert_eq!(row.hints.iter().map(|h| h.word.as_str()).collect::<Vec<_>>(), ["stage", "diff"]);
    assert_eq!(file_row(Group::Staged, &f).hints[0].word, "unstage");
    assert_eq!(row.right, [Inline::Counts(3, 1)]);
    let mut c = change("x.c", FileStatus::Unmerged);
    c.conflicted = true;
    assert!(matches!(&file_row(Group::Unstaged, &c).right[0], Inline::Chip(ch) if ch.text == "conflict"));
    // A name that is not UTF-8 shows lossy and is found by its bytes.
    let raw = PathBuf::from(OsStr::from_bytes(b"dir/caf\xe9.txt"));
    let id = file_id(Group::Untracked, &raw);
    assert_eq!(parse_id(&id), Some((Group::Untracked, raw.clone())));
    assert_ne!(id, file_id(Group::Untracked, Path::new("dir/caf\u{fffd}.txt")));
    let odd = FileChange { path: raw, ..change("", FileStatus::Untracked) };
    assert_eq!(file_row(Group::Untracked, &odd).text.last().unwrap().text, "caf\u{fffd}.txt");
    assert_eq!(parse_id("S:4"), None);
    assert_eq!(parse_id("Q:41"), None);
}

/// Why Push, Pull and Commit cannot run, said on the card.
#[test]
fn disabled_reasons() {
    let st = status();
    let ok = sync_state(&st, true, None);
    assert!(ok.push.is_ok() && ok.pull.is_ok() && ok.fetch.is_ok());
    let none = sync_state(&st, false, None);
    assert!(none.push.unwrap_err().contains("no remote"));
    let detached = Status { head: Head::Detached { sha: "abcdef0123".into() }, upstream: None, ..status() };
    assert!(sync_state(&detached, true, None).push.unwrap_err().contains("not on a branch"));
    let card = branch_card(&detached, true, None);
    assert_eq!((card.name.as_str(), card.chip.unwrap().text.as_str()), ("abcdef0", "detached"));
    let unborn = Status { head: Head::Branch { name: "main".into(), sha: None }, upstream: None, ..status() };
    assert!(sync_state(&unborn, true, None).push.unwrap_err().contains("No commits"));
    assert_eq!(branch_card(&unborn, true, None).upstream, [Span::plain("No commits yet")]);
    let no_upstream = Status { upstream: None, ..status() };
    let s = sync_state(&no_upstream, true, None);
    assert!(s.push.is_ok(), "Push sets the upstream");
    assert!(s.pull.unwrap_err().contains("no upstream"));
    assert_eq!(branch_card(&no_upstream, true, None).upstream, [Span::plain("No upstream: Push sets one")]);
    assert_eq!(branch_card(&no_upstream, false, None).upstream, [Span::plain("No remote")]);
    let merging = Status { operation: Some(Operation::Merge), ..status() };
    assert!(sync_state(&merging, true, None).pull.unwrap_err().contains("merge is in progress"));
    assert!(commit_state(&merging, false).unwrap_err().contains("merge is in progress"));
    assert!(branch_card(&merging, true, None).notes[0].2.contains("merge is in progress"));
    assert!(commit_state(&st, false).is_ok());
    assert!(commit_state(&Status { staged: Vec::new(), ..status() }, false).unwrap_err().contains("Nothing is staged"));
    let busy = sync_state(&st, true, Some("push"));
    assert!(busy.pull.is_err() && busy.fetch.is_err());
    let card = branch_card(&st, true, Some("push"));
    assert!(card.buttons.iter().all(|b| b.button.disabled));
    assert_eq!(card.buttons[1].button.label, "Pushing…");
    assert!(commit_state(&st, true).unwrap_err().contains("Committing"), "one asked and not answered");
    // What runs on the remote lane, in words, never its tag.
    let card = branch_card(&clean(), true, Some("delete_remote"));
    assert_eq!(card.notes.last().map(|n| n.2.as_str()), Some("Wait for the remote branch to be deleted"));
    let card = branch_card(&st, true, Some("force_push"));
    assert_eq!((card.buttons[1].button.label.as_str(), card.notes.last().map(|n| n.2.as_str())), ("Pushing…", Some("Pushing…")));
}

#[test]
fn banners_say_what_failed() {
    assert_eq!(problem(Op::Push, &Error::Offline("x".into())).strong, "Offline.");
    assert_eq!(problem(Op::Push, &Error::Offline("x".into())).retry, Some(Op::Push));
    assert_eq!(problem(Op::Pull, &Error::Diverged("x".into())).strong, "Diverged.");
    assert_eq!(problem(Op::Pull, &Error::Diverged("x".into())).retry, None, "retrying asks the same");
    assert_eq!(problem(Op::Fetch, &Error::Auth("denied".into())).strong, "Not allowed.");
    assert_eq!(problem(Op::Fetch, &Error::TimedOut).strong, "Timed out.");
    assert_eq!(problem(Op::Pull, &Error::Conflict("in a.rs".into())).text, "in a.rs");
    assert_eq!(problem(Op::Commit, &Error::Other("hook failed".into())).strong, "Commit failed.");
    assert_eq!(problem(Op::Commit, &Error::Other("hook failed".into())).retry, None);
}

#[test]
fn the_view_of_the_overview() {
    let p = panel(status(), true);
    let v = p.view(1.0);
    let sync = v.sync.unwrap();
    assert_eq!((sync.ahead, sync.behind, sync.fetched), (Some(2), Some(1), None));
    assert_eq!(v.branch.as_deref(), Some("feat/history-palette"));
    let w = window(&p);
    assert_eq!(w.heights.len(), items(&status(), false).len());
    assert_eq!(w.stops.iter().filter(|s| **s).count(), 5, "only files take the selection");
    assert!(matches!(&w.rows[0], RowView::Block(BlockView { kind: Block::Branch(_), .. })));
    // A clean tree says so, with Push for the commits waiting.
    let p = panel(clean(), true);
    let w = window(&p);
    let notice = w.rows.iter().find_map(|r| match r {
        RowView::Block(BlockView { kind: Block::Notice(n), .. }) => Some(n.clone()),
        _ => None,
    });
    let n = notice.expect("the clean notice");
    assert_eq!(n.title, "Working tree clean");
    assert!(n.text.iter().any(|s| s.text.contains("2 commits are waiting")));
    assert_eq!(n.actions[0].label, "Push");
    // The first load waits; a failed one says why, with Retry.
    let mut p = panel(status(), true);
    p.env.git = Default::default();
    assert!(matches!(view(&p).body, Body::Loading { .. }));
    p.env.git.loaded(Err(Error::GitMissing));
    assert!(matches!(view(&p).body, Body::Notice(n) if n.title == "Git is not installed"));
    // A later failure keeps what was read, under a banner.
    let mut p = panel(status(), true);
    p.env.git.loaded(Err(Error::Other("index.lock exists".into())));
    let v = view(&p);
    assert!(matches!(v.body, Body::Window(_)));
    assert!(v.banner.unwrap().text.contains("index.lock"));
}

/// Thousands of files: every row's height is known, but only those
/// near the view are made.
#[test]
fn thousands_of_files_make_few_rows() {
    let mut st = status();
    st.untracked = (0..5_000).map(|i| change(&format!("gen/file{i}.txt"), FileStatus::Untracked)).collect();
    let mut p = panel(st, true);
    let w = window(&p);
    assert_eq!(w.heights.len(), 5_000 + 4 + 3 + 3);
    assert!(w.rows.len() < 120, "{} rows made", w.rows.len());
    p.key(&Key::End, NONE);
    let w = window(&p);
    assert!(w.first > 4_000 && w.first + w.rows.len() == w.heights.len());
    assert_eq!(selected_file(&p).map(|f| f.1), Some("gen/file4999.txt".into()));
}

/// `f` fetches from every section, and so does a click on the
/// header's sync line; the header says "fetching…" meanwhile.
#[test]
fn f_fetches_from_every_section() {
    use crate::ui::Hit;
    for s in [Section::PullRequests, Section::Commits, Section::Overview] {
        let mut p = panel(status(), true);
        p.go(s);
        p.key(&ch("f"), NONE);
        assert!(waiting(&p).contains(&("remote", "fetch")), "{s:?}: {:?}", waiting(&p));
        assert_eq!(p.section, s, "it stays where it is");
        assert!(p.view(1.0).sync.is_some_and(|v| v.fetching), "{s:?}");
    }
    // The Overview's file page: its `f` is the panel's too.
    let mut p = panel(status(), true);
    p.key(&ch("j"), NONE);
    p.key(&Key::Enter, NONE);
    assert!(matches!(p.stacks[0].top().page, Page::Detail(_)));
    p.manual.tasks.lock().unwrap().clear();
    p.key(&ch("f"), NONE);
    assert!(p.hub.pending("remote", "fetch") || waiting(&p).contains(&("remote", "fetch")));
    // A click on the sync line, from the Commits.
    let mut p = panel(status(), true);
    p.go(Section::Commits);
    assert_eq!(p.press(Hit::GitFetch, std::time::Instant::now()), Outcome::Handled);
    assert!(waiting(&p).contains(&("remote", "fetch")));
    // With no remote it does nothing, from anywhere.
    let mut p = panel(status(), false);
    p.go(Section::Commits);
    p.key(&ch("f"), NONE);
    p.press(Hit::GitFetch, std::time::Instant::now());
    assert!(!waiting(&p).contains(&("remote", "fetch")));
}

/// A file's row shows Stage or Unstage under the pointer, its diff page
/// the same on its header: a click does what `s` or `u` does, on that
/// file. A rename shows where it came from.
#[test]
fn stage_and_unstage_by_mouse() {
    use crate::ui::Hit;
    let t = std::time::Instant::now();
    let st = status();
    let row_of = |path: &str| {
        items(&st, false).iter().position(|i| matches!(i, Item::File(g, k) if files(&st, *g)[*k].display_path() == path)).unwrap()
    };
    let mut p = panel(status(), true);
    let rows = window(&p).rows;
    let one = |r: &RowView| match r {
        RowView::InCard { row, .. } => match &**row {
            RowView::One(o) => o.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    let (staged, unstaged) = (row_of("src/palette/history.rs"), row_of("src/palette/mod.rs"));
    let w = window(&p);
    let at = |r: usize| one(&rows[r - w.first]);
    let buttons = |all: Vec<RowButton>| all.into_iter().map(|b| (b.button.label, b.action)).collect::<Vec<_>>();
    assert_eq!(buttons(at(staged).buttons), [("Unstage".to_string(), ACT_UNSTAGE)]);
    assert_eq!(buttons(at(unstaged).buttons), [("Discard…".to_string(), ACT_DISCARD), ("Stage".to_string(), ACT_STAGE)]);
    // A click on a row's Stage: that row is selected and staged.
    assert_eq!(p.press(Hit::GitRowAction(unstaged, ACT_STAGE), t), Outcome::Handled);
    assert_eq!(selected(&p), Some(unstaged));
    assert_eq!(waiting(&p), [("index", "stage")]);
    p.manual.tasks.lock().unwrap().clear();
    // Unstage on a staged row.
    p.press(Hit::GitRowAction(staged, ACT_UNSTAGE), t);
    assert_eq!(selected(&p), Some(staged));
    assert!(p.hub.pending("index", "unstage") || waiting(&p).contains(&("index", "unstage")));
    // On the diff page, its header's button.
    let mut p = panel(status(), true);
    p.click_row(unstaged, t);
    p.click_row(unstaged, t);
    assert!(matches!(p.stacks[0].top().page, Page::Detail(_)));
    p.manual.tasks.lock().unwrap().clear();
    p.env.git.running.clear();
    give_diff(&mut p);
    match view(&p).body {
        Body::Diff(d) => assert_eq!(buttons(d.buttons), [("Discard…".to_string(), ACT_DISCARD), ("Stage".to_string(), ACT_STAGE)]),
        other => panic!("{other:?}"),
    }
    assert_eq!(p.press(Hit::GitAction(ACT_STAGE), t), Outcome::Handled);
    assert!(p.hub.pending("index", "stage") || waiting(&p).contains(&("index", "stage")), "{:?}", waiting(&p));
    // A rename: "old → new", the name kept whole.
    let mut f = change("src/new_name.rs", FileStatus::Renamed);
    f.orig_path = Some(PathBuf::from("src/old_name.rs"));
    let row = file_row(Group::Staged, &f);
    let text: Vec<&str> = row.text.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(text, ["src/old_name.rs → ", "src/", "new_name.rs"]);
    assert!(row.keep_last);
}

#[test]
fn keys_move_over_files_and_stage() {
    let mut p = panel(status(), true);
    p.key(&ch("j"), NONE);
    assert_eq!(selected_file(&p), Some((Group::Staged, "src/palette/history.rs".into())), "over the card and the label");
    p.key(&ch("j"), NONE);
    p.key(&ch("j"), NONE);
    assert_eq!(selected_file(&p), Some((Group::Unstaged, "src/palette/mod.rs".into())), "over the next label");
    p.key(&ch("k"), NONE);
    p.key(&ch("k"), NONE);
    p.key(&ch("k"), NONE);
    assert_eq!(selected_file(&p).unwrap().1, "src/palette/history.rs", "nothing above the first file");
    p.key(&ch("j"), NONE);
    p.key(&ch("j"), NONE);
    // `u` on an unstaged file that has nothing staged does nothing.
    p.key(&ch("u"), NONE);
    assert!(waiting(&p).is_empty());
    p.key(&ch("s"), NONE);
    assert_eq!(waiting(&p), [("index", "stage")]);
    p.manual.tasks.lock().unwrap().clear();
    p.key(&ch("S"), NONE);
    p.key(&ch("p"), NONE);
    p.key(&ch("P"), NONE);
    p.key(&ch("f"), NONE);
    // Stage all waits behind stage; while the push runs, pull and fetch
    // are off.
    assert_eq!(waiting(&p), [("remote", "push")]);
    assert!(p.hub.pending("index", "stage_all"));
    assert!(!p.hub.pending("remote", "pull") && !p.hub.pending("remote", "fetch"));
    assert_eq!(view(&p).body, view(&p).body);
    // With no remote, the network keys do nothing.
    let mut p = panel(status(), false);
    for k in ["p", "P", "f"] {
        p.key(&ch(k), NONE);
    }
    assert!(waiting(&p).is_empty());
    // A double-click on a file opens its diff; a click on a label
    // selects nothing.
    let mut p = panel(status(), true);
    let t = std::time::Instant::now();
    p.click_row(2, t);
    assert_eq!(selected(&p), None);
    p.click_row(3, t);
    p.click_row(3, t);
    assert!(matches!(p.stacks[0].top().page, Page::Detail(_)));
    assert_eq!(waiting(&p), [("diff", "file_diff")]);
}

/// The selection stays on its file (path and group) when the status
/// changes, and on the next row when the file goes.
#[test]
fn the_selection_follows_its_file() {
    let mut p = panel(status(), true);
    for _ in 0..4 {
        p.key(&ch("j"), NONE);
    }
    assert_eq!(selected_file(&p).unwrap().1, "README.md");
    let reload = |p: &mut Panel, st: Status| {
        let kept = p.remember();
        p.env.git.loaded(Ok(Loaded { status: st, has_remote: true }));
        p.restore(kept);
    };
    // A file staged above it: the rows move, the selection with them.
    let mut st = status();
    let moved = st.unstaged.remove(0);
    st.staged.push(moved);
    reload(&mut p, st.clone());
    assert_eq!(selected_file(&p), Some((Group::Unstaged, "README.md".into())));
    // The file staged: it is not in its group any more, the selection
    // goes to the row now there.
    st.unstaged.clear();
    st.staged.push(change("README.md", FileStatus::Modified));
    reload(&mut p, st);
    assert_eq!(selected_file(&p), Some((Group::Untracked, "notes/palette.md".into())));
}

#[test]
fn the_commit_message_field() {
    let mut p = panel(Status { staged: Vec::new(), ..status() }, true);
    p.key(&ch("c"), NONE);
    assert!(p.editing());
    p.commit("fix: keep");
    p.key(&Key::Enter, NONE);
    p.commit("the draft");
    assert_eq!(p.key(&ch("x"), NONE), Outcome::Handled, "letters are the field's");
    let field = |p: &Panel| {
        window(p).rows.iter().find_map(|r| match r {
            RowView::Block(BlockView { kind: Block::Field(f), .. }) => Some(f.clone()),
            _ => None,
        })
    };
    let f = field(&p).unwrap();
    assert_eq!(f.area.lines, ["fix: keep", "the draftx"]);
    assert!(f.button.as_ref().unwrap().button.disabled);
    assert!(f.note.unwrap().contains("Nothing is staged"));
    assert_eq!(p.key(&Key::Enter, CMD), Outcome::Handled);
    assert!(waiting(&p).is_empty(), "nothing staged: no commit");
    assert_eq!(p.key(&ch("v"), CMD), Outcome::Paste);
    p.paste("\nmore");
    assert_eq!(p.key(&ch("t"), CMD), Outcome::Unhandled, "the app's ⌘ keys still work");
    // Esc leaves the field and keeps the draft.
    p.key(&Key::Escape, NONE);
    assert!(!p.editing());
    assert_eq!(field(&p).unwrap().area.lines, ["fix: keep", "the draftx", "more"]);
    // An input method composes in it.
    p.key(&ch("c"), NONE);
    assert!(p.preedit("か".into()));
    assert!(field(&p).unwrap().area.preedit.is_some());
    assert!(p.end_composition());
    // With files staged, ⌘↩ commits the draft.
    let mut p = panel(status(), true);
    p.key(&ch("c"), NONE);
    p.key(&Key::Enter, CMD);
    assert!(waiting(&p).is_empty(), "a blank message is not committed");
    p.commit("Add the palette");
    p.key(&Key::Enter, CMD);
    assert_eq!(waiting(&p), [("index", "commit")]);
    // The draft is per repository.
    let ov = |p: &Panel| p.screens[0].editing(&Page::List);
    assert!(ov(&p));
    p.click();
    assert!(!ov(&p), "a click elsewhere leaves the field");
}

#[test]
fn a_refused_push_offers_a_force_push() {
    let mut p = panel(status(), true);
    p.key(&ch("p"), NONE);
    p.manual.tasks.lock().unwrap().clear();
    done(&mut p, REMOTE, "push", Err(Error::Rejected("non-fast-forward".into())));
    assert!(waiting(&p).contains(&("read", "remote_only")));
    assert!(view(&p).banner.is_none(), "a refused push asks, it is no failure");
    p.manual.tasks.lock().unwrap().clear();
    let lost = vec![nyx_git::Commit {
        sha: "c41d0aa0".into(),
        short_sha: "c41d0aa".into(),
        parents: Vec::new(),
        subject: "Fix".into(),
        body: String::new(),
        author_name: "Zoë Ångström".into(),
        author_email: String::new(),
        author_time: 0,
        refs: Vec::new(),
    }];
    let older: ForceAnswer = ("main".into(), Ok((target("main", true), Vec::new())));
    done(&mut p, READ, "remote_only", Ok(Box::new(older)));
    assert!(p.view(1.0).dialog.is_none(), "an answer for another branch asks nothing");
    let answer: ForceAnswer = ("feat/history-palette".into(), Ok((target("feat/history-palette", true), lost)));
    done(&mut p, READ, "remote_only", Ok(Box::new(answer)));
    let d = p.view(1.0).dialog.expect("the force push dialog");
    assert!(d.text.iter().any(|s| s.text.contains("c41d0aa")));
    assert!(d.text[0].text.starts_with("origin/feat/history-palette has 1 commit"), "{:?}", d.text);
    // Return alone never forces.
    p.key(&Key::Enter, NONE);
    assert!(waiting(&p).is_empty());
    let mut p2 = panel(status(), true);
    p2.key(&ch("p"), NONE);
    done(&mut p2, REMOTE, "push", Err(Error::Diverged("x".into())));
    let answer: ForceAnswer = ("feat/history-palette".into(), Ok((target("feat/history-palette", true), Vec::new())));
    done(&mut p2, READ, "remote_only", Ok(Box::new(answer)));
    p2.manual.tasks.lock().unwrap().clear();
    assert_eq!(p2.key(&ch("p"), Mods { alt: true, ..CMD }), Outcome::Handled);
    assert!(p2.hub.pending("remote", "force_push"), "after the push the test answered by hand");
    // Refused for another reason (a hook, a protected branch): git's
    // words in a banner, no force push offered.
    let mut p = panel(status(), true);
    p.key(&ch("p"), NONE);
    p.manual.tasks.lock().unwrap().clear();
    done(&mut p, REMOTE, "push", Err(Error::Refused("lint failed · failed to push some refs to '../remote.git'".into())));
    assert!(!waiting(&p).contains(&("read", "remote_only")) && p.view(1.0).dialog.is_none());
    let b = view(&p).banner.expect("why");
    assert_eq!((b.strong.as_str(), b.text.as_str()), ("Push failed.", "lint failed · failed to push some refs to '../remote.git'"));
    // Other failures are a banner.
    let mut p = panel(status(), true);
    done(&mut p, REMOTE, "fetch", Err(Error::Offline("no route".into())));
    let b = view(&p).banner.unwrap();
    assert_eq!(b.strong, "Offline.");
    p.key(&ch("r"), NONE);
    assert!(waiting(&p).contains(&("remote", "fetch")), "r retries what failed");
}

fn real_overview(work: &Path) -> Panel {
    let mut p = Panel::default();
    p.set_window(1440.0, 900.0);
    p.toggle();
    p.follow(Some(work), None);
    p.go(Section::Overview);
    p.run_jobs();
    p
}

/// A push refused for missing commits asks about branch A; HEAD moves
/// to B in a terminal before the dialog is confirmed: A is force
/// pushed, as the dialog said, and B is left alone.
#[test]
fn the_force_push_is_for_the_branch_the_dialog_names() {
    use crate::gitpanel::branches::tests::{commit, dialog_words, git as g, quiet, real_repo, sha};
    let (top, origin, work) = real_repo("ov-force");
    let other = top.join("other");
    g(&top, &["clone", "--quiet", origin.to_str().unwrap(), other.to_str().unwrap()]);
    quiet(&other);
    for b in ["a", "b"] {
        g(&work, &["switch", "--quiet", "-c", b, "main"]);
        g(&work, &["push", "--quiet", "-u", "origin", b]);
        g(&other, &["fetch", "--quiet"]);
        g(&other, &["switch", "--quiet", "-c", b, &format!("origin/{b}")]);
        commit(&other, &format!("{b}.txt"), "theirs\n", &format!("Their {b}"));
        g(&other, &["push", "--quiet", "origin", b]);
        commit(&work, &format!("{b}.txt"), "mine\n", &format!("My {b}"));
    }
    g(&work, &["fetch", "--quiet", "origin"]);
    g(&work, &["switch", "--quiet", "a"]);
    let their_b = sha(&origin, "b");
    let mut p = real_overview(&work);
    p.key(&ch("p"), NONE);
    p.run_jobs();
    let (title, text) = dialog_words(&p);
    assert_eq!(title, "Force push a?");
    assert!(text.starts_with("origin/a has 1 commit you don’t have"), "{text}");
    g(&work, &["switch", "--quiet", "b"]);
    p.refresh();
    p.run_jobs();
    assert_eq!(p.env.git.status.as_ref().unwrap().head.branch(), Some("b"));
    assert_eq!(dialog_words(&p).0, "Force push a?", "the dialog stays on a");
    p.key(&ch("p"), Mods { alt: true, ..CMD });
    p.run_jobs();
    assert_eq!(sha(&origin, "a"), sha(&work, "a"), "a was force pushed");
    assert_eq!(sha(&origin, "b"), their_b, "b keeps its commit");
    let _ = std::fs::remove_dir_all(&top);
}

/// A pre-push hook that fails: its words in a banner, no force push
/// offered (it once asked to force past the hook).
#[test]
fn a_push_refused_by_a_hook_is_a_banner() {
    use crate::gitpanel::branches::tests::{commit, git as g, real_repo};
    let (top, _origin, work) = real_repo("ov-hook");
    let hooks = top.join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    std::fs::write(hooks.join("pre-push"), "#!/bin/sh\necho lint failed >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(hooks.join("pre-push"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    g(&work, &["config", "core.hooksPath", hooks.to_str().unwrap()]);
    commit(&work, "b.txt", "b\n", "Second");
    let mut p = real_overview(&work);
    p.key(&ch("p"), NONE);
    p.run_jobs();
    assert!(p.view(1.0).dialog.is_none(), "no force push past a hook");
    let b = view(&p).banner.expect("why");
    assert_eq!(b.strong, "Push failed.");
    assert!(b.text.contains("lint failed"), "{}", b.text);
    let _ = std::fs::remove_dir_all(&top);
}

/// ⌘↩ twice while the first commit waits behind a status read: one
/// commit, and no "Commit failed." over it.
#[test]
fn a_commit_is_made_once() {
    use crate::gitpanel::branches::tests::{git as g, real_repo};
    let (top, _origin, work) = real_repo("ov-commit");
    std::fs::write(work.join("b.txt"), "b\n").unwrap();
    g(&work, &["add", "b.txt"]);
    let mut p = real_overview(&work);
    p.key(&ch("c"), NONE);
    p.commit("Add b");
    p.refresh();
    p.key(&Key::Enter, CMD);
    p.key(&Key::Enter, CMD);
    let field = window(&p).rows.iter().find_map(|r| match r {
        RowView::Block(BlockView { kind: Block::Field(f), .. }) => f.button.clone(),
        _ => None,
    });
    assert_eq!(field.map(|b| (b.button.label, b.button.disabled)), Some(("Committing…".into(), true)));
    p.run_jobs();
    assert!(view(&p).banner.is_none(), "{:?}", view(&p).banner);
    assert_eq!(g(&work, &["rev-list", "--count", "HEAD"]).trim(), "2");
    let _ = std::fs::remove_dir_all(&top);
}

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git").arg("-C").arg(dir).args(args).stdin(std::process::Stdio::null()).output().unwrap();
    assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
}

/// Lines added to a file already changed leave the number of changed
/// files as it was, so nothing reads the status again; the file's diff,
/// read fresh, has other counts than its row: the status is read again
/// for the row, once.
#[test]
fn a_rows_counts_follow_its_diff() {
    let dir = std::env::temp_dir().join(format!("nyx-overview-counts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["config", "user.name", "Panel Test"]);
    git(&dir, &["config", "user.email", "panel@example.invalid"]);
    git(&dir, &["config", "commit.gpgsign", "false"]);
    git(&dir, &["config", "core.hooksPath", dir.join(".git/no-hooks").to_str().unwrap()]);
    std::fs::write(dir.join("store.rs"), "one\ntwo\n").unwrap();
    git(&dir, &["add", "store.rs"]);
    git(&dir, &["commit", "-q", "-m", "Add store"]);
    std::fs::write(dir.join("store.rs"), "one\nTWO\n").unwrap();
    let mut p = real_overview(&dir);
    let counts = |p: &Panel| p.env.git.status.as_ref().unwrap().unstaged[0].lines;
    assert_eq!(counts(&p), Some(LineCounts { added: 1, removed: 1 }));
    let more: String = (0..200).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.join("store.rs"), format!("one\nTWO\n{more}")).unwrap();
    p.key(&ch("j"), NONE);
    assert_eq!(selected_file(&p), Some((Group::Unstaged, "store.rs".into())));
    p.key(&Key::Enter, NONE);
    // The diff, the status read again, the diff read again: then no more.
    let answers = p.run_jobs();
    assert!(answers <= 4, "{answers} answers");
    assert_eq!(counts(&p), Some(LineCounts { added: 201, removed: 1 }));
    let Body::Diff(_) = view(&p).body else { panic!("{:?}", view(&p).body) };
    let _ = std::fs::remove_dir_all(&dir);
}

/// Start a repository, stage a file, read its diff and commit it, all
/// through the panel's jobs, in a folder of its own. Who commits, and
/// no signing or hooks, are set in the repository's own config.
#[test]
fn a_real_repository_through_the_panel() {
    let dir = std::env::temp_dir().join(format!("nyx-overview-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let mut p = Panel::default();
    p.set_window(1440.0, 900.0);
    p.toggle();
    p.follow(Some(&dir), None);
    assert!(matches!(view(&p).body, Body::Notice(n) if n.title == "Not a Git repository"));
    assert_eq!(p.key(&Key::Enter, CMD), Outcome::Handled);
    p.run_jobs();
    assert_eq!(p.env.repo.root.as_deref(), Some(dir.as_path()), "git init made it a repository");
    let st = p.env.git.status.clone().expect("read after init");
    assert!(st.is_clean() && st.head.sha().is_none());
    git(&dir, &["config", "user.name", "Panel Test"]);
    git(&dir, &["config", "user.email", "panel@example.invalid"]);
    git(&dir, &["config", "commit.gpgsign", "false"]);
    git(&dir, &["config", "core.hooksPath", dir.join(".git/no-hooks").to_str().unwrap()]);
    std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    p.refresh();
    p.run_jobs();
    assert_eq!(p.env.git.status.as_ref().unwrap().untracked.len(), 1);
    p.key(&ch("j"), NONE);
    assert_eq!(selected_file(&p), Some((Group::Untracked, "a.txt".into())));
    p.key(&ch("s"), NONE);
    p.run_jobs();
    assert_eq!(p.env.git.status.as_ref().unwrap().staged.len(), 1);
    assert_eq!(selected_file(&p), Some((Group::Staged, "a.txt".into())), "the only file left");
    // Its diff, in the shared view.
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    let Body::Diff(d) = view(&p).body else { panic!("{:?}", view(&p).body) };
    assert!(d.rows.iter().any(|r| matches!(&r.kind, crate::ui::git::diff::DiffRowKind::Line { text, .. } if text == "two")));
    // `u` there unstages it; the page follows the file to its group.
    p.key(&ch("u"), NONE);
    p.run_jobs();
    assert_eq!(p.env.git.status.as_ref().unwrap().untracked.len(), 1);
    let Body::Diff(_) = view(&p).body else { panic!("{:?}", view(&p).body) };
    p.key(&ch("s"), NONE);
    p.run_jobs();
    p.key(&Key::Escape, NONE);
    assert_eq!(p.stacks[0].depth(), 1);
    // Commit it.
    p.key(&ch("c"), NONE);
    p.commit("Add a");
    p.key(&Key::Enter, CMD);
    p.run_jobs();
    let st = p.env.git.status.clone().unwrap();
    assert!(st.is_clean() && st.head.sha().is_some(), "{st:?}");
    assert!(!p.editing(), "the field closes after a commit");
    assert!(p.screens[0].view(&Page::List, &crate::gitpanel::ctx(&p.env, "", false, &Default::default(), (500.0, 600.0))).banner.is_none());
    // Nowhere to push: Push says why.
    let card = branch_card(&st, p.env.git.has_remote, None);
    assert!(card.buttons[1].button.disabled);
    let _ = std::fs::remove_dir_all(&dir);
}
