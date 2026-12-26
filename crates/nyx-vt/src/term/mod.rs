//! Terminal state: screens, cursor, modes, and the public API.

mod control;
mod print;
mod strings;

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::cell::{Cell, CellExtra, Flags, Hyperlink};
use crate::charset::Charsets;
use crate::color::{Color, Palette};
use crate::event::{ClipboardKind, Event, Terminator};
use crate::graphics::{GraphicsHandler, Placement, Placements};
use crate::grid::{Grid, Row, SemanticMark};
use crate::marks::Marks;
use crate::modes::TermMode;
use crate::parser::Parser;
use crate::selection::{Selection, SelectionKind, SelectionRange, Side};

/// Construction-time settings.
#[derive(Clone, Debug)]
pub struct Config {
    /// Scrollback limit in lines for the main screen.
    pub scrollback: usize,
    /// Cursor shape used when the program has not chosen one (and after
    /// `DECSCUSR 0`).
    pub cursor_shape: CursorShape,
    pub cursor_blinking: bool,
    /// Let programs read the clipboard with OSC 52 queries.
    pub allow_clipboard_read: bool,
    /// Let programs write the clipboard with OSC 52.
    pub allow_clipboard_write: bool,
    /// Longest OSC/DCS/APC string kept in memory; longer ones are dropped.
    /// Image payloads are streamed and not subject to this limit.
    pub max_string_len: usize,
    /// How long synchronized output (?2026) may hold back rendering.
    pub sync_timeout: Duration,
    /// Name and version reported by XTVERSION.
    pub version_string: String,
    /// Characters that end a word for double-click (semantic) selection.
    pub word_separators: String,
    /// Accept the kitty keyboard protocol (`CSI > u`, `CSI < u`, `CSI = u`)
    /// and answer its query (`CSI ? u`). Leave it off until the host can
    /// encode keys that way: programs switch to the protocol as soon as
    /// the query is answered.
    pub kitty_keyboard: bool,
    /// Behaviour switches that reproduce other terminals; see [`Quirks`].
    pub quirks: Quirks,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            scrollback: 10_000,
            cursor_shape: CursorShape::Block,
            cursor_blinking: false,
            allow_clipboard_read: false,
            allow_clipboard_write: true,
            max_string_len: crate::parser::DEFAULT_MAX_STRING,
            sync_timeout: Duration::from_millis(150),
            version_string: format!("nyx-vt({})", env!("CARGO_PKG_VERSION")),
            word_separators: ",│`|:\"' ()[]{}<>\t".to_string(),
            kitty_keyboard: false,
            quirks: Quirks::default(),
        }
    }
}

