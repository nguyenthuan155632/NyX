//! Pilot over panes as the app has them, each with a program in a terminal
//! of its own: what a click picks, where it is outlined, and that neither
//! program is told anything of it. No window: the presses go through what
//! the handlers ask (`pilot::press`, `pilot::motion`, `Capture`).

use std::io::Read;

use super::pilot::click_lends;
use super::pilot::sources::{Surfaces, forget, look, over, pick};
use super::workspace_tests::pane_on;
use super::*;
use crate::pilot::{Lends, Look, Picked, Pilot, Place, Press, Slot, motion, press};

const PATIENCE: Duration = Duration::from_secs(20);
pub(super) const M: CellMetrics = CellMetrics { font_px: 14.0, cell_w: 10.0, cell_h: 20.0 };
const COLS: f32 = 80.0;

/// Two panes beside each other. Both programs asked for every report of the
/// mouse and of the focus, and write what they are told to a file.
pub(super) struct Two {
    dir: PathBuf,
    pub(super) panes: HashMap<u64, Pane>,
    ids: [u64; 2],
    rects: [(u64, Rect); 2],
    _events: mpsc::Receiver<UserEvent>,
}

impl Two {
    pub(super) fn new(name: &str, says: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("nyx-pilot-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, events) = mpsc::channel();
        let mut ids = PaneIds::new();
        let mut pane = |n: usize| {
            let told = dir.join(n.to_string());
            let script = format!("stty raw -echo; printf '{says}\\r\\n\\033[?1003h\\033[?1006h\\033[?1004hready'; exec cat > '{}'", told.display());
            let mut command = nyx_pty::Command::new("/bin/sh");
            command.args(["-c", &script]);
            let pty = Pty::spawn(&command, WindowSize::new(80, 24), Default::default()).unwrap();
            let mut pane = pane_on(ids.fresh(), pty, &tx);
            pane.rect = area(n);
            pane
        };
        let panes = [pane(0), pane(1)];
        let ids = [0, 1].map(|n: usize| panes[n].id);
        let rects = [0, 1].map(|n| (ids[n], area(n)));
        let two = Self { panes: panes.into_iter().map(|p| (p.id, p)).collect(), ids, rects, dir, _events: events };
        for pane in two.panes.values() {
            wait(|| text(pane).contains("ready"));
            assert!(pane.mode().contains(TermMode::MOUSE_MOTION | TermMode::FOCUS_IN_OUT));
        }
        two
    }

    pub(super) fn pane(&self, n: usize) -> &Pane {
        &self.panes[&self.ids[n]]
    }

    /// Pane `n` as something to point into, and both as the window has them.
    pub(super) fn place(&self, n: usize) -> Place {
        Place::Pane(self.ids[n])
    }

    pub(super) fn on(&self) -> Surfaces<'_> {
        Surfaces { panes: &self.panes, rects: &self.rects, metrics: M, git: None }
    }

    fn drag(&self, pilot: &mut Option<Pilot>, code: u8, from: (f32, f32), to: (f32, f32)) -> Option<Picked> {
        drag_in(self.on(), pilot, code, from, to)
    }

    /// Everything each program was told: a word is sent after it, which
    /// comes last.
    pub(super) fn told(&self) -> [String; 2] {
        [0, 1].map(|n| {
            self.pane(n).write(&b"<end>"[..]);
            let read = || {
                let mut told = String::new();
                std::fs::File::open(self.dir.join(n.to_string())).and_then(|mut f| f.read_to_string(&mut told)).map(|_| told).unwrap_or_default()
            };
            wait(|| read().ends_with("<end>"));
            read()
        })
    }
}

