//! The mark on a finding in a window that has everything but a window: the
//! panel on a repository of the test, real terminals, and NyX's real editor in
//! one of them, which is asked to show lines as the app asks it. The agents
//! that review are calls of the service that has the reviews.

use super::super::delivery::tests::*;
use super::super::sources::tests::How;
use super::*;
use crate::app::following::show_of;
use crate::app::pilot_tests::wait;
use crate::gitpanel::findings::tests::World;
use crate::gitpanel::findings::{Ask, Edit};
use crate::gitpanel::pointing::tests::Bench;
use crate::gitpanel::{Key, Mods, Outcome, Panel};
use nyx_edit::pointing::View;
use nyx_review::FindingId;
use nyx_vt::Point;

const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };

/// The mark in a window that has `panel` and no editor, for its picture.
pub(crate) fn marked_in(panel: &Panel, size: (f32, f32), scale: f32) -> Option<Found> {
    on_page(&panel.lit_in((size.0 * scale, size.1 * scale), scale)?)
}

/// Terminals with the panel beside them, and the reviews.
struct Scene {
    desk: Desk,
    world: World,
    following: Following,
}

impl Scene {
    /// Two findings: "submit" is about lines 200 and 201, and "price" about
    /// line 12. The page of the first one shows.
    fn new(name: &str, shells: usize) -> Scene {
        let mut world = World::new(&format!("found-{name}"));
        let (review, _) = world.start("Checkout");
        world.add(&review, "submit", (200, 201));
        world.add(&review, "price", (12, 12));
        let mut desk = Desk::project(&format!("found-{name}"), shells);
        desk.git = Some(Bench::of(&world.work, world.panel(1440.0)));
        let mut scene = Scene { desk, world, following: Following::default() };
        scene.key(Key::Enter);
        scene
    }

    fn panel(&mut self) -> &mut Bench {
        self.desk.git.as_mut().unwrap()
    }

    /// A key of the person in the panel, and all that is read for it.
    fn key(&mut self, key: Key) -> Outcome {
        let out = self.panel().panel.key(&key, NONE);
        self.panel().run_jobs();
        out
    }

    fn press(&mut self, key: &str) -> Outcome {
        self.key(Key::Char(key.into()))
    }

    /// An agent publishes a finding about line `line`.
    fn publish(&mut self, id: &str, line: u32) {
        let review = self.world.service.reviews()[0].id.clone();
        let change = self.world.add(&review, id, (line, line));
        let reviews = self.world.service.reviews();
        let panel = self.panel();
        panel.panel.show_reviews(&reviews, Some(&change));
        panel.run_jobs();
    }

    fn at(&self, finding: &str) -> At {
        At { review: self.world.service.reviews()[0].id.clone(), finding: FindingId::new(0, finding), location: 0 }
    }

    /// The mark there is now, as `App::found_view` has it.
    fn mark(&self) -> Option<Found> {
        self.mark_after(None)
    }

    fn mark_after(&self, before: Option<&Found>) -> Option<Found> {
        let reviews = self.world.service.reviews();
        let of = |at: &At| Some(says(&reviews[0], reviews[0].items.iter().find(|i| i.is(&at.finding))?));
        found_in(self.desk.on(), &self.following, of, before, Instant::now())
    }

    /// The finding that has the mark, and what that is on.
    fn marked(&self) -> Option<(String, Layer)> {
        self.mark().map(|f| (f.words, f.on))
    }

    // The editor.

    /// The person opens the place that shows in the editor of shell `n`, which
    /// has the file open.
    fn follow(&mut self, n: usize) -> Edit {
        let Outcome::Review(Ask::Edit(to)) = self.press("o") else { panic!("the editor is not asked for") };
        self.show(n, &to);
        to
    }

    fn show(&mut self, n: usize, to: &Edit) {
        self.desk.pane(n).write(show_of(to).sequence().into_bytes());
        self.following.asked(self.desk.ids[n], to.at.clone(), to.lines);
    }

    /// Waits for what the editor of shell `n` says of the lines, and gives it
    /// back untold.
    fn answer(&mut self, n: usize) -> String {
        let mut said = Vec::new();
        wait_mut(|| {
            said.extend(self.desk.hear(n));
            !said.is_empty()
        });
        said.pop().unwrap()
    }

