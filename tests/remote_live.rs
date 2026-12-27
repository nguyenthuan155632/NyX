//! A phone against a NyX that runs: pairs with it, watches its windows, opens a
//! tab, types in it and is removed. It types into the NyX it is given, so that
//! is one of its own, in a home folder of its own. Tailscale has to be on:
//!
//! ```sh
//! scripts/bundle.sh
//! export HOME=$(mktemp -d /tmp/nyx.XXXX) NYX_LIVE=$PWD/target/NyX.app/Contents/MacOS/nyx
//! "$NYX_LIVE" setup zsh; "$NYX_LIVE" --window "$HOME" &
//! cargo test -p nyx --test remote_live -- --ignored --nocapture --test-threads 1
//! ```

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nyx_remote::{Event, Kind, Pane, Paired, Request, Session, State, Workspace, pair, parse_pairing_link};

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
