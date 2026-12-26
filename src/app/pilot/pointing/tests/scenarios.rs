//! Requests from the pick to the mark, each in one test: what the tests
//! beside this one have step by step. Those about a real page are in
//! `webview::pilotshown::scenarios`, and `Panes` here is what is beside it.
//!
//! What is real: the shells and their terminals, how NyX knows an agent, what
//! it writes to one, `nyx pilot` as a process of its own, the socket, and the
//! repository. What is made up: the agent (`crate::pilot::stand_in`), what
//! the person says, which comes as a transcript and from no microphone, and
//! all that is pointed at.
//!
//! `App` itself is in none of them: it needs a window and a GPU. They call
//! what its methods are made of, in the order these do; which event of the
//! window calls which of them is not tested here.

use super::super::super::sources::{pick, tests::{at, cells as spots}};
use super::super::super::voice::{heard_in, lock_in};
use super::hunks::{FILE, HUNK};
use super::*;
use crate::browsing::Profile;
use crate::gitpanel::pointing::tests::Bench;
use crate::ui::pilotbar::{Pointer, tests::color_of};
use crate::voice::hold::Talk;
use crate::voice::{Do, Mode, Voice};
use crate::webview::pilotshown::{self, AREA, Beside};
use nyx_voice::Event;

/// The first reference in `text`, and `text` with every one read as `p_…`.
fn references(text: &str) -> (Vec<Ref>, String) {
    let refs: Vec<Ref> = text.split_whitespace().filter_map(Ref::parse).collect();
    (refs.clone(), refs.iter().fold(text.to_string(), |text, r| text.replace(r.as_str(), "p_…")))
}

/// Comes back whenever something is due, as the event loop does, until nothing
/// is: how many times it is drawn meanwhile.
fn rest(pilot: &mut Pilot, desk: &mut Desk) -> usize {
    let mut frames = 0;
    while let (draw, Some(next)) = due_in(pilot, &desk.panes, desk.now) {
        frames += usize::from(draw);
        desk.now = next;
    }
    assert_eq!(due_in(pilot, &desk.panes, desk.now + Duration::from_secs(3600)), (false, None), "nothing is due any more");
    frames
}

/// “Why does this test fail?”, said with Fn held while the pointer is over the
/// assertion and nothing is pinned.
///
/// Simulated: the agent, the transcript, and the failing test, which a program
/// prints that also writes down whatever it is sent.
#[test]
fn pilot_scenario_the_failing_assertion() {
    const ASSERTION: &str = "assertion `left == right` failed: a user who has signed in gets HTTP 200, and /session said HTTP 401";
    let nyx = Nyx::new("assertion");
    let mut desk = Desk::new("assertion", 2);
    let output = format!("\x1b[2J\x1b[3J\x1b[Hrunning 2 tests\r\ntest signs_out ... ok\r\ntest signs_in ... FAILED\r\n\r\n{ASSERTION}\r\n  left: 401\r\n right: 200\r\n");
    desk.start(1, "other", "heard", &output);
    wait(|| crate::app::pilot_tests::text(desk.pane(1)).contains("right: 200"));
    nyx.start_saying(&desk, 0, "claude", &["The request was unauthorized"]);

    // Pilot opens, and Fn is held with the pointer over the second half of the
    // assertion. It is locked on before anything is heard.
    let (mut pilot, mut voice) = (Pilot::new(), Voice::default());
    pilot.agents_are(Vec::new(), desk.now);
    let (id, place, pos) = (voice.number(), Place::Pane(desk.ids[1]), at(1, 6, 5));
    assert_eq!(lock_in(&mut pilot, desk.on(), place, pos), Some(Picked::At(Slot::A)));
    assert_eq!(pilot.listen(id, Mode::Held), Do::Start(id, Mode::Held));
    assert_eq!(pilot.target(Slot::A).unwrap().excerpt.text, ASSERTION, "both of its rows");
    let outline = |pilot: &Pilot| view(pilot, &desk, None).outlines[0].rows.clone();
    let rows = [spots(1, 4, 0, 80), spots(1, 5, 0, ASSERTION.len() - 80)];
    assert_eq!(outline(&pilot), rows);

    // What is heard comes in parts, each in place of the one before.
    let hears = |pilot: &mut Pilot, event| heard_in([(0, pilot)].into_iter(), id, event, Instant::now()).unwrap().1;
    hears(&mut pilot, Event::Listening);
    for partial in ["Giải thích", "Giải thích vì sao", "Giải thích vì sao test này fail"] {
        hears(&mut pilot, Event::Partial(partial.into()));
    }
    assert_eq!(pilot.let_go(Talk::Finish, desk.now), Do::Finish);
    hears(&mut pilot, Event::Committed("Giải thích vì sao test này fail.".into()));
    hears(&mut pilot, Event::Stopped(nyx_voice::Reason::Asked));

    // Return shows all that goes, and Return again puts it in the prompt.
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    let text = pilot.reviewed().unwrap().text().text().to_string();
    let ([reference], shown) = (<[Ref; 1]>::try_from(references(&text).0).unwrap(), references(&text).1);
    let label = "assertion `left == … HTTP 401";
    assert_eq!(
        shown,
        format!(
            "Giải thích vì sao test này fail.\n\nTarget A · terminal · {label}\n> {ASSERTION}\n\
             To highlight A while explaining, run nyx pilot point p_… \"short label\""
        )
    );
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
    assert_eq!(desk.enter(&mut pilot, Duration::from_millis(60)), Next::Nothing, "a Return too many");

    // The agent does what it was told that it can do.
    let mut pilots = [pilot];
    assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
    assert_eq!(did(&desk, 0, 1), ["0 ok"]);
    let marked = view(&pilots[0], &desk, None);
    assert_eq!(said(&marked), [(Slot::A, "The request was unauthorized")]);
    assert_eq!((marked.ghosts[0].kind, &marked.ghosts[0].rows[..], marked.pointer), (AgentKind::Claude, &rows[..], Some(Pointer { at: Slot::A, from: None })));
    let layout = built(1700.0, &marked, Hit::None);
    let color = color_of(AgentKind::Claude);
    for row in rows {
        let around = |q: &Quad| q.border[3] == 1.0 && q.border[..3] == color[..3] && q.fill[3] == 0.0 && holds(q.rect, row) && holds(area(1), q.rect);
        assert!(quads(&layout).any(around), "a line in its colour around {row:?}");
    }
    let words = texts(&layout.over);
    assert!(words.contains(&"Claude") && words.contains(&"“The request was unauthorized”"), "{words:?}");
    assert_eq!(rest(&mut pilots[0], &mut desk), 0);

    // And takes it away again.
    say(&desk, 0, &["clear", reference.as_str()]);
    assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
    assert_eq!(did(&desk, 0, 2), ["0 ok", "0 ok"]);
    assert!(said(&view(&pilots[0], &desk, None)).is_empty());

    // The agent was sent the text once and as one paste, with no Return in it
    // or after it, and then only what the test typed there; the program that is
    // pointed at was sent nothing.
    assert_eq!(seat(&desk, 0).got(), format!("\x1b[200~{text}\x1b[201~{}", Seat::says(&["clear", reference.as_str()])));
    assert_eq!(desk.told(1, "heard"), "");
}

