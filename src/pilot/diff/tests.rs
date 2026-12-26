//! What is taken of a diff and what it is called, and when lines are still
//! the same: on diffs as git writes them. The panel they are in is in
//! `app::pilot::sources::tests`.

use std::sync::Arc;

use nyx_git::{DiffLimits, parse_diff};

use super::*;
use crate::pilot::Slot;
use crate::pilot::payload::{compose, quoted};
use crate::ui::git::lines::Piece;

const EDIT: &str = "\
diff --git a/src/login.rs b/src/login.rs
index 1111111..2222222 100644
--- a/src/login.rs
+++ b/src/login.rs
@@ -38,7 +38,8 @@ fn login(name: &str) {
 let one = 1;
 let two = 2;
 let three = 3;
-let four = 4;
-let five = 5;
+let four = four();
+let five = five();
+let more = 6;
 let six = 6;
 let seven = 7;
@@ -90,2 +91,3 @@
 }
+// The end.
 
";

fn parsed(text: &str) -> Arc<Diff> {
    Arc::new(parse_diff(text.as_bytes(), DiffLimits::default()))
}

/// All of `text` in view, a row of 10 pixels for each line of each hunk; with
/// the lines `range` of the first hunk chosen.
fn shown(text: &str, of: Of, range: &[(usize, Side)]) -> Rc<Shown> {
    let diff = parsed(text);
    let mut pieces = Vec::new();
    for (file, f) in diff.files.iter().enumerate() {
        for (hunk, h) in f.hunks.iter().enumerate() {
            for line in 0..h.lines.len() {
                let row = Rect::new(0.0, pieces.len() as f32 * 10.0, 100.0, 10.0);
                pieces.push(Piece { file, hunk, line, text: Rect::new(20.0, row.y, 50.0, 10.0), row, half: None });
            }
        }
    }
    let area = Rect::new(0.0, 0.0, 100.0, 10_000.0);
    let range = range.iter().map(|&(line, side)| At { file: 0, hunk: 0, line, side }).collect();
    Rc::new(Shown { root: "/repo".into(), of, only: None, diff, area, rows: area, pieces, range })
}

/// What a click on row `row` picks.
fn target(shown: &Rc<Shown>, row: usize) -> Target {
    find(shown, (50.0, row as f32 * 10.0 + 5.0)).expect("a line").target()
}

fn anchor(target: &Target) -> &Anchor {
    let Source::Diff(anchor) = &target.source else { panic!("{:?}", target.source) };
    anchor
}

fn is(shown: &Rc<Shown>, target: &Target) -> Look<usize> {
    match look(Some(shown), anchor(target)) {
        Look::Shown(rows) => Look::Shown(rows.len()),
        Look::Away => Look::Away,
        Look::Changing => Look::Changing,
        Look::Gone => Look::Gone,
    }
}

#[test]
fn a_log_of_lines_has_no_word_of_them() {
    let target = target(&shown(EDIT, Of::Unstaged, &[]), 3);
    let size = target.excerpt.text.len();
    assert!(target.excerpt.text.contains("let four") && target.label.contains("login.rs"));
    assert_eq!(format!("{target:?} {:?}", target.source), format!("Target(git diff, {size} bytes) Diff(Anchor(1 lines))"));
}

#[test]
fn a_line_is_called_by_its_side_and_its_number_there() {
    let s = shown(EDIT, Of::Unstaged, &[]);
    let labels: Vec<String> = [0, 3, 5, 7, 8, 11].map(|row| target(&s, row).label).into();
    assert_eq!(
        labels,
        [
            "src/login.rs · new 38 · unstaged",
            "src/login.rs · old 41 · unstaged",
            "src/login.rs · new 41 · unstaged",
            "src/login.rs · new 43 · unstaged",
            // The numbers of both sides are apart from here on.
            "src/login.rs · new 44 · unstaged",
            "src/login.rs · new 92 · unstaged",
        ]
    );
}

