# Porting Nyx from `alacritty_terminal::{tty, event_loop}` to `nyx-pty`

`nyx-pty` replaces the PTY half of `alacritty_terminal`: `tty::new`,
`tty::Options`/`tty::Shell`, `EventLoop`, `EventLoopSender`/`Msg`,
`FairMutex` and the `Wakeup`/`ChildExit`/`Exit` events. Everything else that
`Term` used to emit (title, clipboard, `PtyWrite` replies, colour queries) now
comes from `nyx-vt`.

## Types

| Today | With nyx-pty |
|---|---|
| `tty::Options { shell, working_directory, env, drain_on_exit }` | `nyx_pty::Command` (builder) |
| `tty::Shell::new(program, args)` from `cfg.shell` | `Command::from_line(&cfg.shell)` (same splitting on whitespace, run as written) |
| no `shell` (default: `/usr/bin/login -flp $USER /bin/zsh -fc "exec -a -zsh $SHELL"`) | `Command::shell()` — `$SHELL` as a login shell, started directly (`Login::Direct`); `Login::Wrapper` keeps the old `login` path |
| `alacritty_terminal::event::WindowSize { num_cols, num_lines, cell_width, cell_height }` | `WindowSize::with_cells(cols, rows, cell_w, cell_h)`; before the window exists `WindowSize::new(cols, rows)` (pixels 0) |
| `tty::Pty` | `nyx_pty::Pty` (owns the child, the master and the I/O thread) |
| `Arc<FairMutex<Term<Listener>>>` | `Arc<TermLock<T>>` where `T: nyx_pty::Sink` (`fn advance(&mut self, &[u8])`, and `fn resize(&mut self, WindowSize)`, called where a resize took effect in the stream) — the nyx-vt terminal |
| `EventLoop::new(term, listener, pty, false, false)?.spawn()` | `pty.attach(term.clone(), move \|ev\| …)?` |
| `EventLoopSender` | `Pty` itself, or a cloneable `nyx_pty::Writer` (`pty.writer()`) for other threads and for nyx-vt's replies |
| `sender.send(Msg::Input(bytes))` | `pty.write(bytes)` — same `Into<Cow<'static, [u8]>>`; never blocks; `Err(WriteError::Full)` past 64 MiB queued |
| `sender.send(Msg::Resize(size))` | `pty.resize(size)`; the sink's `resize` then resizes the grid after the output read at the old size |
| `sender.send(Msg::Shutdown)` in `Drop for Pane` | nothing: dropping the `Pty` hangs up and returns at once |
| `TermEvent::Wakeup` | `nyx_pty::Event::Wakeup` (coalesced: at most one per 4 ms, always one after the last output) |
| `TermEvent::ChildExit(status)` / `TermEvent::Exit` | `nyx_pty::Event::Exit(Option<ExitStatus>)`, once, after all output was fed to the terminal |
| `pty.child().id()` | `pty.pid()`; `pty.shell_pid()` is the shell even under `login` |
| `git::shell_cwd(pid)` (proc_pidinfo + `login` special case) | `pty.shell_cwd()`, or `nyx_pty::process_cwd(pid)` from the git worker |
| — | `pty.foreground_name()`, `pty.foreground_cwd()`, `pty.foreground_pgrp()` |

## `startup.rs`

```rust
pub fn command(cfg: &Config, cwd: Option<PathBuf>) -> nyx_pty::Command {
    let mut cmd = cfg
        .shell
        .as_deref()
        .and_then(nyx_pty::Command::from_line)
        .unwrap_or_else(nyx_pty::Command::shell);
    if let Some(dir) = cwd {
        cmd.cwd(dir); // falls back to $HOME when not a directory, as before
    }
    // Today Nyx sets TERM_PROGRAM=nyx; the crate default is "Nyx".
    cmd.term_program(Some(("nyx", Some(env!("CARGO_PKG_VERSION")))));
    cmd
}

// Early::start
let size = nyx_pty::WindowSize::new(grid.0 as u16, grid.1 as u16);
let pty = nyx_pty::Pty::spawn(&command(cfg, None), size, nyx_pty::Options::default()).ok();
```

Output produced before the window exists waits in the PTY's buffer (1 MiB by
default; when it is full the shell simply blocks), so there is no need to
start a reader early any more: `Early` just keeps the `Pty`.

## `main.rs`