impl Drop for Two {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The pointer does what `App::mouse_input` and `App::cursor_moved` do with it
/// over the panes `on` has: pressed at `from`, moved to `to`, let go.
pub(super) fn drag_in(on: Surfaces, pilot: &mut Option<Pilot>, code: u8, from: (f32, f32), to: (f32, f32)) -> Option<Picked> {
    let (mut captured, mut picked) = (Capture::default(), None);
    // As `Win::pane_at` finds it.
    let id = |(x, y)| on.panes.values().find(|p| p.rect.contains(x, y)).map(|p| p.id);
    let report = |id: u64, button: u8, pressed: bool, pos: (f32, f32)| {
        let pane = &on.panes[&id];
        let (col, row, _) = pane.mouse_cell(M, pos.0, pos.1);
        pane.report(button, pressed, (col, row), pos, ModifiersState::empty());
    };
    match press(pilot.is_some(), Hit::None, id(from), code, &mut captured) {
        Press::Nowhere => {}
        Press::Pick(id) => picked = Some(pick(pilot.as_mut().unwrap(), on, Place::Pane(id), from)),
        Press::Pane(id) => report(id, code, true, from),
    }
    if let Some(id) = motion(pilot.is_some(), Hit::None, id(to), captured.pane) {
        report(id, code + 32, true, to);
    }
    if let Some(id) = captured.release(code) {
        report(id, code, false, to);
    }
    picked
}

pub(super) fn area(n: usize) -> Rect {
    Rect::new(n as f32 * (COLS * M.cell_w + 20.0), 50.0, COLS * M.cell_w, 24.0 * M.cell_h)
}

/// The middle of a cell of pane `n`.
pub(super) fn cell(n: usize, col: usize, row: usize) -> (f32, f32) {
    let r = area(n);
    (r.x + (col as f32 + 0.5) * M.cell_w, r.y + (row as f32 + 0.5) * M.cell_h)
}

#[track_caller]
pub(super) fn wait(mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < PATIENCE, "it took too long");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn text(pane: &Pane) -> String {
    let guard = pane.term.lock();
    let row = |n: usize| guard.term.row(n as i32).unwrap().cells().iter().map(|c| c.ch).collect::<String>();
    (0..guard.term.lines()).map(row).collect::<Vec<_>>().join("\n")
}

#[test]
fn pilot_picking_sends_zero_bytes_to_either_pty() {
    let two = Two::new("zero", "test_login failed");
    let mut pilot = Some(Pilot::new());
    // In both panes, one of which has not the focus, and let go in the other
    // one than it was pressed in.
    assert_eq!(two.drag(&mut pilot, 0, cell(0, 2, 0), cell(1, 9, 5)), Some(Picked::At(Slot::A)));
    assert_eq!(two.drag(&mut pilot, 0, cell(1, 2, 0), cell(1, 2, 0)), Some(Picked::At(Slot::B)));
    // The third one, on the line under it, asks; and a click on nothing.
    assert_eq!(two.drag(&mut pilot, 0, cell(1, 2, 1), cell(0, 40, 9)), Some(Picked::Asks(None)));
    assert_eq!(two.drag(&mut pilot, 0, cell(0, 2, 9), cell(0, 3, 9)), Some(Picked::Nothing));
    // Nor do the other buttons reach a program.
    for code in [1, 2] {
        assert_eq!(two.drag(&mut pilot, code, cell(0, 2, 0), cell(1, 2, 0)), None);
    }
    let open = pilot.as_ref().unwrap();
    let places: Vec<Place> = open.targets().map(|(_, t)| t.place()).collect();
    assert_eq!(places, [two.place(0), two.place(1)]);
    // Hovering, looking and letting go say nothing either.
    over(open, two.on(), two.place(0), cell(0, 2, 1));
    for target in pilot.unwrap().into_targets() {
        assert_ne!(look(two.on(), &target, Instant::now()), Look::Gone);
        forget(two.on(), &target);
        assert_eq!(look(two.on(), &target, Instant::now()), Look::Gone);
    }
    assert_eq!(two.told(), ["<end>", "<end>"]);
}

/// The same presses without Pilot: they are told, so the test above would
/// see it.
#[test]
fn pilot_closed_leaves_the_mouse_to_the_programs() {
    let two = Two::new("closed", "test_login failed");
    assert_eq!(two.drag(&mut None, 0, cell(0, 2, 0), cell(0, 9, 5)), None);
    assert_eq!(two.told(), ["\x1b[<0;3;1M\x1b[<32;10;6M\x1b[<0;10;6m<end>", "<end>"]);
}

#[test]
fn pilot_outlines_what_a_click_picks_and_then_what_is_pinned() {
    let two = Two::new("outline", "  test_login failed");
    let (on, pane) = (two.on(), two.place(0));
    let mut pilot = Pilot::new();
    let line = Rect::new(20.0, 50.0, 170.0, 20.0);
    let outline = over(&pilot, on, pane, cell(0, 40, 0)).unwrap();
    assert_eq!((outline.slot, outline.rows.as_slice(), outline.pane), (None, &[line][..], area(0)));
    assert_eq!(over(&pilot, on, pane, cell(0, 0, 9)), None);
    pick(&mut pilot, on, pane, cell(0, 40, 0));
    // What is pinned is no candidate.
    assert_eq!(over(&pilot, on, pane, cell(0, 40, 0)), None);
    // The same text in the other pane is.
    assert!(over(&pilot, on, two.place(1), cell(1, 4, 0)).is_some());
    let (target, now) = (pilot.target(Slot::A).unwrap(), Instant::now());
    let Look::Shown(outline) = look(on, target, now) else { panic!("it is in view") };
    assert_eq!(outline.rows, [line]);
    // In another tab, or scrolled away, it has no outline and is not gone.
    assert_eq!(look(Surfaces { rects: &[], ..on }, target, now), Look::Away);
    two.pane(0).term.lock().term.advance("\r\n".repeat(40).as_bytes());
    assert_eq!(look(on, target, now), Look::Away);
    // Its pane closed.
    assert_eq!(look(Surfaces { panes: &HashMap::new(), ..on }, target, now), Look::Gone);
}

#[test]
fn pilot_picks_nothing_of_a_terminal_that_is_not_shown() {
    let mut two = Two::new("hidden", "test_login failed");
    let web = Web::new((browsing::Profile::Person, browsing::Engine::WebKit), None, &Default::default());
    two.panes.get_mut(&two.ids[0]).unwrap().web = Some(web);
    let mut pilot = Pilot::new();
    assert_eq!(over(&pilot, two.on(), two.place(0), cell(0, 2, 0)), None);
    assert_eq!(pick(&mut pilot, two.on(), two.place(0), cell(0, 2, 0)), Picked::Nothing);
}

/// ⇧⌘P is Pilot's in a terminal, in every field, and on a page: a page that
/// has the keys gives up what NyX does there.
#[test]
fn pilot_has_a_key_of_its_own_everywhere() {
    let cmd = ModifiersState::SUPER;
    for (mods, action) in [
        (cmd, Action::ToggleFinder),
        (cmd | ModifiersState::SHIFT, Action::TogglePilot),
        (cmd | ModifiersState::ALT, Action::Print),
    ] {
        assert_eq!(char_action("p", mods), Some(action), "{mods:?}");
    }
    assert!(webpanes::acts_on_page(Action::TogglePilot));
    assert!(!Action::TogglePilot.repeats());
    assert_eq!(actions::in_search(Action::TogglePilot), Action::TogglePilot);
    assert!(!sidebar_ignores(Action::TogglePilot));
}

/// A press on its button in the title bar only closes it, whatever is under
/// the pointer.
#[test]
fn a_click_on_the_button_of_pilot_is_no_pick() {
    let mut captured = Capture::default();
    for open in [true, false] {
        assert_eq!(press(open, Hit::PilotToggle, Some(1), 0, &mut captured), Press::Nowhere);
        assert_eq!(captured.pane, None);
    }
}

#[test]
fn pilot_lends_the_keys_to_what_is_clicked_for_them() {
    for (hit, to) in [
        (Hit::GitButton, Lends::Beside),
        (Hit::ReviewButton, Lends::Beside),
        (Hit::Git, Lends::Beside),
        (Hit::SidebarRow(2), Lends::Beside),
        (Hit::Find, Lends::Beside),
        (Hit::WebAddress(4), Lends::Pane),
        (Hit::Tab(1), Lends::Nothing),
        (Hit::MenuButton, Lends::Nothing),
        (Hit::TitleBar, Lends::Nothing),
        (Hit::PilotToggle, Lends::Nothing),
    ] {
        assert_eq!(click_lends(hit), to, "{hit:?}");
    }
}
