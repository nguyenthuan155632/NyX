//! Pointing at the lines of a diff in the Git panel: the real panel on a
//! temporary repository, laid out as the window draws it, with the presses
//! going where `App::pilot_click` and `App::chrome_click` send them.

use std::collections::BTreeMap;

use super::*;
use crate::gitpanel::Section;
use crate::gitpanel::pointing::tests::{Bench, lines};
use crate::pilot::diff as rules;

const LOGIN: &str = "src/login.rs";

/// The panel on `src/login.rs`, not staged, and a draft with no target.
fn open(name: &str) -> (Desk, Pilot) {
    let mut bench = Bench::new(name);
    bench.open(LOGIN, 0);
    with(name, bench)
}

fn with(name: &str, bench: Bench) -> (Desk, Pilot) {
    let mut desk = Desk::new(&format!("diff-{name}"), 0);
    desk.git = Some(bench);
    let mut pilot = Pilot::new();
    pilot.edit(Edit::Insert("why?".into()));
    (desk, pilot)
}

impl Desk {
    fn bench(&mut self) -> &mut Bench {
        self.git.as_mut().unwrap()
    }

    /// Where `words` are drawn in the diff.
    pub(in crate::app::pilot) fn drawn(&self, words: &str) -> (f32, f32) {
        self.git.as_ref().unwrap().at(words, 0)
    }

    /// A left press at `pos` of the window, as the app sends it on: to the
    /// diff while Pilot picks, and else to the panel. What was picked, when
    /// it was the diff's. Its release goes to nobody either way.
    pub(in crate::app::pilot) fn press(&mut self, pilot: Option<&mut Pilot>, pos: (f32, f32)) -> Option<Picked> {
        let hit = self.bench().layout().hit(pos.0, pos.1);
        let taken = pilot.filter(|p| p.picks()).and_then(|pilot| {
            let place = takes(self.on(), hit, pos)?;
            Some(pick(pilot, self.on(), place, pos))
        });
        if taken.is_none() {
            self.bench().panel.press(hit, Instant::now());
            self.bench().run_jobs();
        }
        taken
    }

    /// Picks the line that has `words`.
    fn take(&mut self, pilot: &mut Pilot, words: &str) -> Picked {
        let pos = self.drawn(words);
        self.press(Some(pilot), pos).expect("the diff is there")
    }
}

/// The repository as git and the disk have it: the status, the index and the
/// text of each file.
fn state(bench: &Bench) -> (String, String, BTreeMap<String, Vec<u8>>) {
    let files = bench.git(&["ls-files", "-co"]);
    let text = |f: &str| (f.to_string(), std::fs::read(bench.work.join(f)).unwrap_or_default());
    (bench.git(&["status", "--porcelain=v2", "--branch"]), bench.git(&["ls-files", "--stage"]), files.lines().map(text).collect())
}

/// Points all over the diff: the middle and the ends of all that takes a
/// click in it, and a grid over it.
fn everywhere(bench: &Bench) -> Vec<(f32, f32)> {
    let area = bench.shown().area;
    let mut at = Vec::new();
    for (r, _) in bench.layout().hits {
        at.extend([0.02, 0.5, 0.98].map(|part| (r.x + r.w * part, r.y + r.h / 2.0)));
    }
    for row in 0..32 {
        at.extend((0..5).map(|col| (area.x + area.w * (col as f32 + 0.5) / 5.0, area.y + area.h * (row as f32 + 0.5) / 32.0)));
    }
    at.retain(|&(x, y)| area.contains(x, y));
    at
}

// ----- what is taken -------------------------------------------------------------

