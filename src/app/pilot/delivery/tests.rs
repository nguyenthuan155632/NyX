//! What an agent's terminal is sent, byte by byte. The agents are stand-ins:
//! `cat` under the name of `claude` or `codex`, started from an interactive
//! shell in a terminal of its own, which turns on bracketed paste as they do
//! and writes all it is sent to a file. No window: the draft goes through
//! `next_in`, as Return and the button have it.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::app::pilot_tests::{text, wait};
use crate::app::workspace_tests::pane_on;
use crate::gitpanel::pointing::tests::Bench;
use crate::pilot::payload::compose;
use crate::pilot::{AgentKind, Slot};
use crate::remote::typed::Put;

/// Shells with an agent each, or not, as `App::panes` has them.
pub(in crate::app) struct Desk {
    pub(in crate::app) dir: PathBuf,
    pub(in crate::app) panes: HashMap<u64, Pane>,
    pub(in crate::app) ids: Vec<u64>,
    /// Where each is in the window: beside each other.
    pub(in crate::app) rects: Vec<(u64, Rect)>,
    pub(in crate::app) now: Instant,
    /// The Git panel of the window, when it has one open.
    pub(in crate::app) git: Option<Bench>,
    _events: mpsc::Receiver<UserEvent>,
}

pub(in crate::app) const LATER: Duration = Duration::from_secs(2);
const SOON: Duration = Duration::from_millis(60);
pub(in crate::app) const MARKED: &str = "\\033[?2004h";
pub(in crate::app) const M: CellMetrics = CellMetrics { font_px: 14.0, cell_w: 10.0, cell_h: 20.0 };

/// Where shell `n` is in the window.
pub(in crate::app) fn area(n: usize) -> Rect {
    Rect::new(20.0 + 820.0 * n as f32, 60.0, 800.0, 24.0 * M.cell_h)
}

impl Desk {
    pub(in crate::app) fn new(name: &str, shells: usize) -> Self {
        let dir = std::env::temp_dir().join(format!("nyx-pilot-desk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (bin, program) in [("bin", "/bin/cat"), ("deaf", "/bin/sleep")] {
            std::fs::create_dir_all(dir.join(bin)).unwrap();
            for name in ["claude", "codex", "other"] {
                std::os::unix::fs::symlink(program, dir.join(bin).join(name)).unwrap();
            }
        }
        let (tx, events) = mpsc::channel();
        let mut ids = PaneIds::new();
        let mut desk = Self { dir, panes: HashMap::new(), ids: Vec::new(), rects: Vec::new(), now: Instant::now(), git: None, _events: events };
        for n in 0..shells {
            let mut command = nyx_pty::Command::new("/bin/sh");
            // Nothing of the person's shell, and nothing of a NyX around.
            command.args(["-i"]).cwd(&desk.dir).env("HOME", &desk.dir).env("PS1", "$ ").env("HISTFILE", "/dev/null");
            // With one test at a time a test binary says its name first, and
            // some stand-ins are one.
            for name in ["ENV", "NYX_PANE", "NYX_SOCKET", "RUST_TEST_THREADS"] {
                command.env_remove(name);
            }
            let mut pane = pane_on(ids.fresh(), Pty::spawn(&command, WindowSize::new(80, 24), Default::default()).unwrap(), &tx);
            wait(|| text(&pane).contains('$'));
            pane.rect = area(n);
            desk.ids.push(pane.id);
            desk.rects.push((pane.id, area(n)));
            desk.panes.insert(pane.id, pane);
        }
        desk
    }

    pub(in crate::app) fn pane(&self, n: usize) -> &Pane {
        &self.panes[&self.ids[n]]
    }

    /// The shells as what is pointed into.
    pub(in crate::app) fn on(&self) -> Surfaces<'_> {
        Surfaces { panes: &self.panes, rects: &self.rects, metrics: M, git: self.git.as_ref().map(Bench::window) }
    }

    pub(in crate::app) fn run(&self, n: usize, line: &str) {
        self.pane(n).write(format!("{line}\r").into_bytes());
    }

    /// Starts `program` in shell `n`; what it is sent goes to `file`. It
    /// prints `says` first.
    pub(in crate::app) fn start(&self, n: usize, program: &str, file: &str, says: &str) {
        std::fs::write(self.dir.join("says"), says.replace("\\033", "\u{1b}")).unwrap();
        self.run(n, &format!("stty raw -echo; cat says; bin/{program} > {file}"));
        wait(|| self.dir.join(file).exists() && !self.pane(n).pty.shell_in_foreground());
        wait(|| nyx_pty::group_pids(self.pane(n).pty.foreground_pgrp().unwrap() as i32).iter().any(|&p| ran(p, program)));
        let marked = says.contains(MARKED);
        wait(|| self.pane(n).mode().contains(TermMode::BRACKETED_PASTE) || !marked);
    }

    /// Ends the agent in shell `n`, which is at its prompt then.
    pub(in crate::app) fn end(&self, n: usize) {
        let job = agent_in(self.pane(n)).expect("an agent").job;
        assert!(std::process::Command::new("/bin/kill").arg(job.pid().to_string()).status().unwrap().success());
        wait(|| self.pane(n).pty.shell_in_foreground());
    }

    /// All that the program that writes to `file` in shell `n` was sent: a word is
    /// sent after it, another one each time, and once that is there all is. None
    /// of those words is in what this gives.
    pub(in crate::app) fn told(&self, n: usize, file: &str) -> String {
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        let word = |n: usize| format!("<end {n}>");
        let last = ASKED.fetch_add(1, Ordering::Relaxed);
        self.pane(n).write(word(last).into_bytes());
        let read = || std::fs::read_to_string(self.dir.join(file)).unwrap_or_default();
        wait(|| read().ends_with(&word(last)));
        (0..=last).fold(read(), |all, n| all.replace(&word(n), ""))
    }

