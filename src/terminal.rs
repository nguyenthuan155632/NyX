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

    /// Drops the scrollback, and the images anchored to it.
    pub fn clear_history(&mut self) {
        self.term.clear_history();
        self.images.sync(&mut self.term);
    }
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
