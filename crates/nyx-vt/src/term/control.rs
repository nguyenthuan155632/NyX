//! C0/C1 controls, escape sequences and CSI sequences.

use crate::cell::{Cell, Flags, UnderlineStyle};
use crate::charset::Charset;
use crate::color::Color;
use crate::event::Event;
use crate::modes::{TermMode, kitty};
use crate::parser::{Params, Sequence};

use super::{CursorShape, SavedCursor, Sync, Terminal};

/// DECRQM answers.
const MODE_UNKNOWN: u8 = 0;
const MODE_SET: u8 = 1;
const MODE_RESET: u8 = 2;

const KITTY_STACK_MAX: usize = 16;
/// Titles kept by `CSI 22 t` (xterm keeps 10).
const TITLE_STACK_MAX: usize = 10;
/// Bytes of a title kept on the title stack; longer titles are cut.
const TITLE_STACK_TITLE_MAX: usize = 4096;

impl Terminal {
    // ----- C0 / C1 ------------------------------------------------------

    pub(crate) fn execute_control(&mut self, b: u8) {
        match b {
            0x07 => self.events.push(Event::Bell),
            0x08 => {
                let c = &mut self.scr_mut().cursor;
                if c.x > 0 {
                    c.x -= 1;
                    c.pending_wrap = false;
                }
            }
            0x09 => self.tab_forward(1, true),
            0x0A..=0x0C => {
                self.linefeed();
                if self.mode.contains(TermMode::LINE_FEED_NEW_LINE) {
                    self.carriage_return();
                }
            }
            0x0D => self.carriage_return(),
            0x0E => self.scr_mut().cursor.charsets.gl = 1,
            0x0F => self.scr_mut().cursor.charsets.gl = 0,
            // C1 (only reachable as U+0080..U+009F).
            0x84 => self.index(),
            0x85 => {
                self.linefeed();
                self.carriage_return();
            }
            0x88 => self.set_tab_stop(),
            0x8D => self.reverse_index(),
            0x8E => self.scr_mut().cursor.charsets.single = Some(2),
            0x8F => self.scr_mut().cursor.charsets.single = Some(3),
            0x9A => self.primary_device_attributes(),
            _ => {}
        }
    }

    fn carriage_return(&mut self) {
        let c = &mut self.scr_mut().cursor;
        c.x = 0;
        c.pending_wrap = false;
    }

    /// LF, VT, FF: down one line, scrolling at the bottom margin.
    fn linefeed(&mut self) {
        self.index();
    }

    /// IND.
    pub(crate) fn index(&mut self) {
        self.index_raw();
        if !self.config.quirks.index_keeps_pending_wrap {
            self.scr_mut().cursor.pending_wrap = false;
        }
    }

    /// Move down one line, scrolling the region if at its bottom.
    pub(crate) fn index_raw(&mut self) {
        let y = self.scr().cursor.y;
        if y + 1 == self.bottom {
            // Fast path for the common case: the whole main screen scrolls
            // one line into history with nothing attached to the rows.
            if self.active == 0
                && self.top == 0
                && self.bottom == self.lines
                && self.selection.is_none()
                && self.screens[0].placements.is_empty()
            {
                let blank = self.blank();
                self.screens[0]
                    .grid
                    .scroll_up(0, self.lines, 1, blank, true);
                self.full_damage = true;
                return;
            }
            self.scroll_up_from(self.top, 1);
        } else if y + 1 < self.lines {
            self.scr_mut().cursor.y = y + 1;
        }
    }

    /// RI.
    fn reverse_index(&mut self) {
        let y = self.scr().cursor.y;
        if y == self.top {
            self.scroll_down_from(self.top, 1);
        } else if y > 0 {
            self.scr_mut().cursor.y = y - 1;
        }
        if !self.config.quirks.index_keeps_pending_wrap {
            self.scr_mut().cursor.pending_wrap = false;
        }
    }

    // ----- scrolling ----------------------------------------------------

    /// Scroll lines `top..self.bottom` up by `n`.
    pub(crate) fn scroll_up_from(&mut self, top: usize, n: usize) {
        let bottom = self.bottom;
        if top >= bottom {
            return;
        }
        let n = n.min(bottom - top);
        let keep = self.active == 0 && top == 0;
        let blank = self.blank();
        let lines = self.lines;
        let scr = &mut self.screens[self.active & 1];
        let before = scr.grid.scrolled();
        scr.grid.scroll_up(top, bottom, n, blank, keep);
        let after = scr.grid.scrolled();
        let oldest = scr.grid.oldest_abs();
        if keep {
            if !scr.placements.is_empty() {
                scr.placements.evict_before(oldest);
            }
            if bottom < lines {
                // Rows below the region stayed put while their numbers moved.
                // Whatever is anchored to them follows.
                let n = after - before;
                let (lo, hi) = (before + bottom as u64, before + lines as u64);
                let scr = &mut self.screens[self.active & 1];
                if !scr.placements.is_empty() {
                    scr.placements.move_lines(lo, hi, n);
                }
                scr.marks.move_lines(lo, hi, n);
                if let Some(sel) = &self.selection
                    && sel.intersects_lines(lo, hi + n - 1)
                {
                    self.selection = None;
                }
            }
            if let Some(sel) = &self.selection
                && sel.oldest_line() < oldest
            {
                self.selection = None;
            }
        } else {
            self.region_changed(before + top as u64, before + bottom as u64, -(n as i64));
        }
        self.full_damage = true;
    }

    /// Scroll lines `top..self.bottom` down by `n`.
    pub(crate) fn scroll_down_from(&mut self, top: usize, n: usize) {
        let bottom = self.bottom;
        if top >= bottom {
            return;
        }
        let n = n.min(bottom - top);
        let blank = self.blank();
        let active = self.active & 1;
        let base = self.screens[active].grid.scrolled();
        self.screens[active].grid.scroll_down(top, bottom, n, blank);
        self.region_changed(base + top as u64, base + bottom as u64, n as i64);
        self.full_damage = true;
    }