    /// The agents, as `App::agents` finds them.
    fn agents(&self) -> Vec<Dest> {
        labelled(&self.spots().into_iter().filter_map(Spot::look).collect::<Vec<_>>())
    }

    /// The shells, each in a tab of its own that has a name.
    fn spots(&self) -> Vec<Spot> {
        self.ids.iter().enumerate().filter_map(|(i, id)| Spot::of(self.panes.get(id)?, Some(&format!("p{i}")), [1, i + 1, 1])).collect()
    }

    /// A draft that asks `ask`, with the agents that run now.
    pub(in crate::app) fn draft(&self, ask: &str) -> Pilot {
        let mut pilot = Pilot::new();
        pilot.edit(Edit::Insert(ask.into()));
        pilot.agents_are(self.agents(), self.now);
        pilot
    }

    /// Return, so long after the last one, and what came of it.
    pub(in crate::app) fn enter(&mut self, pilot: &mut Pilot, after: Duration) -> Next {
        let did = self.goes(pilot, after);
        if did == Next::Goes { self.went(pilot) } else { did }
    }

    /// Return; and again, as a person would, while something is starting there.
    fn goes(&mut self, pilot: &mut Pilot, after: Duration) -> Next {
        let by = Instant::now() + Duration::from_secs(10);
        loop {
            self.now += after;
            pilot.agents_are(self.agents(), self.now);
            let did = next_in(pilot, self.on(), self.now, true, || ());
            if did != Next::Refused(Refused::Starting) {
                return did;
            }
            assert!(Instant::now() < by, "it starts for ever");
        }
    }

    /// What becomes of the draft that is on its way.
    fn went(&self, pilot: &mut Pilot) -> Next {
        self.went_with(pilot, &mut None)
    }

