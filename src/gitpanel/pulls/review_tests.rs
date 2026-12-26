//! A pull request's review, through the panel: the files of
//! files-412.json and the threads of pr-418.json, a diff written here,
//! answers given as the worker would (no network, nothing written to
//! GitHub: the jobs that would write are looked at, never run).

use std::sync::Arc;

use nyx_git::github::{FileViewed, PendingReview, PrFile, PrFiles, PullRequestDetail, Side};
use nyx_git::{Diff, DiffLimits, Error, FileStatus, parse_diff};

use super::super::github::{Access, DIFF_LANE, FILES_LANE, LIST_LANE, PULL_LANE, WRITE_LANE};
use super::super::review::{self, DISCARD, Draft, FOLD_ABOVE, SUBMIT_APPROVE, SUBMIT_CHANGES, file_url, place_threads, sha256, target};
use super::super::{Key, Mods, Outcome, Panel};
use super::tests::{back_to_list, cmd, detail, drop_tasks, give, key, opened, waiting};
use crate::gitpanel::github::tests::{Temp, parsed};
use crate::gitpanel::list::Page;
use crate::ui::git::Body;
use crate::ui::git::review::{CardLine, Column, DiffPart, ReviewView, Row, TreeKind};
use crate::ui::git::split::{self, Mode};

/// The diff of #418 as the review reads it: a file added, one changed with
/// lines removed, added and kept, a rename without changes, a delete.
/// `csv/layout.rs` is left out (GitHub sent no patch for it).
const DIFF: &str = "\
diff --git a/crates/nyx-term/src/csv/detect.rs b/crates/nyx-term/src/csv/detect.rs
new file mode 100644
index 0000000..1111111
--- /dev/null
+++ b/crates/nyx-term/src/csv/detect.rs
@@ -0,0 +1,3 @@
+pub fn detect(line: &str) -> Option<char> {
+    [',', ';', '\\t'].into_iter().max_by_key(|c| line.matches(*c).count())
+}
diff --git a/crates/nyx-term/src/grid/cell.rs b/crates/nyx-term/src/grid/cell.rs
index 2222222..3333333 100644
--- a/crates/nyx-term/src/grid/cell.rs
+++ b/crates/nyx-term/src/grid/cell.rs
@@ -28,4 +28,4 @@ impl Cell {
     pub fn width(&self) -> u8 {
-        self.flags & 1
-        + 1
+        let wide = self.flags & WIDE != 0;
+        if wide { 2 } else { 1 }
     }
diff --git a/docs/csv.md b/docs/csv.md
similarity index 100%
rename from docs/tables.md
rename to docs/csv.md
diff --git a/crates/nyx-term/src/old.rs b/crates/nyx-term/src/old.rs
deleted file mode 100644
index 4444444..0000000
--- a/crates/nyx-term/src/old.rs
+++ /dev/null
@@ -1,2 +0,0 @@
-// Gone.
-pub fn old() {}
";

pub(in crate::gitpanel) const CELL: &str = "crates/nyx-term/src/grid/cell.rs";

/// The wheel over the tree turns the tree and leaves the file shown; over
/// the diff it leaves the tree. A file chosen after that stays where it is.
#[test]
fn the_wheel_over_the_tree_scrolls_the_tree() {
    let t = Temp::new("rv-wheel");
    let mut d = detail(&t);
    d.threads.clear();
    let mut p = opened(&t);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d.clone())));
    drop_tasks(&mut p);
    p.key(&Key::Char("R".into()), shift());
    let mut fs = files();
    for k in 0..60 {
        fs.files.push(PrFile { path: format!("zz{k:02}/f.rs"), status: FileStatus::Added, additions: 1, deletions: 0, viewed: FileViewed::Unviewed });
    }
    give(&mut p, FILES_LANE, "rv-files", Ok((418u32, Some(d.head_sha.clone()), fs)));
    give(&mut p, DIFF_LANE, "rv-diff", Ok((418u32, Some(d.head_sha.clone()), diff())));
    let (before, shown) = (tree(&review(&p)), shown_file(&review(&p)));
    assert!(!before.iter().any(|r| r.contains("zz59")), "{before:?}");
    // Over the diff (near the panel's right edge): the tree stays.
    p.scroll_at(400.0, 20.0);
    assert_eq!(tree(&review(&p)), before);
    // Over the tree (far from the right edge): down to its end.
    p.scroll_at(1.0e6, 1.0e6);
    let after = tree(&review(&p));
    assert!(after.last().unwrap().ends_with("f.rs"), "{after:?}");
    assert!(after.iter().any(|r| r.contains("zz59")), "{after:?}");
    assert_eq!(shown_file(&review(&p)), shown, "the file shown stays");
    // A file chosen there: the rows do not move.
    let slot = after.len() - 1;
    p.click_action(review::TREE + slot as u8);
    let chosen = tree(&review(&p));
    assert_eq!(chosen.len(), after.len());
    assert!(chosen.last().unwrap().starts_with('>'), "{chosen:?}");
    assert_eq!(chosen.iter().map(|r| &r[1..]).collect::<Vec<_>>(), after.iter().map(|r| &r[1..]).collect::<Vec<_>>());
    // And back up.
    p.scroll_at(-1.0e6, 1.0e6);
    assert_eq!(tree(&review(&p)).first().map(|r| &r[1..]), before.first().map(|r| &r[1..]));
}

/// The five files of files-412.json (the fake gh gives the same page for
/// every page asked, so only the first is kept).
fn files() -> PrFiles {
    let mut f = parsed("files-412.json", |gh| gh.pull_request_files(412).unwrap());
    f.files.truncate(5);
    f
}

fn diff() -> Arc<Diff> {
    Arc::new(parse_diff(DIFF.as_bytes(), DiffLimits::default()))
}

/// #418 with its threads moved onto cell.rs: the open one on the added
/// line 30 (right), the pending one on the removed line 30 (left), the
/// outdated one with no line.
pub(in crate::gitpanel) fn threaded(t: &Temp) -> PullRequestDetail {
    let mut d = detail(t);
    for th in &mut d.threads {
        th.path = CELL.into();
        if th.line.is_some() {
            th.line = Some(30);
        }
    }
    d
}

pub(super) fn review(p: &Panel) -> ReviewView {
    match p.view(1.0).screen.body {
        Body::Review(v) => *v,
        other => panic!("{other:?}"),
    }
}

