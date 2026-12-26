//! An agent points back. First the whole way: a program under the name of
//! `claude`, in a terminal of its own, is given a request, and runs `nyx
//! pilot` as that says; the command asks a socket of the test's own, what
//! listens there has the app's handler answer, and what it changed is laid
//! out as the window draws it. Then each way in which a reference ends or was
//! never the caller's.
//!
//! The program and the command are this test binary, started again for one of
//! the two tests that are ignored otherwise. Neither reads an `NYX_*` variable:
//! what it would find there is the app the tests are run in.

use std::io::{BufRead, Read, Write};

use super::super::delivery::{self, tests::*};
use super::*;
use crate::app::pilot_tests::wait;
use crate::pilot::reply::{COUNTS, Ref};
use crate::pilot::{AgentKind, Next};
use crate::ui::pilotbar::tests::{built, texts};
use crate::scene::{Prim, Quad};
use instance::pilot::Order;

const PATIENCE: Duration = Duration::from_secs(20);
const SOON: Duration = Duration::from_millis(400);
const M: CellMetrics = CellMetrics { font_px: 14.0, cell_w: 10.0, cell_h: 20.0 };

// ----- the desk ----------------------------------------------------------------

/// Where shell `n` is in the window.
fn area(n: usize) -> Rect {
    Rect::new(20.0 + 820.0 * n as f32, 60.0, 800.0, 24.0 * M.cell_h)
}

/// Shells beside each other. The last one has the text that is pointed at.
fn desk(name: &str, shells: usize) -> Desk {
    let mut desk = Desk::new(name, shells);
    for (n, id) in desk.ids.iter().enumerate() {
        desk.panes.get_mut(id).unwrap().rect = area(n);
    }
    print(&desk, shells - 1, "\x1b[2J\x1b[3J\x1b[H$ cargo test\r\ntest_login failed\r\nfn login()\r\nok");
    desk
}

impl Desk {
    /// The shells as what a request points into.
    fn on(&self) -> Surfaces<'_> {
        Surfaces { panes: &self.panes, rects: &[], metrics: M }
    }
}

fn print(desk: &Desk, n: usize, text: &str) {
    desk.pane(n).term.lock().term.advance(text.as_bytes());
}

/// A request about lines 1 and 2 of the last shell that is with the agent in
/// shell `n`, and its references.
fn request(desk: &mut Desk, n: usize) -> (Pilot, [Ref; 2]) {
    let mut pilot = desk.draft("why?");
    let source = desk.ids[desk.ids.len() - 1];
    for line in [1, 2] {
        let mut guard = desk.panes[&source].term.lock();
        assert!(matches!(pilot.pick(source, &mut guard.term, Point::new(line, 0)), Picked::At(_)));
    }
    pilot.choose(delivery::agent_in(desk.pane(n)).expect("an agent"));
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    let text = pilot.reviewed().unwrap().text().text().to_string();
    let refs: Vec<Ref> = text.split_whitespace().filter_map(Ref::parse).collect();
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
    (pilot, refs.try_into().expect("a reference for each target"))
}

/// What the agent in shell `n` asks with `nyx pilot`.
fn ask(desk: &Desk, n: usize, words: &[&str]) -> Ask {
    let from = delivery::agent_in(desk.pane(n)).map(|agent| agent.job.pid());
    let order = Order::parse(words).unwrap();
    Ask { pid: std::process::id(), pane: desk.ids[n], order, timing: Default::default(), from }
}

