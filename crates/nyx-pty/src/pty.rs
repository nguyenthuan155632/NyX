//! The running PTY: its threads, the shared state between them and the
//! handle the UI holds.
//!
//! Threads per PTY:
//!
//! * **I/O thread** — owns the master descriptor (non-blocking) and one
//!   kqueue. Reads into the ring until EAGAIN, writes queued input until
//!   EAGAIN, applies the latest resize, and sleeps in kevent otherwise. It
//!   never blocks anywhere else, so input, resize and shutdown are always
//!   served, whatever the child does.
//! * **Consumer thread** — started by `attach`. Takes filled bytes from the
//!   ring and feeds the sink in chunks under the [`TermLock`], yielding to
//!   other lockers; sends coalesced wakeups and, last, the exit event.
//!
//! Plus the process-wide reaper thread (see `reaper.rs`).

use std::borrow::Cow;
use std::collections::VecDeque;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering, fence};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::{JoinHandle, Thread};
use std::time::{Duration, Instant};

use crate::command::Command;
use crate::guarded::{Fate, Flight, Guard, Reader, Sent};
use crate::lock::TermLock;
use crate::ring::Ring;
use crate::sys::{self, Kqueue, kevent};
use crate::{procinfo, reaper, spawn};

/// Receives the child's output, in order, in pieces of any size (a UTF-8
/// sequence or escape sequence may be split between two calls).
pub trait Sink: Send + 'static {
    fn advance(&mut self, bytes: &[u8]);

    /// The terminal size changed to `size` at this point of the stream:
    /// every byte read from the PTY before the size was applied to it has
    /// been passed to `advance`, and every byte after comes later. The
    /// child wrote the earlier bytes for the old size, so a terminal
    /// emulator should change its grid here, not when the UI asked for the
    /// resize. Several requests that arrive before the I/O thread gets to
    /// them are applied, and reported, as one.
    fn resize(&mut self, size: WindowSize) {
        let _ = size;
    }
}

impl<F: FnMut(&[u8]) + Send + 'static> Sink for F {
    fn advance(&mut self, bytes: &[u8]) {
        self(bytes)
    }
}

/// Notifications for the UI, sent from the consumer thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// New output was fed to the sink. At most one per
    /// [`Options::wakeup_interval`], and always one after the last output.
    Wakeup,
    /// The child exited and all its output was fed to the sink. Sent once,
    /// last. `None` if the status could not be collected (the host app
    /// reaped the child itself).
    Exit(Option<ExitStatus>),
}

/// Size of the terminal: cells, and the pixel size of the cell area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct WindowSize {
    pub cols: u16,
    pub rows: u16,
    pub pixel_width: u16,
    pub pixel_height: u16,
}

impl WindowSize {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            cols,
            rows,
            pixel_width: 0,
            pixel_height: 0,
        }
    }

    /// Cells of `cell_width` x `cell_height` pixels.
    pub fn with_cells(cols: u16, rows: u16, cell_width: u16, cell_height: u16) -> Self {
        Self {
            cols,
            rows,
            pixel_width: cols.saturating_mul(cell_width),
            pixel_height: rows.saturating_mul(cell_height),
        }
    }
}

/// Tuning knobs; the defaults are what NyX uses.
#[derive(Clone, Debug)]
pub struct Options {
    /// Bytes buffered between the PTY and the sink. When full, reading
    /// stops and the child blocks: memory stays bounded however much the
    /// child writes.
    pub buffer: usize,
    /// Most bytes fed to the sink per lock acquisition.
    pub slice: usize,
    /// Bytes per `advance` call; between chunks the consumer checks whether
    /// someone else wants the lock. This bounds how long they wait.
    pub chunk: usize,
    /// Minimum time between two [`Event::Wakeup`]s.
    pub wakeup_interval: Duration,
    /// Most input bytes queued but not yet accepted by the PTY.
    pub write_limit: usize,
    /// After the child exits, output is still read until the PTY reports
    /// end of file, or nothing arrived for this long (a background process
    /// may hold the PTY open), or `exit_drain_max` passed.
    pub exit_drain_idle: Duration,
    pub exit_drain_max: Duration,
    /// After the `Pty` is dropped, a child that has not exited this long
    /// after SIGHUP gets SIGKILL. `None` leaves it running (it is reaped
    /// whenever it exits).
    pub kill_grace: Option<Duration>,
    /// Run the I/O and consumer threads at user-interactive QoS.
    pub interactive_qos: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            buffer: 1 << 20,
            slice: 256 << 10,
            chunk: 16 << 10,
            wakeup_interval: Duration::from_millis(4),
            write_limit: 64 << 20,
            exit_drain_idle: Duration::from_millis(50),
            exit_drain_max: Duration::from_secs(1),
            kill_grace: Some(Duration::from_secs(3)),
            interactive_qos: true,
        }
    }
}

/// Why input was not queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteError {
    /// More than [`Options::write_limit`] bytes would be waiting.
    Full,
    /// The PTY was closed, or the child side is gone.
    Closed,
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            WriteError::Full => "pty input queue is full",
            WriteError::Closed => "pty is closed",
        })
    }
}

impl std::error::Error for WriteError {}

/// kqueue user event that wakes the I/O thread.
const WAKE: usize = 1;

