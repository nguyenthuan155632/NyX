//! A pane's terminal: the emulator core and what travels with it, shared
//! between the PTY consumer thread (which feeds it) and the UI thread (which
//! draws it and handles input) through a `nyx_pty::TermLock`.

use nyx_images::{Images, Waker};
use nyx_pty::{Sink, WindowSize, Writer};
use nyx_vt::{Rgb, Terminal};

use crate::config::Theme;

pub type SharedTerm = nyx_pty::TermLock<PaneTerm>;

pub struct PaneTerm {
    pub term: Terminal,
    /// Inline images (kitty graphics, iTerm2). Shares its store with the
    /// graphics handler installed in `term`; only used under this lock.
    pub images: Images,
    /// Replies to the program's queries go straight back from the thread
    /// that parsed the query, without a round trip through the UI.
    writer: Writer,
}

impl PaneTerm {
    pub fn new(
        cols: usize,
        lines: usize,
        config: nyx_vt::Config,
        theme: &Theme,
        image_budget: usize,
        wake: Waker,
        writer: Writer,
    ) -> Self {
        let mut term = Terminal::new(cols, lines, config);
        let rgb = |c: [u8; 3]| Rgb::new(c[0], c[1], c[2]);
        let table = theme.table.map(rgb);
        term.palette_mut().set_theme(
            &table,
            rgb(theme.fg),
            rgb(theme.bg),
            Some(rgb(theme.cursor)),
        );
        let images = Images::with_budget(image_budget);
        images.attach(&mut term);
        // Called from the decoder thread; the UI then calls `poll_images`.
        images.set_waker(Some(wake));
        Self {
            term,
            images,
            writer,
        }
    }

    /// Sends what the terminal wants to tell the program (answers to
    /// queries, size reports, image replies, in order). Call after anything
    /// that may queue replies.
    pub fn flush_replies(&mut self) {
        if self.images.has_replies(&self.term) {
            let _ = self.writer.write(self.images.take_replies(&mut self.term));
        }
    }

    /// Cell size in pixels, for image placement and size reports.
    pub fn set_cell_size(&mut self, width: u16, height: u16) {
        if width == 0 || height == 0 {
            return;
        }
        self.term.set_cell_size_px(width, height);
        self.images.set_cell_size(u32::from(width), u32::from(height));
    }

    /// Applies images decoded in the background; true if the pane should
    /// be redrawn.
    pub fn poll_images(&mut self) -> bool {
        let redraw = self.images.poll(&mut self.term);
        self.flush_replies();
        redraw
    }

    /// "Clear scrollback": the scrollback and, on the main screen, the
    /// visible text too, leaving the cursor at the top left; images anchored
    /// to either go with them. The screen is
    /// erased in place (ED 0 from the home position) rather than with ED 2,
    /// which would move it into the scrollback just cleared; the shell then
    /// gets a form feed and redraws its prompt on the empty screen.
    pub fn clear_scrollback(&mut self) {
        clear_scrollback(&mut self.term);
        self.images.sync(&mut self.term);
    }
}

fn clear_scrollback(term: &mut Terminal) {
    if !term.is_alt_screen() {
        term.advance(b"\x1b[H\x1b[J");
    }
    term.clear_history();
}

impl Sink for PaneTerm {
    fn advance(&mut self, bytes: &[u8]) {
        self.images.advance(&mut self.term, bytes);
        self.flush_replies();
    }

    /// Called by the PTY consumer at the point of the output stream where
    /// the new size reached the PTY: everything before was written for the
    /// old size and has been parsed at it, so a redraw caught mid-resize
    /// keeps its layout.
    fn resize(&mut self, size: WindowSize) {
        let (cols, rows) = (usize::from(size.cols), usize::from(size.rows));
        if cols == 0 || rows == 0 {
            return;
        }
        self.set_cell_size(size.pixel_width / size.cols, size.pixel_height / size.rows);
        self.term.resize(cols, rows);
        self.images.sync(&mut self.term);
        self.flush_replies();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shell answers the form feed sent after "Clear scrollback" with
    /// ED 2, which moves what is on screen into the scrollback; the screen
    /// must already be empty by then.
    #[test]
    fn clear_scrollback_leaves_nothing_to_scroll_back_to() {
        let mut term = Terminal::new(20, 5, nyx_vt::Config::default());
        for i in 0..30 {
            term.advance(format!("line {i}\r\n").as_bytes());
        }
        term.advance(b"$ ");
        assert!(term.history_len() > 0);
        clear_scrollback(&mut term);
        assert_eq!(term.history_len(), 0);
        // The shell's clear-screen and new prompt.
        term.advance(b"\x1b[H\x1b[2J$ ");
        assert_eq!(term.history_len(), 0);
        assert_eq!(term.cursor().line, 0);
    }
}