type Answered = (Result<(), &'static str>, Option<usize>);
const REFUSED: Answered = (Err(UNKNOWN), None);

fn answer(pilots: &mut [Pilot], desk: &Desk, ask: &Ask) -> Answered {
    answer_in(pilots.iter_mut().enumerate().map(|(n, pilot)| (n, pilot, desk.on())), ask, desk.now, true)
}

/// What the window shows of `pilot`, as `App::pilot_view` puts it together.
fn view(pilot: &Pilot, desk: &Desk, before: Option<&PilotView>) -> PilotView {
    let rects: Vec<(u64, Rect)> = desk.ids.iter().enumerate().map(|(n, id)| (*id, area(n))).collect();
    let mut view = PilotView { goes: delivery::goes(pilot), ..PilotView::default() };
    place_targets(&mut view, pilot, Surfaces { rects: &rects, ..desk.on() }, before, desk.now);
    show(&mut view, pilot, desk.now);
    view
}

/// The words at each target that shows.
fn said(view: &PilotView) -> Vec<(Slot, &str)> {
    view.ghosts.iter().map(|g| (g.slot, g.words.as_str())).collect()
}

/// The first `cols` cells of row `row` of shell `n`.
fn cells(n: usize, row: usize, cols: usize) -> Rect {
    Rect::new(area(n).x, area(n).y + row as f32 * M.cell_h, cols as f32 * M.cell_w, M.cell_h)
}

fn quads(l: &ui::Layout) -> impl Iterator<Item = &Quad> {
    l.over.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q) } else { None })
}

fn holds(outer: Rect, r: Rect) -> bool {
    outer.x <= r.x && outer.y <= r.y && outer.x + outer.w >= r.x + r.w && outer.y + outer.h >= r.y + r.h
}

// ----- the whole way -------------------------------------------------------------

/// The test of this module that `name` names, as the test binary takes it.
fn test_named(name: &str) -> String {
    let module = module_path!().split_once("::").unwrap().1;
    format!("{module}::{name}")
}

/// `nyx pilot` with the words in `PILOT_WORDS`: what `main` does with them,
/// but for where the pane and the socket are read.
#[test]
#[ignore = "the command of the tests below, which start it"]
fn the_nyx_pilot_command() {
    let Ok(words) = std::env::var("PILOT_WORDS") else {
        return;
    };
    let words: Vec<String> = serde_json::from_str(&words).unwrap();
    let args: Vec<std::ffi::OsString> = std::iter::once("pilot".into()).chain(words.into_iter().map(Into::into)).collect();
    let status = match cli::parse(&args, cli::Context { tty: true, bundled: true, launched: false }) {
        Ok(cli::Cli::Pilot(order)) => cli::pilot::run(&order, |name| std::env::var_os(name.replace("NYX_", "PILOT_"))),
        Ok(other) => panic!("{other:?}"),
        Err(why) => {
            eprintln!("nyx: {why}");
            2
        }
    };
    std::process::exit(status);
}

/// An agent: it reads what is pasted, does what that says it can do for each
/// target, and then what the test types, a JSON array of words a line. What
/// came of each goes to `PILOT_FILE`.
#[test]
#[ignore = "the agent of the tests below, which start it in a terminal"]
fn an_agent_that_points() {
    let Some(file) = std::env::var_os("PILOT_FILE") else {
        return;
    };
    let mut keys = std::io::stdin().lock();
    let mut pasted = Vec::new();
    while !pasted.ends_with(b"\x1b[201~") {
        let mut byte = [0];
        keys.read_exact(&mut byte).unwrap();
        pasted.push(byte[0]);
    }
    let run = |words: &[&str]| {
        let mut command = std::process::Command::new(std::env::var_os("PILOT_EXE").unwrap());
        command.args(["--exact", &test_named("the_nyx_pilot_command"), "--ignored", "--nocapture"]);
        let out = command.env("PILOT_WORDS", serde_json::to_string(words).unwrap()).stdin(std::process::Stdio::null()).output().unwrap();
        let said = [out.stdout, out.stderr].concat();
        let last = String::from_utf8(said).unwrap().lines().last().unwrap_or_default().to_string();
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&file).unwrap();
        writeln!(file, "{} {last}", out.status.code().unwrap()).unwrap();
    };
    for line in String::from_utf8(pasted).unwrap().lines() {
        if let Some((_, command)) = line.split_once(" while explaining, run nyx pilot ") {
            let (words, label) = command.trim_end_matches("\u{1b}[201~").split_once(" \"").unwrap();
            let words: Vec<&str> = words.split(' ').chain(label.strip_suffix('"')).collect();
            run(&words);
        }
    }
    for line in keys.lines() {
        let words: Vec<String> = serde_json::from_str(&line.unwrap()).unwrap();
        run(&words.iter().map(String::as_str).collect::<Vec<_>>());
    }
}

