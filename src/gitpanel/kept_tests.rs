//! What the panel keeps on disk of the repository itself: its status, its
//! branches and its log show at once the next time the repository shows
//! (the app started again), faded, while they are read; what is read then
//! replaces them and is kept in turn. Nothing is done from a kept copy.
//! The repository is a path that is never read; the cache folder is a
//! temporary one; only the jobs that read or write it run for real.

use std::path::{Path, PathBuf};

use nyx_git::github::{Cached, LocalRepo};
use nyx_git::{Branch, Branches, Commit, FileChange, FileStatus, Head, Status};

use super::github::Store;
use super::github::tests::Temp;
use super::shared::Loaded;
use super::worker::{self, INDEX};
use super::{Key, Mods, Panel, Repo, Section};
use crate::ui::git::Body;
use crate::ui::git::branchrow::Line;
use crate::ui::git::RowView;

/// An open, focused panel on the repository at `root` (never read), with
/// nothing read yet, keeping the repository's reads under `t`.
fn panel(t: &Temp, root: &Path) -> (Panel, PathBuf) {
    let mut p = Panel::default();
    p.set_window(1440.0, 900.0);
    p.env.repo = Repo { dir: Some(root.to_path_buf()), root: Some(root.to_path_buf()), branch: None };
    p.hub.set_place(Some(root.to_path_buf()));
    p.open = true;
    p.focused = true;
    // Never signed in: only the folder matters here.
    p.env.github = Store::idle_with(t.0.join("github"));
    let dir = t.0.join("github/local");
    (p, dir)
}

/// Run every waiting job of the cache's lane for real, and give their
/// answers; how many ran.
fn run_cache(p: &mut Panel) -> usize {
    let mut n = 0;
    loop {
        let tasks: Vec<_> = {
            let mut ts = p.manual.tasks.lock().unwrap();
            let (mine, rest) = std::mem::take(&mut *ts).into_iter().partition(|t| t.lane() == worker::CACHE);
            *ts = rest;
            mine
        };
        if tasks.is_empty() {
            return n;
        }
        for task in tasks {
            n += 1;
            if let Some(d) = p.hub.receive(task.run()) {
                p.deliver(d);
            }
        }
    }
}

/// The answer to the waiting job `lane`/`tag`, given as the worker would.
fn give<T: std::any::Any + Send>(p: &mut Panel, lane: &'static str, tag: &'static str, v: T) {
    let task = {
        let mut ts = p.manual.tasks.lock().unwrap();
        let i = ts.iter().position(|t| t.lane() == lane && t.tag() == tag).unwrap_or_else(|| panic!("no {lane}/{tag}"));
        ts.remove(i)
    };
    let mut d = super::github::tests::answer(task.to, lane, tag, Ok(v));
    d.stamp = task.stamp;
    if let Some(d) = p.hub.receive(d) {
        p.deliver(d);
    }
}

fn waiting(p: &Panel) -> Vec<(&'static str, &'static str)> {
    p.manual.waiting()
}

fn status(file: &str) -> Status {
    let change = FileChange { path: file.into(), orig_path: None, status: FileStatus::Modified, lines: None, binary: false, conflicted: false, submodule: false };
    Status {
        head: Head::Branch { name: "main".into(), sha: Some("c41d0aa0123456789".into()) },
        upstream: None,
        base: Some("main".into()),
        last_fetch: None,
        operation: None,
        staged: Vec::new(),
        unstaged: vec![change],
        untracked: Vec::new(),
    }
}

