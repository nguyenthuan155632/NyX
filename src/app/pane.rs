use super::*;

/// The status-bar lookups of a pane: at most one in flight, and at most one
/// more wanted while it is.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct GitRequests {
    in_flight: bool,
    again: Option<git::Ask>,
}

impl GitRequests {
    /// A lookup is wanted; true when it is to be sent now. While one is in
    /// flight, remember to send another when it returns.
    pub(crate) fn want(&mut self, ask: git::Ask) -> bool {
        if self.in_flight {
            self.again = self.again.max(Some(ask));
            false
        } else {
            self.in_flight = true;
            true
        }
    }

    /// The lookup in flight returned; what another is to ask that is to be
    /// sent now (and is then in flight).
    pub(crate) fn done(&mut self) -> Option<git::Ask> {
        let again = self.again.take();
        self.in_flight = again.is_some();
        again
    }
}

impl Pane {
    /// The kind of tab this pane makes when it is the tab's first (see
    /// `groups::kind`).
    pub(super) fn kind(&self) -> groups::Kind {
        if self.web.is_some() {
            groups::Kind::Web
        } else if groups::opens_file(self.editor) {
            groups::Kind::File
        } else {
            groups::Kind::Session
        }
    }

    /// What the pane's file is, when NyX opened the pane on a file it can
    /// preview: in its editor, or `nyx view` on an image.
    pub(super) fn previewable(&self) -> Option<(preview::Kind, &Path)> {
        let path = self.path.as_deref().filter(|_| self.editor.is_some() && !self.ended)?;
        Some((preview::Kind::of(path)?, path))
    }

    /// The file this pane's editor has open: what NyX's own editor reported
    /// (`nyx edit` typed at a prompt, or a restored editor), else the file
    /// NyX started an editor on. `None` when no editor runs in it.
    pub(super) fn editor_file(&self) -> Option<&Path> {
        editor_file(!self.ended && self.editing, !self.ended && self.editor.is_some(), self.edit_file.as_deref(), self.path.as_deref())
    }
}

/// The file open in a pane's editor: `reported` by NyX's own editor while
/// it runs (`editing`), else `path`, the file NyX started an `editor` on.
pub(crate) fn editor_file<'a>(editing: bool, editor: bool, reported: Option<&'a Path>, path: Option<&'a Path>) -> Option<&'a Path> {
    if !(editing || editor) {
        return None;
    }
    reported.filter(|_| editing).or(path)
}

/// Whether `a` and `b` name the same file: the same path, or, on disk,
/// the same file (device and inode) through a symlink, a different case or
/// Unicode spelling the volume ignores, or another hard link.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    if a == b {
        return true;
    }
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

/// A program that ends sooner than this after starting keeps its pane open,
/// so that a broken `shell` setting shows its error instead of the window
/// (and, with one window, the app) vanishing.
pub(super) const EARLY_EXIT: Duration = Duration::from_secs(1);

/// What a pane whose program ended early shows.
pub(crate) fn exit_notice(status: Option<std::process::ExitStatus>) -> String {
    use std::os::unix::process::ExitStatusExt;
    match status {
        Some(s) if s.code().is_some() => format!("[process exited: code {}]", s.code().unwrap_or(0)),
        Some(s) if s.signal().is_some() => format!("[process exited: signal {}]", s.signal().unwrap_or(0)),
        _ => "[process exited]".into(),
    }
}

/// Shows `text` at the end of the pane, marks it ended and hides the
/// cursor; any key closes it from then on.
pub(super) fn end_pane(pane: &mut Pane, text: &str) {
    pane.ended = true;
    let text = format!("\r\n\x1b[0;1m{text}\x1b[0m\r\n[press any key to close this pane]\x1b[?25l");
    pane.term.lock().term.advance(text.replace('\n', "\r\n").replace("\r\r", "\r").as_bytes());
}

/// The editor the pane knew of is not there any more (the editor mode
/// went on or off, or a command started or finished): drop what it said,
/// and whether it was NyX's own.
pub(super) fn forget_editor(pane: &mut Pane) {
    pane.asking = false;
    pane.edit_file = None;
    pane.edit_pos = None;
    pane.edit_door = None;
    pane.modified = false;
    pane.own_editor = None;
}

/// This program's executable, resolved, to tell `nyx edit` run in a pane.
/// Looked up again while it cannot be resolved.
pub(super) fn own_exe() -> Option<&'static Path> {
    static EXE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    if let Some(exe) = EXE.get() {
        return Some(exe);
    }
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    Some(EXE.get_or_init(|| exe))
}

/// How long an answer of `App::own_editor` holds while the foreground
/// process group stays the same.
pub(super) const TRUST_FOR: Duration = Duration::from_secs(1);

/// Whether one of the foreground group's `members` (as
/// `Pty::foreground_members` gives them) runs the executable `own`: the
/// group's leader or not, so `nyx edit` run by git (`$GIT_EDITOR`), a
/// wrapper script, a subshell, `caffeinate` or `sudo` counts. Under `sudo`
/// it runs as root, but it is still this program reporting about the file
/// it edits.
pub(crate) fn runs_own_exe(members: &[(u32, Option<PathBuf>)], own: &Path) -> bool {
    members.iter().filter_map(|(_, exe)| exe.as_deref()).any(|exe| exe == own || exe.canonicalize().is_ok_and(|e| e == own))
}