/// What listens for `nyx pilot` in the app: a socket in a folder of its own,
/// and the requests on their way to the thread that has the panes.
struct Nyx {
    dir: PathBuf,
    socket: PathBuf,
    asked: mpsc::Receiver<(Ask, mpsc::SyncSender<instance::Answer>)>,
    _held: (instance::Server, instance::Lock),
}

impl Nyx {
    fn new(name: &str) -> Self {
        // Short: a socket's path has room for about 100 bytes.
        let dir = PathBuf::from(format!("/tmp/nyx-pilot-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lock = instance::lock(&dir).unwrap().unwrap();
        let listener = lock.listen().unwrap();
        let (socket, (tx, asked)) = (listener.path().to_path_buf(), mpsc::channel());
        let server = listener.serve(move |request| {
            let instance::Request::Pilot(ask) = request else {
                return Err("only nyx pilot is asked here".into());
            };
            ask.sent_to(std::process::id())?;
            let (reply, answer) = mpsc::sync_channel(1);
            tx.send((ask, reply)).map_err(|_| instance::QUITTING)?;
            instance::wait_answer(&answer, PATIENCE)?
        });
        Self { dir, socket, asked, _held: (server.unwrap(), lock) }
    }

    /// Answers the next request, as `App::pilot_request` does.
    fn answer(&self, pilots: &mut [Pilot], desk: &Desk) -> Answered {
        let (ask, reply) = self.asked.recv_timeout(PATIENCE).expect("a request");
        let done = answer(pilots, desk, &ask);
        reply.send(done.0.map(|()| String::new()).map_err(String::from)).unwrap();
        done
    }

    /// What a program in shell `n` has around it.
    fn env(&self, desk: &Desk, n: usize) -> String {
        let exe = std::env::current_exe().unwrap();
        let pane = instance::pane_ref(desk.ids[n]);
        let file = desk.dir.join(format!("did{n}"));
        format!("export PILOT_EXE='{}' PILOT_PANE='{pane}' PILOT_SOCKET='{}' PILOT_FILE='{}'\n", exe.display(), self.socket.display(), file.display())
    }

    /// Starts the agent above in shell `n`, under the name of `program`.
    fn start(&self, desk: &Desk, n: usize, program: &str) {
        let agents = desk.dir.join("agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::os::unix::fs::symlink(std::env::current_exe().unwrap(), agents.join(program)).unwrap();
        std::fs::write(desk.dir.join(format!("env{n}")), self.env(desk, n)).unwrap();
        let test = test_named("an_agent_that_points");
        desk.run(n, &format!(". ./env{n}; stty raw -echo; printf '{MARKED}'; agents/{program} --exact {test} --ignored --nocapture > log{n} 2>&1"));
        wait(|| delivery::agent_in(desk.pane(n)).is_some() && desk.pane(n).mode().contains(TermMode::BRACKETED_PASTE));
    }
}

impl Drop for Nyx {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What came of the `count` commands that the program in shell `n` ran.
fn did(desk: &Desk, n: usize, count: usize) -> Vec<String> {
    let read = || std::fs::read_to_string(desk.dir.join(format!("did{n}"))).unwrap_or_default();
    wait(|| read().lines().count() >= count);
    read().lines().map(String::from).collect()
}

#[test]
fn an_agent_points_through_the_command_the_socket_and_the_app() {
    let nyx = Nyx::new("trip");
    let mut desk = desk("trip", 2);
    nyx.start(&desk, 0, "claude");
    let (pilot, [a, b]) = request(&mut desk, 0);
    let mut pilots = [pilot];
    assert!(said(&view(&pilots[0], &desk, None)).is_empty(), "nothing is shown before the agent says so");
    // It does what the text it was given says, for each target.
    assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
    assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
    assert_eq!(did(&desk, 0, 2), ["0 ok", "0 ok"], "that is all it is told");

    let shown = view(&pilots[0], &desk, None);
    assert_eq!(said(&shown), [(Slot::A, "short label"), (Slot::B, "short label")]);
    let layout = built(1700.0, &shown, Hit::None);
    for (ghost, cells) in shown.ghosts.iter().zip([cells(1, 1, 17), cells(1, 2, 10)]) {
        assert_eq!((ghost.kind, &ghost.rows[..]), (AgentKind::Claude, &[cells][..]));
        assert!(quads(&layout).any(|q| q.border[3] == 1.0 && q.fill[3] == 0.0 && holds(q.rect, cells) && holds(area(1), q.rect)), "a line around {cells:?}");
    }
    let words = texts(&layout.over);
    assert_eq!(["Claude", "“short label”"].map(|word| words.iter().filter(|w| **w == word).count()), [2, 2], "{words:?}");
    // Nothing of it can be clicked, and no program was told of it.
    let bare = PilotView { ghosts: Vec::new(), pointer: None, ..shown.clone() };
    assert_eq!(layout.hits, built(1700.0, &bare, Hit::None).hits);
    assert!(desk.panes.values().all(|pane| pane.pty.writer().pending() == 0));

    // Other words, and one mark taken away.
    let say = |desk: &Desk, words: &[&str]| desk.pane(0).write(format!("{}\n", serde_json::to_string(words).unwrap()).into_bytes());
    say(&desk, &["point", b.as_str(), "It expects a session"]);
    assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
    say(&desk, &["clear", a.as_str()]);
    assert_eq!(nyx.answer(&mut pilots, &desk), (Ok(()), Some(0)));
    assert_eq!(said(&view(&pilots[0], &desk, None)), [(Slot::B, "It expects a session")]);

    // What makes no command asks nothing.
    for words in [&["point"][..], &["read", a.as_str()], &["point", a.as_str(), "two\nlines"], &["point", a.as_str(), &"x".repeat(81)]] {
        say(&desk, words);
    }
    assert_eq!(did(&desk, 0, 8)[4..].iter().filter(|line| line.starts_with("2 ")).count(), 4);
    assert!(nyx.asked.try_recv().is_err());

    // The person closed it meanwhile: a late reply draws nothing.
    say(&desk, &["point", a.as_str(), "too late"]);
    assert_eq!(nyx.answer(&mut [], &desk), REFUSED);
    assert_eq!(did(&desk, 0, 9)[8], format!("1 nyx pilot: {UNKNOWN}"));
}

#[test]
fn a_program_elsewhere_cannot_use_a_reference_of_the_agent() {
    let nyx = Nyx::new("forged");
    let mut desk = desk("forged", 2);
    desk.start(0, "claude", "a", MARKED);
    let (pilot, [a, _]) = request(&mut desk, 0);
    let mut pilots = [pilot];
    // In the other shell, once as itself and once as if it were in the pane
    // of the agent, with the reference it was shown; and with one it made up.
    std::fs::write(desk.dir.join("mine"), nyx.env(&desk, 1)).unwrap();
    std::fs::write(desk.dir.join("forged"), nyx.env(&desk, 0).replace("did0", "did1")).unwrap();
    let test = test_named("the_nyx_pilot_command");
    let made_up = Ref::fresh();
    for (count, (env, reference)) in [("mine", &a), ("forged", &a), ("forged", &made_up)].into_iter().enumerate() {
        let words = format!("[\"point\",\"{}\",\"mine now\"]", reference.as_str());
        desk.run(1, &format!(". ./{env}; PILOT_WORDS='{words}' $PILOT_EXE --exact {test} --ignored --nocapture 2>&1 | tail -n 1 >> did1"));
        assert_eq!(nyx.answer(&mut pilots, &desk), REFUSED, "{env}");
        // It cannot tell from the answer that one of them is real.
        assert_eq!(did(&desk, 1, count + 1)[count], format!("nyx pilot: {UNKNOWN}"));
    }
    assert!(said(&view(&pilots[0], &desk, None)).is_empty());
}

// ----- whose it is -----------------------------------------------------------------

#[test]
fn two_agents_point_each_in_its_own_name_and_only_with_their_own() {
    let mut desk = desk("two", 3);
    desk.start(0, "claude", "a", MARKED);
    desk.start(1, "codex", "b", MARKED);
    let (one, [a, _]) = request(&mut desk, 0);
    let (other, [_, b]) = request(&mut desk, 1);
    let mut pilots = [one, other];
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", a.as_str(), "from Claude"])), (Ok(()), Some(0)));
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 1, &["point", b.as_str(), "from Codex"])), (Ok(()), Some(1)));
    // Each has the other's: it neither points nor clears with it.
    for (n, theirs) in [(0, &b), (1, &a)] {
        for words in [&["point", theirs.as_str(), "not mine"][..], &["clear", theirs.as_str()]] {
            let mut asks = ask(&desk, n, words);
            assert_eq!(answer(&mut pilots, &desk, &asks), REFUSED);
            // Nor when it says that it is in the other's pane.
            asks.pane = desk.ids[1 - n];
            assert_eq!(answer(&mut pilots, &desk, &asks), REFUSED);
        }
    }
    for (pilot, slot, words, kind, name) in [(&pilots[0], Slot::A, "from Claude", AgentKind::Claude, "Claude"), (&pilots[1], Slot::B, "from Codex", AgentKind::Codex, "Codex")] {
        let shown = view(pilot, &desk, None);
        assert_eq!((said(&shown), shown.ghosts[0].kind), (vec![(slot, words)], kind));
        assert!(texts(&built(2500.0, &shown, Hit::None).over).contains(&name));
    }
}

#[test]
fn a_reference_is_only_for_a_process_in_the_pane_it_was_given_to() {
    let mut desk = desk("sender", 2);
    desk.start(0, "claude", "a", MARKED);
    let (pilot, [a, _]) = request(&mut desk, 0);
    let mut pilots = [pilot];
    let good = ask(&desk, 0, &["point", a.as_str(), "here"]);
    let shell = desk.pane(1).pty.live_shell_pid().unwrap() as i32;
    for from in [None, Some(1), Some(-1), Some(std::process::id() as i32), Some(shell)] {
        assert_eq!(answer(&mut pilots, &desk, &Ask { from, ..good.clone() }), REFUSED, "{from:?}");
    }
    assert_eq!(answer(&mut pilots, &desk, &Ask { pane: desk.ids[1], ..good.clone() }), REFUSED);
    assert_eq!(answer(&mut pilots, &desk, &good), (Ok(()), Some(0)));
}

#[test]
fn an_agent_that_floods_changes_no_more_than_can_be_read() {
    let mut desk = desk("flood", 2);
    desk.start(0, "claude", "a", MARKED);
    let (pilot, [a, _]) = request(&mut desk, 0);
    let mut pilots = [pilot];
    let mut drawn = 0;
    for n in 0..200 {
        let (did, shows) = answer(&mut pilots, &desk, &ask(&desk, 0, &["point", a.as_str(), &format!("label {n}")]));
        assert!(did.is_ok() || did == Err(TOO_OFTEN));
        drawn += usize::from(shows.is_some());
        // Taking it away in between gives it no more.
        drawn += usize::from(answer(&mut pilots, &desk, &ask(&desk, 0, &["clear", a.as_str()])).1.is_some());
    }
    assert_eq!(drawn, 16, "8 marks that came and went");
}

// ----- how long it counts ------------------------------------------------------------

/// A desk with an agent that points at both targets of its request.
fn pointing(name: &str) -> (Desk, [Pilot; 1], [Ref; 2]) {
    let mut desk = desk(name, 2);
    desk.start(0, "claude", "a", MARKED);
    let (pilot, refs) = request(&mut desk, 0);
    let mut pilots = [pilot];
    for (reference, words) in refs.iter().zip(["the test", "the function"]) {
        assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", reference.as_str(), words])), (Ok(()), Some(0)));
    }
    assert_eq!(said(&view(&pilots[0], &desk, None)), [(Slot::A, "the test"), (Slot::B, "the function")]);
    (desk, pilots, refs)
}

#[test]
fn a_reference_ends_with_its_time_and_what_was_said_stays() {
    let (mut desk, mut pilots, [a, b]) = pointing("time");
    desk.now += COUNTS - LATER;
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", a.as_str(), "in time"])), (Ok(()), Some(0)));
    desk.now += LATER;
    for words in [&["point", a.as_str(), "late"][..], &["clear", b.as_str()]] {
        assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, words)), REFUSED);
    }
    assert_eq!(said(&view(&pilots[0], &desk, None)), [(Slot::A, "in time"), (Slot::B, "the function")]);
    assert_eq!(due_in(&mut pilots[0], &desk.panes, desk.now), (false, None));
}