/// The status as last read shows at once, faded, the read asked first;
/// nothing is staged from it; the read replaces it and is kept.
#[test]
fn the_status_shows_from_disk_while_it_is_read() {
    let t = Temp::new("kept-status");
    let root = PathBuf::from("/nonexistent/nyx-kept-status");
    let (mut p, dir) = panel(&t, &root);
    LocalRepo::new(&root).save(&dir, "status", &Cached { value: Loaded { status: status("old.rs"), has_remote: true }, fetched_at: 1 }).unwrap();
    // Another checkout's status is never shown here.
    LocalRepo::new(Path::new("/nonexistent/elsewhere")).save(&dir, "status", &Cached { value: Loaded { status: status("other.rs"), has_remote: true }, fetched_at: 1 }).unwrap();
    p.refresh();
    assert_eq!(waiting(&p), [(INDEX, "status"), (worker::CACHE, "status-kept")], "the read first");
    assert!(matches!(p.view(1.0).screen.body, Body::Loading { .. }));
    run_cache(&mut p);
    assert!(p.env.git.kept);
    assert_eq!(p.env.git.status.as_ref().unwrap().unstaged[0].path, PathBuf::from("old.rs"));
    let v = p.view(1.0).screen;
    assert!(v.stale && matches!(v.body, Body::Window(_)), "shown, faded");
    // `S` stages everything: not from a kept status.
    p.key(&Key::Char("S".into()), Mods { shift: true, ..Mods::default() });
    assert!(!waiting(&p).iter().any(|(l, tag)| *l == INDEX && *tag != "status"), "{:?}", waiting(&p));
    // The read: shown as current, and kept for next time.
    give(&mut p, INDEX, "status", Loaded { status: status("new.rs"), has_remote: true });
    assert!(!p.env.git.kept && !p.view(1.0).screen.stale);
    assert_eq!(p.env.git.status.as_ref().unwrap().unstaged[0].path, PathBuf::from("new.rs"));
    run_cache(&mut p);
    assert_eq!(LocalRepo::new(&root).load::<Loaded>(&dir, "status").map(|c| c.value.status.unstaged[0].path.clone()), Some(PathBuf::from("new.rs")));
    // The same status read again is not written again.
    p.refresh();
    give(&mut p, INDEX, "status", Loaded { status: status("new.rs"), has_remote: true });
    assert_eq!(run_cache(&mut p), 0);
    // Read: `S` stages everything now.
    p.key(&Key::Char("S".into()), Mods { shift: true, ..Mods::default() });
    assert!(waiting(&p).contains(&(INDEX, "stage_all")), "{:?}", waiting(&p));
}

/// Without anything kept, or with a file that cannot be read, the
/// Overview waits for the read as before.
#[test]
fn an_unreadable_status_is_ignored() {
    let t = Temp::new("kept-status-bad");
    let root = PathBuf::from("/nonexistent/nyx-kept-bad");
    let (mut p, dir) = panel(&t, &root);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(LocalRepo::new(&root).path(&dir, "status"), "{\"format\":1,\"repo\":\"/nonexistent/nyx-kept-bad\",\"value\":{\"old\":1},\"fetched_at\":1}").unwrap();
    p.refresh();
    run_cache(&mut p);
    assert!(p.env.git.status.is_none() && !p.env.git.kept);
    assert!(matches!(p.view(1.0).screen.body, Body::Loading { .. }));
}

fn branch(name: &str, current: bool) -> Branch {
    Branch { name: name.into(), sha: "c41d0aa".into(), current, upstream: None, upstream_remote: None, upstream_branch: None, subject: "Work".into(), time: 1_700_000_000, merged: false, stale: false }
}

fn branch_names(p: &Panel) -> Vec<(usize, String)> {
    match p.view(1.0).screen.body {
        Body::Window(w) => w.rows.into_iter().enumerate().filter_map(|(i, r)| if let RowView::Branch(Line::Branch(b)) = r { Some((w.first + i, b.name)) } else { None }).collect(),
        _ => Vec::new(),
    }
}