/// Bits of `Shared::pending`: work for the I/O thread, checked without
/// taking the corresponding lock on every pass of its loop.
const RESIZE: u32 = 1;
/// Set while the input queue is non-empty (changed under the input lock).
const INPUT: u32 = 2;
const EXITED: u32 = 4;

/// Queued input.
struct Chunk {
    bytes: Cow<'static, [u8]>,
    /// It is for one process only.
    guard: Option<Box<Guard>>,
    /// A person typed it, or did something else that is told as keys are.
    typed: bool,
}

struct Input {
    queue: VecDeque<Chunk>,
    /// Bytes of the front chunk already written.
    offset: usize,
    bytes: usize,
    closed: bool,
}

/// What the child's exit looks like from the threads' side.
#[derive(Default)]
struct ExitState {
    /// Set by the reaper.
    status: Option<Option<ExitStatus>>,
    /// Set by the I/O thread once the remaining output was read.
    drained: bool,
}

pub(crate) struct Shared {
    pub(crate) ring: Ring,
    pub(crate) kq: Kqueue,
    opts: Options,
    closing: AtomicBool,
    input: Mutex<Input>,
    resize: Mutex<Option<WindowSize>>,
    /// Sizes applied to the PTY, each with the stream position (bytes read
    /// so far) at which it took effect, for the consumer to pass on.
    applied: Mutex<VecDeque<(usize, WindowSize)>>,
    /// `applied` is not empty.
    applied_pending: AtomicBool,
    exit: Mutex<ExitState>,
    pending: AtomicU32,
    /// The I/O thread found the ring full and waits for space.
    io_wants_space: AtomicBool,
    /// The consumer is parked waiting for data or the exit.
    consumer_parked: AtomicBool,
    consumer: OnceLock<Thread>,
}

impl Shared {
    fn wake_io(&self) {
        self.kq.trigger(WAKE);
    }

    fn wake_consumer(&self) {
        if let Some(t) = self.consumer.get() {
            t.unpark();
        }
    }

    fn closing(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }

    /// I/O thread: `size` was just applied to the PTY. Everything read so
    /// far was written for the previous size.
    fn record_resize(&self, size: WindowSize) {
        let at = self.ring.produced();
        let mut applied = self.applied.lock().unwrap_or_else(|e| e.into_inner());
        match applied.back_mut() {
            // No output in between: only the latest size matters.
            Some(last) if last.0 == at => last.1 = size,
            _ => applied.push_back((at, size)),
        }
        self.applied_pending.store(true, Ordering::SeqCst);
        drop(applied);
        self.wake_consumer();
    }

    fn resize_pending(&self) -> bool {
        self.applied_pending.load(Ordering::SeqCst)
    }

    /// Consumer: passes on the resizes due at the current read position.
    /// Returns how many bytes may be fed before the next one is due.
    fn apply_due_resizes(&self, sink: &mut (impl Sink + ?Sized)) -> Option<usize> {
        if !self.resize_pending() {
            return None;
        }
        loop {
            let at = self.ring.consumed();
            let due = {
                let mut applied = self.applied.lock().unwrap_or_else(|e| e.into_inner());
                match applied.front() {
                    Some(&(pos, size)) if pos <= at => {
                        applied.pop_front();
                        Ok(size)
                    }
                    Some(&(pos, _)) => Err(Some(pos - at)),
                    None => {
                        self.applied_pending.store(false, Ordering::SeqCst);
                        Err(None)
                    }
                }
            };
            match due {
                // Called without the queue's lock: the sink may write to
                // the PTY (an in-band size report).
                Ok(size) => sink.resize(size),
                Err(limit) => return limit,
            }
        }
    }

    fn exit_ready(&self) -> Option<Option<ExitStatus>> {
        let exit = self.exit.lock().unwrap_or_else(|e| e.into_inner());
        if exit.drained { exit.status } else { None }
    }

    fn write(&self, bytes: Cow<'static, [u8]>, typed: bool) -> Result<(), WriteError> {
        self.queue(Chunk {
            bytes,
            guard: None,
            typed,
        })
    }

    fn queue(&self, chunk: Chunk) -> Result<(), WriteError> {
        let len = chunk.bytes.len();
        if len == 0 {
            return Ok(());
        }
        let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
        if input.closed {
            return Err(WriteError::Closed);
        }
        if input.bytes + len > self.opts.write_limit {
            return Err(WriteError::Full);
        }
        let was_empty = input.queue.is_empty();
        input.bytes += len;
        input.queue.push_back(chunk);
        self.pending.fetch_or(INPUT, Ordering::AcqRel);
        drop(input);
        if was_empty {
            self.wake_io();
        }
        Ok(())
    }

    /// I/O thread: `n` more bytes for one process wait.
    pub(crate) fn input_comes(&self, n: usize) {
        let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
        input.bytes += n;
    }

    /// I/O thread: what was typed after input for one process, and not written yet,
    /// goes as that does.
    pub(crate) fn drop_typed(&self) {
        let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
        if input.queue.front().is_some_and(|c| c.typed) {
            // That much of it is not waiting any more.
            input.bytes += std::mem::take(&mut input.offset);
        }
        let all = std::mem::take(&mut input.queue);
        let (typed, rest): (VecDeque<_>, _) = all.into_iter().partition(|c| c.typed);
        input.bytes -= typed.iter().map(|c| c.bytes.len()).sum::<usize>();
        input.queue = rest;
    }