#[test]
fn a_reference_ends_when_the_person_closes_or_replaces_the_request() {
    let (mut desk, pilots, [a, _]) = pointing("dismissed");
    let late = ask(&desk, 0, &["point", a.as_str(), "late"]);
    let [old] = pilots;
    // Closed: `App::close_pilot` takes it out of its window.
    let marks = old.into_targets();
    assert_eq!(answer(&mut [], &desk, &late), REFUSED);
    drop(marks);
    // Another draft is there, and then it is with the same agent.
    let mut fresh = [Pilot::new()];
    assert_eq!(answer(&mut fresh, &desk, &late), REFUSED);
    let (pilot, [new, _]) = request(&mut desk, 0);
    let mut pilots = [pilot];
    assert_eq!(answer(&mut pilots, &desk, &late), REFUSED);
    assert!(said(&view(&pilots[0], &desk, None)).is_empty());
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", new.as_str(), "again"])), (Ok(()), Some(0)));
}

#[test]
fn a_new_request_to_the_same_agent_ends_the_one_of_another_window() {
    let mut desk = desk("windows", 3);
    desk.start(0, "claude", "a", MARKED);
    desk.start(1, "codex", "b", MARKED);
    let (one, _) = request(&mut desk, 0);
    let (other, _) = request(&mut desk, 1);
    let draft = desk.draft("not sent");
    let (new, _) = request(&mut desk, 0);
    let pilots = [&one, &other, &draft, &new];
    assert_eq!(replaced(pilots.into_iter().enumerate(), 3), [0]);
    assert_eq!(replaced(pilots.into_iter().enumerate(), 1), [0; 0]);
    assert_eq!(replaced(pilots.into_iter().enumerate(), 2), [0; 0], "nothing went");
}

