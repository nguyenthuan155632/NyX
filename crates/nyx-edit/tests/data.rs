//! What the editor keeps: saves of files with unusual names, groups and
//! links, recovery copies where the file's directory takes none, the
//! clipboard, and text the file could not hold.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Instant;

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, OSC52_LIMIT, Options, Tone};
use nyx_edit::input::{Code, Event, Key, Mods};
use nyx_edit::recover;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nyx-data-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn open(path: &Path) -> Editor {
    let mut ed = Editor::new(Doc::open(path).unwrap(), Options::default());
    ed.resize(60, 12);
    ed
}

fn key(ed: &mut Editor, code: Code, mods: Mods) {
    ed.handle(Event::Key(Key::new(code, mods)), Instant::now());
}

/// A name the file system takes (255 bytes at most) but too long to take
/// `.NAME.nyx-PID.tmp` or `.NAME.nyx-recover` as well.
fn long_name() -> String {
    format!("{}.txt", "n".repeat(240))
}

#[test]
fn a_file_with_a_long_name_can_be_saved() {
    let dir = scratch("longname");
    let path = dir.join(long_name());
    fs::write(&path, "old\n").unwrap();
    let mut ed = open(&path);
    key(&mut ed, Code::Char('x'), Mods::NONE);
    let saved = ed.save();
    let msg = ed.message.clone();
    let on_disk = fs::read_to_string(&path).unwrap();
    let left = fs::read_dir(&dir).unwrap().count();
    fs::remove_dir_all(&dir).unwrap();
    assert!(saved, "save failed: {msg:?}");
    assert_eq!(on_disk, "xold\n");
    assert_eq!(left, 1, "a temporary file was left");
}

#[test]
fn a_file_with_a_long_name_gets_a_recovery_copy_next_to_it() {
    let dir = scratch("longrecover");
    let elsewhere = dir.join("elsewhere");
    let path = dir.join(long_name());
    fs::write(&path, "old\n").unwrap();
    let mut doc = Doc::open(&path).unwrap();
    doc.rope = ropey::Rope::from_str("unsaved work\n");
    let result = recover::write_in(&doc, Some(&elsewhere));
    let kept = result.as_ref().ok().and_then(|p| fs::read_to_string(p).ok());
    let notice = recover::notice_in(&path, Some(&elsewhere));
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(kept.as_deref(), Some("unsaved work\n"), "no recovery copy: {result:?}");
    let at = result.unwrap();
    assert_eq!(at.parent(), Some(dir.as_path()));
    assert!(at.file_name().unwrap().len() <= 255);
    assert!(notice.is_some_and(|n| n.starts_with("Unsaved changes are in .nnn")));
}

/// Where no file can be made next to it (a read-only directory, which the
/// editor saves in place; a new file in a directory that does not exist),
/// the copy goes to the fallback directory, and the next open says so.
#[test]
fn a_recovery_copy_is_kept_when_the_files_directory_takes_no_new_file() {
    let dir = scratch("rodir");
    let elsewhere = dir.join("elsewhere");
    let ro = dir.join("ro");
    fs::create_dir(&ro).unwrap();
    let path = ro.join("a.txt");
    fs::write(&path, "old\n").unwrap();
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o555)).unwrap();
    let mut doc = Doc::open(&path).unwrap();
    doc.rope = ropey::Rope::from_str("unsaved\n");
    let result = recover::write_in(&doc, Some(&elsewhere));
    let notice = recover::notice_in(&path, Some(&elsewhere));
    let missing = Doc::empty(dir.join("no/such/dir/new.txt"));
    let result2 = recover::write_in(&missing, Some(&elsewhere));
    let notice2 = recover::notice_in(&dir.join("no/such/dir/new.txt"), Some(&elsewhere));
    // Another file of the same name elsewhere has none.
    let other = recover::notice_in(&dir.join("a.txt"), Some(&elsewhere));
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o755)).unwrap();
    let kept = result.as_ref().ok().and_then(|p| fs::read_to_string(p).ok());
    let mode = fs::metadata(&elsewhere).map(|m| m.permissions().mode() & 0o777);
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(kept.as_deref(), Some("unsaved\n"), "read-only directory: {result:?}");
    assert!(result.unwrap().starts_with(&elsewhere));
    assert!(result2.is_ok_and(|p| p.starts_with(&elsewhere)));
    assert_eq!(mode.ok(), Some(0o700));
    let notice = notice.unwrap();
    assert!(notice.starts_with(&format!("Unsaved changes are in {}", elsewhere.display())), "{notice}");
    assert!(notice2.is_some());
    assert_eq!(other, None);
}