    /// As `App::editor_said`.
    fn tell(&mut self, n: usize, said: &str) {
        let by = self.desk.pane(n).edit_door.as_ref().map(|door| door.key.clone());
        self.following.said(self.desk.ids[n], by.as_deref(), said);
    }

    fn rows(&self) -> Vec<Rect> {
        self.mark().map(|f| f.rows).unwrap_or_default()
    }
}

fn wait_mut(mut done: impl FnMut() -> bool) {
    let by = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < by, "it never came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The checkout that the findings are about, open in the editor of shell 0.
fn with_editor(name: &str, shells: usize) -> Scene {
    let mut scene = Scene::new(name, shells);
    let file = scene.world.work.join("src/checkout.ts");
    let text = std::fs::read_to_string(&file).unwrap();
    scene.desk.edit(0, file.to_str().unwrap(), &text, How::Plain);
    scene
}

const PAGE_DOWN: &[u8] = b"\x1b[6~";

#[test]
fn a_new_place_is_shown_while_a_and_b_are_pinned_and_the_draft_stays() {
    let mut s = Scene::new("pinned", 1);
    s.desk.pane(0).term.lock().term.advance(b"\x1b[2J\x1b[H$ npm test\r\nfirst failure\r\nsecond failure\r\n");
    let mut pilot = s.desk.draft("Which one is it?");
    let source = s.desk.ids[0];
    for line in [1, 2] {
        assert!(matches!(pilot.pick(source, &mut s.desk.pane(0).term.lock().term, Point::new(line, 0)), Picked::At(_)));
    }
    let draft = |s: &Scene, pilot: &Pilot| {
        let mut view = PilotView::default();
        place_targets(&mut view, pilot, s.desk.on(), None, Instant::now());
        (pilot.payload(), pilot.draft().text.clone(), view.outlines)
    };
    let before = draft(&s, &pilot);
    assert_eq!((before.2.len(), s.marked()), (2, Some(("Finding submit".into(), Layer::Git))));
    let first = s.rows();
    // An agent has another place to show. It waits for the person to go there.
    s.publish("late", 13);
    assert_eq!((s.marked().unwrap().0.as_str(), s.rows()), ("Finding submit", first.clone()));
    s.press("n");
    s.press("n");
    let late = s.mark().unwrap();
    assert_eq!((late.at, late.words.as_str(), late.who.as_str(), late.rows.len()), (s.at("late"), "Finding late", "tester", 1));
    assert!(late.rows != first && late.on == Layer::Git);
    assert!(draft(&s, &pilot) == before, "the draft, its targets and their marks are what they were");
}

/// One mark: in the editor once that says it has the lines, and in the diff
/// for as long as it does not, or when the person is at another finding.
#[test]
fn a_place_is_marked_where_the_person_has_it() {
    let mut s = with_editor("editor", 1);
    assert_eq!(s.marked().unwrap(), ("Finding submit".into(), Layer::Git));
    s.follow(0);
    let said = s.answer(0);
    assert_eq!(s.marked().unwrap().1, Layer::Git, "the editor has not been heard");
    s.tell(0, &said);
    let mark = s.mark().unwrap();
    assert_eq!((mark.at.clone(), mark.on, mark.pane, mark.rows.len()), (s.at("submit"), Layer::Panes, area(0), 2));
    let row = ((mark.rows[0].y - area(0).y) / M.cell_h) as usize;
    let text = crate::app::pilot_tests::text(s.desk.pane(0));
    assert!(text.lines().nth(row).unwrap().contains("submit();"), "row {row}: {text}");
    // At another finding of the panel, that one has it; and the editor again
    // once the panel closes, as it does by itself in a narrow window.
    s.press("n");
    assert_eq!(s.marked().unwrap(), ("Finding price".into(), Layer::Git));
    s.panel().panel.toggle();
    assert_eq!(s.mark().unwrap(), mark);
    // The pane is in another tab.
    let rects = std::mem::take(&mut s.desk.rects);
    assert_eq!(s.mark(), None);
    s.desk.rects = rects;
    // While its next frame is on its way, the last one is what shows.
    s.desk.pane(0).term.lock().term.advance(b"\x1b[?2026h");
    assert_eq!((s.mark(), s.mark_after(Some(&mark))), (None, Some(mark.clone())));
    assert_eq!(s.mark_after(Some(&Found { at: s.at("price"), ..mark })), None, "not one of another place");
}

/// The buffer has other text than the file: the mark is where the lines are in
/// that, and nowhere once they are not what was reviewed.
#[test]
fn an_unsaved_buffer_carries_the_mark_with_its_lines() {
    let mut s = with_editor("unsaved", 1);
    s.follow(0);
    let said = s.answer(0);
    s.tell(0, &said);
    s.panel().panel.toggle();
    let before = s.rows();
    let marked = |view: &View| view.mark().map(|part| part.lines);
    // Two rows are put in over them, and the file has none of that.
    s.desk.keys(0, b"\r\r", |view| view.unsaved && marked(view) == Some((201, 202)));
    let after = s.rows();
    assert_eq!((after.len(), after[0].y - before[0].y), (2, 2.0 * M.cell_h));
    // Scrolled away, then back.
    s.desk.keys(0, PAGE_DOWN, |view| view.top > 202);
    assert_eq!(s.mark(), None);
    s.desk.keys(0, b"\x1b[5~", |view| view.top < 200);
    assert_eq!(s.rows().len(), 2);
    // A letter in the second of them, where the caret is a line down.
    s.desk.keys(0, b"\x1b[Bx", |view| marked(view).is_none());
    assert_eq!(s.mark(), None);
    let said = s.answer(0);
    s.tell(0, &said);
    assert_eq!(s.mark(), None);
    // The finding is where it was, with its lines in the diff.
    s.panel().panel.toggle();
    s.panel().run_jobs();
    assert_eq!(s.marked().unwrap(), ("Finding submit".into(), Layer::Git));
}

/// Answers and editors that come after the person went on: an answer about the
/// lines asked for before, an editor that took the place of the one that gave
/// it, and a pane that closed.
#[test]
fn what_comes_late_moves_no_mark_to_another_place_pane_or_buffer() {
    let mut s = with_editor("late", 2);
    let first = s.follow(0);
    let of_first = s.answer(0);
    s.press("n");
    let second = s.follow(0);
    let of_second = s.answer(0);
    s.panel().panel.toggle();
    assert!(first.at != second.at && of_first != of_second);
    // The first answer is heard only now: the editor marks other lines.
    s.tell(0, &of_first);
    assert_eq!(s.mark(), None);
    // Of another pane, which was asked nothing.
    s.tell(1, &of_second);
    assert_eq!(s.mark(), None);
    s.tell(0, &of_second);
    assert_eq!(s.marked().unwrap(), ("Finding price".into(), Layer::Panes));
    s.tell(0, &of_first);
    assert_eq!(s.marked().unwrap(), ("Finding price".into(), Layer::Panes));
    // It leaves, and an editor of another file is there before anybody was
    // told that it did; that one is asked for lines by somebody else.
    s.desk.pane(0).write(b"\x1b[119;9u".to_vec());
    wait(|| !input::editor_mode(s.desk.pane(0).mode()));
    assert_eq!(s.mark(), None);
    let order = s.world.work.join("src/order.ts");
    let text = std::fs::read_to_string(&order).unwrap();
    s.desk.edit(0, order.to_str().unwrap(), &text, How::Plain);
    let lines = nyx_edit::reviewed::Reviewed { start: 2, end: 2, digest: nyx_edit::reviewed::digest(["line 2;"]) };
    s.desk.pane(0).write(nyx_edit::reviewed::Show::Lines(lines).sequence().into_bytes());
    let shown = |s: &Scene| s.desk.pane(0).term.lock().term.editor_view().and_then(View::parse).is_some_and(|view| view.mark().is_some());
    wait(|| shown(&s));
    assert_eq!(s.mark(), None, "it has a mark of its own, which is no place of this finding");
    s.desk.panes.remove(&s.desk.ids[0]);
    assert_eq!(s.mark(), None);
}

/// Nothing moves, so there is nothing to draw: a frame that asks again gets the
/// same mark, which the window's chrome is not laid out again for.
#[test]
fn a_mark_at_rest_is_the_same_in_every_frame() {
    let mut s = with_editor("rest", 1);
    let page = s.mark();
    assert!(page.is_some() && (0..50).all(|_| s.mark() == page));
    s.follow(0);
    let said = s.answer(0);
    s.tell(0, &said);
    let editor = s.mark();
    assert!(editor != page && (0..50).all(|_| s.mark() == editor));
}