#[test]
fn the_marks_go_when_the_agent_is_back_at_its_shell() {
    let (mut desk, mut pilots, [a, _]) = pointing("ended");
    let late = ask(&desk, 0, &["point", a.as_str(), "late"]);
    // It prints while it works: it is looked for, and still there.
    let spoke = |pilot: &mut Pilot, now| pilot.reply_mut().unwrap().spoke(now);
    spoke(&mut pilots[0], desk.now);
    let (draw, Some(at)) = due_in(&mut pilots[0], &desk.panes, desk.now) else { panic!("it is looked for") };
    assert!(!draw && at > desk.now && at <= desk.now + SOON);
    assert_eq!(due_in(&mut pilots[0], &desk.panes, at), (false, None), "and not again until it prints more");
    assert_eq!(view(&pilots[0], &desk, None).ghosts.len(), 2);
    // Its shell says that it is back with its prompt.
    desk.end(0);
    spoke(&mut pilots[0], desk.now);
    desk.now += SOON;
    assert_eq!(due_in(&mut pilots[0], &desk.panes, desk.now), (true, None));
    let shown = view(&pilots[0], &desk, None);
    assert_eq!((said(&shown), shown.pointer, shown.told), (vec![], None, Told::Left));
    // What it started before it ended is in that pane, and is late.
    let from = desk.pane(0).pty.live_shell_pid().map(|pid| pid as i32);
    assert_eq!(answer(&mut pilots, &desk, &Ask { from, ..late.clone() }), REFUSED);
    // Another one that is started there is not the one that was asked.
    desk.start(0, "claude", "b", MARKED);
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", a.as_str(), "late"])), REFUSED);
    assert!(view(&pilots[0], &desk, None).ghosts.is_empty());
}