#[test]
fn an_added_a_removed_and_a_context_line_say_their_side_and_number() {
    let (mut desk, mut pilot) = open("sides");
    // The numbers are those of git, and not of the rows on the screen.
    let git = desk.bench().git(&["diff", "-U3", "--", LOGIN]);
    assert!(git.contains("@@ -38,8 +38,9 @@"), "{git}");
    assert_eq!(desk.take(&mut pilot, "let wide = 41;"), Picked::At(Slot::A));
    assert_eq!(desk.take(&mut pilot, "let line_42 = 42;"), Picked::At(Slot::B));
    assert_eq!(pilot.target(Slot::A).unwrap().label, "src/login.rs · new 41 · unstaged");
    assert_eq!(pilot.target(Slot::B).unwrap().label, "src/login.rs · old 42 · unstaged");
    // The lines around it are those of git, with their marks.
    let hunk = &git[git.find("@@ -38").unwrap()..];
    let header = hunk.lines().next().unwrap();
    for slot in Slot::ALL {
        let text = excerpt(&pilot, slot);
        let mut said = text.lines();
        assert_eq!(said.next(), Some(header));
        let rest: Vec<&str> = said.filter(|l| !l.starts_with("[lines left out")).collect();
        assert!(rest.len() > 4 && hunk.contains(&rest.join("\n")), "{text}");
    }
    assert_eq!(excerpt(&pilot, Slot::B).lines().nth(1), Some("[lines left out: the next one is old 39, new 39]"));
    assert!(pilot.target(Slot::B).unwrap().excerpt.cut);
    // Each lies over the text it is of, in the panel and nowhere else.
    let area = desk.bench().shown().rows;
    for (slot, words) in [(Slot::A, "let wide = 41;"), (Slot::B, "let line_42 = 42;")] {
        let Look::Shown(rows) = desk.look(&pilot, slot) else { panic!("it is in view") };
        let at = desk.drawn(words);
        assert!(rows.len() == 1 && rows[0].contains(at.0, at.1) && area.contains(rows[0].x, rows[0].y), "{rows:?}");
    }
    // The same line again is the same target, and another one asks.
    assert_eq!(desk.take(&mut pilot, "let wide = 41;"), Picked::Already(Slot::A));
    assert!(matches!(desk.take(&mut pilot, "let line_40 = 40;"), Picked::Asks(None)));
    assert_eq!(pilot.third().unwrap().label, "src/login.rs · new 40 · unstaged");
}

/// A line in place of another is a pair in the diff of a review, side by
/// side: each half is a line of its own.
#[test]
fn of_a_changed_line_each_half_is_the_line_on_that_side() {
    let (mut desk, mut pilot) = with("halves", Bench::review("halves"));
    let (old, new) = (desk.drawn("self.flags & 1"), desk.drawn("let wide = self.flags"));
    assert!(old.0 < new.0 && (old.1 - new.1).abs() < 1.0, "beside each other: {old:?} {new:?}");
    assert_eq!(desk.press(Some(&mut pilot), old), Some(Picked::At(Slot::A)));
    assert_eq!(desk.press(Some(&mut pilot), new), Some(Picked::At(Slot::B)));
    let label = |slot| pilot.target(slot).unwrap().label.clone();
    assert_eq!(label(Slot::A), "crates/nyx-term/src/grid/cell.rs · old 29 · PR #418");
    assert_eq!(label(Slot::B), "crates/nyx-term/src/grid/cell.rs · new 29 · PR #418");
    let whole = "@@ -28,4 +28,4 @@ impl Cell {\n     pub fn width(&self) -> u8 {\n-        self.flags & 1\n-        + 1\n+        let wide = self.flags & WIDE != 0;\n+        if wide { 2 } else { 1 }\n     }";
    assert_eq!((excerpt(&pilot, Slot::B), pilot.target(Slot::B).unwrap().excerpt.cut), (whole, false));
    let shorter = whole.strip_suffix("\n     }").unwrap();
    assert_eq!((excerpt(&pilot, Slot::A), pilot.target(Slot::A).unwrap().excerpt.cut), (shorter, true));
    // Each has its half for an outline.
    let places = Slot::ALL.map(|slot| {
        let target = pilot.target(slot).unwrap();
        let Look::Shown(outline) = look(desk.on(), target, Instant::now()) else { panic!("{}", target.label) };
        assert!(outline.on == Layer::Git);
        outline.pane
    });
    assert!(places[0].x + places[0].w <= places[1].x + 1.0, "{places:?}");
    // A line that is on both sides is the old one in the half of the old.
    let context: Vec<(f32, f32)> = (0..2).map(|nth| desk.bench().at("pub fn width", nth)).collect();
    let mut pilot = Pilot::new();
    for pos in context {
        desk.press(Some(&mut pilot), pos);
    }
    assert_eq!(Slot::ALL.map(|slot| pilot.target(slot).unwrap().label.split(" · ").nth(1).unwrap().to_string()), ["old 28", "new 28"]);
    // In one column they are lines under each other, and the same targets.
    desk.bench().key("d", false);
    let (old, new) = (desk.drawn("self.flags & 1"), desk.drawn("let wide = self.flags"));
    assert!(old.1 < new.1);
    assert!(matches!(desk.look(&pilot, Slot::B), Look::Shown(rows) if rows.len() == 1));
}