/// Deliberate deviations from xterm that some hosts may want to emulate.
///
/// All are off by default. They exist so behaviour that differs from the
/// engine NyX used before can be compared exactly in tests; each
/// one names the xterm behaviour that is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quirks {
    /// LF, VT, FF, IND and RI keep a pending wrap. (xterm clears it on
    /// every cursor movement.)
    pub index_keeps_pending_wrap: bool,
    /// Writing to the last column of a soft-wrapped row (printing, ICH,
    /// DCH) marks the row as not wrapped, as if the wrap flag were stored
    /// in that cell. (xterm keeps the line's wrap state until the line is
    /// erased.)
    pub last_column_write_clears_wrap: bool,
    /// Ill-formed UTF-8 bytes 0x80..=0x9F are dropped instead of becoming
    /// U+FFFD. (The Unicode standard, section 3.9, and the WHATWG Encoding
    /// standard both replace each maximal ill-formed subpart with U+FFFD.)
    pub drop_stray_c1_bytes: bool,
    /// DL on the top line of a region that starts at the top of the main
    /// screen moves the deleted lines into scrollback. (In xterm deleted
    /// lines are gone.)
    pub delete_lines_at_top_saves_history: bool,
    /// ED 2 on the main screen always pushes at least one row into
    /// scrollback and judges which rows are empty the way the previous engine did
    /// (see `Grid::scroll_screen_into_history`).
    pub clear_screen_always_saves_a_row: bool,
    /// Outside origin mode CUU, CUD, CNL, CPL and VPR move across the scroll
    /// margins up to the screen edge. (VT100 and xterm stop at the margin
    /// when the cursor starts inside the scrolling region.)
    pub cursor_motion_ignores_margins: bool,
    /// Resize the way the previous engine did: the height changes before the text
    /// is reflowed; a shorter screen drops the rows below the cursor even
    /// when they hold text; reflow trims cells and keeps wrap flags by its
    /// rules; the saved cursor is only clamped; a pending wrap survives.
    /// (By default only blank rows below the cursor are dropped, so no text
    /// is lost, the top line stays while rewrapped text flows into the
    /// blank rows below the cursor, and the saved cursor moves with its
    /// line.)
    pub resize_lines_first: bool,
    /// C1 controls encoded in UTF-8 (U+0080..=U+009F) are ignored instead of
    /// acting like their ESC Fe equivalents (ECMA-48 5.3, xterm in UTF-8
    /// mode).
    pub ignore_c1_controls: bool,
    /// DECRC / SCORC leave origin mode alone. (DEC STD 070 and xterm save
    /// and restore DECOM with the cursor.)
    pub restore_keeps_origin_mode: bool,
    /// CBT leaves the cursor in place when no tab stop is to its left.
    /// (xterm moves it to the left margin.)
    pub cbt_needs_tab_stop: bool,
    /// Resetting DECOM leaves the cursor where it is. (DEC STD 070 and
    /// xterm home the cursor on both set and reset.)
    pub origin_reset_keeps_cursor: bool,
    /// The locking shift (SI/SO: which of G0..G3 is in GL) is one setting
    /// for the whole terminal: DECRC and leaving the alternate screen keep
    /// it. (DEC STD 070 saves and restores it with the cursor.)
    pub locking_shift_is_global: bool,
    /// ICH, DCH, ECH, EL and ED move or erase exactly the cells asked for,
    /// even when that leaves half of a wide character behind. (By default
    /// the whole character is erased, as one half cannot be shown alone.)
    pub edits_keep_wide_halves: bool,
    /// Every code point is printed on its own: an emoji modifier, the
    /// second regional indicator of a flag and the pictographs of a ZWJ
    /// sequence take cells of their own, and U+FE0F leaves a narrow
    /// character narrow. (By default these join the cell before them, which
    /// then holds the whole emoji sequence and is two cells wide, as in
    /// kitty and Ghostty.)
    pub per_codepoint_width: bool,
    /// Resetting a mouse tracking mode (9, 1000, 1002, 1003) turns off only
    /// that mode, so another one that is set stays on. (In xterm tracking
    /// is one setting: resetting any of these modes turns it off.)
    pub mouse_reset_keeps_other_modes: bool,
    /// ICH, DCH, ECH, IL and DL leave the cursor and a pending wrap as they
    /// are. (xterm clears a pending wrap on all five, and IL and DL move the
    /// cursor to the left margin, as DEC STD 070 says.)
    pub edits_keep_cursor: bool,
    /// HT with a pending wrap moves to the start of the next line and
    /// soft-wraps the row. (xterm's HT never wraps: the cursor and the
    /// pending wrap stay.)
    pub tab_wraps_at_margin: bool,
    /// Each screen keeps its own cursor: leaving the alternate screen with
    /// mode 47 or 1047 puts the cursor back where it was on the main
    /// screen, and resetting 1049 on the main screen does nothing. (xterm
    /// has one cursor for both screens, so 47 and 1047 leave it where it
    /// was on the alternate screen, and resetting 1049 always does DECRC.)
    pub alt_screen_keeps_own_cursor: bool,
    /// REP repeats the last printed character even when controls or other
    /// sequences came after it. (In xterm REP repeats only a graphic
    /// character received just before it.)
    pub rep_after_controls: bool,
}

/// Cursor shapes (DECSCUSR plus the hollow block hosts draw when unfocused).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CursorShape {
    #[default]
    Block,
    Underline,
    Beam,
    /// Not set by programs; hosts use it for unfocused windows.
    HollowBlock,
    /// The cursor is not shown (DECTCEM reset).
    Hidden,
}

/// Where the cursor is and how to draw it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CursorState {
    /// Column, 0-based.
    pub col: usize,
    /// Screen line, 0-based (not adjusted for the display offset).
    pub line: usize,
    /// `Hidden` when DECTCEM is reset.
    pub shape: CursorShape,
    pub blinking: bool,
    /// The next printed character wraps first (the cursor sits on the last
    /// column after writing to it).
    pub pending_wrap: bool,
}

/// A position in the scrollback or screen: `line` 0 is the top of the
/// active screen, negative lines are scrollback, `col` is 0-based.
///
/// Viewport row `y` (what is drawn at row `y` while scrolled back by
/// `display_offset`) is `line = y - display_offset`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash, Default)]
pub struct Point {
    pub line: i32,
    pub col: usize,
}

impl Point {
    pub const fn new(line: i32, col: usize) -> Point {
        Point { line, col }
    }
}

/// Viewport scrolling requests.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scroll {
    /// Positive: towards older lines.
    Delta(i32),
    PageUp,
    PageDown,
    Top,
    Bottom,
}

/// Which rows need redrawing since the last [`Terminal::reset_damage`].
#[derive(Debug)]
pub enum Damage<'a> {
    /// Everything.
    Full,
    /// Only these viewport rows.
    Rows(DamagedRows<'a>),
}

/// Iterator over damaged viewport rows.
#[derive(Debug)]
pub struct DamagedRows<'a> {
    bits: &'a [u64],
    lines: usize,
    offset: usize,
    extra: [Option<usize>; 2],
    i: usize,
}

impl Iterator for DamagedRows<'_> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        // Screen line `y` shows at viewport row `y + offset`.
        while self.i < self.lines {
            let y = self.i;
            self.i += 1;
            let hit = self.bits[y / 64] & (1 << (y % 64)) != 0 || self.extra.contains(&Some(y));
            if hit && y + self.offset < self.lines {
                return Some(y + self.offset);
            }
        }
        None
    }
}

