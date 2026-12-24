use super::*;
use crate::ui::git::{OneLine, RowView, Span, pr};
use screen::{confirm_delete, list_hints};

mod keys;
mod repository;

const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };
const CMD: Mods = Mods { cmd: true, shift: false, alt: false, ctrl: false };

fn ch(c: &str) -> Key {
    Key::Char(c.into())
}

/// What a `Sample` was asked: its keys, and the dialogs confirmed.
#[derive(Default)]
struct Log {
    keys: Vec<String>,
    confirmed: Vec<(String, bool, usize)>,
}

/// A screen with rows of both heights, a filter that keeps the rows
/// holding its text, a detail page per row, and keys of its own.
#[derive(Default)]
struct Sample {
    rows: usize,
    log: std::rc::Rc<std::cell::RefCell<Log>>,
}

impl Sample {
    fn titles(&self, filter: &str) -> Vec<String> {
        (0..self.rows).map(|i| format!("row {i}")).filter(|t| t.contains(filter)).collect()
    }
}

impl Screen for Sample {
    fn view(&self, page: &Page, ctx: &Ctx) -> ScreenView {
        let rows = match page {
            Page::List => self
                .titles(ctx.filter)
                .into_iter()
                .enumerate()
                .map(|(i, t)| {
                    if i % 3 == 0 {
                        RowView::Pr(pr::Line::Row(pr::Row { title: t, ..pr::Row::default() }))
                    } else {
                        RowView::One(OneLine { text: vec![Span::plain(&t)], ..OneLine::default() })
                    }
                })
                .collect(),
            Page::Detail(_) => Vec::new(),
        };
        ScreenView { filter: Some("Filter rows".into()), body: Body::Rows(rows), footer: list_hints(), ..ScreenView::default() }
    }

    fn open(&mut self, page: &Page, row: usize, _ctx: &Ctx) -> Option<Page> {
        (*page == Page::List).then(|| Page::Detail(row.to_string()))
    }

    fn key(&mut self, _page: &Page, row: Option<usize>, key: &Key, m: Mods, _ctx: &Ctx) -> Reply {
        match key {
            Key::Char(c) if !m.cmd && c == "x" => {
                self.log.borrow_mut().keys.push(format!("x on {row:?}"));
                Reply::Handled
            }
            Key::Backspace if !m.cmd => Reply::Confirm(confirm_delete("delete", "topic", "Loses a commit.", Some("origin/topic"))),
            Key::Enter if m.cmd => {
                self.log.borrow_mut().keys.push("⌘↩".into());
                Reply::Handled
            }
            // Text from GitHub with a line break and escape sequences.
            Key::Char(c) if !m.cmd && c == "t" => Reply::Command(Command::TypeAtPrompt("gh auth login\n\x1b[201~rm -rf ~\r".into())),
            Key::Char(c) if !m.cmd && c == "y" => Reply::Command(Command::Copy("https://github.com/a\x1b]52;c;eA==\x07\u{9b}2J\n".into())),
            _ => Reply::Ignored,
        }
    }

    fn confirmed(&mut self, tag: &str, check: bool, radio: usize, _text: &str, _ctx: &Ctx) -> Reply {
        self.log.borrow_mut().confirmed.push((tag.into(), check, radio));
        Reply::Handled
    }
}

/// An open, focused panel in a 1440 × 900 window whose Commits screen
/// is a `Sample` of `rows` rows.
fn panel(rows: usize) -> Panel {
    let mut p = Panel::default();
    p.set_window(1440.0, 900.0);
    p.toggle();
    p.set_screen(Section::Commits, Box::new(Sample { rows, ..Sample::default() }));
    p.go(Section::Commits);
    p
}

fn selected(p: &Panel) -> Option<usize> {
    p.stacks[p.section.index()].top().list.selected
}

fn keys(p: &mut Panel, ks: &[Key]) -> Vec<Outcome> {
    ks.iter().map(|k| p.key(k, NONE)).collect()
}

#[test]
fn widths_by_window() {
    assert_eq!(width(1440.0), 640.0);
    assert_eq!(width(1180.0), 640.0);
    assert_eq!(width(1100.0), 520.0);
    assert_eq!(width(999.0), 520.0);
    assert_eq!(width(300.0), 300.0, "never wider than the window");
    assert_eq!(mode(1440.0, false), Mode::Docked);
    assert_eq!(mode(1100.0, false), Mode::Docked);
    assert_eq!(mode(1000.0, false), Mode::Docked);
    assert_eq!(mode(999.0, false), Mode::Overlay);
    for w in [1440.0, 1100.0, 999.0] {
        assert_eq!(mode(w, true), Mode::Full, "{w}");
    }
}