/// The range chosen in a review is taken from any of its lines.
#[test]
fn the_range_that_is_chosen_is_one_target() {
    let (mut desk, mut pilot) = with("range", Bench::review("range"));
    desk.bench().key("d", false);
    let first = desk.drawn("let wide = self.flags");
    desk.press(None, first);
    desk.bench().key("J", true);
    assert_eq!(desk.bench().shown().range.len(), 2);
    assert_eq!(desk.take(&mut pilot, "if wide { 2 }"), Picked::At(Slot::A));
    assert_eq!(pilot.target(Slot::A).unwrap().label, "crates/nyx-term/src/grid/cell.rs · new 29-30 · PR #418");
    assert!(matches!(desk.look(&pilot, Slot::A), Look::Shown(rows) if rows.len() == 2));
}

#[test]
fn a_target_says_which_diff_it_is_of() {
    let mut bench = Bench::new("kinds");
    bench.git(&["mv", "src/other.rs", "src/calls.rs"]);
    bench.change("src/calls.rs", "let line_30 = 30;", "let half = 30;");
    bench.git(&["add", "src/calls.rs"]);
    bench.change("src/calls.rs", "let line_31 = 31;", "let later = 31;");
    bench.write("src/new.rs", "fn new() {}\n");
    bench.read();
    let short = bench.git(&["rev-parse", "--short", "HEAD"]).trim().to_string();
    let (mut desk, _) = with("kinds", bench);
    let mut labels = Vec::new();
    let mut take = |desk: &mut Desk, words: &str| {
        let mut pilot = Pilot::new();
        assert_eq!(desk.take(&mut pilot, words), Picked::At(Slot::A));
        labels.push(pilot.target(Slot::A).unwrap().label.clone());
        pilot
    };
    // The file is in the list twice: what is staged first.
    let rows: Vec<bool> = [0, 1].map(|nth| {
        desk.bench().open("src/calls.rs", nth);
        desk.bench().shown().of == crate::gitpanel::pointing::Of::Staged
    }).into();
    let staged = rows.iter().position(|s| *s).unwrap();
    desk.bench().open("src/calls.rs", staged);
    let of_index = take(&mut desk, "let half = 30;");
    desk.bench().open("src/calls.rs", 1 - staged);
    // The other diff of the same file is not the one it is of.
    assert_eq!(desk.look(&of_index, Slot::A), Look::Away);
    let of_tree = take(&mut desk, "let later = 31;");
    desk.bench().open("src/calls.rs", staged);
    assert!(matches!((desk.look(&of_index, Slot::A), desk.look(&of_tree, Slot::A)), (Look::Shown(_), Look::Away)));
    desk.bench().open("src/new.rs", 0);
    take(&mut desk, "fn new() {}");
    desk.bench().commit("Call them");
    take(&mut desk, "let line_5 = five();");
    assert_eq!(
        labels,
        [
            "src/other.rs → src/calls.rs · new 30 · staged".to_string(),
            "src/calls.rs · new 31 · unstaged".into(),
            "src/new.rs · new 1 · untracked".into(),
            format!("src/other.rs · new 5 · commit {short}"),
        ]
    );
}

// ----- picking never acts --------------------------------------------------------