/// SGR state applied to printed characters.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pen {
    pub(crate) fg: Color,
    pub(crate) bg: Color,
    pub(crate) flags: Flags,
    pub(crate) underline_color: Option<Color>,
    pub(crate) link: Option<Arc<Hyperlink>>,
    /// Identifies the (underline colour, link) pair for row caches; 0 when
    /// both are unset.
    pub(crate) generation: u32,
}

impl Default for Pen {
    fn default() -> Self {
        Pen {
            fg: Color::DEFAULT,
            bg: Color::DEFAULT,
            flags: Flags::EMPTY,
            underline_color: None,
            link: None,
            generation: 0,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Cursor {
    pub(crate) x: usize,
    pub(crate) y: usize,
    pub(crate) pending_wrap: bool,
    pub(crate) pen: Pen,
    pub(crate) charsets: Charsets,
}

/// What DECSC saves.
#[derive(Clone, Debug, Default)]
pub(crate) struct SavedCursor {
    pub(crate) cursor: Cursor,
    pub(crate) origin: bool,
}

/// One of the two screens.
#[derive(Clone, Debug)]
pub(crate) struct Screen {
    pub(crate) grid: Grid,
    pub(crate) cursor: Cursor,
    pub(crate) saved: Option<SavedCursor>,
    pub(crate) placements: Placements,
    /// Text the host marked.
    pub(crate) marks: Marks,
    /// Kitty keyboard flags stack; the top is the current value.
    pub(crate) kitty: Vec<u8>,
}

impl Screen {
    fn new(cols: usize, lines: usize, history: usize) -> Screen {
        Screen {
            grid: Grid::new(cols, lines, history),
            cursor: Cursor::default(),
            saved: None,
            placements: Placements::default(),
            marks: Marks::default(),
            kitty: Vec::new(),
        }
    }
}

/// What the shell redraws of its prompt when the width changes, as its
/// latest prompt start (`OSC 133 ; A`) tells with `redraw=`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PromptRedraw {
    /// The whole prompt (zsh, fish): the default.
    #[default]
    All,
    /// Only its last line (`redraw=last`).
    Last,
    /// Nothing (`redraw=0`).
    Off,
}

/// Synchronized-output bookkeeping.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sync {
    pub(crate) started: Instant,
}

/// Active image payload stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StreamTarget {
    None,
    Graphics,
    /// OSC 1337 that is not an image: buffered (bounded) and parsed at the end.
    Osc1337,
    /// OSC 1337 whose kind is not known yet.
    Osc1337Sniff,
    /// Payload dropped (no handler, or too long).
    Discard,
}

/// The terminal: feed it bytes, read its state.
pub struct Terminal {
    parser: Parser,
    pub(crate) screens: [Screen; 2],
    /// 0 main, 1 alternate.
    pub(crate) active: usize,
    pub(crate) mode: TermMode,
    pub(crate) cols: usize,
    pub(crate) lines: usize,
    /// Scroll region, `top..bottom` in screen lines.
    pub(crate) top: usize,
    pub(crate) bottom: usize,
    pub(crate) tabs: Vec<bool>,
    pub(crate) palette: Palette,
    pub(crate) title: Option<String>,
    pub(crate) title_stack: Vec<Option<String>>,
    pub(crate) cwd: Option<String>,
    pub(crate) events: Vec<Event>,
    pub(crate) replies: Vec<u8>,
    pub(crate) cursor_shape: Option<CursorShape>,
    pub(crate) cursor_blink: Option<bool>,
    pub(crate) last_char: Option<char>,
    /// The last thing received was printed text, so REP has something to
    /// repeat. Any control, escape sequence, CSI (REP included) or string
    /// clears it, as in xterm, where REP repeats only a graphic character
    /// that came just before it.
    pub(crate) rep_ready: bool,
    pub(crate) selection: Option<Selection>,
    /// The number of the mark made last.
    pub(crate) last_mark: u64,
    pub(crate) dirty: Vec<u64>,
    pub(crate) full_damage: bool,
    damage_cursor: Option<(usize, usize)>,
    pub(crate) config: Config,
    pub(crate) cell_px: (u16, u16),
    pub(crate) next_pen_gen: u32,
    pub(crate) graphics: Option<Box<dyn GraphicsHandler>>,
    pub(crate) stream: StreamTarget,
    pub(crate) stream_buf: Vec<u8>,
    pub(crate) dcs_params: Vec<u16>,
    pub(crate) sync: Option<Sync>,
    /// What the editor said last of the screen it drew.
    pub(crate) editor_view: Option<String>,
    /// Times the alternate screen was cleared on entering or leaving it.
    pub(crate) alt_clears: u64,
    /// Times the terminal was reset to its power-on state (RIS).
    pub(crate) resets: u64,
    /// What the shell redraws of the prompt it is at on a width change.
    pub(crate) prompt_redraw: PromptRedraw,
    /// A prompt start (`OSC 133 ; A`) came and no command start or end
    /// since: the shell is at that prompt.
    pub(crate) prompt_open: bool,
    /// The shell marks command starts (`OSC 133 ; C`), so a command end
    /// right after a prompt means no command ran.
    pub(crate) command_marks: bool,
}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminal")
            .field("cols", &self.cols)
            .field("lines", &self.lines)
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}

