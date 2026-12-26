//! Where the editor is asked for text: a socket in a directory that only its
//! user can enter. A question is a line, with the key the editor told on its
//! terminal; the answer is a line and, after it, the text.

use std::io::{self, Read, Write};
use std::ops::Range;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::pins;
use crate::editor::Editor;

/// Where an editor is asked, and as whom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Door {
    pub key: String,
    path: PathBuf,
}

/// What is asked for: some of the text in its state `rev`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Take {
    pub rev: u64,
    pub what: What,
    pub most: Most,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// A line, from 0.
    Line(usize),
    /// These chars. Of more than may be had it is what is around line `near`.
    Chars { chars: Range<usize>, near: usize },
}

/// The most that is given out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Most {
    pub lines: usize,
    pub chars: usize,
}

/// What came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Got {
    Taken(Taken),
    /// The text is not in the state that was asked about any more.
    Moved,
    /// There is no text there.
    Nothing,
}

/// Some of the text, as the editor has it, and what it is.
#[derive(Clone, PartialEq, Eq)]
pub struct Taken {
    /// It is followed under this number (see `View::pins`), first in what is
    /// told as number `seq`.
    pub pin: u64,
    pub seq: u64,
    pub rev: u64,
    pub chars: Range<usize>,
    /// The first line and the last, from 0.
    pub lines: (usize, usize),
    pub unsaved: bool,
    /// It is not all that was asked for.
    pub cut: bool,
    /// The file, from the root of the disk.
    pub file: PathBuf,
    pub text: String,
}

/// Not its text: that is in no log.
impl std::fmt::Debug for Taken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Taken({}: lines {:?}, {} bytes)", self.pin, self.lines, self.text.len())
    }
}

/// Longest question, and longest line of an answer with the path after it.
const ASK_MAX: usize = 512;
const HEAD_MAX: usize = 8 * 1024;
/// How long the editor waits for the words of who came to its door, and for
/// them to take the answer. It draws nothing meanwhile.
const HEAR: Duration = Duration::from_millis(50);
const SAY: Duration = Duration::from_millis(200);

/// NyX's side.
impl Door {
    pub(super) fn encode(&self) -> String {
        format!("{} {}", self.key, self.path.display())
    }

    pub fn parse(told: &str) -> Option<Door> {
        let (key, path) = told.split_once(' ')?;
        let path = PathBuf::from(path);
        let hex = key.len() == 16 && key.bytes().all(|b| b.is_ascii_hexdigit());
        (hex && path.is_absolute()).then(|| Door { key: key.into(), path })
    }

    /// The socket, in a directory of its own.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Asks for text, and which process answered. It takes as long as the
    /// editor needs for it, `patience` at most: not for a thread that draws.
    pub fn take(&self, take: &Take, patience: Duration) -> io::Result<(Got, i32)> {
        let what = match &take.what {
            What::Line(line) => format!("line {line} 0 0"),
            What::Chars { chars, near } => format!("chars {} {} {near}", chars.start, chars.end),
        };
        let most = take.most;
        let (mut stream, pid) = self.ask(&format!("take {} {what} {} {}", take.rev, most.lines, most.chars), patience)?;
        let (by, mut answer) = (Instant::now() + patience, Vec::new());
        let limit = HEAD_MAX + 4 * most.chars;
        let mut buf = [0u8; 8192];
        loop {
            if answer.len() > limit || !comes(&stream, by) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            match stream.read(&mut buf)? {
                0 => break,
                n => answer.extend_from_slice(&buf[..n]),
            }
        }
        let got = Got::parse(&answer).ok_or(io::ErrorKind::InvalidData)?;
        Ok((got, pid))
    }

    /// Says that a pin is needed no more.
    pub fn drop_pin(&self, pin: u64, patience: Duration) -> io::Result<()> {
        self.ask(&format!("drop {pin}"), patience).map(drop)
    }

    /// The answer to `words`, to be read, and the process it is from. Who
    /// that is can be asked only while it is there: not once it has answered.
    fn ask(&self, words: &str, patience: Duration) -> io::Result<(UnixStream, i32)> {
        let mut stream = UnixStream::connect(&self.path)?;
        let pid = peer(&stream)?;
        stream.set_write_timeout(Some(patience))?;
        stream.write_all(format!("{} {words}\n", self.key).as_bytes())?;
        Ok((stream, pid))
    }
}

/// Waits for more, or the end, until `by`. (A socket whose other end is gone
/// takes no timeout here, while what that wrote is still to be read.)
fn comes(stream: &UnixStream, by: Instant) -> bool {
    let left = by.saturating_duration_since(Instant::now()).as_millis() as i32;
    let mut fd = libc::pollfd { fd: stream.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one descriptor, open for as long as `stream` is held.
    unsafe { libc::poll(&raw mut fd, 1, left) > 0 }
}

/// The process at the other end.
fn peer(stream: &UnixStream) -> io::Result<i32> {
    let mut pid: libc::pid_t = 0;
    let mut size = size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: writes the number to `pid`, which is as large as told.
    let done = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &raw mut size) };
    if done == 0 && pid > 0 { Ok(pid) } else { Err(io::ErrorKind::NotFound.into()) }
}

impl Got {
    fn encode(&self) -> Vec<u8> {
        let taken = match self {
            Got::Taken(taken) => taken,
            Got::Moved => return b"moved\n".into(),
            Got::Nothing => return b"nothing\n".into(),
        };
        let Taken { pin, seq, rev, chars, lines, unsaved, cut, file, text } = taken;
        let (path, flags) = (file.as_os_str().as_bytes(), (u8::from(*unsaved), u8::from(*cut)));
        let head = format!("taken {pin} {seq} {rev} {} {} {} {} {} {} {}\n", chars.start, chars.end, lines.0, lines.1, flags.0, flags.1, path.len());
        [head.as_bytes(), path, text.as_bytes()].concat()
    }

