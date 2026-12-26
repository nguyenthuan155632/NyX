//! Where the lines of each diff are said to be, against where they are
//! drawn, and what of the panel is the diff. The repository is a temporary
//! one, and the pull request a fixture: nothing here reaches GitHub.

use super::*;
use crate::gitpanel::branches::tests::{commit, git, real_repo};
use crate::gitpanel::click_tests::{layout_under, layout_with, on_disk, words_in};
use crate::gitpanel::github::tests::Temp;
use crate::gitpanel::pulls::review_tests::{CELL, reviewing, threaded, to_file};
use crate::gitpanel::{Key, Mods, Outcome, Section};
use crate::scene::{Font, Label, Prim};
use crate::ui::Layout;
use crate::ui::git::diff::{LINE_H, SIGN_W, SIZE};
use crate::ui::pilotbar::PilotView;
use std::time::Instant;

const SCALE: f32 = 2.0;

/// A panel with a repository of its own, as a window has it, and what a hand
/// at it does.
pub(crate) struct Bench {
    /// Removed at the end.
    top: Option<PathBuf>,
    _temp: Option<Temp>,
    pub(crate) work: PathBuf,
    pub(crate) panel: Watched,
}

/// Lines `1..=n` of a file, in Rust so to say.
pub(crate) fn lines(n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("let line_{i} = {i};")).collect()
}

fn joined(lines: &[String]) -> String {
    lines.iter().map(|l| format!("{l}\n")).collect()
}

impl Bench {
    /// `src/login.rs` with a long hunk and one far under it, not staged, and
    /// a commit of a file with two hunks under that.
    pub(crate) fn new(name: &str) -> Bench {
        let (top, _, work) = real_repo(&format!("pointing-{name}"));
        std::fs::create_dir_all(work.join("src")).unwrap();
        let mut text = lines(140);
        commit(&work, "src/login.rs", &joined(&text), "Log in");
        commit(&work, "src/other.rs", &joined(&lines(60)), "Another file");
        let mut other = lines(60);
        other[4] = "let line_5 = five();".into();
        other[49] = "let line_50 = fifty();".into();
        commit(&work, "src/other.rs", &joined(&other), "Call them");
        // Lines 41 and 42 are another two and one more, and 100 is gone.
        text[40] = "let wide = 41;".into();
        text[41] = "let long = 42;".into();
        text.insert(42, "let more = 43;".into());
        text.remove(100);
        std::fs::write(work.join("src/login.rs"), joined(&text)).unwrap();
        let panel = Watched::new(on_disk(&work, 1440.0, Section::Overview));
        Bench { top: Some(top), _temp: None, work, panel }
    }

    /// The review of a pull request, on a file with a line in place of
    /// another and threads on both.
    pub(crate) fn review(name: &str) -> Bench {
        let t = Temp::new(&format!("pointing-{name}"));
        let mut p = reviewing(&t, threaded(&t));
        to_file(&mut p, CELL);
        let work = p.env.repo.root.clone().unwrap();
        Bench { top: None, _temp: Some(t), work, panel: Watched::new(p) }
    }

    /// The window of `panel`, which is of the repository at `work`.
    pub(crate) fn of(work: &Path, panel: Panel) -> Bench {
        Bench { top: None, _temp: None, work: work.into(), panel: Watched::new(panel) }
    }

    pub(crate) fn git(&self, args: &[&str]) -> String {
        git(&self.work, args)
    }

    pub(crate) fn write(&self, file: &str, text: &str) {
        std::fs::write(self.work.join(file), text).unwrap();
    }

    pub(crate) fn text(&self, file: &str) -> String {
        std::fs::read_to_string(self.work.join(file)).unwrap()
    }

    /// Puts `new` in place of `old` in `file`, as an editor saves it.
    pub(crate) fn change(&self, file: &str, old: &str, new: &str) {
        let text = self.text(file);
        assert_eq!(text.matches(old).count(), 1, "{old:?}");
        self.write(file, &text.replace(old, new));
    }

    /// The panel reads the repository again, as when the window comes back.
    pub(crate) fn read(&mut self) {
        self.panel.refresh();
        self.panel.run_jobs();
    }

    /// Runs what the panel has waiting; how many that were.
    pub(crate) fn run_jobs(&mut self) -> usize {
        self.panel.run_jobs()
    }

    /// Runs what the panel has waiting now, and not what comes of it.
    pub(crate) fn run_round(&mut self) {
        for done in self.panel.manual.run_all() {
            if let Some(done) = self.panel.hub.receive(done) {
                self.panel.deliver(done);
            }
        }
    }