#[test]
fn a_late_reply_of_an_agent_that_was_replaced_unseen_is_refused() {
    let (desk, mut pilots, [a, _]) = pointing("unseen");
    desk.end(0);
    desk.start(0, "claude", "b", MARKED);
    // Nobody looked in between: it is found out now, and its marks go.
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", a.as_str(), "late"])), (Err(UNKNOWN), Some(0)));
    assert!(view(&pilots[0], &desk, None).ghosts.is_empty() && pilots[0].reply().unwrap().left());
}

#[test]
fn the_marks_go_when_the_pane_of_the_agent_closes() {
    let (mut desk, mut pilots, [a, _]) = pointing("closed");
    let late = ask(&desk, 0, &["point", a.as_str(), "late"]);
    assert!(!left_in(&mut pilots[0], &desk.panes), "it runs");
    // `Teardown::close` takes the pane out, and then this is asked.
    let pane = desk.panes.remove(&desk.ids[0]);
    assert!(left_in(&mut pilots[0], &desk.panes) && !left_in(&mut pilots[0], &desk.panes));
    let shown = view(&pilots[0], &desk, None);
    assert_eq!((said(&shown), shown.told), (vec![], Told::Left));
    assert_eq!(answer(&mut pilots, &desk, &late), REFUSED);
    drop(pane);
}