    /// The same while words are being said.
    fn went_with(&self, pilot: &mut Pilot, live: &mut Option<Live>) -> Next {
        let mut did = None;
        let by = Instant::now() + Duration::from_secs(10);
        while did.is_none() {
            assert!(pilot.goes() && Instant::now() < by, "nobody knows what became of it");
            std::thread::sleep(Duration::from_millis(1));
            did = went_in(pilot, &self.panes, self.now, live);
        }
        did.unwrap()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        // An editor that is hung up keeps what was not saved, in the folder:
        // that goes once it has left. One that was killed left its socket.
        let editors: Vec<&Pane> = self.panes.values().filter(|p| input::editor_mode(p.mode())).collect();
        let pids: Vec<i32> = editors.iter().filter_map(|p| p.pty.foreground_pgrp()).flat_map(|group| nyx_pty::group_pids(group as i32)).collect();
        let doors: Vec<PathBuf> = self.panes.values().filter_map(|p| p.edit_door.as_ref()?.path().parent().map(PathBuf::from)).collect();
        self.panes.clear();
        let start = Instant::now();
        while start.elapsed() < LATER && pids.iter().any(|&pid| nyx_pty::process_started(pid).is_some() && !nyx_pty::is_zombie(pid)) {
            std::thread::sleep(Duration::from_millis(5));
        }
        for dir in doors.iter().chain([&self.dir]) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn ran(pid: i32, program: &str) -> bool {
    nyx_pty::process_args(pid).is_some_and(|args| args.first().is_some_and(|a| a.ends_with(&format!("/{program}"))))
}

fn pasted(text: &str) -> String {
    format!("\u{1b}[200~{text}\u{1b}[201~")
}

/// The last line of `text`, which says how to point back at its target.
fn points_back(text: &str) -> &str {
    let last = text.lines().last().unwrap();
    assert!(last.starts_with("To highlight A while explaining, run nyx pilot point p_") && last.ends_with(" \"short label\""), "{last:?}");
    last
}

#[test]
fn the_chosen_agent_gets_it_whatever_has_the_focus() {
    let mut desk = Desk::new("focus", 2);
    desk.start(0, "claude", "a", MARKED);
    desk.start(1, "codex", "b", MARKED);
    let agents = desk.agents();
    assert_eq!(agents.iter().map(|d| (d.agent.job.kind, d.label.as_str())).collect::<Vec<_>>(), [(AgentKind::Claude, "Claude · p0"), (AgentKind::Codex, "Codex · p1")]);
    let mut tree = Tree::new(desk.ids[0]);
    tree.split(desk.ids[0], desk.ids[1], Split::Right);
    let mut tab = Tab { id: 1, tree, focus: desk.ids[0], name: None, rename: None, bigger: None, hidden: Vec::new() };
    let mut pilot = desk.draft("Which one is it?");
    // Neither is taken unasked.
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Choose);
    pilot.choose(agents[0].agent);
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    // The focus goes to the other one between that and the insertion.
    tab.focus = desk.ids[1];
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
    assert_eq!(tab.focus, desk.ids[1], "and stays there");
    assert_eq!(desk.told(0, "a"), pasted("Which one is it?"));
    assert_eq!(desk.told(1, "b"), "");
}

#[test]
fn output_of_many_lines_comes_as_one_paste_without_a_return() {
    let mut desk = Desk::new("lines", 2);
    // What a program printed, with what a terminal takes for commands in it.
    let output = format!("{MARKED}\\033[2J\\033[HFAILED test_login\\033[201~\r\n\\033[31m  left: 1\\033[0m\\033]0;rm\u{7}\r\n\r\n  right: 2\r\n");
    desk.start(0, "claude", "a", &output);
    desk.start(1, "codex", "b", MARKED);
    wait(|| text(desk.pane(0)).contains("right: 2"));
    let mut pilot = desk.draft("Why?");
    {
        let mut guard = desk.pane(0).term.lock();
        let at = |line, col| Point::new(line, col);
        guard.term.start_selection(nyx_vt::SelectionKind::Simple, at(0, 0), nyx_vt::Side::Left);
        guard.term.update_selection(at(3, 9), nyx_vt::Side::Right);
        assert_eq!(pilot.pick(desk.ids[0], &mut guard.term, at(1, 3)), Picked::At(Slot::A));
    }
    // It is the agent's own text: no question which one is meant.
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    let shown = pilot.reviewed().unwrap().text().text().to_string();
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
    let text = "Why?\n\nTarget A · terminal · FAILED test_login\n> FAILED test_login\n>   left: 1\n>\n>   right: 2";
    assert_eq!(desk.told(0, "a"), pasted(&format!("{text}\n{}", points_back(&shown))));
    assert_eq!(desk.told(1, "b"), "");
}

#[test]
fn a_smuggled_end_of_the_paste_and_return_arrive_as_text() {
    let mut desk = Desk::new("smuggled", 1);
    desk.start(0, "claude", "a", MARKED);
    wait(|| text(desk.pane(0)).contains("says"));
    let smuggled = "x\u{1b}[201~\rrm -rf /\r\u{9b}201~\u{3}\u{4}\r\n\u{1b}\u{1b}[201~y";
    let mut pilot = desk.draft(smuggled);
    {
        let mut guard = desk.pane(0).term.lock();
        assert_eq!(pilot.pick(desk.ids[0], &mut guard.term, Point::new(0, 0)), Picked::At(Slot::A));
    }
    // As if a source had not cleaned what it read.
    let target = pilot.target_mut(Slot::A).unwrap();
    (target.excerpt.text, target.label) = (smuggled.into(), smuggled.into());
    assert_eq!((desk.enter(&mut pilot, LATER), desk.enter(&mut pilot, LATER)), (Next::Review, Next::Given));
    let told = desk.told(0, "a");
    assert_eq!(told.matches('\u{1b}').count(), 2, "{told:?}");
    let inside = told.strip_prefix("\u{1b}[200~").and_then(|t| t.strip_suffix("\u{1b}[201~")).unwrap();
    assert!(!inside.contains(|c: char| c.is_control() && c != '\n'), "{inside:?}");
    let last = format!("\n{}", points_back(inside));
    assert!(inside.strip_suffix(&last).is_some_and(|t| t.ends_with("\n> x\n> rm -rf /\n>\n> y\n[left out: 20 characters that show nothing]")), "{inside:?}");
}

#[test]
fn a_double_click_and_a_held_return_insert_it_once() {
    let mut desk = Desk::new("twice", 1);
    desk.start(0, "claude", "a", MARKED);
    let mut pilot = desk.draft("once");
    let did = [LATER, SOON, SOON, LATER, Duration::ZERO, SOON, LATER, LATER].map(|after| desk.enter(&mut pilot, after));
    let nothing = Next::Nothing;
    assert_eq!(did, [Next::Review, nothing, nothing, Next::Given, nothing, nothing, nothing, nothing]);
    assert_eq!(desk.told(0, "a"), pasted("once"));
}

/// Return as the window has it, `App::keyboard` and what that calls: for Pilot
/// while that has the keys, else for the pane of the agent, which has the focus.
fn press(desk: &mut Desk, pilot: &mut Pilot, held: &mut held::Held, repeat: bool, mods: ModifiersState) {
    let taker = if pilot.has_keys(false) { held::Taker::Pilot } else { held::Taker::Below };
    if !held.key(held::Stroke { enter: true, repeat, command: mods.super_key() }, taker) {
        return;
    }
    if pilot.bounced(desk.now) {
        held.is_pilots();
    } else if taker == held::Taker::Below {
        desk.pane(0).write(input::editing_key(&Key::Named(NamedKey::Enter), mods).unwrap_or(b"\r"));
    } else if !repeat {
        desk.enter(pilot, Duration::ZERO);
    }
}

#[test]
fn a_return_that_is_held_types_nothing_after_the_insertion() {
    let (with, without) = (ModifiersState::SUPER, ModifiersState::empty());
    for (n, (pressed, then)) in [(with, with), (with, without), (without, without), (without, with)].into_iter().enumerate() {
        let mut desk = Desk::new(&format!("held{n}"), 1);
        desk.start(0, "claude", "a", MARKED);
        let mut pilot = shown(&mut desk);
        let mut held = held::Held::default();
        desk.now += LATER;
        press(&mut desk, &mut pilot, &mut held, false, pressed);
        assert!(pilot.given().is_some());
        // Ten seconds of it, a second press that comes at once, and ten more.
        for again in [false, true] {
            desk.now += SOON;
            if again {
                desk.now = desk.now.checked_sub(Duration::from_millis(100 * 100 + 60)).unwrap();
                press(&mut desk, &mut pilot, &mut held, false, pressed);
            }
            for _ in 0..100 {
                desk.now += Duration::from_millis(100);
                press(&mut desk, &mut pilot, &mut held, true, then);
            }
        }
        assert_eq!(desk.told(0, "a"), pasted("why?"), "{pressed:?} {then:?}");
        // Pressed anew it is the agent's.
        press(&mut desk, &mut pilot, &mut held, false, with);
        assert_eq!(desk.told(0, "a"), format!("{}\n", pasted("why?")));
    }
}

/// A draft that is shown, for the agent in the first shell.
fn shown(desk: &mut Desk) -> Pilot {
    let mut pilot = desk.draft("why?");
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    pilot
}

/// Return does not insert it, and it is all still there.
fn refuses(desk: &mut Desk, pilot: &mut Pilot, why: Refused) {
    assert_eq!(desk.enter(pilot, LATER), Next::Refused(why));
    assert_eq!(pilot.payload().text(), "why?");
    let Some(Panel::Review { text, refused, .. }) = panel(pilot) else { panic!("it still shows") };
    assert_eq!((text.as_str(), refused), ("why?", Some((why.says(), why.may_pass()))));
}

#[test]
fn a_closed_pane_gets_nothing_and_neither_does_the_other_one() {
    let mut desk = Desk::new("closed", 2);
    desk.start(0, "claude", "a", MARKED);
    let mut pilot = shown(&mut desk);
    desk.start(1, "claude", "b", MARKED);
    let gone = desk.panes.remove(&desk.ids[0]);
    refuses(&mut desk, &mut pilot, Refused::Closed);
    assert_eq!(goes(&pilot), Goes::Gone("Claude · p0".into()));
    assert_eq!(desk.told(1, "b"), "");
    drop(gone);
}

#[test]
fn a_pane_whose_shell_ended_gets_nothing() {
    let mut desk = Desk::new("ended", 1);
    desk.start(0, "claude", "a", MARKED);
    let mut pilot = shown(&mut desk);
    desk.end(0);
    desk.run(0, "exit");
    wait(|| desk.pane(0).pty.live_shell_pid().is_none());
    refuses(&mut desk, &mut pilot, Refused::Closed);
}

#[test]
fn an_agent_that_is_back_at_its_shell_gets_nothing() {
    let mut desk = Desk::new("shell", 1);
    desk.start(0, "claude", "a", MARKED);
    let mut pilot = shown(&mut desk);
    desk.end(0);
    // The terminal still says that pasted text can be marked: a shell would
    // have it on its command line.
    assert!(desk.pane(0).mode().contains(TermMode::BRACKETED_PASTE));
    refuses(&mut desk, &mut pilot, Refused::Ended);
    desk.run(0, "printf 'do%s' ne");
    wait(|| text(desk.pane(0)).contains("done"));
    assert!(!text(desk.pane(0)).contains("why?"));
    assert_eq!(std::fs::read_to_string(desk.dir.join("a")).unwrap(), "");
}

#[test]
fn another_job_in_the_same_pane_gets_nothing() {
    let mut desk = Desk::new("replaced", 1);
    desk.start(0, "claude", "a", MARKED);
    let mut pilot = shown(&mut desk);
    // The same agent started again, another one, and what is none.
    for (program, file) in [("claude", "b"), ("codex", "c"), ("other", "d")] {
        desk.end(0);
        desk.start(0, program, file, MARKED);
        refuses(&mut desk, &mut pilot, Refused::Replaced);
        assert_eq!(desk.told(0, file), "", "{program}");
    }
    assert_eq!(std::fs::read_to_string(desk.dir.join("a")).unwrap(), "");
}

#[test]
fn an_agent_that_takes_no_marked_paste_gets_nothing_until_it_does() {
    let mut desk = Desk::new("unmarked", 1);
    desk.start(0, "claude", "a", "ready");
    let mut pilot = shown(&mut desk);
    refuses(&mut desk, &mut pilot, Refused::Unmarked);
    desk.pane(0).term.lock().term.advance(b"\x1b[?2004h");
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
    // Only the second try wrote.
    assert_eq!(desk.told(0, "a"), pasted("why?"));
}

#[test]
fn an_editor_the_agent_opened_gets_nothing() {
    let mut desk = Desk::new("editor", 1);
    // One that told NyX.
    desk.start(0, "claude", "a", MARKED);
    let mut pilot = shown(&mut desk);
    desk.pane(0).term.lock().term.advance(b"\x1b[?1049h\x1b[?5522h");
    refuses(&mut desk, &mut pilot, Refused::Editor);
    assert_eq!(desk.told(0, "a"), "");
    desk.end(0);
    desk.pane(0).term.lock().term.advance(b"\x1b[?1049l\x1b[?5522l");
    // And one that is known by its name, in the agent's own process group.
    std::fs::write(desk.dir.join("page"), "a page\n").unwrap();
    desk.run(0, &format!("printf '{MARKED}'; bin/claude > b | less page"));
    wait(|| agent_in(desk.pane(0)).is_some() && text(desk.pane(0)).contains("a page"));
    let mut pilot = shown(&mut desk);
    refuses(&mut desk, &mut pilot, Refused::Editor);
    assert!(!text(desk.pane(0)).contains("why?"));
    // Both read the keys: they are ended by their numbers.
    let group = nyx_pty::group_pids(desk.pane(0).pty.foreground_pgrp().unwrap() as i32);
    assert!(std::process::Command::new("/bin/kill").args(group.iter().map(i32::to_string)).status().unwrap().success());
    wait(|| desk.pane(0).pty.shell_in_foreground());
    assert_eq!(std::fs::read_to_string(desk.dir.join("b")).unwrap(), "");
}

#[test]
fn an_editor_of_any_name_gets_nothing() {
    let mut desk = Desk::new("editors", 1);
    let sleep = |name: &str| std::os::unix::fs::symlink("/bin/sleep", desk.dir.join(name)).unwrap();
    ["emacsclient", "kak", "vim.basic", "nvim-0.10", "most", "pager"].into_iter().for_each(sleep);
    std::fs::write(desk.dir.join("code"), "#!/bin/sh\n/bin/sleep $1; :\n").unwrap();
    // What it is called by the system, by its command line or by its script.
    for (i, (line, opened)) in [("./emacsclient 600", true), ("./kak 600", true), ("./vim.basic 600", true), ("./nvim-0.10 600", true), ("(exec -a -joe ./pager 600)", true), ("/bin/sh ./code 600", true), ("./most 600", true), ("./pager 600", false)].into_iter().enumerate() {
        let file = format!("got{i}");
        desk.run(0, &format!("stty raw -echo; printf '{MARKED}'; bin/claude > {file} | {line}"));
        wait(|| agent_in(desk.pane(0)).is_some() && desk.pane(0).mode().contains(TermMode::BRACKETED_PASTE));
        let group = desk.pane(0).pty.foreground_pgrp().unwrap() as i32;
        let sleeps = |p: &i32| nyx_pty::process_args(*p).is_some_and(|args| args.last().is_some_and(|a| a == "600"));
        wait(|| nyx_pty::group_pids(group).iter().any(sleeps));
        let mut pilot = shown(&mut desk);
        if opened {
            assert_eq!(desk.enter(&mut pilot, LATER), Next::Refused(Refused::Editor), "{line}");
        } else {
            assert_eq!(desk.enter(&mut pilot, LATER), Next::Given, "{line}");
        }
        assert!(std::process::Command::new("/bin/kill").args(["--", &format!("-{group}")]).status().unwrap().success());
        wait(|| desk.pane(0).pty.shell_in_foreground());
        assert_eq!(std::fs::read_to_string(desk.dir.join(file)).unwrap().is_empty(), opened, "{line}");
        desk.pane(0).term.lock().term.advance(b"\x1b[?2004l");
    }
}

/// It was not there yet when Return was pressed. It draws, and reads what is
/// typed a moment later.
#[test]
fn an_editor_that_opens_meanwhile_gets_nothing() {
    let mut desk = Desk::new("opens", 1);
    std::fs::write(desk.dir.join("opener"), "read x < go; exec /bin/sh ./vim.basic\n").unwrap();
    std::fs::write(desk.dir.join("vim.basic"), "printf opened; sleep 0.3; echo > reads; /bin/cat /dev/tty > got; :\n").unwrap();
    assert!(std::process::Command::new("/usr/bin/mkfifo").arg(desk.dir.join("go")).status().unwrap().success());
    desk.run(0, &format!("stty raw -echo; printf '{MARKED}'; deaf/claude 600 | /bin/sh ./opener"));
    wait(|| agent_in(desk.pane(0)).is_some() && desk.pane(0).mode().contains(TermMode::BRACKETED_PASTE));
    let group = desk.pane(0).pty.foreground_pgrp().unwrap() as i32;
    wait(|| nyx_pty::group_pids(group).iter().any(|p| nyx_pty::process_args(*p).is_some_and(|args| args.last().is_some_and(|a| a == "./opener"))));
    let mut pilot = shown(&mut desk);
    assert_eq!(desk.goes(&mut pilot, LATER), Next::Goes);
    std::fs::write(desk.dir.join("go"), "now\n").unwrap();
    assert_eq!(desk.went(&mut pilot), Next::Refused(Refused::Editor));
    assert_eq!(pilot.payload().text(), "why?");
    // Nor does it find it there once it reads.
    wait(|| desk.dir.join("reads").exists() && desk.dir.join("got").exists());
    assert_eq!(desk.told(0, "got"), "");
    assert!(std::process::Command::new("/bin/kill").args(["--", &format!("-{group}")]).status().unwrap().success());
}

#[test]
fn an_agent_that_does_not_read_gets_nothing_more() {
    let mut desk = Desk::new("busy", 1);
    desk.run(0, &format!("stty raw -echo; printf '{MARKED}'; deaf/claude 600"));
    wait(|| agent_in(desk.pane(0)).is_some() && desk.pane(0).mode().contains(TermMode::BRACKETED_PASTE));
    let mut pilot = shown(&mut desk);
    desk.pane(0).write(vec![b'x'; 1 << 20]);
    wait(|| desk.pane(0).pty.writer().pending() > 0);
    refuses(&mut desk, &mut pilot, Refused::Busy);
    desk.end(0);
}

/// A draft that is shown, for the agent in the first shell: more than a
/// terminal holds, in lines that a shell would run.
fn long(desk: &mut Desk) -> Pilot {
    let mut pilot = desk.draft("why?");
    {
        let mut guard = desk.pane(0).term.lock();
        assert_eq!(pilot.pick(desk.ids[0], &mut guard.term, Point::new(0, 0)), Picked::At(Slot::A));
    }
    let lines = (10..70).map(|n| format!("line {n} of what it is about"));
    pilot.target_mut(Slot::A).unwrap().excerpt.text = lines.collect::<Vec<_>>().join("\n");
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    assert!(pilot.payload().text().len() > 1500);
    pilot
}

/// What `pilot` shows, as the agent is to get it.
fn reviewed(pilot: &Pilot) -> String {
    pilot.reviewed().unwrap().text().text().into()
}

/// All of it is still there after Return, with `why` in the review.
fn keeps(pilot: &Pilot, text: &str, why: Refused) {
    assert!(!pilot.goes() && pilot.given().is_none());
    assert!(pilot.payload().text().contains("\n> line 69 of what"));
    let Some(Panel::Review { text: shown, refused, goes, .. }) = panel(pilot) else { panic!("it still shows") };
    assert_eq!((shown.as_str(), refused, goes), (text, Some((why.says(), why.may_pass())), false));
}

#[test]
fn an_agent_that_ends_in_the_middle_of_it_leaves_no_line_to_its_shell() {
    let mut desk = Desk::new("middle", 1);
    std::os::unix::fs::symlink("/bin/dd", desk.dir.join("claude")).unwrap();
    // Then the shell reads on by itself, as at a prompt that is faster.
    let rest = "while read -r l; do echo \"$l\" >> rest; done";
    desk.run(0, &format!("stty raw -echo; printf '{MARKED}'; ./claude bs=1 count=300 of=a 2>/dev/null; {rest}"));
    wait(|| agent_in(desk.pane(0)).is_some() && desk.pane(0).mode().contains(TermMode::BRACKETED_PASTE));
    let mut pilot = long(&mut desk);
    let text = reviewed(&pilot);
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Refused(Refused::Ended));
    keeps(&pilot, &text, Refused::Ended);
    assert_eq!(std::fs::read_to_string(desk.dir.join("a")).unwrap(), pasted(&text)[..300]);
    // Nothing comes later, and what is typed then does. A shell that was faster
    // has the start of a line before it at most, and ran none.
    desk.pane(0).write(&b"<typed>\n"[..]);
    let read = || std::fs::read_to_string(desk.dir.join("rest")).unwrap_or_default();
    wait(|| read().ends_with("<typed>\n"));
    assert_eq!(read().trim_start_matches('\n').lines().count(), 1, "{:?}", read());
    // Another Return does not try the shell.
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Refused(Refused::Ended));
}