fn shift() -> Mods {
    Mods { shift: true, ..Mods::default() }
}

/// #418's page, then its review (⇧R) with the files and the diff read.
pub(in crate::gitpanel) fn reviewing(t: &Temp, d: PullRequestDetail) -> Panel {
    let mut p = opened(t);
    let head = d.head_sha.clone();
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    drop_tasks(&mut p);
    assert!(!p.expanded);
    p.key(&Key::Char("R".into()), shift());
    assert_eq!(p.stacks[1].top().page, Page::Detail("418:review".into()));
    let w = waiting(&p);
    assert!(w.contains(&(FILES_LANE, "rv-files")) && w.contains(&(DIFF_LANE, "rv-diff")), "{w:?}");
    give(&mut p, FILES_LANE, "rv-files", Ok((418u32, Some(head.clone()), files())));
    give(&mut p, DIFF_LANE, "rv-diff", Ok((418u32, Some(head), diff())));
    p
}

/// The tree's rows as text: "dir name (count)" or "status name [x]".
fn tree(v: &ReviewView) -> Vec<String> {
    v.tree
        .rows
        .iter()
        .map(|(_, r)| {
            let sel = if r.selected { ">" } else { " " };
            match &r.kind {
                TreeKind::Dir { name, folded, count, .. } => format!("{sel}{}{name}{}", if *folded { "+" } else { "-" }, count.as_ref().map(|c| format!(" ({c})")).unwrap_or_default()),
                TreeKind::File { status, name, viewed, .. } => format!("{sel} {} {name}{}", status.letter(), if *viewed { " [x]" } else { "" }),
            }
        })
        .collect()
}

fn shown_file(v: &ReviewView) -> String {
    match &v.diff {
        DiffPart::Diff(a) => format!("{}{}", a.file.dir, a.file.name),
        other => panic!("{other:?}"),
    }
}

/// `n` until `path` shows.
pub(in crate::gitpanel) fn to_file(p: &mut Panel, path: &str) {
    for _ in 0..12 {
        if shown_file(&review(p)) == path {
            return;
        }
        key(p, "n");
    }
    panic!("{path} never showed");
}

fn rows(v: &ReviewView) -> Vec<Row> {
    match &v.diff {
        DiffPart::Diff(a) => a.rows.iter().map(|(_, r)| r.clone()).collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_panel_takes_the_window_and_gives_it_back() {
    let t = Temp::new("rv-expand");
    let mut p = reviewing(&t, detail(&t));
    assert!(p.expanded, "the review takes the whole window");
    let v = review(&p);
    assert_eq!(v.head.number, "#418");
    assert!(v.head.split, "1440 points leave room for split");
    // Esc: the pull request's page, the width as it was.
    p.key(&Key::Escape, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::Detail("418".into()));
    assert!(!p.expanded);
    // Already expanded by hand: it stays so after the review.
    p.toggle_expanded();
    drop_tasks(&mut p);
    p.key(&Key::Char("R".into()), shift());
    assert!(p.expanded);
    p.click_action(review::CLOSE);
    assert_eq!(p.stacks[1].top().page, Page::Detail("418".into()));
    assert!(p.expanded);
}

#[test]
fn the_tree_groups_by_directory_and_counts_what_was_viewed() {
    let t = Temp::new("rv-tree");
    let p = reviewing(&t, detail(&t));
    let v = review(&p);
    // By directory, a directory in the one above it by the rest of its
    // path; opened at the first file not viewed in this order.
    assert_eq!(tree(&v), [
        " -crates/nyx-term/src",
        "> D old.rs",
        " -csv",
        "  A detect.rs [x]",
        "  A layout.rs [x]",
        " -grid",
        "  M cell.rs",
        " -docs",
        "  R csv.md",
    ]);
    let totals = v.head.totals.unwrap();
    assert_eq!((totals.files, totals.viewed), (5, 2));
    let tt = v.tree.totals.unwrap();
    assert_eq!((tt.files, tt.viewed), (5, 2));
}

/// Many files in one directory: folded into one row that ↩ unfolds.
#[test]
fn a_large_directory_folds() {
    let t = Temp::new("rv-fold");
    let mut d = detail(&t);
    d.threads.clear();
    let mut p = opened(&t);
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d.clone())));
    drop_tasks(&mut p);
    p.key(&Key::Char("R".into()), shift());
    let mut fs = files();
    for k in 0..FOLD_ABOVE + 3 {
        fs.files.push(PrFile { path: format!("tests/snapshots/s{k:02}.snap"), status: FileStatus::Added, additions: 1, deletions: 0, viewed: if k < 4 { FileViewed::Viewed } else { FileViewed::Unviewed } });
    }
    give(&mut p, FILES_LANE, "rv-files", Ok((418u32, Some(d.head_sha.clone()), fs)));
    give(&mut p, DIFF_LANE, "rv-diff", Ok((418u32, Some(d.head_sha.clone()), diff())));
    let rows = tree(&review(&p));
    assert_eq!(rows.last().unwrap(), " +tests/snapshots (15 · 4 viewed)");
    // n goes over files and stops on the folded row, not in it.
    for _ in 0..10 {
        key(&mut p, "n");
    }
    let rows = tree(&review(&p));
    assert_eq!(rows.last().unwrap(), ">+tests/snapshots (15 · 4 viewed)");
    // ↩ unfolds; plain Return does nothing else.
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_none());
    let rows = tree(&review(&p));
    assert!(rows.contains(&">-tests/snapshots".to_string()), "{rows:?}");
    key(&mut p, "n");
    assert_eq!(shown_file(&review(&p)), "tests/snapshots/s00.snap");
    // An unfolded directory is not a stop: p goes to the file before it.
    key(&mut p, "p");
    assert_eq!(shown_file(&review(&p)), "docs/csv.md");
    // A click on the directory's row folds it again.
    let slot = tree(&review(&p)).iter().position(|r| r.contains("tests/snapshots")).unwrap();
    p.click_action(review::TREE + slot as u8);
    assert_eq!(tree(&review(&p)).last().unwrap(), ">+tests/snapshots (15 · 4 viewed)");
    assert_eq!(shown_file(&review(&p)), "docs/csv.md", "the file shown stays");
}

