//! The Review section on a repository on disk, with the service the app has:
//! what a published finding does to the panel, and what Show shows.

use std::path::PathBuf;

use nyx_git::Repo;
use nyx_review::wire::{self, Joined, Request};
use nyx_review::{Change, Finding, NewReview, Origin, Pane, Service, Token, source};

use super::super::branches::tests::{commit, git, real_repo};
use super::super::{Mode, NARROW_WIDTH, Outcome, Panel, Section, WIDTH, heights};
use super::*;
use crate::ui::git::diff::{DiffRowKind, Kind};
use crate::ui::git::diff::DiffView;
use crate::ui::git::finding::{FindingView, Line, Row, Under};
use crate::ui::git::pr::PullKind;
use crate::ui::git::{Body, RowView};

pub(super) const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };
pub(super) const AGENT: Pane = Pane { pid: 7, pane: 1 };

/// The most views of the list that a key makes, with the one that is drawn.
pub(super) const VIEWS: usize = 8;

/// What was worked out since it was last asked for (`work`): lists of rows,
/// rows, and pages of words. It says what a key costs, whatever the computer
/// does meanwhile.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Work {
    pub lists: usize,
    pub rows: usize,
    pub pages: usize,
}

thread_local! {
    static WORK: std::cell::Cell<Work> = const { std::cell::Cell::new(Work { lists: 0, rows: 0, pages: 0 }) };
}

pub(super) fn worked(count: impl FnOnce(&mut Work)) {
    WORK.with(|w| {
        let mut work = w.get();
        count(&mut work);
        w.set(work);
    });
}

pub(super) fn work() -> Work {
    WORK.with(std::cell::Cell::take)
}

pub(super) fn ch(c: &str) -> Key {
    Key::Char(c.into())
}

/// `n` lines, but for those changed.
pub(super) fn lines(n: u32, changed: &[(u32, &str)]) -> String {
    (1..=n).map(|i| changed.iter().find(|(at, _)| *at == i).map_or(format!("line {i};\n"), |(_, t)| format!("{t}\n"))).collect()
}

/// A repository on a branch with two files changed, and the reviews of it.
pub(crate) struct World {
    pub(crate) top: PathBuf,
    pub(crate) work: PathBuf,
    pub(crate) service: Service,
}

impl World {
    pub(crate) fn new(name: &str) -> World {
        let (top, _origin, work) = real_repo(&format!("findings-{name}"));
        std::fs::create_dir_all(work.join("src")).unwrap();
        commit(&work, "src/checkout.ts", &lines(300, &[]), "Checkout");
        commit(&work, "src/order.ts", &lines(30, &[]), "Order");
        git(&work, &["switch", "-q", "-c", "feat"]);
        commit(&work, "src/a.ts", &lines(60, &[]), "A file before the others");
        commit(&work, "src/checkout.ts", &lines(300, &[(12, "price();"), (200, "submit();"), (201, "submit();")]), "Submit");
        World { top, work, service: Service::default() }
    }

    /// `nyx review start --base main`.
    pub(crate) fn start(&mut self, title: &str) -> (ReviewId, Change) {
        self.start_on(title, &source::What::Base("main".into()))
    }

    pub(crate) fn start_on(&mut self, title: &str, what: &source::What) -> (ReviewId, Change) {
        let repo = Repo::open(&self.work).unwrap();
        let (comparison, snapshot) = source::begin(&repo, what).unwrap();
        let new = NewReview { root: source::root(&repo).unwrap(), title: title.into(), agent: Some("tester".into()), comparison, snapshot, origin: Origin::Agent };
        match self.service.handle(AGENT, Request::Start { new }).change {
            Some(Change::Started(id)) => (id.clone(), Change::Started(id)),
            other => panic!("{other:?}"),
        }
    }

    /// `nyx review add`: a finding `id` on lines `at` of the new checkout.
    pub(crate) fn add(&mut self, review: &ReviewId, id: &str, at: (u32, u32)) -> Change {
        self.add_with(review, id, at, 1, "Two POST requests.")
    }

