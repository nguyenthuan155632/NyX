//! A pane's terminal: the emulator core and what travels with it, shared
//! between the PTY consumer thread (which feeds it) and the UI thread (which
//! draws it and handles input) through a `nyx_pty::TermLock`.

use nyx_pty::{Sink, WindowSize, Writer};
use nyx_vt::{Rgb, Terminal};

use crate::config::Theme;
use crate::images::Images;

pub type SharedTerm = nyx_pty::TermLock<PaneTerm>;

pub struct PaneTerm {
    pub term: Terminal,
    /// Inline image state; see `images.rs`.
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
        images: Images,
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
        let mut this = Self {
            term,
            images,
            writer,
        };
        this.images.attach(&mut this.term);
        this
    }

    /// Sends what the terminal wants to tell the program (answers to
    /// queries, size reports). Call after anything that may queue replies.
    pub fn flush_replies(&mut self) {
        if self.term.has_replies() {
            let _ = self.writer.write(self.term.take_replies());
        }
    }
}

impl Sink for PaneTerm {
    fn advance(&mut self, bytes: &[u8]) {
        self.term.advance(bytes);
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
        if size.pixel_width > 0 && size.pixel_height > 0 {
            self.term
                .set_cell_size_px(size.pixel_width / size.cols, size.pixel_height / size.rows);
        }
        self.term.resize(cols, rows);
        self.flush_replies();
    }
}
