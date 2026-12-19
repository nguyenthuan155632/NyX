//! Feeds arbitrary bytes to a terminal. The first bytes choose the size,
//! the configuration and how the rest is split and interleaved with
//! resizes, so one corpus explores all of them.
//!
//! Run with `cargo fuzz run advance` from this directory.

#![no_main]

use libfuzzer_sys::fuzz_target;
use nyx_vt::{
    Config, GraphicsCommand, GraphicsContext, GraphicsHandler, GraphicsProtocol, Point, Quirks,
    Scroll, SelectionKind, Side, Terminal,
};

/// Places an image for every payload so placement bookkeeping is fuzzed too.
struct Placer {
    n: u32,
}

impl GraphicsHandler for Placer {
    fn begin(&mut self, _: GraphicsProtocol, _: &GraphicsContext) {}

    fn data(&mut self, chunk: &[u8]) {
        self.n = self.n.wrapping_add(chunk.len() as u32);
    }

    fn end(&mut self, aborted: bool, out: &mut Vec<GraphicsCommand>) {
        if !aborted {
            out.push(GraphicsCommand::Place {
                image_id: self.n % 4,
                placement_id: self.n % 3,
                cols: (self.n % 50) as u16,
                rows: (self.n % 30) as u16,
                offset_px: (0, 0),
                z: (self.n % 5) as i32 - 2,
                move_cursor: self.n % 2 == 0,
            });
        }
    }
}

/// Reads bytes from the front of the input as control values.
struct Header<'a> {
    data: &'a [u8],
}

impl Header<'_> {
    fn byte(&mut self) -> u8 {
        match self.data.split_first() {
            Some((&b, rest)) => {
                self.data = rest;
                b
            }
            None => 0,
        }
    }
}

fn size(b: u8) -> usize {
    // Mostly small sizes, where edge cases live; 0 is clamped to 1.
    match b % 8 {
        0 => 1,
        1 => 2,
        7 => 80 + b as usize / 8,
        _ => (b as usize % 24) + 1,
    }
}

fn read_back(t: &mut Terminal, salt: u8) {
    let (cols, lines) = (t.cols(), t.lines());
    let c = t.cursor();
    assert!(c.col < cols && c.line < lines);
    let hist = t.history_len() as i32;
    for line in -hist..lines as i32 {
        let row = t.row(line).expect("row in range");
        assert_eq!(row.cells().len(), cols);
        for cell in row.cells() {
            let _ = row.extra(cell);
        }
    }
    if let nyx_vt::Damage::Rows(rows) = t.damage() {
        rows.for_each(|y| assert!(y < lines));
    }
    let _ = t.visible_placements().count();
    let p = Point::new(
        salt as i32 % (lines as i32 + hist + 1) - hist,
        salt as usize % cols,
    );
    let _ = t.link_at(p);
    t.start_selection(SelectionKind::Semantic, p, Side::Left);
    t.update_selection(Point::new(lines as i32 - 1, cols - 1), Side::Right);
    let _ = t.selection_to_string();
    let _ = t.take_replies();
    let _ = t.drain_events().count();
    t.reset_damage();
}

fuzz_target!(|data: &[u8]| {
    let mut h = Header { data };
    let cols = size(h.byte());
    let lines = size(h.byte());
    let flags = u16::from_le_bytes([h.byte(), h.byte()]);
    let split = h.byte();
    let resize_every = h.byte();
    let bit = |i: u16| flags & (1 << i) != 0;
    let quirks = Quirks {
        index_keeps_pending_wrap: bit(0),
        last_column_write_clears_wrap: bit(1),
        drop_stray_c1_bytes: bit(2),
        delete_lines_at_top_saves_history: bit(3),
        clear_screen_always_saves_a_row: bit(4),
        cursor_motion_ignores_margins: bit(5),
        resize_lines_first: bit(6),
        ignore_c1_controls: bit(7),
        restore_keeps_origin_mode: bit(8),
        cbt_needs_tab_stop: bit(9),
        origin_reset_keeps_cursor: bit(10),
        locking_shift_is_global: bit(11),
        edits_keep_wide_halves: bit(12),
        ..Quirks::default()
    };
    let config = Config {
        quirks,
        kitty_keyboard: bit(13),
        allow_clipboard_read: bit(14),
        scrollback: if bit(15) { 3 } else { 100 },
        max_string_len: 1 << 16,
        ..Config::default()
    };
    let mut t = Terminal::new(cols, lines, config);
    t.set_cell_size_px(8, 16);
    if split & 0x80 != 0 {
        t.set_graphics_handler(Some(Box::new(Placer { n: 0 })));
    }

    // Split the rest into pieces of 1..=chunk bytes; between pieces, now
    // and then resize (from the following byte) or scroll the view.
    let chunk = (split & 0x7f) as usize + 1;
    let mut rest = h.data;
    let mut step = 0usize;
    while !rest.is_empty() {
        let k = chunk.min(rest.len());
        t.advance(&rest[..k]);
        let last = rest[k - 1];
        rest = &rest[k..];
        step += 1;
        if resize_every != 0 && step % resize_every as usize == 0 {
            match last % 4 {
                0 => t.resize(size(last), size(last.rotate_left(3))),
                1 => t.resize(1, 1),
                2 => t.scroll_display(Scroll::Delta(last as i32 % 7 - 3)),
                _ => t.resize(cols, lines),
            }
        }
        if step % 64 == 0 {
            read_back(&mut t, last);
        }
    }
    read_back(&mut t, split);
    t.resize(1, 1);
    t.resize(cols, lines);
    read_back(&mut t, resize_every);
});
