//! The requests of `nyx council` and of the tool `council` that NyX gives to Codex:
//! what an agent says to a Council, and what the person does from a shell.
//!
//! One such request can wait for news for as long as an agent rests, and it may bring a
//! megabyte of evidence. So the thread of the socket only sees that it is one, and the
//! rest happens in a thread of its own for each connection ([`serve`]): it reads, asks the
//! app, and holds the line until the app answers on a [`Line`]. Nothing looks again and
//! again. The client sends how long its message is and keeps its end open, so a client
//! that is gone is noticed while it waits.
//!
//! Who sent it is found here ([`Ask::from`], [`Ask::sender`]) while the sender waits, and
//! never read from the message. What it may do is decided in `crate::council`.

use std::io::{self, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use nyx_council::{Code, MAX_EVIDENCE, MAX_MESSAGE, Refusal, wire};
use serde_json::Value;

use super::agent::{From, Process};
use super::{ANSWER_WAIT, IO_TIMEOUT, MAX_PANE_REF, parse_pane_ref};

pub(super) const HEADER: &str = "nyx 1 council ";
/// Most bytes of a message: a piece of evidence, and what stands around it.
pub const MAX_BODY: usize = MAX_EVIDENCE + MAX_MESSAGE;
/// Longest first line.
const MAX_LINE: usize = 1024;
/// Most connections at the same time. Two to five agents have a few each.
const MAX_LINES: usize = 64;
/// Longest name of a thread, a model or a version.
const MAX_NAME: usize = 120;

/// By which way it came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// `nyx council VERB`, in a command of an agent or in a shell.
    Command,
    /// The server of the tool, which Codex started for one of its sessions.
    Tool,
    /// `nyx council VERB` with a verb that is for the person alone. Nothing else gets there,
    /// and no agent may be above it.
    Person,
    /// `nyx council wake`, the hook of Claude Code that waits.
    Wake,
}

impl Way {
    const ALL: [(Way, &'static str); 4] = [(Way::Command, "command"), (Way::Tool, "tool"), (Way::Person, "person"), (Way::Wake, "wake")];

    fn word(self) -> &'static str {
        Self::ALL.iter().find(|(way, _)| *way == self).map_or("", |(_, word)| word)
    }

    fn parse(word: &str) -> Option<Way> {
        Self::ALL.iter().find(|(_, known)| *known == word).map(|(way, _)| *way)
    }
}

/// What the client program says of itself, beside the message and never in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// Of Codex, the `threadId` that it puts around a call; of a command in its shell,
    /// `CODEX_THREAD_ID`, which that command could set as it likes.
    pub thread: Option<String>,
    /// The Codex in the terminal that shows the session (see `instance::agent`).
    pub shows: Option<i32>,
    pub model: Option<String>,
    pub version: Option<String>,
    /// Codex says that the call is of a subagent.
    pub helper: bool,
}

/// A request, and who sent it.
#[derive(Clone, Debug)]
pub struct Ask {
    /// The pane in which it says it runs. That only finds the way: anybody can say it.
    pub pane: Option<(u32, u64)>,
    pub way: Way,
    pub said: Said,
    pub body: Value,
    /// The process at the other end, and what started it.
    pub from: From,
    pub sender: Option<Process>,
}

/// What the app hears of a connection.
#[derive(Debug)]
pub enum Call {
    Asked(Box<Ask>, Line),
    /// The client of a parked line is gone.
    Left(u64),
}

/// Takes what is heard. False: the app is quitting.
pub type Take = Arc<dyn Fn(Call) -> bool + Send + Sync>;

/// The other end of a connection, to be answered once. Dropped without an answer, it says
/// that NyX is quitting.
#[derive(Debug)]
pub struct Line {
    pub id: u64,
    to: Option<SyncSender<Word>>,
}

#[derive(Debug)]
enum Word {
    Answer(String),
    /// It will take long: the client is watched meanwhile.
    Parked(SyncSender<Word>),
    /// The client is gone.
    Left,
    /// The app is.
    Quits,
}

impl Line {
    fn new() -> (Line, Receiver<Word>) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let (to, from) = sync_channel(8);
        (Line { id: NEXT.fetch_add(1, Ordering::Relaxed), to: Some(to) }, from)
    }

    /// Sends the answer. It is written in the thread of the connection, so a client that
    /// does not read holds nobody up.
    pub fn answer(mut self, answer: &Value) {
        if let Some(to) = self.to.take() {
            let _ = to.try_send(Word::Answer(answer.to_string()));
        }
    }

    /// The answer comes when there is news.
    pub fn park(&self) {
        if let Some(to) = &self.to {
            let _ = to.try_send(Word::Parked(to.clone()));
        }
    }

    /// One without a client, and what is answered on it.
    #[cfg(test)]
    pub fn of_test() -> (Line, impl Fn() -> Option<Value>) {
        let (line, from) = Line::new();
        let answer = move || {
            from.try_iter().find_map(|word| match word {
                Word::Answer(text) => serde_json::from_str(&text).ok(),
                _ => None,
            })
        };
        (line, answer)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        if let Some(to) = self.to.take() {
            let _ = to.try_send(Word::Quits);
        }
    }
}