    /// I/O thread: `bytes` were written after input for one process and taken back
    /// with that: they are next.
    pub(crate) fn put_back(&self, bytes: Vec<u8>) {
        let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
        if bytes.is_empty() || input.closed {
            return;
        }
        let begun = std::mem::take(&mut input.offset);
        if let Some(next) = input.queue.front_mut().filter(|_| begun > 0) {
            next.bytes = next.bytes[begun..].to_vec().into();
        }
        input.bytes += bytes.len();
        input.queue.push_front(Chunk {
            bytes: bytes.into(),
            guard: None,
            typed: false,
        });
        self.pending.fetch_or(INPUT, Ordering::AcqRel);
    }

    /// I/O thread: nothing of what waits for one process is written, as nobody
    /// reads, and nothing that was typed after it.
    fn refuse_guarded(&self) {
        let mut refused = Vec::new();
        {
            let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
            let Some(first) = input.queue.iter().position(|c| c.guard.is_some()) else {
                return;
            };
            for chunk in input.queue.split_off(first) {
                if chunk.guard.is_some() || chunk.typed {
                    input.bytes -= chunk.bytes.len();
                    refused.extend(chunk.guard);
                } else {
                    input.queue.push_back(chunk);
                }
            }
        }
        refused.into_iter().for_each(|g| g.refuse(Fate::Unread));
    }

    /// I/O thread: `n` bytes for one process are not waiting any more.
    pub(crate) fn input_went(&self, n: usize) {
        let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
        input.bytes = input.bytes.saturating_sub(n);
    }
}

/// Queues input for a PTY without blocking. Cheap to clone; can be handed to
/// the terminal core for its replies.
#[derive(Clone)]
pub struct Writer {
    shared: Arc<Shared>,
}

impl Writer {
    /// Queues `bytes` to be written to the child, after everything queued
    /// before. Never blocks. It is no input of a person: see [`Pty::write_to`].
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) -> Result<(), WriteError> {
        self.shared.write(bytes.into(), false)
    }

    /// Bytes queued but not yet accepted by the PTY.
    pub fn pending(&self) -> usize {
        self.shared
            .input
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .bytes
    }
}

impl std::fmt::Debug for Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Writer").finish_non_exhaustive()
    }
}

/// A child process on a pseudo-terminal, with the threads that move its
/// bytes. Dropping it hangs up the terminal (SIGHUP to the foreground
/// process group and the child) and returns at once; the threads finish in
/// the background and the child is reaped whenever it exits.
pub struct Pty {
    shared: Arc<Shared>,
    master: Arc<OwnedFd>,
    pid: libc::pid_t,
    login_wrapper: bool,
    io_thread: Option<JoinHandle<()>>,
    consumer_thread: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for Pty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pty")
            .field("pid", &self.pid)
            .finish_non_exhaustive()
    }
}

impl Pty {
    /// Opens a PTY of `size`, starts `cmd` on it and starts reading. Output
    /// is buffered (up to [`Options::buffer`]) until a sink is attached, so
    /// this can run before the window and terminal exist.
    pub fn spawn(cmd: &Command, size: WindowSize, opts: Options) -> io::Result<Pty> {
        let prepared = cmd.prepare()?;
        let pair = spawn::open_pty(size)?;
        let master = Arc::new(pair.master);
        sys::set_nonblocking(master.as_raw_fd(), true)?;
        // Everything that can fail is set up before the child exists.
        let shared = Arc::new(Shared {
            ring: Ring::new(opts.buffer),
            kq: Kqueue::new()?,
            opts,
            closing: AtomicBool::new(false),
            input: Mutex::new(Input {
                queue: VecDeque::new(),
                offset: 0,
                bytes: 0,
                closed: false,
            }),
            resize: Mutex::new(None),
            applied: Mutex::new(VecDeque::new()),
            applied_pending: AtomicBool::new(false),
            exit: Mutex::new(ExitState::default()),
            pending: AtomicU32::new(0),
            io_wants_space: AtomicBool::new(false),
            consumer_parked: AtomicBool::new(false),
            consumer: OnceLock::new(),
        });
        shared.kq.add_user(WAKE)?;
        shared.kq.apply(&[kevent(
            master.as_raw_fd() as usize,
            libc::EVFILT_READ,
            libc::EV_ADD | libc::EV_CLEAR | libc::EV_RECEIPT,
            0,
            0,
        )])?;

        let pid = spawn::spawn(&prepared, &pair.slave_path)?;
        // The child has its own descriptor on the slave now; ours must go,
        // or the master would never see the hangup when the child exits.
        drop(pair.slave);

        let weak: Weak<Shared> = Arc::downgrade(&shared);
        let watched = reaper::watch(
            pid,
            Box::new(move |status| {
                if let Some(shared) = weak.upgrade() {
                    shared.exit.lock().unwrap_or_else(|e| e.into_inner()).status = Some(status);
                    shared.pending.fetch_or(EXITED, Ordering::AcqRel);
                    shared.wake_io();
                }
            }),
        );
        if let Err(err) = watched {
            // No reaper: do not leave the child behind.
            // SAFETY: kill/waitpid on our own unreaped child.
            unsafe {
                libc::kill(pid, libc::SIGKILL);
                sys::retry(|| libc::waitpid(pid, std::ptr::null_mut(), 0));
            }
            return Err(err);
        }
        let io_thread = {
            let (shared, master) = (shared.clone(), master.clone());
            std::thread::Builder::new()
                .name("nyx-pty-io".into())
                .spawn(move || io_loop(&shared, master, size))
        };
        let io_thread = match io_thread {
            Ok(t) => t,
            Err(err) => {
                reaper::signal(pid, libc::SIGKILL, true);
                return Err(err);
            }
        };
        Ok(Pty {
            shared,
            master,
            pid,
            login_wrapper: prepared
                .argv
                .first()
                .is_some_and(|a| a.as_bytes() == b"login"),
            io_thread: Some(io_thread),
            consumer_thread: Mutex::new(None),
        })
    }

