//! An element of a page beside a target of another kind, in one request: the
//! button and the line that broke it. The page is one that says what the test
//! has it say; the agent, the command and the socket are real.

use super::super::super::sources::tests::{How, cells as spots, web::{SPOT, spot}};
use super::*;
use crate::browsing::Profile;
use crate::gitpanel::pointing::tests::Bench;
use crate::pilot::web::tests::button;

const FILE: &str = "src/login.rs";

#[derive(Clone, Copy, PartialEq)]
enum With {
    Terminal,
    Editor,
    Diff,
}

/// The agent in shell 0, what is `with` the page in shell 1 or the Git panel,
/// and the page in shell 2, with a target in each: composed, given, pointed
/// back at, and refused once the page is another one.
fn there_and_back(name: &str, with: With, web_first: bool) {
    let nyx = Nyx::new(name);
    let mut desk = Desk::project(name, 3);
    desk.browse(2, Profile::Person, None);
    let other = match with {
        With::Terminal => {
            print(&desk, 1, "\x1b[2J\x1b[3J\x1b[H$ npm test\r\nsignIn is not a function\r\nok");
            "terminal · signIn is not a function\n> signIn is not a function".to_string()
        }
        With::Editor => {
            desk.edit(1, FILE, "use session;\n\nfn login() {}\n", How::Plain);
            format!("editor · {FILE}:3\n> fn login() {{}}")
        }
        With::Diff => {
            let mut bench = Bench::new(name);
            bench.open(FILE, 0);
            desk.git = Some(bench);
            format!("git diff · {FILE} · old 42 · unstaged\n")
        }
    };
    nyx.start(&desk, 0, "claude");
    let mut pilot = desk.draft("why?");
    for (slot, in_page) in Slot::ALL.into_iter().zip([web_first, !web_first]) {
        let picked = match with {
            _ if in_page => desk.tap(&mut pilot, 2, button(1, "Sign in")),
            With::Terminal => desk.click(&mut pilot, 1, 3, 1),
            With::Editor => desk.click(&mut pilot, 1, 10, 3),
            With::Diff => desk.press(Some(&mut pilot), desk.drawn("let line_42 = 42;")).unwrap(),
        };
        assert_eq!(picked, Picked::At(slot));
    }
    pilot.choose(delivery::agent_in(desk.pane(0)).unwrap());
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    let text = pilot.reviewed().unwrap().text().text().to_string();
    // One element alone has nothing to be compared with.
    let page = "web · button “Sign in” · https://app.example\n> Sign in";
    let (a, b) = if web_first { (page, other.as_str()) } else { (other.as_str(), page) };
    let shared: Vec<&str> = text.lines().filter(|l| !l.starts_with("To highlight")).collect();
    let shared = shared.join("\n");
    assert!(shared.starts_with(&format!("why?\n\nTarget A · {a}")) && shared.contains(&format!("\n\nTarget B · {b}")), "{shared}");
    assert!(!shared.contains("Computed"));
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);

    let mut pilots = [pilot];
    for _ in 0..2 {
        assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
    }
    assert_eq!(did(&desk, 0, 2), ["0 ok", "0 ok"]);
    let (of_page, of_other) = if web_first { (0, 1) } else { (1, 0) };
    let shown = view(&pilots[0], &desk, None);
    let mark = &shown.ghosts[of_page];
    assert_eq!((mark.kind, mark.on, &mark.rows[..]), (AgentKind::Claude, Layer::Page(desk.ids[2]), &[spot(2)][..]));
    let there = &shown.ghosts[of_other];
    match with {
        With::Terminal => assert_eq!((there.on, &there.rows[..]), (Layer::Panes, &[cells(1, 1, 24)][..])),
        With::Editor => assert_eq!((there.on, &there.rows[..]), (Layer::Panes, &[spots(1, 3, 6, 19)][..])),
        With::Diff => assert_eq!(there.on, Layer::Git),
    }

    // The mark goes where the element goes, and hides with it.
    let mut lower = SPOT;
    lower[1] += 0.5;
    desk.sees(2, 10, &[(1, &[lower])]);
    let moved = view(&pilots[0], &desk, None).ghosts[of_page].rows[0];
    assert!((moved.y - spot(2).y - 200.0).abs() < 0.01 && moved.x == spot(2).x, "{moved:?}");
    desk.sees(2, 11, &[(1, &[])]);
    let only_other = [Slot::ALL[of_other]];
    let slots = |pilots: &[Pilot], desk: &Desk| view(&pilots[0], desk, None).ghosts.iter().map(|g| g.slot).collect::<Vec<_>>();
    assert_eq!(slots(&pilots, &desk), only_other);

    // Another page ends that reference, and not the other one.
    let refs: Vec<Ref> = text.split_whitespace().filter_map(Ref::parse).collect();
    desk.load(2);
    desk.sees(2, 1, &[(1, &[SPOT])]);
    let say = |words: &[&str]| desk.pane(0).write(format!("{}\n", serde_json::to_string(words).unwrap()).into_bytes());
    say(&["point", refs[of_page].as_str(), "here"]);
    assert_eq!(nyx.answer(&mut pilots, &desk), (Err(UNKNOWN), Some(0)));
    say(&["point", refs[of_other].as_str(), "and here"]);
    assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
    assert_eq!(said(&view(&pilots[0], &desk, None)), [(Slot::ALL[of_other], "and here")]);
}

#[test]
fn an_agent_points_back_at_an_element_and_at_a_line_of_a_terminal() {
    there_and_back("page-term-a", With::Terminal, true);
    there_and_back("page-term-b", With::Terminal, false);
}

#[test]
fn an_agent_points_back_at_an_element_and_at_a_line_of_the_editor() {
    there_and_back("page-ed-a", With::Editor, true);
    there_and_back("page-ed-b", With::Editor, false);
}

#[test]
fn an_agent_points_back_at_an_element_and_at_a_line_of_a_diff() {
    there_and_back("page-diff-a", With::Diff, true);
    there_and_back("page-diff-b", With::Diff, false);
}

/// Who drives the page has no say in who may point at it, and pointing gives
/// nobody the page.
#[test]
fn only_the_agent_with_the_request_points_whoever_drives_the_page() {
    let mut desk = Desk::project("page-driver", 3);
    for (n, file) in [(0, "one"), (1, "two")] {
        desk.start(n, "claude", file, MARKED);
    }
    // The page is the second agent's, and the request is with the first.
    desk.browse(2, Profile::Agent, Some(desk.ids[1]));
    let mut pilot = desk.draft("why?");
    desk.tap(&mut pilot, 2, button(1, "Sign in"));
    pilot.choose(delivery::agent_in(desk.pane(0)).unwrap());
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    let text = pilot.reviewed().unwrap().text().text().to_string();
    let reference = text.split_whitespace().find_map(Ref::parse).unwrap();
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
    let mut pilots = [pilot];
    let words = ["point", reference.as_str(), "here"];
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 1, &words)), REFUSED);
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &words)), (Ok(()), Some(0)));
    // The person takes the page over and hands it to the first: the mark is
    // where it was, and nothing of that came from pointing.
    for (driver, says) in [(None, "one"), (Some(desk.ids[0]), "two"), (Some(desk.ids[1]), "three")] {
        desk.web(2).owner = driver;
        assert_eq!(said(&view(&pilots[0], &desk, None)).len(), 1);
        assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", reference.as_str(), says])), (Ok(()), Some(0)));
        assert_eq!(said(&view(&pilots[0], &desk, None)), [(Slot::A, says)]);
        assert_eq!(desk.web(2).owner, driver);
    }
}