#[test]
fn n_and_p_go_from_file_to_file_and_the_end_says_next_file() {
    let t = Temp::new("rv-np");
    let mut p = reviewing(&t, detail(&t));
    assert_eq!(shown_file(&review(&p)), "crates/nyx-term/src/old.rs");
    for _ in 0..4 {
        key(&mut p, "n");
    }
    assert_eq!(shown_file(&review(&p)), "docs/csv.md");
    // The last file: the end of it says so.
    assert!(rows(&review(&p)).iter().any(|r| matches!(r, Row::End(_))));
    key(&mut p, "n");
    assert_eq!(shown_file(&review(&p)), "docs/csv.md", "the last file stays");
    key(&mut p, "p");
    key(&mut p, "p");
    assert_eq!(shown_file(&review(&p)), "crates/nyx-term/src/csv/layout.rs");
    // No patch for it: said, with GitHub's page of the file.
    let rs = rows(&review(&p));
    let Row::Note { text, button: Some(b) } = &rs[0] else { panic!("{rs:?}") };
    assert!(text.contains("no diff"), "{text}");
    assert_eq!(b.action, review::OPEN_FILE);
    assert!(matches!(&rs[1], Row::Next { path, .. } if path == CELL));
    let o = p.click_action(review::OPEN_FILE);
    assert_eq!(o, Outcome::OpenUrl(file_url("https://github.com/nyx-term/nyx/pull/418", "crates/nyx-term/src/csv/layout.rs")));
}

#[test]
fn split_pairs_and_unified_below_its_width() {
    let t = Temp::new("rv-split");
    let mut p = reviewing(&t, detail(&t));
    to_file(&mut p, CELL);
    let rs = rows(&review(&p));
    assert!(matches!(&rs[0], Row::Hunk(h) if h.starts_with("@@ -28,4 +28,4 @@")));
    // Removed on the left beside added on the right, on the same rows.
    let pairs: Vec<(Option<u32>, Option<u32>)> = rs
        .iter()
        .filter_map(|r| match r {
            Row::Pair { left, right, .. } => Some((left.as_ref().and_then(|h| h.number), right.as_ref().and_then(|h| h.number))),
            _ => None,
        })
        .collect();
    assert_eq!(pairs, [(Some(28), Some(28)), (Some(29), Some(29)), (Some(30), Some(30)), (Some(31), Some(31))]);
    // `d`: unified, one line a row.
    key(&mut p, "d");
    let v = review(&p);
    assert!(!v.head.split);
    assert_eq!(rows(&v).iter().filter(|r| matches!(r, Row::Line { .. })).count(), 6);
    key(&mut p, "d");
    assert!(review(&p).head.split);
    // A narrow window: unified, split said to be off.
    p.set_window(1100.0, 900.0);
    let v = review(&p);
    assert!(!v.head.split && v.head.split_off);
    assert!(split::effective(Mode::Split, 999.0) == Mode::Unified && split::effective(Mode::Split, 1000.0) == Mode::Split);
}

/// GitHub's side and line for every kind of line, in both modes.
#[test]
fn comment_targets_for_every_line_in_both_modes() {
    let d = diff();
    let f = d.files.iter().find(|f| f.path().is_some_and(|p| p.to_string_lossy() == CELL)).unwrap();
    for mode in [Mode::Unified, Mode::Split] {
        let l = split::layout(f, mode, 80);
        let at = |side: Side| l.stops.iter().map(|s| target(f, s, side).map(|t| (t.side, t.line))).collect::<Vec<_>>();
        if mode == Mode::Unified {
            // context 28, removed 29 30, added 29 30, context 31.
            let want = [(Side::Right, 28), (Side::Left, 29), (Side::Left, 30), (Side::Right, 29), (Side::Right, 30), (Side::Right, 31)];
            assert_eq!(at(Side::Right), want.map(Ok));
        } else {
            // Pairs: the side chosen for the context lines and the pairs.
            assert_eq!(at(Side::Left), [Ok((Side::Left, 28)), Ok((Side::Left, 29)), Ok((Side::Left, 30)), Ok((Side::Left, 31))]);
            assert_eq!(at(Side::Right), [Ok((Side::Right, 28)), Ok((Side::Right, 29)), Ok((Side::Right, 30)), Ok((Side::Right, 31))]);
        }
    }
    // A deleted file: its lines on the left; an added one: the right.
    let gone = d.files.iter().find(|f| f.path().is_some_and(|p| p.to_string_lossy().ends_with("old.rs"))).unwrap();
    let l = split::layout(gone, Mode::Split, 80);
    assert_eq!(target(gone, &l.stops[1], Side::Right).map(|t| (t.side, t.line)), Ok((Side::Left, 2)));
    let new = d.files.iter().find(|f| f.path().is_some_and(|p| p.to_string_lossy().ends_with("detect.rs"))).unwrap();
    let l = split::layout(new, Mode::Split, 80);
    assert_eq!(target(new, &l.stops[0], Side::Left).map(|t| (t.side, t.line)), Ok((Side::Right, 1)));
    // A binary file takes none.
    let mut bin = new.clone();
    bin.binary = true;
    assert!(target(&bin, &l.stops[0], Side::Right).is_err());
}