    /// Starts feeding output to `sink`, locked through its [`TermLock`] for
    /// each slice, and sending `events`. Output buffered since spawn comes
    /// first. Fails if a sink was attached before.
    pub fn attach<S: Sink + ?Sized>(
        &self,
        sink: Arc<TermLock<S>>,
        events: impl FnMut(Event) + Send + 'static,
    ) -> io::Result<()> {
        self.start_consumer(Locked(sink), events)
    }

    /// Like [`attach`](Self::attach), but `sink` is called without any lock
    /// held: for callers that do their own locking.
    pub fn attach_unlocked<S: Sink>(
        &self,
        sink: S,
        events: impl FnMut(Event) + Send + 'static,
    ) -> io::Result<()> {
        self.start_consumer(Unlocked(sink), events)
    }

    fn start_consumer<D: Deliver>(
        &self,
        sink: D,
        events: impl FnMut(Event) + Send + 'static,
    ) -> io::Result<()> {
        let mut slot = self
            .consumer_thread
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "a sink is already attached",
            ));
        }
        let shared = self.shared.clone();
        let handle = std::thread::Builder::new()
            .name("nyx-pty-consumer".into())
            .spawn(move || consumer_loop(&shared, sink, events))?;
        *slot = Some(handle);
        Ok(())
    }

    /// A handle for queueing input from other threads.
    pub fn writer(&self) -> Writer {
        Writer {
            shared: self.shared.clone(),
        }
    }

    /// Queues input for the child, as a person typed it. Never blocks.
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) -> Result<(), WriteError> {
        self.shared.write(bytes.into(), true)
    }

    /// Queues `bytes` for `reader` and nobody else: each piece is written only
    /// while that process has the terminal, and what it has not read when it
    /// ends, or when another one takes the terminal, is taken back. The next
    /// such input waits until this was read. Never blocks.
    ///
    /// What came by [`write`](Self::write) after it is dropped when it is taken
    /// back, up to when that is told: whoever typed it took this for read. What a
    /// [`Writer`] queued stays.
    ///
    /// `end` is what ends such input, for a `reader` that got a part of it and
    /// waits for more: it is written once that process has the terminal again
    /// and `takes` says yes again, before anything else that it is to read. It
    /// can be empty.
    ///
    /// `takes` is given what the child prints from here on and what the sink
    /// was not fed yet, in order and with a few bytes from before that, which
    /// can be nothing new: once it says no, `reader` gets no more of it. For
    /// that, hold the lock of the sink during this call. `told` is called when
    /// [`Sent::fate`] is known. Both are called on the I/O thread, and must not
    /// wait for anything.
    pub fn write_to(
        &self,
        reader: Reader,
        bytes: impl Into<Cow<'static, [u8]>>,
        end: impl Into<Cow<'static, [u8]>>,
        takes: impl FnMut(&[u8]) -> bool + Send + 'static,
        told: impl FnOnce() + Send + 'static,
    ) -> Result<Sent, WriteError> {
        let (guard, sent) = Guard::new(
            reader,
            self.shared.ring.consumed(),
            end.into(),
            Box::new(takes),
            Box::new(told),
        );
        self.shared.queue(Chunk {
            bytes: bytes.into(),
            guard: Some(Box::new(guard)),
            typed: false,
        })?;
        Ok(sent)
    }

    /// Sets the terminal size. Applied by the I/O thread; when several
    /// arrive before it gets to them, only the last is applied. The kernel
    /// sends SIGWINCH to the foreground process group if the size changed.
    /// Once applied, the attached sink gets [`Sink::resize`] at the right
    /// place in the output stream. Nothing happens if the size is the one
    /// the PTY already has.
    pub fn resize(&self, size: WindowSize) {
        *self.shared.resize.lock().unwrap_or_else(|e| e.into_inner()) = Some(size);
        self.shared.pending.fetch_or(RESIZE, Ordering::AcqRel);
        self.shared.wake_io();
    }

    /// Pid of the process started (the shell, or `login` with
    /// [`Login::Wrapper`](crate::Login::Wrapper)).
    pub fn pid(&self) -> u32 {
        self.pid as u32
    }

    /// Pid of the shell: the child, or with the `login` wrapper its child.
    /// Once the child has been reaped (its pid may belong to another process
    /// by then), the pid of the child.
    pub fn shell_pid(&self) -> u32 {
        reaper::while_unreaped(self.pid, || self.shell_pid_unreaped()).unwrap_or(self.pid) as u32
    }

    /// Pid of the shell, as [`shell_pid`](Self::shell_pid), while the child
    /// has not been reaped; `None` after, when the pid may name another
    /// process.
    pub fn live_shell_pid(&self) -> Option<u32> {
        reaper::while_unreaped(self.pid, || self.shell_pid_unreaped()).map(|p| p as u32)
    }

    /// Process group in the foreground of the terminal (the shell at its
    /// prompt, or the job it runs), if any. `None` once the child has been
    /// reaped.
    pub fn foreground_pgrp(&self) -> Option<u32> {
        reaper::while_unreaped(self.pid, || self.foreground_pgrp_unreaped())
            .flatten()
            .map(|p| p as u32)
    }

    /// Name of the foreground process (e.g. "vim"), else of the shell.
    /// `None` once the child has been reaped.
    pub fn foreground_name(&self) -> Option<String> {
        reaper::while_unreaped(self.pid, || {
            self.foreground_pgrp_unreaped()
                .and_then(procinfo::group_name)
                .or_else(|| procinfo::process_name(self.shell_pid_unreaped()))
        })
        .flatten()
    }

    /// Executable of the foreground process group's leader, else of
    /// another member. `None` once the child has been reaped.
    pub fn foreground_exe(&self) -> Option<std::path::PathBuf> {
        reaper::while_unreaped(self.pid, || {
            let pgrp = self.foreground_pgrp_unreaped()?;
            procinfo::group_pids(pgrp).into_iter().find_map(procinfo::process_path)
        })
        .flatten()
    }

    /// The live processes of the foreground process group, at most 64,
    /// each with the path of the executable it runs when that can be read
    /// (`None` for one of another user that the system will not name).
    /// Exited ones not yet reaped are left out. A shell without job control
    /// (zsh with `NO_MONITOR`, `sh -c`) runs its commands in its own group,
    /// so the shell can be one of them; a program run by another without
    /// `exec` (`git` running `$GIT_EDITOR`, `sudo`, a wrapper script) is a
    /// member next to the one that started it. Empty when unknown, and once
    /// the child has been reaped.
    pub fn foreground_members(&self) -> Vec<(u32, Option<std::path::PathBuf>)> {
        reaper::while_unreaped(self.pid, || {
            let Some(pgrp) = self.foreground_pgrp_unreaped() else {
                return Vec::new();
            };
            procinfo::group_pids(pgrp)
                .into_iter()
                .filter(|&p| !procinfo::is_zombie(p))
                .map(|p| (p as u32, procinfo::process_path(p)))
                .collect()
        })
        .unwrap_or_default()
    }

    /// Whether the shell itself is in the foreground (at its prompt), as
    /// far as can be told: the shell is in the foreground group and no
    /// other live process is (but the `login` wrapper, when there is one).
    /// False when unknown, and once the child has been reaped.
    pub fn shell_in_foreground(&self) -> bool {
        reaper::while_unreaped(self.pid, || {
            let shell = self.shell_pid_unreaped();
            let Some(pgrp) = self.foreground_pgrp_unreaped() else {
                return false;
            };
            let members: Vec<_> = procinfo::group_pids(pgrp)
                .into_iter()
                .filter(|&p| !procinfo::is_zombie(p))
                .collect();
            members.contains(&shell) && members.iter().all(|&p| p == shell || p == self.pid)
        })
        .unwrap_or(false)
    }

    /// Working directory of the shell. This is what a new split or tab
    /// should start in. `None` once the child has been reaped.
    pub fn shell_cwd(&self) -> Option<std::path::PathBuf> {
        reaper::while_unreaped(self.pid, || procinfo::process_cwd(self.shell_pid_unreaped())).flatten()
    }

    /// Working directory of the foreground process, else of the shell.
    /// `None` once the child has been reaped.
    pub fn foreground_cwd(&self) -> Option<std::path::PathBuf> {
        reaper::while_unreaped(self.pid, || {
            self.foreground_pgrp_unreaped()
                .and_then(|p| procinfo::group_pids(p).into_iter().find_map(procinfo::process_cwd))
                .or_else(|| procinfo::process_cwd(self.shell_pid_unreaped()))
        })
        .flatten()
    }

    /// For use inside `reaper::while_unreaped(self.pid, ..)`.
    fn shell_pid_unreaped(&self) -> libc::pid_t {
        if self.login_wrapper
            && let Some(&c) = procinfo::child_pids(self.pid).first()
        {
            return c;
        }
        self.pid
    }

    /// For use inside `reaper::while_unreaped(self.pid, ..)`: after the
    /// reap, the fallback below would read a pid that may have been reused.
    fn foreground_pgrp_unreaped(&self) -> Option<libc::pid_t> {
        // SAFETY: tcgetpgrp on our open master descriptor.
        let pgrp = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
        if pgrp > 0 {
            return Some(pgrp);
        }
        // The kernel's view from the session leader, as `ps -o tpgid` shows.
        procinfo::terminal_pgrp(self.pid)
    }

    /// Bytes read from the PTY but not yet fed to a sink.
    pub fn buffered(&self) -> usize {
        self.shared.ring.len()
    }

    /// Hangs up like dropping does, then waits up to `timeout` for this
    /// PTY's threads to finish (the master is closed once they have).
    /// Returns whether they all finished. The child is not waited for.
    pub fn close(mut self, timeout: Duration) -> bool {
        self.hang_up();
        let deadline = Instant::now() + timeout;
        let mut handles: Vec<JoinHandle<()>> = self.io_thread.take().into_iter().collect();
        handles.extend(
            self.consumer_thread
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
        );
        let mut done = true;
        for h in handles {
            while !h.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            if h.is_finished() {
                let _ = h.join();
            } else {
                done = false;
            }
        }
        done
    }

    fn hang_up(&mut self) {
        if self.shared.closing.swap(true, Ordering::AcqRel) {
            return;
        }
        // What a terminal does when its window closes: SIGHUP to the job in
        // the foreground and to the shell's process group. Closing the
        // master afterwards also makes the kernel hang up the session.
        // Nothing is sent once the child has been reaped: the group found
        // then could be another program's.
        reaper::while_unreaped(self.pid, || {
            if let Some(pgrp) = self.foreground_pgrp_unreaped() {
                // SAFETY: getpgrp takes no arguments.
                let ours = unsafe { libc::getpgrp() };
                if pgrp != ours && pgrp != self.pid {
                    // SAFETY: killpg only takes integers. The group is the
                    // terminal's foreground group at this moment, and the
                    // child is not reaped while the lock is held.
                    unsafe { libc::killpg(pgrp, libc::SIGHUP) };
                }
            }
        });
        if reaper::signal(self.pid, libc::SIGHUP, true) {
            // Still alive after the grace period: SIGKILL. (A root-owned
            // `login` refuses our signals, but it exits on the kernel's
            // hangup when the master closes.)
            if let Some(grace) = self.shared.opts.kill_grace {
                reaper::kill_after(self.pid, grace);
            }
        }
        self.shared
            .input
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .closed = true;
        self.shared.wake_io();
        self.shared.wake_consumer();
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.hang_up();
    }
}