#[test]
fn the_marks_go_when_the_shell_of_the_agent_ended() {
    let (mut desk, mut pilots, _) = pointing("exited");
    desk.end(0);
    desk.run(0, "exit");
    wait(|| desk.pane(0).pty.live_shell_pid().is_none());
    let id = desk.ids[0];
    desk.panes.get_mut(&id).unwrap().ended = true;
    assert!(left_in(&mut pilots[0], &desk.panes));
    assert!(view(&pilots[0], &desk, None).ghosts.is_empty());
}

// ----- where it is ---------------------------------------------------------------------

#[test]
fn a_mark_follows_its_text_and_is_hidden_out_of_view() {
    let (desk, mut pilots, [a, _]) = pointing("follows");
    let at = |pilot: &Pilot| view(pilot, &desk, None).ghosts.iter().map(|g| (g.slot, g.rows.clone())).collect::<Vec<_>>();
    let term = |act: &dyn Fn(&mut nyx_vt::Terminal)| act(&mut desk.pane(1).term.lock().term);
    let start = [(Slot::A, vec![cells(1, 1, 17)]), (Slot::B, vec![cells(1, 2, 10)])];
    assert_eq!(at(&pilots[0]), start);
    // Output moves it up, and out.
    print(&desk, 1, &"\r\nmore".repeat(21));
    assert_eq!(at(&pilots[0]), [(Slot::A, vec![cells(1, 0, 17)]), (Slot::B, vec![cells(1, 1, 10)])]);
    print(&desk, 1, &"\r\nmore".repeat(30));
    let away = view(&pilots[0], &desk, None);
    assert_eq!((said(&away), away.told), (vec![], Told::Points([true, true])));
    assert!(texts(&built(1700.0, &away, Hit::None).under).iter().any(|t| t.ends_with("out of view")));
    // It can point there meanwhile, and that shows once it is in view.
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", a.as_str(), "up here"])), (Ok(()), Some(0)));
    assert!(at(&pilots[0]).is_empty());
    term(&|t| t.scroll_display(nyx_vt::Scroll::Top));
    assert_eq!(at(&pilots[0]), start);
    assert_eq!(said(&view(&pilots[0], &desk, None))[0], (Slot::A, "up here"));
    // On a narrower screen it takes two rows.
    term(&|t| t.resize(12, 24));
    term(&|t| t.scroll_display(nyx_vt::Scroll::Top));
    let rows: Vec<usize> = at(&pilots[0]).iter().map(|(_, rows)| rows.len()).collect();
    assert_eq!(rows, [2, 1]);
    term(&|t| t.resize(80, 24));
    term(&|t| t.scroll_display(nyx_vt::Scroll::Top));
    assert_eq!(at(&pilots[0]), start);
    // On the other screen there is nothing of it.
    term(&|t| t.scroll_display(nyx_vt::Scroll::Bottom));
    print(&desk, 1, "\x1b[?1049h\x1b[Htest_login failed\r\nfn login()");
    assert!(at(&pilots[0]).is_empty());
    assert_eq!(lose_in(&mut pilots[0], desk.on(), desk.now), [None, None]);
    print(&desk, 1, "\x1b[?1049l");
    term(&|t| t.scroll_display(nyx_vt::Scroll::Top));
    assert_eq!(at(&pilots[0]), start);
}

