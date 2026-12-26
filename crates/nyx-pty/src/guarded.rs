//! Input that is for one process and nobody else.
//!
//! What is written to a terminal waits there until a program reads it: the one
//! that has the terminal by then, whoever it was meant for. A program that
//! ends in the middle of a long paste leaves the rest of it to its shell,
//! which runs each line. So the I/O thread looks who has the terminal before
//! each piece it writes, goes on looking until the last of it was read, and
//! takes back what was not read once the reader is gone.
//!
//! The system tells of the end of a process about when it tells its shell, and
//! the shell can be the faster one: then it gets what waits in the terminal.
//! That is never more than a line break with one line after it, which has no
//! end: a break is written only once all before it was read. A shell runs
//! nothing of that by itself; it has the line where a person types.

use std::borrow::Cow;
use std::io;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::pty::Shared;
use crate::sys::{self, Kevent, kevent};
use crate::{procinfo, ring::Ring};

/// The process some input is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reader {
    /// The process group it has the terminal with.
    pub group: i32,
    pub pid: i32,
    /// When it started (see [`process_started`](crate::process_started)).
    pub started: (u64, u64),
}

impl Reader {
    /// Whether it is there, and reads what is written to the master `fd`.
    fn reads(&self, fd: i32) -> bool {
        sys::foreground(fd) == Some(self.group) && procinfo::runs(self.pid, self.started)
    }
}

/// What became of input that was for one process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// All of it was read, while that process had the terminal.
    Read,
    /// That process ended or runs something else now, or another one has the
    /// terminal. What it had not read was taken back.
    Left,
    /// It does not want it any more. What it had not read was taken back.
    Declined,
    /// It read nothing at all for a while: all of it was taken back.
    Unread,
}

/// Tells what became of it, once that is known.
#[derive(Clone, Debug)]
pub struct Sent(Arc<OnceLock<Fate>>);

impl Sent {
    pub fn fate(&self) -> Option<Fate> {
        self.0.get().copied()
    }
}

/// Says what became of it, once. Dropped before that is known, the terminal is
/// closed.
struct Teller {
    fate: Arc<OnceLock<Fate>>,
    told: Option<Box<dyn FnOnce() + Send>>,
}

impl Teller {
    fn tell(&mut self, fate: Fate) {
        if self.fate.set(fate).is_ok()
            && let Some(told) = self.told.take()
        {
            told();
        }
    }
}

impl Drop for Teller {
    fn drop(&mut self) {
        self.tell(Fate::Left);
    }
}

/// Asks whether the reader still takes it, going by what it printed.
type Takes = Box<dyn FnMut(&[u8]) -> bool + Send>;

/// Who queued input is for, and what is to be known of it.
pub(crate) struct Guard {
    reader: Reader,
    takes: Takes,
    /// The stream position up to which `takes` knows the output.
    heard: usize,
    teller: Teller,
}

/// A sequence that `takes` is to know whole may have begun before what the
/// caller has seen of the output: it gets this much from before that.
const LEAD: usize = 64;

impl Guard {
    /// `seen`: the stream position up to which the caller knows the output.
    pub fn new(
        reader: Reader,
        seen: usize,
        takes: Takes,
        told: Box<dyn FnOnce() + Send>,
    ) -> (Self, Sent) {
        let fate = Arc::new(OnceLock::new());
        let teller = Teller {
            fate: fate.clone(),
            told: Some(told),
        };
        (
            Self {
                reader,
                takes,
                heard: seen.saturating_sub(LEAD),
                teller,
            },
            Sent(fate),
        )
    }

    /// Whether the reader takes it after all it printed by now.
    fn takes(&mut self, ring: &Ring) -> bool {
        let (from, to) = (self.heard, ring.produced());
        self.heard = to;
        from >= to || (self.takes)(&ring.written_since(from))
    }
}

/// How long a reader may take to begin. Then it gets nothing, so that whoever
/// wrote it can do something else with it.
const PATIENCE: Duration = Duration::from_secs(2);
/// How long until the first look at one that is reading, and the longest
/// between two at one that takes its time.
const SOON: Duration = Duration::from_micros(250);
const LOOK: Duration = Duration::from_millis(64);