    pub(crate) fn waits(&self) -> usize {
        self.panel.manual.waiting().len()
    }

    pub(crate) fn layout(&self) -> Layout {
        layout_with(&self.panel, Hit::None)
    }

    /// The same with `pilot` open.
    pub(crate) fn layout_under(&self, pilot: &PilotView) -> Layout {
        layout_under(&self.panel, Hit::None, Some(pilot))
    }

    pub(crate) fn window(&self) -> InWindow<'_> {
        InWindow { panel: &self.panel, size: (self.panel.window.0 * SCALE, self.panel.window.1 * SCALE), scale: SCALE }
    }

    pub(crate) fn shown(&self) -> Rc<Shown> {
        self.window().shown().expect("a diff shows")
    }

    /// Opens the diff of `file`, the `nth` row that has it.
    pub(crate) fn open(&mut self, file: &str, nth: usize) {
        let (row, _) = self.row(file, nth);
        for _ in 0..2 {
            assert_eq!(self.panel.press(Hit::GitRow(row), Instant::now()), Outcome::Handled);
        }
        self.panel.run_jobs();
        self.shown();
    }

    /// The `nth` row of the Overview that has `file`, which shows then.
    pub(crate) fn row(&mut self, file: &str, nth: usize) -> (usize, Rect) {
        self.panel.go(Section::Overview);
        while self.panel.stacks[Section::Overview.index()].depth() > 1 {
            self.key("Esc", false);
        }
        let l = self.layout();
        let name = file.rsplit('/').next().unwrap();
        let mut rows: Vec<(usize, Rect)> = l.hits.iter().filter_map(|(r, h)| if let Hit::GitRow(i) = h { Some((*i, *r)) } else { None }).collect();
        rows.retain(|(_, r)| words_in(&l, *r).contains(name));
        rows.sort_by_key(|(i, _)| *i);
        rows[nth]
    }

    /// Shows the commit whose subject has `subject`.
    pub(crate) fn commit(&mut self, subject: &str) {
        self.panel.go(Section::Commits);
        self.panel.run_jobs();
        let l = self.layout();
        let row = l.hits.iter().find_map(|(r, h)| if let Hit::GitRow(i) = h { words_in(&l, *r).contains(subject).then_some(*i) } else { None });
        self.panel.press(Hit::GitRow(row.expect("a commit of that name")), Instant::now());
        self.panel.run_jobs();
        self.shown();
    }

    pub(crate) fn section(&mut self, section: Section) {
        self.panel.go(section);
        self.panel.run_jobs();
    }

    pub(crate) fn key(&mut self, key: &str, shift: bool) {
        let key = match key {
            "Enter" => Key::Enter,
            "Esc" => Key::Escape,
            k => Key::Char(k.into()),
        };
        self.panel.key(&key, Mods { shift, ..Mods::default() });
    }

    /// Where the text `words` is drawn in the diff: the `nth` of them.
    pub(crate) fn at(&self, words: &str, nth: usize) -> (f32, f32) {
        let (l, rows) = (self.layout(), self.shown().rows);
        let found = labels(&l).filter(|t| t.text.contains(words) && rows.contains(t.x + 1.0, t.y)).nth(nth);
        let label = found.unwrap_or_else(|| panic!("{words:?} is not drawn"));
        (label.x + 3.0, label.y)
    }

    /// The middle of the button of the diff that says `words`.
    pub(crate) fn button(&self, words: &str) -> (f32, f32) {
        let (l, area) = (self.layout(), self.shown().area);
        let of = |(r, h): &&(Rect, Hit)| matches!(h, Hit::GitAction(_)) && area.contains(r.x, r.y) && words_in(&l, *r).contains(words);
        let (r, _) = l.hits.iter().find(of).unwrap_or_else(|| panic!("no button says {words:?}"));
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        if let Some(top) = &self.top {
            let _ = std::fs::remove_dir_all(top);
        }
    }
}

fn labels(l: &Layout) -> impl Iterator<Item = &Label> {
    l.under.iter().chain(&l.over).filter_map(|p| if let Prim::Label(t) = p { Some(t) } else { None })
}