/// The problems in the config file, as shown in the first pane.
pub(crate) fn config_notice(warnings: &[String]) -> String {
    let mut text = String::from("\x1b[33mnyx: some settings in ~/.config/nyx/config.toml were skipped:\r\n");
    for warning in warnings {
        // The warnings escape what they quote from the file; anything left
        // that a terminal would act on is dropped.
        let warning: String = warning.chars().filter(|c| !c.is_control()).collect();
        text.push_str(&format!("  - {warning}\r\n"));
    }
    text.push_str("\x1b[0m\r\n");
    text
}

impl Pane {
    pub(super) fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let _ = self.pty.write(bytes);
    }

    /// The same for what a person typed, pasted or said.
    pub(super) fn type_in(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        self.kept.typed.borrow_mut().put(&bytes);
        self.kept.typed_at.set(Some(Instant::now()));
        self.write(bytes);
    }

    pub(super) fn mode(&self) -> TermMode {
        self.term.lock().term.mode()
    }

    /// Resize the PTY, only if the grid or the cell's pixel size really
    /// changes. A pixel-only change (moving to a display of another scale)
    /// still goes to the PTY, so TIOCGWINSZ reports the new pixel size.
    ///
    /// The terminal's grid follows from the PTY consumer
    /// (`PaneTerm::resize`), after the output already read has been parsed:
    /// the program wrote that for the old size. Resizing the grid here at
    /// once would parse it at the new size, and a full-screen redraw caught
    /// that way (easy with a few quick font size changes) lands scattered
    /// over the screen and stays so in the scrollback.
    pub(super) fn resize(&mut self, grid: (usize, usize), metrics: CellMetrics) {
        let cell_px = (metrics.cell_w as u16, metrics.cell_h as u16);
        self.term.lock().set_cell_size(cell_px.0, cell_px.1);
        if grid == self.grid && cell_px == self.cell_px {
            return;
        }
        self.grid = grid;
        self.cell_px = cell_px;
        self.pty.resize(window_size(grid, metrics));
    }

    /// Resize even when the grid looks unchanged: the PTY may still have a
    /// provisional size from before the window existed.
    pub(super) fn force_resize(&mut self, grid: (usize, usize), metrics: CellMetrics) {
        self.grid = (0, 0);
        self.resize(grid, metrics);
    }

    /// Cell under window position (x, y): (column, row, side), clamped to the grid.
    pub(super) fn mouse_cell(&self, m: CellMetrics, x: f32, y: f32) -> (usize, usize, Side) {
        let cx = ((x - self.rect.x) / m.cell_w).max(0.0);
        let cy = ((y - self.rect.y) / m.cell_h).max(0.0);
        let (cols, lines) = self.grid;
        let col = cx as usize;
        let side = if col >= cols || cx.fract() >= 0.5 {
            Side::Right
        } else {
            Side::Left
        };
        (col.min(cols - 1), (cy as usize).min(lines - 1), side)
    }

    /// Grid point of a visible cell. The terminal may still have its old size
    /// for a moment after a resize, so the cell is clamped to it.
    pub(super) fn grid_point(&self, col: usize, row: usize) -> Point {
        let guard = self.term.lock();
        let term = &guard.term;
        let col = col.min(term.cols().saturating_sub(1));
        let row = row.min(term.lines().saturating_sub(1));
        Point::new(row as i32 - term.display_offset() as i32, col)
    }

    /// Report a mouse event at `cell`; `pos` is the pointer in window
    /// pixels, for the pixel reports of mode 1016.
    pub(super) fn report(&self, button: u8, pressed: bool, cell: (usize, usize), pos: (f32, f32), mods: ModifiersState) {
        self.report_n(button, pressed, 1, cell, pos, mods);
    }

    /// The same report `count` times, in one write: the program reads the
    /// wheel reports of one event together and draws once for them.
    pub(super) fn report_n(&self, button: u8, pressed: bool, count: usize, cell: (usize, usize), pos: (f32, f32), mods: ModifiersState) {
        let mode = self.mode();
        let pixel = (
            report_pixel(pos.0, self.rect.x, self.grid.0, self.cell_px.0),
            report_pixel(pos.1, self.rect.y, self.grid.1, self.cell_px.1),
        );
        if let Some(bytes) = input::mouse_reports(button, pressed, count, cell, pixel, mods, mode) {
            self.write(bytes);
        }
    }

    /// Tells the program whether it has the keys. Nobody typed that: it stays when
    /// a draft before it is taken back.
    pub(super) fn focus_report(&self, focused: bool) {
        if self.mode().contains(TermMode::FOCUS_IN_OUT) {
            let _ = self.pty.writer().write(if focused {
                &b"\x1b[I"[..]
            } else {
                &b"\x1b[O"[..]
            });
        }
    }
}