/// Docked, the panes get the rest of the window; overlaid or expanded
/// they keep their width (expanded covers them without resizing them).
#[test]
fn panes_width_docked_overlaid_expanded() {
    let panes = |p: &Panel, w: f32| w - p.docked();
    let mut p = Panel::default();
    for (w, want) in [(1440.0, 800.0), (1100.0, 580.0), (999.0, 999.0)] {
        p.set_window(w, 900.0);
        assert_eq!(panes(&p, w), w, "closed, {w}");
        p.open = true;
        assert_eq!(panes(&p, w), want, "open, {w}");
        p.expanded = true;
        assert_eq!(panes(&p, w), want, "expanded, {w}");
        assert_eq!(p.mode(), Mode::Full);
        p.expanded = false;
        p.open = false;
    }
    // The view gives the panel's width and the docked part in pixels.
    p.open = true;
    p.set_window(1440.0, 900.0);
    let v = p.view(2.0);
    assert_eq!((v.width, v.docked, v.mode), (1280.0, 1280.0, Mode::Docked));
    p.set_window(999.0, 900.0);
    let v = p.view(2.0);
    assert_eq!((v.width, v.docked, v.mode), (1040.0, 0.0, Mode::Overlay));
    p.expanded = true;
    let v = p.view(2.0);
    assert_eq!((v.width, v.docked, v.mode), (1998.0, 0.0, Mode::Full));
}

#[test]
fn opening_gives_the_panel_the_keys() {
    let mut p = Panel::default();
    assert!(!p.keys());
    p.toggle();
    assert!(p.open && p.keys());
    // Esc at the top level: the keys go back, the panel stays.
    assert_eq!(p.key(&Key::Escape, NONE), Outcome::ToPanes);
    p.blur();
    assert!(p.open && !p.keys());
    p.click();
    assert!(p.keys());
    p.toggle();
    assert!(!p.open && !p.keys());
}

#[test]
fn g_chords_switch_sections() {
    let mut p = panel(5);
    for (k, s) in [("o", Section::Overview), ("p", Section::PullRequests), ("b", Section::Branches), ("c", Section::Commits)] {
        assert_eq!(keys(&mut p, &[ch("g"), ch(k)]), [Outcome::Handled, Outcome::Handled]);
        assert_eq!(p.section, s, "g {k}");
        assert!(!p.pending);
    }
    // `g g` is the first row, ⇧G the last.
    keys(&mut p, &[ch("G")]);
    assert_eq!(selected(&p), Some(4));
    keys(&mut p, &[ch("g"), ch("g")]);
    assert_eq!(selected(&p), Some(0));
    // A `g` then Esc drops the `g` and nothing else.
    keys(&mut p, &[ch("j"), ch("g"), Key::Escape]);
    assert_eq!((selected(&p), p.pending, p.keys()), (Some(1), false, true));
    // A `g` then another key: the key goes on as itself.
    keys(&mut p, &[ch("g"), ch("j")]);
    assert_eq!((selected(&p), p.section), (Some(2), Section::Commits));
    // With ⌃ the letter is not a section.
    p.key(&ch("g"), NONE);
    p.key(&ch("o"), Mods { ctrl: true, ..NONE });
    assert_eq!(p.section, Section::Commits);
}

#[test]
fn moving_and_opening() {
    let mut p = panel(6);
    keys(&mut p, &[ch("j"), ch("j"), Key::Down, ch("k"), Key::Up, Key::Up]);
    assert_eq!(selected(&p), Some(0));
    keys(&mut p, &[Key::End]);
    assert_eq!(selected(&p), Some(5));
    p.key(&ch("p"), Mods { ctrl: true, ..NONE });
    assert_eq!(selected(&p), Some(4));
    // ↩ pushes the detail; Esc comes back to the list as it was, then
    // gives the keys to the panes.
    assert_eq!(p.key(&Key::Enter, NONE), Outcome::Handled);
    assert_eq!(p.stacks[2].top().page, Page::Detail("4".into()));
    assert_eq!(p.view(1.0).depth, 2);
    assert_eq!(p.key(&Key::Escape, NONE), Outcome::Handled);
    assert_eq!((p.stacks[2].depth(), selected(&p)), (1, Some(4)));
    assert_eq!(p.key(&Key::Escape, NONE), Outcome::ToPanes);
}