/// Every line that is said to show is drawn there, and no other is drawn.
/// How many pieces there are.
fn drawn_as_told(b: &Bench, what: &str) -> usize {
    let (l, shown) = (b.layout(), b.shown());
    let m = |t: &Label| t.text.chars().count() as f32 * t.size * 0.6;
    let is_text = |t: &&Label| t.font == Font::Mono && t.size == SIZE * SCALE && shown.rows.contains(t.x, t.y);
    let mut told = 0;
    let mut signs = 0;
    for p in shown.pieces.iter().filter(|p| p.row.h == LINE_H * SCALE) {
        let line = &shown.diff.files[p.file].hunks[p.hunk].lines[p.line];
        let on = |t: &&Label| (t.y - (p.row.y + p.row.h / 2.0)).abs() < 0.6 && t.x >= p.text.x - 0.6 && t.x < p.row.x + p.row.w;
        let here: Vec<&Label> = labels(&l).filter(is_text).filter(on).collect();
        let text = here.iter().find(|t| !["+", "−", " "].contains(&t.text.as_str()));
        if let Some(text) = text {
            // A tab is drawn as spaces.
            let bare = |s: &str| s.split_whitespace().collect::<String>();
            assert!(bare(&line.text).contains(&bare(&text.text)), "{what}: {:?} in {:?}", text.text, line.text);
            assert!((text.x - p.text.x).abs() < 0.6 || (text.x - p.text.x - SIGN_W * SCALE).abs() < 0.6, "{what}: {} and {}", text.x, p.text.x);
            let end = (text.x + m(text)).min(p.row.x + p.row.w);
            assert!((end - p.text.x - p.text.w).abs() < 30.0, "{what}: {:?} ends at {end}, not {}", text.text, p.text.x + p.text.w);
        } else {
            assert_eq!(line.text, "", "{what}: nothing is drawn at {p:?}");
        }
        let (x, y) = (p.row.x + p.row.w / 2.0, p.row.y + p.row.h / 2.0);
        let at = shown.line_at((x, y)).unwrap();
        assert_eq!((at.file, at.hunk, at.line), (p.file, p.hunk, p.line), "{what}");
        assert!(shown.pieces_of(at).any(|q| q == p), "{what}");
        signs += usize::from(line.kind != LineKind::Context && here.iter().any(|t| ["+", "−"].contains(&t.text.as_str())));
        told += 1;
    }
    let whole = |t: &&Label| t.y - LINE_H * SCALE / 2.0 >= shown.rows.y - 0.6 && t.y + LINE_H * SCALE / 2.0 <= shown.rows.y + shown.rows.h + 0.6;
    let drawn = labels(&l).filter(is_text).filter(whole).filter(|t| ["+", "−"].contains(&t.text.as_str())).count();
    assert_eq!(signs, drawn, "{what}: a changed line that is drawn is said to be");
    told
}

#[test]
fn the_lines_of_a_file_are_where_they_are_drawn() {
    let mut b = Bench::new("file");
    let long = format!("let wide = \"{}\";\tlet tab = 1;", "a word and ".repeat(20));
    b.change("src/login.rs", "let wide = 41;", &long);
    b.change("src/login.rs", "let long = 42;", "");
    b.read();
    // With a page that lists the files there is none.
    assert!(b.window().shown().is_none());
    for window in [1440.0, 1100.0, 900.0] {
        b.panel.set_window(window, 520.0);
        for expanded in [false, true] {
            b.panel.expanded = expanded;
            b.open("src/login.rs", 0);
            let what = format!("{window} {expanded}");
            assert!(drawn_as_told(&b, &what) > 4, "{what}");
            // As it scrolls, by rows and by less.
            let first = b.shown().pieces[0];
            for by in [7.0, 20.0, 33.0, 1e6] {
                b.panel.scroll_at(by, 20.0);
                drawn_as_told(&b, &what);
            }
            assert_ne!(b.shown().pieces[0], first, "{what}");
        }
    }
    let shown = b.shown();
    assert_eq!((&shown.of, shown.only.as_deref(), &shown.root), (&Of::Unstaged, Some(Path::new("src/login.rs")), &b.work));
}