/// Presses everywhere in the diff that shows, each twice as a double click
/// is, with a draft open. How many of them were on a control of it, and what
/// those are.
fn press_all_over(desk: &mut Desk, what: &str) -> Vec<Hit> {
    let (points, layout) = (everywhere(desk.bench()), desk.bench().layout());
    let rev = desk.bench().panel.rev();
    let mut on = Vec::new();
    let mut picked = 0;
    for pos in points {
        let mut pilot = Pilot::new();
        for _ in 0..2 {
            let took = desk.press(Some(&mut pilot), pos);
            assert!(took.is_some(), "{what}: a press at {pos:?} went to {:?}", layout.hit(pos.0, pos.1));
            picked += usize::from(took != Some(Picked::Nothing));
        }
        let hit = layout.hit(pos.0, pos.1);
        if hit != Hit::Git && !on.contains(&hit) {
            on.push(hit);
        }
    }
    assert!(picked > 20, "{what}: {picked}");
    // The panel was not even told.
    assert_eq!((desk.bench().panel.rev(), desk.bench().waits()), (rev, 0), "{what}");
    on
}

#[test]
fn no_press_on_a_diff_of_the_working_tree_changes_the_index_or_a_file() {
    let (mut desk, _) = open("acts");
    let before = state(desk.bench());
    let on = press_all_over(&mut desk, "unstaged");
    assert!(on.iter().any(|h| matches!(h, Hit::GitAction(_))), "it has buttons: {on:?}");
    assert_eq!(state(desk.bench()), before);
    // Without Pilot the same presses act: one of them stages the file.
    let pos = desk.bench().button("Stage");
    let mut pilot = Pilot::new();
    assert_eq!(desk.press(Some(&mut pilot), pos), Some(Picked::Nothing));
    assert_eq!(state(desk.bench()), before);
    assert_eq!(desk.press(None, pos), None);
    let after = state(desk.bench());
    assert_ne!((&after.0, &after.1), (&before.0, &before.1), "the button does stage");
    assert_eq!(after.2, before.2);

    // What is staged now, and the diff of a commit.
    desk.bench().read();
    desk.bench().open(LOGIN, 0);
    let staged = state(desk.bench());
    press_all_over(&mut desk, "staged");
    desk.bench().commit("Call them");
    press_all_over(&mut desk, "commit");
    assert_eq!(state(desk.bench()), staged);
}

#[test]
fn no_press_on_the_diff_of_a_review_acts() {
    let (mut desk, _) = with("review", Bench::review("acts"));
    for what in ["split", "unified"] {
        let mut on = Vec::new();
        for _ in 0..6 {
            on.extend(press_all_over(&mut desk, what));
            desk.bench().panel.scroll_at(60.0, 20.0);
        }
        assert!(on.iter().filter(|h| matches!(h, Hit::GitAction(_))).count() > 3, "{what}: {on:?}");
        desk.bench().panel.scroll_at(-1e6, 20.0);
        desk.bench().key("d", false);
    }
    // With the cursor on a line, which a press puts there without Pilot, the
    // button that starts a comment does so only without it too.
    let line = desk.drawn("if wide { 2 }");
    desk.press(None, line);
    let pos = desk.bench().button("Comment");
    let writes = |desk: &mut Desk| {
        let l = desk.bench().layout();
        l.under.iter().chain(&l.over).any(|p| matches!(p, crate::scene::Prim::Label(t) if t.text == "Comment on line 30 · new side"))
    };
    assert_eq!(desk.press(Some(&mut Pilot::new()), pos), Some(Picked::Nothing));
    assert!(!writes(&mut desk));
    assert_eq!(desk.press(None, pos), None);
    assert!(writes(&mut desk), "a field to write it in");
}

/// The lists, the buttons around the diff and what lies over it keep their
/// clicks, and a draft that does not pick takes none.
#[test]
fn what_is_not_the_diff_keeps_its_clicks() {
    let (mut desk, mut pilot) = open("around");
    let l = desk.bench().layout();
    let area = desk.bench().shown().area;
    let mut around = 0;
    for (r, hit) in &l.hits {
        let pos = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        if !area.contains(pos.0, pos.1) {
            assert_eq!(takes(desk.on(), l.hit(pos.0, pos.1), pos), None, "{hit:?}");
            around += 1;
        }
    }
    assert!(around > 5, "{around}");
    // The list of files is no diff: a click selects, and two open.
    let (_, rect) = desk.bench().row(LOGIN, 0);
    let row = (rect.x + 2.0, rect.y + rect.h / 2.0);
    assert!(desk.git.as_ref().unwrap().window().shown().is_none());
    assert_eq!((desk.press(Some(&mut pilot), row), desk.press(Some(&mut pilot), row)), (None, None));
    desk.bench().shown();
    assert!(pilot.targets().next().is_none());
}