    /// Text in absolute lines `lo..hi` moved by `delta` without the line
    /// numbers following it: adjust what is anchored there.
    fn region_changed(&mut self, lo: u64, hi: u64, delta: i64) {
        let lines = self.lines as u64;
        let scr = &mut self.screens[self.active & 1];
        if !scr.placements.is_empty() {
            if delta == 0 {
                scr.placements.clear_lines(lo, hi);
            } else {
                let end = scr.grid.scrolled() + lines;
                scr.placements.shift_region(lo, hi, end, delta);
            }
        }
        scr.marks.shift_region(lo, hi, delta);
        if let Some(sel) = &self.selection
            && sel.intersects_lines(lo, hi.saturating_sub(1))
        {
            self.selection = None;
        }
    }

    // ----- cursor movement ----------------------------------------------

    /// Absolute cursor positioning (CUP/HVP/VPA/CHA), honouring DECOM.
    fn goto(&mut self, line: usize, col: usize) {
        let (offset, max) = if self.mode.contains(TermMode::ORIGIN) {
            (self.top, self.bottom - 1)
        } else {
            (0, self.lines - 1)
        };
        let cols = self.cols;
        let c = &mut self.scr_mut().cursor;
        c.y = (line + offset).min(max);
        c.x = col.min(cols - 1);
        c.pending_wrap = false;
    }

    fn goto_line(&mut self, line: usize) {
        let x = self.scr().cursor.x;
        self.goto(line, x);
    }

    fn goto_col(&mut self, col: usize) {
        let cols = self.cols;
        let c = &mut self.scr_mut().cursor;
        c.x = col.min(cols - 1);
        c.pending_wrap = false;
    }

    /// Current line relative to the origin (for reports and relative moves).
    fn origin_line(&self) -> usize {
        let y = self.scr().cursor.y;
        if self.mode.contains(TermMode::ORIGIN) {
            y.saturating_sub(self.top)
        } else {
            y
        }
    }

    /// CUU: stops at the top margin when starting inside the region.
    fn cursor_up(&mut self, n: usize) {
        let top = self.top;
        let ignore = self.config.quirks.cursor_motion_ignores_margins
            && !self.mode.contains(TermMode::ORIGIN);
        let c = &mut self.scr_mut().cursor;
        let limit = if c.y >= top && !ignore { top } else { 0 };
        c.y = c.y.saturating_sub(n).max(limit);
        c.pending_wrap = false;
    }

    /// CUD: stops at the bottom margin when starting inside the region.
    fn cursor_down(&mut self, n: usize) {
        let (bottom, lines) = (self.bottom, self.lines);
        let ignore = self.config.quirks.cursor_motion_ignores_margins
            && !self.mode.contains(TermMode::ORIGIN);
        let c = &mut self.scr_mut().cursor;
        let limit = if c.y < bottom && !ignore {
            bottom - 1
        } else {
            lines - 1
        };
        c.y = (c.y + n).min(limit);
        c.pending_wrap = false;
    }

    fn cursor_forward(&mut self, n: usize) {
        let cols = self.cols;
        let c = &mut self.scr_mut().cursor;
        c.x = (c.x + n).min(cols - 1);
        c.pending_wrap = false;
    }

    fn cursor_backward(&mut self, n: usize) {
        let c = &mut self.scr_mut().cursor;
        c.x = c.x.saturating_sub(n);
        c.pending_wrap = false;
    }

    // ----- tabs -----------------------------------------------------------

    /// HT / CHT. HT also records a tab character in a blank start cell so
    /// copying the text gives the tab back.
    fn tab_forward(&mut self, n: usize, is_ht: bool) {
        if is_ht && self.scr().cursor.pending_wrap {
            // At the right margin a tab has nowhere to go. xterm's
            // TabToNextStop never wraps: the cursor and the pending wrap
            // stay, so only a following character wraps.
            if self.config.quirks.tab_wraps_at_margin && self.mode.contains(TermMode::LINE_WRAP) {
                self.wrap_line();
            }
            return;
        }
        let cols = self.cols;
        for _ in 0..n {
            let x = self.scr().cursor.x;
            if is_ht {
                let y = self.scr().cursor.y;
                let mut cs = self.scr().cursor.charsets;
                let tab = cs.map('\t');
                let row = self.scr_mut().grid.row_mut(y);
                if row.cells[x].ch == ' ' {
                    row.cells[x].ch = tab;
                    row.touch(x, x + 1);
                }
            }
            if x + 1 >= cols {
                break;
            }
            let mut nx = x + 1;
            while nx + 1 < cols && !self.tabs[nx] {
                nx += 1;
            }
            self.scr_mut().cursor.x = nx;
        }
    }

    fn tab_backward(&mut self, n: usize) {
        for _ in 0..n {
            let x = self.scr().cursor.x;
            if x == 0 {
                break;
            }
            let mut nx = x - 1;
            while nx > 0 && !self.tabs[nx] {
                nx -= 1;
            }
            if nx == 0 && !self.tabs[0] && self.config.quirks.cbt_needs_tab_stop {
                break;
            }
            self.scr_mut().cursor.x = nx;
        }
    }

    fn set_tab_stop(&mut self) {
        let x = self.scr().cursor.x;
        if let Some(t) = self.tabs.get_mut(x) {
            *t = true;
        }
    }

    // ----- erasing ------------------------------------------------------

    /// Fill columns `x0..x1` of line `y` with the erase cell, repairing
    /// wide characters cut by the edges.
    fn erase_cells(&mut self, y: usize, x0: usize, x1: usize) {
        let x1 = x1.min(self.cols);
        if x0 >= x1 {
            return;
        }
        let blank = self.blank();
        let cols = self.cols;
        let q = self.config.quirks;
        let row = self.scr_mut().grid.row_mut(y);
        if !q.edits_keep_wide_halves {
            // Erasing half of a wide character erases all of it.
            if row.cells[x0].flags.contains(Flags::WIDE_SPACER) && x0 > 0 {
                super::print::clear_wide(row, x0 - 1);
            }
            if row.cells[x1 - 1].flags.contains(Flags::WIDE) && x1 < cols {
                row.cells[x1].flags.remove(Flags::WIDE_SPACER);
            }
        }
        row.fill(x0, x1, blank);
        if x1 == cols && q.last_column_write_clears_wrap {
            row.wrapped = false;
        }
        self.damage_line(y);
        if self.selection.is_some() {
            self.touch_selection(y);
        }
    }

