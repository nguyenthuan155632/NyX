//! Editing and saving cases that once went wrong: comments after Unicode
//! blanks, grapheme clusters, drags across edits, and the ways a save can
//! hurt the file it writes.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Options};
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
    // character of its line (shown as ^M), which End goes past.
    let bytes = b"a\r\nb\nc\nd\n";
    let dir = scratch("cr");
    let path = dir.join("f.txt");
    fs::write(&path, bytes).unwrap();
    let doc = Doc::open(&path).unwrap();
    assert_eq!(doc.ending, nyx_edit::doc::LineEnding::Lf);
    let mut ed = Editor::new(doc, Options::default());
    key(&mut ed, Code::End, Mods::NONE);
    assert_eq!(ed.sel.head, 2);
    key(&mut ed, Code::Backspace, Mods::NONE);
    assert_eq!(text(&ed), "a\nb\nc\nd\n");
    key(&mut ed, Code::Char('z'), Mods::CMD);
    assert!(ed.save());
    let back = fs::read(&path).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(back, bytes);
}