/// Reads, writes and resizes until the PTY is closed.
fn io_loop(shared: &Shared, master: Arc<OwnedFd>, initial: WindowSize) {
    if shared.opts.interactive_qos {
        sys::set_interactive_qos();
    }
    let fd = master.as_raw_fd();
    let mut applied = initial;
    let mut can_write = true;
    let mut eof = false;
    let mut last_data = Instant::now();
    let mut exit_seen: Option<Instant> = None;
    let mut drained = false;
    let mut events = [kevent(0, 0, 0, 0, 0); 8];
    // Input for one process that is not all read yet.
    let mut flight: Option<Flight> = None;
    // Who got a part of such input, and waits for its end; and whether that was
    // just now.
    let mut open: Vec<Guard> = Vec::new();
    let mut broken_off = false;
    let ask_for_room = || {
        let _ = shared.kq.apply(&[kevent(
            fd as usize,
            libc::EVFILT_WRITE,
            libc::EV_ADD | libc::EV_ONESHOT,
            0,
            0,
        )]);
    };

    while !shared.closing() {
        let pending = shared.pending.load(Ordering::Acquire);
        let pending_size = if pending & RESIZE != 0 {
            shared.pending.fetch_and(!RESIZE, Ordering::AcqRel);
            shared
                .resize
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
        } else {
            None
        };
        if let Some(size) = pending_size.filter(|s| *s != applied)
            && spawn::set_size(fd, size).is_ok()
        {
            applied = size;
            shared.record_resize(size);
        }

        // When somebody waits for an end, what was printed is read first: it
        // tells whether that one is who reads next.
        let typed = pending & INPUT != 0;
        if can_write && typed && open.is_empty() {
            can_write = write_some(shared, fd, &mut flight);
            if !can_write {
                ask_for_room();
            }
        }

        let mut more = false;
        if !eof {
            match read_some(shared, fd) {
                ReadResult::Data { more: m } => {
                    last_data = Instant::now();
                    more = m;
                }
                ReadResult::Empty | ReadResult::Full => {}
                ReadResult::Eof => {
                    eof = true;
                    let _ = shared.kq.apply(&[kevent(
                        fd as usize,
                        libc::EVFILT_READ,
                        libc::EV_DELETE,
                        0,
                        0,
                    )]);
                }
            }
        }

        if !open.is_empty() {
            if flight.is_none() {
                let now = std::mem::take(&mut broken_off) || typed;
                flight = end_open(shared, fd, &mut open, now);
            }
            if can_write && typed {
                can_write = write_some(shared, fd, &mut flight);
                if !can_write {
                    ask_for_room();
                }
            }
        }

        // After what the child printed was read, which may say that it takes
        // no more.
        let mut timeout = None;
        if let Some(input) = &mut flight {
            let could = can_write;
            timeout = input.go_on(shared, fd, &mut can_write);
            if could && !can_write {
                ask_for_room();
            }
            if timeout.is_some() && input.is_stuck() {
                shared.refuse_guarded();
            }
            if timeout.is_none() {
                // What was queued after it is next.
                open.extend(flight.take().and_then(Flight::open));
                broken_off = !open.is_empty();
                timeout = Some(Duration::ZERO);
            }
        }

        // Once the child is gone, decide when its output is complete.
        if !drained && pending & EXITED != 0 {
            let mut exit = shared.exit.lock().unwrap_or_else(|e| e.into_inner());
            if exit.status.is_some() {
                let now = Instant::now();
                let since = *exit_seen.get_or_insert(now);
                let idle = now.saturating_duration_since(last_data);
                let total = now.saturating_duration_since(since);
                if eof || idle >= shared.opts.exit_drain_idle || total >= shared.opts.exit_drain_max
                {
                    exit.drained = true;
                    drained = true;
                    drop(exit);
                    shared.wake_consumer();
                } else {
                    let left = (shared.opts.exit_drain_idle - idle)
                        .min(shared.opts.exit_drain_max - total);
                    timeout = Some(timeout.map_or(left, |t: Duration| t.min(left)));
                }
            }
        }

        if more {
            // Data is still coming in; look at the other work, then read on.
            timeout = Some(Duration::ZERO);
        }
        let n = shared.kq.wait(&mut events, timeout).unwrap_or(0);
        for ev in &events[..n] {
            if ev.filter == libc::EVFILT_WRITE {
                can_write = true;
            }
            // At once: the shell is about to be told, and reads next.
            if let Some(mut input) = flight.take_if(|f| f.is_left(ev)) {
                input.left(shared, fd, &mut can_write);
            }
            open.retain(|guard| !guard.is_left(ev));
        }
    }
    // Nobody reads what is queued. Dropped without the lock: who waits to
    // know what became of it is told.
    let queue = {
        let mut input = shared.input.lock().unwrap_or_else(|e| e.into_inner());
        input.closed = true;
        input.bytes = 0;
        std::mem::take(&mut input.queue)
    };
    drop(queue);
    drop(flight);
    // Leaving drops this thread's reference to the master; with the `Pty`
    // gone too, the descriptor closes and the slave side sees the hangup.
    drop(master);
}

