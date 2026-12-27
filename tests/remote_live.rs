//! A phone against a NyX that runs: pairs with it, watches its windows, opens a
//! tab, types in it, uses its terminals, answers an agent, commits, answers a review and
//! is removed. It types
//! into the NyX it is given, so that is one of its own, in a home folder of its own.
//! Tailscale has to be on. One of the tests closes all tabs but one, so those of the
//! agents come first:
//!
//! ```sh
//! scripts/bundle.sh
//! export HOME=$(mktemp -d /tmp/nyx.XXXX) NYX_LIVE=$PWD/target/NyX.app/Contents/MacOS/nyx
//! mkdir -p "$HOME/Library/Application Support/Nyx"
//! cp tests/remote_live/session.toml "$HOME/Library/Application Support/Nyx/"
//! "$NYX_LIVE" setup zsh; cat tests/remote_live/hands.zsh >> "$HOME/.zshrc"; "$NYX_LIVE" --window "$HOME" &
//! cargo test -p nyx --test remote_live agents:: -- --ignored --nocapture --test-threads 1
//! cargo test -p nyx --test remote_live -- --ignored --nocapture --test-threads 1 --skip agents::
//! ```
//!
//! Those with the real Claude Code are skipped without `NYX_CLAUDE`, the command that
//! starts it with the hooks of `nyx setup claude`, such as
//! `env HOME=/Users/me PATH=$PATH claude --model sonnet --permission-mode manual
//! --setting-sources project,local --settings hooks.json`: in the home folder of the test
//! it is not signed in, and in another mode it does not ask. They cost a few short turns.
//! Start that NyX without the variables of another Claude Code (`CLAUDE…`) around it.

#[path = "remote_live/agents.rs"]
mod agents;
#[path = "remote_live/control.rs"]
mod control;
#[path = "remote_live/look.rs"]
mod look;
#[path = "remote_live/repos.rs"]
mod repos;

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nyx_remote::{CloseAnswer, Event, Kind, Pane, Paired, Request, Session, State, TermColor, TermKey, TermLine, TermScreen, TermStatus, Workspace, feature, pair, parse_pairing_link};

const SECS: fn(u64) -> Duration = Duration::from_secs;

fn nyx(args: &[&str]) -> Command {
    let mut nyx = Command::new(std::env::var_os("NYX_LIVE").expect("NYX_LIVE is the nyx to talk to"));
    nyx.args(args);
    nyx
}

