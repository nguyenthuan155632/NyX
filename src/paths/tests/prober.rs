use super::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

impl Prober {
    /// Lookups not done yet, hung ones too.
    fn running(&self) -> usize {
        self.lookups.lock().unwrap().running.len()
    }
}

/// `find` asked until the lookups are in.
fn settle(p: &mut Prober, woke: &Arc<AtomicUsize>, text: &str, at: usize, cwd: &Path) -> Option<Target> {
    let t = chars(text);
    for _ in 0..500 {
        let before = woke.load(Ordering::SeqCst);
        if let Some(found) = p.find(&t, at, Some(cwd)) {
            return Some(found);
        }
        if p.running() == 0 && woke.load(Ordering::SeqCst) == before {
            // Nothing in flight and nothing new: settled on no.
            if p.find(&t, at, Some(cwd)).is_none() && p.running() == 0 {
                return None;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("lookups never finished");
}

#[test]
fn only_paths_that_exist_are_links() {
    let root = std::env::temp_dir().join(format!("nyx-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src/sub dir")).unwrap();
    std::fs::write(root.join("src/main.rs"), "").unwrap();
    std::fs::write(root.join("Makefile"), "").unwrap();
    std::fs::write(root.join("a.rs:3"), "").unwrap();
    let woke = Arc::new(AtomicUsize::new(0));
    let w = woke.clone();
    let mut p = Prober::new(move || {
        w.fetch_add(1, Ordering::SeqCst);
    });
    let found = settle(&mut p, &woke, "error at src/main.rs:12:5: bad", 10, &root).unwrap();
    assert_eq!((found.path, found.dir, found.line, found.col, found.range), (root.join("src/main.rs"), false, Some(12), Some(5), 9..25));
    let found = settle(&mut p, &woke, "src/sub\\ dir", 0, &root).unwrap();
    assert_eq!((found.path, found.dir), (root.join("src/sub dir"), true));
    let found = settle(&mut p, &woke, "+++ b/src/main.rs", 5, &root).unwrap();
    assert_eq!(found.path, root.join("src/main.rs"));
    assert_eq!(found.range, 4..17);
    assert_eq!(settle(&mut p, &woke, "make: Makefile", 7, &root).unwrap().path, root.join("Makefile"));
    // A name that really has the colon wins over a line number.
    let found = settle(&mut p, &woke, "a.rs:3", 0, &root).unwrap();
    assert_eq!((found.path, found.line), (root.join("a.rs:3"), None));
    assert_eq!(settle(&mut p, &woke, "src/gone.rs and words", 2, &root), None);
    assert_eq!(settle(&mut p, &woke, "src/gone.rs and words", 13, &root), None);
    // Answers are kept while the line stays: moving along it asks
    // nothing more.
    let asked = woke.load(Ordering::SeqCst);
    for i in 0..11 {
        assert!(p.find(&chars("src/gone.rs and words"), i, Some(&root)).is_none());
    }
    assert_eq!(woke.load(Ordering::SeqCst), asked);
    assert_eq!(p.running(), 0);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_path_the_terminal_wrapped_is_found_whole() {
    let root = std::env::temp_dir().join(format!("nyx-paths-wrap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/main.rs"), "").unwrap();
    // 12 columns: `src/main.rs:3` runs from row 0 onto row 1.
    let mut term = nyx_vt::Terminal::new(12, 4, nyx_vt::Config::default());
    term.advance(b"open src/main.rs:3 now");
    let woke = Arc::new(AtomicUsize::new(0));
    let w = woke.clone();
    let mut p = Prober::new(move || {
        w.fetch_add(1, Ordering::SeqCst);
    });
    let on_row_1 = nyx_vt::Point::new(1, 2);
    let mut found = None;
    for _ in 0..500 {
        found = link_at(&mut p, &term, on_row_1, Some(&root));
        if found.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let (target, start, end) = found.expect("found");
    assert_eq!((target.path, target.line), (root.join("src/main.rs"), Some(3)));
    assert_eq!((start, end), (nyx_vt::Point::new(0, 5), nyx_vt::Point::new(1, 5)));
    // A row that was not wrapped ends the line.
    let mut term = nyx_vt::Terminal::new(12, 4, nyx_vt::Config::default());
    term.advance(b"open src/mai\r\nn.rs");
    assert!(link_at(&mut p, &term, nyx_vt::Point::new(1, 1), Some(&root)).is_none());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn hovering_a_line_that_ends_in_a_backslash() {
    // 12 columns: the line fills the row and ends in a backslash.
    let mut term = nyx_vt::Terminal::new(12, 4, nyx_vt::Config::default());
    term.advance(b"#define X \\\\\r\n");
    term.advance(b"    x = a+b\\\r\n");
    let mut p = Prober::new(|| {});
    let cwd = std::env::temp_dir();
    for col in 0..12 {
        link_at(&mut p, &term, nyx_vt::Point::new(1, col), Some(&cwd));
        link_at(&mut p, &term, nyx_vt::Point::new(0, col), Some(&cwd));
    }
}

/// A prober whose file system hangs for good on paths under `/hang`,
/// takes `/remote` for a volume that is not local, and has `/w/a.rs`.
fn fake_prober(asked: Arc<Mutex<Vec<PathBuf>>>) -> Prober {
    let mut p = Prober::new(|| {});
    p.hung_after = Duration::from_millis(50);
    p.mount_of = Arc::new(|path: &Path| {
        Some(if path.starts_with("/hang") {
            ("/hang".into(), true)
        } else if path.starts_with("/remote") {
            ("/remote".into(), false)
        } else {
            ("/".into(), true)
        })
    });
    p.lstat = Arc::new(move |path: &Path| {
        asked.lock().unwrap().push(path.to_path_buf());
        if path.starts_with("/hang") {
            std::thread::sleep(Duration::from_secs(3600));
        }
        fake_fs(path)
    });
    p
}

/// `/w/a.rs` in `/w`, nothing else.
fn fake_fs(path: &Path) -> Meta {
    if path == Path::new("/w/a.rs") {
        Meta::File
    } else if path == Path::new("/w") {
        Meta::Dir
    } else {
        Meta::Missing
    }
}

fn poll(p: &mut Prober, text: &str, at: usize, cwd: &str) -> Option<Target> {
    let t = chars(text);
    for _ in 0..200 {
        if let Some(found) = p.find(&t, at, Some(Path::new(cwd))) {
            return Some(found);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

#[test]
fn hung_lookups_do_not_end_path_links() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let mut p = fake_prober(asked.clone());
    // More lines on the dead volume than there are lookups at once.
    for i in 0..2 * MAX_BUSY {
        let line = format!("/hang/{i}/x.rs");
        assert!(poll(&mut p, &line, 1, "/hang").is_none());
    }
    let found = poll(&mut p, "see a.rs", 5, "/w").expect("a local file is found");
    assert_eq!(found.path, Path::new("/w/a.rs"));
    // The volume that hung is not asked about again, and few threads
    // are left waiting on it.
    let before = asked.lock().unwrap().len();
    assert!(poll(&mut p, "/hang/9/y.rs", 1, "/w").is_none());
    assert!(asked.lock().unwrap()[before..].iter().all(|a| !a.starts_with("/hang")));
    assert!(p.running() <= MAX_BUSY);
}

#[test]
fn paths_on_volumes_that_are_not_local_are_not_asked_about() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let mut p = fake_prober(asked.clone());
    let t = chars("/remote/a.rs");
    for _ in 0..50 {
        assert!(p.find(&t, 1, Some(Path::new("/w"))).is_none());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(asked.lock().unwrap().iter().all(|a| !a.starts_with("/remote")));
}

/// A prober whose file system is like the real one: every path is on
/// `/` by name (the user's files are under `/` too: `/Users` is a
/// firmlink into the Data volume), `/w/nas` is a link into a dead
/// network volume whose lookup hangs for good (the volume is taken for
/// local, as an automounted one can be), and `/w/a.rs` is there.
fn root_prober() -> Prober {
    let mut p = Prober::new(|| {});
    p.hung_after = Duration::from_millis(50);
    p.mount_of = Arc::new(|_: &Path| Some(("/".into(), true)));
    p.lstat = Arc::new(|path: &Path| {
        if path.starts_with("/w/nas") {
            std::thread::sleep(Duration::from_secs(3600));
        }
        fake_fs(path)
    });
    p
}

#[test]
fn a_hung_lookup_under_root_leaves_other_paths_links() {
    let mut p = root_prober();
    assert!(poll(&mut p, "/w/nas/x.rs", 1, "/w").is_none());
    std::thread::sleep(Duration::from_millis(100));
    let found = poll(&mut p, "see a.rs", 5, "/w");
    assert_eq!(found.map(|t| t.path), Some(PathBuf::from("/w/a.rs")));
    // The path that hung is still left alone.
    assert!(poll(&mut p, "/w/nas/y.rs", 1, "/w").is_none());
    assert!(p.lookups.lock().unwrap().hung.iter().all(|h| h != Path::new("/")));
}

#[test]
fn links_into_volumes_that_are_not_local_are_not_followed_there() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let mut p = fake_prober(asked.clone());
    // `/w/nas` links to `/remote/share`, `/w/b.rs` to `a.rs`.
    let log = asked.clone();
    p.lstat = Arc::new(move |path: &Path| {
        log.lock().unwrap().push(path.to_path_buf());
        match path.to_str().unwrap() {
            "/w/nas" => Meta::Link("/remote/share".into()),
            "/w/b.rs" => Meta::Link("a.rs".into()),
            "/w/loop" => Meta::Link("/w/loop".into()),
            _ => fake_fs(path),
        }
    });
    assert!(poll(&mut p, "nas/x.rs", 1, "/w").is_none());
    assert_eq!(poll(&mut p, "b.rs", 1, "/w").map(|t| t.path), Some(PathBuf::from("/w/b.rs")));
    assert!(poll(&mut p, "loop/x", 1, "/w").is_none());
    assert!(asked.lock().unwrap().iter().all(|a| !a.starts_with("/remote")), "{:?}", asked.lock().unwrap());
}

#[test]
fn walking_a_path() {
    let fs = |path: &Path| match path.to_str().unwrap() {
        "/a" | "/a/b" | "/c" => Meta::Dir,
        "/a/b/f" => Meta::File,
        "/a/up" => Meta::Link("../c".into()),
        "/a/abs" => Meta::Link("/a/b".into()),
        _ => Meta::Missing,
    };
    let mount = |_: &Path| Some((PathBuf::from("/"), true));
    let kind = |p: &str| walk(Path::new(p), &mount, &fs, &mut |_, _| true, &mut HashMap::new());
    assert_eq!(kind("/a/b/f"), Kind::File);
    assert_eq!(kind("/a/b"), Kind::Dir);
    assert_eq!(kind("/"), Kind::Dir);
    assert_eq!(kind("/a/up"), Kind::Dir);
    assert_eq!(kind("/a/abs/f"), Kind::File);
    assert_eq!(kind("/a/b/../b/./f"), Kind::File);
    assert_eq!(kind("/a/b/f/x"), Kind::Missing);
    assert_eq!(kind("/a/nope/f"), Kind::Missing);
    assert_eq!(kind("relative"), Kind::Missing);
    // The real file system, through the temporary directory's links.
    let dir = std::env::temp_dir().join(format!("nyx-paths-walk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("d")).unwrap();
    std::fs::write(dir.join("d/f"), "").unwrap();
    std::os::unix::fs::symlink("d", dir.join("l")).unwrap();
    let real = |p: &Path| walk(p, &crate::git::mount_of, &lstat, &mut |_, _| true, &mut HashMap::new());
    assert_eq!(real(&dir.join("l/f")), Kind::File);
    assert_eq!(real(&dir.join("l")), Kind::Dir);
    assert_eq!(real(&dir.join("l/g")), Kind::Missing);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// By name, a file in the home directory is on `/`.
#[test]
fn home_is_under_the_root_mount_by_name() {
    let home = dirs::home_dir().unwrap();
    let (at, local) = crate::git::mount_of(&home.join("x")).unwrap();
    assert!(local);
    assert_eq!(at, Path::new("/"), "mount point of {}", home.display());
}

#[test]
fn a_path_from_the_root_of_the_repository() {
    let root = std::env::temp_dir().join(format!("nyx-paths-root-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::create_dir_all(root.join("sub/src")).unwrap();
    std::fs::write(root.join("src.rs"), "").unwrap();
    std::fs::write(root.join("sub/src/x.rs"), "").unwrap();
    std::fs::write(root.join("sub/x.rs"), "").unwrap();
    let woke = Arc::new(AtomicUsize::new(0));
    let w = woke.clone();
    let mut p = Prober::new(move || {
        w.fetch_add(1, Ordering::SeqCst);
    });
    let sub = root.join("sub");
    // `git diff` in `sub` names files from the root.
    let found = settle(&mut p, &woke, "+++ b/sub/src/x.rs", 5, &sub).unwrap();
    assert_eq!(found.path, root.join("sub/src/x.rs"));
    assert_eq!(settle(&mut p, &woke, " src.rs | 2 +-", 2, &sub).unwrap().path, root.join("src.rs"));
    // In the directory first.
    assert_eq!(settle(&mut p, &woke, "x.rs:3", 0, &sub).unwrap().path, sub.join("x.rs"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_same_named_file_at_the_root_is_another_file() {
    let root = std::env::temp_dir().join(format!("nyx-paths-root-other-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("Makefile"), "").unwrap();
    let woke = Arc::new(AtomicUsize::new(0));
    let w = woke.clone();
    let mut p = Prober::new(move || {
        w.fetch_add(1, Ordering::SeqCst);
    });
    let sub = root.join("sub");
    // `git status` in sub: sub/Makefile was deleted.
    let found = settle(&mut p, &woke, "\tdeleted:    Makefile", 15, &sub);
    // `rm -v` in sub.
    let removed = settle(&mut p, &woke, "Makefile", 1, &sub);
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(found.map(|t| t.path), None, "root/Makefile is another file");
    assert_eq!(removed.map(|t| t.path), None);
}

#[test]
fn no_repository_root_at_or_above_home() {
    let Some(home) = dirs::home_dir() else {
        return;
    };
    // Lookups that would find `~/.git` and `/.git` answer no without
    // asking: only paths below the home directory are asked about.
    let asked = Arc::new(Mutex::new(Vec::new()));
    let mut p = Prober::new(|| {});
    let log = asked.clone();
    p.lstat = Arc::new(move |path: &Path| {
        log.lock().unwrap().push(path.to_path_buf());
        Meta::Dir
    });
    let cwd = home.join("nyx-no-such-dir");
    let t = chars("+++ b/x.rs");
    for _ in 0..100 {
        p.find(&t, 6, Some(&cwd));
        if p.running() == 0 && p.known.lock().unwrap().root.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(p.known.lock().unwrap().root, Some(Some(cwd.clone())));
    let asked = asked.lock().unwrap();
    let gits: Vec<&PathBuf> = asked.iter().filter(|a| a.ends_with(".git")).collect();
    assert_eq!(gits, [&cwd.join(".git")]);
    // From the home directory itself: no root at all.
    let mut p = Prober::new(|| {});
    p.lstat = Arc::new(|_: &Path| Meta::Dir);
    for _ in 0..100 {
        p.find(&t, 6, Some(&home));
        if p.running() == 0 && p.known.lock().unwrap().root.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(p.known.lock().unwrap().root, Some(None));
}

/// main.rs keeps a waiting ⌘-click as its absolute row: output that
/// comes while the answer is awaited (a build still printing) moves
/// the text, and the screen point would name another row.
#[test]
fn a_waiting_click_keeps_its_row_by_absolute_line() {
    let root = std::env::temp_dir().join(format!("nyx-paths-wait-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.rs"), "").unwrap();
    std::fs::write(root.join("b.rs"), "").unwrap();
    let mut term = nyx_vt::Terminal::new(20, 3, nyx_vt::Config::default());
    term.advance(b"x\r\ny\r\nerror a.rs:1");
    // Clicked on `a.rs` at screen row 2 (display offset 0).
    let clicked = nyx_vt::Point::new(2, 7);
    let abs = term.abs_line(clicked.line);
    // Meanwhile the build prints one more line.
    term.advance(b"\r\nerror b.rs:2");
    let mut p = Prober::new(|| {});
    let mut wait = |point: nyx_vt::Point| {
        for _ in 0..400 {
            if let Some(found) = link_at(&mut p, &term, point, Some(&root)) {
                return Some(found.0.path);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    };
    let by_abs = wait(nyx_vt::Point::new(term.line_of_abs(abs), 7));
    let by_screen = wait(clicked);
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(by_abs, Some(root.join("a.rs")), "the clicked row, by its absolute line");
    assert_eq!(by_screen, Some(root.join("b.rs")), "the screen point names the row below now");
}