/// The end of what one of `open` has the start of, for the one that has the
/// terminal again: it is written before anything else. All of them hear what is
/// printed.
fn end_open(shared: &Shared, fd: i32, open: &mut Vec<Guard>, now: bool) -> Option<Flight> {
    let mut back = None;
    for (i, guard) in open.iter_mut().enumerate() {
        if guard.is_back(shared, fd, now) {
            back = Some(i);
        }
    }
    Some(Flight::end_of(shared, open.remove(back?)))
}

enum ReadResult {
    /// Read something; `more` if the loop stopped before EAGAIN.
    Data { more: bool },
    /// Nothing to read right now.
    Empty,
    /// The ring is full: wait for the consumer.
    Full,
    /// The slave side is closed for good.
    Eof,
}

/// Reads until EAGAIN, the ring is full, or a batch limit (so input and
/// resizes are not held up during a flood).
fn read_some(shared: &Shared, fd: i32) -> ReadResult {
    const MAX_READS: usize = 64;
    const FLOOD_RETRIES: usize = 64;
    let mut got = false;
    let mut n_full = false;
    let mut retries = 0;
    for _ in 0..MAX_READS {
        let (ptr, len) = shared.ring.free_region();
        if len == 0 {
            shared.io_wants_space.store(true, Ordering::SeqCst);
            fence(Ordering::SeqCst);
            if shared.ring.free_region().1 == 0 {
                return if got {
                    ReadResult::Data { more: false }
                } else {
                    ReadResult::Full
                };
            }
            shared.io_wants_space.store(false, Ordering::SeqCst);
            continue;
        }
        let n = sys::read(fd, ptr, len);
        if n > 0 {
            // Half the kernel's queue or more: output is streaming.
            n_full = n as usize >= 512;
            shared.ring.commit(n as usize);
            got = true;
            fence(Ordering::SeqCst);
            if shared.consumer_parked.load(Ordering::SeqCst) {
                shared.wake_consumer();
            }
            continue;
        }
        if n == 0 {
            return ReadResult::Eof;
        }
        let err = io::Error::last_os_error();
        if err.kind() == io::ErrorKind::WouldBlock {
            // After a full read (the kernel's queue holds 1 KiB) the writer
            // is mid-flood and refills it within microseconds. Retrying
            // the read for a moment keeps both sides running; sleeping in
            // kevent costs a wakeup per KiB on each side. Measured: about
            // +30% throughput, above what a plain blocking read loop gets.
            if got && n_full && retries < FLOOD_RETRIES {
                retries += 1;
                std::hint::spin_loop();
                continue;
            }
            return if got {
                ReadResult::Data { more: false }
            } else {
                ReadResult::Empty
            };
        }
        // EIO: every descriptor on the slave side is closed.
        return ReadResult::Eof;
    }
    ReadResult::Data { more: true }
}