    pub(crate) fn add_with(&mut self, review: &ReviewId, id: &str, (start, end): (u32, u32), sequence: u64, evidence: &str) -> Change {
        self.publish(review, (id, sequence, evidence), serde_json::json!([{"kind": "diff", "path": "src/checkout.ts", "side": "new", "start": start, "end": end}]))
    }

    /// `n` findings about the same line, "f0" and on: git is asked once.
    pub(crate) fn fill(&mut self, review: &ReviewId, n: usize) {
        self.publish(review, ("f0", 1, "Why."), serde_json::json!([{"kind": "file", "path": "src/checkout.ts", "start": 12, "end": 12}]));
        self.copies(review, n);
    }

    /// `n` findings as "f0", that one among them.
    pub(super) fn copies(&mut self, review: &ReviewId, n: usize) {
        let first = Arc::clone(&self.service.reviews()[0].items[0]);
        for i in 1..n {
            let finding = Finding { id: format!("f{i}"), title: format!("Finding f{i}"), ..first.finding.clone() };
            let done = self.service.handle(AGENT, Request::Add { review: review.clone(), token: None, finding, bindings: first.bindings.clone() });
            assert!(done.change.is_some(), "{:?}", done.answer);
        }
    }

    /// The same for any locations.
    pub(crate) fn publish(&mut self, review: &ReviewId, (id, sequence, evidence): (&str, u64, &str), locations: serde_json::Value) -> Change {
        let json = serde_json::json!({
            "version": 1, "id": id, "sequence": sequence, "severity": "high", "category": "correctness", "confidence": "reproduced",
            "title": format!("Finding {id}"), "impact": "One checkout creates `two` orders.", "evidence": evidence,
            "locations": locations,
        });
        self.found(review, None, &json)
    }

    /// `nyx review contributor`: let `name` in.
    pub(crate) fn join(&mut self, review: &ReviewId, name: &str) -> Token {
        let done = self.service.handle(AGENT, Request::Contributor { review: review.clone(), name: name.into(), role: None });
        wire::answer::<Joined>(&done.answer.unwrap()).unwrap().token
    }

    /// Finding `json` of whoever has `token`, or of who started the review.
    pub(crate) fn found(&mut self, review: &ReviewId, token: Option<&Token>, json: &serde_json::Value) -> Change {
        let finding = Finding::parse(json.to_string().as_bytes()).unwrap();
        let reviews = self.service.reviews();
        let of = reviews.iter().find(|r| r.id == *review).unwrap();
        let bound = source::bind(&Repo::open(&self.work).unwrap(), &of.comparison, &of.snapshot, &finding).unwrap();
        let done = self.service.handle(AGENT, Request::Add { review: review.clone(), token: token.cloned(), finding, bindings: bound.bindings });
        done.change.unwrap_or_else(|| panic!("{:?}", done.answer))
    }

    /// A panel open on the Review section, all its jobs answered.
    pub(crate) fn panel(&self, window: f32) -> Panel {
        let mut p = Panel::default();
        p.set_window(window, 900.0);
        p.toggle();
        p.follow(Some(&self.work), None);
        p.show_reviews(&self.service.reviews(), None);
        p.go(Section::Review);
        p.run_jobs();
        p
    }

    pub(super) fn tell(&self, p: &mut Panel, change: &Change) {
        p.show_reviews(&self.service.reviews(), Some(change));
        p.run_jobs();
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.top);
    }
}

pub(super) fn rows(p: &Panel) -> Vec<Row> {
    let Body::Window(w) = p.view(1.0).screen.body else { panic!("no list") };
    let row = |r: RowView| if let RowView::InCard { row, .. } = r && let RowView::Finding(Line::Row(row)) = *row { Some(row) } else { None };
    w.rows.into_iter().filter_map(row).collect()
}