#[test]
fn threads_go_under_their_lines_and_outdated_ones_on_top() {
    let t = Temp::new("rv-threads");
    let d = threaded(&t);
    let df = diff();
    let f = df.files.iter().find(|f| f.path().is_some_and(|p| p.to_string_lossy() == CELL)).unwrap();
    let ths: Vec<_> = d.threads.iter().collect();
    let l = split::layout(f, Mode::Unified, 80);
    let (under, top) = place_threads(f, &l, &ths);
    // Right 30 is the second added line (stop 4); left 30 the second
    // removed one (stop 2); the one without a line goes on top.
    let mut placed: Vec<(usize, Side)> = under.iter().map(|&(s, _, side)| (s, side)).collect();
    placed.sort_by_key(|x| x.0);
    assert_eq!(placed, [(2, Side::Left), (4, Side::Right)]);
    assert_eq!(top.len(), 1);
    assert!(ths[top[0]].outdated);
    // Drawn: "Outdated" first, the cards in their columns, Pending on the
    // viewer's comment.
    let mut p = reviewing(&t, d);
    to_file(&mut p, CELL);
    // Tall enough for every card.
    p.set_window(1440.0, 2000.0);
    let rs = rows(&review(&p));
    assert!(matches!(&rs[0], Row::Label(l) if l == "Outdated"), "{:?}", rs[0]);
    let cards: Vec<_> = rs
        .iter()
        .filter_map(|r| match r {
            Row::Thread(c) => Some(c.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(cards.len(), 3, "{rs:#?}");
    p.set_window(1440.0, 900.0);
    assert!(cards[0].resolved);
    let columns: Vec<Column> = cards.iter().map(|c| c.column).collect();
    assert_eq!(columns, [Column::Full, Column::Left, Column::Right]);
    let pending = cards[1].parts.iter().any(|(_, l)| matches!(l, CardLine::Head { pending: true, name, .. } if name == "you"));
    assert!(pending, "{:?}", cards[1].parts);
    // Inline code in a comment is mono.
    let mono = |l: &CardLine| matches!(l, CardLine::Rich(line) if line.runs().any(|r| r.font == crate::ui::git::rich::RunFont::Mono));
    assert!(cards.iter().flat_map(|c| c.parts.iter()).any(|(_, l)| mono(l)));
    // `j` to a line with a thread; `x` resolves it, `r` replies to it.
    drop_tasks(&mut p);
    for _ in 0..3 {
        key(&mut p, "j");
    }
    key(&mut p, "x");
    assert_eq!(waiting(&p), [(WRITE_LANE, "rv-resolve")]);
    drop_tasks(&mut p);
    key(&mut p, "r");
    assert!(p.editing());
    key(&mut p, "o");
    key(&mut p, "k");
    p.key(&Key::Enter, Mods::default());
    assert!(waiting(&p).is_empty(), "Return is a new line");
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "rv-reply")]);
}

#[test]
fn a_comment_goes_to_the_pending_review_with_its_place() {
    let t = Temp::new("rv-comment");
    let mut d = detail(&t);
    d.threads.clear();
    d.pending_review = None;
    let mut p = reviewing(&t, d);
    to_file(&mut p, CELL);
    drop_tasks(&mut p);
    // No line yet: said why.
    key(&mut p, "c");
    assert!(!p.editing());
    assert_eq!(review(&p).banner.map(|b| b.strong), Some("Pick a line.".into()));
    // The second line (removed 29, added 29 side by side); → the new side.
    key(&mut p, "j");
    key(&mut p, "j");
    p.key(&Key::Right, Mods::default());
    key(&mut p, "c");
    assert!(p.editing());
    let comp = rows(&review(&p)).into_iter().find_map(|r| match r {
        Row::Composer(c) => Some(c),
        _ => None,
    });
    let comp = comp.unwrap();
    assert_eq!(comp.title, "Comment on line 29 · new side");
    assert_eq!(comp.column, Column::Right);
    key(&mut p, "h");
    key(&mut p, "i");
    // Esc keeps the draft; `c` on the same line brings it back.
    p.key(&Key::Escape, Mods::default());
    assert!(!p.editing());
    assert_eq!(p.stacks[1].top().page, Page::Detail("418:review".into()), "Esc in the field leaves the review open");
    key(&mut p, "c");
    let comp = rows(&review(&p)).into_iter().find_map(|r| match r {
        Row::Composer(c) => Some(c),
        _ => None,
    });
    assert_eq!(comp.unwrap().field.area.lines, ["hi"]);
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "rv-comment")]);
    // Added: the bar says so, the detail reads again.
    drop_tasks(&mut p);
    let pending = PendingReview { id: "PRR_1".into(), body: String::new(), comments: 1, files: 1 };
    let key_ = Draft::Line { number: 418, path: CELL.into(), side: Side::Right, line: 29, start: None };
    give(&mut p, WRITE_LANE, "rv-comment", Ok((418u32, key_, Ok::<_, Error>(pending))));
    assert!(!p.editing());
    let bar = review(&p).bar.unwrap();
    assert!(bar.pending);
    assert_eq!(bar.text, "1 comment on 1 file · only you can see it until you submit");
    assert!(waiting(&p).contains(&(PULL_LANE, "pr-detail")));
}

#[test]
fn the_bar_submits_only_by_its_shortcuts_and_refuses_on_your_own_pull_request() {
    let t = Temp::new("rv-bar");
    // #418 is the viewer's own: Approve and Request changes are off.
    let mut p = reviewing(&t, detail(&t));
    drop_tasks(&mut p);
    let bar = review(&p).bar.unwrap();
    assert!(bar.pending, "pr-418 has a pending review");
    let labels: Vec<(String, Option<String>, bool)> = bar.buttons.iter().map(|b| (b.button.label.clone(), b.button.keys.clone(), b.button.disabled)).collect();
    assert_eq!(labels, [
        ("Discard…".to_string(), None, false),
        ("Comment".to_string(), Some("⌥↩".to_string()), false),
        ("Request changes".to_string(), Some("⇧⌘↩".to_string()), true),
        ("Approve".to_string(), Some("⌘↩".to_string()), true),
    ]);
    p.key(&Key::Enter, cmd());
    assert!(p.dialog.is_none());
    assert_eq!(review(&p).banner.map(|b| b.text), Some("GitHub does not let the author of a pull request approve it. Comment instead (⌥↩).".into()));
    p.click_action(SUBMIT_CHANGES);
    assert!(p.dialog.is_none());
    // Plain Return never asks; ⌥↩ asks, focus on Cancel; Return there
    // cancels.
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_none());
    p.key(&Key::Enter, Mods { alt: true, ..Mods::default() });
    let dv = p.dialog.as_ref().unwrap().view();
    assert_eq!(dv.title.iter().map(|s| s.text.as_str()).collect::<String>(), "Submit your comments on #418?");
    assert!(dv.field.is_some());
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_none());
    assert!(waiting(&p).is_empty());
    // Again, a summary typed, then ⌥↩: submitted.
    p.key(&Key::Enter, Mods { alt: true, ..Mods::default() });
    p.key(&Key::Tab, shift());
    p.key(&Key::Char("k".into()), Mods::default());
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_some() && waiting(&p).is_empty(), "Return is a new line in the summary");
    p.key(&Key::Enter, Mods { alt: true, ..Mods::default() });
    assert!(p.dialog.is_none());
    assert_eq!(waiting(&p), [(WRITE_LANE, "rv-submit")]);
    // Done: the detail, the lists and GitHub are read again.
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "rv-submit", Ok((418u32, Ok::<_, Error>(()))));
    let w = waiting(&p);
    assert!(w.contains(&(PULL_LANE, "pr-detail")) && w.contains(&(LIST_LANE, "prs-open")), "{w:?}");
    // Submitted: no pending review until the detail says there is one.
    assert!(!review(&p).bar.unwrap().pending);
    p.click_action(DISCARD);
    assert!(p.dialog.is_none());
    // A pending review started since (another one than was submitted).
    let mut again = detail(&t);
    again.pending_review.as_mut().unwrap().id = "PRR_started_since".into();
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, again)));
    // Discard: danger, asked; Return cancels; ⌘⌫ discards.
    drop_tasks(&mut p);
    p.click_action(DISCARD);
    let dv = p.dialog.as_ref().unwrap().view();
    assert_eq!(dv.confirm.keys.as_deref(), Some("⌘⌫"));
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_none() && waiting(&p).is_empty());
    p.click_action(DISCARD);
    p.key(&Key::Backspace, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "rv-discard")]);
}

