//! Pseudo-terminal spawning and I/O for NyX.
//!
//! [`Pty::spawn`] opens a PTY, starts a [`Command`] on it as a session leader
//! and starts reading its output into a bounded buffer. [`Pty::attach`] then
//! feeds that output, in order, to a [`Sink`] (the terminal emulator) behind a
//! [`TermLock`] that the renderer can always get into, and reports coalesced
//! [`Event`]s to the UI. Input goes through [`Pty::write`] / [`Writer`] and
//! never blocks; [`Pty::resize`] sets the size. Dropping the `Pty` hangs up
//! the terminal and never waits.
//!
//! ```no_run
//! use std::sync::Arc;
//! use nyx_pty::{Command, Event, Options, Pty, TermLock, WindowSize};
//!
//! let pty = Pty::spawn(&Command::shell(), WindowSize::new(80, 24), Options::default())?;
//! let term = Arc::new(TermLock::new(|bytes: &[u8]| {
//!     // parse `bytes`
//!     let _ = bytes;
//! }));
//! pty.attach(term.clone(), |event| match event {
//!     Event::Wakeup => { /* request a redraw */ }
//!     Event::Exit(_status) => { /* close the pane */ }
//! })?;
//! pty.write(b"ls\r".as_slice())?;
//! pty.resize(WindowSize::with_cells(100, 30, 9, 18));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Only macOS is supported: the crate relies on kqueue, `posix_spawn`
//! extensions and libproc. On other systems it compiles to nothing.

#![cfg(target_os = "macos")]

mod command;
mod guarded;
mod lock;
mod procinfo;
mod pty;
mod reaper;
mod ring;
mod spawn;
mod sys;

pub use command::{Command, Login};
pub use guarded::{Fate, Reader, Sent};
pub use lock::{TermGuard, TermLock};
pub use procinfo::{
    all_pids, child_pids, group_name, group_pids, is_starting, is_zombie, process_args, process_cwd, process_env, process_name,
    process_parent, process_path, process_started, process_terminal, terminal_pgrp,
};
pub use pty::{Event, Options, Pty, Sink, WindowSize, WriteError, Writer};
pub use spawn::spawn_lock;

/// Number of open descriptors in this process; for leak checks in tests.
pub fn open_fd_count() -> usize {
    sys::open_fd_count()
}