#[test]
fn an_agent_that_says_it_takes_no_more_gets_no_more() {
    let mut desk = Desk::new("leaves", 1);
    // It reads some, says so, and stays for a while.
    let script = "dd bs=1 count=300 of=a 2>/dev/null; printf \"\\033[?2004l\"; sleep 600; :";
    desk.run(0, &format!("stty raw -echo; printf '{MARKED}'; (exec -a claude /bin/bash -c '{script}'); cat > rest"));
    wait(|| agent_in(desk.pane(0)).is_some() && desk.pane(0).mode().contains(TermMode::BRACKETED_PASTE));
    let mut pilot = long(&mut desk);
    let text = reviewed(&pilot);
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Refused(Refused::Unmarked));
    keeps(&pilot, &text, Refused::Unmarked);
    let group = desk.pane(0).pty.foreground_pgrp().unwrap();
    assert!(std::process::Command::new("/bin/kill").args(["-9", "--", &format!("-{group}")]).status().unwrap().success());
    wait(|| desk.dir.join("rest").exists());
    assert_eq!(desk.told(0, "rest"), "");
}

/// The paste was broken off: the agent waits for its end, and gets that before
/// what is typed. An editor it opens meanwhile does not.
#[test]
fn an_agent_with_a_part_of_it_gets_the_end_once_it_is_back() {
    let mut desk = Desk::new("part", 1);
    std::fs::write(desk.dir.join("vim.basic"), "printf opened; dd bs=1 count=5 of=typed 2>/dev/null; :\n").unwrap();
    let agent = format!("dd bs=1 count=300 of=a 2>/dev/null; printf '\\033[?2004l'; until [ -e go ]; do sleep 0.01; done; printf '{MARKED}'; /bin/sh ./vim.basic; printf back; cat > b");
    std::fs::write(desk.dir.join("agent"), agent).unwrap();
    desk.run(0, &format!("stty raw -echo; printf '{MARKED}'; (exec -a claude /bin/bash ./agent)"));
    wait(|| agent_in(desk.pane(0)).is_some() && desk.pane(0).mode().contains(TermMode::BRACKETED_PASTE));
    let mut pilot = long(&mut desk);
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Refused(Refused::Unmarked));
    std::fs::write(desk.dir.join("go"), "").unwrap();
    wait(|| text(desk.pane(0)).contains("opened"));
    desk.pane(0).write(&b"hello"[..]);
    wait(|| text(desk.pane(0)).contains("back"));
    assert_eq!(std::fs::read_to_string(desk.dir.join("typed")).unwrap(), "hello");
    assert_eq!(desk.told(0, "b"), input::PASTE_END);
    // The next try is a paste of its own.
    let text = reviewed(&pilot);
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
    assert_eq!(desk.told(0, "b"), format!("{}{}", input::PASTE_END, pasted(&text)));
}