    /// Erase from column `x` to the end of line `y` (EL 0 / ED 0). Nothing
    /// is left to continue on the next line, so the line is no longer
    /// soft-wrapped (xterm ClearRight).
    fn erase_right(&mut self, y: usize, x: usize) {
        self.erase_cells(y, x, self.cols);
        self.scr_mut().grid.row_mut(y).wrapped = false;
    }

    fn clear_row(&mut self, y: usize) {
        let blank = self.blank();
        self.scr_mut().grid.row_mut(y).clear(blank);
        self.damage_line(y);
        if self.selection.is_some() {
            self.touch_selection(y);
        }
    }

    /// ED.
    fn erase_display(&mut self, mode: u16) {
        let (x, y) = {
            let c = &self.scr().cursor;
            (c.x, c.y)
        };
        let lines = self.lines;
        match mode {
            0 => {
                self.erase_right(y, x);
                for yy in y + 1..lines {
                    self.clear_row(yy);
                }
            }
            1 => {
                for yy in 0..y {
                    self.clear_row(yy);
                }
                self.erase_cells(y, 0, x + 1);
            }
            2 => {
                let blank = self.blank();
                if self.active == 0 {
                    let compat = self.config.quirks.clear_screen_always_saves_a_row;
                    self.screens[0]
                        .grid
                        .scroll_screen_into_history(blank, compat);
                    let oldest = self.screens[0].grid.oldest_abs();
                    self.screens[0].placements.evict_before(oldest);
                } else {
                    self.screens[1].grid.clear_screen(blank);
                }
                self.clear_placements_on_screen(0, lines);
                self.selection = None;
                self.full_damage = true;
            }
            3 => {
                // The alternate screen has no scrollback of its own: ED 3
                // there clears the main screen's (xterm).
                let scr = &mut self.screens[0];
                let had = scr.grid.history() > 0;
                scr.grid.clear_history();
                let oldest = scr.grid.oldest_abs();
                scr.placements.evict_before(oldest);
                if had {
                    if self.active & 1 == 0
                        && let Some(sel) = &self.selection
                        && sel.oldest_line() < oldest
                    {
                        self.selection = None;
                    }
                    self.full_damage = true;
                }
            }
            _ => {}
        }
    }

    fn clear_placements_on_screen(&mut self, y0: usize, y1: usize) {
        let scr = &mut self.screens[self.active & 1];
        if scr.placements.is_empty() {
            return;
        }
        let base = scr.grid.scrolled();
        scr.placements
            .clear_lines(base + y0 as u64, base + y1 as u64);
    }

    /// EL.
    fn erase_line(&mut self, mode: u16) {
        let c = &self.scr().cursor;
        let (x, y, pending) = (c.x, c.y, c.pending_wrap);
        match mode {
            // With a pending wrap the cursor is logically past the last
            // column, so there is nothing to its right.
            0 if pending => self.scr_mut().grid.row_mut(y).wrapped = false,
            0 => self.erase_right(y, x),
            1 => self.erase_cells(y, 0, x + 1),
            2 => self.erase_right(y, 0),
            _ => {}
        }
    }

    /// ICH. Clears a pending wrap (xterm ResetWrap).
    fn insert_blank(&mut self, n: usize) {
        let keep = self.config.quirks.edits_keep_cursor;
        let (x, y) = {
            let c = &mut self.scr_mut().cursor;
            c.pending_wrap &= keep;
            (c.x, c.y)
        };
        let cols = self.cols;
        let n = n.min(cols - x);
        let blank = self.blank();
        let q = self.config.quirks;
        if !q.edits_keep_wide_halves
            && x > 0
            && self.scr().grid.row(y).cells[x]
                .flags
                .contains(Flags::WIDE_SPACER)
        {
            self.erase_cells(y, x, x + 1);
        }
        let row = self.scr_mut().grid.row_mut(y);
        if q.last_column_write_clears_wrap {
            row.wrapped = false;
        }
        row.cells[x..].rotate_right(n);
        row.cells[x..x + n].fill(blank);
        if !q.edits_keep_wide_halves && row.cells[cols - 1].flags.contains(Flags::WIDE) {
            // Pushed past the margin without its spacer.
            super::print::clear_wide(row, cols - 1);
        }
        row.touch(x, cols);
        self.damage_line(y);
        if self.selection.is_some() {
            self.touch_selection(y);
        }
    }

    /// DCH. Clears a pending wrap, as ICH does.
    fn delete_chars(&mut self, n: usize) {
        let keep = self.config.quirks.edits_keep_cursor;
        let (x, y) = {
            let c = &mut self.scr_mut().cursor;
            c.pending_wrap &= keep;
            (c.x, c.y)
        };
        let cols = self.cols;
        let n = n.min(cols - x);
        let blank = self.blank();
        // Repair wide characters cut at either edge of the deleted range.
        if !self.config.quirks.edits_keep_wide_halves {
            self.fix_wide_for_delete(y, x, x + n);
        }
        let quirk = self.config.quirks.last_column_write_clears_wrap;
        let row = self.scr_mut().grid.row_mut(y);
        if quirk {
            row.wrapped = false;
        }
        row.cells[x..].rotate_left(n);
        row.cells[cols - n..].fill(blank);
        row.touch(x, cols);
        self.damage_line(y);
        if self.selection.is_some() {
            self.touch_selection(y);
        }
    }

    fn fix_wide_for_delete(&mut self, y: usize, x0: usize, x1: usize) {
        let cols = self.cols;
        let row = self.scr_mut().grid.row_mut(y);
        if x0 < cols && row.cells[x0].flags.contains(Flags::WIDE_SPACER) && x0 > 0 {
            super::print::clear_wide(row, x0 - 1);
        }
        if x1 < cols && row.cells[x1].flags.contains(Flags::WIDE_SPACER) {
            let c = &mut row.cells[x1];
            c.flags.remove(Flags::WIDE_SPACER);
        }
    }

    /// ECH. Clears a pending wrap, as ICH and DCH do (xterm ClearRight).
    fn erase_chars(&mut self, n: usize) {
        let keep = self.config.quirks.edits_keep_cursor;
        let (x, y) = {
            let c = &mut self.scr_mut().cursor;
            c.pending_wrap &= keep;
            (c.x, c.y)
        };
        self.erase_cells(y, x, x + n);
    }

