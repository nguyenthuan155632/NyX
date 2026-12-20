//! The file changed on disk: writes caught halfway, changes undone after a
//! notice, closing while the editor asks, and the size of undo history
//! when a large file is reloaded again and again.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use nyx_edit::doc::Doc;
use nyx_edit::editor::{DiskNote, Editor, Mode, Options, UNDO_BUDGET};
use nyx_edit::input::{Code, Event, Key, Mods};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nyx-disk-{}-{name}", std::process::id()));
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

/// Sets the file's modification time `secs` seconds back, as if written
/// that long ago.
fn aged(path: &Path, secs: u64) {
    let f = fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(secs)).unwrap();
}

/// Another editor saving in place truncates the file, then writes it. A
/// look in between finds the file too fresh to act on; once written, the
/// change is read and the cursor keeps its line and column.
#[test]
fn a_look_while_another_program_rewrites_the_file_keeps_the_cursor() {
    let dir = scratch("truncate");
    let path = dir.join("notes.txt");
    let text: String = (1..=100).map(|i| format!("line {i}\n")).collect();
    fs::write(&path, &text).unwrap();
    aged(&path, 5);
    let mut ed = open(&path);
    ed.go_to(80, Some(3));
    // The other program: truncate (O_TRUNC) ...
    fs::OpenOptions::new().write(true).truncate(true).open(&path).unwrap();
    ed.check_disk();
    assert_eq!(ed.doc.rope.to_string(), text, "an empty file just written is not read yet");
    // ... then the new text, one line changed. Looks right after it wait.
    let new = text.replace("line 5\n", "line five\n");
    fs::write(&path, &new).unwrap();
    ed.check_disk();
    assert_eq!(ed.doc.rope.to_string(), text);
    // A moment later.
    aged(&path, 1);
    ed.check_disk();
    assert_eq!(ed.doc.rope.to_string(), new);
    let line = ed.doc.rope.char_to_line(ed.sel.head);
    assert_eq!(line + 1, 80, "the cursor went from line 80 to line {}", line + 1);
    assert_eq!(ed.sel.head - ed.doc.rope.line_to_char(line), 2);
    fs::remove_dir_all(&dir).unwrap();
}

/// Reloading a much shorter file: the view keeps the last row at the
/// bottom at most, not blank rows below the text.
#[test]
fn a_reload_of_a_shorter_file_fills_the_view() {
    let dir = scratch("shorter");
    let path = dir.join("a.txt");
    let text: String = (1..=100).map(|i| format!("line {i}\n")).collect();
    fs::write(&path, &text).unwrap();
    let mut ed = open(&path);
    ed.go_to(100, None);
    assert!(ed.top > 80);
    let short: String = (1..=12).map(|i| format!("line {i}\n")).collect();
    fs::write(&path, &short).unwrap();
    aged(&path, 1);
    ed.check_disk();
    assert_eq!(ed.doc.rope.to_string(), short);
    // 13 lines (the last empty) in 10 text rows.
    assert_eq!((ed.top, ed.top_row), (3, 0));
    fs::remove_dir_all(&dir).unwrap();
}

/// A file that really was emptied is read once it has stayed so.
#[test]
fn a_file_emptied_for_good_is_reloaded_a_look_later() {
    let dir = scratch("emptied");
    let path = dir.join("a.txt");
    fs::write(&path, "one\ntwo\n").unwrap();
    aged(&path, 5);
    let mut ed = open(&path);
    fs::OpenOptions::new().write(true).truncate(true).open(&path).unwrap();
    ed.check_disk();
    assert_eq!(ed.doc.rope.to_string(), "one\ntwo\n");
    aged(&path, 1);
    ed.check_disk();
    assert_eq!(ed.doc.rope.to_string(), "");
    assert_eq!(ed.message.as_ref().map(|m| m.0.as_str()), Some("Reloaded"));
    fs::remove_dir_all(&dir).unwrap();
}