/// A press that the diff took is not a drag of anything, and its release is
/// nobody's, wherever the pointer went.
#[test]
fn a_release_after_a_pick_goes_to_nobody() {
    let (desk, _) = open("release");
    let pos = desk.drawn("let wide = 41;");
    let hit = desk.git.as_ref().unwrap().layout().hit(pos.0, pos.1);
    let mut captured = crate::Capture::default();
    // Not even with a pane under the panel, and with the other buttons.
    for code in [0, 1, 2] {
        assert_eq!(crate::pilot::press(true, hit, Some(7), code, &mut captured), crate::pilot::Press::Nowhere);
        assert_eq!((captured.pane, captured.release(code)), (None, None));
    }
}

#[test]
fn while_pilot_points_nothing_is_picked_where_there_is_no_line() {
    let (mut desk, mut pilot) = open("header");
    let area = desk.bench().shown().area;
    assert_eq!(desk.press(Some(&mut pilot), (area.x + 200.0, area.y + 6.0)), Some(Picked::Nothing));
    let shown = desk.bench().shown();
    let under = shown.pieces.last().unwrap().row;
    let below = (under.x + 20.0, under.y + under.h + 4.0);
    if area.contains(below.0, below.1) {
        assert_eq!(desk.press(Some(&mut pilot), below), Some(Picked::Nothing));
    }
    assert!(pilot.targets().next().is_none());
}

// ----- where it is ---------------------------------------------------------------

#[test]
fn a_target_goes_with_its_line_and_hides_while_it_is_out_of_view() {
    let mut bench = Bench::new("scroll");
    for line in [60, 70, 80, 110, 120, 130] {
        bench.change(LOGIN, &format!("let line_{line} = {line};"), "let other = 0;");
    }
    bench.read();
    bench.open(LOGIN, 0);
    let (mut desk, mut pilot) = with("scroll", bench);
    desk.take(&mut pilot, "let wide = 41;");
    let rows = |desk: &Desk, pilot: &Pilot| match desk.look(pilot, Slot::A) {
        Look::Shown(rows) => Some(rows[0]),
        Look::Away => None,
        other => panic!("{other:?}"),
    };
    let first = rows(&desk, &pilot).unwrap();
    // The wheel turns the diff while Pilot points.
    desk.bench().panel.scroll_at(20.0, 20.0);
    let next = rows(&desk, &pilot).unwrap();
    assert_eq!((next.x, next.w, next.y), (first.x, first.w, first.y - 40.0));
    desk.bench().panel.scroll_at(1e6, 20.0);
    assert_eq!(rows(&desk, &pilot), None);
    follow_in(&mut pilot, desk.on(), Instant::now());
    assert_eq!(pilot.target(Slot::A).unwrap().label, "src/login.rs · new 41 · unstaged", "it is only out of view");
    desk.bench().panel.scroll_at(-1e6, 20.0);
    assert_eq!(rows(&desk, &pilot), Some(first));
}

#[test]
fn it_hides_with_the_file_the_section_and_the_panel_and_comes_back() {
    let mut bench = Bench::new("away");
    bench.change("src/other.rs", "let line_41 = 41;", "let wide = 41;");
    bench.read();
    bench.open(LOGIN, 0);
    let (mut desk, mut pilot) = with("away", bench);
    desk.take(&mut pilot, "let wide = 41;");
    let shown = desk.look(&pilot, Slot::A);
    assert!(matches!(shown, Look::Shown(_)));
    let mut hides = |desk: &mut Desk, what: &str| {
        assert_eq!(desk.look(&pilot, Slot::A), Look::Away, "{what}");
        follow_in(&mut pilot, desk.on(), Instant::now());
        assert!(!pilot.target(Slot::A).unwrap().label.starts_with("was"), "{what}");
    };
    // Another file with the same text on a line of the same number.
    desk.bench().open("src/other.rs", 0);
    hides(&mut desk, "another file");
    desk.bench().section(Section::Branches);
    hides(&mut desk, "another section");
    desk.bench().open(LOGIN, 0);
    desk.bench().panel.toggle();
    hides(&mut desk, "the panel is closed");
    desk.bench().panel.toggle();
    desk.bench().run_jobs();
    assert_eq!(desk.look(&pilot, Slot::A), shown);
    // Nor does a window without a panel know more of it.
    let nothing = Surfaces { git: None, ..desk.on() };
    assert_eq!(look(nothing, pilot.target(Slot::A).unwrap(), Instant::now()), Look::Away);
}