    /// Inside the scroll region IL and DL also move the cursor to the left
    /// margin and clear a pending wrap (xterm, DEC STD 070).
    fn line_edit_home(&mut self) {
        if self.config.quirks.edits_keep_cursor {
            return;
        }
        let c = &mut self.scr_mut().cursor;
        c.x = 0;
        c.pending_wrap = false;
    }

    /// IL.
    fn insert_lines(&mut self, n: usize) {
        let y = self.scr().cursor.y;
        if y < self.top || y >= self.bottom {
            return;
        }
        self.line_edit_home();
        self.scroll_down_from(y, n);
    }

    /// DL.
    fn delete_lines(&mut self, n: usize) {
        let y = self.scr().cursor.y;
        if y < self.top || y >= self.bottom {
            return;
        }
        self.line_edit_home();
        if y == 0 && self.config.quirks.delete_lines_at_top_saves_history {
            self.scroll_up_from(0, n);
            return;
        }
        // Lines deleted inside the screen never go to scrollback.
        let bottom = self.bottom;
        let n = n.min(bottom - y);
        let blank = self.blank();
        let active = self.active & 1;
        let base = self.screens[active].grid.scrolled();
        self.screens[active]
            .grid
            .scroll_up(y, bottom, n, blank, false);
        self.region_changed(base + y as u64, base + bottom as u64, -(n as i64));
        self.full_damage = true;
    }

    /// REP. Only a character printed just before it is repeated: after a
    /// control, another sequence or a REP there is nothing to repeat
    /// (xterm).
    fn repeat_last(&mut self, n: usize) {
        if !self.rep_ready && !self.config.quirks.rep_after_controls {
            return;
        }
        let Some(c) = self.last_char else { return };
        if c.is_ascii() && (' '..='~').contains(&c) {
            let buf = [c as u8; 256];
            let mut left = n;
            while left > 0 {
                let k = left.min(256);
                self.print_ascii_run(&buf[..k]);
                left -= k;
            }
        } else {
            for _ in 0..n {
                self.print_char(c);
            }
        }
    }

    // ----- save / restore ------------------------------------------------

    pub(crate) fn save_cursor(&mut self) {
        let origin = self.mode.contains(TermMode::ORIGIN);
        let scr = self.scr_mut();
        scr.saved = Some(SavedCursor {
            cursor: scr.cursor.clone(),
            origin,
        });
    }

    pub(crate) fn restore_cursor(&mut self) {
        let (cols, lines) = (self.cols, self.lines);
        let saved = self.scr().saved.clone().unwrap_or_default();
        let mut cur = saved.cursor;
        cur.x = cur.x.min(cols - 1);
        cur.y = cur.y.min(lines - 1);
        if self.config.quirks.locking_shift_is_global {
            cur.charsets.gl = self.scr().cursor.charsets.gl;
        }
        self.scr_mut().cursor = cur;
        if !self.config.quirks.restore_keeps_origin_mode {
            self.mode.set(TermMode::ORIGIN, saved.origin);
        }
    }

    // ----- screens ------------------------------------------------------

    fn enter_alt(&mut self, save_cursor: bool, clear: bool) {
        if self.active == 1 {
            return;
        }
        if save_cursor {
            self.save_cursor();
        }
        let cursor = self.screens[0].cursor.clone();
        self.screens[1].cursor = cursor;
        if clear {
            let blank = self.blank();
            self.screens[1].grid.clear_screen(blank);
            self.screens[1].placements.list.clear();
            self.screens[1].marks.clear();
            self.alt_clears += 1;
        }
        self.active = 1;
        self.mode.insert(TermMode::ALT_SCREEN);
        self.selection = None;
        self.full_damage = true;
        self.events.push(Event::ScreenChanged { alternate: true });
    }

    /// Modes 47 and 1047 keep the cursor where it is on the alternate
    /// screen; 1049 (`restore_cursor`) then does DECRC, even when the main
    /// screen is already in use (xterm).
    fn leave_alt(&mut self, restore_cursor: bool, clear: bool) {
        // An editor (?5522) runs on the alternate screen only: leaving it
        // ends the editor's claim on the host's keys, also when the editor
        // was killed before it could clear the mode itself.
        self.mode.remove(TermMode::EDITOR);
        let own_cursor = self.config.quirks.alt_screen_keeps_own_cursor;
        if self.active == 0 {
            if restore_cursor && !own_cursor {
                self.restore_cursor();
            }
            return;
        }
        if clear {
            let blank = self.blank();
            self.screens[1].grid.clear_screen(blank);
            self.screens[1].placements.list.clear();
            self.screens[1].marks.clear();
            self.alt_clears += 1;
        }
        let gl = self.screens[1].cursor.charsets.gl;
        self.active = 0;
        self.mode.remove(TermMode::ALT_SCREEN);
        if self.config.quirks.locking_shift_is_global {
            self.screens[0].cursor.charsets.gl = gl;
        }
        if restore_cursor {
            self.restore_cursor();
        } else if !own_cursor {
            // One cursor serves both screens.
            self.screens[0].cursor = self.screens[1].cursor.clone();
        }
        self.selection = None;
        self.full_damage = true;
        self.events.push(Event::ScreenChanged { alternate: false });
    }

    // ----- resets -------------------------------------------------------

    /// RIS: back to the power-on state (scrollback included).
    pub(crate) fn full_reset(&mut self) {
        let (cols, lines) = (self.cols, self.lines);
        let scrollback = self.config.scrollback;
        self.resets += 1;
        self.screens = [
            super::Screen::new(cols, lines, scrollback),
            super::Screen::new(cols, lines, 0),
        ];
        self.active = 0;
        self.mode = TermMode::SHOW_CURSOR | TermMode::LINE_WRAP | TermMode::ALTERNATE_SCROLL;
        self.top = 0;
        self.bottom = lines;
        self.reset_tabs();
        self.palette.reset_all_indexed();
        for d in [
            crate::color::DynamicColor::Foreground,
            crate::color::DynamicColor::Background,
            crate::color::DynamicColor::Cursor,
        ] {
            self.palette.set_dynamic(d, None);
        }
        self.title_stack.clear();
        if self.title.take().is_some() {
            self.events.push(Event::ResetTitle);
        }
        self.cursor_shape = None;
        self.cursor_blink = None;
        self.last_char = None;
        self.selection = None;
        self.sync = None;
        self.prompt_redraw = super::PromptRedraw::All;
        self.prompt_open = false;
        self.full_damage = true;
        self.events.push(Event::CursorStyleChanged);
        self.events.push(Event::MouseModeChanged);
    }