/// The settling is for looks only: ⌘S right after another program wrote
/// the file still sees it and asks.
#[test]
fn saving_right_after_a_change_on_disk_asks() {
    let dir = scratch("save-fresh");
    let path = dir.join("a.txt");
    fs::write(&path, "one\n").unwrap();
    aged(&path, 5);
    let mut ed = open(&path);
    key(&mut ed, Code::Char('x'), Mods::NONE);
    fs::write(&path, "two\n").unwrap();
    ed.check_disk();
    key(&mut ed, Code::Char('s'), Mods::CMD);
    assert_eq!(ed.mode, Mode::Conflict { quit: false });
    assert_eq!(fs::read_to_string(&path).unwrap(), "two\n");
    fs::remove_dir_all(&dir).unwrap();
}

/// Rewritten in place with the same size and modification time (a tool
/// that keeps it, or a filesystem that counts in seconds): ⌘S reads the
/// file and asks rather than writing over the change.
#[test]
fn saving_over_a_change_with_the_same_stamp_asks() {
    let dir = scratch("same-stamp");
    let path = dir.join("a.txt");
    fs::write(&path, "aaaa\n").unwrap();
    let when = SystemTime::now() - Duration::from_secs(5);
    fs::File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
    let mut ed = open(&path);
    key(&mut ed, Code::Char('x'), Mods::NONE);
    let f = fs::File::options().write(true).open(&path).unwrap();
    std::os::unix::fs::FileExt::write_all_at(&f, b"bbbb\n", 0).unwrap();
    f.set_modified(when).unwrap();
    key(&mut ed, Code::Char('s'), Mods::CMD);
    assert_eq!(ed.mode, Mode::Conflict { quit: false });
    assert_eq!(fs::read_to_string(&path).unwrap(), "bbbb\n");
    fs::remove_dir_all(&dir).unwrap();
}

/// The file changed on disk while the buffer had changes; then the
/// changes are undone. Nothing is unsaved any more: the next look reads
/// the file as it is now.
#[test]
fn undoing_the_changes_after_the_file_changed_reloads_it() {
    let dir = scratch("undo-then-look");
    let path = dir.join("a.txt");
    fs::write(&path, "one\n").unwrap();
    let mut ed = open(&path);
    key(&mut ed, Code::Char('x'), Mods::NONE);
    fs::write(&path, "two\n").unwrap();
    aged(&path, 1);
    ed.check_disk();
    assert_eq!(ed.doc.rope.to_string(), "xone\n");
    assert_eq!(ed.disk_note, Some(DiskNote::Changed));
    key(&mut ed, Code::Char('z'), Mods::CMD);
    assert!(!ed.modified());
    // The next looks (once a second, on focus).
    ed.check_disk();
    ed.handle(Event::Focus(true), Instant::now());
    assert_eq!(ed.doc.rope.to_string(), "two\n", "note {:?}", ed.disk_note);
    assert_eq!(ed.disk_note, None);
    fs::remove_dir_all(&dir).unwrap();
}

/// The same, but the file went back to what the buffer holds: the notice
/// goes without a reload.
#[test]
fn undoing_after_the_file_went_back_clears_the_notice() {
    let dir = scratch("undo-went-back");
    let path = dir.join("a.txt");
    fs::write(&path, "one\n").unwrap();
    let mut ed = open(&path);
    key(&mut ed, Code::Char('x'), Mods::NONE);
    fs::write(&path, "two\n").unwrap();
    aged(&path, 3);
    ed.check_disk();
    assert_eq!(ed.disk_note, Some(DiskNote::Changed));
    fs::write(&path, "one\n").unwrap();
    aged(&path, 1);
    key(&mut ed, Code::Char('z'), Mods::CMD);
    ed.message = None;
    ed.check_disk();
    assert_eq!((ed.disk_note, ed.message.clone()), (None, None));
    assert_eq!(ed.doc.rope.to_string(), "one\n");
    fs::remove_dir_all(&dir).unwrap();
}