fn told(args: &[&str]) -> String {
    let out = nyx(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// The newest workspace for which `is` says something.
fn until<T>(session: &Session, what: &str, is: impl Fn(&Workspace) -> Option<T>) -> T {
    let (end, mut last) = (Instant::now() + SECS(10), None);
    while Instant::now() < end {
        match session.next_event(SECS(1)) {
            Some(Event::Workspace { workspace }) => {
                if let Some(found) = is(&workspace) {
                    return found;
                }
                last = Some(workspace);
            }
            Some(Event::Closed { reason }) => panic!("{what}: closed, {reason}"),
            Some(_) | None => {}
        }
    }
    panic!("{what} never came: {last:#?}");
}

fn pane(workspace: &Workspace, id: u64) -> Option<Pane> {
    workspace.windows.iter().flat_map(|w| &w.tabs).flat_map(|t| &t.panes).find(|p| p.id == id).cloned()
}

/// `text` for the program in pane `id`, or why it did not get it.
fn answer(session: &Session, id: u64, text: &str) -> Result<(), String> {
    session.request(Request::Answer { pane: id, text: text.into() }, SECS(8)).unwrap().outcome().map(drop)
}

/// Pairs this phone with the code that `nyx remote pair` prints.
fn paired(name: &str) -> (String, Paired) {
    let mut pairing = nyx(&["remote", "pair"]).stdout(Stdio::piped()).spawn().unwrap();
    let mut lines = BufReader::new(pairing.stdout.take().unwrap()).lines().map(Result::unwrap);
    let link = lines.find_map(|line| line.strip_prefix("Link: ").map(String::from)).expect("a link");
    let link = parse_pairing_link(&link).unwrap();
    println!("hosts: {:?}", link.hosts);
    // The way of a phone: into Tailscale and back out of it to NyX.
    assert!(link.hosts[0].ends_with(".ts.net"), "the name comes first");
    let addr = format!("{}:{}", link.hosts[0], link.port);
    let paired = pair(std::slice::from_ref(&addr), &link.code, name, SECS(5)).unwrap();
    assert_eq!(paired.mac_name, link.mac_name);
    assert!(lines.any(|line| line == format!("Paired with {name}")), "the command says so");
    assert!(pairing.wait().unwrap().success());
    (addr, paired)
}

/// A session that watches, and a new tab with a shell in its first window.
fn in_a_new_tab(addr: &str, paired: &Paired) -> (Session, u64) {
    let session = Session::connect(addr, &paired.credentials(), "test", SECS(5)).unwrap();
    session.request(Request::Watch, SECS(5)).unwrap().outcome().unwrap();
    let before = until(&session, "a workspace", |w| Some(w.clone()));
    println!("{before:#?}");
    let window = before.windows[0].id;
    let tabs = before.windows[0].tabs.len();
    session.request(Request::NewTab { window }, SECS(5)).unwrap().outcome().unwrap();
    let id = until(&session, "a new tab", |w| {
        let new = &w.windows.iter().find(|w| w.id == window)?.tabs;
        let pane = &new.last()?.panes[0];
        (new.len() == tabs + 1 && pane.kind == Kind::Shell && pane.state == State::Idle).then_some(pane.id)
    });
    // The shell reads its files first.
    std::thread::sleep(SECS(2));
    (session, id)
}

fn home(file: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("HOME").unwrap()).join(file)
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_phone_pairs_watches_types_and_is_removed() {
    let (addr, paired) = paired("Test phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let answer = |text: &str| answer(&session, id, text);
    let file = home("typed.txt");
    let _ = std::fs::remove_file(&file);
    answer("echo ok $((40 + 2)) > ~/typed.txt; sleep 4").unwrap();
    let runs = until(&session, "sleep", |w| pane(w, id).filter(|p| p.state == State::Running && p.name == "sleep"));
    println!("{runs:?}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "ok 42\n");
    let ended = until(&session, "its end", |w| pane(w, id).filter(|p| p.state == State::Finished));
    println!("{ended:?}");
    answer("sh -c 'exit 3'").unwrap();
    let failed = until(&session, "a failure", |w| pane(w, id).filter(|p| p.state == State::Failed));
    println!("{failed:?}");
    assert_eq!(failed.detail.as_deref(), Some("exit 3"));

    assert_eq!(self::answer(&session, 999_999, "x"), Err("this pane is closed".into()));

    let status = told(&["remote"]);
    println!("{status}");
    let id = paired.device_id.to_string();
    assert!(status.contains(&format!("phone\t{id}\tTest phone\tConnected")), "{status}");
    println!("{}", told(&["remote", "remove", &id]));
    let end = Instant::now() + SECS(5);
    let closed = std::iter::from_fn(|| (Instant::now() < end).then(|| session.next_event(SECS(1)))).flatten().any(|event| matches!(event, Event::Closed { .. }));
    assert!(closed, "the session is cut");
    assert!(Session::connect(&addr, &paired.credentials(), "test", SECS(5)).is_err());
    assert!(!told(&["remote"]).contains(&id));
}

/// Stands in for an agent: takes pasted text as one, and writes each piece that
/// it reads to a file, with a bar after it. It ends after "bye".
const AGENT: &str = r#"
#include <stdio.h>
#include <string.h>
#include <termios.h>
#include <unistd.h>
int main(int n, char **args) {
    struct termios was, raw;
    tcgetattr(0, &was);
    raw = was;
    cfmakeraw(&raw);
    tcsetattr(0, TCSANOW, &raw);
    FILE *log = fopen(args[1], "w");
    write(1, "\033[?2004h> ", 11);
    char in[4096];
    int bye = 0;
    for (long got; (got = read(0, in, sizeof in - 1)) > 0;) {
        in[got] = 0;
        for (long i = 0; i < got; i++) in[i] == '\r' ? fputs("<return>", log) : in[i] == 27 ? fputs("<esc>", log) : fputc(in[i], log);
        fputc('|', log);
        fflush(log);
        bye |= strstr(in, "bye") != 0;
        if (bye && in[0] == '\r') break;
    }
    write(1, "\033[?2004l", 8);
    tcsetattr(0, TCSANOW, &was);
    return 0;
}
"#;

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn an_agent_gets_the_answer_as_one_and_return_after_it() {
    let source = home("agent.c");
    std::fs::write(&source, AGENT).unwrap();
    assert!(Command::new("cc").arg("-o").arg(home("claude")).arg(&source).status().unwrap().success());
    let (addr, paired) = paired("Agent phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    answer(&session, id, "~/claude ~/read.txt").unwrap();
    let works = until(&session, "the agent", |w| pane(w, id).filter(|p| p.kind == Kind::Agent));
    println!("{works:?}");
    assert_eq!((works.name.as_str(), works.state), ("claude", State::Working));
    // It is there before it takes pasted text.
    std::thread::sleep(SECS(1));
    answer(&session, id, "yes, do it\nand say \x1b[201~bye").unwrap();
    let ended = until(&session, "its end", |w| pane(w, id).filter(|p| p.state == State::Finished));
    println!("{ended:?}");
    assert_eq!((ended.name.as_str(), ended.kind), ("claude", Kind::Agent));
    // It comes a line at a time, and Return by itself after the last.
    let read = std::fs::read_to_string(home("read.txt")).unwrap();
    let pasted = read.strip_suffix("|<return>|").unwrap_or_else(|| panic!("{read}"));
    assert_eq!(pasted.replace('|', ""), "<esc>[200~yes, do it\nand say bye<esc>[201~");
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

fn text(line: &TermLine) -> String {
    line.runs.iter().map(|run| run.text.as_str()).collect()
}

/// The newest screen of pane `id` for which `is` holds.
fn screen(session: &Session, id: u64, what: &str, is: impl Fn(&TermScreen) -> bool) -> TermScreen {
    let (end, mut last) = (Instant::now() + SECS(10), None);
    while Instant::now() < end {
        match session.next_event(SECS(1)) {
            Some(Event::Term { pane, screen }) if pane == id => {
                if is(&screen) {
                    return screen;
                }
                last = Some(screen);
            }
            Some(Event::Closed { reason }) => panic!("{what}: closed, {reason}"),
            _ => {}
        }
    }
    panic!("{what} never came: {last:#?}");
}

/// The screen of pane `id`, asked for until it has as many columns as `is` says:
/// who waits for a workspace meanwhile passes over the screens that are sent.
fn sized(session: &Session, id: u64, is: impl Fn(u32) -> bool) -> u32 {
    let end = Instant::now() + SECS(5);
    loop {
        let cols = session.term_open(id, SECS(5)).unwrap().cols;
        if is(cols) {
            return cols;
        }
        assert!(Instant::now() < end, "it still has {cols} columns");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn status(session: &Session, id: u64) -> TermStatus {
    let end = Instant::now() + SECS(5);
    let next = || (Instant::now() < end).then(|| session.next_event(SECS(1)));
    let told = |event| if let Event::TermStatus { pane, status } = event { (pane == id).then_some(status) } else { None };
    std::iter::from_fn(next).flatten().find_map(told).expect("a status")
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_phone_sees_a_terminal_types_in_it_splits_and_closes() {
    let (addr, paired) = paired("Terminal phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let wait = SECS(5);
    assert!(session.welcome().features.iter().any(|name| name == feature::TERM));
    let first = session.term_open(id, wait).unwrap();
    println!("{first:#?}");
    assert!(first.cols > 0 && first.lines.iter().any(|line| text(line).contains('%')), "the prompt");

    let shows = |line: &'static str| move |screen: &TermScreen| screen.lines.iter().any(|l| text(l) == line);
    session.term_type(id, "echo hi", wait).unwrap();
    session.term_key(id, TermKey::Enter, false, false, false, wait).unwrap();
    let hi = screen(&session, id, "hi", shows("hi"));
    assert!(hi.revision > first.revision);
    session.term_paste(id, "printf '\\e[31mred\\e[38;5;208mown\\e[0m\\n'", wait).unwrap();
    session.term_key(id, TermKey::Enter, false, false, false, wait).unwrap();
    let red = screen(&session, id, "colours", shows("redown"));
    let runs = &red.lines.iter().find(|line| text(line) == "redown").unwrap().runs;
    assert_eq!((runs[0].fg, runs[1].fg), (TermColor::Ansi { index: 1 }, TermColor::Rgb { value: 0xFF8700 }));

    // A key with Ctrl: it stops what runs.
    session.term_type(id, "sleep 60\r", wait).unwrap();
    until(&session, "sleep", |w| pane(w, id).filter(|p| p.state == State::Running));
    assert_eq!(session.pane_close(id, false, wait).unwrap(), CloseAnswer::Running { command: Some("sleep".into()) });
    session.term_key(id, TermKey::Character('c'), true, false, false, wait).unwrap();
    until(&session, "the end of sleep", |w| pane(w, id).filter(|p| p.state != State::Running));

    session.term_type(id, "clear; seq 1 500\r", wait).unwrap();
    let end = screen(&session, id, "500", shows("500"));
    let mut before = end.top;
    let mut lines = Vec::new();
    while lines.len() < 450 {
        let told = session.term_history(id, before, 200, wait).unwrap();
        assert!(!told.lines.is_empty(), "nothing above {before}");
        assert_eq!(told.first + told.lines.len() as u64, before, "right above what was read");
        before = told.first;
        lines.splice(0..0, told.lines.iter().map(text));
    }
    let numbers: Vec<u32> = lines.iter().rev().map_while(|line| line.parse().ok()).collect();
    let shown = end.lines.iter().find_map(|line| text(line).parse::<u32>().ok()).unwrap();
    assert!(numbers.len() >= 440 && numbers.iter().zip((1..shown).rev()).all(|(told, is)| *told == is), "{numbers:?}");
    println!("read {} lines of the history, down to {shown}", numbers.len());

    let refused = session.term_resize(id, 40, 20, wait).unwrap_err().to_string();
    assert!(refused.contains("the size it has on the Mac"), "{refused}");

    session.pane_split(id, true, wait).unwrap();
    let new = until(&session, "a new pane", |w| {
        let tab = w.windows.iter().flat_map(|w| &w.tabs).find(|tab| tab.panes.iter().any(|p| p.id == id))?;
        tab.panes.iter().find(|p| p.id != id).filter(|p| p.state == State::Idle).map(|p| p.id)
    });
    let narrow = sized(&session, id, |cols| cols < end.cols);
    println!("{} columns, and {narrow} after the split", end.cols);
    session.term_open(new, wait).unwrap();
    assert_eq!(session.pane_close(new, false, wait).unwrap(), CloseAnswer::Closed);
    assert_eq!(status(&session, new), TermStatus::Closed);
    assert!(session.term_open(new, wait).is_err() && session.term_type(new, "x", wait).is_err());

    // The other pane takes the room, and closes although something runs.
    sized(&session, id, |cols| cols == end.cols);
    session.term_type(id, "sleep 60\r", wait).unwrap();
    until(&session, "sleep", |w| pane(w, id).filter(|p| p.state == State::Running));
    assert_eq!(session.pane_close(id, true, wait).unwrap(), CloseAnswer::Closed);
    let left: Vec<u64> = until(&session, "a workspace without it", |w| {
        let all: Vec<u64> = w.windows.iter().flat_map(|w| &w.tabs).flat_map(|t| &t.panes).map(|p| p.id).collect();
        (!all.contains(&id)).then_some(all)
    });
    // All go but one, with which NyX would.
    let (last, others) = left.split_last().unwrap();
    for other in others {
        assert_eq!(session.pane_close(*other, true, wait).unwrap(), CloseAnswer::Closed);
    }
    let refused = session.pane_close(*last, true, wait).unwrap_err().to_string();
    assert!(refused.contains("last pane"), "{refused}");
    session.term_open(*last, wait).unwrap();
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn an_editor_with_unsaved_changes_is_not_closed_unasked() {
    let (addr, paired) = paired("Editor phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let wait = SECS(5);
    std::fs::write(home("kept.txt"), "before\n").unwrap();
    session.term_open(id, wait).unwrap();
    let nyx = std::env::var("NYX_LIVE").unwrap();
    session.term_type(id, &format!("'{nyx}' edit ~/kept.txt\r"), wait).unwrap();
    screen(&session, id, "the editor", |s| s.lines.iter().any(|line| text(line).contains("before") && !text(line).contains("edit")));
    session.term_type(id, "new ", wait).unwrap();
    screen(&session, id, "what was typed", |s| s.lines.iter().any(|line| text(line).contains("new before")));
    std::thread::sleep(SECS(1));
    let answer = session.pane_close(id, false, wait).unwrap();
    println!("{answer:?}");
    assert_eq!(answer, CloseAnswer::Running { command: Some("the editor, with unsaved changes in kept.txt".into()) });
    assert_eq!(session.pane_close(id, true, wait).unwrap(), CloseAnswer::Closed);
    assert_eq!(std::fs::read_to_string(home("kept.txt")).unwrap(), "before\n");
    told(&["remote", "remove", &paired.device_id.to_string()]);
}
