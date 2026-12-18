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

use super::{EventLoop, Msg, State, term_size};
use crate::event::{self, Event, EventListener, WindowSize};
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
    /// Terminal resizes not yet applied by the parser, each with the length
    /// `pending` had when it was asked for: bytes before that offset were read
    /// before the PTY changed size, so they are parsed at the old size.
    resizes: Vec<(usize, WindowSize)>,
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

    /// Resize the PTY and have the parser resize the terminal once it has
    /// parsed everything read so far. The queue stays locked across the ioctl
    /// so that no bytes read after it are counted as read before it.
    fn resize<P: event::OnResize>(&self, pty: &mut P, size: WindowSize) {
        let mut queue = self.lock();
        let at = queue.pending.len();
        queue.resizes.push((at, size));
        pty.on_resize(size);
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

        if !drain_channel(el, state, shared) {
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

/// Drain the channel like `EventLoop::drain_recv_channel`, except that terminal
/// resizes go through the parser so that they keep their place in the output.
///
/// Returns `false` when a shutdown message was received.
fn drain_channel<T, U>(el: &mut EventLoop<T, U>, state: &mut State, shared: &Shared) -> bool
where
    T: tty::EventedPty + event::OnResize + Send + 'static,
    U: EventListener + Send + 'static,
{
    while let Some(msg) = el.rx.recv() {
        match msg {
            Msg::Input(input) => state.write_list.push_back(input),
            Msg::Resize(window_size) => el.pty.on_resize(window_size),
            Msg::ResizeTerminal(window_size) => shared.resize(&mut el.pty, window_size),
            Msg::Shutdown => return false,
        }
    }
    true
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
    /// Resizes taken from the queue with the current batch.
    resizes: Vec<(usize, WindowSize)>,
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
            resizes: Vec::new(),
        }
    }

    fn run(mut self, shared: &Shared) -> (U, ansi::Processor) {
        set_thread_qos();
        let mut batch = Vec::new();
        loop {
            self.spin(shared);
            match self.next_work(shared, &mut batch) {
                Work::Data => {
                    self.parse_in_order(&batch);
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
            if !queue.pending.is_empty() || !queue.resizes.is_empty() {
                std::mem::swap(&mut queue.pending, batch);
                std::mem::swap(&mut queue.resizes, &mut self.resizes);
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

    /// Parse a batch, applying the resizes that came with it at their offsets.
    fn parse_in_order(&mut self, bytes: &[u8]) {
        let resizes = std::mem::take(&mut self.resizes);
        let mut start = 0;
        for (i, &(at, size)) in resizes.iter().enumerate() {
            let at = at.min(bytes.len());
            if at > start {
                self.parse(&bytes[start..at]);
                start = at;
            }
            // Several resizes between the same bytes: only the last matters.
            if resizes.get(i + 1).is_some_and(|next| next.0.min(bytes.len()) == at) {
                continue;
            }
            self.resize(size);
        }
        if start < bytes.len() {
            self.parse(&bytes[start..]);
        }
        self.resizes = resizes;
        self.resizes.clear();
    }

    /// Resize the terminal. Output held back by a synchronized update was
    /// written for the old size, so it is drawn first.
    fn resize(&mut self, size: WindowSize) {
        let mut terminal = self.terminal.lock();
        if self.processor.sync_timeout().sync_timeout().is_some() {
            self.processor.stop_sync(&mut *terminal);
        }
        terminal.resize(term_size(size));
        drop(terminal);
        self.unreported = true;
        self.flush_wakeup(true);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::VoidListener;
    use crate::grid::Dimensions;
    use crate::index::{Column, Line};
    use crate::term::Config;
    use crate::term::test::TermSize;

    fn window(cols: u16, lines: u16) -> WindowSize {
        WindowSize { num_cols: cols, num_lines: lines, cell_width: 8, cell_height: 16 }
    }

    fn text(term: &Term<VoidListener>) -> Vec<String> {
        let grid = term.grid();
        (grid.topmost_line().0..=grid.bottommost_line().0)
            .map(|line| {
                let row = &grid[Line(line)];
                let s: String = (0..grid.columns()).map(|c| row[Column(c)].c).collect();
                s.trim_end().to_owned()
            })
            .collect()
    }

    /// A redraw like a full-screen program sends: inside a synchronized
    /// update, each word placed with an absolute column, laid out for `cols`.
    fn redraw(cols: usize) -> Vec<u8> {
        let words = "one two three four five six seven eight nine ten eleven twelve".split(' ');
        let mut out = b"\x1b[?2026h\x1b[H\x1b[2J".to_vec();
        let mut col = 0;
        for word in words {
            if col + word.len() >= cols {
                out.extend_from_slice(b"\r\n");
                col = 0;
            }
            out.extend_from_slice(format!("\x1b[{}G{word}", col + 1).as_bytes());
            col += word.len() + 1;
        }
        out
    }

    #[test]
    fn resize_waits_for_the_output_read_before_it() {
        let frame = redraw(60);
        let end = b"\x1b[?2026l";

        // What the terminal must show: the redraw at the width it was written
        // for, then the resizes.
        let mut expected = Term::new(Config::default(), &TermSize::new(60, 6), VoidListener);
        let mut processor: ansi::Processor = ansi::Processor::new();
        processor.advance(&mut expected, &frame);
        processor.stop_sync(&mut expected);
        expected.resize(TermSize::new(20, 6));
        processor.advance(&mut expected, end);
        expected.resize(TermSize::new(60, 6));

        // The parser gets the redraw, then a resize to 20 columns asked for
        // while the redraw was still held back, then the end of the update,
        // then a resize back.
        let term = Term::new(Config::default(), &TermSize::new(60, 6), VoidListener);
        let term = Arc::new(FairMutex::new(term));
        let mut parser = Parser::new(term.clone(), VoidListener, ansi::Processor::new(), None);
        let mut batch = frame.clone();
        parser.resizes.push((batch.len(), window(20, 6)));
        batch.extend_from_slice(end);
        parser.resizes.push((batch.len(), window(60, 6)));
        parser.parse_in_order(&batch);
        assert_eq!(text(&term.lock()), text(&expected));

        // Resizing first, as the UI used to, parses the redraw at 20 columns:
        // words pile up at the right margin and wrap, and growing back spreads
        // them over the screen.
        let mut scattered = Term::new(Config::default(), &TermSize::new(60, 6), VoidListener);
        let mut processor: ansi::Processor = ansi::Processor::new();
        scattered.resize(TermSize::new(20, 6));
        processor.advance(&mut scattered, &frame);
        processor.advance(&mut scattered, end);
        scattered.resize(TermSize::new(60, 6));
        assert_ne!(text(&scattered), text(&expected));
        assert_eq!(text(&expected)[1..3], ["one two three four five six seven eight nine ten eleven", "twelve"]);
    }

    #[test]
    fn resizes_at_the_same_offset_apply_the_last() {
        let term = Term::new(Config::default(), &TermSize::new(30, 5), VoidListener);
        let term = Arc::new(FairMutex::new(term));
        let mut parser = Parser::new(term.clone(), VoidListener, ansi::Processor::new(), None);
        parser.resizes.extend([(3, window(10, 4)), (3, window(12, 3)), (99, window(14, 2))]);
        parser.parse_in_order(b"abcdef");
        let term = term.lock();
        assert_eq!((term.columns(), term.screen_lines()), (14, 2));
        assert!(text(&term).iter().any(|line| line == "abcdef"));
    }
}