#[test]
fn the_lines_of_a_commit_are_where_they_are_drawn() {
    let mut b = Bench::new("commit");
    b.commit("Call them");
    let shown = b.shown();
    let sha = b.git(&["rev-parse", "HEAD"]).trim().to_string();
    let Of::Commit { sha: of, short, merge: false } = &shown.of else { panic!("{:?}", shown.of) };
    assert!(*of == sha && sha.starts_with(short.as_str()) && short.len() < 12, "{of} {short}");
    assert!(drawn_as_told(&b, "commit") > 5);
    // The list, the commit's buttons and its files are not the diff.
    let l = b.layout();
    for (r, hit) in l.hits.iter().filter(|(_, h)| matches!(h, Hit::GitRow(_) | Hit::GitAction(_) | Hit::GitSection(_) | Hit::GitExpand)) {
        assert!(!b.window().is_on_diff(*hit, (r.x + r.w / 2.0, r.y + r.h / 2.0)), "{hit:?}");
    }
    // With the keys in the diff, and the field of a branch over it.
    b.key("Enter", false);
    b.panel.scroll_at(60.0, 20.0);
    assert!(drawn_as_told(&b, "the page of a commit") > 5);
    b.key("Esc", false);
    b.key("b", false);
    assert!(drawn_as_told(&b, "with a field") > 3);
}

#[test]
fn the_lines_of_a_review_are_where_they_are_drawn() {
    let mut b = Bench::review("review");
    assert_eq!(b.shown().of, Of::Pull(418));
    let halves = |b: &Bench| b.shown().pieces.iter().filter(|p| p.half.is_some()).count();
    let mut seen = [0, 0];
    for split in [true, false] {
        if !split {
            b.key("d", false);
        }
        assert_eq!(halves(&b) > 0, split);
        b.panel.scroll_at(-1e6, 20.0);
        for _ in 0..40 {
            seen[usize::from(split)] += drawn_as_told(&b, if split { "split" } else { "unified" });
            b.panel.scroll_at(17.0, 20.0);
        }
    }
    assert!(seen.iter().all(|&n| n > 40), "{seen:?}");
}

/// The header, the threads and the buttons in the diff's box are part of it,
/// and nothing around it is.
#[test]
fn the_diff_ends_at_its_box() {
    let b = Bench::review("ends");
    let (l, shown) = (b.layout(), b.shown());
    let mut inside = 0;
    for (r, hit) in &l.hits {
        let at = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let on = b.window().is_on_diff(l.hit(at.0, at.1), at);
        assert_eq!(on, shown.area.contains(at.0, at.1), "{hit:?}");
        inside += usize::from(on && matches!(hit, Hit::GitAction(_)));
    }
    assert!(inside > 5, "{inside}");
    // What is no hit of the page is over it.
    let at = (shown.area.x + 5.0, shown.area.y + 5.0);
    for over in [Hit::None, Hit::GitPopover, Hit::GitSheet, Hit::GitScrim, Hit::GitDialog(crate::gitpanel::Control::Cancel), Hit::Finder] {
        assert!(!b.window().is_on_diff(over, at), "{over:?}");
    }
}

#[test]
fn a_page_with_something_over_it_has_no_diff_to_point_at() {
    let mut b = Bench::new("over");
    b.open("src/login.rs", 0);
    let before = b.shown();
    // The sheet of the shortcuts.
    b.key("?", true);
    assert!(b.window().shown().is_none());
    b.key("Esc", false);
    assert_eq!(b.shown().pieces, before.pieces);
    // A notice covers the lines under it, and no more.
    b.panel.notify("Copied.", "The link is on the clipboard.");
    let noticed = b.shown();
    assert!(noticed.rows.y > before.rows.y && noticed.area == before.area);
    assert!(!noticed.pieces.is_empty() && noticed.pieces.iter().all(|p| before.pieces.contains(p) && p.row.y >= noticed.rows.y - 0.5));
    let l = b.layout();
    let notice = l.hits.iter().find(|(_, h)| *h == Hit::GitPopover).unwrap().0;
    assert_eq!(notice.y + notice.h, noticed.rows.y);
    // Hidden, it shows nothing; shown again, the same.
    b.panel.notice = None;
    b.panel.toggle();
    assert!(b.window().shown().is_none());
    b.panel.toggle();
    assert_eq!(b.shown().pieces, before.pieces);
}

/// It is asked for many times a frame, and with each move of the pointer.
#[test]
fn it_is_worked_out_once_a_change() {
    let mut b = Bench::new("once");
    b.open("src/login.rs", 0);
    let (rev, shown) = (b.panel.rev(), b.shown());
    assert!(Rc::ptr_eq(&shown, &b.shown()));
    assert_eq!(b.panel.rev(), rev, "asking is no change");
    b.panel.scroll_at(40.0, 20.0);
    assert!(!Rc::ptr_eq(&shown, &b.shown()));
    let other = InWindow { scale: 1.0, size: (1440.0, 900.0), ..b.window() }.shown().unwrap();
    assert_eq!(other.pieces.len(), b.shown().pieces.len());
    assert!(other.area.w < b.shown().area.w);
}