/// Whether what was read so far begins such a request.
pub(super) fn begins(bytes: &[u8]) -> bool {
    bytes.starts_with(HEADER.as_bytes())
}

pub fn busy() -> Value {
    Refusal::new(Code::Busy, "NyX is busy. Send the same again, with the same `op`.").json()
}

/// Answers the request that begins with `first` and goes on in `stream`, in a thread.
pub(super) fn serve(stream: UnixStream, first: Vec<u8>, take: &Take) {
    static OPEN: AtomicUsize = AtomicUsize::new(0);
    struct Count;
    impl Drop for Count {
        fn drop(&mut self) {
            OPEN.fetch_sub(1, Ordering::Relaxed);
        }
    }
    let count = Count;
    let mut stream = stream;
    if OPEN.fetch_add(1, Ordering::Relaxed) >= MAX_LINES {
        reply(&mut stream, &format!("ok\n{}", busy()));
        return;
    }
    let take = Arc::clone(take);
    let run = move || {
        let _count = count;
        let answer = talk(&mut stream, first, &take);
        reply(&mut stream, &answer);
    };
    // Dropped with what it has if there can be no thread: the client sees the end.
    let _ = thread::Builder::new().name("nyx-council-line".into()).stack_size(256 * 1024).spawn(run);
}

fn reply(stream: &mut UnixStream, answer: &str) {
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let _ = stream.write_all(answer.as_bytes());
    // Also for who watches it.
    let _ = stream.shutdown(Shutdown::Both);
}

/// What is answered, with its first line.
fn talk(stream: &mut UnixStream, first: Vec<u8>, take: &Take) -> String {
    let refused = |why: &str| format!("error {why}\n");
    let ask = match read(stream, first) {
        Ok(Ok(ask)) => ask,
        Ok(Err(refusal)) => return format!("ok\n{}", refusal.json()),
        Err(why) => return refused(&why),
    };
    let (line, words) = Line::new();
    let id = line.id;
    if !take(Call::Asked(Box::new(ask), line)) {
        return refused(super::QUITTING);
    }
    let mut word = match words.recv_timeout(ANSWER_WAIT) {
        Err(RecvTimeoutError::Timeout) => return format!("ok\n{}", busy()),
        other => other.ok(),
    };
    loop {
        match word {
            Some(Word::Answer(answer)) => return format!("ok\n{answer}"),
            Some(Word::Parked(tell)) => watch(stream, tell),
            Some(Word::Left) => {
                take(Call::Left(id));
                return String::new();
            }
            Some(Word::Quits) | None => return refused(super::QUITTING),
        }
        word = words.recv().ok();
    }
}

/// Tells when the client closes its end. That it does is all that can come from it.
fn watch(stream: &UnixStream, tell: SyncSender<Word>) {
    let Ok(mut stream) = stream.try_clone() else { return };
    let run = move || {
        let _ = stream.set_read_timeout(None);
        let mut more = [0; 64];
        loop {
            match stream.read(&mut more) {
                Ok(1..) => {}
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                _ => break,
            }
        }
        let _ = tell.try_send(Word::Left);
    };
    let _ = thread::Builder::new().name("nyx-council-gone".into()).stack_size(128 * 1024).spawn(run);
}