/// The title of the finding selected.
pub(super) fn selected(p: &Panel) -> Option<String> {
    let v = p.view(1.0);
    let Body::Window(w) = v.screen.body else { panic!("no list") };
    match w.rows.get(v.selected?.checked_sub(w.first)?)? {
        RowView::InCard { row, .. } => match &**row {
            RowView::Finding(Line::Row(r)) => Some(r.title.clone()),
            other => panic!("{other:?} is selected"),
        },
        other => panic!("{other:?} is selected"),
    }
}

pub(super) fn page(p: &Panel) -> FindingView {
    match p.view(1.0).screen.body {
        Body::Finding(f) => *f,
        other => panic!("{other:?}"),
    }
}

/// The diff under the words, once it was read.
pub(super) fn diff(p: &Panel) -> Option<DiffView> {
    page(p).under.and_then(|u| if let Under::Diff(d) = u { Some(d) } else { None })
}

/// The lines marked: their numbers, their text and where they are.
pub(super) fn marked(p: &Panel) -> Vec<(Option<u32>, String, f32)> {
    let rows = diff(p).expect("a diff").rows;
    rows.into_iter()
        .filter(|r| r.marked.is_some())
        .map(|r| match r.kind {
            DiffRowKind::Line { new, text, kind: Kind::Added | Kind::Context, .. } => (new, text, r.y),
            other => panic!("{other:?} is marked"),
        })
        .collect()
}

/// All the words of the page in view.
pub(super) fn words(p: &Panel) -> String {
    let text = |k: &PullKind| match k {
        PullKind::Title { text, .. } | PullKind::Note { text, .. } | PullKind::Code { text, .. } => text.clone(),
        PullKind::Heading { title, .. } => title.clone(),
        PullKind::State { chip, text, .. } => format!("{} {}", chip.text, text.iter().map(|s| s.text.as_str()).collect::<String>()),
        PullKind::Text { spans, .. } => spans.iter().map(|s| s.text.as_str()).collect(),
        PullKind::Place { path, line, chips, .. } => format!("{path}{line} {}", chips.iter().map(|c| c.text.as_str()).collect::<String>()),
        _ => String::new(),
    };
    page(p).words.iter().map(|(_, r)| text(&r.kind)).collect::<Vec<_>>().join("\n")
}

pub(super) fn top_of(p: &Panel) -> f32 {
    p.stacks[Section::Review.index()].frames()[0].list.top
}

/// Show opens the diff at the finding's own lines, marks them and nothing
/// else, at both widths of the panel; from ↩ and from the row's button.
#[test]
fn show_reveals_the_lines_and_marks_them() {
    let mut w = World::new("show");
    let (review, _) = w.start("Checkout");
    w.add(&review, "price", (12, 12));
    w.add(&review, "submit", (200, 201));
    for (window, width) in [(1440.0, WIDTH), (1100.0, NARROW_WIDTH)] {
        for button in [false, true] {
            let mut p = w.panel(window);
            assert_eq!(rows(&p).iter().map(|r| (r.title.as_str(), r.place.as_str(), !r.state.is_empty())).collect::<Vec<_>>(), [
                ("Finding price", "src/checkout.ts:12", false),
                ("Finding submit", "src/checkout.ts:200-201", false)
            ]);
            assert_eq!(selected(&p).as_deref(), Some("Finding price"), "it opens on the first");
            p.key(&ch("j"), NONE);
            if button {
                p.click_action(ACT_SHOW);
            } else {
                p.key(&Key::Enter, NONE);
            }
            assert_eq!(page(&p).under, Some(Under::Reading), "{width}");
            p.run_jobs();
            let lines = marked(&p);
            assert_eq!(lines.iter().map(|(n, t, _)| (*n, t.as_str())).collect::<Vec<_>>(), [(Some(200), "submit();"), (Some(201), "submit();")], "{width}");
            assert!(lines[0].2 > 40.0, "with lines above them: {lines:?}");
            let text = words(&p);
            assert!(text.contains("Finding submit") && text.contains("src/checkout.ts:200-201") && text.contains("Evidence"), "{text}");
            // Back on the list, on the same finding.
            assert_eq!(p.key(&Key::Escape, NONE), Outcome::Handled);
            assert_eq!(selected(&p).as_deref(), Some("Finding submit"));
        }
    }
}