    fn parse(answer: &[u8]) -> Option<Got> {
        let end = answer.iter().position(|&b| b == b'\n')?;
        let (head, rest) = (std::str::from_utf8(&answer[..end]).ok()?, &answer[end + 1..]);
        let Some(numbers) = head.strip_prefix("taken ") else {
            return match head {
                "moved" => Some(Got::Moved),
                "nothing" => Some(Got::Nothing),
                _ => None,
            };
        };
        let numbers: Vec<u64> = numbers.split(' ').map(|n| n.parse().ok()).collect::<Option<_>>()?;
        let [pin, seq, rev, start, end, first, last, unsaved, cut, path] = numbers.try_into().ok()?;
        let (path, text) = rest.split_at_checked(path as usize)?;
        let text = std::str::from_utf8(text).ok()?;
        // All of it came.
        if text.chars().count() as u64 != end.checked_sub(start)? {
            return None;
        }
        Some(Got::Taken(Taken {
            pin,
            seq,
            rev,
            chars: start as usize..end as usize,
            lines: (first as usize, last as usize),
            unsaved: unsaved == 1,
            cut: cut == 1,
            file: PathBuf::from(std::ffi::OsString::from_vec(path.into())),
            text: text.into(),
        }))
    }
}

/// The editor's side: the socket, for as long as the editor runs. One that is
/// killed leaves it, empty, where the system clears it away.
pub(super) struct Listener {
    door: Door,
    dir: PathBuf,
    socket: UnixListener,
}

impl Listener {
    pub(super) fn open(key: &str) -> Option<Listener> {
        // A socket's path has room for about 100 bytes: where that of the
        // person's own temporary files is longer, the common one does.
        [std::env::temp_dir(), "/tmp".into()].iter().find_map(|at| Listener::open_in(at, key).ok())
    }

    pub(super) fn open_in(at: &Path, key: &str) -> io::Result<Listener> {
        let mut dir = at.join("nyx-edit.XXXXXX").into_os_string().into_vec();
        dir.push(0);
        // SAFETY: the template ends with a zero, and its letters are written
        // over in place. Nobody but this user can enter what it makes.
        if unsafe { libc::mkdtemp(dir.as_mut_ptr().cast()) }.is_null() {
            return Err(io::Error::last_os_error());
        }
        dir.pop();
        let dir = PathBuf::from(std::ffi::OsString::from_vec(dir));
        let path = dir.join("ask");
        let socket = UnixListener::bind(&path).and_then(|socket| socket.set_nonblocking(true).map(|()| socket));
        match socket {
            Ok(socket) => Ok(Listener { door: Door { key: key.into(), path }, dir, socket }),
            Err(err) => {
                let _ = std::fs::remove_dir_all(&dir);
                Err(err)
            }
        }
    }

    pub(super) fn door(&self) -> &Door {
        &self.door
    }

    pub(super) fn fd(&self) -> RawFd {
        self.socket.as_raw_fd()
    }

    /// Answers who came to the door; whether something about the pins is
    /// another now.
    pub(super) fn serve(&mut self, ed: &mut Editor, seq: u64) -> bool {
        let mut changed = false;
        while let Ok((stream, _)) = self.socket.accept() {
            changed |= self.answer(stream, ed, seq).unwrap_or(false);
        }
        changed
    }

    fn answer(&self, mut stream: UnixStream, ed: &mut Editor, seq: u64) -> io::Result<bool> {
        let on: libc::c_int = 1;
        // SAFETY: reads `on`, which is as large as told.
        unsafe { libc::setsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_NOSIGPIPE, (&raw const on).cast(), size_of_val(&on) as libc::socklen_t) };
        stream.set_nonblocking(false)?;
        let by = Instant::now() + HEAR;
        let (mut words, mut buf) = (Vec::new(), [0u8; ASK_MAX]);
        while words.last() != Some(&b'\n') {
            if words.len() >= ASK_MAX || !comes(&stream, by) {
                return Ok(false);
            }
            match stream.read(&mut buf)? {
                0 => return Ok(false),
                n => words.extend_from_slice(&buf[..n]),
            }
        }
        let words = std::str::from_utf8(&words).unwrap_or_default();
        // Who does not know the key is not NyX, and is told nothing.
        match words.trim_end().split_once(' ').filter(|(key, _)| *key == self.door.key).and_then(|(_, words)| Ask::parse(words)) {
            Some(Ask::Take(take)) => {
                let got = pins::take(ed, &take, seq);
                let taken = matches!(got, Got::Taken(_));
                stream.set_write_timeout(Some(SAY))?;
                stream.write_all(&got.encode())?;
                Ok(taken)
            }
            Some(Ask::Drop(pin)) => {
                ed.pins.drop(pin);
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.door.path);
        let _ = std::fs::remove_dir(&self.dir);
    }
}

enum Ask {
    Take(Take),
    Drop(u64),
}

impl Ask {
    fn parse(words: &str) -> Option<Ask> {
        let words: Vec<&str> = words.split(' ').collect();
        let n = |at: usize| words.get(at)?.parse::<usize>().ok();
        match (words[0], words.len()) {
            ("drop", 2) => Some(Ask::Drop(n(1)? as u64)),
            ("take", 8) => {
                let what = match words[2] {
                    "line" => What::Line(n(3)?),
                    "chars" => What::Chars { chars: n(3)?..n(4)?, near: n(5)? },
                    _ => return None,
                };
                Some(Ask::Take(Take { rev: n(1)? as u64, what, most: Most { lines: n(6)?, chars: n(7)? } }))
            }
            _ => None,
        }
    }
}