#[test]
fn approve_on_someone_elses_pull_request() {
    let t = Temp::new("rv-approve");
    let mut d = detail(&t);
    d.summary.viewer_is_author = false;
    let mut p = reviewing(&t, d);
    drop_tasks(&mut p);
    assert!(review(&p).bar.unwrap().buttons.iter().all(|b| !b.button.disabled));
    p.click_action(SUBMIT_APPROVE);
    let dv = p.dialog.as_ref().unwrap().view();
    assert_eq!(dv.title.iter().map(|s| s.text.as_str()).collect::<String>(), "Approve #418?");
    assert_eq!(dv.confirm.kind, crate::ui::git::ButtonKind::Primary);
    p.key(&Key::Enter, Mods::default());
    assert!(p.dialog.is_none() && waiting(&p).is_empty());
    p.key(&Key::Enter, Mods { shift: true, ..cmd() });
    assert_eq!(p.dialog.as_ref().unwrap().view().confirm.label, "Request changes");
    p.key(&Key::Enter, Mods { shift: true, ..cmd() });
    assert_eq!(waiting(&p), [(WRITE_LANE, "rv-submit")]);
}

#[test]
fn viewed_shows_at_once_and_comes_back_when_refused() {
    let t = Temp::new("rv-viewed");
    let mut p = reviewing(&t, detail(&t));
    to_file(&mut p, CELL);
    drop_tasks(&mut p);
    key(&mut p, "v");
    // Marked at once, and on to the next file not viewed.
    let v = review(&p);
    assert_eq!(v.head.totals.unwrap().viewed, 3);
    assert_eq!(shown_file(&v), "docs/csv.md");
    assert_eq!(waiting(&p), [(WRITE_LANE, "rv-viewed")]);
    drop_tasks(&mut p);
    // GitHub refuses: back to not viewed, with why.
    give(&mut p, WRITE_LANE, "rv-viewed", Ok((418u32, CELL.to_string(), 1u64, Err::<(), _>(Error::Other("Resource not accessible".into())))));
    let v = review(&p);
    assert_eq!(v.head.totals.unwrap().viewed, 2);
    assert_eq!(v.banner.map(|b| b.strong), Some("Viewed mark not saved.".into()));
    // A file marked twice (`v`, then its box in the tree, which does not
    // move on): the answer to the first is dropped.
    key(&mut p, "v");
    assert_eq!(review(&p).head.totals.unwrap().viewed, 3);
    let slot = tree(&review(&p)).iter().position(|r| r.ends_with("csv.md [x]")).unwrap();
    p.click_action(review::TREE_BOX + slot as u8);
    assert_eq!(review(&p).head.totals.unwrap().viewed, 2);
    drop_tasks(&mut p);
    give(&mut p, WRITE_LANE, "rv-viewed", Ok((418u32, "docs/csv.md".to_string(), 2u64, Err::<(), _>(Error::Other("late".into())))));
    assert_eq!(review(&p).head.totals.unwrap().viewed, 2, "the second mark stands");
    give(&mut p, WRITE_LANE, "rv-viewed", Ok((418u32, "docs/csv.md".to_string(), 3u64, Ok::<(), Error>(()))));
    assert_eq!(review(&p).head.totals.unwrap().viewed, 2);
}

#[test]
fn stale_answers_are_dropped() {
    let t = Temp::new("rv-stale");
    let mut p = reviewing(&t, detail(&t));
    let before = review(&p);
    // Files for another pull request, or another head: dropped.
    let mut fs = files();
    fs.files.truncate(1);
    give(&mut p, FILES_LANE, "rv-files", Ok((412u32, None::<String>, fs.clone())));
    give(&mut p, FILES_LANE, "rv-files", Ok((418u32, Some("0000old".to_string()), fs)));
    assert_eq!(review(&p).head.totals, before.head.totals);
    give(&mut p, DIFF_LANE, "rv-diff", Ok((418u32, Some("0000old".to_string()), Arc::new(Diff::default()))));
    assert_eq!(rows(&review(&p)), rows(&before));
    // A new head: both read again.
    drop_tasks(&mut p);
    let mut d = detail(&t);
    d.head_sha = "b4d00d".into();
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    let w = waiting(&p);
    assert!(w.contains(&(FILES_LANE, "rv-files")) && w.contains(&(DIFF_LANE, "rv-diff")), "{w:?}");
}

#[test]
fn offline_reads_but_does_not_write() {
    let t = Temp::new("rv-offline");
    let mut p = reviewing(&t, detail(&t));
    drop_tasks(&mut p);
    p.env.github.access = Access::Offline("error connecting to api.github.com".into());
    let v = review(&p);
    assert_eq!(v.banner.as_ref().map(|b| b.strong.as_str()), Some("Offline."));
    assert!(v.stale);
    assert!(v.bar.unwrap().buttons.iter().all(|b| b.button.disabled));
    key(&mut p, "n");
    assert_eq!(shown_file(&review(&p)), "crates/nyx-term/src/csv/detect.rs", "moving still works");
    key(&mut p, "v");
    assert!(waiting(&p).is_empty());
    assert_eq!(review(&p).banner.map(|b| b.strong), Some("Not marked.".into()));
}