/// What comes while the list or a finding shows changes neither what is
/// selected, nor where it is scrolled, nor who has the keys.
#[test]
fn findings_that_arrive_leave_the_selection_and_the_scroll() {
    let mut w = World::new("arrive");
    let (first, _) = w.start("First");
    for i in 0..30 {
        w.add(&first, &format!("a{i}"), (100 + i, 100 + i));
    }
    let mut p = w.panel(1440.0);
    p.key(&ch("j"), NONE);
    p.key(&ch("j"), NONE);
    assert_eq!((selected(&p).as_deref(), top_of(&p)), (Some("Finding a2"), 0.0));
    // In the same review: under all of them.
    let change = w.add(&first, "a30", (12, 12));
    w.tell(&mut p, &change);
    assert_eq!((selected(&p).as_deref(), top_of(&p)), (Some("Finding a2"), 0.0));
    // Scrolled away from the selection, and the keys in the panes.
    p.scroll(600.0);
    p.blur();
    let place = |p: &Panel, title: &str| {
        let v = p.view(1.0);
        let row = p.stacks[Section::Review.index()].top().list.clone();
        let Body::Window(l) = &v.screen.body else { panic!() };
        let i = l.rows.iter().position(|r| matches!(r, RowView::InCard { row, .. } if matches!(&**row, RowView::Finding(Line::Row(r)) if r.title == title))).unwrap();
        super::super::tops(&heights(&v.screen))[l.first + i] - row.top
    };
    let before = place(&p, "Finding a15");
    let scrolled = top_of(&p);
    // A newer review is above it all: what is in view stays there.
    let (second, change) = w.start("Second");
    w.tell(&mut p, &change);
    let change = w.add(&second, "b0", (200, 201));
    w.tell(&mut p, &change);
    assert_eq!(place(&p, "Finding a15"), before);
    assert!(!p.focused && p.section() == Section::Review && p.view(1.0).screen.notice.is_none());
    p.focused = true;
    p.key(&ch("k"), NONE);
    assert_eq!(selected(&p).as_deref(), Some("Finding a1"), "the selection was still on the third");
    assert!(top_of(&p) != scrolled);
    // The same at the very top of the list, for who has a row selected there.
    p.key(&ch("g"), NONE);
    p.key(&ch("g"), NONE);
    p.scroll(-1e6);
    assert_eq!((selected(&p).as_deref(), top_of(&p)), (Some("Finding b0"), 0.0));
    let before = place(&p, "Finding b0");
    let (_, change) = w.start("Third");
    w.tell(&mut p, &change);
    assert!(top_of(&p) > 0.0);
    assert_eq!((selected(&p).as_deref(), place(&p, "Finding b0")), (Some("Finding b0"), before));
    for _ in 0..3 {
        p.key(&ch("j"), NONE);
    }

    // Over a finding that is open, scrolled on by hand.
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    p.key(&ch("j"), NONE);
    let (view, change) = (page(&p), w.add(&first, "a31", (12, 12)));
    w.tell(&mut p, &change);
    assert_eq!(page(&p), view);
}