    /// DECSTR: soft reset.
    fn soft_reset(&mut self) {
        self.mode.insert(TermMode::SHOW_CURSOR);
        self.mode.remove(
            TermMode::INSERT
                | TermMode::ORIGIN
                | TermMode::APP_CURSOR
                | TermMode::APP_KEYPAD
                | TermMode::EDITOR,
        );
        self.top = 0;
        self.bottom = self.lines;
        let scr = self.scr_mut();
        scr.cursor.pen = Default::default();
        scr.cursor.charsets = Default::default();
        scr.cursor.pending_wrap = false;
        scr.saved = None;
    }

    // ----- replies ------------------------------------------------------

    fn reply(&mut self, s: &str) {
        self.replies.extend_from_slice(s.as_bytes());
    }

    fn primary_device_attributes(&mut self) {
        // VT220-class terminal with ANSI colour (22) and clipboard (52).
        self.reply("\x1b[?62;22;52c");
    }

    fn mode_state(&self, private: bool, mode: u16) -> u8 {
        let flag = |m: TermMode| {
            if self.mode.contains(m) {
                MODE_SET
            } else {
                MODE_RESET
            }
        };
        if !private {
            return match mode {
                4 => flag(TermMode::INSERT),
                20 => flag(TermMode::LINE_FEED_NEW_LINE),
                _ => MODE_UNKNOWN,
            };
        }
        match mode {
            1 => flag(TermMode::APP_CURSOR),
            5 => flag(TermMode::REVERSE_VIDEO),
            6 => flag(TermMode::ORIGIN),
            7 => flag(TermMode::LINE_WRAP),
            9 => flag(TermMode::MOUSE_X10),
            12 => {
                if self.cursor_blinking() {
                    MODE_SET
                } else {
                    MODE_RESET
                }
            }
            25 => flag(TermMode::SHOW_CURSOR),
            47 | 1047 | 1049 => flag(TermMode::ALT_SCREEN),
            66 => flag(TermMode::APP_KEYPAD),
            1000 => flag(TermMode::MOUSE_REPORT_CLICK),
            1002 => flag(TermMode::MOUSE_DRAG),
            1003 => flag(TermMode::MOUSE_MOTION),
            1004 => flag(TermMode::FOCUS_IN_OUT),
            1005 => flag(TermMode::UTF8_MOUSE),
            1006 => flag(TermMode::SGR_MOUSE),
            1007 => flag(TermMode::ALTERNATE_SCROLL),
            1015 => flag(TermMode::URXVT_MOUSE),
            1016 => flag(TermMode::SGR_PIXELS_MOUSE),
            2004 => flag(TermMode::BRACKETED_PASTE),
            2026 => flag(TermMode::SYNC_UPDATE),
            2048 => flag(TermMode::IN_BAND_RESIZE),
            5522 => flag(TermMode::EDITOR),
            _ => MODE_UNKNOWN,
        }
    }

    fn report_mode(&mut self, private: bool, mode: u16) {
        let state = self.mode_state(private, mode);
        let s = if private {
            format!("\x1b[?{mode};{state}$y")
        } else {
            format!("\x1b[{mode};{state}$y")
        };
        self.reply(&s);
    }

    fn device_status(&mut self, private: bool, arg: u16) {
        match (private, arg) {
            (false, 5) => self.reply("\x1b[0n"),
            (_, 6) => {
                let line = self.origin_line() + 1;
                let col = self.scr().cursor.x + 1;
                let s = if private {
                    format!("\x1b[?{line};{col}R")
                } else {
                    format!("\x1b[{line};{col}R")
                };
                self.reply(&s);
            }
            _ => {}
        }
    }

