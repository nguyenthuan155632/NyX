//! Editing and saving cases that once went wrong: comments after Unicode
//! blanks, grapheme clusters, drags across edits, and the ways a save can
//! hurt the file it writes.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use nyx_edit::doc::Doc;
use nyx_edit::editor::{DiskNote, Editor, Mode, Options};
use nyx_edit::input::{Code, Event, Key, Mods, Mouse, MouseKind};

fn editor(name: &str, text: &str) -> Editor {
    let doc = Doc::from_bytes(name.into(), text.as_bytes().to_vec()).unwrap();
    let mut ed = Editor::new(doc, Options::default());
    ed.resize(80, 24);
    ed
}

fn text(ed: &Editor) -> String {
    ed.doc.rope.to_string()
}

fn key(ed: &mut Editor, code: Code, mods: Mods) {
    ed.handle(Event::Key(Key::new(code, mods)), Instant::now());
}

fn typed(ed: &mut Editor, s: &str) {
    for c in s.chars() {
        key(ed, Code::Char(c), Mods::NONE);
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nyx-core-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

// ---- Comment toggling with Unicode whitespace before the comment ----------

// Indentation is spaces and tabs only: a line that starts with another
// blank (U+3000, NBSP) is text, and gets commented out as it is.

#[test]
fn comment_toggle_treats_an_ideographic_space_as_text() {
    let mut ed = editor("a.rs", "\u{3000}// x\n");
    key(&mut ed, Code::Char('/'), Mods::CMD);
    assert_eq!(text(&ed), "// \u{3000}// x\n");
    key(&mut ed, Code::Char('/'), Mods::CMD);
    assert_eq!(text(&ed), "\u{3000}// x\n");
}

#[test]
fn comment_toggle_treats_a_no_break_space_as_text() {
    let mut ed = editor("a.rs", "\u{A0}//x\n");
    key(&mut ed, Code::Char('/'), Mods::CMD);
    assert_eq!(text(&ed), "// \u{A0}//x\n");
}

#[test]
fn block_comment_toggle_treats_an_ideographic_space_as_text() {
    // CSS has only block comments; "/*" is 2 bytes, U+3000 is 3.
    let mut ed = editor("a.css", "\u{3000}/* a {} */\n");
    key(&mut ed, Code::Char('/'), Mods::CMD);
    assert_eq!(text(&ed), "/* \u{3000}/* a {} */ */\n");
}

// ---- Word movement stops inside a grapheme cluster -------------------------

#[test]
fn option_right_keeps_a_combining_mark_with_its_letter() {
    // "café" with a decomposed é, then a word.
    let mut ed = editor("a.txt", "cafe\u{301} bar");
    key(&mut ed, Code::Right, Mods::ALT);
    assert_eq!(ed.sel.head, 5);
    typed(&mut ed, "!");
    assert_eq!(text(&ed), "cafe\u{301}! bar");
    key(&mut ed, Code::Left, Mods::ALT);
    assert_eq!(ed.sel.head, 0);
}

#[test]
fn option_backspace_deletes_a_word_with_its_accents() {
    let mut ed = editor("a.txt", "x cafe\u{301}");
    key(&mut ed, Code::End, Mods::NONE);
    key(&mut ed, Code::Backspace, Mods::ALT);
    assert_eq!(text(&ed), "x ");
    let mut ed = editor("a.txt", "e\u{301}te\u{301} y");
    key(&mut ed, Code::Delete, Mods::ALT);
    assert_eq!(text(&ed), " y");
}

#[test]
fn option_right_crosses_a_devanagari_word() {
    // "नमस्ते" is one word; the virama (U+094D) is not alphanumeric.
    let s = "नमस्ते दुनिया";
    let mut ed = editor("a.txt", s);
    key(&mut ed, Code::Right, Mods::ALT);
    assert_eq!(ed.sel.head, "नमस्ते".chars().count());
}

#[test]
fn double_click_selects_a_decomposed_word_with_its_accent() {
    let mut ed = editor("a.txt", "cafe\u{301} bar\n");
    let gutter = ed.gutter();
    let now = Instant::now();
    let press = Mouse { kind: MouseKind::Press, button: 0, col: gutter + 1, row: 1, mods: Mods::NONE };
    let release = Mouse { kind: MouseKind::Release, ..press };
    ed.handle(Event::Mouse(press), now);
    ed.handle(Event::Mouse(release), now);
    ed.handle(Event::Mouse(press), now);
    assert_eq!(ed.sel.anchor.min(ed.sel.head)..ed.sel.anchor.max(ed.sel.head), 0..5);
}

// ---- A paste that changes nothing --------------------------------------------

#[test]
fn an_empty_paste_changes_nothing() {
    let mut ed = editor("a.txt", "abc\n");
    ed.handle(Event::Paste(String::new()), Instant::now());
    assert_eq!(text(&ed), "abc\n");
    assert!(!ed.modified());
    key(&mut ed, Code::Char('z'), Mods::CMD);
    assert_eq!(ed.message.as_ref().map(|m| m.0.as_str()), Some("Nothing to undo"));
}

// ---- Tab with one whole line selected ----------------------------------------

#[test]
fn tab_indents_a_whole_selected_line() {
    let mut ed = editor("a.rs", "fn a() {\nx();\n}\n");
    // Select line 2 with its line break, as a triple-click or Shift+Down does.
    key(&mut ed, Code::Down, Mods::NONE);
    key(&mut ed, Code::Down, Mods::SHIFT);
    assert_eq!(ed.sel.anchor..ed.sel.head, 9..14);
    key(&mut ed, Code::Tab, Mods::NONE);
    assert_eq!(text(&ed), "fn a() {\n    x();\n}\n");
    // The line stays selected, with its line break.
    assert_eq!(ed.sel.anchor..ed.sel.head, 9..18);
}

// ---- Saving ----------------------------------------------------------------

#[test]
fn save_through_a_dangling_symlink_creates_its_target() {
    let dir = scratch("dangling");
    let real = dir.join("real.txt"); // does not exist yet
    let link = dir.join("link.txt");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let mut doc = Doc::open(&link).unwrap();
    doc.rope.insert(0, "hello\n");
    doc.save().unwrap();
    let still_link = fs::symlink_metadata(&link).unwrap().file_type().is_symlink();
    let real_written = fs::read_to_string(&real).ok();
    fs::remove_dir_all(&dir).unwrap();
    assert!(still_link, "the symlink was replaced by a regular file");
    assert_eq!(real_written.as_deref(), Some("hello\n"));
}

#[test]
fn save_follows_a_chain_of_relative_links_to_a_new_file() {
    let dir = scratch("chain");
    fs::create_dir(dir.join("sub")).unwrap();
    std::os::unix::fs::symlink("sub/b", dir.join("a")).unwrap();
    std::os::unix::fs::symlink("real.txt", dir.join("sub/b")).unwrap();
    let mut doc = Doc::open(&dir.join("a")).unwrap();
    doc.rope.insert(0, "x");
    doc.save().unwrap();
    let real = fs::read_to_string(dir.join("sub/real.txt")).ok();
    let links = ["a", "sub/b"].map(|l| fs::symlink_metadata(dir.join(l)).unwrap().file_type().is_symlink());
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(real.as_deref(), Some("x"));
    assert_eq!(links, [true, true]);
}

#[test]
fn save_leaves_a_file_with_its_temporary_name_alone() {
    let dir = scratch("tmpname");
    let path = dir.join("f.txt");
    fs::write(&path, "old\n").unwrap();
    // A file that happens to have the temporary file's name.
    let other = dir.join(format!(".f.txt.nyx-{}.tmp", std::process::id()));
    fs::write(&other, "someone else's\n").unwrap();
    let mut doc = Doc::open(&path).unwrap();
    doc.rope.insert(0, "new ");
    let saved = doc.save();
    let other_kept = other.exists();
    let content = fs::read_to_string(&path).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert!(saved.is_ok(), "save failed: {saved:?}");
    assert_eq!(content, "new old\n");
    assert!(other_kept, "save removed a file it did not create");
}

// ---- A drag that outlives an edit ------------------------------------------

#[test]
fn a_drag_ends_when_the_text_changes_under_it() {
    let mut ed = editor("a.txt", "hello world\n");
    let g = ed.gutter();
    let now = Instant::now();
    // Press (no release yet), then the text shrinks under the held button.
    ed.handle(Event::Mouse(Mouse { kind: MouseKind::Press, button: 0, col: g + 8, row: 1, mods: Mods::NONE }), now);
    key(&mut ed, Code::Char('a'), Mods::CMD);
    key(&mut ed, Code::Backspace, Mods::NONE);
    ed.handle(Event::Mouse(Mouse { kind: MouseKind::Drag, button: 0, col: g + 2, row: 1, mods: Mods::NONE }), now);
    assert_eq!(ed.sel.anchor..ed.sel.head, 0..0);
    typed(&mut ed, "x");
    assert_eq!(text(&ed), "x");
}

// ---- Saving in place when the directory cannot take a new file -------------

#[test]
fn saves_a_writable_file_in_a_read_only_directory_in_place() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("rodir");
    let path = dir.join("f.txt");
    fs::write(&path, "old\n").unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    let mut doc = Doc::open(&path).unwrap();
    doc.rope.insert(0, "new ");
    let saved = doc.save();
    let content = fs::read_to_string(&path).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert!(saved.is_ok(), "the file is writable, yet: {saved:?}");
    assert_eq!(content, "new old\n");
}

#[test]
fn save_refuses_a_read_only_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("rofile");
    let path = dir.join("f.txt");
    fs::write(&path, "old\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
    let mut doc = Doc::open(&path).unwrap();
    doc.rope.insert(0, "new ");
    let saved = doc.save();
    let content = fs::read_to_string(&path).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    let err = saved.expect_err("a read-only file was replaced");
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(err.to_string().contains("permission"), "{err}");
    assert_eq!(content, "old\n");
}

#[test]
fn save_keeps_hard_links() {
    let dir = scratch("hardlink");
    let path = dir.join("f.txt");
    let other = dir.join("g.txt");
    fs::write(&path, "old\n").unwrap();
    fs::hard_link(&path, &other).unwrap();
    let mut doc = Doc::open(&path).unwrap();
    doc.rope.insert(0, "new ");
    doc.save().unwrap();
    // Shorter text leaves nothing of the old behind.
    doc.rope = "n\n".into();
    let via_other_first = fs::read_to_string(&other).unwrap();
    doc.save().unwrap();
    let via_other = fs::read_to_string(&other).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(via_other_first, "new old\n", "the other name of the file still has the old text");
    assert_eq!(via_other, "n\n");
}

#[test]
fn save_keeps_extended_attributes() {
    let dir = scratch("xattr");
    let path = dir.join("f.txt");
    fs::write(&path, "old\n").unwrap();
    let st = std::process::Command::new("xattr").args(["-w", "com.example.tag", "kept"]).arg(&path).status().unwrap();
    assert!(st.success());
    let mut doc = Doc::open(&path).unwrap();
    doc.rope.insert(0, "new ");
    doc.save().unwrap();
    let out = std::process::Command::new("xattr").args(["-p", "com.example.tag"]).arg(&path).output().unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "kept", "extended attribute lost");
}