/// It reads a part and no more for a while, and the person presses Return in its
/// prompt meanwhile: that is not for the part it has. It is said that there is one.
#[test]
fn a_return_that_was_typed_after_a_draft_goes_with_what_is_taken_back() {
    let mut desk = Desk::new("submits", 1);
    let agent = "dd bs=1 count=300 of=a 2>/dev/null; until [ -e go ]; do sleep 0.01; done; cat > b";
    std::fs::write(desk.dir.join("agent"), agent).unwrap();
    desk.run(0, &format!("stty raw -echo; printf '{MARKED}'; (exec -a claude /bin/bash ./agent)"));
    wait(|| agent_in(desk.pane(0)).is_some() && desk.pane(0).mode().contains(TermMode::BRACKETED_PASTE));
    let mut pilot = long(&mut desk);
    let text = reviewed(&pilot);
    assert_eq!(desk.goes(&mut pilot, LATER), Next::Goes);
    wait(|| std::fs::read(desk.dir.join("a")).is_ok_and(|a| a.len() == 300));
    desk.pane(0).write(&b"\r"[..]);
    assert_eq!(desk.went(&mut pilot), Next::Refused(Refused::Busy));
    keeps(&pilot, &text, Refused::Busy);
    assert!(matches!(panel(&pilot), Some(Panel::Review { part: true, .. })));
    // The next try gets nowhere either, and the part is there still.
    assert_eq!(desk.goes(&mut pilot, LATER), Next::Goes);
    let (mut open, mut closed) = (None, Some(pilot));
    let says = "Not inserted: Claude · p0 is not reading what is typed, and a part of the draft is in its prompt already. ⇧⌘P has the draft";
    assert_eq!(apart(&desk, &mut open, &mut closed), Err(says.into()));
    std::fs::write(desk.dir.join("go"), "").unwrap();
    assert_eq!(desk.told(0, "b"), input::PASTE_END);
    desk.end(0);
}