/// Writes queued input until EAGAIN or the queue is empty. Returns false if
/// the PTY is full (wait for EVFILT_WRITE). Input for one process goes to
/// `flight`, and what is queued after it waits until that is written.
fn write_some(shared: &Shared, fd: i32, flight: &mut Option<Flight>) -> bool {
    loop {
        if flight.as_ref().is_some_and(|f| !f.is_written()) {
            return true;
        }
        // Take the front chunk out so the lock is not held during write(2);
        // only this thread removes from the queue, so the order is kept.
        let (chunk, offset) = {
            let mut input = shared.input.lock().unwrap_or_else(|e| e.into_inner());
            if input.closed {
                input.queue.clear();
                input.bytes = 0;
            }
            // One at a time: the next waits until this one is read.
            if flight.is_some() && input.queue.front().is_some_and(|c| c.guard.is_some()) {
                return true;
            }
            let Some(chunk) = input.queue.pop_front() else {
                shared.pending.fetch_and(!INPUT, Ordering::AcqRel);
                return true;
            };
            (chunk, std::mem::take(&mut input.offset))
        };
        let Chunk {
            bytes: chunk,
            guard: None,
            typed,
        } = chunk
        else {
            if let Some(guard) = chunk.guard {
                *flight = Some(Flight::new(shared, chunk.bytes, *guard));
            }
            return true;
        };
        // Bound each write so a huge paste does not hold the kernel's tty
        // lock for long; the kernel takes what fits anyway.
        let end = chunk.len().min(offset + (64 << 10));
        let n = sys::write(fd, &chunk[offset..end]);
        let mut input = shared.input.lock().unwrap_or_else(|e| e.into_inner());
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::WouldBlock {
                input.queue.push_front(Chunk {
                    bytes: chunk,
                    guard: None,
                    typed,
                });
                input.offset = offset;
                return false;
            }
            // EIO: the child side is gone; nothing will ever be read.
            input.queue.clear();
            input.bytes = 0;
            input.closed = true;
            return true;
        }
        let n = n as usize;
        input.bytes -= n;
        if let Some(flight) = flight {
            flight.other_input(&chunk[offset..offset + n], typed);
        }
        if offset + n < chunk.len() {
            input.queue.push_front(Chunk {
                bytes: chunk,
                guard: None,
                typed,
            });
            input.offset = offset + n;
        }
    }
}