/// The panel closed, on another section, or on another repository: nothing
/// opens, moves or takes the keys. The first finding is told of, once.
#[test]
fn the_first_finding_is_told_of_and_takes_nothing() {
    let mut w = World::new("quiet");
    let mut closed = Panel::default();
    closed.follow(Some(&w.work), None);
    let mut elsewhere = Panel::default();
    elsewhere.toggle();
    elsewhere.follow(Some(&w.top), None);
    let mut p = Panel::default();
    p.set_window(1440.0, 900.0);
    p.toggle();
    p.follow(Some(&w.work), None);
    p.run_jobs();
    p.blur();
    let (review, change) = w.start("Checkout");
    for q in [&mut p, &mut closed] {
        w.tell(q, &change);
        assert_eq!(q.findings(), Some(0));
    }
    assert!(p.view(1.0).screen.notice.is_none(), "nothing was found yet");
    let change = w.add(&review, "price", (12, 12));
    for q in [&mut p, &mut closed] {
        w.tell(q, &change);
        assert_eq!(q.findings(), Some(1));
        assert!(!q.focused);
    }
    let v = p.view(1.0);
    assert_eq!(v.screen.notice.map(|n| n.text).as_deref(), Some("Finding price"));
    assert_eq!((v.section, v.mode), (Section::Overview, Mode::Docked));
    assert!(!closed.open && p.manual.waiting().is_empty(), "no diff is read for a list that does not show");
    assert!(!elsewhere.show_reviews(&w.service.reviews(), Some(&change)));
    assert_eq!(elsewhere.findings(), None);
    p.key(&ch("j"), NONE);
    let change = w.add(&review, "submit", (200, 201));
    w.tell(&mut p, &change);
    assert!(p.view(1.0).screen.notice.is_none(), "only the first");

    // It takes no key: Esc does what it does without it. And it is not put
    // over what the person is being told.
    let (review, _) = w.start("Later");
    let change = w.add(&review, "later", (12, 12));
    p.focused = true;
    p.notify("Not opened:", "why.");
    w.tell(&mut p, &change);
    assert_eq!(p.view(1.0).screen.notice.map(|n| n.text).as_deref(), Some("why."));
    assert_eq!((p.key(&Key::Escape, NONE), p.focused), (Outcome::Handled, true), "that one it puts away");
    let (review, _) = w.start("Last");
    let change = w.add(&review, "last", (12, 12));
    w.tell(&mut p, &change);
    assert_eq!(p.view(1.0).screen.notice.map(|n| n.text).as_deref(), Some("Finding last"));
    assert_eq!((p.key(&Key::Escape, NONE), p.view(1.0).screen.notice), (Outcome::ToPanes, None));
    let n = p.findings();
    assert_eq!(n, Some(4));

    // Another repository has none of them.
    p.follow(Some(&w.top), None);
    assert_eq!(p.findings(), None);
    p.follow(Some(&w.work.join("src")), None);
    assert_eq!(p.findings(), n);
}

/// The title bar tells of the focused pane's repository, also while the panel
/// is hidden. That is all that follows: what the panel shows of another
/// repository, and what is being written there, is there when it opens again.
#[test]
fn a_hidden_panel_only_tells_of_the_reviews_near() {
    let mut w = World::new("near");
    let (review, _) = w.start("Checkout");
    w.add(&review, "price", (12, 12));
    let mut p = w.panel(1440.0);
    p.key(&ch("/"), NONE);
    p.paste("price");
    p.key(&Key::Escape, NONE);
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    let view = page(&p);
    p.toggle();
    p.come_near(Some(&w.top));
    assert_eq!(p.findings(), None);
    let change = w.add(&review, "submit", (200, 201));
    p.show_reviews(&w.service.reviews(), Some(&change));
    assert_eq!(p.findings(), None);
    assert!(p.manual.waiting().is_empty(), "nothing is read for it");
    p.come_near(Some(&w.work.join("src")));
    assert_eq!(p.findings(), Some(2));
    p.come_near(None);
    assert_eq!(p.findings(), Some(2), "a pane that is nowhere is still beside it");
    p.come_near(Some(&w.top));
    p.toggle();
    p.follow(Some(&w.work), None);
    p.run_jobs();
    assert_eq!((page(&p), p.filters[Section::Review.index()].text.as_str(), p.findings()), (view, "price", Some(2)));
    // Shown, it goes where the pane goes.
    p.follow(Some(&w.top), None);
    assert_eq!((p.findings(), p.filters[Section::Review.index()].text.as_str()), (None, ""));
}