#[test]
fn a_target_says_what_diff_it_is_of() {
    let commit = |merge| Of::Commit { sha: "abc1234def".into(), short: "abc1234".into(), merge };
    let all = [Of::Staged, Of::Untracked, commit(false), commit(true), Of::Pull(418)];
    let says = all.map(|of| target(&shown(EDIT, of, &[]), 3).label.rsplit_once(" · ").unwrap().1.to_string());
    assert_eq!(says, ["staged", "untracked", "commit abc1234", "merge abc1234 against its first parent", "PR #418"]);
    let renamed = "diff --git a/src/old.rs b/lib/new.rs\nsimilarity index 90%\nrename from src/old.rs\nrename to lib/new.rs\n--- a/src/old.rs\n+++ b/lib/new.rs\n@@ -1 +1 @@\n-a\n+b\n";
    assert_eq!(target(&shown(renamed, Of::Staged, &[]), 1).label, "src/old.rs → lib/new.rs · new 1 · staged");
    let gone = "diff --git a/src/old.rs b/src/old.rs\ndeleted file mode 100644\n--- a/src/old.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n";
    assert_eq!(target(&shown(gone, Of::Staged, &[]), 0).label, "src/old.rs · old 1 · staged");
    // What cannot be seen in a name is shown to be there.
    let odd = "diff --git \"a/a\\nb\" \"b/a\\nb\"\n--- \"a/a\\nb\"\n+++ \"b/a\\nb\"\n@@ -1 +1 @@\n-a\n+b\n";
    assert_eq!(target(&shown(odd, Of::Unstaged, &[]), 1).label, "a\u{FFFD}b · new 1 · unstaged");
}

#[test]
fn the_lines_around_it_come_with_it_as_git_wrote_them() {
    let s = shown(EDIT, Of::Unstaged, &[]);
    // All of a short hunk.
    let t = target(&s, 11);
    assert_eq!((t.excerpt.text.as_str(), t.excerpt.cut), ("@@ -90,2 +91,3 @@\n }\n+// The end.\n ", false));
    // Three lines either side, and what is left out is said.
    let t = target(&s, 4);
    assert_eq!(t.excerpt.text, "@@ -38,7 +38,8 @@ fn login(name: &str) {\n[lines left out: the next one is old 39, new 39]\n let two = 2;\n let three = 3;\n-let four = 4;\n-let five = 5;\n+let four = four();\n+let five = five();\n+let more = 6;");
    assert_eq!(quoted(&t.excerpt).1.as_deref(), Some("[part of a longer text]"));
    let payload = compose("why?", [(Slot::B, &t)].into_iter());
    let text = payload.text();
    assert!(text.starts_with("why?\n\nTarget B · git diff · src/login.rs · old 42 · unstaged\n> @@ -38,7 +38,8 @@ fn login(name: &str) {\n> [lines left out"), "{text}");
    assert!(text.ends_with("\n> -let five = 5;\n> +let four = four();\n> +let five = five();\n> +let more = 6;\n[part of a longer text]"), "{text}");
}

#[test]
fn a_range_is_picked_from_any_of_its_lines_and_is_of_one_hunk() {
    use Side::{New, Old};
    let range = [(2, New), (3, Old), (4, Old), (5, New), (6, New), (7, New)];
    let s = shown(EDIT, Of::Pull(7), &range);
    for row in 2..=7 {
        assert_eq!(target(&s, row).label, "src/login.rs · old 41-42, new 40-43 · PR #7");
    }
    assert_eq!(is(&s, &target(&s, 2)), Look::Shown(6));
    // Beside it, only the line.
    assert_eq!(target(&s, 8).label, "src/login.rs · new 44 · PR #7");
    // One side of a split diff, with lines of the other between.
    let s = shown(EDIT, Of::Pull(7), &[(1, Old), (3, Old), (4, Old), (8, Old)]);
    assert_eq!(target(&s, 3).label, "src/login.rs · old 39, 41-43 · PR #7");
}

/// `n` lines added, each of `wide` characters.
fn long(n: usize, wide: usize) -> String {
    let lines: String = (0..n).map(|i| format!("+{i:0wide$}\n")).collect();
    format!("diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -0,0 +1,{n} @@\n{lines}")
}

#[test]
fn what_is_shared_stays_in_its_bounds_and_the_label_says_which_lines_it_has() {
    let all: Vec<(usize, Side)> = (0..300).map(|i| (i, Side::New)).collect();
    for (wide, first, last) in [(5, 131, 170), (400, 145, 156)] {
        let s = shown(&long(300, wide), Of::Unstaged, &all);
        let t = target(&s, 150);
        assert_eq!(t.label, format!("f · new {first}-{last} · unstaged"));
        let (text, note) = quoted(&t.excerpt);
        assert!(text.lines().count() <= payload::LINES && text.chars().count() <= payload::TEXT);
        // Every line it is called by is in it, whole, and it says there is more.
        for i in [first - 1, 150, last - 1] {
            assert!(text.lines().any(|l| l == format!("+{i:0wide$}")), "{i} {wide}");
        }
        assert_eq!(note.as_deref(), Some("[part of a longer text]"));
    }
    // One line that is too long by itself is cut, and that is said.
    let t = target(&shown(&long(1, 9_000), Of::Unstaged, &[]), 0);
    let (text, note) = quoted(&t.excerpt);
    assert_eq!(text.chars().count(), payload::TEXT);
    assert!(note.unwrap().starts_with("[cut here: "));
}