/// What became of the target in A once the panel has read the repository.
fn after(desk: &mut Desk, pilot: &mut Pilot) -> &'static str {
    desk.bench().read();
    follow_in(pilot, desk.on(), Instant::now());
    match desk.look(pilot, Slot::A) {
        Look::Shown(_) => "shown",
        Look::Away => "away",
        Look::Changing => "changing",
        Look::Gone => "gone",
    }
}

#[test]
fn a_target_stays_only_while_its_lines_are_as_they_were() {
    let (mut desk, mut pilot) = open("refresh");
    desk.take(&mut pilot, "let wide = 41;");
    // Read again with the same in it, and saved again as it was.
    assert_eq!(after(&mut desk, &mut pilot), "shown");
    let text = desk.bench().text(LOGIN);
    desk.bench().write(LOGIN, &text);
    assert_eq!(after(&mut desk, &mut pilot), "shown");
    // A change far under it leaves it, and its numbers.
    desk.bench().change(LOGIN, "let line_90 = 90;", "let line_90 = 9;");
    assert_eq!(after(&mut desk, &mut pilot), "shown");
    assert_eq!(pilot.target(Slot::A).unwrap().label, "src/login.rs · new 41 · unstaged");
    // Another text on that line is not it.
    desk.bench().change(LOGIN, "let wide = 41;", "let wide = 14;");
    assert_eq!(after(&mut desk, &mut pilot), "gone");
    assert_eq!(pilot.target(Slot::A).unwrap().label, "was src/login.rs · new 41 · unstaged");
    // Nor does it come back with its text: it is picked anew.
    desk.bench().write(LOGIN, &text);
    assert_eq!(after(&mut desk, &mut pilot), "gone");
    assert_eq!(desk.take(&mut pilot, "let wide = 41;"), Picked::At(Slot::B));
}

#[test]
fn a_line_that_moved_is_another_one() {
    let (mut desk, mut pilot) = open("moved");
    desk.take(&mut pilot, "let wide = 41;");
    let text = desk.bench().text(LOGIN);
    desk.bench().write(LOGIN, &format!("// Lines.\n{text}"));
    assert_eq!(after(&mut desk, &mut pilot), "gone");
}

#[test]
fn staging_and_checking_out_end_a_target_of_the_working_tree() {
    for how in ["stage", "checkout", "commit", "elsewhere"] {
        let (mut desk, mut pilot) = open(how);
        desk.take(&mut pilot, "let wide = 41;");
        let git = |desk: &mut Desk, args: &[&str]| desk.bench().git(args);
        match how {
            "stage" => git(&mut desk, &["add", LOGIN]),
            "checkout" => git(&mut desk, &["checkout", "--", LOGIN]),
            "commit" => git(&mut desk, &["commit", "-am", "All of it"]),
            _ => {
                desk.bench().write("src/new.rs", "fn new() {}\n");
                git(&mut desk, &["add", "src/new.rs"])
            }
        };
        assert_eq!(after(&mut desk, &mut pilot), if how == "elsewhere" { "shown" } else { "gone" }, "{how}");
    }
    // It is known with another page in front, as soon as the status is.
    let (mut desk, mut pilot) = open("stage-away");
    desk.take(&mut pilot, "let wide = 41;");
    desk.bench().section(Section::Branches);
    desk.bench().git(&["add", LOGIN]);
    assert_eq!(after(&mut desk, &mut pilot), "gone");
}