/// How the consumer feeds bytes to the sink.
trait Deliver: Send + 'static {
    /// Feeds up to `opts.slice` bytes from the ring; returns how many.
    fn deliver(&mut self, shared: &Shared) -> usize;
}

struct Locked<S: ?Sized>(Arc<TermLock<S>>);
struct Unlocked<S>(S);

/// Feeds chunks to `sink`, with the resizes due between them, until the
/// slice is done, the ring is empty, or `stop` says someone else wants the
/// sink.
fn feed(shared: &Shared, sink: &mut (impl Sink + ?Sized), stop: impl Fn() -> bool) -> usize {
    let mut total = 0;
    while total < shared.opts.slice {
        let limit = shared.apply_due_resizes(sink).unwrap_or(usize::MAX);
        let data = shared.ring.filled(shared.opts.chunk.min(limit));
        if data.is_empty() {
            break;
        }
        let n = data.len();
        sink.advance(data);
        shared.ring.consume(n);
        total += n;
        fence(Ordering::SeqCst);
        if shared.io_wants_space.swap(false, Ordering::SeqCst) {
            shared.wake_io();
        }
        if stop() {
            break;
        }
    }
    total
}

impl<S: Sink + ?Sized> Deliver for Locked<S> {
    fn deliver(&mut self, shared: &Shared) -> usize {
        let lock = &*self.0;
        let mut guard = lock.lock_yielding();
        feed(shared, &mut *guard, || lock.contended())
    }
}

impl<S: Sink> Deliver for Unlocked<S> {
    fn deliver(&mut self, shared: &Shared) -> usize {
        feed(shared, &mut self.0, || false)
    }
}

fn consumer_loop<D: Deliver>(shared: &Shared, mut sink: D, mut events: impl FnMut(Event)) {
    if shared.opts.interactive_qos {
        sys::set_interactive_qos();
    }
    let _ = shared.consumer.set(std::thread::current());
    let interval = shared.opts.wakeup_interval;
    let mut last_wakeup: Option<Instant> = None;
    let mut dirty = false;
    let mut exit_sent = false;
    let mut delivered = false;

    loop {
        if shared.closing() {
            return;
        }
        if !shared.ring.is_empty() || shared.resize_pending() {
            sink.deliver(shared);
            dirty = true;
            delivered = true;
        }
        let now = Instant::now();
        let due = last_wakeup.map_or(now, |t| t + interval);
        if dirty && now >= due {
            events(Event::Wakeup);
            last_wakeup = Some(now);
            dirty = false;
        }
        if !shared.ring.is_empty() || shared.resize_pending() {
            continue;
        }
        if !exit_sent && let Some(status) = shared.exit_ready() {
            // Bytes read before the I/O thread declared the output complete
            // are in the ring; once it is empty they have all been fed.
            if shared.ring.is_empty() {
                if dirty {
                    events(Event::Wakeup);
                    dirty = false;
                }
                events(Event::Exit(status));
                exit_sent = true;
                continue;
            }
        }

        // During a flood the next KiB arrives within microseconds; waiting
        // for it here instead of parking saves a wakeup (two context
        // switches) per read.
        if delivered && spin_for_data(shared) {
            continue;
        }
        delivered = false;

        shared.consumer_parked.store(true, Ordering::SeqCst);
        fence(Ordering::SeqCst);
        let exit_pending = !exit_sent && shared.exit_ready().is_some();
        if shared.ring.is_empty() && !shared.closing() && !exit_pending && !shared.resize_pending()
        {
            if dirty {
                std::thread::park_timeout(due.saturating_duration_since(Instant::now()));
            } else {
                std::thread::park();
            }
        }
        shared.consumer_parked.store(false, Ordering::SeqCst);
    }
}

/// Waits up to `SPIN` for bytes to arrive without sleeping. Returns whether
/// they did (or the PTY is closing).
fn spin_for_data(shared: &Shared) -> bool {
    // Measured: yielding inside this loop (sched_yield) cost about 15% of
    // throughput against a pure spin, so it does not yield.
    const SPIN: Duration = Duration::from_micros(100);
    let start = Instant::now();
    let mut i = 0u32;
    loop {
        if !shared.ring.is_empty() || shared.closing() || shared.resize_pending() {
            return true;
        }
        i += 1;
        if i.is_multiple_of(64) && start.elapsed() >= SPIN {
            return false;
        }
        std::hint::spin_loop();
    }
}
