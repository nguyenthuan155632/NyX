//! PTY I/O split over three threads (unix).
//!
//! - The reader does blocking reads on the PTY master and appends the bytes to a
//!   shared buffer. On macOS the kernel hands out about 1 KiB per read, and a
//!   blocking read keeps up with the child better than poll plus a nonblocking
//!   read (about 200 vs 165 MB/s for plain text here, and far less jitter on a
//!   loaded machine), so a thread that does nothing else keeps the child
//!   writing at full speed. Once the event loop stops it keeps draining and
//!   discarding output, so an exiting child can flush, until the `Pty` is
//!   dropped (see `tty::ReaderLink`).
//! - The parser swaps the shared buffer out and feeds it to the terminal under
//!   the terminal lock, in bounded slices so the renderer is never locked out
//!   for long. It also coalesces wakeups and handles synchronized update
//!   timeouts.
//! - The control thread (the one `EventLoop::spawn` returns) handles channel
//!   messages, writes to the PTY, resizes and child exit, like the polled loop.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use log::error;
use polling::{Event as PollingEvent, Events, PollMode};
use vte::ansi;

use super::{EventLoop, State};
use crate::event::{self, Event, EventListener};
use crate::sync::FairMutex;
use crate::term::Term;
use crate::{thread, tty};

/// Bytes the reader may queue ahead of the parser before it stops reading and
/// lets the kernel apply backpressure to the child.
const MAX_QUEUED: usize = 4 << 20;

/// Bytes parsed per terminal lock, so a waiting renderer gets in regularly.
const LOCKED_SLICE: usize = 256 << 10;

/// Minimum time between two wakeups sent while output keeps arriving. The first
/// output after a quiet period is always reported at once.
const WAKEUP_INTERVAL: Duration = Duration::from_millis(4);

/// After recent output the parser spins this long for more before sleeping, so
/// a saturated stream does not pay a sleep and a wakeup for every kernel read.
const SPIN: Duration = Duration::from_micros(50);

/// Output counts as recent for `SPIN` purposes within this window.
const BUSY_WINDOW: Duration = Duration::from_millis(1);

/// Read buffer of the reader thread.
const READ_SIZE: usize = 64 << 10;

/// What the control thread asks the parser to do once the queue is drained.
enum Finish {
    /// The child exited: parse what is queued, report the exit.
    Exit(Option<std::process::ExitStatus>),
    /// The event loop is shutting down: stop now.
    Shutdown,
}

#[derive(Default)]
struct Queue {
    /// Bytes read and not yet taken by the parser.
    pending: Vec<u8>,
    parser_waiting: bool,
    reader_waiting: bool,
    finish: Option<Finish>,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    /// Signalled when data or a finish request arrives while the parser waits.
    data: Condvar,
    /// Signalled when the parser frees room while the reader waits.
    room: Condvar,
    /// Length of `pending`, readable without the lock for spinning.
    queued: AtomicUsize,
    /// Set when output is no longer wanted: the reader drains and discards.
    discard: AtomicBool,
    /// Set when a read reported end of file or hangup.
    hangup: AtomicBool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Queue bytes for the parser, waiting while the queue is full.
    fn push(&self, bytes: &[u8]) {
        let mut queue = self.lock();
        while queue.pending.len() >= MAX_QUEUED && !self.discard.load(Ordering::Relaxed) {
            queue.reader_waiting = true;
            queue = self.room.wait(queue).unwrap_or_else(|e| e.into_inner());
        }
        queue.reader_waiting = false;
        if self.discard.load(Ordering::Relaxed) {
            return;
        }

        queue.pending.extend_from_slice(bytes);
        self.queued.store(queue.pending.len(), Ordering::Release);
        let wake = queue.parser_waiting;
        drop(queue);
        if wake {
            self.data.notify_one();
        }
    }

    fn finish(&self, finish: Finish) {
        self.lock().finish = Some(finish);
        self.data.notify_one();
    }

    fn discard_output(&self) {
        self.discard.store(true, Ordering::Relaxed);
        // Take the lock so a reader about to wait for room sees the flag.
        drop(self.lock());
        self.room.notify_one();
    }
}

pub(super) fn run<T, U>(
    mut el: EventLoop<T, U>,
    reader: File,
    link: Arc<tty::ReaderLink>,
) -> (EventLoop<T, U>, State)
where
    T: tty::EventedPty + event::OnResize + Send + 'static,
    U: EventListener + Send + 'static,
{
    let mut state = State::default();
    let shared = Arc::<Shared>::default();
    let fd = reader.as_raw_fd();

    // The reader blocks in read(); writes switch the file to nonblocking for
    // the duration of the write (see `pty_write_nonblocking`).
    set_nonblocking(fd, false);

    let recording = el.ref_test.then(|| {
        File::create("./alacritty.recording").expect("create alacritty recording")
    });

    let reader_thread = {
        let shared = shared.clone();
        thread::spawn_named("PTY reader", move || reader_main(reader, &shared, &link))
    };

    let parser = {
        let shared = shared.clone();
        let terminal = el.terminal.clone();
        let proxy = el.event_proxy.take().expect("event proxy present");
        let processor = std::mem::take(&mut state.parser);
        thread::spawn_named("PTY parser", move || {
            Parser::new(terminal, proxy, processor, recording).run(&shared)
        })
    };

    let exit = control_loop(&mut el, &mut state, &shared, fd);

    // The reader is not joined: it keeps draining until the PTY is dropped.
    shared.discard_output();
    drop(reader_thread);

    shared.finish(match exit {
        Some(status) => Finish::Exit(status),
        None => Finish::Shutdown,
    });
    let (proxy, processor) = parser.join().expect("PTY parser thread panicked");
    el.event_proxy = Some(proxy);
    state.parser = processor;

    (el, state)
}