/// Between the status and the diff that is read after it: the old diff still
/// shows, and what is in it is not said to be so.
#[test]
fn nothing_is_picked_of_a_diff_that_the_file_has_left() {
    let (mut desk, mut pilot) = open("late");
    let pos = desk.drawn("let wide = 41;");
    desk.bench().git(&["add", LOGIN]);
    desk.bench().panel.refresh();
    let still = |desk: &mut Desk| desk.git.as_ref().unwrap().window().shown().is_some_and(|s| s.line_at(pos).is_some());
    let mut told = Vec::new();
    while desk.bench().waits() > 0 {
        desk.bench().run_round();
        if still(&mut desk) {
            told.push(desk.press(Some(&mut pilot), pos).unwrap());
        }
    }
    assert!(told.contains(&Picked::Cannot(rules::CHANGED)), "{told:?}");
    assert!(pilot.targets().all(|(_, t)| t.label.ends_with("staged") && !t.label.ends_with("unstaged")), "{told:?}");
}

#[test]
fn a_target_in_a_commit_stays_whatever_becomes_of_the_working_tree() {
    let mut bench = Bench::new("fixed");
    bench.commit("Call them");
    let (mut desk, mut pilot) = with("fixed", bench);
    assert_eq!(desk.take(&mut pilot, "let line_5 = five();"), Picked::At(Slot::A));
    desk.bench().write("src/other.rs", "nothing\n");
    assert_eq!(after(&mut desk, &mut pilot), "shown");
    desk.bench().git(&["commit", "-am", "Something else"]);
    desk.bench().read();
    desk.bench().commit("Call them");
    assert_eq!(after(&mut desk, &mut pilot), "shown");
    desk.bench().commit("Something else");
    assert_eq!(after(&mut desk, &mut pilot), "away");
}

// ----- the pointer and voice -------------------------------------------------------

#[test]
fn the_line_under_the_pointer_is_outlined_until_it_is_picked() {
    let (mut desk, mut pilot) = open("hover");
    let pos = desk.drawn("let wide = 41;");
    let outline = over(&pilot, desk.on(), Place::Git, pos).expect("a line");
    assert!(outline.on == Layer::Git && outline.rows.len() == 1 && outline.rows[0].contains(pos.0, pos.1));
    let area = desk.bench().shown().area;
    assert_eq!(over(&pilot, desk.on(), Place::Git, (area.x + 200.0, area.y + 6.0)), None);
    desk.take(&mut pilot, "let wide = 41;");
    assert_eq!(over(&pilot, desk.on(), Place::Git, pos), None);
}

#[test]
fn holding_fn_over_a_line_of_a_diff_locks_it() {
    let (mut desk, mut pilot) = open("fn");
    let before = state(desk.bench());
    let lock = |desk: &Desk, pilot: &mut Pilot, pos: (f32, f32)| {
        // The place, as `App::pilot_place` finds it.
        let hit = desk.git.as_ref().unwrap().layout().hit(pos.0, pos.1);
        super::super::super::voice::lock_in(pilot, desk.on(), takes(desk.on(), hit, pos)?, pos)
    };
    let area = desk.bench().shown().area;
    assert_eq!(lock(&desk, &mut pilot, (area.x + 200.0, area.y + 6.0)), None, "a header is no line");
    let (wide, long) = (desk.drawn("let wide = 41;"), desk.drawn("let long = 42;"));
    assert_eq!(lock(&desk, &mut pilot, wide), Some(Picked::At(Slot::A)));
    assert_eq!(pilot.target(Slot::A).unwrap().label, "src/login.rs · new 41 · unstaged");
    assert_eq!(lock(&desk, &mut pilot, long), None, "with one pinned it stays the one");
    assert_eq!(state(desk.bench()), before);
}