// ---- Comment toggling mistakes a line for a comment -------------------------

#[test]
fn a_css_line_with_code_between_two_comments_is_not_a_comment() {
    let mut ed = editor("a.css", "/* a */ b { } /* c */\n");
    key(&mut ed, Code::Char('/'), Mods::CMD);
    assert_eq!(text(&ed), "/* /* a */ b { } /* c */ */\n");
    // A real commented-out line still comes back.
    let mut ed = editor("a.css", "/* b { } */\n");
    key(&mut ed, Code::Char('/'), Mods::CMD);
    assert_eq!(text(&ed), "b { }\n");
}

#[test]
fn batch_comments_are_the_word_rem_in_any_case() {
    // "REMOVE" starts with "REM" but is not a comment.
    let mut ed = editor("a.bat", "REMOVE x\n");
    key(&mut ed, Code::Char('/'), Mods::CMD);
    assert_eq!(text(&ed), "REM REMOVE x\n");
    key(&mut ed, Code::Char('/'), Mods::CMD);
    assert_eq!(text(&ed), "REMOVE x\n");
    let mut ed = editor("a.bat", "rem x\nREM\n");
    key(&mut ed, Code::Char('a'), Mods::CMD);
    key(&mut ed, Code::Char('/'), Mods::CMD);
    assert_eq!(text(&ed), "x\n\n");
}