/// A failure in a terminal and the change that made it: one request about
/// both.
///
/// Simulated: the agent and the output of the test. The repository is a real
/// one of the test's own, with the change in its working tree, and the diff is
/// what Git says of it.
#[test]
fn pilot_scenario_a_failure_and_its_change() {
    const FAILURE: &str = "error[E0425]: cannot find value `line_42`";
    const ASKED: &str = "Is it this change that broke the test?";
    let nyx = Nyx::new("failure");
    let mut desk = Desk::project("failure", 2);
    let mut bench = Bench::new("failure");
    bench.open(FILE, 0);
    desk.git = Some(bench);
    print(&desk, 1, &format!("\x1b[2J\x1b[3J\x1b[H$ cargo test\r\n{FAILURE}\r\nerror: could not compile"));
    nyx.start_saying(&desk, 0, "codex", &["It looks for this", "Renamed here"]);

    let mut pilot = desk.draft(ASKED);
    assert_eq!(desk.click(&mut pilot, 1, 3, 1), Picked::At(Slot::A));
    let line = desk.drawn("let line_42 = 42;");
    assert_eq!(desk.press(Some(&mut pilot), line), Some(Picked::At(Slot::B)));
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    let text = pilot.reviewed().unwrap().text().text().to_string();
    let points = |slot: &str| format!("To highlight {slot} while explaining, run nyx pilot point p_… \"short label\"");
    assert_eq!(
        references(&text).1,
        format!(
            "{ASKED}\n\nTarget A · terminal · error[E0425]: cannot … `line_42`\n> {FAILURE}\n{}\n\n\
             Target B · git diff · {FILE} · old 42 · unstaged\n{HUNK}\n{}",
            points("A"),
            points("B")
        )
    );
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);

    let mut pilots = [pilot];
    for _ in Slot::ALL {
        assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
    }
    assert_eq!(did(&desk, 0, 2), ["0 ok", "0 ok"]);
    assert_eq!(seat(&desk, 0).got(), format!("\x1b[200~{text}\x1b[201~"));
    let shown = view(&pilots[0], &desk, None);
    assert_eq!(said(&shown), [(Slot::A, "It looks for this"), (Slot::B, "Renamed here")]);
    let [failure, change] = &shown.ghosts[..] else { panic!("both are marked") };
    assert_eq!((failure.kind, failure.on, &failure.rows[..]), (AgentKind::Codex, Layer::Panes, &[cells(1, 1, FAILURE.len())][..]));
    assert!(change.on == Layer::Git && change.rows.len() == 1 && change.rows[0].contains(line.0, line.1), "{change:?}");
    assert_eq!(rest(&mut pilots[0], &mut desk), 0);
    let bench = desk.git.as_ref().unwrap();
    assert_eq!(bench.git(&["status", "--porcelain"]).trim_end(), format!(" M {FILE}"), "the repository is as it was");
}