```rust
struct Pane {
    term: Arc<TermLock<PaneTerm>>,
    pty: nyx_pty::Pty,          // replaces `sender` and `pid`
    // …
}
// No Drop impl needed.

impl Pane {
    fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let _ = self.pty.write(bytes);
    }
    fn resize(&mut self, grid: (usize, usize), metrics: CellMetrics) {
        if grid == self.grid { return; }
        self.grid = grid;
        // The grid follows in `Sink::resize`, in order with the output.
        self.pty.resize(window_size(grid, metrics));
    }
}

fn window_size(grid: (usize, usize), m: CellMetrics) -> nyx_pty::WindowSize {
    nyx_pty::WindowSize::with_cells(grid.0 as u16, grid.1 as u16, m.cell_w as u16, m.cell_h as u16)
}

// spawn_pane
let pty = nyx_pty::Pty::spawn(&startup::command(&self.config, cwd), window_size(grid, metrics), Options::default())?;
self.start_pane(window, id, grid, rect, pty)

// start_pane (also used for the early shell)
// A sink that owns the terminal and a `pty.writer()` for its replies.
let term = Arc::new(TermLock::new(PaneTerm::new(/* … */, pty.writer())));
let proxy = self.proxy.clone();
pty.attach(term.clone(), move |ev| {
    let _ = proxy.send_event(UserEvent::Pty(id, ev));
})?;

// terminal_event
UserEvent::Pty(id, nyx_pty::Event::Exit(_)) => self.close_pane(event_loop, id),
UserEvent::Pty(id, nyx_pty::Event::Wakeup) => { /* request_redraw, as for TermEvent::Wakeup */ }

// pane_cwd
pane.pty.shell_cwd().or_else(|| pane.git.cwd.clone())
```

The early shell is adopted exactly as before: `start_pane` with the `Pty` from
`Early`, then `force_resize` once the first window knows its grid (the PTY
still has the provisional size; `resize` applies it and the shell gets
SIGWINCH).

`git.rs`: `GitRequest { pid }` can carry `pty.shell_pid()`; `shell_cwd(pid)`
becomes `nyx_pty::process_cwd(pid)` and the `login` / `first_child` special
case goes away with the direct login shell (`shell_pid()` still handles the
`login` wrapper if it is chosen).

## Locking

`TermLock::lock()` is what the renderer and the UI use. The PTY consumer
takes the same lock for at most 256 KiB per acquisition, in 16 KiB chunks,
checks between chunks whether anyone is waiting in `lock()`, lets go if so,
and does not take the lock back until the waiters are through. Measured in
`renderer_is_never_starved`: worst wait 18–60 µs over 250 acquisitions
during a `yes` flood (mean under 1 µs). `try_lock()` exists for code that must not wait at all.

Callers that want their own mutex can use `pty.attach_unlocked(sink, events)`:
the sink is then called without any lock, in the same chunks.

## Behaviour changes to be aware of

* Default shell starts directly as a login shell (`-zsh`), not via
  `/usr/bin/login`: measured 4–5 ms instead of 37–52 ms from spawn to the
  first output of `zsh -f -c 'printf x'`; no "Last login" / "You have mail."
  lines; the shell is the session leader (under `login` it is a child of a
  root-owned `login` process); no login record is written by `login(1)`.
  The environment the shell sees is the same (`login -p` preserves it). Set
  `cmd.login(Login::Wrapper)` to get the old path back.
* `LANG`/`LC_CTYPE`: when none of `LC_ALL`, `LC_CTYPE`, `LANG` is set (Nyx
  launched from Finder or the Dock), `LC_CTYPE=UTF-8` is added. Pass
  `cmd.locale_fallback(Some("en_US.UTF-8"))` (e.g. from `sys-locale`) to set
  a full `LANG` instead.
* Variables describing a parent terminal are removed when Nyx was started
  from one: `LINES`, `COLUMNS`, `TERM_SESSION_ID`, `TERM_PROGRAM_VERSION`,
  `WINDOWID`, `VTE_VERSION`, `TMUX`, `TMUX_PANE`, `STY`, `LC_TERMINAL*` and
  `GHOSTTY_*`, `ITERM_*`, `KITTY_*`, `ALACRITTY_*`, `WEZTERM_*`.
* A child still alive 3 s after its pane closed (it ignored SIGHUP) gets
  SIGKILL; `Options::kill_grace = None` disables that.
* Children are reaped by one process-wide thread (kqueue `EVFILT_PROC`,
  `waitpid(pid)`): no SIGCHLD handler is installed, and nothing else in the
  app may `waitpid(-1)` (it would steal the status; the pane then gets
  `Exit(None)`).

## Tests

`tests/event_loop.rs` maps onto `nyx-pty/tests/pty.rs`:

| event_loop.rs | nyx-pty |
|---|---|
| `same_grid_as_upstream_through_a_real_pty` | byte-exact `bulk_output_arrives_complete_and_in_order` (+ `bulk_output_through_a_cooked_tty`); the grid comparison belongs to nyx-vt |
| `shutdown_while_child_is_silent` | `shutdown_while_child_is_silent` |
| `shutdown_during_a_flood` | `shutdown_during_a_flood`, `drop_returns_at_once` |
| `reader_releases_the_pty_for_background_holders` | `background_holder_sees_the_hangup` |
| `child_exit_is_reported_after_its_output` | `exit_status_comes_after_the_last_output`, `exit_waits_for_a_large_final_burst` |
| `input_reaches_the_child_and_its_output_comes_back` | `typed_input_is_echoed_and_answered`, `multi_megabyte_paste_comes_back_intact`, `cooked_paste_comes_back_line_by_line` |
| `resize_reaches_the_child` | `resize_reaches_the_child`, `sigwinch_reaches_the_foreground_job` |