// ---- Opening what is not a regular file ----------------------------------------

#[test]
fn open_refuses_a_fifo_and_a_directory() {
    let dir = scratch("fifo");
    let fifo = dir.join("pipe");
    let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o644) }, 0);
    let fifo_err = Doc::open(&fifo).err().map(|e| e.to_string());
    let dir_err = Doc::open(&dir).err().map(|e| e.to_string());
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(fifo_err.as_deref(), Some("not a regular file"));
    assert_eq!(dir_err.as_deref(), Some("is a directory"));
}

// ---- A stray CR in a file with LF line endings ----------------------------------

#[test]
fn a_stray_carriage_return_is_text_and_kept() {
    // Mostly LF: the file is LF, and a CR before one line break is a
    // character of its line (shown as ^M). End stops before it, as part of
    // the line break; Right steps over it.
    let bytes = b"a\r\nb\nc\nd\n";
    let dir = scratch("cr");
    let path = dir.join("f.txt");
    fs::write(&path, bytes).unwrap();
    let doc = Doc::open(&path).unwrap();
    assert_eq!(doc.ending, nyx_edit::doc::LineEnding::Lf);
    let mut ed = Editor::new(doc, Options::default());
    key(&mut ed, Code::End, Mods::NONE);
    assert_eq!(ed.sel.head, 1);
    key(&mut ed, Code::Right, Mods::NONE);
    assert_eq!(ed.sel.head, 2);
    key(&mut ed, Code::Backspace, Mods::NONE);
    assert_eq!(text(&ed), "a\nb\nc\nd\n");
    key(&mut ed, Code::Char('z'), Mods::CMD);
    assert!(ed.save());
    let back = fs::read(&path).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(back, bytes);
}