#[test]
fn a_target_that_is_gone_is_pointed_at_no_more() {
    let (mut desk, mut pilots, [a, b]) = pointing("gone");
    // Its row says something else, and then the same again.
    print(&desk, 1, "\x1b[2;1H\x1b[Kanother test");
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", a.as_str(), "late"])), (Err(UNKNOWN), Some(0)));
    print(&desk, 1, "\x1b[2;1H\x1b[Ktest_login failed");
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", a.as_str(), "late"])), REFUSED);
    assert_eq!(said(&view(&pilots[0], &desk, None)), [(Slot::B, "the function")]);
    // The other one is as it was, until the window finds it gone too.
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", b.as_str(), "still here"])), (Ok(()), Some(0)));
    let (source, late) = (desk.ids[1], ask(&desk, 0, &["point", b.as_str(), "late"]));
    let pane = desk.panes.remove(&source);
    assert_eq!(lose_in(&mut pilots[0], desk.on(), desk.now), [None, Some(Slot::B)]);
    assert!(view(&pilots[0], &desk, None).ghosts.is_empty());
    assert_eq!(answer(&mut pilots, &desk, &late), REFUSED);
    drop(pane);
}

#[test]
fn a_screen_that_is_half_drawn_loses_no_mark() {
    let (mut desk, mut pilots, [a, _]) = pointing("half");
    let before = view(&pilots[0], &desk, None);
    desk.now = Instant::now();
    print(&desk, 1, "\x1b[?2026h\x1b[2;1H\x1b[K");
    // The window keeps what it showed, as the pane does.
    assert_eq!(lose_in(&mut pilots[0], desk.on(), desk.now), [None, None]);
    assert_eq!(view(&pilots[0], &desk, Some(&before)).ghosts, before.ghosts);
    assert_eq!(answer(&mut pilots, &desk, &ask(&desk, 0, &["point", a.as_str(), "still"])), (Ok(()), Some(0)));
    print(&desk, 1, "test_login failed\x1b[?2026l");
    assert_eq!(lose_in(&mut pilots[0], desk.on(), desk.now), [None, None]);
    assert_eq!(said(&view(&pilots[0], &desk, None)), [(Slot::A, "still"), (Slot::B, "the function")]);
}

#[test]
fn the_pointer_moves_from_target_to_target_and_then_rests() {
    let mut desk = desk("moves", 2);
    desk.start(0, "claude", "a", MARKED);
    let (pilot, [a, b]) = request(&mut desk, 0);
    let mut pilots = [pilot];
    let mut point = |desk: &Desk, reference: &Ref, still| {
        let ask = ask(desk, 0, &["point", reference.as_str(), "here"]);
        assert_eq!(answer_in(pilots.iter_mut().enumerate().map(|(n, pilot)| (n, pilot, desk.on())), &ask, desk.now, still), (Ok(()), Some(0)));
        let mut frames = 0;
        let mut now = desk.now;
        // As the event loop does: it comes back when it is told to.
        while let (draw, Some(next)) = due_in(&mut pilots[0], &desk.panes, now) {
            frames += usize::from(draw);
            now = next;
        }
        assert_eq!(due_in(&mut pilots[0], &desk.panes, now + Duration::from_secs(60)), (false, None));
        frames
    };
    assert_eq!(point(&desk, &a, false), 0, "it comes from nowhere");
    assert!(point(&desk, &b, false) > 10);
    assert_eq!(point(&desk, &a, true), 0, "less motion was asked for");
}

#[test]
fn whether_less_motion_was_asked_for_can_be_read() {
    // Whatever the person has set: AppKit answers, and the same each time.
    assert_eq!(less_motion(), less_motion());
}