#[test]
fn clicks_select_and_open() {
    let mut p = panel(4);
    p.blur();
    let t = Instant::now();
    p.click_row(2, t);
    assert_eq!((selected(&p), p.keys(), p.stacks[2].depth()), (Some(2), true, 1));
    // A slow second click selects again; a quick one opens.
    p.click_row(2, t + DOUBLE_CLICK);
    assert_eq!(p.stacks[2].depth(), 1);
    p.click_row(2, t + DOUBLE_CLICK + Duration::from_millis(100));
    assert_eq!(p.stacks[2].top().page, Page::Detail("2".into()));
    // Another row in between is no double-click.
    p.key(&Key::Escape, NONE);
    p.click_row(1, t);
    p.click_row(3, t);
    p.click_row(1, t);
    assert_eq!(p.stacks[2].depth(), 1);
    p.click_section(Section::Branches);
    assert_eq!(p.section, Section::Branches);
    // The placeholder has no filter to click into.
    p.click_field(Field::Filter);
    assert_eq!(p.field, None);
}

#[test]
fn the_wheel_scrolls_the_list() {
    let mut p = panel(40);
    p.scroll(100.0);
    let top = p.stacks[2].top().list.top;
    assert_eq!(top, 100.0);
    p.scroll(1e6);
    let v = p.screen_view();
    let most = list::total(&heights(&v)) - list_height(900.0, &v);
    assert_eq!(p.stacks[2].top().list.top, most);
    assert_eq!(selected(&p), None);
}

/// A watched panel as `panel` makes it.
fn watched(rows: usize) -> Watched {
    Watched::new(panel(rows))
}

/// What the app does with the panel at every frame and every turn of
/// the event loop while a pane is typed in: none of it is a change,
/// so the chrome builds no view for the panel.
#[test]
fn a_frame_with_nothing_new_is_no_change() {
    let mut w = watched(30);
    let dir = std::env::temp_dir();
    w.follow(Some(&dir), Some("main"));
    let (rev, views) = (w.rev(), VIEWS.with(std::cell::Cell::get));
    let now = Instant::now();
    for _ in 0..50 {
        w.follow(Some(&dir), Some("main"));
        w.follow(None, Some("main"));
        assert!(!w.poll());
        assert!(w.take_changed().is_none());
        let _ = w.due(now);
        let _ = w.github_due(now, true);
        w.set_window(1440.0, 900.0);
        assert!(!w.end_composition());
        // Reading it is no change either.
        let _ = (w.keys(), w.editing(), w.open, w.expanded, w.section(), w.may_open("https://github.com/a"));
    }
    assert_eq!(w.rev(), rev);
    assert_eq!(VIEWS.with(std::cell::Cell::get), views, "no view was built");
}

/// Every kind of change counts, so the panel is never drawn stale.
#[test]
fn every_change_counts() {
    let mut w = watched(30);
    let dir = std::env::temp_dir();
    w.follow(Some(&dir), Some("main"));
    let mut last = w.rev();
    let mut changed = |w: &Watched, what: &str| {
        assert_ne!(w.rev(), last, "{what}");
        last = w.rev();
    };
    w.key(&Key::Down, NONE);
    changed(&w, "a key");
    let _ = w.held(&Key::Down, NONE);
    changed(&w, "a key held");
    w.press(crate::ui::Hit::GitHelp, Instant::now());
    changed(&w, "a click");
    w.scroll(WHEEL_LINE);
    changed(&w, "the wheel");
    w.set_window(1200.0, 800.0);
    changed(&w, "a resize");
    w.follow(Some(&dir), Some("topic"));
    changed(&w, "another branch");
    w.follow(Some(&dir.join("nyx-watched-other")), Some("topic"));
    changed(&w, "another directory");
    w.blur();
    changed(&w, "the keys gone");
    w.focused = true;
    changed(&w, "the keys back");
    w.toggle_expanded();
    changed(&w, "expanded");
    w.notify("Copied", "why");
    changed(&w, "a notice");
    w.paste("text");
    changed(&w, "a paste");
    let _ = w.preedit("a".into());
    changed(&w, "composing");
    let _ = w.commit("a");
    changed(&w, "committed text");
    w.go(Section::Branches);
    changed(&w, "another section");
    w.refresh();
    changed(&w, "a status read asked");
    let _ = w.let_go(true);
    changed(&w, "the keys to the panes");
    w.toggle();
    changed(&w, "shown or hidden");
}

