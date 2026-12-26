//! A target of each kind in one request: both get to the agent in one text,
//! and it points back at both.

use super::super::super::sources::tests::{How, cells as spots};
use super::*;

const FILE: &str = "use session;\n\nfn login() -> Option<Session> {\n    None\n}\n";

/// The agent in shell 0, the editor in shell 1 and output in shell 2, with a
/// target in each of the last two: the editor first, or the output.
fn pair(name: &str, nyx: &Nyx, editor_first: bool) -> (Desk, Pilot) {
    let mut desk = Desk::project(name, 3);
    print(&desk, 2, "\x1b[2J\x1b[3J\x1b[H$ cargo test\r\ntest_login failed\r\nok");
    desk.edit(1, "src/login.rs", FILE, How::Plain);
    nyx.start(&desk, 0, "claude");
    let mut pilot = desk.draft("why?");
    let picks = [(1, 10, 3), (2, 3, 1)];
    for (slot, at) in Slot::ALL.into_iter().zip(if editor_first { [0, 1] } else { [1, 0] }) {
        let (n, col, row) = picks[at];
        assert_eq!(desk.click(&mut pilot, n, col, row), Picked::At(slot));
    }
    pilot.choose(delivery::agent_in(desk.pane(0)).unwrap());
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    (desk, pilot)
}

#[test]
fn an_agent_points_back_at_a_terminal_and_an_editor_in_either_order() {
    for editor_first in [true, false] {
        let nyx = Nyx::new(if editor_first { "ed-a" } else { "ed-b" });
        let (mut desk, mut pilot) = pair(if editor_first { "pair-a" } else { "pair-b" }, &nyx, editor_first);
        let text = pilot.reviewed().unwrap().text().text().to_string();
        let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with("To highlight")).collect();
        let (ed, term) = (["editor · src/login.rs:3", "> fn login() -> Option<Session> {"], ["terminal · test_login failed", "> test_login failed"]);
        let ([a, a_text], [b, b_text]) = if editor_first { (ed, term) } else { (term, ed) };
        assert_eq!(lines, ["why?", "", &format!("Target A · {a}"), a_text, "", &format!("Target B · {b}"), b_text]);
        assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
        // The agent does what the text says, for each of them.
        let mut pilots = [pilot];
        for _ in 0..2 {
            assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
        }
        assert_eq!(did(&desk, 0, 2), ["0 ok", "0 ok"]);
        let shown = view(&pilots[0], &desk, None);
        let rows: Vec<Vec<Rect>> = shown.ghosts.iter().map(|g| g.rows.clone()).collect();
        let (in_editor, in_terminal) = (vec![spots(1, 3, 6, 37)], vec![cells(2, 1, 17)]);
        assert_eq!(rows, if editor_first { [in_editor, in_terminal] } else { [in_terminal, in_editor] });
        assert_eq!(said(&shown).len(), 2);

        // The line is changed: its mark goes, and the reference with it. The
        // other one still counts.
        let refs: Vec<Ref> = text.split_whitespace().filter_map(Ref::parse).collect();
        let (edited, other) = if editor_first { (0, 1) } else { (1, 0) };
        desk.keys(1, b"\x1b[B\x1b[Bx", |view| view.unsaved);
        let say = |words: &[&str]| desk.pane(0).write(format!("{}\n", serde_json::to_string(words).unwrap()).into_bytes());
        say(&["point", refs[edited].as_str(), "here"]);
        assert_eq!(nyx.answer(&mut pilots, &desk), (Err(UNKNOWN), Some(0)));
        say(&["point", refs[other].as_str(), "and here"]);
        assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
        assert_eq!(said(&view(&pilots[0], &desk, None)), [(Slot::ALL[other], "and here")]);
    }
}