/// Reads the rest of a request. The inner error is one for the agent: it was a request,
/// and its message is too long or no JSON.
fn read(stream: &mut UnixStream, mut bytes: Vec<u8>) -> Result<Result<Ask, Refusal>, String> {
    let until = Instant::now() + IO_TIMEOUT;
    let mut piece = [0; 16 * 1024];
    let mut head = None;
    loop {
        if head.is_none() {
            head = match bytes.iter().position(|b| *b == b'\n') {
                Some(end) => Some((decode(&bytes[..end])?, end + 1)),
                None if bytes.len() > MAX_LINE => return Err("bad request line".into()),
                None => None,
            };
        }
        if let Some((_, length)) = head.as_ref().map(|((_, length), at)| (at, *length))
            && length > MAX_BODY
        {
            return Ok(Err(Refusal::new(Code::TooLarge, format!("A message has at most {MAX_MESSAGE} bytes, with evidence {MAX_BODY}."))));
        }
        if let Some(((ask, length), at)) = head.take_if(|((_, length), at)| bytes.len() >= *at + *length) {
            let body = match wire::read(&bytes[at..at + length]) {
                Ok(body) => body,
                Err(refusal) => return Ok(Err(refusal)),
            };
            let sender = super::pilot::sender(stream);
            return Ok(Ok(Ask { from: From::of(stream, ask.said.shows), sender: sender.and_then(Process::of), body, ..ask }));
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("timed out".into());
        }
        let _ = stream.set_read_timeout(Some(left));
        match stream.read(&mut piece) {
            Ok(0) => return Err("the request is cut off".into()),
            Ok(n) => bytes.extend_from_slice(&piece[..n]),
            Err(err) if matches!(err.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(err) => return Err(err.to_string()),
        }
    }
}

/// A name that can stand in the first line.
fn is_name(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_NAME && text.bytes().all(|b| b.is_ascii_graphic())
}

/// The first line, and how long the message behind it is.
fn decode(line: &[u8]) -> Result<(Ask, usize), String> {
    let line = line.get(HEADER.len()..).and_then(|line| std::str::from_utf8(line).ok()).ok_or("bad request line")?;
    let mut words = line.split(' ');
    let pane = match words.next().filter(|pane| pane.len() <= MAX_PANE_REF) {
        Some("-") => None,
        pane => Some(pane.and_then(parse_pane_ref).ok_or("bad pane")?),
    };
    let way = words.next().and_then(Way::parse).ok_or("bad request line")?;
    let (mut said, mut length) = (Said::default(), None);
    for word in words {
        let (key, value) = word.split_once('=').ok_or("bad request line")?;
        let number = || Some(value).filter(|n| n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse::<u64>().ok()).ok_or("bad number");
        let name = || Some(value.to_string()).filter(|name| is_name(name)).ok_or("bad name");
        match key {
            "length" => length = Some(usize::try_from(number()?).map_err(|_| "bad number")?),
            "shows" => said.shows = Some(number()?.try_into().map_err(|_| "bad process")?),
            "helper" => said.helper = number()? != 0,
            "thread" => said.thread = Some(name()?),
            "model" => said.model = Some(name()?),
            "version" => said.version = Some(name()?),
            _ => return Err("bad request line".into()),
        }
    }
    let ask = Ask { pane, way, said, body: Value::Null, from: From::default(), sender: None };
    Ok((ask, length.ok_or("no length")?))
}

/// The request with `body`, from `pane` (a `NYX_PANE` value, or nothing). What the client
/// says of itself that could not be read back is left out.
pub fn encode(pane: Option<&str>, way: Way, said: &Said, body: &Value) -> Vec<u8> {
    let body = body.to_string();
    let pane = pane.filter(|pane| parse_pane_ref(pane).is_some()).unwrap_or("-");
    let mut line = format!("{HEADER}{pane} {} length={}", way.word(), body.len());
    if let Some(shows) = said.shows {
        line.push_str(&format!(" shows={shows}"));
    }
    if said.helper {
        line.push_str(" helper=1");
    }
    for (key, name) in [("thread", &said.thread), ("model", &said.model), ("version", &said.version)] {
        if let Some(name) = name.as_ref().filter(|name| is_name(name)) {
            line.push_str(&format!(" {key}={name}"));
        }
    }
    format!("{line}\n{body}").into_bytes()
}

/// Sends `request` to the app that listens at `socket`. The answer is still to come.
pub fn send(socket: &Path, request: &[u8]) -> io::Result<UnixStream> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.write_all(request)?;
    Ok(stream)
}

/// Reads the answer that comes on `stream` within `limit`, or whenever it does.
pub fn answer(stream: &mut UnixStream, limit: Option<Duration>) -> io::Result<Value> {
    let until = limit.map(|limit| Instant::now() + limit);
    let (mut bytes, mut piece) = (Vec::new(), [0; 16 * 1024]);
    loop {
        let left = until.map(|until| until.saturating_duration_since(Instant::now()));
        if left.is_some_and(|left| left.is_zero()) {
            return Err(ErrorKind::TimedOut.into());
        }
        let _ = stream.set_read_timeout(left);
        match stream.read(&mut piece) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(&piece[..n]),
            Err(err) if matches!(err.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(err) => return Err(err),
        }
    }
    let text = String::from_utf8_lossy(&bytes);
    if let Some(body) = text.strip_prefix("ok\n") {
        return serde_json::from_str(body).map_err(|err| io::Error::new(ErrorKind::InvalidData, err));
    }
    let why = text.strip_prefix("error ").map_or("NyX ended", str::trim_end);
    Err(io::Error::new(ErrorKind::ConnectionAborted, why.to_string()))
}

#[cfg(test)]
mod tests;