/// The branches as last read show at once, faded, and nothing is checked
/// out from them; the read replaces them and is kept.
#[test]
fn branches_show_from_disk_while_they_are_read() {
    let t = Temp::new("kept-branches");
    let root = PathBuf::from("/nonexistent/nyx-kept-branches");
    let (mut p, dir) = panel(&t, &root);
    p.env.git.loaded(Ok(Loaded { status: status("a.rs"), has_remote: false }));
    let old = Branches { local: vec![branch("main", true), branch("side", false)], remotes: Vec::new(), base: Some("main".into()) };
    LocalRepo::new(&root).save(&dir, "branches", &Cached { value: old, fetched_at: 1 }).unwrap();
    // The panel opened on Branches.
    p.go(Section::Branches);
    p.reload();
    let w = waiting(&p);
    assert!(w.contains(&("branches", "branches")) && w.contains(&(worker::CACHE, "branches-kept")), "{w:?}");
    run_cache(&mut p);
    let names = branch_names(&p);
    assert_eq!(names.iter().map(|n| n.1.as_str()).collect::<Vec<_>>(), ["main", "side"]);
    assert!(p.view(1.0).screen.stale);
    // ↩ on `side`: no checkout from the kept list.
    let side = names.iter().find(|n| n.1 == "side").unwrap().0;
    p.open_row(side);
    assert!(!waiting(&p).contains(&(INDEX, "checkout")), "{:?}", waiting(&p));
    // The read.
    let fresh = Branches { local: vec![branch("main", true), branch("feat/new", false)], remotes: Vec::new(), base: Some("main".into()) };
    give(&mut p, "branches", "branches", fresh.clone());
    assert!(!p.view(1.0).screen.stale);
    assert_eq!(branch_names(&p).iter().map(|n| n.1.as_str()).collect::<Vec<_>>(), ["main", "feat/new"]);
    run_cache(&mut p);
    assert_eq!(LocalRepo::new(&root).load::<Branches>(&dir, "branches").map(|c| c.value), Some(fresh));
    // Back and forth between sections: no Loading, nothing from disk.
    p.go(Section::Overview);
    p.go(Section::Branches);
    assert!(!waiting(&p).contains(&(worker::CACHE, "branches-kept")));
    assert_eq!(branch_names(&p).len(), 2);
}

fn commit(sha: &str, subject: &str) -> Commit {
    Commit {
        sha: sha.repeat(40 / sha.len()),
        short_sha: sha.repeat(7 / sha.len().max(1)),
        parents: Vec::new(),
        subject: subject.into(),
        body: String::new(),
        author_name: "You Dev".into(),
        author_email: "you@example.com".into(),
        author_time: 1_700_000_000,
        refs: Vec::new(),
    }
}

/// The log as last read shows at once while it is read, then the read
/// replaces it and is kept.
#[test]
fn the_log_shows_from_disk_while_it_is_read() {
    let t = Temp::new("kept-log");
    let root = PathBuf::from("/nonexistent/nyx-kept-log");
    let (mut p, dir) = panel(&t, &root);
    p.env.git.loaded(Ok(Loaded { status: status("a.rs"), has_remote: false }));
    LocalRepo::new(&root).save(&dir, "log-head", &Cached { value: vec![commit("a", "Old one")], fetched_at: 1 }).unwrap();
    p.go(Section::Commits);
    let w = waiting(&p);
    assert!(w.iter().any(|(_, tag)| *tag == "log") && w.contains(&(worker::CACHE, "log-kept")), "{w:?}");
    assert!(matches!(p.view(1.0).screen.body, Body::Loading { .. }));
    run_cache(&mut p);
    let v = p.view(1.0).screen;
    assert!(matches!(v.body, Body::Commits(_)) && v.stale, "shown at once, faded");
    let lane = waiting(&p).into_iter().find(|(_, tag)| *tag == "log").unwrap().0;
    let fresh = vec![commit("b", "New one"), commit("a", "Old one")];
    give(&mut p, lane, "log", super::commits::LogAnswer::for_tests(fresh.clone()));
    assert!(!p.view(1.0).screen.stale);
    run_cache(&mut p);
    assert_eq!(LocalRepo::new(&root).load::<Vec<Commit>>(&dir, "log-head").map(|c| c.value), Some(fresh));
}