/// What `docs/pilot.md` has the reader try gives what it says: its command in
/// a real shell, the line it says to click, and the text that comes of it.
#[test]
fn pilot_scenario_the_demo_of_the_guide() {
    let guide = include_str!("../../../../../docs/pilot.md");
    let demo = guide.split("## Try it").nth(1).unwrap().split("\n## ").next().unwrap();
    let block = |kind: &str| demo.split(&format!("```{kind}\n")).nth(1).unwrap().split("```").next().unwrap().trim_end();
    let line = demo.split("Click the line `").nth(1).unwrap().split('`').next().unwrap();
    let mut desk = Desk::new("guide", 2);
    desk.start(0, "claude", "a", MARKED);
    desk.run(1, block("sh"));
    let row = |desk: &Desk| crate::app::pilot_tests::text(desk.pane(1)).lines().position(|row| row.trim_end() == line);
    wait(|| row(&desk).is_some());
    let mut pilot = desk.draft("Why does this test fail?");
    let pos = at(1, 3, row(&desk).unwrap());
    assert_eq!(pick(&mut pilot, desk.on(), Place::Pane(desk.ids[1]), pos), Picked::At(Slot::A));
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    let says: String = block("text").lines().map(|line| format!("{}\n", line.strip_prefix("   ").unwrap_or(line))).collect();
    let text = pilot.reviewed().unwrap().text().text().to_string();
    assert_eq!(references(&text).1, references(says.trim_end()).1);
}

/// The panes beside a real page: the agent in shell 0, and a web pane of the
/// app's with what Pilot knows of that page.
pub(crate) struct Panes {
    nyx: Nyx,
    desk: Desk,
}

impl Panes {
    pub(crate) fn new(name: &str, says: &[&str]) -> Self {
        let (nyx, mut desk) = (Nyx::new(name), Desk::project(name, 2));
        desk.browse(1, Profile::Person, None);
        // It is the pane that the view over the page tells of, and as large.
        let mut pane = desk.panes.remove(&desk.ids[1]).unwrap();
        (pane.id, desk.ids[1]) = (pilotshown::PANE, pilotshown::PANE);
        desk.panes.insert(pane.id, pane);
        desk.rects[1] = (pilotshown::PANE, Rect::new(AREA.x, AREA.y - 80.0, AREA.w, AREA.h + 80.0));
        nyx.start_saying(&desk, 0, "claude", says);
        Self { nyx, desk }
    }

    /// Does `act` with what Pilot knows of the page in the pane of the app.
    fn with<T>(&mut self, page: &mut pilotshown::Desk, act: impl FnOnce(&Nyx, &mut Desk, &mut Pilot) -> T) -> T {
        while self.desk.web(1).page.document() < page.rig.document() {
            self.desk.load(1);
        }
        assert_eq!(self.desk.web(1).page.document(), page.rig.document());
        std::mem::swap(&mut self.desk.web(1).sees, &mut page.sees);
        let did = act(&self.nyx, &mut self.desk, &mut page.pilot);
        std::mem::swap(&mut self.desk.web(1).sees, &mut page.sees);
        did
    }
}

impl Beside for Panes {
    fn next(&mut self, page: &mut pilotshown::Desk) -> Next {
        self.with(page, |_, desk, pilot| desk.enter(pilot, LATER))
    }

    fn answer(&mut self, page: &mut pilotshown::Desk) -> Result<(), &'static str> {
        self.with(page, |nyx, desk, pilot| nyx.answers(seat(desk, 0), |ask| answer_in([(0, pilot, desk.on())].into_iter(), ask, desk.now, false)).0)
    }

    fn view(&mut self, page: &mut pilotshown::Desk) -> PilotView {
        self.with(page, |_, desk, pilot| view(pilot, desk, None))
    }

    fn rest(&mut self, page: &mut pilotshown::Desk) -> usize {
        self.with(page, |_, desk, pilot| rest(pilot, desk))
    }

    fn say(&mut self, words: &[&str]) {
        say(&self.desk, 0, words);
    }

    fn did(&mut self, count: usize) -> Vec<String> {
        did(&self.desk, 0, count)
    }

    fn got(&self) -> String {
        seat(&self.desk, 0).got()
    }
}
