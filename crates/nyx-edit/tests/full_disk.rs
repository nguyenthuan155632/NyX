//! A write that fails midway (a full disk), simulated with RLIMIT_FSIZE,
//! which makes writes past the limit fail with EFBIG. The limit is per
//! process, so this file holds one test (its own binary) and runs each
//! case in a forked child.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Options};
use nyx_edit::input::Event;
use nyx_edit::recover;

const LIMIT: u64 = 4096;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nyx-full-disk-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs `f` in a forked child with writes capped at `LIMIT` bytes per file;
/// whether the child got through `f`.
fn capped(f: impl FnOnce()) -> bool {
    unsafe {
        let pid = libc::fork();
        assert!(pid >= 0);
        if pid == 0 {
            libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
            let lim = libc::rlimit { rlim_cur: LIMIT, rlim_max: libc::RLIM_INFINITY };
            libc::setrlimit(libc::RLIMIT_FSIZE, &lim);
            let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_ok();
            libc::_exit(if ok { 0 } else { 1 });
        }
        let mut status = 0;
        libc::waitpid(pid, &mut status, 0);
        libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0
    }
}

fn edited(path: &Path, text: &str) -> Editor {
    let mut ed = Editor::new(Doc::open(path).unwrap(), Options::default());
    ed.resize(60, 12);
    ed.handle(Event::Paste(text.into()), Instant::now());
    ed
}

#[test]
fn a_write_that_fails_midway_leaves_no_damage() {
    let big = "y".repeat(3 * LIMIT as usize);

    // The atomic save leaves the old file whole and no temporary.
    let dir = scratch("atomic");
    let path = dir.join("a.txt");
    fs::write(&path, "the old text\n").unwrap();
    assert!(capped(|| {
        let mut ed = edited(&path, &big);
        assert!(!ed.save());
    }));
    assert_eq!(fs::read_to_string(&path).unwrap(), "the old text\n", "atomic save damaged the file");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "a temporary file was left behind");
    fs::remove_dir_all(&dir).unwrap();

    // A file with another hard link is written in place: the space it needs
    // cannot be had, so the file stays as it was, and the message says so.
    let dir = scratch("inplace");
    let path = dir.join("a.txt");
    fs::write(&path, "the old text\n").unwrap();
    fs::hard_link(&path, dir.join("b.txt")).unwrap();
    assert!(capped(|| {
        let mut ed = edited(&path, &big);
        assert!(!ed.save());
        let msg = ed.message.clone().unwrap().0;
        assert!(msg.starts_with("Cannot save:") && msg.ends_with("(the file is as it was)"), "{msg}");
    }));
    assert_eq!(fs::read(&path).unwrap(), b"the old text\n", "in-place save damaged the file");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    fs::remove_dir_all(&dir).unwrap();

    // A smaller in-place save still works under the limit.
    let dir = scratch("inplace-small");
    let path = dir.join("a.txt");
    fs::write(&path, "the old text, longer than the new\n").unwrap();
    fs::hard_link(&path, dir.join("b.txt")).unwrap();
    assert!(capped(|| {
        let mut ed = Editor::new(Doc::open(&path).unwrap(), Options::default());
        ed.handle(Event::Key(nyx_edit::input::Key::new(nyx_edit::input::Code::Char('a'), nyx_edit::input::Mods::CMD)), Instant::now());
        ed.handle(Event::Paste("new\n".into()), Instant::now());
        assert!(ed.save());
    }));
    assert_eq!(fs::read(dir.join("b.txt")).unwrap(), b"new\n");
    fs::remove_dir_all(&dir).unwrap();

    // A recovery copy whose write fails midway leaves no partial copy,
    // next to the file or in the fallback directory.
    let rdir = scratch("recover");
    let elsewhere = rdir.join("elsewhere");
    let rpath = rdir.join("r.txt");
    fs::write(&rpath, "saved\n").unwrap();
    assert!(capped(|| {
        let mut doc = Doc::open(&rpath).unwrap();
        doc.rope = ropey::Rope::from_str(&big);
        assert!(recover::write_in(&doc, Some(&elsewhere)).is_err());
    }));
    let left = recover::existing_in(&rpath, Some(&elsewhere));
    let files = fs::read_dir(&rdir).unwrap().count();
    let in_fallback = fs::read_dir(&elsewhere).map(|d| d.count()).unwrap_or(0);
    fs::remove_dir_all(&rdir).unwrap();
    assert!(left.is_empty(), "a failed recovery write left a copy: {left:?}");
    assert_eq!(files, 2, "r.txt and the fallback directory only");
    assert_eq!(in_fallback, 0);
}