/// The words of a page are laid out once for what they are, not for each key
/// and turn of the wheel.
#[test]
fn the_words_of_a_page_are_laid_out_once() {
    let mut w = World::new("laid");
    let (review, _) = w.start("Checkout");
    let long = format!("```\n{}```\n", "x = 1\n".repeat(200));
    w.add_with(&review, "a", (200, 201), 1, &long);
    let mut p = w.panel(1440.0);
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    page(&p);
    work();
    for _ in 0..50 {
        p.key(&ch("j"), NONE);
        p.scroll(20.0);
        page(&p);
    }
    p.key(&ch("e"), NONE);
    p.key(&ch("G"), NONE);
    let before = words(&p);
    assert_eq!(work().pages, 0);
    // Whatever they are made of makes them anew: what is said of the finding,
    // its text, the lines, the editor, the room.
    let change = w.service.checked(&review, &[FindingId::new(0, "a")], Some(true)).unwrap();
    p.show_reviews(&w.service.reviews(), Some(&change));
    p.key(&Key::Home, NONE);
    assert!(words(&p).contains("verified by you") && work().pages == 1);
    p.show_in_editor(&[InEditor { at: At { review: review.clone(), finding: FindingId::new(0, "a"), location: 0 }, same: true }]);
    assert!(words(&p).contains("Marked in the editor") && work().pages == 1);
    let change = w.add_with(&review, "a", (12, 12), 2, "Short.");
    w.tell(&mut p, &change);
    assert!(words(&p).contains("src/checkout.ts:12") && words(&p) != before);
    p.set_window(1100.0, 900.0);
    work();
    page(&p);
    assert_eq!(work().pages, 1);
}

/// The lines of a finding move or change: it is stale, with the lines as they
/// were, and no other line is marked. Back as they were, they are found again.
#[test]
fn lines_that_changed_are_stale_and_nothing_is_marked() {
    let mut w = World::new("stale");
    let (review, _) = w.start("Checkout");
    w.add(&review, "price", (12, 12));
    w.add(&review, "submit", (200, 201));
    let mut p = w.panel(1440.0);
    p.key(&ch("j"), NONE);
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert_eq!(marked(&p).len(), 2);
    let was = std::fs::read_to_string(w.work.join("src/checkout.ts")).unwrap();
    // Two lines more above them, committed as the shell of the pane does.
    commit(&w.work, "src/checkout.ts", &was.replace("line 100;\n", "line 100;\nnew();\nnew();\n"), "Move");
    p.refresh();
    p.run_jobs();
    assert_eq!(page(&p).under, None);
    let text = words(&p);
    for want in ["src/checkout.ts:200-201 Stale", "These lines have changed since", "The lines, as they were", "submit();\nsubmit();", "Two POST requests."] {
        assert!(text.contains(want), "no {want:?} in {text}");
    }
    p.key(&Key::Escape, NONE);
    let states: Vec<_> = rows(&p).into_iter().map(|r| r.state.into_iter().next().map(|s| s.0)).collect();
    assert_eq!(states, [None, Some("Stale".into())]);
    // The two at the end are only two of the same: still not the ones.
    commit(&w.work, "src/checkout.ts", &was, "Back");
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert_eq!(marked(&p).iter().map(|m| m.0).collect::<Vec<_>>(), [Some(200), Some(201)]);
}