impl Terminal {
    /// A terminal of `cols` x `lines` cells (each at least 1).
    pub fn new(cols: usize, lines: usize, config: Config) -> Terminal {
        let cols = cols.max(1);
        let lines = lines.max(1);
        let mut parser = Parser::new();
        parser.set_max_string_len(config.max_string_len);
        parser.drop_stray_c1 = config.quirks.drop_stray_c1_bytes;
        parser.ignore_c1 = config.quirks.ignore_c1_controls;
        let mut t = Terminal {
            parser,
            screens: [
                Screen::new(cols, lines, config.scrollback),
                Screen::new(cols, lines, 0),
            ],
            active: 0,
            mode: TermMode::SHOW_CURSOR | TermMode::LINE_WRAP | TermMode::ALTERNATE_SCROLL,
            cols,
            lines,
            top: 0,
            bottom: lines,
            tabs: Vec::new(),
            palette: Palette::default(),
            title: None,
            title_stack: Vec::new(),
            cwd: None,
            events: Vec::new(),
            replies: Vec::new(),
            cursor_shape: None,
            cursor_blink: None,
            last_char: None,
            rep_ready: false,
            selection: None,
            last_mark: 0,
            dirty: vec![0; lines.div_ceil(64)],
            full_damage: true,
            damage_cursor: None,
            config,
            cell_px: (0, 0),
            next_pen_gen: 1,
            graphics: None,
            stream: StreamTarget::None,
            stream_buf: Vec::new(),
            dcs_params: Vec::new(),
            sync: None,
            editor_view: None,
            alt_clears: 0,
            resets: 0,
            prompt_redraw: PromptRedraw::All,
            prompt_open: false,
            command_marks: false,
        };
        t.reset_tabs();
        t
    }

    /// Process output from the program.
    pub fn advance(&mut self, bytes: &[u8]) {
        let mut parser = std::mem::take(&mut self.parser);
        parser.advance(self, bytes);
        self.parser = parser;
    }

    // ----- events and replies -------------------------------------------