#[test]
fn the_anchor_of_a_file_on_github() {
    let hex = |b: [u8; 32]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    assert_eq!(hex(sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(hex(sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let long = vec![b'a'; 1000];
    assert_eq!(hex(sha256(&long)), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
    assert!(file_url("https://github.com/o/r/pull/1", "a.rs").starts_with("https://github.com/o/r/pull/1/files#diff-"));
}

#[test]
fn the_sheet_has_a_review_group_and_the_footer_its_keys() {
    let t = Temp::new("rv-sheet");
    let p = reviewing(&t, detail(&t));
    let groups = p.sheet_groups();
    let rv = groups.iter().find(|g| g.title == "Review").unwrap();
    for (k, w) in [("⌘↩", "Approve"), ("⇧⌘↩", "Request changes"), ("⌥↩", "Comment"), ("v", "Mark file viewed")] {
        assert!(rv.rows.iter().any(|(ks, what)| ks == &[k.to_string()] && what == w), "{k}");
    }
    let words: Vec<String> = p.view(1.0).screen.footer.iter().map(|h| h.word.clone()).collect();
    assert_eq!(words, ["next/prev file", "next/prev change", "viewed", "comment on line", "unified/split", "filter files", "close review"]);
}

fn composer(p: &Panel) -> Option<crate::ui::git::review::Composer> {
    rows(&review(p)).into_iter().find_map(|r| match r {
        Row::Composer(c) => Some(c),
        _ => None,
    })
}

/// The row under the composer, and the composer: it is right under the
/// line its draft is for.
fn composer_under(p: &Panel) -> Option<(Row, crate::ui::git::review::Composer)> {
    let rs = rows(&review(p));
    let k = rs.iter().position(|r| matches!(r, Row::Composer(_)))?;
    let Row::Composer(c) = rs[k].clone() else { unreachable!() };
    Some((rs[k.checked_sub(1)?].clone(), c))
}

#[test]
fn the_comment_box_stays_with_its_line_or_lets_the_keys_go() {
    let t = Temp::new("rv-composer");
    let mut d = detail(&t);
    d.threads.clear();
    let head = d.head_sha.clone();
    let mut p = reviewing(&t, d);
    to_file(&mut p, CELL);
    key(&mut p, "j");
    key(&mut p, "j");
    p.key(&Key::Right, Mods::default());
    key(&mut p, "c");
    key(&mut p, "h");
    let (above, c) = composer_under(&p).unwrap();
    assert_eq!(c.title, "Comment on line 29 · new side");
    assert!(matches!(above, Row::Pair { right: Some(ref h), .. } if h.number == Some(29)), "{above:?}");
    // The diff read again (a push): the cursor is gone, the box is not;
    // it is still under line 29 and still takes the keys.
    give(&mut p, DIFF_LANE, "rv-diff", Ok((418u32, Some(head.clone()), diff())));
    assert!(p.editing());
    let (above, _) = composer_under(&p).unwrap();
    assert!(matches!(above, Row::Pair { right: Some(ref h), .. } if h.number == Some(29)), "{above:?}");
    key(&mut p, "i");
    assert_eq!(composer(&p).unwrap().field.area.lines, ["hi"]);
    // Another file clicked in the tree: the box is out of sight, so the
    // keys are not its own; `j` moves, it does not type.
    let slot = tree(&review(&p)).iter().position(|r| r.ends_with("detect.rs [x]")).unwrap();
    p.click_action(review::TREE + slot as u8);
    assert!(!p.editing());
    key(&mut p, "j");
    // Back on the file, the box shows again with its draft, not focused.
    to_file(&mut p, CELL);
    let c = composer(&p).unwrap();
    assert_eq!(c.field.area.lines, ["hi"]);
    assert!(!c.field.focused);
    // A click in it gives it the keys again.
    p.click_action(review::FIELD);
    assert!(p.editing());
    // The diff read again without line 29: no box, and no keys taken.
    let moved = DIFF.replace("@@ -28,4 +28,4 @@", "@@ -128,4 +128,4 @@");
    give(&mut p, DIFF_LANE, "rv-diff", Ok((418u32, Some(head), Arc::new(parse_diff(moved.as_bytes(), DiffLimits::default())))));
    assert!(composer(&p).is_none());
    assert!(!p.editing());
    drop_tasks(&mut p);
    p.key(&Key::Enter, cmd());
    assert!(!waiting(&p).contains(&(WRITE_LANE, "rv-comment")), "⌘↩ sends no comment from a box out of sight");
}

#[test]
fn a_reply_box_of_a_thread_resolved_away_lets_the_keys_go() {
    let t = Temp::new("rv-reply-gone");
    let mut p = reviewing(&t, threaded(&t));
    to_file(&mut p, CELL);
    for _ in 0..3 {
        key(&mut p, "j");
    }
    key(&mut p, "r");
    assert!(p.editing());
    // Someone resolves it; the detail is read again.
    let mut d = threaded(&t);
    for th in &mut d.threads {
        th.resolved = true;
    }
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    assert!(!p.editing());
}

#[test]
fn a_review_confirmed_after_a_push_is_not_submitted() {
    let t = Temp::new("rv-pinned");
    let mut d = detail(&t);
    d.summary.viewer_is_author = false;
    let mut p = reviewing(&t, d.clone());
    drop_tasks(&mut p);
    p.click_action(SUBMIT_APPROVE);
    assert!(p.dialog.is_some());
    // A push, read while the dialog is open.
    let mut pushed = d.clone();
    pushed.head_sha = "c0ffee0000000000000000000000000000000000".into();
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, pushed)));
    drop_tasks(&mut p);
    p.key(&Key::Enter, cmd());
    assert!(p.dialog.is_none());
    assert!(!waiting(&p).contains(&(WRITE_LANE, "rv-submit")), "{:?}", waiting(&p));
    assert_eq!(review(&p).banner.map(|b| b.strong), Some("Review not submitted.".into()));
    // Asked again, for the head shown: submitted, once.
    p.click_action(SUBMIT_APPROVE);
    p.key(&Key::Enter, cmd());
    assert!(waiting(&p).contains(&(WRITE_LANE, "rv-submit")), "{:?}", waiting(&p));
    p.click_action(SUBMIT_APPROVE);
    assert!(p.dialog.is_none(), "not asked again while it is on its way");
}

/// Runs the submit the panel started with a gh that answers `answer` and
/// keeps what it was sent: the variables of the one call made.
fn submitted(t: &Temp, p: &mut Panel, answer: &str) -> serde_json::Value {
    let script = format!("#!/bin/sh\ncat >> '{d}/sent'\nprintf '%s' '{answer}'\n", d = t.0.display());
    std::fs::write(t.0.join("gh"), script).unwrap();
    let task = {
        let mut ts = p.manual.tasks.lock().unwrap();
        let i = ts.iter().position(|t| t.lane() == WRITE_LANE && t.tag() == "rv-submit").expect("a submit started");
        ts.remove(i)
    };
    let (n, r) = task.run().take::<(u32, Result<(), Error>)>().unwrap();
    assert_eq!((n, r), (418, Ok(())));
    let sent: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(t.0.join("sent")).unwrap()).expect("one call, the mutation");
    sent["variables"].clone()
}

#[test]
fn a_review_is_submitted_on_the_head_the_dialog_showed() {
    let t = Temp::new("rv-commit");
    let mut d = detail(&t);
    d.summary.viewer_is_author = false;
    d.pending_review = None;
    let (id, head) = (d.summary.id.clone(), d.head_sha.clone());
    let mut p = reviewing(&t, d);
    drop_tasks(&mut p);
    p.click_action(SUBMIT_APPROVE);
    p.key(&Key::Enter, cmd());
    let sent = submitted(&t, &mut p, r#"{"data":{"addPullRequestReview":{"pullRequestReview":{"state":"APPROVED"}}}}"#);
    assert_eq!(sent, serde_json::json!({ "input": { "pullRequestId": id, "commitOID": head, "event": "APPROVE" } }));
}

#[test]
fn the_pending_review_the_dialog_named_is_the_one_submitted() {
    let t = Temp::new("rv-submit-named");
    let d = detail(&t);
    let named = d.pending_review.clone().unwrap().id;
    let mut p = reviewing(&t, d);
    drop_tasks(&mut p);
    p.key(&Key::Enter, Mods { alt: true, ..Mods::default() });
    p.key(&Key::Enter, Mods { alt: true, ..Mods::default() });
    // Its id is sent as named, never read again from GitHub (the gh here
    // would answer a read with nothing usable).
    let sent = submitted(&t, &mut p, r#"{"data":{"submitPullRequestReview":{"pullRequestReview":{"state":"COMMENTED"}}}}"#);
    assert_eq!(sent, serde_json::json!({ "input": { "pullRequestReviewId": named, "event": "COMMENT" } }));
}

#[test]
fn a_discard_is_of_the_pending_review_the_dialog_named() {
    let t = Temp::new("rv-discard-pinned");
    let mut p = reviewing(&t, detail(&t));
    drop_tasks(&mut p);
    p.click_action(DISCARD);
    assert!(p.dialog.is_some());
    // Submitted on the web and a new one started: another pending review.
    let mut d = detail(&t);
    d.pending_review.as_mut().unwrap().id = "PRR_other".into();
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    drop_tasks(&mut p);
    p.key(&Key::Backspace, cmd());
    assert!(waiting(&p).is_empty(), "{:?}", waiting(&p));
    assert_eq!(review(&p).banner.map(|b| b.strong), Some("Not discarded.".into()));
}

#[test]
fn a_reply_on_its_way_is_not_sent_again_after_another_review() {
    let t = Temp::new("rv-inflight");
    let mut p = reviewing(&t, threaded(&t));
    to_file(&mut p, CELL);
    for _ in 0..3 {
        key(&mut p, "j");
    }
    key(&mut p, "r");
    key(&mut p, "o");
    drop_tasks(&mut p);
    p.key(&Key::Enter, cmd());
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "rv-reply")]);
    // Another reply of #418's, answered while #412's review shows.
    let key_ = Draft::Reply { thread: "PRRT_elsewhere".into() };
    // To #412's review and back to #418's, the reply still out.
    back_to_list(&mut p);
    key(&mut p, "j");
    p.key(&Key::Enter, Mods::default());
    let mut d = detail(&t);
    d.summary.number = 412;
    give(&mut p, PULL_LANE, "pr-detail", Ok((412u32, d)));
    p.key(&Key::Char("R".into()), shift());
    assert_eq!(p.stacks[1].top().page, Page::Detail("412:review".into()));
    // #418's failure is not said on #412's review.
    give(&mut p, WRITE_LANE, "rv-reply", Ok((418u32, key_.clone(), Err::<(), Error>(Error::Other("boom".into())))));
    assert_eq!(review(&p).banner, None);
    back_to_list(&mut p);
    key(&mut p, "k");
    p.key(&Key::Enter, Mods::default());
    let d = threaded(&t);
    let head = d.head_sha.clone();
    give(&mut p, PULL_LANE, "pr-detail", Ok((418u32, d)));
    p.key(&Key::Char("R".into()), shift());
    give(&mut p, FILES_LANE, "rv-files", Ok((418u32, Some(head.clone()), files())));
    give(&mut p, DIFF_LANE, "rv-diff", Ok((418u32, Some(head), diff())));
    to_file(&mut p, CELL);
    for _ in 0..3 {
        key(&mut p, "j");
    }
    drop_tasks(&mut p);
    key(&mut p, "r");
    assert!(p.editing());
    assert_eq!(composer_or_card_field(&p), ["o"], "the draft is kept");
    p.key(&Key::Enter, cmd());
    assert!(!waiting(&p).contains(&(WRITE_LANE, "rv-reply")), "{:?}", waiting(&p));
}