/// Channel messages, writes and child events. Returns the exit status when the
/// child exited, `None` on shutdown or error.
fn control_loop<T, U>(
    el: &mut EventLoop<T, U>,
    state: &mut State,
    shared: &Shared,
    fd: RawFd,
) -> Option<Option<std::process::ExitStatus>>
where
    T: tty::EventedPty + event::OnResize + Send + 'static,
    U: EventListener + Send + 'static,
{
    let poll_opts = PollMode::Level;
    let mut interest = PollingEvent::none(0);

    // SAFETY: the PTY outlives its registration; it is deregistered below.
    if let Err(err) = unsafe { el.pty.register(&el.poll, interest, poll_opts) } {
        error!("Event loop registration error: {err}");
        return None;
    }

    let mut events = Events::with_capacity(std::num::NonZeroUsize::new(64).unwrap());
    let mut exit = None;

    'event_loop: loop {
        events.clear();
        if let Err(err) = el.poll.wait(&mut events, None) {
            match err.kind() {
                ErrorKind::Interrupted => continue,
                _ => {
                    error!("Event loop polling error: {err}");
                    break 'event_loop;
                },
            }
        }

        if !el.drain_recv_channel(state) {
            break;
        }

        for event in events.iter() {
            match event.key {
                tty::PTY_CHILD_EVENT_TOKEN => {
                    if let Some(tty::ChildEvent::Exited(status)) = el.pty.next_child_event() {
                        if el.drain_on_exit {
                            // Give the reader a moment to collect what the child
                            // wrote before it exited.
                            let deadline = Instant::now() + Duration::from_millis(100);
                            while !shared.hangup.load(Ordering::Relaxed)
                                && Instant::now() < deadline
                            {
                                std::thread::sleep(Duration::from_millis(1));
                            }
                        }
                        exit = Some(status);
                        break 'event_loop;
                    }
                },

                tty::PTY_READ_WRITE_TOKEN => {
                    if event.is_interrupt() {
                        continue;
                    }

                    if event.writable {
                        set_nonblocking(fd, true);
                        let result = el.pty_write(state);
                        set_nonblocking(fd, false);
                        if let Err(err) = result {
                            error!("Error writing to PTY in event loop: {err}");
                            break 'event_loop;
                        }
                    }
                },
                _ => (),
            }
        }

        let needs_write = state.needs_write();
        if needs_write != interest.writable {
            interest.writable = needs_write;
            el.pty.reregister(&el.poll, interest, poll_opts).unwrap();
        }
    }

    let _ = el.pty.deregister(&el.poll);
    exit
}

fn reader_main(mut file: File, shared: &Shared, link: &tty::ReaderLink) {
    set_thread_qos();
    let fd = file.as_raw_fd();
    let mut buf = vec![0u8; READ_SIZE];
    while !link.released() {
        match file.read(&mut buf) {
            Ok(n) if n > 0 => shared.push(&buf[..n]),
            Err(err) if err.kind() == ErrorKind::Interrupted => (),
            // The control thread made the file nonblocking for a write.
            Err(err) if err.kind() == ErrorKind::WouldBlock => poll_readable(fd),
            // End of file (macOS) or EIO (Linux): every slave descriptor is
            // closed. Nothing more can come once output is discarded; before
            // that, the child exit ends the loop, so check back now and then.
            _ => {
                shared.hangup.store(true, Ordering::Relaxed);
                if shared.discard.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            },
        }
    }
}

struct Parser<U: EventListener> {
    terminal: Arc<FairMutex<Term<U>>>,
    proxy: U,
    processor: ansi::Processor,
    recording: Option<File>,
    /// Bytes parsed since the last wakeup was sent.
    unreported: bool,
    last_wakeup: Option<Instant>,
    last_data: Option<Instant>,
}

enum Work {
    Data,
    Timeout,
    Finish(Finish),
}

impl<U: EventListener> Parser<U> {
    fn new(
        terminal: Arc<FairMutex<Term<U>>>,
        proxy: U,
        processor: ansi::Processor,
        recording: Option<File>,
    ) -> Self {
        Self {
            terminal,
            proxy,
            processor,
            recording,
            unreported: false,
            last_wakeup: None,
            last_data: None,
        }
    }