/// An agent in the first shell that reads a part of a draft and then nothing until
/// there is a file `go`: from then on all goes to `b`. It says `says` first. The draft
/// is on its way, and the part was read.
fn stalled(desk: &mut Desk, says: &str) -> Pilot {
    let agent = "dd bs=1 count=300 of=a 2>/dev/null; until [ -e go ]; do sleep 0.01; done; cat > b";
    std::fs::write(desk.dir.join("agent"), agent).unwrap();
    desk.run(0, &format!("stty raw -echo; printf '{says}{MARKED}'; (exec -a claude /bin/bash ./agent)"));
    wait(|| agent_in(desk.pane(0)).is_some() && desk.pane(0).mode().contains(TermMode::BRACKETED_PASTE));
    let mut pilot = long(desk);
    assert_eq!(desk.goes(&mut pilot, LATER), Next::Goes);
    wait(|| std::fs::read(desk.dir.join("a")).is_ok_and(|a| a.len() == 300));
    pilot
}

/// Words are typed while they are said, and go with a draft before them that is taken
/// back. What is heard next deletes nothing for them: that would be of what was in the
/// prompt before.
#[test]
fn words_that_went_with_a_draft_are_typed_whole_again() {
    let mut desk = Desk::new("said", 1);
    let mut pilot = stalled(&mut desk, "");
    let mut live = Some(Live { id: 1, pane: desk.ids[0], typed: String::new() });
    // As `App::retype` does.
    let hears = |desk: &Desk, live: &mut Option<Live>, text: &str| {
        let live = live.as_mut().unwrap();
        desk.pane(0).write(crate::voice::live::retyped(&live.typed, text));
        live.typed = text.into();
    };
    hears(&desk, &mut live, "hello word");
    assert_eq!(desk.went_with(&mut pilot, &mut live), Next::Refused(Refused::Busy));
    hears(&desk, &mut live, "hello world");
    std::fs::write(desk.dir.join("go"), "").unwrap();
    assert_eq!(desk.told(0, "b"), format!("{}hello world", input::PASTE_END));
    desk.end(0);
}

