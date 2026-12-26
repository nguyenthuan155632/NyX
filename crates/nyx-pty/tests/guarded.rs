//! Input for one process: who reads it on a real terminal, and who does not.
//! The process is a stand-in that a shell started, as an agent is, and what
//! reads after it writes every line it gets to a file.

#![cfg(target_os = "macos")]

mod common;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::*;
use nyx_pty::{Command, Fate, Reader, Sent};

const PATIENCE: Duration = Duration::from_secs(10);

fn wait(what: &str, done: impl Fn() -> bool) {
    let by = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < by, "it took too long: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// An interactive shell in a folder of its own.
struct Shell {
    session: Session,
    dir: PathBuf,
}

impl Shell {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = scratch_dir().join(format!("{name}-{}", NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let mut command = Command::new("/bin/sh");
        command
            .arg("-i")
            .cwd(&dir)
            .env("HOME", &dir)
            .env("PS1", "$ ")
            .env("HISTFILE", "/dev/null")
            .env_remove("ENV");
        let shell = Self {
            session: start(&command),
            dir,
        };
        assert!(shell.session.wait_for("$", PATIENCE));
        shell
    }

    /// Runs `line`, and gives the job it has in the foreground then, once that
    /// is `program`.
    fn run(&self, line: &str, program: &str) -> Reader {
        let pty = self.session.pty();
        pty.write(format!("stty raw -echo; {line}\r").into_bytes())
            .unwrap();
        let runs = |p: &u32| {
            *p != pty.shell_pid()
                && nyx_pty::group_pids(*p as i32)
                    .into_iter()
                    .any(|p| nyx_pty::process_name(p).as_deref() == Some(program))
        };
        let now = || pty.foreground_pgrp().filter(runs);
        wait(line, || now().is_some());
        let pid = now().unwrap() as i32;
        Reader {
            group: pid,
            pid,
            started: nyx_pty::process_started(pid).unwrap(),
        }
    }

    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap_or_default()
    }

    /// Writes `text` for `reader`, and gives what became of it.
    fn send(&self, reader: Reader, text: &str) -> Fate {
        let (tx, told) = mpsc::channel();
        let sent = self.give(reader, text, move || tx.send(()).unwrap());
        told.recv_timeout(PATIENCE)
            .expect("nobody told what became of it");
        sent.fate().unwrap()
    }

    fn give(&self, reader: Reader, text: &str, told: impl FnOnce() + Send + 'static) -> Sent {
        let _held = self.session.term.lock();
        self.give_held(reader, text, told)
    }

    /// The same for one that has the lock of the sink.
    fn give_held(&self, reader: Reader, text: &str, told: impl FnOnce() + Send + 'static) -> Sent {
        let mut marks = true;
        let takes = move |printed: &[u8]| {
            let last = |mode: &[u8]| printed.windows(8).rposition(|w| w == mode);
            let (on, off) = (last(b"\x1b[?2004h"), last(b"\x1b[?2004l"));
            if on != off {
                marks = on > off;
            }
            marks
        };
        self.session
            .pty()
            .write_to(
                reader,
                text.as_bytes().to_vec(),
                END.as_bytes(),
                takes,
                told,
            )
            .unwrap()
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What ends a pasted text.
const END: &str = "\x1b[201~";

/// A draft of many lines, more than a terminal holds.
fn long() -> String {
    let lines: String = (0..400).map(|n| format!("> line {n} of it\n")).collect();
    format!("\x1b[200~{lines}\x1b[201~")
}

#[test]
fn a_reader_that_stays_gets_all_of_it_in_its_place() {
    let shell = Shell::new("stays");
    let reader = shell.run("cat > got", "cat");
    let pty = shell.session.pty();
    pty.write(&b"before "[..]).unwrap();
    let sent = shell.give(reader, &long(), || ());
    let next = shell.give(reader, "next", || ());
    pty.write(&b" after"[..]).unwrap();
    let whole = format!("before {}next after", long());
    wait("all of it", || shell.file("got") == whole);
    wait("that it is told", || next.fate().is_some());
    assert_eq!(
        (sent.fate(), next.fate()),
        (Some(Fate::Read), Some(Fate::Read))
    );
    assert_eq!(pty.writer().pending(), 0);
}

/// What a shell does once its job is over: it reads on itself, without a
/// prompt in between.
const READS_ON: &str = "while read -r l; do echo \"$l\" >> rest; done";

/// What the shell of `shell` has on its line once its job is over, where it is
/// typed something. It got no whole line, and ran nothing.
fn left_over(shell: &Shell) -> String {
    let pty = shell.session.pty();
    assert_eq!(pty.writer().pending(), 0);
    pty.write(&b"<typed>\n"[..]).unwrap();
    wait("what is typed", || {
        shell.file("rest").ends_with("<typed>\n")
    });
    let rest = shell.file("rest");
    let line = rest
        .trim_start_matches('\n')
        .strip_suffix("<typed>\n")
        .unwrap();
    assert!(!line.contains('\n'), "it ran {line:?}");
    line.into()
}

#[test]
fn a_reader_that_ends_in_the_middle_leaves_no_line_to_its_shell() {
    let mut faster = Vec::new();
    for _ in 0..iterations() {
        let shell = Shell::new("ends");
        let reader = shell.run(
            &format!("dd bs=1 count=2000 of=got 2>/dev/null; {READS_ON}"),
            "dd",
        );
        assert_eq!(shell.send(reader, &long()), Fate::Left);
        assert_eq!(shell.file("got"), long()[..2000]);
        faster.extend(Some(left_over(&shell)).filter(|line| !line.is_empty()));
    }
    eprintln!(
        "of {} shells, {} got the start of a line: {faster:?}",
        iterations(),
        faster.len()
    );
}

#[test]
fn a_reader_that_is_killed_leaves_nothing_either() {
    // More than the terminal holds, and less: that is all written at once.
    for text in [long(), "\x1b[200~one\nrm -rf x\n\x1b[201~".to_string()] {
        for _ in 0..iterations() {
            let shell = Shell::new("killed");
            let reader = shell.run(&format!("sleep 600; {READS_ON}"), "sleep");
            let sent = shell.give(reader, &text, || ());
            let pending = shell.session.pty().writer();
            wait("the first piece", || pending.pending() < text.len());
            assert_eq!(sent.fate(), None);
            kill(reader);
            wait("what became of it", || sent.fate().is_some());
            assert_eq!(sent.fate(), Some(Fate::Left));
            left_over(&shell);
        }
    }
}

#[test]
fn a_reader_that_is_stopped_or_was_never_there_gets_nothing_more() {
    let shell = Shell::new("stopped");
    let reader = shell.run("sleep 600", "sleep");
    let sent = shell.give(reader, &long(), || ());
    let pending = shell.session.pty().writer();
    wait("the first piece", || pending.pending() < long().len());
    // SAFETY: the job of this test's own shell.
    unsafe { libc::kill(reader.pid, libc::SIGSTOP) };
    wait("what became of it", || sent.fate().is_some());
    assert_eq!((sent.fate(), pending.pending()), (Some(Fate::Left), 0));
    // Its shell has the terminal again. What it runs now is not that job, and
    // neither is one that had its number before.
    let next = shell.run(&format!("cat > got; {READS_ON}"), "cat");
    assert_eq!(shell.send(reader, "text"), Fate::Left);
    assert_eq!(
        shell.send(
            Reader {
                started: (1, 1),
                ..next
            },
            "text"
        ),
        Fate::Left
    );
    assert_eq!(
        shell.send(
            Reader {
                group: next.group + 1,
                ..next
            },
            "text"
        ),
        Fate::Left
    );
    assert_eq!(shell.send(next, "for it"), Fate::Read);
    wait("what it got", || shell.file("got") == "for it");
    kill(reader);
}

/// A program that reads `count` bytes to `got`, waits for the file `go`, says
/// that it takes no more, and stays.
fn declines(shell: &Shell, count: usize) -> Reader {
    let script = format!(
        "dd bs=1 count={count} of=got 2>/dev/null; until [ -e go ]; do sleep 0.01; done; printf 'bye\\033[?2004l'; sleep 600"
    );
    std::fs::write(shell.dir.join("leaves"), script).unwrap();
    shell.run(
        &format!("sh ./leaves; {READS_ON}"),
        if count == 0 { "sleep" } else { "dd" },
    )
}

fn kill(reader: Reader) {
    // SAFETY: the job of a test's own shell, with all it started.
    unsafe { libc::killpg(reader.group, libc::SIGKILL) };
}

#[test]
fn a_reader_that_says_so_in_the_middle_gets_no_more() {
    let shell = Shell::new("declines");
    let reader = declines(&shell, 1500);
    let sent = shell.give(reader, &long(), || ());
    wait("its part", || shell.file("got").len() == 1500);
    assert_eq!(sent.fate(), None);
    std::fs::write(shell.dir.join("go"), "").unwrap();
    wait("what became of it", || sent.fate().is_some());
    assert_eq!(sent.fate(), Some(Fate::Declined));
    kill(reader);
    assert_eq!(left_over(&shell), "");
}

/// A program that reads `count` bytes of a draft to `got`, says that it takes no
/// more once there is the file `go`, and does `then` once there is `on`. The
/// draft is broken off by then.
fn breaks_off(shell: &Shell, count: usize, then: &str) -> Reader {
    let until = |file: &str| format!("until [ -e {file} ]; do sleep 0.01; done");
    let script = format!(
        "dd bs=1 count={count} of=got 2>/dev/null; {}; printf '\\033[?2004l'; {}; {then}",
        until("go"),
        until("on")
    );
    std::fs::write(shell.dir.join("breaks"), script).unwrap();
    let reader = shell.run(
        &format!("sh ./breaks; {READS_ON}"),
        if count == 0 { "sleep" } else { "dd" },
    );
    let sent = shell.give(reader, &long(), || ());
    let pending = shell.session.pty().writer();
    wait("the first piece", || pending.pending() < long().len());
    wait("its part", || shell.file("got").len() == count);
    std::fs::write(shell.dir.join("go"), "").unwrap();
    wait("what became of it", || sent.fate().is_some());
    assert_eq!((sent.fate(), pending.pending()), (Some(Fate::Declined), 0));
    reader
}

/// It takes such input again, and keeps what it gets.
const BACK: &str = "printf '\\033[?2004h'; cat > kept";

#[test]
fn a_reader_with_a_part_gets_the_end_of_it_before_anything_else() {
    let shell = Shell::new("back");
    let reader = breaks_off(&shell, 1500, BACK);
    std::fs::write(shell.dir.join("on"), "").unwrap();
    wait("the end", || shell.file("kept") == END);
    shell.session.pty().write(&b"typed"[..]).unwrap();
    wait("what is typed", || {
        shell.file("kept") == format!("{END}typed")
    });
    // It came once, and what it takes from now on is whole.
    assert_eq!(shell.send(reader, "next"), Fate::Read);
    wait("the next one", || {
        shell.file("kept") == format!("{END}typednext")
    });
    assert_eq!(shell.session.pty().writer().pending(), 0);
    kill(reader);
    assert_eq!(left_over(&shell), "");
}

/// Nobody is told by a word of it that it has the terminal again, and what comes
/// next is another draft.
#[test]
fn another_draft_comes_after_the_end_of_the_one_before() {
    let shell = Shell::new("another");
    let reader = breaks_off(&shell, 1500, BACK);
    let held = shell.session.term.lock();
    std::fs::write(shell.dir.join("on"), "").unwrap();
    wait("what it prints", || shell.session.pty().buffered() >= 8);
    let sent = shell.give_held(reader, &long(), || ());
    drop(held);
    wait("both", || shell.file("kept") == format!("{END}{}", long()));
    wait("that it is told", || sent.fate().is_some());
    assert_eq!(sent.fate(), Some(Fate::Read));
    kill(reader);
    assert_eq!(left_over(&shell), "");
}

#[test]
fn a_reader_that_got_nothing_gets_no_end() {
    let shell = Shell::new("nothing");
    let reader = breaks_off(&shell, 0, BACK);
    std::fs::write(shell.dir.join("on"), "").unwrap();
    assert!(shell.session.wait_for("\x1b[?2004h", PATIENCE));
    shell.session.pty().write(&b"typed"[..]).unwrap();
    wait("what is typed", || shell.file("kept") == "typed");
    kill(reader);
}

#[test]
fn the_end_is_for_nobody_but_that_reader() {
    // It ends: its shell reads next.
    let shell = Shell::new("gone");
    let reader = breaks_off(&shell, 1500, "exit");
    std::fs::write(shell.dir.join("on"), "").unwrap();
    wait("its end", || shell.session.pty().shell_in_foreground());
    assert_eq!(left_over(&shell), "");
    kill(reader);
    // It becomes another program, with the number and the time it had.
    let shell = Shell::new("other");
    let other = "exec sh -c \"printf '\\033[?2004h'; exec cat > kept\"";
    let reader = breaks_off(&shell, 1500, other);
    std::fs::write(shell.dir.join("on"), "").unwrap();
    assert!(shell.session.wait_for("\x1b[?2004h", PATIENCE));
    shell.session.pty().write(&b"typed"[..]).unwrap();
    wait("what is typed", || shell.file("kept") == "typed");
    assert_eq!(nyx_pty::process_started(reader.pid), Some(reader.started));
    kill(reader);
}

/// It is stopped in the middle, and its shell is used meanwhile.
#[test]
fn a_reader_that_was_stopped_gets_the_end_when_it_goes_on() {
    let shell = Shell::new("goes-on");
    let script = format!(
        "dd bs=1 count=1500 of=got 2>/dev/null; until [ -e on ]; do sleep 0.01; done; {BACK}"
    );
    std::fs::write(shell.dir.join("waits"), script).unwrap();
    let reader = shell.run("sh ./waits", "dd");
    let sent = shell.give(reader, &long(), || ());
    wait("its part", || shell.file("got").len() == 1500);
    // SAFETY: the job of this test's own shell.
    unsafe { libc::killpg(reader.group, libc::SIGSTOP) };
    wait("what became of it", || sent.fate().is_some());
    assert_eq!(sent.fate(), Some(Fate::Left));
    let pty = shell.session.pty();
    wait("its shell", || pty.shell_in_foreground());
    pty.write(&b"printf '\\033[?2004h'; echo mine > other\r"[..])
        .unwrap();
    wait("the shell's own", || shell.file("other") == "mine\n");
    pty.write(&b"fg\r"[..]).unwrap();
    wait("that it goes on", || {
        pty.foreground_pgrp() == Some(reader.group as u32)
    });
    std::fs::write(shell.dir.join("on"), "").unwrap();
    wait("the end", || shell.file("kept") == END);
    pty.write(&b"typed"[..]).unwrap();
    wait("what is typed", || {
        shell.file("kept") == format!("{END}typed")
    });
    kill(reader);
}

#[test]
fn what_it_printed_and_nobody_was_fed_yet_counts() {
    let shell = Shell::new("unseen");
    let reader = declines(&shell, 0);
    let held = shell.session.term.lock();
    std::fs::write(shell.dir.join("go"), "").unwrap();
    wait("what it prints", || shell.session.pty().buffered() >= 11);
    assert!(!String::from_utf8_lossy(&held.data).contains("bye"));
    let sent = shell.give_held(reader, &long(), || ());
    drop(held);
    wait("what became of it", || sent.fate().is_some());
    assert_eq!(sent.fate(), Some(Fate::Declined));
    kill(reader);
    assert_eq!(left_over(&shell), "");
}

#[test]
fn a_reader_that_prints_all_the_time_gets_all_of_it() {
    let shell = Shell::new("prints");
    std::fs::write(shell.dir.join("prints"), "yes 'more output' & cat > got").unwrap();
    let reader = shell.run("sh ./prints", "cat");
    for n in 1..=5 {
        assert_eq!(shell.send(reader, &long()), Fate::Read);
        wait("all of it", || shell.file("got") == long().repeat(n));
    }
    kill(reader);
}

#[test]
fn a_terminal_that_hands_over_lines_is_not_at_a_prompt() {
    let shell = Shell::new("lines");
    let reader = shell.run("stty sane; cat > got", "cat");
    assert_eq!(shell.send(reader, "text"), Fate::Declined);
    shell.session.pty().write(&b"\n\x04"[..]).unwrap();
    wait("its end", || shell.session.pty().shell_in_foreground());
    assert_eq!(shell.file("got"), "\n");
}

#[test]
fn a_reader_that_reads_nothing_does_not_get_it_later() {
    let shell = Shell::new("deaf");
    let reader = shell.run(&format!("sleep 600; {READS_ON}"), "sleep");
    let pty = shell.session.pty();
    // What was typed before stays, and nothing is written after it.
    for typed in ["", "typed before\n"] {
        pty.write(typed.as_bytes().to_vec()).unwrap();
        assert_eq!(shell.send(reader, &long()), Fate::Unread);
        assert_eq!(pty.writer().pending(), 0);
    }
    kill(reader);
    let typed = b"<typed>\n";
    pty.write(&typed[..]).unwrap();
    wait("what is typed", || {
        shell.file("rest") == "typed before\n<typed>\n"
    });
}

/// A reader that takes 1500 bytes of a draft, and reads on to `kept` once there is
/// the file `on`.
fn stalls(shell: &Shell) -> Reader {
    let script =
        "dd bs=1 count=1500 of=got 2>/dev/null; until [ -e on ]; do sleep 0.01; done; cat > kept";
    std::fs::write(shell.dir.join("stalls"), script).unwrap();
    shell.run(&format!("sh ./stalls; {READS_ON}"), "dd")
}

#[test]
fn a_reader_that_stops_in_the_middle_does_not_hold_it_up() {
    let shell = Shell::new("stalls");
    let reader = stalls(&shell);
    let pty = shell.session.pty();
    let begun = Instant::now();
    assert_eq!(shell.send(reader, &long()), Fate::Unread);
    assert!(begun.elapsed() < Duration::from_secs(4));
    assert_eq!(shell.file("got"), long()[..1500]);
    // The next one does not wait for it either, and is not written: only the end
    // of this is there for it, and what is typed.
    // What is typed after the next one goes with that.
    let next = shell.give(reader, "next", || ());
    pty.write(&b"\r"[..]).unwrap();
    wait("what became of the next one", || next.fate().is_some());
    assert_eq!(
        (next.fate(), next.is_there_in_part()),
        (Some(Fate::Unread), false)
    );
    pty.write(&b"typed"[..]).unwrap();
    wait("what is typed", || pty.writer().pending() == 0);
    std::fs::write(shell.dir.join("on"), "").unwrap();
    wait("the end", || shell.file("kept") == format!("{END}typed"));
    assert_eq!(shell.send(reader, "next"), Fate::Read);
    wait("the next one", || {
        shell.file("kept") == format!("{END}typednext")
    });
    kill(reader);
    assert_eq!(left_over(&shell), "");
}

/// What is typed at a reader that does not read was typed after a draft that never
/// came to be: a Return would send what is there without it. What the terminal
/// answered by itself is no such thing, and a program may wait for it.
#[test]
fn what_is_typed_after_it_goes_with_it_when_it_is_taken_back() {
    const ANSWER: &str = "\x1b[1;1R";
    // All of the first is in the terminal, with what is typed after it. The second
    // waits before its line break, and what is typed behind that.
    for (text, typed) in [
        ("\x1b[200~one two\x1b[201~", "\r"),
        ("\x1b[200~one\n\x1b[201~", "typed\r"),
    ] {
        for (count, end) in [(0, ""), (4, END)] {
            let shell = Shell::new("typed-after");
            let script = format!(
                "dd bs=1 count={count} of=got 2>/dev/null; until [ -e on ]; do sleep 0.01; done; cat > kept"
            );
            std::fs::write(shell.dir.join("waits"), script).unwrap();
            let reader = shell.run("sh ./waits", if count == 0 { "sleep" } else { "dd" });
            let sent = shell.give(reader, text, || ());
            let pty = shell.session.pty();
            wait("the start", || pty.writer().pending() < text.len());
            wait("its part", || shell.file("got").len() == count);
            pty.write(typed.as_bytes().to_vec()).unwrap();
            pty.writer().write(ANSWER.as_bytes()).unwrap();
            wait("what became of it", || sent.fate().is_some());
            assert_eq!(sent.fate(), Some(Fate::Unread));
            assert_eq!(sent.is_there_in_part(), count > 0);
            pty.write(&b"later\r"[..]).unwrap();
            std::fs::write(shell.dir.join("on"), "").unwrap();
            wait("what is typed later", || {
                shell.file("kept").ends_with("later\r")
            });
            assert_eq!(shell.file("kept"), format!("{end}{ANSWER}later\r"));
            assert_eq!(pty.writer().pending(), 0);
            kill(reader);
        }
    }
}

/// The same while the draft is not all written: what is typed still waits behind
/// it then, and not in the terminal.
#[test]
fn what_is_typed_behind_a_long_one_goes_with_it_too() {
    // It reads no more, or says that it takes no more.
    for declines in [false, true] {
        let shell = Shell::new("typed-behind");
        let says = if declines {
            "until [ -e go ]; do sleep 0.01; done; printf '\\033[?2004l'; "
        } else {
            ""
        };
        let script = format!(
            "dd bs=1 count=1500 of=got 2>/dev/null; {says}until [ -e on ]; do sleep 0.01; done; {BACK}"
        );
        std::fs::write(shell.dir.join("waits"), script).unwrap();
        let reader = shell.run("sh ./waits", "dd");
        let sent = shell.give(reader, &long(), || ());
        let pty = shell.session.pty();
        wait("its part", || shell.file("got").len() == 1500);
        pty.write(&b"typed\r"[..]).unwrap();
        std::fs::write(shell.dir.join("go"), "").unwrap();
        wait("what became of it", || sent.fate().is_some());
        let why = if declines {
            Fate::Declined
        } else {
            Fate::Unread
        };
        assert_eq!((sent.fate(), sent.is_there_in_part()), (Some(why), true));
        std::fs::write(shell.dir.join("on"), "").unwrap();
        wait("the end", || !shell.file("kept").is_empty());
        pty.write(&b"later\r"[..]).unwrap();
        wait("what is typed later", || {
            shell.file("kept").ends_with("later\r")
        });
        assert_eq!(shell.file("kept"), format!("{END}later\r"));
        assert_eq!(pty.writer().pending(), 0);
        kill(reader);
    }
}

/// To tell who reads takes a while. What is read meanwhile counts: it is not taken
/// back, and the reader is not said to have nothing of it.
#[test]
fn what_is_read_while_it_is_asked_who_reads_counts() {
    let text = "\x1b[200~one two\x1b[201~";
    // How much is read then, whether it is still wanted after that, what becomes of
    // it and what the reader has of it once it reads on.
    for (count, wanted, fate, kept) in [
        (text.len(), true, Fate::Read, String::new()),
        (9, true, Fate::Unread, END.to_string()),
        (9, false, Fate::Declined, END.to_string()),
    ] {
        let shell = Shell::new("meanwhile");
        // It prints all the time, so it is asked again and again.
        let script = format!(
            "while :; do printf .; sleep 0.01; done & until [ -e now ]; do sleep 0.01; done; \
             dd bs=1 count={count} of=got 2>/dev/null; until [ -e on ]; do sleep 0.01; done; cat > kept"
        );
        std::fs::write(shell.dir.join("waits"), script).unwrap();
        let reader = shell.run("sh ./waits", "sleep");
        let (dir, begun) = (shell.dir.clone(), Instant::now());
        let mut asked = false;
        let takes = move |_: &[u8]| {
            // Shortly before it is given up, and until after that.
            if asked || begun.elapsed() < Duration::from_millis(1500) {
                return true;
            }
            asked = true;
            std::fs::write(dir.join("now"), "").unwrap();
            let got = || std::fs::read(dir.join("got")).map_or(0, |got| got.len());
            wait("what it reads meanwhile", || got() == count);
            wait("the end of its time", || {
                begun.elapsed() > Duration::from_millis(2500)
            });
            wanted
        };
        let sent = {
            let _held = shell.session.term.lock();
            shell
                .session
                .pty()
                .write_to(reader, text.as_bytes(), END.as_bytes(), takes, || ())
                .unwrap()
        };
        wait("what became of it", || sent.fate().is_some());
        assert_eq!(sent.fate(), Some(fate), "{count} {wanted}");
        assert_eq!(sent.is_there_in_part(), fate != Fate::Read);
        assert_eq!(shell.file("got"), text[..count]);
        std::fs::write(shell.dir.join("on"), "").unwrap();
        shell.session.pty().write(&b"later"[..]).unwrap();
        wait("what is typed later", || {
            shell.file("kept").ends_with("later")
        });
        assert_eq!(shell.file("kept"), format!("{kept}later"));
        kill(reader);
    }
}

/// One that is slow reads all the same, however long that takes.
#[test]
fn a_reader_that_reads_a_little_now_and_then_gets_all_of_it() {
    let shell = Shell::new("slow");
    let text = "\x1b[200~one two\x1b[201~";
    let script =
        "for n in 1 2 3; do dd bs=1 count=5 >> got 2>/dev/null; sleep 0.9; done; cat >> got";
    std::fs::write(shell.dir.join("slow"), script).unwrap();
    let reader = shell.run("sh ./slow", "dd");
    let begun = Instant::now();
    assert_eq!(shell.send(reader, text), Fate::Read);
    assert!(begun.elapsed() > Duration::from_millis(2500));
    wait("all of it", || shell.file("got") == text);
    kill(reader);
}

#[test]
fn a_terminal_that_closes_tells_too() {
    let mut shell = Shell::new("closes");
    let reader = shell.run("sleep 600", "sleep");
    let first = shell.give(reader, &long(), || ());
    let second = shell.give(reader, "next", || ());
    assert!(shell.session.close(PATIENCE));
    assert_eq!(
        (first.fate(), second.fate()),
        (Some(Fate::Left), Some(Fate::Left))
    );
}