/// A paste with a NUL loses it, with a message: a NUL early in a file makes
/// it binary to the editor, which would then refuse what it saved.
#[test]
fn what_the_editor_saves_it_can_open_again() {
    let dir = scratch("nul");
    let path = dir.join("a.txt");
    fs::write(&path, "hello\n").unwrap();
    let mut ed = open(&path);
    ed.handle(Event::Paste("a\0b".into()), Instant::now());
    assert_eq!(ed.message.as_ref().map(|m| m.0.as_str()), Some("NUL characters left out of the paste"));
    assert!(ed.save());
    let again = Doc::open(&path);
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(again.expect("the editor opens the file it saved").rope.to_string(), "abhello\n");
}

/// A save through `write_replacing` keeps the file's group when it is not
/// the directory's.
#[test]
fn save_keeps_the_group() {
    let dir = scratch("group");
    let path = dir.join("g.txt");
    fs::write(&path, "x\n").unwrap();
    // `everyone` (gid 12) is a group every macOS user is in.
    let gid = 12;
    if unsafe { libc::chown(std::ffi::CString::new(path.to_str().unwrap()).unwrap().as_ptr(), u32::MAX, gid) } != 0 {
        fs::remove_dir_all(&dir).unwrap();
        return;
    }
    let mut ed = open(&path);
    key(&mut ed, Code::Char('y'), Mods::NONE);
    assert!(ed.save());
    let meta = fs::metadata(&path).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(meta.gid(), gid, "the group changed on save");
}

/// A symlink to a file in another directory keeps pointing at it, the
/// other directory gets no temporary file left behind, and the mode stays.
#[test]
fn save_through_a_link_into_another_directory() {
    let dir = scratch("linkdir");
    fs::create_dir_all(dir.join("real")).unwrap();
    let real = dir.join("real/f.sh");
    fs::write(&real, "echo\n").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o700)).unwrap();
    let link = dir.join("link.sh");
    std::os::unix::fs::symlink("real/f.sh", &link).unwrap();
    let mut ed = open(&link);
    key(&mut ed, Code::Char('#'), Mods::NONE);
    assert!(ed.save());
    assert_eq!(fs::read_to_string(&real).unwrap(), "#echo\n");
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(fs::read_dir(dir.join("real")).unwrap().count(), 1);
    fs::remove_dir_all(&dir).unwrap();
}

/// ⌘X of a large selection: what `tty::copy` writes reaches NyX's
/// clipboard whole. 5 MB of text is 6.7 MB of OSC 52, within the terminal's
/// default string limit and NyX's OSC 52 limit (`OSC52_LIMIT`).
#[test]
fn a_large_cut_reaches_nyx_clipboard() {
    let text = "0123456789abcdef\n".repeat(5 * 1024 * 1024 / 17);
    let doc = Doc::from_bytes("big.txt".into(), text.clone().into_bytes()).unwrap();
    let mut ed = Editor::new(doc, Options::default());
    ed.resize(80, 24);
    key(&mut ed, Code::Char('a'), Mods::CMD);
    key(&mut ed, Code::Char('x'), Mods::CMD);
    assert_eq!(ed.doc.rope.len_chars(), 0, "the text was cut");
    let cut = ed.clipboard.take().expect("text for the clipboard");
    let mut osc = Vec::new();
    nyx_edit::tty::copy_for(&cut, &mut osc, true);
    let mut term = nyx_vt::Terminal::new(80, 24, nyx_vt::Config::default());
    term.advance(&osc);
    let stored = term
        .drain_events()
        .into_iter()
        .any(|e| matches!(e, nyx_vt::Event::ClipboardStore { text: t, .. } if t.len() == text.len()));
    assert!(stored, "a {} MB cut never reached the clipboard ({} MB of OSC 52)", text.len() >> 20, osc.len() >> 20);
}