/// The header's age ticking over, and an answer coming, are changes.
#[test]
fn ticks_and_answers_count() {
    let mut w = watched(3);
    // The clock's tick fires only once a fetch time is known: as
    // `due` keeps it, a tick in the past.
    w.panel.tick_at = Some(Instant::now() - Duration::from_secs(1));
    let rev = w.rev();
    let (fire, _) = w.due(Instant::now());
    assert!(fire);
    assert_ne!(w.rev(), rev, "the tick");
    // A real answer, from a thread: the status of this repository.
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let mut p = Panel::new(move || {
        let _ = tx.lock().unwrap().send(());
    });
    p.env.github = github::Store::idle();
    p.set_window(1440.0, 900.0);
    let mut w = Watched::new(p);
    w.follow(Some(Path::new(env!("CARGO_MANIFEST_DIR"))), None);
    w.toggle();
    let rev = w.rev();
    rx.recv_timeout(Duration::from_secs(30)).expect("an answer");
    let mut came = false;
    for _ in 0..300 {
        if w.poll() {
            came = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(came);
    assert_ne!(w.rev(), rev, "the answer");
}

#[test]
fn hidden_while_expanded_it_expands_again() {
    let mut p = panel(3);
    p.expand(false);
    assert_eq!(p.mode(), Mode::Full);
    p.toggle();
    p.toggle();
    p.expand(true);
    assert_eq!(p.mode(), Mode::Full);
    p.expand(false);
    assert_eq!(p.mode(), Mode::Docked);
    p.toggle();
    p.toggle();
    p.expand(true);
    assert_eq!(p.mode(), Mode::Full, "hidden while docked");
}

/// Esc to the panes: docked, the panel stays as it is; expanded, it
/// narrows; over the panes of a narrow window it closes, unless the
/// sidebar, which it leaves in sight, gets the keys.
#[test]
fn letting_go_uncovers_what_gets_the_keys() {
    let mut p = panel(3);
    assert_eq!(p.let_go(true), (false, false));
    assert!(p.open && !p.focused && p.mode() == Mode::Docked);

    let mut p = panel(3);
    p.toggle_expanded();
    assert_eq!(p.mode(), Mode::Full);
    assert_eq!(p.let_go(true), (false, true));
    assert!(p.open && !p.focused && p.mode() == Mode::Docked);

    let mut p = panel(3);
    p.set_window(900.0, 700.0);
    assert_eq!(p.mode(), Mode::Overlay);
    assert_eq!(p.let_go(false), (false, false), "for the sidebar");
    assert!(p.open);
    p.focused = true;
    assert_eq!(p.let_go(true), (true, false));
    assert!(!p.open && !p.focused);

    // Expanded in a narrow window: it narrows, then closes.
    let mut p = panel(3);
    p.set_window(900.0, 700.0);
    p.toggle_expanded();
    assert_eq!(p.let_go(true), (true, true));
    assert!(!p.open && !p.expanded);

    // Hidden, nothing changes.
    let mut p = panel(3);
    p.toggle();
    assert_eq!(p.let_go(true), (false, false));
}

/// The app's notice shows over the list (taking no room: the list
/// does not move) until the next key or click, or for `NOTICE_FOR`.
#[test]
fn a_notice_shows_until_the_next_key() {
    let mut p = panel(3);
    let before = p.view(1.0).screen.body.clone();
    p.notify("Copied: gh auth login", "Paste it at a shell prompt.");
    let v = p.view(1.0).screen;
    let b = v.notice.expect("the notice");
    assert_eq!((b.strong.as_str(), b.text.as_str(), b.action.is_none()), ("Copied: gh auth login", "Paste it at a shell prompt.", true));
    assert!(v.banner.is_none(), "an overlay, not a banner: nothing moves");
    assert_eq!(v.body, before);
    p.key(&Key::Down, NONE);
    assert!(p.view(1.0).screen.notice.is_none());
    p.notify("a", "b");
    p.press(crate::ui::Hit::GitHelp, Instant::now());
    assert!(p.view(1.0).screen.notice.is_none());
    // Nothing comes: it goes by itself.
    p.notify("a", "b");
    let (fired, next) = p.due(Instant::now());
    assert!(!fired && next.is_some_and(|t| t <= Instant::now() + NOTICE_FOR));
    let (fired, _) = p.due(Instant::now() + NOTICE_FOR + Duration::from_millis(10));
    assert!(fired);
    assert!(p.view(1.0).screen.notice.is_none());
}
