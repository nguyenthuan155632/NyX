//! A line of a diff in the Git panel beside a target of another kind, in one
//! request: a failure in a terminal and the change that made it, or a line
//! of the editor and what it was. The agent gets both in one text, and points
//! back at both.

use super::super::super::sources::tests::{How, cells as spots};
use super::*;
use crate::gitpanel::pointing::tests::Bench;

const FILE: &str = "src/login.rs";
const HUNK: &str = "> @@ -38,8 +38,9 @@ let line_37 = 37;
> [lines left out: the next one is old 39, new 39]
>  let line_39 = 39;
>  let line_40 = 40;
> -let line_41 = 41;
> -let line_42 = 42;
> +let wide = 41;
> +let long = 42;
> +let more = 43;
[part of a longer text]";

/// What is beside the diff.
#[derive(Clone, Copy, PartialEq)]
enum With {
    Terminal,
    Editor,
}

/// The agent in shell 0, what is `with` it in shell 1 and the Git panel, and
/// a target in each of the last two: the one in the diff first, or second.
fn pair(name: &str, nyx: &Nyx, with: With, diff_first: bool) -> (Desk, Pilot) {
    let mut desk = Desk::project(name, 2);
    let mut bench = Bench::new(name);
    bench.open(FILE, 0);
    desk.git = Some(bench);
    match with {
        With::Terminal => print(&desk, 1, "\x1b[2J\x1b[3J\x1b[H$ cargo test\r\ntest_login failed: line_41 is not there\r\nok"),
        With::Editor => desk.edit(1, FILE, "use session;\n\nfn login() {}\n", How::Plain),
    }
    nyx.start(&desk, 0, "claude");
    let mut pilot = desk.draft("why?");
    for (slot, in_diff) in Slot::ALL.into_iter().zip([diff_first, !diff_first]) {
        let picked = if in_diff {
            let at = desk.drawn("let line_42 = 42;");
            desk.press(Some(&mut pilot), at).unwrap()
        } else {
            let (col, row) = if with == With::Editor { (10, 3) } else { (3, 1) };
            desk.click(&mut pilot, 1, col, row)
        };
        assert_eq!(picked, Picked::At(slot));
    }
    pilot.choose(delivery::agent_in(desk.pane(0)).unwrap());
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    (desk, pilot)
}

/// All of it, for one pair: composed, given, pointed back at, and refused
/// once the lines of the diff are others.
fn there_and_back(name: &str, with: With, diff_first: bool) {
    let nyx = Nyx::new(name);
    let (mut desk, mut pilot) = pair(name, &nyx, with, diff_first);
    let text = pilot.reviewed().unwrap().text().text().to_string();
    let shared: Vec<&str> = text.lines().filter(|l| !l.starts_with("To highlight")).collect();
    let hunk = format!("git diff · {FILE} · old 42 · unstaged\n{HUNK}");
    let other = match with {
        With::Terminal => "terminal · test_login failed: line_41 is not there\n> test_login failed: line_41 is not there".to_string(),
        With::Editor => format!("editor · {FILE}:3\n> fn login() {{}}"),
    };
    let (a, b) = if diff_first { (hunk, other) } else { (other, hunk) };
    assert_eq!(shared.join("\n"), format!("why?\n\nTarget A · {a}\n\nTarget B · {b}"));
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);

    // The agent does what the text says, for each of them.
    let mut pilots = [pilot];
    for _ in 0..2 {
        assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
    }
    assert_eq!(did(&desk, 0, 2), ["0 ok", "0 ok"]);
    let shown = view(&pilots[0], &desk, None);
    assert_eq!(shown.ghosts.iter().map(|g| (g.slot, g.on == Layer::Git)).collect::<Vec<_>>(), [(Slot::A, diff_first), (Slot::B, !diff_first)]);
    let (of_diff, of_other) = if diff_first { (0, 1) } else { (1, 0) };
    let at = desk.drawn("let line_42 = 42;");
    let rows = &shown.ghosts[of_diff].rows;
    assert!(rows.len() == 1 && rows[0].contains(at.0, at.1), "{rows:?} and {at:?}");
    let there = if with == With::Editor { spots(1, 3, 6, 19) } else { cells(1, 1, 39) };
    assert_eq!(shown.ghosts[of_other].rows, [there]);

    // The mark hides with its line, and is there again with it.
    let turn = |desk: &mut Desk| desk.git.as_mut().unwrap().panel.toggle();
    turn(&mut desk);
    assert_eq!(said(&view(&pilots[0], &desk, None)).iter().map(|(slot, _)| *slot).collect::<Vec<_>>(), [Slot::ALL[of_other]]);
    turn(&mut desk);
    assert_eq!(view(&pilots[0], &desk, None).ghosts, shown.ghosts);

    // Another text in its place ends that reference, and not the other one.
    let refs: Vec<Ref> = text.split_whitespace().filter_map(Ref::parse).collect();
    let bench = desk.git.as_mut().unwrap();
    bench.git(&["commit", "-qam", "All of it"]);
    bench.change(FILE, "let wide = 41;", "let last = 41;");
    bench.read();
    let say = |desk: &Desk, words: &[&str]| desk.pane(0).write(format!("{}\n", serde_json::to_string(words).unwrap()).into_bytes());
    say(&desk, &["point", refs[of_diff].as_str(), "here"]);
    assert_eq!(nyx.answer(&mut pilots, &desk), (Err(UNKNOWN), Some(0)));
    say(&desk, &["point", refs[of_other].as_str(), "and here"]);
    assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
    assert_eq!(said(&view(&pilots[0], &desk, None)), [(Slot::ALL[of_other], "and here")]);
    let answers = did(&desk, 0, 4);
    assert!(answers[2].starts_with("1 ") && answers[3] == "0 ok", "{answers:?}");
}

#[test]
fn an_agent_points_back_at_a_failure_and_at_the_change_that_made_it() {
    there_and_back("hunk-term-b", With::Terminal, false);
    there_and_back("hunk-term-a", With::Terminal, true);
}

#[test]
fn an_agent_points_back_at_a_line_of_the_editor_and_at_one_of_a_diff() {
    there_and_back("hunk-ed-b", With::Editor, false);
    there_and_back("hunk-ed-a", With::Editor, true);
}
