use super::*;
use crate::gitpanel::branches::tests::{dialog_words, git, real_repo};
use crate::gitpanel::{Panel, Section};
use crate::ui::Hit;
use nyx_git::FileStatus;
use std::path::Path;
use std::time::Instant;

const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };
const SHIFT: Mods = Mods { shift: true, ..NONE };
const CMD: Mods = Mods { cmd: true, ..NONE };

fn change(path: &str, status: FileStatus) -> FileChange {
    FileChange { path: path.into(), orig_path: None, status, lines: None, binary: false, conflicted: false, submodule: false }
}

fn words(spans: &[Span]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

/// A repository with a file staged and changed again, a changed one and a new one.
fn repo(name: &str) -> (PathBuf, PathBuf) {
    let (top, _origin, work) = real_repo(name);
    write(&work, "both.txt", "committed\n");
    write(&work, "old.txt", "committed\n");
    git(&work, &["add", "."]);
    git(&work, &["commit", "--quiet", "-m", "Files"]);
    write(&work, "both.txt", "staged\n");
    git(&work, &["add", "both.txt"]);
    write(&work, "both.txt", "edited\n");
    write(&work, "old.txt", "edited\n");
    write(&work, "new.txt", "new\n");
    (top, work)
}

fn write(work: &Path, name: &str, text: &str) {
    std::fs::write(work.join(name), text).unwrap();
}

fn read(work: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(work.join(name)).ok()
}

fn open(work: &Path) -> Panel {
    let mut p = Panel::default();
    p.set_window(1440.0, 900.0);
    p.toggle();
    p.follow(Some(work), None);
    p.go(Section::Overview);
    p.run_jobs();
    p
}

fn banner(p: &Panel) -> Option<BannerView> {
    p.view(1.0).screen.banner
}

/// Click the row of the file of `group` named `name`, which selects it; its row.
fn select(p: &mut Panel, group: Group, name: &str) -> usize {
    let st = p.env.git.status.clone().unwrap();
    let row = items(&st, false).iter().position(|item| matches!(item, Item::File(g, i) if *g == group && files(&st, *g)[*i].path == Path::new(name)));
    press(p, Hit::GitRow(row.unwrap()));
    assert_eq!(p.stacks[0].depth(), 1, "still the list");
    row.unwrap()
}

fn press(p: &mut Panel, hit: Hit) {
    p.press(hit, Instant::now());
}

#[test]
fn the_dialog_says_what_becomes_of_the_files() {
    let (old, both, new) = (change("old.txt", FileStatus::Modified), change("both.txt", FileStatus::Modified), change("a b.txt", FileStatus::Untracked));
    let staged = [both.clone()];
    let of = |going: &[Going], left: &[String]| {
        let d = dialog(going, &staged, left);
        (words(&d.title), words(&d.text))
    };
    assert_eq!(of(&[(&old, Discard::Restore)], &[]), ("Discard the changes of old.txt?".into(), "1 file goes back to the last commit. Kept for 14 days: Undo has it back.".into()));
    assert_eq!(of(&[(&both, Discard::Restore)], &[]).1, "1 file goes back to what is staged of it. Kept for 14 days: Undo has it back.");
    assert_eq!(of(&[(&new, Discard::Remove)], &[]), ("Remove a b.txt?".into(), "1 new file is removed. Kept for 14 days: Undo has it back.".into()));
    let all = [(&old, Discard::Restore), (&both, Discard::Restore), (&new, Discard::Remove)];
    let (title, text) = of(&all, &["sub is a submodule".into(), "x has conflicts".into()]);
    assert_eq!(title, "Discard 3 changes?");
    assert_eq!(
        text,
        "old.txt, both.txt, a b.txt. 1 file goes back to the last commit; 1 file goes back to what is staged of it; 1 new file is removed. \
         Kept for 14 days: Undo has it back. Not discarded: sub is a submodule, and 1 more."
    );
    let many: Vec<FileChange> = (0..11).map(|i| change(&format!("{i}"), FileStatus::Untracked)).collect();
    let many: Vec<Going> = many.iter().map(|file| (file, Discard::Remove)).collect();
    assert!(of(&many, &[]).1.starts_with("0, 1, 2, 3, 4, 5, 6, 7 and 3 more. 11 new files are removed."));
}

#[test]
fn a_file_is_discarded_once_it_is_confirmed_and_had_back() {
    let (top, work) = repo("ov-discard");
    let mut p = open(&work);
    select(&mut p, Group::Unstaged, "both.txt");
    // Return is Cancel.
    p.key(&Key::Backspace, NONE);
    assert_eq!(dialog_words(&p).0, "Discard the changes of both.txt?");
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert!(p.view(1.0).dialog.is_none());
    assert_eq!(read(&work, "both.txt").as_deref(), Some("edited\n"));

    p.key(&Key::Backspace, NONE);
    p.key(&Key::Backspace, CMD);
    p.run_jobs();
    assert_eq!(read(&work, "both.txt").as_deref(), Some("staged\n"), "what is staged of it");
    assert_eq!(read(&work, "old.txt").as_deref(), Some("edited\n"), "only that one");
    let b = banner(&p).unwrap();
    assert_eq!((b.strong.as_str(), b.text.as_str()), ("Discarded.", "1 file went back. Kept for 14 days."));
    assert!(p.view(1.0).screen.banner_done);
    assert_eq!(b.action.map(|a| a.label).as_deref(), Some("Undo"));

    press(&mut p, Hit::GitAction(BANNER));
    p.run_jobs();
    assert_eq!(read(&work, "both.txt").as_deref(), Some("edited\n"));
    assert!(banner(&p).is_none());
    assert_eq!(p.env.git.status.as_ref().unwrap().staged.len(), 1, "still staged");
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn a_group_is_discarded_as_a_whole_and_esc_leaves_undo() {
    let (top, work) = repo("ov-discard-all");
    let mut p = open(&work);
    press(&mut p, Hit::GitAction(ACT_DISCARD_UNSTAGED));
    assert_eq!(dialog_words(&p).0, "Discard 2 changes?");
    p.key(&Key::Backspace, CMD);
    p.run_jobs();
    assert_eq!((read(&work, "both.txt").as_deref(), read(&work, "old.txt").as_deref()), (Some("staged\n"), Some("committed\n")));
    assert!(read(&work, "new.txt").is_some(), "another group");
    p.key(&Key::Escape, NONE);
    assert!(banner(&p).is_none());
    p.key(&Key::Char("z".into()), NONE);
    p.run_jobs();
    assert_eq!((read(&work, "both.txt").as_deref(), read(&work, "old.txt").as_deref()), (Some("edited\n"), Some("edited\n")));

    let row = select(&mut p, Group::Untracked, "new.txt");
    for ask in [Hit::GitRowAction(row, ACT_DISCARD), Hit::GitAction(ACT_DISCARD_UNTRACKED)] {
        press(&mut p, ask);
        assert_eq!(dialog_words(&p).0, "Remove new.txt?");
        p.key(&Key::Escape, NONE);
    }
    p.key(&Key::Backspace, SHIFT);
    assert_eq!(dialog_words(&p).0, "Remove new.txt?");
    p.key(&Key::Backspace, CMD);
    p.run_jobs();
    assert_eq!(read(&work, "new.txt"), None);
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn what_is_staged_is_not_discarded() {
    let (top, work) = repo("ov-discard-staged");
    let mut p = open(&work);
    select(&mut p, Group::Staged, "both.txt");
    p.key(&Key::Backspace, NONE);
    assert!(p.view(1.0).dialog.is_none());
    let b = banner(&p).unwrap();
    assert_eq!((b.strong.as_str(), b.text.as_str()), ("Not discarded.", "both.txt is staged: unstage it first."));
    assert!(!p.view(1.0).screen.banner_done);
    assert_eq!(read(&work, "both.txt").as_deref(), Some("edited\n"));
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn an_undo_over_newer_work_says_where_the_copy_is() {
    let (top, work) = repo("ov-discard-newer");
    let mut p = open(&work);
    select(&mut p, Group::Unstaged, "old.txt");
    p.key(&Key::Backspace, NONE);
    p.key(&Key::Backspace, CMD);
    p.run_jobs();
    write(&work, "old.txt", "newer\n");
    p.key(&Key::Char("z".into()), NONE);
    p.run_jobs();
    let (title, text) = dialog_words(&p);
    assert_eq!(title, "Nothing was put back");
    assert!(text.starts_with("old.txt changed after it was discarded, so nothing was put back. What was discarded is kept in "), "{text}");
    assert_eq!(read(&work, "old.txt").as_deref(), Some("newer\n"));
    p.key(&Key::Escape, NONE);
    // Once the way is free, it is had back.
    write(&work, "old.txt", "committed\n");
    p.key(&Key::Char("z".into()), NONE);
    p.run_jobs();
    assert_eq!(read(&work, "old.txt").as_deref(), Some("edited\n"));
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn the_page_of_a_file_discards_it_too() {
    let (top, work) = repo("ov-discard-page");
    let mut p = open(&work);
    select(&mut p, Group::Unstaged, "old.txt");
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    p.key(&Key::Backspace, NONE);
    assert_eq!(dialog_words(&p).0, "Discard the changes of old.txt?");
    p.key(&Key::Backspace, CMD);
    p.run_jobs();
    assert_eq!(read(&work, "old.txt").as_deref(), Some("committed\n"));
    assert_eq!(banner(&p).unwrap().strong, "Discarded.");
    p.key(&Key::Char("z".into()), NONE);
    p.run_jobs();
    assert_eq!(read(&work, "old.txt").as_deref(), Some("edited\n"));
    let _ = std::fs::remove_dir_all(&top);
}
