use nyx_remote::{ChangeKind, DiscardKind, LineKind};

use super::*;
use crate::remote::asking::Does;
use crate::gitpanel::branches::tests::{git, real_repo};

struct World {
    top: PathBuf,
    work: PathBuf,
}

impl World {
    fn new(name: &str) -> World {
        let (top, _, work) = real_repo(&format!("remote-{name}"));
        World { top, work }
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.work.join(file), text).unwrap();
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.top);
    }
}

fn told(repo: &Repo) -> Vec<(String, ChangeKind, bool, u32, u32)> {
    status(repo).unwrap().files.into_iter().map(|file| (file.path, file.kind, file.staged, file.added, file.removed)).collect()
}

#[test]
fn only_what_is_open_in_a_tab_has_an_id_that_counts() {
    let w = World::new("open");
    let inside = w.work.join("inside");
    std::fs::create_dir_all(&inside).unwrap();
    let repos = Repos::default();
    assert_eq!(repos.id_of(&w.work), None, "no phone was told of it");
    let dirs = [w.top.clone(), inside.clone(), w.work.clone()];
    let taker = |pane, folder: &Path, does| Taker { pane, name: format!("agent{pane}"), folder: Some(folder.into()), does, read: true };
    let takers = [taker(1, Path::new("/"), Does::Rests), taker(2, &w.work, Does::Works), taker(3, &inside, Does::Rests)];
    let list = repos.list(&dirs, &takers);
    assert_eq!(list[0].agent.as_deref(), Some("agent3"), "the one with nothing to do");
    assert_eq!(repos.list(&dirs, &takers[..2])[0].agent, None);
    assert_eq!(list.len(), 1, "two folders of one repository, and one of none: {list:?}");
    assert_eq!((list[0].name.as_str(), list[0].branch.as_deref()), ("work", Some("main")));
    assert_eq!(list[0].id, id(&w.work), "the same in the next NyX");
    assert_eq!(repos.id_of(&inside).as_deref(), Some(list[0].id.as_str()));
    assert!(repos.find(&dirs, &list[0].id).is_ok());
    assert_eq!(repos.find(std::slice::from_ref(&w.top), &list[0].id), Err(CLOSED.into()), "its tab was closed");
    assert_eq!(repos.find(&dirs, "../.."), Err(CLOSED.into()));
    git(&w.work, &["checkout", "--quiet", "--detach"]);
    assert_eq!(repos.list(&dirs, &[])[0].branch, None);
}

#[test]
fn files_are_staged_shown_and_taken_back() {
    let w = World::new("stage");
    let repo = Repo::open(&w.work).unwrap();
    w.write("a.txt", "one\ntwo\n");
    w.write("new.txt", "new\n");
    assert_eq!(told(&repo), [("a.txt".into(), ChangeKind::Modified, false, 1, 0), ("new.txt".into(), ChangeKind::Untracked, false, 1, 0)]);

    let (a, new) = ("a.txt".to_string(), "new.txt".to_string());
    assert!(stage(&repo, &[a.clone(), "gone.txt".into()], true).unwrap_err().contains("gone.txt"));
    assert_eq!(told(&repo).iter().filter(|file| file.2).count(), 0, "none of them");
    assert!(stage(&repo, &["../work/a.txt".into()], true).is_err());
    stage(&repo, std::slice::from_ref(&a), true).unwrap();
    w.write("a.txt", "one\ntwo\nthree\n");
    assert_eq!(told(&repo)[..2], [("a.txt".into(), ChangeKind::Modified, true, 1, 0), ("a.txt".into(), ChangeKind::Modified, false, 1, 0)], "in part");
    let added = |path: &str, staged| {
        let lines = diff(&repo, path, staged).unwrap().hunks.into_iter().flat_map(|hunk| hunk.lines);
        lines.filter(|line| line.kind == LineKind::Added).map(|line| (line.old, line.new, line.text)).collect::<Vec<_>>()
    };
    assert_eq!(added("a.txt", true), [(None, Some(2), "two".to_string())]);
    assert_eq!(added("a.txt", false), [(None, Some(3), "three".to_string())]);
    assert_eq!(added("new.txt", false), [(None, Some(1), "new".to_string())]);
    assert!(diff(&repo, "new.txt", true).is_err());

    stage(&repo, std::slice::from_ref(&a), false).unwrap();
    assert!(stage(&repo, &[new], false).is_err(), "it is not staged");
    assert_eq!(told(&repo).iter().filter(|file| file.2).count(), 0);
    // A file that was renamed is one, and goes back as one.
    git(&w.work, &["checkout", "--quiet", "a.txt"]);
    git(&w.work, &["mv", "a.txt", "b.txt"]);
    let renamed = status(&repo).unwrap().files.remove(0);
    assert_eq!((renamed.kind, renamed.path.as_str(), renamed.from.as_deref()), (ChangeKind::Renamed, "b.txt", Some("a.txt")));
    stage(&repo, &["b.txt".into()], false).unwrap();
    assert_eq!(told(&repo).iter().filter(|file| file.2).count(), 0);
}