    fn window_op(&mut self, params: &Params) {
        let (w, h) = self.cell_px;
        match params.get(0) {
            14 => {
                let s = format!(
                    "\x1b[4;{};{}t",
                    self.lines * h as usize,
                    self.cols * w as usize
                );
                self.reply(&s);
            }
            16 => {
                let s = format!("\x1b[6;{h};{w}t");
                self.reply(&s);
            }
            18 => {
                let s = format!("\x1b[8;{};{}t", self.lines, self.cols);
                self.reply(&s);
            }
            22 => {
                if self.title_stack.len() >= TITLE_STACK_MAX {
                    self.title_stack.remove(0);
                }
                let title = self.title.as_deref().map(|t| {
                    let mut end = t.len().min(TITLE_STACK_TITLE_MAX);
                    while !t.is_char_boundary(end) {
                        end -= 1;
                    }
                    t[..end].to_string()
                });
                self.title_stack.push(title);
            }
            23 => {
                if let Some(t) = self.title_stack.pop() {
                    self.set_title(t);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn set_title(&mut self, title: Option<String>) {
        self.title.clone_from(&title);
        self.events.push(match title {
            Some(t) => Event::Title(t),
            None => Event::ResetTitle,
        });
    }

    // ----- modes --------------------------------------------------------

    fn set_private_mode(&mut self, mode: u16, on: bool) {
        // Tracking is one setting in xterm: setting a mode replaces the
        // others and resetting any of them turns tracking off.
        let mouse = |t: &mut Terminal, m: TermMode| {
            if on || !t.config.quirks.mouse_reset_keeps_other_modes {
                t.mode.remove(TermMode::MOUSE_MODE);
            }
            t.mode.set(m, on);
            t.events.push(Event::MouseModeChanged);
        };
        let encoding = |t: &mut Terminal, m: TermMode| {
            if on {
                t.mode.remove(TermMode::MOUSE_ENCODING);
            }
            t.mode.set(m, on);
            t.events.push(Event::MouseModeChanged);
        };
        match mode {
            1 => self.mode.set(TermMode::APP_CURSOR, on),
            5 => {
                self.mode.set(TermMode::REVERSE_VIDEO, on);
                self.full_damage = true;
            }
            6 => {
                self.mode.set(TermMode::ORIGIN, on);
                if on || !self.config.quirks.origin_reset_keeps_cursor {
                    self.goto(0, 0);
                }
            }
            7 => self.mode.set(TermMode::LINE_WRAP, on),
            9 => mouse(self, TermMode::MOUSE_X10),
            12 => {
                self.cursor_blink = Some(on);
                self.events.push(Event::CursorStyleChanged);
            }
            25 => {
                self.mode.set(TermMode::SHOW_CURSOR, on);
            }
            47 => {
                if on {
                    self.enter_alt(false, false)
                } else {
                    self.leave_alt(false, false)
                }
            }
            66 => self.mode.set(TermMode::APP_KEYPAD, on),
            1000 => mouse(self, TermMode::MOUSE_REPORT_CLICK),
            1002 => mouse(self, TermMode::MOUSE_DRAG),
            1003 => mouse(self, TermMode::MOUSE_MOTION),
            1004 => self.mode.set(TermMode::FOCUS_IN_OUT, on),
            1005 => encoding(self, TermMode::UTF8_MOUSE),
            1006 => encoding(self, TermMode::SGR_MOUSE),
            1007 => self.mode.set(TermMode::ALTERNATE_SCROLL, on),
            1015 => encoding(self, TermMode::URXVT_MOUSE),
            1016 => encoding(self, TermMode::SGR_PIXELS_MOUSE),
            1036 | 1039 => self.mode.set(TermMode::ALT_SENDS_ESC, on),
            1047 => {
                if on {
                    self.enter_alt(false, false)
                } else {
                    self.leave_alt(false, true)
                }
            }
            1048 => {
                if on {
                    self.save_cursor()
                } else {
                    self.restore_cursor()
                }
            }
            1049 => {
                if on {
                    self.enter_alt(true, true)
                } else {
                    self.leave_alt(true, false)
                }
            }
            2004 => self.mode.set(TermMode::BRACKETED_PASTE, on),
            2026 => {
                if on {
                    self.mode.insert(TermMode::SYNC_UPDATE);
                    self.sync = Some(Sync {
                        started: std::time::Instant::now(),
                    });
                } else {
                    self.end_sync();
                }
            }
            2048 => {
                self.mode.set(TermMode::IN_BAND_RESIZE, on);
                if on {
                    self.report_size_in_band();
                }
            }
            // NyX private: an editor wants the host's ⌘ keys (see
            // TermMode::EDITOR). Cleared by RIS like every mode bit, and
            // by DECSTR, leaving the alternate screen and the shell's marks
            // (OSC 133 A, C, D), so a killed editor does not leave it set.
            5522 => {
                self.mode.set(TermMode::EDITOR, on);
                // What the last one said of its screen is not about this one.
                self.editor_view = None;
            }
            _ => {}
        }
    }

    fn set_ansi_mode(&mut self, mode: u16, on: bool) {
        match mode {
            4 => self.mode.set(TermMode::INSERT, on),
            20 => self.mode.set(TermMode::LINE_FEED_NEW_LINE, on),
            _ => {}
        }
    }

    // ----- SGR ----------------------------------------------------------

    fn sgr(&mut self, params: &Params) {
        let vals = params.as_slice();
        if vals.is_empty() {
            self.reset_pen_attrs();
            return;
        }
        let mut i = 0;
        while i < vals.len() {
            // This parameter's sub-parameters run until the next non-sub.
            let mut end = i + 1;
            while end < vals.len() && params.is_sub(end) {
                end += 1;
            }
            let group = &vals[i..end];
            let mut next = end;
            match group[0] {
                0 => self.reset_pen_attrs(),
                1 => self.pen_flags(Flags::BOLD, true),
                2 => self.pen_flags(Flags::DIM, true),
                3 => self.pen_flags(Flags::ITALIC, true),
                4 => {
                    let style = match group.get(1) {
                        None => UnderlineStyle::Single,
                        Some(0) => UnderlineStyle::None,
                        Some(1) => UnderlineStyle::Single,
                        Some(2) => UnderlineStyle::Double,
                        Some(3) => UnderlineStyle::Curly,
                        Some(4) => UnderlineStyle::Dotted,
                        Some(5) => UnderlineStyle::Dashed,
                        Some(_) => UnderlineStyle::Single,
                    };
                    self.scr_mut().cursor.pen.flags.set_underline(style);
                }
                5 | 6 => self.pen_flags(Flags::BLINK, true),
                7 => self.pen_flags(Flags::INVERSE, true),
                8 => self.pen_flags(Flags::HIDDEN, true),
                9 => self.pen_flags(Flags::STRIKE, true),
                21 => self
                    .scr_mut()
                    .cursor
                    .pen
                    .flags
                    .set_underline(UnderlineStyle::Double),
                22 => self.pen_flags(Flags::BOLD | Flags::DIM, false),
                23 => self.pen_flags(Flags::ITALIC, false),
                24 => self
                    .scr_mut()
                    .cursor
                    .pen
                    .flags
                    .set_underline(UnderlineStyle::None),
                25 => self.pen_flags(Flags::BLINK, false),
                27 => self.pen_flags(Flags::INVERSE, false),
                28 => self.pen_flags(Flags::HIDDEN, false),
                29 => self.pen_flags(Flags::STRIKE, false),
                v @ 30..=37 => self.scr_mut().cursor.pen.fg = Color::indexed((v - 30) as u8),
                38 => {
                    if let Some((c, used)) = extended_color(group, &vals[end..], params, end) {
                        self.scr_mut().cursor.pen.fg = c;
                        next = end + used;
                    } else if group.len() == 1 {
                        // Malformed: skip what it would have consumed.
                        next = vals.len();
                    }
                }
                39 => self.scr_mut().cursor.pen.fg = Color::DEFAULT,
                v @ 40..=47 => self.scr_mut().cursor.pen.bg = Color::indexed((v - 40) as u8),
                48 => {
                    if let Some((c, used)) = extended_color(group, &vals[end..], params, end) {
                        self.scr_mut().cursor.pen.bg = c;
                        next = end + used;
                    } else if group.len() == 1 {
                        next = vals.len();
                    }
                }
                49 => self.scr_mut().cursor.pen.bg = Color::DEFAULT,
                53 => self.pen_flags(Flags::OVERLINE, true),
                55 => self.pen_flags(Flags::OVERLINE, false),
                58 => {
                    if let Some((c, used)) = extended_color(group, &vals[end..], params, end) {
                        self.set_underline_color(Some(c));
                        next = end + used;
                    } else if group.len() == 1 {
                        next = vals.len();
                    }
                }
                59 => self.set_underline_color(None),
                v @ 90..=97 => self.scr_mut().cursor.pen.fg = Color::indexed((v - 90 + 8) as u8),
                v @ 100..=107 => self.scr_mut().cursor.pen.bg = Color::indexed((v - 100 + 8) as u8),
                _ => {}
            }
            i = next;
        }
    }

    fn reset_pen_attrs(&mut self) {
        let pen = &mut self.scr_mut().cursor.pen;
        pen.fg = Color::DEFAULT;
        pen.bg = Color::DEFAULT;
        pen.flags = Flags::EMPTY;
        if pen.underline_color.is_some() {
            self.set_underline_color(None);
        }
    }

    fn pen_flags(&mut self, f: Flags, on: bool) {
        self.scr_mut().cursor.pen.flags.set(f, on);
    }

    fn set_underline_color(&mut self, c: Option<Color>) {
        let generation = self.next_pen_gen;
        let pen = &mut self.scr_mut().cursor.pen;
        if pen.underline_color == c {
            return;
        }
        pen.underline_color = c;
        pen.generation = if pen.underline_color.is_none() && pen.link.is_none() {
            0
        } else {
            generation
        };
        self.next_pen_gen = self.next_pen_gen.wrapping_add(1).max(1);
    }

    pub(crate) fn set_hyperlink(&mut self, link: Option<crate::cell::Hyperlink>) {
        let generation = self.next_pen_gen;
        let pen = &mut self.scr_mut().cursor.pen;
        pen.link = link.map(std::sync::Arc::new);
        pen.generation = if pen.underline_color.is_none() && pen.link.is_none() {
            0
        } else {
            generation
        };
        self.next_pen_gen = self.next_pen_gen.wrapping_add(1).max(1);
    }

    // ----- DECSCUSR -----------------------------------------------------

    fn set_cursor_style(&mut self, ps: u16) {
        let (shape, blink) = match ps {
            0 => (None, None),
            1 => (Some(CursorShape::Block), Some(true)),
            2 => (Some(CursorShape::Block), Some(false)),
            3 => (Some(CursorShape::Underline), Some(true)),
            4 => (Some(CursorShape::Underline), Some(false)),
            5 => (Some(CursorShape::Beam), Some(true)),
            6 => (Some(CursorShape::Beam), Some(false)),
            _ => return,
        };
        self.cursor_shape = shape;
        self.cursor_blink = blink;
        self.events.push(Event::CursorStyleChanged);
    }

    // ----- kitty keyboard -----------------------------------------------

    fn kitty_keyboard(&mut self, private: u8, params: &Params) {
        let scr = self.scr_mut();
        match private {
            b'?' => {
                let flags = scr.kitty.last().copied().unwrap_or(0);
                self.reply(&format!("\x1b[?{flags}u"));
            }
            b'>' => {
                let flags = (params.get(0) as u8) & kitty::ALL;
                if scr.kitty.len() >= KITTY_STACK_MAX {
                    scr.kitty.remove(0);
                }
                scr.kitty.push(flags);
            }
            b'<' => {
                let n = params.get_or(0, 1) as usize;
                let len = scr.kitty.len().saturating_sub(n);
                scr.kitty.truncate(len);
            }
            b'=' => {
                let flags = (params.get(0) as u8) & kitty::ALL;
                let how = params.get_or(1, 1);
                if scr.kitty.is_empty() {
                    scr.kitty.push(0);
                }
                let top = scr.kitty.last_mut().unwrap();
                match how {
                    1 => *top = flags,
                    2 => *top |= flags,
                    3 => *top &= !flags,
                    _ => {}
                }
            }
            _ => {}
        }
    }

    // ----- dispatch -----------------------------------------------------

    pub(crate) fn esc(&mut self, inter: &[u8], f: u8) {
        match (inter, f) {
            ([], b'7') => self.save_cursor(),
            ([], b'8') => self.restore_cursor(),
            ([], b'D') => self.index(),
            ([], b'E') => {
                self.linefeed();
                self.carriage_return();
            }
            ([], b'H') => self.set_tab_stop(),
            ([], b'M') => self.reverse_index(),
            ([], b'N') => self.scr_mut().cursor.charsets.single = Some(2),
            ([], b'O') => self.scr_mut().cursor.charsets.single = Some(3),
            ([], b'Z') => self.primary_device_attributes(),
            ([], b'c') => self.full_reset(),
            ([], b'=') => self.mode.insert(TermMode::APP_KEYPAD),
            ([], b'>') => self.mode.remove(TermMode::APP_KEYPAD),
            ([], b'n') => self.scr_mut().cursor.charsets.gl = 2,
            ([], b'o') => self.scr_mut().cursor.charsets.gl = 3,
            ([], b'\\') => {}
            ([b'#'], b'8') => self.decaln(),
            ([g @ (b'(' | b')' | b'*' | b'+')], f) => {
                if let Some(set) = Charset::from_final(f) {
                    let idx = (g - b'(') as usize;
                    self.scr_mut().cursor.charsets.g[idx] = set;
                }
            }
            _ => {}
        }
    }

    /// DECALN: fill the screen with `E`.
    fn decaln(&mut self) {
        let e = Cell {
            ch: 'E',
            ..Cell::BLANK
        };
        for y in 0..self.lines {
            let row = self.scr_mut().grid.row_mut(y);
            row.clear(Cell::BLANK);
            row.cells.fill(e);
            row.touch(0, row.cells.len());
        }
        self.top = 0;
        self.bottom = self.lines;
        self.mode.remove(TermMode::ORIGIN);
        let c = &mut self.scr_mut().cursor;
        c.x = 0;
        c.y = 0;
        c.pending_wrap = false;
        self.selection = None;
        self.full_damage = true;
    }

    pub(crate) fn csi(&mut self, seq: &Sequence) {
        let p = &seq.params;
        let n1 = || p.get_or(0, 1) as usize;
        match (seq.private, seq.intermediate(), seq.final_byte) {
            (0, 0, b'@') => self.insert_blank(n1()),
            (0, 0, b'A') => self.cursor_up(n1()),
            (0, 0, b'B' | b'e') => self.cursor_down(n1()),
            (0, 0, b'C' | b'a') => self.cursor_forward(n1()),
            (0, 0, b'D') => self.cursor_backward(n1()),
            (0, 0, b'E') => {
                self.cursor_down(n1());
                self.carriage_return();
            }
            (0, 0, b'F') => {
                self.cursor_up(n1());
                self.carriage_return();
            }
            (0, 0, b'G' | b'`') => self.goto_col(n1() - 1),
            (0, 0, b'H' | b'f') => {
                let line = p.get_or(0, 1) as usize - 1;
                let col = p.get_or(1, 1) as usize - 1;
                self.goto(line, col);
            }
            (0, 0, b'I') => self.tab_forward(n1(), false),
            (0 | b'?', 0, b'J') => self.erase_display(p.get(0)),
            (0 | b'?', 0, b'K') => self.erase_line(p.get(0)),
            (0, 0, b'L') => self.insert_lines(n1()),
            (0, 0, b'M') => self.delete_lines(n1()),
            (0, 0, b'P') => self.delete_chars(n1()),
            (0, 0, b'S') => self.scroll_up_from(self.top, n1()),
            (0, 0, b'T') if p.len() <= 1 => self.scroll_down_from(self.top, n1()),
            (0, 0, b'X') => self.erase_chars(n1()),
            (0, 0, b'Z') => self.tab_backward(n1()),
            (0, 0, b'b') => self.repeat_last(n1()),
            (0, 0, b'c') if p.get(0) == 0 => self.primary_device_attributes(),
            // DA2 answers with a fixed xterm patch level, not the crate
            // version: programs read it as xterm's. vim needs at least 277
            // to use SGR mouse reports (the same answer WezTerm gives).
            // XTVERSION names the real version.
            (b'>', 0, b'c') if p.get(0) == 0 => self.reply("\x1b[>1;277;0c"),
            (b'=', 0, b'c') if p.get(0) == 0 => self.reply("\x1bP!|00000000\x1b\\"),
            (0, 0, b'd') => self.goto_line(n1() - 1),
            (0, 0, b'g') => match p.get(0) {
                0 => {
                    let x = self.scr().cursor.x;
                    self.tabs[x] = false;
                }
                3 => self.tabs.fill(false),
                _ => {}
            },
            (0, 0, b'h') => {
                for &m in p.as_slice() {
                    self.set_ansi_mode(m, true);
                }
            }
            (0, 0, b'l') => {
                for &m in p.as_slice() {
                    self.set_ansi_mode(m, false);
                }
            }
            (b'?', 0, b'h') => {
                for &m in p.as_slice() {
                    self.set_private_mode(m, true);
                }
            }
            (b'?', 0, b'l') => {
                for &m in p.as_slice() {
                    self.set_private_mode(m, false);
                }
            }
            (0, 0, b'm') => self.sgr(p),
            (0, 0, b'n') => self.device_status(false, p.get(0)),
            (b'?', 0, b'n') => self.device_status(true, p.get(0)),
            (0, 0, b'r') => {
                let top = p.get_or(0, 1) as usize;
                let bottom = p.get_or(1, self.lines as u16) as usize;
                let bottom = bottom.min(self.lines);
                if top < bottom {
                    self.top = top - 1;
                    self.bottom = bottom;
                    self.goto(0, 0);
                }
            }
            (0, 0, b's') => self.save_cursor(),
            (0, 0, b't') => self.window_op(p),
            (0, 0, b'u') => self.restore_cursor(),
            (b'?' | b'>' | b'<' | b'=', 0, b'u') if self.config.kitty_keyboard => {
                self.kitty_keyboard(seq.private, p)
            }
            (b'>', 0, b'q') if p.get(0) == 0 => {
                let v = self.config.version_string.clone();
                self.reply(&format!("\x1bP>|{v}\x1b\\"));
            }
            (0, b' ', b'q') => self.set_cursor_style(p.get(0)),
            (0, b'$', b'p') => self.report_mode(false, p.get(0)),
            (b'?', b'$', b'p') => self.report_mode(true, p.get(0)),
            (0, b'!', b'p') => self.soft_reset(),
            _ => {}
        }
    }
}

/// Decode the colour of SGR 38/48/58. `group` is the parameter with its
/// `:` sub-parameters; `rest` are the following `;` parameters (used by the
/// legacy `38;5;n` / `38;2;r;g;b` form). Returns the colour and how many of
/// `rest` it consumed.
fn extended_color(
    group: &[u16],
    rest: &[u16],
    params: &Params,
    rest_start: usize,
) -> Option<(Color, usize)> {
    if group.len() > 1 {
        // Colon form: 38:5:n, 38:2:r:g:b, 38:2:cs:r:g:b.
        return match group[1] {
            5 => group.get(2).map(|&n| (Color::indexed(n.min(255) as u8), 0)),
            2 => {
                let c = &group[2..];
                let rgb = if c.len() >= 4 {
                    &c[1..4]
                } else if c.len() == 3 {
                    c
                } else {
                    return None;
                };
                Some((
                    Color::rgb(clamp8(rgb[0]), clamp8(rgb[1]), clamp8(rgb[2])),
                    0,
                ))
            }
            _ => None,
        };
    }
    // Semicolon form, only from plain parameters.
    let plain = |k: usize| -> Option<u16> {
        if rest_start + k < params.len() && !params.is_sub(rest_start + k) {
            rest.get(k).copied()
        } else {
            None
        }
    };
    match plain(0)? {
        5 => {
            let n = plain(1)?;
            Some((Color::indexed(n.min(255) as u8), 2))
        }
        2 => {
            let (r, g, b) = (plain(1)?, plain(2)?, plain(3)?);
            Some((Color::rgb(clamp8(r), clamp8(g), clamp8(b)), 4))
        }
        _ => None,
    }
}

fn clamp8(v: u16) -> u8 {
    v.min(255) as u8
}