    fn run(mut self, shared: &Shared) -> (U, ansi::Processor) {
        set_thread_qos();
        let mut batch = Vec::new();
        loop {
            self.spin(shared);
            match self.next_work(shared, &mut batch) {
                Work::Data => {
                    self.parse(&batch);
                    batch.clear();
                    self.last_data = Some(Instant::now());
                    self.flush_wakeup(false);
                },
                Work::Timeout => {
                    let sync_due = self
                        .processor
                        .sync_timeout()
                        .sync_timeout()
                        .is_some_and(|deadline| deadline <= Instant::now());
                    if sync_due {
                        self.processor.stop_sync(&mut *self.terminal.lock());
                        self.unreported = true;
                        self.flush_wakeup(true);
                    } else {
                        self.flush_wakeup(false);
                    }
                },
                Work::Finish(Finish::Shutdown) => break,
                Work::Finish(Finish::Exit(status)) => {
                    if let Some(status) = status {
                        self.proxy.send_event(Event::ChildExit(status));
                    }
                    self.terminal.lock().exit();
                    self.proxy.send_event(Event::Wakeup);
                    break;
                },
            }
        }
        (self.proxy, self.processor)
    }

    /// Spin briefly for more output when output arrived just now.
    fn spin(&self, shared: &Shared) {
        let Some(last) = self.last_data else { return };
        if last.elapsed() > BUSY_WINDOW {
            return;
        }
        let start = Instant::now();
        let mut i = 0u32;
        while shared.queued.load(Ordering::Acquire) == 0 {
            std::hint::spin_loop();
            i = i.wrapping_add(1);
            if i % 64 == 0 && start.elapsed() > SPIN {
                break;
            }
        }
    }

    fn next_work(&mut self, shared: &Shared, batch: &mut Vec<u8>) -> Work {
        let mut queue = shared.lock();
        loop {
            if !queue.pending.is_empty() {
                std::mem::swap(&mut queue.pending, batch);
                shared.queued.store(0, Ordering::Release);
                let wake = queue.reader_waiting;
                drop(queue);
                if wake {
                    shared.room.notify_one();
                }
                return Work::Data;
            }
            if let Some(finish) = queue.finish.take() {
                return Work::Finish(finish);
            }

            let now = Instant::now();
            let deadline = [
                self.unreported.then(|| self.last_wakeup.map(|t| t + WAKEUP_INTERVAL)).flatten(),
                self.processor.sync_timeout().sync_timeout(),
            ]
            .into_iter()
            .flatten()
            .min();

            queue.parser_waiting = true;
            queue = match deadline {
                Some(deadline) if deadline <= now => {
                    queue.parser_waiting = false;
                    return Work::Timeout;
                },
                Some(deadline) => {
                    shared.data.wait_timeout(queue, deadline - now).unwrap_or_else(|e| e.into_inner()).0
                },
                None => shared.data.wait(queue).unwrap_or_else(|e| e.into_inner()),
            };
            queue.parser_waiting = false;
        }
    }

    fn parse(&mut self, bytes: &[u8]) {
        for slice in bytes.chunks(LOCKED_SLICE) {
            let lease = self.terminal.lease();
            let mut terminal = self.terminal.lock_unfair();

            if let Some(recording) = &mut self.recording {
                recording.write_all(slice).unwrap();
            }

            self.processor.advance(&mut *terminal, slice);

            // Bytes held back by a synchronized update do not need a redraw.
            if self.processor.sync_bytes_count() < slice.len() {
                self.unreported = true;
            }

            drop(terminal);
            // Hand the lock straight to a waiting renderer, if any.
            parking_lot::MutexGuard::unlock_fair(lease);

            if bytes.len() > LOCKED_SLICE {
                self.flush_wakeup(false);
            }
        }
    }

    /// Send a wakeup for unreported output, unless one went out less than
    /// `WAKEUP_INTERVAL` ago (and `force` is false).
    fn flush_wakeup(&mut self, force: bool) {
        if !self.unreported {
            return;
        }
        let now = Instant::now();
        if force || self.last_wakeup.is_none_or(|last| now >= last + WAKEUP_INTERVAL) {
            self.proxy.send_event(Event::Wakeup);
            self.last_wakeup = Some(now);
            self.unreported = false;
        }
    }
}

fn set_nonblocking(fd: RawFd, nonblocking: bool) {
    // SAFETY: fcntl on a descriptor this event loop owns.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL, 0);
        let new = if nonblocking { flags | libc::O_NONBLOCK } else { flags & !libc::O_NONBLOCK };
        if flags != -1 && new != flags {
            libc::fcntl(fd, libc::F_SETFL, new);
        }
    }
}

fn poll_readable(fd: RawFd) {
    let mut pollfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid pollfd; the timeout bounds the wait in case of hangup.
    unsafe {
        libc::poll(&mut pollfd, 1, 50);
    }
}

/// Run PTY I/O threads at the QoS of user interaction so macOS keeps them on
/// performance cores.
fn set_thread_qos() {
    #[cfg(target_os = "macos")]
    // SAFETY: sets the QoS of the calling thread only.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
    }
}