/// A copy or cut whose OSC 52 would be over the limit is refused with a
/// message, and a cut then deletes nothing. (A small limit here; NyX's is
/// `OSC52_LIMIT`.)
#[test]
fn a_cut_too_large_for_the_clipboard_keeps_the_text() {
    assert_eq!(OSC52_LIMIT, 256 << 20);
    // 3001 bytes are 4004 of base64.
    let text = "x".repeat(3001);
    let doc = Doc::from_bytes("a.txt".into(), text.clone().into_bytes()).unwrap();
    let opts = Options { clipboard_limit: Some(4000), ..Options::default() };
    let mut ed = Editor::new(doc, opts);
    ed.resize(80, 24);
    key(&mut ed, Code::Char('a'), Mods::CMD);
    key(&mut ed, Code::Char('x'), Mods::CMD);
    assert_eq!(ed.doc.rope.to_string(), text, "the text stays");
    assert!(ed.clipboard.is_none());
    let (msg, tone) = ed.message.clone().unwrap();
    assert_eq!(tone, Tone::Error);
    assert!(msg.starts_with("Not cut:"), "{msg}");
    key(&mut ed, Code::Char('c'), Mods::CMD);
    assert!(ed.clipboard.is_none());
    assert!(ed.message.as_ref().unwrap().0.starts_with("Not copied:"));
    assert!(!ed.modified());
    // Exactly at the limit: 3000 bytes are 4000 of base64.
    let mut ed = Editor::new(Doc::from_bytes("a.txt".into(), text.as_bytes()[1..].to_vec()).unwrap(), Options {
        clipboard_limit: Some(4000),
        ..Options::default()
    });
    key(&mut ed, Code::Char('a'), Mods::CMD);
    key(&mut ed, Code::Char('x'), Mods::CMD);
    assert_eq!(ed.clipboard.map(|c| c.len()), Some(3000));
    assert_eq!(ed.doc.rope.len_chars(), 0);
}

/// In an LF file with a few CRLF lines the CR is part of the line break
/// for End, ⌘→, ⌘Delete and block comments: typing at the end keeps the
/// CRLF whole.
#[test]
fn typing_at_the_end_of_a_crlf_line_in_an_lf_file_keeps_the_crlf() {
    let doc = Doc::from_bytes("a.txt".into(), b"one\ntwo\r\nthree\nfour\n".to_vec()).unwrap();
    let mut ed = Editor::new(doc, Options::default());
    ed.resize(80, 24);
    key(&mut ed, Code::Down, Mods::NONE);
    key(&mut ed, Code::End, Mods::NONE);
    ed.handle(Event::Paste("!".into()), Instant::now());
    assert_eq!(String::from_utf8(ed.doc.encode()).unwrap(), "one\ntwo!\r\nthree\nfour\n");
    // ⌘→ too, and again from there stays.
    key(&mut ed, Code::Home, Mods::NONE);
    key(&mut ed, Code::Right, Mods::CMD);
    key(&mut ed, Code::Right, Mods::CMD);
    ed.handle(Event::Paste("?".into()), Instant::now());
    assert_eq!(String::from_utf8(ed.doc.encode()).unwrap(), "one\ntwo!?\r\nthree\nfour\n");
    // ⌘Delete at the end joins the next line, CRLF and all.
    key(&mut ed, Code::Delete, Mods::CMD);
    assert_eq!(String::from_utf8(ed.doc.encode()).unwrap(), "one\ntwo!?three\nfour\n");

    let doc = Doc::from_bytes("a.html".into(), b"<p>a</p>\n<p>x</p>\r\n<p>b</p>\n".to_vec()).unwrap();
    let mut ed = Editor::new(doc, Options::default());
    key(&mut ed, Code::Down, Mods::NONE);
    key(&mut ed, Code::Char('/'), Mods::CMD);
    assert_eq!(String::from_utf8(ed.doc.encode()).unwrap(), "<p>a</p>\n<!-- <p>x</p> -->\r\n<p>b</p>\n");
    key(&mut ed, Code::Char('/'), Mods::CMD);
    assert_eq!(String::from_utf8(ed.doc.encode()).unwrap(), "<p>a</p>\n<p>x</p>\r\n<p>b</p>\n");
}