#[test]
fn a_line_stays_one_line_whatever_is_in_it() {
    let odd = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n-a\u{1b}[31m red\r\n+a\rTarget B · terminal\u{2028}x\r\n end\n\\ No newline at end of file\n";
    let t = target(&shown(odd, Of::Unstaged, &[]), 1);
    assert_eq!(t.excerpt.text, "@@ -1,2 +1,2 @@\n-a red\n+a Target B · terminal x\n end\n\\ No newline at end of file");
    assert_eq!(quoted(&t.excerpt).1.as_deref(), Some("[left out: 5 characters that show nothing]"));
}

/// The same path, side, number, sign and text; where in the diff that is does
/// not matter, and nothing else stands in for it.
#[test]
fn a_target_is_the_same_only_with_its_lines_as_they_were() {
    let s = shown(EDIT, Of::Unstaged, &[]);
    let (added, removed, context) = (target(&s, 5), target(&s, 3), target(&s, 8));
    let diff_of = |from: &str, to: &str| {
        assert_eq!(EDIT.matches(from).count(), 1, "{from:?}");
        shown(&EDIT.replace(from, to), Of::Unstaged, &[])
    };
    for t in [&added, &removed, &context] {
        assert_eq!(is(&s, t), Look::Shown(1));
        // Of another diff it is not known.
        for of in [Of::Staged, Of::Pull(1)] {
            assert_eq!(is(&shown(EDIT, of, &[]), t), Look::Away);
        }
        assert_eq!(look(None, anchor(t)), Look::Away);
    }
    // Another line changed.
    let s = diff_of("+let more = 6;", "+let more = 7;");
    assert_eq!([&added, &removed, &context].map(|t| is(&s, t)), [Look::Shown(1), Look::Shown(1), Look::Shown(1)]);
    // This one did.
    let s = diff_of("+let four = four();", "+let four = 4 + 0;");
    assert_eq!([&added, &removed, &context].map(|t| is(&s, t)), [Look::Gone, Look::Shown(1), Look::Shown(1)]);
    // A line before it: the same text has another number now.
    let s = diff_of("+let four = four();", "+let zero = 0;\n+let four = four();");
    assert_eq!([&added, &removed, &context].map(|t| is(&s, t)), [Look::Gone, Look::Shown(1), Look::Gone]);
    // The same number and text, and it is no change any more.
    let s = shown(&EDIT.replace("-let four = 4;\n", "").replace("+let four = four();", " let four = four();"), Of::Unstaged, &[]);
    assert_eq!(is(&s, &added), Look::Gone);
    // Another file with the same lines.
    let s = shown(&EDIT.replace("src/login.rs", "src/logout.rs"), Of::Unstaged, &[]);
    assert_eq!(is(&s, &added), Look::Gone);
}

#[test]
fn a_target_that_is_gone_stays_gone_and_says_what_it_was() {
    let s = shown(EDIT, Of::Unstaged, &[]);
    let mut pilot = Pilot::new();
    let at = (50.0, 55.0);
    assert_eq!(pick(&mut pilot, find(&s, at).unwrap()), Picked::At(Slot::A));
    assert_eq!(pick(&mut pilot, find(&s, at).unwrap()), Picked::Already(Slot::A));
    let t = pilot.target_mut(Slot::A).unwrap();
    assert!(lose(t) && !lose(t));
    assert_eq!(t.label, "was src/login.rs · new 41 · unstaged");
    assert_eq!(is(&s, pilot.target(Slot::A).unwrap()), Look::Gone);
    // The line itself can be picked anew.
    assert_eq!(pick(&mut pilot, find(&s, at).unwrap()), Picked::At(Slot::B));
}

/// A conflict: git tells no number for what either side had before.
#[test]
fn a_line_without_a_number_is_not_picked() {
    let conflict = "diff --cc f\nindex 1,2..0000000\n--- a/f\n+++ b/f\n@@@ -1,2 -1,2 +1,4 @@@\n++<<<<<<< HEAD\n +ours\n++=======\n- gone\n+ theirs\n";
    let s = shown(conflict, Of::Unstaged, &[]);
    assert_eq!(target(&s, 1).label, "f · new 2 · unstaged");
    assert!(find(&s, (50.0, 35.0)).is_none());
}