#[test]
fn files_are_discarded_and_had_back() {
    let w = World::new("discard");
    let repo = Repo::open(&w.work).unwrap();
    w.write("a.txt", "one\ntwo\n");
    git(&w.work, &["add", "a.txt"]);
    w.write("a.txt", "one\ntwo\nthree\n");
    w.write("new.txt", "new\n");
    w.write("staged.txt", "staged\n");
    git(&w.work, &["add", "staged.txt"]);
    let does = || status(&repo).unwrap().files.into_iter().map(|file| (file.path, file.staged, file.discard)).collect::<Vec<_>>();
    let is = |path: &str, staged, discard| (path.to_string(), staged, discard);
    let before = [is("a.txt", true, None), is("staged.txt", true, None), is("a.txt", false, Some(DiscardKind::Restore)), is("new.txt", false, Some(DiscardKind::Remove))];
    assert_eq!(does(), before);

    let paths = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
    assert_eq!(discard(&repo, &paths(&["a.txt", "staged.txt"])).unwrap_err(), "staged.txt is staged: unstage it first");
    assert_eq!(discard(&repo, &paths(&["new.txt", "../work/a.txt"])).unwrap_err(), "../work/a.txt has no changes to discard");
    assert_eq!(does(), before, "none of them");
    let done = discard(&repo, &paths(&["a.txt", "new.txt"])).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    assert_eq!((done.discarded, (done.kept_until - now).div_ceil(24 * 60 * 60)), (2, 14));
    assert_eq!(does(), before[..2], "what is staged stays");
    assert_eq!(std::fs::read_to_string(w.work.join("a.txt")).unwrap(), "one\ntwo\n");
    undo_discard(&repo, &done.undo).unwrap();
    assert_eq!(does(), before);
    assert!(undo_discard(&repo, &done.undo).unwrap_err().starts_with("What was discarded is not kept any more"));
    assert!(undo_discard(&repo, "../..").is_err());
}

#[test]
fn a_new_file_says_how_many_lines_it_has() {
    let w = World::new("lines");
    let repo = Repo::open(&w.work).unwrap();
    w.write("empty", "");
    w.write("large", &"line\n".repeat(500_000));
    w.write("open", "one\ntwo");
    w.write("picture", "\0\n\n");
    std::os::unix::fs::symlink("open", w.work.join("to")).unwrap();
    let lines: Vec<_> = told(&repo).into_iter().map(|(path, _, _, added, removed)| (path, added, removed)).collect();
    let is = |path: &str, added| (path.to_string(), added, 0);
    assert_eq!(lines, [is("empty", 0), is("large", 0), is("open", 2), is("picture", 0), is("to", 1)]);
    // As git says once they are staged.
    stage(&repo, &["open".into(), "to".into()], true).unwrap();
    let staged: Vec<_> = told(&repo).into_iter().filter(|file| file.2).map(|file| (file.0, file.3)).collect();
    assert_eq!(staged, [("open".to_string(), 2), ("to".to_string(), 1)]);
}

#[test]
fn a_long_diff_is_cut_and_a_binary_one_has_no_lines() {
    let w = World::new("long");
    let repo = Repo::open(&w.work).unwrap();
    w.write("long.txt", &"line\n".repeat(20_000));
    let long = diff(&repo, "long.txt", false).unwrap();
    assert!(long.truncated && long.hunks.iter().map(|hunk| hunk.lines.len()).sum::<usize>() <= LIMITS.max_lines);
    w.write("picture", "\0\u{1}\0");
    let binary = diff(&repo, "picture", false).unwrap();
    assert!(binary.binary && binary.hunks.is_empty());
}

#[test]
fn a_commit_is_done_or_refused_in_the_words_of_git() {
    let w = World::new("commit");
    let repo = Repo::open(&w.work).unwrap();
    let CommitAnswer::Refused(refusal) = commit(&repo, "Nothing").unwrap() else { panic!("done") };
    assert_eq!(refusal.what, "Nothing is staged.");
    assert!(refusal.words.contains("nothing to commit"), "{}", refusal.words);
    assert!(commit(&repo, " ").is_err());
    w.write("a.txt", "two\n");
    w.write("b.txt", "b\n");
    git(&w.work, &["add", "."]);
    let CommitAnswer::Done(done) = commit(&repo, "Say two\n\nAnd more").unwrap() else { panic!("refused") };
    assert_eq!((done.summary.as_str(), done.files), ("Say two", 2));
    assert!(git(&w.work, &["rev-parse", "HEAD"]).starts_with(&done.id) && done.id.len() == 7);
}

#[test]
fn a_section_is_what_comes_after_the_numbers() {
    assert_eq!(changes::section("@@ -1,2 +3,4 @@ fn main() {"), Some("fn main() {".into()));
    assert_eq!((changes::section("@@ -1,2 +3,4 @@"), changes::section("no hunk")), (None, None));
    assert_eq!((changes::section("@ x @"), changes::section("")), (None, None));
}

#[test]
fn a_conflict_is_shown_with_both_sides() {
    let w = World::new("conflict");
    let text = |line: &str| format!("fn shop() {{\n{}{line}\nend\n", "    same\n".repeat(9));
    let commit = |line: &str| {
        w.write("shop.rs", &text(line));
        git(&w.work, &["add", "."]);
        git(&w.work, &["commit", "--quiet", "-m", line]);
    };
    commit("was");
    git(&w.work, &["checkout", "--quiet", "-b", "other"]);
    commit("theirs");
    git(&w.work, &["checkout", "--quiet", "main"]);
    commit("ours");
    let merge = std::process::Command::new("git").arg("-C").arg(&w.work).args(["merge", "--quiet", "other"]).output().unwrap();
    assert!(!merge.status.success(), "it is a conflict");
    let repo = Repo::open(&w.work).unwrap();
    assert_eq!(told(&repo).iter().map(|(path, kind, ..)| (&**path, *kind)).collect::<Vec<_>>(), [("shop.rs", ChangeKind::Conflicted)]);
    let shown = diff(&repo, "shop.rs", false).unwrap();
    assert_eq!((shown.hunks.len(), shown.hunks[0].section.as_deref()), (1, Some("fn shop()")));
    let added: Vec<&str> = shown.hunks[0].lines.iter().filter(|line| line.kind == LineKind::Added).map(|line| &*line.text).collect();
    assert_eq!((added[1], added[2], added[3], added.len()), ("ours", "=======", "theirs", 5));
}