    /// Take the pending events, oldest first.
    pub fn drain_events(&mut self) -> std::vec::Drain<'_, Event> {
        self.events.drain(..)
    }

    /// Bytes the terminal wants to send to the program (answers to
    /// queries), in order. Write them to the PTY.
    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.replies)
    }

    pub fn has_replies(&self) -> bool {
        !self.replies.is_empty()
    }

    /// Answer an [`Event::ClipboardLoad`]: queues the OSC 52 reply.
    pub fn clipboard_reply(
        &mut self,
        clipboard: ClipboardKind,
        text: &str,
        terminator: Terminator,
    ) {
        let enc = crate::base64::encode(text.as_bytes());
        self.replies.extend_from_slice(b"\x1b]52;");
        self.replies.push(clipboard.to_byte());
        self.replies.push(b';');
        self.replies.extend_from_slice(enc.as_bytes());
        self.replies
            .extend_from_slice(terminator.as_str().as_bytes());
    }

    // ----- geometry -----------------------------------------------------

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn lines(&self) -> usize {
        self.lines
    }

    /// Cell size in pixels, used for pixel-size reports and images.
    pub fn set_cell_size_px(&mut self, width: u16, height: u16) {
        self.cell_px = (width, height);
    }

    /// Resize the grid. Soft-wrapped lines on the main screen are reflowed.
    pub fn resize(&mut self, cols: usize, lines: usize) {
        let cols = cols.max(1);
        let lines = lines.max(1);
        if cols == self.cols && lines == self.lines {
            return;
        }
        let old_cols = self.cols;
        let compat = self.config.quirks.resize_lines_first;
        self.selection = None;
        if cols != old_cols && self.active == 0 && !compat {
            self.clear_prompt_for_redraw();
        }
        for (i, scr) in self.screens.iter_mut().enumerate() {
            let (cx, mut cy) = (scr.cursor.x.min(old_cols - 1), scr.cursor.y);
            let reflow = i == 0 && cols != old_cols;
            // Moves the saved cursor along with a height change that shifted
            // the text by `shift` rows.
            let shift_saved = |saved: &mut Option<SavedCursor>, shift: isize| {
                if compat && shift > 0 && saved.is_none() {
                    // The previous engine always has a saved cursor (at the origin).
                    *saved = Some(SavedCursor::default());
                }
                if let Some(saved) = saved.as_mut() {
                    // Compatibility: the previous engine moves it down when rows come
                    // back from scrollback but only clamps it otherwise.
                    let shift = if compat { shift.max(0) } else { shift };
                    saved.cursor.y =
                        (saved.cursor.y as isize + shift).clamp(0, lines as isize - 1) as usize;
                    saved.cursor.x = saved.cursor.x.min(cols - 1);
                }
            };
            if reflow && compat && lines != scr.grid.lines() {
                // Compatibility: change the height without reflow first.
                let shift = scr.grid.resize_plain(old_cols, lines, cy, true);
                cy = (cy as isize + shift).clamp(0, lines as isize - 1) as usize;
                shift_saved(&mut scr.saved, shift);
            }
            if reflow {
                let scrolled_before = scr.grid.scrolled();
                let saved_line = scr
                    .saved
                    .as_ref()
                    .map(|s| scrolled_before + s.cursor.y as u64);
                // A pending wrap means the cursor logically sits just past
                // the last column; reflow it from there.
                let vx = if scr.cursor.pending_wrap { cx + 1 } else { cx };
                // The saved cursor is reflowed the same way (compatibility:
                // only clamped).
                let saved_at = scr.saved.as_ref().filter(|_| !compat).map(|s| {
                    let x = s.cursor.x.min(old_cols - 1);
                    (if s.cursor.pending_wrap { x + 1 } else { x }, s.cursor.y)
                });
                let marks = scr.marks.loosen(&scr.grid);
                let ((nx, ny, wrap), map, tail, saved_to) =
                    scr.grid.resize_reflow(cols, lines, (vx, cy), saved_at, compat);
                scr.cursor.x = nx;
                scr.cursor.y = ny;
                scr.cursor.pending_wrap = wrap;
                scr.placements.remap(&map);
                scr.marks.settle(marks, &map, &scr.grid);
                if let (Some(saved), Some((x, abs, wrap))) = (scr.saved.as_mut(), saved_to) {
                    let top = scr.grid.scrolled();
                    saved.cursor.x = x;
                    saved.cursor.y = abs.saturating_sub(top).min(lines as u64 - 1) as usize;
                    saved.cursor.pending_wrap = wrap;
                } else if let (Some(saved), Some(abs)) = (scr.saved.as_mut(), saved_line) {
                    if !compat {
                        // The saved cursor stays with its line. Blank rows
                        // below the text are dropped by reflow and have no
                        // entry; one of those keeps its distance from the
                        // end of the text, which may have rewrapped taller
                        // or shorter. Rows gone from scrollback fall back to
                        // the top.
                        let top = scr.grid.scrolled();
                        let new_abs = match map.binary_search_by_key(&abs, |m| m.0) {
                            Ok(k) => map[k].1,
                            Err(_) if abs >= tail.0 => tail.1 + (abs - tail.0),
                            Err(_) => top,
                        };
                        saved.cursor.y = new_abs.saturating_sub(top).min(lines as u64 - 1) as usize;
                    }
                    saved.cursor.y = saved.cursor.y.min(lines - 1);
                    saved.cursor.x = saved.cursor.x.min(cols - 1);
                }
            } else {
                let shift = scr.grid.resize_plain(cols, lines, cy, compat);
                scr.cursor.y = (cy as isize + shift).clamp(0, lines as isize - 1) as usize;
                scr.cursor.x = cx.min(cols - 1);
                shift_saved(&mut scr.saved, shift);
                let oldest = scr.grid.oldest_abs();
                scr.placements.evict_before(oldest);
                // A pending wrap survives only while the cursor is still at
                // the margin (compatibility: always).
                if !compat && cols != old_cols {
                    scr.cursor.pending_wrap = false;
                }
            }
        }
        self.cols = cols;
        self.lines = lines;
        self.top = 0;
        self.bottom = lines;
        let mut tabs = std::mem::take(&mut self.tabs);
        let old = tabs.len();
        tabs.resize(cols, false);
        for (x, t) in tabs.iter_mut().enumerate().skip(old) {
            *t = x % 8 == 0;
        }
        self.tabs = tabs;
        self.dirty = vec![0; lines.div_ceil(64)];
        self.full_damage = true;
        if self.mode.contains(TermMode::IN_BAND_RESIZE) {
            self.report_size_in_band();
        }
    }

    /// Before a width change, with the shell at its prompt (its latest mark
    /// at or above the cursor, on the screen, starts a prompt): clear the
    /// prompt from its first row to the end of the screen, leaving the
    /// cursor at column 0 as many rows below that row as it was.
    ///
    /// On SIGWINCH a shell at its prompt redraws it (zsh, fish): back up by
    /// as many rows as the prompt took when it drew it, then erase below
    /// and draw it again for the new width. Rewrapped, the old prompt takes
    /// another number of rows (a row filled up to a right-aligned clock
    /// becomes two when the pane narrows), so the redraw starts on the wrong
    /// row and leaves pieces of the old prompt and blank rows behind. The
    /// blank rows kept between the prompt's start and the cursor stay one
    /// row each through the reflow, so the shell's count lands on the
    /// prompt's start whatever the width. Everything above is reflowed as
    /// usual. Without marks, or with a command running (its output start
    /// is the nearest mark), nothing changes.
    fn clear_prompt_for_redraw(&mut self) {
        let redraw = self.prompt_redraw;
        if redraw == PromptRedraw::Off {
            return;
        }
        let lines = self.lines;
        let scr = &self.screens[0];
        let cy = scr.cursor.y.min(lines - 1);
        let mut start = None;
        for y in (0..=cy).rev() {
            match scr.grid.row(y).mark {
                SemanticMark::None | SemanticMark::InputStart => {}
                SemanticMark::PromptStart => {
                    start = Some(y);
                    break;
                }
                _ => return,
            }
        }
        let Some(mut start) = start else {
            return;
        };
        if redraw == PromptRedraw::Last {
            // Only the cursor's line is redrawn: the rows before it rewrap.
            let mut y = cy;
            while y > start && scr.grid.row(y - 1).wrapped {
                y -= 1;
            }
            start = y;
        }
        let mark = scr.grid.row(start).mark;
        let scr = &mut self.screens[0];
        for y in start..lines {
            scr.grid.row_mut(y).clear(Cell::BLANK);
        }
        // The prompt's start keeps its mark: the redraw does not send it again.
        scr.grid.row_mut(start).mark = mark;
        if start > 0 {
            // Nothing above goes on into the cleared rows.
            scr.grid.row_mut(start - 1).wrapped = false;
        }
        scr.cursor.x = 0;
        scr.cursor.pending_wrap = false;
        if !scr.placements.is_empty() {
            let base = scr.grid.scrolled();
            scr.placements.clear_lines(base + start as u64, base + lines as u64);
        }
    }

    /// The prompt the shell was at is finished (a command starts, or ends
    /// without having run): record which of its lines were filled up to the
    /// right edge, so a width change keeps their right part there. Its rows
    /// run from its start (`OSC 133 ; A`) to the cursor, or to its input's
    /// start (`B`) when the shell marks that. Main screen only.
    pub(crate) fn finish_prompt(&mut self, head_only: bool) {
        /// Rows of a prompt taken when what follows may be output: a blank
        /// row before it and its first line.
        const HEAD_ROWS: usize = 2;
        /// Rows looked through for the prompt's start.
        const MAX_PROMPT_ROWS: usize = 256;
        if self.active != 0 {
            return;
        }
        let scr = &mut self.screens[0];
        let grid = &mut scr.grid;
        let cursor = grid.history() + scr.cursor.y.min(grid.lines() - 1);
        let mut end = None;
        let mut i = cursor;
        let lowest = cursor.saturating_sub(MAX_PROMPT_ROWS);
        loop {
            match grid.row_logical(i).mark() {
                SemanticMark::PromptStart => break,
                SemanticMark::InputStart => {
                    end.get_or_insert(i + 1);
                }
                SemanticMark::None => {}
                _ => return,
            }
            if i == lowest {
                return;
            }
            i -= 1;
        }
        let end = end.unwrap_or(cursor + 1);
        let end = if head_only { end.min(i + HEAD_ROWS) } else { end };
        grid.mark_prompt_lines(i..end);
    }

    // ----- content ------------------------------------------------------

    /// Mode bits.
    pub fn mode(&self) -> TermMode {
        self.mode
    }

    pub(crate) fn scr(&self) -> &Screen {
        &self.screens[self.active & 1]
    }

    pub(crate) fn scr_mut(&mut self) -> &mut Screen {
        &mut self.screens[self.active & 1]
    }

    /// The active screen's grid (rows, history, display offset).
    pub fn grid(&self) -> &Grid {
        &self.scr().grid
    }

    pub fn is_alt_screen(&self) -> bool {
        self.active == 1
    }

    /// Counts the times the alternate screen was cleared by switching to or
    /// from it (modes 1047 and 1049; mode 47 keeps it). A change since the
    /// last look means its contents, images included, are gone, even if the
    /// screen in use is the same.
    pub fn alt_screen_clears(&self) -> u64 {
        self.alt_clears
    }

    /// Counts the full resets (RIS, `ESC c`). Each one replaces both
    /// screens and the scrollback with empty ones, numbering lines from 0
    /// again, so a change since the last look means every row may differ.
    pub fn resets(&self) -> u64 {
        self.resets
    }

    /// The scroll region as `top..bottom` in screen lines.
    pub fn scroll_region(&self) -> std::ops::Range<usize> {
        self.top..self.bottom
    }

    /// Rows held in the active screen's scrollback.
    pub fn history_len(&self) -> usize {
        self.grid().history()
    }

    pub fn display_offset(&self) -> usize {
        self.grid().display_offset()
    }

    /// The row drawn at viewport row `y` (0..lines), honouring the display
    /// offset. Its cells form one contiguous slice for upload.
    pub fn viewport_row(&self, y: usize) -> &Row {
        self.grid().visible_row(y.min(self.lines - 1))
    }

    /// Row at `line` (0 = top of the screen, negative = scrollback).
    pub fn row(&self, line: i32) -> Option<&Row> {
        let g = self.grid();
        let abs = g.scrolled() as i64 + line as i64;
        if abs < 0 {
            return None;
        }
        g.row_abs(abs as u64)
    }

    /// Cell at a point, if it exists.
    pub fn cell(&self, p: Point) -> Option<&Cell> {
        self.row(p.line)?.cells().get(p.col)
    }

    /// Side data (combining marks, hyperlink, underline colour) of a cell.
    pub fn cell_extra(&self, p: Point) -> Option<&CellExtra> {
        let row = self.row(p.line)?;
        row.extra(row.cells().get(p.col)?)
    }

    /// Absolute line number of `line` (stable while text scrolls).
    pub fn abs_line(&self, line: i32) -> u64 {
        (self.grid().scrolled() as i64 + line as i64).max(0) as u64
    }

    /// The `line` of an absolute line number.
    pub fn line_of_abs(&self, abs: u64) -> i32 {
        (abs as i64 - self.grid().scrolled() as i64) as i32
    }

    /// Cursor state for drawing.
    pub fn cursor(&self) -> CursorState {
        let c = &self.scr().cursor;
        let shape = if self.mode.contains(TermMode::SHOW_CURSOR) {
            self.cursor_shape.unwrap_or(self.config.cursor_shape)
        } else {
            CursorShape::Hidden
        };
        CursorState {
            col: c.x,
            line: c.y,
            shape,
            blinking: self.cursor_blinking(),
            pending_wrap: c.pending_wrap,
        }
    }

    fn cursor_blinking(&self) -> bool {
        self.cursor_blink.unwrap_or(self.config.cursor_blinking)
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// The host sets theme colours here.
    pub fn palette_mut(&mut self) -> &mut Palette {
        self.full_damage = true;
        &mut self.palette
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Working directory last reported with OSC 7.
    pub fn cwd(&self) -> Option<&str> {
        self.cwd.as_deref()
    }

    /// Kitty keyboard protocol flags in effect on the active screen.
    pub fn keyboard_flags(&self) -> u8 {
        self.scr().kitty.last().copied().unwrap_or(0)
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    // ----- viewport -----------------------------------------------------

    /// Scroll the viewport through the scrollback.
    pub fn scroll_display(&mut self, scroll: Scroll) {
        let g = &self.scr().grid;
        let cur = g.display_offset() as i64;
        let page = self.lines as i64;
        let target = match scroll {
            Scroll::Delta(d) => cur + d as i64,
            Scroll::PageUp => cur + page,
            Scroll::PageDown => cur - page,
            Scroll::Top => g.history() as i64,
            Scroll::Bottom => 0,
        };
        let target = target.clamp(0, g.history() as i64) as usize;
        if self.scr_mut().grid.set_display_offset(target) {
            self.full_damage = true;
        }
    }

    /// Erase the scrollback of the main screen (the host's "clear
    /// scrollback" action).
    pub fn clear_history(&mut self) {
        self.screens[0].grid.clear_history();
        let oldest = self.screens[0].grid.oldest_abs();
        self.screens[0].placements.evict_before(oldest);
        self.selection = None;
        self.full_damage = true;
    }

    // ----- damage -------------------------------------------------------

    /// Rows that changed since the last [`Terminal::reset_damage`],
    /// including the rows of the old and new cursor positions.
    pub fn damage(&self) -> Damage<'_> {
        if self.full_damage {
            return Damage::Full;
        }
        let c = &self.scr().cursor;
        Damage::Rows(DamagedRows {
            bits: &self.dirty,
            lines: self.lines,
            offset: self.display_offset(),
            extra: [self.damage_cursor.map(|p| p.1), Some(c.y)],
            i: 0,
        })
    }

    /// Mark everything as drawn.
    pub fn reset_damage(&mut self) {
        self.dirty.fill(0);
        self.full_damage = false;
        let c = &self.scr().cursor;
        self.damage_cursor = Some((c.x, c.y));
    }

    /// Ask for a full redraw on the next frame.
    pub fn mark_fully_damaged(&mut self) {
        self.full_damage = true;
    }

    #[inline]
    pub(crate) fn damage_line(&mut self, y: usize) {
        if let Some(w) = self.dirty.get_mut(y / 64) {
            *w |= 1 << (y % 64);
        }
    }

    /// What the editor that runs here ([`TermMode::EDITOR`]) said last of
    /// the screen it drew, in [`crate::EDITOR_VIEW_VAR`]: as of the rows that
    /// are there now, unless a synchronized update is under way. `None` once
    /// it left, and for one that does not say.
    pub fn editor_view(&self) -> Option<&str> {
        self.editor_view.as_deref().filter(|_| self.mode.contains(TermMode::EDITOR))
    }

    // ----- synchronized output ------------------------------------------

    /// True while a synchronized update (?2026) holds back rendering.
    /// Call with the current time; a timed-out update ends here.
    pub fn sync_pending(&mut self, now: Instant) -> bool {
        match self.sync {
            Some(s) if now.duration_since(s.started) < self.config.sync_timeout => true,
            Some(_) => {
                self.end_sync();
                false
            }
            None => false,
        }
    }

    /// When the current synchronized update will time out, if one is active.
    pub fn sync_deadline(&self) -> Option<Instant> {
        self.sync.map(|s| s.started + self.config.sync_timeout)
    }

    pub(crate) fn end_sync(&mut self) {
        if self.sync.take().is_some() {
            self.mode.remove(TermMode::SYNC_UPDATE);
            self.events.push(Event::SyncEnded);
        }
    }

    // ----- graphics -----------------------------------------------------

    /// Install the inline-image handler. Without one, image payloads are
    /// discarded.
    pub fn set_graphics_handler(&mut self, handler: Option<Box<dyn GraphicsHandler>>) {
        self.graphics = handler;
    }

    /// Image placements of the active screen, lowest z first.
    pub fn placements(&self) -> &[Placement] {
        &self.scr().placements.list
    }

    /// Placements intersecting the viewport, with the viewport row of
    /// their top edge (negative when the top is above the viewport).
    pub fn visible_placements(&self) -> impl Iterator<Item = (i64, &Placement)> + '_ {
        let top = self.grid().visible_abs(0) as i64;
        let lines = self.lines as i64;
        self.placements().iter().filter_map(move |p| {
            let y = p.line as i64 - top;
            (y < lines && y + p.rows.max(1) as i64 > 0).then_some((y, p))
        })
    }

    // ----- shell integration --------------------------------------------

    /// Lines carrying an OSC 133 mark, oldest first, as (line, mark).
    pub fn semantic_marks(&self) -> Vec<(i32, SemanticMark)> {
        let g = self.grid();
        let total = g.history() + g.lines();
        let base = -(g.history() as i32);
        (0..total)
            .filter_map(|i| {
                let m = g.row_logical(i).mark();
                (m != SemanticMark::None).then_some((base + i as i32, m))
            })
            .collect()
    }

    // ----- selection ----------------------------------------------------

    /// Start a selection at `point`.
    pub fn start_selection(&mut self, kind: SelectionKind, point: Point, side: Side) {
        let abs = self.abs_line(point.line);
        self.selection = Some(Selection::new(kind, abs, point.col, side));
        self.full_damage = true;
    }

    /// Extend the selection to `point`.
    pub fn update_selection(&mut self, point: Point, side: Side) {
        let abs = self.abs_line(point.line);
        if let Some(s) = self.selection.as_mut() {
            s.update(abs, point.col, side);
            self.full_damage = true;
        }
    }

    pub fn clear_selection(&mut self) {
        if self.selection.take().is_some() {
            self.full_damage = true;
        }
    }

    pub fn has_selection(&self) -> bool {
        self.selection.is_some()
    }

    /// The selected cells, resolved for drawing.
    pub fn selection_range(&self) -> Option<SelectionRange> {
        let sel = self.selection.as_ref()?;
        sel.resolve(self)
    }

    /// The selected text.
    pub fn selection_to_string(&self) -> Option<String> {
        let range = self.selection_range()?;
        Some(crate::selection::range_text(self, &range))
    }

    // ----- links --------------------------------------------------------

    /// The link under `point`: an OSC 8 hyperlink, or a URL detected in the
    /// text.
    pub fn link_at(&self, point: Point) -> Option<crate::links::Link> {
        crate::links::link_at(self, point)
    }

    /// The logical (soft-wrapped) line around `point` as characters, each
    /// with its cell, and the index of the one at `point`.
    pub fn line_chars(&self, point: Point) -> Option<(Vec<(char, Point)>, usize)> {
        crate::links::line_chars(self, point)
    }

    // ----- helpers shared by the handler code ---------------------------

    pub(crate) fn reset_tabs(&mut self) {
        self.tabs = (0..self.cols).map(|x| x % 8 == 0).collect();
    }

    /// A blank cell carrying the current background (for erasing).
    #[inline]
    pub(crate) fn blank(&self) -> Cell {
        Cell::blank_with_bg(self.scr().cursor.pen.bg)
    }

    pub(crate) fn report_size_in_band(&mut self) {
        let (w, h) = self.cell_px;
        let s = format!(
            "\x1b[48;{};{};{};{}t",
            self.lines,
            self.cols,
            self.lines * h as usize,
            self.cols * w as usize
        );
        self.replies.extend_from_slice(s.as_bytes());
    }
}

impl Terminal {
    /// Change the main screen's scrollback limit; excess history is dropped.
    pub fn set_scrollback(&mut self, lines: usize) {
        self.config.scrollback = lines;
        self.screens[0].grid.set_max_history(lines);
        let oldest = self.screens[0].grid.oldest_abs();
        self.screens[0].placements.evict_before(oldest);
        self.full_damage = true;
    }

    /// Is column `x` a tab stop?
    pub fn is_tab_stop(&self, x: usize) -> bool {
        self.tabs.get(x).copied().unwrap_or(false)
    }
}