/// A finding that is sent again shows what it says now, and its new lines
/// only once they were looked up.
#[test]
fn an_open_finding_follows_its_update() {
    let mut w = World::new("update");
    let (review, _) = w.start("Checkout");
    w.add(&review, "a", (12, 12));
    let mut p = w.panel(1440.0);
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    assert_eq!(marked(&p)[0].0, Some(12));
    let change = w.add_with(&review, "a", (201, 201), 2, "Now three requests.");
    p.show_reviews(&w.service.reviews(), Some(&change));
    assert!(page(&p).under == Some(Under::Reading) && words(&p).contains("Now three requests."));
    p.run_jobs();
    let lines = marked(&p);
    assert_eq!((lines.len(), lines[0].0), (1, Some(201)), "revealed: it is another place");
}

/// More words than fit over a diff: `e` gives them the page, where they
/// scroll, and gives the diff back where it was.
#[test]
fn long_words_take_the_page_when_asked() {
    let mut w = World::new("words");
    let (review, _) = w.start("Checkout");
    let long = format!("First line\nsecond line\n\n```\n{}```\n\nThe end.", "x = 1\n".repeat(60));
    w.add_with(&review, "a", (200, 201), 1, &long);
    w.add(&review, "b", (200, 201));
    let mut p = w.panel(1440.0);
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    let before = page(&p);
    assert!(diff(&p).is_some() && words(&p).contains("First line\nsecond line") && !words(&p).contains("The end."));
    let hint = |p: &Panel| p.view(1.0).footer.iter().map(|h| h.word.clone()).collect::<Vec<_>>();
    let tools = |p: &Panel| p.view(1.0).screen.tools.iter().map(|t| t.button.label.clone()).collect::<Vec<_>>();
    assert_eq!(tools(&p), ["Split", "Whole text", "Open in editor"]);
    assert_eq!(hint(&p), ["1 of 2", "status", "fix", "copy request", "shortcuts", "back"]);
    p.key(&ch("e"), NONE);
    assert_eq!((page(&p).under, tools(&p)), (None, vec!["Show diff".to_string(), "Open in editor".into()]));
    p.key(&ch("G"), NONE);
    assert!(words(&p).contains("The end."));
    p.scroll(-1e6);
    assert!(words(&p).contains("Finding a"));
    p.click_action(ACT_WORDS);
    assert_eq!(page(&p), before);
    // Few words leave nothing to ask for.
    p.key(&Key::Escape, NONE);
    p.key(&ch("j"), NONE);
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    let before = page(&p);
    assert_eq!(tools(&p), ["Split", "Open in editor"]);
    p.key(&ch("e"), NONE);
    assert_eq!(page(&p), before);
}

/// No review: how one starts. A diff that cannot be read says why, and the
/// finding is still there to read.
#[test]
fn what_is_not_there_is_said() {
    let mut w = World::new("none");
    let p = w.panel(1440.0);
    let Body::Notice(n) = p.view(1.0).screen.body else { panic!() };
    assert_eq!(n.title, "No reviews yet");
    assert!(n.text.iter().any(|s| s.text == "nyx review start"));
    let (review, _) = w.start("Checkout");
    let p = w.panel(1440.0);
    assert_eq!((rows(&p).len(), p.view(1.0).selected), (0, None));
    w.add(&review, "a", (12, 12));
    let mut p = w.panel(1440.0);
    std::fs::rename(w.work.join(".git/HEAD"), w.work.join(".git/HEAD.off")).unwrap();
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    let v = p.view(1.0).screen;
    assert_eq!(v.banner.as_ref().map(|b| b.strong.as_str()), Some("Could not read the diff."));
    assert!(page(&p).under.is_none() && words(&p).contains("price();"));
    std::fs::rename(w.work.join(".git/HEAD.off"), w.work.join(".git/HEAD")).unwrap();
    p.key(&ch("r"), NONE);
    p.run_jobs();
    assert_eq!(marked(&p).len(), 1);
    // Twenty newer reviews: this one is no longer kept.
    for i in 0..20 {
        w.start(&format!("Later {i}"));
    }
    p.show_reviews(&w.service.reviews(), None);
    assert!(matches!(p.view(1.0).screen.body, Body::Notice(n) if n.title == "This finding is gone"));
}