/// The lines of the reply field in a thread's card.
fn composer_or_card_field(p: &Panel) -> Vec<String> {
    rows(&review(p))
        .into_iter()
        .find_map(|r| match r {
            Row::Thread(c) => c.parts.into_iter().find_map(|(_, l)| match l {
                CardLine::Field(f) => Some(f.area.lines),
                _ => None,
            }),
            _ => None,
        })
        .unwrap_or_default()
}

/// A thread's comment in the review shows as GitHub renders it: its fold
/// opens and shuts with a click, its link opens on GitHub.
#[test]
fn thread_cards_render_bodies_and_their_folds_open() {
    let t = Temp::new("rv-rich");
    let mut d = threaded(&t);
    let th = d.threads.iter_mut().find(|th| th.line.is_some() && !th.resolved).unwrap();
    th.comments[0].body = "See [the docs](https://example.com/docs).\n\n<details><summary>More</summary>\n\nHidden **detail** here.\n\n</details>\n".into();
    let mut p = reviewing(&t, d);
    to_file(&mut p, CELL);
    p.set_window(1440.0, 2000.0);
    let lines = |p: &Panel| -> Vec<crate::ui::git::rich::RichLine> {
        rows(&review(p))
            .into_iter()
            .filter_map(|r| if let Row::Thread(c) = r { Some(c) } else { None })
            .flat_map(|c| c.parts.into_iter().filter_map(|(_, l)| if let CardLine::Rich(l) = l { Some(l) } else { None }))
            .collect()
    };
    let stop = |p: &Panel, what: &str| lines(p).iter().find_map(|l| l.runs().find(|r| r.stop.is_some() && r.text.contains(what)).and_then(|r| r.stop)).unwrap();
    assert!(!lines(&p).iter().any(|l| l.text().contains("detail")));
    let more = stop(&p, "More");
    assert_eq!(p.click_link(more), Outcome::Handled);
    assert!(lines(&p).iter().any(|l| l.text().contains("detail")), "the fold opened");
    let more = stop(&p, "More");
    p.click_link(more);
    assert!(!lines(&p).iter().any(|l| l.text().contains("detail")), "and shut");
    let docs = stop(&p, "docs");
    assert_eq!(p.click_link(docs), Outcome::OpenUrl("https://example.com/docs".into()));
}

