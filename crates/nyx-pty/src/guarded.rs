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
//!
//! A reader that reads nothing for a while gets no more either, and what it left
//! is taken back: whoever wrote it is not kept waiting.
//!
//! What a person typed after it, before that was known, goes with it. It was typed
//! for a prompt that has all of this in it: a Return would send a part of it, or
//! what was there before.
//!
//! A reader that got only a part may wait for the end of it, as of a pasted
//! text, and take all that is typed later for more of that. So once it has the
//! terminal again, and takes such input again, it gets the end, before anything
//! else: it alone, and only while it is the same program. That end stays until
//! it is read, however long that takes.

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
    /// It read nothing for a while. What it had not read was taken back.
    Unread,
}

/// Tells what became of it, once that is known.
#[derive(Clone, Debug)]
pub struct Sent(Arc<OnceLock<(Fate, bool)>>);

impl Sent {
    pub fn fate(&self) -> Option<Fate> {
        self.0.get().map(|&(fate, _)| fate)
    }

    /// Whether that process, which still runs, has read some of it all the same,
    /// though it is not known to have it all.
    pub fn is_there_in_part(&self) -> bool {
        self.0.get().is_some_and(|&(_, part)| part)
    }
}

/// Says what became of it, once. Dropped before that is known, the terminal is
/// closed.
struct Teller {
    fate: Arc<OnceLock<(Fate, bool)>>,
    told: Option<Box<dyn FnOnce() + Send>>,
}

impl Teller {
    fn tell(&mut self, fate: Fate, part: bool) {
        if self.fate.set((fate, part)).is_ok()
            && let Some(told) = self.told.take()
        {
            told();
        }
    }
}