// ---- The file changed on disk ------------------------------------------------

/// Writes `path` as another program does, a while ago: a look acts on a
/// change only once the file has stayed as it is for a moment.
fn written(path: &std::path::Path, bytes: impl AsRef<[u8]>) {
    aged(path, 2);
    fs::write(path, bytes).unwrap();
    aged(path, 2);
}

/// Sets the file's modification time `secs` seconds back.
fn aged(path: &std::path::Path, secs: u64) {
    if let Ok(f) = fs::File::options().write(true).open(path) {
        f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(secs)).unwrap();
    }
}

fn opened(path: &std::path::Path) -> Editor {
    let mut ed = Editor::new(Doc::open(path).unwrap(), Options::default());
    ed.resize(80, 24);
    ed
}

fn message(ed: &Editor) -> Option<&str> {
    ed.message.as_ref().map(|m| m.0.as_str())
}

#[test]
fn a_clean_buffer_reloads_silently_keeping_the_cursor() {
    let dir = scratch("reload-clean");
    let path = dir.join("a.rs");
    written(&path, "one\ntwo\nthree\n");
    let mut ed = opened(&path);
    ed.go_to(2, Some(3));
    ed.check_disk();
    assert_eq!(message(&ed), None, "nothing changed yet");
    written(&path, "zero\none\nTWO!\nthree\n");
    ed.check_disk();
    assert_eq!(text(&ed), "zero\none\nTWO!\nthree\n");
    assert_eq!(message(&ed), Some("Reloaded"));
    assert_eq!(ed.disk_note, None);
    assert!(!ed.modified());
    // Same line and column.
    assert_eq!(ed.sel.head, ed.doc.rope.line_to_char(1) + 2);
    // Undo gives back what was there, which is then unsaved.
    key(&mut ed, Code::Char('z'), Mods::CMD);
    assert_eq!(text(&ed), "one\ntwo\nthree\n");
    assert!(ed.modified());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_buffer_with_changes_gets_a_notice_and_save_asks() {
    let dir = scratch("reload-dirty");
    let path = dir.join("a.txt");
    written(&path, "mine\n");
    let mut ed = opened(&path);
    typed(&mut ed, "x");
    written(&path, "theirs, longer\n");
    ed.check_disk();
    assert_eq!(text(&ed), "xmine\n", "the buffer is left alone");
    assert_eq!(ed.disk_note, Some(DiskNote::Changed));
    // Looking again finds nothing new; the notice stays through keys.
    ed.check_disk();
    key(&mut ed, Code::Right, Mods::NONE);
    assert_eq!(ed.disk_note, Some(DiskNote::Changed));
    // Cmd+S asks; Esc cancels and writes nothing.
    key(&mut ed, Code::Char('s'), Mods::CMD);
    assert_eq!(ed.mode, Mode::Conflict { quit: false });
    key(&mut ed, Code::Esc, Mods::NONE);
    assert_eq!(ed.mode, Mode::Edit);
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs, longer\n");
    // O overwrites.
    key(&mut ed, Code::Char('s'), Mods::CMD);
    key(&mut ed, Code::Char('o'), Mods::NONE);
    assert_eq!(fs::read_to_string(&path).unwrap(), "xmine\n");
    assert_eq!((ed.disk_note, ed.modified()), (None, false));
    // R reloads and loses the changes.
    typed(&mut ed, "y");
    written(&path, "theirs again\n");
    key(&mut ed, Code::Char('s'), Mods::CMD);
    assert_eq!(ed.mode, Mode::Conflict { quit: false });
    key(&mut ed, Code::Char('r'), Mods::NONE);
    assert_eq!(text(&ed), "theirs again\n");
    assert_eq!((ed.disk_note, ed.modified(), ed.mode.clone()), (None, false, Mode::Edit));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn closing_over_a_changed_file_asks_then_quits() {
    let dir = scratch("reload-close");
    let path = dir.join("a.txt");
    written(&path, "mine\n");
    let mut ed = opened(&path);
    typed(&mut ed, "x");
    written(&path, "theirs, longer\n");
    key(&mut ed, Code::Char('w'), Mods::CMD);
    assert_eq!(ed.mode, Mode::Close);
    key(&mut ed, Code::Enter, Mods::NONE);
    assert_eq!(ed.mode, Mode::Conflict { quit: true });
    assert!(ed.asking() && !ed.quit);
    key(&mut ed, Code::Char('o'), Mods::NONE);
    assert!(ed.quit);
    assert_eq!(fs::read_to_string(&path).unwrap(), "xmine\n");
    fs::remove_dir_all(dir).unwrap();
}

/// Looks at the disk once the file has been gone for longer than a save
/// that deletes and creates it again takes.
fn gone_a_while(ed: &mut Editor) {
    ed.check_disk();
    std::thread::sleep(nyx_edit::doc::SETTLE + std::time::Duration::from_millis(50));
    ed.check_disk();
}

#[test]
fn a_deleted_file_is_kept_and_saved_again() {
    let dir = scratch("reload-deleted");
    let path = dir.join("a.txt");
    written(&path, "keep me\n");
    let mut ed = opened(&path);
    fs::remove_file(&path).unwrap();
    gone_a_while(&mut ed);
    assert_eq!(ed.disk_note, Some(DiskNote::Deleted));
    assert_eq!(text(&ed), "keep me\n");
    assert!(ed.modified(), "closing asks, so the text is not lost");
    assert!(ed.save());
    assert_eq!(fs::read_to_string(&path).unwrap(), "keep me\n");
    assert_eq!((ed.disk_note, ed.modified()), (None, false));
    // Put back by someone else as it was: the notice goes.
    fs::remove_file(&path).unwrap();
    gone_a_while(&mut ed);
    assert_eq!(ed.disk_note, Some(DiskNote::Deleted));
    written(&path, "keep me\n");
    ed.message = None;
    ed.check_disk();
    assert_eq!((ed.disk_note, ed.modified(), message(&ed)), (None, false, None));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn our_own_saves_are_not_changes_on_disk() {
    let dir = scratch("reload-own");
    let path = dir.join("a.txt");
    written(&path, "a\n");
    // Atomic: the file is replaced, a new inode.
    let mut ed = opened(&path);
    typed(&mut ed, "x");
    assert!(ed.save());
    ed.message = None;
    ed.check_disk();
    assert_eq!((message(&ed), ed.disk_note), (None, None));
    typed(&mut ed, "y");
    assert!(ed.save());
    key(&mut ed, Code::Char('s'), Mods::CMD);
    assert_eq!(ed.mode, Mode::Edit);
    // In place: a file with another hard link.
    let other = dir.join("b.txt");
    fs::hard_link(&path, &other).unwrap();
    let mut ed = opened(&path);
    typed(&mut ed, "z");
    assert!(ed.save());
    assert_eq!(fs::read_to_string(&other).unwrap(), "zxya\n");
    ed.message = None;
    ed.check_disk();
    typed(&mut ed, "w");
    assert!(ed.save(), "no question after our own in-place save");
    assert_eq!((ed.disk_note, ed.mode.clone()), (None, Mode::Edit));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_touch_with_the_same_bytes_does_not_reload() {
    let dir = scratch("reload-touch");
    let path = dir.join("a.txt");
    written(&path, "same\n");
    let mut ed = opened(&path);
    key(&mut ed, Code::Char('z'), Mods::CMD); // "Nothing to undo", then cleared
    ed.message = None;
    // Written again with the same bytes, as a formatter with nothing to do.
    std::thread::sleep(std::time::Duration::from_millis(5));
    written(&path, "same\n");
    let f = fs::File::options().write(true).open(&path).unwrap();
    f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(5)).unwrap();
    ed.check_disk();
    assert_eq!((message(&ed), ed.disk_note), (None, None));
    // With changes too: no notice.
    typed(&mut ed, "x");
    written(&path, "same\n");
    f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(9)).unwrap();
    ed.check_disk();
    assert_eq!(ed.disk_note, None);
    assert!(ed.save());
    assert_eq!(ed.mode, Mode::Edit);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_new_file_made_elsewhere_is_read_in() {
    let dir = scratch("reload-new");
    let path = dir.join("new.txt");
    let mut ed = opened(&path);
    ed.check_disk();
    assert_eq!(message(&ed), None);
    written(&path, "made by someone else\n");
    ed.check_disk();
    assert_eq!(text(&ed), "made by someone else\n");
    assert!(!ed.doc.new_file);
    fs::remove_dir_all(dir).unwrap();
}

/// With long lines wrapped, the cursor reported for the session is still
/// the text's line and column, not the row on screen.
#[test]
fn the_reported_position_is_the_text_one_when_wrapped() {
    let doc = Doc::from_bytes("a.md".into(), format!("{}\nend\n", "word ".repeat(40)).into_bytes()).unwrap();
    let mut ed = Editor::new(doc, Options { wrap: Some(true), ..Options::default() });
    ed.resize(30, 10);
    assert!(ed.wrap);
    key(&mut ed, Code::Down, Mods::NONE);
    let (line, col) = nyx_edit::tty::position(&ed);
    assert_eq!(line, 1, "a row down a wrapped line stays on line 1");
    assert!(col > 1, "{col}");
    // Far into the line, rows below its first: still line 1.
    ed.go_to(1, Some(150));
    assert_eq!(nyx_edit::tty::position(&ed), (1, 150));
    ed.go_to(2, Some(2));
    assert_eq!(nyx_edit::tty::position(&ed), (2, 2));
}