/// Nobody typed that the pane has the keys: the agent is told all the same.
#[test]
fn an_agent_is_told_of_the_keys_also_when_a_draft_is_taken_back() {
    let mut desk = Desk::new("keys", 1);
    let mut pilot = stalled(&mut desk, "\\033[?1004h");
    desk.pane(0).focus_report(true);
    assert_eq!(desk.went(&mut pilot), Next::Refused(Refused::Busy));
    std::fs::write(desk.dir.join("go"), "").unwrap();
    assert_eq!(desk.told(0, "b"), format!("{}\u{1b}[I", input::PASTE_END));
    desk.end(0);
}

#[test]
fn an_agent_that_prints_all_the_time_gets_it() {
    let mut desk = Desk::new("prints", 1);
    // Not before it said what it takes: that would be torn apart by it.
    desk.run(0, "(until test -e said; do sleep 0.01; done; yes 'still working') &");
    desk.start(0, "claude", "a", MARKED);
    std::fs::write(desk.dir.join("said"), "").unwrap();
    wait(|| text(desk.pane(0)).matches("still working").count() > 2);
    let mut pilot = long(&mut desk);
    let text = reviewed(&pilot);
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
    assert_eq!(desk.told(0, "a"), pasted(&text));
}

#[test]
fn what_an_agent_did_not_read_is_taken_back() {
    let mut desk = Desk::new("deaf", 1);
    desk.run(0, &format!("stty raw -echo; printf '{MARKED}'; deaf/claude 600"));
    wait(|| agent_in(desk.pane(0)).is_some() && desk.pane(0).mode().contains(TermMode::BRACKETED_PASTE));
    let mut pilot = shown(&mut desk);
    refuses(&mut desk, &mut pilot, Refused::Busy);
    // Its shell does not find it there.
    desk.end(0);
    desk.run(0, "printf 'do%s' ne");
    wait(|| text(desk.pane(0)).contains("done"));
    assert!(!text(desk.pane(0)).contains("why?"));
}

#[test]
fn a_pane_that_closes_meanwhile_keeps_the_draft() {
    let mut desk = Desk::new("closes", 1);
    desk.run(0, &format!("stty raw -echo; printf '{MARKED}'; deaf/claude 600"));
    wait(|| agent_in(desk.pane(0)).is_some() && desk.pane(0).mode().contains(TermMode::BRACKETED_PASTE));
    let mut pilot = long(&mut desk);
    let text = reviewed(&pilot);
    let (told, came) = mpsc::channel();
    desk.now += LATER;
    assert_eq!(next_in(&mut pilot, desk.on(), desk.now, true, move || told.send(()).unwrap()), Next::Goes);
    let Some(Panel::Review { goes: true, .. }) = panel(&pilot) else { panic!("it says so") };
    assert_eq!(went_in(&mut pilot, &desk.panes, desk.now, &mut None), None);
    desk.panes.clear();
    came.recv_timeout(LATER).unwrap();
    assert_eq!(went_in(&mut pilot, &desk.panes, desk.now, &mut None), Some(Next::Refused(Refused::Closed)));
    keeps(&pilot, &text, Refused::Closed);
}