/// The file on disk changed into what the buffer, with its changes,
/// holds: nothing to tell, and ⌘S does not ask.
#[test]
fn a_file_changed_into_the_buffer_text_is_no_conflict() {
    let dir = scratch("into-buffer");
    let path = dir.join("a.txt");
    fs::write(&path, "one\n").unwrap();
    let mut ed = open(&path);
    key(&mut ed, Code::Char('x'), Mods::NONE);
    fs::write(&path, "xone\n").unwrap();
    aged(&path, 1);
    ed.check_disk();
    assert_eq!((ed.disk_note, ed.modified()), (None, false));
    // Changed again, then into the buffer's text once more: ⌘S writes.
    key(&mut ed, Code::Char('y'), Mods::NONE);
    fs::write(&path, "other\n").unwrap();
    aged(&path, 3);
    ed.check_disk();
    assert_eq!(ed.disk_note, Some(DiskNote::Changed));
    fs::write(&path, "xyone\n").unwrap();
    key(&mut ed, Code::Char('s'), Mods::CMD);
    assert_eq!(ed.mode, Mode::Edit);
    assert_eq!((ed.disk_note, ed.modified()), (None, false));
    assert_eq!(fs::read_to_string(&path).unwrap(), "xyone\n");
    fs::remove_dir_all(&dir).unwrap();
}

