//! `nyx council wake`: the hook of Claude Code that runs at the end of each turn and goes on
//! beside it. For an agent without a seat it is over at once. For one with a seat it holds a
//! connection to NyX, and ends with 2 and a sentence when there is news: that begins a turn.
//!
//! Nothing is asked again and again: it sleeps until NyX says something, NyX ends, or the
//! agent does. An agent that ends does not end its hooks, so that is watched as well.

use std::ffi::OsString;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::time::Duration;

use serde_json::{Value, json};

use super::{DONE, reached};
use crate::instance::council::{Way, answer, encode, send};
use crate::pilot::kinds::{ancestors, kind_of_process};

pub const HELP: &str = "\
nyx council wake
  Run by a hook of Claude Code (see nyx setup claude), not by you. Without a seat in a
  Council it ends at once. With one it waits for news, if you allowed NyX to wake the
  agent, and then ends with 2, which has Claude Code go on.";

/// Claude Code goes on with what such a hook wrote to standard error.
const RINGS: i32 = 2;
/// An answer that has begun is there so soon.
const REST: Duration = Duration::from_secs(5);

/// Gives the exit status.
pub fn run(env: impl Fn(&str) -> Option<OsString>) -> i32 {
    // Outside NyX there is nobody to ask.
    let to = reached(env);
    let (Some(socket), Some(pane)) = (to.socket, to.pane) else { return DONE };
    let request = encode(Some(&pane), Way::Wake, &to.said, &json!({ "verb": "wake" }));
    // Found before the wait: one that ends meanwhile is noticed all the same.
    let above = above();
    let Ok(mut stream) = send(&socket, &request) else { return DONE };
    if !comes(&stream, &above) {
        return DONE;
    }
    match answer(&mut stream, Some(REST)).as_ref().map(sentence) {
        Ok(Some(text)) => {
            eprintln!("{text}");
            RINGS
        }
        _ => DONE,
    }
}

/// What NyX wants said, if it is anything.
fn sentence(answer: &Value) -> Option<&str> {
    answer["ring"].as_str().filter(|text| answer["ok"] == true && !text.is_empty())
}

/// What started this, and the agent above it: a shell between the two stays when the agent
/// ends.
fn above() -> Vec<i32> {
    // SAFETY: it has no conditions.
    let parent = unsafe { libc::getppid() };
    let agent = ancestors(parent).find(|pid| kind_of_process(*pid).is_some());
    let mut all = vec![parent];
    all.extend(agent.filter(|agent| *agent != parent));
    all
}

/// Sleeps until something can be read from `stream`, or it is closed. False: one of
/// `processes` ended first.
fn comes(stream: &UnixStream, processes: &[i32]) -> bool {
    let event = |ident: usize, filter: i16, flags: u32| libc::kevent { ident, filter, flags: libc::EV_ADD | libc::EV_RECEIPT, fflags: flags, data: 0, udata: std::ptr::null_mut() };
    let mut changes = vec![event(stream.as_raw_fd() as usize, libc::EVFILT_READ, 0)];
    changes.extend(processes.iter().map(|pid| event(*pid as usize, libc::EVFILT_PROC, libc::NOTE_EXIT)));
    // SAFETY: both calls get the lengths of the lists they are given, which live as long as
    // the call, and the queue is closed once, by its owner.
    unsafe {
        let queue = libc::kqueue();
        if queue < 0 {
            return false;
        }
        let queue = <std::os::fd::OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(queue);
        let mut told = changes.clone();
        let many = changes.len() as i32;
        if libc::kevent(queue.as_raw_fd(), changes.as_ptr(), many, told.as_mut_ptr(), many, std::ptr::null()) != many {
            return false;
        }
        // Each change is answered with its error: a process that is gone already has one.
        if told.iter().any(|told| told.data != 0) {
            return false;
        }
        loop {
            let mut came = event(0, 0, 0);
            match libc::kevent(queue.as_raw_fd(), std::ptr::null(), 0, &mut came, 1, std::ptr::null()) {
                1 => return came.filter == libc::EVFILT_READ,
                _ if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted => {}
                _ => return false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    use super::*;

    #[test]
    fn only_a_ring_says_something() {
        assert_eq!(sentence(&json!({ "ok": true, "ring": "NyX Council: news." })), Some("NyX Council: news."));
        for other in [json!({ "ok": true, "over": true }), json!({ "ok": false, "ring": "x" }), json!({ "ok": true, "ring": "" }), json!({})] {
            assert_eq!(sentence(&other), None, "{other}");
        }
    }

    #[test]
    fn it_sleeps_until_there_is_a_word_or_the_agent_ends() {
        let mut agent = Command::new("/bin/cat").stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let (here, mut there) = UnixStream::pair().unwrap();
        let pid = agent.id() as i32;
        let waits = std::thread::spawn(move || (comes(&here, &[pid]), here));
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waits.is_finished());
        there.write_all(b"ok").unwrap();
        let (came, here) = waits.join().unwrap();
        assert!(came);

        let (quiet, _open) = UnixStream::pair().unwrap();
        let waits = std::thread::spawn(move || comes(&quiet, &[pid]));
        std::thread::sleep(Duration::from_millis(50));
        drop(agent.stdin.take());
        agent.wait().unwrap();
        assert!(!waits.join().unwrap(), "the agent ended");
        let began = Instant::now();
        assert!(!comes(&UnixStream::pair().unwrap().0, &[pid]) && began.elapsed() < Duration::from_secs(1), "it was gone before");
        // The end of NyX is something to read: nothing.
        drop(there);
        assert!(comes(&here, &[]));
    }

    #[test]
    fn outside_nyx_it_ends_at_once() {
        assert_eq!(run(|_| None), DONE);
        assert_eq!(run(|name| (name == "NYX_PANE").then(|| "1:2".into())), DONE);
        let gone = |name: &str| Some(OsString::from(if name == "NYX_PANE" { "1:2" } else { "/tmp/nyx-no-such.sock" }));
        assert_eq!(run(|name| if name.starts_with("NYX") { gone(name) } else { None }), DONE);
    }
}