/// ⇧J / ⇧K choose a range of lines from where the cursor was, lit in the
/// diff; `c` comments on all of them (GitHub's start line and side), Esc
/// lets the range go and keeps the review; a plain `j` starts afresh.
#[test]
fn a_comment_on_a_range_of_lines() {
    let t = Temp::new("rv-range");
    let mut d = detail(&t);
    d.threads.clear();
    d.pending_review = None;
    let mut p = reviewing(&t, d);
    to_file(&mut p, CELL);
    drop_tasks(&mut p);
    key(&mut p, "j");
    key(&mut p, "j");
    p.key(&Key::Right, Mods::default());
    p.key(&Key::Char("J".into()), shift());
    let lit = |p: &Panel| rows(&review(p)).into_iter().filter(|r| matches!(r, Row::Pair { cursor: Some(_), .. } | Row::Line { cursor: true, .. })).count();
    assert_eq!(lit(&p), 2);
    // Esc: the range goes, the review stays.
    p.key(&Key::Escape, Mods::default());
    assert_eq!(p.stacks[1].top().page, Page::Detail("418:review".into()));
    assert_eq!(lit(&p), 1);
    key(&mut p, "k");
    p.key(&Key::Char("J".into()), shift());
    key(&mut p, "c");
    assert!(p.editing());
    assert_eq!(composer(&p).unwrap().title, "Comment on lines 29–30 · new side");
    key(&mut p, "x");
    p.key(&Key::Enter, cmd());
    assert_eq!(waiting(&p), [(WRITE_LANE, "rv-comment")]);
    drop_tasks(&mut p);
    let pending = PendingReview { id: "PRR_1".into(), body: String::new(), comments: 1, files: 1 };
    let key_ = Draft::Line { number: 418, path: CELL.into(), side: Side::Right, line: 30, start: Some((Side::Right, 29)) };
    give(&mut p, WRITE_LANE, "rv-comment", Ok((418u32, key_, Ok::<_, Error>(pending))));
    assert!(!p.editing(), "sent: the field closes");
    // A plain `j`: one line again.
    key(&mut p, "j");
    assert_eq!(lit(&p), 1);
}

/// A line comment opened near the bottom of a short window scrolls into
/// view with its field, whole, with no wheel or other event.
#[test]
fn the_comment_box_scrolls_into_view() {
    let t = Temp::new("rv-reveal");
    let mut d = detail(&t);
    d.threads.clear();
    let mut p = reviewing(&t, d);
    p.set_window(1440.0, 560.0);
    to_file(&mut p, CELL);
    // The cursor to the last line in view.
    for _ in 0..40 {
        key(&mut p, "j");
    }
    p.key(&Key::Right, Mods::default());
    key(&mut p, "c");
    let DiffPart::Diff(a) = review(&p).diff else { panic!() };
    let bottom = a.rows.iter().map(|(y, r)| y + crate::ui::git::review::row_height(r)).fold(0.0, f32::max);
    let (y, c) = a.rows.iter().find_map(|(y, r)| if let Row::Composer(c) = r { Some((*y, c.clone())) } else { None }).unwrap_or_else(|| panic!("the box is in view: {:?}", a.rows.iter().map(|(y, r)| (*y, std::mem::discriminant(r))).collect::<Vec<_>>()));
    assert!(y >= -0.5 && y + c.height <= bottom + 0.5, "whole: {y} + {} in {bottom}", c.height);
    assert!(c.field.focused);
}

/// A resolved thread under its line is folded to "N comments" with Show
/// N comments, which opens it to read them; Hide (or `z`) folds it again.
#[test]
fn a_resolved_thread_in_the_review_opens() {
    use crate::ui::git::review::CardLine;
    let t = Temp::new("rv-resolved");
    let mut d = threaded(&t);
    for th in &mut d.threads {
        th.resolved = true;
    }
    let mut p = reviewing(&t, d);
    to_file(&mut p, CELL);
    let cards = |p: &Panel| rows(&review(p)).into_iter().filter_map(|r| if let Row::Thread(c) = r { Some(c) } else { None }).collect::<Vec<_>>();
    let heads = |c: &crate::ui::git::review::Card| c.parts.iter().filter(|(_, l)| matches!(l, CardLine::Head { .. })).count();
    let fold = |c: &crate::ui::git::review::Card| c.parts.iter().find_map(|(_, l)| if let CardLine::Actions { fold: Some(f), .. } = l { Some(f.clone()) } else { None });
    let cs = cards(&p);
    assert!(!cs.is_empty(), "a thread under its line");
    assert!(cs.iter().all(|c| heads(c) == 0), "folded");
    let f = fold(&cs[0]).expect("Show N comments");
    assert!(f.button.label.starts_with("Show "), "{}", f.button.label);
    p.click_action(f.action);
    let c = cards(&p).into_iter().find(|c| heads(c) > 0).expect("opened");
    assert_eq!(fold(&c).map(|f| f.button.label), Some("Hide".to_string()));
    // `z` opens or folds (the line's thread, else the file's).
    let open = |p: &Panel| cards(p).iter().map(heads).sum::<usize>();
    let before = open(&p);
    key(&mut p, "z");
    assert_ne!(open(&p), before, "z changed what is open");
}