impl Drop for Teller {
    fn drop(&mut self) {
        self.tell(Fate::Left, false);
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
    /// What ends the input for a reader that got the start of it and no more.
    end: Cow<'static, [u8]>,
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
        end: Cow<'static, [u8]>,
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
                end,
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

    /// Whether the reader, which has the start of its input and not the end,
    /// has the terminal again and takes such input again. It is asked when
    /// something was printed, or is about to be written (`now`).
    pub fn is_back(&mut self, shared: &Shared, fd: i32, now: bool) -> bool {
        let (from, to) = (self.heard, shared.ring.produced());
        if from >= to && !now {
            return false;
        }
        self.heard = to;
        (self.takes)(&shared.ring.written_since(from))
            && self.reader.reads(fd)
            && !sys::hands_over_lines(fd)
    }

    /// It gets nothing, for this reason.
    pub fn refuse(mut self, fate: Fate) {
        self.teller.tell(fate, false);
    }

    /// The end of the reader, or that it became another program.
    fn watch(&self, flags: u16) -> Kevent {
        kevent(
            self.reader.pid as usize,
            libc::EVFILT_PROC,
            flags,
            libc::NOTE_EXIT | libc::NOTE_EXEC,
            0,
        )
    }

    /// Whether `event` is that.
    pub fn is_left(&self, event: &Kevent) -> bool {
        event.filter == libc::EVFILT_PROC && event.ident == self.reader.pid as usize
    }
}

/// How long a reader may read nothing, at first or in the middle. Then it gets no
/// more, so that whoever wrote it can do something else with it.
const PATIENCE: Duration = Duration::from_secs(2);
/// How long until the first look at one that is reading. Each time it read
/// nothing the next is twice as far, and that so often at most: 64 ms, and a
/// second for one that has only an end to read.
const SOON: Duration = Duration::from_micros(250);
const LATER: u32 = 8;
const LATER_FOR_END: u32 = 12;

/// Input for one process on its way: the I/O thread has it from the first
/// piece until the last is read.
pub(crate) struct Flight {
    bytes: Cow<'static, [u8]>,
    guard: Guard,
    written: usize,
    /// How much other input was written after it, before it was read, and what
    /// of that nobody typed.
    after: usize,
    answers: Vec<u8>,
    /// What waited in the terminal at the last look, with what was written since,
    /// and how many looks ago that changed.
    waits: usize,
    looks: u32,
    /// When the reader was seen to read last, or when this began.
    moved: Instant,
    /// It is only the end of what was broken off before.
    ends: bool,
    /// It was broken off, and the reader waits for the end.
    open: bool,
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
            written: 0,
            after: 0,
            answers: Vec::new(),
            waits: 0,
            looks: 0,
            moved: Instant::now(),
            ends: false,
            open: false,
        };
        // One that is gone already is seen to be, at the first look.
        let _ = shared.kq.apply(&[flight
            .guard
            .watch(libc::EV_ADD | libc::EV_ONESHOT | libc::EV_RECEIPT)]);
        flight
    }

    /// The end of what was broken off for the reader of `guard`.
    pub fn end_of(shared: &Shared, guard: Guard) -> Self {
        shared.input_comes(guard.end.len());
        Self {
            ends: true,
            ..Self::new(shared, guard.end.clone(), guard)
        }
    }

    /// Once it is over: who still waits for the end of it.
    pub fn open(self) -> Option<Guard> {
        self.open.then_some(self.guard)
    }

    pub fn is_left(&self, event: &Kevent) -> bool {
        self.guard.is_left(event)
    }

    /// All of it was written, though it may not be read yet.
    pub fn is_written(&self) -> bool {
        self.written == self.bytes.len()
    }

    pub fn other_input(&mut self, bytes: &[u8], typed: bool) {
        if !typed {
            self.answers.extend_from_slice(bytes);
        }
        self.after += bytes.len();
        self.waits += bytes.len();
    }

    /// It is an end that the reader does not come to: nor would it to what is
    /// next.
    pub fn is_stuck(&self) -> bool {
        self.ends && self.moved.elapsed() >= PATIENCE
    }

    /// Writes what the terminal takes of it, as long as its reader is there.
    /// When to look again; `None` once it is known what became of it. Clears
    /// `can_write` when the terminal is full.
    pub fn go_on(&mut self, shared: &Shared, fd: i32, can_write: &mut bool) -> Option<Duration> {
        loop {
            // In this order: a reader that is there after all was read has
            // read it.
            let unread = sys::unread(fd);
            // Of lines the terminal only counts whole ones.
            if unread != self.waits && !sys::hands_over_lines(fd) {
                if unread < self.waits {
                    self.moved = Instant::now();
                }
                (self.waits, self.looks) = (unread, 0);
            }
            if let Some(fate) = self.fate(shared, fd, unread) {
                // To tell that takes a while. One that read meanwhile does read.
                if fate == Fate::Unread && sys::unread(fd) < unread {
                    continue;
                }
                self.end(shared, fd, can_write, fate);
                return None;
            }
            let rest = &self.bytes[self.written..];
            // What was typed before it is read first: what waits in the
            // terminal is then this and nothing else. And so is a line, before
            // the break that would end it. What only ends a text waits for
            // nothing, and holds nothing up.
            if !*can_write
                || rest.is_empty()
                || (unread > 0 && !self.ends && (self.written == 0 || is_break(rest[0])))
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
            (self.waits, self.looks) = (self.waits + n as usize, 0);
            shared.input_went(n as usize);
        }
        let most = if self.ends { LATER_FOR_END } else { LATER };
        let wait = SOON * (1 << self.looks.min(most));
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
        } else if self.is_written() && unread <= self.after {
            Some(Fate::Read)
        } else if !self.ends && self.moved.elapsed() >= PATIENCE {
            Some(Fate::Unread)
        } else {
            None
        }
    }

    fn end(&mut self, shared: &Shared, fd: i32, can_write: &mut bool, fate: Fate) {
        let Reader { pid, started, .. } = self.guard.reader;
        let stays = procinfo::runs(pid, started);
        self.finish(shared, fd, can_write, fate, stays);
    }

    /// It is over. What waits in the terminal goes with it, when some of that
    /// is of this, and so does what was typed after it. What the terminal answered
    /// meanwhile comes again if the same program is to read it. `stays`: that
    /// program still runs.
    fn finish(&mut self, shared: &Shared, fd: i32, can_write: &mut bool, fate: Fate, stays: bool) {
        let mut part = false;
        if fate != Fate::Read {
            // Before anything else: another program may be about to read. It may
            // have read since the last look, but who did is known only of one that
            // still has the terminal.
            if fate != Fate::Left && !sys::hands_over_lines(fd) {
                self.waits = self.waits.min(sys::unread(fd));
            }
            if self.written > 0 {
                sys::discard_unread(fd);
                // The system does not say that there is room now.
                *can_write = true;
            }
            // What it did not read is the last of what was written.
            let got = (self.written + self.after)
                .saturating_sub(self.waits)
                .min(self.written);
            part = stays && got > 0;
            let waits_for_end = if self.ends {
                got == 0
            } else {
                got > 0 && got < self.bytes.len()
            };
            self.open = stays && waits_for_end && !self.guard.end.is_empty();
            shared.input_went(self.bytes.len() - self.written);
            // Who typed after an end knew what became of the rest.
            if !self.ends {
                shared.drop_typed();
            }
            if fate == Fate::Unread {
                shared.put_back(std::mem::take(&mut self.answers));
            }
        }
        // As long as it waits for the end, it is to be that program.
        if !self.open {
            let _ = shared.kq.apply(&[self.guard.watch(libc::EV_DELETE)]);
        }
        self.guard.teller.tell(fate, part);
    }

    /// The reader ended or became another program: nobody waits for the rest.
    pub fn left(&mut self, shared: &Shared, fd: i32, can_write: &mut bool) {
        self.finish(shared, fd, can_write, Fate::Left, false);
    }
}