/// All that is shared of a long hunk stays in its bounds.
#[test]
fn of_a_long_hunk_a_little_is_shared() {
    let mut bench = Bench::new("long");
    let text: String = lines(400).iter().map(|l| format!("{l} // {}\n", "x".repeat(300))).collect();
    bench.write("src/new.rs", &text);
    bench.read();
    bench.open("src/new.rs", 0);
    bench.panel.scroll_at(3_000.0, 20.0);
    let (mut desk, mut pilot) = with("long", bench);
    let piece = desk.bench().shown().pieces[3];
    let pos = (piece.row.x + piece.row.w / 2.0, piece.row.y + piece.row.h / 2.0);
    assert_eq!(desk.press(Some(&mut pilot), pos), Some(Picked::At(Slot::A)));
    let target = pilot.target(Slot::A).unwrap();
    assert_eq!(target.label, format!("src/new.rs · new {} · untracked", piece.line + 1));
    let shared = payload::quoted(&target.excerpt);
    assert_eq!(shared.0.lines().count(), 1 + 1 + 3 + 1 + 3);
    assert!(shared.0.contains(&format!("\n+let line_{0} = {0}; //", piece.line + 1)));
    assert_eq!(shared.1.as_deref(), Some("[part of a longer text]"));
}

/// What a picture of a diff that is pointed at is made of.
pub(crate) struct Pictured {
    /// Kept while it is drawn: the terminal runs in it.
    _desk: Desk,
    pub(crate) term: Arc<SharedTerm>,
    /// The cells of the terminal, and the pane.
    pub(crate) places: (Rect, Rect),
    pub(crate) view: PilotView,
    pub(crate) git: crate::ui::git::GitView,
}

/// A failure in a terminal and a line of a diff in the panel beside it, both
/// pointed at, in a window of `size` points; or, `alone`, two lines of the
/// diff of a review.
pub(crate) fn pictured(size: (f32, f32), metrics: CellMetrics, mono: f32, alone: bool) -> Pictured {
    const S: f32 = 2.0;
    let mut bench = if alone { Bench::review("picture-review") } else { Bench::new("picture") };
    bench.panel.set_mono(mono);
    bench.panel.set_window(size.0, size.1);
    if !alone {
        bench.open(LOGIN, 0);
    }
    let (full, view) = (ui::content_rect(size.0 * S, size.1 * S, S), bench.panel.view(S));
    let beside = if view.mode == ui::git::Mode::Docked { ui::git::rect_in((size.0 * S, size.1 * S), S, view.mode, view.width).w } else { 0.0 };
    let area = Rect::new(full.x, full.y, full.w - beside, full.h);
    let rect = Rect::new(area.x + 12.0 * S, area.y + 8.0 * S, area.w - 24.0 * S, area.h - 16.0 * S);
    let mut desk = Desk::new(if alone { "diff-picture-review" } else { "diff-picture" }, 1);
    desk.git = Some(bench);
    let id = desk.ids[0];
    let (cols, rows) = ((rect.w / metrics.cell_w) as usize, (rect.h / metrics.cell_h) as usize);
    desk.panes.get_mut(&id).unwrap().rect = rect;
    {
        let mut guard = desk.pane(0).term.lock();
        guard.term.resize(cols, rows);
        guard.term.advance(b"\x1b[2J\x1b[3J\x1b[H$ cargo test\r\n   Compiling nyx\r\nerror[E0425]: cannot find value `line_42` in this scope\r\n  --> src/login.rs:42:9\r\n");
    }
    let rects = [(id, area)];
    let mut pilot = Pilot::new();
    pilot.edit(Edit::Insert("why did this break?".into()));
    let on = Surfaces { rects: &rects, metrics, ..desk.on() };
    let picks = if alone {
        [(Place::Git, desk.drawn("self.flags & 1")), (Place::Git, desk.drawn("if wide { 2 }"))]
    } else {
        let failure = (rect.x + 5.5 * metrics.cell_w, rect.y + 2.5 * metrics.cell_h);
        [(Place::Pane(id), failure), (Place::Git, desk.drawn("let line_42 = 42;"))]
    };
    for (slot, (place, pos)) in Slot::ALL.into_iter().zip(picks) {
        assert_eq!(pick(&mut pilot, on, place, pos), Picked::At(slot));
    }
    let mut view = PilotView { draft: pilot.view(), keys: true, full: true, ..PilotView::default() };
    if !alone {
        view.over = over(&pilot, on, Place::Git, desk.drawn("let more = 43;"));
    }
    place_targets(&mut view, &pilot, on, None, Instant::now());
    let (term, git) = (desk.pane(0).term.clone(), desk.bench().panel.view(S));
    Pictured { _desk: desk, term, places: (rect, area), view, git }
}