/// Input for one process on its way: the I/O thread has it from the first
/// piece until the last is read.
pub(crate) struct Flight {
    bytes: Cow<'static, [u8]>,
    guard: Guard,
    begun: Instant,
    written: usize,
    /// Other input was written after it, before it was read.
    after: bool,
    /// What waited in the terminal at the last look, and how many looks ago
    /// that changed.
    waits: usize,
    looks: u32,
}

/// Ends a line for a shell.
fn is_break(byte: u8) -> bool {
    matches!(byte, b'\n' | b'\r')
}

impl Flight {
    pub fn new(shared: &Shared, bytes: Cow<'static, [u8]>, guard: Guard) -> Self {
        let flight = Self {
            bytes,
            guard,
            begun: Instant::now(),
            written: 0,
            after: false,
            waits: 0,
            looks: 0,
        };
        // One that is gone already is seen to be, at the first look.
        let _ = shared
            .kq
            .apply(&[flight.watch(libc::EV_ADD | libc::EV_ONESHOT | libc::EV_RECEIPT)]);
        flight
    }

    /// The end of the reader, or that it became another program.
    fn watch(&self, flags: u16) -> Kevent {
        kevent(
            self.guard.reader.pid as usize,
            libc::EVFILT_PROC,
            flags,
            libc::NOTE_EXIT | libc::NOTE_EXEC,
            0,
        )
    }

    /// Whether `event` is that.
    pub fn is_left(&self, event: &Kevent) -> bool {
        event.filter == libc::EVFILT_PROC && event.ident == self.guard.reader.pid as usize
    }

    /// All of it was written, though it may not be read yet.
    pub fn is_written(&self) -> bool {
        self.written == self.bytes.len()
    }

    pub fn other_input(&mut self) {
        self.after = true;
    }

    /// Writes what the terminal takes of it, as long as its reader is there.
    /// When to look again; `None` once it is known what became of it. Clears
    /// `can_write` when the terminal is full.
    pub fn go_on(&mut self, shared: &Shared, fd: i32, can_write: &mut bool) -> Option<Duration> {
        loop {
            // In this order: a reader that is there after all was read has
            // read it.
            let unread = sys::unread(fd);
            if let Some(fate) = self.fate(shared, fd, unread) {
                self.end(shared, fd, can_write, fate);
                return None;
            }
            if unread != self.waits {
                (self.waits, self.looks) = (unread, 0);
            }
            let rest = &self.bytes[self.written..];
            // What was typed before it is read first: what waits in the
            // terminal is then this and nothing else. And so is a line, before
            // the break that would end it.
            if !*can_write
                || rest.is_empty()
                || (unread > 0 && (self.written == 0 || is_break(rest[0])))
            {
                break;
            }
            let line = rest[1..]
                .iter()
                .position(|&b| is_break(b))
                .map_or(rest.len(), |i| i + 1);
            let n = sys::write(fd, &rest[..line]);
            if n < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::WouldBlock {
                    *can_write = false;
                    break;
                }
                self.end(shared, fd, can_write, Fate::Left);
                return None;
            }
            self.written += n as usize;
            self.looks = 0;
            shared.input_went(n as usize);
        }
        let wait = LOOK.min(SOON * (1 << self.looks.min(8)));
        self.looks += 1;
        Some(wait)
    }

    /// What became of it, with `unread` bytes in the terminal.
    fn fate(&mut self, shared: &Shared, fd: i32, unread: usize) -> Option<Fate> {
        if !self.guard.reader.reads(fd) {
            Some(Fate::Left)
        } else if sys::hands_over_lines(fd) || !self.guard.takes(&shared.ring) {
            // A program that takes text as it comes has the terminal hand it
            // over so. It gives that up before it ends or runs another.
            Some(Fate::Declined)
        } else if self.is_written() && unread == 0 {
            Some(Fate::Read)
        } else if self.begun.elapsed() >= PATIENCE && unread >= self.written && !self.after {
            Some(Fate::Unread)
        } else {
            None
        }
    }

    /// It is over. What waits in the terminal goes with it, when some of that
    /// is of this: nobody can tell the two apart.
    pub fn end(&mut self, shared: &Shared, fd: i32, can_write: &mut bool, fate: Fate) {
        if fate != Fate::Read {
            if self.written > 0 {
                sys::discard_unread(fd);
                // The system does not say that there is room now.
                *can_write = true;
            }
            shared.input_went(self.bytes.len() - self.written);
        }
        let _ = shared.kq.apply(&[self.watch(libc::EV_DELETE)]);
        self.guard.teller.tell(fate);
    }
}