/// ⌘S on a file changed on disk asks (O)verwrite / (R)eload. NyX closing
/// the tab then sends ⌘W: the question becomes the closing one, so the
/// editor says it is asking and the answer closes.
#[test]
fn closing_while_the_conflict_question_is_up_is_answered() {
    for (close, answer) in [('w', 'o'), ('q', 'r')] {
        let dir = scratch(&format!("conflict-close-{close}"));
        let path = dir.join("a.txt");
        fs::write(&path, "one\n").unwrap();
        let mut ed = open(&path);
        key(&mut ed, Code::Char('x'), Mods::NONE);
        fs::write(&path, "two\n").unwrap();
        key(&mut ed, Code::Char('s'), Mods::CMD);
        assert_eq!(ed.mode, Mode::Conflict { quit: false });
        key(&mut ed, Code::Char(close), Mods::CMD);
        assert_eq!(ed.mode, Mode::Conflict { quit: true });
        assert!(ed.asking() && !ed.quit);
        key(&mut ed, Code::Char(answer), Mods::NONE);
        assert!(ed.quit);
        let want = if answer == 'o' { "xone\n" } else { "two\n" };
        assert_eq!(fs::read_to_string(&path).unwrap(), want);
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// ⌘W on a modified buffer, whatever the bottom line is doing: the editor
/// quits or asks, never ignores it.
#[test]
fn closing_from_every_mode_quits_or_asks() {
    let dir = scratch("close-modes");
    let path = dir.join("a.txt");
    fs::write(&path, "one\n").unwrap();
    type Setup = fn(&mut Editor);
    let setups: [(&str, Setup); 6] = [
        ("edit", |_| {}),
        ("find", |ed| key(ed, Code::Char('f'), Mods::CMD)),
        ("go to", |ed| key(ed, Code::Char('l'), Mods::CMD)),
        ("go to, Ctrl", |ed| key(ed, Code::Char('g'), Mods::CTRL)),
        ("close", |ed| key(ed, Code::Char('w'), Mods::CMD)),
        ("conflict", |ed| {
            fs::write(&ed.doc.path, "two\n").unwrap();
            key(ed, Code::Char('s'), Mods::CMD);
        }),
    ];
    for (name, setup) in setups {
        for mods in [Mods::CMD, Mods::CTRL] {
            fs::write(&path, "one\n").unwrap();
            let mut ed = open(&path);
            key(&mut ed, Code::Char('x'), Mods::NONE);
            setup(&mut ed);
            key(&mut ed, Code::Char('w'), mods);
            assert!(ed.quit || ed.asking(), "{name} {mods:?}: neither quits nor asks (mode {:?})", ed.mode);
        }
    }
    fs::remove_dir_all(&dir).unwrap();
}

/// A generated file (a bundle a watcher rebuilds, with a build stamp at
/// the top and a hash at the bottom) open while it is rebuilt: every
/// reload is an undo step holding the whole old and new text; the history
/// keeps to its budget, dropping the oldest steps.
#[test]
fn reloading_a_regenerated_file_keeps_undo_history_bounded() {
    let dir = scratch("regenerated");
    let path = dir.join("bundle.js");
    let body: String = "var a = function(){ return 1; };\n".repeat(10_000_000 / 34);
    fs::write(&path, format!("// built 0\n{body}// hash 0\n")).unwrap();
    let mut ed = open(&path);
    let step = 2 * (body.len() + 20);
    for i in 1..=20 {
        fs::write(&path, format!("// built {i}\n{body}// hash {i}\n")).unwrap();
        aged(&path, 1);
        ed.check_disk();
        assert_eq!(ed.message.as_ref().map(|m| m.0.as_str()), Some("Reloaded"));
        assert!(ed.history_bytes() <= UNDO_BUDGET, "reload {i}: {} bytes of history", ed.history_bytes());
        assert!(!ed.modified());
    }
    assert!(ed.history_bytes() >= step, "the newest reload stays undoable");
    // Undo as far as it goes: the text is then not the file, so unsaved.
    for _ in 0..30 {
        key(&mut ed, Code::Char('z'), Mods::CMD);
    }
    assert!(ed.modified());
    assert_ne!(ed.doc.rope.to_string(), format!("// built 0\n{body}// hash 0\n"));
    // Redo back to the end: the file as it is.
    for _ in 0..30 {
        key(&mut ed, Code::Char('z'), Mods::CMD | Mods::SHIFT);
    }
    assert!(!ed.modified());
    fs::remove_dir_all(&dir).unwrap();
}

/// One step larger than the budget clears the history before it but
/// stays itself; the text as saved is never reached through undo once the
/// step that made it is gone.
#[test]
fn a_step_over_the_budget_drops_older_history() {
    let mut ed = Editor::new(Doc::from_bytes("a.txt".into(), b"start\n".to_vec()).unwrap(), Options::default());
    ed.resize(60, 12);
    key(&mut ed, Code::Char('a'), Mods::NONE);
    let big = "x".repeat(UNDO_BUDGET + 1);
    ed.handle(Event::Paste(big.clone()), Instant::now());
    assert!(ed.history_bytes() > UNDO_BUDGET);
    key(&mut ed, Code::Char('z'), Mods::CMD);
    assert_eq!(ed.doc.rope.to_string(), "astart\n", "the paste is undone");
    key(&mut ed, Code::Char('z'), Mods::CMD);
    assert_eq!(ed.doc.rope.to_string(), "astart\n", "the typing before it is gone");
    assert!(ed.modified(), "the text as opened can no longer be reached");
    // Another edit drops the big step from the redo side.
    key(&mut ed, Code::Char('b'), Mods::NONE);
    assert!(ed.history_bytes() < 1024);
}

/// `Doc::open` refuses a file over `MAX_SIZE` without reading it all; a
/// file open in the editor that grows past it (a log being written) is not
/// read either, but found changed and too large.
#[test]
fn a_file_grown_past_the_limit_is_not_read_whole() {
    use nyx_edit::doc::{Disk, MAX_SIZE};
    let dir = scratch("grown");
    let path = dir.join("app.log");
    fs::write(&path, "started\n").unwrap();
    let mut doc = Doc::open(&path).unwrap();
    // Sparse: no disk space taken.
    fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(MAX_SIZE + 1).unwrap();
    let found = doc.disk(false);
    assert_eq!(found, Some(Disk::TooBig(MAX_SIZE + 1)));

    // In the editor: a buffer without changes says it cannot reload, once;
    // ⌘S asks before writing over the larger file.
    fs::write(&path, "started\n").unwrap();
    aged(&path, 5);
    let mut ed = open(&path);
    fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(MAX_SIZE + 1).unwrap();
    aged(&path, 5);
    ed.check_disk();
    assert_eq!(ed.disk_note, Some(DiskNote::Changed));
    let msg = ed.message.take().map(|m| m.0).unwrap_or_default();
    assert_eq!(msg, "Cannot reload: too large to open (513 MB; the editor opens files up to 512 MB)");
    ed.check_disk();
    assert_eq!(ed.message, None);
    key(&mut ed, Code::Char('x'), Mods::NONE);
    key(&mut ed, Code::Char('s'), Mods::CMD);
    assert_eq!(ed.mode, Mode::Conflict { quit: false });
    assert_eq!(fs::metadata(&path).unwrap().len(), MAX_SIZE + 1);
    fs::remove_dir_all(&dir).unwrap();
}

/// A file without unsaved changes in the buffer turns into one the editor
/// cannot read (invalid UTF-8, a NUL): the reload fails once, with its
/// message, and the file is not read, hashed and decoded again at every
/// look (each second) while it stays so; a change after that is read.
#[test]
fn a_file_that_cannot_be_reloaded_is_not_read_again_at_every_look() {
    for bad in [&b"caf\xe9\n"[..], b"\x7fELF\0\0\0binary"] {
        let dir = scratch("unreadable");
        let path = dir.join("data.txt");
        fs::write(&path, "text\n").unwrap();
        aged(&path, 5);
        let mut ed = open(&path);
        fs::write(&path, bad).unwrap();
        aged(&path, 5);
        ed.check_disk();
        assert_eq!(ed.disk_note, Some(DiskNote::Changed));
        assert!(ed.message.as_ref().is_some_and(|m| m.0.starts_with("Cannot reload")), "{:?}", ed.message);
        ed.message = None;
        // The next looks, the file as it was.
        ed.check_disk();
        ed.handle(Event::Focus(true), Instant::now());
        assert_eq!(ed.message, None, "the unchanged file was read and decoded again");
        // Edits made and undone: still not read again.
        key(&mut ed, Code::Char('x'), Mods::NONE);
        key(&mut ed, Code::Char('z'), Mods::CMD);
        ed.message = None;
        ed.check_disk();
        assert_eq!(ed.message, None);
        // Text again: read and reloaded.
        fs::write(&path, "fixed\n").unwrap();
        aged(&path, 4);
        ed.check_disk();
        assert_eq!(ed.doc.rope.to_string(), "fixed\n");
        assert_eq!(ed.disk_note, None);
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// Undoing a reload brings back the old line ending and byte order mark
/// with the old text; redo the new ones.
#[test]
fn undoing_a_reload_brings_back_the_line_ending_and_bom() {
    use nyx_edit::doc::LineEnding;
    let dir = scratch("undo-format");
    let path = dir.join("a.txt");
    fs::write(&path, "one\ntwo\n").unwrap();
    let mut ed = open(&path);
    fs::write(&path, "\u{FEFF}one\r\nTWO\r\n").unwrap();
    aged(&path, 1);
    ed.check_disk();
    assert_eq!((ed.doc.ending, ed.doc.bom), (LineEnding::Crlf, true));
    key(&mut ed, Code::Char('z'), Mods::CMD);
    assert_eq!(ed.doc.encode(), b"one\ntwo\n");
    key(&mut ed, Code::Char('z'), Mods::CMD | Mods::SHIFT);
    assert_eq!(ed.doc.encode(), "\u{FEFF}one\r\nTWO\r\n".as_bytes());
    assert!(!ed.modified());
    // Only the line ending changes: still a step to undo.
    fs::write(&path, "\u{FEFF}one\nTWO\n").unwrap();
    aged(&path, 1);
    ed.check_disk();
    assert_eq!(ed.doc.ending, LineEnding::Lf);
    key(&mut ed, Code::Char('z'), Mods::CMD);
    assert_eq!(ed.doc.encode(), "\u{FEFF}one\r\nTWO\r\n".as_bytes());
    assert!(ed.modified());
    fs::remove_dir_all(&dir).unwrap();
}

/// A save that deletes the file and then creates it again is not shown as
/// a deletion; a file that stays gone is, a moment later.
#[test]
fn a_file_deleted_and_created_again_is_not_shown_as_deleted() {
    let dir = scratch("recreated");
    let path = dir.join("a.txt");
    fs::write(&path, "one\n").unwrap();
    aged(&path, 5);
    let mut ed = open(&path);
    fs::remove_file(&path).unwrap();
    ed.check_disk();
    assert_eq!(ed.disk_note, None, "a file just gone may come back");
    fs::write(&path, "one\n").unwrap();
    aged(&path, 1);
    ed.check_disk();
    assert_eq!(ed.disk_note, None);
    fs::remove_file(&path).unwrap();
    ed.check_disk();
    std::thread::sleep(nyx_edit::doc::SETTLE + Duration::from_millis(50));
    ed.check_disk();
    assert_eq!(ed.disk_note, Some(DiskNote::Deleted));
    fs::remove_dir_all(&dir).unwrap();
}