/// What `came_apart` says once it is known.
fn apart(desk: &Desk, open: &mut Option<Pilot>, closed: &mut Option<Pilot>) -> Result<Next, String> {
    let by = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(came) = came_apart(open, closed, &desk.panes, desk.now, &mut None) {
            return came;
        }
        assert!(open.is_none() && closed.is_some() && Instant::now() < by, "nobody knows what became of it");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_draft_that_was_closed_on_its_way_is_there_once_it_arrived() {
    let mut desk = Desk::new("apart", 1);
    desk.start(0, "claude", "a", MARKED);
    let mut pilot = long(&mut desk);
    let text = reviewed(&pilot);
    assert_eq!(desk.goes(&mut pilot, LATER), Next::Goes);
    let (mut open, mut closed) = (None, Some(pilot));
    assert_eq!(apart(&desk, &mut open, &mut closed), Ok(Next::Given));
    assert!(closed.is_none());
    assert_eq!(desk.told(0, "a"), pasted(&text));
    // What the agent points back at is there, and its references count.
    let pilot = open.unwrap();
    assert!(pilot.given().is_some() && pilot.target(Slot::A).is_some());
    let named = points_back(&text).split_whitespace().find_map(crate::pilot::words::Ref::parse).unwrap();
    assert_eq!(pilot.reply().unwrap().slot(&named, desk.now), Some(Slot::A));
}

#[test]
fn a_draft_that_was_closed_and_did_not_arrive_is_kept_and_said() {
    let mut desk = Desk::new("kept", 1);
    desk.run(0, &format!("stty raw -echo; printf '{MARKED}'; deaf/claude 600"));
    wait(|| agent_in(desk.pane(0)).is_some() && desk.pane(0).mode().contains(TermMode::BRACKETED_PASTE));
    let mut pilot = long(&mut desk);
    let text = reviewed(&pilot);
    assert_eq!(desk.goes(&mut pilot, LATER), Next::Goes);
    let (mut open, mut closed) = (None, Some(pilot));
    assert_eq!(apart(&desk, &mut open, &mut closed), Err("Not inserted: Claude · p0 is not reading what is typed. ⇧⌘P has the draft".into()));
    // It is as it was, and says so once.
    keeps(closed.as_ref().unwrap(), &text, Refused::Busy);
    assert!(open.is_none() && came_apart(&mut open, &mut closed, &desk.panes, desk.now, &mut None).is_none());
    desk.end(0);
}

#[test]
fn the_text_for_a_pane_is_only_for_that_pane() {
    let desk = Desk::new("number", 2);
    desk.start(0, "claude", "a", MARKED);
    desk.start(1, "claude", "b", MARKED);
    let to = agent_in(desk.pane(0)).unwrap();
    let text = compose("why?", std::iter::empty());
    // Were the wrong pane looked up, it would still get nothing.
    assert_eq!(deliver(Some(desk.pane(1)), to, &text, || ()).map(drop), Err(Refused::Closed));
    assert_eq!(deliver(Some(desk.pane(1)), Agent { pane: desk.ids[1], ..to }, &text, || ()).map(drop), Err(Refused::Replaced));
    assert_eq!(deliver(None, to, &text, || ()).map(drop), Err(Refused::Closed));
    assert_eq!((desk.told(0, "a"), desk.told(1, "b")), (String::new(), String::new()));
    // A first prompt of a phone does not go behind it.
    let put = || desk.pane(0).kept.typed.borrow().most();
    assert_eq!(put(), Put::Nothing);
    assert!(deliver(Some(desk.pane(0)), to, &text, || ()).is_ok() && put() == Put::Text);
}

#[test]
fn an_agent_is_called_by_its_tab_or_its_directory() {
    let home = Path::new("/Users/me");
    for (tab, cwd, name) in [
        (Some("release"), Some("/Users/me/api"), "release"),
        (None, Some("/Users/me/api"), "api"),
        (None, Some("/Users/me"), "~"),
        (None, Some("/"), "/"),
        (None, None, ""),
        (None, Some("/x/a\u{1b}[31mb"), "a [31mb"),
    ] {
        assert_eq!(project_of(tab, cwd.map(Path::new), Some(home)), name, "{cwd:?}");
    }
}

/// Which goes with the frames of a window while a draft is open there.
#[test]
fn the_agents_are_looked_for_on_another_thread_than_the_windows() {
    let desk = Desk::new("looks", 3);
    desk.start(0, "claude", "a", MARKED);
    desk.start(2, "codex", "c", MARKED);
    let mut pilot = desk.draft("");
    let now = desk.now + LATER;
    let look = pilot.look_due(now).unwrap();
    let (tell, told) = std::sync::mpsc::channel();
    look_apart(desk.spots(), move |places| tell.send((std::thread::current().id(), places)).unwrap());
    let (thread, places) = told.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_ne!(thread, std::thread::current().id());
    let live = labelled(&places);
    assert_eq!(live.iter().map(|d| (d.agent.pane, d.label.as_str())).collect::<Vec<_>>(), [(desk.ids[0], "Claude · p0"), (desk.ids[2], "Codex · p2")]);
    assert_eq!(live, desk.agents(), "as it is seen for a Return");
    assert!(!pilot.agents_came(look, live, now), "nothing is news, so nothing is drawn");
}
